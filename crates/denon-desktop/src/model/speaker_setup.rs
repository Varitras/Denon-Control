//! Rows, steps and distance values for the speaker setup dialog; the UI only translates, formats
//! and draws them.

use denon_core::{
    Channel, ChannelLevel, CrossoverGroup, CrossoverSetting, DistanceUnit, KnownChannel,
    QueryTarget, ReceiverState, SpeakerLayout, SpeakerSetup, SpeakerSetupKind, SpeakerSetupRead,
};

use crate::text::{Language, measure};

/// One step of the Web Control app in feet: 0.1 ft.
const FEET_STEP: f32 = 0.1;

/// A distance in the unit of the distances page; without the page there is no unit and the
/// raw value is shown.
pub fn distance_text(language: Language, raw: u16, unit: Option<DistanceUnit>) -> String {
    let Some(unit) = unit else {
        return raw.to_string();
    };
    measure(language, unit.value(raw), unit.decimals(), unit.symbol())
}

/// Whether `read` answered the list `kind`. A value of a list it left unanswered is the one
/// known before, which may be out of date: the dialog does not show it or step from it.
pub fn is_read(read: &SpeakerSetupRead, kind: SpeakerSetupKind) -> bool {
    read.answered.contains(&QueryTarget::SpeakerSetup(kind))
}

/// One present speaker; `None` while the receiver has not reported the value or the read did
/// not answer its list (`level_read`, `distance_read`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpeakerRow {
    pub channel: KnownChannel,
    pub level: Option<ChannelLevel>,
    pub distance_raw: Option<u16>,
    pub level_read: bool,
    pub distance_read: bool,
}

/// The present speakers (`SpeakerSetup::present_channels`) with their level and distance as far
/// as `read` answered them.
pub fn speaker_rows(setup: &SpeakerSetup, read: &SpeakerSetupRead) -> Vec<SpeakerRow> {
    let level_read = is_read(read, SpeakerSetupKind::Levels);
    let distance_read = is_read(read, SpeakerSetupKind::Distances);
    setup
        .present_channels(read.layout.as_ref())
        .into_iter()
        .map(|channel| SpeakerRow {
            channel,
            level: setup
                .levels
                .get(&Channel::Known(channel))
                .copied()
                .filter(|_| level_read),
            distance_raw: setup
                .distances
                .get(&Channel::Known(channel))
                .copied()
                .filter(|_| distance_read),
            level_read,
            distance_read,
        })
        .collect()
}

/// Groups with a present speaker; without a layout every reported group.
pub fn crossover_groups(
    setup: &SpeakerSetup,
    layout: Option<&SpeakerLayout>,
) -> Vec<(CrossoverGroup, CrossoverSetting)> {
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
        .map(|(group, setting)| (*group, *setting))
        .collect()
}

/// One step of the unit (0.01 m, 0.1 ft, 0.1 ms); `None` at the range end. Feet step from the
/// shown tenth to the next one; a step past the maximum lands on it, as in the Web Control app
/// (59.1 ft would be 1801 cm, the cap is 1800).
pub fn distance_step(raw: u16, layout: &SpeakerLayout, up: bool) -> Option<u16> {
    let unit = layout.unit;
    let next = match unit {
        DistanceUnit::Feet => {
            let step = if up { FEET_STEP } else { -FEET_STEP };
            unit.raw(unit.value(raw) + step)?
        }
        DistanceUnit::Metres | DistanceUnit::Milliseconds => {
            if up {
                raw.checked_add(1)?
            } else {
                raw.checked_sub(1)?
            }
        }
    };
    let maximum = unit.maximum_raw(layout.maximum_milliseconds);
    // Above the maximum (a value set elsewhere), "up" has nowhere to go and must not shrink it.
    if up && raw >= maximum {
        return None;
    }
    if up {
        return Some(next.min(maximum));
    }
    Some(next)
}

/// The receiver takes the setup while a Dirac filter is active, but its calibration then no
/// longer matches; the setup stays settable and shows this warning.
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

    /// A read in which the receiver answered every list.
    fn answered_read(layout: Option<SpeakerLayout>) -> SpeakerSetupRead {
        SpeakerSetupRead {
            layout,
            answered: SpeakerSetupKind::ALL
                .map(QueryTarget::SpeakerSetup)
                .to_vec(),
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
            setup.crossovers.insert(group, CrossoverSetting::Hertz(80));
        }
        setup
    }

    #[test]
    fn rows_follow_the_layout() {
        let rows = speaker_rows(
            &probe_setup(),
            &answered_read(Some(probe_layout(DistanceUnit::Milliseconds))),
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
        let rows = speaker_rows(&setup, &answered_read(None));
        let channels: Vec<KnownChannel> = rows.iter().map(|row| row.channel).collect();
        assert_eq!(
            channels,
            [KnownChannel::FrontLeft, KnownChannel::SurroundRight]
        );
        assert_eq!(rows[0].distance_raw, None);
    }

    /// A read that left the distances unanswered showed the distances known before as read.
    #[test]
    fn a_list_the_read_left_unanswered_gives_no_values() {
        let mut read = answered_read(Some(probe_layout(DistanceUnit::Milliseconds)));
        read.answered
            .retain(|list| *list != QueryTarget::SpeakerSetup(SpeakerSetupKind::Distances));
        let rows = speaker_rows(&probe_setup(), &read);
        assert!(rows.iter().all(|row| !row.distance_read));
        assert!(rows.iter().all(|row| row.distance_raw.is_none()));
        assert!(rows.iter().all(|row| row.level_read && row.level.is_some()));
        assert!(!is_read(&read, SpeakerSetupKind::Distances));
        assert!(is_read(&read, SpeakerSetupKind::Crossovers));
    }

    #[test]
    fn crossover_groups_of_present_speakers() {
        let groups = crossover_groups(&probe_setup(), Some(&probe_layout(DistanceUnit::Metres)));
        assert_eq!(
            groups,
            [
                (CrossoverGroup::Front, CrossoverSetting::Hertz(80)),
                (CrossoverGroup::Surround, CrossoverSetting::Hertz(80))
            ]
        );
        assert_eq!(
            crossover_groups(&probe_setup(), None).len(),
            CrossoverGroup::ALL.len()
        );
    }

    /// 59.1 ft is 1801 cm, above the 1800 cm cap; the Web Control app
    /// clamps the step to the cap instead of refusing it.
    #[test]
    fn feet_step_reaches_the_largest_distance() {
        let feet = probe_layout(DistanceUnit::Feet);
        assert_eq!(distance_step(1798, &feet, true), Some(1800));
        assert_eq!(distance_step(1800, &feet, true), None);
    }

    /// A value already above the maximum must not become smaller on
    /// "up"; down still steps by one unit.
    #[test]
    fn step_from_above_the_maximum_never_moves_against_its_direction() {
        let milliseconds = probe_layout(DistanceUnit::Milliseconds);
        assert_eq!(distance_step(600, &milliseconds, true), None);
        assert_eq!(distance_step(600, &milliseconds, false), Some(599));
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
}
