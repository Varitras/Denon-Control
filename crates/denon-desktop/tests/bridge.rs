//! The bridge thread against the simulator. The thread runs on the real clock, so these tests
//! do too; every wait is bounded and ends as soon as its condition holds.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use denon_core::{
    Changed, Command, Configuration, ConnectionState, DeviceConfiguration, EVENT_CHANNEL_CAPACITY,
    Error, Event, KnownSoundModeCategory, KnownSource, PlaybackCommand, SimulatedReceiver,
    SimulatorProfile, Source, Volume, Zone,
};
use denon_desktop::bridge::{Bridge, BridgeMessage, Delivery, SHUTDOWN_DEADLINE, SubmitError};
use denon_desktop::model::action::ControlId;
use denon_desktop::model::pending::{PendingRequests, RequestId};
use tokio::sync::mpsc;

const DEVICE: &str = "Living room";
/// Generous: the first synchronisation of a simulated receiver takes a few seconds.
const WAIT_DEADLINE: Duration = Duration::from_secs(30);
const SIMULATOR_POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Several times the core's event channel, which makes a lag very likely; it still depends on
/// the simulator coalescing the lines and the actor reading several ready chunks without
/// yielding. The test waits for the `Resync` instead of counting events.
const BURST_LINES: usize = EVENT_CHANNEL_CAPACITY * 8;

struct Harness {
    simulator: SimulatedReceiver,
    bridge: Bridge,
    wakes: mpsc::UnboundedReceiver<()>,
    wake_count: Arc<AtomicUsize>,
    log: Vec<BridgeMessage>,
    pending: PendingRequests,
}

impl Harness {
    async fn start() -> Self {
        let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let configuration = Configuration {
            devices: vec![DeviceConfiguration {
                name: DEVICE.to_owned(),
                host: simulator.telnet_address().ip().to_string(),
                mac: None,
                web_control_url: None,
            }],
        };
        let ports = BTreeMap::from([(DEVICE.to_owned(), simulator.device_ports())]);
        let (wake_sender, wakes) = mpsc::unbounded_channel();
        let wake_count = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&wake_count);
        let bridge = Bridge::start_with_ports(configuration, ports, move || {
            counter.fetch_add(1, Ordering::SeqCst);
            let _ = wake_sender.send(());
        });
        Self {
            simulator,
            bridge,
            wakes,
            wake_count,
            log: Vec::new(),
            pending: PendingRequests::default(),
        }
    }

    async fn started_online() -> Self {
        let mut harness = Self::start().await;
        harness.wait_for(is_online).await;
        harness
    }

    /// Collects messages until one satisfies `wanted`, which may already be in the log.
    async fn wait_for(&mut self, wanted: impl Fn(&BridgeMessage) -> bool) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        loop {
            self.log.extend(self.bridge.drain());
            if self.log.iter().any(&wanted) {
                return;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let woken = tokio::time::timeout(remaining, self.wakes.recv()).await;
            assert!(woken.is_ok(), "no matching message before the deadline");
        }
    }

    fn request(&mut self) -> RequestId {
        self.pending.register(ControlId::Volume(Zone::Main), 0.0)
    }

    async fn wait_until_sent(&self, line: &str) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        while !self
            .simulator
            .sent_lines()
            .iter()
            .any(|(_, sent)| sent == line)
        {
            assert!(
                Instant::now() < deadline,
                "{line} never reached the receiver"
            );
            tokio::time::sleep(SIMULATOR_POLL_INTERVAL).await;
        }
    }
}

fn is_online(message: &BridgeMessage) -> bool {
    matches!(
        message,
        BridgeMessage::Event {
            event: Event::Connection(ConnectionState::Online),
            ..
        }
    )
}

fn is_waiting(message: &BridgeMessage) -> bool {
    matches!(
        message,
        BridgeMessage::Event {
            event: Event::Connection(ConnectionState::Waiting { .. }),
            ..
        }
    )
}

fn volume_command(decibels: f32) -> Command {
    Command::SetVolume {
        zone: Zone::Main,
        volume: Volume::from_decibels(decibels).expect("volume in range"),
    }
}

#[tokio::test]
async fn events_arrive_and_wake_the_ui() {
    let mut harness = Harness::started_online().await;
    let wakes_before = harness.wake_count.load(Ordering::SeqCst);
    harness.simulator.inject_line("MV45");
    harness
        .wait_for(|message| {
            matches!(
                message,
                BridgeMessage::Event {
                    device,
                    event: Event::Changed(Changed::ZoneVolume { zone: Zone::Main, volume }),
                    ..
                } if device == DEVICE && *volume == Volume::from_telnet("45").unwrap()
            )
        })
        .await;
    assert!(harness.wake_count.load(Ordering::SeqCst) > wakes_before);
}

