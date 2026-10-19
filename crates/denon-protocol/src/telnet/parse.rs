use std::str::FromStr;

use crate::Volume;
use crate::change::{
    Channel, DeviceIdentifier, DynamicCompression, DynamicVolumeLevel, MultEqMode, SleepTimer,
    SoundMode, Source, StateChange, Zone,
};

const ON: &str = "ON";
const OFF: &str = "OFF";
const STANDBY: &str = "STANDBY";
const SOURCE_IN_USE: &str = "USE";
const SOURCE_DELETED: &str = "DEL";
const DIRAC_FILTER_LOADED: &str = "IMP ";
const DIRAC_FILTER_TYPE: &str = "TYP ";
const DIRAC_SLOT_NAME: &str = "NAME";
const INPUT_RESOLUTION_MARK: char = 'I';
const OUTPUT_RESOLUTION_MARK: char = 'O';
const DEVICE_INFO_SERIAL: &str = "S/N.";
const DEVICE_INFO_SEPARATOR: char = ':';
const DEVICE_INFO_MAC_SUFFIX: &str = "MAC";
const LIST_END: &str = "END";
/// Level lines (`PSBAS 50`, `CVFL 50`, `PSSWL 50`) count from 50 = 0 dB.
const LEVEL_ZERO: i8 = 50;
const LEVEL_DIGITS: usize = 2;
const MAXIMUM_SLEEP_DIGITS: usize = 3;
/// `PSSWL 50` without an index is the first subwoofer.
const FIRST_SUBWOOFER: u8 = 1;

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
    ("Z2", zone2),
    ("Z2MU", |value| zone_mute(Zone::Zone2, value)),
    ("Z2SLP", |value| sleep(Zone::Zone2, value)),
    ("Z2QUICK", |value| quick_select(Zone::Zone2, value)),
    ("PSDYNEQ ", |value| {
        on_off(value).map(StateChange::DynamicEq)
    }),
    ("PSDYNVOL ", |value| {
        non_empty(value)
            .map(|level| StateChange::DynamicVolume(DynamicVolumeLevel::from_token(level)))
    }),
    ("PSMULTEQ:", |value| {
        non_empty(value).map(|mode| StateChange::MultEq(MultEqMode::from_token(mode)))
    }),
    ("PSREFLEV ", |value| {
        number(value).map(StateChange::ReferenceLevel)
    }),
    ("PSTONE CTRL ", |value| {
        on_off(value).map(StateChange::ToneControl)
    }),
    ("PSBAS ", |value| level(value).map(StateChange::Bass)),
    ("PSTRE ", |value| level(value).map(StateChange::Treble)),
    ("PSSWL", subwoofer_level),
    ("PSLFE ", lfe),
    ("PSDRC ", |value| {
        non_empty(value)
            .map(|level| StateChange::DynamicCompression(DynamicCompression::from_token(level)))
    }),
    ("PSCINEMA EQ.", |value| {
        on_off(value).map(StateChange::CinemaEq)
    }),
    ("PSLOM ", |value| {
        on_off(value).map(StateChange::LoudnessManagement)
    }),
    ("PSDIRAC ", |value| {
        number(value).map(StateChange::DiracActiveSlot)
    }),
    ("CV", channel_volume),
    ("OPDLSSL", dirac_slot),
    ("SYSDA ", |value| {
        non_empty(value).map(|format| StateChange::InputFormat(format.to_owned()))
    }),
    ("SSINFAISFSV ", |value| {
        non_empty(value).map(|rate| StateChange::SampleRate(rate.to_owned()))
    }),
    ("SSINFAISFOR ", |value| {
        non_empty(value).map(|layout| StateChange::ChannelLayout(layout.to_owned()))
    }),
    ("SSINFSIGRES ", resolution),
    ("SSINFFRM", firmware),
    ("SSFUN", source_name),
    // Factory names and group markers share the SSFUN prefix but are not current source names.
    ("SSFUNGDN", |_| None),
    ("SSFUNGAR", |_| None),
    ("SSSOD", source_usage),
    ("VIALL", device_info),
];

