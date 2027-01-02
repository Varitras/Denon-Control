use std::str::FromStr;

use super::ignored::IGNORED_FAMILIES;
use crate::audyssey::{
    DYNAMIC_EQ_PREFIX, DYNAMIC_VOLUME_PREFIX, MULT_EQ_PREFIX, REFERENCE_LEVEL_PREFIX,
};
use crate::change::{
    AutoStandby, Channel, DeviceIdentifier, DimmerLevel, DynamicVolumeLevel, EcoMode, MultEqMode,
    SleepTimer, SoundMode, SoundModeCategory, SoundModeMenuEntry, Source, StateChange, Zone,
};
use crate::device_detail::{DeviceDetail, SpeakerPreset};
use crate::hdmi_info::{
    Colorimetry, ColourSpace, HdmiOutput, HdmiTelevisionField, InOut, PixelDepth, SignalSide,
    split_resolution,
};
use crate::level::{LEVEL_DIGITS, LEVEL_ZERO};
use crate::menu_mask::MenuMask;
use crate::setup_value::{SETUP_RULES, setup_change};
use crate::sound_detail::SoundDetailKind;
use crate::source_setup::{
    Connector, ConnectorKind, HdcpSetting, SignalFormat, SourceInputMode, level_from_raw,
};
use crate::speaker_setup::{SpeakerSetupKind, SpeakerSetupLine};
use crate::zone2_setting::{Zone2Channel, Zone2Setting};
use crate::{ChannelLevel, Volume};

pub(super) const ON: &str = "ON";
pub(super) const OFF: &str = "OFF";
pub(super) const STANDBY: &str = "STANDBY";
pub(super) const SOURCE_IN_USE: &str = "USE";
pub(super) const SOURCE_DELETED: &str = "DEL";
const DIRAC_FILTER_LOADED: &str = "IMP ";
const DIRAC_FILTER_TYPE: &str = "TYP ";
const DIRAC_SLOT_NAME: &str = "NAME";
const DIRAC_LAYOUT_AS_EXPORTED: &str = "USE";
/// Between source and speaker preset in `PCDIRACTVSP1`.
const PRESET_OF_SOURCE: &str = "SP";
const DIRAC_LAYOUT_CHANGED: &str = "NON";
const LIST_END: &str = "END";
/// `OPSMLALL MUS091Stereo`: category, two-digit number, active flag, display name.
const MENU_CATEGORY_LENGTH: usize = 3;
const MENU_NUMBER_END: usize = 5;
const MENU_ACTIVE_END: usize = 6;
const MENU_ACTIVE: &str = "1";
const MENU_INACTIVE: &str = "0";
const INPUT_RESOLUTION_MARK: char = 'I';
const OUTPUT_RESOLUTION_MARK: char = 'O';
const DEVICE_INFO_FAMILY: &str = "VIALL";
const DEVICE_INFO_SERIAL: &str = "S/N.";
const DEVICE_INFO_SEPARATOR: char = ':';
const DEVICE_INFO_MAC_SUFFIX: &str = "MAC";
/// `VIALL` entries known to be module versions; the dump also carries ids and attributes of
/// unknown meaning (`RSTR`, `PRODUCTID` …) that must not be stored.
const DEVICE_INFO_FIRMWARE_PARTS: &[&str] = &[
    "MAIN", "MAINFBL", "DSP", "APLD", "GUIDAT", "PIMG", "HEOSVER", "HEOSBLD", "HEOSMOD", "AUDYIF",
];
/// Zone 2 setting families that share the `Z2` prefix but are no source. The known values have
/// rules of their own; this keeps an unknown setting line (`Z2CSXX`, `Z2CVSW 50`) from posing as
/// a source token.
const ZONE2_SETTING_FAMILIES: &[&str] = &["CV", "HPF", "STBY", "PS", "CS", "HDA"];
/// Factory names (`SSFUNGDN…`) and group markers (`SSFUNGAR…`) share the `SSFUN` prefix.
const SOURCE_NAME_SUBFAMILIES: &[&str] = &["GDN", "GAR"];
const LFE_DIGITS: usize = 2;
const MAXIMUM_SLEEP_DIGITS: usize = 3;
/// `PSSWL 50` without an index is the first subwoofer.
pub(super) const FIRST_SUBWOOFER: u8 = 1;

type Rule = fn(&str) -> Option<StateChange>;

