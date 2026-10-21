//! One-shot execution of receiver commands.

use std::io::Write;

use denon_core::{Command, DeviceConfiguration, ReceiverHandle, Startup};
use tokio::task::JoinSet;

use crate::arguments::ReadAction;
use crate::connector::Connector;
use crate::output::{self, CommandResult, SnapshotReport, StatusReport};
use crate::settings::Selection;
use crate::{CliError, Outcome};

/// Sends `commands` one after the other and stops at the first failure. The confirmed ones are
/// reported before the failure is returned.
pub async fn command(
    connector: &Connector,
    device: &DeviceConfiguration,
    commands: Vec<Command>,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let handle = connector.connect(device, Startup::Commands).await?;
    let mut results = Vec::new();
    let mut failure = None;
    for command in commands {
        match handle.send(command.clone()).await {
            Ok(confirmation) => {
                results.push(CommandResult::new(&device.name, &command, confirmation));
            }
            Err(error) => {
                failure = Some(error);
                break;
            }
        }
    }
    handle.shutdown().await;
    let written = output::write_command_results(stdout, &results, json);
    if let Some(error) = failure {
        return Err(error.into());
    }
    Ok(written?)
}

/// Connects every selected device at once, so the run waits one deadline for all of them. A
/// device that does not come online is reported as unreachable instead of failing the run;
/// the outcome is the most severe one among the devices.
pub async fn status(
    connector: &Connector,
    selection: Selection,
    json: bool,
    stdout: &mut impl Write,
) -> Result<Outcome, CliError> {
    let devices = match selection {
        Selection::One(device) => vec![device],
        Selection::All(devices) => devices,
    };
    let mut tasks = JoinSet::new();
    for (position, device) in devices.into_iter().enumerate() {
        let connector = connector.clone();
        tasks.spawn(async move { (position, status_of(&connector, &device).await) });
    }
    let mut results = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        let result =
            joined.map_err(|error| CliError::Refused(format!("status task failed: {error}")))?;
        results.push(result);
    }
    results.sort_by_key(|(position, _)| *position);
    let outcome = results
        .iter()
        .map(|(_, (_, outcome))| *outcome)
        .max_by_key(|outcome| outcome.code())
        .unwrap_or(Outcome::Success);
    let reports: Vec<StatusReport> = results.into_iter().map(|(_, (report, _))| report).collect();
    output::write_status(stdout, &reports, json)?;
    Ok(outcome)
}

async fn status_of(connector: &Connector, device: &DeviceConfiguration) -> (StatusReport, Outcome) {
    match connector.connect(device, Startup::Full).await {
        Ok(handle) => {
            let snapshot = handle.snapshot();
            handle.shutdown().await;
            (
                StatusReport::from_snapshot(&device.name, &snapshot),
                Outcome::Success,
            )
        }
        Err(error) => (StatusReport::unreachable(&device.name), error.outcome()),
    }
}

pub async fn read(
    connector: &Connector,
    device: &DeviceConfiguration,
    action: &ReadAction,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let startup = match action {
        ReadAction::Snapshot => Startup::Full,
        _ => Startup::Commands,
    };
    let handle = connector.connect(device, startup).await?;
    let result = read_from(&handle, device, action, json, stdout).await;
    handle.shutdown().await;
    result
}

async fn read_from(
    handle: &ReceiverHandle,
    device: &DeviceConfiguration,
    action: &ReadAction,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    match action {
        ReadAction::Setup { area, kind } => {
            let page = handle.read_setup(area, *kind).await?;
            output::write_xml_tree(stdout, &page, json)?;
        }
        ReadAction::DiracSlots => {
            let slots = handle.read_dirac_slots().await?;
            output::write_dirac_slots(stdout, &slots, json)?;
        }
        ReadAction::AppCommand { commands } => {
            let names: Vec<&str> = commands.iter().map(String::as_str).collect();
            let answers = handle.read_app_command(&names).await?;
            output::write_xml_trees(stdout, &answers, json)?;
        }
        ReadAction::NowPlaying => {
            let playing = handle.read_now_playing().await?;
            output::write_now_playing(stdout, playing.as_ref(), json)?;
        }
        ReadAction::SpeakerMap => {
            let map = handle.read_speaker_map().await?;
            output::write_speaker_map(stdout, &map, json)?;
        }
        ReadAction::Snapshot => {
            let report = SnapshotReport::from_snapshot(&device.name, &handle.snapshot());
            report.write(stdout, json)?;
        }
    }
    Ok(())
}

pub async fn discover(
    connector: &Connector,
    host: &str,
    json: bool,
    stdout: &mut impl Write,
) -> Result<(), CliError> {
    let players = connector.discover(host).await?;
    Ok(output::write_players(stdout, &players, json)?)
}
