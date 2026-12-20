//! The speaker setup over Telnet: configuration, level, distance and crossover per speaker, and
//! the tactile transducer. None of these families is in the protocol sheet; formats, ranges and
//! the silent refusal of values outside them were measured on the X3800H (probes 2026-10-25).

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use crate::change::{Channel, KnownChannel};
use crate::level::{LEVEL_DIGITS, LEVEL_ZERO};
use crate::{Capabilities, ChannelLevel, LEVEL_LIMIT_DECIBELS, SUBWOOFER_OUTPUT_LFE, XmlElement};

/// The crossover and tactile low-pass choices of the X3800H's Web Control app (`speakers` 6),
/// the widest list known; its `0` has no known meaning and is left out.
pub const CROSSOVER_HERTZ: [u16; 12] = [40, 60, 70, 80, 90, 100, 110, 120, 150, 180, 200, 250];
/// The X3600H's page lists no 70 Hz (recording 2026-12-17), nor does its manual's crossover menu.
const X3600H_MODEL: &str = "AVR-X3600H";
const X3600H_CROSSOVER_HERTZ: [u16; 11] = [40, 60, 80, 90, 100, 110, 120, 150, 180, 200, 250];
/// `SSTTRLEV 40` was taken (-10 dB); the upper end mirrors it.
pub const TACTILE_LEVEL_DECIBELS: RangeInclusive<i8> = -10..=10;
/// 18.00 m in centimetres, the Web Control app's maximum; feet and milliseconds stay below it.
pub const MAXIMUM_DISTANCE_RAW: u16 = 1800;
const DISTANCE_DIGITS: usize = 4;
const HERTZ_DIGITS: usize = 3;
const FULL_BAND: &str = "FUL";
/// `SSSPCSBK` is sent twice (probes 2026-11-14): presence, then count. The two are told apart by
/// the value, not the order, which a single pushed change does not carry. The X3600H says `NON`
/// where the X3800H says `NO` (recording 2026-12-17).
const SURROUND_BACK: &str = "SBK";
const ABSENT_VALUES: [&str; 2] = ["NO", "NON"];
const PRESENCE_VALUES: [&str; 3] = ["YES", ABSENT_VALUES[0], ABSENT_VALUES[1]];
const SUBWOOFER: &str = "SWF";
const LARGE: &str = "LAR";
const VALUE_SEPARATOR: char = ' ';
const UNIT_ELEMENT: &str = "Unit";
const MILLISECONDS_MAXIMUM_ELEMENT: &str = "MsecMax";
const LIST_ELEMENT: &str = "List";
const INDEX_ATTRIBUTE: &str = "index";
const DISPLAY_ATTRIBUTE: &str = "display";
/// `display` values of the rows the Web Control app shows.
const SHOWN_DISPLAYS: [&str; 2] = ["2", "3"];
/// Raw distances are centimetres for metres and feet.
const CENTIMETRES_PER_METRE: f32 = 100.0;
const RATIO_ELEMENT: &str = "M2FConvertRatio";
/// `<M2FConvertRatio>` values: hundredths of a centimetre per foot.
const THIRTY_CENTIMETRE_RATIO: &str = "3000";
const TRUE_FOOT_RATIO: &str = "3048";
const CENTIMETRES_PER_THIRTY_CENTIMETRE_FOOT: f32 = 30.0;
const CENTIMETRES_PER_TENTH_OF_A_THIRTY_CENTIMETRE_FOOT: u16 = 3;
const CENTIMETRES_PER_TRUE_FOOT: f32 = 30.48;
/// Raw milliseconds are tenths.
const RAW_PER_MILLISECOND: f32 = 10.0;
const TENTHS_PER_UNIT: f32 = 10.0;
const METRE_DECIMALS: usize = 2;
const TENTH_DECIMALS: usize = 1;
/// The distances page's own speaker index table (the receiver's Web Control script, distances component);
/// the level and crossover pages use other tables.
const DISTANCE_PAGE_CHANNELS: [KnownChannel; 34] = [
    KnownChannel::FrontLeft,
    KnownChannel::FrontRight,
    KnownChannel::Center,
    KnownChannel::Subwoofer,
    KnownChannel::Subwoofer2,
    KnownChannel::Subwoofer3,
    KnownChannel::Subwoofer4,
    KnownChannel::SurroundLeft,
    KnownChannel::SurroundRight,
    KnownChannel::SurroundBackLeft,
    KnownChannel::SurroundBackRight,
    KnownChannel::SurroundBack,
    KnownChannel::FrontWideLeft,
    KnownChannel::FrontWideRight,
    KnownChannel::FrontHeightLeft,
    KnownChannel::FrontHeightRight,
    KnownChannel::FrontDolbyLeft,
    KnownChannel::FrontDolbyRight,
    KnownChannel::TopFrontLeft,
    KnownChannel::TopFrontRight,
    KnownChannel::TopMiddleLeft,
    KnownChannel::TopMiddleRight,
    KnownChannel::SurroundDolbyLeft,
    KnownChannel::SurroundDolbyRight,
    KnownChannel::TopRearLeft,
    KnownChannel::TopRearRight,
    KnownChannel::SurroundHeightLeft,
    KnownChannel::SurroundHeightRight,
    KnownChannel::RearHeightLeft,
    KnownChannel::RearHeightRight,
    KnownChannel::BackDolbyLeft,
    KnownChannel::BackDolbyRight,
    KnownChannel::CenterHeight,
    KnownChannel::TopSurround,
];

