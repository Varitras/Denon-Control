//! Checks against a physical receiver. They run only with `DENON_TEST_HOST=<address>` and
//! `--ignored`; the address never enters the repository. The one check that writes also needs
//! `DENON_TEST_ALLOW_WRITES=1` and restores every value it changed.

use std::time::Duration;

use denon_core::{
    Command, ConnectionState, DeviceConfiguration, Event, QueryTarget, Receiver, ReceiverHandle,
    Zone2Channel,
};
use tokio::sync::broadcast;

const HOST_VARIABLE: &str = "DENON_TEST_HOST";
const WRITES_VARIABLE: &str = "DENON_TEST_ALLOW_WRITES";
const WRITES_ALLOWED: &str = "1";

/// Name, value at the start and the set command of one zone 2 value.
type Zone2Value = (&'static str, Option<i8>, fn(i8) -> Command);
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

fn writes_allowed() -> bool {
    let allowed = std::env::var(WRITES_VARIABLE).as_deref() == Ok(WRITES_ALLOWED);
    if !allowed {
        println!("SKIPPED: this check writes; set {WRITES_VARIABLE}={WRITES_ALLOWED}");
    }
    allowed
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

#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_sets_and_restores_zone2_settings() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    handle
        .read_zone2_settings()
        .await
        .expect("zone 2 settings read");
    let start = handle.snapshot().state.zone2_settings;
    let front_left = |decibels| Command::Zone2ChannelLevel {
        channel: Zone2Channel::FrontLeft,
        decibels,
    };
    let values: [Zone2Value; 3] = [
        ("bass", start.bass, Command::Zone2Bass),
        ("treble", start.treble, Command::Zone2Treble),
        ("front left", start.front_left, front_left),
    ];
    // Checked before the first write, so a refused start changes nothing.
    for (name, value, _) in &values {
        assert_eq!(*value, Some(0), "zone 2 {name} must start flat");
    }
    for (name, _, command) in values {
        for decibels in [1, 0] {
            handle
                .send(command(decibels))
                .await
                .unwrap_or_else(|error| panic!("zone 2 {name} {decibels} dB: {error}"));
        }
    }
    handle
        .read_zone2_settings()
        .await
        .expect("zone 2 settings read");
    assert_eq!(handle.snapshot().state.zone2_settings, start);
    handle.shutdown().await;
}
