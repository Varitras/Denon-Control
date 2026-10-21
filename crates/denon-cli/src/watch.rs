//! `denon watch`: every selected receiver's events as one stream until the stop future ends it.

use std::future::Future;
use std::io::Write;

use chrono::Local;
use denon_core::{Event, ReceiverHandle, Startup};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::connector::Connector;
use crate::output::{WatchLine, describe_event};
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
    let (sender, mut deliveries) = mpsc::unbounded_channel::<(String, Delivery)>();
    let mut handles: Vec<ReceiverHandle> = Vec::new();
    let mut forwarders: Vec<JoinHandle<()>> = Vec::new();
    for device in &devices {
        let handle = connector.spawn(device, Startup::Full);
        forwarders.push(tokio::spawn(forward(
            device.name.clone(),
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
                let Some((device, delivery)) = delivery else { break Ok(()) };
                let line = match delivery {
                    Delivery::Event(event) => describe_event(&event, show_unrecognised),
                    Delivery::Lagged(skipped) => Some(WatchLine::lagged(skipped)),
                };
                let Some(line) = line else { continue };
                if let Err(error) = line.stamped(&device, Local::now()).write(stdout, json, show_device) {
                    break Err(CliError::from(error));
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

async fn forward(
    device: String,
    mut events: tokio::sync::broadcast::Receiver<Event>,
    sender: mpsc::UnboundedSender<(String, Delivery)>,
) {
    loop {
        let delivery = match events.recv().await {
            Ok(event) => Delivery::Event(event),
            Err(RecvError::Lagged(skipped)) => Delivery::Lagged(skipped),
            Err(RecvError::Closed) => return,
        };
        if sender.send((device.clone(), delivery)).is_err() {
            return;
        }
    }
}