/// Speaker groups of `SSCFR`, one crossover each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CrossoverGroup {
    Front,
    Center,
    Surround,
    SurroundBack,
    FrontHeight,
    TopFront,
    TopMiddle,
    FrontDolby,
    SurroundDolby,
    TopRear,
    RearHeight,
    BackDolby,
    SurroundHeight,
    TopSurround,
    CenterHeight,
}

impl CrossoverGroup {
    pub const ALL: [Self; 15] = [
        Self::Front,
        Self::Center,
        Self::Surround,
        Self::SurroundBack,
        Self::FrontHeight,
        Self::TopFront,
        Self::TopMiddle,
        Self::FrontDolby,
        Self::SurroundDolby,
        Self::TopRear,
        Self::RearHeight,
        Self::BackDolby,
        Self::SurroundHeight,
        Self::TopSurround,
        Self::CenterHeight,
    ];

    pub fn token(self) -> &'static str {
        match self {
            Self::Front => "FRO",
            Self::Center => "CEN",
            Self::Surround => "SUA",
            Self::SurroundBack => SURROUND_BACK,
            Self::FrontHeight => "FRH",
            Self::TopFront => "TFR",
            Self::TopMiddle => "TPM",
            Self::FrontDolby => "FRD",
            Self::SurroundDolby => "SUD",
            Self::TopRear => "TPR",
            Self::RearHeight => "RHE",
            Self::BackDolby => "BKD",
            Self::SurroundHeight => "SHE",
            Self::TopSurround => "TPS",
            Self::CenterHeight => "CHE",
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|group| group.token() == token)
    }

    /// The speakers a group's crossover applies to. Inferred from the token names; the receiver
    /// documents no mapping.
    pub fn channels(self) -> &'static [KnownChannel] {
        use KnownChannel as Speaker;
        match self {
            Self::Front => &[Speaker::FrontLeft, Speaker::FrontRight],
            Self::Center => &[Speaker::Center],
            Self::Surround => &[Speaker::SurroundLeft, Speaker::SurroundRight],
            Self::SurroundBack => &[
                Speaker::SurroundBackLeft,
                Speaker::SurroundBackRight,
                Speaker::SurroundBack,
            ],
            Self::FrontHeight => &[Speaker::FrontHeightLeft, Speaker::FrontHeightRight],
            Self::TopFront => &[Speaker::TopFrontLeft, Speaker::TopFrontRight],
            Self::TopMiddle => &[Speaker::TopMiddleLeft, Speaker::TopMiddleRight],
            Self::FrontDolby => &[Speaker::FrontDolbyLeft, Speaker::FrontDolbyRight],
            Self::SurroundDolby => &[Speaker::SurroundDolbyLeft, Speaker::SurroundDolbyRight],
            Self::TopRear => &[Speaker::TopRearLeft, Speaker::TopRearRight],
            Self::RearHeight => &[Speaker::RearHeightLeft, Speaker::RearHeightRight],
            Self::BackDolby => &[Speaker::BackDolbyLeft, Speaker::BackDolbyRight],
            Self::SurroundHeight => &[Speaker::SurroundHeightLeft, Speaker::SurroundHeightRight],
            Self::TopSurround => &[Speaker::TopSurround],
            Self::CenterHeight => &[Speaker::CenterHeight],
        }
    }
}

/// One query each; a query is answered by a list of lines of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SpeakerSetupKind {
    Configuration,
    Levels,
    Distances,
    Crossovers,
    TactileTransducer,
}

