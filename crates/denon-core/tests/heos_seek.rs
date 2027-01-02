//! Jumping within a HEOS title against the simulator, on the real clock: HEOS tells where the title
//! stands, the UPnP service of the streaming module offers and takes the jump.

use std::time::Duration;

use denon_core::{
    Changed, ConnectionState, DeviceConfiguration, Error, Event, HeosPlayback, NOT_ON_HEOS_SOURCE,
    PlaybackCommand, Receiver, ReceiverHandle, SimulatedReceiver, SimulatorProfile,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
const NOW_PLAYING_CHANGED: &str =
    r#"{"heos":{"command":"event/player_now_playing_changed","message":"pid=1"}}"#;
/// Long enough for an event to have been applied if it wrongly were.
const SETTLE: Duration = Duration::from_millis(500);
/// Long enough for a request to be on its way before the test acts.
const IN_FLIGHT: Duration = Duration::from_millis(300);
/// How long the service takes where a test acts before its answer.
const SLOW: Duration = Duration::from_secs(1);
/// After this long any place HEOS tells is believed.
const JUMP_SETTLED: Duration = Duration::from_millis(3_200);
const LENGTH: Duration = Duration::from_secs(239);
const LENGTH_MILLISECONDS: u64 = 239_000;

struct Playing {
    receiver: SimulatedReceiver,
    handle: ReceiverHandle,
    events: broadcast::Receiver<Event>,
}

impl Playing {
    /// Online with the HEOS source active.
    async fn start() -> Self {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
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

    /// The first of two titles plays; HEOS has not told where it stands.
    async fn title() -> Self {
        let mut playing = Self::start().await;
        playing.receiver.set_heos_queue(&["A", "B"]);
        playing.wait_for_title("A").await;
        playing
    }

    /// The first of two titles stands at a minute and can be jumped in.
    async fn title_to_jump_in() -> Self {
        let mut playing = Self::title().await;
        playing.tell(60);
        playing.wait_for_playback(|it| it.can_seek).await;
        playing
    }

    fn tell(&self, seconds: u64) {
        self.receiver
            .inject_heos_progress(seconds * 1000, LENGTH_MILLISECONDS);
    }

    async fn wait_for(&mut self, wanted: impl Fn(&Event) -> bool) -> Event {
        let search = async {
            loop {
                match self.events.recv().await {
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

    async fn wait_for_playback(&mut self, wanted: impl Fn(&HeosPlayback) -> bool) {
        self.wait_for(|event| {
            matches!(event, Event::Changed(Changed::Playback(Some(playback))) if wanted(playback))
        })
        .await;
    }

    async fn wait_for_title(&mut self, title: &str) {
        self.wait_for(|event| {
            matches!(event, Event::Changed(Changed::Media(Some(media)))
                if media.song.as_deref() == Some(title))
        })
        .await;
        // The playback without the old title's position follows the title.
        tokio::time::sleep(SETTLE).await;
    }

    async fn start_title(&mut self, title: &str) {
        self.receiver.set_now_playing_song(title);
        self.receiver.inject_heos_event(NOW_PLAYING_CHANGED);
        self.wait_for_title(title).await;
    }

    fn playback(&self) -> HeosPlayback {
        self.handle.snapshot().state.playback.expect("playback")
    }

    fn position(&self) -> Option<Duration> {
        self.playback().progress.map(|progress| progress.position)
    }

    async fn seek(&self, seconds: u64) -> Result<(), Error> {
        let title = self.playback().title_revision;
        self.handle.seek(Duration::from_secs(seconds), title).await
    }

    fn start_seek(&self, seconds: u64) -> tokio::task::JoinHandle<Result<(), Error>> {
        let handle = self.handle.clone();
        let title = self.playback().title_revision;
        tokio::spawn(async move { handle.seek(Duration::from_secs(seconds), title).await })
    }
}

#[tokio::test]
async fn a_jump_shows_its_target_until_heos_tells_the_new_place() {
    let mut playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(120).await, Ok(()));
    playing.wait_for_playback(|it| it.jump_count == 1).await;
    assert_eq!(playing.receiver.seeks(), ["0:02:00"]);
    assert_eq!(playing.position(), Some(Duration::from_secs(120)));
    let told = playing.playback().progress.expect("progress");
    assert_eq!(told.duration, Some(LENGTH));
    playing
        .wait_for_playback(|it| {
            it.progress
                .is_some_and(|told| told.position == Duration::from_secs(121))
        })
        .await;
}

#[tokio::test]
async fn the_offer_is_asked_once_per_title_and_only_after_its_length() {
    let mut playing = Playing::title().await;
    assert_eq!(playing.receiver.seek_offer_reads(), 0);
    for seconds in [60, 65, 70] {
        playing.tell(seconds);
    }
    playing.wait_for_playback(|it| it.can_seek).await;
    playing.tell(75);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.receiver.seek_offer_reads(), 1);

    playing.start_title("B").await;
    assert!(!playing.playback().can_seek);
    assert_eq!(playing.receiver.seek_offer_reads(), 1);
    playing.tell(5);
    playing.wait_for_playback(|it| it.can_seek).await;
    assert_eq!(playing.receiver.seek_offer_reads(), 2);
}

#[tokio::test]
async fn a_station_is_not_asked_about_and_takes_no_jump() {
    let playing = Playing::start().await;
    playing.receiver.inject_heos_progress(42_000, 0);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.receiver.seek_offer_reads(), 0);
    let result = playing.seek(10).await;
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    assert!(playing.receiver.seeks().is_empty());
}

#[tokio::test]
async fn a_title_without_the_offer_takes_no_jump() {
    let playing = Playing::title().await;
    playing.receiver.set_seek_offered(false);
    playing.tell(60);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.receiver.seek_offer_reads(), 1);
    assert!(!playing.playback().can_seek);
    let result = playing.seek(10).await;
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    assert!(playing.receiver.seeks().is_empty());
}

#[tokio::test]
async fn a_service_without_an_answer_offers_no_jump_and_is_not_asked_again() {
    let playing = Playing::title().await;
    playing.receiver.set_transport_answering(false);
    let opened = playing.receiver.heos_connections_opened();
    for seconds in [60, 65] {
        playing.tell(seconds);
        tokio::time::sleep(SETTLE).await;
    }
    assert!(!playing.playback().can_seek);
    assert_eq!(playing.receiver.seek_offer_reads(), 1);
    assert_eq!(playing.position(), Some(Duration::from_secs(65)));
    assert_eq!(playing.receiver.heos_connections_opened(), opened);
}

#[tokio::test]
async fn a_slow_service_holds_up_neither_events_nor_commands() {
    let playing = Playing::title().await;
    playing.receiver.delay_transport(DEADLINE);
    playing.tell(60);
    tokio::time::sleep(IN_FLIGHT).await;
    playing.tell(65);
    let command = playing.handle.control_playback(PlaybackCommand::Play);
    let answered = tokio::time::timeout(SETTLE, command).await;
    assert_eq!(answered, Ok(Ok(())));
}

/// The answer is about the title before, which nobody can tell from the answer itself.
#[tokio::test]
async fn an_answer_about_the_title_before_does_not_count_for_the_next() {
    let mut playing = Playing::title().await;
    playing.receiver.delay_transport(SLOW);
    playing.tell(60);
    tokio::time::sleep(IN_FLIGHT).await;
    playing.start_title("B").await;
    tokio::time::sleep(SLOW).await;
    assert!(!playing.playback().can_seek);
}

#[tokio::test]
async fn another_source_is_not_asked_about_and_takes_no_jump() {
    let mut playing = Playing::title_to_jump_in().await;
    let title = playing.playback().title_revision;
    playing.receiver.inject_line("SITV");
    playing
        .wait_for(|event| *event == Event::Changed(Changed::Playback(None)))
        .await;
    playing.tell(65);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.receiver.seek_offer_reads(), 1);
    let result = playing.handle.seek(Duration::ZERO, title).await;
    assert_eq!(
        result,
        Err(Error::Unsupported(NOT_ON_HEOS_SOURCE.to_owned()))
    );
    assert!(playing.receiver.seeks().is_empty());
}

#[tokio::test]
async fn a_refused_jump_leaves_the_position_and_the_connection_alone() {
    let playing = Playing::title_to_jump_in().await;
    playing.receiver.set_seek_refused(true);
    let opened = playing.receiver.heos_connections_opened();
    let result = playing.seek(120).await;
    // The applications show this text, so no port or path of the web request stands in it.
    assert_eq!(result, Err(Error::DeviceReported("Seek".to_owned())));
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(60)));
    assert_eq!(playing.playback().jump_count, 0);
    assert_eq!(playing.receiver.heos_connections_opened(), opened);
}

