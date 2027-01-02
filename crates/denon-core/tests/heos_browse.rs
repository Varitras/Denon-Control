//! Browsing, searching and playing HEOS music sources through the handle.

use std::time::Duration;

use denon_core::{
    BrowseEntry, BrowseEntryKind, BrowseLocation, ConnectionState, DeviceConfiguration, Error,
    Event, KnownSource, QueueMode, Receiver, ReceiverHandle, SimulatedReceiver, SimulatorProfile,
    Source, Startup,
};
use denon_protocol::{Changed, PlaybackCommand, QueueCommand};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;

const DEADLINE: Duration = Duration::from_secs(30);
const UNANSWERED: Duration = Duration::from_secs(4);
const SLOW_REPLY: Duration = Duration::from_millis(1500);
const IN_FLIGHT: Duration = Duration::from_millis(300);
const NET: Source = Source::Known(KnownSource::Network);
const TUNEIN: i64 = 3;
const AMAZON: i64 = 13;
const LOCAL_MUSIC: i64 = 1024;
const STATION_CRITERION: i64 = 4;

fn device(receiver: &SimulatedReceiver) -> DeviceConfiguration {
    DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    }
}

async fn wait_for(events: &mut broadcast::Receiver<Event>, wanted: impl Fn(&Event) -> bool) {
    let search = async {
        loop {
            match events.recv().await {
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
    wait_for(&mut events, |event| {
        let Event::Changed(Changed::Playback(Some(playback))) = event else {
            return false;
        };
        playback.mode.is_some() && playback.queue_revision > 0
    })
    .await;
    handle
}

async fn trending(handle: &ReceiverHandle) -> (BrowseLocation, BrowseEntry) {
    let tunein = BrowseLocation::source(TUNEIN, "TuneIn");
    let top = handle.browse(&tunein, 0).await.expect("TuneIn");
    let folder = top
        .entries
        .iter()
        .find(|entry| entry.name == "Trending")
        .expect("Trending");
    let level = tunein.entered(folder).expect("a container");
    let page = handle.browse(&level, 0).await.expect("Trending level");
    (level, page.entries[0].clone())
}

async fn usb_song(handle: &ReceiverHandle) -> BrowseEntry {
    let local = BrowseLocation::source(LOCAL_MUSIC, "Local Music");
    let servers = handle.browse(&local, 0).await.expect("servers");
    let server = local.entered(&servers.entries[0]).expect("server");
    let top = handle.browse(&server, 0).await.expect("server top");
    let all = server.entered(&top.entries[0]).expect("All");
    handle.browse(&all, 0).await.expect("songs").entries[0].clone()
}

fn played(receiver: &SimulatedReceiver) -> Vec<String> {
    receiver
        .heos_library_requests()
        .into_iter()
        .filter(|request| request.contains("play_stream") || request.contains("add_to_queue"))
        .collect()
}

#[tokio::test]
async fn sources_are_read_on_any_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let sources = handle.music_sources().await.expect("sources");
    let browsable: Vec<&str> = sources
        .iter()
        .filter(|source| source.is_browsable())
        .map(|source| source.name.as_str())
        .collect();
    assert!(browsable.contains(&"TuneIn") && browsable.contains(&"Local Music"));
}

#[tokio::test]
async fn a_level_opens_and_goes_back() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let (level, first) = trending(&handle).await;
    assert_eq!(first.kind, BrowseEntryKind::Station);
    let back = level.back().expect("the top level");
    let top = handle.browse(&back, 0).await.expect("top again");
    assert!(top.entries.iter().any(|entry| entry.name == "Trending"));
}

#[tokio::test]
async fn load_more_reads_the_next_page() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let names: Vec<String> = (1..=120).map(|number| format!("Jazz {number}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    receiver.set_heos_search_results(TUNEIN, &names);
    let handle = online(&receiver, Startup::Commands).await;
    let first = handle
        .search(TUNEIN, STATION_CRITERION, "jazz", 0)
        .await
        .expect("page 1");
    let second = handle
        .search(TUNEIN, STATION_CRITERION, "jazz", first.entries.len())
        .await
        .expect("page 2");
    assert_eq!((first.entries.len(), first.total), (100, 120));
    assert_eq!((second.start, second.entries.len()), (100, 20));
}

#[tokio::test]
async fn a_search_finds_stations_in_pages() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let criteria = handle.search_criteria(TUNEIN).await.expect("criteria");
    assert_eq!(criteria[0].id, STATION_CRITERION);
    let hits = handle
        .search(TUNEIN, criteria[0].id, "Jazz", 0)
        .await
        .expect("hits");
    assert_eq!(hits.entries[0].kind, BrowseEntryKind::Station);
}

#[tokio::test]
async fn an_entry_plays_on_the_heos_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    let (_, station) = trending(&handle).await;
    assert_eq!(
        handle.play_entry(&station, QueueMode::PlayNow).await,
        Ok(())
    );
    assert_eq!(
        played(&receiver),
        ["browse/play_stream?pid=1&sid=3&cid=tunein-trending&mid=s110052&name=CNBC"]
    );
}

