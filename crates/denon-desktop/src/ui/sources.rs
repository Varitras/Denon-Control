//! The Sources tab of the library dialog: HEOS music sources, their levels and searches. Draws
//! the model and reports what the user asked for, never sends.

use denon_core::{BrowseEntry, BrowseLocation, QueueMode, SearchCriterion, is_heos_source};
use eframe::egui::{ComboBox, Id, Key, ScrollArea, TextEdit, Ui};

use super::library::{LIST_MAXIMUM_HEIGHT, LibraryResponse};
use super::widgets::text_field;
use crate::model::action::ControlId;
use crate::model::device::DeviceModel;
use crate::model::sources::{
    ReadState, SourcesClick, SourcesFailure, SourcesRead, SourcesView, offers_queue_modes,
};
use crate::text::{Language, Text, tr};

const SEARCH_TEXT_ID: &str = "heos-sources-search-text";
const SEARCH_CRITERION_ID: &str = "heos-sources-search-criterion";
const SEARCH_FIELD_WIDTH: f32 = 220.0;
const QUEUE_MODES: [(Text, QueueMode); 3] = [
    (Text::PlayNext, QueueMode::PlayNext),
    (Text::AddToQueue, QueueMode::AddToEnd),
    (Text::ReplaceQueue, QueueMode::ReplaceAndPlay),
];

pub fn content(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    response: &mut LibraryResponse,
) {
    let Some(view) = &model.sources else {
        ui.label(tr(language, Text::LibraryReading));
        return;
    };
    if let Some(back) = view.back() {
        ui.horizontal(|ui| {
            if ui.button(tr(language, Text::SourcesBack)).clicked() {
                response.sources = Some(back);
            }
            ui.label(view.path());
        });
    }
    match view {
        SourcesView::Sources { sources, .. } => {
            ui.add_enabled_ui(view.state() == ReadState::Read, |ui| {
                for source in sources {
                    if ui.button(&source.name).clicked() {
                        response.sources = Some(SourcesRead::Level {
                            location: BrowseLocation::source(source.id, &source.name),
                            start: 0,
                        });
                    }
                }
            });
        }
        SourcesView::Level {
            location, criteria, ..
        } => {
            search_field(ui, location, criteria, language, response);
            entries(ui, model, view, location, language, response);
        }
        SourcesView::Search { location, .. } => {
            entries(ui, model, view, location, language, response);
        }
    }
    state_line(ui, view, language);
}

/// Shown only where the source reported criteria; the text is kept per source while typing.
fn search_field(
    ui: &mut Ui,
    location: &BrowseLocation,
    criteria: &[SearchCriterion],
    language: Language,
    response: &mut LibraryResponse,
) {
    let Some(first) = criteria.first() else {
        return;
    };
    let text_id = Id::unique((SEARCH_TEXT_ID, location.source_id));
    let criterion_id = Id::unique((SEARCH_CRITERION_ID, location.source_id));
    let mut text: String = ui.data_mut(|data| data.get_temp(text_id).unwrap_or_default());
    let mut chosen: usize = ui.data_mut(|data| data.get_temp(criterion_id).unwrap_or_default());
    let criterion = criteria.get(chosen).unwrap_or(first);
    let submitted = ui
        .horizontal(|ui| {
            let field = text_field(
                ui,
                TextEdit::singleline(&mut text).desired_width(SEARCH_FIELD_WIDTH),
            );
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            if criteria.len() > 1 {
                ComboBox::from_id_salt(criterion_id)
                    .selected_text(&criterion.name)
                    .show_ui(ui, |ui| {
                        for (index, offered) in criteria.iter().enumerate() {
                            ui.selectable_value(&mut chosen, index, &offered.name);
                        }
                    });
            }
            let has_text = !text.trim().is_empty();
            let clicked = ui
                .add_enabled(
                    has_text,
                    eframe::egui::Button::new(tr(language, Text::SourcesSearch)),
                )
                .clicked();
            has_text && (clicked || entered)
        })
        .inner;
    ui.data_mut(|data| {
        data.insert_temp(text_id, text.clone());
        data.insert_temp(criterion_id, chosen);
    });
    if submitted {
        response.sources = Some(SourcesRead::Search {
            location: location.clone(),
            criterion: criterion.clone(),
            text: text.trim().to_owned(),
            start: 0,
        });
    }
}

fn entries(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &SourcesView,
    location: &BrowseLocation,
    language: Language,
    response: &mut LibraryResponse,
) {
    let (SourcesView::Level {
        entries, remaining, ..
    }
    | SourcesView::Search {
        entries, remaining, ..
    }) = view
    else {
        return;
    };
    // A page can hold only entries that neither open nor play, with usable ones after it.
    let nothing_there = entries.is_empty() && *remaining == 0;
    if view.state() == ReadState::Read && nothing_there {
        let empty = match view {
            SourcesView::Search { .. } => Text::SourcesNoHits,
            _ => Text::SourcesNoEntries,
        };
        ui.label(tr(language, empty));
        return;
    }
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    let pending = model.pending().is_pending(ControlId::Library);
    ScrollArea::vertical()
        .max_height(LIST_MAXIMUM_HEIGHT)
        .show(ui, |ui| {
            ui.add_enabled_ui(!pending, |ui| {
                for (index, entry) in entries.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(&entry.name).clicked() {
                                answer(SourcesClick::of(location, entry, on_heos), response);
                            }
                            queue_menu(ui, entry, on_heos, language, response);
                        });
                    });
                }
            });
            if *remaining > 0 {
                ui.label(format!("+ {remaining} {}", tr(language, Text::QueueMore)));
            }
            let next = view.more();
            if next.is_some() && ui.button(tr(language, Text::SourcesLoadMore)).clicked() {
                response.sources = next;
            }
        });
}

fn queue_menu(
    ui: &mut Ui,
    entry: &BrowseEntry,
    on_heos: bool,
    language: Language,
    response: &mut LibraryResponse,
) {
    if !offers_queue_modes(entry) {
        return;
    }
    ui.menu_button(tr(language, Text::MoreActions), |ui| {
        for (text, mode) in QUEUE_MODES {
            if ui.button(tr(language, text)).clicked() {
                answer(SourcesClick::queue(entry, mode, on_heos), response);
            }
        }
    });
}

fn answer(click: SourcesClick, response: &mut LibraryResponse) {
    match click {
        SourcesClick::Open(location) => {
            response.sources = Some(SourcesRead::Level { location, start: 0 });
        }
        SourcesClick::Play(action) => response.actions.push(action),
        SourcesClick::Ask(question) => response.question = Some(question),
    }
}

/// Reading and failures show below what is already listed, so a next page keeps its entries.
fn state_line(ui: &mut Ui, view: &SourcesView, language: Language) {
    let text = match view.state() {
        ReadState::Read => return,
        ReadState::Reading => Text::LibraryReading,
        ReadState::Failed(SourcesFailure::ServiceRefused) => Text::ServiceNotSignedIn,
        ReadState::Failed(SourcesFailure::SignedOut) => Text::SignInHeos,
        ReadState::Failed(SourcesFailure::Other) => Text::LibraryFailed,
    };
    ui.label(tr(language, text));
}
