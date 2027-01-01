use std::fmt::Display;
use std::ops::RangeInclusive;

use super::parse::{FIRST_SUBWOOFER, OFF, ON, SOURCE_DELETED, SOURCE_IN_USE, STANDBY, parse_line};
use crate::change::{KnownSoundModeCategory, KnownSource, SoundMode, Source, StateChange, Zone};
use crate::command::{Command, MenuKey, QueryTarget};
use crate::device_detail::SETTABLE_DEVICE_DETAILS;
use crate::equalizer::{
    EQUALIZER_TENTHS, EqualizerCurve, equalizer_decibels, is_on_a_step, takes_equalizer_curves,
};
use crate::hdmi_diagnostics::offers_hdmi_diagnostics;
use crate::hdmi_info::{HdmiOutput, HdmiSignalField, HdmiTelevisionField};
use crate::level::LEVEL_ZERO;
use crate::setup_value::{SetupQuery, is_settable_setup_value, set_form, set_line};
use crate::sound_detail::SETTABLE_SOUND_DETAILS;
use crate::sound_mode_menu::is_directly_settable;
use crate::source_setup::ConnectorKind;
use crate::source_setup::{HDMI_SETTING_SOURCES, SOURCE_LEVEL_DECIBELS};
use crate::speaker_setup::{MAXIMUM_DISTANCE_RAW, TACTILE_LEVEL_DECIBELS, offered_crossover_hertz};
use crate::trigger::takes_trigger_sets;
use crate::volume::{DECIBEL_OFFSET, MAXIMUM_SET_VOLUME};
use crate::zone2_setting::{
    SETTABLE_ZONE2_SETTINGS, ZONE2_BASS_TREBLE_DECIBELS, ZONE2_CHANNEL_LEVEL_DECIBELS, Zone2Setting,
};
use crate::{Capabilities, ChannelLevel, ProtocolError, Volume};

const CAPABILITIES_UNKNOWN: &str = "capabilities not yet known";
const NO_DIRAC: &str = "Dirac Live is not available on this model";
const NO_AUDYSSEY: &str = "Audyssey cannot be set on this model";
const NO_ZONE2: &str = "zone 2 is not available on this model";
const NO_HDMI_DIAGNOSTICS: &str = "the HDMI diagnostics were never tried on this model";
const FOLLOW_MAIN_ZONE: &str = "following the main zone is a zone 2 source";
const SOURCE_NOT_IN_SHEET: &str = "source token is not in the protocol sheet";
const NO_TV_IN_ZONE2: &str = "zone 2 does not offer the TV input";
const SOUND_MODE_NOT_IN_SHEET: &str = "sound mode token is not in the protocol sheet";
const SOUND_MODE_NOT_SETTABLE: &str =
    "the receiver ignores this sound mode as a direct set; select it from its menu";
const ZONE2_WHOLE_DECIBELS: &str = "zone 2 accepts whole dB only";
const FORBIDDEN_LINE: &str = "line contains a forbidden fragment";
const NOT_SETTABLE: &str = "this value is not settable through this command";
const VALUE_NOT_IN_SHEET: &str = "value is not in the protocol sheet";
const NO_EQUALIZER_CURVE: &str = "the receiver has no graphic EQ curve for this speaker";
const EQUALIZER_BETWEEN_STEPS: &str = "the graphic EQ takes steps of 0.5 dB only";
const CONNECTOR_NOT_IN_LIST: &str = "this connector belongs to another list";
const CONNECTOR_READ_ONLY: &str = "this connector is only read, never set";
const INPUT_MODE_NOT_MEASURED: &str = "the receiver's token for this input mode is not known";
const SOURCE_NAME: &str = "SSFUN";
const SOURCE_USAGE: &str = "SSSOD";
const SOURCE_INPUT_MODE: &str = "SSIPM";
const SOURCE_LEVEL: &str = "SSSLV";
const SOURCE_HDCP: &str = "SSHDC";
const SOURCE_SIGNAL_FORMAT: &str = "SS48K";
const HDMI_VALUE_NOT_MEASURED: &str = "the receiver's set for this HDMI value was never measured";
const HDMI_SOURCE_READ_ONLY: &str = "this source's HDMI settings are only read";

const FORBIDDEN_FRAGMENTS: &[&str] = &["CVZRL", "MEMORY", "formiPhoneApp", "\r", "\n"];

/// The receiver operates bass and treble only within -6..+6 dB (`44`-`56`).
pub const BASS_TREBLE_DECIBELS: RangeInclusive<i8> = -6..=6;
/// Subwoofer and channel levels: `38`-`62`, i.e. -12 to +12 dB; `00` (subwoofer off) is not
/// offered.
pub const LEVEL_LIMIT_DECIBELS: f32 = 12.0;
pub const SUBWOOFER_INDICES: RangeInclusive<u8> = 1..=4;
pub const DIRAC_SLOTS: RangeInclusive<u8> = 1..=3;
pub const QUICK_SELECT_SLOTS: RangeInclusive<u8> = 1..=5;
pub const SLEEP_MINUTES: RangeInclusive<u16> = 1..=120;
/// `PSLFE 00`-`10`: 0 to -10 dB.
pub const LFE_DECIBELS: RangeInclusive<i8> = -10..=0;

