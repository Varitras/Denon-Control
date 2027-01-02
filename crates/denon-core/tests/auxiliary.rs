//! Auxiliary reads (Web Control `/ajax`, Dirac, AppCommand, HEOS) against the simulator, on
//! the real clock: they run over real loopback HTTP, TLS and HEOS sockets.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use denon_core::{
    Confirmation, ConnectionState, DeviceConfiguration, Error, Event, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile,
};
use denon_protocol::{
    Changed, ChannelCell, ChannelPresence, Command, NowPlaying, OverviewArea, SoundDetailKind,
    SpeakerMap, Zone,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;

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
const INFO_AREA: &str = "info";
const INFO_TYPE: &str = "2";
const INFO_PAGE: &str =
    include_str!("../../denon-protocol/tests/fixtures/http/ajax_info_2_x3800h.xml");
/// The recorded page reports the centre speaker as 0 (not shown) in `ActiveSpeaker`.
const CENTRE_SPEAKER_OFF: &str = r#"<Speaker index="2">0</Speaker><Speaker index="3">2</Speaker>"#;
const CENTRE_SPEAKER_ON: &str = r#"<Speaker index="2">2</Speaker><Speaker index="3">2</Speaker>"#;
const CENTRE_LABEL: &str = "C";
const FRONT_LEFT_LABEL: &str = "FL";
/// The `3` was never seen, so the page is read in place of the digits.
const UNREADABLE_ACTIVE_SPEAKERS: &str = "22022200000000000000000000000003";
/// Differs from every `OPINFASP` value of the fixtures, so the state model reports a change.
const CHANGED_ACTIVE_SPEAKERS: &str = "OPINFASP 22222200000000000000000000000003";
/// Like `CHANGED_ACTIVE_SPEAKERS`, with digits that can be read: the centre plays.
const CENTRE_PLAYS: &str = "OPINFASP 22222200000000000000000000000000";
const CHANGED_INPUT_CHANNELS: &str = "OPINFINS 22000000000000000000";
/// Three different signal changes in a row; each differs from the line before.
const SIGNAL_CHANGES: [&str; 3] = [
    CHANGED_ACTIVE_SPEAKERS,
    CHANGED_INPUT_CHANNELS,
    "OPINFASP 22000000000000000000000000000003",
];
const MALFORMED_INFO_PAGE: &str = "<Audio><Volume>550</Volume></Audio>";
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// Over the time limit of an ordinary Web Control read, and what the speaker overview took on
/// the X3800H (4.8 s, 2026-12-15).
const SLOW_PAGE: Duration = Duration::from_millis(4800);
const SPEAKERS_WITH_DIRAC_FILTERS: Duration = Duration::from_millis(11_900);

fn device(receiver: &SimulatedReceiver, web_control_url: Option<String>) -> DeviceConfiguration {
    DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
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

/// Like `start_online`, for what happens when the digits tell no speaker map.
async fn start_online_with_unreadable_digits(
    profile: SimulatorProfile,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(profile).await;
    receiver.change_in_setup_menu("OPINFASP", UNREADABLE_ACTIVE_SPEAKERS);
    let handle = Receiver::spawn_with_ports(device(&receiver, None), receiver.device_ports());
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

/// The queue cannot be relied on from the end of a session until the next one has read it.
async fn wait_for_next_session(events: &mut broadcast::Receiver<Event>) {
    wait_for_queue(events, true).await;
    wait_for_queue(events, false).await;
}

async fn wait_for_queue(events: &mut broadcast::Receiver<Event>, stale: bool) {
    wait_for(events, |event| {
        matches!(event, Event::Changed(Changed::Playback(Some(playback)))
            if playback.queue_stale == stale && playback.queue_complete)
    })
    .await;
}

#[tokio::test]
async fn heos_session_reopens_while_the_source_stays_heos() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;

    wait_for_queue(&mut events, false).await;

    receiver.inject_heos_event(MALFORMED_HEOS_LINE);
    wait_for_next_session(&mut events).await;
    receiver.drop_heos_connections();
    wait_for_next_session(&mut events).await;
    assert!(receiver.heos_connections_opened() >= 3);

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
async fn now_playing_names_its_music_source() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| is_media_song(event, FIXTURE_SONG)).await;
    let playing = handle
        .read_now_playing()
        .await
        .expect("now playing")
        .expect("something plays");
    assert_eq!(playing.source_id, Some(3));
    assert_eq!(playing.source_name.as_deref(), Some("TuneIn"));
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

/// An AVC-X3800H answered HTTP 200 with the body `null` while its other Dirac answers were
/// normal (2026-12-15).
#[tokio::test]
async fn a_null_dirac_slot_list_is_not_a_damaged_answer() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    receiver.replace_dirac_slots("null".to_owned());
    let result = handle.read_dirac_slots().await;
    assert_eq!(result, Err(Error::DiracSlotsMissing));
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

/// The receiver refuses more than five commands in one body (device check 2026-10-24); a read
/// of more names is split, and the answers keep the order of the names.
#[tokio::test]
async fn app_command_read_of_six_names_is_split() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let names = [
        "GetAllZonePowerStatus",
        "GetAllZoneVolume",
        "GetSourceRename",
        "GetAllZonePowerStatus",
        "GetAllZoneVolume",
        "GetSourceRename",
    ];
    let elements = handle
        .read_app_command(&names)
        .await
        .expect("AppCommand read");
    assert_eq!(elements.len(), names.len(), "{elements:?}");
}

/// Alternating values, so each command is sent and the queue stays busy for a while.
fn queue_mute_toggles(handle: &ReceiverHandle) -> Vec<JoinHandle<Result<Confirmation, Error>>> {
    (0..QUEUED_COMMANDS)
        .map(|index| {
            let handle = handle.clone();
            let command = Command::Mute {
                zone: Zone::Main,
                muted: index % 2 == 0,
            };
            tokio::spawn(async move { handle.send(command).await })
        })
        .collect()
}

#[tokio::test]
async fn auxiliary_reads_wait_for_queued_commands() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let senders = queue_mute_toggles(&handle);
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

async fn wait_for_speaker_map(events: &mut broadcast::Receiver<Event>) -> SpeakerMap {
    let event = wait_for(events, |event| {
        matches!(event, Event::Changed(Changed::SpeakerMap(_)))
    })
    .await;
    let Event::Changed(Changed::SpeakerMap(map)) = event else {
        unreachable!("filtered above");
    };
    map
}

async fn wait_for_info_reads(receiver: &SimulatedReceiver, count: usize) {
    let reached = async {
        while receiver.ajax_reads(INFO_AREA, INFO_TYPE) < count {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    };
    tokio::time::timeout(DEADLINE, reached)
        .await
        .expect("info page read before the deadline");
}

fn is_active(cells: &[ChannelCell], label: &str) -> bool {
    cells
        .iter()
        .any(|cell| cell.label == label && cell.presence == ChannelPresence::Active)
}

/// Telnet is the main source; the page took seconds on a busy receiver.
#[tokio::test]
async fn the_speaker_map_follows_the_digits_without_the_web() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    let initial = wait_for_speaker_map(&mut events).await;
    assert!(is_active(&initial.active_speakers, FRONT_LEFT_LABEL));
    assert!(!is_active(&initial.active_speakers, CENTRE_LABEL));
    receiver.inject_line(CENTRE_PLAYS);
    let changed = wait_for_speaker_map(&mut events).await;
    assert!(is_active(&changed.active_speakers, CENTRE_LABEL));
    tokio::time::sleep(SETTLE).await;
    assert_eq!(handle.snapshot().state.speaker_map, Some(changed));
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 0);
}

