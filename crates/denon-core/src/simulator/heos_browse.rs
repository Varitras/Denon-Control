//! The simulated HEOS music sources, shaped after the receiver as measured on 2026-11-15: a
//! TuneIn tree with a search, Local Music with one USB stick (names made up), and Amazon refusing
//! because nobody signed in.

use std::collections::{BTreeMap, BTreeSet};

use denon_protocol::{BROWSE_COMMAND, LIBRARY_DISPLAY_LIMIT, SEARCH_COMMAND};
use serde_json::{Value, json};

const TUNEIN_SOURCE: &str = "3";
const AMAZON_SOURCE: &str = "13";
const LOCAL_MUSIC_SOURCE: &str = "1024";
const USB_SERVER: i64 = -1000;
/// The one search criterion TuneIn reported.
const STATION_CRITERION: i64 = 4;
/// Amazon's answer to a browse without a sign-in (2026-11-15).
pub(super) const SERVICE_REFUSED: &str = "eid=12&text=System error&syserrno=-1061";

/// An entry of a HEOS list the simulator shows, with a made-up name.
#[derive(Debug, Clone)]
pub struct SimulatedMusic {
    pub(super) name: String,
    kind: &'static str,
    /// The `cid` of a container and the `mid` of anything else.
    pub(super) id: String,
    container: bool,
    playable: bool,
    server: Option<i64>,
    pub(super) picture: Option<String>,
}

impl SimulatedMusic {
    fn new(name: &str, kind: &'static str, id: &str, container: bool, playable: bool) -> Self {
        Self {
            name: name.to_owned(),
            kind,
            id: id.to_owned(),
            container,
            playable,
            server: None,
            picture: None,
        }
    }

    pub fn station(name: &str, id: &str) -> Self {
        Self::new(name, "station", id, false, true)
    }

    pub fn song(name: &str, id: &str) -> Self {
        Self::new(name, "song", id, false, true)
    }

    /// Opens and plays, as a playlist does.
    pub fn album(name: &str, id: &str) -> Self {
        Self::new(name, "album", id, true, true)
    }

    pub fn playlist(name: &str, id: &str) -> Self {
        Self::new(name, "playlist", id, true, true)
    }

    pub fn artist(name: &str, id: &str) -> Self {
        Self::new(name, "artist", id, true, false)
    }

    pub fn folder(name: &str, id: &str) -> Self {
        Self::new(name, "container", id, true, false)
    }

    /// A media server; `source_id` is the source its own levels are kept under.
    pub fn server(name: &str, source_id: i64) -> Self {
        Self {
            server: Some(source_id),
            ..Self::new(name, "heos_server", "", true, false)
        }
    }

    /// An entry that neither opens nor plays.
    pub fn unusable(name: &str) -> Self {
        Self::new(name, "song", "unusable", false, false)
    }

    pub fn with_picture(mut self, url: &str) -> Self {
        self.picture = Some(url.to_owned());
        self
    }
}

struct SearchKind {
    id: i64,
    name: String,
    entries: Vec<SimulatedMusic>,
}

pub(super) struct BrowseModel {
    levels: BTreeMap<(String, Option<String>), Vec<SimulatedMusic>>,
    searches: BTreeMap<String, Vec<SearchKind>>,
    refusing: BTreeSet<String>,
    /// Where every page claims to start, whatever was asked for.
    claimed_start: Option<usize>,
}

