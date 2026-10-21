use crate::volume::DECIBEL_OFFSET;
use crate::{ProtocolError, Volume};

/// Device value of a level line that means 0 dB (`CVFL 50`, `PSSWL 50`, `PSBAS 50`).
pub(crate) const LEVEL_ZERO: i8 = 50;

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

    /// Accepts the same 0.5 dB grid as `Volume::from_decibels`; its range error reports the
    /// shifted volume scale.
    pub fn from_decibels(decibels: f32) -> Result<Self, ProtocolError> {
        Volume::from_decibels(decibels + f32::from(LEVEL_ZERO) - DECIBEL_OFFSET).map(Self)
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
}
