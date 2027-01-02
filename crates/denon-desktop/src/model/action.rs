//! What the user can ask of a receiver, and how each request becomes a typed command.

use std::ops::RangeInclusive;
use std::time::Duration;

use denon_core::{
    BrowseEntry, CableTestRecord, Channel, ChannelLevel, Command, CrossoverGroup, DeviceDetail,
    DeviceDetailKind, EqualizerTarget, Error, HdcpSetting, HdmiTest, InputField, KnownAutoStandby,
    KnownChannel, KnownDimmerLevel, KnownSoundMode, KnownSoundModeCategory, KnownSource,
    LEVEL_LIMIT_DECIBELS, LFE_DECIBELS, LibraryItem, MAXIMUM_DISTANCE_RAW, MenuKey,
    PlaybackCommand, ProtocolError, QueueCommand, QueueMode, QuietRefusal, SETTABLE_DEVICE_DETAILS,
    SETTABLE_SOUND_DETAILS, SETTABLE_ZONE2_SETTINGS, SetupValueKind, SignalFormat, SoundDetail,
    SoundDetailKind, SoundMode, Source, SourceName, SpeakerCurves, TACTILE_LEVEL_DECIBELS,
    TriggerEntry, Volume, ZONE2_BASS_TREBLE_DECIBELS, ZONE2_CHANNEL_LEVEL_DECIBELS, Zone,
    Zone2Channel, Zone2Setting, Zone2SettingKind, check_step, check_volume, device_detail_refusal,
    is_settable_setup_value, offered_crossover_hertz, sound_detail_refusal, starts_all_zone_stereo,
    takes_trigger_sets,
};

use super::device::DeviceModel;
use super::hdmi::HdmiSettingKind;
use super::history::DecidedValues;
use super::inputs::InputValue;
use super::library::LibraryChange;
use super::pending::RequestId;
use super::setup_values::{refusal_now, switches_hdmi_control_on};
use crate::settings::KeptCableTest;
use crate::text::Text;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    ZonePower {
        zone: Zone,
        on: bool,
    },
    SystemPower {
        on: bool,
    },
    SetVolume {
        zone: Zone,
        decibels: f32,
    },
    StepVolume {
        zone: Zone,
        up: bool,
    },
    Mute {
        zone: Zone,
        muted: bool,
    },
    /// The receiver's source token, for example `BD`.
    Source(String),
    SoundMode(KnownSoundMode),
    /// An entry of the receiver's sound mode menu, selected by the core in one or more commands.
    SoundModeEntry {
        category: KnownSoundModeCategory,
        name: String,
    },
    ToneControl(bool),
    Bass(i8),
    Treble(i8),
    SubwooferLevel {
        index: u8,
        decibels: f32,
    },
    SubwooferMode(bool),
    /// `None` switches the Dirac filter off.
    Dirac(Option<u8>),
    QuickSelect(u8),
    /// `None` switches the sleep timer off.
    Sleep {
        zone: Zone,
        minutes: Option<u16>,
    },
    /// Zone 2's source token; `SOURCE` follows the main zone.
    Zone2Source(String),
    Zone2QuickSelect(u8),
    /// LFE level in decibels, 0 down to -10.
    Lfe(i8),
    Dimmer(KnownDimmerLevel),
    AutoStandby(KnownAutoStandby),
    StepChannelLevel {
        channel: KnownChannel,
        up: bool,
    },
    /// Zone 2 tone and levels in whole dB, set absolutely.
    Zone2Bass(i8),
    Zone2Treble(i8),
    Zone2ChannelLevel {
        channel: Zone2Channel,
        decibels: i8,
    },
    /// Setup level, 0.5 dB steps.
    SpeakerLevel {
        channel: KnownChannel,
        decibels: f32,
    },
    /// Raw in the unit of the distances page.
    SpeakerDistance {
        channel: KnownChannel,
        raw: u16,
    },
    Crossover {
        group: CrossoverGroup,
        hertz: u16,
    },
    TactileTransducer(bool),
    TactileTransducerLevel(i8),
    TactileTransducerLowPass(u16),
    /// A read value the receiver takes a set for; the others are refused.
    SetSoundDetail(SoundDetail),
    SetZone2Setting(Zone2Setting),
    SetDeviceDetail(DeviceDetail),
    /// A setting of the receiver's setup menu, as the receiver's own token.
    SetSetupValue {
        kind: SetupValueKind,
        value: String,
    },
    /// Whether the trigger output is on with this zone, HDMI output or source.
    SetTriggerEntry {
        entry: TriggerEntry,
        is_on: bool,
    },
    /// Brings each of these speakers to its curve: the same for all of them, or from an undo the
    /// ones they had before.
    SetEqualizerCurves(SpeakerCurves),
    /// Opens the graphic EQ's window; handled as `OpenLibrary`.
    OpenGraphicEq,
    /// Controls the HEOS source; the core sends it over HEOS, never as a Telnet command.
    Playback(PlaybackCommand),
    /// Jumps within the title `title` names (`HeosPlayback::title_revision`), and in no other.
    Seek {
        title: u64,
        position: Duration,
    },
    /// Plays a library entry; with `switch_to_net` the main zone switches to NET first, which
    /// the window asks the user about.
    PlayLibraryItem {
        item: LibraryItem,
        switch_to_net: bool,
    },
    /// Plays a browsed or found entry in `mode`; `switch_to_net` as for library entries.
    PlayBrowseEntry {
        entry: BrowseEntry,
        mode: QueueMode,
        switch_to_net: bool,
    },
    /// Saves the station playing now as a HEOS favourite.
    AddFavourite,
    RemoveFavourite(LibraryItem),
    /// Opens the library window, or closes it; the dashboard takes it, it never reaches a device.
    OpenLibrary,
    /// Edits the HEOS queue; done once the snapshot shows the queue the edit produced.
    Queue(QueueCommand),
    /// Reads the next page of the HEOS queue into the snapshot.
    ExtendQueue,
    /// One value of the Inputs window.
    SetSourceValue {
        source: KnownSource,
        value: InputValue,
    },
    SetHdcp {
        source: KnownSource,
        setting: HdcpSetting,
    },
    SetSignalFormat {
        source: KnownSource,
        format: SignalFormat,
    },
    /// The TV and HDMI card was drawn; the dashboard takes it and the app asks the core for a
    /// read when one is due. It never reaches a device as a command.
    RefreshHdmi,
    /// Opens the window of the HDMI diagnostics; handled as `OpenLibrary`.
    OpenHdmiDiagnostics,
    /// Runs one of the receiver's own HDMI tests on the source playing.
    RunHdmiTest(HdmiTest),
    /// Runs the receiver's cable test once the guide was followed.
    TestHdmiCable,
    /// Puts the HDMI settings back that a cable test left changed.
    PutHdmiSettingsBack,
    /// Reads what differs and asks whether to give those settings up.
    AskToKeepHdmiSettings,
    /// The answers to that question.
    KeepHdmiSettings,
    DropKeepQuestion,
    /// A setup menu value was drawn; handled as `RefreshHdmi`.
    RefreshSetupValue(SetupValueKind),
    /// Opens or closes the receiver's on-screen setup menu.
    OnScreenMenu {
        open: bool,
    },
    /// One press of a key of the on-screen menu remote.
    MenuKey(MenuKey),
}

