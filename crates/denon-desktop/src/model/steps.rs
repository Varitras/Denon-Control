//! The receiver's step rules for stepped controls: the neighbouring values a stepper offers and
//! the repeat cycle. The UI draws what these return.

#[cfg(test)]
mod tests {
    use denon_core::{
        BASS_TREBLE_DECIBELS, LEVEL_LIMIT_DECIBELS, LFE_DECIBELS, MINIMUM_VOLUME_DECIBELS,
        QUICK_SELECT_SLOTS, Repeat, TACTILE_LEVEL_DECIBELS, Volume,
    };

    use super::*;

    #[test]
    fn tone_steps_stay_within_the_receiver_range() {
        assert_eq!(
            tone(Some(0)),
            Neighbours {
                down: Some(-1),
                up: Some(1)
            }
        );
        let top = *BASS_TREBLE_DECIBELS.end();
        let bottom = *BASS_TREBLE_DECIBELS.start();
        assert_eq!(tone(Some(top)).up, None);
        assert_eq!(tone(Some(bottom)).down, None);
        assert_eq!(
            tone(None),
            Neighbours {
                down: None,
                up: None
            }
        );
    }

    #[test]
    fn levels_step_half_a_decibel_within_the_limit() {
        assert_eq!(
            level(Some(-2.5)),
            Neighbours {
                down: Some(-3.0),
                up: Some(-2.0)
            }
        );
        assert_eq!(level(Some(LEVEL_LIMIT_DECIBELS)).up, None);
        assert_eq!(level(Some(-LEVEL_LIMIT_DECIBELS)).down, None);
        assert_eq!(
            level(None),
            Neighbours {
                down: None,
                up: None
            }
        );
    }

    /// `+` makes the LFE louder: the receiver stores it as attenuation.
    #[test]
    fn lfe_steps_stop_at_both_ends() {
        assert_eq!(
            lfe(Some(-5)),
            Neighbours {
                down: Some(-6),
                up: Some(-4)
            }
        );
        assert_eq!(lfe(Some(*LFE_DECIBELS.end())).up, None);
        assert_eq!(lfe(Some(*LFE_DECIBELS.start())).down, None);
    }

    #[test]
    fn tactile_steps_stop_at_both_ends() {
        let top = *TACTILE_LEVEL_DECIBELS.end();
        let bottom = *TACTILE_LEVEL_DECIBELS.start();
        assert_eq!(tactile_level(Some(top)).up, None);
        assert_eq!(tactile_level(Some(bottom)).down, None);
        assert_eq!(tactile_level(Some(top)).down, Some(top - 1));
    }

    #[test]
    fn repeat_cycles_off_all_one() {
        assert_eq!(next_repeat(Repeat::Off), Repeat::All);
        assert_eq!(next_repeat(Repeat::All), Repeat::One);
        assert_eq!(next_repeat(Repeat::One), Repeat::Off);
    }

    #[test]
    fn the_volume_floor_and_quick_select_slots_are_the_receivers() {
        assert!(Volume::from_decibels(MINIMUM_VOLUME_DECIBELS).is_ok());
        assert!(Volume::from_decibels(MINIMUM_VOLUME_DECIBELS - 1.0).is_err());
        assert_eq!(*QUICK_SELECT_SLOTS.end(), 5);
    }
}
