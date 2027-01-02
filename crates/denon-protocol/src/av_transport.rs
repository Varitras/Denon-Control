//! The streaming module's UPnP service `AVTransport`, the only way to jump within a title: the
//! HEOS CLI has no command for it (X3800H, 2027-01-02).

use std::time::Duration;

use crate::error::ProtocolError;
use crate::soap::soap_envelope;
use crate::xml_tree::parse_xml_tree;

pub const AV_TRANSPORT_PATH: &str = "/upnp/control/renderer_dvc/AVTransport";
pub const TRANSPORT_ACTIONS_ACTION: &str =
    "\"urn:schemas-upnp-org:service:AVTransport:1#GetCurrentTransportActions\"";
pub const SEEK_ACTION: &str = "\"urn:schemas-upnp-org:service:AVTransport:1#Seek\"";
const SEEK_OFFER: &str = "Seek";
const SECONDS_PER_MINUTE: u64 = 60;
const SECONDS_PER_HOUR: u64 = 3600;

pub fn transport_actions_request() -> String {
    soap_envelope(concat!(
        "<u:GetCurrentTransportActions xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">",
        "<InstanceID>0</InstanceID></u:GetCurrentTransportActions>"
    ))
}

/// The service takes whole seconds; a fraction is dropped.
pub fn seek_request(position: Duration) -> String {
    let seconds = position.as_secs();
    let hours = seconds / SECONDS_PER_HOUR;
    let minutes = seconds / SECONDS_PER_MINUTE % SECONDS_PER_MINUTE;
    let seconds = seconds % SECONDS_PER_MINUTE;
    soap_envelope(&format!(
        "<u:Seek xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\
         <InstanceID>0</InstanceID><Unit>REL_TIME</Unit>\
         <Target>{hours}:{minutes:02}:{seconds:02}</Target></u:Seek>"
    ))
}

/// Whether the answer to `transport_actions_request` offers a jump in the title that plays.
pub fn parse_seek_offered(answer: &str) -> Result<bool, ProtocolError> {
    let envelope = parse_xml_tree(answer)?;
    let actions = envelope
        .descendants()
        .into_iter()
        .find(|element| element.name == "Actions")
        .ok_or_else(|| ProtocolError::Malformed {
            reason: "no transport actions".to_owned(),
        })?;
    let offered = actions.text.as_deref().unwrap_or_default();
    Ok(offered.split(',').any(|action| action.trim() == SEEK_OFFER))
}
