//! Zone 2 tone and output settings read over Telnet. Values from the FY23 protocol sheet,
//! X3800H column, page 9; every query was answered by the X3800H in the read probe of
//! 2026-10-25, also with zone 2 off.

use std::ops::RangeInclusive;

use crate::level::LEVEL_ZERO;

/// `Z2PSBAS`/`Z2PSTRE` `40`-`60`; the sheet's "00=0dB" contradicts its own range, 50 is 0 dB.
pub const ZONE2_BASS_TREBLE_DECIBELS: RangeInclusive<i8> = -10..=10;
/// `Z2CVFL`/`Z2CVFR` `38`-`62` in whole dB, unlike the main zone's half steps.
pub const ZONE2_CHANNEL_LEVEL_DECIBELS: RangeInclusive<i8> = -12..=12;
const LEVEL_DIGITS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone2Channel {
    FrontLeft,
    FrontRight,
}

impl Zone2Channel {
    pub fn token(self) -> &'static str {
        match self {
            Self::FrontLeft => "FL",
            Self::FrontRight => "FR",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2Channels {
    Stereo,
    Mono,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2HdmiAudio {
    Through,
    Pcm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2AutoStandby {
    TwoHours,
    FourHours,
    EightHours,
    Off,
}

/// One query each; `Z2CV?` answers both channel levels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone2SettingKind {
    Bass,
    Treble,
    ChannelLevels,
    Channels,
    HighPass,
    HdmiAudio,
    AutoStandby,
}

impl Zone2SettingKind {
    pub const ALL: [Self; 7] = [
        Self::Bass,
        Self::Treble,
        Self::ChannelLevels,
        Self::Channels,
        Self::HighPass,
        Self::HdmiAudio,
        Self::AutoStandby,
    ];

    pub fn query(self) -> &'static str {
        match self {
            Self::Bass => "Z2PSBAS ?",
            Self::Treble => "Z2PSTRE ?",
            Self::ChannelLevels => "Z2CV?",
            Self::Channels => "Z2CS?",
            Self::HighPass => "Z2HPF?",
            Self::HdmiAudio => "Z2HDA?",
            Self::AutoStandby => "Z2STBY?",
        }
    }
}

/// Decibels relative to flat for the tone and level values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2Setting {
    Bass(i8),
    Treble(i8),
    ChannelLevel { channel: Zone2Channel, decibels: i8 },
    Channels(Zone2Channels),
    HighPass(bool),
    HdmiAudio(Zone2HdmiAudio),
    AutoStandby(Zone2AutoStandby),
}

impl Zone2Setting {
    pub fn kind(&self) -> Zone2SettingKind {
        match self {
            Self::Bass(_) => Zone2SettingKind::Bass,
            Self::Treble(_) => Zone2SettingKind::Treble,
            Self::ChannelLevel { .. } => Zone2SettingKind::ChannelLevels,
            Self::Channels(_) => Zone2SettingKind::Channels,
            Self::HighPass(_) => Zone2SettingKind::HighPass,
            Self::HdmiAudio(_) => Zone2SettingKind::HdmiAudio,
            Self::AutoStandby(_) => Zone2SettingKind::AutoStandby,
        }
    }

    /// Stable machine name for the CLI.
    pub fn slug(&self) -> &'static str {
        match self {
            Self::Bass(_) => "bass",
            Self::Treble(_) => "treble",
            Self::ChannelLevel {
                channel: Zone2Channel::FrontLeft,
                ..
            } => "front_left",
            Self::ChannelLevel {
                channel: Zone2Channel::FrontRight,
                ..
            } => "front_right",
            Self::Channels(_) => "channels",
            Self::HighPass(_) => "high_pass",
            Self::HdmiAudio(_) => "hdmi_audio",
            Self::AutoStandby(_) => "auto_standby",
        }
    }

    pub(crate) fn bass(value: &str) -> Option<Self> {
        decibels(value, &ZONE2_BASS_TREBLE_DECIBELS).map(Self::Bass)
    }

    pub(crate) fn treble(value: &str) -> Option<Self> {
        decibels(value, &ZONE2_BASS_TREBLE_DECIBELS).map(Self::Treble)
    }

    pub(crate) fn channel_level(channel: Zone2Channel, value: &str) -> Option<Self> {
        let decibels = decibels(value, &ZONE2_CHANNEL_LEVEL_DECIBELS)?;
        Some(Self::ChannelLevel { channel, decibels })
    }

    /// `Z2CS…`, no separator.
    pub(crate) fn channels(value: &str) -> Option<Self> {
        let channels = match value {
            "ST" => Zone2Channels::Stereo,
            "MONO" => Zone2Channels::Mono,
            _ => return None,
        };
        Some(Self::Channels(channels))
    }

    /// `Z2HPF…`, no separator.
    pub(crate) fn high_pass(value: &str) -> Option<Self> {
        match value {
            "ON" => Some(Self::HighPass(true)),
            "OFF" => Some(Self::HighPass(false)),
            _ => None,
        }
    }

    pub(crate) fn hdmi_audio(value: &str) -> Option<Self> {
        let audio = match value {
            "THR" => Zone2HdmiAudio::Through,
            "PCM" => Zone2HdmiAudio::Pcm,
            _ => return None,
        };
        Some(Self::HdmiAudio(audio))
    }

    /// `Z2STBY…`, no separator.
    pub(crate) fn auto_standby(value: &str) -> Option<Self> {
        let standby = match value {
            "2H" => Zone2AutoStandby::TwoHours,
            "4H" => Zone2AutoStandby::FourHours,
            "8H" => Zone2AutoStandby::EightHours,
            "OFF" => Zone2AutoStandby::Off,
            _ => return None,
        };
        Some(Self::AutoStandby(standby))
    }
}

/// Exactly two digits, 50 = 0 dB, within `range`; anything else stays unparsed.
fn decibels(value: &str, range: &RangeInclusive<i8>) -> Option<i8> {
    let is_two_digits =
        value.len() == LEVEL_DIGITS && value.bytes().all(|byte| byte.is_ascii_digit());
    if !is_two_digits {
        return None;
    }
    let decibels = value.parse::<i8>().ok()? - LEVEL_ZERO;
    range.contains(&decibels).then_some(decibels)
}
