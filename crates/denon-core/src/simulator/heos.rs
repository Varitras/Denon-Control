use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use denon_protocol::{
    ADD_TO_QUEUE_COMMAND, BROWSE_COMMAND, CLEAR_QUEUE_COMMAND, ENABLE_CHANGE_EVENTS,
    GET_MUSIC_SOURCES_COMMAND, GET_NOW_PLAYING_COMMAND, GET_PLAY_MODE_COMMAND,
    GET_PLAY_STATE_COMMAND, GET_PLAYERS_COMMAND, GET_QUEUE_COMMAND, GET_SEARCH_CRITERIA_COMMAND,
    HEOS_SCHEME, LibrarySection, MOVE_QUEUE_ITEM_COMMAND, NOW_PLAYING_CHANGED_EVENT,
    PLAY_NEXT_COMMAND, PLAY_PRESET_COMMAND, PLAY_PREVIOUS_COMMAND, PLAY_QUEUE_COMMAND,
    PLAY_STATE_CHANGED_EVENT, PLAY_STREAM_COMMAND, PLAYBACK_ERROR_EVENT, PLAYER_ID_KEY,
    PROGRESS_EVENT, QUEUE_CHANGED_EVENT, QUEUE_PAGE_SIZE, REGISTER_FOR_CHANGE_EVENTS_COMMAND,
    REMOVE_FROM_QUEUE_COMMAND, REPEAT_MODE_CHANGED_EVENT, SAVE_QUEUE_COMMAND, SEARCH_COMMAND,
    SET_PLAY_MODE_COMMAND, SET_PLAY_STATE_COMMAND, SET_SERVICE_OPTION_COMMAND,
    SHUFFLE_MODE_CHANGED_EVENT,
};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedSender;

use super::heos_browse::{BrowseModel, SimulatedMusic};
use super::heos_library::{
    HISTORY_SOURCE, INVALID_ARGUMENT, LibraryEntry, LibraryModel, NOT_LOGGED_IN, PLAYLISTS_SOURCE,
    named,
};
use super::{ClientId, Clients, Outgoing, fixture, lock, serve_lines};

const PLAYERS_RESPONSE: &str = fixture!("http/heos_get_players.json");
/// Synthetic: no now-playing answer was captured, the shape follows the HEOS CLI specification.
const NOW_PLAYING_RESPONSE: &str = fixture!("http/heos_now_playing.json");
const MUSIC_SOURCES_RESPONSE: &str = fixture!("http/heos_get_music_sources.json");
const LINE_END: &str = "\r\n";
const MILLISECONDS_PER_SECOND: u64 = 1000;
const SUCCESS: &str = "success";
const FAILURE: &str = "fail";
/// Error id 1 of the HEOS CLI specification.
const UNRECOGNISED_COMMAND: &str = "eid=1&text=Unrecognized Command";
/// What the X3800H answered to `play_next` on a station (measured 2026-10-28).
const SKIP_LIMIT: &str = "eid=17&text=Reached skip limit";
/// Error id 2 of the HEOS CLI specification ("invalid ID"), used for forced failures.
const FORCED_FAILURE_ID: &str = "eid=2";
const STATION_TYPE: &str = "station";
const STATE_KEY: &str = "state";
const REPEAT_KEY: &str = "repeat";
const SHUFFLE_KEY: &str = "shuffle";
const PLAY: &str = "play";
const PAUSE: &str = "pause";
const STOP: &str = "stop";
const REPEAT_OFF: &str = "off";
const SHUFFLE_OFF: &str = "off";
const QUEUE_ARTIST: &str = "ARTIST_NAME";
const SONG_TYPE: &str = "song";
const ADD_FAVOURITE_OPTION: &str = "19";
const PLAY_NOW_ACTION: &str = "1";
const PLAY_NEXT_ACTION: &str = "2";
const ADD_TO_END_ACTION: &str = "3";
const REPLACE_AND_PLAY_ACTION: &str = "4";
const REMOVE_FAVOURITE_OPTION: &str = "20";
/// HEOS CLI specification: a slow command first answers with this message, then for real.
const UNDER_PROCESS: &str = "command under process";
/// Measured 2026-12-06: `player_queue_changed` followed the reply after 19-56 ms.
const QUEUE_EDIT_DELAY: Duration = Duration::from_millis(50);
/// Measured 2026-12-15: `player_queue_changed` followed the replies to `add_to_queue`,
/// `play_preset` and `play_stream` after 22 ms.
const PLAY_QUEUE_EVENT_DELAY: Duration = Duration::from_millis(22);
/// The X3800H told the new place 1.3 s after a jump, as where the title stood by then
/// (2027-01-02).
const JUMP_TOLD_AFTER: Duration = Duration::from_millis(1300);
const QUEUE_EDIT_COMMANDS: [&str; 5] = [
    PLAY_QUEUE_COMMAND,
    REMOVE_FROM_QUEUE_COMMAND,
    MOVE_QUEUE_ITEM_COMMAND,
    CLEAR_QUEUE_COMMAND,
    SAVE_QUEUE_COMMAND,
];

/// A queue change by place (0-based); qids are places + 1 (measured 2026-12-06).
#[derive(Debug, Clone, Copy)]
enum QueueEdit {
    Play(usize),
    Remove(usize),
    Move { from: usize, to: usize },
    Clear,
}

/// The receiver's HEOS player as measured on 2026-10-28 on a station; a track source
/// (`song`) follows the HEOS CLI specification.
struct PlayerModel {
    now_playing: Value,
    state: &'static str,
    repeat: String,
    shuffle: String,
    queue: Vec<String>,
    position: usize,
    /// The length of the title told last.
    duration_milliseconds: u64,
    /// The next request of each named command answers `fail` with this text.
    failures: BTreeMap<String, String>,
    reply_delay: Duration,
    playback_requests: Vec<String>,
    /// Requests per command name, for tests that count reads.
    command_counts: BTreeMap<String, usize>,
    music_sources: Value,
    library: LibraryModel,
    browse: BrowseModel,
    library_requests: Vec<String>,
    queue_requests: Vec<String>,
    /// While set, a queue edit changes the queue only when its event goes out, after the reply.
    edits_after_reply: bool,
    /// The edit of the request just answered, applied once the reply has gone out.
    deferred_edit: Option<QueueEdit>,
    /// While unset, queue edits and playing music raise no `player_queue_changed`.
    queue_events: bool,
    queue_ids: bool,
    queue_reads: QueueReads,
}

/// How HEOS answers `get_queue`; observed 2027-01-02: answer after 20 s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueReads {
    AtOnce,
    /// "command under process" at once, the queue after this long.
    Slow(Duration),
    /// "command under process" and then nothing.
    Lost,
    /// Not a word.
    Silent,
}

impl PlayerModel {
    fn new() -> Self {
        Self {
            now_playing: serde_json::from_str(NOW_PLAYING_RESPONSE).expect("fixture is JSON"),
            state: PLAY,
            repeat: REPEAT_OFF.to_owned(),
            shuffle: SHUFFLE_OFF.to_owned(),
            queue: Vec::new(),
            position: 0,
            duration_milliseconds: 0,
            failures: BTreeMap::new(),
            reply_delay: Duration::ZERO,
            playback_requests: Vec::new(),
            command_counts: BTreeMap::new(),
            music_sources: serde_json::from_str(MUSIC_SOURCES_RESPONSE).expect("fixture is JSON"),
            library: LibraryModel::default(),
            browse: BrowseModel::default(),
            library_requests: Vec::new(),
            queue_requests: Vec::new(),
            edits_after_reply: false,
            deferred_edit: None,
            queue_events: true,
            queue_ids: true,
            queue_reads: QueueReads::AtOnce,
        }
    }

    fn payload_mut(&mut self) -> &mut serde_json::Map<String, Value> {
        self.now_playing["payload"]
            .as_object_mut()
            .expect("now-playing fixture has a payload object")
    }

    fn is_station(&self) -> bool {
        self.now_playing["payload"]["type"] == STATION_TYPE
    }

    fn play_station(&mut self, entry: &LibraryEntry) {
        let payload = self.payload_mut();
        payload.insert("type".to_owned(), Value::from(STATION_TYPE));
        payload.insert("station".to_owned(), Value::from(entry.name.clone()));
        payload.insert("album_id".to_owned(), Value::from(entry.id.clone()));
        payload.insert("song".to_owned(), Value::from(""));
        let picture = entry.picture.clone().unwrap_or_default();
        payload.insert("image_url".to_owned(), Value::from(picture));
    }

