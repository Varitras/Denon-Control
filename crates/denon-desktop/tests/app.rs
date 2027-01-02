//! The whole window: startup problems and a running window against the simulator. The bridge
//! thread runs on the real clock, so the running tests step frames until a condition holds,
//! with a bounded wait between steps that ends early when the bridge wakes the window. The
//! runtime has worker threads so the simulator keeps reading while a frame is drawn: on one
//! thread it stamped piled-up commands as simultaneous and dropped them.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use denon_core::files::{
    CONFIGURATION_EXAMPLE, CONFIGURATION_FILE, HostAddresses, load_configuration,
};
use denon_core::{
    Configuration, DeviceConfiguration, DevicePorts, FoundReceiver, OverviewArea,
    SimulatedReceiver, SimulatorProfile, confirm_receiver_with, discover_receivers_with,
};
use denon_desktop::DenonApp;
use denon_desktop::app::search::{BoxFuture, Discoverer, Services};
use denon_desktop::bridge::{Bridge, SHUTDOWN_DEADLINE};
use denon_desktop::settings::{
    DesktopState, STATE_FILE, load_cable_tests, load_state, store_changes,
};
use denon_desktop::text::{Language, Text, tr};
use denon_desktop::ui::testing;
use eframe::egui::accesskit::Toggled;
use eframe::egui::{Key, Modifiers, Role, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use tokio::io::AsyncWriteExt;
use tokio::net::UdpSocket;
use tokio::sync::{Notify, mpsc};

const DEVICE: &str = "Living room";
const WINDOW: Vec2 = Vec2::new(1400.0, 900.0);
/// Enough for fonts, theme and the first sizing passes.
const SETTLE_FRAMES: usize = 6;
/// The speaker setup window took twelve frames to its full height.
const FRAMES_TO_GROW: usize = 120;
/// Generous: the first synchronisation of a simulated receiver takes a few seconds.
const WAIT_DEADLINE: Duration = Duration::from_secs(30);
const WAIT_SLICE: Duration = Duration::from_millis(50);
/// No bridge wake for this long counts as idle; the liveness probe comes only after 30 s of
/// silence.
const QUIET: Duration = Duration::from_secs(1);
/// `MV45` is -35 dB.
const INJECTED_VOLUME_LINE: &str = "MV45";
const INJECTED_VOLUME_TEXT: &str = "-35.0";
/// `MV80` is 0 dB, the loudest the main zone may go without "Allow loud".
const ZERO_DECIBEL_LINE: &str = "MV80";
/// A step goes out as a relative command, not as the value it would reach (the
/// test once looked for `MV805`, which a step never sends).
const STEP_UP_LINE: &str = "MVUP";
const STEP_UP_LABEL: &str = "Main zone: louder";
const MUTE_LABEL: &str = "Main zone: Mute";
/// Positions computed from the same row agree to within this.
const SAME_LINE: f32 = 1.0;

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
    let state = DesktopState {
        language: Some(Language::English),
        receiver_names: None,
        dashboard_tab: None,
        start_tab: Default::default(),
        appearance: Default::default(),
        customisations: Default::default(),
        window: None,
    };
    store_changes(folder, &DesktopState::default(), &state).expect("state");
    let mut harness = harness(DenonApp::start(Ok(folder.to_path_buf()), || {}));
    harness.run_steps(SETTLE_FRAMES);
    harness
}

/// Nothing on screen may point at the file or show its format.
fn assert_no_file_texts(harness: &Harness<'_, DenonApp>) {
    for forbidden in ["config.toml", "[[devices]]"] {
        let found = harness.query_all_by_label_contains(forbidden).count();
        assert_eq!(found, 0, "{forbidden} is on screen");
    }
}

/// The plain message: no path, no reason, one way out.
fn assert_settings_message(harness: &Harness<'_, DenonApp>) {
    harness.get_by_label(english(Text::SettingsUnreadable));
    harness.get_by_role_and_label(Role::Button, english(Text::SetUpAgain));
    assert_no_file_texts(harness);
    assert_eq!(harness.query_all_by_label_contains("twice").count(), 0);
}

#[test]
fn an_invalid_configuration_shows_a_plain_message() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let path = folder.path().join("config.toml");
    let duplicates = CONFIGURATION_EXAMPLE.replace("Bedroom", "Living room");
    std::fs::write(&path, duplicates).expect("write");
    let harness = problem_harness(folder.path());

    assert_settings_message(&harness);
}

/// Ctrl + Plus on a screen before the dashboard stays within the app's zoom range.
#[test]
fn keyboard_zoom_on_the_problem_screen_stays_in_range() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(folder.path().join("config.toml"), "not toml [").expect("write");
    let mut harness = problem_harness(folder.path());
    for _ in 0..8 {
        harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::Plus);
        harness.run_steps(SETTLE_FRAMES);
    }
    assert!(
        harness.ctx.zoom_factor() <= 1.5 + 0.001,
        "{}",
        harness.ctx.zoom_factor()
    );
}

#[test]
fn an_unreadable_configuration_shows_a_plain_message() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let path = folder.path().join("config.toml");
    std::fs::create_dir(&path).expect("a folder where the file should be");
    let harness = problem_harness(folder.path());

    assert_settings_message(&harness);
}

#[test]
fn unknown_program_folder_shows_message_window() {
    let error = std::io::Error::other("no folder");
    let mut harness = harness(DenonApp::start(Err(error), || {}));
    harness.run_steps(SETTLE_FRAMES);

    let message = harness
        .query_by_label(german(Text::ProgramFolderUnknown))
        .or_else(|| harness.query_by_label(english(Text::ProgramFolderUnknown)));
    assert!(message.is_some());
    assert!(harness.query_by_label(english(Text::SetUpAgain)).is_none());
    assert!(harness.query_by_label(german(Text::SetUpAgain)).is_none());
}

/// An empty folder path names the folder the app was started in, where a settings file of
/// anyone's could lie.
#[test]
fn without_a_program_folder_no_settings_are_stored_where_the_app_was_started() {
    let stray = Path::new(STATE_FILE);
    assert!(!stray.exists());
    let error = std::io::Error::other("no folder");
    let mut harness = harness(DenonApp::start(Err(error), || {}));
    harness.run_steps(SETTLE_FRAMES);
    harness.key_press_modifiers(eframe::egui::Modifiers::COMMAND, eframe::egui::Key::Plus);
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.ctx.zoom_factor() > 1.0, "the zoom did not change");
    let stored = std::fs::remove_file(stray).is_ok();
    assert!(!stored);
}

struct Running {
    simulator: SimulatedReceiver,
    harness: Harness<'static, DenonApp>,
    wakes: mpsc::UnboundedReceiver<()>,
    folder: tempfile::TempDir,
}

impl Running {
    async fn start() -> Self {
        let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            language: Some(Language::English),
            receiver_names: None,
            dashboard_tab: None,
            start_tab: Default::default(),
            appearance: Default::default(),
            customisations: Default::default(),
            window: None,
        };
        store_changes(folder.path(), &DesktopState::default(), &state).expect("state");
        Self::start_in(folder, simulator)
    }

    /// The app in a folder it may have run in before.
    fn start_in(folder: tempfile::TempDir, simulator: SimulatedReceiver) -> Self {
        let configuration = Configuration {
            devices: vec![DeviceConfiguration {
                name: DEVICE.to_owned(),
                host: simulator.telnet_address().ip().to_string(),
                mac: None,
                web_control_url: None,
            }],
        };
        let ports = BTreeMap::from([(DEVICE.to_owned(), simulator.device_ports())]);
        let (wake_sender, wakes) = mpsc::unbounded_channel();
        let bridge = Bridge::start_with_ports(configuration.clone(), ports, move || {
            let _ = wake_sender.send(());
        });
        let services = simulator_services(simulator.ssdp_address(), simulator.device_ports());
        let app =
            DenonApp::with_bridge(folder.path().to_path_buf(), configuration, bridge, services);
        Self {
            simulator,
            harness: harness(app),
            wakes,
            folder,
        }
    }

    async fn online() -> Self {
        let mut running = Self::start().await;
        running.step_until(is_online).await;
        running
    }

    /// Steps frames until the bridge has been silent for `QUIET`: the reads after going online
    /// end at a pace that depends on the machine's load, not after a number of frames.
    async fn step_until_quiet(&mut self) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        loop {
            self.harness.step();
            if tokio::time::timeout(QUIET, self.wakes.recv())
                .await
                .is_err()
            {
                return;
            }
            assert!(Instant::now() < deadline, "the bridge never went quiet");
        }
    }

    /// Steps frames until `label` stands still: a window that got more content grows a little with
    /// every frame, and a click in between lands beside its row.
    fn step_until_still(&mut self, label: &str) {
        let place = |harness: &Harness<'_, DenonApp>| harness.get_by_label(label).rect();
        let mut last = place(&self.harness);
        let mut frames_still = 0;
        for _ in 0..FRAMES_TO_GROW {
            self.harness.step();
            let now = place(&self.harness);
            frames_still = if now == last { frames_still + 1 } else { 0 };
            if frames_still == SETTLE_FRAMES {
                return;
            }
            last = now;
        }
        panic!("{label} never stood still");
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

/// How many devices show "Online" in the tabs.
fn online_devices(harness: &Harness<'_, DenonApp>) -> usize {
    harness
        .query_all_by_label_contains(english(Text::StatusOnline))
        .count()
}

fn is_online(harness: &Harness<'_, DenonApp>) -> bool {
    harness
        .query_by_label_contains(english(Text::StatusOnline))
        .is_some()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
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

/// The receiver tells by itself that a layout change put the filters at risk: without a new
/// export they are gone once it loses power (measured on the X3800H).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_layout_change_warns_about_the_dirac_filters() {
    const WARNING: &str = "The speaker layout was changed. If the receiver loses power now, the \
        Dirac filters can be lost. Export them from Dirac Live again.";
    let warns = |harness: &Harness<'_, DenonApp>| harness.query_by_label(WARNING).is_some();
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    assert!(!warns(&running.harness));
    running.simulator.inject_line("SSPRSPR1 NON");
    running.step_until(warns).await;
    running.simulator.inject_line("SSPRSPR1 USE");
    running.step_until(|harness| !warns(harness)).await;
}

/// No recording shows the receiver telling by itself that the filters were exported again, so
/// the Dirac details ask. The simulated one answers as after an export.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn opening_the_dirac_details_asks_again_whether_the_filters_are_at_risk() {
    let warning = english(Text::DiracFiltersAtRisk);
    let warns =
        |harness: &Harness<'_, DenonApp>| harness.query_all_by_label(warning).next().is_some();
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    running.simulator.inject_line("SSPRSPR1 NON");
    running.step_until(warns).await;
    let details = english(Text::DiracDetails);
    running.harness.get_by_label(details).click();
    running.step_until(|harness| !warns(harness)).await;
}