const SYSTEM_POWER: &str = "PW";
const STEP_UP: &str = "UP";
const STEP_DOWN: &str = "DOWN";
const SOUND_MODE: &str = "MS";
const MODE_STEP_FORWARD: &str = "RIGHT";
const MODE_STEP_BACK: &str = "LEFT";
const TONE_CONTROL: &str = "PSTONE CTRL ";
const BASS: &str = "PSBAS ";
const TREBLE: &str = "PSTRE ";
const SUBWOOFER_LEVEL: &str = "PSSWL";
const SUBWOOFER_MODE: &str = "PSSWR ";
const DIRAC_SLOT: &str = "PSDIRAC ";
const LFE: &str = "PSLFE ";
const DIMMER: &str = "DIM ";
const AUTO_STANDBY: &str = "STBY";
const CHANNEL_LEVEL: &str = "CV";
const SPEAKER_LEVEL: &str = "SSLEV";
const SPEAKER_DISTANCE: &str = "SSSDE";
const CROSSOVER: &str = "SSCFR";
const TACTILE_TRANSDUCER: &str = "SSTTR ";
const TACTILE_LEVEL: &str = "SSTTRLEV ";
const TACTILE_LOW_PASS: &str = "SSTTRLPF ";
const ON_SCREEN_MENU: &str = "MNMEN ";
const DISTANCE_MINIMUM_RAW: u16 = 0;

enum Requirement {
    Dirac,
    Audyssey,
    Zone2,
    HdmiDiagnostics,
}

impl Requirement {
    fn of_query(query: SetupQuery) -> Option<Self> {
        if query.needs_hdmi_diagnostics() {
            return Some(Self::HdmiDiagnostics);
        }
        query.needs_zone2().then_some(Self::Zone2)
    }

    fn check(self, capabilities: Option<&Capabilities>) -> Result<(), ProtocolError> {
        let known = capabilities.ok_or_else(|| unsupported(CAPABILITIES_UNKNOWN))?;
        let (available, reason) = match self {
            Self::Dirac => (known.has_dirac, NO_DIRAC),
            // The X3800H names Audyssey beside Dirac and took none of its sets (2026-10-23).
            Self::Audyssey => (known.has_audyssey && !known.has_dirac, NO_AUDYSSEY),
            Self::Zone2 => (known.has_zone2(), NO_ZONE2),
            Self::HdmiDiagnostics => (offers_hdmi_diagnostics(capabilities), NO_HDMI_DIAGNOSTICS),
        };
        if !available {
            return Err(unsupported(reason));
        }
        Ok(())
    }
}

fn unsupported(reason: &str) -> ProtocolError {
    ProtocolError::Unsupported {
        reason: reason.to_owned(),
    }
}

fn out_of_range(
    value: impl Display,
    minimum: impl Display,
    maximum: impl Display,
) -> ProtocolError {
    ProtocolError::OutOfRange {
        value: value.to_string(),
        minimum: minimum.to_string(),
        maximum: maximum.to_string(),
    }
}

fn zone_requirement(zone: Zone) -> Option<Requirement> {
    match zone {
        Zone::Main => None,
        Zone::Zone2 => Some(Requirement::Zone2),
    }
}

