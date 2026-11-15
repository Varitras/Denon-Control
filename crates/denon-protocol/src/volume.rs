use crate::ProtocolError;

pub(crate) const HALF_STEPS_PER_UNIT: f32 = 2.0;
pub(crate) const MAXIMUM_HALF_STEPS: u16 = 199;
pub(crate) const DECIBEL_OFFSET: f32 = 80.0;
/// Highest absolute volume the protocol sheet accepts for a set: `98` = +18 dB, whatever limit
/// the device reports.
pub const MAXIMUM_SET_VOLUME: f32 = 98.0;
/// `MAXIMUM_SET_VOLUME` as decibels.
pub const MAXIMUM_SET_DECIBELS: f32 = MAXIMUM_SET_VOLUME - DECIBEL_OFFSET;
/// The bottom of the receiver's scale: absolute `00`.
pub const MINIMUM_VOLUME_DECIBELS: f32 = -DECIBEL_OFFSET;
const HALF_STEP_DIGIT: u8 = b'5';
const NOT_A_HALF_STEP: &str = "volume must be a multiple of 0.5 dB";

/// Absolute volume in half steps (55.5 is stored as 111).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Volume(u16);

/// Whether the receiver shows volume as absolute (0..99.5) or relative (-80..+19.5 dB).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeDisplay {
    Absolute,
    Relative,
}

impl Volume {
    pub fn from_telnet(digits: &str) -> Result<Self, ProtocolError> {
        let unreadable = || ProtocolError::Unreadable {
            raw: digits.to_owned(),
        };
        let bytes = digits.as_bytes();
        if !matches!(bytes.len(), 2 | 3) || !bytes.iter().all(u8::is_ascii_digit) {
            return Err(unreadable());
        }
        let whole = u16::from(bytes[0] - b'0') * 10 + u16::from(bytes[1] - b'0');
        let half = match bytes.get(2) {
            None => 0,
            Some(&HALF_STEP_DIGIT) => 1,
            Some(_) => return Err(unreadable()),
        };
        Ok(Self(whole * 2 + half))
    }

    pub fn to_telnet(self) -> String {
        let whole = self.0 / 2;
        if self.0.is_multiple_of(2) {
            format!("{whole:02}")
        } else {
            format!("{whole:02}5")
        }
    }

    pub fn absolute(self) -> f32 {
        f32::from(self.0) / HALF_STEPS_PER_UNIT
    }

    pub fn decibels(self) -> f32 {
        self.absolute() - DECIBEL_OFFSET
    }

    pub fn from_decibels(decibels: f32) -> Result<Self, ProtocolError> {
        let half_steps = (decibels + DECIBEL_OFFSET) * HALF_STEPS_PER_UNIT;
        let in_range = (0.0..=f32::from(MAXIMUM_HALF_STEPS)).contains(&half_steps);
        if !in_range {
            return Err(ProtocolError::OutOfRange {
                value: decibels.to_string(),
                minimum: (-DECIBEL_OFFSET).to_string(),
                maximum: (f32::from(MAXIMUM_HALF_STEPS) / HALF_STEPS_PER_UNIT - DECIBEL_OFFSET)
                    .to_string(),
            });
        }
        if half_steps.fract() != 0.0 {
            return Err(ProtocolError::Unsupported {
                reason: NOT_A_HALF_STEP.to_owned(),
            });
        }
        Ok(Self(half_steps as u16))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_whole_and_half_steps() {
        assert_eq!(Volume::from_telnet("55").unwrap().absolute(), 55.0);
        assert_eq!(Volume::from_telnet("555").unwrap().absolute(), 55.5);
        assert_eq!(Volume::from_telnet("05").unwrap().absolute(), 5.0);
        assert_eq!(Volume::from_telnet("00").unwrap().absolute(), 0.0);
    }

    #[test]
    fn round_trips_telnet_form() {
        assert_eq!(Volume::from_telnet("555").unwrap().to_telnet(), "555");
        assert_eq!(Volume::from_telnet("05").unwrap().to_telnet(), "05");
        assert_eq!(Volume::from_telnet("55").unwrap().to_telnet(), "55");
    }

    #[test]
    fn converts_to_decibels() {
        assert_eq!(Volume::from_telnet("55").unwrap().decibels(), -25.0);
        assert_eq!(Volume::from_telnet("80").unwrap().decibels(), 0.0);
        assert_eq!(Volume::from_telnet("98").unwrap().decibels(), 18.0);
        assert_eq!(Volume::from_decibels(-24.5).unwrap().to_telnet(), "555");
    }

    #[test]
    fn rejects_garbage() {
        for raw in ["", "5", "5555", "ab", "555x", "553", "+5"] {
            assert!(
                matches!(
                    Volume::from_telnet(raw),
                    Err(ProtocolError::Unreadable { .. })
                ),
                "{raw:?}"
            );
        }
    }

    #[test]
    fn rejects_non_half_step_decibels() {
        assert_eq!(
            Volume::from_decibels(-25.3),
            Err(ProtocolError::Unsupported {
                reason: "volume must be a multiple of 0.5 dB".to_owned(),
            })
        );
    }

    #[test]
    fn rejects_decibels_outside_range() {
        for decibels in [-80.5, 20.0, f32::NAN, f32::INFINITY] {
            assert!(
                matches!(
                    Volume::from_decibels(decibels),
                    Err(ProtocolError::OutOfRange { .. })
                ),
                "{decibels}"
            );
        }
        assert_eq!(
            Volume::from_decibels(20.0),
            Err(ProtocolError::OutOfRange {
                value: "20".to_owned(),
                minimum: "-80".to_owned(),
                maximum: "19.5".to_owned(),
            })
        );
        assert_eq!(Volume::from_decibels(-80.0).unwrap().to_telnet(), "00");
        assert_eq!(Volume::from_decibels(19.5).unwrap().to_telnet(), "995");
    }
}
