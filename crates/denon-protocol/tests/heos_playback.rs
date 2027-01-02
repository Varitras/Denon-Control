//! Replies and events captured on 2026-10-28 (X3800H, a TuneIn station; player ids replaced by
//! 1 for the receiver and 2 for the other HEOS player). `heos_queue_tracks.json` is synthetic,
//! shaped after the HEOS CLI specification, until a track source is measured.

use std::time::Duration;

use denon_protocol::{
    HeosMessage, MediaKind, PlayMode, PlayState, PlaybackCommand, PlaybackEvent, Progress,
    QueueCommand, QueuePage, Repeat, heos_now_playing, heos_play_mode, heos_play_state, heos_queue,
    parse_heos_line, playback_event, queue_page_request,
};

const OWN_PLAYER: i64 = 1;

fn message(text: &str) -> HeosMessage {
    parse_heos_line(text).expect("HEOS line")
}

fn fixture(name: &str) -> HeosMessage {
    let path = format!(
        "{}/tests/fixtures/http/{name}",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    message(&std::fs::read_to_string(path).expect("fixture"))
}

fn event_lines() -> Vec<HeosMessage> {
    include_str!("fixtures/http/heos_events_station.txt")
        .lines()
        .map(message)
        .collect()
}

#[test]
fn play_state_reply_is_parsed() {
    assert_eq!(
        heos_play_state(&fixture("heos_play_state.json")),
        Ok(PlayState::Play)
    );
    let unknown = message(
        r#"{"heos": {"command": "player/get_play_state", "result": "success", "message": "pid=1&state=unknown"}}"#,
    );
    assert_eq!(
        heos_play_state(&unknown),
        Ok(PlayState::Unknown("unknown".to_owned()))
    );
}

#[test]
fn play_mode_reply_is_parsed() {
    assert_eq!(
        heos_play_mode(&fixture("heos_play_mode.json")),
        Ok(PlayMode {
            repeat: Repeat::Off,
            shuffle: false
        })
    );
    for (token, repeat) in [("on_all", Repeat::All), ("on_one", Repeat::One)] {
        let reply = message(&format!(
            r#"{{"heos": {{"command": "player/get_play_mode", "result": "success", "message": "pid=1&repeat={token}&shuffle=on"}}}}"#
        ));
        assert_eq!(
            heos_play_mode(&reply),
            Ok(PlayMode {
                repeat,
                shuffle: true
            })
        );
    }
}

#[test]
fn empty_queue_reply_is_parsed() {
    assert_eq!(
        heos_queue(&fixture("heos_queue_empty.json")),
        Ok(QueuePage {
            start: 0,
            entries: Vec::new(),
            listed: 0,
            count: 0
        })
    );
}

#[test]
fn track_queue_reply_is_parsed() {
    let QueuePage { entries, count, .. } =
        heos_queue(&fixture("heos_queue_tracks.json")).expect("queue");
    assert_eq!(count, 55);
    let songs: Vec<(i64, Option<&str>)> = entries
        .iter()
        .map(|entry| (entry.queue_id, entry.song.as_deref()))
        .collect();
    assert_eq!(songs, [(1, Some("SONG_ONE")), (2, Some("SONG_TWO"))]);
    assert_eq!(entries[0].artist.as_deref(), Some("ARTIST_NAME"));
}

#[test]
fn station_events_are_parsed_for_the_own_player() {
    let parsed: Vec<Option<PlaybackEvent>> = event_lines()
        .iter()
        .map(|line| playback_event(line, OWN_PLAYER))
        .collect();
    assert_eq!(
        parsed[..6],
        [
            Some(PlaybackEvent::State(PlayState::Stop)),
            Some(PlaybackEvent::Repeat(Repeat::All)),
            Some(PlaybackEvent::Shuffle(true)),
            Some(PlaybackEvent::Progress(Progress {
                position: Duration::from_secs(198),
                duration: None
            })),
            Some(PlaybackEvent::QueueChanged),
            Some(PlaybackEvent::NowPlayingChanged),
        ]
    );
}

#[test]
fn events_of_another_player_are_dropped() {
    let foreign = event_lines().pop().expect("foreign event");
    assert_eq!(playback_event(&foreign, OWN_PLAYER), None);
}

fn playback_error(fields: &str) -> Option<PlaybackEvent> {
    let line = format!(
        r#"{{"heos": {{"command": "event/player_playback_error", "message": "{fields}"}}}}"#
    );
    playback_event(&message(&line), OWN_PLAYER)
}

#[test]
fn a_playback_error_brings_the_words_of_heos() {
    let reason = |text: &str| Some(PlaybackEvent::Failed(Some(text.to_owned())));
    let own = format!("pid={OWN_PLAYER}");
    assert_eq!(
        playback_error(&format!("{own}&error=Could Not Download")),
        reason("Could Not Download")
    );
    assert_eq!(
        playback_error(&format!("{own}&error= Rock %26 Roll\\n")),
        reason("Rock & Roll")
    );
    for fields in [
        own.clone(),
        format!("{own}&error="),
        format!("{own}&error= "),
    ] {
        let failed = playback_error(&fields);
        assert_eq!(failed, Some(PlaybackEvent::Failed(None)), "{fields:?}");
    }
    assert_eq!(playback_error("pid=99&error=Could Not Download"), None);
}

#[test]
fn requests_name_the_player() {
    assert_eq!(
        PlaybackCommand::Pause.request(7),
        "player/set_play_state?pid=7&state=pause"
    );
    assert_eq!(PlaybackCommand::Next.request(7), "player/play_next?pid=7");
    assert_eq!(
        PlaybackCommand::Previous.request(7),
        "player/play_previous?pid=7"
    );
    assert_eq!(
        PlaybackCommand::SetRepeat(Repeat::One).request(7),
        "player/set_play_mode?pid=7&repeat=on_one"
    );
    assert_eq!(
        PlaybackCommand::SetShuffle(true).request(7),
        "player/set_play_mode?pid=7&shuffle=on"
    );
}

#[test]
fn now_playing_carries_kind_and_queue_id() {
    let playing = heos_now_playing(&fixture("heos_now_playing.json"))
        .expect("reply")
        .expect("something plays");
    assert_eq!(playing.kind, Some(MediaKind::Station));
    assert_eq!(playing.queue_id, Some(1));
}

#[test]
fn now_playing_reads_the_cover_url() {
    let reply = message(
        r#"{"heos": {"command": "player/get_now_playing_media", "result": "success", "message": "pid=1"}, "payload": {"song": "SONG_TITLE", "image_url": "http://images.example/cover.jpg"}}"#,
    );
    let playing = heos_now_playing(&reply)
        .expect("reply")
        .expect("something plays");
    assert_eq!(
        playing.image_url.as_deref(),
        Some("http://images.example/cover.jpg")
    );
}

#[test]
fn an_empty_cover_url_is_none() {
    let playing = heos_now_playing(&fixture("heos_now_playing.json"))
        .expect("reply")
        .expect("something plays");
    assert_eq!(playing.image_url, None);
}

#[test]
fn remaining_time_counts_down_to_the_end() {
    let progress = Progress {
        position: Duration::from_secs(13),
        duration: Some(Duration::from_secs(245)),
    };
    assert_eq!(progress.elapsed_text(), "0:13");
    assert_eq!(progress.remaining_text().as_deref(), Some("-3:52"));
}

#[test]
fn a_station_has_no_remaining_time() {
    let progress = Progress {
        position: Duration::from_secs(75),
        duration: None,
    };
    assert_eq!(progress.elapsed_text(), "1:15");
    assert_eq!(progress.remaining_text(), None);
}

#[test]
fn a_position_past_the_end_shows_no_remaining_time_left() {
    let progress = Progress {
        position: Duration::from_secs(250),
        duration: Some(Duration::from_secs(245)),
    };
    assert_eq!(progress.remaining_text().as_deref(), Some("-0:00"));
}

fn queue_reply(range: &str, payload: &[String], count: usize) -> HeosMessage {
    message(&format!(
        r#"{{"heos": {{"command": "player/get_queue", "result": "success", "message": "pid=1&range={range}&returned={}&count={count}"}}, "payload": [{}]}}"#,
        payload.len(),
        payload.join(",")
    ))
}

/// The app pages through long queues itself, so a reply is kept whole.
#[test]
fn a_full_page_reply_keeps_every_entry() {
    let entries: Vec<String> = (1..=60)
        .map(|index| format!(r#"{{"song": "SONG_{index}", "qid": {index}}}"#))
        .collect();
    let page = heos_queue(&queue_reply("0,49", &entries, 60)).expect("queue");
    assert_eq!(page.entries.len(), 60);
    assert_eq!(page.count, 60);
}

/// Like browse pages: an entry that is left out still occupies its place, so the next page
/// starts after every listed one.
#[test]
fn entries_without_qid_still_count_as_listed() {
    let entries = [
        r#"{"song": "A", "qid": 51}"#.to_owned(),
        r#"{"song": "NO_ID"}"#.to_owned(),
        r#"{"song": "C", "qid": 53}"#.to_owned(),
    ];
    let page = heos_queue(&queue_reply("50,99", &entries, 53)).expect("queue");
    assert_eq!(page.entries.len(), 2);
    assert_eq!(page.listed, 3);
}

/// Measured 2026-12-06: a range past the end answers success with an empty payload.
#[test]
fn a_reply_past_the_end_is_an_empty_page() {
    let page = heos_queue(&queue_reply("14,63", &[], 4)).expect("queue");
    assert_eq!(
        page,
        QueuePage {
            start: 14,
            entries: Vec::new(),
            listed: 0,
            count: 4
        }
    );
}

#[test]
fn a_queue_page_starts_where_asked() {
    assert_eq!(
        queue_page_request(1, 50, 99),
        "player/get_queue?pid=1&range=50,99"
    );
    assert_eq!(
        queue_page_request(-7, 0, 49),
        "player/get_queue?pid=-7&range=0,49"
    );
}

#[test]
fn queue_commands_name_the_player_and_entry() {
    let requests = [
        (
            QueueCommand::Play { queue_id: 3 },
            "player/play_queue?pid=7&qid=3",
        ),
        (
            QueueCommand::Remove { queue_id: 3 },
            "player/remove_from_queue?pid=7&qid=3",
        ),
        (
            QueueCommand::Move { queue_id: 4, to: 1 },
            "player/move_queue_item?pid=7&sqid=4&dqid=1",
        ),
        (QueueCommand::Clear, "player/clear_queue?pid=7"),
        (
            QueueCommand::Save {
                name: "Denon Control probe".to_owned(),
            },
            "player/save_queue?pid=7&name=Denon Control probe",
        ),
    ];
    for (command, request) in requests {
        assert_eq!(command.request(7), request);
    }
}

#[test]
fn save_escapes_the_playlist_name() {
    let save = QueueCommand::Save {
        name: "Rock & Roll=100%".to_owned(),
    };
    assert_eq!(
        save.request(7),
        "player/save_queue?pid=7&name=Rock %26 Roll%3D100%25"
    );
}

/// One formatter for the CLI and the app.
#[test]
fn progress_reads_as_minutes_and_seconds() {
    let track = Progress {
        position: Duration::from_secs(198),
        duration: Some(Duration::from_secs(245)),
    };
    assert_eq!(track.clock_text(), "3:18 / 4:05");
    let station = Progress {
        position: Duration::from_secs(198),
        duration: None,
    };
    assert_eq!(station.clock_text(), "3:18");
}
