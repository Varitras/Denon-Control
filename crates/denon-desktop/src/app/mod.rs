//! The window: either the running dashboard or, when the app cannot start, a message window.

mod device_dialog;
mod discovery;
mod problem;
pub mod search;
mod session;

use std::fs;
use std::io::{self, ErrorKind};
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use denon_core::files::{
    CONFIGURATION_FILE, ConfigurationLoadError, DeviceChange, apply_changes, backup_file,
    create_configuration, load_configuration,
};
use denon_core::{Configuration, FoundReceiver};
use eframe::egui::{CentralPanel, Context, Ui};

use self::device_dialog::DeviceDialog;
use self::discovery::{DiscoveryState, Notice, Phase};
use self::problem::StartupProblem;
use self::search::{Discoverer, Lookup, LookupResult, SearchJob, Services};
use self::session::{Rename, Session};
use crate::Dashboard;
use crate::bridge::Bridge;
use crate::settings::load_state;
use crate::text::{Language, Text, system_language};
use crate::ui::discovery::{
    self as discovery_view, DiscoveryAction, DiscoveryView, NoticeView, RowKind,
};
use crate::ui::header;
use crate::ui::problem as problem_view;
use crate::ui::setup as setup_view;

/// The time of day a history entry shows.
const HISTORY_CLOCK_FORMAT: &str = "%H:%M:%S";

pub struct DenonApp {
    /// The executable's folder, where `config.toml` lives.
    folder: PathBuf,
    dashboard: Dashboard,
    content: Content,
    services: Services,
    /// The search opened from the device menu over the running dashboard.
    menu_search: Option<Search>,
    /// The question the device menu opened: a new name, or the confirmation of a removal.
    device_dialog: Option<DeviceDialog>,
}

enum Content {
    Running(Session),
    /// There is no `config.toml`: the search for receivers creates it.
    Setup(Box<Search>),
    /// The app could not start; no bridge exists.
    Failed(Failure),
    /// The window is closing and the receivers are disconnected.
    Closed,
}

struct Failure {
    problem: StartupProblem,
    /// Moving the unusable file aside failed when the user asked to set up again.
    backup_failed: bool,
    /// `config.toml` as it was when the problem was found; `None` without one. Set up again
    /// moves only this file aside: one repaired meanwhile is started with instead.
    seen: Option<Vec<u8>>,
}

impl Failure {
    fn new(problem: StartupProblem, seen: Option<Vec<u8>>) -> Self {
        Self {
            problem,
            backup_failed: false,
            seen,
        }
    }
}

struct Search {
    state: DiscoveryState,
    job: Option<SearchJob>,
    /// The text of the address field.
    address: String,
}

impl Search {
    fn new(state: DiscoveryState) -> Self {
        Self {
            state,
            job: None,
            address: String::new(),
        }
    }

    fn view(&self) -> DiscoveryView {
        let stage = match self.state.phase() {
            Phase::Idle => discovery_view::Stage::Idle,
            Phase::Searching => discovery_view::Stage::Searching,
            Phase::NothingFound => discovery_view::Stage::NothingFound,
            Phase::Listed(candidates) => discovery_view::Stage::Listed(
                candidates
                    .iter()
                    .map(|candidate| {
                        let (label, kind) = match &candidate.change {
                            None => (receiver_label(&candidate.receiver), RowKind::Configured),
                            Some(DeviceChange::Add(_)) => {
                                (receiver_label(&candidate.receiver), RowKind::New)
                            }
                            Some(DeviceChange::UpdateHost { name, .. }) => {
                                (name.clone(), RowKind::Moved)
                            }
                        };
                        discovery_view::Row {
                            host: candidate.receiver.host.clone(),
                            label,
                            checked: candidate.checked,
                            kind,
                        }
                    })
                    .collect(),
            ),
        };
        DiscoveryView {
            stage,
            confirming: self.state.is_confirming(),
            notice: self.state.notice().map(|notice| {
                let (text, detail) = notice.message();
                NoticeView { text, detail }
            }),
            can_search: self.state.can_search(),
            can_apply: self.state.can_apply(),
        }
    }

