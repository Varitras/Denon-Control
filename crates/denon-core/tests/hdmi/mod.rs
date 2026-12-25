//! What the tests of the receiver's own HDMI tests share.

use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Receiver, ReceiverHandle, SimulatedReceiver,
    SimulatorProfile, Snapshot,
};

pub const POLL: Duration = Duration::from_millis(20);
const DEADLINE: Duration = Duration::from_secs(120);
/// Past every read after going online.
pub const SETTLE: Duration = Duration::from_secs(20);

pub async fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let waiting = async {
        while !is_so() {
            tokio::time::sleep(POLL).await;
        }
    };
    tokio::time::timeout(DEADLINE, waiting)
        .await
        .unwrap_or_else(|_| panic!("never: {what}"));
}

pub async fn wait_for_snapshot(
    handle: &ReceiverHandle,
    what: &str,
    is_so: impl Fn(&Snapshot) -> bool,
) {
    wait_until(what, || is_so(&handle.snapshot())).await;
}

/// The application, started and online with `receiver`.
pub async fn connect(receiver: &SimulatedReceiver) -> ReceiverHandle {
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    wait_for_snapshot(&handle, "online", |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    handle
}

pub async fn online(profile: SimulatorProfile) -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(profile).await;
    let handle = connect(&receiver).await;
    (receiver, handle)
}

pub async fn wait_for_set(receiver: &SimulatedReceiver, set: &str) {
    wait_until(set, || {
        receiver.hdmi_test_sets().iter().any(|sent| sent == set)
    })
    .await;
}
