//! The receiver's further sound parameters (Dialogue Enhancer, Audio Delay, IMAX, Auro-Matic …):
//! the kinds in `SETTABLE_SOUND_DETAILS` take a set, the others are read only. Values and ranges
//! from the FY23 protocol sheet, X3800H column, pages 6-7; every query was answered by the X3800H
//! in the read probe of 2026-10-24.

use std::ops::RangeInclusive;

use crate::telnet::{find_token, switch, switch_token};

/// `PSDELAY`: the sheet states 0-500 ms (FY16 note) as the only range.
pub const AUDIO_DELAY_MILLISECONDS: RangeInclusive<u16> = 0..=500;
pub const BASS_SYNC_LEVELS: RangeInclusive<u8> = 0..=16;
const CONTAINMENT_AMOUNT: RangeInclusive<u8> = 1..=7;
/// The X3600H answered 0 with Audyssey LFC off (2026-12-17).
const CONTAINMENT_AMOUNT_READ: RangeInclusive<u8> = 0..=7;
const DIALOG_CONTROL: RangeInclusive<u8> = 0..=6;
/// The settable range of the sheet.
pub const EFFECT_LEVEL_DECIBELS: RangeInclusive<u8> = 1..=15;
/// The X3800H answered `PSEFF 00` in Multi Ch In (probe 2026-10-24), so 0 is read but never sent.
const EFFECT_LEVEL_READ_DECIBELS: RangeInclusive<u8> = 0..=15;
pub const DELAY_TIME_MILLISECONDS: RangeInclusive<u16> = 0..=300;
const AURO_MATIC_STRENGTH: RangeInclusive<u8> = 1..=16;
/// The sheet leaves 70 out of both lists, but the menus of both receivers offer it and the X3800H
/// took it (2026-12-20).
pub const IMAX_HIGH_PASS_HERTZ: [u16; 12] = [40, 60, 70, 80, 90, 100, 110, 120, 150, 180, 200, 250];
pub const IMAX_LOW_PASS_HERTZ: [u16; 10] = [70, 80, 90, 100, 110, 120, 150, 180, 200, 250];
const IMAX_READ_HERTZ: RangeInclusive<u16> = 1..=999;
/// Numbers come as fixed-width ASCII digits.
const TWO_DIGITS: usize = 2;
const THREE_DIGITS: usize = 3;

