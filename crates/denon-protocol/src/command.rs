use crate::audyssey::AudysseySetting;
use crate::change::{
    AutoStandby, Channel, DimmerLevel, KnownAutoStandby, KnownChannel, KnownDimmerLevel,
    KnownSoundModeCategory, SleepTimer, SoundMode, Source, StateChange, Zone,
};
use crate::device_detail::{DeviceDetail, DeviceDetailKind};
use crate::equalizer::EqualizerCurve;
use crate::hdmi_info::{HdmiOutput, HdmiSignalField, HdmiTelevisionField};
use crate::menu_mask::MenuMask;
use crate::setup_value::{SetupLine, SetupQuery, SetupValueKind, set_form, starts_all_zone_stereo};
use crate::sound_detail::{SoundDetail, SoundDetailKind};
use crate::source_setup::{
    Connector, ConnectorKind, HdcpSetting, SignalFormat, SourceInputMode, SourceName,
};
use crate::speaker_setup::{CrossoverGroup, CrossoverSetting, SpeakerSetupKind, SpeakerSetupLine};
use crate::trigger::TriggerEntry;
use crate::zone2_setting::{Zone2Channel, Zone2Setting, Zone2SettingKind};
use crate::{ChannelLevel, Volume};

/// A request to the receiver. Set commands are only those whose echo was verified on a device.
/// Left out because the X3800H answers nothing and keeps the value (probes 2026-10-20 and
/// 2026-10-23, Dirac on and off, 5 s wait): ECO.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Power of one zone; never switches the other zone.
    ZonePower {
        zone: Zone,
        on: bool,
    },
    /// Power of the whole receiver (all zones).
    SystemPower {
        on: bool,
    },
    SetVolume {
        zone: Zone,
        volume: Volume,
    },
    /// One step of `Zone::volume_step_decibels`: 0.5 dB in the main zone, 1 dB in zone 2.
    StepVolume {
        zone: Zone,
        up: bool,
    },
    Mute {
        zone: Zone,
        muted: bool,
    },
    /// Input source of a zone; zone 2 also takes `SOURCE` (follow the main zone) but not TV.
    /// With zone 2 off the receiver switches zone 2 on.
    SelectSource {
        zone: Zone,
        source: Source,
    },
    SelectSoundMode(SoundMode),
    /// Switches to the default mode of a sound mode menu category (`MSMOVIE` …). The default
    /// depends on the category and the input signal, not on the modes used before (probe
    /// 2026-10-24); the receiver answers nothing only when that default is already active. The
    /// pure category's selector is `MSDIRECT`, the same line as the Direct mode set.
    SelectSoundModeCategory(KnownSoundModeCategory),
    /// The next or previous mode of the receiver's own cycle (`MSRIGHT`/`MSLEFT`); the Telnet way
    /// to the upmixer and decoder modes, whose `MS` tokens the receiver ignores. Web Control sets
    /// them directly and is tried first; stepping is the fallback. The cycle crosses categories
    /// and does not follow the menu list.
    StepSoundMode {
        forward: bool,
    },
    /// Taken only after an Audyssey calibration, and by no model with Dirac.
    SetAudyssey(AudysseySetting),
    ToneControl(bool),
    /// Decibels relative to flat, whole steps.
    Bass(i8),
    /// Decibels relative to flat, whole steps.
    Treble(i8),
    /// Subwoofer `index` (1..=4) level relative to the calibrated level.
    SubwooferLevel {
        index: u8,
        level: ChannelLevel,
    },
    /// Subwoofer output in the 2-channel modes (DIRECT, STEREO).
    SubwooferMode(bool),
    /// Active Dirac filter slot, `None` switches the filter off.
    DiracSlot(Option<u8>),
    /// Recalls a quick select slot of a zone; storing a slot is deliberately impossible.
    QuickSelectRecall {
        zone: Zone,
        slot: u8,
    },
    /// `None` switches the sleep timer off.
    Sleep {
        zone: Zone,
        minutes: Option<u16>,
    },
    /// LFE level in decibels, 0 down to -10.
    Lfe(i8),
    Dimmer(KnownDimmerLevel),
    AutoStandby(KnownAutoStandby),
    /// One 0.5 dB step of a channel level; the receiver answers with the whole level list.
    StepChannelLevel {
        channel: KnownChannel,
        up: bool,
    },
    /// Zone 2 bass in whole dB relative to flat; works with zone 2 off (probe 2026-10-25).
    Zone2Bass(i8),
    /// Zone 2 treble in whole dB relative to flat.
    Zone2Treble(i8),
    /// Absolute zone 2 level in whole dB; the echo lists both channels, unlike the main zone's
    /// levels, which only take steps.
    Zone2ChannelLevel {
        channel: Zone2Channel,
        decibels: i8,
    },
    /// Setup (calibration) level of one speaker; works while a Dirac filter locks the setup
    /// menu (probe 2026-10-25).
    SpeakerLevel {
        channel: KnownChannel,
        level: ChannelLevel,
    },
    /// Raw in the unit of the Web Control distances page (centimetres or 0.1 ms).
    SpeakerDistance {
        channel: KnownChannel,
        raw: u16,
    },
    Crossover {
        group: CrossoverGroup,
        hertz: u16,
    },
    /// Whether the speaker setup has one. Taken on 2026-12-24 without a change to the Dirac filters,
    /// unlike the presence of a speaker.
    TactileTransducer(bool),
    /// Decibels relative to flat.
    TactileTransducerLevel(i8),
    TactileTransducerLowPass(u16),
    /// Only the kinds in `SETTABLE_SOUND_DETAILS`; the set form is the answer form.
    SetSoundDetail(SoundDetail),
    /// Only the kinds in `SETTABLE_ZONE2_SETTINGS`; works with zone 2 off.
    SetZone2Setting(Zone2Setting),
    /// Only the kinds in `SETTABLE_DEVICE_DETAILS`. A speaker preset switch loads that preset's
    /// whole speaker setup and is echoed after up to 1.94 s (probe 2026-10-25).
    SetDeviceDetail(DeviceDetail),
    /// A setting of the receiver's setup menu; only what `is_settable_setup_value` names.
    SetSetupValue {
        kind: SetupValueKind,
        value: String,
    },
    /// One curve of the graphic EQ, see `takes_equalizer_curves`. Each kind was echoed by the X3800H
    /// while in use, one for a left and right pair with the EQ off too (2026-12-24).
    SetEqualizerCurve(EqualizerCurve),
    /// Whether the trigger output is on with this zone, HDMI output or source; on the AVC-X3800H
    /// only.
    SetTriggerEntry {
        entry: TriggerEntry,
        is_on: bool,
    },
    /// The receiver pads the name to 16 characters and answers the whole name list.
    SetSourceName {
        source: Source,
        name: SourceName,
    },
    /// `false` hides the source from the source selection (`DEL`).
    SetSourceUsage {
        source: Source,
        used: bool,
    },
    /// A connector another source uses is taken as well; both then list it (2026-12-11).
    SetSourceConnector {
        source: Source,
        kind: ConnectorKind,
        connector: Connector,
    },
    /// Only `SourceInputMode::is_settable` modes.
    SetSourceInputMode {
        source: Source,
        mode: SourceInputMode,
    },
    /// Whole dB within `SOURCE_LEVEL_DECIBELS`; echoed only for the playing source.
    SetSourceLevel {
        source: Source,
        decibels: i8,
    },
    /// Only `HdcpSetting::is_settable` values and `HDMI_SETTING_SOURCES`; the receiver answers
    /// with the whole list, the set's line in it.
    SetSourceHdcp {
        source: Source,
        setting: HdcpSetting,
    },
    /// Only `SignalFormat::is_settable` values and `HDMI_SETTING_SOURCES`, answered as the HDCP set.
    SetSourceSignalFormat {
        source: Source,
        format: SignalFormat,
    },
    /// A key of the receiver's remote for its on-screen menu. The receiver answers none of them.
    MenuKey(MenuKey),
    /// Opens or closes the on-screen setup menu (`MNMEN ON`/`MNMEN OFF`).
    OnScreenMenu {
        open: bool,
    },
    Query(QueryTarget),
}

