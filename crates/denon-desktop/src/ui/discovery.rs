//! The receiver search: a button, the result list with check boxes and an address field when
//! nothing was found, as a section of the message window and as a modal over the dashboard.
//! Draws a view and reports actions, never searches.

use eframe::egui::{Button, Checkbox, Context, Id, Modal, Spinner, TextEdit, Ui};

use super::widgets::{check_box, text_field};
use crate::text::{Language, Text, tr};

const SECTION_GAP: f32 = 12.0;
const ADDRESS_FIELD_WIDTH: f32 = 220.0;
const LIST_SCOPE: &str = "discovery-list";
const ADDRESS_SCOPE: &str = "discovery-address";
const MODAL_ID: &str = "receiver-search";
/// The modal is as wide as its content, which changes with the stage; this keeps it steady.
const MODAL_MINIMUM_WIDTH: f32 = 420.0;

/// What the section shows; the app decides, this module only draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryView {
    pub stage: Stage,
    /// A hand-entered address is being checked.
    pub confirming: bool,
    pub notice: Option<NoticeView>,
    pub can_search: bool,
    pub can_apply: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Idle,
    Searching,
    Listed(Vec<Row>),
    NothingFound,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub host: String,
    /// The receiver's name, with its model and address where those help.
    pub label: String,
    pub checked: bool,
    pub kind: RowKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// Not configured yet: a check box.
    New,
    /// Configured under another address (`host` is the new one): a check box.
    Moved,
    /// Configured as found: listed without a check box.
    Configured,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeView {
    pub text: Text,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DiscoveryAction {
    Search,
    Toggle(String),
    CheckAddress(String),
    Apply,
    /// Leave the search without changing anything.
    Close,
}

/// Draws the section. `address` is the text of the address field, kept by the caller.
pub fn show(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
) -> Vec<DiscoveryAction> {
    let mut actions = Vec::new();
    ui.add_space(SECTION_GAP);
    ui.horizontal(|ui| {
        let search = tr(language, Text::SearchForReceivers);
        if ui
            .add_enabled(view.can_search, Button::new(search))
            .clicked()
        {
            actions.push(DiscoveryAction::Search);
        }
        if view.stage == Stage::Searching {
            ui.add(Spinner::new());
            ui.label(tr(language, Text::DiscoverySearching));
        }
    });
    match &view.stage {
        Stage::Idle | Stage::Searching => {}
        Stage::NothingFound => nothing_found(ui, language, view, address, &mut actions),
        Stage::Listed(rows) => listed(ui, language, view, rows, &mut actions),
    }
    notice(ui, language, view.notice.as_ref());
    ui.add_space(SECTION_GAP);
    actions
}

/// The section over the dashboard, with a way out.
pub fn modal(
    ctx: &Context,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
) -> Vec<DiscoveryAction> {
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        let mut actions = show(ui, language, view, address);
        if ui.button(tr(language, Text::Close)).clicked() {
            actions.push(DiscoveryAction::Close);
        }
        actions
    });
    let dismissed = modal.should_close();
    let mut actions = modal.inner;
    if dismissed {
        actions.push(DiscoveryAction::Close);
    }
    actions
}

fn nothing_found(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
    actions: &mut Vec<DiscoveryAction>,
) {
    ui.add_space(SECTION_GAP);
    ui.label(tr(language, Text::DiscoveryNothingFound));
    address_row(ui, language, view, address, actions);
}

/// The field for a hand-entered address and the button that checks it.
pub(super) fn address_row(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
    actions: &mut Vec<DiscoveryAction>,
) {
    ui.push_id(ADDRESS_SCOPE, |ui| {
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(address)
                .hint_text(tr(language, Text::DiscoveryAddress))
                .desired_width(ADDRESS_FIELD_WIDTH);
            ui.add_enabled_ui(!view.confirming, |ui| text_field(ui, field));
            let check = Button::new(tr(language, Text::DiscoveryCheckAddress));
            if ui.add_enabled(!view.confirming, check).clicked() {
                actions.push(DiscoveryAction::CheckAddress(address.clone()));
            }
            if view.confirming {
                ui.add(Spinner::new());
                ui.label(tr(language, Text::DiscoveryChecking));
            }
        });
    });
}

/// What went wrong with the last action, under the stage.
pub(super) fn notice(ui: &mut Ui, language: Language, notice: Option<&NoticeView>) {
    let Some(notice) = notice else {
        return;
    };
    ui.add_space(SECTION_GAP);
    ui.label(tr(language, notice.text));
    if let Some(detail) = &notice.detail {
        ui.label(detail);
    }
}

pub(super) fn listed(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    rows: &[Row],
    actions: &mut Vec<DiscoveryAction>,
) {
    ui.add_space(SECTION_GAP);
    ui.strong(tr(language, Text::DiscoveryFound));
    ui.push_id(LIST_SCOPE, |ui| {
        for row in rows {
            show_row(ui, language, row, actions);
        }
    });
    ui.add_space(SECTION_GAP);
    let apply = Button::new(tr(language, Text::DiscoveryApply));
    if ui.add_enabled(view.can_apply, apply).clicked() {
        actions.push(DiscoveryAction::Apply);
    }
}

fn show_row(ui: &mut Ui, language: Language, row: &Row, actions: &mut Vec<DiscoveryAction>) {
    let label = match row.kind {
        RowKind::New => row.label.clone(),
        RowKind::Moved => format!(
            "{}: {} {}",
            row.label,
            tr(language, Text::DiscoveryNow),
            row.host
        ),
        RowKind::Configured => format!(
            "{} ({})",
            row.label,
            tr(language, Text::DiscoveryConfigured)
        ),
    };
    if row.kind == RowKind::Configured {
        ui.label(label);
        return;
    }
    let mut checked = row.checked;
    let changed = ui
        .push_id(&row.host, |ui| {
            check_box(ui, Checkbox::new(&mut checked, label))
        })
        .inner
        .changed();
    if changed {
        actions.push(DiscoveryAction::Toggle(row.host.clone()));
    }
}