/// The kinds the X3800H echoed a set for in the write probes of 2026-10-25 (STEREO) and
/// 2026-10-26 (seven basic modes): Effect Level and Delay Time only in the modes where
/// AppCommand0300 offers them. The probe of 2026-10-27 (upmixers set over Web Control) added
/// Restorer, offered there, and Center Spread in Dolby Surround. Graphic EQ only without room
/// correction (probe 2026-11-15: echoed with Dirac and MultEQ off, ignored with a Dirac slot
/// active). Dynamic Compression, Loudness Management and Cinema EQ with Dolby TrueHD (probe
/// 2026-12-21), ignored with stereo PCM. Headphone EQ while headphones are plugged in, also with a
/// Dirac slot active (probe 2026-12-26), ignored without them. The others got no echo in any mode and kept their value.
pub const SETTABLE_SOUND_DETAILS: [SoundDetailKind; 18] = [
    SoundDetailKind::DialogueEnhancer,
    SoundDetailKind::AudioDelay,
    SoundDetailKind::BassSync,
    SoundDetailKind::GraphicEq,
    SoundDetailKind::HeadphoneEq,
    SoundDetailKind::SpeakerVirtualizer,
    SoundDetailKind::Imax,
    SoundDetailKind::ImaxAudio,
    SoundDetailKind::ImaxHighPass,
    SoundDetailKind::ImaxLowPass,
    SoundDetailKind::ImaxSubwooferOutput,
    SoundDetailKind::EffectLevel,
    SoundDetailKind::DelayTime,
    SoundDetailKind::Restorer,
    SoundDetailKind::DynamicCompression,
    SoundDetailKind::LoudnessManagement,
    SoundDetailKind::CinemaEq,
    SoundDetailKind::CenterSpread,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SoundDetailKind {
    DialogueEnhancer,
    AudioDelay,
    BassSync,
    GraphicEq,
    HeadphoneEq,
    Restorer,
    DynamicCompression,
    LoudnessManagement,
    CinemaEq,
    AudysseyLfc,
    ContainmentAmount,
    CenterSpread,
    SpeakerVirtualizer,
    NeuralX,
    DialogControl,
    Imax,
    ImaxAudio,
    ImaxHighPass,
    ImaxLowPass,
    ImaxSubwooferOutput,
    EffectLevel,
    DelayTime,
    AuroMaticPreset,
    AuroMaticStrength,
    AuroMaticMode,
}

impl SoundDetailKind {
    pub const ALL: [Self; 25] = [
        Self::DialogueEnhancer,
        Self::AudioDelay,
        Self::BassSync,
        Self::GraphicEq,
        Self::HeadphoneEq,
        Self::Restorer,
        Self::DynamicCompression,
        Self::LoudnessManagement,
        Self::CinemaEq,
        Self::AudysseyLfc,
        Self::ContainmentAmount,
        Self::CenterSpread,
        Self::SpeakerVirtualizer,
        Self::NeuralX,
        Self::DialogControl,
        Self::Imax,
        Self::ImaxAudio,
        Self::ImaxHighPass,
        Self::ImaxLowPass,
        Self::ImaxSubwooferOutput,
        Self::EffectLevel,
        Self::DelayTime,
        Self::AuroMaticPreset,
        Self::AuroMaticStrength,
        Self::AuroMaticMode,
    ];

    /// The Telnet line prefix including its separator.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::DialogueEnhancer => "PSDEH ",
            Self::AudioDelay => "PSDELAY ",
            Self::BassSync => "PSBSC ",
            Self::GraphicEq => "PSGEQ ",
            Self::HeadphoneEq => "PSHEQ ",
            Self::Restorer => "PSRSTR ",
            Self::DynamicCompression => "PSDRC ",
            Self::LoudnessManagement => "PSLOM ",
            Self::CinemaEq => "PSCINEMA EQ.",
            Self::AudysseyLfc => "PSLFC ",
            Self::ContainmentAmount => "PSCNTAMT ",
            Self::CenterSpread => "PSCES ",
            Self::SpeakerVirtualizer => "PSSPV ",
            Self::NeuralX => "PSNEURAL ",
            Self::DialogControl => "PSDIC ",
            Self::Imax => "PSIMAX ",
            Self::ImaxAudio => "PSIMAXAUD ",
            Self::ImaxHighPass => "PSIMAXHPF ",
            Self::ImaxLowPass => "PSIMAXLPF ",
            Self::ImaxSubwooferOutput => "PSIMAXSWO ",
            Self::EffectLevel => "PSEFF ",
            Self::DelayTime => "PSDEL ",
            Self::AuroMaticPreset => "PSAUROPR ",
            Self::AuroMaticStrength => "PSAUROST ",
            Self::AuroMaticMode => "PSAUROMODE ",
        }
    }

    pub fn query(self) -> &'static str {
        match self {
            Self::DialogueEnhancer => "PSDEH ?",
            Self::AudioDelay => "PSDELAY ?",
            Self::BassSync => "PSBSC ?",
            Self::GraphicEq => "PSGEQ ?",
            Self::HeadphoneEq => "PSHEQ ?",
            Self::Restorer => "PSRSTR ?",
            Self::DynamicCompression => "PSDRC ?",
            Self::LoudnessManagement => "PSLOM ?",
            Self::CinemaEq => "PSCINEMA EQ. ?",
            Self::AudysseyLfc => "PSLFC ?",
            Self::ContainmentAmount => "PSCNTAMT ?",
            Self::CenterSpread => "PSCES ?",
            Self::SpeakerVirtualizer => "PSSPV ?",
            Self::NeuralX => "PSNEURAL ?",
            Self::DialogControl => "PSDIC ?",
            Self::Imax => "PSIMAX ?",
            Self::ImaxAudio => "PSIMAXAUD ?",
            Self::ImaxHighPass => "PSIMAXHPF ?",
            Self::ImaxLowPass => "PSIMAXLPF ?",
            Self::ImaxSubwooferOutput => "PSIMAXSWO ?",
            Self::EffectLevel => "PSEFF ?",
            Self::DelayTime => "PSDEL ?",
            Self::AuroMaticPreset => "PSAUROPR ?",
            Self::AuroMaticStrength => "PSAUROST ?",
            Self::AuroMaticMode => "PSAUROMODE ?",
        }
    }

    /// Stable machine name for the CLI.
    pub fn slug(self) -> &'static str {
        match self {
            Self::DialogueEnhancer => "dialogue_enhancer",
            Self::AudioDelay => "audio_delay",
            Self::BassSync => "bass_sync",
            Self::GraphicEq => "graphic_eq",
            Self::HeadphoneEq => "headphone_eq",
            Self::Restorer => "restorer",
            Self::DynamicCompression => "dynamic_compression",
            Self::LoudnessManagement => "loudness_management",
            Self::CinemaEq => "cinema_eq",
            Self::AudysseyLfc => "audyssey_lfc",
            Self::ContainmentAmount => "containment_amount",
            Self::CenterSpread => "center_spread",
            Self::SpeakerVirtualizer => "speaker_virtualizer",
            Self::NeuralX => "neural_x",
            Self::DialogControl => "dialog_control",
            Self::Imax => "imax",
            Self::ImaxAudio => "imax_audio",
            Self::ImaxHighPass => "imax_high_pass",
            Self::ImaxLowPass => "imax_low_pass",
            Self::ImaxSubwooferOutput => "imax_subwoofer_output",
            Self::EffectLevel => "effect_level",
            Self::DelayTime => "delay_time",
            Self::AuroMaticPreset => "auro_matic_preset",
            Self::AuroMaticStrength => "auro_matic_strength",
            Self::AuroMaticMode => "auro_matic_mode",
        }
    }

    /// `None` for a value outside the sheet's vocabulary or range: never clamped.
    pub(crate) fn parse(self, value: &str) -> Option<SoundDetail> {
        let detail = match self {
            Self::DialogueEnhancer => {
                SoundDetail::DialogueEnhancer(Intensity::from_enhancer(value)?)
            }
            Self::AudioDelay => {
                SoundDetail::AudioDelay(number(value, THREE_DIGITS, &AUDIO_DELAY_MILLISECONDS)?)
            }
            Self::BassSync => SoundDetail::BassSync(number(value, TWO_DIGITS, &BASS_SYNC_LEVELS)?),
            Self::GraphicEq => SoundDetail::GraphicEq(switch(value)?),
            Self::HeadphoneEq => SoundDetail::HeadphoneEq(switch(value)?),
            Self::Restorer => SoundDetail::Restorer(Intensity::from_restorer(value)?),
            Self::DynamicCompression => {
                SoundDetail::DynamicCompression(DynamicCompression::from_token(value)?)
            }
            Self::LoudnessManagement => SoundDetail::LoudnessManagement(switch(value)?),
            Self::CinemaEq => SoundDetail::CinemaEq(switch(value)?),
            Self::AudysseyLfc => SoundDetail::AudysseyLfc(switch(value)?),
            Self::ContainmentAmount => {
                SoundDetail::ContainmentAmount(number(value, TWO_DIGITS, &CONTAINMENT_AMOUNT_READ)?)
            }
            Self::CenterSpread => SoundDetail::CenterSpread(switch(value)?),
            Self::SpeakerVirtualizer => SoundDetail::SpeakerVirtualizer(switch(value)?),
            Self::NeuralX => SoundDetail::NeuralX(switch(value)?),
            Self::DialogControl => {
                SoundDetail::DialogControl(number(value, TWO_DIGITS, &DIALOG_CONTROL)?)
            }
            Self::Imax => SoundDetail::Imax(ImaxMode::from_token(value)?),
            Self::ImaxAudio => SoundDetail::ImaxAudio(ImaxAudio::from_token(value)?),
            Self::ImaxHighPass => {
                SoundDetail::ImaxHighPass(number(value, THREE_DIGITS, &IMAX_READ_HERTZ)?)
            }
            Self::ImaxLowPass => {
                SoundDetail::ImaxLowPass(number(value, THREE_DIGITS, &IMAX_READ_HERTZ)?)
            }
            Self::ImaxSubwooferOutput => {
                SoundDetail::ImaxSubwooferOutput(ImaxSubwooferOutput::from_token(value)?)
            }
            Self::EffectLevel => {
                SoundDetail::EffectLevel(number(value, TWO_DIGITS, &EFFECT_LEVEL_READ_DECIBELS)?)
            }
            Self::DelayTime => {
                SoundDetail::DelayTime(number(value, THREE_DIGITS, &DELAY_TIME_MILLISECONDS)?)
            }
            Self::AuroMaticPreset => {
                SoundDetail::AuroMaticPreset(AuroMaticPreset::from_token(value)?)
            }
            Self::AuroMaticStrength => {
                SoundDetail::AuroMaticStrength(number(value, TWO_DIGITS, &AURO_MATIC_STRENGTH)?)
            }
            Self::AuroMaticMode => SoundDetail::AuroMaticMode(AuroMaticMode::from_token(value)?),
        };
        Some(detail)
    }
}

