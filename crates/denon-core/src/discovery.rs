//! Finds Denon AV receivers on the local network: SSDP, confirmation, HEOS complement.
//!
//! Only reads: one SSDP search, `Deviceinfo.xml` on port 8080 and HEOS `get_players`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use denon_protocol::HeosPlayer;
use tokio::net::UdpSocket;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout, timeout_at};

use crate::actor::DevicePorts;
use crate::auxiliary::fetch_capabilities;
use crate::configuration::same_host;
use crate::devices::discover_at;
use crate::http::DeviceHttp;

const SSDP_MULTICAST_ADDRESS: Ipv4Addr = Ipv4Addr::new(239, 255, 255, 250);
const SSDP_PORT: u16 = 1900;
/// How long answers to the search are collected.
const SSDP_WAIT: Duration = Duration::from_secs(2);
/// Per address: the 8080 read has its own 3 s limit, this also bounds a hanging HEOS read.
const CONFIRM_DEADLINE: Duration = Duration::from_secs(5);
/// `ssdp:all` because after a UPnP hang the receiver may announce only its Dirac Live service,
/// so no single device type is reliable.
const SEARCH_REQUEST: &str = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";
const MAC_DIGITS: usize = 12;
const DATAGRAM_CAPACITY: usize = 1500;

/// A confirmed Denon AV receiver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundReceiver {
    /// The HEOS player name when known, else the model.
    pub name: String,
    pub model: String,
    pub host: String,
    /// `AA:BB:CC:DD:EE:FF` when the receiver reports a readable MAC address.
    pub mac: Option<String>,
}

impl Ord for FoundReceiver {
    /// By address, numerically where the host is an IP address.
    fn cmp(&self, other: &Self) -> Ordering {
        let key = |receiver: &Self| (receiver.host.parse::<IpAddr>().ok(), receiver.host.clone());
        key(self)
            .cmp(&key(other))
            .then_with(|| self.name.cmp(&other.name))
            .then_with(|| self.model.cmp(&other.model))
    }
}

impl PartialOrd for FoundReceiver {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Searches the local network; no network or no answers give an empty list.
pub async fn discover_receivers() -> Vec<FoundReceiver> {
    let multicast = SocketAddr::from((SSDP_MULTICAST_ADDRESS, SSDP_PORT));
    discover(multicast, DevicePorts::default(), SSDP_WAIT).await
}

/// Confirms a hand-entered address as a Denon AV receiver and names it from HEOS when
/// possible. `None` when the address does not answer as a receiver.
pub async fn confirm_receiver(host: &str) -> Option<FoundReceiver> {
    confirm(host, DevicePorts::default()).await
}

/// `discover_receivers` with the search sent to `target` and the receiver's other ports given,
/// for the simulator.
#[cfg(feature = "test-support")]
pub async fn discover_receivers_with(
    target: SocketAddr,
    ports: DevicePorts,
    wait: Duration,
) -> Vec<FoundReceiver> {
    discover(target, ports, wait).await
}

/// `confirm_receiver` with other ports, for the simulator.
#[cfg(feature = "test-support")]
pub async fn confirm_receiver_with(host: &str, ports: DevicePorts) -> Option<FoundReceiver> {
    confirm(host, ports).await
}

/// What `Deviceinfo.xml` tells about a receiver.
struct Confirmed {
    model: String,
    mac: Option<String>,
}

async fn discover(target: SocketAddr, ports: DevicePorts, wait: Duration) -> Vec<FoundReceiver> {
    let responders = search(target, wait).await;
    let mut models = confirm_models(responders.iter().map(IpAddr::to_string), ports).await;
    let players = match models.first_key_value() {
        Some((seed, _)) => players_of(seed, ports).await,
        None => Vec::new(),
    };
    let unconfirmed: Vec<&str> = players
        .iter()
        .map(|player| player.ip.as_str())
        .filter(|address| is_address(address))
        .filter(|address| !models.iter().any(|(host, _)| same_host(host, address)))
        .collect();
    models.extend(confirm_models(unconfirmed.into_iter().map(str::to_owned), ports).await);
    let mut found: Vec<FoundReceiver> = models
        .into_iter()
        .map(|(host, confirmed)| receiver_named_by(&players, host, confirmed))
        .collect();
    found.sort();
    found.dedup_by(|second, first| same_host(&first.host, &second.host));
    found
}

async fn confirm(host: &str, ports: DevicePorts) -> Option<FoundReceiver> {
    let confirmed = confirm_model(host, ports).await?;
    let players = players_of(host, ports).await;
    Some(receiver_named_by(&players, host.to_owned(), confirmed))
}

fn receiver_named_by(players: &[HeosPlayer], host: String, confirmed: Confirmed) -> FoundReceiver {
    let Confirmed { model, mac } = confirmed;
    let name = players
        .iter()
        .find(|player| same_host(&player.ip, &host))
        .map_or_else(|| model.clone(), |player| player.name.clone());
    FoundReceiver {
        name,
        model,
        host,
        mac,
    }
}

/// `AA:BB:CC:DD:EE:FF` from a MAC address written with or without separators; `None` when the
/// text is not twelve hexadecimal digits.
fn normalise_mac(text: &str) -> Option<String> {
    let digits: String = text
        .chars()
        .filter(|character| !matches!(character, ':' | '-'))
        .map(|character| character.to_ascii_uppercase())
        .collect();
    let well_formed = digits.len() == MAC_DIGITS && digits.chars().all(|c| c.is_ascii_hexdigit());
    if !well_formed {
        return None;
    }
    let pairs: Vec<&str> = (0..MAC_DIGITS)
        .step_by(2)
        .map(|start| &digits[start..start + 2])
        .collect();
    Some(pairs.join(":"))
}

/// HEOS reports IP addresses; a player whose `ip` is anything else is not looked up, so no
/// name resolution is triggered by a device's answer.
fn is_address(text: &str) -> bool {
    text.parse::<IpAddr>().is_ok()
}

/// Sends one search and returns the distinct addresses that answered within `wait`.
async fn search(target: SocketAddr, wait: Duration) -> BTreeSet<IpAddr> {
    let mut responders = BTreeSet::new();
    let socket = match UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).await {
        Ok(socket) => socket,
        Err(error) => {
            tracing::warn!(%error, "SSDP socket unavailable");
            return responders;
        }
    };
    if let Err(error) = socket.send_to(SEARCH_REQUEST.as_bytes(), target).await {
        tracing::warn!(%error, "SSDP search not sent");
        return responders;
    }
    let deadline = Instant::now() + wait;
    let mut buffer = [0_u8; DATAGRAM_CAPACITY];
    loop {
        match timeout_at(deadline, socket.recv_from(&mut buffer)).await {
            Err(_) => return responders,
            Ok(Ok((_, source))) => {
                responders.insert(source.ip());
            }
            // Windows reports an earlier send to an unreachable peer here.
            Ok(Err(error)) if error.kind() == ErrorKind::ConnectionReset => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "SSDP receive failed");
                return responders;
            }
        }
    }
}

