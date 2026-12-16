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

use crate::MacAddress;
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
const DATAGRAM_CAPACITY: usize = 1500;

/// A confirmed Denon AV receiver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundReceiver {
    /// The HEOS player name when known and not blank, else the model.
    pub name: String,
    pub model: String,
    pub host: String,
    /// `AA:BB:CC:DD:EE:FF` when the receiver reports a readable MAC address.
    pub mac: Option<MacAddress>,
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
    let sources = local_search_addresses();
    discover(multicast, &sources, DevicePorts::default(), SSDP_WAIT).await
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
    discover(target, &[Ipv4Addr::UNSPECIFIED], ports, wait).await
}

/// `confirm_receiver` with other ports, for the simulator.
#[cfg(feature = "test-support")]
pub async fn confirm_receiver_with(host: &str, ports: DevicePorts) -> Option<FoundReceiver> {
    confirm(host, ports).await
}

/// What `Deviceinfo.xml` tells about a receiver.
struct Confirmed {
    model: String,
    mac: Option<MacAddress>,
}

async fn discover(
    target: SocketAddr,
    sources: &[Ipv4Addr],
    ports: DevicePorts,
    wait: Duration,
) -> Vec<FoundReceiver> {
    let responders = search(target, sources, wait).await;
    let mut models = confirm_models(responders.iter().map(IpAddr::to_string), ports).await;
    let players = players_of_all(models.keys().cloned(), ports).await;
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
        .map(|player| flattened(&player.name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| model.clone());
    FoundReceiver {
        name,
        model,
        host,
        mac,
    }
}

/// The player name becomes the name of a config entry: control characters from the receiver
/// (a line break, an escape) are turned into single spaces, and spaces around it go.
fn flattened(name: &str) -> String {
    let words: Vec<&str> = name
        .split(char::is_control)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ").trim().to_owned()
}

/// HEOS reports IP addresses; a player whose `ip` is anything else is not looked up, so no
/// name resolution is triggered by a device's answer.
fn is_address(text: &str) -> bool {
    text.parse::<IpAddr>().is_ok()
}

/// An address of this host as the interface list reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct InterfaceAddress {
    address: IpAddr,
    is_up: bool,
}

/// The addresses to send the search from: IPv4 addresses of interfaces that are up, without
/// loopback and link-local (169.254/16) ones. A multicast sent from the unspecified address
/// leaves on the interface Windows prefers, which on a host with several adapters may not be
/// the one the receivers are on.
fn search_addresses(interfaces: &[InterfaceAddress]) -> Vec<Ipv4Addr> {
    let usable: BTreeSet<Ipv4Addr> = interfaces
        .iter()
        .filter(|interface| interface.is_up)
        .filter_map(|interface| match interface.address {
            IpAddr::V4(address) => Some(address),
            IpAddr::V6(_) => None,
        })
        .filter(|address| !address.is_loopback() && !address.is_link_local())
        .collect();
    usable.into_iter().collect()
}

fn local_search_addresses() -> Vec<Ipv4Addr> {
    match if_addrs::get_if_addrs() {
        Ok(interfaces) => {
            let listed: Vec<InterfaceAddress> = interfaces
                .iter()
                .map(|interface| InterfaceAddress {
                    address: interface.ip(),
                    is_up: interface.is_oper_up(),
                })
                .collect();
            search_addresses(&listed)
        }
        Err(error) => {
            tracing::warn!(%error, "network interfaces unavailable");
            Vec::new()
        }
    }
}

/// Sends the search from each of `sources` and returns the distinct addresses that answered
/// any of them within `wait`. When none of them can send (no usable interface, or every bind
/// or send fails), the search goes out once from the unspecified address instead.
async fn search(target: SocketAddr, sources: &[Ipv4Addr], wait: Duration) -> BTreeSet<IpAddr> {
    tracing::debug!(?sources, "SSDP search from these addresses");
    let mut searches = JoinSet::new();
    for source in sources {
        searches.spawn(search_from(*source, target, wait));
    }
    let mut responders = BTreeSet::new();
    let mut sent = false;
    while let Some(joined) = searches.join_next().await {
        if let Ok(Some(answered)) = joined {
            sent = true;
            responders.extend(answered);
        }
    }
    let fallback_tried = sources.contains(&Ipv4Addr::UNSPECIFIED);
    if !sent && !fallback_tried {
        tracing::debug!("no source could send, searching from the default interface");
        responders = search_from(Ipv4Addr::UNSPECIFIED, target, wait)
            .await
            .unwrap_or_default();
    }
    tracing::debug!(count = responders.len(), "SSDP responders");
    responders
}