/// It was sent, and whether the receiver carried it out is not known.
#[tokio::test]
async fn a_jump_without_an_answer_is_unconfirmed_and_keeps_the_connection() {
    let playing = Playing::title_to_jump_in().await;
    playing.receiver.delay_transport(DEADLINE);
    let opened = playing.receiver.heos_connections_opened();
    let result = playing.seek(120).await;
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.receiver.heos_connections_opened(), opened);
}

#[tokio::test]
async fn a_target_behind_the_end_becomes_the_end() {
    let playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(4_000).await, Ok(()));
    assert_eq!(playing.receiver.seeks(), ["0:03:59"]);
}

#[tokio::test]
async fn an_old_place_told_after_the_jump_does_not_move_it_back() {
    let mut playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(120).await, Ok(()));
    playing.wait_for_playback(|it| it.jump_count == 1).await;
    playing.tell(61);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(120)));
}

#[tokio::test]
async fn an_old_place_told_while_the_receiver_jumps_does_not_move_it_back() {
    let playing = Playing::title_to_jump_in().await;
    playing.receiver.delay_transport(SETTLE);
    let jump = playing.start_seek(120);
    tokio::time::sleep(IN_FLIGHT).await;
    playing.tell(60);
    assert_eq!(jump.await.expect("task"), Ok(()));
    tokio::time::sleep(IN_FLIGHT).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(120)));
}

