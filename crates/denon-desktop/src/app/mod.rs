//! The window: either the running dashboard or, when the app cannot start, a message window.

mod discovery;
mod problem;
pub mod search;
mod session;

use std::io::{self, ErrorKind};
use std::mem;
use std::path::PathBuf;

use denon_core::files::{
    CONFIGURATION_FILE, ConfigurationLoadError, create_configuration, load_configuration,
};
use denon_core::{Configuration, FoundReceiver};
use eframe::egui::{CentralPanel, Context, Ui};

use self::discovery::{DiscoveryState, Notice, Phase};
use self::problem::StartupProblem;
use self::search::{Lookup, LookupResult, SearchJob, Services};
use self::session::Session;
use crate::Dashboard;
use crate::bridge::Bridge;
use crate::settings::load_state;
use crate::text::{Language, system_language};
use crate::ui::discovery::{self as discovery_view, DiscoveryAction, DiscoveryView, NoticeView};
use crate::ui::problem as problem_view;

pub struct DenonApp {
    /// The executable's folder, where `config.toml` lives.
    folder: PathBuf,
    dashboard: Dashboard,
    content: Content,
}

enum Content {
    Running(Session),
    /// The app could not start; no bridge exists.
    Failed(Failure),
    /// The window is closing and the receivers are disconnected.
    Closed,
}

/// Why the app is not running, and, when `config.toml` is missing, the search that can fix it.
struct Failure {
    problem: StartupProblem,
    search: Option<Box<Search>>,
}

impl Failure {
    fn without_search(problem: StartupProblem) -> Self {
        Self {
            problem,
            search: None,
        }
    }
}

struct Search {
    state: DiscoveryState,
    job: Option<SearchJob>,
    /// The text of the address field.
    address: String,
    services: Services,
}

