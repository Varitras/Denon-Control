//! The Sources tab of the library window: HEOS music sources, their levels and searches. Draws
//! the model and reports what the user asked for, never sends.

use denon_core::{
    BrowseEntry, BrowseEntryKind, BrowseLocation, MusicSource, QueueMode, SearchCriterion,
    is_heos_source,
};
use eframe::egui::{
    Align, ComboBox, Id, Key, Label, Layout, Popup, TextEdit, TextStyle, TextWrapMode, Ui,
    WidgetText, vec2,
};

use super::icons;
use super::library::{LibraryResponse, foot, locked, more_row, rows};
use super::library_keys;
use super::library_rows::{Lead, Shelf, opens_mark, row, symbol_button};
use super::widgets::text_field;
use crate::model::action::ControlId;
use crate::model::device::DeviceModel;
use crate::model::library::station_name_and_genre;
use crate::model::sources::{
    ReadState, SourcesClick, SourcesFailure, SourcesRead, SourcesView, offers_queue_modes,
};
use crate::text::{Language, Text, tr};

const SEARCH_TEXT_ID: &str = "heos-sources-search-text";
const SEARCH_CRITERION_ID: &str = "heos-sources-search-criterion";
const CRITERION_WIDTH: f32 = 96.0;
const STATE_ID: &str = "heos-sources-state";
const PART_GAP: f32 = 6.0;
const PATH_SEPARATOR: &str = " › ";
const QUEUE_MODES: [(Text, QueueMode); 3] = [
    (Text::PlayNext, QueueMode::PlayNext),
    (Text::AddToQueue, QueueMode::AddToEnd),
    (Text::ReplaceQueue, QueueMode::ReplaceAndPlay),
];

pub(super) fn content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &SourcesView,
    shelf: &mut Shelf<'_>,
    language: Language,
    response: &mut LibraryResponse,
) {
    if let Some(back) = view.back() {
        ui.horizontal(|ui| {
            let name = tr(language, Text::SourcesBack);
            if symbol_button(ui, icons::CHEVRON_LEFT, name, name).clicked() {
                response.sources = Some(back);
            }
            path_line(ui, &view.path());
        });
    }
    let list = library_keys::list_shown(view);
    match view {
        SourcesView::Sources { sources, .. } => {
            state_line(ui, view, language);
            ui.add_enabled_ui(view.state() == ReadState::Read, |ui| {
                rows(ui, (&model.name, "sources"), sources.len(), |ui, index| {
                    shelf.focus_next = library_keys::goes_on_at(ui, list, index);
                    source_row(ui, &sources[index], shelf, response);
                });
            });
        }
        SourcesView::Level {
            location, criteria, ..
        } => {
            search_field(ui, location, criteria, language, response);
            ui.add_space(PART_GAP);
            state_line(ui, view, language);
            entries(ui, model, view, location, shelf, language, response);
        }
        SourcesView::Search { location, .. } => {
            ui.add_space(PART_GAP);
            state_line(ui, view, language);
            entries(ui, model, view, location, shelf, language, response);
        }
    }
}

/// The names joined; those at the front give way where the line is too narrow, as the innermost
/// level is the one the user looks at.
fn path_line(ui: &mut Ui, names: &[String]) {
    let whole = names.join(PATH_SEPARATOR);
    let shortened = (1..names.len())
        .map(|first| format!("…{PATH_SEPARATOR}{}", names[first..].join(PATH_SEPARATOR)));
    let fits = |line: &String| {
        let galley = WidgetText::from(line.as_str()).into_galley(
            ui,
            Some(TextWrapMode::Extend),
            f32::INFINITY,
            TextStyle::Body,
        );
        galley.size().x <= ui.available_width()
    };
    let lines: Vec<String> = std::iter::once(whole.clone()).chain(shortened).collect();
    let shown = lines.iter().find(|line| fits(line)).or(lines.last());
    let shown = shown.unwrap_or(&whole).as_str();
    let is_shortened = shown != whole || !fits(&whole);
    let line = ui.add(Label::new(shown).truncate().show_tooltip_when_elided(false));
    if is_shortened {
        line.on_hover_text(whole);
    }
}