#[tokio::test]
async fn play_is_refused_off_the_heos_source() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let (_, station) = trending(&handle).await;
    assert!(matches!(
        handle.play_entry(&station, QueueMode::PlayNow).await,
        Err(Error::Unsupported(_))
    ));
    assert!(played(&receiver).is_empty());
}

#[tokio::test]
async fn switch_and_play_starts_the_entry_on_net() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Full).await;
    let song = usb_song(&handle).await;
    assert_eq!(
        handle
            .select_source_and_play_entry(&song, QueueMode::PlayNow)
            .await,
        Ok(())
    );
    assert_eq!(handle.snapshot().state.main.source, Some(NET));
    assert_eq!(played(&receiver).len(), 1);
}

#[tokio::test]
async fn each_queue_mode_reaches_the_receiver() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    let song = usb_song(&handle).await;
    for mode in [
        QueueMode::PlayNow,
        QueueMode::PlayNext,
        QueueMode::AddToEnd,
        QueueMode::ReplaceAndPlay,
    ] {
        assert_eq!(handle.play_entry(&song, mode).await, Ok(()), "{mode:?}");
    }
    let actions: Vec<String> = played(&receiver)
        .iter()
        .map(|request| request.rsplit("aid=").next().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(actions, ["1", "2", "3", "4"]);
}

/// Amazon without a sign-in refused its top level with `eid=12` (2026-11-15).
#[tokio::test]
async fn a_refusing_service_is_reported_as_such() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    let result = handle
        .browse(&BrowseLocation::source(AMAZON, "Amazon"), 0)
        .await;
    assert!(
        matches!(&result, Err(Error::HeosServiceUnavailable(text)) if text.contains("System error")),
        "{result:?}"
    );
}

#[tokio::test]
async fn an_unanswered_browse_times_out() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Commands).await;
    receiver.set_heos_reply_delay(UNANSWERED);
    assert!(matches!(
        handle
            .browse(&BrowseLocation::source(TUNEIN, "TuneIn"), 0)
            .await,
        Err(Error::HeosConnection(_))
    ));
}

#[tokio::test]
async fn a_browse_beside_a_playback_command_gets_its_own_reply() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    let command = tokio::spawn({
        let handle = handle.clone();
        async move { handle.control_playback(PlaybackCommand::Play).await }
    });
    let top = handle
        .browse(&BrowseLocation::source(TUNEIN, "TuneIn"), 0)
        .await;
    assert_eq!(command.await.expect("task"), Ok(()));
    assert!(
        top.expect("top")
            .entries
            .iter()
            .any(|entry| entry.name == "Trending")
    );
}

#[tokio::test]
async fn a_browse_survives_the_source_leaving_net() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = playing(&receiver).await;
    receiver.set_heos_reply_delay(SLOW_REPLY);
    let read = tokio::spawn({
        let handle = handle.clone();
        async move {
            handle
                .browse(&BrowseLocation::source(TUNEIN, "TuneIn"), 0)
                .await
        }
    });
    tokio::time::sleep(IN_FLIGHT).await;
    receiver.inject_line("SITV");
    let top = read.await.expect("task").expect("top");
    assert!(top.entries.iter().any(|entry| entry.name == "Trending"));
}