    fn start(
        &mut self,
        discoverer: Arc<dyn Discoverer>,
        lookup: Lookup,
        wake: impl FnOnce() + Send + 'static,
    ) {
        self.job = Some(SearchJob::spawn(discoverer, lookup, wake));
    }

    /// Carries out what only concerns the search itself; hands back the actions that touch the
    /// configuration file or leave the search.
    fn perform(
        &mut self,
        action: DiscoveryAction,
        discoverer: &Arc<dyn Discoverer>,
        ctx: &Context,
    ) -> Option<DiscoveryAction> {
        match action {
            DiscoveryAction::Search => {
                if self.state.begin_search() {
                    let lookup = Lookup::Search(self.state.configuration().cloned());
                    self.start(Arc::clone(discoverer), lookup, repaint_waker(ctx));
                }
            }
            DiscoveryAction::Toggle(host) => self.state.toggle(&host),
            DiscoveryAction::CheckAddress(text) => {
                if let Some(host) = self.state.begin_confirm(&text) {
                    self.start(
                        Arc::clone(discoverer),
                        Lookup::Confirm(host),
                        repaint_waker(ctx),
                    );
                }
            }
            DiscoveryAction::Apply | DiscoveryAction::Close => return Some(action),
        }
        None
    }

    /// Takes over the result of a finished lookup.
    fn collect(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        let Some(result) = job.poll() else {
            return;
        };
        self.job = None;
        match result {
            LookupResult::Found { found, addresses } => {
                self.state.finish_search(found, addresses);
            }
            LookupResult::Confirmed { host, receiver } => {
                self.state.finish_confirm(&host, receiver);
            }
        }
    }
}

fn receiver_label(receiver: &FoundReceiver) -> String {
    if receiver.name == receiver.model {
        return format!("{} ({})", receiver.model, receiver.host);
    }
    format!("{} - {} ({})", receiver.name, receiver.model, receiver.host)
}

impl DenonApp {
    /// Reads `config.toml` and the saved language from `folder` (the executable's folder) and
    /// connects to the configured receivers; the bridge calls `waker` when the window has
    /// something to collect. A missing `config.toml` opens the setup screen, any other problem
    /// the message window.
    pub fn start(folder: io::Result<PathBuf>, waker: impl Fn() + Send + Sync + 'static) -> Self {
        let services = Services::network(waker);
        match folder {
            Ok(folder) => Self::start_with(folder, services),
            Err(error) => {
                tracing::error!(%error, "the program's folder is not known");
                Self::without_folder(services)
            }
        }
    }

    /// `start` with the given lookups and connections instead of the network's.
    pub fn start_with(folder: PathBuf, services: Services) -> Self {
        let language = saved_language(&folder);
        Self {
            content: content_from_file(&folder, &services),
            dashboard: Dashboard::new(language, folder.clone()),
            folder,
            services,
            menu_search: None,
            device_dialog: None,
        }
    }

    /// Runs with an already started bridge; `start` is this with the configured receivers.
    /// `configuration` is what the bridge was started with. `services` serve the search from the
    /// device menu and the restart after it.
    pub fn with_bridge(
        folder: PathBuf,
        configuration: Configuration,
        bridge: Bridge,
        services: Services,
    ) -> Self {
        let language = saved_language(&folder);
        Self {
            content: running_or_failed(configuration, bridge, &folder),
            dashboard: Dashboard::new(language, folder.clone()),
            folder,
            services,
            menu_search: None,
            device_dialog: None,
        }
    }

    /// The message window, which then neither reads nor stores settings: an empty path would
    /// name the folder the app was started in.
    fn without_folder(services: Services) -> Self {
        Self {
            dashboard: Dashboard::new(system_language(), None),
            folder: PathBuf::new(),
            content: Content::Failed(Failure::new(StartupProblem::FolderUnknown, None)),
            services,
            menu_search: None,
            device_dialog: None,
        }
    }

