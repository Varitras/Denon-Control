//! Read-only checks against a physical receiver. They run only with
//! `DENON_TEST_HOST=<address>` and `--ignored`; the address never enters the repository.

use std::time::Duration;

use denon_core::{
    Command, ConnectionState, DeviceConfiguration, Event, QueryTarget, Receiver, ReceiverHandle,
};
use tokio::sync::broadcast;

const HOST_VARIABLE: &str = "DENON_TEST_HOST";
const ONLINE_DEADLINE: Duration = Duration::from_secs(10);
/// Every Telnet query ends with it; a set command never does.
const QUERY_MARK: char = '?';

fn host() -> Option<String> {
    let host = std::env::var(HOST_VARIABLE)
        .ok()
        .filter(|host| !host.is_empty());
    if host.is_none() {
        println!("SKIPPED: {HOST_VARIABLE} is not set");
    }
    host
}

async fn wait_until_online(events: &mut broadcast::Receiver<Event>) {
    let online = async {
        loop {
            match events.recv().await {
                Ok(Event::Connection(ConnectionState::Online)) => return,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("event channel closed"),
            }
        }
    };
    tokio::time::timeout(ONLINE_DEADLINE, online)
        .await
        .expect("receiver online before the deadline");
}

async fn connect(host: String) -> (ReceiverHandle, broadcast::Receiver<Event>) {
    let handle = Receiver::spawn(DeviceConfiguration {
        name: "Real receiver".to_owned(),
        host,
        mac: None,
        web_control_url: None,
    });
    let events = handle.subscribe();
    (handle, events)
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn real_receiver_synchronises() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    let snapshot = handle.snapshot();
    assert!(snapshot.state.main.power.is_some());
    assert!(snapshot.state.main.volume.is_some());
    handle.shutdown().await;
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn real_receiver_confirms_queries() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    // Only query targets can be listed here, so no write reaches the receiver.
    let targets = [
        QueryTarget::SystemPower,
        QueryTarget::MainVolume,
        QueryTarget::MainSource,
    ];
    for target in targets {
        let confirmation = handle
            .send(Command::Query(target))
            .await
            .unwrap_or_else(|error| panic!("{target:?} failed: {error}"));
        assert!(confirmation.line.ends_with(QUERY_MARK), "{confirmation:?}");
    }
    handle.shutdown().await;
}