/// The keys of the receiver's remote that move through its on-screen menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MenuKey {
    CursorUp,
    CursorDown,
    CursorLeft,
    CursorRight,
    Enter,
    Back,
    Options,
    Info,
    ChannelLevel,
}

impl MenuKey {
    pub const ALL: [MenuKey; 9] = [
        Self::CursorUp,
        Self::CursorDown,
        Self::CursorLeft,
        Self::CursorRight,
        Self::Enter,
        Self::Back,
        Self::Options,
        Self::Info,
        Self::ChannelLevel,
    ];
}

/// A state read sent during synchronisation; `telnet()` gives the measured query line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueryTarget {
    SystemPower,
    MainZonePower,
    MainVolume,
    MainSource,
    /// Zone 2 power, volume and source in one answer.
    Zone2,
    Mute(Zone),
    Sleep(Zone),
    SoundMode,
    ToneControl,
    Bass,
    Treble,
    SubwooferLevels,
    SubwooferMode,
    DiracSlot,
    /// Names and filter details of all Dirac slots.
    DiracSlots,
    /// Per speaker preset, whether the layout changed since the Dirac filters were exported.
    DiracLayoutChanges,
    /// Per speaker preset and source, the Dirac slot the receiver keeps for it.
    DiracSlotsPerSource,
    SampleRate,
    ChannelLayout,
    /// `OPINFINS`: the channels of the input signal.
    InputChannels,
    /// `OPINFASP`: the speakers in use.
    ActiveSpeakers,
    /// Input and output video resolution.
    Resolution,
    SourceNames,
    SourceUsage,
    SourceConnectors(ConnectorKind),
    SourceInputModes,
    SourceLevels,
    SourceHdcp,
    SourceSignalFormats,
    /// One field of the TV on an output (`SSINFMO1RES ?`).
    HdmiTelevision(HdmiOutput, HdmiTelevisionField),
    /// One field of the HDMI signal (`SSINFSIGCOS ?`).
    HdmiSignal(HdmiSignalField),
    QuickSelect,
    Firmware,
    DynamicEq,
    DynamicVolume,
    MultEq,
    ReferenceLevel,
    Lfe,
    SoundDetail(SoundDetailKind),
    DeviceDetail(DeviceDetailKind),
    Zone2Setting(Zone2SettingKind),
    SpeakerSetup(SpeakerSetupKind),
    MenuMask(MenuMask),
    SetupValues(SetupQuery),
    /// One setup value: the query that reads it, answered only by that value's own line.
    SetupValue(SetupValueKind),
    Eco,
    Dimmer,
    AutoStandby,
    /// Whether the on-screen setup menu is open.
    OnScreenMenu,
    Zone2QuickSelect,
    /// The whole sound mode menu, all categories.
    SoundModeMenu,
    SoundModeCategory,
}

