//! What the streaming module's UPnP service `ACT` says about the Bluetooth headphones. Telnet tells
//! `OPTXM CON` as soon as a connection is asked for, also with the headphones switched off; only
//! here the receiver says that it still looks for them (X3800H, 2026-12-26).

use crate::error::ProtocolError;
use crate::xml_tree::parse_xml_tree;

pub const BLUETOOTH_STATUS_PATH: &str = "/ACT/control";
/// The service answers only with this header.
pub const BLUETOOTH_STATUS_ACTION: &str =
    "\"urn:schemas-denon-com:service:ACT:1#GetBluetoothStatus\"";
/// The receiver sends; as `RX` it plays from a phone, and the status tells of that instead.
const SENDING: &str = "TX";
const CONNECTING: &str = "CONNECTING";

pub fn bluetooth_status_request() -> String {
    concat!(
        "<?xml version=\"1.0\"?>",
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" ",
        "s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>",
        "<u:GetBluetoothStatus xmlns:u=\"urn:schemas-denon-com:service:ACT:1\"/>",
        "</s:Body></s:Envelope>"
    )
    .to_owned()
}

/// Whether the receiver looks for headphones it is not connected to yet.
pub fn parse_headphones_searched(answer: &str) -> Result<bool, ProtocolError> {
    let malformed = || ProtocolError::Malformed {
        reason: "no Bluetooth status".to_owned(),
    };
    let envelope = parse_xml_tree(answer)?;
    let wrapped = envelope
        .descendants()
        .into_iter()
        .find(|element| element.name == "BTConfig")
        .and_then(|element| element.text.as_deref())
        .ok_or_else(malformed)?;
    // The status is a document of its own, escaped inside the answer.
    let status = parse_xml_tree(wrapped)?;
    let told = status.child_text("connectedStatus").ok_or_else(malformed)?;
    Ok(status.child_text("connectionType") == Some(SENDING) && told == CONNECTING)
}