/// One `CV<ch> UP`/`DOWN` step.
pub const CHANNEL_STEP_DECIBELS: f32 = 0.5;

/// One id per control on the dashboard; the model keeps a pending request per id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ControlId {
    ZonePower(Zone),
    SystemPower,
    /// Slider and stepper of a zone share one id: a step must not overtake a slider command.
    Volume(Zone),
    Mute(Zone),
    Source,
    SoundMode,
    ToneControl,
    Bass,
    Treble,
    SubwooferLevel(u8),
    SubwooferMode,
    Dirac,
    QuickSelect,
    Sleep(Zone),
    Zone2Source,
    Zone2QuickSelect,
    Lfe,
    Dimmer,
    AutoStandby,
    ChannelLevel(KnownChannel),
    Zone2Bass,
    Zone2Treble,
    Zone2ChannelLevel(Zone2Channel),
    SpeakerLevel(KnownChannel),
    SpeakerDistance(KnownChannel),
    Crossover(CrossoverGroup),
    TactileTransducer,
    TactileTransducerLevel,
    TactileTransducerLowPass,
    SoundDetail(SoundDetailKind),
    Zone2Setting(Zone2SettingKind),
    DeviceDetail(DeviceDetailKind),
    SetupValue(SetupValueKind),
    EqualizerCurve(EqualizerTarget),
    TriggerEntry(TriggerEntry),
    /// The whole playback row: one HEOS command at a time.
    Playback,
    /// The jump within a title: one at a time.
    Seek,
    /// The library window and the save-as-favourite button: one library request at a time.
    Library,
    /// The queue card: every qid may change with an edit, so one edit at a time.
    Queue,
    /// Loading the next queue page while scrolling.
    QueueLoad,
    /// One field of one source in the Inputs window.
    SourceSetup(KnownSource, InputField),
    HdmiSetting(HdmiSettingKind),
    /// Never registered: `RefreshHdmi` does not reach `DeviceModel::submit`.
    HdmiRead,
    /// Never registered: the model keeps the running test itself, for longer than any request.
    HdmiTest,
    OnScreenMenu,
    /// One per key: a key held down waits for its own press only, not for another key's.
    MenuKey(MenuKey),
}

impl Action {
    /// The HEOS library request of a library action; `None` for every other action.
    pub fn library_change(&self) -> Option<LibraryChange> {
        let change = match self {
            Self::PlayLibraryItem {
                item,
                switch_to_net,
            } => LibraryChange::Play {
                item: item.clone(),
                switch_to_net: *switch_to_net,
            },
            Self::PlayBrowseEntry {
                entry,
                mode,
                switch_to_net,
            } => LibraryChange::PlayBrowseEntry {
                entry: entry.clone(),
                mode: *mode,
                switch_to_net: *switch_to_net,
            },
            Self::AddFavourite => LibraryChange::AddFavourite,
            Self::RemoveFavourite(item) => LibraryChange::RemoveFavourite(item.clone()),
            _ => return None,
        };
        Some(change)
    }