/// One value per kind; numbers in the unit the receiver uses (milliseconds, decibels, hertz).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundDetail {
    DialogueEnhancer(Intensity),
    AudioDelay(u16),
    BassSync(u8),
    GraphicEq(bool),
    HeadphoneEq(bool),
    Restorer(Intensity),
    DynamicCompression(DynamicCompression),
    LoudnessManagement(bool),
    CinemaEq(bool),
    AudysseyLfc(bool),
    ContainmentAmount(u8),
    CenterSpread(bool),
    SpeakerVirtualizer(bool),
    NeuralX(bool),
    DialogControl(u8),
    Imax(ImaxMode),
    ImaxAudio(ImaxAudio),
    ImaxHighPass(u16),
    ImaxLowPass(u16),
    ImaxSubwooferOutput(ImaxSubwooferOutput),
    EffectLevel(u8),
    DelayTime(u16),
    AuroMaticPreset(AuroMaticPreset),
    AuroMaticStrength(u8),
    AuroMaticMode(AuroMaticMode),
}

impl SoundDetail {
    pub fn kind(&self) -> SoundDetailKind {
        match self {
            Self::DialogueEnhancer(_) => SoundDetailKind::DialogueEnhancer,
            Self::AudioDelay(_) => SoundDetailKind::AudioDelay,
            Self::BassSync(_) => SoundDetailKind::BassSync,
            Self::GraphicEq(_) => SoundDetailKind::GraphicEq,
            Self::HeadphoneEq(_) => SoundDetailKind::HeadphoneEq,
            Self::Restorer(_) => SoundDetailKind::Restorer,
            Self::DynamicCompression(_) => SoundDetailKind::DynamicCompression,
            Self::LoudnessManagement(_) => SoundDetailKind::LoudnessManagement,
            Self::CinemaEq(_) => SoundDetailKind::CinemaEq,
            Self::AudysseyLfc(_) => SoundDetailKind::AudysseyLfc,
            Self::ContainmentAmount(_) => SoundDetailKind::ContainmentAmount,
            Self::CenterSpread(_) => SoundDetailKind::CenterSpread,
            Self::SpeakerVirtualizer(_) => SoundDetailKind::SpeakerVirtualizer,
            Self::NeuralX(_) => SoundDetailKind::NeuralX,
            Self::DialogControl(_) => SoundDetailKind::DialogControl,
            Self::Imax(_) => SoundDetailKind::Imax,
            Self::ImaxAudio(_) => SoundDetailKind::ImaxAudio,
            Self::ImaxHighPass(_) => SoundDetailKind::ImaxHighPass,
            Self::ImaxLowPass(_) => SoundDetailKind::ImaxLowPass,
            Self::ImaxSubwooferOutput(_) => SoundDetailKind::ImaxSubwooferOutput,
            Self::EffectLevel(_) => SoundDetailKind::EffectLevel,
            Self::DelayTime(_) => SoundDetailKind::DelayTime,
            Self::AuroMaticPreset(_) => SoundDetailKind::AuroMaticPreset,
            Self::AuroMaticStrength(_) => SoundDetailKind::AuroMaticStrength,
            Self::AuroMaticMode(_) => SoundDetailKind::AuroMaticMode,
        }
    }

