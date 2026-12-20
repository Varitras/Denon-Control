//! `denon watch`: every selected receiver's events as one stream until the stop future ends it.

use std::future::Future;
use std::io::{self, Write};

use denon_core::{Event, ReceiverHandle, Startup};
use jiff::ZonedDateTime;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::connector::Connector;
use crate::output::{StatusReport, WatchLine, describe_event};
use crate::settings::Selection;
use crate::{CliError, Outcome};

/// What one device's forwarder hands to the merged stream.
enum Delivery {
    Event(Event),
    Lagged(u64),
}

/// Starts at once instead of waiting for the receiver, so connection events show up in the
/// stream. Every handle is shut down before returning, whether the stream ended by `stop` or
/// by a failed write.
pub async fn run(
    connector: &Connector,
    selection: Selection,
    show_unrecognised: bool,
    json: bool,
    stop: impl Future<Output = ()>,
    stdout: &mut impl Write,
) -> Result<Outcome, CliError> {
    let devices = match selection {
        Selection::One(device) => vec![device],
        Selection::All(devices) => devices,
    };
    let show_device = devices.len() > 1;
    let (sender, mut deliveries) = mpsc::unbounded_channel::<(usize, Delivery)>();
    let mut handles: Vec<ReceiverHandle> = Vec::new();
    let mut forwarders: Vec<JoinHandle<()>> = Vec::new();
    for (position, device) in devices.iter().enumerate() {
        let handle = connector.spawn(device, Startup::Full);
        // No await between spawn and subscribe: on the current-thread runtime the actor cannot
        // run in between, so the first `connecting` event is not missed.
        forwarders.push(tokio::spawn(forward(
            position,
            handle.subscribe(),
            sender.clone(),
        )));
        handles.push(handle);
    }
    drop(sender);

    tokio::pin!(stop);
    let result = loop {
        tokio::select! {
            () = &mut stop => break Ok(()),
            delivery = deliveries.recv() => {
                let Some((position, delivery)) = delivery else { break Ok(()) };
                let name = &devices[position].name;
                let lines = match delivery {
                    Delivery::Event(event) => describe_event(&event, show_unrecognised).into_iter().collect(),
                    Delivery::Lagged(skipped) => lagged_lines(skipped, name, &handles[position]),
                };
                if let Err(error) = write_lines(lines, name, json, show_device, stdout) {
                    break error_outcome(error);
                }
            }
        }
    };

    for forwarder in &forwarders {
        forwarder.abort();
    }
    for handle in handles {
        handle.shutdown().await;
    }
    result.map(|()| Outcome::Success)
}

/// The note, then the device's current state: what the skipped events changed is read from the
/// snapshot instead of being replayed.
fn lagged_lines(skipped: u64, device: &str, handle: &ReceiverHandle) -> Vec<WatchLine> {
    let snapshot = handle.snapshot();
    let report = StatusReport::from_snapshot(device, &snapshot);
    let connection = describe_event(&Event::Connection(snapshot.connection), false);
    let mut lines = vec![WatchLine::lagged(skipped)];
    lines.extend(connection);
    lines.push(WatchLine::state(&report));
    lines
}

fn write_lines(
    lines: Vec<WatchLine>,
    device: &str,
    json: bool,
    show_device: bool,
    stdout: &mut impl Write,
) -> io::Result<()> {
    for line in lines {
        line.stamped(device, &ZonedDateTime::now())
            .write(stdout, json, show_device)?;
    }
    Ok(())
}

/// A closed pipe (`denon watch | head`) is the reader saying it has enough, not a failure.
fn error_outcome(error: io::Error) -> Result<(), CliError> {
    if error.kind() == io::ErrorKind::BrokenPipe {
        return Ok(());
    }
    Err(CliError::from(error))
}

async fn forward(
    position: usize,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    sender: mpsc::UnboundedSender<(usize, Delivery)>,
) {
    loop {
        let delivery = match events.recv().await {
            Ok(event) => Delivery::Event(event),
            Err(RecvError::Lagged(skipped)) => Delivery::Lagged(skipped),
            Err(RecvError::Closed) => return,
        };
        if sender.send((position, delivery)).is_err() {
            return;
        }
    }
}
