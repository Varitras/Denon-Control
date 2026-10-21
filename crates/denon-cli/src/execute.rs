//! One-shot execution of receiver commands.

use std::io::Write;

use denon_core::{Command, DeviceConfiguration, Startup};

use crate::CliError;
use crate::connector::Connector;
use crate::output::{self, CommandResult};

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
