//! A HEOS queue that is slow to read or never read, against the simulator: everything else HEOS
//! tells and takes goes on beside it. On the real clock, apart from the count over minutes.

use std::time::{Duration, Instant};

use denon_core::{
    Changed, ConnectionState, DeviceConfiguration, Error, Event, HeosPlayback, LibrarySection,
    PlayState, PlaybackCommand, QueueCommand, QueueReads, Receiver, ReceiverHandle,
    SimulatedReceiver, SimulatorProfile,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(45);
/// Observed 2027-01-02: answer after 20 s.
const OBSERVED: Duration = Duration::from_secs(20);
/// Longer than HEOS may take for any other answer.
const SLOW: Duration = Duration::from_secs(5);
/// A little longer than a read of the queue is waited for.
const TOO_SLOW: Duration = Duration::from_secs(32);
/// What a person takes for at once.
const AT_ONCE: Duration = Duration::from_secs(1);
/// Long enough for an event to have been applied if it wrongly were.
const SETTLE: Duration = Duration::from_millis(500);
const COVER: &str = "http://192.0.2.9/cover.png";
const QUEUE_CHANGED: &str =
    r#"{"heos":{"command":"event/player_queue_changed","message":"pid=1"}}"#;
const QUEUE_READ: &str = "player/get_queue";

struct Playing {
    receiver: SimulatedReceiver,
    handle: ReceiverHandle,
    events: broadcast::Receiver<Event>,
}

impl Playing {
    /// Title A of the queue A, B plays from the start on, and HEOS answers its reads as `reads`.
    async fn start(reads: QueueReads) -> Self {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_queue(&["A", "B"]);
        receiver.set_heos_image_url(COVER);
        receiver.set_heos_queue_reads(reads);
        let device = DeviceConfiguration {
            name: "Simulated".to_owned(),
            host: receiver.telnet_address().ip().to_string(),
            mac: None,
            web_control_url: None,
        };
        let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
        let events = handle.subscribe();
        let mut playing = Self {
            receiver,
            handle,
            events,
        };
        playing
            .wait_for(|event| *event == Event::Connection(ConnectionState::Online))
            .await;
        playing.receiver.inject_line("SINET");
        playing.wait_for_playback(|it| it.mode.is_some()).await;
        playing
    }

    async fn wait_for(&mut self, wanted: impl Fn(&Event) -> bool) {
        let search = async {
            loop {
                match self.events.recv().await {
                    Ok(event) if wanted(&event) => return,
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => panic!("event channel closed"),
                }
            }
        };
        tokio::time::timeout(DEADLINE, search)
            .await
            .expect("event before the deadline");
    }

    async fn wait_for_playback(&mut self, wanted: impl Fn(&HeosPlayback) -> bool) {
        self.wait_for(|event| {
            matches!(event, Event::Changed(Changed::Playback(Some(playback))) if wanted(playback))
        })
        .await;
    }

    fn playback(&self) -> HeosPlayback {
        self.handle.snapshot().state.playback.expect("playback")
    }

    fn songs(&self) -> Vec<String> {
        let queue = self.playback().queue.into_iter();
        queue.filter_map(|entry| entry.song).collect()
    }

    fn reads(&self) -> usize {
        self.receiver.heos_command_count(QUEUE_READ)
    }

    fn title_and_cover(&self) -> Option<(String, String)> {
        let media = self.handle.snapshot().state.media?;
        media.song.zip(media.image_url)
    }

    /// The title, its cover and the position are never gone until `done`.
    async fn stays_until(&self, done: impl Fn(&HeosPlayback) -> bool) {
        let started = Instant::now();
        loop {
            assert_eq!(
                self.title_and_cover(),
                Some(("A".to_owned(), COVER.to_owned()))
            );
            let playback = self.playback();
            assert!(playback.progress.is_some());
            if done(&playback) {
                return;
            }
            assert!(started.elapsed() < DEADLINE, "never done");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

async fn at_once<T>(task: impl Future<Output = T>) -> T {
    tokio::time::timeout(AT_ONCE, task).await.expect("at once")
}

/// The session ended after 3 s and was opened again every 4 s, each time without a title.
#[tokio::test]
async fn a_queue_that_takes_20_seconds_leaves_everything_else_alone() {
    let mut playing = Playing::start(QueueReads::Slow(OBSERVED)).await;
    let started = Instant::now();
    playing.receiver.inject_heos_progress(60_000, 239_000);
    playing
        .wait_for_playback(|it| it.progress.is_some() && it.queue_stale)
        .await;
    assert!(started.elapsed() < AT_ONCE);

    let paused = at_once(
        playing
            .handle
            .control_playback(PlaybackCommand::SetShuffle(true)),
    );
    assert_eq!(paused.await, Ok(()));
    let library = at_once(playing.handle.read_library(LibrarySection::Playlists)).await;
    assert!(library.is_ok(), "{library:?}");
    let seen = playing.playback().queue_content_revision;
    let edit = at_once(
        playing
            .handle
            .control_queue(QueueCommand::Clear, Some(seen)),
    );
    let edit = edit.await;
    assert!(matches!(edit, Err(Error::QueueChanged(_))), "{edit:?}");
    assert!(playing.receiver.heos_queue_requests().is_empty());

    playing.stays_until(|it| !it.queue_stale).await;
    assert!(started.elapsed() > OBSERVED - AT_ONCE);
    assert_eq!(playing.songs(), ["A", "B"]);
    assert_eq!(playing.reads(), 1);
    assert_eq!(playing.receiver.heos_connections_opened(), 1);
}

#[tokio::test]
async fn pause_goes_out_at_once_while_the_queue_is_read() {
    for reads in [QueueReads::Slow(SLOW), QueueReads::Silent] {
        let mut playing = Playing::start(reads).await;
        let pause = at_once(playing.handle.control_playback(PlaybackCommand::Pause)).await;
        assert_eq!(pause, Ok(()), "{reads:?}");
        playing
            .wait_for_playback(|it| it.state == PlayState::Pause)
            .await;
    }
}

/// Asking again "read again" while HEOS still reads starts no second read.
#[tokio::test]
async fn a_change_while_the_queue_is_read_leads_to_one_more_read() {
    let mut playing = Playing::start(QueueReads::Slow(SLOW)).await;
    playing.wait_for_playback(|it| it.queue_stale).await;
    playing.receiver.set_heos_queue(&["A", "B", "C"]);
    for _ in 0..3 {
        playing.receiver.inject_heos_event(QUEUE_CHANGED);
        tokio::time::sleep(SETTLE).await;
    }
    at_once(playing.handle.extend_queue()).await.expect("waits");
    assert_eq!(playing.reads(), 1);
    playing.receiver.set_heos_queue_reads(QueueReads::AtOnce);
    playing.wait_for_playback(|it| !it.queue_stale).await;
    assert_eq!(playing.songs(), ["A", "B", "C"]);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.reads(), 2);
}

/// The answer given up comes after the next question, whose queue it would replace by an older
/// one.
#[tokio::test]
async fn a_queue_answer_that_comes_too_late_is_not_taken_for_the_next_one() {
    let mut playing = Playing::start(QueueReads::Slow(TOO_SLOW)).await;
    let asked = Instant::now();
    playing.wait_for_playback(|it| it.queue_stale).await;
    playing.receiver.set_heos_queue_events(false);
    // Given up: marked once more, and not asked again by itself.
    playing.wait_for_playback(|it| it.queue_stale).await;
    assert!(asked.elapsed() > SLOW);
    assert!(asked.elapsed() < TOO_SLOW);
    assert_eq!(playing.reads(), 1);

    let reading = {
        playing
            .receiver
            .set_heos_queue_reads(QueueReads::Slow(SLOW));
        playing.receiver.replace_heos_queue(&["X", "Y", "Z"]);
        playing.handle.extend_queue()
    };
    at_once(reading).await.expect("asked");
    playing.wait_for_playback(|it| !it.queue_stale).await;
    assert!(asked.elapsed() > TOO_SLOW, "the old answer came first");
    assert_eq!(playing.songs(), ["X", "Y", "Z"]);
    assert_eq!(playing.reads(), 2);
    assert_eq!(playing.receiver.heos_connections_opened(), 1);
}

#[tokio::test]
async fn a_queue_nobody_answers_for_is_marked_and_not_asked_for_again() {
    let mut playing = Playing::start(QueueReads::Silent).await;
    playing.receiver.inject_heos_progress(60_000, 239_000);
    playing.wait_for_playback(|it| it.progress.is_some()).await;
    playing.stays_until(|it| it.queue_stale).await;
    tokio::time::sleep(SLOW).await;
    assert!(playing.playback().queue_stale);
    assert_eq!(playing.reads(), 1);
    assert_eq!(playing.receiver.heos_connections_opened(), 1);

    playing.receiver.set_heos_queue_reads(QueueReads::AtOnce);
    playing.handle.extend_queue().await.expect("read again");
    playing.wait_for_playback(|it| !it.queue_stale).await;
    assert_eq!(playing.songs(), ["A", "B"]);
}

/// A connection that ends again and again is opened after longer and longer pauses, and the title
/// does not blink meanwhile.
#[tokio::test]
async fn a_heos_connection_that_keeps_ending_keeps_the_title_and_waits_longer_each_time() {
    let playing = Playing::start(QueueReads::AtOnce).await;
    let title = playing.title_and_cover();
    assert!(title.is_some());
    let mut pauses = Vec::new();
    for _ in 0..3 {
        let opened = playing.receiver.heos_connections_opened();
        let ended = Instant::now();
        playing.receiver.drop_heos_connections();
        while playing.receiver.heos_connections_opened() == opened {
            assert_eq!(playing.title_and_cover(), title);
            assert!(ended.elapsed() < DEADLINE);
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        pauses.push(ended.elapsed());
        tokio::time::sleep(SETTLE).await;
        assert_eq!(playing.title_and_cover(), title);
    }
    assert!(pauses[1] > pauses[0] + SETTLE, "{pauses:?}");
    assert!(pauses[2] > pauses[1] + SETTLE, "{pauses:?}");
}

/// While nobody follows the title, neither its queue nor a place in it can be relied on.
#[tokio::test]
async fn a_title_kept_without_a_heos_connection_takes_no_edit_and_goes_with_the_next_failure() {
    let mut playing = Playing::start(QueueReads::AtOnce).await;
    playing.receiver.inject_heos_progress(60_000, 239_000);
    playing.wait_for_playback(|it| it.can_seek).await;
    playing
        .receiver
        .fail_heos_command("player/get_players", "Busy");
    playing.receiver.drop_heos_connections();
    playing
        .wait_for_playback(|it| it.queue_stale && !it.can_seek)
        .await;
    assert!(playing.title_and_cover().is_some());
    playing
        .wait_for(|event| *event == Event::Changed(Changed::Media(None)))
        .await;
    assert_eq!(playing.handle.snapshot().state.playback, None);
}

/// Asked again every 4 s, HEOS would get 75 questions.
const A_HANDFUL: usize = 5;
const FIVE_MINUTES: Duration = Duration::from_secs(5 * 60);

#[tokio::test(start_paused = true)]
async fn a_hanging_queue_is_asked_for_only_a_few_times_in_five_minutes() {
    for reads in [QueueReads::Lost, QueueReads::Silent] {
        let playing = Playing::start(reads).await;
        tokio::time::sleep(FIVE_MINUTES).await;
        let asked = playing.reads();
        assert!((2..=A_HANDFUL).contains(&asked), "{reads:?}: {asked}");
        assert!(playing.playback().queue_stale);
        assert_eq!(playing.receiver.heos_connections_opened(), 1);
    }
}

/// HEOS may still work on the question of a connection that has ended, and announces changes as
/// if nothing was wrong.
#[tokio::test(start_paused = true)]
async fn neither_new_connections_nor_changes_make_a_hanging_queue_asked_for_more_often() {
    let playing = Playing::start(QueueReads::Lost).await;
    let started = tokio::time::Instant::now();
    while started.elapsed() < FIVE_MINUTES {
        playing.receiver.drop_heos_connections();
        tokio::time::sleep(Duration::from_secs(35)).await;
        playing.receiver.inject_heos_event(QUEUE_CHANGED);
        tokio::time::sleep(SLOW).await;
    }
    assert!(playing.receiver.heos_connections_opened() > A_HANDFUL as u64);
    let asked = playing.reads();
    assert!((2..=A_HANDFUL).contains(&asked), "{asked}");
}

/// Once HEOS answers again, the queue comes back without anybody asking for it.
#[tokio::test(start_paused = true)]
async fn a_queue_that_hung_is_read_again_by_itself_later() {
    let mut playing = Playing::start(QueueReads::Lost).await;
    playing.wait_for_playback(|it| it.queue_stale).await;
    tokio::time::sleep(SLOW).await;
    playing.receiver.set_heos_queue_reads(QueueReads::AtOnce);
    tokio::time::sleep(FIVE_MINUTES).await;
    assert!(!playing.playback().queue_stale);
    assert_eq!(playing.songs(), ["A", "B"]);
}