/// A group of state lines that answer a query or follow a relative command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeFamily {
    SystemPower,
    ZonePower(Zone),
    ZoneVolume(Zone),
    ZoneMute(Zone),
    ZoneSource(Zone),
    /// Power, volume or source of zone 2.
    Zone2Status,
    Sleep(Zone),
    QuickSelect(Zone),
    SoundMode,
    ToneControl,
    Bass,
    Treble,
    SubwooferLevel,
    SubwooferMode,
    DiracActiveSlot,
    DiracSlots,
    DiracLayoutChanges,
    DiracSlotsPerSource,
    SampleRate,
    ChannelLayout,
    /// `OPINFINS`: the channels of the input signal.
    InputChannels,
    /// `OPINFASP`: the speakers in use.
    ActiveSpeakers,
    Resolution,
    SourceName,
    SourceUsage,
    SourceConnector(ConnectorKind),
    SourceInputMode,
    SourceLevel,
    SourceHdcp,
    SourceSignalFormat,
    /// A resolution list is completed by its `END` line.
    HdmiTelevision(HdmiOutput, HdmiTelevisionField),
    HdmiSignal(HdmiSignalField),
    Firmware,
    DynamicEq,
    DynamicVolume,
    MultEq,
    ReferenceLevel,
    Lfe,
    Eco,
    Dimmer,
    AutoStandby,
    OnScreenMenu,
    SoundDetail(SoundDetailKind),
    DeviceDetail(DeviceDetailKind),
    Zone2Setting(Zone2SettingKind),
    SpeakerSetup(SpeakerSetupKind),
    SetupValues(SetupQuery),
    SetupValue(SetupValueKind),
    MenuMask(MenuMask),
    /// The level of one channel, as listed after a channel step.
    ChannelLevel(KnownChannel),
    /// Completed by `OPSMLALL END`, so the whole list has arrived.
    SoundModeMenu,
    SoundModeCategory,
    /// A category selector's answer: the default mode, or only the new category when the
    /// default has the same token as the current mode (no `MS` line then, probe 2026-10-24).
    SoundModeOrCategory,
}

