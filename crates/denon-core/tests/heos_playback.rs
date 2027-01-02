//! HEOS playback control against the simulator, on the real clock: commands and events travel
//! over a real loopback HEOS socket. The simulated receiver is HEOS player 1 (X3800H profile);
//! player 2 is the other HEOS device of the network.

use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Error, Event, KnownSource, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile, Source, Startup,
};
use denon_protocol::{
    Changed, HeosPlayback, MediaKind, PlayMode, PlayState, PlaybackCommand, Progress, QueueCommand,
    Repeat,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
const NOW_PLAYING_CHANGED: &str =
    r#"{"heos":{"command":"event/player_now_playing_changed","message":"pid=1"}}"#;
const FOREIGN_PLAYBACK_ERROR: &str = r#"{"heos":{"command":"event/player_playback_error","message":"pid=2&error=Could Not Download"}}"#;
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
/// The same reason counts once within this time.
const SAME_FAILURE: Duration = Duration::from_secs(10);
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

/// Online with the HEOS source active, the playback state and the queue read.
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
        playback_where(event, |playback| {
            playback.mode.is_some() && playback.queue_revision > 0
        })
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
        Err(Error::HeosConnection(_))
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

/// Online with the command startup (the CLI's), which reads neither the source nor HEOS and
/// never opens a HEOS session.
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

/// HEOS refusing now playing leaves the title unknown until it is read with the queue, and the
/// session running.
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
    assert!(handle.snapshot().state.media.is_some());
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

fn songs(playback: &HeosPlayback) -> Vec<String> {
    playback
        .queue
        .iter()
        .map(|entry| entry.song.clone().unwrap_or_default())
        .collect()
}

fn numbered_songs(count: usize) -> Vec<String> {
    (1..=count).map(|index| format!("S{index}")).collect()
}

/// Playing with a queue of `count` songs `S1`..; returns once the first page is shown.
async fn playing_queue(
    count: usize,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let (receiver, handle, mut events) = start_playing().await;
    let names = numbered_songs(count);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    receiver.set_heos_queue(&names);
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_count == count)
    })
    .await;
    (receiver, handle, events)
}

/// The first published playback whose queue revision reached `revision`.
async fn published(events: &mut broadcast::Receiver<Event>, revision: u64) -> HeosPlayback {
    let event = wait_for(events, |event| {
        playback_where(event, |playback| playback.queue_revision >= revision)
    })
    .await;
    let Event::Changed(Changed::Playback(Some(playback))) = event else {
        unreachable!("matched a playback change");
    };
    playback
}

/// HEOS changes the queue only shortly after its reply (measured 19-56 ms); a read right
/// after the reply would publish the old order under the new revision.
#[tokio::test]
async fn a_queue_edit_is_read_after_the_device_announces_it() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    receiver.set_heos_queue_edits_after_reply(true);
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    let playback = published(&mut events, revision).await;
    assert_eq!(songs(&playback), ["S2", "S3", "S4"]);
}

#[tokio::test]
async fn a_missing_queue_event_still_rereads_after_the_deadline() {
    let (receiver, handle, mut events) = playing_queue(3).await;
    receiver.set_heos_queue_events(false);
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    assert_eq!(songs(&published(&mut events, revision).await), ["S2", "S3"]);
}

#[tokio::test]
async fn a_queue_command_waits_past_command_under_process() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    let revision = handle
        .control_queue(QueueCommand::Move { queue_id: 4, to: 1 }, None)
        .await
        .expect("moved");
    assert_eq!(
        songs(&published(&mut events, revision).await),
        ["S4", "S1", "S2", "S3"]
    );
    assert_eq!(
        receiver.heos_queue_requests(),
        ["player/move_queue_item?pid=1&sqid=4&dqid=1"]
    );
}

#[tokio::test]
async fn queue_commands_are_refused_off_the_heos_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online_for_commands(&receiver).await;
    assert!(matches!(
        handle.control_queue(QueueCommand::Clear, None).await,
        Err(Error::Unsupported(_))
    ));
    assert!(receiver.heos_queue_requests().is_empty());
}

