//! The library window: favourites, history and playlists of the HEOS account, read when shown
//! or refreshed. It floats over the dashboard, which stays usable. Draws the model and reports
//! what the user asked for, never sends.

use denon_core::{
    HistoryKind, LibraryItem, LibraryItemKind, LibraryPage, LibrarySection, is_heos_source,
    station_name_and_genre,
};
use eframe::egui::{
    Align, Align2, Context, Frame, Id, Label, Layout, Panel, Rect, RichText, ScrollArea, Stroke,
    Ui, UiBuilder, Window,
};

use super::header::{Answer, Question, confirm as ask};
use super::icons;
use super::library_keys;
use super::library_rows::{Lead, ROW_GAP, ROW_HEIGHT, Shelf, row, symbol_button};
use super::theme::Tokens;
use super::widgets::{dialog_notice, joined_choice, notice_line, tab};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::library::{LibraryClick, LibraryFailure, LibraryQuestion, LibraryView};
use crate::model::sources::{SourcesRead, SourcesView};
use crate::text::{Language, Text, tr};

/// One id in every language, so a language switch keeps the window open and in place.
const WINDOW_ID: &str = "library-window";
const LIST_ID: &str = "library-list";
const NOTICE_ID: &str = "library-notice";
const SWITCH_CONFIRMATION_ID: &str = "heos-library-switch";
const REMOVE_CONFIRMATION_ID: &str = "heos-library-remove";
/// The window's outer size; the user can change its height.
pub const LIBRARY_WINDOW_WIDTH: f32 = 372.0;
const WINDOW_HEIGHT: f32 = 520.0;
/// A few rows below the tabs, also in the smallest app window.
const WINDOW_MINIMUM_HEIGHT: f32 = 200.0;
/// Room the window keeps to the edges of the app window and to the remote.
pub const LIBRARY_EDGE_GAP: f32 = 12.0;
/// The four tabs stand closer than the dashboard's, to fit the width in both languages.
const TAB_PADDING: f32 = 3.0;
const HEAD_GAP: f32 = 4.0;
const LIST_GAP: f32 = 8.0;
/// How faint the entries are while HEOS still answers the last click.
const LOCKED_OPACITY: f32 = 0.5;

const MAIN_TABS: [(char, Text, LibrarySection); 3] = [
    (
        icons::FAVOURITES,
        Text::LibraryFavourites,
        LibrarySection::Favourites,
    ),
    (
        icons::HISTORY,
        Text::LibraryHistory,
        LibrarySection::History(HistoryKind::Stations),
    ),
    (
        icons::PLAYLIST,
        Text::LibraryPlaylists,
        LibrarySection::Playlists,
    ),
];

#[derive(Debug, Default)]
pub struct LibraryResponse {
    pub actions: Vec<Action>,
    pub question: Option<LibraryQuestion>,
    /// The section to read: a tab or "Refresh" was clicked.
    pub read: Option<LibrarySection>,
    /// The Sources tab's read: the tab, a source, a level, a page or a search was asked for.
    pub sources: Option<SourcesRead>,
    /// The addresses of the pictures of the rows on screen, top to bottom.
    pub pictures: Vec<String>,
    pub closed: bool,
    pub area: Option<Rect>,
}

/// Draws the window; `corner` is where its top right corner stands when it opens first.
pub fn show(
    ctx: &Context,
    language: Language,
    model: &DeviceModel,
    corner: eframe::egui::Pos2,
) -> LibraryResponse {
    let mut response = LibraryResponse::default();
    let screen = ctx.content_rect();
    let frame = Frame::window(&ctx.global_style());
    let margin = frame.total_margin().sum();
    let room = screen.size() - eframe::egui::Vec2::splat(2.0 * LIBRARY_EDGE_GAP);
    let width = LIBRARY_WINDOW_WIDTH.min(room.x) - margin.x;
    let below = screen.bottom() - corner.y - LIBRARY_EDGE_GAP;
    let lowest = WINDOW_MINIMUM_HEIGHT.min(room.y);
    let shown = Window::new(tr(language, Text::LibraryPart))
        .id(Id::unique(WINDOW_ID))
        .title_bar(false)
        .collapsible(false)
        .resizable([false, true])
        .movable(true)
        .frame(frame)
        .pivot(Align2::RIGHT_TOP)
        .default_pos(corner)
        .min_height(lowest)
        .default_height(below.min(WINDOW_HEIGHT).max(lowest))
        .max_height(room.y)
        .show(ctx, |ui| {
            ui.set_width(width);
            // One sentence instead of a list must not draw the window together.
            ui.set_min_height(ui.available_height());
            contents(ui, model, language, &mut response);
        });
    if let Some(shown) = shown {
        response.area = Some(shown.response.rect);
        library_keys::keep_arrows_inside(ctx, shown.response.layer_id);
    }
    if let Some(read) = &response.sources {
        let shown = model.sources.as_ref().map(library_keys::list_shown);
        library_keys::list_asked_for(ctx, shown, first_new_entry(model, read));
    }
    response
}