/// Each frame moves the window's clock on by a fixed time, so the 30 s pass within a few seconds.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_shown_value_changed_in_the_receivers_menu_is_read_again() {
    let label = english(Text::ScreenSaver);
    let screen_saver = |harness: &Harness<'_, DenonApp>| {
        let rows = harness.get_all_by_role(Role::ComboBox);
        rows.map(|node| node.accesskit_node())
            .find(|node| node.label().is_some_and(|text| text == label))
            .and_then(|node| node.value())
    };
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    running
        .harness
        .get_by_label(english(Text::TabDevice))
        .click();
    running
        .step_until(|harness| screen_saver(harness).is_some())
        .await;
    let (token, changed) = match screen_saver(&running.harness).as_deref() {
        Some("On") => ("OFF", "Off"),
        _ => ("ON", "On"),
    };
    running.simulator.change_in_setup_menu("SSOSDSCR", token);
    running
        .step_until(|harness| screen_saver(harness).as_deref() == Some(changed))
        .await;
}

/// Picks `choice` in the drop-down `label` of the shown tab and waits until the receiver confirmed
/// it.
async fn pick(running: &mut Running, label: Text, choice: &str) {
    let combo = |harness: &Harness<'_, DenonApp>| {
        let combo = harness.get_by_role_and_label(Role::ComboBox, english(label));
        let value = combo.accesskit_node().value();
        (combo.rect(), value)
    };
    let (place, _) = combo(&running.harness);
    running
        .harness
        .get_by_role_and_label(Role::ComboBox, english(label))
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    running
        .harness
        .get_all_by_label(choice)
        .find(|node| {
            let center = node.rect().center();
            center.y > place.bottom() && place.x_range().contains(center.x)
        })
        .expect("the choice")
        .click();
    running
        .step_until(|harness| combo(harness).1.as_deref() == Some(choice))
        .await;
}

/// Ctrl+Z held down: the second undo read its value while the first was still on its way, and the
/// end of the first left it on "Reading…".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_z_pressed_on_takes_back_several_setup_values() {
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    let device_tab = english(Text::TabDevice);
    running.harness.get_by_label(device_tab).click();
    running.harness.run_steps(SETTLE_FRAMES);
    for (label, choice) in [
        (Text::ScreenSaver, "On"),
        (Text::MenuLanguage, "English"),
        (Text::OnScreenInformation, "Off"),
    ] {
        pick(&mut running, label, choice).await;
    }
    running.step_until_quiet().await;

    let before = running.simulator.sent_lines().len();
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let lines = lines_since(&running.simulator, before);
        let backs = ["SSOSDSCR OFF", "SSLAN DEU", "SSOSDTXT ON"];
        if backs.iter().all(|back| has_line(&lines, back)) {
            return;
        }
        assert!(Instant::now() < deadline, "only {lines:?}");
        running
            .harness
            .key_press_modifiers(Modifiers::COMMAND, Key::Z);
        running.harness.step();
        let _ = tokio::time::timeout(WAIT_SLICE, running.wakes.recv()).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_repaint_requested_when_idle() {
    let mut running = Running::online().await;
    // A fixed number of frames does not outlast the reads after going online, whose answers
    // rightly ask for a repaint; wait until the bridge is quiet.
    running.step_until_quiet().await;
    running.harness.run_steps(SETTLE_FRAMES);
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_volume_step_past_zero_needs_allow_loud() {
    let mut running = Running::online().await;
    running.simulator.inject_line(INJECTED_VOLUME_LINE);
    running
        .step_until(|harness| {
            harness
                .query_by_label_contains(INJECTED_VOLUME_TEXT)
                .is_some()
        })
        .await;
    running.simulator.inject_line(ZERO_DECIBEL_LINE);
    running
        .step_until(|harness| {
            harness
                .query_by_label_contains(INJECTED_VOLUME_TEXT)
                .is_none()
        })
        .await;

    let step_up = running
        .harness
        .get_all_by_label(STEP_UP_LABEL)
        .next()
        .expect("the main zone's volume step");
    step_up.click();
    running.harness.run_steps(SETTLE_FRAMES);

    running
        .harness
        .get_by_label(english(Text::NoticeAboveQuiet));
    // Long enough for a step the model wrongly let through to reach the simulator.
    tokio::time::sleep(QUIET).await;
    let sent = running.simulator.sent_lines();
    assert!(
        !sent.iter().any(|(_, line)| line == STEP_UP_LINE),
        "{sent:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn closing_the_app_disconnects_from_the_receiver() {
    let mut running = Running::online().await;

    running.harness.state_mut().close();

    let disconnected = running.simulator.wait_for_telnet_clients_exactly(0);
    let finished = tokio::time::timeout(SHUTDOWN_DEADLINE, disconnected).await;
    assert!(finished.is_ok(), "the receiver still has a client");
}

#[test]
fn a_bridge_without_all_devices_shows_a_plain_message() {
    let folder = tempfile::tempdir().expect("temporary folder");
    let state = DesktopState {
        language: Some(Language::English),
        receiver_names: None,
        dashboard_tab: None,
        start_tab: Default::default(),
        appearance: Default::default(),
        customisations: Default::default(),
        window: None,
    };
    store_changes(folder.path(), &DesktopState::default(), &state).expect("state");
    let bridge = Bridge::start(Configuration { devices: vec![] }, || {});
    let services = Services::network(|| {});
    let configured = Configuration {
        devices: vec![DeviceConfiguration {
            name: DEVICE.to_owned(),
            host: SIMULATED_RECEIVER_HOST.to_owned(),
            mac: None,
            web_control_url: None,
        }],
    };
    let app = DenonApp::with_bridge(folder.path().to_path_buf(), configured, bridge, services);
    let mut harness = harness(app);
    harness.run_steps(SETTLE_FRAMES);

    assert_settings_message(&harness);
    assert_eq!(harness.query_all_by_label_contains(DEVICE).count(), 0);
}

/// Short: the simulator answers at once, a silent target must not slow the tests down.
const SEARCH_WAIT: Duration = Duration::from_millis(300);
const SIMULATED_RECEIVER_NAME: &str = "PLAYER_NAME_1";
const SIMULATED_RECEIVER_HOST: &str = "127.0.0.1";

/// Searches the simulator instead of the network.
struct SimulatorDiscoverer {
    target: SocketAddr,
    ports: DevicePorts,
    /// Holds the search until released, so a test can see the searching screen: the search
    /// itself ends after `SEARCH_WAIT`, sooner than six frames under a loaded test run.
    hold: Option<Arc<Notify>>,
}

impl Discoverer for SimulatorDiscoverer {
    fn search(&self) -> BoxFuture<'_, Vec<FoundReceiver>> {
        Box::pin(async move {
            if let Some(hold) = &self.hold {
                hold.notified().await;
            }
            discover_receivers_with(self.target, self.ports, SEARCH_WAIT).await
        })
    }

    fn confirm(&self, host: String) -> BoxFuture<'_, Option<FoundReceiver>> {
        Box::pin(async move { confirm_receiver_with(&host, self.ports).await })
    }

    /// Resolves no name, so `ALIAS_HOST` stays another host than the one the search finds.
    fn resolve(&self, _configuration: Configuration) -> BoxFuture<'_, HostAddresses> {
        Box::pin(async { HostAddresses::default() })
    }
}

/// Searches and connects to the simulator, whatever the configuration says about hosts.
fn simulator_services(target: SocketAddr, ports: DevicePorts) -> Services {
    simulator_services_by_name(target, ports, BTreeMap::new())
}

/// Like `simulator_services`; a device named in `receivers` connects to the ports given there.
fn simulator_services_by_name(
    target: SocketAddr,
    ports: DevicePorts,
    receivers: BTreeMap<String, DevicePorts>,
) -> Services {
    Services {
        discoverer: Arc::new(SimulatorDiscoverer {
            target,
            ports,
            hold: None,
        }),
        launcher: Box::new(move |configuration| {
            let by_name = configuration
                .devices
                .iter()
                .map(|device| {
                    let device_ports = receivers.get(&device.name).copied().unwrap_or(ports);
                    (device.name.clone(), device_ports)
                })
                .collect();
            Bridge::start_with_ports(configuration, by_name, || {})
        }),
    }
}

