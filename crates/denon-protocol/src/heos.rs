use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use serde_json::error::Category;

use crate::error::ProtocolError;
use crate::heos_playback::MediaKind;

const EVENT_PREFIX: &str = "event/";
/// Every HEOS CLI line starts with this scheme, followed by the command.
pub const HEOS_SCHEME: &str = "heos://";
pub const GET_PLAYERS_COMMAND: &str = "player/get_players";
pub const GET_NOW_PLAYING_COMMAND: &str = "player/get_now_playing_media";
pub const GET_MUSIC_SOURCES_COMMAND: &str = "browse/get_music_sources";
pub const REGISTER_FOR_CHANGE_EVENTS_COMMAND: &str = "system/register_for_change_events";
/// The query of `REGISTER_FOR_CHANGE_EVENTS_COMMAND` that switches the events on.
pub const ENABLE_CHANGE_EVENTS: &str = "enable=on";
pub const NOW_PLAYING_CHANGED_EVENT: &str = "event/player_now_playing_changed";
/// Names the player in command queries and event messages.
pub const PLAYER_ID_KEY: &str = "pid";
/// HEOS CLI specification: a failed command names its error id in `eid`.
const ERROR_ID_KEY: &str = "eid";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeosResult {
    Success,
    Failure,
    Unknown(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum HeosMessage {
    Reply {
        command: String,
        result: HeosResult,
        message: BTreeMap<String, String>,
        payload: Value,
    },
    Event {
        event: String,
        message: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct HeosPlayer {
    pub pid: i64,
    pub name: String,
    pub model: String,
    pub ip: String,
    pub version: String,
}

/// What the HEOS module of the receiver plays; every field is `None` when HEOS left it empty.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NowPlaying {
    pub song: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub station: Option<String>,
    /// HEOS music source id (`sid`), e.g. a streaming service or a station list.
    pub source_id: Option<i64>,
    /// The name the receiver lists for `source_id` (`browse/get_music_sources`); the now
    /// playing reply itself carries only the id.
    pub source_name: Option<String>,
    /// The now-playing `type`; a station cannot skip (probe 2026-10-28).
    pub kind: Option<MediaKind>,
    /// The playing entry of the queue (`qid`).
    pub queue_id: Option<i64>,
    /// Cover art URL (`image_url`); HEOS sends `""` when there is none.
    pub image_url: Option<String>,
}

#[derive(Deserialize)]
struct Envelope {
    heos: Header,
    #[serde(default)]
    payload: Value,
}

#[derive(Deserialize)]
struct Header {
    command: String,
    result: Option<String>,
    #[serde(default)]
    message: String,
}

pub(crate) fn malformed(reason: impl Into<String>) -> ProtocolError {
    ProtocolError::Malformed {
        reason: reason.into(),
    }
}

/// serde_json's own error text can quote payload content, so only its category is kept.
fn category_name(error: &serde_json::Error) -> &'static str {
    match error.classify() {
        Category::Io => "io",
        Category::Syntax => "syntax",
        Category::Data => "data",
        Category::Eof => "end of input",
    }
}

/// HEOS escapes `&`, `=` and `%` inside values as `%26`, `%3D` and `%25`, in the message and in
/// the names of listed entries (TuneIn "News %26 Talk", 2026-11-15).
pub(crate) fn unescape(value: &str) -> String {
    value
        .replace("%26", "&")
        .replace("%3D", "=")
        .replace("%25", "%")
}

/// A name HEOS lists (source, entry, criterion): unescaped and on one line, since a line break
/// or tab inside it would split a row in the app and in the CLI.
pub(crate) fn listed_name(value: &str) -> String {
    unescape(value).chars().map(without_control).collect()
}

pub(crate) fn without_control(character: char) -> char {
    if character.is_control() {
        return ' ';
    }
    character
}

fn parse_message(message: &str) -> BTreeMap<String, String> {
    message
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (key.to_owned(), unescape(value)),
            None => (pair.to_owned(), String::new()),
        })
        .collect()
}

fn parse_result(result: &str) -> HeosResult {
    match result {
        "success" => HeosResult::Success,
        "fail" => HeosResult::Failure,
        other => HeosResult::Unknown(other.to_owned()),
    }
}

