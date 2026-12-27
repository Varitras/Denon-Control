//! Browsing and searching HEOS music sources as captured on 2026-11-15 (X3800H). TuneIn ids
//! carry a made-up serial; the USB stick's names, media id and source id are made up, its
//! structure is as measured.

use denon_protocol::{
    BrowseContainer, BrowseEntryKind, BrowseLocation, BrowseRequest, HeosMessage, LibraryIds,
    LibrarySection, MusicSourceKind, MusicSources, QueueMode, heos_browse_page, heos_library_page,
    heos_music_source_list, heos_music_sources, heos_search_criteria, heos_search_page,
    parse_heos_line,
};

const OWN_PLAYER: i64 = 1;
const TUNEIN: i64 = 3;
const USB_SERVER: i64 = -1000;

fn fixture(name: &str) -> HeosMessage {
    let path = format!(
        "{}/tests/fixtures/http/{name}",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    parse_heos_line(&std::fs::read_to_string(path).expect("fixture")).expect("HEOS line")
}

fn top(source_id: i64, source_name: &str) -> BrowseLocation {
    BrowseLocation::source(source_id, source_name)
}

fn usb_level(id: &str, name: &str) -> BrowseLocation {
    top(USB_SERVER, "Denon AVC-X3800H").opened(BrowseContainer {
        id: id.to_owned(),
        name: name.to_owned(),
    })
}

#[test]
fn music_sources_list_every_reported_source() {
    let sources = heos_music_source_list(&fixture("heos_get_music_sources.json")).expect("sources");
    let tunein = sources
        .iter()
        .find(|source| source.id == TUNEIN)
        .expect("TuneIn");
    assert_eq!(tunein.name, "TuneIn");
    assert_eq!(tunein.kind, MusicSourceKind::Service);
    assert!(!tunein.available);
    let local = sources
        .iter()
        .find(|source| source.id == 1024)
        .expect("Local Music");
    assert_eq!(local.kind, MusicSourceKind::Server);
}

/// The address stays as sent: a decoded one with a title in its path would no longer be found.
#[test]
fn sources_and_entries_keep_their_picture() {
    let picture = "http://images.example/a%20title%2Fb.png?v=1";
    let listed = |fields: &str| format!(r#"[{{{fields}, "image_url": "{picture}"}}]"#);
    let sources = reply(&format!(
        r#"{{"heos": {{"command": "browse/get_music_sources", "result": "success", "message": ""}}, "payload": {}}}"#,
        listed(r#""name": "TuneIn", "type": "music_service", "sid": 3"#)
    ));
    let sources = heos_music_source_list(&sources).unwrap();
    assert_eq!(sources[0].image_url.as_deref(), Some(picture));
    let level = reply(&format!(
        r#"{{"heos": {{"command": "browse/browse", "result": "success", "message": "sid=3&returned=1&count=1"}}, "payload": {}}}"#,
        listed(r#""name": "Station", "type": "station", "playable": "yes", "mid": "s1""#)
    ));
    let level = heos_browse_page(&level, &top(3, "TuneIn")).unwrap();
    assert_eq!(level.entries[0].image_url.as_deref(), Some(picture));
    let trending = heos_browse_page(
        &fixture("heos_browse_tunein_trending.json"),
        &top(3, "TuneIn"),
    );
    assert_eq!(trending.unwrap().entries[0].image_url, None);
}

#[test]
fn library_sources_and_inputs_are_not_browsable() {
    let sources = heos_music_source_list(&fixture("heos_get_music_sources.json")).expect("sources");
    let browsable: Vec<&str> = sources
        .iter()
        .filter(|source| source.is_browsable())
        .map(|source| source.name.as_str())
        .collect();
    assert!(browsable.contains(&"TuneIn"));
    assert!(browsable.contains(&"Local Music"));
    for hidden in ["Favorites", "History", "Playlists", "AUX Input"] {
        assert!(!browsable.contains(&hidden), "{hidden}");
    }
}

#[test]
fn a_level_parses_containers_and_playable_entries() {
    let page = heos_browse_page(
        &fixture("heos_browse_tunein_trending.json"),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("page");
    assert_eq!(page.entries.len(), 77);
    let first = &page.entries[0];
    assert_eq!(first.name, "CNBC");
    assert_eq!(first.kind, BrowseEntryKind::Station);
    assert!(first.playable && !first.container);
    let folders = heos_browse_page(
        &fixture("heos_browse_usb_folders.json"),
        &usb_level("m-usb1/fol", "Browse Folders"),
    )
    .expect("folders");
    let folder = &folders.entries[0];
    assert!(folder.container && folder.playable, "{folder:?}");
    assert_eq!(
        folder.ids.container_id.as_deref(),
        Some("m-usb1/fol/Folder 1")
    );
}

/// HEOS answered TuneIn's top level with `returned=9&count=0`.
#[test]
fn a_page_reports_its_start_and_total() {
    let top_level = heos_browse_page(
        &fixture("heos_browse_tunein_top.json"),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("top");
    assert_eq!(top_level.entries.len(), 9);
    assert_eq!(top_level.total, 9);
    let second =
        heos_search_page(&fixture("heos_browse_search_page2.json"), TUNEIN).expect("page 2");
    assert_eq!(second.start, 10);
    assert_eq!(second.total, 86);
}

/// Measured on the USB stick: only `%`, `&` and `=` may be escaped; a quoted `/` broke every level.
#[test]
fn a_container_id_with_reserved_characters_is_escaped_once() {
    let location = top(USB_SERVER, "USB").opened(BrowseContainer {
        id: "m-1/fol/A & B=C 50%".to_owned(),
        name: "A & B".to_owned(),
    });
    let request = BrowseRequest::Browse { location, start: 0 }.request(OWN_PLAYER);
    assert_eq!(
        request,
        "browse/browse?sid=-1000&cid=m-1/fol/A %26 B%3DC 50%25&range=0,99"
    );
}

#[test]
fn search_criteria_are_read_with_their_wildcard_flag() {
    let criteria =
        heos_search_criteria(&fixture("heos_browse_search_criteria.json")).expect("criteria");
    assert_eq!(criteria.len(), 1);
    assert_eq!(criteria[0].id, 4);
    assert_eq!(criteria[0].name, "Station");
    assert!(!criteria[0].wildcard);
}

#[test]
fn a_search_asks_with_the_criterion_and_range() {
    let request = BrowseRequest::Search {
        source_id: TUNEIN,
        criterion_id: 4,
        text: "Jazz & Blues".to_owned(),
        start: 100,
    }
    .request(OWN_PLAYER);
    assert_eq!(
        request,
        "browse/search?sid=3&search=Jazz %26 Blues&scid=4&range=100,199"
    );
}

#[test]
fn each_queue_mode_sends_its_add_to_queue_action() {
    let songs = heos_browse_page(
        &fixture("heos_browse_usb_songs.json"),
        &usb_level("m-usb1/all", "All"),
    )
    .expect("songs");
    let song = songs.entries[0].clone();
    for (mode, action) in [
        (QueueMode::PlayNow, 1),
        (QueueMode::PlayNext, 2),
        (QueueMode::AddToEnd, 3),
        (QueueMode::ReplaceAndPlay, 4),
    ] {
        let request = BrowseRequest::Play {
            entry: song.clone(),
            mode,
        }
        .request(OWN_PLAYER);
        let media = song.ids.media_id.as_deref().expect("mid");
        assert_eq!(
            request,
            format!("browse/add_to_queue?pid=1&sid=-1000&cid=m-usb1/all&mid={media}&aid={action}")
        );
    }
}

/// Measured 2026-11-15: a station from a level plays with its parent container.
#[test]
fn a_station_plays_with_play_stream() {
    let location = top(TUNEIN, "TuneIn").opened(BrowseContainer {
        id: "trending".to_owned(),
        name: "Trending".to_owned(),
    });
    let page =
        heos_browse_page(&fixture("heos_browse_tunein_trending.json"), &location).expect("page");
    let request = BrowseRequest::Play {
        entry: page.entries[0].clone(),
        mode: QueueMode::AddToEnd,
    }
    .request(OWN_PLAYER);
    assert_eq!(
        request,
        "browse/play_stream?pid=1&sid=3&cid=trending&mid=s110052&name=CNBC"
    );
}

#[test]
fn back_from_the_top_level_leaves_the_source() {
    let level = usb_level("m-1/all", "All");
    let back = level.back().expect("top level");
    assert!(back.containers.is_empty());
    assert_eq!(back.back(), None);
}

/// Library pages count only playable entries: unplayable ones are not counted as more.
#[test]
fn the_library_page_keeps_its_counts_after_the_shared_helper() {
    let names = heos_music_sources(&fixture("heos_get_music_sources.json")).expect("sources");
    let sources = MusicSources::from_names(&names).expect("library sources");
    let page = heos_library_page(
        &fixture("heos_library_playlists_synthetic.json"),
        LibrarySection::Playlists,
        &sources,
    )
    .expect("page");
    assert_eq!((page.items.len(), page.total), (1, 1));
}

#[test]
fn a_refused_service_is_a_failed_reply() {
    assert!(heos_browse_page(&fixture("heos_browse_refused.json"), &top(13, "Amazon")).is_err());
}

#[test]
fn entries_reuse_the_library_ids() {
    let ids = LibraryIds {
        source_id: TUNEIN,
        container_id: None,
        media_id: Some("s110052".to_owned()),
        preset: None,
    };
    let page = heos_search_page(&fixture("heos_browse_search_page2.json"), TUNEIN).expect("page");
    assert_eq!(page.entries[0].ids.source_id, ids.source_id);
    assert_eq!(page.entries[0].ids.preset, None);
}

fn reply(json: &str) -> HeosMessage {
    parse_heos_line(json).expect("HEOS line")
}

/// An entry that neither opens nor plays is left out, but HEOS still counts it: the next page
/// must start after it, or its neighbours would be listed twice.
#[test]
fn load_more_after_left_out_entries_starts_where_heos_left_off() {
    let page = heos_browse_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=3&range=0,99&returned=3&count=5"}, "payload": [{"container": "no", "type": "station", "mid": "s1", "playable": "yes", "name": "One"}, {"container": "no", "type": "link", "playable": "no", "name": "Text only"}, {"container": "no", "type": "station", "mid": "s3", "playable": "yes", "name": "Three"}]}"#,
        ),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("page");
    assert_eq!(page.entries.len(), 2);
    assert_eq!((page.next, page.remaining()), (3, 2));
}

/// A reply that lists nothing cannot move on, however much HEOS counts.
#[test]
fn a_page_that_lists_nothing_offers_no_more() {
    let page = heos_browse_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=3&range=10,109&returned=0&count=40"}, "payload": []}"#,
        ),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("page");
    assert_eq!(page.remaining(), 0);
}

/// HEOS sends `&` in names as `%26` (TuneIn "News %26 Talk", measured 2026-11-15).
#[test]
fn browse_names_arrive_unescaped() {
    let page = heos_browse_page(
        &fixture("heos_browse_tunein_top.json"),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("top");
    let names: Vec<&str> = page
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert!(names.contains(&"News & Talk"), "{names:?}");
    let hits = heos_search_page(&fixture("heos_browse_search_page2.json"), TUNEIN).expect("hits");
    assert!(hits.entries.iter().all(|entry| !entry.name.contains("%26")));
}

/// The library lists share HEOS's escaping of names (unmeasured there; the rule is the browse one).
#[test]
fn library_names_arrive_unescaped() {
    let names = heos_music_sources(&fixture("heos_get_music_sources.json")).expect("sources");
    let sources = MusicSources::from_names(&names).expect("library sources");
    let page = heos_library_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=1025&range=0,99&returned=1&count=1"}, "payload": [{"container": "yes", "type": "playlist", "cid": "101", "playable": "yes", "name": "Rock %26 Roll"}]}"#,
        ),
        LibrarySection::Playlists,
        &sources,
    )
    .expect("page");
    assert_eq!(page.items[0].name, "Rock & Roll");
}

/// `add_to_queue` needs the container a track was listed in; a search has none, so such a hit
/// cannot be played (from the HEOS CLI specification; TuneIn search returned stations only).
#[test]
fn a_search_hit_without_a_container_plays_only_as_a_station() {
    let hits = heos_search_page(
        &reply(
            r#"{"heos": {"command": "browse/search", "result": "success", "message": "sid=-1000&search=song&scid=1&range=0,99&returned=2&count=2"}, "payload": [{"container": "no", "type": "song", "mid": "t-1", "playable": "yes", "name": "Song 1"}, {"container": "no", "type": "station", "mid": "s1", "playable": "yes", "name": "Station 1"}]}"#,
        ),
        USB_SERVER,
    )
    .expect("hits");
    let names: Vec<&str> = hits
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(names, ["Station 1"]);
}

/// A name with a line break or a tab is shown on one line, in the app as in the CLI.
#[test]
fn entry_names_arrive_on_one_line() {
    let page = heos_browse_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=3&range=0,99&returned=1&count=1"}, "payload": [{"container": "no", "type": "station", "mid": "s1", "playable": "yes", "name": "Jazz\nRadio\tOne"}]}"#,
        ),
        &top(TUNEIN, "TuneIn"),
    )
    .expect("page");
    assert_eq!(page.entries[0].name, "Jazz Radio One");
    let names = heos_music_sources(&fixture("heos_get_music_sources.json")).expect("sources");
    let sources = MusicSources::from_names(&names).expect("library sources");
    let playlists = heos_library_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=1025&range=0,99&returned=1&count=1"}, "payload": [{"container": "yes", "type": "playlist", "cid": "101", "playable": "yes", "name": "Rock\r\nRoll"}]}"#,
        ),
        LibrarySection::Playlists,
        &sources,
    )
    .expect("page");
    assert_eq!(playlists.items[0].name, "Rock  Roll");
}