#[tokio::test]
async fn submitted_command_reports_confirmation() {
    let mut harness = Harness::started_online().await;
    let request = harness.request();
    harness
        .bridge
        .submit(DEVICE, request, volume_command(-30.0), false)
        .expect("accepted");
    harness
        .wait_for(|message| matches!(message, BridgeMessage::Result { .. }))
        .await;
    let result = harness
        .log
        .iter()
        .find_map(|message| match message {
            BridgeMessage::Result {
                device,
                request: answered,
                result,
            } => Some((device, *answered, result)),
            _ => None,
        })
        .expect("a result");
    assert_eq!(result.0, DEVICE);
    assert_eq!(result.1, request);
    assert!(result.2.is_ok(), "{:?}", result.2);
}

/// The core checks the quiet limit again when the command's turn comes, so the user's loud
/// permission has to travel with it.
#[tokio::test]
async fn a_loud_volume_reaches_the_receiver_only_with_permission() {
    let mut harness = Harness::started_online().await;
    let quiet = harness.request();
    harness
        .bridge
        .submit(DEVICE, quiet, volume_command(1.0), false)
        .expect("accepted");
    let is_answer = |message: &BridgeMessage| matches!(message, BridgeMessage::Result { request, .. } if *request == quiet);
    harness.wait_for(is_answer).await;
    let refused = harness.log.iter().find(|message| is_answer(message));
    assert!(
        matches!(
            refused,
            Some(BridgeMessage::Result {
                result: Err(Error::QuietLimit(_)),
                ..
            })
        ),
        "{refused:?}"
    );
    let loud = harness.request();
    harness
        .bridge
        .submit(DEVICE, loud, volume_command(1.0), true)
        .expect("accepted");
    harness.wait_until_sent("MV81").await;
}

#[tokio::test]
async fn a_sound_mode_menu_entry_is_selected_through_the_core() {
    let mut harness = Harness::started_online().await;
    // The menu is read after going online and arrives ~1.6 s later.
    harness
        .wait_for(|message| {
            matches!(
                message,
                BridgeMessage::Event {
                    event: Event::Changed(Changed::SoundModeMenu(_)),
                    ..
                }
            )
        })
        .await;
    let request = harness.request();
    harness
        .bridge
        .select_sound_mode_entry(
            DEVICE,
            request,
            KnownSoundModeCategory::Movie,
            "Multi In + DSurr".to_owned(),
        )
        .expect("accepted");
    harness
        .wait_for(|message| matches!(message, BridgeMessage::Result { .. }))
        .await;
    let result = harness
        .log
        .iter()
        .find_map(|message| match message {
            BridgeMessage::Result {
                request: answered,
                result,
                ..
            } => Some((*answered, result)),
            _ => None,
        })
        .expect("a result");
    assert_eq!(result.0, request);
    assert!(result.1.is_ok(), "{:?}", result.1);
    // The core sets this upmixer entry over Web Control (one request, no steps).
    assert_eq!(harness.simulator.web_sound_mode_sets(), 1);
}

#[tokio::test]
async fn bridge_returns_the_playback_result() {
    let mut harness = Harness::started_online().await;
    harness.simulator.inject_line("SINET");
    // The core refuses playback until it knows the main zone plays the HEOS source.
    harness
        .wait_for(|message| {
            matches!(
                message,
                BridgeMessage::Event {
                    event: Event::Changed(Changed::ZoneSource {
                        zone: Zone::Main,
                        source: Source::Known(KnownSource::Network),
                    }),
                    ..
                }
            )
        })
        .await;
    let request = harness.request();
    harness
        .bridge
        .control_playback(DEVICE, request, PlaybackCommand::Pause)
        .expect("accepted");
    harness
        .wait_for(|message| matches!(message, BridgeMessage::Result { .. }))
        .await;
    let result = harness
        .log
        .iter()
        .find_map(|message| match message {
            BridgeMessage::Result {
                request: answered,
                result,
                ..
            } => Some((*answered, result)),
            _ => None,
        })
        .expect("a result");
    assert_eq!(result.0, request);
    assert!(result.1.is_ok(), "{:?}", result.1);
    assert_eq!(
        harness.simulator.heos_playback_requests(),
        ["player/set_play_state?pid=1&state=pause"]
    );
}

