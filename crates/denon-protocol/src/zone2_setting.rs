//! Zone 2 tone and output settings over Telnet: tone and levels are set by their own commands,
//! the kinds in `SETTABLE_ZONE2_SETTINGS` in their answer form. Values from the FY23 protocol
//! sheet, X3800H column, page 9; every query was answered by the X3800H in the read probe of
//! 2026-10-25, also with zone 2 off.

use std::ops::RangeInclusive;

use crate::level::{LEVEL_DIGITS, LEVEL_ZERO};
use crate::telnet::{find_token, switch, switch_token};

/// `Z2PSBAS`/`Z2PSTRE` `40`-`60`; the sheet's "00=0dB" contradicts its own range, 50 is 0 dB.
pub const ZONE2_BASS_TREBLE_DECIBELS: RangeInclusive<i8> = -10..=10;
/// `Z2CVFL`/`Z2CVFR` `38`-`62` in whole dB, unlike the main zone's half steps.
pub const ZONE2_CHANNEL_LEVEL_DECIBELS: RangeInclusive<i8> = -12..=12;

const BASS: &str = "Z2PSBAS ";
const TREBLE: &str = "Z2PSTRE ";
const CHANNEL_LEVEL: &str = "Z2CV";
const CHANNELS: &str = "Z2CS";
const HIGH_PASS: &str = "Z2HPF";
const HDMI_AUDIO: &str = "Z2HDA ";
const AUTO_STANDBY: &str = "Z2STBY";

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

impl Zone2Channels {
    pub const ALL: [Self; 2] = [Self::Stereo, Self::Mono];

    fn token(self) -> &'static str {
        match self {
            Self::Stereo => "ST",
            Self::Mono => "MONO",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2HdmiAudio {
    Through,
    Pcm,
}

impl Zone2HdmiAudio {
    pub const ALL: [Self; 2] = [Self::Through, Self::Pcm];

    fn token(self) -> &'static str {
        match self {
            Self::Through => "THR",
            Self::Pcm => "PCM",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2AutoStandby {
    TwoHours,
    FourHours,
    EightHours,
    Off,
}

impl Zone2AutoStandby {
    pub const ALL: [Self; 4] = [Self::TwoHours, Self::FourHours, Self::EightHours, Self::Off];

    fn token(self) -> &'static str {
        match self {
            Self::TwoHours => "2H",
            Self::FourHours => "4H",
            Self::EightHours => "8H",
            Self::Off => "OFF",
        }
    }
}

/// Set through `Command::SetZone2Setting` (write probe 2026-10-25); bass, treble and the channel
/// levels have their own range-checked commands.
pub const SETTABLE_ZONE2_SETTINGS: [Zone2SettingKind; 4] = [
    Zone2SettingKind::Channels,
    Zone2SettingKind::HighPass,
    Zone2SettingKind::HdmiAudio,
    Zone2SettingKind::AutoStandby,
];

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
        find_token(&Zone2Channels::ALL, Zone2Channels::token, value).map(Self::Channels)
    }

    /// `Z2HPF…`, no separator.
    pub(crate) fn high_pass(value: &str) -> Option<Self> {
        switch(value).map(Self::HighPass)
    }

    pub(crate) fn hdmi_audio(value: &str) -> Option<Self> {
        find_token(&Zone2HdmiAudio::ALL, Zone2HdmiAudio::token, value).map(Self::HdmiAudio)
    }

    /// `Z2STBY…`, no separator.
    pub(crate) fn auto_standby(value: &str) -> Option<Self> {
        find_token(&Zone2AutoStandby::ALL, Zone2AutoStandby::token, value).map(Self::AutoStandby)
    }

    /// The answer form, which is also the set form.
    pub fn to_telnet(&self) -> String {
        match *self {
            Self::Bass(decibels) => format!("{BASS}{}", level(decibels)),
            Self::Treble(decibels) => format!("{TREBLE}{}", level(decibels)),
            Self::ChannelLevel { channel, decibels } => {
                format!("{CHANNEL_LEVEL}{} {}", channel.token(), level(decibels))
            }
            Self::Channels(channels) => format!("{CHANNELS}{}", channels.token()),
            Self::HighPass(on) => format!("{HIGH_PASS}{}", switch_token(on)),
            Self::HdmiAudio(audio) => format!("{HDMI_AUDIO}{}", audio.token()),
            Self::AutoStandby(standby) => format!("{AUTO_STANDBY}{}", standby.token()),
        }
    }
}

/// Two digits, 50 = 0 dB. Widened, so a value outside every range still gives a line (which the
/// parser then refuses) instead of overflowing.
fn level(decibels: i8) -> String {
    let digits = i16::from(LEVEL_ZERO) + i16::from(decibels);
    format!("{digits:0LEVEL_DIGITS$}")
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
