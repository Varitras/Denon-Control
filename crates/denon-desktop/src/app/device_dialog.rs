//! Renaming and removing the shown device: the dialog's state and what the app does with its
//! answer. Both edit `config.toml` through the core and then restart the bridge like the
//! receiver search does.

use denon_core::files::{
    CONFIGURATION_FILE, NameProblem, backup_configuration, check_device_name, load_configuration,
    remove_device, rename_device,
};
use eframe::egui::Context;

use super::discovery::Notice;
use super::session::Rename;
use super::{Content, DenonApp};
use crate::text::Text;
use crate::ui::device_dialog::{self as dialog_view, DialogAction, DialogKind, DialogView};
use crate::ui::discovery::NoticeView;

pub(super) struct DeviceDialog {
    kind: DialogKind,
    device: String,
    /// The text of the name field.
    name: String,
    notice: Option<Notice>,
    focus_pending: bool,
    last_device: bool,
}

impl DeviceDialog {
    fn new(kind: DialogKind, device: String, last_device: bool, notice: Option<Notice>) -> Self {
        Self {
            kind,
            name: device.clone(),
            device,
            notice,
            focus_pending: true,
            last_device,
        }
    }

    /// Why the typed name cannot be used; a removal has no name.
    fn problem(&self, names: &[String]) -> Option<NameProblem> {
        if self.kind == DialogKind::Remove {
            return None;
        }
        check_device_name(names, &self.device, &self.name).err()
    }

    fn view(&mut self, names: &[String]) -> DialogView {
        let problem = self.problem(names).map(|problem| match problem {
            NameProblem::Empty => Text::NameEmpty,
            NameProblem::Reserved => Text::NameReserved,
            NameProblem::Taken => Text::NameTaken,
        });
        DialogView {
            kind: self.kind,
            device: self.device.clone(),
            problem,
            notice: self.notice.as_ref().map(|notice| {
                let (text, detail) = notice.message();
                NoticeView { text, detail }
            }),
            last_device: self.last_device,
            request_focus: std::mem::take(&mut self.focus_pending),
        }
    }
}

impl DenonApp {
    /// Opens the dialog when the device menu asked for it, and draws it while it is open.
    pub(super) fn show_device_dialog(&mut self, ctx: &Context) {
        if let Some(kind) = self.dashboard.take_dialog_request() {
            self.open_device_dialog(kind);
        }
        let names = self.session_names();
        let language = self.dashboard.view.language;
        let Some(dialog) = &mut self.device_dialog else {
            return;
        };
        let view = dialog.view(&names);
        let actions = dialog_view::show(ctx, language, &view, &mut dialog.name);
        for action in actions {
            match action {
                DialogAction::Apply => self.apply_device_dialog(&names),
                DialogAction::Close => self.device_dialog = None,
            }
        }
    }

    fn open_device_dialog(&mut self, kind: DialogKind) {
        let names = self.session_names();
        let free = self.menu_search.is_none() && self.device_dialog.is_none();
        let Some(device) = self.shown_device().filter(|_| free) else {
            return;
        };
        let last_device = names.len() == 1;
        let notice = match load_configuration(&self.folder.join(CONFIGURATION_FILE)) {
            Ok(_) => None,
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read for the dialog");
                Some(Notice::ConfigurationUnreadable)
            }
        };
        self.device_dialog = Some(DeviceDialog::new(kind, device, last_device, notice));
    }

    /// The names the running dashboard shows, in tab order.
    fn session_names(&self) -> Vec<String> {
        let Content::Running(session) = &self.content else {
            return Vec::new();
        };
        session
            .models()
            .iter()
            .map(|model| model.name.clone())
            .collect()
    }

    /// Edits `config.toml` and restarts with what was written. The edit is meant for the devices
    /// the dashboard runs with: a file that differs from what the running dashboard was started
    /// with is refused, also when it changed before the dialog opened. A name confirmed unchanged
    /// only closes the dialog. Whatever fails leaves the file and the running dashboard as they
    /// were.
    fn apply_device_dialog(&mut self, names: &[String]) {
        let Some(dialog) = &self.device_dialog else {
            return;
        };
        if dialog.problem(names).is_some() {
            return;
        }
        let (kind, device) = (dialog.kind, dialog.device.clone());
        let new_name = dialog.name.trim().to_owned();
        if kind == DialogKind::Rename && new_name == device {
            self.device_dialog = None;
            return;
        }
        let Content::Running(session) = &self.content else {
            return;
        };
        let path = self.folder.join(CONFIGURATION_FILE);
        match load_configuration(&path) {
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read");
                self.dialog_failed(Notice::ConfigurationUnreadable);
                return;
            }
            Ok(current) if &current != session.configuration() => {
                self.dialog_failed(Notice::DialogConfigurationChanged);
                return;
            }
            Ok(_) => {}
        }
        let outcome = match kind {
            DialogKind::Rename => rename_device(&path, &device, &new_name).map(|written| {
                let rename = Rename {
                    from: device,
                    to: new_name.clone(),
                };
                (written, Some(new_name), Some(rename))
            }),
            DialogKind::Remove if names.len() == 1 => {
                self.remove_last_device(&path);
                return;
            }
            DialogKind::Remove => {
                remove_device(&path, &device).map(|written| (written, None, None))
            }
        };
        match outcome {
            Ok((written, shown, rename)) => self.restart(written, shown, rename),
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be edited");
                self.dialog_failed(Notice::EditFailed);
            }
        }
    }

    /// A configuration cannot be empty: the file is moved aside and the setup takes over.
    fn remove_last_device(&mut self, path: &std::path::Path) {
        match backup_configuration(path) {
            Ok(_) => self.open_setup(),
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be moved aside");
                self.dialog_failed(Notice::EditFailed);
            }
        }
    }

    fn dialog_failed(&mut self, notice: Notice) {
        if let Some(dialog) = &mut self.device_dialog {
            dialog.notice = Some(notice);
        }
    }
}