/// It has no info page.
#[tokio::test]
async fn the_older_receiver_has_a_speaker_map_too() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3600h, None).await;
    let map = wait_for_speaker_map(&mut events).await;
    assert!(is_active(&map.active_speakers, FRONT_LEFT_LABEL), "{map:?}");
    assert!(!handle.snapshot().speaker_map_expected);
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 0);
}

#[tokio::test]
async fn unreadable_digits_still_refresh_the_speaker_map_from_the_page() {
    let (receiver, handle, mut events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3800h).await;
    let initial = wait_for_speaker_map(&mut events).await;
    assert!(!is_active(&initial.active_speakers, CENTRE_LABEL));
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 1);

    let centre_on = INFO_PAGE.replace(CENTRE_SPEAKER_OFF, CENTRE_SPEAKER_ON);
    assert_ne!(centre_on, INFO_PAGE, "fixture no longer has the centre off");
    receiver.replace_ajax_page(INFO_AREA, INFO_TYPE, centre_on);
    receiver.inject_line(CHANGED_ACTIVE_SPEAKERS);
    let refreshed = wait_for_speaker_map(&mut events).await;
    assert!(
        is_active(&refreshed.active_speakers, CENTRE_LABEL),
        "{refreshed:?}"
    );
    assert_eq!(handle.snapshot().state.speaker_map, Some(refreshed));

    receiver.inject_line(CHANGED_ACTIVE_SPEAKERS);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        receiver.ajax_reads(INFO_AREA, INFO_TYPE),
        2,
        "one read per change, none for a repeated value"
    );
}