#[tokio::test]
async fn extending_appends_the_next_page() {
    let (receiver, handle, mut events) = playing_queue(120).await;
    let first = handle.snapshot().state.playback.expect("playback");
    assert_eq!((first.queue.len(), first.queue_complete), (50, false));
    let revision = handle.extend_queue().await.expect("extended");
    assert_eq!(published(&mut events, revision).await.queue.len(), 100);
    let revision = handle.extend_queue().await.expect("extended");
    let last = published(&mut events, revision).await;
    assert_eq!((last.queue.len(), last.queue_complete), (120, true));
    assert_eq!(last.queue[119].song.as_deref(), Some("S120"));
    let reads = receiver.heos_command_count("player/get_queue");
    assert_eq!(handle.extend_queue().await, Ok(revision));
    assert_eq!(receiver.heos_command_count("player/get_queue"), reads);
}

#[tokio::test]
async fn a_queue_change_rereads_every_loaded_page() {
    let (_receiver, handle, mut events) = playing_queue(120).await;
    let revision = handle.extend_queue().await.expect("extended");
    published(&mut events, revision).await;
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    let playback = published(&mut events, revision).await;
    assert_eq!(playback.queue.len(), 100);
    assert_eq!(playback.queue[0].song.as_deref(), Some("S2"));
    assert_eq!(playback.queue_count, 119);
}

#[tokio::test]
async fn clearing_with_pages_loaded_leaves_an_empty_queue() {
    let (receiver, handle, mut events) = playing_queue(120).await;
    let revision = handle.extend_queue().await.expect("extended");
    published(&mut events, revision).await;
    let reads = receiver.heos_command_count("player/get_queue");
    let revision = handle
        .control_queue(QueueCommand::Clear, None)
        .await
        .expect("cleared");
    let playback = published(&mut events, revision).await;
    assert!(playback.queue.is_empty());
    assert_eq!((playback.queue_count, playback.queue_complete), (0, true));
    assert_eq!(receiver.heos_command_count("player/get_queue"), reads + 1);
}

#[tokio::test]
async fn extending_without_a_session_is_unsupported() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online_for_commands_on_heos(&receiver).await;
    assert!(matches!(
        handle.extend_queue().await,
        Err(Error::Unsupported(_))
    ));
}

#[tokio::test]
async fn the_whole_queue_reads_without_a_session() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let names = numbered_songs(120);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    receiver.set_heos_queue(&names);
    let handle = online_for_commands(&receiver).await;
    let queue = handle.read_queue().await.expect("queue");
    assert_eq!(queue.len(), 120);
    assert_eq!(queue[119].queue_id, 120);
}

/// The playing track's qid follows it through a move; the app marks the row by that qid.
#[tokio::test]
async fn now_playing_is_reread_after_a_queue_edit() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    receiver.set_heos_media_kind("song");
    handle
        .control_queue(QueueCommand::Play { queue_id: 2 }, None)
        .await
        .expect("played");
    handle
        .control_queue(QueueCommand::Move { queue_id: 4, to: 1 }, None)
        .await
        .expect("moved");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::Media(Some(media)))
            if media.song.as_deref() == Some("S2") && media.queue_id == Some(3))
    })
    .await;
}

/// qids are positions: after an edit whose re-read HEOS refused, the rows shown are the old
/// order, and the answer must not let the caller take them for the new one.
#[tokio::test]
async fn an_edit_whose_reread_is_refused_answers_a_stale_queue() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    let before = handle
        .snapshot()
        .state
        .playback
        .expect("playback")
        .queue_revision;
    receiver.fail_heos_command("player/get_queue", "Busy");
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    assert!(revision > before, "answered the old revision {revision}");
    let playback = published(&mut events, revision).await;
    assert!(playback.queue_stale);
    assert_eq!(songs(&playback), ["S1", "S2", "S3", "S4"]);
    assert_eq!(
        receiver.heos_queue_requests(),
        ["player/remove_from_queue?pid=1&qid=1"]
    );
}

