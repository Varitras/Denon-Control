//! Opens receiver connections; the only place that decides which ports a device is reached on.

#[cfg(feature = "test-support")]
use std::collections::BTreeMap;
#[cfg(feature = "test-support")]
use std::net::SocketAddr;
use std::time::Duration;

#[cfg(feature = "test-support")]
use denon_core::DevicePorts;
use denon_core::{
    ConnectionState, DeviceConfiguration, Event, FoundReceiver, HeosPlayer, Receiver,
    ReceiverHandle, Startup,
};
use tokio::sync::broadcast::error::RecvError;

use crate::CliError;

/// How long a run waits for the receiver to come online before it reports it unreachable.
pub const ONLINE_DEADLINE: Duration = Duration::from_secs(10);

#[derive(Debug, Default, Clone)]
pub struct Connector {
    /// Simulator ports by device name; real devices use the fixed ports of the core.
    #[cfg(feature = "test-support")]
    ports: BTreeMap<String, DevicePorts>,
    /// `discover` starts from a bare host, not a configured device, so its simulator port
    /// cannot come from `ports`.
    #[cfg(feature = "test-support")]
    heos_port: Option<u16>,
    #[cfg(feature = "test-support")]
    ssdp: Option<SsdpTarget>,
}

/// Where the simulator answers the network search, standing in for the multicast group.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone)]
struct SsdpTarget {
    address: SocketAddr,
    ports: DevicePorts,
    wait: Duration,
}

impl Connector {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(feature = "test-support")]
    pub fn with_ports(ports: BTreeMap<String, DevicePorts>) -> Self {
        Self {
            ports,
            heos_port: None,
            ssdp: None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with_heos_port(mut self, port: u16) -> Self {
        self.heos_port = Some(port);
        self
    }

    #[cfg(feature = "test-support")]
    pub fn with_ssdp(mut self, address: SocketAddr, ports: DevicePorts, wait: Duration) -> Self {
        self.ssdp = Some(SsdpTarget {
            address,
            ports,
            wait,
        });
        self
    }

    pub fn spawn(&self, device: &DeviceConfiguration, startup: Startup) -> ReceiverHandle {
        #[cfg(feature = "test-support")]
        if let Some(ports) = self.ports.get(&device.name) {
            return Receiver::spawn_with_ports_and_startup(device.clone(), *ports, startup);
        }
        Receiver::spawn_with(device.clone(), startup)
    }

    pub async fn discover(&self, host: &str) -> Result<Vec<HeosPlayer>, CliError> {
        #[cfg(feature = "test-support")]
        if let Some(port) = self.heos_port {
            return Ok(denon_core::discover_via_heos_with_port(host, port).await?);
        }
        Ok(denon_core::discover_via_heos(host).await?)
    }

    /// Searches the local network for receivers; no answers give an empty list.
    pub async fn search(&self) -> Vec<FoundReceiver> {
        #[cfg(feature = "test-support")]
        if let Some(target) = &self.ssdp {
            return denon_core::discover_receivers_with(target.address, target.ports, target.wait)
                .await;
        }
        denon_core::discover_receivers().await
    }

    /// Whether the Web Control of `device` has the pages of all setup values; over HTTP alone.
    pub async fn setup_overview_offered(
        &self,
        device: &DeviceConfiguration,
    ) -> Result<bool, CliError> {
        #[cfg(feature = "test-support")]
        if let Some(ports) = self.ports.get(&device.name) {
            return Ok(denon_core::setup_overview_offered_with_ports(device, *ports).await?);
        }
        Ok(denon_core::setup_overview_offered(device).await?)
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
