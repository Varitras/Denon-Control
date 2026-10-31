//! Renaming and removing the shown device: the dialog's state and what the app does with its
//! answer. Both edit `config.toml` through the core and then restart the bridge like the
//! receiver search does.

use denon_core::Configuration;
use denon_core::files::{
    CONFIGURATION_FILE, NameProblem, backup_configuration, check_device_name, load_configuration,
    remove_device, rename_device,
};
use eframe::egui::Context;

use super::discovery::Notice;
use super::{Content, DenonApp, device_names};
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
    /// The file as it was when the dialog opened; a file that differs at apply is refused.
    loaded: Option<Configuration>,
}

impl DeviceDialog {
    fn new(
        kind: DialogKind,
        device: String,
        last_device: bool,
        loaded: Option<Configuration>,
    ) -> Self {
        let notice = loaded.is_none().then_some(Notice::ConfigurationUnreadable);
        Self {
            kind,
            name: device.clone(),
            device,
            notice,
            focus_pending: true,
            last_device,
            loaded,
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
        let loaded = match load_configuration(&self.folder.join(CONFIGURATION_FILE)) {
            Ok(loaded) => Some(loaded),
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read for the dialog");
                None
            }
        };
        self.device_dialog = Some(DeviceDialog::new(kind, device, last_device, loaded));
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

    /// Edits `config.toml` and restarts with what was written. The dialog was opened against the
    /// devices the dashboard shows; a file that lists others now is refused. Whatever fails
    /// leaves the file and the running dashboard as they were.
    fn apply_device_dialog(&mut self, names: &[String]) {
        let Some(dialog) = &self.device_dialog else {
            return;
        };
        if dialog.problem(names).is_some() {
            return;
        }
        let (kind, device) = (dialog.kind, dialog.device.clone());
        let new_name = dialog.name.trim().to_owned();
        let path = self.folder.join(CONFIGURATION_FILE);
        let loaded = dialog.loaded.clone();
        match load_configuration(&path) {
            Err(error) => {
                tracing::error!(%error, "the configuration cannot be read");
                self.dialog_failed(Notice::ConfigurationUnreadable);
                return;
            }
            Ok(current) if Some(&current) != loaded.as_ref() || device_names(&current) != names => {
                self.dialog_failed(Notice::DialogConfigurationChanged);
                return;
            }
            Ok(_) => {}
        }
        let outcome = match kind {
            DialogKind::Rename => {
                rename_device(&path, &device, &new_name).map(|written| (written, Some(new_name)))
            }
            DialogKind::Remove if names.len() == 1 => {
                self.remove_last_device(&path);
                return;
            }
            DialogKind::Remove => remove_device(&path, &device).map(|written| (written, None)),
        };
        match outcome {
            Ok((written, shown)) => self.restart(written, shown),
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