    fn play_song(&mut self, name: &str) {
        let payload = self.payload_mut();
        payload.insert("type".to_owned(), Value::from(SONG_TYPE));
        payload.insert("song".to_owned(), Value::from(name));
    }

    /// `add_to_queue` actions: 1 plays now and 3 appends (measured 2026-11-15); 2 plays next and
    /// 4 replaces the queue (HEOS CLI specification).
    fn queue_songs(&mut self, songs: Vec<String>, action: &str) -> Result<(), &'static str> {
        let after_current = (self.position + 1).min(self.queue.len());
        match action {
            PLAY_NOW_ACTION => {
                self.queue.splice(after_current..after_current, songs);
                let first = after_current.min(self.queue.len().saturating_sub(1));
                self.play_queue_entry(first);
            }
            PLAY_NEXT_ACTION => {
                self.queue.splice(after_current..after_current, songs);
            }
            ADD_TO_END_ACTION => self.queue.extend(songs),
            REPLACE_AND_PLAY_ACTION => {
                self.queue = songs;
                self.play_queue_entry(0);
            }
            _ => return Err(INVALID_ARGUMENT),
        }
        Ok(())
    }

    fn play_queue_entry(&mut self, position: usize) {
        self.position = position;
        let song = self.queue[position].clone();
        let payload = self.payload_mut();
        payload.insert("type".to_owned(), Value::from(SONG_TYPE));
        payload.insert("song".to_owned(), Value::from(song));
        payload.insert("qid".to_owned(), Value::from(position + 1));
    }
}

/// The reply to one request and the events it causes.
struct Answer {
    reply: String,
    events: Vec<String>,
    /// Sent `PLAY_QUEUE_EVENT_DELAY` after the reply.
    queue_event: Option<String>,
}

impl Answer {
    fn reply(reply: String) -> Self {
        Self {
            reply,
            events: Vec::new(),
            queue_event: None,
        }
    }

    fn with_events(reply: String, events: Vec<String>) -> Self {
        Self {
            reply,
            events,
            queue_event: None,
        }
    }
}

pub(super) struct HeosSide {
    pub(super) connections: Clients,
    subscribers: Clients,
    players: String,
    own_player: i64,
    player: Mutex<PlayerModel>,
}

impl HeosSide {
    /// The player list names the simulator's own address for this model, so a client finds
    /// its receiver among the players as it would on the real network.
    pub(super) fn new(player_address: &str, own_address: &str) -> Self {
        let players: Value = serde_json::from_str(PLAYERS_RESPONSE).expect("fixture is JSON");
        let own_player = players["payload"]
            .as_array()
            .and_then(|entries| entries.iter().find(|entry| entry["ip"] == player_address))
            .and_then(|entry| entry["pid"].as_i64())
            .expect("the player list names this model's address");
        Self {
            connections: Clients::default(),
            subscribers: Clients::default(),
            players: PLAYERS_RESPONSE
                .trim_end()
                .replace(player_address, own_address),
            own_player,
            player: Mutex::new(PlayerModel::new()),
        }
    }

    pub(super) fn set_now_playing_song(&self, song: &str) {
        lock(&self.player)
            .payload_mut()
            .insert("song".to_owned(), Value::from(song));
    }

    pub(super) fn set_now_playing_image_url(&self, url: &str) {
        lock(&self.player)
            .payload_mut()
            .insert("image_url".to_owned(), Value::from(url));
    }

    pub(super) fn set_media_kind(&self, kind: &str) {
        lock(&self.player)
            .payload_mut()
            .insert("type".to_owned(), Value::from(kind));
    }

    pub(super) fn play_nothing(&self) {
        lock(&self.player).now_playing["payload"] = Value::Object(serde_json::Map::new());
        self.inject_event(&self.event(NOW_PLAYING_CHANGED_EVENT, ""));
    }

    pub(super) fn replace_queue(&self, songs: &[&str]) {
        let mut player = lock(&self.player);
        player.queue = songs.iter().map(|song| (*song).to_owned()).collect();
        if !player.queue.is_empty() {
            player.play_queue_entry(0);
        }
    }

    /// Plays the first song of the new queue and announces the change.
    pub(super) fn set_queue(&self, songs: &[&str]) {
        self.replace_queue(songs);
        self.inject_event(&self.event(QUEUE_CHANGED_EVENT, ""));
        self.inject_event(&self.event(NOW_PLAYING_CHANGED_EVENT, ""));
    }

    pub(super) fn plays_station(&self) -> bool {
        lock(&self.player).is_station()
    }

