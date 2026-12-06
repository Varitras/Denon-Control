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

/// A level entry; `id` is the `cid` of a container and the `mid` of anything else.
#[derive(Clone)]
pub(super) struct BrowseNode {
    pub(super) name: String,
    kind: &'static str,
    pub(super) id: String,
    container: bool,
    playable: bool,
    server: Option<i64>,
}

fn node(name: &str, kind: &'static str, id: &str, container: bool, playable: bool) -> BrowseNode {
    BrowseNode {
        name: name.to_owned(),
        kind,
        id: id.to_owned(),
        container,
        playable,
        server: None,
    }
}

fn station(name: &str, id: &str) -> BrowseNode {
    node(name, "station", id, false, true)
}

fn song(name: &str, id: &str) -> BrowseNode {
    node(name, "song", id, false, true)
}

pub(super) struct BrowseModel {
    levels: BTreeMap<(String, Option<String>), Vec<BrowseNode>>,
    search_results: BTreeMap<String, Vec<String>>,
    refusing: BTreeSet<String>,
}

impl Default for BrowseModel {
    fn default() -> Self {
        let usb = USB_SERVER.to_string();
        let mut levels = BTreeMap::new();
        let mut level = |source: &str, container: Option<&str>, nodes: Vec<BrowseNode>| {
            levels.insert((source.to_owned(), container.map(str::to_owned)), nodes);
        };
        level(
            TUNEIN_SOURCE,
            None,
            vec![
                node("Local Radio", "container", "tunein-local", true, false),
                node("Trending", "container", "tunein-trending", true, false),
            ],
        );
        level(
            TUNEIN_SOURCE,
            Some("tunein-trending"),
            vec![station("CNBC", "s110052"), station("Jazz FM", "s200")],
        );
        level(
            LOCAL_MUSIC_SOURCE,
            None,
            vec![BrowseNode {
                server: Some(USB_SERVER),
                ..node("Denon AVC-X3800H", "heos_server", "", true, false)
            }],
        );
        level(
            &usb,
            None,
            vec![
                node("All", "container", "usb1/all", true, false),
                node("Albums", "container", "usb1/alb", true, false),
                node("Browse Folders", "container", "usb1/fol", true, false),
            ],
        );
        let songs = vec![
            song("Song 1", "usb1/all/t-1"),
            song("Song 2", "usb1/all/t-2"),
            song("Song 3", "usb1/all/t-3"),
        ];
        level(&usb, Some("usb1/all"), songs.clone());
        level(
            &usb,
            Some("usb1/alb"),
            vec![node("Album 1", "album", "usb1/alb/a-1", true, true)],
        );
        level(&usb, Some("usb1/alb/a-1"), songs[..2].to_vec());
        level(
            &usb,
            Some("usb1/fol"),
            vec![
                node("Folder 1", "container", "usb1/fol/Folder 1", true, true),
                song("Song 1", "usb1/fol/Song 1"),
            ],
        );
        Self {
            levels,
            search_results: BTreeMap::from([(
                TUNEIN_SOURCE.to_owned(),
                vec!["Jazz FM".to_owned(), "Smooth Jazz".to_owned()],
            )]),
            refusing: BTreeSet::from([AMAZON_SOURCE.to_owned()]),
        }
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

    pub(super) fn set_search_results(&mut self, source: i64, names: &[&str]) {
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        self.search_results.insert(source.to_string(), names);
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
        ))
    }

    pub(super) fn search_criteria(&self, source: &str) -> Vec<Value> {
        if source != TUNEIN_SOURCE {
            return Vec::new();
        }
        vec![json!({ "name": "Station", "scid": STATION_CRITERION, "wildcard": "no" })]
    }

    /// Stations whose name holds `text`, without case.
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
        let hits: Vec<BrowseNode> = self
            .search_results
            .get(source)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, name)| name.to_lowercase().contains(&wanted))
            .map(|(index, name)| station(name, &format!("s{}", 9000 + index)))
            .collect();
        let message = format!("sid={source}&search={text}&scid={criterion}");
        Ok(page(SEARCH_COMMAND, &message, &hits, start))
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

fn page(command: &str, location: &str, nodes: &[BrowseNode], start: usize) -> String {
    let last = start + LIBRARY_DISPLAY_LIMIT - 1;
    let payload: Vec<Value> = nodes
        .iter()
        .skip(start)
        .take(LIBRARY_DISPLAY_LIMIT)
        .map(node_json)
        .collect();
    let message = format!(
        "{location}&range={start},{last}&returned={}&count={}",
        payload.len(),
        nodes.len()
    );
    json!({ "heos": { "command": command, "result": "success", "message": message }, "payload": payload })
        .to_string()
}

fn node_json(node: &BrowseNode) -> Value {
    let yes_no = |flag: bool| if flag { "yes" } else { "no" };
    if let Some(server) = node.server {
        return json!({ "name": node.name, "type": node.kind, "sid": server });
    }
    let id_key = if node.container { "cid" } else { "mid" };
    json!({
        "container": yes_no(node.container),
        id_key: node.id,
        "type": node.kind,
        "playable": yes_no(node.playable),
        "name": node.name,
    })
}
