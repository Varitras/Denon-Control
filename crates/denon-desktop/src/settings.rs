use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::appearance::Appearance;
use crate::model::customisation::Customisation;
use crate::model::dashboard::DashboardTab;
use crate::text::Language;

pub const STATE_FILE: &str = "denon-desktop.state.toml";
/// Shown unless switched off: factory names keep the app's own labels anyway.
pub const RECEIVER_NAMES_BY_DEFAULT: bool = true;
const TEMPORARY_SUFFIX: &str = ".tmp";
/// How `StartTab::LastUsed` is stored; a tab is stored by its own name.
const LAST_USED: &str = "last_used";

/// The tab the window opens on, chosen in the Settings menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartTab {
    /// The tab shown last.
    LastUsed,
    Tab(DashboardTab),
}

/// The pre-filled Home opens unless another tab was chosen.
impl Default for StartTab {
    fn default() -> Self {
        Self::Tab(DashboardTab::Home)
    }
}

impl Serialize for StartTab {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::LastUsed => serializer.serialize_str(LAST_USED),
            Self::Tab(tab) => tab.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for StartTab {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        if text == LAST_USED {
            return Ok(Self::LastUsed);
        }
        let tab = DashboardTab::deserialize(IntoDeserializer::<D::Error>::into_deserializer(text))?;
        Ok(Self::Tab(tab))
    }
}

/// Choices the window remembers between runs; the user's `config.toml` is never rewritten.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DesktopState {
    pub language: Option<Language>,
    /// Whether zone and quick select names from the receiver are shown; `None` until chosen.
    pub receiver_names: Option<bool>,
    /// The dashboard tab shown last; `None` until one was chosen.
    pub dashboard_tab: Option<DashboardTab>,
    #[serde(default)]
    pub start_tab: StartTab,
    /// How the window looks; an older file keeps today's look, a broken entry the default.
    #[serde(default, deserialize_with = "crate::appearance::lenient")]
    pub appearance: Appearance,
    /// What the user hid or collected on Home, by receiver model.
    #[serde(default)]
    pub customisations: BTreeMap<String, Customisation>,
    /// Where the window was when the app closed; `None` until it closed once.
    #[serde(
        default,
        deserialize_with = "crate::appearance::lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub window: Option<SavedWindow>,
}

/// The window as the user left it, in the screen's logical points (the app's zoom taken out):
/// its outer top-left corner and its content size before it was maximized. The corner is missing
/// where the system does not tell it (Wayland).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

/// A missing or unreadable state file is not an error: the window starts with defaults.
pub fn load_state(folder: &Path) -> DesktopState {
    let path = folder.join(STATE_FILE);
    let content = match fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return DesktopState::default(),
        Err(error) => {
            tracing::warn!("cannot read {}: {error}", path.display());
            return DesktopState::default();
        }
    };
    let state: DesktopState = toml::from_str(&content).unwrap_or_else(|error| {
        tracing::warn!("ignoring invalid {}: {error}", path.display());
        DesktopState::default()
    });
    DesktopState {
        customisations: state
            .customisations
            .iter()
            .map(|(model, customisation)| (model.clone(), customisation.with_current_keys()))
            .collect(),
        ..state
    }
}

