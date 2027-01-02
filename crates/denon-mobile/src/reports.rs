//! Follows one receiver and hands every change of what the app shows to its listener.

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use denon_core::{ConnectionState, Event, HDMI_PERIODIC, ReceiverHandle, Snapshot};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{broadcast, watch};
use tokio::time::Instant;

use crate::equalizer::EqualizerDesk;
use crate::history::SignalHistory;
use crate::playback_failures::PlaybackFailures;
use crate::progress::ProgressClock;
use crate::session::locked;
use crate::types::ReceiverView;
use crate::view::{Extras, view};

/// Reports closer together than this only cost battery.
const REPORT_INTERVAL: Duration = Duration::from_millis(50);
/// The core ends two marks of its snapshot, `details_expected` and `dirac_slot_awaited`, without an
/// event of their own.
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// Nor does it tell the volume display, model and name it reads before the first round.
const LOOK_AGAIN_WHILE_READ: Duration = Duration::from_millis(250);

/// Told what the app shows. Kotlin implements it.
#[uniffi::export(with_foreign)]
pub trait ReceiverListener: Send + Sync {
    /// The new state, after every change and at most every 50 ms; the last one is never left out.
    /// Called on a thread of the library, one call at a time per `Session::open`. A call that takes
    /// long only delays the next one, which then brings the newest state, and an exception thrown
    /// here is dropped.
    fn changed(&self, view: ReceiverView);
}

/// The newest state not handed over yet; `None` before the first.
pub(crate) type Views = watch::Sender<Option<ReceiverView>>;

/// Calls the listener until the sender of `views` is gone and its last state is handed over.
pub(crate) async fn deliver(
    listener: Arc<dyn ReceiverListener>,
    mut views: watch::Receiver<Option<ReceiverView>>,
) {
    while views.changed().await.is_ok() {
        let Some(view) = views.borrow_and_update().clone() else {
            continue;
        };
        let called_at = Instant::now();
        let listener = Arc::clone(&listener);
        // On a thread of its own: Kotlin may take its time, and an exception there ends this call
        // as a panic.
        let call = tokio::task::spawn_blocking(move || listener.changed(view));
        if let Err(error) = call.await {
            tracing::warn!(%error, "the listener failed");
        }
        tokio::time::sleep_until(called_at + REPORT_INTERVAL).await;
    }
}

/// What a new connection shows until it is up: the values of the one before.
pub(crate) type Held = Arc<Mutex<Option<Snapshot>>>;

/// What the app is to see of `handle` now.
pub(crate) fn shown_snapshot(handle: &ReceiverHandle, held: &Held) -> Snapshot {
    let mut snapshot = handle.snapshot();
    // The core tries from its start on; it says so only once its task runs.
    if snapshot.connection == ConnectionState::Disconnected {
        snapshot.connection = ConnectionState::Connecting;
    }
    let mut held = locked(held);
    let is_up = matches!(
        snapshot.connection,
        ConnectionState::Synchronising | ConnectionState::Online
    );
    if is_up {
        *held = None;
    }
    match &*held {
        Some(before) => Snapshot {
            connection: snapshot.connection,
            ..before.clone()
        },
        None => snapshot,
    }
}

/// When the HDMI values are asked for again. The receiver never tells them by itself, and reads
/// them once when it goes online.
#[derive(Debug, Default)]
struct HdmiRefresh {
    /// The last read or question, `None` while not online.
    last: Option<Instant>,
}

impl HdmiRefresh {
    fn follow(&mut self, is_online: bool, now: Instant) {
        self.last = is_online.then(|| self.last.unwrap_or(now));
    }

    fn next(&self, is_visible: bool) -> Option<Instant> {
        let last = self.last.filter(|_| is_visible)?;
        Some(last + Duration::from_secs_f64(HDMI_PERIODIC))
    }

    fn is_due(&mut self, is_visible: bool, now: Instant) -> bool {
        let is_due = self.next(is_visible).is_some_and(|next| now >= next);
        if is_due {
            self.last = Some(now);
        }
        is_due
    }
}

