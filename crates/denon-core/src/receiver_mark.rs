//! Recognising a receiver again in something kept on disk, without keeping its serial number or
//! MAC address there.

use denon_protocol::Identity;
use serde::{Deserialize, Serialize};

/// FNV-1a with 64 bits, written out here because the mark must stay the same in every later
/// version of the app; the hashes of the standard library promise that only within one.
const CHECKSUM_START: u64 = 0xcbf2_9ce4_8422_2325;
const CHECKSUM_FACTOR: u64 = 0x0100_0000_01b3;

/// What matters of a MAC address or serial number: the device info and Telnet's `VIALL` block
/// both tell the MAC address, not necessarily with the same separators or case.
pub fn significant_identifier(identifier: &str) -> String {
    identifier
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|character| character.to_ascii_uppercase())
        .collect()
}

/// Checksums of the identifiers a receiver told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiverMark {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mac: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    serial: Option<String>,
}

impl ReceiverMark {
    /// `None` for a receiver that told neither, which could not be recognised again.
    pub fn of(identity: &Identity) -> Option<Self> {
        let mark = Self {
            mac: identity.mac.as_deref().map(checksum),
            serial: identity.serial.as_deref().map(checksum),
        };
        (mark.mac.is_some() || mark.serial.is_some()).then_some(mark)
    }

    /// Whether `identity` is surely this receiver: an identifier known on both sides is the same
    /// and none differs.
    pub fn is_of(&self, identity: &Identity) -> bool {
        let Some(other) = Self::of(identity) else {
            return false;
        };
        let compared = [(&self.mac, &other.mac), (&self.serial, &other.serial)];
        let known = compared.into_iter().filter_map(|(one, other)| {
            let pair = one.as_ref().zip(other.as_ref());
            pair.map(|(one, other)| one == other)
        });
        let known: Vec<bool> = known.collect();
        !known.is_empty() && known.iter().all(|is_same| *is_same)
    }

    /// Whether `key` is the name `key` gives this receiver, also one it was given while it told
    /// less of itself.
    fn is_named(&self, key: &str) -> bool {
        let names = [&self.mac, &self.serial].into_iter().flatten();
        names.into_iter().any(|name| name == key)
    }

    /// A name for the receiver's entry in a file.
    pub fn key(&self) -> &str {
        let key = self.mac.as_deref().or(self.serial.as_deref());
        key.unwrap_or_default()
    }
}

/// Whether an entry of a file with the name `key` is about the receiver `identity`.
pub fn is_receiver_key(key: &str, identity: &Identity) -> bool {
    ReceiverMark::of(identity).is_some_and(|mark| mark.is_named(key))
}

fn checksum(identifier: &str) -> String {
    let identifier = significant_identifier(identifier);
    let sum = identifier.bytes().fold(CHECKSUM_START, |sum, byte| {
        (sum ^ u64::from(byte)).wrapping_mul(CHECKSUM_FACTOR)
    });
    format!("{sum:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn identity(mac: Option<&str>, serial: Option<&str>) -> Identity {
        Identity {
            model: "AVC-X3800H".to_owned(),
            mac: mac.map(str::to_owned),
            serial: serial.map(str::to_owned),
            firmware: Default::default(),
        }
    }

    fn mark(mac: Option<&str>, serial: Option<&str>) -> ReceiverMark {
        ReceiverMark::of(&identity(mac, serial)).expect("an identifier")
    }

    /// The published test values: a mark written by an older version must be found again.
    #[test]
    fn the_checksum_never_changes() {
        assert_eq!(checksum(""), "cbf29ce484222325");
        assert_eq!(checksum("A"), "af63fc4c860222ec");
    }

    #[test]
    fn a_receiver_is_recognised_by_what_both_sides_know() {
        let both = mark(Some("aa-bb-01"), Some("one"));
        assert!(both.is_of(&identity(Some("AABB01"), None)));
        assert!(both.is_of(&identity(None, Some("ONE"))));
        assert!(!both.is_of(&identity(Some("AABB01"), Some("two"))));
        assert!(!both.is_of(&identity(Some("AABB02"), Some("one"))));
        assert!(!both.is_of(&identity(None, None)));
        assert!(!mark(Some("AABB01"), None).is_of(&identity(None, Some("one"))));
        assert_eq!(ReceiverMark::of(&identity(None, None)), None);
    }

    #[test]
    fn a_name_in_a_file_is_recognised_by_either_identifier() {
        let whole = identity(Some("AABB01"), Some("one"));
        for named in [mark(Some("AABB01"), Some("one")), mark(None, Some("one"))] {
            assert!(is_receiver_key(named.key(), &whole));
        }
        let other = identity(Some("AABB02"), Some("two"));
        assert!(!is_receiver_key(mark(Some("AABB01"), None).key(), &other));
        assert!(!is_receiver_key("", &identity(None, None)));
    }

    #[test]
    fn no_identifier_is_readable_in_a_mark() {
        let shown = format!("{:?}", mark(Some("AABB01"), Some("SERIAL")));
        assert!(
            !shown.contains("AABB01") && !shown.contains("SERIAL"),
            "{shown}"
        );
    }
}
