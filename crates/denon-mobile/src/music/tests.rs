use std::time::Duration;

use denon_core::SimulatorProfile::X3800h;
use denon_core::{HEOS_REPLY_DEADLINE, HdmiTestRefusal, QuietRefusal, SimulatedMusic};

use super::*;
use crate::test_bench::{Bench, LIVING_ROOM};
use crate::types::ReceiverView;

const TUNEIN: i64 = 3;
const AMAZON: i64 = 13;
const LOCAL_MUSIC: i64 = 1024;
const PICTURE: &str = "http://192.0.2.1/lake.png";
const MOVIE_PLAYER: &str = "SIMPLAY";
const HEOS_CHOSEN: &str = "SINET";

async fn streaming() -> Bench {
    let bench = Bench::online(X3800h).await;
    play_from(&bench, HEOS_CHOSEN).await;
    bench
}

async fn watching_a_film() -> Bench {
    let bench = Bench::online(X3800h).await;
    play_from(&bench, MOVIE_PLAYER).await;
    bench
}

/// The source as after its button on the receiver.
async fn play_from(bench: &Bench, line: &str) {
    bench.receiver.inject_line(line);
    let token = &line[2..];
    let plays = |view: &ReceiverView| {
        let source = view.main.source.as_ref();
        source.is_some_and(|source| source.token == token)
    };
    bench.listener.wait_for(plays).await;
}

fn music(bench: &Bench) -> Music {
    bench.engine.music().unwrap()
}

fn source(id: i64) -> MusicStep {
    let name = "A service".to_owned();
    MusicStep::Source { id, name }
}

fn folder(id: &str) -> MusicStep {
    MusicStep::Folder {
        id: id.to_owned(),
        name: "A folder".to_owned(),
    }
}

fn names(items: &[MusicItem]) -> Vec<&str> {
    items.iter().map(|item| item.name.as_str()).collect()
}

fn songs(numbers: std::ops::RangeInclusive<usize>) -> Vec<SimulatedMusic> {
    numbers
        .map(|number| SimulatedMusic::song(&format!("Song {number}"), &format!("t{number}")))
        .collect()
}

/// What started or queued something, without the reads.
fn plays(bench: &Bench) -> Vec<String> {
    let requests = bench.receiver.heos_library_requests().into_iter();
    let is_play =
        |request: &String| request.contains("/play_") || request.contains("/add_to_queue");
    requests.filter(is_play).collect()
}

async fn favourite_named(music: &Music, name: &str) -> MusicItem {
    let page = music.section(MusicSection::Favourites).await.unwrap();
    let mut items = page.items.into_iter();
    items.find(|item| item.name == name).unwrap()
}

#[test]
fn every_core_error_has_a_reason() {
    let text = || "x".to_owned();
    for (error, online, offline) in [
        (
            Error::Connection(text()),
            MusicError::NoAnswer,
            MusicError::NotConnected,
        ),
        (
            Error::HeosConnection(text()),
            MusicError::NoAnswer,
            MusicError::NotConnected,
        ),
        (
            Error::Unconfirmed { command: text() },
            MusicError::NoAnswer,
            MusicError::NotConnected,
        ),
    ] {
        assert_eq!(music_error(error.clone(), true), online, "{error:?}");
        assert_eq!(music_error(error.clone(), false), offline, "{error:?}");
    }
    for (error, wanted) in [
        (Error::Shutdown, MusicError::NotConnected),
        (Error::HeosSignedOut(text()), MusicError::SignedOut),
        (
            Error::HeosServiceUnavailable(text()),
            MusicError::ServiceSignedOut,
        ),
        (Error::FavouriteMoved(text()), MusicError::Changed),
        (Error::QueueChanged(text()), MusicError::Changed),
        (Error::Superseded, MusicError::OtherSource),
        (
            Error::Unsupported(NOT_ON_HEOS_SOURCE.to_owned()),
            MusicError::OtherSource,
        ),
    ] {
        assert_eq!(music_error(error.clone(), true), wanted, "{error:?}");
    }
    for error in [
        Error::Unsupported(text()),
        Error::OutOfRange(text()),
        Error::DeviceReported(text()),
        Error::DiracSlotsMissing,
        Error::QuietLimit(QuietRefusal::UnknownVolume),
        Error::HdmiTestRefused(HdmiTestRefusal::Offline),
        Error::Unreadable { raw: text() },
        Error::Malformed(text()),
        Error::Configuration(text()),
        Error::SoundModeEntryNotReached(text()),
    ] {
        assert_eq!(music_error(error.clone(), true), failed(error.to_string()));
    }
}

