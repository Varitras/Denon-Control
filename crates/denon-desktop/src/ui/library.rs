//! The library dialog: favourites, history and playlists of the HEOS account, read when shown
//! or refreshed. Draws the model and reports what the user asked for, never sends.

use denon_core::{HistoryKind, LibraryPage, LibrarySection, is_heos_source};
use eframe::egui::{Button, Context, Id, Modal, ScrollArea, Ui};

use super::header::{Answer, Question, confirm as ask};
use super::widgets::{SECTION_GAP, STANDARD_MODAL_MINIMUM_WIDTH, dialog_notice, notice_line};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::library::{LibraryClick, LibraryFailure, LibraryQuestion, LibraryView};
use crate::model::sources::{SourcesRead, SourcesView};
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "heos-library";
const SWITCH_CONFIRMATION_ID: &str = "heos-library-switch";
const REMOVE_CONFIRMATION_ID: &str = "heos-library-remove";
/// Up to 100 entries do not fit the window; the list scrolls.
pub(super) const LIST_MAXIMUM_HEIGHT: f32 = 420.0;

const MAIN_TABS: [(Text, LibrarySection); 3] = [
    (Text::LibraryFavourites, LibrarySection::Favourites),
    (
        Text::LibraryHistory,
        LibrarySection::History(HistoryKind::Stations),
    ),
    (Text::LibraryPlaylists, LibrarySection::Playlists),
];
const HISTORY_TABS: [(Text, HistoryKind); 2] = [
    (Text::LibraryStations, HistoryKind::Stations),
    (Text::LibraryTracks, HistoryKind::Tracks),
];

#[derive(Debug, Default)]
pub struct LibraryResponse {
    pub actions: Vec<Action>,
    pub question: Option<LibraryQuestion>,
    /// The section to read: a tab or "Refresh" was clicked.
    pub read: Option<LibrarySection>,
    /// The Sources tab's read: the tab, a source, a level, a page or a search was asked for.
    pub sources: Option<SourcesRead>,
    pub closed: bool,
}

/// Draws the dialog over the window.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel) -> LibraryResponse {
    let mut response = LibraryResponse::default();
    let shown = model
        .library
        .as_ref()
        .map_or(LibrarySection::Favourites, LibraryView::section);
    // The session keeps only the tab last asked for, so the other one is `None`.
    let sources_shown = model.library.is_none() && model.sources.is_some();
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(STANDARD_MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        if let Some(reason) = model.unavailable_reason() {
            notice_line(ui, tr(language, reason));
        }
        // Every click here asks the receiver or HEOS, and `decide` drops it while unreachable.
        ui.add_enabled_ui(model.can_control(), |ui| {
            tabs(ui, shown, sources_shown, language, &mut response);
            ui.add_space(SECTION_GAP);
            if sources_shown {
                super::sources::content(ui, model, language, &mut response);
            } else {
                content(ui, model, language, &mut response);
            }
        });
        dialog_notice(ui, language, model.notice_text());
        ui.add_space(SECTION_GAP);
        ui.horizontal(|ui| {
            let refresh = ui
                .add_enabled(
                    model.can_control(),
                    Button::new(tr(language, Text::LibraryRefresh)),
                )
                .clicked();
            if refresh && sources_shown {
                response.sources = model.sources.as_ref().map(SourcesView::again);
            } else if refresh {
                response.read = Some(shown);
            }
            ui.button(tr(language, Text::Close)).clicked()
        })
        .inner
    });
    response.closed = modal.inner || modal.should_close();
    response
}