/// Line prefix → rule for the rest of the line. The longest matching prefix decides alone,
/// so `Z2MU` never falls back to the zone 2 source rule of `Z2`.
const RULES: &[(&str, Rule)] = &[
    ("PW", system_power),
    ("ZM", |value| zone_power(Zone::Main, value)),
    ("MVMAX ", |value| {
        Volume::from_telnet(value)
            .ok()
            .map(StateChange::MaximumVolume)
    }),
    ("MV", |value| zone_volume(Zone::Main, value)),
    ("MU", |value| zone_mute(Zone::Main, value)),
    ("SI", |value| {
        non_empty(value).map(|token| zone_source(Zone::Main, Source::from_token(token)))
    }),
    ("SLP", |value| sleep(Zone::Main, value)),
    ("MSQUICK", |value| quick_select(Zone::Main, value)),
    ("MS", |value| {
        non_empty(value).map(|mode| StateChange::SoundMode(SoundMode::from_token(mode)))
    }),
    ("OPSMLALL ", sound_mode_menu),
    ("SSSMG ", |value| {
        non_empty(value)
            .map(|category| StateChange::SoundModeCategory(SoundModeCategory::from_token(category)))
    }),
    ("Z2", zone2),
    ("Z2MU", |value| zone_mute(Zone::Zone2, value)),
    ("Z2SLP", |value| sleep(Zone::Zone2, value)),
    ("Z2QUICK", |value| quick_select(Zone::Zone2, value)),
    ("Z2PSBAS ", |value| zone2_setting(Zone2Setting::bass(value))),
    ("Z2PSTRE ", |value| {
        zone2_setting(Zone2Setting::treble(value))
    }),
    ("Z2CVFL ", |value| {
        zone2_setting(Zone2Setting::channel_level(Zone2Channel::FrontLeft, value))
    }),
    ("Z2CVFR ", |value| {
        zone2_setting(Zone2Setting::channel_level(Zone2Channel::FrontRight, value))
    }),
    ("Z2CS", |value| zone2_setting(Zone2Setting::channels(value))),
    ("Z2HPF", |value| {
        zone2_setting(Zone2Setting::high_pass(value))
    }),
    ("Z2HDA ", |value| {
        zone2_setting(Zone2Setting::hdmi_audio(value))
    }),
    ("Z2STBY", |value| {
        zone2_setting(Zone2Setting::auto_standby(value))
    }),
    (DYNAMIC_EQ_PREFIX, |value| {
        switch(value).map(StateChange::DynamicEq)
    }),
    (DYNAMIC_VOLUME_PREFIX, |value| {
        non_empty(value)
            .map(|level| StateChange::DynamicVolume(DynamicVolumeLevel::from_token(level)))
    }),
    (MULT_EQ_PREFIX, |value| {
        non_empty(value).map(|mode| StateChange::MultEq(MultEqMode::from_token(mode)))
    }),
    (REFERENCE_LEVEL_PREFIX, |value| {
        number(value).map(StateChange::ReferenceLevel)
    }),
    ("PSTONE CTRL ", |value| {
        switch(value).map(StateChange::ToneControl)
    }),
    ("PSBAS ", |value| bass_treble(value).map(StateChange::Bass)),
    ("PSTRE ", |value| {
        bass_treble(value).map(StateChange::Treble)
    }),
    ("PSSWL", subwoofer_level),
    ("PSSWR ", |value| {
        switch(value).map(StateChange::SubwooferMode)
    }),
    ("PSLFE ", lfe),
    ("PSDRC ", |value| {
        sound_detail(SoundDetailKind::DynamicCompression, value)
    }),
    ("PSCINEMA EQ.", |value| {
        sound_detail(SoundDetailKind::CinemaEq, value)
    }),
    ("PSLOM ", |value| {
        sound_detail(SoundDetailKind::LoudnessManagement, value)
    }),
    ("PSDIRAC ", dirac_active_slot),
    ("ECO", |value| {
        non_empty(value).map(|mode| StateChange::Eco(EcoMode::from_token(mode)))
    }),
    ("DIM ", |value| {
        non_empty(value).map(|level| StateChange::Dimmer(DimmerLevel::from_token(level)))
    }),
    ("STBY", |value| {
        non_empty(value).map(|setting| StateChange::AutoStandby(AutoStandby::from_token(setting)))
    }),
    ("MNMEN ", |value| {
        switch(value).map(StateChange::OnScreenMenu)
    }),
    ("CV", channel_volume),
    ("OPDLSSL", dirac_slot),
    ("SSPRSPR", dirac_layout_changed),
    ("PCDIRAC", dirac_slot_of_source),
    ("OPINFASP ", |value| {
        non_empty(value).map(|map| StateChange::ActiveSpeakers(map.to_owned()))
    }),
    ("OPINFINS ", |value| {
        non_empty(value).map(|map| StateChange::InputChannels(map.to_owned()))
    }),
    ("SSAUDSTS ", |value| menu_mask(MenuMask::Audio, value)),
    ("SSSDPSTS ", |value| {
        menu_mask(MenuMask::SurroundParameters, value)
    }),
    ("SYSDA ", |value| {
        non_empty(value).map(|format| StateChange::InputFormat(format.to_owned()))
    }),
    ("SSINFAISFSV ", |value| {
        non_empty(value).map(|rate| StateChange::SampleRate(sample_rate(rate)))
    }),
    ("SSINFAISFOR ", |value| {
        non_empty(value).map(|layout| StateChange::ChannelLayout(layout.to_owned()))
    }),
    ("SSINFSIGRES ", resolution),
    ("SSINFMO", hdmi_television),
    ("SSINFSIGHDR ", |value| {
        let (side, value) = signal_side(value)?;
        Some(StateChange::HdmiSignalHdr { side, value })
    }),
    ("SSINFSIGFRL ", |value| {
        let (side, value) = signal_side(value)?;
        Some(StateChange::HdmiSignalFrl { side, value })
    }),
    ("SSINFSIGCOS ", |value| {
        signal_codes(value, ColourSpace::from_code).map(StateChange::HdmiColourSpace)
    }),
    ("SSINFSIGPIX ", |value| {
        signal_codes(value, PixelDepth::from_code).map(StateChange::HdmiPixelDepth)
    }),
    ("SSINFSIGECI ", |value| {
        signal_codes(value, Colorimetry::from_code).map(StateChange::HdmiColorimetry)
    }),
    ("SSINFFRM", firmware),
    ("SSFUN", source_name),
    ("SSSOD", source_usage),
    ("SSHDM", |value| {
        source_connector(ConnectorKind::Hdmi, value)
    }),
    ("SSDIN", |value| {
        source_connector(ConnectorKind::Digital, value)
    }),
    ("SSANA", |value| {
        source_connector(ConnectorKind::Analog, value)
    }),
    ("SSIPM", source_input_mode),
    ("SSSLV", source_level),
    ("SSHDC", source_hdcp),
    ("SSHDC END", |rest| {
        rest.is_empty().then_some(StateChange::SourceHdcpListEnd)
    }),
    ("SS48K", source_signal_format),
    ("SS48K END", |rest| {
        rest.is_empty()
            .then_some(StateChange::SourceSignalFormatListEnd)
    }),
    (DEVICE_INFO_FAMILY, device_info),
    ("VSMONI", |value| {
        DeviceDetail::hdmi_monitor(value).map(StateChange::DeviceDetail)
    }),
    ("VSAUDIO ", |value| {
        DeviceDetail::hdmi_audio_output(value).map(StateChange::DeviceDetail)
    }),
    ("VSVPM", |value| {
        DeviceDetail::video_processing(value).map(StateChange::DeviceDetail)
    }),
    ("VSSCH", |value| {
        DeviceDetail::upscaler(value).map(StateChange::DeviceDetail)
    }),
    ("SD", |value| {
        DeviceDetail::input_mode(value).map(StateChange::DeviceDetail)
    }),
    ("BTTX ", |value| {
        DeviceDetail::bluetooth(value).map(StateChange::DeviceDetail)
    }),
    ("OPTXM ", |value| {
        DeviceDetail::bluetooth_headphones(value).map(StateChange::DeviceDetail)
    }),
    ("SPPR ", |value| {
        DeviceDetail::speaker_preset(value).map(StateChange::DeviceDetail)
    }),
    ("PSSP:", |value| {
        DeviceDetail::speaker_selection(value).map(StateChange::DeviceDetail)
    }),
    ("PSFRONT ", |value| {
        DeviceDetail::front_speakers(value).map(StateChange::DeviceDetail)
    }),
    ("SSSPC", |value| {
        speaker_setup(SpeakerSetupLine::configuration(value))
    }),
    ("SSLEV END", |value| {
        list_end(SpeakerSetupKind::Levels, value)
    }),
    ("SSSDE END", |value| {
        list_end(SpeakerSetupKind::Distances, value)
    }),
    ("SSCFR END", |value| {
        list_end(SpeakerSetupKind::Crossovers, value)
    }),
    ("SSTTR END", |value| {
        list_end(SpeakerSetupKind::TactileTransducer, value)
    }),
    ("SSLEV", |value| {
        speaker_setup(SpeakerSetupLine::level(value))
    }),
    ("SSSDE", |value| {
        speaker_setup(SpeakerSetupLine::distance(value))
    }),
    ("SSCFR", |value| {
        speaker_setup(SpeakerSetupLine::crossover(value))
    }),
    ("SSTTR ", |value| {
        speaker_setup(SpeakerSetupLine::tactile_transducer_on(value))
    }),
    ("SSTTRLEV ", |value| {
        speaker_setup(SpeakerSetupLine::tactile_transducer_level(value))
    }),
    ("SSTTRLPF ", |value| {
        speaker_setup(SpeakerSetupLine::tactile_transducer_low_pass(value))
    }),
    ("PSDEH ", |value| {
        sound_detail(SoundDetailKind::DialogueEnhancer, value)
    }),
    ("PSDELAY ", |value| {
        sound_detail(SoundDetailKind::AudioDelay, value)
    }),
    ("PSBSC ", |value| {
        sound_detail(SoundDetailKind::BassSync, value)
    }),
    ("PSGEQ ", |value| {
        sound_detail(SoundDetailKind::GraphicEq, value)
    }),
    ("PSHEQ ", |value| {
        sound_detail(SoundDetailKind::HeadphoneEq, value)
    }),
    ("PSRSTR ", |value| {
        sound_detail(SoundDetailKind::Restorer, value)
    }),
    ("PSLFC ", |value| {
        sound_detail(SoundDetailKind::AudysseyLfc, value)
    }),
    ("PSCNTAMT ", |value| {
        sound_detail(SoundDetailKind::ContainmentAmount, value)
    }),
    ("PSCES ", |value| {
        sound_detail(SoundDetailKind::CenterSpread, value)
    }),
    ("PSSPV ", |value| {
        sound_detail(SoundDetailKind::SpeakerVirtualizer, value)
    }),
    ("PSNEURAL ", |value| {
        sound_detail(SoundDetailKind::NeuralX, value)
    }),
    ("PSDIC ", |value| {
        sound_detail(SoundDetailKind::DialogControl, value)
    }),
    ("PSIMAX ", |value| {
        sound_detail(SoundDetailKind::Imax, value)
    }),
    ("PSIMAXAUD ", |value| {
        sound_detail(SoundDetailKind::ImaxAudio, value)
    }),
    ("PSIMAXHPF ", |value| {
        sound_detail(SoundDetailKind::ImaxHighPass, value)
    }),
    ("PSIMAXLPF ", |value| {
        sound_detail(SoundDetailKind::ImaxLowPass, value)
    }),
    ("PSIMAXSWO ", |value| {
        sound_detail(SoundDetailKind::ImaxSubwooferOutput, value)
    }),
    ("PSEFF ", |value| {
        sound_detail(SoundDetailKind::EffectLevel, value)
    }),
    ("PSDEL ", |value| {
        sound_detail(SoundDetailKind::DelayTime, value)
    }),
    ("PSAUROPR ", |value| {
        sound_detail(SoundDetailKind::AuroMaticPreset, value)
    }),
    ("PSAUROST ", |value| {
        sound_detail(SoundDetailKind::AuroMaticStrength, value)
    }),
    ("PSAUROMODE ", |value| {
        sound_detail(SoundDetailKind::AuroMaticMode, value)
    }),
];