impl ChangeFamily {
    pub fn contains(self, change: &StateChange) -> bool {
        match (self, change) {
            (Self::HdmiTelevision(wanted, field), change) => {
                television_field(change).is_some_and(|answer| answer == (wanted, field))
            }
            (Self::HdmiSignal(field), change) => signal_field(change) == Some(field),
            (Self::SystemPower, StateChange::SystemPower { .. }) => true,
            (Self::ZonePower(wanted), StateChange::ZonePower { zone, .. })
            | (Self::ZoneVolume(wanted), StateChange::ZoneVolume { zone, .. })
            | (Self::ZoneMute(wanted), StateChange::ZoneMute { zone, .. })
            | (Self::ZoneSource(wanted), StateChange::ZoneSource { zone, .. })
            | (Self::Sleep(wanted), StateChange::Sleep { zone, .. })
            | (Self::QuickSelect(wanted), StateChange::QuickSelect { zone, .. }) => *zone == wanted,
            (
                Self::Zone2Status,
                StateChange::ZonePower { zone, .. }
                | StateChange::ZoneVolume { zone, .. }
                | StateChange::ZoneSource { zone, .. },
            ) => *zone == Zone::Zone2,
            (Self::SoundMode, StateChange::SoundMode(_))
            | (Self::ToneControl, StateChange::ToneControl(_))
            | (Self::Bass, StateChange::Bass(_))
            | (Self::Treble, StateChange::Treble(_))
            | (Self::SubwooferLevel, StateChange::SubwooferLevel { .. })
            | (Self::SubwooferMode, StateChange::SubwooferMode(_))
            | (Self::DiracActiveSlot, StateChange::DiracActiveSlot(_))
            | (
                Self::DiracSlots,
                StateChange::DiracSlotName { .. }
                | StateChange::DiracSlotFilterLoaded { .. }
                | StateChange::DiracSlotFilterType { .. },
            )
            | (Self::DiracLayoutChanges, StateChange::DiracLayoutChanged { .. })
            | (Self::DiracSlotsPerSource, StateChange::DiracSlotOfSource { .. })
            | (Self::SampleRate, StateChange::SampleRate(_))
            | (Self::ChannelLayout, StateChange::ChannelLayout(_))
            | (Self::InputChannels, StateChange::InputChannels(_))
            | (Self::ActiveSpeakers, StateChange::ActiveSpeakers(_))
            | (
                Self::Resolution,
                StateChange::InputResolution(_) | StateChange::OutputResolution(_),
            )
            | (Self::SourceName, StateChange::SourceName { .. })
            | (Self::SourceUsage, StateChange::SourceUsage { .. })
            | (Self::SourceInputMode, StateChange::SourceInputMode { .. })
            | (Self::SourceLevel, StateChange::SourceLevel { .. })
            | (Self::SourceHdcp, StateChange::SourceHdcpListEnd)
            | (Self::SourceSignalFormat, StateChange::SourceSignalFormatListEnd)
            | (Self::Firmware, StateChange::Firmware { .. })
            | (Self::DynamicEq, StateChange::DynamicEq(_))
            | (Self::DynamicVolume, StateChange::DynamicVolume(_))
            | (Self::MultEq, StateChange::MultEq(_))
            | (Self::ReferenceLevel, StateChange::ReferenceLevel(_))
            | (Self::Lfe, StateChange::Lfe(_))
            | (Self::Eco, StateChange::Eco(_))
            | (Self::Dimmer, StateChange::Dimmer(_))
            | (Self::AutoStandby, StateChange::AutoStandby(_))
            | (Self::OnScreenMenu, StateChange::OnScreenMenu(_)) => true,
            (Self::SoundDetail(kind), StateChange::SoundDetail(detail)) => detail.kind() == kind,
            (Self::SourceConnector(wanted), StateChange::SourceConnector { kind, .. }) => {
                *kind == wanted
            }
            (Self::DeviceDetail(kind), StateChange::DeviceDetail(detail)) => {
                detail.kind().answering_query() == kind.answering_query()
            }
            (Self::Zone2Setting(kind), StateChange::Zone2Setting(setting)) => {
                setting.kind() == kind
            }
            (Self::SpeakerSetup(kind), StateChange::SpeakerSetupEnd(ended)) => *ended == kind,
            (Self::SpeakerSetup(kind), StateChange::SpeakerSetup(line)) => {
                !kind.has_end_marker() && line.kind() == kind
            }
            (Self::MenuMask(wanted), StateChange::MenuMask { mask, .. }) => *mask == wanted,
            (Self::SetupValues(query), StateChange::SetupListEnd(ended)) => *ended == query,
            (Self::SetupValues(query), StateChange::SetupValue(line)) => {
                !query.has_end_marker() && query.reads(line.kind)
            }
            // On or off comes first and tells the picture only with the source behind it.
            (Self::SetupValue(SetupValueKind::VideoSelect), StateChange::SetupValue(line)) => {
                line.kind == SetupValueKind::VideoSelectSource
            }
            (Self::SetupValue(kind), StateChange::SetupValue(line)) => line.kind == kind,
            (Self::SoundModeMenu, StateChange::SoundModeMenuEnd)
            | (Self::SoundModeCategory, StateChange::SoundModeCategory(_))
            | (
                Self::SoundModeOrCategory,
                StateChange::SoundMode(_) | StateChange::SoundModeCategory(_),
            ) => true,
            (Self::ChannelLevel(wanted), StateChange::ChannelVolume { channel, .. }) => {
                *channel == Channel::Known(wanted)
            }
            _ => false,
        }
    }
}