#[tokio::test]
async fn missing_speaker_map_page_is_not_read_again_until_reconnect() {
    let (receiver, handle, mut events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3600h).await;
    wait_for_info_reads(&receiver, 1).await;
    receiver.inject_line(CHANGED_ACTIVE_SPEAKERS);
    receiver.inject_line(CHANGED_INPUT_CHANNELS);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 1);
    assert_eq!(handle.snapshot().state.speaker_map, None);

    receiver.drop_connections();
    wait_for(&mut events, |event| {
        matches!(event, Event::Connection(ConnectionState::Waiting { .. }))
    })
    .await;
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    wait_for_info_reads(&receiver, 2).await;
}

#[tokio::test]
async fn speaker_map_cleared_on_resync() {
    let (receiver, handle, mut events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3800h).await;
    wait_for_speaker_map(&mut events).await;
    receiver.replace_ajax_page(INFO_AREA, INFO_TYPE, MALFORMED_INFO_PAGE.to_owned());
    receiver.drop_connections();
    wait_for(&mut events, |event| {
        matches!(event, Event::Connection(ConnectionState::Waiting { .. }))
    })
    .await;
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    wait_for_info_reads(&receiver, 2).await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(handle.snapshot().state.speaker_map, None);
}

#[tokio::test]
async fn failed_speaker_map_read_keeps_previous_map() {
    let (receiver, handle, mut events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3800h).await;
    let initial = wait_for_speaker_map(&mut events).await;
    receiver.replace_ajax_page(INFO_AREA, INFO_TYPE, MALFORMED_INFO_PAGE.to_owned());
    receiver.inject_line(CHANGED_INPUT_CHANNELS);
    wait_for_info_reads(&receiver, 2).await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(handle.snapshot().state.speaker_map, Some(initial));
}

#[tokio::test]
async fn signal_changes_during_a_read_cause_one_follow_up_read() {
    let (receiver, handle, mut events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3800h).await;
    wait_for_speaker_map(&mut events).await;
    // Queued commands hold the refresh back, so every change below arrives during one read.
    let senders = queue_mute_toggles(&handle);
    tokio::time::sleep(ENQUEUE_SETTLE).await;
    for line in SIGNAL_CHANGES {
        receiver.inject_line(line);
    }
    for sender in senders {
        let _ = sender.await.expect("sender task");
    }
    wait_for_info_reads(&receiver, 3).await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        receiver.ajax_reads(INFO_AREA, INFO_TYPE),
        3,
        "after synchronisation: the read for the first change and one follow-up"
    );
}

#[tokio::test]
async fn speaker_map_read_on_demand() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let map = handle.read_speaker_map().await.expect("info page read");
    assert!(is_active(&map.input_signal, FRONT_LEFT_LABEL), "{map:?}");
}

#[test]
fn no_code_requests_tuner_endpoint() {
    let workspace =
        Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"))
            .join("../..");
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

/// An application keeps room for the grids from the start and learns when no map will come.
#[tokio::test]
async fn the_speaker_map_is_expected_until_its_first_read_ends() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = Receiver::spawn_with_ports(device(&receiver, None), receiver.device_ports());
    let mut events = handle.subscribe();
    assert!(handle.snapshot().speaker_map_expected);
    wait_for_speaker_map(&mut events).await;
    assert!(!handle.snapshot().speaker_map_expected);
}

#[tokio::test]
async fn a_model_without_a_speaker_map_stops_expecting_one() {
    let (receiver, handle, _events) =
        start_online_with_unreadable_digits(SimulatorProfile::X3600h).await;
    wait_for_info_reads(&receiver, 1).await;
    let settled = async {
        while handle.snapshot().speaker_map_expected {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    };
    tokio::time::timeout(DEADLINE, settled)
        .await
        .expect("no longer expected before the deadline");
}

/// Applications re-read the snapshot only after change events, so the end of an unanswered
/// read has to arrive as one.
#[tokio::test]
async fn the_end_of_a_read_without_a_map_is_announced() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3600h).await;
    receiver.change_in_setup_menu("OPINFASP", UNREADABLE_ACTIVE_SPEAKERS);
    let handle = Receiver::spawn_with_ports(device(&receiver, None), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::SpeakerMapExpected(false)
    })
    .await;
}

/// After a reconnect the map is read anew, so applications wait for it again.
#[tokio::test]
async fn the_speaker_map_is_expected_again_after_a_reconnect() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3600h, None).await;
    // The first read must have ended: one cut off by the disconnect would leave the flag set.
    wait_for(&mut events, |event| {
        *event == Event::SpeakerMapExpected(false)
    })
    .await;
    receiver.drop_connections();
    wait_for(&mut events, |event| {
        matches!(event, Event::Connection(ConnectionState::Waiting { .. }))
    })
    .await;
    wait_for(&mut events, |event| {
        *event == Event::SpeakerMapExpected(false)
    })
    .await;
}

