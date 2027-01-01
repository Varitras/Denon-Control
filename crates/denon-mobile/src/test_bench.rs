//! An engine against a simulated receiver, on tokio's paused clock.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use denon_core::{SimulatedReceiver, SimulatorProfile};
use tempfile::TempDir;
use tokio::time::Instant;

use crate::network::{Network, SimulatedNetwork};
use crate::reports::ReceiverListener;
use crate::session::{Engine, locked};
use crate::types::{Connection, ReceiverView};

const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(5);
/// By then every read after going online has ended.
const ALL_READ: Duration = Duration::from_secs(20);

pub const LIVING_ROOM: &str = "Living room";
pub const BEDROOM: &str = "Bedroom";

/// Keeps every report with its time.
#[derive(Default)]
pub struct Recorder {
    reports: Mutex<Vec<(Instant, ReceiverView)>>,
}

impl ReceiverListener for Recorder {
    fn changed(&self, view: ReceiverView) {
        locked(&self.reports).push((Instant::now(), view));
    }
}

impl Recorder {
    pub fn reports(&self) -> Vec<(Instant, ReceiverView)> {
        locked(&self.reports).clone()
    }

    pub fn last(&self) -> Option<ReceiverView> {
        locked(&self.reports).last().map(|(_, view)| view.clone())
    }

    pub async fn wait_for(&self, wanted: impl Fn(&ReceiverView) -> bool) -> ReceiverView {
        let deadline = Instant::now() + DEADLINE;
        loop {
            if let Some(view) = self.last().filter(|view| wanted(view)) {
                return view;
            }
            assert!(Instant::now() < deadline, "never told: {:#?}", self.last());
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

pub struct Bench {
    pub receiver: SimulatedReceiver,
    pub engine: Arc<Engine>,
    pub listener: Arc<Recorder>,
    _folder: TempDir,
}

impl Bench {
    /// Two receivers are saved, both the simulated one; none is open.
    pub async fn new(profile: SimulatorProfile) -> Self {
        let receiver = SimulatedReceiver::start(profile).await;
        let folder = tempfile::tempdir().unwrap();
        let entry = |name| format!("[[devices]]\nname = \"{name}\"\nhost = \"127.0.0.1\"\n");
        let text = entry(LIVING_ROOM) + &entry(BEDROOM);
        let network = Network {
            simulated: Some(SimulatedNetwork {
                ports: receiver.device_ports(),
                search_address: receiver.ssdp_address(),
            }),
        };
        let engine = Engine::new(folder.path().to_path_buf(), network);
        std::fs::write(engine.configuration_path(), text).unwrap();
        Self {
            receiver,
            engine: Arc::new(engine),
            listener: Arc::default(),
            _folder: folder,
        }
    }

    pub async fn open(&self, name: &str, listener: &Arc<Recorder>) -> u64 {
        let listener = Arc::clone(listener);
        self.engine.open(name, listener).await.unwrap()
    }

    /// Open, online and everything read.
    pub async fn online(profile: SimulatorProfile) -> Self {
        let bench = Self::new(profile).await;
        bench.open(LIVING_ROOM, &bench.listener).await;
        bench.listener.wait_for(is_online).await;
        tokio::time::sleep(ALL_READ).await;
        bench
    }

    pub fn view(&self) -> ReceiverView {
        self.listener.last().unwrap()
    }

    /// How often `line` was sent.
    pub fn sent(&self, line: &str) -> usize {
        let lines = self.receiver.sent_lines();
        lines.iter().filter(|(_, sent)| sent == line).count()
    }

    /// What was sent after the first `before` lines, apart from the questions.
    pub fn sets_since(&self, before: usize) -> Vec<String> {
        let lines = self.receiver.sent_lines().split_off(before);
        let sets = lines.into_iter().map(|(_, line)| line);
        sets.filter(|line| !line.ends_with('?')).collect()
    }

    /// Until `line` was sent for the time `count`.
    pub async fn wait_for_line(&self, line: &str, count: usize) {
        let deadline = Instant::now() + DEADLINE;
        while self.sent(line) < count {
            assert!(Instant::now() < deadline, "{line} never sent");
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Runs `task` and answers the `line` it sends, for what the simulator leaves unanswered.
    pub async fn answering<T>(&self, line: &str, answer: &str, task: impl Future<Output = T>) -> T {
        let before = self.sent(line);
        let echo = async {
            self.wait_for_line(line, before + 1).await;
            self.receiver.inject_line(answer);
        };
        tokio::join!(task, echo).0
    }
}

pub fn is_online(view: &ReceiverView) -> bool {
    view.connection == Connection::Online
}
