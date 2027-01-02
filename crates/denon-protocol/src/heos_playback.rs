//! HEOS playback: play state, play mode, progress and queue of the receiver's HEOS player, the
//! commands that change them and the events that announce changes (HEOS CLI specification,
//! measured on 2026-10-28 with a station).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;

use crate::error::ProtocolError;
use crate::heos::{HeosMessage, PLAYER_ID_KEY, field, malformed, reply_fields, without_control};
use crate::heos_browse::range_start;

pub const GET_PLAY_STATE_COMMAND: &str = "player/get_play_state";
pub const GET_PLAY_MODE_COMMAND: &str = "player/get_play_mode";
pub const GET_QUEUE_COMMAND: &str = "player/get_queue";
pub const SET_PLAY_STATE_COMMAND: &str = "player/set_play_state";
pub const PLAY_NEXT_COMMAND: &str = "player/play_next";
pub const PLAY_PREVIOUS_COMMAND: &str = "player/play_previous";
pub const SET_PLAY_MODE_COMMAND: &str = "player/set_play_mode";
pub const PLAY_STATE_CHANGED_EVENT: &str = "event/player_state_changed";
pub const REPEAT_MODE_CHANGED_EVENT: &str = "event/repeat_mode_changed";
pub const SHUFFLE_MODE_CHANGED_EVENT: &str = "event/shuffle_mode_changed";
pub const PROGRESS_EVENT: &str = "event/player_now_playing_progress";
/// HEOS CLI specification; not seen on a device yet.
pub const PLAYBACK_ERROR_EVENT: &str = "event/player_playback_error";
pub const QUEUE_CHANGED_EVENT: &str = "event/player_queue_changed";
/// Entries read per queue request; longer queues are read page by page.
pub const QUEUE_PAGE_SIZE: usize = 50;

const STATE_KEY: &str = "state";
const REPEAT_KEY: &str = "repeat";
const SHUFFLE_KEY: &str = "shuffle";
const POSITION_KEY: &str = "cur_pos";
const DURATION_KEY: &str = "duration";
const ERROR_KEY: &str = "error";
const COUNT_KEY: &str = "count";
const RANGE_KEY: &str = "range";
const PLAY_TOKEN: &str = "play";
const PAUSE_TOKEN: &str = "pause";
const STOP_TOKEN: &str = "stop";
const ON_TOKEN: &str = "on";
const OFF_TOKEN: &str = "off";
const REPEAT_ALL_TOKEN: &str = "on_all";
const REPEAT_ONE_TOKEN: &str = "on_one";
const SECONDS_PER_MINUTE: u64 = 60;
const STATION_TYPE: &str = "station";
const TRACK_TYPE: &str = "song";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayState {
    Play,
    Pause,
    Stop,
    /// HEOS passes through `unknown` briefly between pause and play (probe 2026-10-28).
    Unknown(String),
}

impl Default for PlayState {
    fn default() -> Self {
        Self::Unknown(String::new())
    }
}

