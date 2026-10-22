//! The window: either the running dashboard or, when the app cannot start, a message window.

mod problem;
mod session;

use std::io;
use std::mem;
use std::path::PathBuf;

use denon_core::Configuration;
use denon_core::files::{CONFIGURATION_FILE, load_configuration};
use eframe::egui::{CentralPanel, Context, Ui};

use self::problem::StartupProblem;
use self::session::Session;
use crate::Dashboard;
use crate::bridge::Bridge;
use crate::settings::load_state;
use crate::text::{Language, system_language};
use crate::ui::problem as problem_view;

pub struct DenonApp {
    dashboard: Dashboard,
    content: Content,
}

enum Content {
    Running(Session),
    /// The app could not start; no bridge exists.
    Failed(StartupProblem),
    /// The window is closing and the receivers are disconnected.
    Closed,
}

impl DenonApp {
    /// Reads `config.toml` and the saved language from `folder` (the executable's folder) and
    /// connects to the configured receivers; the bridge calls `waker` when the window has
    /// something to collect. Any problem becomes the message window.
    pub fn start(folder: io::Result<PathBuf>, waker: impl Fn() + Send + Sync + 'static) -> Self {
        let folder = match folder {
            Ok(folder) => folder,
            Err(error) => {
                let problem = StartupProblem::FolderUnknown(error);
                return Self::failed(PathBuf::new(), system_language(), problem);
            }
        };
        match load_configuration(&folder.join(CONFIGURATION_FILE)) {
            Ok(configuration) => {
                let names = device_names(&configuration);
                let bridge = Bridge::start(configuration, waker);
                Self::with_bridge(folder, &names, bridge)
            }
            Err(error) => {
                let language = saved_language(&folder);
                Self::failed(folder, language, StartupProblem::Configuration(error))
            }
        }
    }

    /// Runs with an already started bridge; `start` is this with the configured receivers.
    pub fn with_bridge(folder: PathBuf, device_names: &[String], bridge: Bridge) -> Self {
        let language = saved_language(&folder);
        let session = Session::new(bridge, device_names);
        let unstarted = session.unstarted(device_names);
        if unstarted.is_empty() {
            return Self {
                dashboard: Dashboard::new(language, folder),
                content: Content::Running(session),
            };
        }
        tracing::error!(
            ?unstarted,
            "no connection could be started for these devices"
        );
        session.shutdown();
        Self::failed(
            folder,
            language,
            StartupProblem::DevicesNotStarted(unstarted),
        )
    }

    fn failed(folder: PathBuf, language: Language, problem: StartupProblem) -> Self {
        Self {
            dashboard: Dashboard::new(language, folder),
            content: Content::Failed(problem),
        }
    }

    /// Runs before each frame: collects what the receivers reported and lets the models act on
    /// elapsed time.
    pub fn update_state(&mut self, ctx: &Context) {
        let Content::Running(session) = &mut self.content else {
            return;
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
            Content::Failed(problem) => {
                self.dashboard.follow_system_theme(ui.ctx());
                let message = problem.message();
                CentralPanel::default().show(ui, |ui| problem_view::show(ui, &message));
            }
            Content::Closed => {}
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
