//! The HEOS library: favourites, history and playlists, read with `browse/browse` and started
//! with the request each kind needs (device probe 2026-11-14; tracks and playlists from the HEOS
//! CLI specification, the account had none to measure).

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::ProtocolError;
use crate::heos::{
    HeosMessage, PLAYER_ID_KEY, field, listed_name, malformed, reply_fields, without_control,
};

pub const BROWSE_COMMAND: &str = "browse/browse";
pub const PLAY_PRESET_COMMAND: &str = "browse/play_preset";
pub const PLAY_STREAM_COMMAND: &str = "browse/play_stream";
pub const ADD_TO_QUEUE_COMMAND: &str = "browse/add_to_queue";
pub const SET_SERVICE_OPTION_COMMAND: &str = "browse/set_service_option";
/// One page; the reply's `count` tells how many more there are.
pub const LIBRARY_DISPLAY_LIMIT: usize = 100;

/// The names `browse/get_music_sources` gives the library sources; their ids are read, never
/// assumed.
const FAVOURITES_SOURCE: &str = "Favorites";
const HISTORY_SOURCE: &str = "History";
const PLAYLISTS_SOURCE: &str = "Playlists";
const STATIONS_CONTAINER: &str = "STATIONS";
const TRACKS_CONTAINER: &str = "TRACKS";
/// HEOS CLI specification: `set_service_option` 19 adds the playing station to the favourites,
/// 20 removes the station named by `mid` (both measured 2026-11-14).
const ADD_FAVOURITE_OPTION: u8 = 19;
const REMOVE_FAVOURITE_OPTION: u8 = 20;
/// `add_to_queue` action 1: play now.
const PLAY_NOW: u8 = 1;
const COUNT_KEY: &str = "count";
const PLAYABLE: &str = "yes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HistoryKind {
    Stations,
    Tracks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibrarySection {
    Favourites,
    History(HistoryKind),
    Playlists,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryItemKind {
    Station,
    Track,
    Playlist,
}

/// What HEOS needs to play or remove an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryIds {
    pub source_id: i64,
    pub container_id: Option<String>,
    pub media_id: Option<String>,
    /// A favourite's place in the list, which `play_preset` takes; HEOS sends no number.
    pub preset: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryItem {
    pub name: String,
    pub kind: LibraryItemKind,
    pub ids: LibraryIds,
    /// The picture HEOS names for it, as sent; `None` when it names none.
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LibraryPage {
    pub items: Vec<LibraryItem>,
    /// Every entry HEOS has, also beyond `LIBRARY_DISPLAY_LIMIT`, less the entries of this page
    /// HEOS marks as not playable; whether those beyond the page play is not known.
    pub total: usize,
}

impl LibraryPage {
    /// Whether a favourites page still lists `item` at `place`: HEOS plays a favourite by
    /// place, and another controller's edit moves the next one up without an event.
    pub fn holds_favourite(&self, item: &LibraryItem, place: usize) -> bool {
        self.items.iter().any(|listed| {
            listed.ids.preset == Some(place)
                && listed.name == item.name
                && listed.ids.media_id == item.ids.media_id
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MusicSources {
    pub favourites: i64,
    pub history: i64,
    pub playlists: i64,
}

impl MusicSources {
    /// From `heos_music_sources` (id → name).
    pub fn from_names(names: &BTreeMap<i64, String>) -> Result<Self, ProtocolError> {
        let id_of = |wanted: &str| {
            names
                .iter()
                .find(|(_, name)| name.as_str() == wanted)
                .map(|(id, _)| *id)
                .ok_or_else(|| malformed(format!("HEOS lists no {wanted} source")))
        };
        Ok(Self {
            favourites: id_of(FAVOURITES_SOURCE)?,
            history: id_of(HISTORY_SOURCE)?,
            playlists: id_of(PLAYLISTS_SOURCE)?,
        })
    }

    fn location(&self, section: LibrarySection) -> (i64, Option<&'static str>) {
        match section {
            LibrarySection::Favourites => (self.favourites, None),
            LibrarySection::History(HistoryKind::Stations) => {
                (self.history, Some(STATIONS_CONTAINER))
            }
            LibrarySection::History(HistoryKind::Tracks) => (self.history, Some(TRACKS_CONTAINER)),
            LibrarySection::Playlists => (self.playlists, None),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryRequest {
    Browse {
        source_id: i64,
        container_id: Option<String>,
    },
    Play(LibraryItem),
    AddFavourite,
    RemoveFavourite(LibraryItem),
}

impl LibraryRequest {
    pub fn browse(sources: &MusicSources, section: LibrarySection) -> Self {
        let (source_id, container) = sources.location(section);
        Self::Browse {
            source_id,
            container_id: container.map(str::to_owned),
        }
    }

    /// The HEOS command line without the `heos://` scheme.
    pub fn request(&self, player_id: i64) -> String {
        let last = LIBRARY_DISPLAY_LIMIT - 1;
        match self {
            Self::Browse {
                source_id,
                container_id,
            } => {
                let container = container_id
                    .as_deref()
                    .map(|id| format!("&cid={}", escape(id)))
                    .unwrap_or_default();
                format!("{BROWSE_COMMAND}?sid={source_id}{container}&range=0,{last}")
            }
            Self::Play(item) => play_request(item, player_id),
            Self::AddFavourite => format!(
                "{SET_SERVICE_OPTION_COMMAND}?option={ADD_FAVOURITE_OPTION}&{PLAYER_ID_KEY}={player_id}"
            ),
            Self::RemoveFavourite(item) => format!(
                "{SET_SERVICE_OPTION_COMMAND}?option={REMOVE_FAVOURITE_OPTION}&mid={}",
                escape(item.ids.media_id.as_deref().unwrap_or_default())
            ),
        }
    }
}

fn play_request(item: &LibraryItem, player_id: i64) -> String {
    let ids = &item.ids;
    let player = format!("{PLAYER_ID_KEY}={player_id}");
    if let Some(preset) = ids.preset {
        return format!("{PLAY_PRESET_COMMAND}?{player}&preset={preset}");
    }
    let container = ids
        .container_id
        .as_deref()
        .map(|id| format!("&cid={}", escape(id)))
        .unwrap_or_default();
    let media = ids
        .media_id
        .as_deref()
        .map(|id| format!("&mid={}", escape(id)))
        .unwrap_or_default();
    let source = ids.source_id;
    match item.kind {
        LibraryItemKind::Station => format!(
            "{PLAY_STREAM_COMMAND}?{player}&sid={source}{container}{media}&name={}",
            escape(&item.name)
        ),
        LibraryItemKind::Track | LibraryItemKind::Playlist => {
            format!("{ADD_TO_QUEUE_COMMAND}?{player}&sid={source}{container}{media}&aid={PLAY_NOW}")
        }
    }
}

/// The reverse of the reply unescaping: HEOS takes `%`, `&` and `=` in values as `%25`, `%26`
/// and `%3D`. A control character becomes a space: HEOS ends a command at a line break, so a
/// name holding one would send its rest as a second command.
pub(crate) fn escape(value: &str) -> String {
    let single_line: String = value.chars().map(without_control).collect();
    single_line
        .replace('%', "%25")
        .replace('&', "%26")
        .replace('=', "%3D")
}

/// The playable entries of a `browse/browse` reply for `section`, at most
/// `LIBRARY_DISPLAY_LIMIT`, and the total HEOS reports.
pub fn heos_library_page(
    message: &HeosMessage,
    section: LibrarySection,
    sources: &MusicSources,
) -> Result<LibraryPage, ProtocolError> {
    let (fields, entries) = page_entries(message, BROWSE_COMMAND)?;
    let (source_id, container) = sources.location(section);
    let items: Vec<LibraryItem> = entries
        .iter()
        .enumerate()
        .filter_map(|(place, entry)| item(entry, section, source_id, container, place))
        .collect();
    let total = page_total(fields, 0, entries.len(), items.len())?;
    Ok(LibraryPage { items, total })
}

/// The reply's fields and at most `LIBRARY_DISPLAY_LIMIT` of its entries.
pub(crate) fn page_entries<'a>(
    message: &'a HeosMessage,
    command: &str,
) -> Result<(&'a BTreeMap<String, String>, &'a [Value]), ProtocolError> {
    let (fields, payload) = reply_fields(message, command)?;
    let entries = payload
        .as_array()
        .ok_or_else(|| malformed("list payload is not an array"))?;
    let shown = entries.len().min(LIBRARY_DISPLAY_LIMIT);
    Ok((fields, &entries[..shown]))
}

/// Every entry HEOS has from `start` on, less the `shown - kept` entries of this page that are
/// left out as unusable. HEOS answered TuneIn's top level with `returned=9&count=0`
/// (2026-11-15), so the count is never taken below what the page reaches.
pub(crate) fn page_total(
    fields: &BTreeMap<String, String>,
    start: usize,
    shown: usize,
    kept: usize,
) -> Result<usize, ProtocolError> {
    let count: usize = field(fields, COUNT_KEY)?
        .parse()
        .map_err(|_| malformed("list count is not a number"))?;
    let reached = start
        .checked_add(shown)
        .ok_or_else(|| malformed("page range beyond any list"))?;
    Ok(count.max(reached).saturating_sub(shown - kept))
}

fn item(
    entry: &Value,
    section: LibrarySection,
    source_id: i64,
    container: Option<&str>,
    place: usize,
) -> Option<LibraryItem> {
    let text = |key: &str| {
        entry
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| !value.is_empty())
    };
    if text("playable") != Some(PLAYABLE) {
        return None;
    }
    let name = listed_name(text("name")?);
    let (kind, container_id, preset) = match section {
        LibrarySection::Favourites => (LibraryItemKind::Station, None, Some(place + 1)),
        LibrarySection::History(HistoryKind::Stations) => {
            (LibraryItemKind::Station, container.map(str::to_owned), None)
        }
        // Without its media id, `add_to_queue` would take the whole TRACKS container.
        LibrarySection::History(HistoryKind::Tracks) => {
            text("mid")?;
            (LibraryItemKind::Track, container.map(str::to_owned), None)
        }
        LibrarySection::Playlists => (
            LibraryItemKind::Playlist,
            Some(text("cid")?.to_owned()),
            None,
        ),
    };
    Some(LibraryItem {
        name,
        kind,
        ids: LibraryIds {
            source_id,
            container_id,
            media_id: text("mid").map(str::to_owned),
            preset,
        },
        image_url: text("image_url").map(str::to_owned),
    })
}
