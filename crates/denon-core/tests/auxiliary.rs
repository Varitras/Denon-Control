//! Auxiliary reads (Web Control `/ajax`, Dirac, AppCommand, HEOS) against the simulator, on
//! the real clock: they run over real loopback HTTP, TLS and HEOS sockets.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Error, Event, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile,
};
use denon_protocol::{Changed, Command, NowPlaying, Zone};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
/// Long enough for the actor to have opened a HEOS connection if it wrongly would.
const SETTLE: Duration = Duration::from_millis(500);
/// The simulated receiver is HEOS player 1 in the X3800H profile.
const NOW_PLAYING_CHANGED: &str =
    r#"{"heos":{"command":"event/player_now_playing_changed","message":"pid=1"}}"#;
const FIXTURE_SONG: &str = "SONG_TITLE";
const MALFORMED_HEOS_LINE: &str = "not a HEOS message";
const CHANGED_SONG: &str = "OTHER_SONG";
/// Enough paced commands that the queue stays non-empty for several hundred milliseconds.
const QUEUED_COMMANDS: usize = 5;
/// Lets the actor take the spawned commands into its queue before the read starts.
const ENQUEUE_SETTLE: Duration = Duration::from_millis(20);
const MUTE_PREFIX: &str = "MU";
const TUNER_ENDPOINT: &str = "formiPhoneAppTuner";
/// The encoder lists the endpoint among the fragments it refuses to send.
const ENCODER_FORBIDDEN_LIST: &str = "crates/denon-protocol/src/telnet/encode.rs";
const GUARD_FILE: &str = "crates/denon-core/tests/auxiliary.rs";
const SKIPPED_DIRECTORIES: &[&str] = &["target", ".git"];

fn device(receiver: &SimulatedReceiver, web_control_url: Option<String>) -> DeviceConfiguration {
    DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        web_control_url,
    }
}

async fn start_online(
    profile: SimulatorProfile,
    web_control_url: Option<String>,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(profile).await;
    let handle =
        Receiver::spawn_with_ports(device(&receiver, web_control_url), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    (receiver, handle, events)
}

async fn wait_for(
    events: &mut broadcast::Receiver<Event>,
    wanted: impl Fn(&Event) -> bool,
) -> Event {
    let search = async {
        loop {
            match events.recv().await {
                Ok(event) if wanted(&event) => return event,
                Ok(_) | Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => panic!("event channel closed"),
            }
        }
    };
    tokio::time::timeout(DEADLINE, search)
        .await
        .expect("event before the deadline")
}

fn is_media_song(event: &Event, song: &str) -> bool {
    matches!(
        event,
        Event::Changed(Changed::Media(Some(NowPlaying { song: Some(playing), .. }))) if playing == song
    )
}

#[tokio::test]
async fn heos_events_only_while_heos_source_active() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(receiver.heos_connections(), 0, "TV is not a HEOS source");

    receiver.inject_line("SINET");
    tokio::time::timeout(DEADLINE, receiver.wait_for_heos_connections(1))
        .await
        .expect("HEOS connection opened for the HEOS source");
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;

    receiver.set_now_playing_song(CHANGED_SONG);
    receiver.inject_heos_event(NOW_PLAYING_CHANGED);
    wait_for(&mut events, |event| is_media_song(event, CHANGED_SONG)).await;

    receiver.inject_line("SITV");
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Media(None))
    })
    .await;
    tokio::time::timeout(DEADLINE, receiver.wait_for_heos_connections(0))
        .await
        .expect("HEOS connection closed when the source changed away");
    assert_eq!(handle.snapshot().state.media, None);
}

#[tokio::test]
async fn heos_session_reopens_while_the_source_stays_heos() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;

    receiver.inject_heos_event(MALFORMED_HEOS_LINE);
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Media(None))
    })
    .await;
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;

    receiver.drop_heos_connections();
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Media(None))
    })
    .await;
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;

    receiver.set_now_playing_song(CHANGED_SONG);
    receiver.inject_heos_event(NOW_PLAYING_CHANGED);
    wait_for(&mut events, |event| is_media_song(event, CHANGED_SONG)).await;
    assert_eq!(
        handle
            .snapshot()
            .state
            .media
            .and_then(|media| media.song)
            .as_deref(),
        Some(CHANGED_SONG)
    );
}

#[tokio::test]
async fn now_playing_read_reuses_the_live_heos_session() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;
    let opened = receiver.heos_connections_opened();
    let playing = handle
        .read_now_playing()
        .await
        .expect("now playing")
        .expect("something plays");
    assert_eq!(playing.song.as_deref(), Some(FIXTURE_SONG));
    assert_eq!(
        receiver.heos_connections_opened(),
        opened,
        "a second HEOS connection was opened"
    );
}

