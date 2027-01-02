//! The HEOS library through the handle: read on demand, played on the HEOS source, favourites
//! saved and removed.

use std::time::Duration;

use denon_core::{
    ConnectionState, DeviceConfiguration, Error, Event, HistoryKind, KnownSource, LibraryItem,
    LibrarySection, Receiver, ReceiverHandle, SimulatedReceiver, SimulatorProfile, Source, Startup,
};
use denon_protocol::{Changed, PlaybackCommand, QueueCommand};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
const UNANSWERED: Duration = Duration::from_secs(4);
const IN_FLIGHT: Duration = Duration::from_millis(300);
/// Slower than `IN_FLIGHT`, within the core's three-second reply deadline.
const SLOW_REPLY: Duration = Duration::from_millis(1500);
const NET: Source = Source::Known(KnownSource::Network);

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

async fn online(receiver: &SimulatedReceiver, startup: Startup) -> ReceiverHandle {
    let handle =
        Receiver::spawn_with_ports_and_startup(device(receiver), receiver.device_ports(), startup);
    let mut events = handle.subscribe();
    wait_for(&mut events, |event| {
        *event == Event::Connection(ConnectionState::Online)
    })
    .await;
    handle
}

/// Full startup on the HEOS source with the session running.
async fn playing(receiver: &SimulatedReceiver) -> ReceiverHandle {
    let handle = online(receiver, Startup::Full).await;
    let mut events = handle.subscribe();
    receiver.inject_line("SINET");
    let session_runs = |event: &Event| {
        let Event::Changed(Changed::Playback(Some(playback))) = event else {
            return false;
        };
        playback.mode.is_some() && playback.queue_revision > 0
    };
    wait_for(&mut events, session_runs).await;
    handle
}

async fn favourite(handle: &ReceiverHandle, number: usize) -> LibraryItem {
    let page = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("favourites");
    page.items[number - 1].clone()
}

fn station_playing(handle: &ReceiverHandle) -> Option<String> {
    handle
        .snapshot()
        .state
        .media
        .and_then(|media| media.station)
}

#[tokio::test]
async fn favourites_are_read_on_demand() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning", "Evening"]);
    let handle = online(&receiver, Startup::Full).await;
    assert!(receiver.heos_library_requests().is_empty());
    let page = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("favourites");
    let names: Vec<_> = page.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["Morning", "Evening"]);
    assert_eq!(page.total, 2);
}

#[tokio::test]
async fn history_tracks_are_read_from_their_container() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_history(&["Late"], &["First Song"]);
    let handle = online(&receiver, Startup::Commands).await;
    let page = handle
        .read_library(LibrarySection::History(HistoryKind::Tracks))
        .await
        .expect("tracks");
    assert_eq!(page.items[0].name, "First Song");
    assert_eq!(
        receiver.heos_library_requests(),
        ["browse/browse?sid=1026&cid=TRACKS&range=0,99"]
    );
}

/// HEOS starts its streaming module, not what the receiver plays: without the HEOS source a
/// favourite would play unheard.
#[tokio::test]
async fn play_is_refused_off_the_heos_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let item = favourite(&handle, 1).await;
    assert!(matches!(
        handle.play_library_item(&item).await,
        Err(Error::Unsupported(_))
    ));
    assert!(
        !receiver
            .heos_library_requests()
            .iter()
            .any(|request| request.starts_with("browse/play"))
    );
}

#[tokio::test]
async fn a_favourite_plays_on_the_heos_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning", "Evening"]);
    let handle = playing(&receiver).await;
    let item = favourite(&handle, 2).await;
    assert_eq!(handle.play_library_item(&item).await, Ok(()));
    assert!(
        receiver
            .heos_library_requests()
            .contains(&"browse/play_preset?pid=1&preset=2".to_owned())
    );
}

