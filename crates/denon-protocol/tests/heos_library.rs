//! The HEOS library (favourites, history, playlists) as captured on 2026-11-14 (X3800H; player id
//! replaced by 1). `heos_library_history_tracks_synthetic.json` and
//! `heos_library_playlists_synthetic.json` are shaped after the HEOS CLI specification: the
//! account had no history tracks and no playlists to measure.

use denon_protocol::{
    HeosMessage, HistoryKind, LIBRARY_DISPLAY_LIMIT, LibraryItem, LibraryItemKind, LibraryRequest,
    LibrarySection, MusicSources, heos_library_page, heos_music_sources, parse_heos_line,
};

const OWN_PLAYER: i64 = 1;

fn fixture(name: &str) -> HeosMessage {
    let path = format!(
        "{}/tests/fixtures/http/{name}",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    parse_heos_line(&std::fs::read_to_string(path).expect("fixture")).expect("HEOS line")
}

fn sources() -> MusicSources {
    let names = heos_music_sources(&fixture("heos_get_music_sources.json")).expect("sources");
    MusicSources::from_names(&names).expect("library sources")
}

fn page(name: &str, section: LibrarySection) -> Vec<LibraryItem> {
    heos_library_page(&fixture(name), section, &sources())
        .expect("page")
        .items
}

#[test]
fn music_sources_name_favourites_history_and_playlists() {
    let sources = sources();
    assert_eq!(
        (sources.favourites, sources.history, sources.playlists),
        (1028, 1026, 1025)
    );
}

#[test]
fn favourites_are_stations_numbered_by_their_place() {
    let items = page("heos_library_favourites.json", LibrarySection::Favourites);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Station One");
    assert_eq!(items[0].kind, LibraryItemKind::Station);
    assert_eq!(items[0].ids.preset, Some(1));
    assert_eq!(items[0].ids.media_id.as_deref(), Some("s100001"));
}

/// The library shows them beside the names; an empty address is none.
#[test]
fn items_keep_the_picture_heos_names() {
    let favourites = page("heos_library_favourites.json", LibrarySection::Favourites);
    let picture = favourites[0].image_url.as_deref();
    assert_eq!(picture, Some("http://images.example/station-one.png"));
    let stations = LibrarySection::History(HistoryKind::Stations);
    let heard = page("heos_library_history_stations.json", stations);
    assert_eq!(heard[0].image_url, None);
}

#[test]
fn history_stations_come_from_their_container() {
    let items = page(
        "heos_library_history_stations.json",
        LibrarySection::History(HistoryKind::Stations),
    );
    assert_eq!(items.len(), 3);
    assert_eq!(items[1].name, "Station Two");
    assert_eq!(items[1].ids.source_id, 1026);
    assert_eq!(items[1].ids.container_id.as_deref(), Some("STATIONS"));
    assert_eq!(items[1].ids.preset, None);
}

#[test]
fn empty_lists_read_as_empty() {
    let tracks = page(
        "heos_library_history_tracks_empty.json",
        LibrarySection::History(HistoryKind::Tracks),
    );
    let playlists = page(
        "heos_library_playlists_empty.json",
        LibrarySection::Playlists,
    );
    assert!(tracks.is_empty() && playlists.is_empty());
}

#[test]
fn unplayable_entries_are_left_out() {
    let playlists = page(
        "heos_library_playlists_synthetic.json",
        LibrarySection::Playlists,
    );
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].kind, LibraryItemKind::Playlist);
    assert_eq!(playlists[0].ids.container_id.as_deref(), Some("101"));
}

#[test]
fn a_list_beyond_the_limit_counts_the_rest() {
    let entries: Vec<String> = (0..LIBRARY_DISPLAY_LIMIT)
        .map(|index| {
            format!(
                r#"{{"container":"no","mid":"s{index}","type":"station","playable":"yes","name":"Station {index}"}}"#
            )
        })
        .collect();
    let line = format!(
        r#"{{"heos":{{"command":"browse/browse","result":"success","message":"sid=1028&range=0,99&returned=100&count=137"}},"payload":[{}]}}"#,
        entries.join(",")
    );
    let message = parse_heos_line(&line).expect("HEOS line");
    let page = heos_library_page(&message, LibrarySection::Favourites, &sources()).expect("page");
    assert_eq!(page.items.len(), LIBRARY_DISPLAY_LIMIT);
    assert_eq!(page.total, 137);
}

