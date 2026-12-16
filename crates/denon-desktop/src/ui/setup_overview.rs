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
use crate::model::setup_overview::{OverviewSection, SectionState};
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "setup-overview";
const WINDOW_MARGIN: i8 = 14;
const WINDOW_MAXIMUM_WIDTH: f32 = 1240.0;
const SECTION_LIST_WIDTH: f32 = 168.0;
const SECTION_ENTRY_HEIGHT: f32 = 28.0;
const SEARCH_WIDTH: f32 = 240.0;
/// Leaves the German title its room in the smallest window at the largest zoom.
const SEARCH_MINIMUM_WIDTH: f32 = 95.0;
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
    pub read_again: bool,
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
            let response = head(ui, language, model, window);
            ui.add_space(CARD_GAP);
            if !model.can_control() {
                notice_line(ui, tr(language, Text::OverviewDisconnected));
                ui.add_space(CARD_GAP);
            } else if model.setup_overview.web_control_unreachable() {
                notice_line(ui, tr(language, Text::OverviewUnreachable));
                ui.add_space(CARD_GAP);
            }
            sections(ui, language, model, window);
            response
        });
    OverviewResponse {
        closed: modal.inner.closed || modal.should_close(),
        ..modal.inner
    }
}

/// Title, receiver and how far the reads are at the left; search, Read again and Close at the
/// right.
fn head(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    window: &mut OverviewWindow,
) -> OverviewResponse {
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
        let can_read = model.can_control() && !overview.is_reading();
        let again = Button::new(tr(language, Text::InputsReadAgain));
        let read_again = ui.add_enabled(can_read, again).clicked();
        let room = ui.available_width() - titles_width;
        let search_width = room.clamp(SEARCH_MINIMUM_WIDTH, SEARCH_WIDTH);
        search(ui, language, window, search_width);
        // The area list tells the same; without room for the words they are left out.
        let progress_fits =
            ui.available_width() - titles_width >= width_of(ui, progress.clone()) + gap;
        if overview.is_reading() && progress_fits {
            ui.label(progress);
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            ui.label(title);
            ui.add(Label::new(device).truncate());
        });
        OverviewResponse { closed, read_again }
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

fn sections(ui: &mut Ui, language: Language, model: &DeviceModel, window: &mut OverviewWindow) {
    let query = window.query.trim().to_lowercase();
    ui.horizontal_top(|ui| {
        let list = vec2(SECTION_LIST_WIDTH, ui.available_height());
        ui.allocate_ui_with_layout(list, Layout::top_down(Align::Min), |ui| {
            ScrollArea::vertical()
                .id_salt("overview-sections")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for section in OverviewSection::ALL {
                        let mark = mark(model, section, &query, language);
                        let selected = section == window.section;
                        if section_entry(ui, language, section, selected, mark) {
                            window.section = section;
                        }
                    }
                });
        });
        ui.add_space(CARD_GAP);
        let section = window.section;
        ScrollArea::vertical()
            .id_salt(("overview-cards", section))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // The row around it would go on in here and put the cards side by side.
                ui.vertical(|ui| section_content(ui, language, model, section, &query));
            });
    });
}

/// What the list shows behind an area's name.
#[derive(Clone, Copy)]
enum Mark {
    None,
    Reading,
    Failed,
    /// How many settings match the search.
    Found(usize),
}

fn mark(model: &DeviceModel, section: OverviewSection, query: &str, language: Language) -> Mark {
    let overview = &model.setup_overview;
    let state = overview.section_state(section);
    let was_read = state != SectionState::NotRead || overview.shows_earlier_values(section);
    match state {
        SectionState::Reading => Mark::Reading,
        _ if was_read && !query.is_empty() => {
            let found = found(&model.overview_cards(section), query, language);
            Mark::Found(found.iter().map(Card::found).sum())
        }
        SectionState::Failed => Mark::Failed,
        SectionState::Read | SectionState::NotRead => Mark::None,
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
    match mark {
        Mark::None => name.to_owned(),
        Mark::Reading => format!("{name}, {}", tr(language, Text::OverviewMarkReading)),
        Mark::Failed => format!("{name}, {}", tr(language, Text::OverviewMarkFailed)),
        Mark::Found(1) => format!("{name}, 1 {}", tr(language, Text::OverviewMatch)),
        Mark::Found(count) => format!("{name}, {count} {}", tr(language, Text::OverviewMatches)),
    }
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
    let nothing_found = matches!(mark, Mark::Found(0));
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
    let paint_mark = |text: String, colour| {
        let place = inner.right_center();
        ui.painter()
            .text(place, Align2::RIGHT_CENTER, text, font, colour);
    };
    match mark {
        Mark::None => {}
        Mark::Found(count) => paint_mark(count.to_string(), colour),
        Mark::Failed if selected => paint_mark(FAILED_MARK.to_owned(), colour),
        Mark::Failed => paint_mark(FAILED_MARK.to_owned(), tokens.warning),
        Mark::Reading => {
            let size = vec2(SPINNER_SIZE, SPINNER_SIZE);
            let place = Align2::RIGHT_CENTER.align_size_within_rect(size, inner);
            Spinner::new().color(colour).paint_at(ui, place);
        }
    }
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
        SectionState::Reading => reading(ui, language),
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
        ui.label(tr(language, Text::OverviewNothingFound));
        return;
    }
    area_cards(ui, language, &found);
}

fn reading(ui: &mut Ui, language: Language) {
    let tokens = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.add(Spinner::new().size(SPINNER_SIZE).color(tokens.text_dim));
        ui.label(tr(language, Text::OverviewReading));
    });
}
