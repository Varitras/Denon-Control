use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

use denon_core::files::{backup_file, toml_problem};
use denon_core::{CableTestRecord, Identity, is_receiver_key};
use serde::de::IntoDeserializer;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use toml::{Table, Value};

use crate::appearance::{Appearance, lenient};
use crate::model::customisation::Customisation;
use crate::model::dashboard::DashboardTab;
use crate::text::Language;

pub const STATE_FILE: &str = "denon-desktop.state.toml";
/// Shown unless switched off: factory names keep the app's own labels anyway.
pub const RECEIVER_NAMES_BY_DEFAULT: bool = true;
/// The HDMI settings from before each cable test whose undoing was not read as right yet, by the
/// mark of the receiver. No choice of the user: `DesktopState` leaves the entry alone.
const CABLE_TESTS_KEY: &str = "cable_tests";
const TEMPORARY_SUFFIX: &str = ".tmp";
/// The field holding the customisations; see `merge_levels`.
const CUSTOMISATIONS_KEY: &str = "customisations";
/// The levels of `CUSTOMISATIONS_KEY` merged: the receiver model and the part of its
/// customisation.
const MODEL_AND_PART: usize = 2;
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
/// Each entry loads on its own: one this version cannot read (a newer version's tab, a hand
/// edit) falls back to its default and costs none of the others.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DesktopState {
    #[serde(default, deserialize_with = "lenient")]
    pub language: Option<Language>,
    /// Whether zone and quick select names from the receiver are shown; `None` until chosen.
    #[serde(default, deserialize_with = "lenient")]
    pub receiver_names: Option<bool>,
    /// The dashboard tab shown last; `None` until one was chosen.
    #[serde(default, deserialize_with = "lenient")]
    pub dashboard_tab: Option<DashboardTab>,
    #[serde(default, deserialize_with = "lenient")]
    pub start_tab: StartTab,
    /// How the window looks; an older file keeps today's look, a broken entry the default.
    #[serde(default, deserialize_with = "lenient")]
    pub appearance: Appearance,
    /// What the user hid or collected on Home, by receiver model.
    #[serde(default, deserialize_with = "readable_entries")]
    pub customisations: BTreeMap<String, Customisation>,
    /// Where the window was when the app closed; `None` until it closed once.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub window: Option<SavedWindow>,
}

/// The entries of a table this version can read; the others are left out.
fn readable_entries<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    deserializer: D,
) -> Result<BTreeMap<String, T>, D::Error> {
    let table: Table = lenient(deserializer)?;
    Ok(table
        .into_iter()
        .filter_map(|(key, value)| Some((key, T::deserialize(value).ok()?)))
        .collect())
}

/// The window as the user left it: its outer top-left corner in screen pixels, and its content
/// size before it was maximized in the screen's logical points (the app's zoom taken out). The
/// corner is missing where the system does not tell it (Wayland).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub x: Option<f32>,
    pub y: Option<f32>,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
    /// The screen's pixels per point when the corner was saved. Missing in settings written
    /// before the corner was kept in pixels: those hold it in points under the same keys.
    #[serde(default)]
    pub pixels_per_point: Option<f32>,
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
        let reason = toml_problem(&content, error.message(), error.span());
        tracing::warn!("ignoring invalid {}: {reason}", path.display());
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

/// What a cable test left to put back, as it stands in the file.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptCableTest {
    /// The mark of the receiver.
    key: String,
    entry: Value,
    /// `None` when this version cannot read the entry.
    pub record: Option<CableTestRecord>,
}

impl KeptCableTest {
    pub fn new(record: &CableTestRecord) -> io::Result<Self> {
        Ok(Self {
            key: record.key().to_owned(),
            entry: Value::try_from(record).map_err(io::Error::other)?,
            record: Some(record.clone()),
        })
    }

    fn stored(key: &str, entry: &Value) -> Self {
        let record = CableTestRecord::deserialize(entry.clone());
        if let Err(error) = &record {
            let reason = error.message();
            tracing::warn!(reason, "the record of a cable test cannot be read");
        }
        Self {
            key: key.to_owned(),
            entry: entry.clone(),
            record: record.ok(),
        }
    }

