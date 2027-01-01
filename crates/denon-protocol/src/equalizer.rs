//! The graphic EQ's curves: which speakers a curve is for and its nine values. Every form was set
//! and echoed on the X3800H (2026-12-24).

use std::ops::RangeInclusive;

use crate::Capabilities;
use crate::change::KnownChannel;
use crate::setup_value::{SetupLine, SetupValueKind};
use crate::speaker_setup::CrossoverGroup;
use crate::state::ReceiverState;

pub const EQUALIZER_BAND_HERTZ: [u16; 9] = [63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// -20 to +6 dB, as Web Control offers it.
pub const EQUALIZER_TENTHS: RangeInclusive<i16> = -200..=60;
/// 0.5 dB.
pub const EQUALIZER_STEP_TENTHS: i16 = 5;
const TENTHS_PER_DECIBEL: f32 = 10.0;
const FLAT_BAND: i16 = 500;
const BAND_DIGITS: usize = 3;
const BAND_SEPARATOR: &str = ":";
const SURROUND_CURVE: &str = "SUR";
const CENTER_CURVE: &str = "CEN";
/// Left out of the recorded list of each speaker's curves.
const CHANNELS_WITHOUT_A_CURVE: [KnownChannel; 7] = [
    KnownChannel::Subwoofer,
    KnownChannel::Subwoofer2,
    KnownChannel::Subwoofer3,
    KnownChannel::Subwoofer4,
    KnownChannel::SurroundBack,
    KnownChannel::FrontWideLeft,
    KnownChannel::FrontWideRight,
];

/// The value of `SetupValueKind::EqualizerSpeakers`: which speakers the receiver's own menu sets a
/// curve for. The receiver stores one curve per speaker whichever is chosen (X3800H, 2026-12-24).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EqualizerSpeakers {
    /// All speakers at once.
    All,
    /// A left and right pair at once.
    LeftRight,
    Each,
}

impl EqualizerSpeakers {
    pub const ALL: [Self; 3] = [Self::All, Self::LeftRight, Self::Each];

    pub fn token(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::LeftRight => "LRS",
            Self::Each => "EAC",
        }
    }

    pub fn from_token(token: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|speakers| speakers.token() == token)
    }

    /// The receiver's list for this way to address the speakers. For a pair or all it tells the
    /// curve of the first of them, whatever the others have.
    pub fn curves(self) -> SetupValueKind {
        match self {
            Self::All => SetupValueKind::EqualizerCurveOfAll,
            Self::LeftRight => SetupValueKind::EqualizerCurves,
            Self::Each => SetupValueKind::EqualizerCurvesOfEach,
        }
    }
}

/// The speakers one curve is set for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EqualizerTarget {
    All,
    Group(CrossoverGroup),
    /// Not every channel has a curve, see `equalizer_targets`.
    Channel(KnownChannel),
}

impl EqualizerTarget {
    /// The way that addresses these speakers. The receiver takes each, whichever is chosen.
    pub fn speakers(self) -> EqualizerSpeakers {
        match self {
            Self::All => EqualizerSpeakers::All,
            Self::Group(_) => EqualizerSpeakers::LeftRight,
            Self::Channel(_) => EqualizerSpeakers::Each,
        }
    }