struct Searching {
    harness: Harness<'static, DenonApp>,
    folder: tempfile::TempDir,
    /// Keeps the simulator and the silent search target alive.
    _simulator: SimulatedReceiver,
    _silent: UdpSocket,
}

impl Searching {
    /// `answers`: whether the search reaches the simulator or a socket that never answers.
    async fn start(answers: bool) -> Self {
        Self::start_with_file(answers, None).await
    }

    /// Like `start`; the first search waits until the returned gate is notified.
    async fn start_held(answers: bool) -> (Self, Arc<Notify>) {
        let hold = Arc::new(Notify::new());
        let searching = Self::start_holding(answers, None, Some(Arc::clone(&hold))).await;
        (searching, hold)
    }

    /// `file`: the content of a `config.toml` that exists before the app starts.
    async fn start_with_file(answers: bool, file: Option<&str>) -> Self {
        Self::start_holding(answers, file, None).await
    }

    async fn start_holding(answers: bool, file: Option<&str>, hold: Option<Arc<Notify>>) -> Self {
        let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let silent = UdpSocket::bind("127.0.0.1:0").await.expect("silent socket");
        let target = if answers {
            simulator.ssdp_address()
        } else {
            silent.local_addr().expect("silent address")
        };
        let ports = simulator.device_ports();
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            language: Some(Language::English),
            receiver_names: None,
            dashboard_tab: None,
            start_tab: Default::default(),
            appearance: Default::default(),
            customisations: Default::default(),
            window: None,
        };
        store_changes(folder.path(), &DesktopState::default(), &state).expect("state");
        if let Some(file) = file {
            std::fs::write(folder.path().join(CONFIGURATION_FILE), file).expect("write");
        }
        let mut services = simulator_services(target, ports);
        if hold.is_some() {
            services.discoverer = Arc::new(SimulatorDiscoverer {
                target,
                ports,
                hold,
            });
        }
        let app = DenonApp::start_with(folder.path().to_path_buf(), services);
        let mut harness = harness(app);
        harness.run_steps(SETTLE_FRAMES);
        Self {
            harness,
            folder,
            _simulator: simulator,
            _silent: silent,
        }
    }

    fn click(&mut self, text: Text) {
        self.harness.get_by_label(english(text)).click();
        self.harness.run_steps(SETTLE_FRAMES);
    }

    fn configuration_path(&self) -> std::path::PathBuf {
        self.folder.path().join(CONFIGURATION_FILE)
    }

    /// Steps frames until `done` holds; the background thread needs real time.
    async fn step_until(&mut self, done: impl Fn(&Harness<'_, DenonApp>) -> bool) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        loop {
            self.harness.step();
            if done(&self.harness) {
                return;
            }
            assert!(Instant::now() < deadline, "the condition never held");
            tokio::time::sleep(WAIT_SLICE).await;
        }
    }

    /// The setup screen searches by itself; this waits for its list.
    async fn search_until_listed(&mut self) {
        self.step_until(|harness| harness.query_by_role(Role::CheckBox).is_some())
            .await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn missing_config_search_applies_and_starts_dashboard() {
    let mut searching = Searching::start(true).await;
    searching.harness.get_by_label(english(Text::SetupTitle));

    searching.search_until_listed().await;
    assert_no_file_texts(&searching.harness);
    let row = searching.harness.get_by_role(Role::CheckBox);
    assert_eq!(row.accesskit_node().toggled(), Some(Toggled::True));
    searching
        .harness
        .get_by_label_contains(SIMULATED_RECEIVER_NAME);
    searching.click(Text::DiscoveryApply);
    searching.step_until(is_online).await;

    let written = load_configuration(&searching.configuration_path()).expect("written file");
    assert_eq!(written.devices.len(), 1);
    assert_eq!(written.devices[0].name, SIMULATED_RECEIVER_NAME);
    assert_eq!(written.devices[0].host, SIMULATED_RECEIVER_HOST);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_up_again_backs_up_the_old_file_and_opens_the_setup() {
    const BROKEN: &str = "[[devices]\nbroken";
    let mut searching = Searching::start_with_file(true, Some(BROKEN)).await;
    assert_settings_message(&searching.harness);

    searching.click(Text::SetUpAgain);

    searching.harness.get_by_label(english(Text::SetupTitle));
    assert!(!searching.configuration_path().exists());
    let backups: Vec<String> = std::fs::read_dir(searching.folder.path())
        .expect("folder")
        .map(|entry| entry.expect("entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "bak"))
        .map(|path| std::fs::read_to_string(path).expect("backup"))
        .collect();
    assert_eq!(backups, [BROKEN]);
    searching.search_until_listed().await;
    searching.click(Text::DiscoveryApply);
    searching.step_until(is_online).await;
    let written = load_configuration(&searching.configuration_path()).expect("new file");
    assert_eq!(written.devices[0].name, SIMULATED_RECEIVER_NAME);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn nothing_found_allows_manual_address() {
    let (mut searching, hold) = Searching::start_held(false).await;

    searching
        .harness
        .get_by_label(english(Text::SetupSearching));
    hold.notify_one();
    searching
        .step_until(|harness| {
            harness
                .query_by_label(english(Text::SetupNothingFound))
                .is_some()
        })
        .await;
    assert!(searching.harness.query_by_role(Role::CheckBox).is_none());
    searching
        .harness
        .get_by_label(english(Text::SetupSearchAgain));
    searching
        .harness
        .get_by_label(english(Text::SetupFirewallHint));
    assert_no_file_texts(&searching.harness);
    assert!(searching.harness.query_by_role(Role::TextInput).is_none());
    searching.click(Text::SetupEnterAddress);
    searching.harness.get_by_role(Role::TextInput).click();
    searching
        .harness
        .get_by_role(Role::TextInput)
        .type_text(SIMULATED_RECEIVER_HOST);
    searching.click(Text::DiscoveryCheckAddress);
    searching
        .step_until(|harness| harness.query_by_role(Role::CheckBox).is_some())
        .await;
    searching
        .harness
        .get_by_label_contains(SIMULATED_RECEIVER_NAME);
    searching.click(Text::DiscoveryApply);
    searching.step_until(is_online).await;

    let written = load_configuration(&searching.configuration_path()).expect("written file");
    assert_eq!(written.devices[0].host, SIMULATED_RECEIVER_HOST);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn existing_file_is_not_overwritten() {
    const OWN_CONTENT: &str = "# written by hand while the search ran
";
    let mut searching = Searching::start(true).await;
    searching.search_until_listed().await;
    std::fs::write(searching.configuration_path(), OWN_CONTENT).expect("write");

    searching.click(Text::DiscoveryApply);

    searching
        .harness
        .get_by_label_contains(english(Text::NoticeConfigurationAppeared));
    let content = std::fs::read_to_string(searching.configuration_path()).expect("read");
    assert_eq!(content, OWN_CONTENT);
    assert!(!is_online(&searching.harness));
    searching.harness.get_by_role(Role::CheckBox);
}

/// The simulator answers on the loopback address; a configuration that names it `localhost`
/// does not list it by that address, and the test discoverer resolves no names, so the search
/// sees it as new or moved.
const ALIAS_HOST: &str = "localhost";
const SECOND_DEVICE: &str = "Bedroom";
const COMMENT: &str = "# my receivers\n";
const NEW_NAME: &str = "Den";
const REPLACEMENT_MARKER: &str = "# edited while the search ran\n";

/// A running dashboard whose `config.toml` the device menu search edits.
struct Editing {
    harness: Harness<'static, DenonApp>,
    folder: tempfile::TempDir,
    /// The receiver the search finds; devices not in `receivers` connect to it.
    simulator: SimulatedReceiver,
    /// One receiver per configured device, as in a real setup: each device's answers and
    /// counted commands stay its own.
    receivers: BTreeMap<String, SimulatedReceiver>,
}

impl Editing {
    /// `devices`: (name, host) of the configured devices; each connects to its own receiver.
    async fn online(devices: &[(&str, &str)]) -> Self {
        let text: String = devices
            .iter()
            .map(|(name, host)| format!("[[devices]]\nname = \"{name}\"\nhost = \"{host}\"\n\n"))
            .collect();
        Self::online_with_file(devices, &text).await
    }

    /// Like `online`, with `text` as `config.toml`; it lists `devices`.
    async fn online_with_file(devices: &[(&str, &str)], text: &str) -> Self {
        let simulator = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let mut receivers = BTreeMap::new();
        for (name, _) in devices {
            let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
            receivers.insert((*name).to_owned(), receiver);
        }
        let folder = tempfile::tempdir().expect("temporary folder");
        let state = DesktopState {
            language: Some(Language::English),
            receiver_names: None,
            dashboard_tab: None,
            start_tab: Default::default(),
            appearance: Default::default(),
            customisations: Default::default(),
            window: None,
        };
        store_changes(folder.path(), &DesktopState::default(), &state).expect("state");
        let path = folder.path().join(CONFIGURATION_FILE);
        std::fs::write(&path, text).expect("write");
        let ports_by_name = receivers
            .iter()
            .map(|(name, receiver)| (name.clone(), receiver.device_ports()))
            .collect();
        let services = simulator_services_by_name(
            simulator.ssdp_address(),
            simulator.device_ports(),
            ports_by_name,
        );
        let configuration = load_configuration(&path).expect("configuration");
        let bridge = (services.launcher)(configuration.clone());
        let app =
            DenonApp::with_bridge(folder.path().to_path_buf(), configuration, bridge, services);
        let mut editing = Self {
            harness: harness(app),
            folder,
            simulator,
            receivers,
        };
        let configured = devices.len();
        editing
            .step_until(|harness| online_devices(harness) == configured)
            .await;
        editing
    }

    fn configuration_path(&self) -> std::path::PathBuf {
        self.folder.path().join(CONFIGURATION_FILE)
    }

    fn backups(&self) -> usize {
        std::fs::read_dir(self.folder.path())
            .expect("folder")
            .filter(|entry| {
                let path = entry.as_ref().expect("entry").path();
                path.extension().is_some_and(|extension| extension == "bak")
            })
            .count()
    }

    async fn step_until(&mut self, done: impl Fn(&Harness<'_, DenonApp>) -> bool) {
        let deadline = Instant::now() + WAIT_DEADLINE;
        loop {
            self.harness.step();
            if done(&self.harness) {
                return;
            }
            assert!(Instant::now() < deadline, "the condition never held");
            tokio::time::sleep(WAIT_SLICE).await;
        }
    }

    fn open_menu_search(&mut self) {
        self.harness.get_by_label(english(Text::DeviceMenu)).click();
        self.harness.run_steps(SETTLE_FRAMES);
        self.harness
            .get_by_role_and_label(Role::Button, english(Text::SearchFromMenu))
            .click();
    }

    /// Opens the search from the device menu and waits for the list.
    async fn search_from_menu(&mut self) {
        self.open_menu_search();
        self.step_until(|harness| harness.query_by_role(Role::CheckBox).is_some())
            .await;
        // The modal is centred and moves while its content grows; a click needs it at rest.
        self.harness.run_steps(SETTLE_FRAMES);
    }

    fn click(&mut self, text: Text) {
        self.harness.get_by_label(english(text)).click();
        self.harness.run_steps(SETTLE_FRAMES);
    }

    /// Opens an entry of the device menu.
    fn menu_item(&mut self, text: Text) {
        self.harness.get_by_label(english(Text::DeviceMenu)).click();
        self.harness.run_steps(SETTLE_FRAMES);
        self.harness
            .get_by_role_and_label(Role::Button, english(text))
            .click();
        self.harness.run_steps(SETTLE_FRAMES);
    }

    /// Replaces the text of the open dialog's field.
    fn type_name(&mut self, name: &str) {
        self.harness.get_by_role(Role::TextInput).click();
        self.harness.run_steps(SETTLE_FRAMES);
        self.harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        self.harness.get_by_role(Role::TextInput).type_text(name);
        self.harness.run_steps(SETTLE_FRAMES);
    }

    /// Puts a comment above the entries, as a user's hand-edited file would have.
    fn add_comment(&self) {
        let text = std::fs::read_to_string(self.configuration_path()).expect("read");
        let commented = format!("{COMMENT}{text}");
        std::fs::write(self.configuration_path(), commented).expect("write");
    }

    fn written(&self) -> Configuration {
        load_configuration(&self.configuration_path()).expect("configuration")
    }

    /// The receiver `device` was configured with.
    fn receiver(&self, device: &str) -> &SimulatedReceiver {
        &self.receivers[device]
    }
}

/// Two devices on one host come online together (the simulator once dropped commands across
/// clients, which made these tests slow at random and let some run into `WAIT_DEADLINE`). The
/// 100 ms rule itself is checked with the paused clock in the simulator's tests.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_devices_come_online_together() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    Editing::online(&devices).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn menu_search_adds_new_receiver_and_restarts() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let names_after = [DEVICE, SECOND_DEVICE, SIMULATED_RECEIVER_NAME];
    let mut editing = Editing::online(&devices).await;
    for device in [DEVICE, SECOND_DEVICE] {
        editing
            .receiver(device)
            .wait_for_telnet_clients_exactly(1)
            .await;
    }
    editing.harness.get_by_label(SECOND_DEVICE).click();
    editing.harness.run_steps(SETTLE_FRAMES);

    editing.search_from_menu().await;
    let row = editing.harness.get_by_role(Role::CheckBox);
    assert_eq!(row.accesskit_node().toggled(), Some(Toggled::True));
    editing
        .harness
        .get_by_label_contains(SIMULATED_RECEIVER_NAME);
    editing.click(Text::DiscoveryApply);

    let appeared =
        |harness: &Harness<'_, DenonApp>| harness.query_by_label(SIMULATED_RECEIVER_NAME).is_some();
    editing.step_until(appeared).await;
    editing
        .step_until(|harness| online_devices(harness) == names_after.len())
        .await;
    let written = editing.written().devices;
    let names: Vec<&str> = written.iter().map(|device| device.name.as_str()).collect();
    assert_eq!(names, names_after);
    assert_eq!(editing.backups(), 1);
    let replaced = async {
        for device in [DEVICE, SECOND_DEVICE] {
            editing
                .receiver(device)
                .wait_for_telnet_clients_exactly(1)
                .await;
        }
        editing.simulator.wait_for_telnet_clients_exactly(1).await;
    };
    assert!(
        tokio::time::timeout(SHUTDOWN_DEADLINE, replaced)
            .await
            .is_ok(),
        "the old connections were not replaced"
    );
    let selected = editing.harness.get_by_label(SECOND_DEVICE);
    assert_eq!(selected.accesskit_node().toggled(), Some(Toggled::True));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn menu_search_updates_moved_receiver() {
    let mut editing = Editing::online(&[(SIMULATED_RECEIVER_NAME, ALIAS_HOST)]).await;

    editing.search_from_menu().await;
    let moved = format!(
        "{SIMULATED_RECEIVER_NAME}: {} {SIMULATED_RECEIVER_HOST}",
        english(Text::DiscoveryNow)
    );
    editing.harness.get_by_label_contains(&moved);
    editing.click(Text::DiscoveryApply);
    editing
        .step_until(|harness| harness.query_by_role(Role::CheckBox).is_none())
        .await;
    editing.step_until(is_online).await;

    let devices = editing.written().devices;
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].host, SIMULATED_RECEIVER_HOST);
    assert_eq!(editing.backups(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_edit_keeps_old_configuration() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;
    editing.search_from_menu().await;
    let clashing = format!(
        "{}[[devices]]\nname = \"{SIMULATED_RECEIVER_NAME}\"\nhost = \"{ALIAS_HOST}\"\n",
        std::fs::read_to_string(editing.configuration_path()).expect("read")
    );
    let changed = format!("{REPLACEMENT_MARKER}{clashing}");
    std::fs::write(editing.configuration_path(), &changed).expect("write");

    editing.click(Text::DiscoveryApply);

    editing
        .harness
        .get_by_label_contains(english(Text::NoticeConfigurationChanged));
    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, changed);
    assert_eq!(editing.backups(), 0);
    assert!(editing.harness.query_by_role(Role::CheckBox).is_none());
    assert!(is_online(&editing.harness));
    let one_client = editing.receiver(DEVICE).wait_for_telnet_clients_exactly(1);
    assert!(tokio::time::timeout(WAIT_SLICE, one_client).await.is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn apply_after_a_hand_edit_of_the_file_is_refused() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;
    editing.search_from_menu().await;
    let handmade = format!(
        "{}
[[devices]]
name = \"Handmade\"
host = \"{SIMULATED_RECEIVER_HOST}\"
",
        std::fs::read_to_string(editing.configuration_path()).expect("read")
    );
    std::fs::write(editing.configuration_path(), &handmade).expect("write");

    editing.click(Text::DiscoveryApply);

    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, handmade);
    assert_eq!(editing.backups(), 0);
    editing
        .harness
        .get_by_label_contains(english(Text::NoticeConfigurationChanged));
    assert!(is_online(&editing.harness));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn search_is_not_offered_for_an_unreadable_file() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;
    std::fs::write(
        editing.configuration_path(),
        "[[devices]
broken",
    )
    .expect("write");

    editing.open_menu_search();
    editing.harness.run_steps(SETTLE_FRAMES);

    let search = editing
        .harness
        .get_by_role_and_label(Role::Button, english(Text::SearchForReceivers));
    assert!(search.accesskit_node().is_disabled());
    assert!(editing.harness.query_by_role(Role::CheckBox).is_none());
    editing
        .harness
        .get_by_label_contains(english(Text::NoticeConfigurationUnreadable));
}

fn tab_names(harness: &Harness<'_, DenonApp>, names: &[&str]) -> usize {
    names
        .iter()
        .filter(|name| harness.query_by_label(name).is_some())
        .count()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renaming_a_device_edits_the_file_and_keeps_the_tab() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.add_comment();
    editing.harness.get_by_label(SECOND_DEVICE).click();
    editing.harness.run_steps(SETTLE_FRAMES);

    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);
    editing.click(Text::RenameApply);
    editing
        .step_until(|harness| harness.query_by_label(NEW_NAME).is_some())
        .await;
    editing
        .step_until(|harness| online_devices(harness) == devices.len())
        .await;

    let text = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert!(text.starts_with(COMMENT), "{text}");
    let names: Vec<String> = editing
        .written()
        .devices
        .into_iter()
        .map(|device| device.name)
        .collect();
    assert_eq!(names, [DEVICE, NEW_NAME]);
    assert_eq!(editing.backups(), 1);
    assert_eq!(tab_names(&editing.harness, &[SECOND_DEVICE]), 0);
    let selected = editing.harness.get_by_label(NEW_NAME);
    assert_eq!(selected.accesskit_node().toggled(), Some(Toggled::True));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_name_that_cannot_be_used_is_explained_and_not_applied() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let cases = [
        ("bedroom", Text::NameTaken),
        ("all", Text::NameReserved),
        (" ", Text::NameEmpty),
    ];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);

    for (name, explanation) in cases {
        editing.type_name(name);

        editing.harness.get_by_label(english(explanation));
        let apply = editing
            .harness
            .get_by_role_and_label(Role::Button, english(Text::RenameApply));
        assert!(apply.accesskit_node().is_disabled(), "{name}");
    }
    assert_eq!(editing.backups(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_a_device_edits_the_file_after_a_confirmation() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.add_comment();
    editing.harness.get_by_label(SECOND_DEVICE).click();
    editing.harness.run_steps(SETTLE_FRAMES);

    editing.menu_item(Text::DeviceRemove);
    editing.harness.get_by_label(english(Text::RemoveQuestion));
    assert_eq!(editing.backups(), 0);
    editing.click(Text::DeviceRemove);
    editing
        .step_until(|harness| harness.query_by_label(SECOND_DEVICE).is_none())
        .await;
    editing
        .step_until(|harness| online_devices(harness) == 1)
        .await;

    let text = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert!(text.starts_with(COMMENT), "{text}");
    let names: Vec<String> = editing
        .written()
        .devices
        .into_iter()
        .map(|device| device.name)
        .collect();
    assert_eq!(names, [DEVICE]);
    assert_eq!(editing.backups(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_the_last_device_opens_the_setup() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;

    editing.menu_item(Text::DeviceRemove);
    editing.harness.get_by_label(english(Text::RemoveLastHint));
    editing.click(Text::DeviceRemove);

    editing.harness.get_by_label(english(Text::SetupTitle));
    assert!(!editing.configuration_path().exists());
    assert_eq!(editing.backups(), 1);
    let disconnected = editing.receiver(DEVICE).wait_for_telnet_clients_exactly(0);
    assert!(
        tokio::time::timeout(SHUTDOWN_DEADLINE, disconnected)
            .await
            .is_ok(),
        "the receiver still has a client"
    );
}

/// The dialog compares the file with what the app started with, so opening it again, as the
/// notice said, was refused again.
#[test]
fn the_notice_of_a_changed_configuration_asks_for_a_restart_of_the_app() {
    let notice = Text::NoticeDialogConfigurationChanged;
    assert!(english(notice).contains("restart the app"));
    assert!(german(notice).contains("App neu starten"));
}

/// The dialog said "search again", though no search had run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_file_changed_meanwhile_refuses_rename_and_remove() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);
    let changed = format!(
        "{}\n[[devices]]\nname = \"Handmade\"\nhost = \"{ALIAS_HOST}\"\n",
        std::fs::read_to_string(editing.configuration_path()).expect("read")
    );
    std::fs::write(editing.configuration_path(), &changed).expect("write");

    editing.click(Text::RenameApply);

    editing
        .harness
        .get_by_label_contains(english(Text::NoticeDialogConfigurationChanged));
    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, changed);
    assert_eq!(editing.backups(), 0);

    editing.click(Text::Cancel);
    editing.menu_item(Text::DeviceRemove);
    editing.click(Text::DeviceRemove);

    editing
        .harness
        .get_by_label_contains(english(Text::NoticeDialogConfigurationChanged));
    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, changed);
    assert_eq!(editing.backups(), 0);
    assert_eq!(online_devices(&editing.harness), devices.len());
}

/// What a failed action may show: the plain sentence, never the file, a path or the reason.
fn assert_no_technical_texts(harness: &Harness<'_, DenonApp>, folder: &Path) {
    let path = folder.display().to_string();
    for forbidden in ["config.toml", "TOML", "os error", "\\", path.as_str()] {
        let found = harness.query_all_by_label_contains(forbidden).count();
        assert_eq!(found, 0, "{forbidden:?} is on screen");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unreadable_file_under_an_open_dialog_shows_only_a_plain_sentence() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);
    std::fs::write(editing.configuration_path(), "[[devices]\nbroken").expect("write");

    editing.click(Text::RenameApply);

    editing
        .harness
        .get_by_label(english(Text::NoticeConfigurationUnreadable));
    assert_no_technical_texts(&editing.harness, editing.folder.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_failed_write_in_the_setup_shows_only_a_plain_sentence() {
    let mut searching = Searching::start(true).await;
    searching.search_until_listed().await;
    std::fs::remove_dir_all(searching.folder.path()).expect("remove the folder");

    searching.click(Text::DiscoveryApply);

    searching
        .harness
        .get_by_label(english(Text::NoticeWriteFailed));
    assert_no_technical_texts(&searching.harness, searching.folder.path());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_host_edited_meanwhile_refuses_rename() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);
    let text = std::fs::read_to_string(editing.configuration_path()).expect("read");
    let edited = text.replacen(ALIAS_HOST, SIMULATED_RECEIVER_HOST, 1);
    std::fs::write(editing.configuration_path(), &edited).expect("write");

    editing.click(Text::RenameApply);

    editing
        .harness
        .get_by_label_contains(english(Text::NoticeDialogConfigurationChanged));
    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, edited);
    assert_eq!(editing.backups(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enter_applies_a_valid_name() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);

    editing.harness.key_press(Key::Enter);
    editing
        .step_until(|harness| harness.query_by_label(NEW_NAME).is_some())
        .await;

    assert_eq!(editing.written().devices[0].name, NEW_NAME);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enter_does_not_apply_a_name_that_cannot_be_used() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name("bedroom");

    editing.harness.key_press(Key::Enter);
    editing.harness.run_steps(SETTLE_FRAMES);

    editing.harness.get_by_label(english(Text::NameTaken));
    assert_eq!(editing.backups(), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn enter_on_a_name_that_cannot_be_used_keeps_the_field_focused() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    editing.menu_item(Text::DeviceRename);
    editing.type_name("bedroom");

    editing.harness.key_press(Key::Enter);
    editing.harness.run_steps(SETTLE_FRAMES);

    assert!(editing.harness.get_by_role(Role::TextInput).is_focused());
}

/// Steps the volume of `device` up and waits until its history offers the undo.
async fn file_a_history_entry(editing: &mut Editing, device: &str) {
    editing.harness.get_by_label(device).click();
    editing.harness.run_steps(SETTLE_FRAMES);
    editing
        .harness
        .get_all_by_label(STEP_UP_LABEL)
        .next()
        .expect("a volume step")
        .click();
    editing.harness.run_steps(SETTLE_FRAMES);
    editing.click(Text::History);
    editing
        .step_until(|harness| harness.query_by_label(english(Text::Undo)).is_some())
        .await;
    editing.click(Text::Close);
}

/// Whether the history of `device` still offers the undo of its entry.
fn history_offers_undo(editing: &mut Editing, device: &str) -> bool {
    editing.harness.get_by_label(device).click();
    editing.harness.run_steps(SETTLE_FRAMES);
    editing.click(Text::History);
    editing.harness.get_by_label(english(Text::HistoryTitle));
    let offered = editing
        .harness
        .query_by_label(english(Text::Undo))
        .is_some();
    editing.click(Text::Close);
    offered
}

/// Confirming the dialog with the name it opened with wrote a backup, reconnected every receiver
/// and emptied every history.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renaming_to_the_same_name_changes_nothing() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    file_a_history_entry(&mut editing, DEVICE).await;
    let before = std::fs::read_to_string(editing.configuration_path()).expect("read");

    editing.menu_item(Text::DeviceRename);
    editing.click(Text::RenameApply);

    assert!(
        editing
            .harness
            .query_by_label(english(Text::RenameApply))
            .is_none()
    );
    assert_eq!(editing.backups(), 0);
    let after = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(after, before);
    assert!(history_offers_undo(&mut editing, DEVICE));
}

/// The restart after renaming one receiver emptied the history of the others.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn renaming_one_receiver_keeps_the_history_of_the_other() {
    let devices = [(DEVICE, ALIAS_HOST), (SECOND_DEVICE, ALIAS_HOST)];
    let mut editing = Editing::online(&devices).await;
    file_a_history_entry(&mut editing, DEVICE).await;
    editing.harness.get_by_label(SECOND_DEVICE).click();
    editing.harness.run_steps(SETTLE_FRAMES);

    editing.menu_item(Text::DeviceRename);
    editing.type_name(NEW_NAME);
    editing.click(Text::RenameApply);
    editing
        .step_until(|harness| harness.query_by_label(NEW_NAME).is_some())
        .await;
    editing
        .step_until(|harness| online_devices(harness) == devices.len())
        .await;

    assert!(history_offers_undo(&mut editing, DEVICE));
}

/// The dialog compared the file with what it read when it opened, so a receiver replaced before
/// that was removed in place of the one the dashboard shows.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn removing_a_receiver_replaced_before_the_dialog_opened_is_refused() {
    let mut editing = Editing::online(&[(DEVICE, ALIAS_HOST)]).await;
    let replaced =
        format!("[[devices]]\nname = \"{DEVICE}\"\nhost = \"{SIMULATED_RECEIVER_HOST}\"\n");
    std::fs::write(editing.configuration_path(), &replaced).expect("write");

    editing.menu_item(Text::DeviceRemove);
    editing.click(Text::DeviceRemove);

    editing
        .harness
        .get_by_label_contains(english(Text::NoticeDialogConfigurationChanged));
    let content = std::fs::read_to_string(editing.configuration_path()).expect("read");
    assert_eq!(content, replaced);
    assert_eq!(editing.backups(), 0);
}

/// A receiver whose MAC address changed in the file is another receiver: the restart after a
/// search does not hand it the history of the one it replaced.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_mac_drops_the_history_at_the_restart() {
    const FIRST_MAC: &str = "00:05:CD:00:00:01";
    const OTHER_MAC: &str = "0005CD000002";
    let devices = [(DEVICE, ALIAS_HOST)];
    let text = format!(
        "[[devices]]\nname = \"{DEVICE}\"\nhost = \"{ALIAS_HOST}\"\nmac = \"{FIRST_MAC}\"\n"
    );
    let mut editing = Editing::online_with_file(&devices, &text).await;
    file_a_history_entry(&mut editing, DEVICE).await;
    std::fs::write(
        editing.configuration_path(),
        text.replace(FIRST_MAC, OTHER_MAC),
    )
    .expect("write");

    editing.search_from_menu().await;
    editing.click(Text::DiscoveryApply);
    editing
        .step_until(|harness| harness.query_by_label(SIMULATED_RECEIVER_NAME).is_some())
        .await;
    editing
        .step_until(|harness| online_devices(harness) == 2)
        .await;

    assert!(!history_offers_undo(&mut editing, DEVICE));
}

/// Set up again moved a file aside that had been repaired while the message was shown.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_up_again_starts_with_a_file_repaired_meanwhile() {
    let mut searching = Searching::start_with_file(true, Some("[[devices]\nbroken")).await;
    assert_settings_message(&searching.harness);
    let repaired = format!("[[devices]]\nname = \"{DEVICE}\"\nhost = \"{ALIAS_HOST}\"\n");
    std::fs::write(searching.configuration_path(), &repaired).expect("write");

    searching.click(Text::SetUpAgain);

    let content = std::fs::read_to_string(searching.configuration_path()).expect("read");
    assert_eq!(content, repaired);
    searching.step_until(is_online).await;
}

#[test]
fn the_message_window_switches_the_language() {
    let folder = tempfile::tempdir().expect("temporary folder");
    std::fs::write(folder.path().join("config.toml"), "[[devices]\nbroken").expect("write");
    let mut harness = problem_harness(folder.path());
    harness.get_by_label(english(Text::SettingsUnreadable));

    harness.get_by_label(german(Text::LanguageGerman)).click();
    harness.run_steps(SETTLE_FRAMES);

    harness.get_by_label(german(Text::SettingsUnreadable));
    assert_eq!(load_state(folder.path()).language, Some(Language::German));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_setup_screen_switches_the_language() {
    let mut searching = Searching::start(true).await;
    searching.harness.get_by_label(english(Text::SetupTitle));

    searching
        .harness
        .get_by_label(german(Text::LanguageGerman))
        .click();
    searching.harness.run_steps(SETTLE_FRAMES);

    searching.harness.get_by_label(german(Text::SetupTitle));
    let saved = load_state(searching.folder.path());
    assert_eq!(saved.language, Some(Language::German));
}

/// On a single-thread test runtime the simulator was not polled while the test drew a frame,
/// so the speaker setup read stalled. The simulator no longer
/// judges the 100 ms rule on the real clock; this test keeps that the read finishes while frames
/// are drawn.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn drawing_frames_does_not_hold_up_the_speaker_setup_read() {
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::SpeakerSetup))
        .click();
    running
        .step_until(|harness| harness.query_by_label("4.0 ms").is_some())
        .await;
}