#[tokio::test]
async fn switch_and_play_starts_the_favourite_on_net() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    let handle = online(&receiver, Startup::Full).await;
    let item = favourite(&handle, 1).await;
    assert_eq!(handle.select_source_and_play(&item).await, Ok(()));
    assert_eq!(handle.snapshot().state.main.source, Some(NET));
    let mut events = handle.subscribe();
    while station_playing(&handle).as_deref() != Some("Morning") {
        wait_for(&mut events, |_| true).await;
    }
}

/// Right after `SINET` no HEOS session runs yet; the request must not wait for one.
#[tokio::test]
async fn play_right_after_switching_uses_a_one_shot_link() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    let handle = online(&receiver, Startup::Commands).await;
    let item = favourite(&handle, 1).await;
    assert_eq!(handle.select_source_and_play(&item).await, Ok(()));
    assert!(
        receiver
            .heos_library_requests()
            .contains(&"browse/play_preset?pid=1&preset=1".to_owned())
    );
}

#[tokio::test]
async fn an_unconfirmed_switch_plays_nothing() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let item = favourite(&handle, 1).await;
    receiver.set_answering(false);
    assert!(handle.select_source_and_play(&item).await.is_err());
    receiver.set_answering(true);
    assert!(
        !receiver
            .heos_library_requests()
            .iter()
            .any(|request| request.starts_with("browse/play"))
    );
}

#[tokio::test]
async fn a_failed_command_carries_the_heos_text() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    let item = favourite(&handle, 1).await;
    receiver.fail_heos_command("browse/play_preset", "Station unavailable");
    let result = handle.play_library_item(&item).await;
    assert!(
        matches!(&result, Err(Error::DeviceReported(text)) if text.contains("Station unavailable")),
        "{result:?}"
    );
}

/// The app tells the user to sign in in the HEOS app; it needs to know this failure apart
/// from any other HEOS refusal.
#[tokio::test]
async fn signed_out_read_is_reported_as_signed_out_with_the_heos_text() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_signed_in(false);
    let handle = online(&receiver, Startup::Commands).await;
    let result = handle.read_library(LibrarySection::Favourites).await;
    assert!(
        matches!(&result, Err(Error::HeosSignedOut(text)) if text.contains("User not logged in")),
        "{result:?}"
    );
}

#[tokio::test]
async fn an_unanswered_request_times_out() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    receiver.set_heos_reply_delay(UNANSWERED);
    assert!(matches!(
        handle.read_library(LibrarySection::Favourites).await,
        Err(Error::HeosConnection(_))
    ));
}

#[tokio::test]
async fn a_library_read_beside_a_playback_command_gets_its_own_reply() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    let handle = playing(&receiver).await;
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    let page = handle.read_library(LibrarySection::Favourites).await;
    assert_eq!(command.await.expect("task"), Ok(()));
    assert_eq!(page.expect("favourites").items[0].name, "Morning");
}

#[tokio::test]
async fn added_favourite_is_listed_and_removed_one_is_gone() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    receiver.set_heos_history(&["Late"], &[]);
    let handle = playing(&receiver).await;
    let late = handle
        .read_library(LibrarySection::History(HistoryKind::Stations))
        .await
        .expect("history")
        .items[0]
        .clone();
    assert_eq!(handle.play_library_item(&late).await, Ok(()));
    assert_eq!(handle.add_favourite().await, Ok(()));
    let names = |page: denon_core::LibraryPage| -> Vec<String> {
        page.items.into_iter().map(|item| item.name).collect()
    };
    let after_add = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("read");
    assert_eq!(names(after_add.clone()), ["Morning", "Late"]);
    assert_eq!(handle.remove_favourite(&after_add.items[1]).await, Ok(()));
    let after_remove = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("read");
    assert_eq!(names(after_remove), ["Morning"]);
}

#[tokio::test]
async fn a_command_reports_when_the_source_leaves_net() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    let item = favourite(&handle, 1).await;
    receiver.set_heos_reply_delay(UNANSWERED);
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.play_library_item(&item).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.inject_line("SITV");
    assert!(command.await.expect("task").is_err());
}

