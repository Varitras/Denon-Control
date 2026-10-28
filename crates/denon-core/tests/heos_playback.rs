//! HEOS playback control against the simulator, on the real clock: commands and events travel
//! over a real loopback HEOS socket. The simulated receiver is HEOS player 1 (X3800H profile);
//! player 2 is the other HEOS device of the network.

use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Error, Event, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile, Startup,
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
#[tokio::test]
async fn playback_without_session_uses_a_one_shot_link() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = Receiver::spawn_with_ports_and_startup(
        device(&receiver),
        receiver.device_ports(),
        Startup::Commands,
    );
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    assert_eq!(receiver.heos_connections_opened(), 0);
    assert_eq!(handle.control_playback(PlaybackCommand::Play).await, Ok(()));
    assert_eq!(receiver.heos_connections_opened(), 1);
    assert_eq!(
        receiver.heos_playback_requests(),
        ["player/set_play_state?pid=1&state=play"]
    );
}