/// Decodes one Telnet line (without its `\r`); never panics, invalid UTF-8 is decoded lossily.
pub fn parse_line(line: &[u8]) -> StateChange {
    let decoded = String::from_utf8_lossy(line);
    let text = decoded.trim_end();
    RULES
        .iter()
        .filter(|(prefix, _)| text.starts_with(prefix))
        .max_by_key(|(prefix, _)| prefix.len())
        .and_then(|(prefix, rule)| rule(&text[prefix.len()..]))
        .unwrap_or_else(|| StateChange::Unrecognised(text.to_owned()))
}

fn non_empty(value: &str) -> Option<&str> {
    (!value.is_empty()).then_some(value)
}

fn on_off(value: &str) -> Option<bool> {
    match value {
        ON => Some(true),
        OFF => Some(false),
        _ => None,
    }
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

fn level(value: &str) -> Option<i8> {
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
    on_off(value).map(|on| StateChange::ZonePower { zone, on })
}

fn zone_volume(zone: Zone, value: &str) -> Option<StateChange> {
    Volume::from_telnet(value)
        .ok()
        .map(|volume| StateChange::ZoneVolume { zone, volume })
}

fn zone_mute(zone: Zone, value: &str) -> Option<StateChange> {
    on_off(value).map(|muted| StateChange::ZoneMute { zone, muted })
}

fn zone_source(zone: Zone, source: Source) -> StateChange {
    StateChange::ZoneSource { zone, source }
}

/// `Z2` carries power, volume and source. Many unrelated zone 2 families (`Z2STBY…`,
/// `Z2HPF…`) share the prefix, so only known source tokens count as a source here.
fn zone2(value: &str) -> Option<StateChange> {
    if let Some(change) = zone_power(Zone::Zone2, value) {
        return Some(change);
    }
    if is_digits(value) {
        return zone_volume(Zone::Zone2, value);
    }
    match Source::from_token(value) {
        source @ Source::Known(_) => Some(zone_source(Zone::Zone2, source)),
        Source::Unknown(_) => None,
    }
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

fn quick_select(zone: Zone, value: &str) -> Option<StateChange> {
    let slot = number(value)?;
    Some(StateChange::QuickSelect { zone, slot })
}

/// `PSSWL 50` (first subwoofer) or `PSSWL2 51`.
fn subwoofer_level(value: &str) -> Option<StateChange> {
    let (index, raw_level) = value.split_once(' ')?;
    let index = match index {
        "" => FIRST_SUBWOOFER,
        digits => number(digits)?,
    };
    let level = level(raw_level)?;
    Some(StateChange::SubwooferLevel { index, level })
}

/// `PSLFE 10` means 10 dB below reference.
fn lfe(value: &str) -> Option<StateChange> {
    if value.len() != LEVEL_DIGITS {
        return None;
    }
    let attenuation: i8 = number(value)?;
    Some(StateChange::Lfe(-attenuation))
}

fn channel_volume(value: &str) -> Option<StateChange> {
    let (channel, raw_level) = value.split_once(' ')?;
    let channel = non_empty(channel)?;
    let level = level(raw_level)?;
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
        let loaded = on_off(loaded)?;
        return Some(StateChange::DiracSlotFilterLoaded { index, loaded });
    }
    let filter_type = non_empty(field.strip_prefix(DIRAC_FILTER_TYPE)?)?;
    Some(StateChange::DiracSlotFilterType {
        index,
        filter_type: filter_type.to_owned(),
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

/// The `VIALL` dump: `S/N.<serial>`, `<KEY>MAC:<address>` and `<KEY>:<version or attribute>`.
/// Identifiers get their own variants so they never end up in the unrecognised-line log.
fn device_info(value: &str) -> Option<StateChange> {
    if let Some(serial) = value.strip_prefix(DEVICE_INFO_SERIAL) {
        return non_empty(serial)
            .map(|serial| StateChange::SerialNumber(DeviceIdentifier::new(serial)));
    }
    let (key, entry) = value.split_once(DEVICE_INFO_SEPARATOR)?;
    let key = non_empty(key)?;
    if key == LIST_END {
        return None;
    }
    if key.ends_with(DEVICE_INFO_MAC_SUFFIX) {
        return Some(StateChange::MacAddress {
            interface: key.to_owned(),
            address: DeviceIdentifier::new(entry),
        });
    }
    Some(StateChange::Firmware {
        part: key.to_owned(),
        version: entry.to_owned(),
    })
}
