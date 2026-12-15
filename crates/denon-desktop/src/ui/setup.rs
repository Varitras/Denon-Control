//! The setup screen shown when there are no saved settings: it names the task, shows the
//! search that runs by itself and what it found. Draws a view and reports actions, never searches.

use eframe::egui::{Button, CollapsingHeader, Spinner, Ui};

use super::discovery::{self, DiscoveryAction, DiscoveryView, Stage};
use super::widgets::SECTION_GAP;
use crate::text::{Language, Text, tr};

const ADDRESS_SECTION: &str = "setup-address";

/// Draws the screen. `address` is the text of the address field, kept by the caller.
pub fn show(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
) -> Vec<DiscoveryAction> {
    let mut actions = Vec::new();
    ui.heading(tr(language, Text::SetupTitle));
    ui.add_space(SECTION_GAP);
    match &view.stage {
        Stage::Idle => {}
        Stage::Searching => searching(ui, language),
        Stage::NothingFound => nothing_found(ui, language, view, address, &mut actions),
        Stage::Listed(rows) => discovery::listed(ui, language, view, rows, &mut actions),
    }
    discovery::notice(ui, language, view.notice.as_ref());
    actions
}

fn searching(ui: &mut Ui, language: Language) {
    ui.horizontal(|ui| {
        ui.add(Spinner::new());
        ui.label(tr(language, Text::SetupSearching));
    });
}

fn nothing_found(
    ui: &mut Ui,
    language: Language,
    view: &DiscoveryView,
    address: &mut String,
    actions: &mut Vec<DiscoveryAction>,
) {
    ui.strong(tr(language, Text::SetupNothingFound));
    ui.add_space(SECTION_GAP);
    let again = Button::new(tr(language, Text::SetupSearchAgain));
    if ui.add_enabled(view.can_search, again).clicked() {
        actions.push(DiscoveryAction::Search);
    }
    ui.add_space(SECTION_GAP);
    ui.label(tr(language, Text::SetupFirewallHint));
    ui.add_space(SECTION_GAP);
    CollapsingHeader::new(tr(language, Text::SetupEnterAddress))
        .id_salt(ADDRESS_SECTION)
        .show(ui, |ui| {
            discovery::address_row(ui, language, view, address, actions);
        });
}
