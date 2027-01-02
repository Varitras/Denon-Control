//! The one object the app holds: its runtime, and at most one connected receiver.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use denon_core::files::{CONFIGURATION_FILE, load_configuration};
use denon_core::{ConnectionState, DeviceConfiguration, Snapshot};
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::commands::Tasks;
use crate::devices::DeviceError;
use crate::equalizer::Reading;
use crate::history::SignalHistory;
use crate::network::Network;
use crate::playback_failures::PlaybackFailures;
use crate::reports::{Follower, Held, ReceiverListener, Views, deliver, shown_snapshot};
use crate::view::{Extras, view};

/// Beside the receiver's own work there is little to do; two let one wait without stopping it.
const WORKER_THREADS: usize = 2;
/// How long a connection may take to wind down before the next one starts all the same.
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(2);

/// The app's access to its receivers; one per app is enough.
///
/// Calls can be made from any thread, the main thread included. The `suspend` ones do their work
/// on the library's own threads. Cancelling one ends the waiting only: what it asked for is still
/// done.
#[derive(uniffi::Object)]
pub struct Session {
    pub(crate) engine: Arc<Engine>,
    /// Always there; only `drop` takes it out.
    runtime: Option<Runtime>,
}

#[uniffi::export]
impl Session {
    /// `files_dir` is the app's private folder, where `config.toml` with the receivers lies.
    /// Connects to nothing yet.
    #[uniffi::constructor]
    pub fn new(files_dir: String) -> Arc<Self> {
        Self::with_network(files_dir, Network::default())
    }

    /// Connects to the receiver saved as `device_name` and reports it to `listener` from now on.
    /// An open connection is ended first, then nothing of it is reported any more, apart from a call
    /// already running. Returns the number every report of this connection carries in
    /// `ReceiverView::session`; it is higher than all before. Loud volumes are not allowed after it.
    /// Fails, and leaves the open connection alone, when there is no such receiver.
    pub async fn open(
        &self,
        device_name: String,
        listener: Arc<dyn ReceiverListener>,
    ) -> Result<u64, DeviceError> {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move { engine.open(&device_name, listener).await })
            .await
    }

    /// Ends the connection. The listener gets one last report with `Connection::Disconnected` and
    /// the values known so far, then none any more. Nothing happens without a connection. Not to be
    /// mixed up with Kotlin's own `close()` of the object, after which it cannot be used any more.
    pub async fn disconnect(&self) {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move { engine.close().await }).await;
    }

    /// Ends the connection and connects again at once: for a phone that changed its network, which
    /// the connection itself notices only after half a minute. The session number stays, and until
    /// the receiver answers the reports keep the values known so far. Loud volumes are not allowed
    /// after it. Nothing happens without a connection.
    pub async fn network_changed(&self) {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move { engine.reconnect().await })
            .await;
    }

    /// Whether HDR, colour space, colour depth or colorimetry are on the screen now. The receiver
    /// never tells them by itself, so only then they are read again every 30 seconds. Stays set when
    /// another receiver is opened.
    pub fn show_hdmi_values(&self, visible: bool) {
        self.engine.shows_hdmi.send_replace(visible);
    }

    /// Whether the page with the curves of the graphic EQ is on the screen. They are read once it is,
    /// and again whenever the receiver may have others; `EqualizerView::state` tells how far that is.
    /// Stays set when another receiver is opened.
    pub fn show_equalizer(&self, visible: bool) {
        self.engine.show_equalizer(visible);
    }

    /// Asks for the curves again after `CurvesState::Failed`.
    pub fn read_equalizer_again(&self) {
        if let Some(tasks) = self.engine.tasks() {
            tasks.equalizer.read_again();
        }
    }

    /// Whether the app is on the screen, where settings can be looked at that no card or widget
    /// shows. Without it they are not read when a connection goes online, and as soon as it is
    /// there they are, once per connection; `ReceiverView::everything_read` tells when that is done.
    /// They are wanted at first. Holds for every later connection, too.
    pub fn show_details(&self, visible: bool) {
        self.engine.show_details(visible);
    }

    /// Whether volumes above `quiet_limit` may be set; without it they end in
    /// `CommandOutcome::NeedsLoud`. The app decides when the permission ends; `open`,
    /// `disconnect` and `network_changed` always end it.
    pub fn set_loud_allowed(&self, allowed: bool) {
        self.engine.is_loud_allowed.store(allowed, Ordering::SeqCst);
    }
}

