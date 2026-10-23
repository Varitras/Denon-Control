//! The Web Control audio page (`audio`, type 9): whether Audyssey is calibrated. Telnet has no
//! such flag: the Audyssey queries answer as usual and their set commands are silently ignored
//! while Audyssey is not calibrated.

use crate::error::ProtocolError;
use crate::xml_tree::parse_xml_tree;

const SETUP_ELEMENT: &str = "Setup";
/// Compared on an X3600H with a calibrated, active Audyssey (`1`) and an X3800H without one
/// (`2`), 2026-10-23.
const CALIBRATED: &str = "1";
const NOT_CALIBRATED: &str = "2";

pub fn parse_audyssey_setup(audio_xml: &str) -> Result<bool, ProtocolError> {
    let root = parse_xml_tree(audio_xml)?;
    match root.child_text(SETUP_ELEMENT).map(str::trim) {
        Some(CALIBRATED) => Ok(true),
        Some(NOT_CALIBRATED) => Ok(false),
        _ => Err(ProtocolError::Malformed {
            reason: "Audyssey setup state missing or unknown".to_owned(),
        }),
    }
}