/// The place in the list where the entries `read` brings begin.
fn first_new_entry(model: &DeviceModel, read: &SourcesRead) -> usize {
    let shown = model.sources.as_ref();
    let continues = shown.is_some_and(|shown| shown.more().as_ref() == Some(read));
    shown.filter(|_| continues).map_or(0, SourcesView::count)
}

fn contents(ui: &mut Ui, model: &DeviceModel, language: Language, response: &mut LibraryResponse) {
    // The session keeps only the tab last asked for, so the other one is `None`.
    let sources = model.sources.as_ref().filter(|_| model.library.is_none());
    let shown = model
        .library
        .as_ref()
        .map_or(LibrarySection::Favourites, LibraryView::section);
    let refresh = title_row(ui, model.can_control(), language, response);
    if refresh && let Some(sources) = sources {
        response.sources = Some(sources.again());
    } else if refresh {
        response.read = Some(shown);
    }
    ui.add_space(HEAD_GAP);
    // Every click here asks the receiver or HEOS, and `decide` drops it while unreachable.
    ui.add_enabled_ui(model.can_control(), |ui| {
        tabs(ui, shown, sources.is_some(), language, response);
        ui.add_space(LIST_GAP);
    });
    notices(ui, model, language);
    ui.add_enabled_ui(model.can_control(), |ui| {
        let mut shelf = Shelf::new(ui, &model.library_pictures);
        if let Some(view) = sources {
            super::sources::content(ui, model, view, &mut shelf, language, response);
        } else {
            content(ui, model, &mut shelf, language, response);
        }
        response.pictures = shelf.finish(ui);
    });
}

/// The dashboard shows them too, but whoever clicks here looks here.
fn notices(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let reason = model.unavailable_reason();
    let notice = model.notice_text(language);
    if reason.is_none() && notice.is_none() {
        return;
    }
    foot(ui, NOTICE_ID, |ui| {
        if let Some(reason) = reason {
            notice_line(ui, tr(language, reason));
        }
        dialog_notice(ui, notice.as_deref());
    });
}

/// Lines at the lower edge, so the rows keep their place when one comes or goes.
pub(super) fn foot(ui: &mut Ui, id: &str, contents: impl FnOnce(&mut Ui)) {
    Panel::bottom(Id::unique(id))
        .frame(Frame::NONE)
        .resizable(false)
        .show_separator_line(false)
        .show(ui, contents);
}

/// The title, "Refresh" and the ×; returns whether "Refresh" was clicked.
fn title_row(
    ui: &mut Ui,
    can_read: bool,
    language: Language,
    response: &mut LibraryResponse,
) -> bool {
    ui.horizontal(|ui| {
        // Its text would be selected by the drag that moves the window.
        let title = RichText::new(tr(language, Text::LibraryPart)).heading();
        ui.add(Label::new(title).selectable(false));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let close = tr(language, Text::Close);
            response.closed = symbol_button(ui, icons::CLOSE, close, close).clicked();
            let refresh = tr(language, Text::LibraryRefresh);
            ui.add_enabled_ui(can_read, |ui| {
                symbol_button(ui, icons::REFRESH, refresh, refresh).clicked()
            })
            .inner
        })
        .inner
    })
    .inner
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
        LibraryQuestion::Remove(item) => Question {
            id: REMOVE_CONFIRMATION_ID,
            text: format!(
                "{}\n{}",
                item.name,
                tr(language, Text::RemoveFavouriteQuestion)
            ),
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
    let line = ui.scope(|ui| {
        ui.spacing_mut().button_padding.x = TAB_PADDING;
        ui.horizontal(|ui| {
            for (icon, text, section) in MAIN_TABS {
                let selected = !sources_shown && is_same_tab(shown, section);
                if tab(ui, Some(icon), tr(language, text), selected).clicked() {
                    response.read = Some(section);
                }
            }
            let name = tr(language, Text::LibrarySources);
            if tab(ui, Some(icons::SERVICES), name, sources_shown).clicked() {
                response.sources = Some(SourcesRead::List);
            }
        });
    });
    let colour = Tokens::get(ui.ctx()).field_border;
    let below = line.response.rect.bottom() + 1.0;
    let across = ui.max_rect().x_range();
    ui.painter().hline(across, below, Stroke::new(1.0, colour));
    let LibrarySection::History(shown_kind) = shown else {
        return;
    };
    if sources_shown {
        return;
    }
    ui.add_space(LIST_GAP);
    let kinds = [
        (HistoryKind::Stations, tr(language, Text::LibraryStations)),
        (HistoryKind::Tracks, tr(language, Text::LibraryTracks)),
    ];
    let name = tr(language, Text::LibraryHistory);
    if let Some(kind) = joined_choice(ui, name, shown_kind, &kinds) {
        response.read = Some(LibrarySection::History(kind));
    }
}