/// Which incoming state line confirms that the receiver carried out a command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfirmationRule {
    /// Only this exact line confirms: a sound-mode set, for example, first echoes the old mode.
    Exact(StateChange),
    /// Any line of the family confirms (queries, relative steps).
    Family(ChangeFamily),
    /// The receiver answers nothing, so no line confirms. Only for commands that set no value
    /// (the menu keys): a value set always needs an echo or a `Command::query_after`.
    Unanswered,
}

impl ConfirmationRule {
    pub fn is_confirmed_by(&self, change: &StateChange) -> bool {
        match self {
            Self::Exact(expected) => expected == change,
            Self::Family(family) => family.contains(change),
            Self::Unanswered => false,
        }
    }
}

/// Commands with the same key replace each other while queued; only the latest is sent.
/// Steps never coalesce: replacing a queued absolute volume with a step would land elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoalescingKey {
    Volume(Zone),
}

impl CoalescingKey {
    /// Whether `command` moves the value this key sets. A newer set must not take an older
    /// set's place in front of such a command, or it would no longer be the last word. A quick
    /// select can hold a volume, and a zone switched on may take a power-on volume; a source
    /// switches zone 2 on, as does the start of All Zone Stereo, and zone 2's volume level can fix
    /// its volume.
    pub fn is_moved_by(self, command: &Command) -> bool {
        let Self::Volume(zone) = self;
        match command {
            Command::StepVolume { zone: moved, .. }
            | Command::QuickSelectRecall { zone: moved, .. }
            | Command::ZonePower {
                zone: moved,
                on: true,
            } => zone == *moved,
            Command::SystemPower { on: true } => true,
            Command::SelectSource { zone: moved, .. } => {
                zone == Zone::Zone2 && *moved == Zone::Zone2
            }
            Command::SetSetupValue { kind, value } => {
                let moves_zone2 = *kind == SetupValueKind::Zone2VolumeLevel
                    || starts_all_zone_stereo(*kind, value);
                zone == Zone::Zone2 && moves_zone2
            }
            _ => false,
        }
    }
}