impl Default for BrowseModel {
    fn default() -> Self {
        let usb = USB_SERVER.to_string();
        let mut levels = BTreeMap::new();
        let mut level = |source: &str, container: Option<&str>, nodes: Vec<SimulatedMusic>| {
            levels.insert((source.to_owned(), container.map(str::to_owned)), nodes);
        };
        level(
            TUNEIN_SOURCE,
            None,
            vec![
                SimulatedMusic::folder("Local Radio", "tunein-local"),
                SimulatedMusic::folder("Trending", "tunein-trending"),
            ],
        );
        level(
            TUNEIN_SOURCE,
            Some("tunein-trending"),
            vec![
                SimulatedMusic::station("CNBC", "s110052"),
                SimulatedMusic::station("Jazz FM", "s200"),
            ],
        );
        level(
            LOCAL_MUSIC_SOURCE,
            None,
            vec![SimulatedMusic::server("Denon AVC-X3800H", USB_SERVER)],
        );
        level(
            &usb,
            None,
            vec![
                SimulatedMusic::folder("All", "usb1/all"),
                SimulatedMusic::folder("Albums", "usb1/alb"),
                SimulatedMusic::folder("Browse Folders", "usb1/fol"),
            ],
        );
        let songs = vec![
            SimulatedMusic::song("Song 1", "usb1/all/t-1"),
            SimulatedMusic::song("Song 2", "usb1/all/t-2"),
            SimulatedMusic::song("Song 3", "usb1/all/t-3"),
        ];
        level(&usb, Some("usb1/all"), songs.clone());
        level(
            &usb,
            Some("usb1/alb"),
            vec![SimulatedMusic::album("Album 1", "usb1/alb/a-1")],
        );
        level(&usb, Some("usb1/alb/a-1"), songs[..2].to_vec());
        level(
            &usb,
            Some("usb1/fol"),
            vec![
                SimulatedMusic::new("Folder 1", "container", "usb1/fol/Folder 1", true, true),
                SimulatedMusic::song("Song 1", "usb1/fol/Song 1"),
            ],
        );
        Self {
            levels,
            searches: BTreeMap::from([(
                TUNEIN_SOURCE.to_owned(),
                vec![station_search(&["Jazz FM", "Smooth Jazz"])],
            )]),
            refusing: BTreeSet::from([AMAZON_SOURCE.to_owned()]),
            claimed_start: None,
        }
    }
}

/// Stations with generated ids, under the criterion TuneIn reported.
fn station_search(names: &[&str]) -> SearchKind {
    let entries = names.iter().enumerate();
    let entries =
        entries.map(|(index, name)| SimulatedMusic::station(name, &format!("s{}", 9000 + index)));
    SearchKind {
        id: STATION_CRITERION,
        name: "Station".to_owned(),
        entries: entries.collect(),
    }
}

impl BrowseModel {
    /// Whether `source` belongs to this model rather than to the HEOS library (favourites,
    /// history, playlists).
    pub(super) fn knows(&self, source: &str) -> bool {
        self.refusing.contains(source)
            || self.levels.keys().any(|(known, _)| known == source)
            || source == AMAZON_SOURCE
    }

    /// A source that offers no search does not get one by this.
    pub(super) fn set_search_results(&mut self, source: i64, names: &[&str]) {
        if let Some(kinds) = self.searches.get_mut(&source.to_string()) {
            *kinds = vec![station_search(names)];
        }
    }

    pub(super) fn set_searches(&mut self, source: i64, kinds: &[(i64, &str, Vec<SimulatedMusic>)]) {
        let kinds = kinds.iter().map(|(id, name, entries)| SearchKind {
            id: *id,
            name: (*name).to_owned(),
            entries: entries.clone(),
        });
        self.searches.insert(source.to_string(), kinds.collect());
    }

    pub(super) fn set_level(
        &mut self,
        source: i64,
        container: Option<&str>,
        entries: Vec<SimulatedMusic>,
    ) {
        let place = (source.to_string(), container.map(str::to_owned));
        self.levels.insert(place, entries);
    }

    pub(super) fn set_claimed_start(&mut self, start: Option<usize>) {
        self.claimed_start = start;
    }

    /// The picture of the entry a request names by its id only.
    pub(super) fn picture_of(&self, id: &str) -> Option<String> {
        let listed = self.levels.values().flatten();
        let found = self
            .searches
            .values()
            .flatten()
            .flat_map(|kind| &kind.entries);
        let mut entries = listed.chain(found);
        entries.find(|entry| entry.id == id)?.picture.clone()
    }

    pub(super) fn set_refusing(&mut self, source: i64, refusing: bool) {
        let source = source.to_string();
        if refusing {
            self.refusing.insert(source);
            return;
        }
        self.refusing.remove(&source);
    }

