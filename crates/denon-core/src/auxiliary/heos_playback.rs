//! The actor's HEOS session: it follows now playing and playback while the main zone plays a
//! HEOS source, and runs the playback commands and library requests of every handle over the
//! same connection.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use denon_protocol::{
    BrowseRequest, HeosPlayback, LibraryPage, LibraryRequest, LibrarySection, MediaKind,
    NowPlaying, PlayMode, PlayState, PlaybackCommand, PlaybackEvent, Progress, QUEUE_PAGE_SIZE,
    QueueCommand, QueueEntry, QueuePage,
};
use tokio::sync::{MutexGuard, mpsc, oneshot};
use tokio::time::Instant;

use super::Auxiliary;
use super::heos_seek::Places;
use crate::actor::{completion, sleep_until};
use crate::error::Error;
use crate::heos_link::{BrowseAnswer, HeosLink, LinkEvent, QueueAnswer};

/// Updates wait for the actor rather than pile up; each carries the session's whole current
/// playback state, so a later one supersedes an earlier one.
const UPDATE_CAPACITY: usize = 1;
/// One request at a time: the app locks its controls while one is pending.
const COMMAND_CAPACITY: usize = 1;
/// Measured 2026-12-06: `player_queue_changed` followed an edit's reply after 19-56 ms, and
/// 22 ms after the reply to a request that plays music (2026-12-15). The queue is read again
/// once it came, or after this long without it.
const QUEUE_EVENT_DEADLINE: Duration = Duration::from_secs(2);

/// Counted across all sessions of the program: were it counted per session, a position seen in
/// one session would pass the check of the next one.
static LAST_QUEUE_REVISION: AtomicU64 = AtomicU64::new(0);

fn next_queue_revision() -> u64 {
    LAST_QUEUE_REVISION.fetch_add(1, Ordering::Relaxed) + 1
}

/// Counted across all sessions, as `LAST_QUEUE_REVISION`.
static LAST_TITLE_REVISION: AtomicU64 = AtomicU64::new(0);

fn next_title_revision() -> u64 {
    LAST_TITLE_REVISION.fetch_add(1, Ordering::Relaxed) + 1
}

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
    /// Answered with the queue revision that shows the edit.
    Queue {
        command: QueueCommand,
        seen_revision: Option<u64>,
        reply: oneshot::Sender<Result<u64, Error>>,
    },
    /// Answered with the revision that shows the next page.
    ExtendQueue {
        reply: oneshot::Sender<Result<u64, Error>>,
    },
    Seek {
        position: Duration,
        title_revision: u64,
        reply: oneshot::Sender<Result<(), Error>>,
    },
}

pub(crate) enum HeosUpdate {
    Media(Option<NowPlaying>),
    Playback(HeosPlayback),
    /// Nothing that lasts: what HEOS does afterwards comes as its state.
    PlaybackFailed(Option<String>),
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

/// What the session follows: the playback it publishes and where the next queue page starts.
struct Followed {
    playback: HeosPlayback,
    queue_next: usize,
    queue_read: Option<QueueRead>,
    /// When the queue is read again by itself, after HEOS left a read unanswered.
    queue_due: Option<Instant>,
    /// Why the last read of the queue ended without one.
    queue_problem: Option<Error>,
    player_id: i64,
    places: Places,
    /// Whether the receiver was asked what it offers for this title.
    asked_for_offer: bool,
}

/// A read of the queue on its way. HEOS can take long for it, so it goes on beside the events and
/// commands, and only one at a time.
struct QueueRead {
    entries: Vec<QueueEntry>,
    /// Where the page asked for starts.
    start: usize,
    until: usize,
    /// Goes on after the entries known instead of replacing them.
    appends: bool,
    /// HEOS said that it takes longer.
    is_slow: bool,
    /// The queue changed meanwhile, so what was read may be the one before.
    is_outdated: bool,
}

impl QueueRead {
    fn new(start: usize, until: usize, appends: bool) -> Self {
        Self {
            entries: Vec::new(),
            start,
            until,
            appends,
            is_slow: false,
            is_outdated: false,
        }
    }

