//! Rows, steps and distance values for the speaker setup dialog; the UI only translates, formats
//! and draws them.

#[cfg(test)]
mod tests {
    use denon_core::{
        Channel, ChannelLevel, CrossoverGroup, DistanceUnit, KnownChannel, SpeakerLayout,
        SpeakerSetup,
    };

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
