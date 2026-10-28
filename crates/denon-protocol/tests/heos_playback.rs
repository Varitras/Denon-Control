//! Replies and events captured on 2026-10-28 (X3800H, a TuneIn station; player ids replaced by
//! 1 for the receiver and 2 for the other HEOS player). `heos_queue_tracks.json` is synthetic,
//! shaped after the HEOS CLI specification, until a track source is measured.

use std::time::Duration;

use denon_protocol::{
    HeosMessage, MediaKind, PlayMode, PlayState, PlaybackCommand, PlaybackEvent, Progress,
    QUEUE_DISPLAY_LIMIT, Repeat, heos_now_playing, heos_play_mode, heos_play_state, heos_queue,
    parse_heos_line, playback_event,
};

const OWN_PLAYER: i64 = 1;

fn message(text: &str) -> HeosMessage {
    parse_heos_line(text).expect("HEOS line")
}

fn fixture(name: &str) -> HeosMessage {
    let path = format!("{}/tests/fixtures/http/{name}", env!("CARGO_MANIFEST_DIR"));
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
        Ok((Vec::new(), 0))
    );
}

#[test]
fn track_queue_reply_is_parsed() {
    let (entries, count) = heos_queue(&fixture("heos_queue_tracks.json")).expect("queue");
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

/// The display limit holds whatever the peer sends.
#[test]
fn queue_reply_keeps_at_most_the_display_limit() {
    let entries: Vec<String> = (1..=60)
        .map(|index| format!(r#"{{"song": "SONG_{index}", "qid": {index}}}"#))
        .collect();
    let reply = message(&format!(
        r#"{{"heos": {{"command": "player/get_queue", "result": "success", "message": "pid=1&range=0,49&returned=60&count=60"}}, "payload": [{}]}}"#,
        entries.join(",")
    ));
    let (queue, count) = heos_queue(&reply).expect("queue");
    assert_eq!(queue.len(), QUEUE_DISPLAY_LIMIT);
    assert_eq!(count, 60);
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

/// Entries without `qid` do not use up the display limit.
#[test]
fn entries_without_queue_id_do_not_count_against_the_limit() {
    let mut entries: Vec<String> = (1..=5).map(|_| r#"{"song": "NO_ID"}"#.to_owned()).collect();
    entries.extend((1..=50).map(|index| format!(r#"{{"song": "SONG_{index}", "qid": {index}}}"#)));
    let reply = message(&format!(
        r#"{{"heos": {{"command": "player/get_queue", "result": "success", "message": "pid=1&range=0,49&returned=55&count=55"}}, "payload": [{}]}}"#,
        entries.join(",")
    ));
    let (queue, _) = heos_queue(&reply).expect("queue");
    assert_eq!(queue.len(), QUEUE_DISPLAY_LIMIT);
}
