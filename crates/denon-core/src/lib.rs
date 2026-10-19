mod configuration;
mod error;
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
pub use error::Error;
#[cfg(feature = "test-support")]
pub use simulator::{SimulatedReceiver, SimulatorProfile};