/// Reading again shows the queue as it is now and never repeats the edit.
#[tokio::test]
async fn a_stale_queue_is_read_again_without_repeating_the_edit() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    receiver.fail_heos_command("player/get_queue", "Busy");
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    assert!(published(&mut events, revision).await.queue_stale);
    let revision = handle.extend_queue().await.expect("read again");
    let playback = published(&mut events, revision).await;
    assert!(!playback.queue_stale);
    assert_eq!(songs(&playback), ["S2", "S3", "S4"]);
    assert_eq!(receiver.heos_queue(), ["S2", "S3", "S4"]);
    assert_eq!(
        receiver.heos_queue_requests(),
        ["player/remove_from_queue?pid=1&qid=1"]
    );
}

/// A refused first read leaves the queue unknown, which is not an empty queue.
#[tokio::test]
async fn a_refused_first_queue_read_is_stale_not_empty() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["S1", "S2", "S3"]);
    receiver.fail_heos_command("player/get_queue", "Busy");
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    let event = wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_stale)
    })
    .await;
    let Event::Changed(Changed::Playback(Some(playback))) = event else {
        unreachable!("matched a playback change");
    };
    assert!(playback.queue.is_empty() && !playback.queue_complete);
    assert!(playback.queue_stale);
}

/// qids are positions: an edit made on a queue that changed since it was shown would hit the
/// entry now at that place, so it is refused before anything is sent.
#[tokio::test]
async fn a_remove_on_a_queue_that_changed_since_it_was_shown_sends_nothing() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    let seen = handle
        .snapshot()
        .state
        .playback
        .expect("playback")
        .queue_revision;
    receiver.set_heos_queue(&["S4", "S3", "S2", "S1"]);
    published(&mut events, seen + 1).await;
    let result = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
        .await;
    assert!(matches!(result, Err(Error::QueueChanged(_))), "{result:?}");
    assert!(receiver.heos_queue_requests().is_empty());
    assert_eq!(receiver.heos_queue(), ["S4", "S3", "S2", "S1"]);
}

/// A stale queue refuses an edit by position even when it names the revision shown.
#[tokio::test]
async fn a_remove_on_a_stale_queue_sends_nothing() {
    let (receiver, handle, mut events) = playing_queue(4).await;
    receiver.fail_heos_command("player/get_queue", "Busy");
    let revision = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await
        .expect("removed");
    assert!(published(&mut events, revision).await.queue_stale);
    let result = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(revision))
        .await;
    assert!(matches!(result, Err(Error::QueueChanged(_))), "{result:?}");
    assert_eq!(
        receiver.heos_queue_requests(),
        ["player/remove_from_queue?pid=1&qid=1"]
    );
}

/// Clearing and saving act on the whole queue, so on another queue than the one shown they
/// would empty or keep songs nobody chose.
fn whole_queue_edits() -> [QueueCommand; 2] {
    [
        QueueCommand::Clear,
        QueueCommand::Save {
            name: "Party".to_owned(),
        },
    ]
}

#[tokio::test]
async fn a_clear_or_save_on_a_queue_replaced_since_it_was_shown_sends_nothing() {
    for command in whole_queue_edits() {
        let (receiver, handle, mut events) = playing_queue(4).await;
        let seen = handle
            .snapshot()
            .state
            .playback
            .expect("playback")
            .queue_revision;
        receiver.set_heos_queue(&["X", "Y"]);
        published(&mut events, seen + 1).await;
        let result = handle.control_queue(command.clone(), Some(seen)).await;
        assert!(
            matches!(result, Err(Error::QueueChanged(_))),
            "{command:?}: {result:?}"
        );
        assert!(receiver.heos_queue_requests().is_empty(), "{command:?}");
        assert_eq!(receiver.heos_queue(), ["X", "Y"], "{command:?}");
    }
}

/// The user read further pages while the question was open: those titles were in the queue
/// already, so the answer still covers the queue asked about.
#[tokio::test]
async fn a_clear_or_save_after_a_further_page_was_read_is_sent() {
    for command in whole_queue_edits() {
        let (receiver, handle, mut events) = playing_queue(120).await;
        let seen = handle
            .snapshot()
            .state
            .playback
            .expect("playback")
            .queue_content_revision;
        let revision = handle.extend_queue().await.expect("extended");
        let extended = published(&mut events, revision).await;
        assert_eq!(extended.queue_content_revision, seen, "{command:?}");

        let result = handle.control_queue(command.clone(), Some(seen)).await;

        assert!(result.is_ok(), "{command:?}: {result:?}");
        assert_eq!(receiver.heos_queue_requests().len(), 1, "{command:?}");
    }
}