    pub fn control(&self) -> ControlId {
        match self {
            Self::ZonePower { zone, .. } => ControlId::ZonePower(*zone),
            Self::SetSourceValue { source, value } => {
                ControlId::SourceSetup(*source, value.field())
            }
            Self::SystemPower { .. } => ControlId::SystemPower,
            Self::SetVolume { zone, .. } | Self::StepVolume { zone, .. } => {
                ControlId::Volume(*zone)
            }
            Self::Mute { zone, .. } => ControlId::Mute(*zone),
            Self::Source(_) => ControlId::Source,
            Self::SoundMode(_) | Self::SoundModeEntry { .. } => ControlId::SoundMode,
            Self::ToneControl(_) => ControlId::ToneControl,
            Self::Bass(_) => ControlId::Bass,
            Self::Treble(_) => ControlId::Treble,
            Self::SubwooferLevel { index, .. } => ControlId::SubwooferLevel(*index),
            Self::SubwooferMode(_) => ControlId::SubwooferMode,
            Self::Dirac(_) => ControlId::Dirac,
            Self::QuickSelect(_) => ControlId::QuickSelect,
            Self::Sleep { zone, .. } => ControlId::Sleep(*zone),
            Self::Zone2Source(_) => ControlId::Zone2Source,
            Self::Zone2QuickSelect(_) => ControlId::Zone2QuickSelect,
            Self::Lfe(_) => ControlId::Lfe,
            Self::Dimmer(_) => ControlId::Dimmer,
            Self::AutoStandby(_) => ControlId::AutoStandby,
            Self::StepChannelLevel { channel, .. } => ControlId::ChannelLevel(*channel),
            Self::Zone2Bass(_) => ControlId::Zone2Bass,
            Self::Zone2Treble(_) => ControlId::Zone2Treble,
            Self::Zone2ChannelLevel { channel, .. } => ControlId::Zone2ChannelLevel(*channel),
            Self::SpeakerLevel { channel, .. } => ControlId::SpeakerLevel(*channel),
            Self::SpeakerDistance { channel, .. } => ControlId::SpeakerDistance(*channel),
            Self::Crossover { group, .. } => ControlId::Crossover(*group),
            Self::TactileTransducer(_) => ControlId::TactileTransducer,
            Self::TactileTransducerLevel(_) => ControlId::TactileTransducerLevel,
            Self::TactileTransducerLowPass(_) => ControlId::TactileTransducerLowPass,
            Self::SetSoundDetail(detail) => ControlId::SoundDetail(detail.kind()),
            Self::SetZone2Setting(setting) => ControlId::Zone2Setting(setting.kind()),
            Self::SetDeviceDetail(detail) => ControlId::DeviceDetail(detail.kind()),
            Self::SetSetupValue { kind, .. } | Self::RefreshSetupValue(kind) => {
                ControlId::SetupValue(*kind)
            }
            Self::SetEqualizerCurves(curves) => ControlId::EqualizerCurve(curves.target),
            Self::SetTriggerEntry { entry, .. } => ControlId::TriggerEntry(*entry),
            Self::OpenGraphicEq => ControlId::SetupValue(SetupValueKind::EqualizerSpeakers),
            Self::Playback(_) => ControlId::Playback,
            Self::Seek { .. } => ControlId::Seek,
            Self::PlayLibraryItem { .. }
            | Self::PlayBrowseEntry { .. }
            | Self::AddFavourite
            | Self::RemoveFavourite(_)
            | Self::OpenLibrary => ControlId::Library,
            Self::Queue(_) => ControlId::Queue,
            Self::ExtendQueue => ControlId::QueueLoad,
            Self::SetHdcp { .. } => ControlId::HdmiSetting(HdmiSettingKind::Hdcp),
            Self::SetSignalFormat { .. } => ControlId::HdmiSetting(HdmiSettingKind::SignalFormat),
            Self::RefreshHdmi => ControlId::HdmiRead,
            Self::OpenHdmiDiagnostics
            | Self::RunHdmiTest(_)
            | Self::TestHdmiCable
            | Self::PutHdmiSettingsBack
            | Self::AskToKeepHdmiSettings
            | Self::KeepHdmiSettings
            | Self::DropKeepQuestion => ControlId::HdmiTest,
            Self::OnScreenMenu { .. } => ControlId::OnScreenMenu,
            Self::MenuKey(key) => ControlId::MenuKey(*key),
        }
    }

    /// What the user is asked before the action goes out; `None` for one that is sent at once.
    pub fn question(&self) -> Option<Question<'_>> {
        let question = match self {
            Self::SetDeviceDetail(DeviceDetail::SpeakerPreset(_)) => Question::SpeakerPreset,
            Self::SetHdcp { source, setting } => Question::Hdcp(*source, setting),
            Self::SetSignalFormat { source, format } => Question::SignalFormat(*source, format),
            Self::SetSetupValue { kind, value } if starts_all_zone_stereo(*kind, value) => {
                Question::AllZoneStereo
            }
            Self::SetSetupValue { kind, value } if switches_hdmi_control_on(*kind, value) => {
                Question::HdmiControl
            }
            Self::SystemPower { on: false } => Question::ReceiverOff,
            _ => return None,
        };
        Some(question)
    }

    /// Whether the dashboard holds a click until its question is answered.
    pub fn needs_confirmation(&self) -> bool {
        self.question().is_some() && !self.switches_receiver_off()
    }

    /// Whether the action puts the whole receiver into standby. The header button asks first
    /// (not through `needs_confirmation`, which holds clicks of the dashboard); an undo that ends
    /// in standby asks the same question.
    pub fn switches_receiver_off(&self) -> bool {
        matches!(self, Self::SystemPower { on: false })
    }

    /// A slider drag produces many absolute volumes; the sender throttles them and the core
    /// coalesces them, so they must not wait for the previous confirmation as a step does.
    pub fn ignores_pending(&self) -> bool {
        matches!(self, Self::SetVolume { .. })
    }
}

/// Why an action is asked about first.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Question<'a> {
    /// The picture can go black.
    Hdcp(KnownSource, &'a HdcpSetting),
    /// The picture can go black.
    SignalFormat(KnownSource, &'a SignalFormat),
    /// Replaces the whole speaker setup, possibly without the Dirac filter.
    SpeakerPreset,
    /// Zone 2 switches on and starts playing.
    AllZoneStereo,
    /// The TV can switch on or off or change its source.
    HdmiControl,
    ReceiverOff,
}

/// Who asked for an action; the history files an Inputs apply as one entry and an undo as the
/// undo of its entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Origin {
    Click,
    /// One change of an Inputs apply; the changes with the same token are one history entry.
    Batch(u64),
    /// Takes back the history entry with this id.
    Undo(u64),
}

/// An action for the device named `device`.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub device: String,
    pub action: Action,
    pub origin: Origin,
}

impl Request {
    pub fn click(device: impl Into<String>, action: Action) -> Self {
        Self {
            device: device.into(),
            action,
            origin: Origin::Click,
        }
    }
}

/// Takes back the history entry `entry` of the device named `device` with `actions`, the
/// actions of its plan; `DeviceModel::start_undo` sends them one after another, each change
/// compared again with `decided`, the values the plan was decided on.
#[derive(Debug, Clone, PartialEq)]
pub struct UndoRequest {
    pub device: String,
    pub entry: u64,
    pub actions: Vec<Action>,
    pub decided: DecidedValues,
}