/// Confirms all `hosts` concurrently; the result is ordered by host text.
async fn confirm_models(
    hosts: impl IntoIterator<Item = String>,
    ports: DevicePorts,
) -> BTreeMap<String, Confirmed> {
    let mut confirmations = JoinSet::new();
    for host in hosts {
        confirmations.spawn(async move {
            let confirmed = confirm_model(&host, ports).await;
            (host, confirmed)
        });
    }
    let mut models = BTreeMap::new();
    while let Some(joined) = confirmations.join_next().await {
        if let Ok((host, Some(confirmed))) = joined {
            models.insert(host, confirmed);
        }
    }
    models
}

/// The model and MAC address if `host` answers `Deviceinfo.xml` as a Denon receiver.
async fn confirm_model(host: &str, ports: DevicePorts) -> Option<Confirmed> {
    let confirmation = async {
        let http = DeviceHttp::new(host, ports)?;
        fetch_capabilities(&http).await
    };
    match timeout(CONFIRM_DEADLINE, confirmation).await {
        Ok(Ok(capabilities)) => Some(Confirmed {
            model: capabilities.model,
            mac: capabilities
                .mac
                .as_ref()
                .and_then(|address| normalise_mac(address.as_str())),
        }),
        Ok(Err(error)) => {
            tracing::debug!(host, %error, "not a Denon receiver");
            None
        }
        Err(_) => {
            tracing::debug!(host, "confirmation timed out");
            None
        }
    }
}

/// The receivers `host` knows over HEOS; empty when it cannot be asked.
async fn players_of(host: &str, ports: DevicePorts) -> Vec<HeosPlayer> {
    match timeout(CONFIRM_DEADLINE, discover_at(host, ports.heos)).await {
        Ok(Ok(players)) => players,
        Ok(Err(error)) => {
            tracing::debug!(host, %error, "HEOS players unavailable");
            Vec::new()
        }
        Err(_) => {
            tracing::debug!(host, "HEOS players timed out");
            Vec::new()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receiver(host: &str) -> FoundReceiver {
        FoundReceiver {
            name: "Name".to_owned(),
            model: "Model".to_owned(),
            host: host.to_owned(),
            mac: None,
        }
    }

    #[test]
    fn mac_is_normalised() {
        let expected = Some("02:00:00:00:00:01".to_owned());
        assert_eq!(normalise_mac("020000000001"), expected);
        assert_eq!(normalise_mac("02-00-00-00-00-01"), expected);
        assert_eq!(normalise_mac("02:00:00:00:00:01"), expected);
        assert_eq!(normalise_mac("MAC_REDACTED"), None);
        assert_eq!(normalise_mac("02000000000"), None);
        assert_eq!(normalise_mac(""), None);
    }

    #[test]
    fn receivers_sort_by_address_numerically() {
        let mut found = [
            receiver("192.0.2.10"),
            receiver("192.0.2.9"),
            receiver("receiver.local"),
        ];
        found.sort();
        let hosts: Vec<&str> = found.iter().map(|found| found.host.as_str()).collect();
        assert_eq!(hosts, ["receiver.local", "192.0.2.9", "192.0.2.10"]);
    }

    #[test]
    fn search_request_names_the_multicast_group() {
        let host = format!("HOST: {SSDP_MULTICAST_ADDRESS}:{SSDP_PORT}\r\n");
        assert!(SEARCH_REQUEST.contains(&host));
    }
}
