//! Discovery against the simulator's SSDP responder; nothing here touches the real network.

use std::net::SocketAddr;
use std::time::Duration;

use denon_core::{
    DevicePorts, FoundReceiver, SimulatedReceiver, SimulatorProfile, SsdpAnswer,
    confirm_receiver_with, discover_receivers_with,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, UdpSocket};

const WAIT: Duration = Duration::from_millis(400);
/// The second loopback address stands in for a second receiver.
const SECOND_RECEIVER_HOST: &str = "127.0.0.2";
const X3600H_DEVICE_INFO: &str =
    include_str!("../../denon-protocol/tests/fixtures/http/deviceinfo_x3600h.xml");
const HEOS_PLAYERS: &str = r#"{"heos":{"command":"player/get_players","result":"success","message":""},"payload":[{"name":"Living room","pid":1,"model":"Denon AVC-X3800H","version":"1","ip":"127.0.0.1"},{"name":"Bedroom","pid":2,"model":"Denon AVR-X3600H","version":"1","ip":"127.0.0.2"}]}"#;

async fn x3800h() -> SimulatedReceiver {
    SimulatedReceiver::start(SimulatorProfile::X3800h).await
}

fn hosts(found: &[FoundReceiver]) -> Vec<&str> {
    found
        .iter()
        .map(|receiver| receiver.host.as_str())
        .collect()
}

/// A TCP port nobody listens on.
async fn closed_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().port()
}

/// Serves `body` to every HTTP request on `address`, like a second receiver's port 8080.
async fn serve_device_info(address: SocketAddr, body: &'static str) {
    serve_device_info_on(TcpListener::bind(address).await.unwrap(), body);
}

fn serve_device_info_on(listener: TcpListener, body: &'static str) {
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                let mut request = [0_u8; 1024];
                let _ = stream.read(&mut request).await;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes()).await;
            });
        }
    });
}

/// Answers the first line with `reply`: the HEOS of a receiver that knows a peer.
async fn serve_heos(reply: &'static str) -> u16 {
    serve_heos_at("127.0.0.1", reply).await
}

async fn serve_heos_at(host: &str, reply: &'static str) -> u16 {
    let listener = TcpListener::bind((host, 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let Ok((stream, _)) = listener.accept().await else {
            return;
        };
        let (reader, mut writer) = stream.into_split();
        let _ = BufReader::new(reader).read_line(&mut String::new()).await;
        let _ = writer.write_all(format!("{reply}\r\n").as_bytes()).await;
    });
    port
}

#[tokio::test]
async fn receiver_found_by_ssdp_and_confirmed() {
    let receiver = x3800h().await;
    let result =
        discover_receivers_with(receiver.ssdp_address(), receiver.device_ports(), WAIT).await;
    assert_eq!(
        result,
        [FoundReceiver {
            name: "PLAYER_NAME_1".to_owned(),
            model: "AVC-X3800H".to_owned(),
            host: "127.0.0.1".to_owned(),
            mac: None,
        }]
    );
}

#[tokio::test]
async fn receiver_found_when_only_dirac_service_answers() {
    let receiver = x3800h().await;
    receiver.set_ssdp_answer(SsdpAnswer::DiracOnly);
    let result =
        discover_receivers_with(receiver.ssdp_address(), receiver.device_ports(), WAIT).await;
    assert_eq!(hosts(&result), ["127.0.0.1"], "{result:?}");
}

#[tokio::test]
async fn non_receiver_responder_is_dropped() {
    let responder = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let target = responder.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buffer = [0_u8; 512];
        let (_, source) = responder.recv_from(&mut buffer).await.unwrap();
        responder
            .send_to(b"HTTP/1.1 200 OK\r\nST: upnp:rootdevice\r\n\r\n", source)
            .await
            .unwrap();
    });
    let ports = DevicePorts {
        device_info: closed_port().await,
        ..DevicePorts::default()
    };
    let result = discover_receivers_with(target, ports, WAIT).await;
    assert!(result.is_empty(), "{result:?}");
}