/// What `DeviceModel::submit` decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The request id comes back with the result.
    Send(Command, RequestId),
    /// A sound mode menu entry for the core's multi-command selection; the id comes back with
    /// its result.
    SelectSoundModeEntry {
        category: KnownSoundModeCategory,
        name: String,
        request: RequestId,
    },
    /// Graphic EQ curves, for which the core may send several commands; the id comes back with the
    /// result of all.
    SetEqualizerCurves {
        curves: SpeakerCurves,
        request: RequestId,
    },
    /// A HEOS playback command; the id comes back with the HEOS reply.
    Playback {
        command: PlaybackCommand,
        request: RequestId,
    },
    /// A jump within the HEOS title; the id comes back with its result.
    Seek {
        title: u64,
        position: Duration,
        request: RequestId,
    },
    /// A HEOS library request; the id comes back with the HEOS reply.
    Library {
        change: LibraryChange,
        request: RequestId,
    },
    /// A HEOS queue edit; the id comes back with the queue revision that shows it.
    Queue {
        command: QueueCommand,
        request: RequestId,
        /// The queue revision shown when the edit was made; the core refuses an edit by
        /// position on any other.
        seen_revision: u64,
    },
    /// The next queue page; the id comes back with the revision that shows it.
    ExtendQueue {
        request: RequestId,
    },
    /// One of the receiver's own HDMI tests; its result comes back without an id, as only one runs
    /// at a time.
    RunHdmiTest(HdmiTest),
    /// Reads the HDMI settings to keep before a cable test, which then starts.
    PrepareCableTest,
    PutHdmiSettingsBack(Box<CableTestRecord>),
    CompareHdmiSettings(Box<CableTestRecord>),
    /// Forgets what a cable test left; nothing goes to the receiver.
    KeepHdmiSettings(Box<KeptCableTest>),
    /// A volume that came too soon after the previous one, or a curve while one is on its way;
    /// `DeviceModel::tick` or `next_curve` hands it out later.
    Deferred,
    /// The device cannot be controlled right now (a menu key also not while the main zone is
    /// off or unknown), or the control still awaits its confirmation.
    Dropped,
    /// Not sent: after an own earlier write of the same apply or undo the receiver already holds
    /// the value. Listed in the history as a change of that apply or undo.
    AlreadyHeld,
    /// The action was rejected before sending; the model holds the notice.
    Refused,
}

impl Outcome {
    /// The id the result comes back with; `None` when nothing was sent.
    pub fn request(&self) -> Option<RequestId> {
        match self {
            Self::Send(_, request) => Some(*request),
            Self::SelectSoundModeEntry { request, .. }
            | Self::SetEqualizerCurves { request, .. }
            | Self::Playback { request, .. }
            | Self::Seek { request, .. }
            | Self::Library { request, .. }
            | Self::Queue { request, .. }
            | Self::ExtendQueue { request } => Some(*request),
            Self::RunHdmiTest(_)
            | Self::PrepareCableTest
            | Self::PutHdmiSettingsBack(_)
            | Self::CompareHdmiSettings(_)
            | Self::KeepHdmiSettings(_)
            | Self::Deferred
            | Self::Dropped
            | Self::AlreadyHeld
            | Self::Refused => None,
        }
    }
}

/// Why a request was refused, before sending or by the receiver. Typed so the UI can phrase it
/// in either language; the raw text goes to the log only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Refusal {
    Quiet(QuietRefusal),
    OutOfRange,
    DeviceReported,
    Unsupported,
    /// HEOS needs a signed-in account; the user signs in in the HEOS app.
    SignedOut,
    /// The favourite's place holds another one now; the user chooses again from a fresh list.
    FavouriteMoved,
    /// The queue changed since the one an edit was made on.
    QueueChanged,
    /// An undo of a zone 2 source change while zone 2 is off or unknown: the receiver would
    /// switch zone 2 on.
    Zone2Off,
    /// The receiver is not in the state the setting needs; the text names that state.
    NotNow(Text),
    Other,
}

impl From<QuietRefusal> for Refusal {
    fn from(refusal: QuietRefusal) -> Self {
        Self::Quiet(refusal)
    }
}

impl From<&Error> for Refusal {
    fn from(error: &Error) -> Self {
        match error {
            Error::OutOfRange(_) => Self::OutOfRange,
            Error::DeviceReported(_) => Self::DeviceReported,
            Error::Unsupported(_) => Self::Unsupported,
            Error::HeosSignedOut(_) => Self::SignedOut,
            Error::FavouriteMoved(_) => Self::FavouriteMoved,
            Error::QueueChanged(_) => Self::QueueChanged,
            Error::QuietLimit(refusal) => Self::Quiet(*refusal),
            _ => Self::Other,
        }
    }
}

/// Refuses a step past the receiver's range while the channel's level is known; an unknown
/// level is stepped, and the receiver answers with the real one.
fn check_channel_step(model: &DeviceModel, channel: KnownChannel, up: bool) -> Result<(), Refusal> {
    let levels = &model.state.audio.channel_volumes;
    let Some(level) = levels.get(&Channel::Known(channel)) else {
        return Ok(());
    };
    let step = if up {
        CHANNEL_STEP_DECIBELS
    } else {
        -CHANNEL_STEP_DECIBELS
    };
    let target = level.decibels() + step;
    if target.abs() > LEVEL_LIMIT_DECIBELS {
        return Err(Refusal::OutOfRange);
    }
    Ok(())
}

/// The receiver ignores a crossover its model does not offer, so it is refused here.
fn require_offered_hertz(hertz: u16, model: &DeviceModel) -> Result<(), Refusal> {
    if offered_crossover_hertz(model.capabilities.as_ref()).contains(&hertz) {
        return Ok(());
    }
    Err(Refusal::OutOfRange)
}

fn require_within(decibels: i8, range: &RangeInclusive<i8>) -> Result<(), Refusal> {
    if range.contains(&decibels) {
        return Ok(());
    }
    Err(Refusal::OutOfRange)
}

/// Only the read values a write probe saw echoed are offered: the receiver ignored the others
/// tried, some were not tried, and zone 2 tone and levels have their own actions.
fn require_settable(is_settable: bool) -> Result<(), Refusal> {
    if is_settable {
        return Ok(());
    }
    Err(Refusal::Unsupported)
}

fn out_of_range(error: ProtocolError) -> Refusal {
    tracing::debug!(%error, "value outside what the receiver accepts");
    Refusal::OutOfRange
}

/// Whether a select line can name `token`: the encoder sends only the sheet's source tokens, and
/// some models report others (the X3600H's `GAME`).
pub fn is_selectable_source(token: &str) -> bool {
    matches!(Source::from_token(token), Source::Known(_))
}

