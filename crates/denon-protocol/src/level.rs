use crate::volume::{DECIBEL_OFFSET, HALF_STEPS_PER_UNIT, MAXIMUM_HALF_STEPS};
use crate::{ProtocolError, Volume};

/// Device value of a level line that means 0 dB (`CVFL 50`, `PSSWL 50`, `PSBAS 50`,
/// `SSSLVCD 50`).
pub(crate) const LEVEL_ZERO: i8 = 50;
/// Whole-dB levels (bass, treble, zone 2 levels, tactile transducer) are two digits, `50` = 0 dB.
pub(crate) const LEVEL_DIGITS: usize = 2;
const NOT_A_HALF_STEP: &str = "level must be a multiple of 0.5 dB";

/// Channel or subwoofer level relative to the calibrated level, in 0.5 dB steps.
/// The device writes it like a volume: `50` = 0 dB, `505` = +0.5 dB, `495` = -0.5 dB, so it is
/// kept as that absolute value and shares the volume's telnet form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChannelLevel(Volume);

impl ChannelLevel {
    pub fn from_telnet(digits: &str) -> Result<Self, ProtocolError> {
        Volume::from_telnet(digits).map(Self)
    }

    pub fn to_telnet(self) -> String {
        self.0.to_telnet()
    }

    pub fn from_decibels(decibels: f32) -> Result<Self, ProtocolError> {
        let zero = f32::from(LEVEL_ZERO);
        let half_steps = (decibels + zero) * HALF_STEPS_PER_UNIT;
        if !(0.0..=f32::from(MAXIMUM_HALF_STEPS)).contains(&half_steps) {
            return Err(ProtocolError::OutOfRange {
                value: decibels.to_string(),
                minimum: (-zero).to_string(),
                maximum: (f32::from(MAXIMUM_HALF_STEPS) / HALF_STEPS_PER_UNIT - zero).to_string(),
            });
        }
        if half_steps.fract() != 0.0 {
            return Err(ProtocolError::Unsupported {
                reason: NOT_A_HALF_STEP.to_owned(),
            });
        }
        Volume::from_decibels(decibels + zero - DECIBEL_OFFSET).map(Self)
    }

    pub fn decibels(self) -> f32 {
        self.0.absolute() - f32::from(LEVEL_ZERO)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_whole_and_half_steps_around_zero() {
        assert_eq!(ChannelLevel::from_telnet("50").unwrap().decibels(), 0.0);
        assert_eq!(ChannelLevel::from_telnet("505").unwrap().decibels(), 0.5);
        assert_eq!(ChannelLevel::from_telnet("495").unwrap().decibels(), -0.5);
        assert_eq!(ChannelLevel::from_telnet("38").unwrap().decibels(), -12.0);
        assert_eq!(ChannelLevel::from_telnet("62").unwrap().decibels(), 12.0);
    }

    #[test]
    fn round_trips_telnet_form() {
        for digits in ["38", "495", "50", "505", "62"] {
            assert_eq!(
                ChannelLevel::from_telnet(digits).unwrap().to_telnet(),
                digits
            );
        }
    }

    #[test]
    fn rejects_what_volume_rejects() {
        for raw in ["", "5", "5055", "553", "+5"] {
            assert!(ChannelLevel::from_telnet(raw).is_err(), "{raw:?}");
        }
    }

    #[test]
    fn from_decibels_round_trips_half_steps() {
        assert_eq!(
            ChannelLevel::from_decibels(-12.0).unwrap().to_telnet(),
            "38"
        );
        assert_eq!(ChannelLevel::from_decibels(0.5).unwrap().to_telnet(), "505");
        assert!(ChannelLevel::from_decibels(0.25).is_err());
    }

    #[test]
    fn from_decibels_errors_are_on_the_level_scale() {
        assert_eq!(
            ChannelLevel::from_decibels(60.0),
            Err(ProtocolError::OutOfRange {
                value: "60".to_owned(),
                minimum: "-50".to_owned(),
                maximum: "49.5".to_owned(),
            })
        );
        assert_eq!(
            ChannelLevel::from_decibels(0.25),
            Err(ProtocolError::Unsupported {
                reason: "level must be a multiple of 0.5 dB".to_owned(),
            })
        );
    }

    #[test]
    fn from_decibels_accepts_exactly_the_level_bounds() {
        assert!(ChannelLevel::from_decibels(-50.0).is_ok());
        assert!(ChannelLevel::from_decibels(49.5).is_ok());
        assert!(ChannelLevel::from_decibels(-50.5).is_err());
        assert!(ChannelLevel::from_decibels(50.0).is_err());
    }
}