impl PlayState {
    fn from_token(token: &str) -> Self {
        match token {
            PLAY_TOKEN => Self::Play,
            PAUSE_TOKEN => Self::Pause,
            STOP_TOKEN => Self::Stop,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Off,
    All,
    One,
}

impl Repeat {
    pub fn token(self) -> &'static str {
        match self {
            Self::Off => OFF_TOKEN,
            Self::All => REPEAT_ALL_TOKEN,
            Self::One => REPEAT_ONE_TOKEN,
        }
    }

    fn from_token(token: &str) -> Option<Self> {
        [Self::Off, Self::All, Self::One]
            .into_iter()
            .find(|repeat| repeat.token() == token)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayMode {
    pub repeat: Repeat,
    pub shuffle: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    pub position: Duration,
    /// `None` when HEOS reports 0, as for a station.
    pub duration: Option<Duration>,
}

impl Progress {
    /// `m:ss / m:ss`, or `m:ss` alone without a duration (a station).
    pub fn clock_text(&self) -> String {
        let position = minutes_and_seconds(self.position);
        match self.duration {
            Some(duration) => format!("{position} / {}", minutes_and_seconds(duration)),
            None => position,
        }
    }

    /// `m:ss` of the position.
    pub fn elapsed_text(&self) -> String {
        minutes_and_seconds(self.position)
    }

    /// `-m:ss` until the end; `None` without a duration. Never below `-0:00`.
    pub fn remaining_text(&self) -> Option<String> {
        let duration = self.duration?;
        let remaining = duration.saturating_sub(self.position);
        Some(format!("-{}", minutes_and_seconds(remaining)))
    }
}

fn minutes_and_seconds(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{}:{:02}",
        seconds / SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueEntry {
    pub queue_id: i64,
    pub song: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// What the receiver's HEOS player does, as far as HEOS has reported it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeosPlayback {
    pub state: PlayState,
    pub mode: Option<PlayMode>,
    pub progress: Option<Progress>,
    /// Another number for every title that starts, across HEOS connections too, so a jump meant
    /// for one title cannot land in the next.
    pub title_revision: u64,
    /// The receiver offers to jump within this title. Asked once per title, after HEOS told its
    /// length; `false` until then and without an answer.
    pub can_seek: bool,
    /// Counts the jumps of this program: `progress` counts from the new place again, also when
    /// it equals the one told before.
    pub jump_count: u64,
    /// The entries read so far, page by page from the start.
    pub queue: Vec<QueueEntry>,
    pub queue_count: usize,
    /// Every newly read queue, and every refused read, gets a higher number, across HEOS
    /// connections too, so a client can wait for the queue its own edit produced and no two
    /// queues share a number.
    pub queue_revision: u64,
    /// The `queue_revision` of the last read that did not only append a further page: such a
    /// page brings titles that were in the queue already and moves none, so an edit checked
    /// against this number still holds after it.
    pub queue_content_revision: u64,
    /// Whether `queue` holds everything HEOS lists: it reached `queue_count`, or a page listed
    /// nothing more.
    pub queue_complete: bool,
    /// HEOS refused the last read of the queue: `queue` is what an earlier read found, and as
    /// qids are positions, its qids may name other entries now.
    pub queue_stale: bool,
}

/// The now-playing `type`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaKind {
    Station,
    Track,
    Unknown(String),
}

impl MediaKind {
    pub(crate) fn from_type(kind: &str) -> Self {
        match kind {
            STATION_TYPE => Self::Station,
            TRACK_TYPE => Self::Track,
            other => Self::Unknown(other.to_owned()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackCommand {
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    SetRepeat(Repeat),
    SetShuffle(bool),
}

impl PlaybackCommand {
    /// The HEOS command after `heos://`, naming `player_id`.
    pub fn request(&self, player_id: i64) -> String {
        let player = format!("{PLAYER_ID_KEY}={player_id}");
        match self {
            Self::Play => format!("{SET_PLAY_STATE_COMMAND}?{player}&{STATE_KEY}={PLAY_TOKEN}"),
            Self::Pause => format!("{SET_PLAY_STATE_COMMAND}?{player}&{STATE_KEY}={PAUSE_TOKEN}"),
            Self::Stop => format!("{SET_PLAY_STATE_COMMAND}?{player}&{STATE_KEY}={STOP_TOKEN}"),
            Self::Next => format!("{PLAY_NEXT_COMMAND}?{player}"),
            Self::Previous => format!("{PLAY_PREVIOUS_COMMAND}?{player}"),
            Self::SetRepeat(repeat) => {
                format!(
                    "{SET_PLAY_MODE_COMMAND}?{player}&{REPEAT_KEY}={}",
                    repeat.token()
                )
            }
            Self::SetShuffle(on) => {
                format!(
                    "{SET_PLAY_MODE_COMMAND}?{player}&{SHUFFLE_KEY}={}",
                    on_off(*on)
                )
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaybackEvent {
    State(PlayState),
    Repeat(Repeat),
    Shuffle(bool),
    Progress(Progress),
    QueueChanged,
    NowPlayingChanged,
    /// HEOS stopped playing, with its own words for the reason if it gave one.
    Failed(Option<String>),
}

fn on_off(on: bool) -> &'static str {
    if on { ON_TOKEN } else { OFF_TOKEN }
}

fn shuffle_of(token: &str) -> Result<bool, ProtocolError> {
    match token {
        ON_TOKEN => Ok(true),
        OFF_TOKEN => Ok(false),
        other => Err(malformed(format!("unknown shuffle {other:?}"))),
    }
}

fn repeat_of(token: &str) -> Result<Repeat, ProtocolError> {
    Repeat::from_token(token).ok_or_else(|| malformed(format!("unknown repeat {token:?}")))
}

pub fn heos_play_state(message: &HeosMessage) -> Result<PlayState, ProtocolError> {
    let (fields, _) = reply_fields(message, GET_PLAY_STATE_COMMAND)?;
    Ok(PlayState::from_token(field(fields, STATE_KEY)?))
}

pub fn heos_play_mode(message: &HeosMessage) -> Result<PlayMode, ProtocolError> {
    let (fields, _) = reply_fields(message, GET_PLAY_MODE_COMMAND)?;
    Ok(PlayMode {
        repeat: repeat_of(field(fields, REPEAT_KEY)?)?,
        shuffle: shuffle_of(field(fields, SHUFFLE_KEY)?)?,
    })
}

/// One page of the queue as HEOS sent it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueuePage {
    /// The place of the first listed entry in the whole queue.
    pub start: usize,
    /// Entries without `qid` are left out.
    pub entries: Vec<QueueEntry>,
    /// Places the reply listed, left-out entries included: the next page starts after them.
    pub listed: usize,
    /// The total queue length.
    pub count: usize,
}

pub fn heos_queue(message: &HeosMessage) -> Result<QueuePage, ProtocolError> {
    let (fields, payload) = reply_fields(message, GET_QUEUE_COMMAND)?;
    let count = field(fields, COUNT_KEY)?
        .parse()
        .map_err(|_| malformed("queue count is not a number"))?;
    let entries = payload
        .as_array()
        .ok_or_else(|| malformed("queue payload is not an array"))?;
    let text = |entry: &Value, key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    };
    let queue = entries
        .iter()
        .filter_map(|entry| {
            Some(QueueEntry {
                queue_id: entry.get("qid")?.as_i64()?,
                song: text(entry, "song"),
                artist: text(entry, "artist"),
                album: text(entry, "album"),
            })
        })
        .collect();
    Ok(QueuePage {
        start: range_start(fields),
        entries: queue,
        listed: entries.len(),
        count,
    })
}

/// The read request for the places `start` to `last` of `player_id`'s queue, at most
/// `QUEUE_PAGE_SIZE` of them; the answer names both again (`queue_range`).
pub fn queue_page_request(player_id: i64, start: usize, last: usize) -> String {
    format!("{GET_QUEUE_COMMAND}?{PLAYER_ID_KEY}={player_id}&{RANGE_KEY}={start},{last}")
}

/// The places an answer to `queue_page_request` is about; `None` when it names none, as a refusal.
pub fn queue_range(message: &HeosMessage) -> Option<(usize, usize)> {
    let HeosMessage::Reply { message, .. } = message else {
        return None;
    };
    let (start, last) = message.get(RANGE_KEY)?.split_once(',')?;
    Some((start.trim().parse().ok()?, last.trim().parse().ok()?))
}

fn milliseconds(fields: &BTreeMap<String, String>, key: &str) -> Option<Duration> {
    fields.get(key)?.parse().ok().map(Duration::from_millis)
}

/// On one line, since it is shown and logged as one; `None` when HEOS left it empty.
fn reason(words: &str) -> Option<String> {
    let words: String = words.chars().map(without_control).collect();
    let words = words.trim();
    (!words.is_empty()).then(|| words.to_owned())
}

/// The playback event for `player_id`; `None` for other players (every HEOS device of the
/// network reports on the same connection) and for unrelated or unreadable events.
pub fn playback_event(message: &HeosMessage, player_id: i64) -> Option<PlaybackEvent> {
    let HeosMessage::Event { event, message } = message else {
        return None;
    };
    if message.get(PLAYER_ID_KEY) != Some(&player_id.to_string()) {
        return None;
    }
    match event.as_str() {
        PLAY_STATE_CHANGED_EVENT => Some(PlaybackEvent::State(PlayState::from_token(
            message.get(STATE_KEY)?,
        ))),
        REPEAT_MODE_CHANGED_EVENT => repeat_of(message.get(REPEAT_KEY)?)
            .ok()
            .map(PlaybackEvent::Repeat),
        SHUFFLE_MODE_CHANGED_EVENT => shuffle_of(message.get(SHUFFLE_KEY)?)
            .ok()
            .map(PlaybackEvent::Shuffle),
        PROGRESS_EVENT => Some(PlaybackEvent::Progress(Progress {
            position: milliseconds(message, POSITION_KEY)?,
            duration: milliseconds(message, DURATION_KEY).filter(|duration| !duration.is_zero()),
        })),
        QUEUE_CHANGED_EVENT => Some(PlaybackEvent::QueueChanged),
        PLAYBACK_ERROR_EVENT => Some(PlaybackEvent::Failed(
            message.get(ERROR_KEY).and_then(|words| reason(words)),
        )),
        crate::heos::NOW_PLAYING_CHANGED_EVENT => Some(PlaybackEvent::NowPlayingChanged),
        _ => None,
    }
}
