//! HEOS playback control against the simulator, on the real clock: commands and events travel
//! over a real loopback HEOS socket. The simulated receiver is HEOS player 1 (X3800H profile);
//! player 2 is the other HEOS device of the network.

use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Error, Event, KnownSource, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile, Source, Startup,
};
use denon_protocol::{
    Changed, HeosPlayback, MediaKind, PlayMode, PlayState, PlaybackCommand, Progress, Repeat,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
const NOW_PLAYING_CHANGED: &str =
    r#"{"heos":{"command":"event/player_now_playing_changed","message":"pid=1"}}"#;
const QUEUE_CHANGED: &str =
    r#"{"heos":{"command":"event/player_queue_changed","message":"pid=1"}}"#;
const FOREIGN_STOP: &str =
    r#"{"heos":{"command":"event/player_state_changed","message":"pid=2&state=stop"}}"#;
/// Longer than the 3 s HEOS reply deadline.
const UNANSWERED: Duration = Duration::from_secs(4);
/// Long enough for a command to be on its way before the test acts.
const IN_FLIGHT: Duration = Duration::from_millis(300);
/// Long enough for an event to have been applied if it wrongly were.
const SETTLE: Duration = Duration::from_millis(500);
const DELAYED_REPLY: Duration = Duration::from_millis(800);
const BURST: usize = 5;
/// More events than the link buffers while it waits for one reply.
const FLOOD: u64 = 2_000;

fn device(receiver: &SimulatedReceiver) -> DeviceConfiguration {
    DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    }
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

fn playback_where(event: &Event, wanted: impl Fn(&HeosPlayback) -> bool) -> bool {
    matches!(event, Event::Changed(Changed::Playback(Some(playback))) if wanted(playback))
}

/// Online with the HEOS source active and the session's first playback state published.
async fn start_playing() -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.mode.is_some())
    })
    .await;
    (receiver, handle, events)
}

#[tokio::test]
async fn playback_state_follows_the_session_start() {
    let (_receiver, handle, _events) = start_playing().await;
    let playback = handle.snapshot().state.playback.expect("playback");
    assert_eq!(playback.state, PlayState::Play);
    assert_eq!(
        playback.mode,
        Some(PlayMode {
            repeat: Repeat::Off,
            shuffle: false
        })
    );
    assert!(playback.queue.is_empty());
}

#[tokio::test]
async fn pause_is_confirmed_by_the_heos_reply() {
    let (receiver, handle, mut events) = start_playing().await;
    assert_eq!(
        handle.control_playback(PlaybackCommand::Pause).await,
        Ok(())
    );
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.state == PlayState::Stop)
    })
    .await;
    assert_eq!(
        receiver.heos_playback_requests(),
        ["player/set_play_state?pid=1&state=pause"]
    );
}

#[tokio::test]
async fn failed_command_carries_the_heos_text() {
    let (receiver, handle, mut events) = start_playing().await;
    receiver.set_heos_media_kind("song");
    receiver.inject_heos_event(NOW_PLAYING_CHANGED);
    wait_for(&mut events, |event| {
        matches!(
            event,
            Event::Changed(Changed::Media(Some(media))) if media.kind == Some(MediaKind::Track)
        )
    })
    .await;
    receiver.fail_heos_command("player/play_next", "Skip limit");
    match handle.control_playback(PlaybackCommand::Next).await {
        Err(Error::DeviceReported(text)) => assert!(text.contains("Skip limit"), "{text}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn next_and_previous_are_refused_for_a_station() {
    let (receiver, handle, _events) = start_playing().await;
    for command in [PlaybackCommand::Next, PlaybackCommand::Previous] {
        assert!(matches!(
            handle.control_playback(command).await,
            Err(Error::Unsupported(_))
        ));
    }
    assert!(receiver.heos_playback_requests().is_empty());
}

/// An event that arrives while a command waits for its reply is applied.
#[tokio::test]
async fn event_during_a_command_is_applied() {
    let (receiver, handle, mut events) = start_playing().await;
    receiver.set_heos_reply_delay(DELAYED_REPLY);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.inject_heos_progress(42_000, 0);
    assert_eq!(command.await.expect("task"), Ok(()));
    wait_for(&mut events, |event| {
        playback_where(event, |playback| {
            playback.progress
                == Some(Progress {
                    position: Duration::from_secs(42),
                    duration: None,
                })
        })
    })
    .await;
}

#[tokio::test]
async fn foreign_player_events_are_ignored() {
    let (receiver, handle, _events) = start_playing().await;
    receiver.inject_heos_event(FOREIGN_STOP);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        handle.snapshot().state.playback.expect("playback").state,
        PlayState::Play
    );
}

#[tokio::test]
async fn queue_is_read_again_after_a_queue_change() {
    let (receiver, _handle, mut events) = start_playing().await;
    receiver.set_heos_queue(&["A", "B", "C"]);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| {
            playback.queue_count == 3 && playback.queue.len() == 3
        })
    })
    .await;
}