    pub fn belongs_to(&self, identity: &Identity) -> bool {
        match &self.record {
            Some(record) => record.belongs_to(identity),
            None => is_receiver_key(&self.key, identity),
        }
    }
}

/// What the cable tests left to put back. An error says nothing about whether there is something.
pub fn load_cable_tests(folder: &Path) -> io::Result<Vec<KeptCableTest>> {
    let stored = stored_table(folder)?.unwrap_or_default();
    let entries = stored.get(CABLE_TESTS_KEY).and_then(Value::as_table);
    let entries = entries.into_iter().flatten();
    Ok(entries
        .map(|(key, entry)| KeptCableTest::stored(key, entry))
        .collect())
}

/// Writes `record` to the disk before its cable test starts. An error means that the test must not
/// start; so does what an earlier test left, whose old values must not be replaced.
pub fn keep_cable_test(folder: &Path, record: &CableTestRecord) -> io::Result<KeptCableTest> {
    let kept = KeptCableTest::new(record)?;
    let mut stored = stored_table(folder)?.unwrap_or_default();
    let records = stored
        .entry(CABLE_TESTS_KEY)
        .or_insert_with(|| Value::Table(Table::new()))
        .as_table_mut()
        .ok_or_else(|| io::Error::other("the records of the cable tests are no table"))?;
    if records.contains_key(&kept.key) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    records.insert(kept.key.clone(), kept.entry.clone());
    write_table(folder, &stored)?;
    if !load_cable_tests(folder)?.contains(&kept) {
        return Err(io::Error::other(
            "the record of the cable test was not read back",
        ));
    }
    Ok(kept)
}

/// Removes `kept` from the file, once its settings were read as right or the user gave them up.
pub fn forget_cable_test(folder: &Path, kept: &KeptCableTest) -> io::Result<()> {
    let Some(mut stored) = stored_table(folder)? else {
        return Ok(());
    };
    let Some(records) = stored
        .get_mut(CABLE_TESTS_KEY)
        .and_then(Value::as_table_mut)
    else {
        return Ok(());
    };
    // Another window may have kept a newer one meanwhile.
    if records.get(&kept.key) != Some(&kept.entry) {
        return Ok(());
    }
    records.remove(&kept.key);
    if records.is_empty() {
        stored.remove(CABLE_TESTS_KEY);
    }
    write_table(folder, &stored)
}

/// The state file as it is now; `None` without one. One that is not TOML text is an error of the
/// kind `InvalidData`.
fn stored_table(folder: &Path) -> io::Result<Option<Table>> {
    let content = match fs::read(folder.join(STATE_FILE)) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let text = String::from_utf8(content).ok();
    let table = text.and_then(|text| toml::from_str(&text).ok());
    // The reason would quote the file, which goes to the log.
    let invalid = || io::Error::new(io::ErrorKind::InvalidData, "the state file is not TOML");
    table.map(Some).ok_or_else(invalid)
}

/// The state file to write an entry into. One that is not TOML text at all cannot be merged: it is
/// moved aside as a backup.
fn stored_or_new_table(folder: &Path) -> io::Result<Table> {
    match stored_table(folder) {
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            let path = folder.join(STATE_FILE);
            let backup = backup_file(&path)?;
            tracing::warn!(
                "moved the unreadable {} to {}",
                path.display(),
                backup.display()
            );
            Ok(Table::new())
        }
        stored => Ok(stored?.unwrap_or_default()),
    }
}

/// Writes what changed from `before` to `now` over the file as it is now, so the choices another
/// open window stored meanwhile, and entries this version cannot read, stay. Without a file that
/// can be read, all of `now` is written.
pub fn store_changes(folder: &Path, before: &DesktopState, now: &DesktopState) -> io::Result<()> {
    let now = state_table(now)?;
    let mut stored = stored_or_new_table(folder)?;
    if stored.is_empty() {
        return write_table(folder, &now);
    }
    let before = state_table(before)?;
    for key in changed_keys(&before, &now) {
        let levels = merge_levels(key);
        merge_entry(&mut stored, key, before.get(key), now.get(key), levels);
    }
    write_table(folder, &stored)
}

