//! Requests to the streaming module's UPnP services.

/// The request document around the one element that names the action.
pub(crate) fn soap_envelope(action: &str) -> String {
    let start = concat!(
        "<?xml version=\"1.0\"?>",
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" ",
        "s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>",
    );
    format!("{start}{action}</s:Body></s:Envelope>")
}
