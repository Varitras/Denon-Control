//! Rows, steps and distance values for the speaker setup dialog; the UI only translates, formats
//! and draws them.

use denon_core::{
    Channel, ChannelLevel, CrossoverGroup, DistanceUnit, KnownChannel, MAXIMUM_DISTANCE_RAW,
    ReceiverState, SpeakerLayout, SpeakerSetup,
};

/// Raw distances are centimetres for metres and feet (the Web Control app's conversion).
const CENTIMETRES_PER_METRE: f32 = 100.0;
const CENTIMETRES_PER_FOOT: f32 = 30.48;
/// Raw milliseconds are tenths.
const RAW_PER_MILLISECOND: f32 = 10.0;
/// One step of the Web Control app: 0.1 ft.
const FEET_STEP: f32 = 0.1;
const TENTHS_PER_UNIT: f32 = 10.0;
const METRE_DECIMALS: usize = 2;
const TENTH_DECIMALS: usize = 1;

/// One present speaker; `None` while the receiver has not reported the value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeakerRow {
    pub channel: KnownChannel,
    pub level: Option<ChannelLevel>,
    pub distance_raw: Option<u16>,
}

/// A distance in its unit, for the UI to format in the user's language.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistanceValue {
    pub value: f32,
    pub decimals: usize,
    pub unit: &'static str,
}

/// The layout's speakers in page order; without a layout every channel with a reported level.
pub fn speaker_rows(setup: &SpeakerSetup, layout: Option<&SpeakerLayout>) -> Vec<SpeakerRow> {
    let reported = || {
        KnownChannel::ALL
            .iter()
            .copied()
            .filter(|channel| setup.levels.contains_key(&Channel::Known(*channel)))
            .collect()
    };
    let channels: Vec<KnownChannel> =
        layout.map_or_else(reported, |layout| layout.channels.clone());
    channels
        .into_iter()
        .map(|channel| SpeakerRow {
            channel,
            level: setup.levels.get(&Channel::Known(channel)).copied(),
            distance_raw: setup.distances.get(&Channel::Known(channel)).copied(),
        })
        .collect()
}

/// Groups with a present speaker; without a layout every reported group.
pub fn crossover_groups(
    setup: &SpeakerSetup,
    layout: Option<&SpeakerLayout>,
) -> Vec<(CrossoverGroup, u16)> {
    let is_present = |group: CrossoverGroup| {
        layout.is_none_or(|layout| {
            group
                .channels()
                .iter()
                .any(|channel| layout.channels.contains(channel))
        })
    };
    setup
        .crossovers
        .iter()
        .filter(|(group, _)| is_present(**group))
        .map(|(group, hertz)| (*group, *hertz))
        .collect()
}

pub fn distance_value(raw: u16, unit: DistanceUnit) -> DistanceValue {
    let raw = f32::from(raw);
    match unit {
        DistanceUnit::Metres => DistanceValue {
            value: raw / CENTIMETRES_PER_METRE,
            decimals: METRE_DECIMALS,
            unit: "m",
        },
        DistanceUnit::Feet => DistanceValue {
            value: tenths(raw / CENTIMETRES_PER_FOOT),
            decimals: TENTH_DECIMALS,
            unit: "ft",
        },
        DistanceUnit::Milliseconds => DistanceValue {
            value: raw / RAW_PER_MILLISECOND,
            decimals: TENTH_DECIMALS,
            unit: "ms",
        },
    }
}

/// One step of the unit (0.01 m, 0.1 ft, 0.1 ms); `None` past the range end.
pub fn distance_step(raw: u16, layout: &SpeakerLayout, up: bool) -> Option<u16> {
    let maximum = match layout.unit {
        DistanceUnit::Milliseconds => layout
            .maximum_milliseconds
            .saturating_mul(RAW_PER_MILLISECOND as u16),
        DistanceUnit::Metres | DistanceUnit::Feet => MAXIMUM_DISTANCE_RAW,
    };
    let next = match layout.unit {
        DistanceUnit::Metres | DistanceUnit::Milliseconds => {
            if up {
                raw.checked_add(1)?
            } else {
                raw.checked_sub(1)?
            }
        }
        DistanceUnit::Feet => feet_step(raw, up)?,
    };
    (next <= maximum).then_some(next)
}

/// From the shown tenth of a foot to the next one, back in centimetres.
fn feet_step(raw: u16, up: bool) -> Option<u16> {
    let shown = tenths(f32::from(raw) / CENTIMETRES_PER_FOOT);
    let step = if up { FEET_STEP } else { -FEET_STEP };
    let feet = shown + step;
    if feet < 0.0 {
        return None;
    }
    let centimetres = (feet * CENTIMETRES_PER_FOOT).round();
    u16::try_from(centimetres as i64).ok()
}

