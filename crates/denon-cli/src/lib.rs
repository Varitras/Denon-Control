pub mod arguments;
pub mod connector;
pub mod execute;
pub mod logging;
pub mod output;
pub mod paths;
pub mod settings;
pub mod setup_guard;
pub mod translate;
pub mod watch;

use std::future::Future;
use std::io::{self, Write};
use std::path::PathBuf;

use denon_core::{Configuration, DeviceConfiguration};
use thiserror::Error;

use crate::arguments::{ALL_DEVICES, Action, Cli};
use crate::connector::Connector;
use crate::output::{DeviceLine, DevicesReport};
use crate::paths::Paths;
use crate::settings::Selection;
use crate::setup_guard::Answers;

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
    /// The more severe of two outcomes, by exit code.
    pub fn max_by_code(self, other: Self) -> Self {
        if other.code() > self.code() {
            other
        } else {
            self
        }
    }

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
            denon_core::Error::Connection(_)
            | denon_core::Error::HeosConnection(_)
            | denon_core::Error::Shutdown => Self::Unreachable(message),
            denon_core::Error::Configuration(_) => Self::Configuration(message),
            denon_core::Error::QuietLimit(refusal) => translate::quiet_refusal(refusal),
            _ => Self::Refused(message),
        }
    }
}

pub struct Environment {
    pub paths: Paths,
    pub connector: Connector,
    pub answers: Answers,
}

pub async fn run(
    cli: Cli,
    mut environment: Environment,
    stop: impl Future<Output = ()>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Outcome {
    let mut stdout = output::Printable(stdout);
    let mut stderr = output::Printable(stderr);
    match execute(&cli, &mut environment, stop, &mut stdout, &mut stderr).await {
        Ok(outcome) => outcome,
        Err(error) => {
            // A closed stderr leaves nowhere to report to; the exit code still tells.
            let _ = writeln!(stderr, "error: {error}");
            error.outcome()
        }
    }
}

async fn execute(
    cli: &Cli,
    environment: &mut Environment,
    stop: impl Future<Output = ()>,
    stdout: &mut impl Write,
    stderr: &mut impl Write,
) -> Result<Outcome, CliError> {
    let connector = &environment.connector;
    match &cli.action {
        Action::Discover { host } => {
            execute::discover(connector, host.as_deref(), cli.json, stdout).await?;
        }
        Action::Devices => {
            let (configuration_path, configuration, _) = configured(cli, environment)?;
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
        Action::Status => {
            let (_, _, selection) = configured(cli, environment)?;
            return execute::status(connector, selection, cli.json, stdout, stderr).await;
        }
        Action::Watch { unrecognised } => {
            let (_, _, selection) = configured(cli, environment)?;
            return watch::run(connector, selection, *unrecognised, cli.json, stop, stdout).await;
        }
        Action::Read(action) => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            let answers = &mut environment.answers;
            execute::read(
                connector, &device, action, answers, cli.json, stdout, stderr,
            )
            .await?;
        }
        Action::Power { .. }
        | Action::SystemPower { .. }
        | Action::Volume { .. }
        | Action::Mute { .. }
        | Action::Source { .. }
        | Action::SoundMode { .. }
        | Action::Tone { .. }
        | Action::Bass { .. }
        | Action::Treble { .. }
        | Action::Subwoofer { .. }
        | Action::SubwooferMode { .. }
        | Action::Dirac { .. }
        | Action::Quick { .. }
        | Action::Sleep { .. } => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            let request = translate::translate(&cli.action)?;
            execute::command(connector, &device, request, cli.json, stdout).await?;
        }
        Action::Play { item: Some(item) } => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            execute::play_library(connector, &device, item, cli.json, stdout).await?;
        }
        Action::Search {
            source,
            text,
            criterion,
        } => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            execute::search(
                connector,
                &device,
                source,
                text,
                criterion.as_deref(),
                cli.json,
                stdout,
            )
            .await?;
        }
        Action::Queue { action } => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            execute::queue(connector, &device, action.as_ref(), cli.json, stdout).await?;
        }
        Action::Favourite(action) => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            execute::favourite(connector, &device, action, cli.json, stdout).await?;
        }
        Action::Play { item: None }
        | Action::Pause
        | Action::Stop
        | Action::Next
        | Action::Previous
        | Action::Repeat { .. }
        | Action::Shuffle { .. } => {
            let (_, _, selection) = configured(cli, environment)?;
            let device = single_device(selection)?;
            let command = translate::playback_command(&cli.action)
                .expect("every playback action has a playback command");
            execute::playback(connector, &device, command, cli.json, stdout).await?;
        }
    }
    Ok(Outcome::Success)
}

/// The configuration file, its devices and the `--device` selection; every action except
/// `discover` needs them.
fn configured(
    cli: &Cli,
    environment: &Environment,
) -> Result<(PathBuf, Configuration, Selection), CliError> {
    let configuration_path = environment.paths.configuration(cli.config.as_deref());
    let configuration = settings::load(&configuration_path)?;
    let selection = settings::select(&configuration, cli.device.as_deref())?;
    Ok((configuration_path, configuration, selection))
}

fn single_device(selection: Selection) -> Result<DeviceConfiguration, CliError> {
    match selection {
        Selection::One(device) => Ok(device),
        Selection::All(_) => Err(CliError::Usage(format!(
            "`--device {ALL_DEVICES}` only applies to status and watch; name one device"
        ))),
    }
}