pub(crate) struct Follower {
    pub session: u64,
    pub handle: ReceiverHandle,
    pub held: Held,
    pub history: Arc<Mutex<SignalHistory>>,
    pub shows_hdmi: watch::Receiver<bool>,
    pub shows_equalizer: watch::Receiver<bool>,
    pub equalizer: Arc<EqualizerDesk>,
    pub playback_failures: PlaybackFailures,
    pub views: Views,
}

impl Follower {
    /// Runs until the receiver's connection is shut down.
    pub async fn run(mut self, mut events: broadcast::Receiver<Event>) {
        let started = Instant::now();
        let mut clock = ProgressClock::default();
        let mut hdmi = HdmiRefresh::default();
        let mut reported = None;
        loop {
            let now = Instant::now();
            let snapshot = shown_snapshot(&self.handle, &self.held);
            let is_online = snapshot.connection == ConnectionState::Online;
            let is_visible = *self.shows_hdmi.borrow_and_update();
            clock.follow(&snapshot.state, now);
            hdmi.follow(is_online, now);
            if hdmi.is_due(is_visible, now) {
                self.refresh_hdmi();
            }
            let shows_equalizer = *self.shows_equalizer.borrow_and_update();
            if let Some(number) = self.equalizer.follow(&snapshot, shows_equalizer) {
                self.read_equalizer(number);
            }
            let history_due = self.observe(&snapshot, now);
            // Without what moves by itself, or every look would be a report.
            let (anchor, jump_count) = clock.anchor();
            let still = (self.view(&snapshot, started, anchor), jump_count);
            if reported.as_ref() != Some(&still) {
                let view = self.view(&snapshot, now, clock.position(now));
                self.views.send_replace(Some(view));
                reported = Some(still);
            }
            let look_again = match snapshot.connection {
                ConnectionState::Online => Some(now + LOOK_AGAIN),
                ConnectionState::Synchronising => Some(now + LOOK_AGAIN_WHILE_READ),
                _ => None,
            };
            let deadlines = [history_due, hdmi.next(is_visible), look_again];
            let next = deadlines.into_iter().flatten().min();
            tokio::select! {
                event = events.recv() => match event {
                    Ok(Event::HdmiRead) => hdmi.last = Some(Instant::now()),
                    Ok(Event::PlaybackFailed { reason }) => {
                        self.playback_failures.tell(self.session, reason);
                    }
                    // The snapshot has it all, also what was missed.
                    Ok(_) | Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => return,
                },
                Ok(()) = self.shows_hdmi.changed() => {}
                Ok(()) = self.shows_equalizer.changed() => {}
                () = self.equalizer.changed.notified() => {}
                () = until(next) => {}
            }
        }
    }

    fn view(&self, snapshot: &Snapshot, now: Instant, position: Option<Duration>) -> ReceiverView {
        let history = locked(&self.history);
        let extras = Extras {
            session: self.session,
            now,
            position,
            history: history.entries(),
            curves: self.equalizer.reading(snapshot),
        };
        view(snapshot, extras)
    }

    fn observe(&self, snapshot: &Snapshot, now: Instant) -> Option<Instant> {
        let mut history = locked(&self.history);
        history.observe(snapshot, now, unix_milliseconds());
        history.next_deadline()
    }

    /// Beside the reports: the answer takes most of a second.
    fn read_equalizer(&self, number: u64) {
        let handle = self.handle.clone();
        let equalizer = Arc::clone(&self.equalizer);
        tokio::spawn(async move { equalizer.read(&handle, number).await });
    }

    /// Beside the reports: the question waits while the core's queue is full.
    fn refresh_hdmi(&self) {
        let handle = self.handle.clone();
        tokio::spawn(async move {
            if let Err(error) = handle.refresh_hdmi_information().await {
                tracing::debug!(%error, "HDMI values not asked for");
            }
        });
    }
}

async fn until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}

/// 0 on a device whose clock stands before 1970.
fn unix_milliseconds() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    let since = since.unwrap_or_default().as_millis();
    u64::try_from(since).unwrap_or(u64::MAX)
}