impl SpeakerSetupKind {
    pub const ALL: [Self; 5] = [
        Self::Configuration,
        Self::Levels,
        Self::Distances,
        Self::Crossovers,
        Self::TactileTransducer,
    ];

    /// Lists that end with `<family> END`; a query of these is complete only then, up to 0.42 s
    /// after its first line (`SSLEV`; `SSCFR` 0.16 s, `SSTTR` 0.03 s, probe 2026-10-25). `SSSPC`
    /// has no end marker.
    pub fn has_end_marker(self) -> bool {
        !matches!(self, Self::Configuration)
    }

    pub fn query(self) -> &'static str {
        match self {
            Self::Configuration => "SSSPC ?",
            Self::Levels => "SSLEV ?",
            Self::Distances => "SSSDE ?",
            Self::Crossovers => "SSCFR ?",
            Self::TactileTransducer => "SSTTR ?",
        }
    }
}

/// One line of the speaker setup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeakerSetupLine {
    /// `SSSPC<name> <value>`, kept raw: most tokens are undocumented.
    Configuration {
        name: String,
        value: String,
    },
    /// The second `SSSPCSBK` line: the number of surround back speakers (`2SP`), as opposed to
    /// the first line's presence (`YES`/`NO`/`NON`).
    SurroundBackCount(String),
    /// Setup (calibration) level, not the `CV` channel level adjust.
    Level {
        channel: Channel,
        level: ChannelLevel,
    },
    /// Raw in the unit of the Web Control distances page: centimetres, or 0.1 ms.
    Distance {
        channel: Channel,
        raw: u16,
    },
    Crossover {
        group: CrossoverGroup,
        setting: CrossoverSetting,
    },
    TactileTransducerOn(bool),
    /// Decibels relative to flat.
    TactileTransducerLevel(i8),
    TactileTransducerLowPass(u16),
}

impl SpeakerSetupLine {
    pub fn kind(&self) -> SpeakerSetupKind {
        match self {
            Self::Configuration { .. } | Self::SurroundBackCount(_) => {
                SpeakerSetupKind::Configuration
            }
            Self::Level { .. } => SpeakerSetupKind::Levels,
            Self::Distance { .. } => SpeakerSetupKind::Distances,
            Self::Crossover { .. } => SpeakerSetupKind::Crossovers,
            Self::TactileTransducerOn(_)
            | Self::TactileTransducerLevel(_)
            | Self::TactileTransducerLowPass(_) => SpeakerSetupKind::TactileTransducer,
        }
    }

    pub(crate) fn configuration(value: &str) -> Option<Self> {
        let (name, value) = split(value)?;
        let is_count = name == SURROUND_BACK && !PRESENCE_VALUES.contains(&value);
        if is_count {
            return Some(Self::SurroundBackCount(value.to_owned()));
        }
        Some(Self::Configuration {
            name: name.to_owned(),
            value: value.to_owned(),
        })
    }

    pub(crate) fn level(value: &str) -> Option<Self> {
        let (channel, digits) = split(value)?;
        let level = ChannelLevel::from_telnet(digits).ok()?;
        let within = level.decibels().abs() <= LEVEL_LIMIT_DECIBELS;
        within.then(|| Self::Level {
            channel: Channel::from_token(channel),
            level,
        })
    }

    pub(crate) fn distance(value: &str) -> Option<Self> {
        let (channel, digits) = split(value)?;
        let raw = digits_of_length(digits, DISTANCE_DIGITS)?;
        (raw <= MAXIMUM_DISTANCE_RAW).then(|| Self::Distance {
            channel: Channel::from_token(channel),
            raw,
        })
    }

    pub(crate) fn crossover(value: &str) -> Option<Self> {
        let (group, digits) = split(value)?;
        let group = CrossoverGroup::from_token(group)?;
        let setting = if digits == FULL_BAND {
            CrossoverSetting::FullBand
        } else {
            CrossoverSetting::Hertz(offered_hertz(digits)?)
        };
        Some(Self::Crossover { group, setting })
    }

    pub(crate) fn tactile_transducer_on(value: &str) -> Option<Self> {
        match value {
            "ON" => Some(Self::TactileTransducerOn(true)),
            "OFF" => Some(Self::TactileTransducerOn(false)),
            _ => None,
        }
    }

    pub(crate) fn tactile_transducer_level(value: &str) -> Option<Self> {
        let raw = digits_of_length(value, LEVEL_DIGITS)?;
        let decibels = i8::try_from(raw).ok()? - LEVEL_ZERO;
        TACTILE_LEVEL_DECIBELS
            .contains(&decibels)
            .then_some(Self::TactileTransducerLevel(decibels))
    }