/// The yes/cancel modal for `question`; `None` while it stays open.
pub fn confirm(ctx: &Context, language: Language, question: &LibraryQuestion) -> Option<Answer> {
    let question = match question {
        LibraryQuestion::SwitchAndPlay(_) | LibraryQuestion::SwitchAndPlayEntry { .. } => {
            Question {
                id: SWITCH_CONFIRMATION_ID,
                text: tr(language, Text::SwitchToNetAndPlay).to_owned(),
                confirm: Text::SwitchAndPlay,
            }
        }
        LibraryQuestion::Remove(_) => Question {
            id: REMOVE_CONFIRMATION_ID,
            text: tr(language, Text::RemoveFavouriteQuestion).to_owned(),
            confirm: Text::RemoveFavouriteConfirm,
        },
    };
    ask(ctx, language, &question)
}

fn tabs(
    ui: &mut Ui,
    shown: LibrarySection,
    sources_shown: bool,
    language: Language,
    response: &mut LibraryResponse,
) {
    ui.horizontal(|ui| {
        for (text, section) in MAIN_TABS {
            let selected = !sources_shown && is_same_tab(shown, section);
            if ui.selectable_label(selected, tr(language, text)).clicked() {
                response.read = Some(section);
            }
        }
        let sources = ui.selectable_label(sources_shown, tr(language, Text::LibrarySources));
        if sources.clicked() {
            response.sources = Some(SourcesRead::List);
        }
    });
    let LibrarySection::History(shown_kind) = shown else {
        return;
    };
    if sources_shown {
        return;
    }
    ui.horizontal(|ui| {
        for (text, kind) in HISTORY_TABS {
            if ui
                .selectable_label(shown_kind == kind, tr(language, text))
                .clicked()
            {
                response.read = Some(LibrarySection::History(kind));
            }
        }
    });
}

fn is_same_tab(shown: LibrarySection, tab: LibrarySection) -> bool {
    let both_history = matches!(
        (shown, tab),
        (LibrarySection::History(_), LibrarySection::History(_))
    );
    both_history || shown == tab
}

fn content(ui: &mut Ui, model: &DeviceModel, language: Language, response: &mut LibraryResponse) {
    match &model.library {
        None | Some(LibraryView::Reading(_)) => {
            ui.label(tr(language, Text::LibraryReading));
        }
        Some(LibraryView::Failed(_, LibraryFailure::SignedOut)) => {
            ui.label(tr(language, Text::SignInHeos));
        }
        Some(LibraryView::Failed(_, LibraryFailure::Other)) => {
            ui.label(tr(language, Text::LibraryFailed));
        }
        Some(LibraryView::Read(section, page)) => {
            list(ui, model, *section, page, language, response);
        }
    }
}

fn list(
    ui: &mut Ui,
    model: &DeviceModel,
    section: LibrarySection,
    page: &LibraryPage,
    language: Language,
    response: &mut LibraryResponse,
) {
    if page.items.is_empty() && page.total == 0 {
        ui.label(tr(language, Text::LibraryEmpty));
        return;
    }
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    let pending = model.pending().is_pending(ControlId::Library);
    let removable = section == LibrarySection::Favourites;
    ScrollArea::vertical()
        .max_height(LIST_MAXIMUM_HEIGHT)
        .show(ui, |ui| {
            ui.add_enabled_ui(!pending, |ui| {
                for (index, item) in page.items.iter().enumerate() {
                    ui.push_id(index, |ui| {
                        ui.horizontal(|ui| {
                            if ui.button(&item.name).clicked() {
                                match LibraryClick::of(item, on_heos) {
                                    LibraryClick::Play(action) => response.actions.push(action),
                                    LibraryClick::Ask(question) => {
                                        response.question = Some(question);
                                    }
                                }
                            }
                            // HEOS removes a favourite by its media id.
                            let remove = removable
                                && item.ids.media_id.is_some()
                                && ui.button(tr(language, Text::RemoveFavourite)).clicked();
                            if remove {
                                response.question = Some(LibraryQuestion::Remove(item.clone()));
                            }
                        });
                    });
                }
            });
            let more = page.total.saturating_sub(page.items.len());
            if more > 0 {
                ui.label(format!("+ {more} {}", tr(language, Text::QueueMore)));
            }
        });
}