impl Session {
    /// A session whose receivers are all the simulated one.
    #[cfg(feature = "test-support")]
    pub fn with_simulator(
        files_dir: String,
        simulated: crate::network::SimulatedNetwork,
    ) -> Arc<Self> {
        let network = Network {
            simulated: Some(simulated),
        };
        Self::with_network(files_dir, network)
    }

    fn with_network(files_dir: String, network: Network) -> Arc<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(WORKER_THREADS)
            .thread_name("denon-receiver")
            .enable_all()
            .build()
            .expect("the operating system starts a thread");
        Arc::new(Self {
            engine: Arc::new(Engine::new(PathBuf::from(files_dir), network)),
            runtime: Some(runtime),
        })
    }

    /// Runs `work` on the session's own runtime: the caller has none, and may stop waiting.
    pub(crate) async fn on_runtime<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> T {
        let runtime = self.runtime.as_ref().expect("taken out by drop only");
        match runtime.spawn(work).await {
            Ok(result) => result,
            Err(error) => std::panic::resume_unwind(error.into_panic()),
        }
    }
}

impl Drop for Session {
    /// Waits for nothing: the last reference may go on the app's main thread, and a listener may
    /// hang.
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

pub(crate) fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

type History = Arc<Mutex<SignalHistory>>;

/// What the calls work on, apart from the runtime: tasks on it hold this, and none of them may be
/// the last to hold the runtime itself.
pub(crate) struct Engine {
    files_dir: PathBuf,
    /// Held while `config.toml` is read, changed and written again.
    pub files_turn: Mutex<()>,
    pub network: Network,
    /// Held while a connection begins or ends, so that two calls cannot leave two connections.
    lifecycle: tokio::sync::Mutex<()>,
    active: Mutex<Option<Active>>,
    last_session: AtomicU64,
    /// By receiver name, so that going back to a receiver still shows its changes.
    pub histories: Mutex<HashMap<String, History>>,
    pub is_loud_allowed: AtomicBool,
    shows_hdmi: watch::Sender<bool>,
    shows_equalizer: watch::Sender<bool>,
    pub playback_failures: PlaybackFailures,
    /// Held while it is passed on, or an older wish could arrive after a newer one.
    shows_details: Mutex<bool>,
}

/// The open connection.
struct Active {
    session: u64,
    device: DeviceConfiguration,
    tasks: Arc<Tasks>,
    held: Held,
    history: History,
    views: Views,
    follower: JoinHandle<()>,
    delivery: JoinHandle<()>,
}

impl Active {
    async fn shut_down(&mut self) {
        self.tasks.discard_volumes();
        self.follower.abort();
        // Its last report must not come after what the caller reports next.
        let _ = (&mut self.follower).await;
        let shutdown = self.tasks.handle.clone().shutdown();
        if tokio::time::timeout(SHUTDOWN_DEADLINE, shutdown)
            .await
            .is_err()
        {
            tracing::warn!("the connection did not end in time; leaving it behind");
        }
    }
}

impl Engine {
    pub fn new(files_dir: PathBuf, network: Network) -> Self {
        Self {
            files_dir,
            files_turn: Mutex::new(()),
            network,
            lifecycle: tokio::sync::Mutex::new(()),
            active: Mutex::new(None),
            last_session: AtomicU64::new(0),
            histories: Mutex::new(HashMap::new()),
            is_loud_allowed: AtomicBool::new(false),
            shows_hdmi: watch::Sender::new(false),
            shows_equalizer: watch::Sender::new(false),
            playback_failures: PlaybackFailures::default(),
            shows_details: Mutex::new(true),
        }
    }

    pub fn configuration_path(&self) -> PathBuf {
        self.files_dir.join(CONFIGURATION_FILE)
    }

    /// The tasks of the open connection.
    pub fn tasks(&self) -> Option<Arc<Tasks>> {
        let active = locked(&self.active);
        active.as_ref().map(|active| Arc::clone(&active.tasks))
    }

    pub fn show_equalizer(&self, visible: bool) {
        self.shows_equalizer.send_replace(visible);
    }

    pub fn show_details(&self, visible: bool) {
        let mut shows_details = locked(&self.shows_details);
        *shows_details = visible;
        if let Some(tasks) = self.tasks() {
            tasks.handle.want_details(visible);
        }
    }