fn menu_mask(mask: MenuMask, value: &str) -> Option<StateChange> {
    is_digits(value).then(|| StateChange::MenuMask {
        mask,
        digits: value.to_owned(),
    })
}

fn sound_detail(kind: SoundDetailKind, value: &str) -> Option<StateChange> {
    kind.parse(value).map(StateChange::SoundDetail)
}

/// Decodes one Telnet line (without its `\r`); never panics, invalid UTF-8 is decoded lossily.
pub fn parse_line(line: &[u8]) -> StateChange {
    let decoded = String::from_utf8_lossy(line);
    let text = decoded.trim_end();
    let rule_prefix_length = prefix_length(RULES, text).max(prefix_length(SETUP_RULES, text));
    let ignored = longest_match(IGNORED_FAMILIES, text)
        .filter(|(family, _)| family.len() > rule_prefix_length);
    if let Some((family, _)) = ignored {
        return StateChange::Ignored { family };
    }
    apply_rules(text).unwrap_or_else(|| StateChange::Unrecognised(text.to_owned()))
}

/// The parser without the ignored-family table; `None` when no rule accepts the line.
pub(super) fn apply_rules(text: &str) -> Option<StateChange> {
    if prefix_length(SETUP_RULES, text) > prefix_length(RULES, text) {
        let (prefix, rule) = longest_match(SETUP_RULES, text)?;
        return setup_change(*rule, &text[prefix.len()..]);
    }
    let (prefix, rule) = longest_match(RULES, text)?;
    rule(&text[prefix.len()..])
}