/// The device menu reads the speaker setup through the bridge and the dialog shows it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn speaker_setup_menu_reads_the_setup() {
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::SpeakerSetup))
        .click();
    running
        .step_until(|harness| harness.query_by_label("SL Distance").is_some())
        .await;
    assert!(running.harness.query_by_label("4.0 ms").is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_device_menu_opens_inputs_and_reads_them() {
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::Inputs))
        .click();
    running
        .step_until(|harness| harness.query_by_label("Blu-ray Name").is_some())
        .await;
    assert!(
        running
            .harness
            .query_by_label("Media Player Name")
            .is_some()
    );
}

/// A reconnect empties the state; the app reads the speaker setup
/// again on its own, from the events, not from the drawn dialog.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn speaker_setup_is_read_again_after_a_reconnect() {
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::SpeakerSetup))
        .click();
    running
        .step_until(|harness| harness.query_by_label("4.0 ms").is_some())
        .await;
    running.simulator.drop_connections();
    running
        .step_until(|harness| harness.query_by_label("4.0 ms").is_none())
        .await;
    running
        .step_until(|harness| harness.query_by_label("4.0 ms").is_some())
        .await;
}

/// Opens the Inputs window and waits for its read.
async fn show_inputs(running: &mut Running) {
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::Inputs))
        .click();
    running
        .step_until(|harness| harness.query_by_label("Blu-ray Name").is_some())
        .await;
    running.harness.run_steps(SETTLE_FRAMES);
}

