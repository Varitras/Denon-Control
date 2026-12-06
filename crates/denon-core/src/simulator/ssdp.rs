use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use tokio::net::UdpSocket;

use super::lock;

const SEARCH_REQUEST_PREFIX: &[u8] = b"M-SEARCH";
const DATAGRAM_CAPACITY: usize = 1500;
/// Measured on the X3800H (`ssdp:all`): one answer per device type of the UPnP server.
const DEVICE_TYPES: &[&str] = &[
    "urn:schemas-denon-com:device:ACT-Denon:1",
    "urn:schemas-denon-com:device:AiosDevice:1",
    "urn:schemas-upnp-org:device:MediaRenderer:1",
    "urn:schemas-upnp-org:device:MediaServer:1",
];
/// Synthetic: after its UPnP server hung the X3800H was measured announcing only its Dirac Live
/// description on this port; the service type string is a stand-in.
const DIRAC_SERVICE_TYPE: &str = "urn:schemas-dirac-com:service:DiracLive:1";
const DIRAC_LOCATION: &str = "http://127.0.0.1:36756/Device.xml";

/// What the simulator's SSDP responder announces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SsdpAnswer {
    /// The four device types of the UPnP server, as right after power-on.
    #[default]
    DeviceTypes,
    /// Only the Dirac Live description, as measured after the UPnP server hung.
    DiracOnly,
}

pub(super) struct SsdpSide {
    pub(super) address: SocketAddr,
    answer: Mutex<SsdpAnswer>,
}

impl SsdpSide {
    pub(super) fn new(address: SocketAddr) -> Self {
        Self {
            address,
            answer: Mutex::new(SsdpAnswer::default()),
        }
    }

    pub(super) fn set_answer(&self, answer: SsdpAnswer) {
        *lock(&self.answer) = answer;
    }

    fn responses(&self, location: &str) -> Vec<String> {
        let answers: Vec<(&str, &str)> = match *lock(&self.answer) {
            SsdpAnswer::DeviceTypes => DEVICE_TYPES.iter().map(|st| (*st, location)).collect(),
            SsdpAnswer::DiracOnly => vec![(DIRAC_SERVICE_TYPE, DIRAC_LOCATION)],
        };
        answers
            .into_iter()
            .map(|(search_target, location)| {
                format!(
                    "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=1800\r\nEXT:\r\nLOCATION: {location}\r\nST: {search_target}\r\nUSN: uuid:00000000-0000-0000-0000-000000000000::{search_target}\r\n\r\n"
                )
            })
            .collect()
    }
}

/// Answers every `M-SEARCH` datagram, whatever its search target, with the configured set.
pub(super) async fn serve(socket: UdpSocket, side: Arc<SsdpSide>, location: String) {
    let mut buffer = [0_u8; DATAGRAM_CAPACITY];
    loop {
        let (length, source) = match socket.recv_from(&mut buffer).await {
            Ok(received) => received,
            // Windows reports an earlier send to a vanished peer here.
            Err(error) if error.kind() == ErrorKind::ConnectionReset => continue,
            Err(_) => return,
        };
        if !buffer[..length].starts_with(SEARCH_REQUEST_PREFIX) {
            continue;
        }
        for response in side.responses(&location) {
            // The searcher may be gone; a lost answer is what UDP promises anyway.
            let _ = socket.send_to(response.as_bytes(), source).await;
        }
    }
}
