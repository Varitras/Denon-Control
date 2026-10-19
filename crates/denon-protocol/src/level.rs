use crate::{ProtocolError, Volume};

/// Device value of a level line that means 0 dB (`CVFL 50`, `PSSWL 50`, `PSBAS 50`).
pub(crate) const LEVEL_ZERO: i8 = 50;
const HALF_STEPS_PER_DECIBEL: i8 = 2;

/// Channel or subwoofer level relative to the calibrated level, in 0.5 dB steps.
/// The device writes it like a volume: `50` = 0 dB, `505` = +0.5 dB, `495` = -0.5 dB.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ChannelLevel(i8);

impl ChannelLevel {
    pub fn from_telnet(digits: &str) -> Result<Self, ProtocolError> {
        let absolute = Volume::from_telnet(digits)?;
        let zero = i32::from(LEVEL_ZERO) * i32::from(HALF_STEPS_PER_DECIBEL);
        let relative = i32::from(absolute.half_steps()) - zero;
        i8::try_from(relative)
            .map(Self)
            .map_err(|_| ProtocolError::Unreadable {
                raw: digits.to_owned(),
            })
    }

    pub fn decibels(self) -> f32 {
        f32::from(self.0) / f32::from(HALF_STEPS_PER_DECIBEL)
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
    fn rejects_what_volume_rejects() {
        for raw in ["", "5", "5055", "553", "+5"] {
            assert!(ChannelLevel::from_telnet(raw).is_err(), "{raw:?}");
        }
    }
}
