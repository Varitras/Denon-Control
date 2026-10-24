//! A HEOS CLI connection (port 1255), used for now playing only: HEOS volume and mute describe
//! the streaming module, not the receiver.

use std::collections::{BTreeMap, HashSet};
use std::net::IpAddr;
use std::time::Duration;

use denon_protocol::{
    ENABLE_CHANGE_EVENTS, GET_MUSIC_SOURCES_COMMAND, GET_NOW_PLAYING_COMMAND, GET_PLAYERS_COMMAND,
    HEOS_SCHEME, HeosMessage, HeosPlayer, HeosResult, NOW_PLAYING_CHANGED_EVENT, NowPlaying,
    PLAYER_ID_KEY, REGISTER_FOR_CHANGE_EVENTS_COMMAND, heos_music_sources, heos_now_playing,
    heos_players, parse_heos_line,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};

use crate::connection::CONNECT_DEADLINE;
use crate::error::Error;
use crate::tcp_connect::connect_first;

pub(crate) const HEOS_PORT: u16 = 1255;
/// Measured answers take about 1 ms; a silent peer or resolver must not hold the auxiliary
/// turn forever.
const HEOS_REPLY_DEADLINE: Duration = Duration::from_secs(3);
/// `player/get_players` lists every HEOS device of the network; a line beyond this size is a
/// broken peer, not a large household.
const MAXIMUM_LINE_LENGTH: u64 = 256 * 1024;
const LINE_END: u8 = b'\n';
/// HEOS CLI specification: a slow command first answers with this message, then for real.
const UNDER_PROCESS: &str = "command under process";
const ERROR_TEXT_KEY: &str = "text";

pub(crate) struct HeosLink {
    reader: BufReader<OwnedReadHalf>,
    writer: OwnedWriteHalf,
    /// A now-playing change event for `player_id` arrived while waiting for a reply.
    change_pending: bool,
    player_id: Option<i64>,
    /// Read once per connection when something first plays; empty when the read failed, so a
    /// receiver without the command is not asked again.
    music_sources: Option<BTreeMap<i64, String>>,
}

impl HeosLink {
    pub(crate) async fn connect(host: &str, port: u16) -> Result<Self, Error> {
        let stream = tokio::time::timeout(CONNECT_DEADLINE, connect_first(host, port))
            .await
            .map_err(|_| Error::Connection(format!("HEOS connect took over {CONNECT_DEADLINE:?}")))?
            .map_err(|error| Error::Connection(format!("HEOS connect: {error}")))?;
        let (reader, writer) = stream.into_split();
        Ok(Self {
            reader: BufReader::new(reader),
            writer,
            change_pending: false,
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
            Error::Connection(format!(
                "resolving the receiver took over {HEOS_REPLY_DEADLINE:?}"
            ))
        })?
        .map_err(|error| Error::Connection(format!("resolving the receiver: {error}")))?;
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
        let player_id = self.own_player_id()?;
        let reply = self
            .request(&format!(
                "{GET_NOW_PLAYING_COMMAND}?{PLAYER_ID_KEY}={player_id}"
            ))
            .await?;
        let Some(mut playing) = heos_now_playing(&reply)? else {
            return Ok(None);
        };
        if let Some(source_id) = playing.source_id {
            playing.source_name = self.music_sources().await.get(&source_id).cloned();
        }
        Ok(Some(playing))
    }

    async fn music_sources(&mut self) -> &BTreeMap<i64, String> {
        if self.music_sources.is_none() {
            let read = match self.request(GET_MUSIC_SOURCES_COMMAND).await {
                Ok(reply) => heos_music_sources(&reply).map_err(Error::from),
                Err(error) => Err(error),
            };
            let sources = read.unwrap_or_else(|error| {
                tracing::debug!(%error, "HEOS music sources unavailable");
                BTreeMap::new()
            });
            self.music_sources = Some(sources);
        }
        self.music_sources.get_or_insert_default()
    }

    /// Returns at once when a change arrived while a reply was awaited; otherwise waits
    /// without a deadline, because HEOS sends nothing while nothing changes.
    pub(crate) async fn wait_for_now_playing_change(&mut self) -> Result<(), Error> {
        while !self.change_pending {
            let message = self.next_message().await?;
            self.note_event(&message);
        }
        self.change_pending = false;
        Ok(())
    }

    fn own_player_id(&self) -> Result<i64, Error> {
        self.player_id
            .ok_or_else(|| Error::Unsupported("the receiver's HEOS player is unknown".to_owned()))
    }

    async fn request(&mut self, command: &str) -> Result<HeosMessage, Error> {
        let line = format!("{HEOS_SCHEME}{command}\r\n");
        // A peer that stops reading fills the socket buffer; the write must not hold the turn.
        tokio::time::timeout(HEOS_REPLY_DEADLINE, self.writer.write_all(line.as_bytes()))
            .await
            .map_err(|_| {
                Error::Connection(format!("HEOS write took over {HEOS_REPLY_DEADLINE:?}"))
            })?
            .map_err(|error| Error::Connection(format!("HEOS write: {error}")))?;
        let name = command.split_once('?').map_or(command, |(name, _)| name);
        let reply = tokio::time::timeout(HEOS_REPLY_DEADLINE, self.reply_to(name))
            .await
            .map_err(|_| {
                Error::Connection(format!(
                    "HEOS {name} unanswered for {HEOS_REPLY_DEADLINE:?}"
                ))
            })??;
        Ok(reply)
    }

    /// Events and interim answers that arrive before the reply are noted or skipped.
    async fn reply_to(&mut self, name: &str) -> Result<HeosMessage, Error> {
        loop {
            let message = self.next_message().await?;
            self.note_event(&message);
            let HeosMessage::Reply {
                command,
                result,
                message: fields,
                ..
            } = &message
            else {
                continue;
            };
            if command != name || fields.contains_key(UNDER_PROCESS) {
                continue;
            }
            if *result == HeosResult::Failure {
                let reason = fields.get(ERROR_TEXT_KEY).cloned().unwrap_or_default();
                return Err(Error::DeviceReported(format!("HEOS {name}: {reason}")));
            }
            return Ok(message);
        }
    }

    fn note_event(&mut self, message: &HeosMessage) {
        let HeosMessage::Event { event, message } = message else {
            return;
        };
        let names_own_player = self
            .player_id
            .is_some_and(|player_id| message.get(PLAYER_ID_KEY) == Some(&player_id.to_string()));
        if event == NOW_PLAYING_CHANGED_EVENT && names_own_player {
            self.change_pending = true;
        }
    }

    async fn next_message(&mut self) -> Result<HeosMessage, Error> {
        let mut bytes = Vec::new();
        let count = (&mut self.reader)
            .take(MAXIMUM_LINE_LENGTH)
            .read_until(LINE_END, &mut bytes)
            .await
            .map_err(|error| Error::Connection(format!("HEOS read: {error}")))?;
        if count == 0 {
            return Err(Error::Connection("HEOS connection closed".to_owned()));
        }
        if bytes.last() != Some(&LINE_END) {
            return Err(Error::Connection(
                "HEOS line too long or cut off".to_owned(),
            ));
        }
        Ok(parse_heos_line(&String::from_utf8_lossy(&bytes))?)
    }
}
