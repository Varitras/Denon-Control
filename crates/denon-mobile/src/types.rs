//! Everything the app shows, as plain values. Not known yet, switched off and "no signal" are three
//! different things in every one of them, so the app never has to guess which one it holds.

use crate::channel_levels::ChannelLevelView;
use crate::equalizer::EqualizerView;
use crate::settings::SettingView;
use crate::source::SourceKind;

/// A value the receiver names in its own words, for example `Dolby Atmos` or `4K60`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Reading {
    /// Not told: not read yet on this connection, or the receiver has no word for it.
    Unknown,
    /// The receiver says that nothing arrives (or, at an output, that nothing is sent).
    NoSignal,
    Value {
        text: String,
    },
}

impl Reading {
    pub(crate) fn value(text: impl Into<String>) -> Self {
        Self::Value { text: text.into() }
    }

    /// Whether a value is there, as opposed to unknown and no signal.
    pub(crate) fn is_value(&self) -> bool {
        matches!(self, Self::Value { .. })
    }
}

/// How the connection to the receiver stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Connection {
    /// Reaching the receiver. The other values are still those of the last connection, if any.
    Connecting,
    /// Connected; the values arrive one after the other within some seconds and are unknown until
    /// then. `ZoneView::takes_commands` tells when a zone can already be controlled.
    Reading,
    /// Everything can be controlled.
    Online,
    /// The receiver did not answer; the next try comes in `milliseconds`, counted from this report.
    /// The other values are still those of the last connection.
    Waiting { milliseconds: u64 },
    /// Not connected and not trying.
    Disconnected,
}

/// How the receiver's own display writes the volume. The app writes the big number the same way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum VolumeScale {
    /// 0 to 98, see `absolute_volume`.
    Absolute,
    /// Decibels, -80 to +18.
    Decibels,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ZoneId {
    Main,
    Zone2,
}

/// The whole state of one receiver at one moment. Every report replaces the one before.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ReceiverView {
    /// The number `Session::open` returned. Drop a report with a lower number than the last `open`.
    pub session: u64,
    pub connection: Connection,
    /// Every value was asked for on this connection, so one that is missing now is one the receiver
    /// does not tell. Comes some seconds after `Online`, and only while or after
    /// `Session::show_details(true)` is set.
    pub everything_read: bool,
    /// The receiver's model, for example `AVR-X3800H`; `None` until it was read.
    pub model: Option<String>,
    /// `None` until read: the same volume would be another number in the other scale.
    pub volume_scale: Option<VolumeScale>,
    pub main: ZoneView,
    /// `None` for a receiver without a second zone, and until the model is known.
    pub zone2: Option<ZoneView>,
    /// Every input the receiver has, in its own order. Which zone may choose which one stands in
    /// each entry.
    pub sources: Vec<SourceView>,
    pub sound: SoundView,
    /// What `Session::set_setting` changes, always in the same order. A setting the receiver does not
    /// have is missing, but only once it was asked for it.
    pub settings: Vec<SettingView>,
    /// The curves of the graphic EQ; `None` for a model that takes none, and until it is known.
    pub equalizer: Option<EqualizerView>,
    pub signal: SignalView,
    /// Whether the receiver's setup menu is on the TV; `None` until read, and while no key of the
    /// remote control is taken, see `Session::press_remote_key`.
    pub menu_open: Option<bool>,
    /// What the receiver's streaming module plays; `None` while the main zone plays another input.
    pub playing: Option<PlayingView>,
    pub headphones: Headphones,
    /// The last signal changes since the app started, newest first, 50 at most.
    pub history: Vec<HistoryEntry>,
    /// The main zone's quick select slots, `quick_select` also takes them for zone 2.
    pub quick_selects: Vec<QuickSelectView>,
    /// The TVs at the HDMI outputs; empty until they were read and when none is connected.
    pub televisions: Vec<TelevisionView>,
    /// Whether the model has Dirac Live; `false` until the model is known.
    pub has_dirac: bool,
}

