//! The questions the device menu asks before it changes the configuration: a new name, or the
//! confirmation of a removal. Draws a view and reports actions; the app validates and edits.

use eframe::egui::{Button, Id, Key, Modal, TextEdit, Ui};

use super::discovery::{self, NoticeView};
use super::widgets::text_field;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "device-dialog";
const FIELD_SCOPE: &str = "device-dialog-name";
/// A modal is as wide as its content; this keeps it steady while notices come and go.
const MODAL_MINIMUM_WIDTH: f32 = 360.0;
const SECTION_GAP: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Rename,
    Remove,
}

/// What the dialog shows; the app decides, this module only draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogView {
    pub kind: DialogKind,
    /// The device the question is about.
    pub device: String,
    /// Why the typed name cannot be used.
    pub problem: Option<Text>,
    /// Why the last attempt failed.
    pub notice: Option<NoticeView>,
    /// The device is the only one left, so removing it opens the setup.
    pub last_device: bool,
    /// The field takes the keyboard focus in this frame.
    pub request_focus: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogAction {
    Apply,
    Close,
}

/// Draws the dialog over the window. `name` is the text of the field, kept by the caller.
pub fn show(
    ctx: &eframe::egui::Context,
    language: Language,
    view: &DialogView,
    name: &mut String,
) -> Vec<DialogAction> {
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        let submitted = match view.kind {
            DialogKind::Rename => rename_body(ui, language, view, name),
            DialogKind::Remove => {
                remove_body(ui, language, view);
                false
            }
        };
        let can_apply = view.problem.is_none();
        let mut actions = buttons(ui, language, view.kind, can_apply);
        if submitted && can_apply {
            actions.push(DialogAction::Apply);
        }
        actions
    });
    let dismissed = modal.should_close();
    let mut actions = modal.inner;
    if dismissed {
        actions.push(DialogAction::Close);
    }
    actions
}

/// Returns whether Enter was pressed in the field.
fn rename_body(ui: &mut Ui, language: Language, view: &DialogView, name: &mut String) -> bool {
    ui.strong(tr(language, Text::RenameNewName));
    let submitted = ui
        .push_id(FIELD_SCOPE, |ui| {
            let field = text_field(ui, TextEdit::singleline(name).desired_width(f32::INFINITY));
            let submitted = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            // A single-line field drops the focus on Enter; with an unusable name the user
            // keeps typing, so the field takes it back.
            let refused = submitted && view.problem.is_some();
            if view.request_focus || refused {
                field.request_focus();
            }
            submitted
        })
        .inner;
    if let Some(problem) = view.problem {
        ui.label(tr(language, problem));
    }
    discovery::notice(ui, language, view.notice.as_ref());
    submitted
}

fn remove_body(ui: &mut Ui, language: Language, view: &DialogView) {
    ui.strong(&view.device);
    ui.label(tr(language, Text::RemoveQuestion));
    if view.last_device {
        ui.label(tr(language, Text::RemoveLastHint));
    }
    discovery::notice(ui, language, view.notice.as_ref());
}

fn buttons(
    ui: &mut Ui,
    language: Language,
    kind: DialogKind,
    can_apply: bool,
) -> Vec<DialogAction> {
    let apply_text = match kind {
        DialogKind::Rename => Text::RenameApply,
        DialogKind::Remove => Text::DeviceRemove,
    };
    let mut actions = Vec::new();
    ui.add_space(SECTION_GAP);
    ui.horizontal(|ui| {
        let apply = Button::new(tr(language, apply_text));
        if ui.add_enabled(can_apply, apply).clicked() {
            actions.push(DialogAction::Apply);
        }
        if ui.button(tr(language, Text::Cancel)).clicked() {
            actions.push(DialogAction::Close);
        }
    });
    actions
}