fn requirement(command: &Command) -> Option<Requirement> {
    match command {
        Command::ZonePower { zone, .. }
        | Command::SetVolume { zone, .. }
        | Command::StepVolume { zone, .. }
        | Command::Mute { zone, .. }
        | Command::Sleep { zone, .. }
        | Command::SelectSource { zone, .. }
        | Command::QuickSelectRecall { zone, .. }
        | Command::Query(QueryTarget::Mute(zone) | QueryTarget::Sleep(zone)) => {
            zone_requirement(*zone)
        }
        Command::Zone2Bass(_)
        | Command::Zone2Treble(_)
        | Command::Zone2ChannelLevel { .. }
        | Command::SetZone2Setting(_)
        | Command::Query(
            QueryTarget::Zone2 | QueryTarget::Zone2QuickSelect | QueryTarget::Zone2Setting(_),
        ) => Some(Requirement::Zone2),
        Command::Query(QueryTarget::SetupValues(query)) => Requirement::of_query(*query),
        Command::Query(QueryTarget::SetupValue(kind)) => Requirement::of_query(kind.query()),
        Command::SetSetupValue { kind, .. } => {
            set_form(*kind).and_then(|(_, query)| Requirement::of_query(query))
        }
        Command::DiracSlot(_)
        | Command::Query(
            QueryTarget::DiracSlot
            | QueryTarget::DiracSlots
            | QueryTarget::DiracLayoutChanges
            | QueryTarget::DiracSlotsPerSource,
        ) => Some(Requirement::Dirac),
        Command::SetAudyssey(_) => Some(Requirement::Audyssey),
        Command::SystemPower { .. }
        | Command::SelectSoundMode(_)
        | Command::ToneControl(_)
        | Command::Bass(_)
        | Command::Treble(_)
        | Command::SubwooferLevel { .. }
        | Command::SubwooferMode(_)
        | Command::Lfe(_)
        | Command::Dimmer(_)
        | Command::AutoStandby(_)
        | Command::StepChannelLevel { .. }
        | Command::SpeakerLevel { .. }
        | Command::SpeakerDistance { .. }
        | Command::Crossover { .. }
        | Command::TactileTransducer(_)
        | Command::TactileTransducerLevel(_)
        | Command::TactileTransducerLowPass(_)
        | Command::SetSoundDetail(_)
        | Command::SetDeviceDetail(_)
        | Command::SetEqualizerCurve(_)
        | Command::SetTriggerEntry { .. }
        | Command::SetSourceName { .. }
        | Command::SetSourceUsage { .. }
        | Command::SetSourceConnector { .. }
        | Command::SetSourceInputMode { .. }
        | Command::SetSourceLevel { .. }
        | Command::SetSourceHdcp { .. }
        | Command::SetSourceSignalFormat { .. }
        | Command::SelectSoundModeCategory(_)
        | Command::StepSoundMode { .. }
        | Command::MenuKey(_)
        | Command::OnScreenMenu { .. }
        | Command::Query(
            QueryTarget::SystemPower
            | QueryTarget::MainZonePower
            | QueryTarget::MainVolume
            | QueryTarget::MainSource
            | QueryTarget::SoundMode
            | QueryTarget::ToneControl
            | QueryTarget::Bass
            | QueryTarget::Treble
            | QueryTarget::SubwooferLevels
            | QueryTarget::SubwooferMode
            | QueryTarget::SampleRate
            | QueryTarget::ChannelLayout
            | QueryTarget::InputChannels
            | QueryTarget::ActiveSpeakers
            | QueryTarget::Resolution
            | QueryTarget::SourceNames
            | QueryTarget::SourceUsage
            | QueryTarget::SourceConnectors(_)
            | QueryTarget::SourceInputModes
            | QueryTarget::SourceLevels
            | QueryTarget::SourceHdcp
            | QueryTarget::SourceSignalFormats
            | QueryTarget::HdmiTelevision(..)
            | QueryTarget::HdmiSignal(_)
            | QueryTarget::QuickSelect
            | QueryTarget::Firmware
            | QueryTarget::DynamicEq
            | QueryTarget::DynamicVolume
            | QueryTarget::MultEq
            | QueryTarget::ReferenceLevel
            | QueryTarget::Lfe
            | QueryTarget::Eco
            | QueryTarget::Dimmer
            | QueryTarget::AutoStandby
            | QueryTarget::OnScreenMenu
            | QueryTarget::SoundModeMenu
            | QueryTarget::SoundModeCategory
            | QueryTarget::SoundDetail(_)
            | QueryTarget::MenuMask(_)
            | QueryTarget::DeviceDetail(_)
            | QueryTarget::SpeakerSetup(_),
        ) => None,
    }
}

/// The sheet's selectors for the remote's mode buttons; the pure category's button is `DIRECT`.
fn category_selector(category: KnownSoundModeCategory) -> &'static str {
    match category {
        KnownSoundModeCategory::Movie => "MOVIE",
        KnownSoundModeCategory::Music => "MUSIC",
        KnownSoundModeCategory::Game => "GAME",
        KnownSoundModeCategory::Pure => "DIRECT",
    }
}

fn power_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "ZM",
        Zone::Zone2 => "Z2",
    }
}

fn volume_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "MV",
        Zone::Zone2 => "Z2",
    }
}

fn mute_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "MU",
        Zone::Zone2 => "Z2MU",
    }
}

fn source_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "SI",
        Zone::Zone2 => "Z2",
    }
}

fn quick_select_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "MSQUICK",
        Zone::Zone2 => "Z2QUICK",
    }
}

fn sleep_prefix(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "SLP",
        Zone::Zone2 => "Z2SLP",
    }
}

pub(crate) fn switch_token(on: bool) -> &'static str {
    if on { ON } else { OFF }
}