    /// The receiver's name of this curve in its list; `None` for the curve of all speakers.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::All => None,
            Self::Group(CrossoverGroup::Surround) => Some(SURROUND_CURVE),
            Self::Group(group) => Some(group.token()),
            Self::Channel(KnownChannel::Center) => Some(CENTER_CURVE),
            Self::Channel(channel) => Some(channel.token()),
        }
    }

    /// The speakers this target covers, in the order of `KnownChannel::ALL`: the receiver keeps
    /// one curve for each and tells the first one's for a pair or all.
    pub fn channels(self) -> Vec<KnownChannel> {
        let covered = match self {
            Self::All => KnownChannel::ALL,
            Self::Group(group) => group.channels(),
            Self::Channel(channel) => return vec![channel],
        };
        let has_a_curve = |channel: &KnownChannel| !CHANNELS_WITHOUT_A_CURVE.contains(channel);
        covered.iter().copied().filter(has_a_curve).collect()
    }

    /// The target the receiver means with this line of its lists; `None` for an unknown name.
    pub fn told_as(kind: SetupValueKind, name: Option<&str>) -> Option<Self> {
        let groups = CrossoverGroup::ALL.into_iter().map(Self::Group);
        let channels = Self::All.channels().into_iter().map(Self::Channel);
        std::iter::once(Self::All)
            .chain(groups)
            .chain(channels)
            .find(|target| target.speakers().curves() == kind && target.name() == name)
    }

    pub(crate) fn has_a_curve(self) -> bool {
        !matches!(self, Self::Channel(channel) if CHANNELS_WITHOUT_A_CURVE.contains(&channel))
    }
}

/// The models whose curves were set: the X3800H in every way (2026-12-24), the X3600H for the front
/// pair, its lists in the same form (2027-01-01).
const MODELS_WITH_TRIED_CURVES: [&str; 2] = ["AVC-X3800H", "AVR-X3600H"];

/// Whether the receiver takes a curve. Which speakers its own menu sets a curve for is another
/// setting, see `is_settable_setup_value`, and no curve needs it.
pub fn takes_equalizer_curves(capabilities: Option<&Capabilities>) -> bool {
    capabilities.is_some_and(|receiver| MODELS_WITH_TRIED_CURVES.contains(&receiver.model.as_str()))
}

/// The values of one curve in tenths of a decibel, in the order of `EQUALIZER_BAND_HERTZ`.
pub type EqualizerBands = [i16; EQUALIZER_BAND_HERTZ.len()];

/// A curve and the speakers it is set for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EqualizerCurve {
    pub target: EqualizerTarget,
    pub tenths: EqualizerBands,
}

impl EqualizerCurve {
    /// `None` for a curve that could not be set back: nothing is guessed from a damaged line.
    pub(crate) fn from_told(target: EqualizerTarget, value: &str) -> Option<Self> {
        let tenths: Option<Vec<i16>> = value.split(BAND_SEPARATOR).map(band_tenths).collect();
        Some(Self {
            target,
            tenths: tenths?.try_into().ok()?,
        })
    }

    /// The curve a line of the receiver tells or sets.
    #[doc(hidden)]
    pub fn from_line(line: &SetupLine) -> Option<Self> {
        let target = EqualizerTarget::told_as(line.kind, line.entry.as_deref())?;
        Self::from_told(target, &line.value)
    }

    #[doc(hidden)]
    pub fn telnet(&self) -> String {
        self.setup_line().to_telnet()
    }

    /// The line that sets this curve, as the receiver reports it.
    pub(crate) fn setup_line(&self) -> SetupLine {
        let raw = |tenths| i32::from(FLAT_BAND) + i32::from(tenths);
        let bands = self.tenths.map(|tenths| raw(tenths).to_string());
        SetupLine {
            kind: self.target.speakers().curves(),
            entry: self.target.name().map(str::to_owned),
            value: bands.join(BAND_SEPARATOR),
        }
    }
}

/// The curves of the speakers a target covers, as far as the receiver told them, in the order of
/// `EqualizerTarget::channels`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerCurves {
    pub target: EqualizerTarget,
    pub curves: Vec<(KnownChannel, EqualizerBands)>,
}

impl SpeakerCurves {
    /// The curve all of these speakers have; `None` when they differ.
    pub fn common(&self) -> Option<EqualizerBands> {
        let (_, first) = self.curves.first()?;
        let is_shared = self.curves.iter().all(|(_, curve)| curve == first);
        is_shared.then_some(*first)
    }

    /// One curve for all of these speakers.
    pub fn with_all(&self, curve: EqualizerBands) -> Self {
        let of_each = self.curves.iter().map(|(channel, _)| (*channel, curve));
        Self {
            target: self.target,
            curves: of_each.collect(),
        }
    }