    /// Plays on from `position`, unless another title starts before the new place is told.
    pub(super) fn jump(self: &Arc<Self>, position: Duration) {
        let (state, title) = {
            let player = lock(&self.player);
            (player.state, player.now_playing.clone())
        };
        self.inject_event(&self.event(PLAY_STATE_CHANGED_EVENT, &format!("&{STATE_KEY}={state}")));
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(JUMP_TOLD_AFTER).await;
            let duration = {
                let player = lock(&side.player);
                (player.now_playing == title).then_some(player.duration_milliseconds)
            };
            let Some(duration) = duration else {
                return;
            };
            let played = if state == PLAY {
                JUMP_TOLD_AFTER
            } else {
                Duration::ZERO
            };
            let position = (position + played).as_secs() * MILLISECONDS_PER_SECOND;
            side.inject_progress(position, duration);
        });
    }

    pub(super) fn inject_progress(&self, position_milliseconds: u64, duration_milliseconds: u64) {
        lock(&self.player).duration_milliseconds = duration_milliseconds;
        let fields = format!("&cur_pos={position_milliseconds}&duration={duration_milliseconds}");
        self.inject_event(&self.event(PROGRESS_EVENT, &fields));
    }

    pub(super) fn inject_playback_error(&self, reason: Option<&str>) {
        let fields = reason.map_or_else(String::new, |reason| format!("&error={reason}"));
        self.inject_event(&self.event(PLAYBACK_ERROR_EVENT, &fields));
    }

    pub(super) fn fail_command(&self, command: &str, text: &str) {
        lock(&self.player)
            .failures
            .insert(command.to_owned(), text.to_owned());
    }

    pub(super) fn set_reply_delay(&self, delay: Duration) {
        lock(&self.player).reply_delay = delay;
    }

    pub(super) fn command_count(&self, command: &str) -> usize {
        lock(&self.player)
            .command_counts
            .get(command)
            .copied()
            .unwrap_or_default()
    }

    pub(super) fn playback_requests(&self) -> Vec<String> {
        lock(&self.player).playback_requests.clone()
    }

    pub(super) fn set_favourites(&self, names: &[&str]) {
        lock(&self.player).library.favourites = named(names, "favourite-");
    }

    pub(super) fn set_history(&self, stations: &[&str], tracks: &[&str]) {
        let library = &mut lock(&self.player).library;
        library.history_stations = named(stations, "history-");
        library.history_tracks = named(tracks, "track-");
    }

    pub(super) fn set_playlists(&self, names: &[&str]) {
        lock(&self.player).library.playlists = named(names, "playlist-");
    }

    pub(super) fn set_library(&self, section: LibrarySection, entries: Vec<SimulatedMusic>) {
        lock(&self.player).library.set(section, entries);
    }

    pub(super) fn set_level(
        &self,
        source: i64,
        container: Option<&str>,
        entries: Vec<SimulatedMusic>,
    ) {
        lock(&self.player)
            .browse
            .set_level(source, container, entries);
    }

    pub(super) fn set_searches(&self, source: i64, kinds: &[(i64, &str, Vec<SimulatedMusic>)]) {
        lock(&self.player).browse.set_searches(source, kinds);
    }

    pub(super) fn set_claimed_start(&self, start: Option<usize>) {
        lock(&self.player).browse.set_claimed_start(start);
    }

    pub(super) fn set_source_picture(&self, source: i64, url: &str) {
        let mut player = lock(&self.player);
        let sources = player.music_sources["payload"].as_array_mut();
        let mut sources = sources.into_iter().flatten();
        if let Some(listed) = sources.find(|listed| listed["sid"] == source) {
            listed["image_url"] = Value::from(url);
        }
    }

    pub(super) fn set_signed_in(&self, signed_in: bool) {
        lock(&self.player).library.signed_in = signed_in;
    }

    pub(super) fn set_search_results(&self, source: i64, names: &[&str]) {
        lock(&self.player).browse.set_search_results(source, names);
    }

    pub(super) fn set_service_refusing(&self, source: i64, refusing: bool) {
        lock(&self.player).browse.set_refusing(source, refusing);
    }

    pub(super) fn queue_requests(&self) -> Vec<String> {
        lock(&self.player).queue_requests.clone()
    }

    pub(super) fn queue(&self) -> Vec<String> {
        lock(&self.player).queue.clone()
    }

    pub(super) fn set_queue_ids(&self, listed: bool) {
        lock(&self.player).queue_ids = listed;
    }

    pub(super) fn set_queue_reads(&self, reads: QueueReads) {
        lock(&self.player).queue_reads = reads;
    }

    pub(super) fn set_queue_events(&self, on: bool) {
        lock(&self.player).queue_events = on;
    }

    pub(super) fn set_edits_after_reply(&self, after: bool) {
        lock(&self.player).edits_after_reply = after;
    }

    pub(super) fn library_requests(&self) -> Vec<String> {
        lock(&self.player).library_requests.clone()
    }

    fn handle_line(self: &Arc<Self>, id: ClientId, sender: &UnboundedSender<Outgoing>, raw: &[u8]) {
        let line = String::from_utf8_lossy(raw);
        let request = line.strip_prefix(HEOS_SCHEME).unwrap_or(&line);
        let (command, query) = request.split_once('?').unwrap_or((request, ""));
        if command == REGISTER_FOR_CHANGE_EVENTS_COMMAND {
            if query == ENABLE_CHANGE_EVENTS {
                self.subscribers.insert(id, sender.clone());
            } else {
                self.subscribers.remove(id);
            }
        }
        let (answer, delay, deferred_edit, queue_reads) = {
            let mut player = lock(&self.player);
            let answer = self.answer(&mut player, request, command, query);
            let deferred_edit = player.deferred_edit.take();
            (
                answer,
                player.reply_delay,
                deferred_edit,
                player.queue_reads,
            )
        };
        let Some(delay) = queue_read_delay(command, queue_reads, sender, delay) else {
            return;
        };
        let sender = sender.clone();
        let side = Arc::clone(self);
        let deliver = move || {
            // The client may have disconnected meanwhile; nobody waits for the answer then.
            let _ = sender.send(Outgoing::Bytes(
                format!("{}{LINE_END}", answer.reply).into_bytes(),
            ));
            for event in answer.events {
                side.subscribers
                    .broadcast(format!("{event}{LINE_END}").as_bytes());
            }
            if let Some(event) = answer.queue_event {
                let side = Arc::clone(&side);
                tokio::spawn(async move {
                    tokio::time::sleep(PLAY_QUEUE_EVENT_DELAY).await;
                    side.inject_event(&event);
                });
            }
            if let Some(edit) = deferred_edit {
                tokio::spawn(async move {
                    tokio::time::sleep(QUEUE_EDIT_DELAY).await;
                    let events = side.apply_queue_edit(&mut lock(&side.player), edit);
                    for event in events {
                        side.inject_event(&event);
                    }
                });
            }
        };
        if delay.is_zero() {
            deliver();
            return;
        }
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            deliver();
        });
    }

    fn answer(
        &self,
        player: &mut PlayerModel,
        request: &str,
        command: &str,
        query: &str,
    ) -> Answer {
        let is_playback_command = [
            SET_PLAY_STATE_COMMAND,
            PLAY_NEXT_COMMAND,
            PLAY_PREVIOUS_COMMAND,
            SET_PLAY_MODE_COMMAND,
        ]
        .contains(&command);
        *player.command_counts.entry(command.to_owned()).or_default() += 1;
        if is_playback_command {
            player.playback_requests.push(request.to_owned());
        }
        let is_library_request =
            command.starts_with("browse/") && command != GET_MUSIC_SOURCES_COMMAND;
        if is_library_request {
            player.library_requests.push(request.to_owned());
        }
        if QUEUE_EDIT_COMMANDS.contains(&command) {
            player.queue_requests.push(request.to_owned());
        }
        if let Some(text) = player.failures.remove(command) {
            let fields = format!("{FORCED_FAILURE_ID}&text={text}");
            return Answer::reply(status_line(command, FAILURE, &fields));
        }
        let fields = query_fields(query);
        let player_field = format!("{PLAYER_ID_KEY}={}", self.own_player);
        match command {
            GET_PLAYERS_COMMAND => Answer::reply(self.players.clone()),
            GET_NOW_PLAYING_COMMAND => Answer::reply(player.now_playing.to_string()),
            GET_MUSIC_SOURCES_COMMAND => Answer::reply(player.music_sources.to_string()),
            REGISTER_FOR_CHANGE_EVENTS_COMMAND => {
                Answer::reply(status_line(command, SUCCESS, query))
            }
            GET_PLAY_STATE_COMMAND => Answer::reply(status_line(
                command,
                SUCCESS,
                &format!("{player_field}&{STATE_KEY}={}", player.state),
            )),
            GET_PLAY_MODE_COMMAND => Answer::reply(status_line(
                command,
                SUCCESS,
                &format!(
                    "{player_field}&{REPEAT_KEY}={}&{SHUFFLE_KEY}={}",
                    player.repeat, player.shuffle
                ),
            )),
            GET_QUEUE_COMMAND => Answer::reply(self.queue_reply(player, &player_field, &fields)),
            SAVE_QUEUE_COMMAND => {
                let name = unescape(field(&fields, "name"));
                let id = format!("saved-{}", player.library.playlists.len() + 1);
                player.library.playlists.push(LibraryEntry {
                    name,
                    id,
                    picture: None,
                });
                Answer::reply(status_line(command, SUCCESS, query))
            }
            PLAY_QUEUE_COMMAND
            | REMOVE_FROM_QUEUE_COMMAND
            | MOVE_QUEUE_ITEM_COMMAND
            | CLEAR_QUEUE_COMMAND => self.queue_command(player, command, query, &fields),
            SET_PLAY_STATE_COMMAND => self.set_play_state(player, query, &fields),
            PLAY_NEXT_COMMAND => self.skip(player, query, true),
            PLAY_PREVIOUS_COMMAND => self.skip(player, query, false),
            SET_PLAY_MODE_COMMAND => self.set_play_mode(player, query, &fields),
            BROWSE_COMMAND if player.browse.knows(field(&fields, "sid")) => {
                let container = fields.get("cid").map(|id| unescape(id));
                let answer = player.browse.browse(
                    field(&fields, "sid"),
                    container.as_deref(),
                    range_start(&fields),
                );
                reply_or_failure(command, answer)
            }
            BROWSE_COMMAND => reply_or_failure(command, player.library.browse(&fields)),
            GET_SEARCH_CRITERIA_COMMAND => {
                let source = field(&fields, "sid");
                let criteria = player.browse.search_criteria(source);
                Answer::reply(
                    serde_json::json!({
                        "heos": { "command": command, "result": SUCCESS, "message": format!("sid={source}") },
                        "payload": criteria
                    })
                    .to_string(),
                )
            }
            SEARCH_COMMAND => {
                let answer = player.browse.search(
                    field(&fields, "sid"),
                    &unescape(field(&fields, "search")),
                    field(&fields, "scid"),
                    range_start(&fields),
                );
                reply_or_failure(command, answer)
            }
            PLAY_PRESET_COMMAND
            | PLAY_STREAM_COMMAND
            | ADD_TO_QUEUE_COMMAND
            | SET_SERVICE_OPTION_COMMAND => self.library_command(player, command, query, &fields),
            _ => Answer::reply(status_line(command, FAILURE, UNRECOGNISED_COMMAND)),
        }
    }

    /// A station cannot pause: HEOS stops it (measured 2026-10-28).
    fn set_play_state(
        &self,
        player: &mut PlayerModel,
        query: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> Answer {
        let requested = fields.get(STATE_KEY).copied().unwrap_or_default();
        let reached = match requested {
            PLAY => PLAY,
            PAUSE if player.is_station() => STOP,
            PAUSE => PAUSE,
            STOP => STOP,
            _ => {
                return Answer::reply(status_line(
                    SET_PLAY_STATE_COMMAND,
                    FAILURE,
                    UNRECOGNISED_COMMAND,
                ));
            }
        };
        player.state = reached;
        Answer::with_events(
            status_line(SET_PLAY_STATE_COMMAND, SUCCESS, query),
            vec![
                self.event(PLAY_STATE_CHANGED_EVENT, &format!("&{STATE_KEY}={reached}")),
                self.event(NOW_PLAYING_CHANGED_EVENT, ""),
            ],
        )
    }

    /// A station refuses next and accepts previous without effect (measured 2026-10-28); a queue
    /// moves within its bounds.
    fn skip(&self, player: &mut PlayerModel, query: &str, forward: bool) -> Answer {
        let command = if forward {
            PLAY_NEXT_COMMAND
        } else {
            PLAY_PREVIOUS_COMMAND
        };
        let target = if forward {
            player.position.checked_add(1)
        } else {
            player.position.checked_sub(1)
        };
        let target = target.filter(|position| *position < player.queue.len());
        let moves = !player.is_station() && target.is_some();
        if moves && let Some(position) = target {
            player.play_queue_entry(position);
            return Answer::with_events(
                status_line(command, SUCCESS, query),
                vec![self.event(NOW_PLAYING_CHANGED_EVENT, "")],
            );
        }
        if forward {
            return Answer::reply(status_line(command, FAILURE, SKIP_LIMIT));
        }
        Answer::reply(status_line(command, SUCCESS, query))
    }

    fn set_play_mode(
        &self,
        player: &mut PlayerModel,
        query: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> Answer {
        let mut events = Vec::new();
        if let Some(repeat) = fields.get(REPEAT_KEY) {
            player.repeat = (*repeat).to_owned();
            events.push(self.event(
                REPEAT_MODE_CHANGED_EVENT,
                &format!("&{REPEAT_KEY}={repeat}"),
            ));
        }
        if let Some(shuffle) = fields.get(SHUFFLE_KEY) {
            player.shuffle = (*shuffle).to_owned();
            events.push(self.event(
                SHUFFLE_MODE_CHANGED_EVENT,
                &format!("&{SHUFFLE_KEY}={shuffle}"),
            ));
        }
        Answer::with_events(status_line(SET_PLAY_MODE_COMMAND, SUCCESS, query), events)
    }

    /// Starting an item or changing the favourites; HEOS announces what plays next.
    fn library_command(
        &self,
        player: &mut PlayerModel,
        command: &str,
        query: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> Answer {
        let outcome = if player.library.signed_in {
            Self::change_library(player, command, fields)
        } else {
            Err(NOT_LOGGED_IN)
        };
        let touches_queue = command != SET_SERVICE_OPTION_COMMAND && player.queue_events;
        match outcome {
            Ok(()) => Answer {
                reply: status_line(command, SUCCESS, query),
                events: vec![self.event(NOW_PLAYING_CHANGED_EVENT, "")],
                queue_event: touches_queue.then(|| self.event(QUEUE_CHANGED_EVENT, "")),
            },
            Err(failure) => Answer::reply(status_line(command, FAILURE, failure)),
        }
    }

    fn change_library(
        player: &mut PlayerModel,
        command: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> Result<(), &'static str> {
        let field = |key: &str| fields.get(key).copied().unwrap_or_default();
        let find =
            |list: &[LibraryEntry], id: &str| list.iter().find(|entry| entry.id == id).cloned();
        match command {
            PLAY_PRESET_COMMAND => {
                let place: usize = field("preset").parse().map_err(|_| INVALID_ARGUMENT)?;
                let entry = place
                    .checked_sub(1)
                    .and_then(|index| player.library.favourites.get(index).cloned())
                    .ok_or(INVALID_ARGUMENT)?;
                player.play_station(&entry);
            }
            PLAY_STREAM_COMMAND => {
                let id = unescape(field("mid"));
                let picture = player.library.picture_of(&id);
                player.play_station(&LibraryEntry {
                    name: unescape(field("name")),
                    picture: picture.or_else(|| player.browse.picture_of(&id)),
                    id,
                });
            }
            ADD_TO_QUEUE_COMMAND if player.browse.knows(field("sid")) => {
                let container = fields.get("cid").map(|id| unescape(id));
                let media = fields.get("mid").map(|id| unescape(id));
                let songs =
                    player
                        .browse
                        .songs(field("sid"), container.as_deref(), media.as_deref());
                if songs.is_empty() {
                    return Err(INVALID_ARGUMENT);
                }
                player.queue_songs(songs, field("aid"))?;
            }
            ADD_TO_QUEUE_COMMAND => {
                let entry = match field("sid") {
                    HISTORY_SOURCE => find(&player.library.history_tracks, field("mid")),
                    PLAYLISTS_SOURCE => find(&player.library.playlists, field("cid")),
                    _ => None,
                }
                .ok_or(INVALID_ARGUMENT)?;
                player.play_song(&entry.name);
            }
            _ => match field("option") {
                ADD_FAVOURITE_OPTION => {
                    let payload = &player.now_playing["payload"];
                    let name = payload["station"].as_str().unwrap_or_default().to_owned();
                    let id = payload["album_id"].as_str().unwrap_or_default().to_owned();
                    let picture = payload["image_url"].as_str().unwrap_or_default().to_owned();
                    player.library.add_favourite(&name, &id, &picture);
                }
                REMOVE_FAVOURITE_OPTION => player.library.remove_favourite(field("mid")),
                _ => return Err(INVALID_ARGUMENT),
            },
        }
        Ok(())
    }

    fn queue_reply(
        &self,
        player: &PlayerModel,
        player_field: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> String {
        let start = range_start(fields);
        let asked_last = field(fields, "range")
            .split(',')
            .nth(1)
            .and_then(|last| last.parse().ok());
        let last = asked_last.unwrap_or(start + QUEUE_PAGE_SIZE - 1);
        let entries: Vec<Value> = player
            .queue
            .iter()
            .enumerate()
            .skip(start)
            .take((last + 1).saturating_sub(start).min(QUEUE_PAGE_SIZE))
            .map(|(index, song)| {
                let mut entry =
                    serde_json::json!({ "song": song, "album": "", "artist": QUEUE_ARTIST });
                if player.queue_ids {
                    entry["qid"] = Value::from(index + 1);
                }
                entry
            })
            .collect();
        let message = format!(
            "{player_field}&range={start},{last}&returned={}&count={}",
            entries.len(),
            player.queue.len()
        );
        serde_json::json!({
            "heos": { "command": GET_QUEUE_COMMAND, "result": SUCCESS, "message": message },
            "payload": entries
        })
        .to_string()
    }

    /// The edit is checked against the queue as it is now; a qid outside it is refused.
    fn queue_command(
        &self,
        player: &mut PlayerModel,
        command: &str,
        query: &str,
        fields: &BTreeMap<&str, &str>,
    ) -> Answer {
        let place = |key: &str| {
            field(fields, key)
                .parse::<usize>()
                .ok()
                .and_then(|qid| qid.checked_sub(1))
                .filter(|place| *place < player.queue.len())
        };
        let edit = match command {
            PLAY_QUEUE_COMMAND => place("qid").map(QueueEdit::Play),
            REMOVE_FROM_QUEUE_COMMAND => place("qid").map(QueueEdit::Remove),
            MOVE_QUEUE_ITEM_COMMAND => place("sqid")
                .zip(place("dqid"))
                .map(|(from, to)| QueueEdit::Move { from, to }),
            _ => Some(QueueEdit::Clear),
        };
        let Some(edit) = edit else {
            return Answer::reply(status_line(command, FAILURE, INVALID_ARGUMENT));
        };
        let done = status_line(command, SUCCESS, query);
        let reply = if command == MOVE_QUEUE_ITEM_COMMAND {
            let interim = status_line(command, SUCCESS, &format!("{UNDER_PROCESS}&{query}"));
            format!("{interim}{LINE_END}{done}")
        } else {
            done
        };
        if player.edits_after_reply {
            player.deferred_edit = Some(edit);
            return Answer::reply(reply);
        }
        Answer::with_events(reply, self.apply_queue_edit(player, edit))
    }

    /// Changes the queue as the X3800H did (2026-12-06): the playing track keeps playing and
    /// its qid follows it; clearing stops playback. Returns the events it causes.
    fn apply_queue_edit(&self, player: &mut PlayerModel, edit: QueueEdit) -> Vec<String> {
        let mut events = self.queue_edit_events(player, edit);
        if !player.queue_events {
            let queue_changed = self.event(QUEUE_CHANGED_EVENT, "");
            events.retain(|event| *event != queue_changed);
        }
        events
    }

    fn queue_edit_events(&self, player: &mut PlayerModel, edit: QueueEdit) -> Vec<String> {
        let queue_changed = self.event(QUEUE_CHANGED_EVENT, "");
        let now_playing_changed = self.event(NOW_PLAYING_CHANGED_EVENT, "");
        match edit {
            QueueEdit::Play(place) => {
                player.play_queue_entry(place);
                player.state = PLAY;
                return vec![
                    self.event(PLAY_STATE_CHANGED_EVENT, &format!("&{STATE_KEY}={PLAY}")),
                    now_playing_changed,
                ];
            }
            QueueEdit::Remove(place) => {
                player.queue.remove(place);
                if place < player.position {
                    player.position -= 1;
                }
                player.position = player.position.min(player.queue.len().saturating_sub(1));
            }
            QueueEdit::Move { from, to } => {
                let song = player.queue.remove(from);
                player.queue.insert(to, song);
                let playing = player.position;
                player.position = if playing == from {
                    to
                } else if from < playing && playing <= to {
                    playing - 1
                } else if to <= playing && playing < from {
                    playing + 1
                } else {
                    playing
                };
            }
            QueueEdit::Clear => {
                player.queue.clear();
                player.position = 0;
                player.state = STOP;
                let payload = player.payload_mut();
                payload.remove("qid");
                payload.insert("song".to_owned(), Value::from(""));
                return vec![
                    self.event(PLAY_STATE_CHANGED_EVENT, &format!("&{STATE_KEY}={STOP}")),
                    queue_changed,
                ];
            }
        }
        if !player.queue.is_empty() {
            let qid = player.position + 1;
            player
                .payload_mut()
                .insert("qid".to_owned(), Value::from(qid));
        }
        vec![now_playing_changed, queue_changed]
    }

    fn event(&self, name: &str, fields: &str) -> String {
        let message = format!("{PLAYER_ID_KEY}={}{fields}", self.own_player);
        serde_json::json!({ "heos": { "command": name, "message": message } }).to_string()
    }

    pub(super) fn inject_event(&self, line: &str) {
        self.subscribers
            .broadcast(format!("{line}{LINE_END}").as_bytes());
    }

    pub(super) fn close_all(&self) {
        self.subscribers.close_all();
        self.connections.close_all();
    }
}

/// How long the answer to `command` takes, after telling `sender` that it takes longer; `None`
/// when it never comes.
fn queue_read_delay(
    command: &str,
    queue_reads: QueueReads,
    sender: &UnboundedSender<Outgoing>,
    reply_delay: Duration,
) -> Option<Duration> {
    if command != GET_QUEUE_COMMAND || queue_reads == QueueReads::AtOnce {
        return Some(reply_delay);
    }
    if queue_reads == QueueReads::Silent {
        return None;
    }
    let interim = status_line(command, SUCCESS, UNDER_PROCESS);
    let _ = sender.send(Outgoing::Bytes(format!("{interim}{LINE_END}").into_bytes()));
    match queue_reads {
        QueueReads::Slow(delay) => Some(delay),
        _ => None,
    }
}

/// Reverses the request escaping of `%`, `&` and `=` in a value.
fn unescape(value: &str) -> String {
    value
        .replace("%26", "&")
        .replace("%3D", "=")
        .replace("%25", "%")
}

fn field<'a>(fields: &BTreeMap<&str, &'a str>, key: &str) -> &'a str {
    fields.get(key).copied().unwrap_or_default()
}

/// `range=100,199` starts at 100; without a range the list starts at its top.
fn range_start(fields: &BTreeMap<&str, &str>) -> usize {
    field(fields, "range")
        .split(',')
        .next()
        .and_then(|start| start.parse().ok())
        .unwrap_or_default()
}

fn reply_or_failure(command: &str, answer: Result<String, &'static str>) -> Answer {
    match answer {
        Ok(reply) => Answer::reply(reply),
        Err(failure) => Answer::reply(status_line(command, FAILURE, failure)),
    }
}

fn query_fields(query: &str) -> BTreeMap<&str, &str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .collect()
}