impl QueryTarget {
    /// The query line as measured on the receiver (without the trailing `\r`). For
    /// denon-core's own use; applications send `Command::Query`.
    #[doc(hidden)]
    pub fn telnet(&self) -> &'static str {
        match self {
            Self::SystemPower => "PW?",
            Self::MainZonePower => "ZM?",
            Self::MainVolume => "MV?",
            Self::MainSource => "SI?",
            Self::Zone2 => "Z2?",
            Self::Mute(Zone::Main) => "MU?",
            Self::Mute(Zone::Zone2) => "Z2MU?",
            Self::Sleep(Zone::Main) => "SLP?",
            Self::Sleep(Zone::Zone2) => "Z2SLP?",
            Self::SoundMode => "MS?",
            Self::ToneControl => "PSTONE CTRL ?",
            Self::Bass => "PSBAS ?",
            Self::Treble => "PSTRE ?",
            Self::SubwooferLevels => "PSSWL ?",
            Self::SubwooferMode => "PSSWR ?",
            Self::DiracSlot => "PSDIRAC ?",
            Self::DiracSlots => "OPDLS ?",
            Self::DiracLayoutChanges => "SSPRS ?",
            Self::DiracSlotsPerSource => "PCDIRAC ?",
            Self::SampleRate => "SSINFAISFSV ?",
            Self::ChannelLayout => "SSINFAISFOR ?",
            Self::InputChannels => "OPINFINS ?",
            Self::ActiveSpeakers => "OPINFASP ?",
            Self::Resolution => "SSINFSIGRES ?",
            Self::SourceNames => "SSFUN ?",
            Self::SourceUsage => "SSSOD ?",
            Self::SourceConnectors(ConnectorKind::Hdmi) => "SSHDM ?",
            Self::SourceConnectors(ConnectorKind::Digital) => "SSDIN ?",
            Self::SourceConnectors(ConnectorKind::Analog) => "SSANA ?",
            Self::SourceInputModes => "SSIPM ?",
            Self::SourceLevels => "SSSLV ?",
            Self::SourceHdcp => "SSHDC ?",
            Self::SourceSignalFormats => "SS48K ?",
            Self::HdmiTelevision(output, field) => television_query(*output, *field),
            Self::HdmiSignal(field) => signal_query(*field),
            Self::QuickSelect => "MSQUICK ?",
            Self::Firmware => "SSINFFRM ?",
            Self::DynamicEq => "PSDYNEQ ?",
            Self::DynamicVolume => "PSDYNVOL ?",
            Self::MultEq => "PSMULTEQ: ?",
            Self::ReferenceLevel => "PSREFLEV ?",
            Self::Lfe => "PSLFE ?",
            Self::Eco => "ECO?",
            Self::Dimmer => "DIM ?",
            Self::AutoStandby => "STBY?",
            Self::OnScreenMenu => "MNMEN?",
            Self::SoundDetail(kind) => kind.query(),
            Self::DeviceDetail(kind) => kind.answering_query(),
            Self::Zone2Setting(kind) => kind.query(),
            Self::SpeakerSetup(kind) => kind.query(),
            Self::SetupValues(query) => query.query(),
            Self::MenuMask(mask) => mask.query(),
            Self::SetupValue(kind) => kind.query().query(),
            Self::Zone2QuickSelect => "Z2QUICK ?",
            Self::SoundModeMenu => "OPSMLALL ?",
            Self::SoundModeCategory => "SSSMG ?",
        }
    }
}

impl MenuKey {
    /// The key's line as measured on the X3800H (without the trailing `\r`). For denon-core's
    /// own use; applications send `Command::MenuKey`.
    #[doc(hidden)]
    pub fn telnet(self) -> &'static str {
        match self {
            Self::CursorUp => "MNCUP",
            Self::CursorDown => "MNCDN",
            Self::CursorLeft => "MNCLT",
            Self::CursorRight => "MNCRT",
            Self::Enter => "MNENT",
            Self::Back => "MNRTN",
            Self::Options => "MNOPT",
            Self::Info => "MNINF",
            Self::ChannelLevel => "MNCHL",
        }
    }
}

/// The Telnet line for `command` (without the trailing `\r`), or why it must not be sent.
/// Capability-gated commands need `capabilities`; while they are unknown they are refused.
pub fn encode(
    command: &Command,
    capabilities: Option<&Capabilities>,
) -> Result<String, ProtocolError> {
    let maximum_volume = capabilities.and_then(|capabilities| capabilities.maximum_volume);
    encode_with_maximum_volume(command, capabilities, maximum_volume)
}

/// Like `encode`, with the main zone's volume limit given on its own: `MVMAX` arrives over
/// Telnet and applies even while the capabilities (Web Control device info) are unknown.
pub fn encode_with_maximum_volume(
    command: &Command,
    capabilities: Option<&Capabilities>,
    maximum_volume: Option<Volume>,
) -> Result<String, ProtocolError> {
    encode_line(command, capabilities, maximum_volume).and_then(refuse_forbidden)
}

/// The receiver ignores a slot it does not have (`MaxQuickSelect`), so the recall would only end
/// unconfirmed.
fn require_quick_select_slot(
    slot: u8,
    capabilities: Option<&Capabilities>,
) -> Result<(), ProtocolError> {
    let slots = capabilities.and_then(|capabilities| capabilities.quick_select_slots);
    match slots {
        Some(slots) if slot > slots => Err(unsupported(&format!(
            "this receiver has {slots} quick select slots"
        ))),
        _ => Ok(()),
    }
}

