use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::model::dashboard::DashboardTab;
use crate::text::Language;

pub const STATE_FILE: &str = "denon-desktop.state.toml";
/// Shown unless switched off: factory names keep the app's own labels anyway.
pub const RECEIVER_NAMES_BY_DEFAULT: bool = true;
const TEMPORARY_SUFFIX: &str = ".tmp";

/// Choices the window remembers between runs; the user's `config.toml` is never rewritten.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopState {
    pub language: Option<Language>,
    /// Whether zone and quick select names from the receiver are shown; `None` until chosen.
    pub receiver_names: Option<bool>,
    /// The dashboard tab shown last; `None` until one was chosen.
    pub dashboard_tab: Option<DashboardTab>,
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
    toml::from_str(&content).unwrap_or_else(|error| {
        tracing::warn!("ignoring invalid {}: {error}", path.display());
        DesktopState::default()
    })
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
        };
        save_state(folder.path(), &state).expect("save");
        assert_eq!(load_state(folder.path()), state);
        assert!(!folder.path().join("denon-desktop.state.toml.tmp").exists());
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