/// Each of two quick jumps leaves a place HEOS may still tell.
#[tokio::test]
async fn the_place_of_the_jump_before_does_not_come_back_either() {
    let mut playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(120).await, Ok(()));
    assert_eq!(playing.seek(180).await, Ok(()));
    playing.wait_for_playback(|it| it.jump_count == 2).await;
    for old in [121, 62] {
        playing.tell(old);
    }
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(180)));
}

/// The jump was not carried out after all, or somebody else jumped.
#[tokio::test]
async fn a_while_after_the_jump_any_place_heos_tells_is_shown() {
    let playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(120).await, Ok(()));
    tokio::time::sleep(JUMP_SETTLED).await;
    playing.tell(64);
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(64)));
}

/// A new title starts at its beginning, close to the place the jump left.
#[tokio::test]
async fn a_title_that_starts_after_a_jump_shows_its_own_place() {
    let mut playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(200).await, Ok(()));
    playing.start_title("B").await;
    playing.tell(62);
    playing.wait_for_playback(|it| it.progress.is_some()).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(62)));
}

/// Without a mark of its own the jump to the place told last would look like no change.
#[tokio::test]
async fn a_jump_to_the_place_told_last_is_told_as_a_change() {
    let mut playing = Playing::title_to_jump_in().await;
    assert_eq!(playing.seek(60).await, Ok(()));
    playing.wait_for_playback(|it| it.jump_count == 1).await;
    assert_eq!(playing.position(), Some(Duration::from_secs(60)));
}

#[tokio::test]
async fn a_jump_meant_for_the_title_before_is_not_sent() {
    let mut playing = Playing::title_to_jump_in().await;
    let before = playing.playback().title_revision;
    playing.start_title("B").await;
    playing.tell(5);
    playing.wait_for_playback(|it| it.can_seek).await;
    let result = playing.handle.seek(Duration::from_secs(120), before).await;
    assert_eq!(result, Err(Error::Superseded));
    assert!(playing.receiver.seeks().is_empty());
    assert_eq!(playing.position(), Some(Duration::from_secs(5)));
}

#[tokio::test]
async fn a_source_change_during_the_jump_ends_it_without_an_error_to_tell() {
    let playing = Playing::title_to_jump_in().await;
    playing.receiver.delay_transport(SLOW);
    let jump = playing.start_seek(120);
    tokio::time::sleep(IN_FLIGHT).await;
    playing.receiver.inject_line("SITV");
    assert_eq!(jump.await.expect("task"), Err(Error::Superseded));
    tokio::time::sleep(SETTLE).await;
    assert_eq!(playing.handle.snapshot().state.playback, None);
}

/// Whether the receiver still jumped is not known, and what it plays afterwards may be another title.
#[tokio::test]
async fn a_connection_lost_during_the_jump_ends_it_and_its_title() {
    let mut playing = Playing::title_to_jump_in().await;
    let before = playing.playback().title_revision;
    playing.receiver.delay_transport(DEADLINE);
    let jump = playing.start_seek(120);
    tokio::time::sleep(IN_FLIGHT).await;
    playing.receiver.drop_connections();
    let result = jump.await.expect("task");
    assert!(
        matches!(
            result,
            Err(Error::HeosConnection(_) | Error::Unconfirmed { .. })
        ),
        "{result:?}"
    );
    playing
        .wait_for_playback(|it| it.mode.is_some() && it.title_revision != before)
        .await;
    assert_eq!(playing.playback().jump_count, 0);
    let late = playing.handle.seek(Duration::from_secs(120), before).await;
    assert!(late.is_err(), "{late:?}");
    assert_eq!(playing.receiver.seeks().len(), 1);
}

/// Counted afresh, the first title of a new HEOS connection would pass for the one before.
#[tokio::test]
async fn a_new_heos_connection_gives_its_title_another_number() {
    let mut playing = Playing::title_to_jump_in().await;
    let before = playing.playback().title_revision;
    playing.receiver.drop_heos_connections();
    playing
        .wait_for_playback(|it| it.title_revision > before)
        .await;
}
