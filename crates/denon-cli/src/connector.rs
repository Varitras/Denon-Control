//! Opens receiver connections; the only place that decides which ports a device is reached on.

#[cfg(feature = "test-support")]
use std::collections::BTreeMap;
use std::time::Duration;

#[cfg(feature = "test-support")]
use denon_core::DevicePorts;
use denon_core::{ConnectionState, DeviceConfiguration, Event, Receiver, ReceiverHandle, Startup};
use tokio::sync::broadcast::error::RecvError;

use crate::CliError;

/// How long a run waits for the receiver to come online before it reports it unreachable.
pub const ONLINE_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub struct Connector {
    /// Simulator ports by device name; real devices use the fixed ports of the core.
    #[cfg(feature = "test-support")]
    ports: BTreeMap<String, DevicePorts>,
}

impl Connector {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(feature = "test-support")]
    pub fn with_ports(ports: BTreeMap<String, DevicePorts>) -> Self {
        Self { ports }
    }

    pub fn spawn(&self, device: &DeviceConfiguration, startup: Startup) -> ReceiverHandle {
        #[cfg(feature = "test-support")]
        if let Some(ports) = self.ports.get(&device.name) {
            return Receiver::spawn_with_ports_and_startup(device.clone(), *ports, startup);
        }
        Receiver::spawn_with(device.clone(), startup)
    }

    /// The core reconnects forever, so the deadline lives here: past it the handle is shut
    /// down and the device reported unreachable.
    pub async fn connect(
        &self,
        device: &DeviceConfiguration,
        startup: Startup,
    ) -> Result<ReceiverHandle, CliError> {
        let handle = self.spawn(device, startup);
        let waiting = wait_until_online(&handle);
        if tokio::time::timeout(ONLINE_DEADLINE, waiting).await.is_ok() {
            return Ok(handle);
        }
        handle.shutdown().await;
        Err(CliError::Unreachable(format!(
            "{} ({}) not reachable within {} s",
            device.name,
            device.host,
            ONLINE_DEADLINE.as_secs()
        )))
    }
}

async fn wait_until_online(handle: &ReceiverHandle) {
    // Subscribing before the first look at the snapshot leaves no gap in which the
    // transition to online could go unseen.
    let mut events = handle.subscribe();
    loop {
        if handle.snapshot().connection == ConnectionState::Online {
            return;
        }
        match events.recv().await {
            Ok(Event::Connection(ConnectionState::Online)) => return,
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => std::future::pending().await,
        }
    }
}