fn tenths(value: f32) -> f32 {
    (value * TENTHS_PER_UNIT).round() / TENTHS_PER_UNIT
}

/// The receiver takes the setup while a Dirac filter is active, but its calibration then no
/// longer matches (settable, with this warning).
pub fn dirac_warning(state: &ReceiverState) -> bool {
    matches!(state.audio.dirac_active_slot, Some(Some(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe_layout(unit: DistanceUnit) -> SpeakerLayout {
        SpeakerLayout {
            unit,
            maximum_milliseconds: 50,
            channels: vec![
                KnownChannel::FrontLeft,
                KnownChannel::FrontRight,
                KnownChannel::Subwoofer,
                KnownChannel::Subwoofer2,
                KnownChannel::SurroundLeft,
                KnownChannel::SurroundRight,
            ],
        }
    }

    fn probe_setup() -> SpeakerSetup {
        let mut setup = SpeakerSetup::default();
        for channel in KnownChannel::ALL {
            setup.levels.insert(
                Channel::Known(*channel),
                ChannelLevel::from_decibels(0.0).unwrap(),
            );
            setup.distances.insert(Channel::Known(*channel), 300);
        }
        setup.levels.insert(
            Channel::Known(KnownChannel::FrontLeft),
            ChannelLevel::from_decibels(-0.5).unwrap(),
        );
        setup
            .distances
            .insert(Channel::Known(KnownChannel::SurroundLeft), 40);
        for group in CrossoverGroup::ALL {
            setup.crossovers.insert(group, 80);
        }
        setup
    }

    #[test]
    fn rows_follow_the_layout() {
        let rows = speaker_rows(
            &probe_setup(),
            Some(&probe_layout(DistanceUnit::Milliseconds)),
        );
        let channels: Vec<KnownChannel> = rows.iter().map(|row| row.channel).collect();
        assert_eq!(channels, probe_layout(DistanceUnit::Milliseconds).channels);
        assert_eq!(
            rows[0].level,
            Some(ChannelLevel::from_decibels(-0.5).unwrap())
        );
        assert_eq!(rows[4].distance_raw, Some(40));
    }

    #[test]
    fn rows_without_layout_list_reported_channels() {
        let mut setup = SpeakerSetup::default();
        setup.levels.insert(
            Channel::Known(KnownChannel::SurroundRight),
            ChannelLevel::from_decibels(1.0).unwrap(),
        );
        setup.levels.insert(
            Channel::Known(KnownChannel::FrontLeft),
            ChannelLevel::from_decibels(0.0).unwrap(),
        );
        let rows = speaker_rows(&setup, None);
        let channels: Vec<KnownChannel> = rows.iter().map(|row| row.channel).collect();
        assert_eq!(
            channels,
            [KnownChannel::FrontLeft, KnownChannel::SurroundRight]
        );
        assert_eq!(rows[0].distance_raw, None);
    }

    #[test]
    fn crossover_groups_of_present_speakers() {
        let groups = crossover_groups(&probe_setup(), Some(&probe_layout(DistanceUnit::Metres)));
        assert_eq!(
            groups,
            [(CrossoverGroup::Front, 80), (CrossoverGroup::Surround, 80)]
        );
        assert_eq!(
            crossover_groups(&probe_setup(), None).len(),
            CrossoverGroup::ALL.len()
        );
    }

    #[test]
    fn distance_steps_per_unit() {
        let metres = probe_layout(DistanceUnit::Metres);
        assert_eq!(distance_step(40, &metres, true), Some(41));
        assert_eq!(distance_step(40, &metres, false), Some(39));
        assert_eq!(distance_step(1800, &metres, true), None);
        assert_eq!(distance_step(0, &metres, false), None);
        let milliseconds = probe_layout(DistanceUnit::Milliseconds);
        assert_eq!(distance_step(40, &milliseconds, true), Some(41));
        assert_eq!(distance_step(500, &milliseconds, true), None);
        let feet = probe_layout(DistanceUnit::Feet);
        assert_eq!(distance_step(40, &feet, true), Some(43));
        assert_eq!(distance_step(40, &feet, false), Some(37));
    }

    #[test]
    fn distance_values_per_unit() {
        assert_eq!(
            distance_value(40, DistanceUnit::Metres),
            DistanceValue {
                value: 0.4,
                decimals: 2,
                unit: "m"
            }
        );
        let feet = distance_value(40, DistanceUnit::Feet);
        assert_eq!((feet.decimals, feet.unit), (1, "ft"));
        assert!((feet.value - 1.3).abs() < 0.001, "{feet:?}");
        assert_eq!(
            distance_value(40, DistanceUnit::Milliseconds),
            DistanceValue {
                value: 4.0,
                decimals: 1,
                unit: "ms"
            }
        );
    }
}