/// Writes through a temporary file so a crash never leaves a half-written state file.
pub fn save_state(folder: &Path, state: &DesktopState) -> io::Result<()> {
    let content = toml::to_string(state).map_err(io::Error::other)?;
    let path = folder.join(STATE_FILE);
    let temporary = folder.join(format!("{STATE_FILE}{TEMPORARY_SUFFIX}"));
    fs::write(&temporary, content)?;
    fs::rename(&temporary, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            language: Some(Language::German),
            receiver_names: Some(false),
            dashboard_tab: None,
            start_tab: StartTab::LastUsed,
            appearance: Appearance::default(),
            customisations: BTreeMap::new(),
            window: Some(SavedWindow {
                x: Some(10.0),
                y: Some(20.0),
                width: 900.0,
                height: 600.0,
                maximized: true,
            }),
        };
        save_state(folder.path(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
        assert!(!folder.path().join("denon-desktop.state.toml.tmp").exists());
    }

    #[test]
    fn unknown_keys_survive_a_load_and_save() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "[customisations.AVC-X3800H]
hidden = [\"item.future_item\", \"item.lfe\"]
",
        )
        .expect("write");
        let state = load_state(folder.path());
        save_state(folder.path(), &state).expect("save");
        let reloaded = load_state(folder.path());
        let hidden = &reloaded.customisations["AVC-X3800H"].hidden;
        assert!(hidden.contains("item.future_item"));
        assert!(hidden.contains("item.lfe"));
    }

    /// A state file written before customisations existed (0.1.96).
    #[test]
    fn an_old_state_file_loads_without_customisations() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "language = \"German\"
receiver_names = true
dashboard_tab = \"sound\"
",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(state.language, Some(Language::German));
        assert_eq!(state.dashboard_tab, Some(DashboardTab::Sound));
        assert!(state.customisations.is_empty());
        assert_eq!(state.start_tab, StartTab::Tab(DashboardTab::Home));
    }

    #[test]
    fn the_appearance_round_trips() {
        use crate::appearance::{LabelStyle, Rgb, ThemeChoice, VolumeScale};
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            appearance: Appearance {
                theme: ThemeChoice::Dark,
                zoom_percent: 130,
                accent: Some(Rgb([0xff, 0xd4, 0x00])),
                auto_columns: false,
                colours: Default::default(),
                labels: LabelStyle::Text,
                volume_scale: VolumeScale::Absolute,
                show_unavailable: true,
            },
            ..DesktopState::default()
        };
        save_state(folder.path(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(stored.contains("accent = \"#ffd400\""), "{stored}");
        assert!(stored.contains("labels = \"text\""), "{stored}");
        assert!(stored.contains("volume_scale = \"absolute\""), "{stored}");
        assert!(stored.contains("show_unavailable = true"), "{stored}");
    }

    #[test]
    fn chosen_colours_round_trip() {
        use crate::appearance::{BaseColour, Rgb, StatusColour};
        let folder = tempfile::tempdir().expect("temporary folder");
        let mut state = DesktopState::default();
        let colours = &mut state.appearance.colours;
        colours
            .status
            .set(StatusColour::Warning, Some(Rgb([1, 2, 3])));
        colours.light.set(BaseColour::Text, Some(Rgb([4, 5, 6])));
        colours.dark.set(BaseColour::Canvas, Some(Rgb([7, 8, 9])));
        save_state(folder.path(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
    }

    #[test]
    fn an_old_state_file_has_todays_look() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "language = \"German\"
",
        )
        .expect("write");
        assert_eq!(load_state(folder.path()).appearance, Appearance::default());
    }

    /// A hand-edited colour must not cost the language and the customisations.
    #[test]
    fn a_bad_appearance_value_keeps_the_rest() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "language = \"German\"

[appearance]
accent = \"yellow\"
theme = \"purple\"
zoom_percent = 120

[customisations.Test]
hidden = [\"item.lfe\"]
",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(state.language, Some(Language::German));
        assert_eq!(state.appearance.accent, None);
        assert_eq!(state.appearance.zoom_percent, 120);
        assert!(state.customisations.contains_key("Test"));
    }

    /// "Symbols only" was offered for a while and taken out again; a file that still holds it
    /// opens with symbols and text and keeps its other choices.
    #[test]
    fn a_stored_symbols_only_choice_opens_with_symbols_and_text() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "[appearance]
labels = \"symbols\"
zoom_percent = 120
",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(
            state.appearance.labels,
            crate::appearance::LabelStyle::SymbolsAndText
        );
        assert_eq!(state.appearance.zoom_percent, 120);
    }

    /// `appearance` written as text instead of a table must not cost the rest of the file.
    #[test]
    fn a_bad_appearance_table_keeps_the_rest() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "language = \"German\"\nappearance = \"dark\"\n",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(state.language, Some(Language::German));
        assert_eq!(state.appearance, Appearance::default());
    }

    /// A tab a newer version added must not cost the rest of the file.
    #[test]
    fn an_unknown_start_tab_keeps_the_rest() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "receiver_names = false
start_tab = \"future\"

[customisations.Test]
hidden = [\"item.lfe\"]
",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(state.receiver_names, Some(false));
        assert_eq!(state.start_tab, StartTab::default());
        assert!(state.customisations["Test"].hidden.contains("item.lfe"));
    }

    /// One receiver model's broken entry must not cost the others.
    #[test]
    fn a_bad_customisation_keeps_the_others() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "language = \"German\"

[customisations.Broken]
hidden = 5

[customisations.Test]
hidden = [\"item.lfe\"]
",
        )
        .expect("write");
        let state = load_state(folder.path());
        assert_eq!(state.language, Some(Language::German));
        assert!(!state.customisations.contains_key("Broken"));
        assert!(state.customisations["Test"].hidden.contains("item.lfe"));
    }

    #[test]
    fn the_start_tab_round_trips() {
        let folder = tempfile::tempdir().expect("temporary folder");
        for start_tab in [StartTab::LastUsed, StartTab::Tab(DashboardTab::Home)] {
            let state = DesktopState {
                start_tab,
                ..DesktopState::default()
            };
            save_state(folder.path(), &state).expect("save");
            assert_eq!(load_state(folder.path()).start_tab, start_tab);
        }
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(stored.contains("start_tab = \"home\""), "{stored}");
    }

    #[test]
    fn missing_state_is_default() {
        let folder = tempfile::tempdir().expect("temporary folder");
        assert_eq!(load_state(folder.path()), DesktopState::default());
    }

    #[test]
    fn invalid_state_is_default() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(folder.path().join(STATE_FILE), "language = [").expect("write");
        assert_eq!(load_state(folder.path()), DesktopState::default());
    }
}