#[tokio::test]
async fn detects_web_control_on_11080() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let setup = handle.read_setup("globals", 12).await.expect("ajax read");
    assert_eq!(setup.name, "listGlobals");
}

#[tokio::test]
async fn falls_back_to_10443() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3600h, None).await;
    let setup = handle
        .read_setup("globals", 12)
        .await
        .expect("ajax read over TLS");
    assert_eq!(setup.name, "listGlobals");
}

#[tokio::test]
async fn self_signed_accepted_only_for_configured_host() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3600h).await;
    let port = receiver.web_control_tls_address().port();

    let same_host = format!("https://127.0.0.1:{port}");
    let (_same, handle, _events) = start_online(SimulatorProfile::X3600h, Some(same_host)).await;
    // The configured URL points at the first simulator; both serve the same fixtures.
    handle
        .read_setup("globals", 12)
        .await
        .expect("self-signed certificate of the configured host is accepted");

    let other_name = format!("https://localhost:{port}");
    let (_other, handle, _events) = start_online(SimulatorProfile::X3600h, Some(other_name)).await;
    let refused = handle.read_setup("globals", 12).await;
    let Err(Error::Connection(reason)) = &refused else {
        panic!("expected a certificate failure, got {refused:?}");
    };
    assert!(reason.contains("certificate"), "{reason}");
}

#[tokio::test]
async fn dirac_read_refused_without_dirac() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3600h, None).await;
    let refused = handle.read_dirac_slots().await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");

    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let slots = handle.read_dirac_slots().await.expect("Dirac model");
    assert!(!slots.is_empty());
}

#[tokio::test]
async fn app_command_uses_multiline_body() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let elements = handle
        .read_app_command(&["GetAllZonePowerStatus", "GetAllZoneVolume"])
        .await
        .expect("AppCommand read");
    // The simulator answers a single-line body with an empty `<rx>`, i.e. no elements.
    assert_eq!(elements.len(), 2, "{elements:?}");
}

#[tokio::test]
async fn auxiliary_reads_wait_for_queued_commands() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let senders: Vec<_> = (0..QUEUED_COMMANDS)
        .map(|index| {
            let handle = handle.clone();
            let command = Command::Mute {
                zone: Zone::Main,
                muted: index % 2 == 0,
            };
            tokio::spawn(async move { handle.send(command).await })
        })
        .collect();
    tokio::time::sleep(ENQUEUE_SETTLE).await;
    handle
        .read_app_command(&["GetAllZoneVolume"])
        .await
        .expect("AppCommand read");
    let read_done = tokio::time::Instant::now();
    for sender in senders {
        // Only the order matters here, not whether each toggle was confirmed.
        let _ = sender.await.expect("sender task");
    }
    let last_command = receiver
        .sent_lines()
        .into_iter()
        .filter(|(_, line)| line.starts_with(MUTE_PREFIX))
        .map(|(arrived, _)| arrived)
        .max()
        .expect("mute commands sent");
    assert!(
        read_done > last_command,
        "the read finished before the last queued command was sent"
    );
}

#[tokio::test]
async fn now_playing_is_read_only_for_a_heos_source() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    assert_eq!(handle.read_now_playing().await, Ok(None));
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ZoneSource { .. }))
    })
    .await;
    let playing = handle
        .read_now_playing()
        .await
        .expect("HEOS read")
        .expect("something plays");
    assert_eq!(playing.song.as_deref(), Some(FIXTURE_SONG));
}

#[test]
fn no_code_requests_tuner_endpoint() {
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let allowed = [ENCODER_FORBIDDEN_LIST, GUARD_FILE].map(|file| workspace.join(file));
    let mut offenders = Vec::new();
    for file in rust_files(&workspace) {
        let text = fs::read_to_string(&file).expect("readable source file");
        let is_allowed = allowed.iter().any(|path| same_file(path, &file));
        if text.contains(TUNER_ENDPOINT) && !is_allowed {
            offenders.push(file);
        }
    }
    assert!(
        offenders.is_empty(),
        "{TUNER_ENDPOINT} takes port 8080 down for about a minute; found in {offenders:?}"
    );
}

fn rust_files(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory)
        .expect("readable directory")
        .flatten()
    {
        let path = entry.path();
        let name = entry.file_name();
        let skipped = SKIPPED_DIRECTORIES
            .iter()
            .any(|directory| name == *directory);
        let is_rust = path.extension().is_some_and(|extension| extension == "rs");
        if path.is_dir() && !skipped {
            files.extend(rust_files(&path));
        } else if is_rust {
            files.push(path);
        }
    }
    files
}

fn same_file(first: &Path, second: &Path) -> bool {
    match (first.canonicalize(), second.canonicalize()) {
        (Ok(first), Ok(second)) => first == second,
        _ => false,
    }
}