/// How many tables deep below the top-level entry `key` single values are merged; a table
/// deeper down is written whole. A receiver model's customisation is merged part by part
/// (hidden, order and so on), so a part this version cannot read stays in the file until the
/// user changes that part. Below a part everything is written whole: its keys are renamed when
/// it loads (`with_current_keys`, within the same part), and a merge of single values would
/// leave the old names in the file, to come back at the next start.
fn merge_levels(key: &str) -> usize {
    if key == CUSTOMISATIONS_KEY {
        return MODEL_AND_PART;
    }
    usize::MAX
}

fn changed_keys<'a>(before: &'a Table, now: &'a Table) -> BTreeSet<&'a String> {
    before
        .keys()
        .chain(now.keys())
        .filter(|key| before.get(*key) != now.get(*key))
        .collect()
}

/// Puts the change of entry `key` from `was` to `is` into `stored`: into the single values of a
/// stored table, `levels` tables deep, otherwise as a whole value or a removal. Empty tables are
/// not written, so one that is missing before or after the change counts as empty, and so does
/// one missing in the file: another window may have taken its last value back meanwhile.
fn merge_entry(
    stored: &mut Table,
    key: &str,
    was: Option<&Value>,
    is: Option<&Value>,
    levels: usize,
) {
    let empty = Table::new();
    let tables = (
        was.map_or(Some(&empty), Value::as_table),
        is.map_or(Some(&empty), Value::as_table),
    );
    let was_missing = !stored.contains_key(key);
    if levels > 0
        && let (Some(was), Some(now)) = tables
        && let Value::Table(inner_stored) = stored
            .entry(key)
            .or_insert_with(|| Value::Table(Table::new()))
    {
        for inner in changed_keys(was, now) {
            merge_entry(
                inner_stored,
                inner,
                was.get(inner),
                now.get(inner),
                levels - 1,
            );
        }
        let emptied = inner_stored.is_empty() && (is.is_none() || was_missing);
        if emptied {
            stored.remove(key);
        }
        return;
    }
    match is {
        Some(value) => stored.insert(key.to_owned(), value.clone()),
        None => stored.remove(key),
    };
}

fn state_table(state: &DesktopState) -> io::Result<Table> {
    Table::try_from(state).map_err(io::Error::other)
}