/// A music source list HEOS refused once while the session started stayed empty for the whole
/// connection, and every later library read failed.
#[tokio::test]
async fn a_refused_music_source_list_does_not_block_later_library_reads() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    receiver.fail_heos_command("browse/get_music_sources", "Busy");
    let handle = playing(&receiver).await;
    let page = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("favourites");
    assert_eq!(page.items[0].name, "Morning");
}

/// HEOS saves only the station it plays; with a track playing nothing savable plays.
#[tokio::test]
async fn saving_a_favourite_while_a_track_plays_is_refused() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    receiver.set_heos_media_kind("song");
    let result = handle.add_favourite().await;
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    assert!(
        !receiver
            .heos_library_requests()
            .iter()
            .any(|request| request.contains("set_service_option"))
    );
}

/// Without a media id the removal would name no favourite (`mid=`).
#[tokio::test]
async fn a_favourite_without_media_id_is_not_removed() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let mut item = favourite(&handle, 1).await;
    item.ids.media_id = None;
    let result = handle.remove_favourite(&item).await;
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    assert!(
        !receiver
            .heos_library_requests()
            .iter()
            .any(|request| request.contains("set_service_option"))
    );
}

/// Reading needs no HEOS source: a session that ends while it reads must not fail the read.
#[tokio::test]
async fn a_library_read_survives_the_source_leaving_net() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning"]);
    let handle = playing(&receiver).await;
    receiver.set_heos_reply_delay(SLOW_REPLY);
    let read = tokio::spawn({
        let handle = handle.clone();
        async move { handle.read_library(LibrarySection::Favourites).await }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.inject_line("SITV");
    let page = read.await.expect("task").expect("favourites");
    assert_eq!(page.items[0].name, "Morning");
}

fn played_a_favourite(receiver: &SimulatedReceiver) -> bool {
    receiver
        .heos_library_requests()
        .iter()
        .any(|request| request.starts_with("browse/play_preset"))
}

/// HEOS plays a favourite by its place and sends no event when another controller changes the
/// list: the station that moved up must not start in place of the one chosen.
#[tokio::test]
async fn a_favourite_whose_place_changed_is_not_played() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning", "Evening"]);
    let handle = playing(&receiver).await;
    let item = favourite(&handle, 1).await;
    receiver.set_heos_favourites(&["Evening"]);
    let result = handle.play_library_item(&item).await;
    assert!(result.is_err(), "{result:?}");
    assert!(!played_a_favourite(&receiver));
}

/// Checked before the switch too, so a moved favourite does not change the source for nothing.
#[tokio::test]
async fn switching_to_play_a_moved_favourite_changes_nothing() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning", "Evening"]);
    let handle = online(&receiver, Startup::Full).await;
    let source = handle.snapshot().state.main.source;
    let item = favourite(&handle, 1).await;
    receiver.set_heos_favourites(&["Evening"]);
    let result = handle.select_source_and_play(&item).await;
    assert!(result.is_err(), "{result:?}");
    assert_eq!(handle.snapshot().state.main.source, source);
    assert!(!played_a_favourite(&receiver));
}

/// The check compares the same favourite, not a lookalike: an unchanged list still plays.
#[tokio::test]
async fn an_unchanged_favourite_still_plays_after_the_check() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_favourites(&["Morning", "Evening"]);
    let handle = playing(&receiver).await;
    let item = favourite(&handle, 2).await;
    assert_eq!(handle.play_library_item(&item).await, Ok(()));
    assert!(played_a_favourite(&receiver));
}

/// HEOS announces a changed queue after a favourite too (measured 2026-12-15).
#[tokio::test]
async fn a_queue_edit_right_after_a_favourite_started_is_refused() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_heos_queue(&["A", "B"]);
    let handle = playing(&receiver).await;
    let seen = handle
        .snapshot()
        .state
        .playback
        .expect("playback")
        .queue_revision;
    let item = favourite(&handle, 1).await;
    assert_eq!(handle.play_library_item(&item).await, Ok(()));
    let edit = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
        .await;
    assert!(matches!(edit, Err(Error::QueueChanged(_))), "{edit:?}");
    assert_eq!(receiver.heos_queue(), ["A", "B"]);
}