impl QueryTarget {
    fn family(self) -> ChangeFamily {
        match self {
            Self::SystemPower => ChangeFamily::SystemPower,
            Self::MainZonePower => ChangeFamily::ZonePower(Zone::Main),
            Self::MainVolume => ChangeFamily::ZoneVolume(Zone::Main),
            Self::MainSource => ChangeFamily::ZoneSource(Zone::Main),
            Self::Zone2 => ChangeFamily::Zone2Status,
            Self::Mute(zone) => ChangeFamily::ZoneMute(zone),
            Self::Sleep(zone) => ChangeFamily::Sleep(zone),
            Self::SoundMode => ChangeFamily::SoundMode,
            Self::ToneControl => ChangeFamily::ToneControl,
            Self::Bass => ChangeFamily::Bass,
            Self::Treble => ChangeFamily::Treble,
            Self::SubwooferLevels => ChangeFamily::SubwooferLevel,
            Self::SubwooferMode => ChangeFamily::SubwooferMode,
            Self::DiracSlot => ChangeFamily::DiracActiveSlot,
            Self::DiracSlots => ChangeFamily::DiracSlots,
            Self::DiracLayoutChanges => ChangeFamily::DiracLayoutChanges,
            Self::DiracSlotsPerSource => ChangeFamily::DiracSlotsPerSource,
            Self::SampleRate => ChangeFamily::SampleRate,
            Self::ChannelLayout => ChangeFamily::ChannelLayout,
            Self::InputChannels => ChangeFamily::InputChannels,
            Self::ActiveSpeakers => ChangeFamily::ActiveSpeakers,
            Self::Resolution => ChangeFamily::Resolution,
            Self::SourceNames => ChangeFamily::SourceName,
            Self::SourceUsage => ChangeFamily::SourceUsage,
            Self::SourceConnectors(kind) => ChangeFamily::SourceConnector(kind),
            Self::SourceInputModes => ChangeFamily::SourceInputMode,
            Self::SourceLevels => ChangeFamily::SourceLevel,
            Self::SourceHdcp => ChangeFamily::SourceHdcp,
            Self::SourceSignalFormats => ChangeFamily::SourceSignalFormat,
            Self::HdmiTelevision(output, field) => ChangeFamily::HdmiTelevision(output, field),
            Self::HdmiSignal(field) => ChangeFamily::HdmiSignal(field),
            Self::QuickSelect => ChangeFamily::QuickSelect(Zone::Main),
            Self::Firmware => ChangeFamily::Firmware,
            Self::DynamicEq => ChangeFamily::DynamicEq,
            Self::DynamicVolume => ChangeFamily::DynamicVolume,
            Self::MultEq => ChangeFamily::MultEq,
            Self::ReferenceLevel => ChangeFamily::ReferenceLevel,
            Self::Lfe => ChangeFamily::Lfe,
            Self::Eco => ChangeFamily::Eco,
            Self::Dimmer => ChangeFamily::Dimmer,
            Self::AutoStandby => ChangeFamily::AutoStandby,
            Self::OnScreenMenu => ChangeFamily::OnScreenMenu,
            Self::SoundDetail(kind) => ChangeFamily::SoundDetail(kind),
            Self::DeviceDetail(kind) => ChangeFamily::DeviceDetail(kind),
            Self::Zone2Setting(kind) => ChangeFamily::Zone2Setting(kind),
            Self::SpeakerSetup(kind) => ChangeFamily::SpeakerSetup(kind),
            Self::SetupValues(query) => ChangeFamily::SetupValues(query),
            Self::MenuMask(mask) => ChangeFamily::MenuMask(mask),
            Self::SetupValue(kind) => ChangeFamily::SetupValue(kind),
            Self::Zone2QuickSelect => ChangeFamily::QuickSelect(Zone::Zone2),
            Self::SoundModeMenu => ChangeFamily::SoundModeMenu,
            Self::SoundModeCategory => ChangeFamily::SoundModeCategory,
        }
    }
}