    /// The whole queue once `page` was the last one to read.
    fn take_page(&mut self, page: QueuePage) -> Option<LoadedQueue> {
        self.entries.extend(page.entries);
        self.start += page.listed;
        // A page that lists nothing ends the read, whatever `count` says.
        let complete = page.listed == 0 || self.start >= page.count;
        (complete || self.start >= self.until).then(|| LoadedQueue {
            entries: std::mem::take(&mut self.entries),
            next_start: self.start,
            count: page.count,
            complete,
        })
    }
}

impl Followed {
    /// Every page loaded so far.
    fn whole_queue_read(&self) -> QueueRead {
        QueueRead::new(0, self.queue_next.max(QUEUE_PAGE_SIZE), false)
    }

    fn is_queue_read_slow(&self) -> bool {
        self.queue_read.as_ref().is_some_and(|read| read.is_slow)
    }

    /// What was told about the title before says nothing about this one; the next progress event
    /// names its position and length.
    fn start_title(&mut self) {
        self.playback.progress = None;
        self.playback.title_revision = next_title_revision();
        self.playback.can_seek = false;
        self.places = Places::default();
        self.asked_for_offer = false;
    }

    fn plays(&self) -> bool {
        self.playback.state == PlayState::Play
    }

    /// Whether the position changed: a report of the place a jump left does not.
    fn take_progress(&mut self, progress: Progress) -> bool {
        let is_current = self
            .places
            .take(progress.position, self.plays(), Instant::now());
        if is_current {
            self.playback.progress = Some(progress);
        }
        is_current
    }

    /// The title to ask the receiver's offer for, once per title. Until HEOS told its length the
    /// receiver may still answer for the title before, and without one there is nothing to jump
    /// in.
    fn take_offer_question(&mut self) -> Option<u64> {
        let has_length = self.length().is_some();
        if self.asked_for_offer || !has_length {
            return None;
        }
        self.asked_for_offer = true;
        Some(self.playback.title_revision)
    }

    fn length(&self) -> Option<Duration> {
        self.playback.progress?.duration
    }

    /// Where a jump to `position` ends, if the title it is meant for still plays and takes it.
    fn jump_target(&self, position: Duration, title_revision: u64) -> Result<Duration, Error> {
        if self.playback.title_revision != title_revision {
            return Err(Error::Superseded);
        }
        let length = self.length().filter(|_| self.playback.can_seek);
        let Some(length) = length else {
            return Err(Error::Unsupported(
                "the receiver offers no jump in this title".to_owned(),
            ));
        };
        // The receiver takes whole seconds, so that is where the title is afterwards.
        Ok(Duration::from_secs(position.min(length).as_secs()))
    }

    fn jump(&mut self, target: Duration) {
        self.places.jump(target, self.plays(), Instant::now());
        self.playback.progress = Some(Progress {
            position: target,
            duration: self.length(),
        });
        self.playback.jump_count += 1;
    }

    /// Takes a newly read queue under the next revision.
    fn take_queue(&mut self, loaded: LoadedQueue, appended: bool) {
        if !appended {
            self.playback.queue.clear();
        }
        self.playback.queue.extend(loaded.entries);
        self.playback.queue_count = loaded.count;
        self.playback.queue_complete = loaded.complete;
        self.playback.queue_stale = false;
        self.playback.queue_revision = next_queue_revision();
        if !appended {
            self.playback.queue_content_revision = self.playback.queue_revision;
        }
        self.queue_next = loaded.next_start;
    }