/// `add_to_queue` with only the folder's id queues every song in it, so a song HEOS lists
/// without its media id cannot be played on its own.
#[test]
fn a_song_without_a_media_id_is_not_played_as_its_folder() {
    let page = heos_browse_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=-1000&cid=usb1/all&range=0,99&returned=2&count=2"}, "payload": [{"container": "no", "type": "song", "playable": "yes", "name": "Song 1"}, {"container": "no", "type": "song", "mid": "t-2", "playable": "yes", "name": "Song 2"}]}"#,
        ),
        &usb_level("usb1/all", "All"),
    )
    .expect("page");
    let playable: Vec<&str> = page
        .entries
        .iter()
        .filter(|entry| entry.playable)
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(playable, ["Song 2"]);
}

/// A page start at the largest place leaves no room for the entries after it.
#[test]
fn a_page_starting_beyond_any_list_is_refused() {
    let line = r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=-1000&range=START,START&returned=1&count=1"}, "payload": [{"container": "yes", "type": "container", "cid": "1", "playable": "no", "name": "Folder"}]}"#
        .replace("START", &usize::MAX.to_string());
    let result = heos_browse_page(&reply(&line), &top(USB_SERVER, "USB"));
    assert!(result.is_err(), "{result:?}");
}

/// A folder HEOS lists without its own id would be queued by the id of the folder it is listed
/// in, which plays every song there.
#[test]
fn a_folder_without_its_own_id_is_not_played_as_its_parent() {
    let page = heos_browse_page(
        &reply(
            r#"{"heos": {"command": "browse/browse", "result": "success", "message": "sid=-1000&cid=usb1/all&range=0,99&returned=2&count=2"}, "payload": [{"container": "yes", "type": "album", "playable": "yes", "name": "No id"}, {"container": "yes", "type": "album", "cid": "usb1/a-2", "playable": "yes", "name": "With id"}]}"#,
        ),
        &usb_level("usb1/all", "All"),
    )
    .expect("page");
    let playable: Vec<&str> = page
        .entries
        .iter()
        .filter(|entry| entry.playable)
        .map(|entry| entry.name.as_str())
        .collect();
    assert_eq!(playable, ["With id"]);
}