    /// Runs before each frame: collects what the receivers reported and lets the models act on
    /// elapsed time.
    pub fn update_state(&mut self, ctx: &Context) {
        if let Some(search) = &mut self.menu_search {
            search.collect();
        }
        let session = match &mut self.content {
            Content::Running(session) => session,
            Content::Setup(search) => {
                search.collect();
                return;
            }
            Content::Failed(_) | Content::Closed => return,
        };
        let now = ctx.input(|input| input.time);
        let loud = self.dashboard.view.loud;
        session.receive();
        session.tick(now, &history_clock(), loud);
        for (device, entry) in session.take_paused_undos() {
            self.dashboard.undo_again(device, entry);
        }
        request_repaint_at_deadline(ctx, session, now);
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        let app_dialog_open = self.device_dialog.is_some() || self.menu_search.is_some();
        self.dashboard.set_app_dialog_open(app_dialog_open);
        match &mut self.content {
            Content::Running(session) => {
                let dashboard = &mut self.dashboard;
                let requests = CentralPanel::default()
                    .show(ui, |ui| dashboard.show(ui, session.models()))
                    .inner;
                let now = ui.input(|input| input.time);
                let clock = history_clock();
                session.dispatch(requests, now, &clock, dashboard.view.loud);
                for undo in dashboard.take_undo_requests() {
                    session.start_undo(undo, now, &clock, dashboard.view.loud);
                }
                if let Some((device, notice)) = dashboard.take_undo_notice() {
                    session.note_undo(&device, notice);
                    ui.ctx().request_repaint();
                }
                let paused = session.take_paused_undos();
                if !paused.is_empty() {
                    // Planned again in the next frame, which nothing else would draw.
                    ui.ctx().request_repaint();
                }
                for (device, entry) in paused {
                    dashboard.undo_again(device, entry);
                }
                for (device, token) in dashboard.take_ended_history_batches() {
                    session.close_history_batch(&device, token);
                }
                if let Some(device) = dashboard.take_hdmi_card_drawn() {
                    session.hdmi_card_drawn(&device, now);
                }
                if let Some((device, kinds)) = dashboard.take_setup_values_drawn() {
                    session.setup_values_drawn(&device, &kinds, now);
                }
                if let Some(device) = dashboard.take_dirac_read_request() {
                    session.read_dirac_slots(&device);
                }
                for device in dashboard.take_input_setup_closes() {
                    session.forget_input_setup(&device);
                }
                for device in dashboard.take_speaker_setup_closes() {
                    session.forget_speaker_setup(&device);
                }
                for device in dashboard.take_graphic_eq_closes() {
                    session.close_graphic_eq(&device);
                }
                if let Some(device) = dashboard.take_graphic_eq_opened() {
                    session.open_graphic_eq(&device);
                }
                if let Some(device) = dashboard.take_hdmi_diagnostics_close() {
                    session.close_hdmi_diagnostics(&device);
                }
                if let Some(device) = dashboard.take_hdmi_diagnostics_opened() {
                    session.open_hdmi_diagnostics(&device);
                }
                for (device, kind) in dashboard.take_setup_value_read_ends() {
                    session.forget_setup_value_read(&device, kind);
                }
                if let Some((device, kind)) = dashboard.take_setup_value_read_request() {
                    session.read_setup_value(&device, kind);
                }
                if let Some(device) = dashboard.take_speaker_setup_read_request() {
                    session.read_speaker_setup(&device);
                }
                if let Some(device) = dashboard.take_input_setup_read_request() {
                    session.read_input_setup(&device);
                }
                // A window closed and opened again in one frame reads anew.
                if let Some(device) = dashboard.take_overview_close() {
                    session.close_overview(&device);
                }
                if let Some((device, scope)) = dashboard.take_overview_read_request() {
                    session.read_overview(&device, scope);
                }
                if let Some((device, defaults)) = dashboard.take_input_defaults_request() {
                    session.set_input_defaults(&device, defaults, now, &clock);
                }
                // First: with another receiver shown, its library is read in the same frame.
                for device in dashboard.take_library_closes() {
                    session.close_library(&device);
                }
                if let Some((device, section)) = dashboard.take_library_request() {
                    session.read_library(&device, section);
                }
                if let Some((device, read)) = dashboard.take_sources_request() {
                    session.read_sources(&device, read);
                }
                if let Some((device, addresses)) = dashboard.take_library_pictures() {
                    session.show_library_pictures(&device, addresses);
                }
                request_repaint_at_deadline(ui.ctx(), session, now);
            }
            Content::Setup(search) => {
                self.dashboard.apply_appearance(ui.ctx());
                self.dashboard.follow_keyboard_zoom(ui.ctx());
                let language = self.dashboard.view.language;
                if search.state.phase() == &Phase::Idle {
                    let discoverer = &self.services.discoverer;
                    search.perform(DiscoveryAction::Search, discoverer, ui.ctx());
                }
                let view = search.view();
                let (chosen, actions) = CentralPanel::default()
                    .show(ui, |ui| {
                        let chosen = header::language_bar(ui, language);
                        (
                            chosen,
                            setup_view::show(ui, language, &view, &mut search.address),
                        )
                    })
                    .inner;
                self.choose_language(chosen);
                self.handle_setup(actions, ui.ctx());
            }
            Content::Failed(failure) => {
                self.dashboard.apply_appearance(ui.ctx());
                self.dashboard.follow_keyboard_zoom(ui.ctx());
                let language = self.dashboard.view.language;
                let notice = failure.backup_failed.then_some(Text::SetupBackupFailed);
                let view = failure.problem.view(notice);
                let (chosen, set_up) = CentralPanel::default()
                    .show(ui, |ui| {
                        let chosen = header::language_bar(ui, language);
                        (chosen, problem_view::show(ui, language, &view))
                    })
                    .inner;
                self.choose_language(chosen);
                if set_up {
                    self.set_up_again();
                }
            }
            Content::Closed => {}
        }
        self.show_menu_search(ui.ctx());
        self.show_device_dialog(ui.ctx());
    }

