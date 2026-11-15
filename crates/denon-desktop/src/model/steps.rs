//! The receiver's step rules for stepped controls: the neighbouring values a stepper offers and
//! the repeat cycle. The UI draws what these return.

use std::ops::RangeInclusive;

use denon_core::{
    BASS_TREBLE_DECIBELS, LEVEL_LIMIT_DECIBELS, LFE_DECIBELS, Repeat, TACTILE_LEVEL_DECIBELS,
};

use super::action::CHANNEL_STEP_DECIBELS;

/// Bass, treble, LFE, the tactile transducer and zone 2 tone and levels move in whole decibels.
const WHOLE_STEP_DECIBELS: i8 = 1;

/// The values one step down and one step up; a side is `None` at the end of its range or while
/// the receiver has not reported the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Neighbours<T> {
    pub down: Option<T>,
    pub up: Option<T>,
}

impl<T: Copy> Neighbours<T> {
    /// The neighbour a stepper click asks for; `None` without a click or at the range end.
    pub fn chosen(&self, up: bool, down: bool) -> Option<T> {
        if up {
            return self.up;
        }
        if down {
            return self.down;
        }
        None
    }
}

pub fn whole_decibels(current: Option<i8>, range: &RangeInclusive<i8>) -> Neighbours<i8> {
    let neighbour = |step: i8| {
        current
            .and_then(|value| value.checked_add(step))
            .filter(|next| range.contains(next))
    };
    Neighbours {
        down: neighbour(-WHOLE_STEP_DECIBELS),
        up: neighbour(WHOLE_STEP_DECIBELS),
    }
}

pub fn tone(current: Option<i8>) -> Neighbours<i8> {
    whole_decibels(current, &BASS_TREBLE_DECIBELS)
}

/// `up` makes the LFE louder: the receiver stores it as attenuation.
pub fn lfe(current: Option<i8>) -> Neighbours<i8> {
    whole_decibels(current, &LFE_DECIBELS)
}

pub fn tactile_level(current: Option<i8>) -> Neighbours<i8> {
    whole_decibels(current, &TACTILE_LEVEL_DECIBELS)
}

/// A subwoofer, channel or setup speaker level: half-decibel steps within the receiver's limit.
pub fn level(current: Option<f32>) -> Neighbours<f32> {
    let neighbour = |step: f32| {
        current
            .map(|value| value + step)
            .filter(|next| next.abs() <= LEVEL_LIMIT_DECIBELS)
    };
    Neighbours {
        down: neighbour(-CHANNEL_STEP_DECIBELS),
        up: neighbour(CHANNEL_STEP_DECIBELS),
    }
}

/// The order the HEOS app cycles through.
pub fn next_repeat(repeat: Repeat) -> Repeat {
    match repeat {
        Repeat::Off => Repeat::All,
        Repeat::All => Repeat::One,
        Repeat::One => Repeat::Off,
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{MINIMUM_VOLUME_DECIBELS, QUICK_SELECT_SLOTS, Volume};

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