/// The receiver's rename page as recorded, with `edit` applied.
fn rename_page(edit: impl FnOnce(String) -> String) -> String {
    let path = format!(
        "{}/../denon-protocol/tests/fixtures/http/ajax_inputs_3_x3800h.xml",
        std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR")
    );
    edit(std::fs::read_to_string(path).expect("fixture"))
}

/// A rename page under the right root but without rows hid the names Telnet had given and
/// offered a reset nothing could check.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_empty_rename_page_keeps_the_telnet_names() {
    let mut running = Running::online().await;
    running
        .simulator
        .replace_ajax_page("inputs", "3", "<SourceRename/>".to_owned());
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::Inputs))
        .click();
    running
        .step_until(|harness| {
            harness
                .query_by_label(english(Text::InputsNoPage))
                .is_some()
        })
        .await;
    let harness = &mut running.harness;
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("AUX2 Name").is_some());
    let reset_enabled = harness
        .query_by_label(english(Text::InputsNamesDefaults))
        .is_some_and(|node| !node.accesskit_node().is_disabled());
    assert!(!reset_enabled);
}

/// A rename page without AUX2's own name left the row without a label and, after a name reset,
/// judged the unchanged AUX2 as not reset against an empty name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_source_without_its_own_name_is_labelled_by_its_token_and_not_judged() {
    let mut running = Running::online().await;
    let page = rename_page(|page| page.replace("<Default>AUX2</Default>", ""));
    running.simulator.replace_ajax_page("inputs", "3", page);
    show_inputs(&mut running).await;
    assert!(
        running.harness.query_by_label("AUX2 Name").is_some(),
        "labelled by its token"
    );
    let reads = running.simulator.ajax_reads("inputs", "3");
    let harness = &mut running.harness;
    harness
        .get_by_label(english(Text::InputsNamesDefaults))
        .click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::InputsReset)).click();
    harness.run_steps(SETTLE_FRAMES);
    let deadline = Instant::now() + WAIT_DEADLINE;
    while running.simulator.ajax_reads("inputs", "3") <= reads {
        assert!(Instant::now() < deadline, "no read after the reset");
        tokio::time::sleep(WAIT_SLICE).await;
        running.harness.step();
    }
    running.step_until_quiet().await;
    let harness = &mut running.harness;
    harness.run_steps(SETTLE_FRAMES);
    assert!(
        harness
            .query_by_label(english(Text::InputsNotReset))
            .is_none(),
        "no verdict without the receiver's own name"
    );
    assert!(
        harness
            .query_by_label(english(Text::InputsNameResetUnverifiable))
            .is_some(),
        "the row says it cannot be checked"
    );
}

