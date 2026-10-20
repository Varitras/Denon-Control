mod actor;
mod auxiliary;
mod configuration;
mod connection;
mod devices;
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
/// Applications depend on denon-core only, so every protocol type of the public surface
/// (commands, events, the snapshot's state and the auxiliary reads) is re-exported here.
pub use denon_protocol::{
    AudioState, Capabilities, Changed, Channel, ChannelCell, ChannelLevel, ChannelPresence,
    Command, DeviceIdentifier, DiracChannel, DiracSlot, DiracSlotState, DynamicCompression,
    DynamicVolumeLevel, HeosPlayer, Identity, KnownChannel, KnownDynamicCompression,
    KnownDynamicVolumeLevel, KnownMultEqMode, KnownSoundMode, KnownSource, MultEqMode, NowPlaying,
    ProtocolError, QueryTarget, ReceiverState, SignalState, SleepTimer, SoundMode, Source,
    SourceInfo, SpeakerMap, UNRECOGNISED_LINE_CAPACITY, Volume, VolumeDisplay, XmlElement, Zone,
    ZoneState,
};
pub use devices::{Devices, discover_via_heos};
pub use error::Error;
pub use heos_link::HEOS_PORT;
#[cfg(feature = "test-support")]
pub use simulator::{SimulatedReceiver, SimulatorProfile};