/// Last line of defence behind every encoding path: `CVZRL` resets all channel levels,
/// `MEMORY` overwrites a quick select slot, `formiPhoneApp` pages stall the HTTP server, and a
/// line break would smuggle in a second command.
fn refuse_forbidden(line: String) -> Result<String, ProtocolError> {
    let is_forbidden = FORBIDDEN_FRAGMENTS
        .iter()
        .any(|fragment| line.contains(fragment));
    if is_forbidden {
        return Err(unsupported(FORBIDDEN_LINE));
    }
    Ok(line)
}

fn encode_line(
    command: &Command,
    capabilities: Option<&Capabilities>,
    maximum_volume: Option<Volume>,
) -> Result<String, ProtocolError> {
    if let Some(requirement) = requirement(command) {
        requirement.check(capabilities)?;
    }
    match command {
        Command::ZonePower { zone, on } => {
            Ok(format!("{}{}", power_prefix(*zone), switch_token(*on)))
        }
        Command::SystemPower { on } => {
            let state = if *on { ON } else { STANDBY };
            Ok(format!("{SYSTEM_POWER}{state}"))
        }
        Command::SetVolume { zone, volume } => set_volume(*zone, *volume, maximum_volume),
        Command::StepVolume { zone, up } => {
            let direction = if *up { STEP_UP } else { STEP_DOWN };
            Ok(format!("{}{direction}", volume_prefix(*zone)))
        }
        Command::Mute { zone, muted } => {
            Ok(format!("{}{}", mute_prefix(*zone), switch_token(*muted)))
        }
        Command::SelectSource { zone, source } => select_source(*zone, source),
        Command::SelectSoundMode(mode) => select_sound_mode(mode),
        Command::SetAudyssey(setting) => {
            if !setting.is_in_set_range() {
                return Err(unsupported(VALUE_NOT_IN_SHEET));
            }
            Ok(setting.to_telnet())
        }
        Command::ToneControl(on) => Ok(format!("{TONE_CONTROL}{}", switch_token(*on))),
        Command::Bass(decibels) => bass_treble(BASS, *decibels),
        Command::Treble(decibels) => bass_treble(TREBLE, *decibels),
        Command::SubwooferLevel { index, level } => subwoofer_level(*index, *level),
        Command::SubwooferMode(on) => Ok(format!("{SUBWOOFER_MODE}{}", switch_token(*on))),
        Command::DiracSlot(slot) => dirac_slot(*slot),
        Command::QuickSelectRecall { zone, slot } => {
            require_within(*slot, &QUICK_SELECT_SLOTS)?;
            require_quick_select_slot(*slot, capabilities)?;
            Ok(format!("{}{slot}", quick_select_prefix(*zone)))
        }
        Command::Lfe(decibels) => {
            require_within(*decibels, &LFE_DECIBELS)?;
            Ok(format!("{LFE}{:02}", -decibels))
        }
        Command::Dimmer(level) => Ok(format!("{DIMMER}{}", level.token())),
        Command::AutoStandby(setting) => Ok(format!("{AUTO_STANDBY}{}", setting.token())),
        Command::StepChannelLevel { channel, up } => {
            let direction = if *up { STEP_UP } else { STEP_DOWN };
            Ok(format!("{CHANNEL_LEVEL}{} {direction}", channel.token()))
        }
        Command::SelectSoundModeCategory(category) => {
            Ok(format!("{SOUND_MODE}{}", category_selector(*category)))
        }
        Command::StepSoundMode { forward } => {
            let direction = if *forward {
                MODE_STEP_FORWARD
            } else {
                MODE_STEP_BACK
            };
            Ok(format!("{SOUND_MODE}{direction}"))
        }
        Command::Sleep { zone, minutes } => sleep(*zone, *minutes),
        Command::Zone2Bass(decibels) => {
            require_within(*decibels, &ZONE2_BASS_TREBLE_DECIBELS)?;
            Ok(Zone2Setting::Bass(*decibels).to_telnet())
        }
        Command::Zone2Treble(decibels) => {
            require_within(*decibels, &ZONE2_BASS_TREBLE_DECIBELS)?;
            Ok(Zone2Setting::Treble(*decibels).to_telnet())
        }
        Command::Zone2ChannelLevel { channel, decibels } => {
            require_within(*decibels, &ZONE2_CHANNEL_LEVEL_DECIBELS)?;
            let setting = Zone2Setting::ChannelLevel {
                channel: *channel,
                decibels: *decibels,
            };
            Ok(setting.to_telnet())
        }
        Command::SetSourceName { source, name } => {
            require_known(source)?;
            Ok(format!("{SOURCE_NAME}{source} {}", name.to_telnet()))
        }
        Command::SetSourceUsage { source, used } => {
            require_known(source)?;
            let usage = if *used { SOURCE_IN_USE } else { SOURCE_DELETED };
            Ok(format!("{SOURCE_USAGE}{source} {usage}"))
        }
        Command::SetSourceConnector {
            source,
            kind,
            connector,
        } => {
            require_known(source)?;
            if !connector.fits(*kind) {
                return Err(unsupported(CONNECTOR_NOT_IN_LIST));
            }
            if !connector.is_settable() {
                return Err(unsupported(CONNECTOR_READ_ONLY));
            }
            Ok(format!("{}{source} {}", kind.prefix(), connector.token()))
        }
        Command::SetSourceInputMode { source, mode } => {
            require_known(source)?;
            if !mode.is_settable() {
                return Err(unsupported(INPUT_MODE_NOT_MEASURED));
            }
            Ok(format!("{SOURCE_INPUT_MODE}{source} {mode}"))
        }
        Command::SetSourceLevel { source, decibels } => {
            require_known(source)?;
            require_within(*decibels, &SOURCE_LEVEL_DECIBELS)?;
            Ok(format!("{SOURCE_LEVEL}{source} {}", LEVEL_ZERO + decibels))
        }
        Command::SetSourceHdcp { source, setting } => {
            require_hdmi_setting_source(source)?;
            if !setting.is_settable() {
                return Err(unsupported(HDMI_VALUE_NOT_MEASURED));
            }
            Ok(format!("{SOURCE_HDCP}{source} {setting}"))
        }
        Command::SetSourceSignalFormat { source, format } => {
            require_hdmi_setting_source(source)?;
            if !format.is_settable() {
                return Err(unsupported(HDMI_VALUE_NOT_MEASURED));
            }
            Ok(format!("{SOURCE_SIGNAL_FORMAT}{source} {format}"))
        }
        Command::SpeakerLevel { channel, level } => {
            let limits = -LEVEL_LIMIT_DECIBELS..=LEVEL_LIMIT_DECIBELS;
            require_within(level.decibels(), &limits)?;
            Ok(format!(
                "{SPEAKER_LEVEL}{} {}",
                channel.token(),
                level.to_telnet()
            ))
        }
        Command::SpeakerDistance { channel, raw } => {
            require_within(*raw, &(DISTANCE_MINIMUM_RAW..=MAXIMUM_DISTANCE_RAW))?;
            Ok(format!("{SPEAKER_DISTANCE}{} {raw:04}", channel.token()))
        }
        Command::Crossover { group, hertz } => {
            require_offered_hertz(*hertz, capabilities)?;
            Ok(format!("{CROSSOVER}{} {hertz:03}", group.token()))
        }
        Command::TactileTransducer(on) => Ok(format!("{TACTILE_TRANSDUCER}{}", switch_token(*on))),
        Command::TactileTransducerLevel(decibels) => {
            require_within(*decibels, &TACTILE_LEVEL_DECIBELS)?;
            Ok(format!("{TACTILE_LEVEL}{:02}", LEVEL_ZERO + decibels))
        }
        Command::TactileTransducerLowPass(hertz) => {
            require_offered_hertz(*hertz, capabilities)?;
            Ok(format!("{TACTILE_LOW_PASS}{hertz:03}"))
        }
        Command::SetSoundDetail(detail) => {
            if !detail.is_in_set_range() {
                return Err(unsupported(VALUE_NOT_IN_SHEET));
            }
            let is_settable = SETTABLE_SOUND_DETAILS.contains(&detail.kind());
            answer_form(is_settable, StateChange::SoundDetail(*detail), || {
                detail.to_telnet()
            })
        }
        Command::SetZone2Setting(setting) => {
            let is_settable = SETTABLE_ZONE2_SETTINGS.contains(&setting.kind());
            answer_form(is_settable, StateChange::Zone2Setting(*setting), || {
                setting.to_telnet()
            })
        }
        Command::SetDeviceDetail(detail) => {
            let is_settable = SETTABLE_DEVICE_DETAILS.contains(&detail.kind());
            answer_form(is_settable, StateChange::DeviceDetail(*detail), || {
                detail.to_telnet()
            })
        }
        Command::SetSetupValue { kind, value } => {
            let is_settable = is_settable_setup_value(*kind, value, capabilities);
            let change = StateChange::SetupValue(set_line(*kind, value));
            answer_form(is_settable, change, || {
                let prefix = set_form(*kind).map_or("", |(prefix, _)| prefix);
                format!("{prefix}{value}")
            })
        }
        Command::SetEqualizerCurve(curve) => equalizer_curve(curve, capabilities),
        Command::SetTriggerEntry { entry, is_on } => {
            if !takes_trigger_sets(capabilities) || !entry.is_settable() {
                return Err(unsupported(NOT_SETTABLE));
            }
            Ok(entry.setup_line(*is_on).to_telnet())
        }
        Command::MenuKey(key) => Ok(key.telnet().to_owned()),
        Command::OnScreenMenu { open } => Ok(format!("{ON_SCREEN_MENU}{}", switch_token(*open))),
        Command::Query(target) => Ok(target.telnet().to_owned()),
    }
}