#[tokio::test(start_paused = true)]
async fn a_list_of_the_account_tells_genre_picture_and_what_goes() {
    let bench = streaming().await;
    let stations = vec![SimulatedMusic::station("Radio North (Jazz)", "s1").with_picture(PICTURE)];
    let receiver = &bench.receiver;
    receiver.set_heos_library(LibrarySection::Favourites, stations);
    receiver.set_heos_history(&["Late"], &["Slow River (Live)"]);
    receiver.set_heos_playlists(&["Evening"]);
    let music = music(&bench);
    let favourites = music.section(MusicSection::Favourites).await.unwrap();
    let [favourite] = favourites.items.as_slice() else {
        panic!("{favourites:?}");
    };
    assert_eq!(favourite.title, "Radio North");
    assert_eq!(favourite.genre.as_deref(), Some("Jazz"));
    assert_eq!(favourite.image_url.as_deref(), Some(PICTURE));
    assert!(favourite.can_remove && !favourite.can_queue);
    for (section, name, kind, can_queue) in [
        (
            MusicSection::RecentStations,
            "Late",
            MusicKind::Station,
            false,
        ),
        (
            MusicSection::RecentTracks,
            "Slow River (Live)",
            MusicKind::Track,
            true,
        ),
        (
            MusicSection::Playlists,
            "Evening",
            MusicKind::Playlist,
            true,
        ),
    ] {
        let page = music.section(section).await.unwrap();
        let item = &page.items[0];
        assert_eq!((item.title.as_str(), item.kind), (name, kind));
        assert_eq!((item.can_queue, item.can_remove), (can_queue, false));
        assert_eq!((page.next, page.total), (None, 1));
    }
}

#[tokio::test(start_paused = true)]
async fn a_long_list_of_the_account_says_how_much_is_missing() {
    let bench = streaming().await;
    bench
        .receiver
        .set_heos_library(LibrarySection::Playlists, songs(1..=130));
    let page = music(&bench)
        .section(MusicSection::Playlists)
        .await
        .unwrap();
    assert_eq!((page.items.len(), page.next, page.total), (100, None, 130));
}

#[tokio::test(start_paused = true)]
async fn only_what_can_be_opened_is_a_service() {
    let bench = streaming().await;
    bench.receiver.set_heos_source_picture(TUNEIN, PICTURE);
    let services = music(&bench).sources().await.unwrap();
    let names: Vec<&str> = services
        .iter()
        .map(|service| service.name.as_str())
        .collect();
    assert!(names.contains(&"Local Music"), "{names:?}");
    assert!(
        !names.contains(&"Playlists") && !names.contains(&"AUX Input"),
        "{names:?}"
    );
    let tunein = services
        .iter()
        .find(|service| service.name == "TuneIn")
        .unwrap();
    assert_eq!(tunein.image_url.as_deref(), Some(PICTURE));
    assert!(matches!(tunein.opens, MusicStep::Source { id: TUNEIN, .. }));
}

#[tokio::test(start_paused = true)]
async fn the_steps_of_the_entries_lead_down_to_a_song_that_plays() {
    let bench = streaming().await;
    let music = music(&bench);
    let mut path = vec![source(LOCAL_MUSIC)];
    for name in ["Denon AVC-X3800H", "Albums", "Album 1"] {
        let page = music.browse(&path, 0).await.unwrap();
        let mut items = page.items.into_iter();
        let item = items.find(|item| item.name == name).unwrap();
        path.push(item.opens.unwrap());
    }
    let page = music.browse(&path, 0).await.unwrap();
    assert_eq!(names(&page.items), ["Song 1", "Song 2"]);
    assert!(page.items[0].opens.is_none());
    for how in [
        PlayHow::Now,
        PlayHow::Next,
        PlayHow::AtEnd,
        PlayHow::ReplaceQueue,
    ] {
        music.play(&page.items[1], how, false).await.unwrap();
    }
    let sent = "browse/add_to_queue?pid=1&sid=-1000&cid=usb1/alb/a-1&mid=usb1/all/t-2&aid=";
    let wanted: Vec<String> = (1..=4).map(|action| format!("{sent}{action}")).collect();
    assert_eq!(plays(&bench), wanted);
}