/// The new names among `lines`, queries left out.
fn name_writes(lines: &[String]) -> Vec<String> {
    lines
        .iter()
        .filter(|line| line.starts_with("SSFUN") && !line.ends_with('?'))
        .cloned()
        .collect()
}

/// Renames AUX2 to "Player" in the Inputs window and closes it.
async fn rename_aux2(running: &mut Running) {
    show_inputs(running).await;
    let harness = &mut running.harness;
    harness.get_by_label("AUX2 Name").focus();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.get_by_label("AUX2 Name").type_text("Player");
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Apply)).click();
    running
        .step_until(|harness| harness.query_by_label("0 changes").is_some())
        .await;
    let harness = &mut running.harness;
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    assert!(harness.query_by_label("AUX2 Name").is_none(), "closed");
    running.step_until_quiet().await;
}

/// Pressed while a change is unanswered, Ctrl+Z did nothing and said nothing; the note goes once
/// the wait ended.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_z_during_an_unanswered_change_says_that_it_waits() {
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    running.simulator.set_answering(false);
    let harness = &mut running.harness;
    harness
        .get_all_by_label(MUTE_LABEL)
        .next()
        .expect("the mute button")
        .click();
    // The app gives an unanswered mute up after a second, and the note goes with it: no frame is
    // drawn in between that the two presses do not need, and every one is looked at.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    let waiting = english(Text::HistoryUndoWaiting);
    let is_told = (0..SETTLE_FRAMES).any(|_| {
        harness.step();
        harness.query_by_label(waiting).is_some()
    });
    assert!(is_told);
    running
        .step_until(|harness| harness.query_by_label(waiting).is_none())
        .await;
    running.harness.state_mut().close();
}