/// A queue change announced while the queue is read leads to one more read.
#[tokio::test]
async fn queue_change_during_a_queue_read_reads_again() {
    let (receiver, _handle, mut events) = start_playing().await;
    receiver.set_heos_reply_delay(DELAYED_REPLY);
    receiver.inject_heos_event(QUEUE_CHANGED);
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.set_heos_reply_delay(Duration::ZERO);
    receiver.set_heos_queue(&["A", "B"]);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_count == 2)
    })
    .await;
}

#[tokio::test]
async fn command_without_answer_times_out() {
    let (receiver, handle, _events) = start_playing().await;
    let opened = receiver.heos_connections_opened();
    receiver.set_heos_reply_delay(UNANSWERED);
    assert!(matches!(
        handle.control_playback(PlaybackCommand::Play).await,
        Err(Error::Connection(_))
    ));
    receiver.set_heos_reply_delay(Duration::ZERO);
    let reconnected = async {
        while receiver.heos_connections_opened() == opened {
            tokio::time::sleep(SETTLE).await;
        }
    };
    tokio::time::timeout(DEADLINE, reconnected)
        .await
        .expect("the session reconnects after the timeout");
}

#[tokio::test]
async fn source_leaving_net_ends_a_pending_command() {
    let (receiver, handle, mut events) = start_playing().await;
    receiver.set_heos_reply_delay(UNANSWERED);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.inject_line("SITV");
    assert!(command.await.expect("task").is_err());
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Playback(None))
    })
    .await;
    let state = handle.snapshot().state;
    assert_eq!(state.playback, None);
    assert_eq!(state.media, None);
}

/// The command startup reads no source, so no session exists.
/// Online with the command startup (the CLI's), which reads neither the source nor HEOS.
async fn online_for_commands(receiver: &SimulatedReceiver) -> ReceiverHandle {
    let handle = Receiver::spawn_with_ports_and_startup(
        device(receiver),
        receiver.device_ports(),
        Startup::Commands,
    );
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    handle
}

/// The command startup with the main zone on the HEOS source, still without a session.
async fn online_for_commands_on_heos(receiver: &SimulatedReceiver) -> ReceiverHandle {
    let handle = online_for_commands(receiver).await;
    let mut events = handle.subscribe();
    receiver.inject_line("SINET");
    let network = Some(Source::Known(KnownSource::Network));
    let on_heos = |handle: &ReceiverHandle| handle.snapshot().state.main.source == network;
    while !on_heos(&handle) {
        wait_for(&mut events, |_| true).await;
    }
    handle
}

/// The CLI's one-shot path skipped the station refusal, so `previous` reported
/// success while HEOS did nothing.
#[tokio::test]
async fn next_and_previous_are_refused_for_a_station_without_a_session() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online_for_commands_on_heos(&receiver).await;
    for command in [PlaybackCommand::Next, PlaybackCommand::Previous] {
        assert!(matches!(
            handle.control_playback(command).await,
            Err(Error::Unsupported(_))
        ));
    }
    assert!(receiver.heos_playback_requests().is_empty());
}

/// The command startup is one-shot: knowing the source (the playback gate reads it) must not
/// start a HEOS session, or every CLI playback command would open a second connection and read
/// the whole playback state for nothing.
#[tokio::test]
async fn command_startup_opens_no_heos_session() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let _handle = online_for_commands_on_heos(&receiver).await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(receiver.heos_connections_opened(), 0);
}

/// The station check before a skip resolved the music source names
/// too, so a slow or broken source list failed the skip; only the media kind is needed.
#[tokio::test]
async fn a_skip_reads_only_the_media_kind() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_media_kind("song");
    receiver.set_heos_queue(&["A", "B"]);
    let handle = online_for_commands_on_heos(&receiver).await;
    assert_eq!(handle.control_playback(PlaybackCommand::Next).await, Ok(()));
    assert_eq!(receiver.heos_command_count("browse/get_music_sources"), 0);
}

/// HEOS describes the streaming module, not what the receiver plays, so no
/// playback command goes out while the main zone plays another source (here the TV input).
#[tokio::test]
async fn playback_is_refused_while_the_main_zone_plays_another_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online_for_commands(&receiver).await;
    assert!(matches!(
        handle.control_playback(PlaybackCommand::Play).await,
        Err(Error::Unsupported(_))
    ));
    assert_eq!(receiver.heos_connections_opened(), 0);
}

#[tokio::test]
async fn playback_without_session_uses_a_one_shot_link() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online_for_commands_on_heos(&receiver).await;
    assert_eq!(receiver.heos_connections_opened(), 0);
    assert_eq!(handle.control_playback(PlaybackCommand::Play).await, Ok(()));
    assert_eq!(receiver.heos_connections_opened(), 1);
    assert_eq!(
        receiver.heos_playback_requests(),
        ["player/set_play_state?pid=1&state=play"]
    );
}

