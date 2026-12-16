use serde::Deserialize;

use crate::error::ProtocolError;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DiracChannel {
    pub index: u8,
    pub gain_db: f64,
    pub delay_ms: f64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct DiracSlot {
    pub index: u8,
    pub name: String,
    pub filter_type: String,
    pub gains_delays: Vec<DiracChannel>,
}

/// `None` for the body `null`: the receiver has lost the filter data, although Telnet still lists
/// the slots as loaded (AVC-X3800H, after a speaker layout change and a power cut, 2026-12-16).
pub fn parse_dirac_slots(json: &str) -> Result<Option<Vec<DiracSlot>>, ProtocolError> {
    serde_json::from_str(json).map_err(|error| ProtocolError::Malformed {
        reason: format!("unreadable Dirac slot list (line {})", error.line()),
    })
}