    /// For a connection that has just begun.
    fn pass_on_details_wish(&self) {
        let shows_details = locked(&self.shows_details);
        if let Some(tasks) = self.tasks() {
            tasks.handle.want_details(*shows_details);
        }
    }

    pub fn is_open(&self, device_name: &str) -> bool {
        let active = locked(&self.active);
        let active = active.as_ref();
        active.is_some_and(|active| active.device.name.eq_ignore_ascii_case(device_name))
    }

    /// Lets the changes of a renamed receiver and its open connection follow the new name.
    pub fn move_name(&self, name: &str, new_name: &str) {
        let mut histories = locked(&self.histories);
        if let Some(history) = histories.remove(name) {
            histories.insert(new_name.to_owned(), history);
        }
        let mut active = locked(&self.active);
        let renamed = active.as_mut().filter(|active| active.device.name == name);
        if let Some(active) = renamed {
            new_name.clone_into(&mut active.device.name);
        }
    }

    pub async fn open(
        &self,
        device_name: &str,
        listener: Arc<dyn ReceiverListener>,
    ) -> Result<u64, DeviceError> {
        let _turn = self.lifecycle.lock().await;
        let device = self.device(device_name)?;
        let before = locked(&self.active).take();
        if let Some(mut before) = before {
            before.delivery.abort();
            before.shut_down().await;
        }
        let session = self.last_session.fetch_add(1, Ordering::SeqCst) + 1;
        let views = Views::new(None);
        let delivery = tokio::spawn(deliver(listener, views.subscribe()));
        let history = Arc::clone(
            locked(&self.histories)
                .entry(device.name.clone())
                .or_default(),
        );
        self.start(session, device, Held::default(), history, views, delivery);
        Ok(session)
    }

    fn device(&self, name: &str) -> Result<DeviceConfiguration, DeviceError> {
        let configuration = load_configuration(&self.configuration_path())?;
        let mut devices = configuration.devices.into_iter();
        devices
            .find(|device| device.name.eq_ignore_ascii_case(name))
            .ok_or(DeviceError::NoSuchDevice)
    }

    fn start(
        &self,
        session: u64,
        device: DeviceConfiguration,
        held: Held,
        history: History,
        views: Views,
        delivery: JoinHandle<()>,
    ) {
        self.is_loud_allowed.store(false, Ordering::SeqCst);
        let handle = self.network.connect(device.clone());
        let events = handle.subscribe();
        let tasks = Arc::new(Tasks::new(handle.clone()));
        let follower = Follower {
            session,
            handle,
            held: Arc::clone(&held),
            history: Arc::clone(&history),
            shows_hdmi: self.shows_hdmi.subscribe(),
            shows_equalizer: self.shows_equalizer.subscribe(),
            equalizer: Arc::clone(&tasks.equalizer),
            playback_failures: self.playback_failures.clone(),
            views: views.clone(),
        };
        *locked(&self.active) = Some(Active {
            session,
            device,
            tasks,
            held,
            history,
            views,
            follower: tokio::spawn(follower.run(events)),
            delivery,
        });
        self.pass_on_details_wish();
    }

    pub async fn close(&self) {
        let _turn = self.lifecycle.lock().await;
        self.is_loud_allowed.store(false, Ordering::SeqCst);
        let Some(mut active) = locked(&self.active).take() else {
            return;
        };
        let last = shown_snapshot(&active.tasks.handle, &active.held);
        active.shut_down().await;
        let last = Snapshot {
            connection: ConnectionState::Disconnected,
            ..last
        };
        let reported = active.views.borrow().clone();
        let playing = reported.and_then(|reported| reported.playing);
        let position = playing.and_then(|playing| playing.position_ms);
        let extras = Extras {
            session: active.session,
            now: Instant::now(),
            position: position.map(Duration::from_millis),
            history: locked(&active.history).entries(),
            curves: Reading::default(),
        };
        // The delivery hands this over and then ends, because the last sender goes with `active`.
        active.views.send_replace(Some(view(&last, extras)));
    }

    async fn reconnect(&self) {
        let _turn = self.lifecycle.lock().await;
        let Some(mut active) = locked(&self.active).take() else {
            return;
        };
        let last = shown_snapshot(&active.tasks.handle, &active.held);
        active.shut_down().await;
        self.start(
            active.session,
            active.device,
            Arc::new(Mutex::new(Some(last))),
            active.history,
            active.views,
            active.delivery,
        );
    }
}

#[cfg(test)]
mod tests;