impl Command {
    /// For denon-core's own use; `ConfirmationRule` is not part of the application surface.
    #[doc(hidden)]
    pub fn confirmation(&self) -> ConfirmationRule {
        let expected = match self {
            Self::ZonePower { zone, on } => StateChange::ZonePower {
                zone: *zone,
                on: *on,
            },
            Self::SystemPower { on } => StateChange::SystemPower { on: *on },
            Self::SetVolume { zone, volume } => StateChange::ZoneVolume {
                zone: *zone,
                volume: *volume,
            },
            Self::StepVolume { zone, .. } => {
                return ConfirmationRule::Family(ChangeFamily::ZoneVolume(*zone));
            }
            Self::Mute { zone, muted } => StateChange::ZoneMute {
                zone: *zone,
                muted: *muted,
            },
            Self::SelectSource { zone, source } => StateChange::ZoneSource {
                zone: *zone,
                source: source.clone(),
            },
            Self::SelectSoundMode(mode) => StateChange::SoundMode(mode.clone()),
            Self::SetAudyssey(setting) => setting.state_change(),
            Self::ToneControl(on) => StateChange::ToneControl(*on),
            Self::Bass(decibels) => StateChange::Bass(*decibels),
            Self::Treble(decibels) => StateChange::Treble(*decibels),
            Self::SubwooferLevel { index, level } => StateChange::SubwooferLevel {
                index: *index,
                level: *level,
            },
            Self::SubwooferMode(on) => StateChange::SubwooferMode(*on),
            Self::DiracSlot(slot) => StateChange::DiracActiveSlot(*slot),
            Self::QuickSelectRecall { zone, slot } => StateChange::QuickSelect {
                zone: *zone,
                slot: *slot,
            },
            Self::Sleep { zone, minutes } => StateChange::Sleep {
                zone: *zone,
                timer: minutes.map_or(SleepTimer::Off, SleepTimer::Minutes),
            },
            Self::Lfe(decibels) => StateChange::Lfe(*decibels),
            Self::Dimmer(level) => StateChange::Dimmer(DimmerLevel::Known(*level)),
            Self::AutoStandby(setting) => StateChange::AutoStandby(AutoStandby::Known(*setting)),
            Self::Zone2Bass(decibels) => StateChange::Zone2Setting(Zone2Setting::Bass(*decibels)),
            Self::Zone2Treble(decibels) => {
                StateChange::Zone2Setting(Zone2Setting::Treble(*decibels))
            }
            Self::Zone2ChannelLevel { channel, decibels } => {
                StateChange::Zone2Setting(Zone2Setting::ChannelLevel {
                    channel: *channel,
                    decibels: *decibels,
                })
            }
            Self::SpeakerLevel { channel, level } => {
                StateChange::SpeakerSetup(SpeakerSetupLine::Level {
                    channel: Channel::Known(*channel),
                    level: *level,
                })
            }
            Self::SpeakerDistance { channel, raw } => {
                StateChange::SpeakerSetup(SpeakerSetupLine::Distance {
                    channel: Channel::Known(*channel),
                    raw: *raw,
                })
            }
            Self::Crossover { group, hertz } => {
                StateChange::SpeakerSetup(SpeakerSetupLine::Crossover {
                    group: *group,
                    setting: CrossoverSetting::Hertz(*hertz),
                })
            }
            Self::TactileTransducer(on) => {
                StateChange::SpeakerSetup(SpeakerSetupLine::TactileTransducerOn(*on))
            }
            Self::TactileTransducerLevel(decibels) => {
                StateChange::SpeakerSetup(SpeakerSetupLine::TactileTransducerLevel(*decibels))
            }
            Self::TactileTransducerLowPass(hertz) => {
                StateChange::SpeakerSetup(SpeakerSetupLine::TactileTransducerLowPass(*hertz))
            }
            Self::SetSoundDetail(detail) => StateChange::SoundDetail(*detail),
            Self::SetZone2Setting(setting) => StateChange::Zone2Setting(*setting),
            Self::SetDeviceDetail(detail) => StateChange::DeviceDetail(*detail),
            Self::SetSetupValue { kind, value } => {
                StateChange::SetupValue(SetupLine::single(*kind, value))
            }
            Self::SetEqualizerCurve(curve) => StateChange::SetupValue(curve.setup_line()),
            Self::SetTriggerEntry { entry, is_on } => {
                StateChange::SetupValue(entry.setup_line(*is_on))
            }
            Self::SetSourceName { source, name } => StateChange::SourceName {
                source: source.clone(),
                name: name.as_str().to_owned(),
            },
            Self::SetSourceUsage { source, used } => StateChange::SourceUsage {
                source: source.clone(),
                used: *used,
            },
            Self::SetSourceConnector {
                source,
                kind,
                connector,
            } => StateChange::SourceConnector {
                source: source.clone(),
                kind: *kind,
                connector: *connector,
            },
            Self::SetSourceInputMode { source, mode } => StateChange::SourceInputMode {
                source: source.clone(),
                mode: mode.clone(),
            },
            Self::SetSourceLevel { source, decibels } => StateChange::SourceLevel {
                source: source.clone(),
                decibels: *decibels,
            },
            Self::SetSourceHdcp { source, setting } => StateChange::SourceHdcp {
                source: source.clone(),
                setting: setting.clone(),
            },
            Self::SetSourceSignalFormat { source, format } => StateChange::SourceSignalFormat {
                source: source.clone(),
                format: format.clone(),
            },
            Self::SelectSoundModeCategory(_) => {
                return ConfirmationRule::Family(ChangeFamily::SoundModeOrCategory);
            }
            Self::StepSoundMode { .. } => {
                return ConfirmationRule::Family(ChangeFamily::SoundMode);
            }
            Self::StepChannelLevel { channel, .. } => {
                return ConfirmationRule::Family(ChangeFamily::ChannelLevel(*channel));
            }
            Self::MenuKey(_) => return ConfirmationRule::Unanswered,
            Self::OnScreenMenu { open } => StateChange::OnScreenMenu(*open),
            Self::Query(target) => return ConfirmationRule::Family(target.family()),
        };
        ConfirmationRule::Exact(expected)
    }

