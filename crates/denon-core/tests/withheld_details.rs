//! What is read after going online while nobody looks at the details, against the simulator on
//! tokio's paused clock.

use std::collections::BTreeMap;
use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, HdmiOffered, Receiver, ReceiverHandle, SimulatedReceiver,
    SimulatorProfile, Snapshot,
};
use tokio::time::Instant;

const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(5);
/// By then every read after going online has ended.
const ALL_READ: Duration = Duration::from_secs(25);
/// Asked again and again.
const POLLED: [&str; 2] = ["SSINFSIGRES ?", "PW?"];
/// One of each kind of details: the list of sound modes, a sound detail, a device detail, a setting
/// of zone 2, a setup value, a menu mask and the Dirac slots per source.
const DETAILS: [&str; 7] = [
    "OPSMLALL ?",
    "PSDEH ?",
    "SPPR ?",
    "Z2HPF?",
    "MNZST?",
    "OPSTS ?",
    "PCDIRAC ?",
];
const DIALOGUE_ENHANCER: &str = "PSDEH ?";
const HDR: &str = "SSINFSIGHDR ?";

struct Bench {
    receiver: SimulatedReceiver,
    handle: ReceiverHandle,
}

impl Bench {
    async fn connect(details: bool) -> Self {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        Self::connect_to(receiver, details)
    }

    fn connect_to(receiver: SimulatedReceiver, details: bool) -> Self {
        let device = DeviceConfiguration {
            name: "Simulated".to_owned(),
            host: receiver.telnet_address().ip().to_string(),
            mac: None,
            web_control_url: None,
        };
        let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
        handle.want_details(details);
        Self { receiver, handle }
    }

