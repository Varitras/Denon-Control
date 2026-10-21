pub mod arguments;
pub mod connector;
pub mod execute;
pub mod logging;
pub mod output;
pub mod paths;
pub mod settings;
pub mod translate;

use std::future::Future;
use std::io::{self, Write};

use thiserror::Error;

use crate::arguments::{ALL_DEVICES, Action, ActionKind, Cli};
use crate::connector::Connector;
use crate::output::{DeviceLine, DevicesReport};
use crate::paths::Paths;
use crate::settings::Selection;

const COMMAND_NOT_AVAILABLE: &str = "command not available yet";
const EXIT_SUCCESS: u8 = 0;
const EXIT_REFUSED: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_UNREACHABLE: u8 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Success,
    /// The receiver or the core did not accept or confirm the request.
    Refused,
    /// Usage or configuration error.
    Usage,
    Unreachable,
}

impl Outcome {
    pub fn code(self) -> u8 {
        match self {
            Self::Success => EXIT_SUCCESS,
            Self::Refused => EXIT_REFUSED,
            Self::Usage => EXIT_USAGE,
            Self::Unreachable => EXIT_UNREACHABLE,
        }
    }
}

#[derive(Debug, Error)]
pub enum CliError {
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Configuration(String),
    #[error("{0}")]
    Refused(String),
    #[error("{0}")]
    Unreachable(String),
}

impl CliError {
    pub fn outcome(&self) -> Outcome {
        match self {
            Self::Usage(_) | Self::Configuration(_) => Outcome::Usage,
            Self::Refused(_) => Outcome::Refused,
            Self::Unreachable(_) => Outcome::Unreachable,
        }
    }
}

impl From<io::Error> for CliError {
    fn from(error: io::Error) -> Self {
        Self::Refused(format!("cannot write output: {error}"))
    }
}

/// Whatever the receiver or the core declined is `Refused`; a lost connection is `Unreachable`.
impl From<denon_core::Error> for CliError {
    fn from(error: denon_core::Error) -> Self {
        let message = error.to_string();
        match error {
            denon_core::Error::Connection(_) | denon_core::Error::Shutdown => {
                Self::Unreachable(message)
            }
            denon_core::Error::Configuration(_) => Self::Configuration(message),
            _ => Self::Refused(message),
        }
    }
}

pub struct Environment {
    pub paths: Paths,
    pub connector: Connector,
}

pub async fn run(
    cli: Cli,
    environment: Environment,
    _stop: impl Future<Output = ()>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Outcome {
    match execute(&cli, &environment, stdout).await {
        Ok(()) => Outcome::Success,
        Err(error) => {
            // A closed stderr leaves nowhere to report to; the exit code still tells.
            let _ = writeln!(stderr, "error: {error}");
            error.outcome()
        }
    }
}

async fn execute(
    cli: &Cli,
    environment: &Environment,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let configuration_path = environment.paths.configuration(cli.config.as_deref());
    let configuration = settings::load(&configuration_path)?;
    match &cli.action {
        Action::Devices => {
            let report = DevicesReport {
                configuration: configuration_path.display().to_string(),
                devices: configuration
                    .devices
                    .iter()
                    .map(|device| DeviceLine {
                        name: device.name.clone(),
                        host: device.host.clone(),
                    })
                    .collect(),
            };
            if cli.json {
                output::write_json(stdout, &report)?;
            } else {
                report.write_text(stdout)?;
            }
        }
        action if action.kind() == ActionKind::Command => {
            let device = match settings::select(&configuration, cli.device.as_deref())? {
                Selection::One(device) => device,
                Selection::All(_) => {
                    return Err(CliError::Usage(format!(
                        "`--device {ALL_DEVICES}` does not apply to commands; name one device"
                    )));
                }
            };
            let commands = translate::translate(&cli.action)?;
            execute::command(&environment.connector, &device, commands, cli.json, stdout).await?;
        }
        _ => return Err(CliError::Usage(COMMAND_NOT_AVAILABLE.to_owned())),
    }
    Ok(())
}
