//! Why the app could not start. The reason goes to the log where it happens; the window only
//! says what the user can do.

use crate::text::Text;
use crate::ui::problem::ProblemView;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupProblem {
    /// Without the program's folder there is nowhere to read or write settings.
    FolderUnknown,
    /// `config.toml` cannot be read or is invalid, or the connection of a configured device
    /// could not be started; an unreachable receiver is retried in its tab instead.
    SettingsUnusable,
}

impl StartupProblem {
    pub fn view(self, notice: Option<Text>) -> ProblemView {
        match self {
            Self::FolderUnknown => ProblemView {
                headline: Text::ProgramFolderUnknown,
                offers_setup: false,
                notice,
            },
            Self::SettingsUnusable => ProblemView {
                headline: Text::SettingsUnreadable,
                offers_setup: true,
                notice,
            },
        }
    }
}
