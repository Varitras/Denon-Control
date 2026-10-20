//! Read-only checks against a physical receiver. They run only with
//! `DENON_TEST_HOST=<address>` and `--ignored`; the address never enters the repository.

use std::time::Duration;

use denon_core::{
    Command, ConnectionState, DeviceConfiguration, Event, QueryTarget, Receiver, ReceiverHandle,
};
use tokio::sync::broadcast;

const HOST_VARIABLE: &str = "DENON_TEST_HOST";
const ONLINE_DEADLINE: Duration = Duration::from_secs(10);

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
async fn real_receiver_answers_queries_only() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    // Synchronisation itself only queries, so every command the test adds must be a query too.
    let commands = [
        Command::Query(QueryTarget::SystemPower),
        Command::Query(QueryTarget::MainVolume),
        Command::Query(QueryTarget::MainSource),
    ];
    for command in commands {
        assert!(matches!(command, Command::Query(_)));
        handle
            .send(command.clone())
            .await
            .unwrap_or_else(|error| panic!("{command:?} failed: {error}"));
    }
    handle.shutdown().await;
}