    pub(crate) fn tactile_transducer_low_pass(value: &str) -> Option<Self> {
        offered_hertz(value).map(Self::TactileTransducerLowPass)
    }
}

/// A group's crossover: one of `CROSSOVER_HERTZ`, or Full Band (no crossover, the Web Control's
/// other choice; `SSCFRFRO FUL` after a speaker preset switch, probe 2026-10-25). Full Band is
/// read only: it was never set in a probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrossoverSetting {
    Hertz(u16),
    FullBand,
}

fn split(value: &str) -> Option<(&str, &str)> {
    let (name, rest) = value.split_once(VALUE_SEPARATOR)?;
    let both_present = !name.is_empty() && !rest.is_empty();
    both_present.then_some((name, rest))
}

fn digits_of_length(value: &str, length: usize) -> Option<u16> {
    let is_digits = value.len() == length && value.bytes().all(|byte| byte.is_ascii_digit());
    if !is_digits {
        return None;
    }
    value.parse().ok()
}

/// The crossover and tactile low-pass choices of the receiver's model; a model without a
/// recorded list, or none known yet, gets `CROSSOVER_HERTZ`.
pub fn offered_crossover_hertz(capabilities: Option<&Capabilities>) -> &'static [u16] {
    let is_x3600h = capabilities.is_some_and(|capabilities| capabilities.model == X3600H_MODEL);
    if is_x3600h {
        return &X3600H_CROSSOVER_HERTZ;
    }
    &CROSSOVER_HERTZ
}

fn offered_hertz(value: &str) -> Option<u16> {
    let hertz = digits_of_length(value, HERTZ_DIGITS)?;
    CROSSOVER_HERTZ.contains(&hertz).then_some(hertz)
}

/// The speaker setup as the receiver reported it; a value missing from a map is unknown.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SpeakerSetup {
    /// `SSSPC` name -> value; a name sent twice keeps the latest value. `SBK` holds the presence
    /// of surround back speakers, their count is `surround_back_count`.
    pub configuration: BTreeMap<String, String>,
    pub surround_back_count: Option<String>,
    pub levels: BTreeMap<Channel, ChannelLevel>,
    pub distances: BTreeMap<Channel, u16>,
    pub crossovers: BTreeMap<CrossoverGroup, CrossoverSetting>,
    pub tactile_transducer: TactileTransducer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TactileTransducer {
    pub on: Option<bool>,
    /// Decibels relative to flat.
    pub level: Option<i8>,
    pub low_pass: Option<u16>,
}

impl SpeakerSetup {
    /// The layout's speakers in page order; without a layout every channel with a reported
    /// level, in `KnownChannel::ALL` order.
    pub fn present_channels(&self, layout: Option<&SpeakerLayout>) -> Vec<KnownChannel> {
        if let Some(layout) = layout {
            return layout.channels.clone();
        }
        KnownChannel::ALL
            .iter()
            .copied()
            .filter(|channel| self.levels.contains_key(&Channel::Known(*channel)))
            .collect()
    }

    /// The crossovers the speakers play with. A Large group has none while no subwoofer is set:
    /// Denon's manual gives a Large speaker a crossover only with the subwoofer mode
    /// "LFE+Main", which needs a subwoofer, and the X3600H's Web Control page then shows
    /// Full Band beside the stored `SSCFRFRO 040` (recording 2026-12-17). With a subwoofer
    /// `subwoofer_output` decides, the value of `SetupValueKind::SubwooferOutput`; where it is
    /// not known, the stored value stands.
    pub fn effective_crossovers(
        &self,
        subwoofer_output: Option<&str>,
    ) -> BTreeMap<CrossoverGroup, CrossoverSetting> {
        let without_subwoofer = self
            .configuration
            .get(SUBWOOFER)
            .is_some_and(|subwoofer| ABSENT_VALUES.contains(&subwoofer.as_str()));
        let without_crossover = without_subwoofer || subwoofer_output == Some(SUBWOOFER_OUTPUT_LFE);
        let is_large = |group: CrossoverGroup| {
            self.configuration
                .get(group.token())
                .is_some_and(|size| size == LARGE)
        };
        self.crossovers
            .iter()
            .map(|(group, setting)| {
                let full_band = without_crossover && is_large(*group);
                let effective = if full_band {
                    CrossoverSetting::FullBand
                } else {
                    *setting
                };
                (*group, effective)
            })
            .collect()
    }