/// Another controller added a title while the question was open; clearing would remove it
/// unseen.
#[tokio::test]
async fn a_clear_or_save_after_a_title_was_added_elsewhere_sends_nothing() {
    for command in whole_queue_edits() {
        let (receiver, handle, mut events) = playing_queue(4).await;
        let seen = handle
            .snapshot()
            .state
            .playback
            .expect("playback")
            .queue_content_revision;
        receiver.set_heos_queue(&["S1", "S2", "S3", "S4", "S5"]);
        wait_for(&mut events, |event| {
            playback_where(event, |playback| playback.queue_count == 5)
        })
        .await;

        let result = handle.control_queue(command.clone(), Some(seen)).await;

        assert!(
            matches!(result, Err(Error::QueueChanged(_))),
            "{command:?}: {result:?}"
        );
        assert!(receiver.heos_queue_requests().is_empty(), "{command:?}");
    }
}

#[tokio::test]
async fn a_clear_or_save_on_a_stale_queue_sends_nothing() {
    for command in whole_queue_edits() {
        let (receiver, handle, mut events) = playing_queue(4).await;
        receiver.fail_heos_command("player/get_queue", "Busy");
        let revision = handle
            .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
            .await
            .expect("removed");
        assert!(published(&mut events, revision).await.queue_stale);
        let result = handle.control_queue(command.clone(), Some(revision)).await;
        assert!(
            matches!(result, Err(Error::QueueChanged(_))),
            "{command:?}: {result:?}"
        );
        assert_eq!(
            receiver.heos_queue_requests(),
            ["player/remove_from_queue?pid=1&qid=1"],
            "{command:?}"
        );
    }
}

/// Reading again after a refused first read shows the queue and ends the stale mark.
#[tokio::test]
async fn reading_again_after_a_refused_first_read_shows_the_queue() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["S1", "S2", "S3"]);
    receiver.fail_heos_command("player/get_queue", "Busy");
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_stale)
    })
    .await;
    let revision = handle.extend_queue().await.expect("read again");
    let playback = published(&mut events, revision).await;
    assert!(!playback.queue_stale);
    assert_eq!(songs(&playback), ["S1", "S2", "S3"]);
}

/// Every title came without its place, so none could be shown; the queue read to its end had no
/// way to be read again.
#[tokio::test]
async fn reading_again_after_no_title_was_usable_starts_at_the_first_page() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["S1", "S2"]);
    receiver.set_heos_queue_ids(false);
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    wait_for(&mut events, |event| {
        playback_where(event, |playback| {
            playback.queue_complete && playback.queue_count == 2 && playback.queue.is_empty()
        })
    })
    .await;
    receiver.set_heos_queue_ids(true);
    let revision = handle.extend_queue().await.expect("read again");
    let playback = published(&mut events, revision).await;
    assert_eq!(songs(&playback), ["S1", "S2"]);
}

#[tokio::test]
async fn a_refused_next_page_can_be_asked_for_again() {
    let (receiver, handle, mut events) = playing_queue(100).await;
    receiver.fail_heos_command("player/get_queue", "Busy");
    handle.extend_queue().await.expect_err("refused");
    let revision = handle.extend_queue().await.expect("extended");
    let playback = published(&mut events, revision).await;
    let expected: Vec<String> = (1..=100).map(|index| format!("S{index}")).collect();
    assert_eq!(songs(&playback), expected);
}

/// The queue changed after the session that showed A and B ended; also returns the revision they
/// were seen at.
async fn queue_seen_before_the_session_ended() -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
    u64,
) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["A", "B"]);
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    receiver.inject_line("SINET");
    let first = wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_count == 2)
    })
    .await;
    let Event::Changed(Changed::Playback(Some(first))) = first else {
        unreachable!("matched a playback change");
    };
    receiver.drop_heos_connections();
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_stale)
    })
    .await;
    receiver.set_heos_queue(&["X", "Y"]);
    (receiver, handle, events, first.queue_revision)
}