/// An artist hit only opens; playing it sent `add_to_queue` and returned the device's raw error.
/// It is refused before anything is sent, the switch to NET included.
#[tokio::test]
async fn an_entry_that_only_opens_is_refused_before_sending() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = online(&receiver, Startup::Full).await;
    let local = BrowseLocation::source(LOCAL_MUSIC, "Local Music");
    let servers = handle.browse(&local, 0).await.expect("servers");
    let server = local.entered(&servers.entries[0]).expect("server");
    let top = handle.browse(&server, 0).await.expect("server top");
    let folder = top.entries[0].clone();
    assert!(!folder.playable, "{folder:?}");
    let start = handle.snapshot().state.main.source;
    let refused = handle
        .select_source_and_play_entry(&folder, QueueMode::PlayNow)
        .await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    assert_eq!(handle.snapshot().state.main.source, start);
    let playing = playing(&receiver).await;
    let refused = playing.play_entry(&folder, QueueMode::PlayNow).await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    assert!(played(&receiver).is_empty(), "{:?}", played(&receiver));
}

/// Playing with the queue A, B, C shown; also returns the revision it is shown under.
async fn playing_three_tracks(receiver: &SimulatedReceiver) -> (ReceiverHandle, u64) {
    receiver.set_heos_queue(&["A", "B", "C"]);
    let handle = playing(receiver).await;
    let playback = handle.snapshot().state.playback.expect("playback");
    assert_eq!(playback.queue.len(), 3);
    (handle, playback.queue_revision)
}

/// The edit was made on the queue shown before the music started, whose places name other
/// tracks afterwards.
#[tokio::test]
async fn an_edit_made_while_music_starts_is_refused_instead_of_hitting_a_new_track() {
    for mode in [
        QueueMode::PlayNow,
        QueueMode::PlayNext,
        QueueMode::ReplaceAndPlay,
    ] {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (handle, seen) = playing_three_tracks(&receiver).await;
        let song = usb_song(&handle).await;
        receiver.set_heos_reply_delay(SLOW_REPLY);
        let play = tokio::spawn({
            let handle = handle.clone();
            async move { handle.play_entry(&song, mode).await }
        });
        tokio::time::sleep(IN_FLIGHT).await;
        let edit = tokio::spawn({
            let handle = handle.clone();
            async move {
                handle
                    .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
                    .await
            }
        });
        assert_eq!(play.await.expect("task"), Ok(()), "{mode:?}");
        receiver.set_heos_reply_delay(Duration::ZERO);
        let result = edit.await.expect("task");
        assert!(
            matches!(result, Err(Error::QueueChanged(_))),
            "{mode:?}: {result:?}"
        );
        assert!(receiver.heos_queue_requests().is_empty(), "{mode:?}");
    }
}

#[tokio::test]
async fn a_queue_replaced_without_an_event_is_read_again() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, _) = playing_three_tracks(&receiver).await;
    let song = usb_song(&handle).await;
    receiver.set_heos_queue_events(false);
    let mut events = handle.subscribe();
    assert_eq!(
        handle.play_entry(&song, QueueMode::ReplaceAndPlay).await,
        Ok(())
    );
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::Playback(Some(playback)))
            if playback.queue.len() == 1 && !playback.queue_stale)
    })
    .await;
}

/// The old places stay locked when the new queue cannot be read.
#[tokio::test]
async fn a_replaced_queue_that_cannot_be_read_takes_no_position() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, seen) = playing_three_tracks(&receiver).await;
    let song = usb_song(&handle).await;
    receiver.set_heos_queue_events(false);
    receiver.fail_heos_command("player/get_queue", "Busy");
    let mut events = handle.subscribe();
    assert_eq!(
        handle.play_entry(&song, QueueMode::ReplaceAndPlay).await,
        Ok(())
    );
    let edit = handle
        .control_queue(QueueCommand::Remove { queue_id: 1 }, Some(seen))
        .await;
    assert!(matches!(edit, Err(Error::QueueChanged(_))), "{edit:?}");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::Playback(Some(playback))) if playback.queue_stale)
    })
    .await;
    assert_eq!(receiver.heos_queue(), ["Song 1"]);
}

/// Right after connecting some twenty seconds of queries are still to be sent; the first list of
/// music waited for all of them.
#[tokio::test]
async fn the_music_opens_while_the_receiver_is_still_being_read() {
    for source in ["SITV", "SINET"] {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.change_unseen(source);
        let handle = online(&receiver, Startup::Full).await;
        let asked = tokio::time::Instant::now();
        let sources = handle.music_sources().await;
        assert!(sources.is_ok(), "{source:?}: {sources:?}");
        let waited = asked.elapsed();
        assert!(waited < SLOW_REPLY, "{source:?}: {waited:?}");
    }
}