async fn wait_until_nothing_is_expected(handle: &ReceiverHandle) {
    let settled = async {
        while handle.snapshot().details_expected {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    };
    tokio::time::timeout(DEADLINE, settled)
        .await
        .expect("nothing expected any more before the deadline");
}

fn knows_the_dialogue_enhancer(handle: &ReceiverHandle) -> bool {
    let details = handle.snapshot().state.audio.sound_details;
    details.contains_key(&SoundDetailKind::DialogueEnhancer)
}

/// Until then an application must not say that the model lacks what it has not told.
#[tokio::test]
async fn details_are_expected_until_the_reads_after_going_online_have_ended() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h, None).await;
    assert!(handle.snapshot().details_expected);
    assert!(!knows_the_dialogue_enhancer(&handle));
    wait_until_nothing_is_expected(&handle).await;
    assert!(knows_the_dialogue_enhancer(&handle));
    receiver.drop_connections();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Synchronising)
    })
    .await;
    assert!(handle.snapshot().details_expected, "asked anew");
    wait_until_nothing_is_expected(&handle).await;
}

#[tokio::test]
async fn a_question_without_an_answer_ends_the_wait_for_details_too() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["PSDEH ?"]);
    let handle = Receiver::spawn_with_ports(device(&receiver, None), receiver.device_ports());
    wait_until_nothing_is_expected(&handle).await;
    assert!(!knows_the_dialogue_enhancer(&handle));
}

/// What only some models have is not asked for before the model is known.
#[tokio::test]
async fn details_stay_expected_while_the_model_is_unknown() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let handle = Receiver::spawn_with_ports(device(&receiver, None), receiver.device_ports());
    let settled = async {
        while !knows_the_dialogue_enhancer(&handle) {
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    };
    tokio::time::timeout(DEADLINE, settled).await.unwrap();
    assert!(handle.snapshot().details_expected);
    receiver.set_http_available(true);
    wait_until_nothing_is_expected(&handle).await;
    assert!(handle.snapshot().capabilities.is_some());
}

fn overview_reads(receiver: &SimulatedReceiver, area: OverviewArea) -> usize {
    let (name, kind) = area.page();
    receiver.ajax_reads(name, &kind.to_string())
}

#[tokio::test]
async fn every_overview_page_is_read_once_and_only_when_asked() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    tokio::time::sleep(SETTLE).await;
    for area in OverviewArea::ALL {
        assert_eq!(overview_reads(&receiver, area), 0, "{area:?} at connect");
    }
    for area in OverviewArea::ALL {
        let page = handle.read_overview(area).await.expect("overview page");
        assert!(!page.groups.is_empty(), "{area:?}");
        assert_eq!(overview_reads(&receiver, area), 1, "{area:?}");
    }
}

/// With the filters of two Dirac slots and one the receiver took 11.9 s for its speaker overview
/// (measured 2026-12-16), so it never showed.
#[tokio::test]
async fn the_slow_speaker_overview_is_waited_for() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let (name, kind) = OverviewArea::Speakers.page();
    receiver.delay_ajax_page(name, &kind.to_string(), SPEAKERS_WITH_DIRAC_FILTERS);
    let page = handle.read_overview(OverviewArea::Speakers).await;
    assert!(page.is_ok(), "{page:?}");
}

#[tokio::test]
async fn other_overview_pages_keep_the_ordinary_time_limit() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let (name, kind) = OverviewArea::Audio.page();
    receiver.delay_ajax_page(name, &kind.to_string(), SLOW_PAGE);
    let page = handle.read_overview(OverviewArea::Audio).await;
    assert!(matches!(page, Err(Error::Connection(_))), "{page:?}");
}

/// Not even asked: pages the older Web Control does not know hung its web server (X3600H).
#[tokio::test]
async fn a_model_without_the_overview_is_unsupported() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3600h, None).await;
    let page = handle.read_overview(OverviewArea::Audio).await;
    assert!(matches!(page, Err(Error::Unsupported(_))), "{page:?}");
    assert_eq!(overview_reads(&receiver, OverviewArea::Audio), 0);
}

#[tokio::test]
async fn a_damaged_overview_page_fails_without_its_content() {
    const VALUE: &str = "ACCOUNT_REDACTED";
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h, None).await;
    let (name, kind) = OverviewArea::Account.page();
    let damaged = format!("<Print><HEOS layer1=\"HEOS\"><Param name=\"&{VALUE};\">{VALUE}</Param>");
    receiver.replace_ajax_page(name, &kind.to_string(), damaged);
    let page = handle.read_overview(OverviewArea::Account).await;
    let Err(error @ Error::Malformed(_)) = page else {
        panic!("expected a malformed page, got {page:?}");
    };
    assert!(!format!("{error} {error:?}").contains(VALUE), "{error}");
}