pub fn parse_heos_line(line: &str) -> Result<HeosMessage, ProtocolError> {
    let envelope: Envelope = serde_json::from_str(line.trim())
        .map_err(|error| malformed(format!("not a HEOS message: {}", category_name(&error))))?;
    let Header {
        command,
        result,
        message,
    } = envelope.heos;
    let message = parse_message(&message);
    if command.starts_with(EVENT_PREFIX) {
        return Ok(HeosMessage::Event {
            event: command,
            message,
        });
    }
    let result = result
        .as_deref()
        .map_or_else(|| HeosResult::Unknown(String::new()), parse_result);
    Ok(HeosMessage::Reply {
        command,
        result,
        message,
        payload: envelope.payload,
    })
}

pub fn heos_players(message: &HeosMessage) -> Result<Vec<HeosPlayer>, ProtocolError> {
    let HeosMessage::Reply {
        command, payload, ..
    } = message
    else {
        return Err(malformed("not a player list reply"));
    };
    if command != GET_PLAYERS_COMMAND {
        return Err(malformed("not a player list reply"));
    }
    let entries = payload
        .as_array()
        .ok_or_else(|| malformed("player list payload is not an array"))?;
    // One incomplete entry must not hide the other players.
    Ok(entries
        .iter()
        .filter_map(|entry| serde_json::from_value(entry.clone()).ok())
        .collect())
}

/// The receiver's music sources by id. Entries without id or name are left out.
pub fn heos_music_sources(message: &HeosMessage) -> Result<BTreeMap<i64, String>, ProtocolError> {
    let HeosMessage::Reply {
        command, payload, ..
    } = message
    else {
        return Err(malformed("not a music source reply"));
    };
    if command != GET_MUSIC_SOURCES_COMMAND {
        return Err(malformed("not a music source reply"));
    }
    let entries = payload
        .as_array()
        .ok_or_else(|| malformed("music source payload is not an array"))?;
    Ok(entries
        .iter()
        .filter_map(|entry| {
            let id = entry.get("sid")?.as_i64()?;
            let name = entry.get("name")?.as_str()?;
            Some((id, listed_name(name)))
        })
        .collect())
}

/// `None` when nothing plays: HEOS then answers with an empty payload or empty fields.
pub fn heos_now_playing(message: &HeosMessage) -> Result<Option<NowPlaying>, ProtocolError> {
    let HeosMessage::Reply {
        command,
        result,
        message,
        payload,
    } = message
    else {
        return Err(malformed("not a now-playing reply"));
    };
    if command != GET_NOW_PLAYING_COMMAND {
        return Err(malformed("not a now-playing reply"));
    }
    if *result == HeosResult::Failure {
        return Err(reported_error(message));
    }
    let Some(fields) = payload.as_object() else {
        return Ok(None);
    };
    let text = |key: &str| {
        fields
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let playing = NowPlaying {
        song: text("song"),
        artist: text("artist"),
        album: text("album"),
        station: text("station"),
        source_id: fields.get("sid").and_then(Value::as_i64),
        source_name: None,
        kind: fields
            .get("type")
            .and_then(Value::as_str)
            .map(MediaKind::from_type),
        queue_id: fields.get("qid").and_then(Value::as_i64),
        image_url: text("image_url"),
    };
    let is_empty = playing.song.is_none()
        && playing.artist.is_none()
        && playing.album.is_none()
        && playing.station.is_none();
    Ok((!is_empty).then_some(playing))
}

pub(crate) fn reported_error(message: &BTreeMap<String, String>) -> ProtocolError {
    match message.get(ERROR_ID_KEY).and_then(|id| id.parse().ok()) {
        Some(code) => ProtocolError::DeviceReported { code },
        None => malformed("failed HEOS reply without error id"),
    }
}

pub(crate) fn reply_fields<'a>(
    message: &'a HeosMessage,
    expected: &str,
) -> Result<(&'a BTreeMap<String, String>, &'a Value), ProtocolError> {
    let HeosMessage::Reply {
        command,
        result,
        message: fields,
        payload,
    } = message
    else {
        return Err(malformed(format!("not a {expected} reply")));
    };
    if command != expected {
        return Err(malformed(format!("not a {expected} reply")));
    }
    if *result == HeosResult::Failure {
        return Err(reported_error(fields));
    }
    Ok((fields, payload))
}

pub(crate) fn field<'a>(
    fields: &'a BTreeMap<String, String>,
    key: &str,
) -> Result<&'a str, ProtocolError> {
    fields
        .get(key)
        .map(String::as_str)
        .ok_or_else(|| malformed(format!("HEOS reply without {key}")))
}
