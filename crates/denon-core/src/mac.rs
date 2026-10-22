//! The MAC address of a receiver, as kept in `config.toml` and reported by discovery.

use std::fmt;

use serde::Deserialize;

use crate::DeviceIdentifier;

const MAC_DIGITS: usize = 12;

/// `AA:BB:CC:DD:EE:FF`. `Debug` shows only the last characters, so logs stay anonymous.
#[derive(Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct MacAddress(DeviceIdentifier);

impl MacAddress {
    /// Reads a MAC address written with or without separators; `None` when the text is not
    /// twelve hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        let digits: String = text
            .chars()
            .filter(|character| !matches!(character, ':' | '-'))
            .map(|character| character.to_ascii_uppercase())
            .collect();
        let well_formed =
            digits.len() == MAC_DIGITS && digits.chars().all(|digit| digit.is_ascii_hexdigit());
        if !well_formed {
            return None;
        }
        let pairs: Vec<&str> = (0..MAC_DIGITS)
            .step_by(2)
            .map(|start| &digits[start..start + 2])
            .collect();
        Some(Self(DeviceIdentifier::new(pairs.join(":"))))
    }

    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl TryFrom<String> for MacAddress {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        Self::parse(&text).ok_or_else(|| "mac must be twelve hexadecimal digits".to_owned())
    }
}

impl fmt::Debug for MacAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.0, formatter)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mac_is_normalised() {
        let expected = Some("02:00:00:00:00:01");
        for text in ["020000000001", "02-00-00-00-00-01", "02:00:00:00:00:01"] {
            let parsed = MacAddress::parse(text);
            assert_eq!(parsed.as_ref().map(MacAddress::as_str), expected, "{text}");
        }
        for text in ["MAC_REDACTED", "02000000000", ""] {
            assert_eq!(MacAddress::parse(text), None, "{text}");
        }
    }
}