    /// Whether the value lies in the sheet's set range. Receivers also report some values the
    /// sheet never sets; those are read but not sent.
    pub fn is_in_set_range(&self) -> bool {
        match *self {
            Self::EffectLevel(decibels) => EFFECT_LEVEL_DECIBELS.contains(&decibels),
            Self::ContainmentAmount(amount) => CONTAINMENT_AMOUNT.contains(&amount),
            Self::ImaxHighPass(hertz) => IMAX_HIGH_PASS_HERTZ.contains(&hertz),
            Self::ImaxLowPass(hertz) => IMAX_LOW_PASS_HERTZ.contains(&hertz),
            _ => true,
        }
    }

    /// The answer form, which is also the set form.
    pub fn to_telnet(&self) -> String {
        let value = match *self {
            Self::DialogueEnhancer(intensity) => intensity.enhancer_token().to_owned(),
            Self::Restorer(intensity) => intensity.restorer_token().to_owned(),
            Self::DynamicCompression(level) => level.token().to_owned(),
            Self::GraphicEq(on)
            | Self::LoudnessManagement(on)
            | Self::CinemaEq(on)
            | Self::HeadphoneEq(on)
            | Self::AudysseyLfc(on)
            | Self::CenterSpread(on)
            | Self::SpeakerVirtualizer(on)
            | Self::NeuralX(on) => switch_token(on).to_owned(),
            Self::BassSync(value)
            | Self::ContainmentAmount(value)
            | Self::DialogControl(value)
            | Self::EffectLevel(value)
            | Self::AuroMaticStrength(value) => format!("{value:0TWO_DIGITS$}"),
            Self::AudioDelay(value)
            | Self::ImaxHighPass(value)
            | Self::ImaxLowPass(value)
            | Self::DelayTime(value) => format!("{value:0THREE_DIGITS$}"),
            Self::Imax(mode) => mode.token().to_owned(),
            Self::ImaxAudio(audio) => audio.token().to_owned(),
            Self::ImaxSubwooferOutput(output) => output.token().to_owned(),
            Self::AuroMaticPreset(preset) => preset.token().to_owned(),
            Self::AuroMaticMode(mode) => mode.token().to_owned(),
        };
        format!("{}{value}", self.kind().prefix())
    }
}