/// Writes through a temporary file, flushed to the disk before it takes the place of the old one,
/// so neither a crash nor a power failure leaves a half-written state file.
fn write_table(folder: &Path, table: &Table) -> io::Result<()> {
    let content = toml::to_string(table).map_err(io::Error::other)?;
    let path = folder.join(STATE_FILE);
    // Two app windows may store at once; each writes its own temporary file.
    let process = std::process::id();
    let temporary = folder.join(format!("{STATE_FILE}.{process}{TEMPORARY_SUFFIX}"));
    let mut file = fs::File::create(&temporary)?;
    file.write_all(content.as_bytes())?;
    file.sync_all()?;
    drop(file);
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
                pixels_per_point: Some(1.5),
            }),
        };
        store_changes(folder.path(), &DesktopState::default(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
        let names: Vec<_> = fs::read_dir(folder.path())
            .expect("folder")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(names, [STATE_FILE]);
    }

    /// As a receiver with this MAC mark had it before its test.
    fn record(mark: &str) -> CableTestRecord {
        let text = format!(
            "source = \"MPLAY\"
[receiver]
mac = \"{mark}\"
[settings.limits.5]
2 = \"6\"
[settings.formats]
MPLAY = \"ENH\"
\"SAT/CBL\" = \"STD\"
[settings.hdcp]
MPLAY = \"AUT\"
[settings.lists.hdmi_maximum_resolutions]
MPLAY = \"4K18G\"
"
        );
        toml::from_str(&text).expect("a record")
    }

    fn cable_test(mark: &str) -> KeptCableTest {
        KeptCableTest::new(&record(mark)).expect("an entry")
    }

    fn kept(folder: &Path) -> Vec<KeptCableTest> {
        load_cable_tests(folder).expect("readable")
    }

    #[test]
    fn a_cable_test_is_kept_on_disk_until_it_is_forgotten() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let (one, other) = (cable_test("aa"), cable_test("bb"));
        assert!(kept(folder.path()).is_empty());
        for mark in ["aa", "bb"] {
            keep_cable_test(folder.path(), &record(mark)).expect("kept");
        }
        assert_eq!(kept(folder.path()), [one.clone(), other.clone()]);
        forget_cable_test(folder.path(), &one).expect("forgotten");
        assert_eq!(kept(folder.path()), std::slice::from_ref(&other));
        forget_cable_test(folder.path(), &other).expect("forgotten");
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(!stored.contains(CABLE_TESTS_KEY), "{stored}");
    }

    /// The values of the second would already be those the first test had changed.
    #[test]
    fn a_kept_cable_test_is_never_replaced() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let first = record("aa");
        keep_cable_test(folder.path(), &first).expect("kept");
        let changed = toml::to_string(&first).expect("text").replace("ENH", "CTM");
        let second = toml::from_str(&changed).expect("a record");
        assert_ne!(first, second);
        let refused = keep_cable_test(folder.path(), &second).expect_err("refused");
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(kept(folder.path()), [cable_test("aa")]);
    }

    #[test]
    fn a_cable_test_and_the_choices_do_not_touch_each_other() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let kept_test = cable_test("aa");
        let german = DesktopState {
            language: Some(Language::German),
            ..DesktopState::default()
        };
        store_changes(folder.path(), &DesktopState::default(), &german).expect("store");
        keep_cable_test(folder.path(), &record("aa")).expect("kept");
        assert_eq!(load_state(folder.path()), german);
        let english = DesktopState {
            language: Some(Language::English),
            ..german.clone()
        };
        store_changes(folder.path(), &german, &english).expect("store");
        assert_eq!(kept(folder.path()), std::slice::from_ref(&kept_test));
        forget_cable_test(folder.path(), &kept_test).expect("forgotten");
        assert_eq!(load_state(folder.path()), english);
    }

    #[test]
    fn a_cable_test_that_cannot_be_written_is_an_error() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let missing = folder.path().join("missing");
        assert!(keep_cable_test(&missing, &record("aa")).is_err());
        fs::create_dir(folder.path().join(STATE_FILE)).expect("a folder in its place");
        assert!(keep_cable_test(folder.path(), &record("aa")).is_err());
    }

    /// Kept by a newer version, whose old values this one must neither use nor lose by itself.
    #[test]
    fn a_kept_cable_test_this_version_cannot_read_stays_and_is_told() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let unreadable = "[cable_tests.aa]\nfuture = 3\n";
        fs::write(folder.path().join(STATE_FILE), unreadable).expect("write");
        keep_cable_test(folder.path(), &record("bb")).expect("kept");
        let told = kept(folder.path());
        assert_eq!(told[1], cable_test("bb"));
        assert_eq!(told[0].record, None);
        let refused = keep_cable_test(folder.path(), &record("aa")).expect_err("refused");
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(stored.contains("future = 3"), "{stored}");
        forget_cable_test(folder.path(), &told[0]).expect("given up by the user");
        assert_eq!(kept(folder.path()), [cable_test("bb")]);
    }

    #[test]
    fn a_newer_cable_test_of_the_same_receiver_is_not_forgotten_with_the_older() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let older = keep_cable_test(folder.path(), &record("aa")).expect("kept");
        forget_cable_test(folder.path(), &older).expect("forgotten");
        let changed = toml::to_string(&record("aa")).expect("text");
        let newer = toml::from_str(&changed.replace("ENH", "STD")).expect("a record");
        let newer = keep_cable_test(folder.path(), &newer).expect("kept");
        forget_cable_test(folder.path(), &older).expect("nothing to do");
        assert_eq!(kept(folder.path()), [newer]);
    }

    /// It read as if nothing had been kept.
    #[test]
    fn a_damaged_state_file_does_not_say_that_nothing_is_kept() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(folder.path().join(STATE_FILE), "[cable_tests").expect("write");
        assert!(load_cable_tests(folder.path()).is_err());
        assert!(keep_cable_test(folder.path(), &record("aa")).is_err());
        assert!(forget_cable_test(folder.path(), &cable_test("aa")).is_err());
        let content = fs::read(folder.path().join(STATE_FILE)).expect("still there");
        assert_eq!(content, b"[cable_tests");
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
        store_changes(folder.path(), &DesktopState::default(), &state).expect("save");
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
        use crate::appearance::{DashboardLayout, LabelStyle, Rgb, ThemeChoice, VolumeScale};
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            appearance: Appearance {
                layout: DashboardLayout::PlayerHeader,
                theme: ThemeChoice::Dark,
                zoom_percent: 130,
                accent: Some(Rgb([0xff, 0xd4, 0x00])),
                accent_from_cover: Some(true),
                auto_columns: false,
                third_column: true,
                colours: Default::default(),
                labels: LabelStyle::Text,
                volume_scale: VolumeScale::Absolute,
                show_unavailable: true,
            },
            ..DesktopState::default()
        };
        store_changes(folder.path(), &DesktopState::default(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(stored.contains("accent = \"#ffd400\""), "{stored}");
        assert!(stored.contains("layout = \"player_header\""), "{stored}");
        assert!(stored.contains("accent_from_cover = true"), "{stored}");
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
        store_changes(folder.path(), &DesktopState::default(), &state).expect("save");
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

    /// A layout of a newer version opens as the usual one, and an unreadable switch as undecided.
    #[test]
    fn an_unknown_layout_opens_as_the_usual_one_and_keeps_the_rest() {
        use crate::appearance::DashboardLayout;
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "[appearance]
layout = \"future\"
accent_from_cover = \"sometimes\"
zoom_percent = 120
",
        )
        .expect("write");
        let looks = load_state(folder.path()).appearance;
        assert_eq!(looks.layout, DashboardLayout::PlayerHeader);
        assert_eq!(looks.accent_from_cover, None);
        assert_eq!(looks.zoom_percent, 120);
    }

    /// The first start and settings from before there were layouts; only a choice stays.
    #[test]
    fn the_player_header_is_the_usual_layout() {
        use crate::appearance::DashboardLayout;
        for (stored, expected) in [
            ("", DashboardLayout::PlayerHeader),
            (
                "[appearance]\nzoom_percent = 120\n",
                DashboardLayout::PlayerHeader,
            ),
            (
                "[appearance]\nlayout = \"classic\"\n",
                DashboardLayout::Classic,
            ),
        ] {
            let folder = tempfile::tempdir().expect("temporary folder");
            fs::write(folder.path().join(STATE_FILE), stored).expect("write");
            assert_eq!(
                load_state(folder.path()).appearance.layout,
                expected,
                "{stored}"
            );
        }
        let empty = tempfile::tempdir().expect("temporary folder");
        let first_start = load_state(empty.path()).appearance.layout;
        assert_eq!(first_start, DashboardLayout::PlayerHeader);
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

    /// One receiver model's broken entry must not cost the others; nothing of it is readable, so
    /// it loads as if nothing had been changed for that model.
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
        assert_eq!(state.customisations["Broken"], Customisation::default());
        assert!(state.customisations["Test"].hidden.contains("item.lfe"));
    }

    /// A file that is not even text blocked every later store and was never moved aside.
    #[test]
    fn a_state_file_that_is_not_text_is_kept_and_replaced() {
        const NOT_TEXT: [u8; 2] = [0xFF, 0xFE];
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(folder.path().join(STATE_FILE), NOT_TEXT).expect("write");
        let before = load_state(folder.path());
        let now = DesktopState {
            language: Some(Language::German),
            ..before.clone()
        };
        store_changes(folder.path(), &before, &now).expect("store");
        let kept = fs::read_dir(folder.path())
            .expect("folder")
            .map(|entry| entry.expect("entry").path())
            .filter_map(|path| fs::read(path).ok())
            .any(|content| content == NOT_TEXT);
        assert!(kept);
        assert_eq!(load_state(folder.path()).language, Some(Language::German));
    }

    /// Default takes a chosen accent and colours out of the file, not only out of the window.
    #[test]
    fn a_reset_to_the_default_removes_the_stored_values() {
        use crate::appearance::{Rgb, StatusColour};
        let folder = tempfile::tempdir().expect("temporary folder");
        let mut chosen = DesktopState::default();
        chosen.appearance.accent = Some(Rgb([1, 2, 3]));
        chosen.appearance.accent_from_cover = Some(true);
        chosen
            .appearance
            .colours
            .status
            .set(StatusColour::Warning, Some(Rgb([4, 5, 6])));
        store_changes(folder.path(), &DesktopState::default(), &chosen).expect("store");
        store_changes(folder.path(), &chosen, &DesktopState::default()).expect("store");
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(!stored.contains("accent"), "{stored}");
        assert!(!stored.contains("colours"), "{stored}");
        assert_eq!(load_state(folder.path()).appearance, Appearance::default());
    }

    /// A newer version's entry stays in the file when this version stores its own changes.
    #[test]
    fn a_store_keeps_entries_this_version_does_not_know() {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(
            folder.path().join(STATE_FILE),
            "future_choice = 3
start_tab = \"future\"
",
        )
        .expect("write");
        let before = load_state(folder.path());
        let now = DesktopState {
            language: Some(Language::German),
            ..before.clone()
        };
        store_changes(folder.path(), &before, &now).expect("store");
        let stored = fs::read_to_string(folder.path().join(STATE_FILE)).expect("read");
        assert!(stored.contains("future_choice = 3"), "{stored}");
        assert!(stored.contains("start_tab = \"future\""), "{stored}");
        assert_eq!(load_state(folder.path()).language, Some(Language::German));
    }

    #[test]
    fn the_start_tab_round_trips() {
        let folder = tempfile::tempdir().expect("temporary folder");
        for start_tab in [StartTab::LastUsed, StartTab::Tab(DashboardTab::Home)] {
            let state = DesktopState {
                start_tab,
                ..DesktopState::default()
            };
            let before = load_state(folder.path());
            store_changes(folder.path(), &before, &state).expect("save");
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

    const CHOSEN: Option<crate::appearance::Rgb> = Some(crate::appearance::Rgb([7, 8, 9]));

    /// What is stored after two windows, both opened on `stored`, saved one change each.
    fn saved_by_two_windows(
        stored: &str,
        first: fn(&mut DesktopState),
        second: fn(&mut DesktopState),
    ) -> DesktopState {
        let folder = tempfile::tempdir().expect("temporary folder");
        fs::write(folder.path().join(STATE_FILE), stored).expect("write");
        let opened = load_state(folder.path());
        for change in [first, second] {
            let mut now = opened.clone();
            change(&mut now);
            store_changes(folder.path(), &opened, &now).expect("store");
        }
        load_state(folder.path())
    }

    fn choose_warning(state: &mut DesktopState) {
        state.appearance.colours.status.warning = CHOSEN;
    }

    fn choose_canvas(state: &mut DesktopState) {
        state.appearance.colours.dark.canvas = CHOSEN;
    }

    fn choose_text(state: &mut DesktopState) {
        state.appearance.colours.dark.text = CHOSEN;
    }

    fn clear_warning(state: &mut DesktopState) {
        state.appearance.colours.status.warning = None;
    }

    const NO_COLOURS: &str = "[appearance]\nzoom_percent = 100\n";
    const ONLY_WARNING: &str = "[appearance.colours.status]\nwarning = \"#010203\"\n";

    /// A window that opened without any colour replaced the whole table another one had stored.
    #[test]
    fn the_first_colours_of_two_windows_are_both_kept() {
        let orders: [[fn(&mut DesktopState); 2]; 2] = [
            [choose_warning, choose_canvas],
            [choose_canvas, choose_warning],
        ];
        for [first, second] in orders {
            let colours = saved_by_two_windows(NO_COLOURS, first, second)
                .appearance
                .colours;
            assert_eq!(colours.status.warning, CHOSEN);
            assert_eq!(colours.dark.canvas, CHOSEN);
        }
        let colours = saved_by_two_windows(ONLY_WARNING, choose_text, choose_canvas)
            .appearance
            .colours;
        assert_eq!((colours.dark.text, colours.dark.canvas), (CHOSEN, CHOSEN));
    }

    #[test]
    fn taking_the_last_colour_back_keeps_the_other_windows_colour() {
        let colours = saved_by_two_windows(ONLY_WARNING, choose_canvas, clear_warning)
            .appearance
            .colours;
        assert_eq!(colours.dark.canvas, CHOSEN);
        assert_eq!(colours.status.warning, None);
    }

    /// The first window took the last colour back, so its table left the file; the second window
    /// then wrote all the colours it had opened with.
    #[test]
    fn a_colour_taken_back_in_one_window_does_not_return_from_another() {
        let colours = saved_by_two_windows(ONLY_WARNING, clear_warning, choose_canvas)
            .appearance
            .colours;
        assert_eq!(colours.dark.canvas, CHOSEN);
        assert_eq!(colours.status.warning, None);
    }

    /// One mistyped colour took every other chosen colour with it.
    #[test]
    fn a_bad_colour_keeps_the_others() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let written = "[appearance.colours]
light = 5

[appearance.colours.dark]
canvas = \"#070809\"
text = \"black\"

[appearance.colours.status]
warning = \"yellow\"
danger = \"#070809\"
";
        fs::write(folder.path().join(STATE_FILE), written).expect("write");
        let opened = load_state(folder.path());
        let colours = opened.appearance.colours;
        assert_eq!((colours.dark.canvas, colours.dark.text), (CHOSEN, None));
        assert_eq!(
            (colours.status.danger, colours.status.warning),
            (CHOSEN, None)
        );
        let mut now = opened.clone();
        now.appearance.colours.status.success = CHOSEN;
        store_changes(folder.path(), &opened, &now).expect("store");
        assert_eq!(load_state(folder.path()), now);
    }

    #[test]
    fn a_bad_part_of_a_customisation_keeps_its_other_parts() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let written = "[customisations.Test]
hidden = [\"item.lfe\"]
collected = 5
order = 5
columns = 5
added = 5
lines_below = \"sound\"
";
        fs::write(folder.path().join(STATE_FILE), written).expect("write");
        let expected = Customisation {
            hidden: BTreeSet::from(["item.lfe".to_owned()]),
            ..Customisation::default()
        };
        assert_eq!(
            load_state(folder.path()).customisations.get("Test"),
            Some(&expected)
        );
        let written = "[customisations.Test]\nhidden = 5\nlines_below = [\"sound\"]\n";
        fs::write(folder.path().join(STATE_FILE), written).expect("write");
        let customisation = &load_state(folder.path()).customisations["Test"];
        assert!(customisation.lines_below.contains("sound"));
    }

    fn stored_after(
        folder: &Path,
        written: &str,
        change: impl FnOnce(&mut DesktopState),
    ) -> String {
        fs::write(folder.join(STATE_FILE), written).expect("write");
        let before = load_state(folder);
        let mut now = before.clone();
        change(&mut now);
        store_changes(folder, &before, &now).expect("store");
        fs::read_to_string(folder.join(STATE_FILE)).expect("read")
    }

    fn customised(state: &mut DesktopState) -> &mut Customisation {
        state.customisations.entry("Test".to_owned()).or_default()
    }

    fn put_line_below(state: &mut DesktopState) {
        customised(state).set_line_below(DashboardTab::Sound, true);
    }

    fn hide_lfe(state: &mut DesktopState) {
        customised(state).hidden.insert("item.lfe".to_owned());
    }

    /// A part a newer version stores in another form was gone with the next change for that
    /// receiver model.
    #[test]
    fn an_unreadable_part_survives_a_change_of_another_part() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let written = "[customisations.Test]\nhidden = 5\norder = \"future\"\n";
        let stored = stored_after(folder.path(), written, put_line_below);
        assert!(stored.contains("hidden = 5"), "{stored}");
        assert!(stored.contains("order = \"future\""), "{stored}");
        let customisation = &load_state(folder.path()).customisations["Test"];
        assert!(customisation.line_below(DashboardTab::Sound));

        let stored = stored_after(folder.path(), &stored, hide_lfe);
        assert!(!stored.contains("hidden = 5"), "changed now: {stored}");
        assert!(stored.contains("order = \"future\""), "{stored}");
        let customisation = &load_state(folder.path()).customisations["Test"];
        assert!(customisation.hidden.contains("item.lfe"));
    }

    #[test]
    fn a_reset_removes_the_readable_parts_only() {
        let reset = |state: &mut DesktopState| {
            state.customisations.remove("Test");
        };
        let folder = tempfile::tempdir().expect("temporary folder");
        let written = "[customisations.Test]
hidden = 5
order = \"future\"
collected = [\"item.lfe\"]
lines_below = [\"tab.sound\"]
";
        let stored = stored_after(folder.path(), written, reset);
        assert!(stored.contains("hidden = 5"), "{stored}");
        assert!(stored.contains("order = \"future\""), "{stored}");
        assert!(!stored.contains("collected"), "{stored}");
        assert!(!stored.contains("lines_below"), "{stored}");
        assert_eq!(
            load_state(folder.path()).customisations["Test"],
            Customisation::default()
        );

        let written = "[customisations.Test]\nhidden = [\"item.lfe\"]\n";
        let stored = stored_after(folder.path(), written, reset);
        assert!(!stored.contains("Test"), "{stored}");
    }

    /// The window saved last replaced what another one had changed for the same receiver model.
    #[test]
    fn two_windows_changing_different_parts_of_a_model_both_keep_theirs() {
        const WITHOUT: &str = "language = \"German\"\n";
        const STORED: &str = "[customisations.Test]\ncollected = [\"item.bass\"]\n";
        for written in [WITHOUT, STORED] {
            let orders: [[fn(&mut DesktopState); 2]; 2] =
                [[hide_lfe, put_line_below], [put_line_below, hide_lfe]];
            for [first, second] in orders {
                let state = saved_by_two_windows(written, first, second);
                let customisation = &state.customisations["Test"];
                assert!(customisation.hidden.contains("item.lfe"), "{written}");
                assert!(customisation.line_below(DashboardTab::Sound), "{written}");
                assert_eq!(customisation.collected.is_some(), written == STORED);
            }
        }
    }

    #[test]
    fn a_model_reset_in_one_window_does_not_return_from_another() {
        const STORED: &str = "[customisations.Test]
hidden = [\"item.lfe\"]
collected = [\"item.bass\"]
";
        let reset = |state: &mut DesktopState| {
            state.customisations.remove("Test");
        };
        let state = saved_by_two_windows(STORED, reset, put_line_below);
        let mut expected = Customisation::default();
        expected.set_line_below(DashboardTab::Sound, true);
        assert_eq!(state.customisations["Test"], expected);
    }

    /// Keys stored under an old name are renamed when they load. A part the user does not change
    /// keeps the old ones in the file, so every later load has to rename them again; a changed
    /// part is written with the new names alone.
    #[test]
    fn old_names_in_an_unchanged_part_are_renamed_on_every_load() {
        let folder = tempfile::tempdir().expect("temporary folder");
        let written = "[customisations.Test]\nhidden = [\"item.playback\"]\n";
        let stored = stored_after(folder.path(), written, put_line_below);
        let hidden = |folder: &Path| load_state(folder).customisations["Test"].hidden.clone();
        let renamed = BTreeSet::from(["section.playback".to_owned()]);
        assert_eq!(hidden(folder.path()), renamed);

        let stored = stored_after(folder.path(), &stored, hide_lfe);
        assert!(!stored.contains("item.playback"), "{stored}");
        let mut with_lfe = renamed;
        with_lfe.insert("item.lfe".to_owned());
        assert_eq!(hidden(folder.path()), with_lfe);
    }
}