/// One zone. Volumes are decibels, from `minimum_volume` up to `maximum`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ZoneView {
    /// `None` until read.
    pub power: Option<bool>,
    /// `None` until read.
    pub volume: Option<f32>,
    /// The loudest volume the zone takes: the limit set at the receiver, else what it can take at
    /// all. Above `quiet_limit` only with `Session::set_loud_allowed`.
    pub maximum: f32,
    /// What one `step_volume` changes: 0.5 dB in the main zone, 1 dB in zone 2. `set_volume` rounds
    /// to it.
    pub step: f32,
    /// `true` when the zone plays at a fixed level and takes no volume (zone 2 only); `None` until
    /// read.
    pub fixed_volume: Option<bool>,
    /// `None` until read.
    pub muted: Option<bool>,
    /// `None` until read.
    pub source: Option<SourceView>,
    pub sleep: SleepView,
    /// Whether power, volume, mute and source can be set now. That is so before `Online` is reached;
    /// everything else needs `Online`.
    pub takes_commands: bool,
    /// The quick select slot in use; `None` while there is none or it is not known.
    pub quick_select: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SleepView {
    Unknown,
    Off,
    /// What is left, as the receiver counts it.
    Minutes {
        minutes: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SourceView {
    /// What `select_source` takes; also the key to remember a source by.
    pub token: String,
    /// The name set at the receiver; the token when it tells none, as for the streaming module.
    pub name: String,
    pub kind: SourceKind,
    /// `false` for an input hidden at the receiver, and until that was read.
    pub used: bool,
    /// Zone 2 plays whatever the main zone plays. In `ReceiverView::sources` this marks the entry to
    /// choose that, whose name the app writes itself; in `ZoneView::source` name and kind are those
    /// of the main zone's source.
    pub follows_main_zone: bool,
    /// Whether the main zone can choose it; some models list inputs that take no command.
    pub main_zone_takes: bool,
    /// Whether zone 2 can choose it; it never plays the TV.
    pub zone2_takes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuickSelectView {
    /// From 1.
    pub slot: u8,
    /// The name set at the receiver; `None` for the factory name (the app writes its own) and until
    /// it was read.
    pub name: Option<String>,
}

/// The four groups of the receiver's sound modes, the buttons of its remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SoundCategory {
    Movie,
    Music,
    Game,
    Pure,
}

#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SoundView {
    /// The sound mode in the receiver's words; `None` until read.
    pub mode: Option<String>,
    /// `None` until read, and on models that do not tell it.
    pub category: Option<SoundCategory>,
    /// What the receiver offers for the present signal, in its order. A model without such a menu
    /// gets the modes every one takes, without a category.
    pub menu: Vec<SoundModeChoice>,
    pub room: RoomCorrection,
    /// Whether bass and treble count at all, `set_tone_control`; `None` until read.
    pub tone_control: Option<bool>,
    pub bass: LevelView,
    pub treble: LevelView,
    /// The first is subwoofer 1. Empty until read.
    pub subwoofers: Vec<LevelView>,
    /// The speakers playing now, the center among them and the subwoofers not.
    pub channels: Vec<ChannelLevelView>,
}

/// One sound mode to choose with `Session::select_sound_mode`, which takes `category` and `name`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SoundModeChoice {
    pub category: Option<SoundCategory>,
    pub name: String,
    pub active: bool,
}

/// A level in decibels.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct LevelView {
    /// `None` until the receiver told it.
    pub value: Option<f32>,
    pub minimum: f32,
    pub maximum: f32,
    pub step: f32,
    /// Why it cannot be changed now; `None` while it can.
    pub block: Option<BlockReason>,
}

/// Why a control is greyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BlockReason {
    /// The receiver was asked and told no such value: the model lacks it.
    NotOffered,
    /// The value is still to come, or the receiver will turn out not to have it.
    NotReadYet,
    /// Not taken while a Dirac filter is on.
    DiracOn,
    /// Not taken while the tone control is off.
    ToneControlOff,
    /// Not offered with the present signal or sound mode.
    NotForThisSignal,
    /// Audyssey was never calibrated at this receiver.
    NotCalibrated,
    /// Not taken while MultEQ is on.
    MultEqOn,
    /// Not taken while Dynamic EQ is off.
    DynamicEqOff,
    /// Not taken while the Bluetooth transmitter is off.
    BluetoothTransmitterOff,
    /// Offered only while headphones are plugged in.
    HeadphonesMissing,
    /// The main zone is off.
    MainZoneOff,
    /// Not connected, or still reading.
    Offline,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RoomCorrection {
    /// The model has none.
    None,
    /// The model is not known yet.
    Unknown,
    Dirac {
        /// Empty until read.
        slots: Vec<DiracChoice>,
        active: DiracActive,
    },
    /// What is in use; its values are changed through `ReceiverView::settings`.
    Audyssey {
        /// `OFF`, `AUDYSSEY` (reference), `BYP.LR`, `FLAT` or `MANUAL`; `None` until read.
        mode: Option<String>,
        /// `None` until read.
        calibrated: Option<bool>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DiracChoice {
    /// 1 to 3.
    pub slot: u8,
    /// `None` when the filter has no name.
    pub name: Option<String>,
    /// Whether a filter is stored there; an empty slot cannot be chosen. `None` until read.
    pub has_filter: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiracActive {
    /// Not read yet; also for a moment after a source change, since every source keeps its own slot.
    Unknown,
    Off,
    Slot {
        slot: u8,
    },
}

/// What arrives and what leaves.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SignalView {
    /// The sound format, for example `Dolby TrueHD` or `PCM`; while the values arrive, `Unknown` until
    /// its sample rate is there too.
    pub format: Reading,
    /// For example `48 kHz`.
    pub sample_rate: Reading,
    /// The arriving channels as the receiver writes them: front/surround/.LFE, `3/2/.1`.
    pub layout: Reading,
    /// The arriving channels as `5.1` or `5.1.4`: ear height, subwoofer, above.
    pub channels_in: Reading,
    /// The speakers playing, counted the same way.
    pub channels_out: Reading,
    /// The channels a signal can have. Empty until read.
    pub arriving: Vec<GridCellView>,
    /// The speakers of the receiver's setup. Empty until read.
    pub speakers: Vec<GridCellView>,
    pub resolution: VideoValue,
    /// `Unknown` also for a picture without HDR: the receiver then names nothing. Like the three
    /// values below it is only up to date while `show_hdmi_values(true)` is set.
    pub hdr: VideoValue,
    /// An unknown code reads `Code 7`.
    pub colour_space: VideoValue,
    /// `8 bit` or `12 bit`, an unknown code `Code 7`.
    pub colour_depth: VideoValue,
    /// Named only for wide colour, `BT.2020`.
    pub colorimetry: VideoValue,
    pub kind: SignalKind,
}

/// What of a signal arrives, sound and picture taken together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SignalKind {
    /// Not all of it read yet.
    Unknown,
    /// Neither, as from a player that is off.
    Nothing,
    SoundOnly,
    /// With or without sound.
    Picture,
}

/// One property of the picture before and after the receiver.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct VideoValue {
    pub input: Reading,
    pub output: Reading,
    /// The receiver changed it: both sides are known and differ.
    pub is_converted: bool,
}