/// A new title must not show the old title's position.
#[tokio::test]
async fn title_change_clears_the_old_progress() {
    let (receiver, _handle, mut events) = start_playing().await;
    receiver.inject_heos_progress(238_000, 245_000);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.progress.is_some())
    })
    .await;
    receiver.set_now_playing_song("NEXT_SONG");
    receiver.inject_heos_event(NOW_PLAYING_CHANGED);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.progress.is_none())
    })
    .await;
}

/// A burst of the same event while a reply is awaited reads once.
#[tokio::test]
async fn identical_events_during_a_reply_cause_one_read() {
    let (receiver, handle, _events) = start_playing().await;
    let reads_before = receiver.heos_command_count("player/get_queue");
    receiver.set_heos_reply_delay(DELAYED_REPLY);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    for _ in 0..BURST {
        receiver.inject_heos_event(QUEUE_CHANGED);
    }
    assert_eq!(command.await.expect("task"), Ok(()));
    receiver.set_heos_reply_delay(Duration::ZERO);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        receiver.heos_command_count("player/get_queue"),
        reads_before + 1
    );
}

/// A peer that floods events while a reply is awaited ends the session
/// instead of growing the buffer.
#[tokio::test]
async fn event_flood_during_a_reply_ends_the_session() {
    let (receiver, handle, _events) = start_playing().await;
    let opened = receiver.heos_connections_opened();
    receiver.set_heos_reply_delay(DELAYED_REPLY);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    for position in 0..FLOOD {
        receiver.inject_heos_progress(position, 0);
    }
    assert!(command.await.expect("task").is_err());
    receiver.set_heos_reply_delay(Duration::ZERO);
    let reconnected = async {
        while receiver.heos_connections_opened() == opened {
            tokio::time::sleep(SETTLE).await;
        }
    };
    tokio::time::timeout(DEADLINE, reconnected)
        .await
        .expect("the session reconnects after the flood");
}

/// A source that refuses the playback reads keeps its now playing.
#[tokio::test]
async fn refused_playback_reads_keep_now_playing() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.fail_heos_command("player/get_queue", "Not supported");
    receiver.fail_heos_command("player/get_play_mode", "Not supported");
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| {
            playback.mode.is_none() && playback.queue.is_empty()
        })
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(receiver.heos_connections_opened(), 1);
    assert!(handle.snapshot().state.media.is_some());
}

fn state_event(state: &str) -> String {
    format!(
        r#"{{"heos":{{"command":"event/player_state_changed","message":"pid=1&state={state}"}}}}"#
    )
}

/// Only a repeat of the last waiting event is dropped, so the order of
/// different events survives.
#[tokio::test]
async fn equal_events_apart_keep_their_order() {
    let (receiver, handle, mut events) = start_playing().await;
    receiver.set_heos_reply_delay(DELAYED_REPLY);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move {
            handle
                .control_playback(PlaybackCommand::SetShuffle(true))
                .await
        }
    });
    // Shuffle answers with no state event of its own that could hide a lost one.
    tokio::time::sleep(IN_FLIGHT).await;
    for state in ["play", "pause", "play"] {
        receiver.inject_heos_event(&state_event(state));
    }
    assert_eq!(command.await.expect("task"), Ok(()));
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.state == PlayState::Pause)
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        handle.snapshot().state.playback.expect("playback").state,
        PlayState::Play
    );
}

/// HEOS refusing now playing leaves the title unknown, not the session.
#[tokio::test]
async fn refused_now_playing_keeps_the_session() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.fail_heos_command("player/get_now_playing_media", "Not playing");
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.mode.is_some())
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    assert_eq!(receiver.heos_connections_opened(), 1);
    assert_eq!(handle.snapshot().state.media, None);
}

/// A refused re-read keeps the queue already known.
#[tokio::test]
async fn refused_queue_reread_keeps_the_known_queue() {
    let (receiver, handle, mut events) = start_playing().await;
    receiver.set_heos_queue(&["A", "B"]);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_count == 2)
    })
    .await;
    receiver.fail_heos_command("player/get_queue", "Busy");
    receiver.inject_heos_event(QUEUE_CHANGED);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(
        handle
            .snapshot()
            .state
            .playback
            .expect("playback")
            .queue_count,
        2
    );
}

/// A mode change while the mode is unknown reads the mode again.
#[tokio::test]
async fn mode_change_recovers_a_refused_initial_mode_read() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.fail_heos_command("player/get_play_mode", "Busy");
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.mode.is_none())
    })
    .await;
    assert_eq!(
        handle
            .control_playback(PlaybackCommand::SetRepeat(Repeat::All))
            .await,
        Ok(())
    );
    wait_for(&mut events, |event| {
        playback_where(event, |playback| {
            playback.mode
                == Some(PlayMode {
                    repeat: Repeat::All,
                    shuffle: false,
                })
        })
    })
    .await;
}