/// The set form is the answer form, so a line the parser would not read back as `value` holds a
/// value outside the sheet's range or vocabulary. The line is built only for a settable kind.
fn answer_form(
    is_settable: bool,
    value: StateChange,
    line: impl FnOnce() -> String,
) -> Result<String, ProtocolError> {
    if !is_settable {
        return Err(unsupported(NOT_SETTABLE));
    }
    let line = line();
    if parse_line(line.as_bytes()) != value {
        return Err(unsupported(VALUE_NOT_IN_SHEET));
    }
    Ok(line)
}

fn require_within<T: PartialOrd + Display>(
    value: T,
    range: &RangeInclusive<T>,
) -> Result<(), ProtocolError> {
    if range.contains(&value) {
        return Ok(());
    }
    Err(out_of_range(value, range.start(), range.end()))
}

/// `MVMAX` limits only the main zone; zone 2 takes whole dB only (half steps get no echo).
fn set_volume(
    zone: Zone,
    volume: Volume,
    maximum_volume: Option<Volume>,
) -> Result<String, ProtocolError> {
    let main_zone_maximum = maximum_volume
        .filter(|_| zone == Zone::Main)
        .map(Volume::absolute);
    let maximum = main_zone_maximum
        .unwrap_or(MAXIMUM_SET_VOLUME)
        .min(MAXIMUM_SET_VOLUME);
    let is_half_step = volume.absolute().fract() != 0.0;
    if zone == Zone::Zone2 && is_half_step {
        return Err(unsupported(ZONE2_WHOLE_DECIBELS));
    }
    if volume.absolute() > maximum {
        // In decibels, like every other range error: the user enters decibels.
        return Err(out_of_range(
            volume.decibels(),
            -DECIBEL_OFFSET,
            maximum - DECIBEL_OFFSET,
        ));
    }
    Ok(format!("{}{}", volume_prefix(zone), volume.to_telnet()))
}