pub(super) async fn serve(stream: TcpStream, side: Arc<HeosSide>, real_clock: bool) {
    serve_lines(
        stream,
        &side.connections,
        None,
        real_clock,
        |id, sender, line, _| side.handle_line(id, sender, &line),
    )
    .await;
}

fn status_line(command: &str, result: &str, message: &str) -> String {
    serde_json::json!({ "heos": { "command": command, "result": result, "message": message } })
        .to_string()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use std::collections::BTreeMap;

    use denon_protocol::{
        HeosMessage, HeosResult, LibrarySection, MusicSources, PlayMode, PlayState, PlaybackEvent,
        Repeat, heos_library_page, heos_music_sources, heos_now_playing, heos_play_mode,
        heos_play_state, heos_players, heos_queue, parse_heos_line, playback_event,
    };
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;
    use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

    use super::MUSIC_SOURCES_RESPONSE;
    use crate::simulator::{SimulatedMusic, SimulatedReceiver, SimulatorProfile};

    const TEST_DEADLINE: Duration = Duration::from_secs(2);
    /// No further event within this time counts as quiet.
    const QUIET_TIME: Duration = Duration::from_millis(300);
    const EVENT_LINE: &str =
        "{\"heos\":{\"command\":\"event/player_volume_changed\",\"message\":\"pid=1&level=10\"}}";

    struct HeosClient {
        reader: BufReader<OwnedReadHalf>,
        writer: OwnedWriteHalf,
    }

    impl HeosClient {
        async fn connect(receiver: &SimulatedReceiver) -> Self {
            let stream = TcpStream::connect(receiver.heos_address())
                .await
                .expect("connect");
            let (reader, writer) = stream.into_split();
            Self {
                reader: BufReader::new(reader),
                writer,
            }
        }

        async fn request(&mut self, command: &str) -> HeosMessage {
            self.writer
                .write_all(format!("heos://{command}\r\n").as_bytes())
                .await
                .expect("write");
            self.message().await
        }

        async fn message(&mut self) -> HeosMessage {
            let mut line = String::new();
            tokio::time::timeout(TEST_DEADLINE, self.reader.read_line(&mut line))
                .await
                .expect("line before deadline")
                .expect("read");
            assert!(line.ends_with("\r\n"), "{line:?}");
            parse_heos_line(line.trim_end()).expect("valid HEOS line")
        }
    }

    fn reply_result(message: &HeosMessage) -> &HeosResult {
        match message {
            HeosMessage::Reply { result, .. } => result,
            HeosMessage::Event { .. } => panic!("expected a reply, got {message:?}"),
        }
    }

    #[tokio::test]
    async fn answers_players_and_now_playing() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let players = client.request("player/get_players").await;
        assert_eq!(heos_players(&players).expect("players").len(), 2);
        let playing = client.request("player/get_now_playing_media?pid=1").await;
        assert_eq!(reply_result(&playing), &HeosResult::Success);
        let unknown = client.request("system/nothing").await;
        assert_eq!(reply_result(&unknown), &HeosResult::Failure);
    }

    #[tokio::test]
    async fn events_reach_only_registered_clients() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut registered = HeosClient::connect(&receiver).await;
        let mut passive = HeosClient::connect(&receiver).await;
        let reply = registered
            .request("system/register_for_change_events?enable=on")
            .await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        receiver.inject_heos_event(EVENT_LINE);
        let event = registered.message().await;
        assert!(matches!(event, HeosMessage::Event { .. }), "{event:?}");
        let players = passive.request("player/get_players").await;
        assert_eq!(reply_result(&players), &HeosResult::Success);
    }

    #[tokio::test]
    async fn unregistered_clients_get_no_events() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        client
            .request("system/register_for_change_events?enable=on")
            .await;
        client
            .request("system/register_for_change_events?enable=off")
            .await;
        receiver.inject_heos_event(EVENT_LINE);
        let players = client.request("player/get_players").await;
        assert_eq!(reply_result(&players), &HeosResult::Success);
    }

    /// The player id the X3800H profile's player list gives the simulator.
    const OWN_PLAYER: i64 = 1;

    async fn registered(receiver: &SimulatedReceiver) -> HeosClient {
        let mut client = HeosClient::connect(receiver).await;
        client
            .request("system/register_for_change_events?enable=on")
            .await;
        client
    }

    /// Reads messages until the reply to `command`, keeping the events seen on the way.
    async fn exchange(client: &mut HeosClient, command: &str) -> (HeosMessage, Vec<HeosMessage>) {
        client
            .writer
            .write_all(format!("heos://{command}\r\n").as_bytes())
            .await
            .expect("write");
        let mut events = Vec::new();
        loop {
            let message = client.message().await;
            if matches!(message, HeosMessage::Reply { .. }) {
                return (message, events);
            }
            events.push(message);
        }
    }

    /// Events after a reply arrive later; collect them until the client is quiet.
    async fn later_events(client: &mut HeosClient) -> Vec<HeosMessage> {
        let mut events = Vec::new();
        loop {
            let mut line = String::new();
            let read = tokio::time::timeout(QUIET_TIME, client.reader.read_line(&mut line)).await;
            let Ok(Ok(count)) = read else {
                return events;
            };
            if count == 0 {
                return events;
            }
            events.push(parse_heos_line(line.trim_end()).expect("event"));
        }
    }

    fn reply_message(message: &HeosMessage) -> &BTreeMap<String, String> {
        match message {
            HeosMessage::Reply { message, .. } => message,
            HeosMessage::Event { .. } => panic!("expected a reply, got {message:?}"),
        }
    }

    fn own_events(events: &[HeosMessage]) -> Vec<PlaybackEvent> {
        events
            .iter()
            .filter_map(|event| playback_event(event, OWN_PLAYER))
            .collect()
    }

    #[tokio::test]
    async fn station_pause_becomes_stop_and_is_announced() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = registered(&receiver).await;
        let (reply, mut events) =
            exchange(&mut client, "player/set_play_state?pid=1&state=pause").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        events.extend(later_events(&mut client).await);
        assert!(own_events(&events).contains(&PlaybackEvent::State(PlayState::Stop)));
        let state = client.request("player/get_play_state?pid=1").await;
        assert_eq!(heos_play_state(&state), Ok(PlayState::Stop));
        assert_eq!(
            receiver.heos_playback_requests(),
            ["player/set_play_state?pid=1&state=pause"]
        );
    }

    #[tokio::test]
    async fn station_next_fails_with_skip_limit() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("player/play_next?pid=1").await;
        assert_eq!(reply_result(&reply), &HeosResult::Failure);
        let fields = reply_message(&reply);
        assert_eq!(fields.get("eid").map(String::as_str), Some("17"));
        assert_eq!(
            fields.get("text").map(String::as_str),
            Some("Reached skip limit")
        );
    }

    #[tokio::test]
    async fn station_previous_succeeds_without_change() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let before = client.request("player/get_now_playing_media?pid=1").await;
        let reply = client.request("player/play_previous?pid=1").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        let after = client.request("player/get_now_playing_media?pid=1").await;
        assert_eq!(heos_now_playing(&before), heos_now_playing(&after));
    }

    #[tokio::test]
    async fn repeat_and_shuffle_are_stored_and_announced() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = registered(&receiver).await;
        let (_, mut events) =
            exchange(&mut client, "player/set_play_mode?pid=1&repeat=on_all").await;
        let (_, more) = exchange(&mut client, "player/set_play_mode?pid=1&shuffle=on").await;
        events.extend(more);
        events.extend(later_events(&mut client).await);
        let announced = own_events(&events);
        assert!(announced.contains(&PlaybackEvent::Repeat(Repeat::All)));
        assert!(announced.contains(&PlaybackEvent::Shuffle(true)));
        let mode = client.request("player/get_play_mode?pid=1").await;
        assert_eq!(
            heos_play_mode(&mode),
            Ok(PlayMode {
                repeat: Repeat::All,
                shuffle: true
            })
        );
    }

    #[tokio::test]
    async fn track_next_moves_in_the_queue() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(&["A", "B"]);
        let mut client = registered(&receiver).await;
        let (reply, mut events) = exchange(&mut client, "player/play_next?pid=1").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        events.extend(later_events(&mut client).await);
        assert!(own_events(&events).contains(&PlaybackEvent::NowPlayingChanged));
        let playing = client.request("player/get_now_playing_media?pid=1").await;
        let playing = heos_now_playing(&playing)
            .expect("reply")
            .expect("something plays");
        assert_eq!(playing.song.as_deref(), Some("B"));
        assert_eq!(playing.queue_id, Some(2));
        let queue = client.request("player/get_queue?pid=1&range=0,49").await;
        assert_eq!(heos_queue(&queue).expect("queue").count, 2);
    }

    const UNDER_PROCESS: &str = "command under process";

    /// The final reply to `command`: HEOS answers some commands with "command under process"
    /// first (measured for `move_queue_item` 2026-12-06).
    async fn final_exchange(
        client: &mut HeosClient,
        command: &str,
    ) -> (HeosMessage, Vec<HeosMessage>) {
        let (mut reply, mut events) = exchange(client, command).await;
        while let HeosMessage::Reply { message, .. } = &reply
            && message.contains_key(UNDER_PROCESS)
        {
            let message = client.message().await;
            if matches!(message, HeosMessage::Reply { .. }) {
                reply = message;
            } else {
                events.push(message);
            }
        }
        (reply, events)
    }

    async fn queue_songs(client: &mut HeosClient) -> Vec<(i64, String)> {
        let queue = client.request("player/get_queue?pid=1&range=0,199").await;
        heos_queue(&queue)
            .expect("queue")
            .entries
            .into_iter()
            .map(|entry| (entry.queue_id, entry.song.unwrap_or_default()))
            .collect()
    }

    fn numbered(songs: &[&str]) -> Vec<(i64, String)> {
        songs
            .iter()
            .enumerate()
            .map(|(index, song)| (index as i64 + 1, (*song).to_owned()))
            .collect()
    }

    async fn edited(songs: &[&str], command: &str) -> (Vec<(i64, String)>, Vec<HeosMessage>) {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(songs);
        let mut client = registered(&receiver).await;
        let (reply, mut events) = final_exchange(&mut client, command).await;
        assert_eq!(reply_result(&reply), &HeosResult::Success, "{reply:?}");
        events.extend(later_events(&mut client).await);
        (queue_songs(&mut client).await, events)
    }

    #[tokio::test]
    async fn moving_an_entry_down_ends_at_the_target_position() {
        let (queue, _) = edited(
            &["A", "B", "C", "D"],
            "player/move_queue_item?pid=1&sqid=1&dqid=3",
        )
        .await;
        assert_eq!(queue, numbered(&["B", "C", "A", "D"]));
    }

    #[tokio::test]
    async fn moving_an_entry_up_ends_at_the_target_position() {
        let (queue, _) = edited(
            &["A", "B", "C", "D"],
            "player/move_queue_item?pid=1&sqid=4&dqid=1",
        )
        .await;
        assert_eq!(queue, numbered(&["D", "A", "B", "C"]));
    }

    #[tokio::test]
    async fn removing_renumbers_the_queue() {
        let (queue, _) = edited(&["A", "B", "C"], "player/remove_from_queue?pid=1&qid=2").await;
        assert_eq!(queue, numbered(&["A", "C"]));
    }

    #[tokio::test]
    async fn clearing_empties_and_stops() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(&["A", "B"]);
        let mut client = registered(&receiver).await;
        let (reply, mut events) = final_exchange(&mut client, "player/clear_queue?pid=1").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        events.extend(later_events(&mut client).await);
        assert!(queue_songs(&mut client).await.is_empty());
        assert!(own_events(&events).contains(&PlaybackEvent::State(PlayState::Stop)));
        let state = client.request("player/get_play_state?pid=1").await;
        assert_eq!(heos_play_state(&state), Ok(PlayState::Stop));
    }

    #[tokio::test]
    async fn saving_lists_the_queue_as_playlist() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(&["A", "B"]);
        let mut client = registered(&receiver).await;
        for _ in 0..2 {
            let (reply, _) =
                final_exchange(&mut client, "player/save_queue?pid=1&name=Rock %26 Roll").await;
            assert_eq!(reply_result(&reply), &HeosResult::Success);
        }
        let reply = client.request("browse/browse?sid=1025&range=0,99").await;
        let sources = MusicSources::from_names(
            &heos_music_sources(&parse_heos_line(MUSIC_SOURCES_RESPONSE.trim_end()).expect("line"))
                .expect("sources"),
        )
        .expect("ids");
        let page = heos_library_page(&reply, LibrarySection::Playlists, &sources).expect("page");
        let names: Vec<&str> = page.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, ["Rock & Roll", "Rock & Roll"]);
    }

    #[tokio::test]
    async fn every_queue_edit_raises_queue_changed() {
        for command in [
            "player/move_queue_item?pid=1&sqid=1&dqid=2",
            "player/remove_from_queue?pid=1&qid=1",
            "player/clear_queue?pid=1",
            "player/play_queue?pid=1&qid=2",
        ] {
            let (_, events) = edited(&["A", "B", "C"], command).await;
            let changed = own_events(&events).contains(&PlaybackEvent::QueueChanged);
            let played = own_events(&events).contains(&PlaybackEvent::NowPlayingChanged);
            assert!(
                changed || command.contains("play_queue") && played,
                "{command}"
            );
        }
    }

    #[tokio::test]
    async fn playing_an_entry_plays_it() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(&["A", "B", "C"]);
        let mut client = registered(&receiver).await;
        final_exchange(&mut client, "player/play_queue?pid=1&qid=3").await;
        let playing = exchange(&mut client, "player/get_now_playing_media?pid=1")
            .await
            .0;
        let playing = heos_now_playing(&playing).expect("reply").expect("plays");
        assert_eq!(
            (playing.song.as_deref(), playing.queue_id),
            (Some("C"), Some(3))
        );
    }

    #[tokio::test]
    async fn the_queue_reads_in_pages() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let songs: Vec<String> = (1..=120).map(|index| format!("S{index}")).collect();
        let names: Vec<&str> = songs.iter().map(String::as_str).collect();
        receiver.set_heos_queue(&names);
        let mut client = HeosClient::connect(&receiver).await;
        let page = client.request("player/get_queue?pid=1&range=100,149").await;
        let page = heos_queue(&page).expect("queue");
        assert_eq!((page.entries.len(), page.count), (20, 120));
        assert_eq!(page.entries[0].queue_id, 101);
        let past = client.request("player/get_queue?pid=1&range=130,179").await;
        assert_eq!(heos_queue(&past).expect("queue").listed, 0);
    }

    #[tokio::test]
    async fn the_playing_track_keeps_playing_after_a_move() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_media_kind("song");
        receiver.set_heos_queue(&["A", "B", "C", "D"]);
        let mut client = registered(&receiver).await;
        final_exchange(&mut client, "player/play_queue?pid=1&qid=2").await;
        final_exchange(&mut client, "player/move_queue_item?pid=1&sqid=4&dqid=1").await;
        let playing = exchange(&mut client, "player/get_now_playing_media?pid=1")
            .await
            .0;
        let playing = heos_now_playing(&playing).expect("reply").expect("plays");
        assert_eq!(
            (playing.song.as_deref(), playing.queue_id),
            (Some("B"), Some(3))
        );
    }

    #[tokio::test]
    async fn a_move_answers_command_under_process_first() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_queue(&["A", "B"]);
        let mut client = HeosClient::connect(&receiver).await;
        let (first, _) = exchange(&mut client, "player/move_queue_item?pid=1&sqid=2&dqid=1").await;
        let HeosMessage::Reply { message, .. } = &first else {
            panic!("reply expected");
        };
        assert!(message.contains_key(UNDER_PROCESS));
        assert_eq!(reply_result(&client.message().await), &HeosResult::Success);
    }

    #[tokio::test]
    async fn an_entry_past_the_end_is_refused() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_queue(&["A", "B"]);
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("player/remove_from_queue?pid=1&qid=3").await;
        assert!(
            matches!(reply_result(&reply), HeosResult::Failure),
            "{reply:?}"
        );
        assert_eq!(queue_songs(&mut client).await, numbered(&["A", "B"]));
    }

    #[tokio::test]
    async fn edits_after_the_reply_change_the_queue_with_the_event() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_queue(&["A", "B", "C"]);
        receiver.set_heos_queue_edits_after_reply(true);
        let mut client = registered(&receiver).await;
        later_events(&mut client).await;
        let (reply, _) = final_exchange(&mut client, "player/remove_from_queue?pid=1&qid=1").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        let mut reader = HeosClient::connect(&receiver).await;
        assert_eq!(
            queue_songs(&mut reader).await.len(),
            3,
            "not yet applied at the reply"
        );
        let events = later_events(&mut client).await;
        assert!(own_events(&events).contains(&PlaybackEvent::QueueChanged));
        assert_eq!(queue_songs(&mut reader).await, numbered(&["B", "C"]));
        assert_eq!(
            receiver.heos_queue_requests(),
            ["player/remove_from_queue?pid=1&qid=1"]
        );
    }

    #[tokio::test]
    async fn forced_failure_answers_fail_once() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.fail_heos_command("player/set_play_state", "Busy");
        let mut client = HeosClient::connect(&receiver).await;
        let failed = client
            .request("player/set_play_state?pid=1&state=play")
            .await;
        assert_eq!(
            reply_message(&failed).get("text").map(String::as_str),
            Some("Busy")
        );
        let next = client
            .request("player/set_play_state?pid=1&state=play")
            .await;
        assert_eq!(reply_result(&next), &HeosResult::Success);
    }

    fn library_page(message: &HeosMessage, section: LibrarySection) -> Vec<String> {
        let names = heos_music_sources(&parse_heos_line(MUSIC_SOURCES_RESPONSE).expect("line"))
            .expect("sources");
        let sources = MusicSources::from_names(&names).expect("library sources");
        heos_library_page(message, section, &sources)
            .expect("page")
            .items
            .into_iter()
            .map(|item| item.name)
            .collect()
    }

    fn names_of(page: &denon_protocol::BrowsePage) -> Vec<&str> {
        page.entries
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    #[tokio::test]
    async fn browse_answers_the_tree_level_by_level() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let local = denon_protocol::BrowseLocation::source(1024, "Local Music");
        let reply = client.request("browse/browse?sid=1024&range=0,99").await;
        let servers = denon_protocol::heos_browse_page(&reply, &local).expect("servers");
        let server = local.entered(&servers.entries[0]).expect("a server");
        let reply = client
            .request(&format!(
                "browse/browse?sid={}&range=0,99",
                server.source_id
            ))
            .await;
        let top = denon_protocol::heos_browse_page(&reply, &server).expect("top");
        assert!(names_of(&top).contains(&"All"), "{top:?}");
        let all = server.entered(&top.entries[0]).expect("All");
        let request = denon_protocol::BrowseRequest::Browse {
            location: all.clone(),
            start: 0,
        }
        .request(1);
        let songs =
            denon_protocol::heos_browse_page(&client.request(&request).await, &all).expect("songs");
        assert!(
            songs.entries.iter().all(|entry| entry.playable),
            "{songs:?}"
        );
    }

    #[tokio::test]
    async fn search_answers_in_pages() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let names: Vec<String> = (1..=120).map(|number| format!("Jazz {number}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        receiver.set_heos_search_results(3, &names);
        let mut client = HeosClient::connect(&receiver).await;
        let criteria = client.request("browse/get_search_criteria?sid=3").await;
        let criteria = denon_protocol::heos_search_criteria(&criteria).expect("criteria");
        assert_eq!(criteria[0].id, 4);
        let second = client
            .request("browse/search?sid=3&search=Jazz&scid=4&range=100,199")
            .await;
        let page = denon_protocol::heos_search_page(&second, 3).expect("page");
        assert_eq!((page.start, page.total, page.entries.len()), (100, 120, 20));
    }

    /// Amazon without a sign-in, measured 2026-11-15.
    #[tokio::test]
    async fn a_refusing_service_answers_with_its_error() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("browse/browse?sid=13&range=0,99").await;
        assert_eq!(reply_result(&reply), &HeosResult::Failure);
        receiver.set_heos_service_refusing(13, false);
        let reply = client.request("browse/browse?sid=13&range=0,99").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
    }

    #[tokio::test]
    async fn add_to_queue_starts_the_track_and_fills_the_queue() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let play_now = "browse/add_to_queue?pid=1&sid=-1000&cid=usb1/all&mid=usb1/all/t-1&aid=1";
        assert_eq!(
            reply_result(&client.request(play_now).await),
            &HeosResult::Success
        );
        let add_to_end = "browse/add_to_queue?pid=1&sid=-1000&cid=usb1/all&mid=usb1/all/t-2&aid=3";
        assert_eq!(
            reply_result(&client.request(add_to_end).await),
            &HeosResult::Success
        );
        let playing = client.request("player/get_now_playing_media?pid=1").await;
        let media = heos_now_playing(&playing)
            .expect("now playing")
            .expect("media");
        assert_eq!(media.song.as_deref(), Some("Song 1"));
        let queue = client.request("player/get_queue?pid=1&range=0,49").await;
        assert_eq!(heos_queue(&queue).expect("queue").count, 2);
    }

    /// Measured 2026-12-15 for all three commands.
    #[tokio::test]
    async fn playing_music_announces_a_changed_queue() {
        for command in [
            "browse/add_to_queue?pid=1&sid=-1000&cid=usb1/all&mid=usb1/all/t-1&aid=4",
            "browse/play_stream?pid=1&sid=3&cid=tunein-trending&mid=s110052&name=CNBC",
            "browse/play_preset?pid=1&preset=1",
        ] {
            let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
            let mut client = registered(&receiver).await;
            let (reply, mut events) = exchange(&mut client, command).await;
            assert_eq!(reply_result(&reply), &HeosResult::Success, "{command}");
            events.extend(later_events(&mut client).await);
            assert!(
                own_events(&events).contains(&PlaybackEvent::QueueChanged),
                "{command}"
            );
        }
    }

    #[tokio::test]
    async fn play_stream_from_a_level_changes_now_playing() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut client = HeosClient::connect(&receiver).await;
        let request = "browse/play_stream?pid=1&sid=3&cid=tunein-trending&mid=s110052&name=CNBC";
        assert_eq!(
            reply_result(&client.request(request).await),
            &HeosResult::Success
        );
        let playing = client.request("player/get_now_playing_media?pid=1").await;
        let media = heos_now_playing(&playing)
            .expect("now playing")
            .expect("media");
        assert_eq!(media.station.as_deref(), Some("CNBC"));
    }

    #[tokio::test]
    async fn browse_answers_the_set_favourites() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_favourites(&["Morning", "Evening"]);
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("browse/browse?sid=1028&range=0,99").await;
        assert_eq!(
            library_page(&reply, LibrarySection::Favourites),
            ["Morning", "Evening"]
        );
        assert_eq!(
            receiver.heos_library_requests(),
            ["browse/browse?sid=1028&range=0,99"]
        );
    }

    #[tokio::test]
    async fn play_preset_plays_that_favourite() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_favourites(&["Morning", "Evening"]);
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("browse/play_preset?pid=1&preset=2").await;
        assert_eq!(reply_result(&reply), &HeosResult::Success);
        let playing = client.request("player/get_now_playing_media?pid=1").await;
        let media = heos_now_playing(&playing)
            .expect("now playing")
            .expect("media");
        assert_eq!(media.station.as_deref(), Some("Evening"));
    }

    #[tokio::test]
    async fn added_favourite_appears_and_removed_one_goes() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_favourites(&["Morning"]);
        receiver.set_heos_history(&["Late"], &[]);
        let mut client = HeosClient::connect(&receiver).await;
        client
            .request("browse/play_stream?pid=1&sid=1026&cid=STATIONS&mid=history-1&name=Late")
            .await;
        let added = client
            .request("browse/set_service_option?option=19&pid=1")
            .await;
        assert_eq!(reply_result(&added), &HeosResult::Success);
        let after_add = client.request("browse/browse?sid=1028&range=0,99").await;
        assert_eq!(
            library_page(&after_add, LibrarySection::Favourites),
            ["Morning", "Late"]
        );
        client
            .request("browse/set_service_option?option=20&mid=history-1")
            .await;
        let after_remove = client.request("browse/browse?sid=1028&range=0,99").await;
        assert_eq!(
            library_page(&after_remove, LibrarySection::Favourites),
            ["Morning"]
        );
    }

    #[tokio::test]
    async fn a_set_level_shows_pictures_and_pages_and_can_claim_a_wrong_start() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let url = "http://192.0.2.1/lake.png";
        receiver.set_heos_source_picture(3, url);
        let mut level: Vec<SimulatedMusic> = (1..=119)
            .map(|number| SimulatedMusic::song(&format!("Song {number}"), &format!("t{number}")))
            .collect();
        level.insert(0, SimulatedMusic::unusable("Nothing"));
        level[100] = SimulatedMusic::album("Open Water", "a1").with_picture(url);
        receiver.set_heos_level(3, Some("long"), level);
        let mut client = HeosClient::connect(&receiver).await;
        let sources = client.request("browse/get_music_sources").await;
        let sources = denon_protocol::heos_music_source_list(&sources).expect("sources");
        let tunein = sources.iter().find(|source| source.id == 3);
        assert_eq!(tunein.expect("TuneIn").image_url.as_deref(), Some(url));
        let long = denon_protocol::BrowseLocation::source(3, "TuneIn").opened(
            denon_protocol::BrowseContainer {
                id: "long".to_owned(),
                name: "Long".to_owned(),
            },
        );
        let request = "browse/browse?sid=3&cid=long&range=0,99";
        let page = |reply| denon_protocol::heos_browse_page(&reply, &long).expect("page");
        let first = page(client.request(request).await);
        assert_eq!((first.entries.len(), first.next), (99, 100));
        let second = page(
            client
                .request("browse/browse?sid=3&cid=long&range=100,199")
                .await,
        );
        assert_eq!(second.entries[0].image_url.as_deref(), Some(url));
        receiver.set_heos_page_start(Some(7));
        assert_eq!(page(client.request(request).await).start, 7);
    }

    #[tokio::test]
    async fn a_search_kind_finds_only_its_own() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let stations = vec![SimulatedMusic::station("Water Radio", "s1")];
        let albums = vec![
            SimulatedMusic::album("Open Water", "a1"),
            SimulatedMusic::album("Paper Boats", "a2"),
        ];
        receiver.set_heos_searches(9, &[(4, "Station", stations), (2, "Album", albums)]);
        let mut client = HeosClient::connect(&receiver).await;
        let kinds = client.request("browse/get_search_criteria?sid=9").await;
        let kinds = denon_protocol::heos_search_criteria(&kinds).expect("criteria");
        assert_eq!(kinds.len(), 2);
        for (kind, found) in [(4, "Water Radio"), (2, "Open Water")] {
            let request = format!("browse/search?sid=9&search=water&scid={kind}&range=0,99");
            let page = denon_protocol::heos_search_page(&client.request(&request).await, 9);
            assert_eq!(names_of(&page.expect("page")), [found]);
        }
    }

    #[tokio::test]
    async fn a_station_brings_its_own_picture() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let url = |name: &str| format!("http://192.0.2.1/{name}.png");
        let station = |name: &str| SimulatedMusic::station(name, name).with_picture(&url(name));
        receiver.set_heos_library(LibrarySection::Favourites, vec![station("Morning")]);
        receiver.set_heos_level(3, None, vec![station("Evening")]);
        let mut client = HeosClient::connect(&receiver).await;
        for (request, name) in [
            ("browse/play_preset?pid=1&preset=1", "Morning"),
            (
                "browse/play_stream?pid=1&sid=3&mid=Evening&name=Evening",
                "Evening",
            ),
        ] {
            client.request(request).await;
            let playing = client.request("player/get_now_playing_media?pid=1").await;
            let media = heos_now_playing(&playing).expect("reply").expect("media");
            assert_eq!(media.image_url, Some(url(name)));
        }
    }

    #[tokio::test]
    async fn signed_out_browse_fails_as_not_logged_in() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_heos_signed_in(false);
        let mut client = HeosClient::connect(&receiver).await;
        let reply = client.request("browse/browse?sid=1028&range=0,99").await;
        assert_eq!(reply_result(&reply), &HeosResult::Failure);
        assert_eq!(
            reply_message(&reply).get("eid").map(String::as_str),
            Some("8")
        );
    }
}
