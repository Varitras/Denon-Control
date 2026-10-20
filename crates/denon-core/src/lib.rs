mod configuration;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the receiver actor that drives the machine is not built yet"
    )
)]
mod connection;
mod error;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the receiver actor that drains the queue is not built yet"
    )
)]
mod queue;
#[cfg(feature = "test-support")]
mod simulator;
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "the receiver connection that uses the link is not built yet"
    )
)]
mod telnet_io;

pub use configuration::{Configuration, DeviceConfiguration};
pub use connection::ConnectionState;
pub use error::Error;
#[cfg(feature = "test-support")]
pub use simulator::{SimulatedReceiver, SimulatorProfile};
