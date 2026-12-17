//! The overview window (a header button, or the device menu when the header has no room): every
//! setup value of the receiver, read only. The areas are at the left, the chosen one's cards at
//! the right. Draws what the model read; sends nothing.

use eframe::egui::{
    self, Align, Align2, Button, Context, Frame, Id, Label, Layout, Modal, RichText, Role,
    ScrollArea, Sense, Spinner, TextEdit, TextStyle, Ui, WidgetInfo, vec2,
};

use super::overview_cards::{area_cards, width_of};
use super::theme::{RADIUS_SMALL, Tokens};
use super::widgets::{CARD_GAP, DIALOG_SCREEN_GAP, focus_ring, notice_line, text_field};
use crate::model::device::DeviceModel;
use crate::model::overview_cards::{Card, Title};
use crate::model::setup_overview::{OverviewScope, OverviewSection, SectionState};
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "setup-overview";
const WINDOW_MARGIN: i8 = 14;
const WINDOW_MAXIMUM_WIDTH: f32 = 1240.0;
const SECTION_LIST_WIDTH: f32 = 168.0;
const SECTION_ENTRY_HEIGHT: f32 = 28.0;
const SEARCH_WIDTH: f32 = 240.0;
/// Leaves the German title its room in the smallest window at the largest zoom.
const SEARCH_MINIMUM_WIDTH: f32 = 140.0;
/// A longer receiver name is cut instead of pushing the search field out.
const DEVICE_NAME_WIDTH: f32 = 160.0;
const SPINNER_SIZE: f32 = 12.0;
const FAILED_MARK: &str = "!";

/// What the window remembers while it is open.
#[derive(Debug, Default)]
pub struct OverviewWindow {
    section: OverviewSection,
    query: String,
    /// The search field got the keyboard when the window opened.
    search_focused: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverviewResponse {
    pub closed: bool,
    pub read: Option<OverviewScope>,
}

/// Draws the window over the dashboard.
pub fn show(
    ctx: &Context,
    language: Language,
    model: &DeviceModel,
    window: &mut OverviewWindow,
) -> OverviewResponse {
    let tokens = Tokens::get(ctx);
    // The canvas behind them, so the cards stand out as on the dashboard.
    let frame = Frame::popup(&ctx.global_style())
        .fill(tokens.canvas)
        .inner_margin(WINDOW_MARGIN);
    let room = ctx.content_rect().size()
        - frame.total_margin().sum()
        - egui::Vec2::splat(2.0 * DIALOG_SCREEN_GAP);
    let modal = Modal::new(Id::unique(MODAL_ID))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(room.x.min(WINDOW_MAXIMUM_WIDTH));
            ui.set_height(room.y);
            let closed = head(ui, language, model, window);
            ui.add_space(CARD_GAP);
            if !model.can_control() {
                notice_line(ui, tr(language, Text::OverviewDisconnected));
                ui.add_space(CARD_GAP);
            } else if model.setup_overview.web_control_unreachable() {
                notice_line(ui, tr(language, Text::OverviewUnreachable));
                ui.add_space(CARD_GAP);
            }
            let read = sections(ui, language, model, window);
            OverviewResponse { closed, read }
        });
    OverviewResponse {
        closed: modal.inner.closed || modal.should_close(),
        ..modal.inner
    }
}

/// Title, receiver and how far the reads are at the left; search and Close at the right. Returns
/// whether to close.
fn head(ui: &mut Ui, language: Language, model: &DeviceModel, window: &mut OverviewWindow) -> bool {
    let tokens = Tokens::get(ui.ctx());
    let title = RichText::new(tr(language, Text::OverviewTitle)).heading();
    let device = RichText::new(&model.name).color(tokens.text_dim);
    let overview = &model.setup_overview;
    let progress = format!(
        "{} {}/{}",
        tr(language, Text::OverviewReading),
        overview.finished_sections(),
        OverviewSection::ALL.len()
    );
    let progress = RichText::new(progress).color(tokens.text_dim);
    let gap = ui.spacing().item_spacing.x;
    let device_width = width_of(ui, device.clone()).min(DEVICE_NAME_WIDTH);
    let titles_width = width_of(ui, title.clone()) + device_width + 2.0 * gap;
    // Drawn from the right: what is left over is the titles'.
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let layout = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let closed = ui.button(tr(language, Text::Close)).clicked();
        let room = ui.available_width() - titles_width;
        let search_width = room.clamp(SEARCH_MINIMUM_WIDTH, SEARCH_WIDTH);
        search(ui, language, window, search_width);
        // The area list tells the same; without room for the words they are left out.
        let progress_fits =
            ui.available_width() - titles_width >= width_of(ui, progress.clone()) + gap;
        if overview.is_reading_all() && progress_fits {
            ui.label(progress);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(title);
            ui.add(Label::new(device).truncate());
        });
        closed
    })
    .inner
}

