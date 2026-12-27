//! Browsing and searching HEOS music sources (TuneIn, Local Music, streaming services), and
//! playing from them. Measured on the X3800H on 2026-11-15 for TuneIn and a USB stick;
//! `add_to_queue` actions 2 and 4 and signed-in streaming services are from the HEOS CLI
//! specification.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::error::ProtocolError;
use crate::heos::{
    GET_MUSIC_SOURCES_COMMAND, HeosMessage, PLAYER_ID_KEY, listed_name, malformed, reply_fields,
};
use crate::heos_library::{
    ADD_TO_QUEUE_COMMAND, BROWSE_COMMAND, LIBRARY_DISPLAY_LIMIT, LibraryIds, PLAY_STREAM_COMMAND,
    escape, page_entries, page_total,
};

pub const SEARCH_COMMAND: &str = "browse/search";
pub const GET_SEARCH_CRITERIA_COMMAND: &str = "browse/get_search_criteria";
/// The library dialog shows these, so they are left out of the sources.
const LIBRARY_SOURCE_NAMES: [&str; 3] = ["Favorites", "History", "Playlists"];
const RANGE_KEY: &str = "range";
const YES: &str = "yes";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicSourceKind {
    /// `music_service`: TuneIn, Amazon, Tidal …
    Service,
    /// `heos_server`: Local Music, whose entries are media servers and USB sticks.
    Server,
    /// `heos_service`: Favorites, History, Playlists, AUX Input.
    Library,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MusicSource {
    pub id: i64,
    pub name: String,
    /// HEOS listed every streaming service `false` although TuneIn browsed and played.
    pub available: bool,
    pub kind: MusicSourceKind,
    /// The picture HEOS names for it, as sent; `None` when it names none.
    pub image_url: Option<String>,
}

impl MusicSource {
    /// Services and servers; the library sources and inputs are not browsed here.
    pub fn is_browsable(&self) -> bool {
        let is_library = LIBRARY_SOURCE_NAMES.contains(&self.name.as_str());
        matches!(
            self.kind,
            MusicSourceKind::Service | MusicSourceKind::Server
        ) && !is_library
    }
}

pub fn heos_music_source_list(message: &HeosMessage) -> Result<Vec<MusicSource>, ProtocolError> {
    let (_, payload) = reply_fields(message, GET_MUSIC_SOURCES_COMMAND)?;
    let sources = payload
        .as_array()
        .ok_or_else(|| malformed("music source payload is not an array"))?;
    Ok(sources.iter().filter_map(music_source).collect())
}

fn music_source(source: &Value) -> Option<MusicSource> {
    let kind = match text(source, "type")? {
        "music_service" => MusicSourceKind::Service,
        "heos_server" => MusicSourceKind::Server,
        "heos_service" => MusicSourceKind::Library,
        _ => MusicSourceKind::Other,
    };
    Some(MusicSource {
        id: source.get("sid")?.as_i64()?,
        name: listed_name(text(source, "name")?),
        available: text(source, "available") == Some("true"),
        kind,
        image_url: picture(source),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseContainer {
    pub id: String,
    pub name: String,
}

/// Where a browse stands: a source and the containers opened in it. Opening a media server in
/// Local Music enters that server as a source of its own and keeps the way back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseLocation {
    pub source_id: i64,
    pub source_name: String,
    pub containers: Vec<BrowseContainer>,
    pub parent: Option<Box<BrowseLocation>>,
}

impl BrowseLocation {
    pub fn source(source_id: i64, source_name: &str) -> Self {
        Self {
            source_id,
            source_name: source_name.to_owned(),
            containers: Vec::new(),
            parent: None,
        }
    }

    pub fn opened(&self, container: BrowseContainer) -> Self {
        let mut opened = self.clone();
        opened.containers.push(container);
        opened
    }

    /// The location an entry leads to; `None` for an entry that only plays.
    pub fn entered(&self, entry: &BrowseEntry) -> Option<Self> {
        if entry.kind == BrowseEntryKind::Server {
            let mut server = Self::source(entry.ids.source_id, &entry.name);
            server.parent = Some(Box::new(self.clone()));
            return Some(server);
        }
        let id = entry.ids.container_id.clone().filter(|_| entry.container)?;
        Some(self.opened(BrowseContainer {
            id,
            name: entry.name.clone(),
        }))
    }

    /// One level up; `None` at the source's top level.
    pub fn back(&self) -> Option<Self> {
        if self.containers.is_empty() {
            return self.parent.as_deref().cloned();
        }
        let mut back = self.clone();
        back.containers.pop();
        Some(back)
    }

    /// Source and container names, outermost first, for the path line.
    pub fn names(&self) -> Vec<&str> {
        let mut names = self
            .parent
            .as_deref()
            .map(BrowseLocation::names)
            .unwrap_or_default();
        names.push(&self.source_name);
        names.extend(
            self.containers
                .iter()
                .map(|container| container.name.as_str()),
        );
        names
    }

    fn container_id(&self) -> Option<&str> {
        self.containers
            .last()
            .map(|container| container.id.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowseEntryKind {
    Container,
    /// A media server or USB stick under Local Music.
    Server,
    Station,
    Track,
    Album,
    Playlist,
    Artist,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowseEntry {
    pub name: String,
    pub kind: BrowseEntryKind,
    /// The container is the entry's own for a container, else the one it was listed in.
    pub ids: LibraryIds,
    pub playable: bool,
    pub container: bool,
    /// The picture HEOS names for it, as sent; `None` when it names none.
    pub image_url: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowsePage {
    pub entries: Vec<BrowseEntry>,
    /// The place of the first entry in the whole list.
    pub start: usize,
    /// HEOS's place after this page: left-out entries count, so the next page starts here.
    pub next: usize,
    pub total: usize,
}

impl BrowsePage {
    /// Entries HEOS has after this page; none once a reply listed nothing, so paging stops.
    pub fn remaining(&self) -> usize {
        if self.next == self.start {
            return 0;
        }
        self.total
            .saturating_sub(self.start.saturating_add(self.entries.len()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchCriterion {
    pub id: i64,
    pub name: String,
    pub wildcard: bool,
}

/// `add_to_queue` actions. Measured: play now (1), add to end (3); from the HEOS CLI
/// specification: play next (2), replace and play (4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueMode {
    PlayNow,
    PlayNext,
    AddToEnd,
    ReplaceAndPlay,
}

impl QueueMode {
    fn action(self) -> u8 {
        match self {
            Self::PlayNow => 1,
            Self::PlayNext => 2,
            Self::AddToEnd => 3,
            Self::ReplaceAndPlay => 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowseRequest {
    Sources,
    Browse {
        location: BrowseLocation,
        start: usize,
    },
    SearchCriteria {
        source_id: i64,
    },
    Search {
        source_id: i64,
        criterion_id: i64,
        text: String,
        start: usize,
    },
    /// A station plays at once whatever the mode.
    Play {
        entry: BrowseEntry,
        mode: QueueMode,
    },
}

impl BrowseRequest {
    /// The HEOS command line without the `heos://` scheme.
    pub fn request(&self, player_id: i64) -> String {
        match self {
            Self::Sources => GET_MUSIC_SOURCES_COMMAND.to_owned(),
            Self::Browse { location, start } => {
                let container = location
                    .container_id()
                    .map(|id| format!("&cid={}", escape(id)))
                    .unwrap_or_default();
                format!(
                    "{BROWSE_COMMAND}?sid={}{container}&{}",
                    location.source_id,
                    range(*start)
                )
            }
            Self::SearchCriteria { source_id } => {
                format!("{GET_SEARCH_CRITERIA_COMMAND}?sid={source_id}")
            }
            Self::Search {
                source_id,
                criterion_id,
                text,
                start,
            } => format!(
                "{SEARCH_COMMAND}?sid={source_id}&search={}&scid={criterion_id}&{}",
                escape(text),
                range(*start)
            ),
            Self::Play { entry, mode } => play_request(entry, *mode, player_id),
        }
    }
}

fn range(start: usize) -> String {
    let last = start.saturating_add(LIBRARY_DISPLAY_LIMIT - 1);
    format!("{RANGE_KEY}={start},{last}")
}

fn play_request(entry: &BrowseEntry, mode: QueueMode, player_id: i64) -> String {
    let ids = &entry.ids;
    let player = format!("{PLAYER_ID_KEY}={player_id}");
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
    let is_station = entry.kind == BrowseEntryKind::Station && !entry.container;
    if is_station {
        return format!(
            "{PLAY_STREAM_COMMAND}?{player}&sid={source}{container}{media}&name={}",
            escape(&entry.name)
        );
    }
    format!(
        "{ADD_TO_QUEUE_COMMAND}?{player}&sid={source}{container}{media}&aid={}",
        mode.action()
    )
}

/// One level of `location`, at most `LIBRARY_DISPLAY_LIMIT` entries; entries that neither open
/// nor play are left out and not counted.
pub fn heos_browse_page(
    message: &HeosMessage,
    location: &BrowseLocation,
) -> Result<BrowsePage, ProtocolError> {
    page(
        message,
        BROWSE_COMMAND,
        location.source_id,
        location.container_id(),
    )
}

/// One page of search hits in `source_id`.
pub fn heos_search_page(
    message: &HeosMessage,
    source_id: i64,
) -> Result<BrowsePage, ProtocolError> {
    page(message, SEARCH_COMMAND, source_id, None)
}

fn page(
    message: &HeosMessage,
    command: &str,
    source_id: i64,
    parent: Option<&str>,
) -> Result<BrowsePage, ProtocolError> {
    let (fields, listed) = page_entries(message, command)?;
    let start = range_start(fields);
    let entries: Vec<BrowseEntry> = listed
        .iter()
        .filter_map(|value| entry(value, source_id, parent))
        .collect();
    let total = page_total(fields, start, listed.len(), entries.len())?;
    let next = start
        .checked_add(listed.len())
        .ok_or_else(|| malformed("page range beyond any list"))?;
    Ok(BrowsePage {
        entries,
        start,
        next,
        total,
    })
}

/// `range=10,19` names the first entry's place; a reply without it starts at 0.
pub(crate) fn range_start(fields: &BTreeMap<String, String>) -> usize {
    fields
        .get(RANGE_KEY)
        .and_then(|range| range.split(',').next())
        .and_then(|start| start.trim().parse().ok())
        .unwrap_or_default()
}

fn entry(value: &Value, source_id: i64, parent: Option<&str>) -> Option<BrowseEntry> {
    let kind_text = text(value, "type").unwrap_or_default();
    let kind = entry_kind(kind_text);
    let is_server = kind == BrowseEntryKind::Server;
    let container = is_server || text(value, "container") == Some(YES);
    let own_container = text(value, "cid").filter(|_| container);
    let container_id = own_container.or(parent).map(str::to_owned);
    // `add_to_queue` needs the container an entry was listed in; a search hit has none, and
    // only a station plays without one (`play_stream`).
    let can_queue = kind == BrowseEntryKind::Station || container_id.is_some();
    // Without its media id an item would be queued as the folder it was listed in, which
    // `add_to_queue` takes as every song there.
    let names_itself =
        container || kind == BrowseEntryKind::Station || text(value, "mid").is_some();
    // Likewise a folder without its own id would be queued by its parent's; a server is entered
    // by its source id instead.
    let names_its_folder = !container || is_server || own_container.is_some();
    let playable =
        text(value, "playable") == Some(YES) && can_queue && names_itself && names_its_folder;
    if !container && !playable {
        return None;
    }
    let entry_source = value
        .get("sid")
        .and_then(Value::as_i64)
        .filter(|_| is_server);
    Some(BrowseEntry {
        name: listed_name(text(value, "name")?),
        kind,
        ids: LibraryIds {
            source_id: entry_source.unwrap_or(source_id),
            container_id,
            media_id: text(value, "mid").map(str::to_owned),
            preset: None,
        },
        playable,
        container,
        image_url: picture(value),
    })
}

/// As sent, not unescaped like a name: the address can hold escaped characters of its own.
fn picture(value: &Value) -> Option<String> {
    text(value, "image_url").map(str::to_owned)
}

fn entry_kind(kind: &str) -> BrowseEntryKind {
    match kind {
        "container" | "genre" => BrowseEntryKind::Container,
        "heos_server" => BrowseEntryKind::Server,
        "station" => BrowseEntryKind::Station,
        "song" => BrowseEntryKind::Track,
        "album" => BrowseEntryKind::Album,
        "playlist" => BrowseEntryKind::Playlist,
        "artist" => BrowseEntryKind::Artist,
        _ => BrowseEntryKind::Other,
    }
}

pub fn heos_search_criteria(message: &HeosMessage) -> Result<Vec<SearchCriterion>, ProtocolError> {
    let (_, payload) = reply_fields(message, GET_SEARCH_CRITERIA_COMMAND)?;
    let criteria = payload.as_array().map(Vec::as_slice).unwrap_or_default();
    Ok(criteria
        .iter()
        .filter_map(|criterion| {
            Some(SearchCriterion {
                id: criterion.get("scid")?.as_i64()?,
                name: listed_name(text(criterion, "name")?),
                wildcard: text(criterion, "wildcard") == Some(YES),
            })
        })
        .collect())
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
}