fn source_row(
    ui: &mut Ui,
    source: &MusicSource,
    shelf: &mut Shelf<'_>,
    response: &mut LibraryResponse,
) {
    let lead = Lead::Picture(source.image_url.as_deref());
    let name = source.name.as_str();
    if row(ui, shelf, lead, (name, None), name, opens_mark).clicked() {
        response.sources = Some(SourcesRead::Level {
            location: BrowseLocation::source(source.id, name),
            start: 0,
        });
    }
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
    let hint = format!(
        "{} {}",
        tr(language, Text::SourcesSearchIn),
        location.source_name
    );
    // From the right, so the field takes what the button and the choice leave.
    let line = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let submitted = ui
        .allocate_ui_with_layout(line, Layout::right_to_left(Align::Center), |ui| {
            let has_text = !text.trim().is_empty();
            let name = tr(language, Text::SourcesSearch);
            let clicked = ui
                .add_enabled_ui(has_text, |ui| {
                    symbol_button(ui, icons::SEARCH, name, name).clicked()
                })
                .inner;
            if criteria.len() > 1 {
                ComboBox::from_id_salt(criterion_id)
                    .width(CRITERION_WIDTH)
                    .selected_text(&criterion.name)
                    .show_ui(ui, |ui| {
                        for (index, offered) in criteria.iter().enumerate() {
                            ui.selectable_value(&mut chosen, index, &offered.name);
                        }
                    });
            }
            let width = ui.available_width();
            let field = TextEdit::singleline(&mut text)
                .hint_text(hint)
                .desired_width(width);
            let field = text_field(ui, field);
            let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
            !text.trim().is_empty() && (clicked || entered)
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
    shelf: &mut Shelf<'_>,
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
    let next = view.more();
    let count = entries.len() + usize::from(*remaining > 0);
    let place = (&model.name, view.path());
    let is_read = view.state() == ReadState::Read;
    let list = library_keys::list_shown(view);
    rows(ui, place, count, |ui, index| {
        let Some(entry) = entries.get(index) else {
            let load = tr(language, Text::SourcesLoadMore);
            let button = next.as_ref().map(|_| load);
            if more_row(ui, *remaining, button, language) {
                response.sources = next.clone();
            }
            return;
        };
        if is_read {
            shelf.focus_next = library_keys::goes_on_at(ui, list, index);
        }
        let mut clicked = LibraryResponse::default();
        locked(ui, pending, |ui| {
            entry_row(ui, entry, location, on_heos, shelf, language, &mut clicked);
        });
        // A folder can be opened meanwhile.
        let was_clicked = clicked.sources.is_some() || !pending;
        if was_clicked {
            response.actions.append(&mut clicked.actions);
            response.sources = clicked.sources.or(response.sources.take());
            response.question = clicked.question.or(response.question.take());
        }
    });
}

fn entry_row(
    ui: &mut Ui,
    entry: &BrowseEntry,
    location: &BrowseLocation,
    on_heos: bool,
    shelf: &mut Shelf<'_>,
    language: Language,
    response: &mut LibraryResponse,
) {
    let name = match entry.kind {
        BrowseEntryKind::Station => station_name_and_genre(&entry.name),
        _ => (entry.name.as_str(), None),
    };
    let opens = location.entered(entry).is_some();
    let lead = match entry.image_url.as_deref() {
        None if opens => Lead::Symbol(icons::FOLDER),
        url => Lead::Picture(url),
    };
    let mut queued = None;
    let clicked = row(ui, shelf, lead, name, &entry.name, |ui| {
        if offers_queue_modes(entry) {
            queued = queue_menu(ui, entry, language);
        } else if opens {
            opens_mark(ui);
        }
    })
    .clicked();
    if let Some(mode) = queued {
        answer(SourcesClick::queue(entry, mode, on_heos), response);
    } else if clicked {
        answer(SourcesClick::of(location, entry, on_heos), response);
    }
}

fn queue_menu(ui: &mut Ui, entry: &BrowseEntry, language: Language) -> Option<QueueMode> {
    let tooltip = tr(language, Text::QueueEntryActions);
    let label = format!("{tooltip}: {}", entry.name);
    let button = symbol_button(ui, icons::MORE, &label, tooltip);
    let mut picked = None;
    Popup::menu(&button).show(|ui| {
        for (text, mode) in QUEUE_MODES {
            if ui.button(tr(language, text)).clicked() {
                picked = Some(mode);
            }
        }
    });
    picked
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

/// Reading and failures show below the entries already listed, which a next page keeps.
fn state_line(ui: &mut Ui, view: &SourcesView, language: Language) {
    let is_listed = match view {
        SourcesView::Sources { sources, .. } => !sources.is_empty(),
        SourcesView::Level { entries, .. } | SourcesView::Search { entries, .. } => {
            !entries.is_empty()
        }
    };
    let text = match view.state() {
        ReadState::Read => return,
        ReadState::Reading => Text::LibraryReading,
        ReadState::Failed(SourcesFailure::ServiceRefused) => Text::ServiceNotSignedIn,
        ReadState::Failed(SourcesFailure::SignedOut) => Text::SignInHeos,
        ReadState::Failed(SourcesFailure::Other) => Text::LibraryFailed,
    };
    if is_listed {
        foot(ui, STATE_ID, |ui| {
            ui.label(tr(language, text));
        });
    } else {
        ui.label(tr(language, text));
    }
}