    /// The `effective_crossovers` of the groups with a speaker in the layout; without a layout every
    /// reported group. The receiver stores a crossover for speakers it does not have, too.
    pub fn present_crossovers(
        &self,
        layout: Option<&SpeakerLayout>,
        subwoofer_output: Option<&str>,
    ) -> BTreeMap<CrossoverGroup, CrossoverSetting> {
        let is_present = |group: CrossoverGroup| {
            layout.is_none_or(|layout| {
                group
                    .channels()
                    .iter()
                    .any(|channel| layout.channels.contains(channel))
            })
        };
        let mut crossovers = self.effective_crossovers(subwoofer_output);
        crossovers.retain(|group, _| is_present(*group));
        crossovers
    }

    /// `true` when the stored value changed.
    pub(crate) fn store(&mut self, line: &SpeakerSetupLine) -> bool {
        match line {
            SpeakerSetupLine::Configuration { name, value } => {
                store_entry(&mut self.configuration, name.clone(), value.clone())
            }
            SpeakerSetupLine::SurroundBackCount(count) => {
                store_value(&mut self.surround_back_count, count.clone())
            }
            SpeakerSetupLine::Level { channel, level } => {
                store_entry(&mut self.levels, channel.clone(), *level)
            }
            SpeakerSetupLine::Distance { channel, raw } => {
                store_entry(&mut self.distances, channel.clone(), *raw)
            }
            SpeakerSetupLine::Crossover { group, setting } => {
                store_entry(&mut self.crossovers, *group, *setting)
            }
            SpeakerSetupLine::TactileTransducerOn(on) => {
                store_value(&mut self.tactile_transducer.on, *on)
            }
            SpeakerSetupLine::TactileTransducerLevel(decibels) => {
                store_value(&mut self.tactile_transducer.level, *decibels)
            }
            SpeakerSetupLine::TactileTransducerLowPass(hertz) => {
                store_value(&mut self.tactile_transducer.low_pass, *hertz)
            }
        }
    }
}

fn store_entry<K: Ord, V: PartialEq>(map: &mut BTreeMap<K, V>, key: K, value: V) -> bool {
    if map.get(&key) == Some(&value) {
        return false;
    }
    map.insert(key, value);
    true
}

fn store_value<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    if slot.as_ref() == Some(&value) {
        return false;
    }
    *slot = Some(value);
    true
}

/// `<Unit>` of the Web Control distances page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DistanceUnit {
    /// Raw centimetres.
    Metres,
    /// Raw centimetres, shown as feet by the page's ratio.
    Feet(FeetRatio),
    /// Raw tenths of a millisecond.
    Milliseconds,
}

/// How the receiver's Web Control app turns centimetres into feet (`<M2FConvertRatio>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeetRatio {
    /// 3000: a foot of 30 cm, as the X3600H's page and its manual's 3 m = 10.0 ft.
    ThirtyCentimetres,
    /// 3048: the true foot of 30.48 cm, as the X3800H's page and its manual's 3 m = 9.8 ft.
    TrueFoot,
    /// No ratio or another value: the feet are not known.
    Unknown,
}

impl FeetRatio {
    fn from_code(code: Option<&str>) -> Self {
        match code {
            Some(THIRTY_CENTIMETRE_RATIO) => Self::ThirtyCentimetres,
            Some(TRUE_FOOT_RATIO) => Self::TrueFoot,
            _ => Self::Unknown,
        }
    }

    /// Feet as the Web Control app shows them (its `MeterToFeet`): with the 30 cm foot the
    /// centimetres below a whole tenth are cut off, the true foot is rounded to the tenth.
    fn feet(self, raw: u16) -> Option<f32> {
        match self {
            Self::ThirtyCentimetres => {
                let tenths = raw / CENTIMETRES_PER_TENTH_OF_A_THIRTY_CENTIMETRE_FOOT;
                Some(f32::from(tenths) / TENTHS_PER_UNIT)
            }
            Self::TrueFoot => Some(tenths(f32::from(raw) / CENTIMETRES_PER_TRUE_FOOT)),
            Self::Unknown => None,
        }
    }

    /// Centimetres before rounding, as the Web Control app's `FeetToMeter`.
    fn centimetres(self, feet: f32) -> Option<f32> {
        match self {
            Self::ThirtyCentimetres => Some(feet * CENTIMETRES_PER_THIRTY_CENTIMETRE_FOOT),
            Self::TrueFoot => Some(feet * CENTIMETRES_PER_TRUE_FOOT),
            Self::Unknown => None,
        }
    }
}

