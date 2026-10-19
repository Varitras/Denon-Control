use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use serde_json::error::Category;

use crate::error::ProtocolError;

const EVENT_PREFIX: &str = "event/";
const GET_PLAYERS_COMMAND: &str = "player/get_players";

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

fn malformed(reason: impl Into<String>) -> ProtocolError {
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

/// HEOS escapes `&`, `=` and `%` inside values as `%26`, `%3D` and `%25`.
fn unescape(value: &str) -> String {
    value
        .replace("%26", "&")
        .replace("%3D", "=")
        .replace("%25", "%")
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
