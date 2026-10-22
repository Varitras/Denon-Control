//! The search section of the message window: a button, the result list with check boxes and
//! an address field when nothing was found. Draws a view and reports actions, never searches.

use eframe::egui::{Button, Spinner, TextEdit, Ui};

use crate::text::{Language, Text, tr};

const SECTION_GAP: f32 = 12.0;
const ADDRESS_FIELD_WIDTH: f32 = 220.0;
const LIST_SCOPE: &str = "discovery-list";
const ADDRESS_SCOPE: &str = "discovery-address";

/// What the section shows; the app decides, this module only draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryView {
    pub stage: Stage,
    /// A hand-entered address is being checked.
    pub confirming: bool,
    pub notice: Option<NoticeView>,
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
    pub label: String,
    pub checked: bool,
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
    let busy = view.confirming || view.stage == Stage::Searching;
    ui.horizontal(|ui| {
        let search = tr(language, Text::SearchForReceivers);
        if ui.add_enabled(!busy, Button::new(search)).clicked() {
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
    if let Some(notice) = &view.notice {
        ui.add_space(SECTION_GAP);
        ui.label(tr(language, notice.text));
        if let Some(detail) = &notice.detail {
            ui.label(detail);
        }
    }
    ui.add_space(SECTION_GAP);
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
    ui.push_id(ADDRESS_SCOPE, |ui| {
        ui.horizontal(|ui| {
            let field = TextEdit::singleline(address)
                .hint_text(tr(language, Text::DiscoveryAddress))
                .desired_width(ADDRESS_FIELD_WIDTH);
            ui.add_enabled(!view.confirming, field);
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

fn listed(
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
            let mut checked = row.checked;
            let changed = ui
                .push_id(&row.host, |ui| ui.checkbox(&mut checked, &row.label))
                .inner
                .changed();
            if changed {
                actions.push(DiscoveryAction::Toggle(row.host.clone()));
            }
        }
    });
    ui.add_space(SECTION_GAP);
    let apply = Button::new(tr(language, Text::DiscoveryApply));
    if ui.add_enabled(view.can_apply, apply).clicked() {
        actions.push(DiscoveryAction::Apply);
    }
}