/// The field has the keyboard as soon as the window opens.
fn search(ui: &mut Ui, language: Language, window: &mut OverviewWindow, width: f32) {
    let hint = tr(language, Text::OverviewSearch);
    let margin = ui.spacing().button_padding.x;
    let field = TextEdit::singleline(&mut window.query)
        .hint_text(hint)
        .desired_width(width - 2.0 * margin);
    let response = text_field(ui, field);
    if !window.search_focused {
        response.request_focus();
        window.search_focused = true;
    }
    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, hint));
}

/// The list of areas and the cards of the chosen one, each with its button to read it again.
fn sections(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    window: &mut OverviewWindow,
) -> Option<OverviewScope> {
    let query = window.query.trim().to_lowercase();
    let can_read = model.can_control() && !model.setup_overview.is_reading();
    let mut read = None;
    ui.horizontal_top(|ui| {
        let list = vec2(SECTION_LIST_WIDTH, ui.available_height());
        ui.allocate_ui_with_layout(list, Layout::top_down(Align::Min), |ui| {
            let button_height = ui.spacing().interact_size.y;
            let list_height = ui.available_height() - button_height - CARD_GAP;
            ScrollArea::vertical()
                .id_salt("overview-sections")
                .auto_shrink([false, true])
                .max_height(list_height)
                .show(ui, |ui| {
                    for section in OverviewSection::ALL {
                        let mark = mark(model, section, &query, language);
                        let selected = section == window.section;
                        if section_entry(ui, language, section, selected, mark) {
                            window.section = section;
                        }
                    }
                });
            ui.add_space(CARD_GAP);
            let size = vec2(ui.available_width(), button_height);
            let button = Button::new(tr(language, Text::OverviewReadAll));
            let clicked = ui
                .add_enabled_ui(can_read, |ui| ui.add_sized(size, button).clicked())
                .inner;
            if clicked {
                read = Some(OverviewScope::All);
            }
        });
        ui.add_space(CARD_GAP);
        let section = window.section;
        // The row around it would go on in here and put the cards side by side.
        ui.vertical(|ui| {
            if section_head(ui, language, section, can_read) {
                read = Some(OverviewScope::Section(section));
            }
            ScrollArea::vertical()
                .id_salt(("overview-cards", section))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    section_content(ui, language, model, section, &query)
                });
        });
    });
    read
}

/// The area's name and, at the right, the button to read it again; whether that was clicked.
fn section_head(ui: &mut Ui, language: Language, section: OverviewSection, can_read: bool) -> bool {
    let row = vec2(ui.available_width(), ui.spacing().interact_size.y);
    let layout = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let button = Button::new(tr(language, Text::OverviewReadSection));
        let clicked = ui.add_enabled(can_read, button).clicked();
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            let name = RichText::new(tr(language, section.title())).strong();
            ui.add(Label::new(name).truncate());
        });
        clicked
    })
    .inner
}

/// What the list shows behind an area's name: how its read went, and during a search how many
/// settings match. The count never takes the place of a failure: what could not be read was not
/// searched either.
#[derive(Clone, Copy)]
struct Mark {
    state: SectionState,
    found: Option<usize>,
}

fn mark(model: &DeviceModel, section: OverviewSection, query: &str, language: Language) -> Mark {
    let state = model.setup_overview.section_state(section);
    let can_search = !query.is_empty() && state != SectionState::Reading;
    let searched = can_search
        .then(|| model.overview_cards(section))
        .filter(|cards| state == SectionState::Read || !cards.is_empty());
    Mark {
        state,
        found: searched.map(|cards| {
            let hits = found(&cards, query, language);
            hits.iter().map(Card::found).sum()
        }),
    }
}

/// The cards with what matches `query`; all of them without one.
fn found(cards: &[Card], query: &str, language: Language) -> Vec<Card> {
    cards
        .iter()
        .filter_map(|card| card.filtered(query, title_text(&card.title, language)))
        .collect()
}

pub(super) fn title_text(title: &Title, language: Language) -> &str {
    match title {
        Title::Receiver(title) => title,
        Title::App(text) => tr(language, *text),
    }
}

