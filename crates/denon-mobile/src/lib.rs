//! The receiver core for the Android app: a small interface that hands Kotlin finished values and
//! takes tasks. Rust knows the receiver and what a value means, Kotlin knows texts and looks; no
//! word of the receiver's protocol has to be understood over there.
//!
//! `Session` is the way in: `open` connects to a saved receiver and reports every change to a
//! `ReceiverListener` as a whole `ReceiverView`; the other calls give tasks. What only happens and
//! leaves no value, music that HEOS stopped, goes to a `PlaybackFailureListener`.

#[cfg(target_os = "android")]
mod android;
mod channel_levels;
mod channels;
mod commands;
mod covers;
mod devices;
mod equalizer;
mod history;
mod music;
mod network;
mod outcome;
mod playback_failures;
mod progress;
mod queue;
mod reports;
mod seek;
mod session;
mod settings;
mod source;
#[cfg(test)]
mod test_bench;
mod types;
mod view;
mod volume;

pub use channel_levels::ChannelLevelView;
pub use commands::{
    LevelControl, PlaybackTask, RemoteKey, absolute_volume, minimum_volume, quiet_limit,
};
pub use covers::CoverError;
pub use devices::{Device, DeviceError, FoundDevice, FoundStatus};
pub use equalizer::{CurvesState, EqualizerCurveView, EqualizerSpeakerChoice, EqualizerView};
pub use music::{
    MusicError, MusicItem, MusicKey, MusicKind, MusicPage, MusicSearchKind, MusicSection,
    MusicService, MusicStep, PlayHow,
};
#[cfg(feature = "test-support")]
pub use network::SimulatedNetwork;
pub use outcome::{CommandOutcome, RefusalReason};
pub use playback_failures::PlaybackFailureListener;
pub use queue::QueueEdit;
pub use reports::ReceiverListener;
pub use session::Session;
pub use settings::{
    SettingChange, SettingId, SettingOption, SettingUnit, SettingValue, SettingView,
};
pub use source::{SourceKind, is_sound_only, source_kind};
pub use types::*;

uniffi::setup_scaffolding!();
