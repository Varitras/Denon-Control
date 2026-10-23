use crate::change::{SleepTimer, SoundMode, Source, StateChange, Zone};
use crate::{ChannelLevel, Volume};

/// A request to the receiver. Set commands are only those whose echo was verified on a device;
/// families without an echo (Dynamic EQ/Volume, MultEQ, reference level, channel levels, zone 2
/// source) are left out because the program could never confirm them.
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
    /// Input source of the main zone.
    SelectSource {
        source: Source,
    },
    SelectSoundMode(SoundMode),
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
    /// Recalls a quick select slot of the main zone; storing a slot is deliberately impossible.
    QuickSelectRecall(u8),
    /// `None` switches the sleep timer off.
    Sleep {
        zone: Zone,
        minutes: Option<u16>,
    },
    Query(QueryTarget),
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
    SampleRate,
    ChannelLayout,
    /// Input and output video resolution.
    Resolution,
    SourceNames,
    SourceUsage,
    QuickSelect,
    Firmware,
    DynamicEq,
    DynamicVolume,
    MultEq,
    ReferenceLevel,
    CinemaEq,
    LoudnessManagement,
    Lfe,
    DynamicCompression,
    Eco,
    Dimmer,
    AutoStandby,
    Zone2QuickSelect,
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
    SampleRate,
    ChannelLayout,
    Resolution,
    SourceName,
    SourceUsage,
    Firmware,
    DynamicEq,
    DynamicVolume,
    MultEq,
    ReferenceLevel,
    CinemaEq,
    LoudnessManagement,
    Lfe,
    DynamicCompression,
    Eco,
    Dimmer,
    AutoStandby,
}

impl ChangeFamily {
    pub fn contains(self, change: &StateChange) -> bool {
        match (self, change) {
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
            | (Self::SampleRate, StateChange::SampleRate(_))
            | (Self::ChannelLayout, StateChange::ChannelLayout(_))
            | (
                Self::Resolution,
                StateChange::InputResolution(_) | StateChange::OutputResolution(_),
            )
            | (Self::SourceName, StateChange::SourceName { .. })
            | (Self::SourceUsage, StateChange::SourceUsage { .. })
            | (Self::Firmware, StateChange::Firmware { .. })
            | (Self::DynamicEq, StateChange::DynamicEq(_))
            | (Self::DynamicVolume, StateChange::DynamicVolume(_))
            | (Self::MultEq, StateChange::MultEq(_))
            | (Self::ReferenceLevel, StateChange::ReferenceLevel(_))
            | (Self::CinemaEq, StateChange::CinemaEq(_))
            | (Self::LoudnessManagement, StateChange::LoudnessManagement(_))
            | (Self::Lfe, StateChange::Lfe(_))
            | (Self::DynamicCompression, StateChange::DynamicCompression(_))
            | (Self::Eco, StateChange::Eco(_))
            | (Self::Dimmer, StateChange::Dimmer(_))
            | (Self::AutoStandby, StateChange::AutoStandby(_)) => true,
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
}

impl ConfirmationRule {
    pub fn is_confirmed_by(&self, change: &StateChange) -> bool {
        match self {
            Self::Exact(expected) => expected == change,
            Self::Family(family) => family.contains(change),
        }
    }
}

/// Commands with the same key replace each other while queued; only the latest is sent.
/// Steps never coalesce: replacing a queued absolute volume with a step would land elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CoalescingKey {
    Volume(Zone),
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
            Self::SampleRate => ChangeFamily::SampleRate,
            Self::ChannelLayout => ChangeFamily::ChannelLayout,
            Self::Resolution => ChangeFamily::Resolution,
            Self::SourceNames => ChangeFamily::SourceName,
            Self::SourceUsage => ChangeFamily::SourceUsage,
            Self::QuickSelect => ChangeFamily::QuickSelect(Zone::Main),
            Self::Firmware => ChangeFamily::Firmware,
            Self::DynamicEq => ChangeFamily::DynamicEq,
            Self::DynamicVolume => ChangeFamily::DynamicVolume,
            Self::MultEq => ChangeFamily::MultEq,
            Self::ReferenceLevel => ChangeFamily::ReferenceLevel,
            Self::CinemaEq => ChangeFamily::CinemaEq,
            Self::LoudnessManagement => ChangeFamily::LoudnessManagement,
            Self::Lfe => ChangeFamily::Lfe,
            Self::DynamicCompression => ChangeFamily::DynamicCompression,
            Self::Eco => ChangeFamily::Eco,
            Self::Dimmer => ChangeFamily::Dimmer,
            Self::AutoStandby => ChangeFamily::AutoStandby,
            Self::Zone2QuickSelect => ChangeFamily::QuickSelect(Zone::Zone2),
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
            Self::SelectSource { source } => StateChange::ZoneSource {
                zone: Zone::Main,
                source: source.clone(),
            },
            Self::SelectSoundMode(mode) => StateChange::SoundMode(mode.clone()),
            Self::ToneControl(on) => StateChange::ToneControl(*on),
            Self::Bass(decibels) => StateChange::Bass(*decibels),
            Self::Treble(decibels) => StateChange::Treble(*decibels),
            Self::SubwooferLevel { index, level } => StateChange::SubwooferLevel {
                index: *index,
                level: *level,
            },
            Self::SubwooferMode(on) => StateChange::SubwooferMode(*on),
            Self::DiracSlot(slot) => StateChange::DiracActiveSlot(*slot),
            Self::QuickSelectRecall(slot) => StateChange::QuickSelect {
                zone: Zone::Main,
                slot: *slot,
            },
            Self::Sleep { zone, minutes } => StateChange::Sleep {
                zone: *zone,
                timer: minutes.map_or(SleepTimer::Off, SleepTimer::Minutes),
            },
            Self::Query(target) => return ConfirmationRule::Family(target.family()),
        };
        ConfirmationRule::Exact(expected)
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
