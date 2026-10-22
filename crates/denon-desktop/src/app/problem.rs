//! Why the app could not start, and what the message window says about it.

use std::io;

use denon_core::files::{CONFIGURATION_EXAMPLE, ConfigurationLoadError};

use crate::text::Text;
use crate::ui::problem::ProblemMessage;

const DEVICE_SEPARATOR: &str = ", ";

#[derive(Debug)]
pub enum StartupProblem {
    FolderUnknown(io::Error),
    /// The bridge could not start connections for these configured devices.
    DevicesNotStarted(Vec<String>),
    Configuration(ConfigurationLoadError),
}

impl StartupProblem {
    pub fn message(&self) -> ProblemMessage {
        match self {
            Self::FolderUnknown(error) => ProblemMessage {
                headline: Text::ProgramFolderUnknown,
                subject: None,
                detail: Some(error.to_string()),
                example: None,
            },
            Self::DevicesNotStarted(names) => ProblemMessage {
                headline: Text::DevicesNotStarted,
                subject: None,
                detail: Some(names.join(DEVICE_SEPARATOR)),
                example: None,
            },
            Self::Configuration(error) => configuration_message(error),
        }
    }
}

fn configuration_message(error: &ConfigurationLoadError) -> ProblemMessage {
    let (headline, path, detail) = match error {
        ConfigurationLoadError::Missing { path } => (Text::ConfigurationMissing, path, None),
        ConfigurationLoadError::Unreadable { path, error } => {
            (Text::ConfigurationUnreadable, path, Some(error.to_string()))
        }
        ConfigurationLoadError::Invalid { path, error } => {
            (Text::ConfigurationInvalid, path, Some(error.to_string()))
        }
    };
    ProblemMessage {
        headline,
        subject: Some(path.display().to_string()),
        detail,
        example: Some(CONFIGURATION_EXAMPLE),
    }
}