/// Dialogue Enhancer and Restorer levels. The Restorer's `LOW`/`MED`/`HI` are the sheet's
/// MODE3/MODE2/MODE1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intensity {
    Off,
    Low,
    Medium,
    High,
}

impl Intensity {
    pub const ALL: [Self; 4] = [Self::Off, Self::Low, Self::Medium, Self::High];

    fn enhancer_token(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Low => "LOW",
            Self::Medium => "MED",
            Self::High => "HIGH",
        }
    }

    fn restorer_token(self) -> &'static str {
        match self {
            Self::High => "HI",
            other => other.enhancer_token(),
        }
    }

    fn from_enhancer(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::enhancer_token, token)
    }

    fn from_restorer(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::restorer_token, token)
    }
}

/// `PSDRC` dynamic range compression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicCompression {
    Off,
    Auto,
    Low,
    Medium,
    High,
}

impl DynamicCompression {
    pub const ALL: [Self; 5] = [Self::Off, Self::Auto, Self::Low, Self::Medium, Self::High];

    fn token(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Auto => "AUTO",
            Self::Low => "LOW",
            Self::Medium => "MID",
            Self::High => "HI",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImaxMode {
    Auto,
    Off,
}

impl ImaxMode {
    pub const ALL: [Self; 2] = [Self::Auto, Self::Off];

    fn token(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Off => "OFF",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImaxAudio {
    Auto,
    Manual,
}

impl ImaxAudio {
    pub const ALL: [Self; 2] = [Self::Auto, Self::Manual];

    fn token(self) -> &'static str {
        match self {
            Self::Auto => "AUTO",
            Self::Manual => "MANUAL",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImaxSubwooferOutput {
    LfeAndMain,
    Lfe,
}

impl ImaxSubwooferOutput {
    pub const ALL: [Self; 2] = [Self::LfeAndMain, Self::Lfe];

    fn token(self) -> &'static str {
        match self {
            Self::LfeAndMain => "L+M",
            Self::Lfe => "LFE",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuroMaticPreset {
    Small,
    Medium,
    Large,
    Speech,
    Movie,
}

impl AuroMaticPreset {
    const ALL: [Self; 5] = [
        Self::Small,
        Self::Medium,
        Self::Large,
        Self::Speech,
        Self::Movie,
    ];

    fn token(self) -> &'static str {
        match self {
            Self::Small => "SMA",
            Self::Medium => "MED",
            Self::Large => "LAR",
            Self::Speech => "SPE",
            Self::Movie => "MOV",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuroMaticMode {
    Direct,
    Expansion,
}

impl AuroMaticMode {
    const ALL: [Self; 2] = [Self::Direct, Self::Expansion];

    fn token(self) -> &'static str {
        match self {
            Self::Direct => "DRCT",
            Self::Expansion => "EXP",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        find_token(&Self::ALL, Self::token, token)
    }
}

fn number<T>(value: &str, digits: usize, range: &RangeInclusive<T>) -> Option<T>
where
    T: std::str::FromStr + PartialOrd,
{
    let fixed_width = value.len() == digits && value.bytes().all(|byte| byte.is_ascii_digit());
    if !fixed_width {
        return None;
    }
    value.parse().ok().filter(|parsed| range.contains(parsed))
}
