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

pub fn parse_dirac_slots(json: &str) -> Result<Vec<DiracSlot>, ProtocolError> {
    serde_json::from_str(json).map_err(|error| ProtocolError::Unsupported {
        reason: format!("unreadable Dirac slot list (line {})", error.line()),
    })
}
