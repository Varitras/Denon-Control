//! The actor's HEOS session: it follows now playing and playback while the main zone plays a
//! HEOS source, and runs the playback commands and library requests of every handle over the
//! same connection.

use std::sync::Arc;

use denon_protocol::{
    BrowseRequest, HeosMessage, HeosPlayback, LibraryPage, LibraryRequest, LibrarySection,
    MediaKind, NowPlaying, PlayMode, PlaybackCommand, PlaybackEvent,
};
use tokio::sync::{mpsc, oneshot};

use super::Auxiliary;
use crate::error::Error;
use crate::heos_link::{BrowseAnswer, HeosLink};

/// Updates wait for the actor rather than pile up; each carries the session's whole current
/// playback state, so a later one supersedes an earlier one.
const UPDATE_CAPACITY: usize = 1;
/// One request at a time: the app locks its controls while one is pending.
const COMMAND_CAPACITY: usize = 1;

pub(crate) enum SessionRequest {
    Playback {
        command: PlaybackCommand,
        reply: oneshot::Sender<Result<(), Error>>,
    },
    ReadLibrary {
        section: LibrarySection,
        reply: oneshot::Sender<Result<LibraryPage, Error>>,
    },
    SendLibrary {
        request: LibraryRequest,
        reply: oneshot::Sender<Result<(), Error>>,
    },
    Browse {
        request: BrowseRequest,
        reply: oneshot::Sender<Result<BrowseAnswer, Error>>,
    },
}

pub(crate) enum HeosUpdate {
    Media(Option<NowPlaying>),
    Playback(HeosPlayback),
}

/// The HEOS connection of the actor, open while the main zone plays a HEOS source.
pub(crate) struct HeosSession {
    task: tokio::task::JoinHandle<()>,
    auxiliary: Arc<Auxiliary>,
    requests: mpsc::Sender<SessionRequest>,
    pub(crate) updates: mpsc::Receiver<HeosUpdate>,
}

impl HeosSession {
    pub(crate) fn start(auxiliary: Arc<Auxiliary>) -> Self {
        let (update_sender, updates) = mpsc::channel(UPDATE_CAPACITY);
        let (requests, request_receiver) = mpsc::channel(COMMAND_CAPACITY);
        auxiliary.set_session_requests(Some(requests.clone()));
        let follower = Arc::clone(&auxiliary);
        let task = tokio::spawn(tracing::Instrument::in_current_span(async move {
            follower.follow_heos(update_sender, request_receiver).await;
        }));
        Self {
            task,
            auxiliary,
            requests,
            updates,
        }
    }
}

/// Aborting the task drops the HEOS connection and every request still waiting in it. A newer
/// session may already have registered its own request channel, which stays.
impl Drop for HeosSession {
    fn drop(&mut self) {
        self.task.abort();
        self.auxiliary.forget_session_requests(&self.requests);
    }
}

/// A station cannot skip (probe 2026-10-28: next fails, previous answers success and does
/// nothing), so the kind is read on the same link right before a skip, on the session and on a
/// one-shot link alike (the one-shot path once reported success).
async fn send_playback(link: &mut HeosLink, command: PlaybackCommand) -> Result<(), Error> {
    let skips = matches!(command, PlaybackCommand::Next | PlaybackCommand::Previous);
    if skips {
        let media = unless_refused(link.now_playing_media().await)?.flatten();
        if media.is_some_and(|media| media.kind == Some(MediaKind::Station)) {
            return Err(Error::Unsupported(
                "next and previous are not available for a station".to_owned(),
            ));
        }
    }
    link.send_playback(command).await
}

fn ended() -> Error {
    Error::Connection("the HEOS source ended".to_owned())
}

/// The session ended under a waiting request: the main zone left the HEOS source.
pub(super) fn is_session_end(error: &Error) -> bool {
    *error == ended()
}

/// Hands `result` to the caller and keeps a broken connection for the session to end on.
fn answer<T>(reply: oneshot::Sender<Result<T, Error>>, result: Result<T, Error>) -> Option<Error> {
    let broken = match &result {
        Err(Error::Connection(reason)) => Some(Error::Connection(reason.clone())),
        _ => None,
    };
    // The caller may have stopped waiting; the session goes on either way.
    let _ = reply.send(result);
    broken
}

impl Auxiliary {
    /// Feeds `updates` until the receiver drops them or HEOS fails; the HEOS connection lives
    /// exactly as long as this future.
    pub(crate) async fn follow_heos(
        &self,
        updates: mpsc::Sender<HeosUpdate>,
        mut requests: mpsc::Receiver<SessionRequest>,
    ) {
        if let Err(error) = self.run_heos(&updates, &mut requests).await {
            tracing::warn!(%error, "HEOS session ended");
        }
    }

    pub(crate) async fn control_playback(&self, command: PlaybackCommand) -> Result<(), Error> {
        self.on_heos(
            |reply| SessionRequest::Playback { command, reply },
            async |link| send_playback(link, command).await,
        )
        .await
    }

    /// Runs a request over the actor's session when one runs, else over a connection of its
    /// own: a one-shot command startup never opens a session, and right after a switch to the
    /// HEOS source the session is not up yet.
    pub(super) async fn on_heos<T>(
        &self,
        session_request: impl FnOnce(oneshot::Sender<Result<T, Error>>) -> SessionRequest,
        run: impl AsyncFnOnce(&mut HeosLink) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let session = self.session_requests();
        let Some(session) = session else {
            return self.on_one_shot_link(run).await;
        };
        let (reply, result) = oneshot::channel();
        session
            .send(session_request(reply))
            .await
            .map_err(|_| ended())?;
        result.await.map_err(|_| ended())?
    }

