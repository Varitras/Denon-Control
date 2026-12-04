//! The add parts panel of the edit mode: every part the receiver model can show, a click puts a
//! copy on the tab being shown.

use std::collections::BTreeSet;

use eframe::egui::{Button, Id, RichText, Role, TextEdit, Ui, WidgetInfo};

use super::customise::{CustomRequest, Edit};
use crate::model::customisation::parts_inside;
use crate::model::dashboard::DashboardTab;
use crate::model::device::DeviceModel;
use crate::model::layout::{CustomKey, Section, TabLayout, catalogue, spans_columns};
use crate::model::order::section_within;
use crate::text::{Text, tr};

/// The panel's width beside the tab content: narrow enough that the tab keeps its two columns
/// beside it at the default window width.
pub const PANEL_WIDTH: f32 = 240.0;
/// Where the search text is kept between frames.
const SEARCH_ID: &str = "add-parts-search";
/// Rows and sub-sections sit this far in under their card.
const INDENT: f32 = 12.0;

/// One line of the list: a card, sub-section or row, and how far it is indented.
struct Entry {
    key: CustomKey,
    depth: usize,
}

pub fn panel(ui: &mut Ui, edit: &mut Edit, model: &DeviceModel, shown: &TabLayout) {
    let language = edit.language;
    ui.heading(tr(language, Text::AddParts));
    let search = search_field(ui, edit);
    let on_tab = keys_of(std::slice::from_ref(shown));
    // A copy, since the entries push requests into `edit` while this is read.
    let offered_layout = edit.layout.clone();
    let offered = keys_of(&offered_layout);
    for tab in catalogue(model) {
        let tab_title = tr(language, tab.tab.title());
        let cards = tab
            .columns
            .iter()
            .flatten()
            .filter(|card| !spans_columns(card.id));
        for card in cards {
            let card_name = edit.name(&CustomKey::Section(card.id));
            let group = format!("{tab_title} › {card_name}");
            let entries = entries_of(card);
            let shown_entries: Vec<&Entry> = entries
                .iter()
                .filter(|entry| matches(&search, &group, &edit.name(&entry.key)))
                .collect();
            if shown_entries.is_empty() {
                continue;
            }
            ui.add_space(ui.spacing().item_spacing.y);
            ui.weak(&group);
            // The shown tab's own parts are there already, also while they do not apply now.
            let native = tab.tab == shown.tab;
            let offered_card = offered_card(&offered_layout, card);
            for entry in shown_entries {
                let present = native || is_present(&entry.key, offered_card, &on_tab);
                let available = offered.contains(&entry.key.key());
                entry_row(ui, edit, entry, &group, present, available, shown.tab);
            }
        }
    }
}

fn search_field(ui: &mut Ui, edit: &Edit) -> String {
    let id = Id::unique(SEARCH_ID);
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let label = ui.label(tr(edit.language, Text::Search));
        ui.add(TextEdit::singleline(&mut text))
            .labelled_by(label.id);
    });
    ui.data_mut(|data| data.insert_temp(id, text.clone()));
    text
}

/// Case-insensitive part of the entry's name or of its group "tab › card".
fn matches(search: &str, group: &str, name: &str) -> bool {
    let wanted = search.trim().to_lowercase();
    wanted.is_empty()
        || name.to_lowercase().contains(&wanted)
        || group.to_lowercase().contains(&wanted)
}

fn entries_of(card: &Section) -> Vec<Entry> {
    let mut entries = Vec::new();
    collect_entries(card, 0, &mut entries);
    entries
}

fn collect_entries(section: &Section, depth: usize, entries: &mut Vec<Entry>) {
    entries.push(Entry {
        key: CustomKey::Section(section.id),
        depth,
    });
    entries.extend(section.items.iter().map(|item| Entry {
        key: CustomKey::Item(item.clone()),
        depth: depth + 1,
    }));
    for subsection in &section.subsections {
        collect_entries(subsection, depth + 1, entries);
    }
}

/// A row is present when it is drawn on the tab; a card or sub-section when it is drawn with
/// everything inside it, so a card shown with one copied row can still be added whole.
/// Completeness is measured against what the receiver offers now, not the whole catalogue.
fn is_present(key: &CustomKey, card: Option<&Section>, on_tab: &BTreeSet<String>) -> bool {
    if !on_tab.contains(&key.key()) {
        return false;
    }
    let CustomKey::Section(id) = key else {
        return true;
    };
    let Some(section) = card.and_then(|card| section_within(card, *id)) else {
        return true;
    };
    parts_inside(section)
        .iter()
        .all(|inner| on_tab.contains(&inner.key()))
}

fn entry_row(
    ui: &mut Ui,
    edit: &mut Edit,
    entry: &Entry,
    group: &str,
    present: bool,
    available: bool,
    tab: DashboardTab,
) {
    let language = edit.language;
    let name = edit.name(&entry.key);
    ui.horizontal(|ui| {
        ui.add_space(INDENT * entry.depth as f32);
        // Named with the panel and its card, so a screen reader (and a test) tells it from the
        // row itself and from a part of the same name on another card (Bass on Sound and zone 2).
        let label = format!("{}: {group} › {name}", tr(language, Text::AddParts));
        let button = Button::new(RichText::new(name)).frame(false);
        let response = ui.add_enabled(!present, button);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, !present, &label));
        let clicked = response.clicked();
        if present {
            ui.weak(tr(language, Text::Present));
        } else if !available {
            ui.weak(tr(language, Text::NotAvailableNow));
        }
        if !clicked {
            return;
        }
        let key = entry.key.clone();
        let request = match tab {
            DashboardTab::Home => CustomRequest::Collect(key),
            _ => CustomRequest::AddToTab { key, tab },
        };
        edit.requests.push(request);
    });
}

/// The card as the receiver offers it now, if it offers it at all.
fn offered_card<'a>(offered: &'a [TabLayout], card: &Section) -> Option<&'a Section> {
    offered
        .iter()
        .flat_map(|tab| tab.columns.iter().flatten())
        .find(|candidate| candidate.id == card.id)
}

fn keys_of(layout: &[TabLayout]) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for section in layout.iter().flat_map(|tab| tab.columns.iter().flatten()) {
        keys.insert(CustomKey::Section(section.id).key());
        keys.extend(parts_inside(section).iter().map(CustomKey::key));
    }
    keys
}