/// The area's name with its mark, for a screen reader.
fn spoken(language: Language, name: &str, mark: Mark) -> String {
    let state = match mark.state {
        SectionState::Reading => Some(tr(language, Text::OverviewMarkReading).to_owned()),
        SectionState::Failed => Some(tr(language, Text::OverviewMarkFailed).to_owned()),
        SectionState::Read | SectionState::NotRead => None,
    };
    let hits = mark.found.map(|count| {
        let noun = if count == 1 {
            Text::OverviewMatch
        } else {
            Text::OverviewMatches
        };
        format!("{count} {}", tr(language, noun))
    });
    let parts: Vec<String> = std::iter::once(name.to_owned())
        .chain(state)
        .chain(hits)
        .collect();
    parts.join(", ")
}

/// One area in the list, like a choice in a drop-down: the chosen one filled. Returns whether
/// it was chosen.
fn section_entry(
    ui: &mut Ui,
    language: Language,
    section: OverviewSection,
    selected: bool,
    mark: Mark,
) -> bool {
    let tokens = Tokens::get(ui.ctx());
    let name = tr(language, section.title());
    let size = vec2(ui.available_width(), SECTION_ENTRY_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| {
        WidgetInfo::selected(Role::Tab, true, selected, spoken(language, name, mark))
    });
    let fill = match (selected, response.hovered()) {
        (true, _) => tokens.accent,
        (false, true) => tokens.hover,
        (false, false) => tokens.canvas,
    };
    let radius = f32::from(RADIUS_SMALL);
    ui.painter().rect_filled(rect, radius, fill);
    let has_failed = mark.state == SectionState::Failed;
    let nothing_found = mark.found == Some(0) && !has_failed;
    let colour = match (selected, nothing_found) {
        (true, _) => tokens.accent_text,
        (false, true) => tokens.text_faint,
        (false, false) => tokens.text,
    };
    let font = TextStyle::Button.resolve(ui.style());
    let inner = rect.shrink2(vec2(ui.spacing().button_padding.x, 0.0));
    let place = inner.left_center();
    ui.painter()
        .text(place, Align2::LEFT_CENTER, name, font.clone(), colour);
    if mark.state == SectionState::Reading {
        let size = vec2(SPINNER_SIZE, SPINNER_SIZE);
        let place = Align2::RIGHT_CENTER.align_size_within_rect(size, inner);
        Spinner::new().color(colour).paint_at(ui, place);
    }
    let failure = has_failed.then(|| FAILED_MARK.to_owned());
    let hits = mark.found.map(|count| count.to_string());
    let words: Vec<String> = failure.into_iter().chain(hits).collect();
    let mark_colour = if has_failed && !selected {
        tokens.warning
    } else {
        colour
    };
    let place = inner.right_center();
    ui.painter().text(
        place,
        Align2::RIGHT_CENTER,
        words.join(" "),
        font,
        mark_colour,
    );
    if response.has_focus() {
        focus_ring(ui, rect, radius);
    }
    response.clicked()
}

fn section_content(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    section: OverviewSection,
    query: &str,
) {
    let overview = &model.setup_overview;
    let cards = model.overview_cards(section);
    let state = overview.section_state(section);
    match state {
        SectionState::Reading => reading(ui, tr(language, section.reading_text())),
        SectionState::NotRead | SectionState::Failed if overview.shows_earlier_values(section) => {
            notice_line(ui, tr(language, Text::OverviewEarlierValues));
        }
        SectionState::Failed if cards.is_empty() => {
            notice_line(ui, tr(language, Text::OverviewFailed));
        }
        SectionState::Failed => notice_line(ui, tr(language, Text::OverviewPartlyFailed)),
        SectionState::NotRead => {
            ui.label(tr(language, Text::OverviewNotRead));
        }
        SectionState::Read if cards.is_empty() => {
            ui.label(tr(language, Text::OverviewEmpty));
        }
        SectionState::Read => {}
    }
    if cards.is_empty() {
        return;
    }
    let found = found(&cards, query, language);
    if found.is_empty() {
        // Otherwise the line above says what is missing: the search did not see all of it.
        if state == SectionState::Read {
            ui.label(tr(language, Text::OverviewNothingFound));
        }
        return;
    }
    area_cards(ui, language, &found);
}

fn reading(ui: &mut Ui, text: &str) {
    let tokens = Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.add(Spinner::new().size(SPINNER_SIZE).color(tokens.text_dim));
        ui.label(text);
    });
}