/// One channel or speaker, at its place on the receiver's own info screen.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GridCellView {
    /// The receiver's letters: `FL`, `C`, `FR`, `FWL`/`FWR`, `SL`/`SR`, `SBL`/`SB`/`SBR`, `SW`, and
    /// above `FHL`, `TFL`, `FDL`, `SHL`, `TML`, `SDL`, `RHL`, `TRL`, `BDL` (each also with `R`),
    /// `CH`, `TS`. Only a signal has `LFE` and `EXT`.
    pub label: String,
    /// Counted from the top, 0 first.
    pub row: u8,
    /// Counted from the left, 0 to 4.
    pub column: u8,
    /// The channel arrives, or the speaker plays.
    pub is_active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PlayingView {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// The radio station, for a station only.
    pub station: Option<String>,
    /// The music service, for example `TuneIn`.
    pub service: Option<String>,
    /// For `Session::cover`; `None` when there is no picture.
    pub cover_url: Option<String>,
    pub state: PlayingState,
    /// Where the title stood at this report; count on from here while `Playing`.
    pub position_ms: Option<u64>,
    /// `None` for a station.
    pub duration_ms: Option<u64>,
    /// Whether `Session::seek` can jump within this title now. The receiver says so for each title, a
    /// moment after `duration_ms` is known; never for a station, and not without a connection.
    #[uniffi(default = false)]
    pub can_seek: bool,
    /// Another number for every title that starts, also when it is the same song again. A jump
    /// chosen under one number is for no other: drop a drag when it changes.
    #[uniffi(default = 0)]
    pub title_number: u64,
    /// `false` for a station, which has no next title.
    pub can_skip: bool,
    /// `None` until read.
    pub repeat: Option<RepeatMode>,
    /// `None` until read.
    pub shuffle: Option<bool>,
    /// What was read of the queue so far, from its start; `Session::load_more_queue` reads on.
    pub queue: Vec<QueueItem>,
    /// How long the whole queue is.
    pub queue_total: u32,
    /// `queue` holds everything.
    pub queue_complete: bool,
    /// The queue changed and could not be read again: `queue` is an earlier one.
    pub queue_stale: bool,
    /// Another number once the queue has changed or could not be read again, not when only more
    /// of it was read; `Session::edit_queue` takes it.
    pub queue_revision: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum PlayingState {
    Unknown,
    Playing,
    Paused,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QueueItem {
    /// Its place in the queue, so another title has it once the queue changes: see
    /// `PlayingView::queue_revision`.
    pub id: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// This is the title in `PlayingView`. Never while a station plays.
    pub is_current: bool,
    /// Another title plays and this one is not the next already.
    pub can_play_next: bool,
    /// This is not the last of the whole queue.
    pub can_move_to_end: bool,
}

/// Headphones that take the main zone's sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Headphones {
    /// None known; not every model tells.
    None,
    PluggedIn,
    Bluetooth,
}

/// A signal that lasted.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct HistoryEntry {
    /// When it began, milliseconds since 1970 in UTC.
    pub at_unix_ms: u64,
    pub format: Reading,
    /// The arriving channels, as `SignalView::channels_in`.
    pub channels: Reading,
    pub sample_rate: Reading,
    /// The arriving picture.
    pub resolution: Reading,
}

/// What a TV says it can show.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TelevisionView {
    /// The HDMI output, from 1.
    pub output: u8,
    /// The largest picture at its highest rate, `4K120`; `None` until read.
    pub best_resolution: Option<String>,
    /// For example `HDR10`, `Dolby Vision`.
    pub hdr: Vec<String>,
    /// For example `40Gbps`; `None` when the TV names none.
    pub data_rate: Option<String>,
}