    fn choose_language(&mut self, chosen: Option<Language>) {
        if let Some(language) = chosen {
            self.dashboard.change_language(language);
        }
    }

    /// Moves the unusable `config.toml` aside as a backup and opens the setup screen. A file
    /// changed since the message is started with like at a normal start instead, so a repaired
    /// file is not moved aside. A file that vanished meanwhile needs no backup; any other failure
    /// keeps the message window.
    fn set_up_again(&mut self) {
        let path = self.folder.join(CONFIGURATION_FILE);
        let Content::Failed(failure) = &self.content else {
            return;
        };
        if fs::read(&path).ok() != failure.seen {
            self.content = content_from_file(&self.folder, &self.services);
            return;
        }
        let outcome = backup_file(&path);
        let vanished = outcome
            .as_ref()
            .is_err_and(|error| error.kind() == ErrorKind::NotFound);
        if let (Err(error), false) = (&outcome, vanished) {
            tracing::error!(%error, "cannot move the unusable configuration aside");
            if let Content::Failed(failure) = &mut self.content {
                failure.backup_failed = true;
            }
            return;
        }
        self.open_setup();
    }

    fn handle_setup(&mut self, actions: Vec<DiscoveryAction>, ctx: &Context) {
        for action in actions {
            let Content::Setup(search) = &mut self.content else {
                return;
            };
            let discoverer = &self.services.discoverer;
            if search.perform(action, discoverer, ctx) == Some(DiscoveryAction::Apply) {
                self.apply_search();
            }
        }
    }

    /// Opens the search when the device menu asked for it, and draws it while it is open.
    fn show_menu_search(&mut self, ctx: &Context) {
        if self.dashboard.take_search_request() {
            self.open_menu_search(ctx);
        }
        let Some(search) = &mut self.menu_search else {
            return;
        };
        let language = self.dashboard.view.language;
        let view = search.view();
        let actions = discovery_view::modal(ctx, language, &view, &mut search.address);
        self.handle_menu_search(actions, ctx);
    }