    /// Keeps the entries shown under the next revision, so a caller waiting for its edit is
    /// answered with a queue that says it could not be read rather than the old one.
    fn mark_queue_stale(&mut self) {
        self.playback.queue_stale = true;
        self.playback.queue_revision = next_queue_revision();
        self.playback.queue_content_revision = self.playback.queue_revision;
    }
}

struct LoadedQueue {
    entries: Vec<QueueEntry>,
    next_start: usize,
    count: usize,
    complete: bool,
}

/// HEOS counts entries, but none of them came with its qid.
fn lists_only_unusable(playback: &HeosPlayback) -> bool {
    playback.queue_complete && playback.queue.is_empty() && playback.queue_count > 0
}

/// Only removing, moving and clearing change the queue; playing an entry and saving the queue
/// leave it as it is (playing raised no `player_queue_changed` on the X3800H, 2026-12-06).
fn changes_queue(command: &QueueCommand) -> bool {
    matches!(
        command,
        QueueCommand::Remove { .. } | QueueCommand::Move { .. } | QueueCommand::Clear
    )
}

/// qids are positions, and clearing or saving takes the whole queue: an edit made on another
/// queue than the followed one, or while the followed one could not be read, would hit the entry
/// now at that place or a queue nobody saw. Every edit a session runs passes here.
fn require_queue_unchanged(
    playback: &HeosPlayback,
    seen_revision: Option<u64>,
) -> Result<(), Error> {
    let Some(seen) = seen_revision else {
        return Ok(());
    };
    if playback.queue_stale {
        return Err(Error::QueueChanged(
            "the queue could not be read since".to_owned(),
        ));
    }
    if playback.queue_content_revision != seen {
        return Err(Error::QueueChanged(format!(
            "revision {} instead of {seen}",
            playback.queue_content_revision
        )));
    }
    Ok(())
}

/// Without an answer there is no jump in this title. An answer about a title that has ended
/// meanwhile says nothing.
fn take_offer(
    followed: &mut Followed,
    title_revision: u64,
    offered: Result<bool, Error>,
) -> Vec<HeosUpdate> {
    let offers = offered.unwrap_or_else(|error| {
        tracing::debug!(%error, "what the title offers is unknown");
        false
    });
    if !offers || followed.playback.title_revision != title_revision {
        return Vec::new();
    }
    followed.playback.can_seek = true;
    vec![HeosUpdate::Playback(followed.playback.clone())]
}

/// Hands `caused` to the actor; a closed channel ends the session at its next request.
async fn publish(updates: &mpsc::Sender<HeosUpdate>, caused: Vec<HeosUpdate>) {
    for update in caused {
        if updates.send(update).await.is_err() {
            return;
        }
    }
}

fn ended() -> Error {
    Error::HeosConnection("the HEOS source ended".to_owned())
}

async fn ask_session<T>(
    session: &mpsc::Sender<SessionRequest>,
    request: impl FnOnce(oneshot::Sender<Result<T, Error>>) -> SessionRequest,
) -> Result<T, Error> {
    let (reply, result) = oneshot::channel();
    session.send(request(reply)).await.map_err(|_| ended())?;
    result.await.map_err(|_| ended())?
}

/// The session ended under a waiting request: the main zone left the HEOS source.
pub(crate) fn is_session_end(error: &Error) -> bool {
    *error == ended()
}

/// Hands `result` to the caller and keeps a broken connection for the session to end on.
fn answer<T>(reply: oneshot::Sender<Result<T, Error>>, result: Result<T, Error>) -> Option<Error> {
    let broken = match &result {
        Err(Error::HeosConnection(reason)) => Some(Error::HeosConnection(reason.clone())),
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

    /// Runs a queue edit; the answer is the queue revision that shows it, or 0 on a one-shot
    /// link, which publishes nothing. Without a session nothing can tell whether a place still
    /// holds the entry seen at `seen_revision`, so such an edit is refused.
    pub(crate) async fn control_queue(
        &self,
        command: QueueCommand,
        seen_revision: Option<u64>,
    ) -> Result<u64, Error> {
        let session_command = command.clone();
        let session_request = |reply| SessionRequest::Queue {
            command: session_command,
            seen_revision,
            reply,
        };
        if seen_revision.is_some() {
            let Some(session) = self.session_requests() else {
                return Err(Error::QueueChanged("no session follows it now".to_owned()));
            };
            return ask_session(&session, session_request).await;
        }
        self.on_heos(session_request, async |link| {
            link.send_queue(&command).await.map(|()| 0)
        })
        .await
    }

    /// Reads the next queue page into the followed playback; only a running session follows
    /// the queue.
    pub(crate) async fn extend_queue(&self) -> Result<u64, Error> {
        let Some(session) = self.session_requests() else {
            return Err(Error::Unsupported(
                "the queue is only followed while the HEOS source plays".to_owned(),
            ));
        };
        ask_session(&session, |reply| SessionRequest::ExtendQueue { reply }).await
    }

    /// Every queue entry, read page by page over a connection of its own.
    pub(crate) async fn read_queue(&self) -> Result<Vec<QueueEntry>, Error> {
        self.on_one_shot_link(async |link| {
            let mut read = QueueRead::new(0, usize::MAX, false);
            loop {
                let page = link.queue_page(read.start).await?;
                if let Some(loaded) = read.take_page(page) {
                    return Ok(loaded.entries);
                }
            }
        })
        .await
    }

    pub(crate) async fn control_playback(&self, command: PlaybackCommand) -> Result<(), Error> {
        self.on_heos(
            |reply| SessionRequest::Playback { command, reply },
            async |link| send_playback(link, command).await,
        )
        .await
    }

    /// Only a running session follows the title, so without one there is none to jump in.
    pub(crate) async fn seek(&self, position: Duration, title_revision: u64) -> Result<(), Error> {
        let session = self.session_requests().ok_or_else(ended)?;
        let request = |reply| SessionRequest::Seek {
            position,
            title_revision,
            reply,
        };
        ask_session(&session, request).await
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
        ask_session(&session, session_request).await
    }

    pub(super) async fn on_one_shot_link<T>(
        &self,
        run: impl AsyncFnOnce(&mut HeosLink) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let _turn = self.take_heos_turn().await?;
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
        let mut followed = {
            let _turn = self.take_heos_turn().await?;
            link.register_for_events().await?;
            link.find_own_player(&self.host).await?;
            let media = unless_refused(link.now_playing().await)?.flatten();
            if updates.send(HeosUpdate::Media(media)).await.is_err() {
                return Ok(());
            }
            Followed {
                playback: HeosPlayback {
                    state: unless_refused(link.play_state().await)?.unwrap_or_default(),
                    mode: unless_refused(link.play_mode().await)?,
                    title_revision: next_title_revision(),
                    ..HeosPlayback::default()
                },
                queue_next: 0,
                queue_read: None,
                queue_due: None,
                queue_problem: None,
                player_id: link.player_id()?,
                places: Places::default(),
                asked_for_offer: false,
            }
        };
        if updates
            .send(HeosUpdate::Playback(followed.playback.clone()))
            .await
            .is_err()
        {
            return Ok(());
        }
        self.queue_patience().start_connection(Instant::now());
        let caused = self.read_queue_again(&mut link, &mut followed).await?;
        publish(updates, caused).await;
        // Beside everything else: the service may take its time or never answer.
        let mut offer = None;
        loop {
            if let Some(title) = followed.take_offer_question() {
                offer = Some(
                    Box::pin(async move { (title, self.read_seek_offered().await) })
                        as Pin<Box<dyn Future<Output = _> + Send + '_>>,
                );
            }
            let caused = tokio::select! {
                (title, offered) = completion(&mut offer) => {
                    offer = None;
                    take_offer(&mut followed, title, offered)
                }
                request = requests.recv() => {
                    let Some(request) = request else {
                        return Ok(());
                    };
                    self.run_command(&mut link, &mut followed, updates, request).await?;
                    continue;
                }
                () = sleep_until(followed.queue_due) => {
                    followed.queue_due = None;
                    self.read_queue_again(&mut link, &mut followed).await?
                }
                event = link.next_event() => {
                    self.apply_event(&mut link, &mut followed, event?).await?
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
    async fn run_command(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
        request: SessionRequest,
    ) -> Result<(), Error> {
        let broken = match request {
            SessionRequest::Playback { command, reply } => {
                let _turn = self.take_heos_turn().await?;
                answer(reply, send_playback(link, command).await)
            }
            SessionRequest::ReadLibrary { section, reply } => {
                let _turn = self.take_heos_turn().await?;
                answer(reply, link.library_page(section).await)
            }
            SessionRequest::SendLibrary { request, reply } => {
                let result = {
                    let _turn = self.take_turn_after_events(link, followed, updates).await?;
                    link.send_library(&request).await
                };
                let plays = matches!(request, LibraryRequest::Play(_));
                self.answer_library(link, followed, updates, reply, result, plays)
                    .await?
            }
            SessionRequest::Browse { request, reply } => {
                let result = {
                    let _turn = self.take_turn_after_events(link, followed, updates).await?;
                    link.browse_request(&request).await
                };
                let plays = matches!(request, BrowseRequest::Play { .. });
                self.answer_library(link, followed, updates, reply, result, plays)
                    .await?
            }
            SessionRequest::Queue {
                command,
                seen_revision,
                reply,
            } => {
                let result = self
                    .edit_queue(link, followed, updates, &command, seen_revision)
                    .await;
                answer(reply, result)
            }
            SessionRequest::Seek {
                position,
                title_revision,
                reply,
            } => {
                // Given back at once: the jump itself holds up no request of the other services.
                drop(self.take_turn_after_events(link, followed, updates).await?);
                let result = self.seek_in_title(followed, position, title_revision).await;
                if result.is_ok() {
                    let playback = HeosUpdate::Playback(followed.playback.clone());
                    publish(updates, vec![playback]).await;
                }
                // The caller may have stopped waiting.
                let _ = reply.send(result);
                None
            }
            SessionRequest::ExtendQueue { reply } => {
                let result = self.extend_followed_queue(link, followed, updates).await;
                answer(reply, result)
            }
        };
        broken.map_or(Ok(()), Err)
    }

    async fn seek_in_title(
        &self,
        followed: &mut Followed,
        position: Duration,
        title_revision: u64,
    ) -> Result<(), Error> {
        let target = followed.jump_target(position, title_revision)?;
        self.send_seek(target).await?;
        followed.jump(target);
        Ok(())
    }

    /// Playing music fills or replaces the queue, and HEOS announces it as changed even for a
    /// station, so the read of the queue begins before the next request runs.
    async fn answer_library<T>(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
        reply: oneshot::Sender<Result<T, Error>>,
        result: Result<T, Error>,
        plays_music: bool,
    ) -> Result<Option<Error>, Error> {
        let queue_changed = plays_music && result.is_ok();
        let broken = answer(reply, result);
        if queue_changed {
            self.follow_changed_queue(link, followed, updates).await?;
        }
        Ok(broken)
    }

    /// Sends the edit, waits for HEOS to announce the changed queue, then reads it and
    /// publishes it before answering, so the caller's answer names a revision the actor has. While
    /// HEOS takes long for a read, the queue is unknown and the edit refused.
    async fn edit_queue(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
        command: &QueueCommand,
        seen_revision: Option<u64>,
    ) -> Result<u64, Error> {
        self.await_queue_read(link, followed, updates).await?;
        {
            let _turn = self.take_turn_after_events(link, followed, updates).await?;
            // An event that came at the last moment may have started a read.
            if seen_revision.is_some() && followed.queue_read.is_some() {
                return Err(Error::QueueChanged("it is being read".to_owned()));
            }
            require_queue_unchanged(&followed.playback, seen_revision)?;
            link.send_queue(command).await?;
        }
        if !changes_queue(command) {
            return Ok(followed.playback.queue_revision);
        }
        self.follow_changed_queue(link, followed, updates).await?;
        self.await_queue_read(link, followed, updates).await?;
        Ok(followed.playback.queue_revision)
    }

    /// The turn, taken once every event that has arrived is applied: the queue may have changed
    /// while another request held it.
    async fn take_turn_after_events(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
    ) -> Result<MutexGuard<'_, ()>, Error> {
        loop {
            let turn = self.take_heos_turn().await?;
            let arrived = tokio::time::timeout(Duration::ZERO, link.next_event()).await;
            let Ok(event) = arrived else {
                return Ok(turn);
            };
            // Applying an event may read, which takes a turn of its own.
            drop(turn);
            let caused = self.apply_event(link, followed, event?).await?;
            publish(updates, caused).await;
        }
    }

    /// Follows a request that changed the queue: the read begun here is on its way before the
    /// session takes the next request.
    async fn follow_changed_queue(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
    ) -> Result<(), Error> {
        self.await_queue_change(link, followed, updates).await?;
        let caused = self.read_queue_again(link, followed).await?;
        publish(updates, caused).await;
        Ok(())
    }

    /// Waits for the read of the queue on its way, but not once HEOS said that it takes longer:
    /// commands go on beside it.
    async fn await_queue_read(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
    ) -> Result<(), Error> {
        while followed.queue_read.is_some() && !followed.is_queue_read_slow() {
            let event = link.next_event().await?;
            let caused = self.apply_event(link, followed, event).await?;
            publish(updates, caused).await;
        }
        Ok(())
    }

    /// Applies the events that come meanwhile as usual; the queue change itself is left to the
    /// caller's read.
    async fn await_queue_change(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
    ) -> Result<(), Error> {
        let deadline = tokio::time::Instant::now() + QUEUE_EVENT_DEADLINE;
        loop {
            let Ok(event) = tokio::time::timeout_at(deadline, link.next_event()).await else {
                return Ok(());
            };
            let event = event?;
            let announced = matches!(&event, LinkEvent::Told(told)
                if denon_protocol::playback_event(told, followed.player_id)
                    == Some(PlaybackEvent::QueueChanged));
            if announced {
                return Ok(());
            }
            let caused = self.apply_event(link, followed, event).await?;
            publish(updates, caused).await;
        }
    }

    /// Begins to read every page loaded so far again, or does so once the read on its way ended.
    /// After a read HEOS left unanswered this waits, see `QueuePatience`; the queue is stale
    /// until then.
    async fn read_queue_again(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
    ) -> Result<Vec<HeosUpdate>, Error> {
        if let Some(read) = followed.queue_read.as_mut() {
            read.is_outdated = true;
            return Ok(Vec::new());
        }
        followed.queue_due = self.queue_patience().pause_until(Instant::now());
        if followed.queue_due.is_none() {
            let read = followed.whole_queue_read();
            self.begin_queue_read(link, followed, read).await?;
            return Ok(Vec::new());
        }
        if followed.playback.queue_stale {
            return Ok(Vec::new());
        }
        followed.mark_queue_stale();
        Ok(vec![HeosUpdate::Playback(followed.playback.clone())])
    }

    async fn begin_queue_read(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        read: QueueRead,
    ) -> Result<(), Error> {
        // Held for the question only: the answer can take far longer than others may wait.
        let _turn = self.take_heos_turn().await?;
        self.queue_patience().note_asked();
        link.ask_queue_page(read.start).await?;
        followed.queue_read = Some(read);
        followed.queue_due = None;
        Ok(())
    }

    /// What an answer to a read of the queue causes. A read without a queue keeps what is shown,
    /// marked stale.
    async fn take_queue_answer(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        answer: QueueAnswer,
    ) -> Result<Vec<HeosUpdate>, Error> {
        let Some(mut read) = followed.queue_read.take() else {
            return Ok(Vec::new());
        };
        let QueueAnswer::Page(page) = answer else {
            read.is_slow = true;
            followed.queue_read = Some(read);
            followed.mark_queue_stale();
            return Ok(vec![HeosUpdate::Playback(followed.playback.clone())]);
        };
        let is_unanswered = matches!(page, Err(Error::Unconfirmed { .. }));
        if is_unanswered {
            self.queue_patience().note_unanswered(Instant::now());
        } else {
            self.queue_patience().note_answered();
        }
        if read.is_outdated {
            return self.read_queue_again(link, followed).await;
        }
        let page = match page {
            Ok(page) => page,
            Err(error) => {
                tracing::debug!(%error, "HEOS queue not read");
                followed.queue_problem = Some(error);
                // The pages before one refused are still as they were.
                if is_unanswered || !read.appends {
                    followed.mark_queue_stale();
                }
                if is_unanswered {
                    followed.queue_due = self.queue_patience().pause_until(Instant::now());
                }
                return self.queue_updates(link, followed, read.appends).await;
            }
        };
        let Some(loaded) = read.take_page(page) else {
            self.begin_queue_read(link, followed, read).await?;
            return Ok(Vec::new());
        };
        followed.take_queue(loaded, read.appends);
        self.queue_updates(link, followed, read.appends).await
    }

    /// The queue, and after one read from its start now playing, whose qid follows its track.
    async fn queue_updates(
        &self,
        link: &mut HeosLink,
        followed: &Followed,
        appended: bool,
    ) -> Result<Vec<HeosUpdate>, Error> {
        let playback = HeosUpdate::Playback(followed.playback.clone());
        if appended {
            return Ok(vec![playback]);
        }
        let _turn = self.take_heos_turn().await?;
        let media = unless_refused(link.now_playing().await)?;
        let media = media.into_iter().map(HeosUpdate::Media);
        Ok(media.chain([playback]).collect())
    }

    /// Somebody wants it, so it waits for no pause; a read on its way is enough, though.
    /// A stale queue is read again from its start instead: a page appended to it would mix
    /// two orders. So is one read to its end without a usable entry: no page follows it.
    async fn extend_followed_queue(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        updates: &mpsc::Sender<HeosUpdate>,
    ) -> Result<u64, Error> {
        drop(self.take_turn_after_events(link, followed, updates).await?);
        followed.queue_problem = None;
        let is_unusable = followed.playback.queue_stale || lists_only_unusable(&followed.playback);
        if followed.queue_read.is_none() && is_unusable {
            let read = followed.whole_queue_read();
            self.begin_queue_read(link, followed, read).await?;
        } else if followed.queue_read.is_none() && !followed.playback.queue_complete {
            let from = followed.queue_next;
            let next_page = QueueRead::new(from, from + QUEUE_PAGE_SIZE, true);
            self.begin_queue_read(link, followed, next_page).await?;
        }
        self.await_queue_read(link, followed, updates).await?;
        // A stale queue says itself that it was not read.
        match followed.queue_problem.take() {
            Some(error) if !followed.playback.queue_stale => Err(error),
            _ => Ok(followed.playback.queue_revision),
        }
    }

    /// The updates an event of the receiver's player causes; none for others' events.
    async fn apply_event(
        &self,
        link: &mut HeosLink,
        followed: &mut Followed,
        event: LinkEvent,
    ) -> Result<Vec<HeosUpdate>, Error> {
        let told = match event {
            LinkEvent::Told(told) => told,
            LinkEvent::Queue(answer) => {
                return self.take_queue_answer(link, followed, answer).await;
            }
        };
        let Some(event) = denon_protocol::playback_event(&told, followed.player_id) else {
            return Ok(Vec::new());
        };
        let playback = &mut followed.playback;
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
            PlaybackEvent::Progress(progress) => {
                if !followed.take_progress(progress) {
                    return Ok(Vec::new());
                }
            }
            PlaybackEvent::Failed(reason) => return Ok(vec![HeosUpdate::PlaybackFailed(reason)]),
            PlaybackEvent::QueueChanged => return self.read_queue_again(link, followed).await,
            PlaybackEvent::NowPlayingChanged => {
                let media = {
                    let _turn = self.take_heos_turn().await?;
                    unless_refused(link.now_playing().await)?.flatten()
                };
                followed.start_title();
                return Ok(vec![
                    HeosUpdate::Media(media),
                    HeosUpdate::Playback(followed.playback.clone()),
                ]);
            }
        }
        Ok(vec![HeosUpdate::Playback(followed.playback.clone())])
    }
}

impl Auxiliary {
    /// A change event names one half of the mode; with the whole unknown (the first read was
    /// refused) it is read again rather than guessed.
    async fn read_mode(&self, link: &mut HeosLink) -> Result<Option<PlayMode>, Error> {
        let _turn = self.take_heos_turn().await?;
        unless_refused(link.play_mode().await)
    }
}

/// A read HEOS refuses or answers unreadably leaves that part unknown and the rest of the
/// session running; only a broken connection ends it.
fn unless_refused<T>(result: Result<T, Error>) -> Result<Option<T>, Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error @ (Error::HeosConnection(_) | Error::Shutdown)) => Err(error),
        Err(error) => {
            tracing::debug!(%error, "HEOS playback read refused");
            Ok(None)
        }
    }
}
