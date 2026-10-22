//! The whole window: startup problems and a running window against the simulator. The bridge
//! thread runs on the real clock, so the running tests step frames until a condition holds,
//! with a bounded wait between steps that ends early when the bridge wakes the window.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use denon_core::files::CONFIGURATION_EXAMPLE;
use denon_core::{Configuration, DeviceConfiguration, SimulatedReceiver, SimulatorProfile};
use denon_desktop::DenonApp;
use denon_desktop::bridge::Bridge;
use denon_desktop::settings::{DesktopState, save_state};
use denon_desktop::text::{Language, Text, tr};
use denon_desktop::ui::testing;
use eframe::egui::Vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tokio::sync::mpsc;

const DEVICE: &str = "Living room";
const WINDOW: Vec2 = Vec2::new(1400.0, 900.0);
/// Enough for fonts, theme and the first sizing passes.
const SETTLE_FRAMES: usize = 6;
/// Generous: the first synchronisation of a simulated receiver takes a few seconds.
const WAIT_DEADLINE: Duration = Duration::from_secs(30);
const WAIT_SLICE: Duration = Duration::from_millis(50);
/// `MV45` is -35 dB.
const INJECTED_VOLUME_LINE: &str = "MV45";
const INJECTED_VOLUME_TEXT: &str = "-35.0 dB";

fn english(text: Text) -> &'static str {
    tr(Language::English, text)
}

fn german(text: Text) -> &'static str {
    tr(Language::German, text)
}

fn harness(app: DenonApp) -> Harness<'static, DenonApp> {
    Harness::builder().with_size(WINDOW).build_ui_state(
        |ui, app: &mut DenonApp| {
            if !testing::ready(ui) {
                return;
            }
            app.update_state(ui.ctx());
            app.draw(ui);
        },
        app,
    )
}

fn problem_harness(folder: &Path) -> Harness<'static, DenonApp> {
    let mut harness = harness(DenonApp::start(Ok(folder.to_path_buf()), || {}));
    harness.run_steps(SETTLE_FRAMES);
    harness
}

fn assert_message_window(harness: &Harness<'_, DenonApp>, headline: Text, path: &Path) {
    harness.get_by_label(german(headline));
    harness.get_by_label(english(headline));
    harness.get_by_label_contains(&path.display().to_string());
    harness.get_by_label_contains("[[devices]]");
}

#[test]
fn missing_configuration_shows_message_window() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let harness = problem_harness(folder.path());

    let path = folder.path().join("config.toml");
    assert_message_window(&harness, Text::ConfigurationMissing, &path);
}

#[test]
fn unreadable_configuration_shows_message_window() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let path = folder.path().join("config.toml");
    std::fs::create_dir(&path).expect("a folder where the file should be");
    let harness = problem_harness(folder.path());

    assert_message_window(&harness, Text::ConfigurationUnreadable, &path);
}

#[test]
fn invalid_configuration_shows_message_window_with_the_reason() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let path = folder.path().join("config.toml");
    let duplicates = CONFIGURATION_EXAMPLE.replace("Bedroom", "Living room");
    std::fs::write(&path, duplicates).expect("write");
    let harness = problem_harness(folder.path());

    assert_message_window(&harness, Text::ConfigurationInvalid, &path);
    harness.get_by_label_contains("is used twice");
}

#[test]
fn unknown_program_folder_shows_message_window() {
    let error = std::io::Error::other("no folder");
    let mut harness = harness(DenonApp::start(Err(error), || {}));
    harness.run_steps(SETTLE_FRAMES);

    harness.get_by_label(german(Text::ProgramFolderUnknown));
    harness.get_by_label(english(Text::ProgramFolderUnknown));
}

struct Running {
    simulator: SimulatedReceiver,
    harness: Harness<'static, DenonApp>,
    wakes: mpsc::UnboundedReceiver<()>,
    _folder: tempfile::TempDir,
}

impl Running {
    async fn start() -> Self {
        let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            language: Some(Language::English),
        };
        save_state(folder.path(), &state).expect("state");
        let configuration = Configuration {
            devices: vec![DeviceConfiguration {
                name: DEVICE.to_owned(),
                host: simulator.telnet_address().ip().to_string(),
                web_control_url: None,
            }],
        };
        let ports = BTreeMap::from([(DEVICE.to_owned(), simulator.device_ports())]);
        let (wake_sender, wakes) = mpsc::unbounded_channel();
        let bridge = Bridge::start_with_ports(configuration, ports, move || {
            let _ = wake_sender.send(());
        });
        let app = DenonApp::with_bridge(folder.path().to_path_buf(), &[DEVICE.to_owned()], bridge);
        Self {
            simulator,
            harness: harness(app),
            wakes,
            _folder: folder,
        }
    }

    async fn online() -> Self {
        let mut running = Self::start().await;
        running.step_until(is_online).await;
        running
    }

    /// Steps frames until `done` holds, waiting for the bridge in between.
    async fn step_until(&mut self, done: impl Fn(&Harness<'_, DenonApp>) -> bool) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        loop {
            self.harness.step();
            if done(&self.harness) {
                return;
            }
            assert!(Instant::now() < deadline, "the condition never held");
            let _ = tokio::time::timeout(WAIT_SLICE, self.wakes.recv()).await;
        }
    }
}

fn is_online(harness: &Harness<'_, DenonApp>) -> bool {
    harness
        .query_by_label_contains(english(Text::StatusOnline))
        .is_some()
}

#[tokio::test]
async fn app_drains_bridge_messages_into_model() {
    let mut running = Running::online().await;
    assert!(
        running
            .harness
            .query_by_label_contains(INJECTED_VOLUME_TEXT)
            .is_none()
    );

    running.simulator.inject_line(INJECTED_VOLUME_LINE);
    running
        .step_until(|harness| {
            harness
                .query_by_label_contains(INJECTED_VOLUME_TEXT)
                .is_some()
        })
        .await;
}

#[tokio::test]
async fn no_repaint_requested_when_idle() {
    let mut running = Running::online().await;
    running.harness.run_steps(SETTLE_FRAMES * 2);
    let requests = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&requests);
    running
        .harness
        .ctx
        .set_repaint_observer(move |info| recorder.lock().expect("lock").push(info.delay));

    running.harness.run_steps(SETTLE_FRAMES);

    let requests = requests.lock().expect("lock");
    assert!(requests.is_empty(), "{requests:?}");
}