/// Builds the command for an action; volume changes pass the core's quiet-volume guard against
/// the receiver's last reported state.
pub fn to_command(action: &Action, model: &DeviceModel, loud: bool) -> Result<Command, Refusal> {
    let command = match action {
        Action::ZonePower { zone, on } => Command::ZonePower {
            zone: *zone,
            on: *on,
        },
        Action::SystemPower { on } => Command::SystemPower { on: *on },
        Action::SetVolume { zone, decibels } => {
            check_volume(*decibels, loud)?;
            Command::SetVolume {
                zone: *zone,
                volume: Volume::from_decibels(*decibels).map_err(out_of_range)?,
            }
        }
        Action::StepVolume { zone, up } => Command::StepVolume {
            zone: *zone,
            up: *up,
        },
        Action::Mute { zone, muted } => Command::Mute {
            zone: *zone,
            muted: *muted,
        },
        Action::Source(token) => Command::SelectSource {
            zone: Zone::Main,
            source: Source::from_token(token),
        },
        Action::SoundMode(mode) => Command::SelectSoundMode(SoundMode::Known(*mode)),
        // `DeviceModel::submit` hands a menu entry, curves or a test to the core, never as one
        // command.
        Action::SoundModeEntry { .. }
        | Action::SetEqualizerCurves(_)
        | Action::Playback(_)
        | Action::Seek { .. }
        | Action::PlayLibraryItem { .. }
        | Action::PlayBrowseEntry { .. }
        | Action::AddFavourite
        | Action::RemoveFavourite(_)
        | Action::OpenLibrary
        | Action::OpenGraphicEq
        | Action::RefreshHdmi
        | Action::OpenHdmiDiagnostics
        | Action::RunHdmiTest(_)
        | Action::TestHdmiCable
        | Action::PutHdmiSettingsBack
        | Action::AskToKeepHdmiSettings
        | Action::KeepHdmiSettings
        | Action::DropKeepQuestion
        | Action::RefreshSetupValue(_)
        | Action::Queue(_)
        | Action::ExtendQueue => return Err(Refusal::Unsupported),
        Action::SetHdcp { source, setting } => Command::SetSourceHdcp {
            source: Source::Known(*source),
            setting: setting.clone(),
        },
        Action::SetSignalFormat { source, format } => Command::SetSourceSignalFormat {
            source: Source::Known(*source),
            format: format.clone(),
        },
        Action::ToneControl(on) => Command::ToneControl(*on),
        Action::Bass(decibels) => Command::Bass(*decibels),
        Action::Treble(decibels) => Command::Treble(*decibels),
        Action::SubwooferLevel { index, decibels } => Command::SubwooferLevel {
            index: *index,
            level: ChannelLevel::from_decibels(*decibels).map_err(out_of_range)?,
        },
        Action::SubwooferMode(on) => Command::SubwooferMode(*on),
        Action::Dirac(slot) => Command::DiracSlot(*slot),
        Action::QuickSelect(slot) => Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: *slot,
        },
        Action::Sleep { zone, minutes } => Command::Sleep {
            zone: *zone,
            minutes: *minutes,
        },
        Action::Zone2Source(token) => Command::SelectSource {
            zone: Zone::Zone2,
            source: Source::from_token(token),
        },
        Action::Zone2QuickSelect(slot) => Command::QuickSelectRecall {
            zone: Zone::Zone2,
            slot: *slot,
        },
        Action::Lfe(decibels) => {
            if !LFE_DECIBELS.contains(decibels) {
                return Err(Refusal::OutOfRange);
            }
            Command::Lfe(*decibels)
        }
        Action::Dimmer(level) => Command::Dimmer(*level),
        Action::AutoStandby(setting) => Command::AutoStandby(*setting),
        Action::StepChannelLevel { channel, up } => {
            check_channel_step(model, *channel, *up)?;
            Command::StepChannelLevel {
                channel: *channel,
                up: *up,
            }
        }
        Action::Zone2Bass(decibels) => {
            require_within(*decibels, &ZONE2_BASS_TREBLE_DECIBELS)?;
            Command::Zone2Bass(*decibels)
        }
        Action::Zone2Treble(decibels) => {
            require_within(*decibels, &ZONE2_BASS_TREBLE_DECIBELS)?;
            Command::Zone2Treble(*decibels)
        }
        Action::Zone2ChannelLevel { channel, decibels } => {
            require_within(*decibels, &ZONE2_CHANNEL_LEVEL_DECIBELS)?;
            Command::Zone2ChannelLevel {
                channel: *channel,
                decibels: *decibels,
            }
        }
        Action::SpeakerLevel { channel, decibels } => {
            if decibels.abs() > LEVEL_LIMIT_DECIBELS {
                return Err(Refusal::OutOfRange);
            }
            Command::SpeakerLevel {
                channel: *channel,
                level: ChannelLevel::from_decibels(*decibels).map_err(out_of_range)?,
            }
        }
        Action::SetSourceValue { source, value } => source_setup_command(*source, value)?,
        Action::SpeakerDistance { channel, raw } => {
            if *raw > MAXIMUM_DISTANCE_RAW {
                return Err(Refusal::OutOfRange);
            }
            Command::SpeakerDistance {
                channel: *channel,
                raw: *raw,
            }
        }
        Action::Crossover { group, hertz } => {
            require_offered_hertz(*hertz, model)?;
            Command::Crossover {
                group: *group,
                hertz: *hertz,
            }
        }
        Action::TactileTransducer(on) => Command::TactileTransducer(*on),
        Action::TactileTransducerLevel(decibels) => {
            require_within(*decibels, &TACTILE_LEVEL_DECIBELS)?;
            Command::TactileTransducerLevel(*decibels)
        }
        Action::TactileTransducerLowPass(hertz) => {
            require_offered_hertz(*hertz, model)?;
            Command::TactileTransducerLowPass(*hertz)
        }
        Action::SetSoundDetail(detail) => {
            require_settable(SETTABLE_SOUND_DETAILS.contains(&detail.kind()))?;
            if let Some(reason) = sound_detail_refusal(&model.state, detail.kind()) {
                return Err(Refusal::NotNow(reason.into()));
            }
            Command::SetSoundDetail(*detail)
        }
        Action::SetZone2Setting(setting) => {
            require_settable(SETTABLE_ZONE2_SETTINGS.contains(&setting.kind()))?;
            Command::SetZone2Setting(*setting)
        }
        Action::SetDeviceDetail(detail) => {
            require_settable(SETTABLE_DEVICE_DETAILS.contains(&detail.kind()))?;
            if let Some(reason) = device_detail_refusal(&model.state.device, detail.kind()) {
                return Err(Refusal::NotNow(reason.into()));
            }
            Command::SetDeviceDetail(*detail)
        }
        Action::SetSetupValue { kind, value } => {
            let receiver = model.capabilities.as_ref();
            require_settable(is_settable_setup_value(*kind, value, receiver))?;
            if let Some(reason) = refusal_now(&model.state, *kind, value) {
                return Err(Refusal::NotNow(reason));
            }
            Command::SetSetupValue {
                kind: *kind,
                value: value.clone(),
            }
        }
        Action::SetTriggerEntry { entry, is_on } => {
            require_settable(takes_trigger_sets(model.capabilities.as_ref()))?;
            Command::SetTriggerEntry {
                entry: *entry,
                is_on: *is_on,
            }
        }
        Action::OnScreenMenu { open } => Command::OnScreenMenu { open: *open },
        Action::MenuKey(key) => Command::MenuKey(*key),
    };
    check_step(&command, loud, &model.state)?;
    Ok(command)
}