    /// Whether every speaker of `wanted` has its curve here. Compared are only those: each read of
    /// the receiver's list may lose others, whose names are then not told.
    pub fn holds(&self, wanted: &Self) -> bool {
        wanted
            .curves
            .iter()
            .all(|speaker| self.curves.contains(speaker))
    }

    /// The sets that bring every speaker from the curves told in `now` to its curve here, in their
    /// order. Different curves for all start with the one most speakers want, which also reaches
    /// the speakers the receiver did not name.
    pub fn sets_from(&self, now: &ReceiverState) -> Vec<EqualizerCurve> {
        if let Some(tenths) = self.common() {
            let target = self.target;
            return vec![EqualizerCurve { target, tenths }];
        }
        let is_set = |(channel, curve): &(KnownChannel, EqualizerBands)| {
            now.equalizer_curve(*channel) == Some(*curve)
        };
        let for_all = self
            .most_wanted()
            .filter(|_| self.target == EqualizerTarget::All)
            .filter(|most| {
                let mut wanting = self.curves.iter().filter(|(_, curve)| curve == most);
                !wanting.all(is_set)
            });
        let is_right = |speaker: &(KnownChannel, EqualizerBands)| match for_all {
            Some(curve) => speaker.1 == curve,
            None => is_set(speaker),
        };
        let singly =
            self.curves
                .iter()
                .filter(|speaker| !is_right(speaker))
                .map(|(channel, tenths)| EqualizerCurve {
                    target: EqualizerTarget::Channel(*channel),
                    tenths: *tenths,
                });
        let for_all = for_all.map(|tenths| EqualizerCurve {
            target: EqualizerTarget::All,
            tenths,
        });
        for_all.into_iter().chain(singly).collect()
    }

    /// Of two curves wanted by as many speakers the one of the first speaker.
    fn most_wanted(&self) -> Option<EqualizerBands> {
        let wanted_by = |curve: &EqualizerBands| {
            let of_curve = self.curves.iter().filter(|(_, other)| other == curve);
            of_curve.count()
        };
        // `max_by_key` keeps the last of equals.
        let curves = self.curves.iter().rev().map(|(_, curve)| *curve);
        curves.max_by_key(wanted_by)
    }
}

pub fn equalizer_decibels(tenths: i16) -> f32 {
    f32::from(tenths) / TENTHS_PER_DECIBEL
}

pub(crate) fn is_on_a_step(tenths: i16) -> bool {
    tenths % EQUALIZER_STEP_TENTHS == 0
}

fn band_tenths(digits: &str) -> Option<i16> {
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    if digits.len() != BAND_DIGITS || !is_number {
        return None;
    }
    let tenths = digits.parse::<i16>().ok()? - FLAT_BAND;
    (EQUALIZER_TENTHS.contains(&tenths) && is_on_a_step(tenths)).then_some(tenths)
}

/// How to address a speaker of the info screen's grid; `None` where the receiver has no name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EqualizerTargets {
    /// Set with its pair, `EqualizerSpeakers::LeftRight`.
    pub group: Option<EqualizerTarget>,
    /// Set alone, `EqualizerSpeakers::Each`.
    pub channel: Option<EqualizerTarget>,
}

/// How to address the speaker with this `ChannelCell::label`.
pub fn equalizer_targets(label: &str) -> EqualizerTargets {
    let channel = KnownChannel::ALL
        .iter()
        .copied()
        .find(|channel| channel.token() == label);
    let Some(channel) = channel else {
        return EqualizerTargets::default();
    };
    let group = CrossoverGroup::ALL
        .into_iter()
        .find(|group| group.channels().contains(&channel));
    let own = EqualizerTarget::Channel(channel);
    EqualizerTargets {
        group: group.map(EqualizerTarget::Group),
        channel: own.has_a_curve().then_some(own),
    }
}