    pub(super) async fn on_one_shot_link<T>(
        &self,
        run: impl AsyncFnOnce(&mut HeosLink) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let _turn = self.take_turn().await?;
        let mut link = HeosLink::connect(&self.host, self.ports.heos).await?;
        link.find_own_player(&self.host).await?;
        run(&mut link).await
    }

    async fn run_heos(
        &self,
        updates: &mpsc::Sender<HeosUpdate>,
        requests: &mut mpsc::Receiver<SessionRequest>,
    ) -> Result<(), Error> {
        let mut link = HeosLink::connect(&self.host, self.ports.heos).await?;
        let mut playback = {
            let _turn = self.take_turn().await?;
            link.register_for_events().await?;
            link.find_own_player(&self.host).await?;
            let media = unless_refused(link.now_playing().await)?.flatten();
            if updates.send(HeosUpdate::Media(media)).await.is_err() {
                return Ok(());
            }
            let (queue, queue_count) = unless_refused(link.queue().await)?.unwrap_or_default();
            HeosPlayback {
                state: unless_refused(link.play_state().await)?.unwrap_or_default(),
                mode: unless_refused(link.play_mode().await)?,
                progress: None,
                queue,
                queue_count,
            }
        };
        if updates
            .send(HeosUpdate::Playback(playback.clone()))
            .await
            .is_err()
        {
            return Ok(());
        }
        let player_id = link.player_id()?;
        loop {
            let caused = tokio::select! {
                request = requests.recv() => {
                    let Some(request) = request else {
                        return Ok(());
                    };
                    self.run_command(&mut link, request).await?;
                    continue;
                }
                event = link.next_event() => {
                    self.apply_event(&mut link, &mut playback, &event?, player_id).await?
                }
            };
            for update in caused {
                if updates.send(update).await.is_err() {
                    return Ok(());
                }
            }
        }
    }

    /// A broken connection ends the session after the caller got its answer, so the actor
    /// reconnects with its backoff.
    async fn run_command(&self, link: &mut HeosLink, request: SessionRequest) -> Result<(), Error> {
        let _turn = self.take_turn().await?;
        let broken = match request {
            SessionRequest::Playback { command, reply } => {
                answer(reply, send_playback(link, command).await)
            }
            SessionRequest::ReadLibrary { section, reply } => {
                answer(reply, link.library_page(section).await)
            }
            SessionRequest::SendLibrary { request, reply } => {
                answer(reply, link.send_library(&request).await)
            }
            SessionRequest::Browse { request, reply } => {
                answer(reply, link.browse_request(&request).await)
            }
        };
        broken.map_or(Ok(()), Err)
    }

    /// The updates an event of the receiver's player causes; none for others' events.
    async fn apply_event(
        &self,
        link: &mut HeosLink,
        playback: &mut HeosPlayback,
        event: &HeosMessage,
        player_id: i64,
    ) -> Result<Vec<HeosUpdate>, Error> {
        let Some(event) = denon_protocol::playback_event(event, player_id) else {
            return Ok(Vec::new());
        };
        match event {
            PlaybackEvent::State(state) => playback.state = state,
            PlaybackEvent::Repeat(repeat) => match playback.mode.as_mut() {
                Some(mode) => mode.repeat = repeat,
                None => playback.mode = self.read_mode(link).await?,
            },
            PlaybackEvent::Shuffle(shuffle) => match playback.mode.as_mut() {
                Some(mode) => mode.shuffle = shuffle,
                None => playback.mode = self.read_mode(link).await?,
            },
            PlaybackEvent::Progress(progress) => playback.progress = Some(progress),
            PlaybackEvent::QueueChanged => {
                let _turn = self.take_turn().await?;
                // A refused re-read says nothing new about the queue already shown.
                if let Some(queue) = unless_refused(link.queue().await)? {
                    (playback.queue, playback.queue_count) = queue;
                }
            }
            // The position belongs to the title before; the next progress event names the new
            // one's.
            PlaybackEvent::NowPlayingChanged => {
                let media = {
                    let _turn = self.take_turn().await?;
                    unless_refused(link.now_playing().await)?.flatten()
                };
                playback.progress = None;
                return Ok(vec![
                    HeosUpdate::Media(media),
                    HeosUpdate::Playback(playback.clone()),
                ]);
            }
        }
        Ok(vec![HeosUpdate::Playback(playback.clone())])
    }
}

impl Auxiliary {
    /// A change event names one half of the mode; with the whole unknown (the first read was
    /// refused) it is read again rather than guessed.
    async fn read_mode(&self, link: &mut HeosLink) -> Result<Option<PlayMode>, Error> {
        let _turn = self.take_turn().await?;
        unless_refused(link.play_mode().await)
    }
}

/// A read HEOS refuses or answers unreadably leaves that part unknown and the rest of the
/// session running; only a broken connection ends it.
fn unless_refused<T>(result: Result<T, Error>) -> Result<Option<T>, Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error @ (Error::Connection(_) | Error::Shutdown)) => Err(error),
        Err(error) => {
            tracing::debug!(%error, "HEOS playback read refused");
            Ok(None)
        }
    }
}