#[tokio::test]
async fn heos_adds_receivers_silent_on_ssdp() {
    let receiver = x3800h().await;
    let ports = DevicePorts {
        heos: serve_heos(HEOS_PLAYERS).await,
        ..receiver.device_ports()
    };
    let second = SocketAddr::new(SECOND_RECEIVER_HOST.parse().unwrap(), ports.device_info);
    serve_device_info(second, X3600H_DEVICE_INFO).await;
    let result = discover_receivers_with(receiver.ssdp_address(), ports, WAIT).await;
    assert_eq!(hosts(&result), ["127.0.0.1", "127.0.0.2"], "{result:?}");
    assert_eq!(result[0].name, "Living room");
    assert_eq!(result[1].name, "Bedroom");
    assert_eq!(result[1].model, "AVR-X3600H");
}

/// Answers a search from every address in `hosts`, like several receivers on the network.
async fn answer_from(hosts: &'static [&'static str]) -> SocketAddr {
    let responder = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let target = responder.local_addr().unwrap();
    tokio::spawn(async move {
        let mut buffer = [0_u8; 512];
        let (_, source) = responder.recv_from(&mut buffer).await.unwrap();
        for host in hosts {
            let answering = UdpSocket::bind((*host, 0)).await.unwrap();
            answering
                .send_to(
                    b"HTTP/1.1 200 OK
ST: ssdp:all

",
                    source,
                )
                .await
                .unwrap();
        }
    });
    target
}

#[tokio::test]
async fn heos_of_a_later_receiver_is_asked_when_the_first_cannot_answer() {
    const THIRD_RECEIVER_HOST: &str = "127.0.0.3";
    const PLAYERS: &str = r#"{"heos":{"command":"player/get_players","result":"success","message":""},"payload":[{"name":"Kitchen","pid":3,"model":"Denon AVR-X3600H","version":"1","ip":"127.0.0.3"}]}"#;
    let first = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let device_info = first.local_addr().unwrap().port();
    serve_device_info_on(first, X3600H_DEVICE_INFO);
    for host in [SECOND_RECEIVER_HOST, THIRD_RECEIVER_HOST] {
        serve_device_info(
            SocketAddr::new(host.parse().unwrap(), device_info),
            X3600H_DEVICE_INFO,
        )
        .await;
    }
    // Only the second receiver's HEOS answers; the first one's port is closed.
    let heos = serve_heos_at(SECOND_RECEIVER_HOST, PLAYERS).await;
    let ports = DevicePorts {
        device_info,
        heos,
        ..DevicePorts::default()
    };
    let target = answer_from(&["127.0.0.1", SECOND_RECEIVER_HOST]).await;

    let result = discover_receivers_with(target, ports, WAIT).await;

    assert_eq!(
        hosts(&result),
        ["127.0.0.1", SECOND_RECEIVER_HOST, THIRD_RECEIVER_HOST],
        "{result:?}"
    );
    assert_eq!(result[2].name, "Kitchen");
}

#[tokio::test]
async fn duplicates_are_merged() {
    let receiver = x3800h().await;
    let ports = DevicePorts {
        heos: serve_heos(HEOS_PLAYERS).await,
        ..receiver.device_ports()
    };
    // Four device types answer from one address; HEOS names the same address and a second one
    // that does not answer on 8080.
    let result = discover_receivers_with(receiver.ssdp_address(), ports, WAIT).await;
    assert_eq!(hosts(&result), ["127.0.0.1"], "{result:?}");
}

#[tokio::test]
async fn no_answers_give_empty_list() {
    let silent = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let result =
        discover_receivers_with(silent.local_addr().unwrap(), DevicePorts::default(), WAIT).await;
    assert!(result.is_empty(), "{result:?}");
}

#[tokio::test]
async fn hand_entered_address_is_confirmed() {
    let receiver = x3800h().await;
    let confirmed = confirm_receiver_with("127.0.0.1", receiver.device_ports()).await;
    let model = confirmed.map(|found| found.model);
    assert_eq!(model.as_deref(), Some("AVC-X3800H"));
}

#[tokio::test]
async fn hand_entered_non_receiver_is_refused() {
    let ports = DevicePorts {
        device_info: closed_port().await,
        ..DevicePorts::default()
    };
    assert_eq!(confirm_receiver_with("127.0.0.1", ports).await, None);
}
