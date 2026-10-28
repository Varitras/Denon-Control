use std::sync::{Arc, Mutex};

use denon_protocol::{
    ENABLE_CHANGE_EVENTS, GET_MUSIC_SOURCES_COMMAND, GET_NOW_PLAYING_COMMAND, GET_PLAYERS_COMMAND,
    HEOS_SCHEME, REGISTER_FOR_CHANGE_EVENTS_COMMAND,
};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedSender;

use super::{ClientId, Clients, Outgoing, fixture, lock, serve_lines};

const PLAYERS_RESPONSE: &str = fixture!("http/heos_get_players.json");
/// Synthetic: no now-playing answer was captured, the shape follows the HEOS CLI specification.
const NOW_PLAYING_RESPONSE: &str = fixture!("http/heos_now_playing.json");
const MUSIC_SOURCES_RESPONSE: &str = fixture!("http/heos_get_music_sources.json");
const FIXTURE_SONG: &str = "SONG_TITLE";
const LINE_END: &str = "\r\n";
const SUCCESS: &str = "success";
const FAILURE: &str = "fail";
/// Error id 1 of the HEOS CLI specification.
const UNRECOGNISED_COMMAND: &str = "eid=1&text=Unrecognized Command";

pub(super) struct HeosSide {
    pub(super) connections: Clients,
    subscribers: Clients,
    players: String,
    now_playing: Mutex<String>,
}

impl HeosSide {
    /// The player list names the simulator's own address for this model, so a client finds
    /// its receiver among the players as it would on the real network.
    pub(super) fn new(player_address: &str, own_address: &str) -> Self {
        Self {
            connections: Clients::default(),
            subscribers: Clients::default(),
            players: PLAYERS_RESPONSE
                .trim_end()
                .replace(player_address, own_address),
            now_playing: Mutex::new(NOW_PLAYING_RESPONSE.trim_end().to_owned()),
        }
    }

    pub(super) fn set_now_playing_song(&self, song: &str) {
        *lock(&self.now_playing) = NOW_PLAYING_RESPONSE.trim_end().replace(FIXTURE_SONG, song);
    }

    fn handle_line(&self, id: ClientId, sender: &UnboundedSender<Outgoing>, raw: &[u8]) {
        let line = String::from_utf8_lossy(raw);
        let request = line.strip_prefix(HEOS_SCHEME).unwrap_or(&line);
        let (command, query) = request.split_once('?').unwrap_or((request, ""));
        let reply = match command {
            GET_PLAYERS_COMMAND => self.players.clone(),
            GET_NOW_PLAYING_COMMAND => lock(&self.now_playing).clone(),
            GET_MUSIC_SOURCES_COMMAND => MUSIC_SOURCES_RESPONSE.trim_end().to_owned(),
            REGISTER_FOR_CHANGE_EVENTS_COMMAND => {
                if query == ENABLE_CHANGE_EVENTS {
                    self.subscribers.insert(id, sender.clone());
                } else {
                    self.subscribers.remove(id);
                }
                status_line(command, SUCCESS, query)
            }
            _ => status_line(command, FAILURE, UNRECOGNISED_COMMAND),
        };
        // The client may have disconnected meanwhile; nobody waits for the answer then.
        let _ = sender.send(Outgoing::Bytes(format!("{reply}{LINE_END}").into_bytes()));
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

pub(super) async fn serve(stream: TcpStream, side: Arc<HeosSide>) {
    serve_lines(stream, &side.connections, None, |id, sender, line| {
        side.handle_line(id, sender, &line)
    })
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
        HeosMessage, HeosResult, PlayMode, PlayState, PlaybackEvent, Repeat, heos_now_playing,
        heos_play_mode, heos_play_state, heos_players, heos_queue, parse_heos_line,
        playback_event,
    };
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpStream;
    use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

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
            let read =
                tokio::time::timeout(QUIET_TIME, client.reader.read_line(&mut line)).await;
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
        assert_eq!(heos_queue(&queue).expect("queue").1, 2);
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
}