#[tokio::test(start_paused = true)]
async fn steps_that_lead_nowhere_ask_heos_nothing() {
    let bench = streaming().await;
    let server = MusicStep::Server {
        id: -1000,
        name: "A server".to_owned(),
    };
    for path in [
        vec![],
        vec![folder("a")],
        vec![server],
        vec![source(TUNEIN), folder("a"), source(TUNEIN)],
    ] {
        let refused = music(&bench).browse(&path, 0).await;
        assert!(
            matches!(refused, Err(MusicError::Failed { .. })),
            "{path:?}"
        );
    }
    assert!(bench.receiver.heos_library_requests().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_long_folder_comes_in_pages_without_what_is_of_no_use() {
    let bench = streaming().await;
    let mut unusable: Vec<SimulatedMusic> = (0..100)
        .map(|number| SimulatedMusic::unusable(&format!("Nothing {number}")))
        .collect();
    unusable.extend(songs(1..=120));
    bench
        .receiver
        .set_heos_level(TUNEIN, Some("long"), unusable);
    let path = [source(TUNEIN), folder("long")];
    let music = music(&bench);
    let mut page = music.browse(&path, 0).await.unwrap();
    assert_eq!((page.items.len(), page.next), (0, Some(100)));
    page = music.browse(&path, 100).await.unwrap();
    assert_eq!((page.items.len(), page.next), (100, Some(200)));
    page = music.browse(&path, 200).await.unwrap();
    assert_eq!(page.next, None);
    assert_eq!(page.items.last().unwrap().name, "Song 120");
}

#[tokio::test(start_paused = true)]
async fn a_folder_without_an_id_is_left_out() {
    let bench = streaming().await;
    let level = vec![
        SimulatedMusic::folder("Lost", ""),
        SimulatedMusic::folder("Found", "f1"),
    ];
    bench.receiver.set_heos_level(TUNEIN, None, level);
    let page = music(&bench).browse(&[source(TUNEIN)], 0).await.unwrap();
    assert_eq!(names(&page.items), ["Found"]);
}

/// Appended to what is shown, it would list entries a second time.
#[tokio::test(start_paused = true)]
async fn a_page_from_another_place_is_refused() {
    let bench = streaming().await;
    bench
        .receiver
        .set_heos_level(TUNEIN, Some("long"), songs(1..=120));
    bench.receiver.set_heos_page_start(Some(0));
    let path = [source(TUNEIN), folder("long")];
    let music = music(&bench);
    assert!(music.browse(&path, 0).await.is_ok());
    let refused = music.browse(&path, 100).await;
    assert!(
        matches!(refused, Err(MusicError::Failed { .. })),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_service_is_searched_by_each_of_its_kinds() {
    let bench = streaming().await;
    let kinds = [
        (4, "Station", vec![SimulatedMusic::station("Water", "s1")]),
        (
            2,
            "Album",
            vec![SimulatedMusic::album("Open & Water = 1", "a&1")],
        ),
    ];
    bench.receiver.set_heos_searches(TUNEIN, &kinds);
    let music = music(&bench);
    let offered = music.search_kinds(TUNEIN).await.unwrap();
    let offered: Vec<(i64, &str)> = offered
        .iter()
        .map(|kind| (kind.id, kind.name.as_str()))
        .collect();
    assert_eq!(offered, [(4, "Station"), (2, "Album")]);
    assert!(music.search_kinds(LOCAL_MUSIC).await.unwrap().is_empty());
    let hits = music.search(TUNEIN, 2, "& water =", 0).await.unwrap();
    assert_eq!(names(&hits.items), ["Open & Water = 1"]);
    let step = hits.items[0].opens.clone().unwrap();
    assert!(matches!(step, MusicStep::Folder { id, .. } if id == "a&1"));
    let none = music.search(TUNEIN, 4, "fire", 0).await.unwrap();
    assert_eq!((none.items.len(), none.next), (0, None));
}

#[tokio::test(start_paused = true)]
async fn who_has_to_sign_in_is_told_apart() {
    let bench = streaming().await;
    let music = music(&bench);
    let refused = music.browse(&[source(AMAZON)], 0).await;
    assert_eq!(refused, Err(MusicError::ServiceSignedOut));
    let station = favourite_named(&music, "Station One").await;
    bench.receiver.set_heos_signed_in(false);
    let list = music.section(MusicSection::Favourites).await;
    assert_eq!(list, Err(MusicError::SignedOut));
    let play = music.play(&station, PlayHow::Now, false).await;
    assert_eq!(play, Err(MusicError::SignedOut));
}

#[tokio::test(start_paused = true)]
async fn a_silent_heos_is_not_called_a_lost_receiver() {
    let bench = streaming().await;
    let music = music(&bench);
    let slow = HEOS_REPLY_DEADLINE + Duration::from_secs(1);
    bench.receiver.set_heos_reply_delay(slow);
    let list = music.section(MusicSection::Favourites).await;
    assert_eq!(list, Err(MusicError::NoAnswer));
    bench.receiver.set_answering(false);
    bench.receiver.drop_connections();
    bench
        .listener
        .wait_for(|view| view.connection != crate::Connection::Online)
        .await;
    assert!(matches!(
        bench.engine.music(),
        Err(MusicError::NotConnected)
    ));
    let gone = music.section(MusicSection::Favourites).await;
    assert_eq!(gone, Err(MusicError::NotConnected));
}

#[tokio::test(start_paused = true)]
async fn without_a_receiver_there_is_no_music() {
    let bench = Bench::new(X3800h).await;
    assert!(matches!(
        bench.engine.music(),
        Err(MusicError::NotConnected)
    ));
    bench.open(LIVING_ROOM, &bench.listener).await;
    assert!(matches!(
        bench.engine.music(),
        Err(MusicError::NotConnected)
    ));
}

#[tokio::test(start_paused = true)]
async fn another_source_gives_way_only_when_asked() {
    let bench = watching_a_film().await;
    let receiver = &bench.receiver;
    receiver.set_heos_playlists(&["Evening"]);
    let music = music(&bench);
    let station = favourite_named(&music, "Station One").await;
    let playlists = music.section(MusicSection::Playlists).await.unwrap();
    let playlist = &playlists.items[0];
    for item in [&station, playlist] {
        let refused = music.play(item, PlayHow::Now, false).await;
        assert_eq!(refused, Err(MusicError::OtherSource));
    }
    assert_eq!(bench.sent(HEOS_CHOSEN), 0);
    assert!(plays(&bench).is_empty());
    music.play(&station, PlayHow::Now, true).await.unwrap();
    assert_eq!(bench.sent(HEOS_CHOSEN), 1);
    assert_eq!(plays(&bench), ["browse/play_preset?pid=1&preset=1"]);
    play_from(&bench, MOVIE_PLAYER).await;
    music.play(playlist, PlayHow::AtEnd, true).await.unwrap();
    assert_eq!(
        plays(&bench)[1],
        "browse/add_to_queue?pid=1&sid=1025&cid=playlist-1&aid=3"
    );
}

#[tokio::test(start_paused = true)]
async fn a_favourite_at_another_place_is_not_played() {
    let bench = watching_a_film().await;
    bench.receiver.set_heos_favourites(&["Morning", "Evening"]);
    let music = music(&bench);
    let evening = favourite_named(&music, "Evening").await;
    bench.receiver.set_heos_favourites(&["Evening"]);
    let refused = music.play(&evening, PlayHow::Now, true).await;
    assert_eq!(refused, Err(MusicError::Changed));
    assert_eq!(bench.sent(HEOS_CHOSEN), 0);
    assert!(plays(&bench).is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_receiver_that_is_off_stays_off() {
    let bench = watching_a_film().await;
    let music = music(&bench);
    let station = favourite_named(&music, "Station One").await;
    bench.receiver.set_standby(true);
    bench
        .listener
        .wait_for(|view| view.main.power == Some(false))
        .await;
    let play = music.play(&station, PlayHow::Now, true).await;
    assert_eq!(play, Err(MusicError::ReceiverOff));
    assert_eq!(music.save_station().await, Err(MusicError::ReceiverOff));
    assert_eq!(bench.sent(HEOS_CHOSEN), 0);
}

#[tokio::test(start_paused = true)]
async fn a_station_is_saved_and_removed_again() {
    let bench = streaming().await;
    bench.receiver.set_heos_history(&["Late"], &[]);
    let music = music(&bench);
    let recent = music.section(MusicSection::RecentStations).await.unwrap();
    let late = &recent.items[0];
    music.play(late, PlayHow::Now, false).await.unwrap();
    music.save_station().await.unwrap();
    let saved = favourite_named(&music, "Late").await;
    assert!(matches!(
        music.remove_favourite(late).await,
        Err(MusicError::Failed { .. })
    ));
    music.remove_favourite(&saved).await.unwrap();
    let page = music.section(MusicSection::Favourites).await.unwrap();
    assert_eq!(names(&page.items), ["Station One"]);
}