#[cfg(test)]
pub(super) fn rule_prefixes() -> impl Iterator<Item = &'static str> {
    let setup_prefixes = SETUP_RULES.iter().map(|(prefix, _)| *prefix);
    RULES
        .iter()
        .map(|(prefix, _)| *prefix)
        .chain(setup_prefixes)
}

fn prefix_length<T>(table: &'static [(&'static str, T)], text: &str) -> usize {
    longest_match(table, text).map_or(0, |(prefix, _)| prefix.len())
}

fn longest_match<T>(
    table: &'static [(&'static str, T)],
    text: &str,
) -> Option<&'static (&'static str, T)> {
    table
        .iter()
        .filter(|(prefix, _)| text.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
}

/// The sample rate the receiver reports without an input signal (`SSINFAISFSV NON`).
pub const NO_SAMPLE_RATE: &str = "NON";

/// The resolution the receiver reports without a video signal (`SSINFSIGRES I---`).
pub const NO_RESOLUTION: &str = "---";

/// Whether `layout` names no channels: without a signal the receiver writes ` / /.0`.
pub fn is_empty_channel_layout(layout: &str) -> bool {
    layout.starts_with(" /")
}

/// The receiver writes the rate in three characters: `48K`, `96K`, but `441` and `192` (read
/// 2026-11-14). Codes not seen on a device stay as sent rather than be guessed.
const SAMPLE_RATE_CODES: [(&str, &str); 4] = [
    ("441", "44.1 kHz"),
    ("48K", "48 kHz"),
    ("96K", "96 kHz"),
    ("192", "192 kHz"),
];

fn sample_rate(code: &str) -> String {
    SAMPLE_RATE_CODES
        .iter()
        .find(|(known, _)| *known == code)
        .map_or(code, |(_, text)| text)
        .to_owned()
}

fn non_empty(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

pub(crate) fn switch(value: &str) -> Option<bool> {
    match value {
        ON => Some(true),
        OFF => Some(false),
        _ => None,
    }
}

/// The candidate whose token is `value`; one token table per value type, read and written alike.
pub(crate) fn find_token<T: Copy>(
    candidates: &[T],
    token: fn(T) -> &'static str,
    value: &str,
) -> Option<T> {
    candidates
        .iter()
        .copied()
        .find(|candidate| token(*candidate) == value)
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}

/// Plain decimal digits only; `str::parse` alone would also accept a sign.
fn number<T: FromStr>(value: &str) -> Option<T> {
    if !is_digits(value) {
        return None;
    }
    value.parse().ok()
}

/// `PSBAS`/`PSTRE` use whole dB steps around 50 = 0 dB.
fn bass_treble(value: &str) -> Option<i8> {
    if value.len() != LEVEL_DIGITS {
        return None;
    }
    number::<i8>(value).map(|raw| raw - LEVEL_ZERO)
}

fn system_power(value: &str) -> Option<StateChange> {
    match value {
        ON => Some(StateChange::SystemPower { on: true }),
        STANDBY => Some(StateChange::SystemPower { on: false }),
        _ => None,
    }
}

fn zone_power(zone: Zone, value: &str) -> Option<StateChange> {
    switch(value).map(|on| StateChange::ZonePower { zone, on })
}

fn zone_volume(zone: Zone, value: &str) -> Option<StateChange> {
    Volume::from_telnet(value)
        .ok()
        .map(|volume| StateChange::ZoneVolume { zone, volume })
}

fn zone_mute(zone: Zone, value: &str) -> Option<StateChange> {
    switch(value).map(|muted| StateChange::ZoneMute { zone, muted })
}

/// The whole line is the marker; anything after it is no end.
fn list_end(kind: SpeakerSetupKind, value: &str) -> Option<StateChange> {
    value
        .is_empty()
        .then_some(StateChange::SpeakerSetupEnd(kind))
}

fn speaker_setup(line: Option<SpeakerSetupLine>) -> Option<StateChange> {
    line.map(StateChange::SpeakerSetup)
}

fn zone2_setting(setting: Option<Zone2Setting>) -> Option<StateChange> {
    setting.map(StateChange::Zone2Setting)
}

fn zone_source(zone: Zone, source: Source) -> StateChange {
    StateChange::ZoneSource { zone, source }
}

/// `Z2` carries power (`ON`/`OFF`), volume (digits) and the source; the setting families
/// in `ZONE2_SETTING_FAMILIES` are excluded so they never pose as a source.
fn zone2(value: &str) -> Option<StateChange> {
    if let Some(change) = zone_power(Zone::Zone2, value) {
        return Some(change);
    }
    if is_digits(value) {
        return zone_volume(Zone::Zone2, value);
    }
    let is_setting = ZONE2_SETTING_FAMILIES
        .iter()
        .any(|family| value.starts_with(family));
    if is_setting {
        return None;
    }
    non_empty(value).map(|token| zone_source(Zone::Zone2, Source::from_token(token)))
}

fn sleep(zone: Zone, value: &str) -> Option<StateChange> {
    if value == OFF {
        return Some(StateChange::Sleep {
            zone,
            timer: SleepTimer::Off,
        });
    }
    if value.len() > MAXIMUM_SLEEP_DIGITS {
        return None;
    }
    let minutes = number(value)?;
    Some(StateChange::Sleep {
        zone,
        timer: SleepTimer::Minutes(minutes),
    })
}

fn sound_mode_menu(value: &str) -> Option<StateChange> {
    if value == LIST_END {
        return Some(StateChange::SoundModeMenuEnd);
    }
    let category = value.get(..MENU_CATEGORY_LENGTH)?;
    let number = value.get(MENU_CATEGORY_LENGTH..MENU_NUMBER_END)?;
    if !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let active = match value.get(MENU_NUMBER_END..MENU_ACTIVE_END)? {
        MENU_ACTIVE => true,
        MENU_INACTIVE => false,
        _ => return None,
    };
    let name = non_empty(value.get(MENU_ACTIVE_END..)?)?;
    Some(StateChange::SoundModeMenuEntry(SoundModeMenuEntry {
        category: SoundModeCategory::from_token(category),
        number: number.parse().ok()?,
        active,
        name: name.to_owned(),
    }))
}

fn quick_select(zone: Zone, value: &str) -> Option<StateChange> {
    let slot = number(value)?;
    Some(StateChange::QuickSelect { zone, slot })
}

fn dirac_active_slot(value: &str) -> Option<StateChange> {
    if value == OFF {
        return Some(StateChange::DiracActiveSlot(None));
    }
    number(value).map(|slot| StateChange::DiracActiveSlot(Some(slot)))
}

/// `PSSWL 50` (first subwoofer) or `PSSWL2 505`.
fn subwoofer_level(value: &str) -> Option<StateChange> {
    let (index, raw_level) = value.split_once(' ')?;
    let index = match index {
        "" => FIRST_SUBWOOFER,
        digits => number(digits)?,
    };
    let level = ChannelLevel::from_telnet(raw_level).ok()?;
    Some(StateChange::SubwooferLevel { index, level })
}

/// `PSLFE 10` means 10 dB below reference.
fn lfe(value: &str) -> Option<StateChange> {
    if value.len() != LFE_DIGITS {
        return None;
    }
    let attenuation: i8 = number(value)?;
    Some(StateChange::Lfe(-attenuation))
}

fn channel_volume(value: &str) -> Option<StateChange> {
    let (channel, raw_level) = value.split_once(' ')?;
    let channel = non_empty(channel)?;
    let level = ChannelLevel::from_telnet(raw_level).ok()?;
    Some(StateChange::ChannelVolume {
        channel: Channel::from_token(channel),
        level,
    })
}

/// `OPDLSSL<n>NAME <name>`, `OPDLSSL<n>IMP ON|OFF`, `OPDLSSL<n>TYP <type>`.
fn dirac_slot(value: &str) -> Option<StateChange> {
    let digits_end = value
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(value.len());
    let index = number(&value[..digits_end])?;
    let field = &value[digits_end..];
    if let Some(name) = field.strip_prefix(DIRAC_SLOT_NAME) {
        let name = name.strip_prefix(' ').unwrap_or(name);
        return Some(StateChange::DiracSlotName {
            index,
            name: name.to_owned(),
        });
    }
    if let Some(loaded) = field.strip_prefix(DIRAC_FILTER_LOADED) {
        let loaded = switch(loaded)?;
        return Some(StateChange::DiracSlotFilterLoaded { index, loaded });
    }
    let filter_type = non_empty(field.strip_prefix(DIRAC_FILTER_TYPE)?)?;
    Some(StateChange::DiracSlotFilterType {
        index,
        filter_type: filter_type.to_owned(),
    })
}

/// `SSPRSPR<preset> USE|NON`. The receiver sends `NON` by itself after a change of the speaker
/// layout, also when the old layout was set again, and answers `USE` once the filters were
/// exported again. `USE` does not tell that there are filters (X3800H, 2026-12-16).
fn dirac_layout_changed(value: &str) -> Option<StateChange> {
    let (preset, state) = value.split_once(' ')?;
    let changed = match state {
        DIRAC_LAYOUT_AS_EXPORTED => false,
        DIRAC_LAYOUT_CHANGED => true,
        _ => return None,
    };
    let preset = SpeakerPreset::from_token(preset)?;
    Some(StateChange::DiracLayoutChanged { preset, changed })
}

/// `PCDIRAC<source>SP<preset> <slot>|OFF`, sent only as an answer. The list names slots without a
/// loaded filter too (X3800H, 2026-12-17).
fn dirac_slot_of_source(value: &str) -> Option<StateChange> {
    let (key, slot) = keyed(value)?;
    let (source, preset) = key.rsplit_once(PRESET_OF_SOURCE)?;
    let slot = match slot {
        OFF => None,
        slot => Some(number(slot)?),
    };
    Some(StateChange::DiracSlotOfSource {
        preset: SpeakerPreset::from_token(preset)?,
        source: Source::from_token(non_empty(source)?),
        slot,
    })
}

/// `SSINFSIGRES I<input>` and `SSINFSIGRES O<output>` arrive as separate lines.
fn resolution(value: &str) -> Option<StateChange> {
    if let Some(input) = value.strip_prefix(INPUT_RESOLUTION_MARK) {
        return non_empty(input).map(|input| StateChange::InputResolution(input.to_owned()));
    }
    let output = non_empty(value.strip_prefix(OUTPUT_RESOLUTION_MARK)?)?;
    Some(StateChange::OutputResolution(output.to_owned()))
}

/// `SSINFMO<n>INT NON`: nothing is connected to the output.
const NO_INTERFACE: &str = "NON";
const LIST_SEPARATOR: char = '/';

/// `SSINFMO<n><FIELD> <value>`; outputs other than 1 and 2 and unknown fields stay unrecognised.
fn hdmi_television(value: &str) -> Option<StateChange> {
    let mut characters = value.chars();
    let output = HdmiOutput::from_digit(characters.next()?)?;
    let (key, value) = keyed(characters.as_str())?;
    let value = non_empty(value.trim())?;
    let change = match HdmiTelevisionField::from_key(key)? {
        HdmiTelevisionField::Interface => StateChange::HdmiInterface {
            output,
            connected: value != NO_INTERFACE,
        },
        HdmiTelevisionField::Hdr => StateChange::HdmiTelevisionHdr {
            output,
            formats: listed(value),
        },
        HdmiTelevisionField::Resolutions if value == LIST_END => {
            StateChange::HdmiResolutionsEnd { output }
        }
        HdmiTelevisionField::Resolutions => StateChange::HdmiResolution {
            output,
            entry: split_resolution(value),
        },
        HdmiTelevisionField::Features => StateChange::HdmiFeatures {
            output,
            features: listed(value),
        },
        HdmiTelevisionField::MaxFrl => StateChange::HdmiMaxFrl {
            output,
            rate: (value != NO_RESOLUTION).then(|| value.to_owned()),
        },
    };
    Some(change)
}

/// `HDR10/Dolby Vision/HLG` → three entries; `---` → none.
fn listed(value: &str) -> Vec<String> {
    if value == NO_RESOLUTION {
        return Vec::new();
    }
    value
        .split(LIST_SEPARATOR)
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `I<value>` or `O<value>`, as `SSINFSIGRES`; `---` is no value, also between spaces (X3600H).
fn signal_side(value: &str) -> Option<(SignalSide, Option<String>)> {
    let (side, rest) = if let Some(rest) = value.strip_prefix(INPUT_RESOLUTION_MARK) {
        (SignalSide::Input, rest)
    } else {
        (
            SignalSide::Output,
            value.strip_prefix(OUTPUT_RESOLUTION_MARK)?,
        )
    };
    let rest = non_empty(rest.trim())?;
    Some((side, (rest != NO_RESOLUTION).then(|| rest.to_owned())))
}

/// Two decimal digits, input then output (`03`: no input, output code 3). Other forms were never
/// seen and are not guessed.
fn signal_codes<T>(value: &str, decode: fn(u8) -> Option<T>) -> Option<InOut<T>> {
    let digits: Vec<u8> = value
        .chars()
        .map(|character| {
            character
                .to_digit(10)
                .and_then(|digit| u8::try_from(digit).ok())
        })
        .collect::<Option<_>>()?;
    let [input, output] = digits.as_slice() else {
        return None;
    };
    Some(InOut {
        input: decode(*input),
        output: decode(*output),
    })
}

/// `<word> <rest>` with a non-empty word, e.g. `TV TV Audio` or `AVR 6000-1060`.
fn keyed(value: &str) -> Option<(&str, &str)> {
    let (key, rest) = value.split_once(' ')?;
    Some((non_empty(key)?, rest))
}

fn firmware(value: &str) -> Option<StateChange> {
    let (part, version) = keyed(value)?;
    Some(StateChange::Firmware {
        part: part.to_owned(),
        version: non_empty(version)?.to_owned(),
    })
}

fn source_name(value: &str) -> Option<StateChange> {
    let is_subfamily = SOURCE_NAME_SUBFAMILIES
        .iter()
        .any(|family| value.starts_with(family));
    if is_subfamily {
        return None;
    }
    let (source, name) = keyed(value)?;
    Some(StateChange::SourceName {
        source: Source::from_token(source),
        name: name.to_owned(),
    })
}

fn source_usage(value: &str) -> Option<StateChange> {
    let (source, usage) = keyed(value)?;
    let used = match usage {
        SOURCE_IN_USE => true,
        SOURCE_DELETED => false,
        _ => return None,
    };
    Some(StateChange::SourceUsage {
        source: Source::from_token(source),
        used,
    })
}

fn source_connector(kind: ConnectorKind, value: &str) -> Option<StateChange> {
    let (source, token) = keyed(value)?;
    let connector = Connector::parse(token).filter(|connector| connector.fits(kind))?;
    Some(StateChange::SourceConnector {
        source: Source::from_token(source),
        kind,
        connector,
    })
}

fn source_input_mode(value: &str) -> Option<StateChange> {
    let (source, token) = keyed(value)?;
    Some(StateChange::SourceInputMode {
        source: Source::from_token(source),
        mode: SourceInputMode::parse(non_empty(token)?),
    })
}

fn source_level(value: &str) -> Option<StateChange> {
    let (source, raw) = keyed(value)?;
    Some(StateChange::SourceLevel {
        source: Source::from_token(source),
        decibels: level_from_raw(raw)?,
    })
}

/// Key suffix of the extra line each source has in the HDCP list (`SSHDCBDLIM OFF`).
const HDCP_LIMIT_SUFFIX: &str = "LIM";
/// Key suffix of the extra line each source has in the format list (`SS48KBDMRC OFF`).
const FORMAT_EXTRA_SUFFIX: &str = "MRC";

fn source_hdcp(value: &str) -> Option<StateChange> {
    let (key, token) = keyed(value)?;
    let token = non_empty(token)?;
    if let Some(source) = key.strip_suffix(HDCP_LIMIT_SUFFIX) {
        return Some(StateChange::SourceHdcpLimit {
            source: Source::from_token(non_empty(source)?),
            value: token.to_owned(),
        });
    }
    Some(StateChange::SourceHdcp {
        source: Source::from_token(key),
        setting: HdcpSetting::parse(token),
    })
}

fn source_signal_format(value: &str) -> Option<StateChange> {
    let (key, token) = keyed(value)?;
    let token = non_empty(token)?;
    if let Some(source) = key.strip_suffix(FORMAT_EXTRA_SUFFIX) {
        return Some(StateChange::SourceFormatExtra {
            source: Source::from_token(non_empty(source)?),
            value: token.to_owned(),
        });
    }
    Some(StateChange::SourceSignalFormat {
        source: Source::from_token(key),
        format: SignalFormat::parse(token),
    })
}

/// The `VIALL` dump: `S/N.<serial>`, `<KEY>MAC:<address>` and `<KEY>:<value>`. Identifiers get
/// their own variants; every other entry except known firmware parts is dropped without its
/// value, so nothing of the dump reaches the unrecognised-line log.
fn device_info(value: &str) -> Option<StateChange> {
    let dropped = Some(StateChange::Ignored {
        family: DEVICE_INFO_FAMILY,
    });
    if let Some(serial) = value.strip_prefix(DEVICE_INFO_SERIAL) {
        let Some(serial) = non_empty(serial) else {
            return dropped;
        };
        return Some(StateChange::SerialNumber(DeviceIdentifier::new(serial)));
    }
    let Some((key, entry)) = value.split_once(DEVICE_INFO_SEPARATOR) else {
        return dropped;
    };
    if key.ends_with(DEVICE_INFO_MAC_SUFFIX) {
        return Some(StateChange::MacAddress {
            interface: key.to_owned(),
            address: DeviceIdentifier::new(entry),
        });
    }
    if !DEVICE_INFO_FIRMWARE_PARTS.contains(&key) {
        return dropped;
    }
    Some(StateChange::Firmware {
        part: key.to_owned(),
        version: entry.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::ReceiverState;

    /// Every family the parser knows, so a new rule is fuzzed without being listed here.
    fn known_prefixes() -> Vec<&'static str> {
        rule_prefixes()
            .chain(IGNORED_FAMILIES.iter().map(|(family, _)| *family))
            .collect()
    }

    /// Numbers at the edges of the integer widths: a sign-carrying number reached a plain
    /// subtraction that overflowed at the bottom of its range, which random text almost never
    /// produces.
    fn number() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<i16>().prop_map(|number| number.to_string()),
            any::<i32>().prop_map(|number| format!("{number:+}")),
            prop_oneof![
                Just(i16::from(i8::MIN)),
                Just(i16::from(i8::MAX)),
                Just(i16::MIN)
            ]
            .prop_map(|number| format!("{number:03}")),
        ]
    }

    /// What follows a prefix: text, a bare number, or a source key and a number as the per-source
    /// lines carry them (`SSSLVCD 50`).
    fn value() -> impl Strategy<Value = String> {
        prop_oneof![
            r"\PC{0,20}",
            number(),
            (r"[A-Z0-9/]{1,6}", number()).prop_map(|(key, number)| format!("{key} {number}")),
        ]
    }

    proptest! {
        /// Every case tries its value behind every prefix, so each rule sees all of them rather
        /// than the few a random pick of one prefix per case would give it.
        #[test]
        fn known_prefixes_with_arbitrary_values_never_panic(value in value()) {
            for prefix in known_prefixes() {
                let mut state = ReceiverState::default();
                state.apply(parse_line(format!("{prefix}{value}").as_bytes()));
            }
        }
    }
}