    /// Compares the receivers on the network with the file as it is now, so the search starts at
    /// once; a file that cannot be read is reported in the search itself.
    fn open_menu_search(&mut self, ctx: &Context) {
        let running = matches!(self.content, Content::Running(_));
        if !running || self.menu_search.is_some() {
            return;
        }
        let path = self.folder.join(CONFIGURATION_FILE);
        let search = match load_configuration(&path) {
            Ok(configuration) => {
                let mut search = Search::new(DiscoveryState::editing(configuration));
                search.perform(DiscoveryAction::Search, &self.services.discoverer, ctx);
                search
            }
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read for the search");
                Search::new(DiscoveryState::unreadable())
            }
        };
        self.menu_search = Some(search);
    }

    fn handle_menu_search(&mut self, actions: Vec<DiscoveryAction>, ctx: &Context) {
        for action in actions {
            let Some(search) = &mut self.menu_search else {
                return;
            };
            match search.perform(action, &self.services.discoverer, ctx) {
                Some(DiscoveryAction::Apply) => self.apply_menu_search(),
                Some(DiscoveryAction::Close) => self.menu_search = None,
                Some(_) | None => {}
            }
        }
    }

    /// Edits `config.toml` with the checked changes and, once that worked, restarts the bridge
    /// with the configuration that was written. The changes were planned against the file as the
    /// search saw it; a file that differs now is refused and compared again by the next search.
    /// Whatever fails leaves the file and the running dashboard as they were.
    fn apply_menu_search(&mut self) {
        let Some(search) = &mut self.menu_search else {
            return;
        };
        let changes = search.state.checked_changes();
        if changes.is_empty() {
            return;
        }
        let path = self.folder.join(CONFIGURATION_FILE);
        let current = match load_configuration(&path) {
            Ok(current) => current,
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read");
                search.state.apply_failed(Notice::ConfigurationUnreadable);
                return;
            }
        };
        if search.state.configuration() != Some(&current) {
            search.state = DiscoveryState::editing(current);
            search.state.apply_failed(Notice::ConfigurationChanged);
            return;
        }
        match apply_changes(&path, &changes) {
            Ok(written) => {
                let shown = self.shown_device();
                self.restart(written, shown, None);
            }
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be edited");
                search.state.apply_failed(Notice::EditFailed);
            }
        }
    }

    /// Replaces the bridge: the old one is shut down first (up to the shutdown deadline), because
    /// a receiver may allow a single Telnet client; if an old connection outlives the deadline
    /// the new ones retry until it has ended. Open notices and pending requests of the old
    /// models are dropped with them; the history of each receiver the new configuration still
    /// lists goes on, under its new name after `rename`.
    fn restart(
        &mut self,
        configuration: Configuration,
        shown: Option<String>,
        rename: Option<Rename>,
    ) {
        let names = device_names(&configuration);
        let mut histories = Vec::new();
        if let Content::Running(mut session) = mem::replace(&mut self.content, Content::Closed) {
            histories = session.take_histories(&configuration, rename.as_ref());
            session.shutdown();
        }
        let bridge = (self.services.launcher)(configuration.clone());
        self.content = running_or_failed(configuration, bridge, &self.folder);
        if let Content::Running(session) = &mut self.content {
            session.continue_histories(histories);
        }
        self.dashboard.forget_undos();
        let index = shown
            .and_then(|name| names.iter().position(|candidate| *candidate == name))
            .unwrap_or(0);
        self.dashboard.select(index);
        self.menu_search = None;
        self.device_dialog = None;
    }

    /// Shuts the connections down and opens the setup screen with a fresh search.
    fn open_setup(&mut self) {
        if let Content::Running(session) = mem::replace(&mut self.content, Content::Closed) {
            session.shutdown();
        }
        self.menu_search = None;
        self.device_dialog = None;
        self.content = Content::Setup(Box::new(Search::new(DiscoveryState::new())));
        self.dashboard.forget_undos();
    }

    fn shown_device(&self) -> Option<String> {
        let Content::Running(session) = &self.content else {
            return None;
        };
        let model = session.models().get(self.dashboard.selected)?;
        Some(model.name.clone())
    }

    /// Writes `config.toml` from the checked receivers and starts the dashboard like a normal
    /// start. A file that appeared since the window opened is never overwritten.
    fn apply_search(&mut self) {
        let Content::Setup(search) = &mut self.content else {
            return;
        };
        let receivers = search.state.checked_receivers();
        if receivers.is_empty() {
            return;
        }
        let path = self.folder.join(CONFIGURATION_FILE);
        if let Err(error) = create_configuration(&path, &receivers) {
            tracing::error!(%error, "the configuration cannot be written");
            let notice = match error.kind() {
                ErrorKind::AlreadyExists => Notice::ConfigurationAppeared,
                _ => Notice::WriteFailed,
            };
            search.state.apply_failed(notice);
            return;
        }
        match load_configuration(&path) {
            Ok(configuration) => {
                let bridge = (self.services.launcher)(configuration.clone());
                self.content = running_or_failed(configuration, bridge, &self.folder);
            }
            Err(error) => {
                tracing::error!(%error, "the configuration just written cannot be used");
                let problem = StartupProblem::SettingsUnusable;
                self.content = Content::Failed(Failure::new(problem, fs::read(&path).ok()));
            }
        }
    }

    /// Disconnects from the receivers.
    pub fn close(&mut self) {
        match mem::replace(&mut self.content, Content::Closed) {
            Content::Running(session) => session.shutdown(),
            Content::Setup(_) | Content::Failed(_) | Content::Closed => {}
        }
    }
}