    async fn wait_for(&self, wanted: impl Fn(&Snapshot) -> bool) {
        let deadline = Instant::now() + DEADLINE;
        while !wanted(&self.handle.snapshot()) {
            assert!(Instant::now() < deadline, "snapshot never matched");
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    async fn wait_for_connection(&self, wanted: ConnectionState) {
        self.wait_for(|snapshot| snapshot.connection == wanted)
            .await;
    }

    /// Online, and nothing more to come by itself.
    async fn settle(&self) {
        self.wait_for_connection(ConnectionState::Online).await;
        tokio::time::sleep(ALL_READ).await;
    }

    async fn lose_connection(&self) {
        self.receiver.drop_connections();
        self.wait_for(|snapshot| matches!(snapshot.connection, ConnectionState::Waiting { .. }))
            .await;
    }

    fn count(&self, line: &str) -> usize {
        let sent = self.receiver.sent_lines();
        sent.iter().filter(|(_, asked)| asked == line).count()
    }

    fn details_asked(&self) -> [usize; 7] {
        DETAILS.map(|line| self.count(line))
    }

    /// How often each line was sent, apart from those asked again and again.
    fn asked(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for (_, line) in self.receiver.sent_lines() {
            if !POLLED.contains(&line.as_str()) {
                *counts.entry(line).or_default() += 1;
            }
        }
        counts
    }
}

#[tokio::test(start_paused = true)]
async fn without_interest_only_speakers_picture_and_resolution_follow_the_first_round() {
    let bench = Bench::connect(false).await;
    bench.settle().await;
    assert_eq!(bench.details_asked(), [0; 7]);
    let snapshot = bench.handle.snapshot();
    assert!(snapshot.state.speaker_map.is_some() && !snapshot.speaker_map_expected);
    assert_eq!(snapshot.hdmi_read.offered, HdmiOffered::Offered);
    assert!(bench.count("SSINFSIGRES ?") > 1);
    assert!(snapshot.details_expected, "they may still come");
}

#[tokio::test(start_paused = true)]
async fn details_wanted_later_are_read_at_once_and_nothing_is_asked_twice() {
    let bench = Bench::connect(false).await;
    bench.settle().await;
    bench.handle.want_details(true);
    bench.wait_for(|snapshot| !snapshot.details_expected).await;
    assert!(bench.details_asked().iter().all(|count| *count > 0));
    tokio::time::sleep(ALL_READ).await;
    let all_at_once = Bench::connect(true).await;
    all_at_once.settle().await;
    let (asked, usual) = (bench.asked(), all_at_once.asked());
    assert!(asked.keys().eq(usual.keys()), "{asked:#?} {usual:#?}");
    for (line, count) in asked {
        assert!(count <= usual[&line], "{line} was sent {count} times");
    }
}

#[tokio::test(start_paused = true)]
async fn details_wanted_during_the_first_round_follow_it() {
    let bench = Bench::connect(false).await;
    bench
        .wait_for(|snapshot| snapshot.state.main.source.is_some())
        .await;
    bench.handle.want_details(true);
    assert_eq!(
        bench.handle.snapshot().connection,
        ConnectionState::Synchronising
    );
    bench.wait_for_connection(ConnectionState::Online).await;
    assert_eq!(bench.details_asked(), [0; 7]);
    bench.wait_for(|snapshot| !snapshot.details_expected).await;
    assert_eq!(bench.count(DIALOGUE_ENHANCER), 1);
}

/// What was read already is not read again for the next short look.
#[tokio::test(start_paused = true)]
async fn a_short_look_reads_the_details_to_their_end_and_once_only() {
    let bench = Bench::connect(false).await;
    bench.settle().await;
    bench.handle.want_details(true);
    tokio::time::sleep(Duration::from_millis(500)).await;
    bench.handle.want_details(false);
    assert!(bench.handle.snapshot().details_expected);
    bench.wait_for(|snapshot| !snapshot.details_expected).await;
    let asked = bench.details_asked();
    assert!(asked.iter().all(|count| *count > 0), "{asked:?}");
    bench.handle.want_details(true);
    tokio::time::sleep(ALL_READ).await;
    assert_eq!(bench.details_asked(), asked);
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_reads_what_is_wanted_when_it_is_back() {
    let bench = Bench::connect(false).await;
    bench.settle().await;
    bench.lose_connection().await;
    bench.settle().await;
    assert_eq!(bench.details_asked(), [0; 7], "the wish outlives it");
    bench.handle.want_details(true);
    bench
        .wait_for(|_| bench.count(DIALOGUE_ENHANCER) == 1)
        .await;
    bench.lose_connection().await;
    bench.settle().await;
    assert!(!bench.handle.snapshot().details_expected);
    assert_eq!(bench.count(DIALOGUE_ENHANCER), 2, "read from the start");
    bench.handle.want_details(false);
    bench.lose_connection().await;
    bench.settle().await;
    assert_eq!(bench.count(DIALOGUE_ENHANCER), 2);
    assert!(bench.handle.snapshot().details_expected);
}

/// The wish may also end while the connection is away.
#[tokio::test(start_paused = true)]
async fn a_connection_lost_while_details_are_read_withholds_them_for_those_who_left() {
    let bench = Bench::connect(true).await;
    bench.wait_for_connection(ConnectionState::Online).await;
    bench.lose_connection().await;
    bench.handle.want_details(false);
    let before = bench.count(DIALOGUE_ENHANCER);
    bench.settle().await;
    assert_eq!(bench.count(DIALOGUE_ENHANCER), before);
}

#[tokio::test(start_paused = true)]
async fn a_source_change_reads_the_picture_and_leaves_the_details() {
    let bench = Bench::connect(false).await;
    bench.settle().await;
    let before = bench.count(HDR);
    bench.receiver.set_resolution("4K60", "4K60");
    bench.receiver.inject_line("SIBD");
    tokio::time::sleep(ALL_READ).await;
    assert!(bench.count(HDR) > before);
    assert_eq!(bench.details_asked(), [0; 7]);
}

/// The model is learned late, and its own values of the first round are asked for then.
#[tokio::test(start_paused = true)]
async fn a_model_learned_late_does_not_bring_the_details() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let bench = Bench::connect_to(receiver, false);
    bench.wait_for_connection(ConnectionState::Online).await;
    bench.receiver.set_http_available(true);
    bench
        .wait_for(|snapshot| snapshot.capabilities.is_some())
        .await;
    tokio::time::sleep(ALL_READ).await;
    assert!(bench.count("Z2?") > 0);
    assert_eq!(bench.details_asked(), [0; 7]);
    bench.handle.want_details(true);
    bench.wait_for(|snapshot| !snapshot.details_expected).await;
    assert!(bench.details_asked().iter().all(|count| *count > 0));
}