fn is_same_tab(shown: LibrarySection, tab: LibrarySection) -> bool {
    let both_history = matches!(
        (shown, tab),
        (LibrarySection::History(_), LibrarySection::History(_))
    );
    both_history || shown == tab
}

fn content(
    ui: &mut Ui,
    model: &DeviceModel,
    shelf: &mut Shelf<'_>,
    language: Language,
    response: &mut LibraryResponse,
) {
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
            list(ui, model, *section, page, shelf, language, response);
        }
    }
}

/// The scrolling rows `0..count` down to the window's lower edge; only those on screen and one
/// more on each side are built, for the keyboard to go on to. A list of its own per `place`, so
/// another one starts at its top.
pub(super) fn rows(
    ui: &mut Ui,
    place: impl std::hash::Hash + std::fmt::Debug,
    count: usize,
    mut draw: impl FnMut(&mut Ui, usize),
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        ScrollArea::vertical()
            .id_salt((LIST_ID, place))
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                let step = ROW_HEIGHT + ROW_GAP;
                ui.set_height((count as f32 * step - ROW_GAP).max(0.0));
                let first = ((viewport.top() / step).floor().max(1.0) as usize - 1).min(count);
                let end = ((viewport.bottom() / step).ceil() as usize + 1).min(count);
                let mut place = ui.max_rect();
                place.min.y += first as f32 * step;
                ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                    // The rows keep their ids while the list scrolls.
                    ui.skip_ahead_auto_ids(first);
                    for index in first..end {
                        ui.push_id(index, |ui| draw(ui, index));
                    }
                });
            });
    });
}

/// The last row of a list HEOS has more of; `button` offers to load it. Returns its click.
pub(super) fn more_row(ui: &mut Ui, more: usize, button: Option<&str>, language: Language) -> bool {
    let size = eframe::egui::vec2(ui.available_width(), ROW_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        if more > 0 {
            ui.label(format!("+ {more} {}", tr(language, Text::QueueMore)));
        }
        button.is_some_and(|button| ui.button(button).clicked())
    })
    .inner
}

fn list(
    ui: &mut Ui,
    model: &DeviceModel,
    section: LibrarySection,
    page: &LibraryPage,
    shelf: &mut Shelf<'_>,
    language: Language,
    response: &mut LibraryResponse,
) {
    if page.items.is_empty() && page.total == 0 {
        ui.label(tr(language, Text::LibraryEmpty));
        return;
    }
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    let pending = model.pending().is_pending(ControlId::Library);
    let more = page.total.saturating_sub(page.items.len());
    let count = page.items.len() + usize::from(more > 0);
    let mut clicked = LibraryResponse::default();
    locked(ui, pending, |ui| {
        rows(
            ui,
            (&model.name, format!("{section:?}")),
            count,
            |ui, index| {
                let Some(item) = page.items.get(index) else {
                    more_row(ui, more, None, language);
                    return;
                };
                // HEOS removes a favourite by its media id.
                let removable =
                    section == LibrarySection::Favourites && item.ids.media_id.is_some();
                item_row(ui, item, removable, on_heos, shelf, language, &mut clicked);
            },
        );
    });
    if !pending {
        response.actions.append(&mut clicked.actions);
        response.question = clicked.question;
    }
}

/// Draws `contents` greyed while `is_locked`, but not disabled: egui takes the focus from a
/// disabled widget, and Tab would go on from the app's first button instead of the next entry.
/// The caller drops the clicks.
pub(super) fn locked(ui: &mut Ui, is_locked: bool, contents: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        if is_locked {
            ui.multiply_opacity(LOCKED_OPACITY);
        }
        contents(ui);
    });
}

fn item_row(
    ui: &mut Ui,
    item: &LibraryItem,
    removable: bool,
    on_heos: bool,
    shelf: &mut Shelf<'_>,
    language: Language,
    response: &mut LibraryResponse,
) {
    let name = match item.kind {
        LibraryItemKind::Station => station_name_and_genre(&item.name),
        LibraryItemKind::Track | LibraryItemKind::Playlist => (item.name.as_str(), None),
    };
    let lead = Lead::Picture(item.image_url.as_deref());
    let mut remove = false;
    let clicked = row(ui, shelf, lead, name, &item.name, |ui| {
        if removable {
            let tooltip = tr(language, Text::RemoveFavourite);
            let label = format!("{tooltip}: {}", item.name);
            remove = symbol_button(ui, icons::REMOVE, &label, tooltip).clicked();
        }
    })
    .clicked();
    if remove {
        response.question = Some(LibraryQuestion::Remove(item.clone()));
    } else if clicked {
        match LibraryClick::of(item, on_heos) {
            LibraryClick::Play(action) => response.actions.push(action),
            LibraryClick::Ask(question) => response.question = Some(question),
        }
    }
}