impl eframe::App for DenonApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.update_state(ctx);
        self.dashboard.follow_window(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        self.dashboard.store_window();
        self.close();
    }
}

/// The time of day the history shows for a change sent now.
fn history_clock() -> String {
    jiff::ZonedDateTime::now()
        .strftime(HISTORY_CLOCK_FORMAT)
        .to_string()
}

/// A repaint is requested only for a reason: a deadline of a model. Everything else wakes the
/// window itself (input, the bridge's waker).
fn request_repaint_at_deadline(ctx: &Context, session: &Session, now: f64) {
    if let Some(delay) = session.repaint_delay(now) {
        ctx.request_repaint_after(delay);
    }
}

fn repaint_waker(ctx: &Context) -> impl FnOnce() + Send + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

/// What `config.toml` in `folder` starts: the dashboard, the setup screen when there is no
/// file, or the message window.
fn content_from_file(folder: &Path, services: &Services) -> Content {
    let path = folder.join(CONFIGURATION_FILE);
    match load_configuration(&path) {
        Ok(configuration) => {
            let bridge = (services.launcher)(configuration.clone());
            running_or_failed(configuration, bridge, folder)
        }
        Err(ConfigurationLoadError::Missing { .. }) => {
            Content::Setup(Box::new(Search::new(DiscoveryState::new())))
        }
        Err(error) => {
            tracing::error!(%error, "the configuration cannot be used");
            let problem = StartupProblem::SettingsUnusable;
            Content::Failed(Failure::new(problem, fs::read(&path).ok()))
        }
    }
}

/// The dashboard when every configured device could start a connection, otherwise the message
/// window naming those that could not.
fn running_or_failed(configuration: Configuration, bridge: Bridge, folder: &Path) -> Content {
    let session = Session::new(bridge, configuration, folder.to_path_buf());
    let unstarted = session.unstarted();
    if unstarted.is_empty() {
        return Content::Running(session);
    }
    tracing::error!(
        ?unstarted,
        "no connection could be started for these devices"
    );
    session.shutdown();
    let seen = fs::read(folder.join(CONFIGURATION_FILE)).ok();
    Content::Failed(Failure::new(StartupProblem::SettingsUnusable, seen))
}

fn saved_language(folder: &Path) -> Language {
    load_state(folder).language.unwrap_or_else(system_language)
}

fn device_names(configuration: &Configuration) -> Vec<String> {
    configuration
        .devices
        .iter()
        .map(|device| device.name.clone())
        .collect()
}
