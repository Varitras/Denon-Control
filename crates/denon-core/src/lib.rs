mod actor;
mod auxiliary;
mod configuration;
mod connection;
mod error;
mod heos_link;
mod http;
mod queue;
#[cfg(feature = "test-support")]
mod simulator;
mod telnet_io;

#[cfg(feature = "test-support")]
pub use actor::DevicePorts;
pub use actor::{Confirmation, EVENT_CHANNEL_CAPACITY, Event, Receiver, ReceiverHandle, Snapshot};
pub use configuration::{Configuration, DeviceConfiguration};
pub use connection::ConnectionState;
pub use error::Error;
#[cfg(feature = "test-support")]
pub use simulator::{SimulatedReceiver, SimulatorProfile};