#[test]
fn each_item_kind_plays_with_its_request() {
    let favourite = &page("heos_library_favourites.json", LibrarySection::Favourites)[0];
    let station = &page(
        "heos_library_history_stations.json",
        LibrarySection::History(HistoryKind::Stations),
    )[1];
    let track = &page(
        "heos_library_history_tracks_synthetic.json",
        LibrarySection::History(HistoryKind::Tracks),
    )[0];
    let playlist = &page(
        "heos_library_playlists_synthetic.json",
        LibrarySection::Playlists,
    )[0];
    let request = |item: &LibraryItem| LibraryRequest::Play(item.clone()).request(OWN_PLAYER);
    // Measured 2026-11-14.
    assert_eq!(request(favourite), "browse/play_preset?pid=1&preset=1");
    assert_eq!(
        request(station),
        "browse/play_stream?pid=1&sid=1026&cid=STATIONS&mid=s100002&name=Station Two"
    );
    // HEOS CLI specification, "play now".
    assert_eq!(
        request(track),
        "browse/add_to_queue?pid=1&sid=1026&cid=TRACKS&mid=track-1&aid=1"
    );
    assert_eq!(
        request(playlist),
        "browse/add_to_queue?pid=1&sid=1025&cid=101&aid=1"
    );
}

#[test]
fn a_name_with_an_ampersand_is_escaped_in_the_request() {
    let mut station = page(
        "heos_library_history_stations.json",
        LibrarySection::History(HistoryKind::Stations),
    )[1]
    .clone();
    station.name = "Rock & Roll = 100%".to_owned();
    assert_eq!(
        LibraryRequest::Play(station).request(OWN_PLAYER),
        "browse/play_stream?pid=1&sid=1026&cid=STATIONS&mid=s100002&name=Rock %26 Roll %3D 100%25"
    );
}

#[test]
fn add_and_remove_favourite_requests_match_the_device() {
    let station = page(
        "heos_library_history_stations.json",
        LibrarySection::History(HistoryKind::Stations),
    )[1]
    .clone();
    assert_eq!(
        LibraryRequest::AddFavourite.request(OWN_PLAYER),
        "browse/set_service_option?option=19&pid=1"
    );
    assert_eq!(
        LibraryRequest::RemoveFavourite(station).request(OWN_PLAYER),
        "browse/set_service_option?option=20&mid=s100002"
    );
}

#[test]
fn browse_requests_read_one_page_up_to_the_limit() {
    let sources = sources();
    assert_eq!(
        LibraryRequest::browse(&sources, LibrarySection::Favourites).request(OWN_PLAYER),
        "browse/browse?sid=1028&range=0,99"
    );
    assert_eq!(
        LibraryRequest::browse(&sources, LibrarySection::History(HistoryKind::Tracks))
            .request(OWN_PLAYER),
        "browse/browse?sid=1026&cid=TRACKS&range=0,99"
    );
}

/// HEOS ends a command at a line break: a station name holding one would send the rest of the
/// name as a second command.
#[test]
fn a_station_name_with_a_line_break_stays_one_heos_command() {
    let item = LibraryItem {
        name: "Two\r\nLines\u{7}".to_owned(),
        kind: LibraryItemKind::Station,
        ids: denon_protocol::LibraryIds {
            source_id: 1026,
            container_id: Some("STATIONS".to_owned()),
            media_id: Some("s1".to_owned()),
            preset: None,
        },
        image_url: None,
    };
    let request = LibraryRequest::Play(item).request(OWN_PLAYER);
    assert!(!request.chars().any(char::is_control), "{request:?}");
    assert!(request.ends_with("&name=Two  Lines "), "{request}");
}

/// "+ n more" counted entries HEOS marks as not playable, which never appear in the list.
#[test]
fn unplayable_entries_are_not_counted_as_more() {
    let message = fixture("heos_library_playlists_synthetic.json");
    let page = heos_library_page(&message, LibrarySection::Playlists, &sources()).expect("page");
    assert_eq!(page.total, page.items.len());
}

/// `add_to_queue` with only the TRACKS container would queue every track of the history.
#[test]
fn a_history_track_without_a_media_id_is_left_out() {
    let message = parse_heos_line(
        r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=1026&cid=TRACKS&range=0,99&returned=2&count=2"}, "payload": [{"container": "no", "type": "song", "playable": "yes", "name": "No id"}, {"container": "no", "type": "song", "mid": "t-2", "playable": "yes", "name": "With id"}]}"#,
    )
    .expect("HEOS line");
    let page = heos_library_page(
        &message,
        LibrarySection::History(HistoryKind::Tracks),
        &sources(),
    )
    .expect("page");
    let names: Vec<&str> = page.items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, ["With id"]);
}