impl DistanceUnit {
    /// The distance in this unit, as the Web Control app shows it; `None` for feet of an
    /// unknown ratio.
    pub fn value(self, raw: u16) -> Option<f32> {
        match self {
            Self::Metres => Some(f32::from(raw) / CENTIMETRES_PER_METRE),
            Self::Feet(ratio) => ratio.feet(raw),
            Self::Milliseconds => Some(f32::from(raw) / RAW_PER_MILLISECOND),
        }
    }

    /// The raw value for a distance in this unit; `None` below zero, past `u16` or for feet of
    /// an unknown ratio.
    pub fn raw(self, value: f32) -> Option<u16> {
        let raw = match self {
            Self::Metres => value * CENTIMETRES_PER_METRE,
            Self::Feet(ratio) => ratio.centimetres(value)?,
            Self::Milliseconds => value * RAW_PER_MILLISECOND,
        }
        .round();
        let within = (0.0..=f32::from(u16::MAX)).contains(&raw);
        within.then_some(raw as u16)
    }

    /// Whether distances in this unit may be set. Feet only with the true foot: no receiver was
    /// recorded in feet, and the 30 cm foot is known from the Web Control script alone.
    pub fn is_settable(self) -> bool {
        match self {
            Self::Metres | Self::Milliseconds | Self::Feet(FeetRatio::TrueFoot) => true,
            Self::Feet(FeetRatio::ThirtyCentimetres | FeetRatio::Unknown) => false,
        }
    }

    /// Decimals the Web Control app shows: 0.01 m, 0.1 ft, 0.1 ms.
    pub fn decimals(self) -> usize {
        match self {
            Self::Metres => METRE_DECIMALS,
            Self::Feet(_) | Self::Milliseconds => TENTH_DECIMALS,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            Self::Metres => "m",
            Self::Feet(_) => "ft",
            Self::Milliseconds => "ms",
        }
    }

    /// The largest raw value: 18.00 m (also for feet), `<MsecMax>` for milliseconds.
    pub fn maximum_raw(self, maximum_milliseconds: u16) -> u16 {
        match self {
            Self::Metres | Self::Feet(_) => MAXIMUM_DISTANCE_RAW,
            Self::Milliseconds => self
                .raw(f32::from(maximum_milliseconds))
                .unwrap_or(MAXIMUM_DISTANCE_RAW),
        }
    }

    fn from_code(code: &str, ratio: FeetRatio) -> Option<Self> {
        match code {
            "1" => Some(Self::Metres),
            "2" => Some(Self::Feet(ratio)),
            "3" => Some(Self::Milliseconds),
            _ => None,
        }
    }
}

/// What only the Web Control distances page tells: the unit and the present speakers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerLayout {
    pub unit: DistanceUnit,
    /// `<MsecMax>`, the upper end in milliseconds.
    pub maximum_milliseconds: u16,
    /// In the page's order.
    pub channels: Vec<KnownChannel>,
}

/// `None` when the page has no known unit or no maximum; indices outside the table and speakers
/// the page does not show are skipped.
pub fn parse_speaker_layout(page: &XmlElement) -> Option<SpeakerLayout> {
    let ratio = FeetRatio::from_code(page.child_text(RATIO_ELEMENT));
    let unit = DistanceUnit::from_code(page.child_text(UNIT_ELEMENT)?, ratio)?;
    let maximum_milliseconds = page
        .child_text(MILLISECONDS_MAXIMUM_ELEMENT)?
        .parse()
        .ok()?;
    let channels = page
        .child(LIST_ELEMENT)
        .map(|list| {
            list.children
                .iter()
                .filter(|speaker| is_shown(speaker))
                .filter_map(|speaker| speaker.attributes.get(INDEX_ATTRIBUTE)?.parse().ok())
                .filter_map(|index: usize| DISTANCE_PAGE_CHANNELS.get(index).copied())
                .collect()
        })
        .unwrap_or_default();
    Some(SpeakerLayout {
        unit,
        maximum_milliseconds,
        channels,
    })
}

fn is_shown(speaker: &XmlElement) -> bool {
    speaker
        .attributes
        .get(DISPLAY_ATTRIBUTE)
        .is_some_and(|display| SHOWN_DISPLAYS.contains(&display.as_str()))
}

fn tenths(value: f32) -> f32 {
    (value * TENTHS_PER_UNIT).round() / TENTHS_PER_UNIT
}