/// Between two sessions nobody follows the queue, so nothing can tell that the place still
/// holds the entry seen.
#[tokio::test]
async fn a_position_seen_before_the_session_ended_is_refused_without_a_session() {
    let (receiver, handle, _events, seen) = queue_seen_before_the_session_ended().await;
    let result = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
        .await;
    assert!(matches!(result, Err(Error::QueueChanged(_))), "{result:?}");
    assert_eq!(receiver.heos_queue(), ["X", "Y"]);
}

#[tokio::test]
async fn a_clear_or_save_seen_before_the_session_ended_is_refused_without_a_session() {
    for command in whole_queue_edits() {
        let (receiver, handle, _events, seen) = queue_seen_before_the_session_ended().await;
        let result = handle.control_queue(command.clone(), Some(seen)).await;
        assert!(
            matches!(result, Err(Error::QueueChanged(_))),
            "{command:?}: {result:?}"
        );
        assert!(receiver.heos_queue_requests().is_empty(), "{command:?}");
        assert_eq!(receiver.heos_queue(), ["X", "Y"], "{command:?}");
    }
}

/// Each session counted its revisions from one, so the next session's first queue had the
/// number of the last session's.
#[tokio::test]
async fn a_position_seen_before_the_session_ended_is_refused_by_the_next_session() {
    let (receiver, handle, mut events, seen) = queue_seen_before_the_session_ended().await;
    wait_for(&mut events, |event| {
        playback_where(event, |playback| playback.queue_count == 2)
    })
    .await;
    let result = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
        .await;
    assert!(matches!(result, Err(Error::QueueChanged(_))), "{result:?}");
    assert_eq!(receiver.heos_queue(), ["X", "Y"]);
}

/// The command line names the place itself and opens no session.
#[tokio::test]
async fn an_unguarded_position_edit_still_works_without_a_session() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["A", "B"]);
    let handle = online_for_commands_on_heos(&receiver).await;
    let result = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, None)
        .await;
    assert_eq!(result, Ok(0));
    assert_eq!(receiver.heos_queue(), ["B"]);
}

/// What `Event::PlaybackFailed` tells until HEOS has been silent for `SETTLE`.
async fn told_failures(events: &mut broadcast::Receiver<Event>) -> Vec<Option<String>> {
    let mut told = Vec::new();
    while let Ok(event) = tokio::time::timeout(SETTLE, events.recv()).await {
        if let Ok(Event::PlaybackFailed { reason }) = event {
            told.push(reason);
        }
    }
    told
}

const NOT_DOWNLOADED: &str = "Could Not Download";

fn not_downloaded() -> Option<String> {
    Some(NOT_DOWNLOADED.to_owned())
}

#[tokio::test]
async fn a_playback_error_is_told_with_the_words_of_heos() {
    let (receiver, handle, mut events) = start_playing().await;
    let before = handle.snapshot().state;
    receiver.inject_heos_playback_error(Some(NOT_DOWNLOADED));
    assert_eq!(told_failures(&mut events).await, [not_downloaded()]);
    let after = handle.snapshot().state;
    assert_eq!(after.playback, before.playback);
    assert_eq!(after.media, before.media);
    receiver.inject_heos_playback_error(None);
    assert_eq!(told_failures(&mut events).await, [None]);
}

#[tokio::test]
async fn a_playback_error_of_another_player_is_not_told() {
    let (receiver, _handle, mut events) = start_playing().await;
    receiver.inject_heos_event(FOREIGN_PLAYBACK_ERROR);
    assert!(told_failures(&mut events).await.is_empty());
}

/// Another reason in between does not make the first one new.
#[tokio::test]
async fn the_same_playback_error_counts_once_within_ten_seconds() {
    let (receiver, _handle, mut events) = start_playing().await;
    let started = std::time::Instant::now();
    for reason in [Some(NOT_DOWNLOADED), None, Some(NOT_DOWNLOADED)] {
        receiver.inject_heos_playback_error(reason);
    }
    assert_eq!(told_failures(&mut events).await, [not_downloaded(), None]);
    tokio::time::sleep(SAME_FAILURE.saturating_sub(started.elapsed()) + SETTLE).await;
    receiver.inject_heos_playback_error(Some(NOT_DOWNLOADED));
    assert_eq!(told_failures(&mut events).await, [not_downloaded()]);
}