    /// The `browse/browse` reply, or the fields of a `fail`.
    pub(super) fn browse(
        &self,
        source: &str,
        container: Option<&str>,
        start: usize,
    ) -> Result<String, &'static str> {
        if self.refusing.contains(source) {
            return Err(SERVICE_REFUSED);
        }
        let key = (source.to_owned(), container.map(str::to_owned));
        let nodes = self.levels.get(&key).cloned().unwrap_or_default();
        let location = container.map(|id| format!("&cid={id}")).unwrap_or_default();
        Ok(page(
            BROWSE_COMMAND,
            &format!("sid={source}{location}"),
            &nodes,
            start,
            self.claimed_start,
        ))
    }

    pub(super) fn search_criteria(&self, source: &str) -> Vec<Value> {
        let kinds = self.searches.get(source).map(Vec::as_slice);
        let kinds = kinds.unwrap_or_default().iter();
        kinds
            .map(|kind| json!({ "name": kind.name, "scid": kind.id, "wildcard": "no" }))
            .collect()
    }

    /// Entries of that kind whose name holds `text`, without case.
    pub(super) fn search(
        &self,
        source: &str,
        text: &str,
        criterion: &str,
        start: usize,
    ) -> Result<String, &'static str> {
        if self.refusing.contains(source) {
            return Err(SERVICE_REFUSED);
        }
        let wanted = text.to_lowercase();
        let kinds = self.searches.get(source).map(Vec::as_slice);
        let mut kinds = kinds.unwrap_or_default().iter();
        let kind = kinds.find(|kind| kind.id.to_string() == criterion);
        let entries = kind.map(|kind| kind.entries.as_slice()).unwrap_or_default();
        let hits: Vec<SimulatedMusic> = entries
            .iter()
            .filter(|entry| entry.name.to_lowercase().contains(&wanted))
            .cloned()
            .collect();
        let message = format!("sid={source}&search={text}&scid={criterion}");
        Ok(page(
            SEARCH_COMMAND,
            &message,
            &hits,
            start,
            self.claimed_start,
        ))
    }

    /// The songs a queue request names: one song by `mid`, or every song of a container.
    pub(super) fn songs(
        &self,
        source: &str,
        container: Option<&str>,
        media: Option<&str>,
    ) -> Vec<String> {
        let key = (source.to_owned(), container.map(str::to_owned));
        let level = self.levels.get(&key).map(Vec::as_slice).unwrap_or_default();
        if let Some(media) = media {
            return level
                .iter()
                .filter(|node| node.id == media)
                .map(|node| node.name.clone())
                .collect();
        }
        level
            .iter()
            .filter(|node| node.playable && !node.container)
            .map(|node| node.name.clone())
            .collect()
    }
}

fn page(
    command: &str,
    location: &str,
    nodes: &[SimulatedMusic],
    start: usize,
    claimed_start: Option<usize>,
) -> String {
    let claimed = claimed_start.unwrap_or(start);
    let last = claimed + LIBRARY_DISPLAY_LIMIT - 1;
    let payload: Vec<Value> = nodes
        .iter()
        .skip(start)
        .take(LIBRARY_DISPLAY_LIMIT)
        .map(node_json)
        .collect();
    let message = format!(
        "{location}&range={claimed},{last}&returned={}&count={}",
        payload.len(),
        nodes.len()
    );
    json!({ "heos": { "command": command, "result": "success", "message": message }, "payload": payload })
        .to_string()
}

fn node_json(node: &SimulatedMusic) -> Value {
    let yes_no = |flag: bool| if flag { "yes" } else { "no" };
    let picture = node.picture.as_deref().unwrap_or_default();
    if let Some(server) = node.server {
        return json!({ "name": node.name, "type": node.kind, "sid": server, "image_url": picture });
    }
    let id_key = if node.container { "cid" } else { "mid" };
    json!({
        "container": yes_no(node.container),
        id_key: node.id,
        "type": node.kind,
        "playable": yes_no(node.playable),
        "name": node.name,
        "image_url": picture,
    })
}