/// A source setup line names the source by its token; only the sheet's tokens are sent, so no
/// text can widen the line ("AUX2 extra" would rename AUX2).
fn require_known(source: &Source) -> Result<(), ProtocolError> {
    match source {
        Source::Known(_) => Ok(()),
        Source::Unknown(_) => Err(unsupported(SOURCE_NOT_IN_SHEET)),
    }
}

/// Each field has its own query; the space before `?` is required (2026-12-12).
fn television_query(output: HdmiOutput, field: HdmiTelevisionField) -> &'static str {
    match (output, field) {
        (HdmiOutput::One, HdmiTelevisionField::Interface) => "SSINFMO1INT ?",
        (HdmiOutput::One, HdmiTelevisionField::Hdr) => "SSINFMO1HDR ?",
        (HdmiOutput::One, HdmiTelevisionField::Resolutions) => "SSINFMO1RES ?",
        (HdmiOutput::One, HdmiTelevisionField::Features) => "SSINFMO1FEA ?",
        (HdmiOutput::One, HdmiTelevisionField::MaxFrl) => "SSINFMO1MFR ?",
        (HdmiOutput::Two, HdmiTelevisionField::Interface) => "SSINFMO2INT ?",
        (HdmiOutput::Two, HdmiTelevisionField::Hdr) => "SSINFMO2HDR ?",
        (HdmiOutput::Two, HdmiTelevisionField::Resolutions) => "SSINFMO2RES ?",
        (HdmiOutput::Two, HdmiTelevisionField::Features) => "SSINFMO2FEA ?",
        (HdmiOutput::Two, HdmiTelevisionField::MaxFrl) => "SSINFMO2MFR ?",
    }
}

fn signal_query(field: HdmiSignalField) -> &'static str {
    match field {
        HdmiSignalField::Hdr => "SSINFSIGHDR ?",
        HdmiSignalField::ColourSpace => "SSINFSIGCOS ?",
        HdmiSignalField::PixelDepth => "SSINFSIGPIX ?",
        HdmiSignalField::Colorimetry => "SSINFSIGECI ?",
        HdmiSignalField::Frl => "SSINFSIGFRL ?",
    }
}

fn require_hdmi_setting_source(source: &Source) -> Result<(), ProtocolError> {
    let Source::Known(known) = source else {
        return Err(unsupported(SOURCE_NOT_IN_SHEET));
    };
    if !HDMI_SETTING_SOURCES.contains(known) {
        return Err(unsupported(HDMI_SOURCE_READ_ONLY));
    }
    Ok(())
}

