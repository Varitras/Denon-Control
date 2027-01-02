//! A HEOS CLI connection (port 1255): now playing and playback reads, playback control and
//! player discovery. Never for volume or mute: those describe the streaming module, not the
//! receiver.

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::net::IpAddr;
use std::time::Duration;

use denon_protocol::{
    BrowsePage, BrowseRequest, ENABLE_CHANGE_EVENTS, GET_MUSIC_SOURCES_COMMAND,
    GET_NOW_PLAYING_COMMAND, GET_PLAY_MODE_COMMAND, GET_PLAY_STATE_COMMAND, GET_PLAYERS_COMMAND,
    GET_QUEUE_COMMAND, HEOS_SCHEME, HeosMessage, HeosPlayer, HeosResult, LibraryItem, LibraryPage,
    LibraryRequest, LibrarySection, MediaKind, MusicSource, MusicSources, NowPlaying,
    PLAYER_ID_KEY, PlayMode, PlayState, PlaybackCommand, QUEUE_PAGE_SIZE, QueueCommand, QueuePage,
    REGISTER_FOR_CHANGE_EVENTS_COMMAND, SearchCriterion, heos_browse_page, heos_library_page,
    heos_music_source_list, heos_music_sources, heos_now_playing, heos_play_mode, heos_play_state,
    heos_players, heos_queue, heos_search_criteria, heos_search_page, parse_heos_line,
    queue_page_request, queue_range,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::{Instant, timeout_at};

use crate::connection::CONNECT_DEADLINE;
use crate::error::Error;
use crate::tcp_connect::connect_first;

pub(crate) const HEOS_PORT: u16 = 1255;
/// Measured answers take about 1 ms; a silent peer or resolver must not hold the auxiliary
/// turn forever.
pub const HEOS_REPLY_DEADLINE: Duration = Duration::from_secs(3);
/// For a question HEOS said "command under process" to; observed 2027-01-02: answer after 20 s.
const UNDER_PROCESS_DEADLINE: Duration = Duration::from_secs(30);
/// `player/get_players` lists every HEOS device of the network; a line beyond this size is a
/// broken peer, not a large household.
const MAXIMUM_LINE_LENGTH: u64 = 256 * 1024;
const LINE_END: u8 = b'\n';
/// Events kept while one reply is awaited; more means a broken peer, and the session ends
/// rather than grow without limit.
const MAXIMUM_PENDING_EVENTS: usize = 64;
/// HEOS CLI specification: a slow command first answers with this message, then for real.
const UNDER_PROCESS: &str = "command under process";
const ERROR_TEXT_KEY: &str = "text";
const ERROR_ID_KEY: &str = "eid";
/// HEOS CLI specification, error id 8 "User not logged in"; not measured (the account was
/// signed in during the device probe).
const SIGNED_OUT_ERROR_ID: &str = "8";

/// What a browse request answers, before the handle hands out the part each call needs.
#[derive(Debug)]
pub(crate) enum BrowseAnswer {
    Sources(Vec<MusicSource>),
    Page(BrowsePage),
    Criteria(Vec<SearchCriterion>),
    Done,
}

/// What comes over the connection besides the replies `request` waits for.
#[derive(Debug, PartialEq)]
pub(crate) enum LinkEvent {
    Told(HeosMessage),
    Queue(QueueAnswer),
}

#[derive(Debug, PartialEq)]
pub(crate) enum QueueAnswer {
    /// HEOS took the question and needs longer; the page is still to come.
    UnderProcess,
    /// The page, or why there is none; the connection goes on either way.
    Page(Result<QueuePage, Error>),
}

type QueueRange = (usize, usize);

/// The one question for a page of the queue that is on its way.
struct QueueQuestion {
    range: QueueRange,
    is_under_process: bool,
    deadline: Instant,
}

pub(crate) struct HeosLink {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
    /// What arrived while a reply was awaited, oldest first; `next_event` hands it out before
    /// reading on.
    pending_events: VecDeque<LinkEvent>,
    queue_question: Option<QueueQuestion>,
    /// What the questions given up asked for: their answers may still come.
    unanswered_ranges: Vec<QueueRange>,
    /// The bytes of a line not complete yet, kept here so a read cancelled by `select!` loses
    /// nothing.
    partial_line: Vec<u8>,
    player_id: Option<i64>,
    /// Kept for the connection once read; a refused read keeps nothing, so the next caller
    /// asks again.
    music_sources: Option<BTreeMap<i64, String>>,
}

impl HeosLink {
    pub(crate) async fn connect(host: &str, port: u16) -> Result<Self, Error> {
        let stream = tokio::time::timeout(CONNECT_DEADLINE, connect_first(host, port))
            .await
            .map_err(|_| {
                Error::HeosConnection(format!("HEOS connect took over {CONNECT_DEADLINE:?}"))
            })?
            .map_err(|error| Error::HeosConnection(format!("HEOS connect: {error}")))?;
        let (reader, writer) = stream.into_split();
        Ok(Self {
            reader: BufReader::new(reader),
            writer,
            pending_events: VecDeque::new(),
            queue_question: None,
            unanswered_ranges: Vec::new(),
            partial_line: Vec::new(),
            player_id: None,
            music_sources: None,
        })
    }

    pub(crate) async fn register_for_events(&mut self) -> Result<(), Error> {
        let command = format!("{REGISTER_FOR_CHANGE_EVENTS_COMMAND}?{ENABLE_CHANGE_EVENTS}");
        self.request(&command).await.map(drop)
    }

    /// `get_players` lists every HEOS device of the network; the receiver is the one whose
    /// address is an address of `host`.
    pub(crate) async fn find_own_player(&mut self, host: &str) -> Result<(), Error> {
        let resolved = tokio::time::timeout(
            HEOS_REPLY_DEADLINE,
            tokio::net::lookup_host((host, HEOS_PORT)),
        )
        .await
        .map_err(|_| {
            Error::HeosConnection(format!(
                "resolving the receiver took over {HEOS_REPLY_DEADLINE:?}"
            ))
        })?
        .map_err(|error| Error::HeosConnection(format!("resolving the receiver: {error}")))?;
        let addresses: HashSet<IpAddr> = resolved.map(|address| address.ip()).collect();
        let player = self.players().await?.into_iter().find(|player| {
            player
                .ip
                .parse::<IpAddr>()
                .is_ok_and(|address| addresses.contains(&address))
        });
        let Some(player) = player else {
            return Err(Error::Unsupported(
                "the receiver is not among the HEOS players".to_owned(),
            ));
        };
        self.player_id = Some(player.pid);
        Ok(())
    }

    pub(crate) async fn players(&mut self) -> Result<Vec<HeosPlayer>, Error> {
        let reply = self.request(GET_PLAYERS_COMMAND).await?;
        Ok(heos_players(&reply)?)
    }

    pub(crate) async fn now_playing(&mut self) -> Result<Option<NowPlaying>, Error> {
        let Some(mut playing) = self.now_playing_media().await? else {
            return Ok(None);
        };
        if let Some(source_id) = playing.source_id {
            // The name is a label only: a refused source list leaves it unknown.
            playing.source_name = match self.music_sources().await {
                Ok(names) => names.get(&source_id).cloned(),
                Err(error @ (Error::HeosConnection(_) | Error::Shutdown)) => return Err(error),
                Err(error) => {
                    tracing::debug!(%error, "HEOS music sources unavailable");
                    None
                }
            };
        }
        Ok(Some(playing))
    }

    /// Now playing without the source name, which needs a second request (a
    /// skip only needs the media kind).
    pub(crate) async fn now_playing_media(&mut self) -> Result<Option<NowPlaying>, Error> {
        let player_id = self.own_player_id()?;
        let reply = self
            .request(&format!(
                "{GET_NOW_PLAYING_COMMAND}?{PLAYER_ID_KEY}={player_id}"
            ))
            .await?;
        Ok(heos_now_playing(&reply)?)
    }

    /// Read once per connection. A refused read is not kept: an empty list held for the
    /// connection's lifetime made every later library read fail.
    async fn music_sources(&mut self) -> Result<&BTreeMap<i64, String>, Error> {
        if self.music_sources.is_none() {
            let reply = self.request(GET_MUSIC_SOURCES_COMMAND).await?;
            self.music_sources = Some(heos_music_sources(&reply)?);
        }
        Ok(self.music_sources.get_or_insert_default())
    }

    pub(crate) async fn play_state(&mut self) -> Result<PlayState, Error> {
        let player_id = self.own_player_id()?;
        let reply = self
            .request(&format!(
                "{GET_PLAY_STATE_COMMAND}?{PLAYER_ID_KEY}={player_id}"
            ))
            .await?;
        Ok(heos_play_state(&reply)?)
    }

    pub(crate) async fn play_mode(&mut self) -> Result<PlayMode, Error> {
        let player_id = self.own_player_id()?;
        let reply = self
            .request(&format!(
                "{GET_PLAY_MODE_COMMAND}?{PLAYER_ID_KEY}={player_id}"
            ))
            .await?;
        Ok(heos_play_mode(&reply)?)
    }

    /// Asks for the page of the queue that starts at place `start`; `next_event` brings the answer.
    /// The caller asks one question at a time. While an answer given up may still come, the next
    /// question asks for another number of places, by which HEOS tells the answers apart.
    pub(crate) async fn ask_queue_page(&mut self, start: usize) -> Result<(), Error> {
        let places = start..start + QUEUE_PAGE_SIZE;
        let last = places
            .rev()
            .find(|last| !self.unanswered_ranges.contains(&(start, *last)))
            .ok_or_else(|| Error::HeosConnection("no queue read was answered".to_owned()))?;
        let request = queue_page_request(self.own_player_id()?, start, last);
        self.send(&request).await?;
        self.queue_question = Some(QueueQuestion {
            range: (start, last),
            is_under_process: false,
            deadline: Instant::now() + HEOS_REPLY_DEADLINE,
        });
        Ok(())
    }

    /// `ask_queue_page` for a connection that does nothing else meanwhile.
    pub(crate) async fn queue_page(&mut self, start: usize) -> Result<QueuePage, Error> {
        self.ask_queue_page(start).await?;
        loop {
            if let LinkEvent::Queue(QueueAnswer::Page(page)) = self.next_event().await? {
                return page;
            }
        }
    }

    /// The answer a reply to `get_queue` gives to the question on its way; `None` for one to a
    /// question given up. Between the two it never guesses.
    fn queue_answer(&mut self, reply: HeosMessage) -> Option<QueueAnswer> {
        if is_under_process(&reply) {
            let question = self.queue_question.as_mut()?;
            if question.is_under_process {
                return None;
            }
            question.is_under_process = true;
            question.deadline = Instant::now() + UNDER_PROCESS_DEADLINE;
            return Some(QueueAnswer::UnderProcess);
        }
        let told = queue_range(&reply);
        let asked = self.queue_question.as_ref().map(|question| question.range);
        let is_late = !self.unanswered_ranges.is_empty() && told != asked;
        if is_late || asked.is_none() {
            let of_question = |range: &QueueRange| Some(*range) == told;
            let late = self.unanswered_ranges.iter().position(of_question);
            if !self.unanswered_ranges.is_empty() {
                self.unanswered_ranges.remove(late.unwrap_or_default());
            }
            tracing::debug!("a queue answer came too late");
            return None;
        }
        let (start, _) = self.queue_question.take()?.range;
        Some(QueueAnswer::Page(queue_page_from(reply, start)))
    }

    /// HEOS confirms a queue edit with its reply; the queue itself changes shortly after.
    pub(crate) async fn send_queue(&mut self, command: &QueueCommand) -> Result<(), Error> {
        let request = command.request(self.own_player_id()?);
        self.request(&request).await.map(drop)
    }

    /// HEOS confirms a playback command with its reply; a `fail` becomes
    /// `Error::DeviceReported` with the HEOS text.
    pub(crate) async fn send_playback(&mut self, command: PlaybackCommand) -> Result<(), Error> {
        let request = command.request(self.own_player_id()?);
        self.request(&request).await.map(drop)
    }

    /// One page of `section`; the source ids come from the music source list, never assumed.
    pub(crate) async fn library_page(
        &mut self,
        section: LibrarySection,
    ) -> Result<LibraryPage, Error> {
        let sources = MusicSources::from_names(self.music_sources().await?)?;
        let request = LibraryRequest::browse(&sources, section).request(self.own_player_id()?);
        let reply = self.request(&request).await?;
        Ok(heos_library_page(&reply, section, &sources)?)
    }

    /// Plays an item or changes the favourites; HEOS confirms with its reply, a `fail` becomes
    /// `Error::DeviceReported` with the HEOS text.
    pub(crate) async fn send_library(&mut self, request: &LibraryRequest) -> Result<(), Error> {
        if *request == LibraryRequest::AddFavourite {
            self.require_station().await?;
        }
        if let LibraryRequest::Play(item) = request
            && let Some(place) = item.ids.preset
        {
            let favourites = self.library_page(LibrarySection::Favourites).await?;
            require_favourite_in_place(&favourites, item, place)?;
        }
        let request = request.request(self.own_player_id()?);
        self.request(&request).await.map(drop)
    }

    /// HEOS saves only the station it plays (`set_service_option` 19), so a track or nothing
    /// playing is refused before the request; read on the same link right before it.
    async fn require_station(&mut self) -> Result<(), Error> {
        let media = self.now_playing_media().await?;
        let is_station = media.is_some_and(|media| media.kind == Some(MediaKind::Station));
        if is_station {
            return Ok(());
        }
        Err(Error::Unsupported(
            "only a playing station can be saved as a favourite".to_owned(),
        ))
    }

    /// One browse, search or play; a refused top level of a source is reported as the service
    /// being unavailable, since a mis-escaped container gave the same `eid=12` (2026-11-15).
    pub(crate) async fn browse_request(
        &mut self,
        request: &BrowseRequest,
    ) -> Result<BrowseAnswer, Error> {
        let line = request.request(self.own_player_id()?);
        let reply = self.request(&line).await;
        let reply = match (request, reply) {
            (BrowseRequest::Browse { location, .. }, Err(Error::DeviceReported(text)))
                if location.containers.is_empty() && location.parent.is_none() =>
            {
                return Err(Error::HeosServiceUnavailable(text));
            }
            (_, reply) => reply?,
        };
        let answer = match request {
            BrowseRequest::Sources => BrowseAnswer::Sources(heos_music_source_list(&reply)?),
            BrowseRequest::Browse { location, .. } => {
                BrowseAnswer::Page(heos_browse_page(&reply, location)?)
            }
            BrowseRequest::SearchCriteria { .. } => {
                BrowseAnswer::Criteria(heos_search_criteria(&reply)?)
            }
            BrowseRequest::Search { source_id, .. } => {
                BrowseAnswer::Page(heos_search_page(&reply, *source_id)?)
            }
            BrowseRequest::Play { .. } => BrowseAnswer::Done,
        };
        Ok(answer)
    }

    /// The next event: one that arrived during a reply first, then the connection's next line.
    /// Ends the question for a page of the queue, too, once it was waited for long enough.
    /// Cancel-safe, so it can wait in `select!` beside the command channel.
    pub(crate) async fn next_event(&mut self) -> Result<LinkEvent, Error> {
        if let Some(event) = self.pending_events.pop_front() {
            return Ok(event);
        }
        loop {
            let deadline = self.queue_question.as_ref().map(|asked| asked.deadline);
            let message = match deadline {
                None => self.next_message().await?,
                Some(deadline) => {
                    let Ok(message) = timeout_at(deadline, self.next_message()).await else {
                        return Ok(LinkEvent::Queue(self.give_up_queue_question()));
                    };
                    message?
                }
            };
            if matches!(message, HeosMessage::Event { .. }) {
                return Ok(LinkEvent::Told(message));
            }
            if is_queue_reply(&message)
                && let Some(answer) = self.queue_answer(message)
            {
                return Ok(LinkEvent::Queue(answer));
            }
        }
    }

    fn give_up_queue_question(&mut self) -> QueueAnswer {
        let asked = self.queue_question.take().map(|question| question.range);
        self.unanswered_ranges.extend(asked);
        QueueAnswer::Page(Err(Error::Unconfirmed {
            command: GET_QUEUE_COMMAND.to_owned(),
        }))
    }

    pub(crate) fn player_id(&self) -> Result<i64, Error> {
        self.own_player_id()
    }

    fn own_player_id(&self) -> Result<i64, Error> {
        self.player_id
            .ok_or_else(|| Error::Unsupported("the receiver's HEOS player is unknown".to_owned()))
    }

    async fn send(&mut self, command: &str) -> Result<(), Error> {
        let line = format!("{HEOS_SCHEME}{command}\r\n");
        // A peer that stops reading fills the socket buffer; the write must not hold the turn.
        tokio::time::timeout(HEOS_REPLY_DEADLINE, self.writer.write_all(line.as_bytes()))
            .await
            .map_err(|_| {
                Error::HeosConnection(format!("HEOS write took over {HEOS_REPLY_DEADLINE:?}"))
            })?
            .map_err(|error| Error::HeosConnection(format!("HEOS write: {error}")))
    }

    async fn request(&mut self, command: &str) -> Result<HeosMessage, Error> {
        self.send(command).await?;
        let name = command.split_once('?').map_or(command, |(name, _)| name);
        let reply = tokio::time::timeout(HEOS_REPLY_DEADLINE, self.reply_to(name))
            .await
            .map_err(|_| {
                Error::HeosConnection(format!(
                    "HEOS {name} unanswered for {HEOS_REPLY_DEADLINE:?}"
                ))
            })??;
        Ok(reply)
    }

    /// Events and interim answers that arrive before the reply are noted or skipped.
    async fn reply_to(&mut self, name: &str) -> Result<HeosMessage, Error> {
        loop {
            let message = self.next_message().await?;
            if matches!(message, HeosMessage::Event { .. }) {
                self.keep_event(message)?;
                continue;
            }
            if is_queue_reply(&message) {
                let answer = self.queue_answer(message).map(LinkEvent::Queue);
                self.pending_events.extend(answer);
                continue;
            }
            let answers = matches!(&message, HeosMessage::Reply { command, .. } if command == name);
            if answers && !is_under_process(&message) {
                return confirmed(message);
            }
        }
    }

    /// A repeat of the last waiting event adds nothing: HEOS announces one change several times
    /// in a row (probe 2026-10-28), and each would cause the same read. An equal event after a
    /// different one is kept, or play, pause, play would end on pause.
    fn keep_event(&mut self, event: HeosMessage) -> Result<(), Error> {
        let event = LinkEvent::Told(event);
        if self.pending_events.back() == Some(&event) {
            return Ok(());
        }
        if self.pending_events.len() >= MAXIMUM_PENDING_EVENTS {
            return Err(Error::HeosConnection(format!(
                "HEOS sent over {MAXIMUM_PENDING_EVENTS} events during one reply"
            )));
        }
        self.pending_events.push_back(event);
        Ok(())
    }

    async fn next_message(&mut self) -> Result<HeosMessage, Error> {
        let room = MAXIMUM_LINE_LENGTH.saturating_sub(self.partial_line.len() as u64);
        let count = (&mut self.reader)
            .take(room)
            .read_until(LINE_END, &mut self.partial_line)
            .await
            .map_err(|error| Error::HeosConnection(format!("HEOS read: {error}")))?;
        let bytes = std::mem::take(&mut self.partial_line);
        if count == 0 && bytes.is_empty() {
            return Err(Error::HeosConnection("HEOS connection closed".to_owned()));
        }
        if bytes.last() != Some(&LINE_END) {
            return Err(Error::HeosConnection(
                "HEOS line too long or cut off".to_owned(),
            ));
        }
        // An unreadable line means the stream is out of step, not that one request was refused:
        // the session ends and reconnects.
        parse_heos_line(&String::from_utf8_lossy(&bytes)).map_err(|error| {
            Error::HeosConnection(format!("HEOS sent an unreadable line: {error}"))
        })
    }
}

fn is_queue_reply(message: &HeosMessage) -> bool {
    matches!(message, HeosMessage::Reply { command, .. } if command == GET_QUEUE_COMMAND)
}

fn is_under_process(message: &HeosMessage) -> bool {
    matches!(message, HeosMessage::Reply { message, .. } if message.contains_key(UNDER_PROCESS))
}

/// A matching name alone proves nothing: a reply without a result, or with one this program does
/// not know, confirms no command.
fn confirmed(reply: HeosMessage) -> Result<HeosMessage, Error> {
    let HeosMessage::Reply {
        command: name,
        result,
        message: fields,
        ..
    } = &reply
    else {
        return Err(Error::Malformed("an event is no reply".to_owned()));
    };
    match result {
        HeosResult::Success => Ok(reply),
        HeosResult::Failure => {
            let reason = fields.get(ERROR_TEXT_KEY).cloned().unwrap_or_default();
            let reason = format!("HEOS {name}: {reason}");
            let signed_out =
                fields.get(ERROR_ID_KEY).map(String::as_str) == Some(SIGNED_OUT_ERROR_ID);
            if signed_out {
                return Err(Error::HeosSignedOut(reason));
            }
            Err(Error::DeviceReported(reason))
        }
        HeosResult::Unknown(_) => Err(Error::Malformed(format!(
            "HEOS {name}: reply without a success result"
        ))),
    }
}

fn queue_page_from(reply: HeosMessage, start: usize) -> Result<QueuePage, Error> {
    let page = heos_queue(&confirmed(reply)?)?;
    if page.start != start {
        return Err(Error::Malformed(format!(
            "queue page from place {} instead of {start}",
            page.start
        )));
    }
    Ok(page)
}

/// `play_preset` names a place, so the place is checked against a fresh read right before.
pub(crate) fn require_favourite_in_place(
    favourites: &LibraryPage,
    item: &LibraryItem,
    place: usize,
) -> Result<(), Error> {
    if favourites.holds_favourite(item, place) {
        return Ok(());
    }
    Err(Error::FavouriteMoved(format!(
        "{} is no longer at its place in the favourites",
        item.name
    )))
}

#[cfg(test)]
mod tests {
    use denon_protocol::{PlaybackCommand, QUEUE_PAGE_SIZE};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    use super::*;

    const PLAYERS: &str = r#"{"heos":{"command":"player/get_players","result":"success","message":""},"payload":[{"name":"PLAYER","pid":1,"model":"M","ip":"127.0.0.1","version":"1"}]}"#;

    /// A peer that answers the player list and then every command with `reply_to_command`.
    async fn peer(reply_to_command: &'static str) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let (reader, mut writer) = stream.into_split();
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let answer = if line.contains(GET_PLAYERS_COMMAND) {
                    PLAYERS
                } else {
                    reply_to_command
                };
                let _ = writer.write_all(format!("{answer}\r\n").as_bytes()).await;
            }
        });
        port
    }

    /// Only an explicit success confirms a command.
    #[tokio::test]
    async fn reply_without_result_does_not_confirm_a_command() {
        let without_result =
            r#"{"heos":{"command":"player/set_play_state","message":"pid=1&state=pause"}}"#;
        let unknown_result = r#"{"heos":{"command":"player/set_play_state","result":"maybe","message":"pid=1&state=pause"}}"#;
        for reply in [without_result, unknown_result] {
            let port = peer(reply).await;
            let mut link = HeosLink::connect("127.0.0.1", port).await.expect("connect");
            link.find_own_player("127.0.0.1").await.expect("own player");
            let result = link.send_playback(PlaybackCommand::Pause).await;
            assert!(
                matches!(result, Err(Error::Malformed(_))),
                "{reply}: {result:?}"
            );
        }
    }

    /// A broken music source read was kept as "no sources" for the rest of
    /// the connection instead of ending it, so source names stayed missing until a reconnect.
    #[tokio::test]
    async fn broken_music_source_read_ends_the_link_instead_of_being_kept() {
        const PLAYING: &str = r#"{"heos":{"command":"player/get_now_playing_media","result":"success","message":"pid=1"},"payload":{"type":"song","song":"SONG","sid":3}}"#;
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("address").port();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.expect("accept");
            let (reader, mut writer) = stream.into_split();
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let answer = if line.contains(GET_PLAYERS_COMMAND) {
                    PLAYERS
                } else if line.contains(GET_NOW_PLAYING_COMMAND) {
                    PLAYING
                } else {
                    "not json"
                };
                let _ = writer
                    .write_all(
                        format!(
                            "{answer}
"
                        )
                        .as_bytes(),
                    )
                    .await;
            }
        });
        let mut link = HeosLink::connect("127.0.0.1", port).await.expect("connect");
        link.find_own_player("127.0.0.1").await.expect("own player");
        let read = link.now_playing().await;
        assert!(matches!(read, Err(Error::HeosConnection(_))), "{read:?}");
        assert_eq!(link.music_sources, None);
    }

    #[tokio::test]
    async fn reply_with_success_confirms_a_command() {
        let success = r#"{"heos":{"command":"player/set_play_state","result":"success","message":"pid=1&state=pause"}}"#;
        let port = peer(success).await;
        let mut link = HeosLink::connect("127.0.0.1", port).await.expect("connect");
        link.find_own_player("127.0.0.1").await.expect("own player");
        assert_eq!(link.send_playback(PlaybackCommand::Pause).await, Ok(()));
    }

    /// Appended as the second page, a repeated first one showed a full queue whose second half
    /// was missing.
    #[tokio::test]
    async fn a_queue_page_from_another_place_than_asked_is_refused() {
        let first_page = r#"{"heos":{"command":"player/get_queue","result":"success","message":"pid=1&range=0,49&returned=1&count=51"},"payload":[{"song":"A","qid":1}]}"#;
        let port = peer(first_page).await;
        let mut link = HeosLink::connect("127.0.0.1", port).await.expect("connect");
        link.find_own_player("127.0.0.1").await.expect("own player");
        let first = link.queue_page(0).await;
        assert!(first.is_ok(), "{first:?}");
        let second = link.queue_page(QUEUE_PAGE_SIZE).await;
        assert!(matches!(second, Err(Error::Malformed(_))), "{second:?}");
    }
}