/// A name is checked again here: the draft keeps it as typed.
fn source_setup_command(source: KnownSource, value: &InputValue) -> Result<Command, Refusal> {
    let source = Source::Known(source);
    let command = match value {
        InputValue::Name(name) => Command::SetSourceName {
            source,
            name: SourceName::new(name).map_err(|_| Refusal::OutOfRange)?,
        },
        InputValue::Used(used) => Command::SetSourceUsage {
            source,
            used: *used,
        },
        InputValue::Connector(kind, connector) => Command::SetSourceConnector {
            source,
            kind: *kind,
            connector: *connector,
        },
        InputValue::InputMode(mode) => Command::SetSourceInputMode {
            source,
            mode: mode.clone(),
        },
        InputValue::Level(decibels) => Command::SetSourceLevel {
            source,
            decibels: *decibels,
        },
    };
    Ok(command)
}

#[cfg(test)]
mod tests {
    use denon_core::{
        Capabilities, Channel, ChannelLevel, Command, ConnectionState, DeviceDetail,
        DeviceDetailKind, KnownAutoStandby, KnownChannel, KnownDimmerLevel, KnownSoundMode,
        MenuKey, QuietRefusal, ReceiverState, Snapshot, SoundDetail, SoundDetailKind, SoundMode,
        Source, VideoProcessing, Volume, Zone, Zone2Setting, Zone2SettingKind,
    };

    use super::*;
    use crate::model::device::DeviceModel;