/// The newest change belongs to another source: Ctrl+Z did nothing and said nothing. The note is
/// the reason in the history's row and goes once the change can be taken back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_z_says_why_the_newest_change_cannot_be_taken_back() {
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    let click = |running: &mut Running, label: Text| {
        running.harness.get_by_label(english(label)).click();
        running.harness.run_steps(SETTLE_FRAMES);
    };
    click(&mut running, Text::TabSound);
    running
        .harness
        .get_by_role_and_label(Role::ComboBox, english(Text::DiracSlot))
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    click(&mut running, Text::DiracOff);
    running.step_until_quiet().await;
    running.simulator.inject_line("SICD");
    running.step_until_quiet().await;

    let press = |running: &mut Running| {
        let harness = &mut running.harness;
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run_steps(SETTLE_FRAMES);
    };
    // At the first press: waiting for the new source's values would change nothing.
    press(&mut running);
    let reason = english(Text::HistoryReasonOtherSource);
    assert!(running.harness.query_by_label(reason).is_some());
    running.simulator.inject_line("SITV");
    running
        .step_until(|harness| harness.query_by_label(reason).is_none())
        .await;
    running.harness.state_mut().close();
}

/// What an undo did: whether it asked first, and the lines the receiver got after Ctrl+Z.
struct UndoSeen {
    asked: bool,
    lines: Vec<String>,
}

/// Renames AUX2, lets `quieten` stop some of the receiver's answers and presses Ctrl+Z; waits
/// until the undo asks or writes a name.
async fn undo_rename_after(quieten: impl FnOnce(&SimulatedReceiver)) -> UndoSeen {
    let mut running = Running::online().await;
    rename_aux2(&mut running).await;
    let before = running.simulator.sent_lines().len();
    quieten(&running.simulator);
    running
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Z);
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        running.harness.step();
        let asked = running
            .harness
            .query_by_label(english(Text::HistoryUndoAnyway))
            .is_some();
        let lines: Vec<String> = running
            .simulator
            .sent_lines()
            .into_iter()
            .skip(before)
            .map(|(_, line)| line)
            .collect();
        if asked || !name_writes(&lines).is_empty() {
            running.harness.state_mut().close();
            return UndoSeen { asked, lines };
        }
        assert!(Instant::now() < deadline, "neither asked nor written");
        tokio::time::sleep(WAIT_SLICE).await;
    }
}

/// The receiver stopped answering while the connection stayed open: the read before the undo
/// brings no value, so the undo asks instead of writing the cached name back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unanswered_refresh_requires_confirmation_before_undo() {
    let seen = undo_rename_after(|simulator| simulator.set_answering(false)).await;
    assert!(
        seen.lines.iter().any(|line| line == "SSFUN ?"),
        "the undo read the names"
    );
    assert_eq!(name_writes(&seen.lines), Vec::<String>::new());
    assert!(seen.asked);
}

/// Only the list of names went unanswered: the undo of a name asks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_partly_answered_refresh_asks_about_the_unanswered_list() {
    let seen = undo_rename_after(|simulator| simulator.set_unanswered(&["SSFUN ?"])).await;
    assert_eq!(name_writes(&seen.lines), Vec::<String>::new());
    assert!(seen.asked, "the name's list was not answered");
}

/// Another list went unanswered, the names were answered unchanged since the rename: the undo
/// writes the old name without a question.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_freshly_answered_unchanged_name_is_undone_without_a_question() {
    let seen = undo_rename_after(|simulator| simulator.set_unanswered(&["SSSLV ?"])).await;
    assert!(!seen.asked);
    let writes = name_writes(&seen.lines);
    assert!(
        writes.iter().any(|line| line.starts_with("SSFUNAUX2 AUX2")),
        "{writes:?}"
    );
}

/// Stop asked while Apply sends: however long the question stays open, no further name leaves.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn while_the_stop_question_is_open() {
    const LABELS: [&str; 10] = [
        "CBL/SAT",
        "Media Player",
        "Blu-ray",
        "Game",
        "AUX1",
        "AUX2",
        "TV Audio",
        "CD",
        "Phono",
        "Tuner",
    ];
    const MOST_IN_FLIGHT: usize = 1;
    const PAUSE: Duration = Duration::from_secs(3);
    let mut running = Running::online().await;
    show_inputs(&mut running).await;
    let harness = &mut running.harness;
    let mut edits = 0;
    for label in LABELS {
        let field = format!("{label} Name");
        if harness.query_by_label(&field).is_none() {
            continue;
        }
        harness.get_by_label(&field).focus();
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness
            .get_by_label(&field)
            .type_text(&format!("Demo{edits}"));
        harness.run_steps(SETTLE_FRAMES);
        edits += 1;
    }
    harness.get_by_label(&format!("{edits} changes"));
    let writes = |simulator: &SimulatedReceiver| {
        simulator
            .sent_lines()
            .iter()
            .filter(|(_, line)| line.starts_with("SSFUN") && line.contains(" Demo"))
            .count()
    };
    harness.get_by_label(english(Text::Apply)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::Cancel)).click();
    harness.run_steps(SETTLE_FRAMES);
    harness.get_by_label(english(Text::InputsStop));
    let before = writes(&running.simulator);
    let until = Instant::now() + PAUSE;
    while Instant::now() < until {
        tokio::time::sleep(WAIT_SLICE).await;
        running.harness.step();
    }
    let after = writes(&running.simulator);
    running.harness.state_mut().close();
    assert!(
        after <= before + MOST_IN_FLIGHT,
        "{before} names before the pause, {after} after, of {edits}"
    );
}

/// The lines the receiver got since the first `skip` ones.
fn lines_since(simulator: &SimulatedReceiver, skip: usize) -> Vec<String> {
    simulator
        .sent_lines()
        .into_iter()
        .skip(skip)
        .map(|(_, line)| line)
        .collect()
}

/// Sets `line` on the receiver as a second control would, over its own connection.
async fn set_from_another_control(running: &Running, line: &str) {
    let mut other = tokio::net::TcpStream::connect(running.simulator.telnet_address())
        .await
        .expect("a second connection");
    other
        .write_all(format!("{line}\r").as_bytes())
        .await
        .expect("the set");
    tokio::time::sleep(QUIET).await;
}

/// Presses Ctrl+Z and answers each question with "Undo anyway" until the lines the receiver got
/// since are `done`; returns how often it asked and those lines. Stops answering after a few
/// rounds, so an undo that keeps asking ends the wait.
async fn undo_anyway_until(
    running: &mut Running,
    done: impl Fn(&[String]) -> bool,
) -> (usize, Vec<String>) {
    const MOST_QUESTIONS: usize = 3;
    let before = running.simulator.sent_lines().len();
    running
        .harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Z);
    let deadline = Instant::now() + WAIT_DEADLINE;
    let mut questions = 0;
    while Instant::now() < deadline && questions <= MOST_QUESTIONS {
        running.harness.step();
        if done(&lines_since(&running.simulator, before)) {
            break;
        }
        if running
            .harness
            .query_by_label(english(Text::HistoryUndoAnyway))
            .is_some()
        {
            running
                .harness
                .get_by_label(english(Text::HistoryUndoAnyway))
                .click();
            questions += 1;
            running.harness.run_steps(SETTLE_FRAMES);
        }
        let _ = tokio::time::timeout(WAIT_SLICE, running.wakes.recv()).await;
    }
    running.step_until_quiet().await;
    (questions, lines_since(&running.simulator, before))
}

/// Whether one of `lines` is `line`; a name goes out padded with spaces.
fn has_line(lines: &[String], line: &str) -> bool {
    lines.iter().any(|sent| sent.trim_end() == line)
}

/// Another control renamed AUX2 after the rename: "Undo anyway" writes the old name instead of
/// reading and asking again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_anyway_of_a_name_changed_elsewhere_writes_it_back() {
    const BACK: &str = "SSFUNAUX2 AUX2";
    let mut running = Running::online().await;
    rename_aux2(&mut running).await;
    set_from_another_control(&running, "SSFUNAUX2 Other").await;
    running.step_until_quiet().await;
    let (questions, lines) = undo_anyway_until(&mut running, |lines| has_line(lines, BACK)).await;
    running.harness.state_mut().close();
    assert_eq!(questions, 1, "asked once: {:?}", name_writes(&lines));
    assert!(has_line(&lines, BACK), "{:?}", name_writes(&lines));
}

/// Another control changed the front left distance after it was stepped: "Undo anyway" writes
/// the distance before instead of reading and asking again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_anyway_of_a_speaker_distance_changed_elsewhere_writes_it_back() {
    const ROW: &str = "FL Distance";
    const BACK: &str = "SSSDEFL 0000";
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::SpeakerSetup))
        .click();
    running
        .step_until(|harness| harness.query_by_label(ROW).is_some())
        .await;
    // The window grows and moves while the rest of the read arrives, and a little longer.
    running.step_until_quiet().await;
    running.step_until_still(ROW);
    let row = running.harness.get_by_label(ROW).rect();
    running
        .harness
        .get_all_by_label("+")
        .find(|node| (node.rect().center().y - row.center().y).abs() < SAME_LINE)
        .expect("the distance's step up")
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    running.step_until_quiet().await;
    running.harness.get_by_label(english(Text::Close)).click();
    running.harness.run_steps(SETTLE_FRAMES);
    assert!(running.harness.query_by_label(ROW).is_none(), "closed");
    assert!(
        has_line(&lines_since(&running.simulator, 0), "SSSDEFL 0001"),
        "stepped"
    );
    set_from_another_control(&running, "SSSDEFL 0005").await;
    running.step_until_quiet().await;
    let (questions, lines) = undo_anyway_until(&mut running, |lines| has_line(lines, BACK)).await;
    running.harness.state_mut().close();
    let distances: Vec<&String> = lines
        .iter()
        .filter(|line| line.starts_with("SSSDE"))
        .collect();
    assert_eq!(questions, 1, "asked once: {distances:?}");
    assert!(has_line(&lines, BACK), "{distances:?}");
}