    /// A query to send right after this set: the receiver echoes a level set only for the
    /// playing source (2026-12-11), so the list answers for the others. A menu set of the state
    /// the menu already has gets no echo (probes 2026-12-13), and the app's state may be
    /// stale (the menu also closes by timeout and from the remote), so the answer confirms it.
    /// The same holds for a setup menu setting: an X3800H sent no line when the power-on volume,
    /// the volume limit and the screen saver were changed in its own menu (2026-12-19; it did for
    /// HDMI pass-through on 2026-12-26), and the answer also brings the true value when a set is
    /// refused.
    /// Not for All Zone Stereo: the receiver tells its start and stop by itself, and answers the
    /// query with a burst of sound lines.
    pub fn query_after(&self) -> Option<QueryTarget> {
        match self {
            Self::SetSourceLevel { .. } => Some(QueryTarget::SourceLevels),
            Self::OnScreenMenu { .. } => Some(QueryTarget::OnScreenMenu),
            Self::SetSetupValue { kind, .. } if *kind != SetupValueKind::AllZoneStereo => {
                set_form(*kind).map(|(_, query)| QueryTarget::SetupValues(query))
            }
            Self::SetTriggerEntry { .. } => {
                Some(QueryTarget::SetupValues(SetupQuery::TriggerAssignments))
            }
            _ => None,
        }
    }

    /// For denon-core's own use; `CoalescingKey` is not part of the application surface.
    #[doc(hidden)]
    pub fn coalescing_key(&self) -> Option<CoalescingKey> {
        match self {
            Self::SetVolume { zone, .. } => Some(CoalescingKey::Volume(*zone)),
            _ => None,
        }
    }
}

/// The output and field a TV line answers.
fn television_field(change: &StateChange) -> Option<(HdmiOutput, HdmiTelevisionField)> {
    let answer = match change {
        StateChange::HdmiInterface { output, .. } => (*output, HdmiTelevisionField::Interface),
        StateChange::HdmiTelevisionHdr { output, .. } => (*output, HdmiTelevisionField::Hdr),
        StateChange::HdmiResolutionsEnd { output } => (*output, HdmiTelevisionField::Resolutions),
        StateChange::HdmiFeatures { output, .. } => (*output, HdmiTelevisionField::Features),
        StateChange::HdmiMaxFrl { output, .. } => (*output, HdmiTelevisionField::MaxFrl),
        _ => return None,
    };
    Some(answer)
}

fn signal_field(change: &StateChange) -> Option<HdmiSignalField> {
    let field = match change {
        StateChange::HdmiSignalHdr { .. } => HdmiSignalField::Hdr,
        StateChange::HdmiColourSpace(_) => HdmiSignalField::ColourSpace,
        StateChange::HdmiPixelDepth(_) => HdmiSignalField::PixelDepth,
        StateChange::HdmiColorimetry(_) => HdmiSignalField::Colorimetry,
        StateChange::HdmiSignalFrl { .. } => HdmiSignalField::Frl,
        _ => return None,
    };
    Some(field)
}