fn select_source(zone: Zone, source: &Source) -> Result<String, ProtocolError> {
    let known = match source {
        Source::Known(known) => *known,
        Source::Unknown(_) => return Err(unsupported(SOURCE_NOT_IN_SHEET)),
    };
    match (zone, known) {
        (Zone::Main, KnownSource::FollowMainZone) => Err(unsupported(FOLLOW_MAIN_ZONE)),
        (Zone::Zone2, KnownSource::Tv) => Err(unsupported(NO_TV_IN_ZONE2)),
        _ => Ok(format!("{}{}", source_prefix(zone), known.token())),
    }
}

fn select_sound_mode(mode: &SoundMode) -> Result<String, ProtocolError> {
    match mode {
        SoundMode::Known(known) if is_directly_settable(*known) => {
            Ok(format!("{SOUND_MODE}{}", known.token()))
        }
        SoundMode::Known(_) => Err(unsupported(SOUND_MODE_NOT_SETTABLE)),
        SoundMode::Unknown(_) => Err(unsupported(SOUND_MODE_NOT_IN_SHEET)),
    }
}

fn bass_treble(prefix: &str, decibels: i8) -> Result<String, ProtocolError> {
    require_within(decibels, &BASS_TREBLE_DECIBELS)?;
    Ok(format!("{prefix}{:02}", LEVEL_ZERO + decibels))
}

/// The receiver silently ignores a crossover it does not offer (`050`, probe 2026-10-25).
fn require_offered_hertz(
    hertz: u16,
    capabilities: Option<&Capabilities>,
) -> Result<(), ProtocolError> {
    let offered = offered_crossover_hertz(capabilities);
    if offered.contains(&hertz) {
        return Ok(());
    }
    let lowest = offered[0];
    let highest = offered[offered.len() - 1];
    Err(out_of_range(hertz, lowest, highest))
}

/// The first subwoofer has no index digit (`PSSWL 50`, `PSSWL2 50`).
fn subwoofer_level(index: u8, level: ChannelLevel) -> Result<String, ProtocolError> {
    require_within(index, &SUBWOOFER_INDICES)?;
    let limits = -LEVEL_LIMIT_DECIBELS..=LEVEL_LIMIT_DECIBELS;
    require_within(level.decibels(), &limits)?;
    let level = level.to_telnet();
    if index == FIRST_SUBWOOFER {
        return Ok(format!("{SUBWOOFER_LEVEL} {level}"));
    }
    Ok(format!("{SUBWOOFER_LEVEL}{index} {level}"))
}

fn equalizer_curve(
    curve: &EqualizerCurve,
    capabilities: Option<&Capabilities>,
) -> Result<String, ProtocolError> {
    if !takes_equalizer_curves(capabilities) {
        return Err(unsupported(NOT_SETTABLE));
    }
    if !curve.target.has_a_curve() {
        return Err(unsupported(NO_EQUALIZER_CURVE));
    }
    for tenths in curve.tenths {
        if !EQUALIZER_TENTHS.contains(&tenths) {
            let [value, minimum, maximum] =
                [tenths, *EQUALIZER_TENTHS.start(), *EQUALIZER_TENTHS.end()]
                    .map(equalizer_decibels);
            return Err(out_of_range(value, minimum, maximum));
        }
        if !is_on_a_step(tenths) {
            return Err(unsupported(EQUALIZER_BETWEEN_STEPS));
        }
    }
    Ok(curve.telnet())
}

fn dirac_slot(slot: Option<u8>) -> Result<String, ProtocolError> {
    let Some(slot) = slot else {
        return Ok(format!("{DIRAC_SLOT}{OFF}"));
    };
    require_within(slot, &DIRAC_SLOTS)?;
    Ok(format!("{DIRAC_SLOT}{slot}"))
}

fn sleep(zone: Zone, minutes: Option<u16>) -> Result<String, ProtocolError> {
    let prefix = sleep_prefix(zone);
    let Some(minutes) = minutes else {
        return Ok(format!("{prefix}{OFF}"));
    };
    require_within(minutes, &SLEEP_MINUTES)?;
    Ok(format!("{prefix}{minutes:03}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settable_maximum_is_accepted_and_nothing_above_it() {
        let set = |decibels: f32| Command::SetVolume {
            zone: Zone::Main,
            volume: Volume::from_decibels(decibels).unwrap(),
        };
        let maximum = crate::volume::MAXIMUM_SET_DECIBELS;
        assert!(encode_line(&set(maximum), None, None).is_ok());
        assert!(encode_line(&set(maximum + 0.5), None, None).is_err());
    }

    #[test]
    fn forbidden_fragments_never_leave_the_encoder() {
        for line in [
            "CVZRL",
            "CVZRL ?",
            "MSQUICK1 MEMORY",
            "formiPhoneAppTuner",
            "MV50\rPWSTANDBY",
        ] {
            assert!(
                matches!(
                    refuse_forbidden(line.to_owned()),
                    Err(ProtocolError::Unsupported { .. })
                ),
                "{line:?}"
            );
        }
        assert_eq!(refuse_forbidden("MV50".to_owned()), Ok("MV50".to_owned()));
    }
}