    fn model_with_main_volume(decibels: Option<f32>) -> DeviceModel {
        let mut state = ReceiverState::default();
        state.main.volume = decibels.map(|value| Volume::from_decibels(value).unwrap());
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn command(action: &Action, loud: bool) -> Result<Command, Refusal> {
        to_command(action, &model_with_main_volume(Some(-30.0)), loud)
    }

    /// The X3600H offers no 70 Hz crossover or low pass; a set it ignores would only end
    /// unconfirmed.
    #[test]
    fn seventy_hertz_is_refused_for_the_x3600h() {
        let mut model = model_with_main_volume(Some(-30.0));
        model.capabilities = Some(Capabilities {
            model: "AVR-X3600H".to_owned(),
            mac: None,
            zones: 2,
            has_dirac: false,
            has_audyssey: true,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        });
        let crossover = |hertz| Action::Crossover {
            group: CrossoverGroup::Front,
            hertz,
        };
        assert_eq!(
            to_command(&crossover(70), &model, false),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            to_command(&Action::TactileTransducerLowPass(70), &model, false),
            Err(Refusal::OutOfRange)
        );
        assert!(to_command(&crossover(60), &model, false).is_ok());
        assert!(command(&crossover(70), false).is_ok(), "unknown model");
    }

    #[test]
    fn set_volume_above_zero_without_loud_is_refused() {
        let action = Action::SetVolume {
            zone: Zone::Main,
            decibels: 0.5,
        };
        assert_eq!(
            command(&action, false),
            Err(Refusal::Quiet(QuietRefusal::AboveQuiet))
        );
        assert!(command(&action, true).is_ok());
    }

    #[test]
    fn set_volume_converts_decibels() {
        let action = Action::SetVolume {
            zone: Zone::Zone2,
            decibels: -25.0,
        };
        assert_eq!(
            command(&action, false),
            Ok(Command::SetVolume {
                zone: Zone::Zone2,
                volume: Volume::from_decibels(-25.0).unwrap(),
            })
        );
    }

    #[test]
    fn set_volume_off_the_half_step_grid_is_out_of_range() {
        let action = Action::SetVolume {
            zone: Zone::Main,
            decibels: -25.3,
        };
        assert!(matches!(command(&action, false), Err(Refusal::OutOfRange)));
        let beyond = Action::SetVolume {
            zone: Zone::Main,
            decibels: -90.0,
        };
        assert!(matches!(command(&beyond, false), Err(Refusal::OutOfRange)));
    }

    #[test]
    fn step_up_uses_core_guard() {
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        let at_zero = to_command(&step, &model_with_main_volume(Some(0.0)), false);
        assert_eq!(
            at_zero,
            Err(Refusal::Quiet(QuietRefusal::StepWouldPassQuiet {
                from_decibels: 0.0
            }))
        );
        let unknown = to_command(&step, &model_with_main_volume(None), false);
        assert_eq!(unknown, Err(Refusal::Quiet(QuietRefusal::UnknownVolume)));
        assert!(to_command(&step, &model_with_main_volume(Some(0.0)), true).is_ok());
        let down = Action::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert!(to_command(&down, &model_with_main_volume(None), false).is_ok());
    }

    #[test]
    fn a_step_refused_when_its_turn_came_shows_the_quiet_notice() {
        let refusal = QuietRefusal::UnknownVolume;
        let from_core = Refusal::from(&denon_core::Error::QuietLimit(refusal));
        assert_eq!(from_core, Refusal::Quiet(refusal));
    }

    #[test]
    fn plain_actions_map_to_their_commands() {
        let cases = [
            (
                Action::ZonePower {
                    zone: Zone::Zone2,
                    on: true,
                },
                Command::ZonePower {
                    zone: Zone::Zone2,
                    on: true,
                },
            ),
            (
                Action::SystemPower { on: false },
                Command::SystemPower { on: false },
            ),
            (
                Action::Mute {
                    zone: Zone::Main,
                    muted: true,
                },
                Command::Mute {
                    zone: Zone::Main,
                    muted: true,
                },
            ),
            (
                Action::Source("BD".to_owned()),
                Command::SelectSource {
                    zone: Zone::Main,
                    source: Source::from_token("BD"),
                },
            ),
            (
                Action::SoundMode(KnownSoundMode::Stereo),
                Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Stereo)),
            ),
            (Action::ToneControl(true), Command::ToneControl(true)),
            (Action::Bass(-2), Command::Bass(-2)),
            (Action::Treble(3), Command::Treble(3)),
            (Action::SubwooferMode(true), Command::SubwooferMode(true)),
            (Action::Dirac(Some(2)), Command::DiracSlot(Some(2))),
            (Action::Dirac(None), Command::DiracSlot(None)),
            (
                Action::QuickSelect(3),
                Command::QuickSelectRecall {
                    zone: Zone::Main,
                    slot: 3,
                },
            ),
            (
                Action::Sleep {
                    zone: Zone::Main,
                    minutes: Some(30),
                },
                Command::Sleep {
                    zone: Zone::Main,
                    minutes: Some(30),
                },
            ),
        ];
        for (action, expected) in cases {
            assert_eq!(command(&action, false), Ok(expected), "{action:?}");
        }
    }

    #[test]
    fn subwoofer_level_converts_decibels() {
        let action = Action::SubwooferLevel {
            index: 2,
            decibels: -3.5,
        };
        assert_eq!(
            command(&action, false),
            Ok(Command::SubwooferLevel {
                index: 2,
                level: ChannelLevel::from_decibels(-3.5).unwrap(),
            })
        );
        let invalid = Action::SubwooferLevel {
            index: 1,
            decibels: -3.3,
        };
        assert!(matches!(command(&invalid, false), Err(Refusal::OutOfRange)));
    }

    #[test]
    fn receiver_setting_actions_map_to_their_commands() {
        let cases = [
            (
                Action::Zone2Source("TUNER".to_owned()),
                Command::SelectSource {
                    zone: Zone::Zone2,
                    source: Source::from_token("TUNER"),
                },
            ),
            (
                Action::Zone2QuickSelect(2),
                Command::QuickSelectRecall {
                    zone: Zone::Zone2,
                    slot: 2,
                },
            ),
            (Action::Lfe(-4), Command::Lfe(-4)),
            (
                Action::Dimmer(KnownDimmerLevel::Dim),
                Command::Dimmer(KnownDimmerLevel::Dim),
            ),
            (
                Action::AutoStandby(KnownAutoStandby::Minutes60),
                Command::AutoStandby(KnownAutoStandby::Minutes60),
            ),
            (
                Action::StepChannelLevel {
                    channel: KnownChannel::Center,
                    up: false,
                },
                Command::StepChannelLevel {
                    channel: KnownChannel::Center,
                    up: false,
                },
            ),
        ];
        for (action, expected) in cases {
            assert_eq!(command(&action, false), Ok(expected), "{action:?}");
        }
    }

    #[test]
    fn channel_step_beyond_the_receiver_range_is_refused() {
        let mut model = model_with_main_volume(Some(-30.0));
        let center = Channel::Known(KnownChannel::Center);
        model
            .state
            .audio
            .channel_volumes
            .insert(center, ChannelLevel::from_decibels(12.0).unwrap());
        let up = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: true,
        };
        assert_eq!(to_command(&up, &model, false), Err(Refusal::OutOfRange));
        let down = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: false,
        };
        assert!(to_command(&down, &model, false).is_ok());
        let unknown_channel = Action::StepChannelLevel {
            channel: KnownChannel::FrontLeft,
            up: true,
        };
        assert!(to_command(&unknown_channel, &model, false).is_ok());
    }

    #[test]
    fn speaker_actions_map_to_commands() {
        let level = Action::SpeakerLevel {
            channel: KnownChannel::FrontLeft,
            decibels: -12.0,
        };
        assert_eq!(
            command(&level, false),
            Ok(Command::SpeakerLevel {
                channel: KnownChannel::FrontLeft,
                level: ChannelLevel::from_decibels(-12.0).unwrap()
            })
        );
        assert_eq!(
            level.control(),
            ControlId::SpeakerLevel(KnownChannel::FrontLeft)
        );
        let distance = Action::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 41,
        };
        assert_eq!(
            command(&distance, false),
            Ok(Command::SpeakerDistance {
                channel: KnownChannel::SurroundLeft,
                raw: 41
            })
        );
        let crossover = Action::Crossover {
            group: CrossoverGroup::Front,
            hertz: 90,
        };
        assert_eq!(
            command(&crossover, false),
            Ok(Command::Crossover {
                group: CrossoverGroup::Front,
                hertz: 90
            })
        );
        assert_eq!(
            command(&Action::TactileTransducerLevel(-10), false),
            Ok(Command::TactileTransducerLevel(-10))
        );
        assert_eq!(
            command(&Action::TactileTransducerLowPass(120), false),
            Ok(Command::TactileTransducerLowPass(120))
        );
    }

    #[test]
    fn speaker_actions_out_of_range_are_refused() {
        let refused = [
            Action::SpeakerLevel {
                channel: KnownChannel::FrontLeft,
                decibels: 12.5,
            },
            Action::SpeakerDistance {
                channel: KnownChannel::SurroundLeft,
                raw: 1801,
            },
            Action::Crossover {
                group: CrossoverGroup::Front,
                hertz: 50,
            },
            Action::TactileTransducerLevel(11),
            Action::TactileTransducerLowPass(50),
        ];
        for action in refused {
            assert_eq!(
                command(&action, false),
                Err(Refusal::OutOfRange),
                "{action:?}"
            );
        }
    }

    #[test]
    fn zone2_actions_map_to_commands() {
        assert_eq!(
            command(&Action::Zone2Bass(-2), false),
            Ok(Command::Zone2Bass(-2))
        );
        assert_eq!(
            command(&Action::Zone2Treble(4), false),
            Ok(Command::Zone2Treble(4))
        );
        let level = Action::Zone2ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels: 12,
        };
        assert_eq!(
            command(&level, false),
            Ok(Command::Zone2ChannelLevel {
                channel: Zone2Channel::FrontRight,
                decibels: 12
            })
        );
        assert_eq!(
            level.control(),
            ControlId::Zone2ChannelLevel(Zone2Channel::FrontRight)
        );
    }

    #[test]
    fn zone2_actions_out_of_range_are_refused() {
        assert_eq!(
            command(&Action::Zone2Bass(11), false),
            Err(Refusal::OutOfRange)
        );
        assert_eq!(
            command(&Action::Zone2Treble(-11), false),
            Err(Refusal::OutOfRange)
        );
        let level = Action::Zone2ChannelLevel {
            channel: Zone2Channel::FrontLeft,
            decibels: 13,
        };
        assert_eq!(command(&level, false), Err(Refusal::OutOfRange));
    }

    #[test]
    fn read_value_actions_map_to_commands() {
        let sound = Action::SetSoundDetail(SoundDetail::BassSync(3));
        assert_eq!(
            command(&sound, false),
            Ok(Command::SetSoundDetail(SoundDetail::BassSync(3)))
        );
        assert_eq!(
            sound.control(),
            ControlId::SoundDetail(SoundDetailKind::BassSync)
        );
        let zone2 = Action::SetZone2Setting(Zone2Setting::HighPass(true));
        assert_eq!(
            command(&zone2, false),
            Ok(Command::SetZone2Setting(Zone2Setting::HighPass(true)))
        );
        assert_eq!(
            zone2.control(),
            ControlId::Zone2Setting(Zone2SettingKind::HighPass)
        );
        let device = Action::SetDeviceDetail(DeviceDetail::Upscaler(false));
        assert_eq!(
            command(&device, false),
            Ok(Command::SetDeviceDetail(DeviceDetail::Upscaler(false)))
        );
        assert_eq!(
            device.control(),
            ControlId::DeviceDetail(DeviceDetailKind::Upscaler)
        );
    }

    #[test]
    fn only_a_setup_value_the_receiver_takes_becomes_a_command() {
        let set = |kind, value: &str| Action::SetSetupValue {
            kind,
            value: value.to_owned(),
        };
        let scale = set(SetupValueKind::VolumeScale, "REL");
        assert_eq!(
            command(&scale, false),
            Ok(Command::SetSetupValue {
                kind: SetupValueKind::VolumeScale,
                value: "REL".to_owned()
            })
        );
        assert_eq!(
            scale.control(),
            ControlId::SetupValue(SetupValueKind::VolumeScale)
        );
        for refused in [
            set(SetupValueKind::VolumeLimit, "80"),
            set(SetupValueKind::PowerOnVolume, "75"),
            set(SetupValueKind::AutoLipSync, "ON"),
        ] {
            assert_eq!(
                command(&refused, false),
                Err(Refusal::Unsupported),
                "{refused:?}"
            );
        }
    }

    #[test]
    fn graphic_eq_maps_to_its_command() {
        let action = Action::SetSoundDetail(SoundDetail::GraphicEq(true));
        assert_eq!(
            command(&action, false),
            Ok(Command::SetSoundDetail(SoundDetail::GraphicEq(true)))
        );
    }

    #[test]
    fn not_settable_actions_are_refused() {
        for action in [
            Action::SetSoundDetail(SoundDetail::NeuralX(true)),
            Action::SetZone2Setting(Zone2Setting::Bass(1)),
            Action::SetDeviceDetail(DeviceDetail::VideoProcessing(VideoProcessing::Game)),
        ] {
            assert_eq!(
                command(&action, false),
                Err(Refusal::Unsupported),
                "{action:?}"
            );
        }
    }

    #[test]
    fn lfe_outside_its_range_is_refused() {
        assert_eq!(command(&Action::Lfe(1), false), Err(Refusal::OutOfRange));
        assert_eq!(command(&Action::Lfe(-11), false), Err(Refusal::OutOfRange));
    }

    #[test]
    fn menu_actions_map_to_their_commands() {
        for key in MenuKey::ALL {
            let action = Action::MenuKey(key);
            assert_eq!(
                command(&action, false),
                Ok(Command::MenuKey(key)),
                "{key:?}"
            );
            assert_eq!(action.control(), ControlId::MenuKey(key));
        }
        for open in [true, false] {
            let action = Action::OnScreenMenu { open };
            assert_eq!(command(&action, false), Ok(Command::OnScreenMenu { open }));
            assert_eq!(action.control(), ControlId::OnScreenMenu);
        }
    }

    #[test]
    fn every_action_names_its_control() {
        let step = Action::StepVolume {
            zone: Zone::Zone2,
            up: false,
        };
        assert_eq!(step.control(), ControlId::Volume(Zone::Zone2));
        let level = Action::SubwooferLevel {
            index: 3,
            decibels: 0.0,
        };
        assert_eq!(level.control(), ControlId::SubwooferLevel(3));
        assert_eq!(Action::Dirac(None).control(), ControlId::Dirac);
        assert_eq!(
            Action::Zone2Source("CD".to_owned()).control(),
            ControlId::Zone2Source
        );
        let center = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: true,
        };
        assert_eq!(
            center.control(),
            ControlId::ChannelLevel(KnownChannel::Center)
        );
    }
}
