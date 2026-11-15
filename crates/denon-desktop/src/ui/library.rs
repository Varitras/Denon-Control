//! The library dialog: favourites, history and playlists of the HEOS account, read when shown
//! or refreshed. Draws the model and reports what the user asked, never sends.

use denon_core::{HistoryKind, LibraryItem, LibraryPage, LibrarySection, is_heos_source};
use eframe::egui::{Context, Id, Modal, ScrollArea, Ui};

use super::header::{Answer, Question, confirm as ask};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::library::{LibraryFailure, LibraryView};
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "heos-library";
const SWITCH_CONFIRMATION_ID: &str = "heos-library-switch";
const REMOVE_CONFIRMATION_ID: &str = "heos-library-remove";
const MODAL_MINIMUM_WIDTH: f32 = 420.0;
/// Up to 100 entries do not fit the window; the list scrolls.
const LIST_MAXIMUM_HEIGHT: f32 = 420.0;
const SECTION_GAP: f32 = 12.0;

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

/// Asked before the request goes out: switching the source and removing a favourite change
/// more than the dialog shows.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryQuestion {
    SwitchAndPlay(LibraryItem),
    Remove(LibraryItem),
}

impl LibraryQuestion {
    pub fn action(self) -> Action {
        match self {
            Self::SwitchAndPlay(item) => Action::PlayLibraryItem {
                item,
                switch_to_net: true,
            },
            Self::Remove(item) => Action::RemoveFavourite(item),
        }
    }
}

#[derive(Debug, Default)]
pub struct LibraryResponse {
    pub actions: Vec<Action>,
    pub question: Option<LibraryQuestion>,
    /// The section to read: a tab or "Refresh" was clicked.
    pub read: Option<LibrarySection>,
    pub closed: bool,
}

/// Draws the dialog over the window.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel) -> LibraryResponse {
    let mut response = LibraryResponse::default();
    let shown = model
        .library
        .as_ref()
        .map_or(LibrarySection::Favourites, LibraryView::section);
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        tabs(ui, shown, language, &mut response);
        ui.add_space(SECTION_GAP);
        content(ui, model, language, &mut response);
        // The dashboard's notice line lies behind the dimmed backdrop.
        if let Some(notice) = model.notice() {
            ui.add_space(SECTION_GAP);
            ui.label(tr(language, notice.text()));
        }
        ui.add_space(SECTION_GAP);
        ui.horizontal(|ui| {
            if ui.button(tr(language, Text::LibraryRefresh)).clicked() {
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
        LibraryQuestion::SwitchAndPlay(_) => Question {
            id: SWITCH_CONFIRMATION_ID,
            text: Text::SwitchToNetAndPlay,
            confirm: Text::SwitchAndPlay,
        },
        LibraryQuestion::Remove(_) => Question {
            id: REMOVE_CONFIRMATION_ID,
            text: Text::RemoveFavouriteQuestion,
            confirm: Text::RemoveFavouriteConfirm,
        },
    };
    ask(ctx, language, &question)
}

fn tabs(ui: &mut Ui, shown: LibrarySection, language: Language, response: &mut LibraryResponse) {
    ui.horizontal(|ui| {
        for (text, section) in MAIN_TABS {
            let selected = is_same_tab(shown, section);
            if ui.selectable_label(selected, tr(language, text)).clicked() {
                response.read = Some(section);
            }
        }
    });
    let LibrarySection::History(shown_kind) = shown else {
        return;
    };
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
    if page.items.is_empty() {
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
                                response.question = play(item, on_heos, &mut response.actions);
                            }
                            let remove = removable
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

/// Plays on the HEOS source at once; otherwise the user is asked to switch first.
fn play(item: &LibraryItem, on_heos: bool, actions: &mut Vec<Action>) -> Option<LibraryQuestion> {
    if !on_heos {
        return Some(LibraryQuestion::SwitchAndPlay(item.clone()));
    }
    actions.push(Action::PlayLibraryItem {
        item: item.clone(),
        switch_to_net: false,
    });
    None
}