#[tokio::test]
async fn a_jump_reaches_the_receiver_for_its_own_title_only() {
    let mut harness = Harness::started_online().await;
    harness.simulator.set_heos_queue(&["A", "B"]);
    harness.simulator.inject_line("SINET");
    let playback = |message: &BridgeMessage| match message {
        BridgeMessage::Event {
            event: Event::Changed(Changed::Playback(Some(playback))),
            ..
        } => Some(playback.clone()),
        _ => None,
    };
    harness
        .wait_for(|message| playback(message).is_some_and(|it| it.queue_complete))
        .await;
    harness.simulator.inject_heos_progress(60_000, 200_000);
    harness
        .wait_for(|message| playback(message).is_some_and(|it| it.can_seek))
        .await;
    let snapshot = harness.bridge.snapshot(DEVICE).expect("known device");
    let title = snapshot.state.playback.expect("playback").title_revision;
    for (title, expected) in [
        (title + 1, Err(Error::Superseded)),
        (title, Ok(Delivery::Sent)),
    ] {
        harness.log.clear();
        let request = harness.request();
        let position = Duration::from_secs(120);
        harness
            .bridge
            .seek(DEVICE, request, title, position)
            .expect("accepted");
        harness
            .wait_for(|message| {
                matches!(message, BridgeMessage::Result { result, .. } if *result == expected)
            })
            .await;
    }
    assert_eq!(harness.simulator.seeks(), ["0:02:00"]);
}

#[tokio::test]
async fn device_drop_and_return_updates_state() {
    let mut harness = Harness::started_online().await;
    harness.log.clear();
    harness.simulator.drop_connections();
    harness.wait_for(is_waiting).await;
    harness.wait_for(is_online).await;
    let online = harness.bridge.snapshot(DEVICE).expect("known device");
    assert_eq!(online.connection, ConnectionState::Online);
}

#[tokio::test]
async fn a_command_in_flight_is_answered_with_an_error_when_the_connection_drops() {
    let mut harness = Harness::started_online().await;
    harness.simulator.set_answering(false);
    let request = harness.request();
    harness
        .bridge
        .submit(DEVICE, request, volume_command(-30.0), false)
        .expect("accepted");
    harness.wait_until_sent("MV50").await;
    harness.simulator.drop_connections();
    harness
        .wait_for(|message| matches!(message, BridgeMessage::Result { .. }))
        .await;
    let outcome = harness.log.iter().find_map(|message| match message {
        BridgeMessage::Result {
            request: answered,
            result,
            ..
        } => Some((*answered, result)),
        _ => None,
    });
    let (answered, result) = outcome.expect("a result");
    assert_eq!(answered, request);
    assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
}

#[tokio::test]
async fn shutdown_with_pending_command_finishes() {
    let harness = Harness::started_online().await;
    harness.simulator.set_answering(false);
    let mut pending = PendingRequests::default();
    let request = pending.register(ControlId::Volume(Zone::Main), 0.0);
    harness
        .bridge
        .submit(DEVICE, request, volume_command(-30.0), false)
        .expect("accepted");
    harness.wait_until_sent("MV50").await;
    let started = Instant::now();
    tokio::task::spawn_blocking(move || harness.bridge.shutdown())
        .await
        .expect("shutdown does not panic");
    assert!(started.elapsed() < SHUTDOWN_DEADLINE);
}

#[tokio::test]
async fn submitting_to_an_unknown_device_is_reported() {
    let mut harness = Harness::start().await;
    let request = harness.request();
    let outcome = harness
        .bridge
        .submit("Kitchen", request, volume_command(-30.0), false);
    assert_eq!(outcome, Err(SubmitError::UnknownDevice));
    assert!(harness.bridge.snapshot("Kitchen").is_none());
}

#[tokio::test]
async fn invalid_configuration_runs_without_devices() {
    let device = DeviceConfiguration {
        name: DEVICE.to_owned(),
        host: "192.0.2.1".to_owned(),
        mac: None,
        web_control_url: None,
    };
    let configuration = Configuration {
        devices: vec![device.clone(), device],
    };
    let bridge = Bridge::start(configuration, || {});
    assert!(bridge.snapshot(DEVICE).is_none());
    tokio::task::spawn_blocking(move || bridge.shutdown())
        .await
        .expect("shutdown does not panic");
}

#[tokio::test]
async fn a_burst_of_events_asks_for_a_resync() {
    let mut harness = Harness::started_online().await;
    for index in 0..BURST_LINES {
        let line = if index % 2 == 0 { "MV40" } else { "MV41" };
        harness.simulator.inject_line(line);
    }
    harness
        .wait_for(|message| matches!(message, BridgeMessage::Resync { device } if device == DEVICE))
        .await;
}

#[tokio::test]
async fn dirac_slots_are_read_on_request() {
    let mut harness = Harness::started_online().await;
    harness
        .bridge
        .read_dirac_slots(DEVICE)
        .expect("device known");
    harness
        .wait_for(|message| {
            matches!(
                message,
                BridgeMessage::DiracSlots { result: Ok(slots), .. } if !slots.is_empty()
            )
        })
        .await;
    assert_eq!(
        harness.bridge.read_dirac_slots("Nowhere"),
        Err(SubmitError::UnknownDevice)
    );
}
