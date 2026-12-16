//! A speaker preset or source switch whose echo never came: the core asks the receiver what it
//! has now, against the simulator on tokio's paused clock.

use std::time::Duration;

use denon_core::{
    Command, ConnectionState, DeviceConfiguration, DeviceDetail, DeviceDetailKind, Error, Event,
    KnownSource, Receiver, ReceiverHandle, SimulatedReceiver, SimulatorProfile, Source,
    SpeakerPreset, Zone,
};
use tokio::time::Instant;

/// Past the reads that follow going online.
const ONLINE_READS: Duration = Duration::from_secs(40);
/// Long enough for a command to be on its way before the test acts.
const IN_FLIGHT: Duration = Duration::from_millis(300);
/// Nothing may wait longer, whatever the receiver leaves unanswered.
const LONGEST_WAIT: Duration = Duration::from_secs(8);

struct Switch {
    command: Command,
    line: &'static str,
    query: &'static str,
}

fn switches() -> [Switch; 3] {
    let source = |zone| Command::SelectSource {
        zone,
        source: Source::Known(KnownSource::Tuner),
    };
    [
        Switch {
            command: Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
            line: "SPPR 2",
            query: "SPPR ?",
        },
        Switch {
            command: source(Zone::Main),
            line: "SITUNER",
            query: "SI?",
        },
        Switch {
            command: source(Zone::Zone2),
            line: "Z2TUNER",
            query: "Z2?",
        },
    ]
}

async fn start() -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    let mut events = handle.subscribe();
    while events.recv().await != Ok(Event::Connection(ConnectionState::Online)) {}
    tokio::time::sleep(ONLINE_READS).await;
    (receiver, handle)
}

/// How often `query` came after the first `line`.
fn asked_after(receiver: &SimulatedReceiver, line: &str, query: &str) -> usize {
    let lines = receiver.sent_lines();
    lines
        .iter()
        .skip_while(|(_, sent)| sent != line)
        .filter(|(_, sent)| sent == query)
        .count()
}

/// The receiver switched without saying so: the old preset stayed in place here, and speaker
/// values of one preset could be written into the other.
#[tokio::test(start_paused = true)]
async fn a_switch_without_an_echo_is_found_by_asking() {
    for switch in switches() {
        let (receiver, handle) = start().await;
        receiver.set_silently_taken(&[switch.line]);
        let result = handle.send(switch.command).await;
        assert!(result.is_ok(), "{}: {result:?}", switch.line);
        assert_eq!(asked_after(&receiver, switch.line, switch.query), 1);
        let state = handle.snapshot().state;
        if switch.line == "SPPR 2" {
            let preset = state.device.details.get(&DeviceDetailKind::SpeakerPreset);
            let two = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
            assert_eq!(preset, Some(&two));
        }
    }
}

/// The answer repeats the value already known, which is an answer all the same.
#[tokio::test(start_paused = true)]
async fn a_switch_the_receiver_did_not_take_is_unconfirmed_after_one_question() {
    for switch in switches() {
        let (receiver, handle) = start().await;
        receiver.set_unanswered(&[switch.line]);
        let result = handle.send(switch.command).await;
        assert!(
            matches!(result, Err(Error::Unconfirmed { .. })),
            "{}: {result:?}",
            switch.line
        );
        assert_eq!(asked_after(&receiver, switch.line, switch.query), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_receiver_that_leaves_the_question_unanswered_ends_the_wait() {
    for switch in switches() {
        let (receiver, handle) = start().await;
        receiver.set_unanswered(&[switch.line, switch.query]);
        let result = tokio::time::timeout(LONGEST_WAIT, handle.send(switch.command)).await;
        assert!(
            matches!(result, Ok(Err(Error::Unconfirmed { .. }))),
            "{}: {result:?}",
            switch.line
        );
        let asked = asked_after(&receiver, switch.line, switch.query);
        assert!(asked > 1, "{}: asked {asked} times", switch.line);
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_ends_the_question() {
    for switch in switches() {
        let (receiver, handle) = start().await;
        receiver.set_unanswered(&[switch.line, switch.query]);
        let asking = {
            let handle = handle.clone();
            tokio::spawn(async move { handle.send(switch.command).await })
        };
        while asked_after(&receiver, switch.line, switch.query) == 0 {
            tokio::time::sleep(IN_FLIGHT).await;
            assert!(!asking.is_finished(), "{}: never asked", switch.line);
        }
        let dropped = Instant::now();
        receiver.drop_connections();
        let result = asking.await.expect("task");
        assert!(
            matches!(result, Err(Error::Connection(_))),
            "{}: {result:?}",
            switch.line
        );
        assert!(dropped.elapsed() < IN_FLIGHT);
    }
}