/// Sends one search from the socket bound to `source`; `None` when it could not be sent.
async fn search_from(
    source: Ipv4Addr,
    target: SocketAddr,
    wait: Duration,
) -> Option<BTreeSet<IpAddr>> {
    let mut responders = BTreeSet::new();
    let socket = match UdpSocket::bind((source, 0)).await {
        Ok(socket) => socket,
        Err(error) => {
            tracing::warn!(%error, "SSDP socket unavailable");
            return None;
        }
    };
    if let Err(error) = socket.send_to(SEARCH_REQUEST.as_bytes(), target).await {
        tracing::warn!(%error, "SSDP search not sent");
        return None;
    }
    let deadline = Instant::now() + wait;
    let mut buffer = [0_u8; DATAGRAM_CAPACITY];
    loop {
        match timeout_at(deadline, socket.recv_from(&mut buffer)).await {
            Err(_) => return Some(responders),
            Ok(Ok((_, source))) => {
                responders.insert(source.ip());
            }
            // Windows reports an earlier send to an unreachable peer here.
            Ok(Err(error)) if error.kind() == ErrorKind::ConnectionReset => {}
            Ok(Err(error)) => {
                tracing::warn!(%error, "SSDP receive failed");
                return Some(responders);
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
                .and_then(|address| MacAddress::parse(address.as_str())),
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

/// The players every one of `hosts` knows over HEOS, asked concurrently: one receiver's HEOS
/// may hang or refuse while another's answers. Ordered by the asked host, so a name reported
/// by several receivers is taken from the same one each time.
async fn players_of_all(
    hosts: impl IntoIterator<Item = String>,
    ports: DevicePorts,
) -> Vec<HeosPlayer> {
    let mut requests = JoinSet::new();
    for host in hosts {
        requests.spawn(async move {
            let players = players_of(&host, ports).await;
            (host, players)
        });
    }
    let mut answers = BTreeMap::new();
    while let Some(joined) = requests.join_next().await {
        if let Ok((host, players)) = joined {
            answers.insert(host, players);
        }
    }
    answers.into_values().flatten().collect()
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
    use tokio::task::JoinHandle;

    use super::*;

    fn receiver(host: &str) -> FoundReceiver {
        FoundReceiver {
            name: "Name".to_owned(),
            model: "Model".to_owned(),
            host: host.to_owned(),
            mac: None,
        }
    }

    fn named_after_player(player_name: &str) -> String {
        let player = HeosPlayer {
            pid: 1,
            name: player_name.to_owned(),
            model: "Model".to_owned(),
            ip: "192.0.2.10".to_owned(),
            version: "1".to_owned(),
        };
        let confirmed = Confirmed {
            model: "Model".to_owned(),
            mac: None,
        };
        receiver_named_by(&[player], "192.0.2.10".to_owned(), confirmed).name
    }

    /// Saved as it was, an empty name left a receiver without a label.
    #[test]
    fn a_receiver_with_a_blank_player_name_is_called_by_its_model() {
        for blank in ["", "  ", "\n\u{1b}", "\n \t"] {
            assert_eq!(named_after_player(blank), "Model", "{blank:?}");
        }
    }

    /// The HEOS player name becomes the name of a config entry, so a
    /// control character from the receiver must not reach it.
    #[test]
    fn a_player_name_with_control_characters_is_flattened() {
        assert_eq!(named_after_player("Living\nroom\u{1b}"), "Living room");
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

    fn interface(address: &str, is_up: bool) -> InterfaceAddress {
        InterfaceAddress {
            address: address.parse().unwrap(),
            is_up,
        }
    }

    #[test]
    fn search_addresses_keep_only_routable_addresses_of_interfaces_that_are_up() {
        let interfaces = [
            interface("127.0.0.1", true),
            interface("169.254.10.20", true),
            interface("169.254.30.40", true),
            interface("192.0.2.5", true),
            interface("198.51.100.7", false),
            interface("fe80::1", true),
            interface("2001:db8::1", true),
            interface("192.0.2.5", true),
            interface("10.0.0.2", true),
        ];
        let addresses = search_addresses(&interfaces);
        let expected: Vec<Ipv4Addr> = ["10.0.0.2", "192.0.2.5"]
            .iter()
            .map(|text| text.parse().unwrap())
            .collect();
        assert_eq!(addresses, expected);
    }

    #[test]
    fn no_usable_interface_gives_no_search_address() {
        let interfaces = [interface("127.0.0.1", true), interface("169.254.1.1", true)];
        assert!(search_addresses(&interfaces).is_empty());
    }

    /// Answers only searches that come from `answered_source`, and records every source.
    async fn answer_one_source(answered_source: Ipv4Addr) -> (SocketAddr, JoinHandle<Vec<IpAddr>>) {
        let responder = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let target = responder.local_addr().unwrap();
        let sources = tokio::spawn(async move {
            let mut seen = Vec::new();
            let mut buffer = [0_u8; 512];
            while seen.len() < 2 {
                let (_, source) = responder.recv_from(&mut buffer).await.unwrap();
                seen.push(source.ip());
                if source.ip() == IpAddr::V4(answered_source) {
                    responder
                        .send_to(b"HTTP/1.1 200 OK\r\n\r\n", source)
                        .await
                        .unwrap();
                }
            }
            seen
        });
        (target, sources)
    }

    #[tokio::test]
    async fn search_is_sent_from_every_source_and_answers_of_each_are_collected() {
        let first: Ipv4Addr = "127.0.0.1".parse().unwrap();
        let second: Ipv4Addr = "127.0.0.2".parse().unwrap();
        let (target, sources) = answer_one_source(second).await;

        let responders = search(target, &[first, second], Duration::from_millis(400)).await;

        let mut seen = sources.await.unwrap();
        seen.sort();
        assert_eq!(seen, [IpAddr::V4(first), IpAddr::V4(second)]);
        assert_eq!(responders, BTreeSet::from([target.ip()]));
    }

    #[tokio::test]
    async fn search_falls_back_to_the_default_interface_when_no_source_can_send() {
        // A documentation address no interface of this host has: binding it fails.
        let foreign: Ipv4Addr = "192.0.2.1".parse().unwrap();
        let (target, _sources) = answer_one_source(Ipv4Addr::LOCALHOST).await;

        let responders = search(target, &[foreign], Duration::from_millis(400)).await;

        assert_eq!(responders, BTreeSet::from([target.ip()]));
    }

    #[test]
    fn search_request_names_the_multicast_group() {
        let host = format!("HOST: {SSDP_MULTICAST_ADDRESS}:{SSDP_PORT}\r\n");
        assert!(SEARCH_REQUEST.contains(&host));
    }

    /// What a search from `source` logs at the level the applications keep.
    fn search_log(source: Ipv4Addr, target: SocketAddr) -> String {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        crate::captured_log::logged(|| {
            let sent = runtime.block_on(search_from(source, target, Duration::from_millis(10)));
            assert_eq!(sent, None);
        })
    }

    /// The log is shared with support material; this computer's addresses are nobody's business.
    #[test]
    fn a_search_that_cannot_start_logs_no_own_address() {
        // No interface of this host has a documentation address: binding it fails.
        let foreign = Ipv4Addr::new(192, 0, 2, 1);
        let log = search_log(foreign, SocketAddr::from((Ipv4Addr::LOCALHOST, 1)));
        assert!(log.contains("SSDP socket unavailable"), "{log}");
        assert!(!log.contains(&foreign.to_string()), "{log}");
        // Nothing leaves the loopback interface for an address beyond this host.
        let log = search_log(Ipv4Addr::LOCALHOST, SocketAddr::from((foreign, 1)));
        assert!(log.contains("SSDP search not sent"), "{log}");
        assert!(!log.contains(&Ipv4Addr::LOCALHOST.to_string()), "{log}");
    }
}
