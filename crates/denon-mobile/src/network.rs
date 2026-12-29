//! Where receivers are reached: at their fixed ports, or at a simulator's in tests.

use denon_core::{
    DeviceConfiguration, FoundReceiver, Receiver, ReceiverHandle, confirm_receiver,
    discover_receivers,
};

/// A simulated receiver's own ports.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone, Copy)]
pub struct SimulatedNetwork {
    pub ports: denon_core::DevicePorts,
    /// Where the search is sent instead of to the whole network.
    pub search_address: std::net::SocketAddr,
}

/// Shorter than on a real network: the simulator answers at once.
#[cfg(feature = "test-support")]
const SIMULATED_SEARCH_TIME: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Network {
    #[cfg(feature = "test-support")]
    pub simulated: Option<SimulatedNetwork>,
}

impl Network {
    /// Starts to connect; call it inside the runtime.
    pub fn connect(&self, device: DeviceConfiguration) -> ReceiverHandle {
        #[cfg(feature = "test-support")]
        if let Some(simulated) = &self.simulated {
            return Receiver::spawn_with_ports(device, simulated.ports);
        }
        Receiver::spawn(device)
    }

    pub async fn search(&self) -> Vec<FoundReceiver> {
        #[cfg(feature = "test-support")]
        if let Some(simulated) = &self.simulated {
            let address = simulated.search_address;
            let time = SIMULATED_SEARCH_TIME;
            return denon_core::discover_receivers_with(address, simulated.ports, time).await;
        }
        discover_receivers().await
    }

    pub async fn confirm(&self, host: &str) -> Option<FoundReceiver> {
        #[cfg(feature = "test-support")]
        if let Some(simulated) = &self.simulated {
            return denon_core::confirm_receiver_with(host, simulated.ports).await;
        }
        confirm_receiver(host).await
    }
}