impl Search {
    fn new(services: Services) -> Self {
        Self {
            state: DiscoveryState::new(),
            job: None,
            address: String::new(),
            services,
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
                    .map(|candidate| discovery_view::Row {
                        host: candidate.receiver.host.clone(),
                        label: receiver_label(&candidate.receiver),
                        checked: candidate.checked,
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
            can_apply: self.state.can_apply(),
        }
    }

    fn start(&mut self, lookup: Lookup, wake: impl FnOnce() + Send + 'static) {
        let discoverer = self.services.discoverer.clone();
        self.job = Some(SearchJob::spawn(discoverer, lookup, wake));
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
            LookupResult::Found(found) => self.state.finish_search(found),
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
    /// something to collect. Any problem becomes the message window.
    pub fn start(folder: io::Result<PathBuf>, waker: impl Fn() + Send + Sync + 'static) -> Self {
        let folder = match folder {
            Ok(folder) => folder,
            Err(error) => {
                let failure = Failure::without_search(StartupProblem::FolderUnknown(error));
                return Self::failed(PathBuf::new(), system_language(), failure);
            }
        };
        match load_configuration(&folder.join(CONFIGURATION_FILE)) {
            Ok(configuration) => {
                let names = device_names(&configuration);
                let bridge = Bridge::start(configuration, waker);
                Self::with_bridge(folder, &names, bridge)
            }
            Err(ConfigurationLoadError::Missing { .. }) => {
                Self::missing_configuration(folder, Services::network(waker))
            }
            Err(error) => {
                let language = saved_language(&folder);
                let problem = StartupProblem::Configuration(error);
                Self::failed(folder, language, Failure::without_search(problem))
            }
        }
    }

    /// The message window for a missing `config.toml`, with the search for receivers that can
    /// create it; `start` is this with the real network.
    pub fn missing_configuration(folder: PathBuf, services: Services) -> Self {
        let language = saved_language(&folder);
        let path = folder.join(CONFIGURATION_FILE);
        let failure = Failure {
            problem: StartupProblem::Configuration(ConfigurationLoadError::Missing { path }),
            search: Some(Box::new(Search::new(services))),
        };
        Self::failed(folder, language, failure)
    }

    /// Runs with an already started bridge; `start` is this with the configured receivers.
    pub fn with_bridge(folder: PathBuf, device_names: &[String], bridge: Bridge) -> Self {
        let language = saved_language(&folder);
        Self {
            content: running_or_failed(device_names, bridge),
            dashboard: Dashboard::new(language, folder.clone()),
            folder,
        }
    }

    fn failed(folder: PathBuf, language: Language, failure: Failure) -> Self {
        Self {
            dashboard: Dashboard::new(language, folder.clone()),
            folder,
            content: Content::Failed(failure),
        }
    }

    /// Runs before each frame: collects what the receivers reported and lets the models act on
    /// elapsed time.
    pub fn update_state(&mut self, ctx: &Context) {
        let session = match &mut self.content {
            Content::Running(session) => session,
            Content::Failed(failure) => {
                if let Some(search) = &mut failure.search {
                    search.collect();
                }
                return;
            }
            Content::Closed => return,
        };
        let now = ctx.input(|input| input.time);
        let loud = self.dashboard.view.loud;
        session.receive();
        session.tick(now, loud);
        request_repaint_at_deadline(ctx, session, now);
    }

    pub fn draw(&mut self, ui: &mut Ui) {
        match &mut self.content {
            Content::Running(session) => {
                let dashboard = &mut self.dashboard;
                let requests = CentralPanel::default()
                    .show(ui, |ui| dashboard.show(ui, session.models()))
                    .inner;
                let now = ui.input(|input| input.time);
                session.dispatch(requests, now, dashboard.view.loud);
                request_repaint_at_deadline(ui.ctx(), session, now);
            }
            Content::Failed(failure) => {
                self.dashboard.follow_system_theme(ui.ctx());
                let message = failure.problem.message();
                let language = self.dashboard.view.language;
                let search = &mut failure.search;
                let actions = CentralPanel::default()
                    .show(ui, |ui| {
                        problem_view::show(ui, &message, |ui| search_section(ui, language, search))
                    })
                    .inner;
                self.handle_search(actions, ui.ctx());
            }
            Content::Closed => {}
        }
    }

    fn handle_search(&mut self, actions: Vec<DiscoveryAction>, ctx: &Context) {
        for action in actions {
            let Content::Failed(Failure {
                search: Some(search),
                ..
            }) = &mut self.content
            else {
                return;
            };
            let waker = repaint_waker(ctx);
            match action {
                DiscoveryAction::Search => {
                    if search.state.begin_search() {
                        search.start(Lookup::Search, waker);
                    }
                }
                DiscoveryAction::Toggle(host) => search.state.toggle(&host),
                DiscoveryAction::CheckAddress(text) => {
                    if let Some(host) = search.state.begin_confirm(&text) {
                        search.start(Lookup::Confirm(host), waker);
                    }
                }
                DiscoveryAction::Apply => self.apply_search(),
            }
        }
    }

    /// Writes `config.toml` from the checked receivers and starts the dashboard like a normal
    /// start. A file that appeared since the window opened is never overwritten.
    fn apply_search(&mut self) {
        let Content::Failed(Failure {
            problem,
            search: Some(search),
        }) = &mut self.content
        else {
            return;
        };
        let receivers = search.state.checked_receivers();
        if receivers.is_empty() {
            return;
        }
        let path = self.folder.join(CONFIGURATION_FILE);
        if let Err(error) = create_configuration(&path, &receivers) {
            let notice = match error.kind() {
                ErrorKind::AlreadyExists => Notice::ConfigurationAppeared,
                _ => Notice::WriteFailed(error.to_string()),
            };
            search.state.apply_failed(notice);
            return;
        }
        match load_configuration(&path) {
            Ok(configuration) => {
                let names = device_names(&configuration);
                let bridge = (search.services.launcher)(configuration);
                self.content = running_or_failed(&names, bridge);
            }
            Err(error) => *problem = StartupProblem::Configuration(error),
        }
    }

    /// Disconnects from the receivers.
    pub fn close(&mut self) {
        match mem::replace(&mut self.content, Content::Closed) {
            Content::Running(session) => session.shutdown(),
            Content::Failed(_) | Content::Closed => {}
        }
    }
}

impl eframe::App for DenonApp {
    fn logic(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.update_state(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        self.close();
    }
}

/// A repaint is requested only for a reason: a deadline of a model. Everything else wakes the
/// window itself (input, the bridge's waker).
fn request_repaint_at_deadline(ctx: &Context, session: &Session, now: f64) {
    if let Some(delay) = session.repaint_delay(now) {
        ctx.request_repaint_after(delay);
    }
}

/// Draws the search section when the window can search.
fn search_section(
    ui: &mut Ui,
    language: Language,
    search: &mut Option<Box<Search>>,
) -> Vec<DiscoveryAction> {
    let Some(search) = search else {
        return Vec::new();
    };
    let view = search.view();
    discovery_view::show(ui, language, &view, &mut search.address)
}

fn repaint_waker(ctx: &Context) -> impl FnOnce() + Send + 'static {
    let ctx = ctx.clone();
    move || ctx.request_repaint()
}

/// The dashboard when every configured device could start a connection, otherwise the message
/// window naming those that could not.
fn running_or_failed(device_names: &[String], bridge: Bridge) -> Content {
    let session = Session::new(bridge, device_names);
    let unstarted = session.unstarted(device_names);
    if unstarted.is_empty() {
        return Content::Running(session);
    }
    tracing::error!(
        ?unstarted,
        "no connection could be started for these devices"
    );
    session.shutdown();
    let problem = StartupProblem::DevicesNotStarted(unstarted);
    Content::Failed(Failure::without_search(problem))
}

fn saved_language(folder: &std::path::Path) -> Language {
    load_state(folder).language.unwrap_or_else(system_language)
}

fn device_names(configuration: &Configuration) -> Vec<String> {
    configuration
        .devices
        .iter()
        .map(|device| device.name.clone())
        .collect()
}