/// Whether `lines` hold a name of `source` other than `applied`: the name before is back.
fn name_back(lines: &[String], source: &str, applied: &str) -> bool {
    let prefix = format!("SSFUN{source} ");
    name_writes(lines)
        .iter()
        .any(|line| line.starts_with(&prefix) && !line.ends_with(applied))
}

/// An Apply of two names is one entry: its undo reads once, asks nothing and writes both names
/// back, instead of one read and one entry per name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn undo_of_two_applied_names_reads_once_and_writes_both_back() {
    let mut running = Running::online().await;
    show_inputs(&mut running).await;
    let harness = &mut running.harness;
    for (field, name) in [("AUX2 Name", "Player"), ("CD Name", "Disc")] {
        harness.get_by_label(field).focus();
        harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
        harness.get_by_label(field).type_text(name);
        harness.run_steps(SETTLE_FRAMES);
    }
    harness.get_by_label(english(Text::Apply)).click();
    running
        .step_until(|harness| harness.query_by_label("0 changes").is_some())
        .await;
    running.harness.get_by_label(english(Text::Cancel)).click();
    running.harness.run_steps(SETTLE_FRAMES);
    running.step_until_quiet().await;
    let both_back =
        |lines: &[String]| name_back(lines, "AUX2", "Player") && name_back(lines, "CD", "Disc");
    let (questions, lines) = undo_anyway_until(&mut running, both_back).await;
    running.harness.state_mut().close();
    let reads = lines.iter().filter(|line| *line == "SSFUN ?").count();
    assert_eq!(questions, 0, "nothing asked: {:?}", name_writes(&lines));
    assert!(both_back(&lines), "{:?}", name_writes(&lines));
    assert_eq!(reads, 1, "one read for one undo");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_remote_key_reaches_the_receiver() {
    let mut running = Running::online().await;
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::RemoteTitle))
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    running
        .harness
        .get_by_role_and_label(Role::Window, english(Text::RemoteTitle))
        .get_by_label(english(Text::RemoteUp))
        .click();
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        running.harness.step();
        let sent = running
            .simulator
            .sent_lines()
            .iter()
            .any(|(_, line)| line == "MNCUP");
        if sent {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the key never reached the receiver"
        );
        tokio::time::sleep(WAIT_SLICE).await;
    }
    running.harness.state_mut().close();
}

fn overview_reads(simulator: &SimulatedReceiver) -> usize {
    OverviewArea::ALL
        .map(|area| {
            let (name, kind) = area.page();
            simulator.ajax_reads(name, &kind.to_string())
        })
        .iter()
        .sum()
}

/// From the header button through the bridge to the receiver's pages; closed with Escape.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_overview_shows_every_setup_value_of_the_receiver() {
    let mut running = Running::online().await;
    running.step_until_quiet().await;
    assert_eq!(overview_reads(&running.simulator), 0, "read only when open");
    running
        .harness
        .get_by_role_and_label(Role::Button, english(Text::OverviewOpen))
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    running
        .step_until(|harness| {
            let last = harness.query_by_role_and_label(Role::Tab, "Speakers");
            last.is_some() && harness.query_by_label("Anzeige").is_some()
        })
        .await;
    assert_eq!(overview_reads(&running.simulator), OverviewArea::ALL.len());
    running
        .harness
        .get_by_role_and_label(Role::Tab, "Speakers")
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    let crossover = "Front, LS-Konfig.-Preset 2: Vollbereich";
    assert!(running.harness.query_by_label(crossover).is_some());

    running.harness.key_press(Key::Escape);
    running.harness.run_steps(SETTLE_FRAMES);
    let title = english(Text::OverviewTitle);
    assert!(running.harness.query_by_label(title).is_none());
    running.harness.state_mut().close();
}

/// Steps faster than the receiver confirms them end on the last one.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_graphic_eq_window_reads_and_sets_a_curve() {
    const BAND: &str = "1 kHz";
    let mut running = Running::online().await;
    // The audio menu's digits with Dirac off (X3800H, 2026-12-24): the graphic EQ is offered.
    let menu = "0222102012200000";
    running.simulator.change_in_setup_menu("SSAUDSTS", menu);
    running
        .harness
        .get_by_role_and_label(Role::Tab, english(Text::TabSound))
        .click();
    running.harness.run_steps(SETTLE_FRAMES);
    pick(&mut running, Text::DiracSlot, english(Text::DiracOff)).await;
    let adjust = english(Text::EqualizerAdjust);
    running
        .step_until(|harness| harness.query_by_label(adjust).is_some())
        .await;
    running.harness.get_by_label(adjust).click();
    running
        .step_until(|harness| {
            let band = harness.query_by_role_and_label(Role::Slider, BAND);
            band.is_some_and(|band| !band.accesskit_node().is_disabled())
        })
        .await;
    let band = |harness: &Harness<'_, DenonApp>| {
        let band = harness.get_by_role_and_label(Role::Slider, BAND);
        band.value()
    };
    assert_eq!(band(&running.harness).as_deref(), Some("0.0 dB"));
    running
        .harness
        .get_by_role_and_label(Role::Slider, BAND)
        .focus();
    running.harness.run_steps(SETTLE_FRAMES);
    for _ in 0..3 {
        running.harness.key_press(Key::ArrowUp);
        running.harness.run_steps(1);
    }
    assert_eq!(band(&running.harness).as_deref(), Some("+1.5 dB"));
    running.step_until_quiet().await;
    let sent = running.simulator.sent_lines();
    let mut sets = sent
        .iter()
        .map(|(_, line)| line.as_str())
        .filter(|line| line.starts_with("SSAEQLRSFRO"));
    let last = "SSAEQLRSFRO 500:500:500:500:515:500:500:500:500";
    assert_eq!(sets.next_back(), Some(last));
    assert_eq!(band(&running.harness).as_deref(), Some("+1.5 dB"));
}

impl Running {
    /// Clicks the button `text` once it is there and can be used, scrolled into view.
    async fn click_when_usable(&mut self, text: Text) {
        let label = english(text);
        self.step_until(|harness| {
            let buttons = harness.query_all_by_role_and_label(Role::Button, label);
            let mut buttons = buttons.filter(|button| !button.accesskit_node().is_disabled());
            buttons.next().is_some()
        })
        .await;
        self.harness.get_by_label(label).scroll_to_me();
        self.harness.run_steps(SETTLE_FRAMES);
        self.step_until_still(label);
        self.harness.get_by_label(label).click();
        self.harness.run_steps(SETTLE_FRAMES);
    }

    fn open_signal_tab(&mut self) {
        let tab = english(Text::TabSignal);
        self.harness.get_by_role_and_label(Role::Tab, tab).click();
        self.harness.run_steps(SETTLE_FRAMES);
    }

    fn left_by_cable_tests(&self) -> usize {
        let left = load_cable_tests(self.folder.path());
        left.expect("readable").len()
    }
}

/// The whole way by its buttons: the guide, the test, the window closed in its middle, the next
/// start with the old settings offered in the card, and the click that brings them back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_app_closed_during_a_cable_test_puts_the_settings_back_next_time() {
    let mut running = Running::online().await;
    running.simulator.inject_line("SIMPLAY");
    let before = running.simulator.hdmi_settings();
    running.open_signal_tab();
    for button in [
        Text::HdmiDiagnosticsOpen,
        Text::HdmiCableTestOpen,
        Text::HdmiCableStart,
    ] {
        running.click_when_usable(button).await;
    }
    let deadline = Instant::now() + WAIT_DEADLINE;
    while running.simulator.hdmi_test_sets().is_empty() {
        assert!(Instant::now() < deadline, "the test never started");
        running.harness.step();
        tokio::time::sleep(WAIT_SLICE).await;
    }
    assert_eq!(running.left_by_cable_tests(), 1);
    let Running {
        simulator,
        harness,
        folder,
        ..
    } = running;
    let mut harness = harness;
    harness.state_mut().close();
    drop(harness);

    let mut running = Running::start_in(folder, simulator);
    running.step_until(is_online).await;
    running.open_signal_tab();
    let is_offered = |harness: &Harness<'_, DenonApp>| {
        let notice = harness.query_by_label_contains("After a cable test");
        notice.is_some()
    };
    running.step_until(is_offered).await;
    running.step_until_quiet().await;
    assert_ne!(running.simulator.hdmi_settings(), before, "only offered");
    running.click_when_usable(Text::HdmiPutBack).await;
    running.step_until(|harness| !is_offered(harness)).await;
    assert_eq!(running.simulator.hdmi_settings(), before);
    assert_eq!(running.left_by_cable_tests(), 0);
}
