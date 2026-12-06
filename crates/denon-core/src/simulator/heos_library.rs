//! The simulated HEOS library, shaped after the receiver as measured on 2026-11-14: one
//! favourite, three history stations, no history tracks, no playlists; names and ids are made
//! up. Tracks and playlists added by a test follow the HEOS CLI specification.

use std::collections::BTreeMap;

use denon_protocol::{BROWSE_COMMAND, LIBRARY_DISPLAY_LIMIT};
use serde_json::{Value, json};

/// The ids `heos_get_music_sources.json` gives the library sources.
pub(super) const FAVOURITES_SOURCE: &str = "1028";
pub(super) const HISTORY_SOURCE: &str = "1026";
pub(super) const PLAYLISTS_SOURCE: &str = "1025";
const STATIONS_CONTAINER: &str = "STATIONS";
const TRACKS_CONTAINER: &str = "TRACKS";
/// HEOS CLI specification, error id 8; not measured (the account was signed in).
pub(super) const NOT_LOGGED_IN: &str = "eid=8&text=User not logged in";
/// HEOS CLI specification, error id 3 (invalid argument); not measured.
pub(super) const INVALID_ARGUMENT: &str = "eid=3&text=Invalid argument";
const STATION_TYPE: &str = "station";
const SONG_TYPE: &str = "song";
const PLAYLIST_TYPE: &str = "playlist";

#[derive(Clone)]
pub(super) struct LibraryEntry {
    pub(super) name: String,
    pub(super) id: String,
}

fn entries(list: &[(&str, &str)]) -> Vec<LibraryEntry> {
    list.iter()
        .map(|(name, id)| LibraryEntry {
            name: (*name).to_owned(),
            id: (*id).to_owned(),
        })
        .collect()
}

pub(super) struct LibraryModel {
    pub(super) favourites: Vec<LibraryEntry>,
    pub(super) history_stations: Vec<LibraryEntry>,
    pub(super) history_tracks: Vec<LibraryEntry>,
    pub(super) playlists: Vec<LibraryEntry>,
    pub(super) signed_in: bool,
}

impl Default for LibraryModel {
    fn default() -> Self {
        Self {
            favourites: entries(&[("Station One", "s100001")]),
            history_stations: entries(&[
                ("Station One", "s100001"),
                ("Station Two", "s100002"),
                ("Station Two (Alt)", "s100002"),
            ]),
            history_tracks: Vec::new(),
            playlists: Vec::new(),
            signed_in: true,
        }
    }
}

/// Test names become entries with generated ids.
pub(super) fn named(names: &[&str], id_prefix: &str) -> Vec<LibraryEntry> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| LibraryEntry {
            name: (*name).to_owned(),
            id: format!("{id_prefix}{}", index + 1),
        })
        .collect()
}

impl LibraryModel {
    /// The `browse/browse` reply for `sid` and `cid`, or the fields of a `fail`.
    pub(super) fn browse(&self, fields: &BTreeMap<&str, &str>) -> Result<String, &'static str> {
        if !self.signed_in {
            return Err(NOT_LOGGED_IN);
        }
        let source = fields.get("sid").copied().unwrap_or_default();
        let container = fields.get("cid").copied();
        let (list, kind) = match (source, container) {
            (FAVOURITES_SOURCE, None) => (&self.favourites, STATION_TYPE),
            (HISTORY_SOURCE, Some(STATIONS_CONTAINER)) => (&self.history_stations, STATION_TYPE),
            (HISTORY_SOURCE, Some(TRACKS_CONTAINER)) => (&self.history_tracks, SONG_TYPE),
            (PLAYLISTS_SOURCE, None) => (&self.playlists, PLAYLIST_TYPE),
            _ => return Err(INVALID_ARGUMENT),
        };
        let payload: Vec<Value> = list
            .iter()
            .take(LIBRARY_DISPLAY_LIMIT)
            .map(|entry| entry_json(entry, kind))
            .collect();
        let location = container.map(|id| format!("&cid={id}")).unwrap_or_default();
        let last = LIBRARY_DISPLAY_LIMIT - 1;
        let message = format!(
            "sid={source}{location}&range=0,{last}&returned={}&count={}",
            payload.len(),
            list.len()
        );
        Ok(json!({
            "heos": { "command": BROWSE_COMMAND, "result": "success", "message": message },
            "payload": payload
        })
        .to_string())
    }

    /// Option 19 of `set_service_option`: the playing station joins the favourites once.
    pub(super) fn add_favourite(&mut self, name: &str, id: &str) {
        if !self.favourites.iter().any(|entry| entry.id == id) {
            self.favourites.push(LibraryEntry {
                name: name.to_owned(),
                id: id.to_owned(),
            });
        }
    }

    /// Option 20: the favourite with this `mid` leaves the list.
    pub(super) fn remove_favourite(&mut self, id: &str) {
        self.favourites.retain(|entry| entry.id != id);
    }
}

fn entry_json(entry: &LibraryEntry, kind: &str) -> Value {
    if kind == PLAYLIST_TYPE {
        return json!({
            "container": "yes", "type": kind, "cid": entry.id, "playable": "yes", "name": entry.name
        });
    }
    json!({ "container": "no", "mid": entry.id, "type": kind, "playable": "yes", "name": entry.name })
}
