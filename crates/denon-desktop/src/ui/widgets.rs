//! The small widget kit the dashboard is built from. Colours come from [`Tokens`] only; no
//! widget keeps state, so every control shows what the caller passes in.

use eframe::egui::{
    self, Align, Button, ComboBox, Frame, InnerResponse, Layout, Margin, PopupCloseBehavior, Rect,
    Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo,
};

use super::customise::HIDDEN_OPACITY;
use super::icons;
use super::theme::{FAMILY_MEDIUM, RADIUS_SMALL, RADIUS_WINDOW, Tokens, labels};
use crate::model::action::Action;
use crate::model::device::DeviceStatus;
use crate::model::setting_control::{Choice, Step};
use crate::model::steps::Neighbours;
use crate::text::{Language, Text, tr};

const CARD_MARGIN: i8 = 9;
const CHIP_MARGIN_X: i8 = 8;
const CHIP_MARGIN_Y: i8 = 3;
const CHIP_LABEL_GAP: f32 = 6.0;
const CHIP_STROKE: f32 = 1.0;
/// A chip's margins and frame on both sides.
const CHIP_OUTLINE_WIDTH: f32 = 2.0 * (CHIP_MARGIN_X as f32 + CHIP_STROKE);
const CARD_TITLE_GAP: f32 = 4.5;
const SECTION_LABEL_SIZE: f32 = 11.5;
const STATUS_DOT_DIAMETER: f32 = 9.0;
pub const TOGGLE_SIZE: Vec2 = Vec2::new(34.0, 18.0);
const TOGGLE_KNOB_INSET: f32 = 2.0;
const DISABLED_OVERLAY: f32 = 0.5;
const FOCUS_RING_GAP: f32 = 1.0;
const FOCUS_RING_WIDTH: f32 = 2.0;
const JOINED_CHOICE_PADDING: Vec2 = Vec2::new(9.0, 1.0);
const JOINED_CHOICE_GAP: f32 = 2.0;
const JOINED_CHOICE_INSET: f32 = 2.0;
const JOINED_CHOICE_STROKE: f32 = 1.0;
const JOINED_CHOICE_RADIUS: f32 = 4.0;
const STEPPER_VALUE_MINIMUM_WIDTH: f32 = 72.0;
/// A row symbol is a little larger than the 13 point text: Tabler draws inside padding on a
/// thin stroke, so at the text's size it looked small beside it.
pub(crate) const ROW_ICON_SIZE: f32 = 15.0;
pub const ROW_ICON_WIDTH: f32 = 18.0;
/// The chosen tab's accent line.
const TAB_UNDERLINE_HEIGHT: f32 = 2.0;
/// Type size of a card's main reading; at twice the body text it looked too big beside the rows.
const READING_SIZE: f32 = 22.0;
const NOTICE_MARKER: &str = "·";
const PENDING_MARKER: &str = "…";
pub(crate) const MINUS: &str = "−";
pub(crate) const PLUS: &str = "+";
/// A drop-down is this wide, less where its card has no room for that.
pub const COMBO_WIDTH: f32 = 170.0;

/// Shown where the receiver has not reported a value yet.
pub const UNKNOWN_VALUE: &str = "–";
/// Space between cards in a column.
pub const CARD_GAP: f32 = 9.0;
/// Space between the sections of a dialog.
pub const SECTION_GAP: f32 = 12.0;
/// Room a dialog keeps between its frame and the edge of the app window.
pub const DIALOG_SCREEN_GAP: f32 = 8.0;
/// Narrowest the dialogs without a width of their own are; it keeps them steady while their
/// content changes.
pub const STANDARD_MODAL_MINIMUM_WIDTH: f32 = 420.0;

/// A single-line text field whose focus outline stays visible whatever the accent.
pub fn text_field(ui: &mut Ui, field: TextEdit<'_>) -> Response {
    // egui draws the focus outline with the selection stroke, which carries the text colour on
    // the accent; against a field that can be the field's own colour.
    let outline = Tokens::get(ui.ctx()).accent_foreground();
    ui.scope(|ui| {
        ui.visuals_mut().selection.stroke.color = outline;
        ui.add(field)
    })
    .inner
}

#[derive(Clone, Copy)]
enum StepperPart {
    Minus,
    Value,
    Plus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StepperResponse {
    pub down: bool,
    pub up: bool,
}

pub fn card<R>(
    ui: &mut Ui,
    title: &str,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let tokens = Tokens::get(ui.ctx());
    let (fill, border) = if tokens.flat_cards {
        (egui::Color32::TRANSPARENT, Stroke::NONE)
    } else {
        (tokens.card, Stroke::new(1.0, tokens.card_border))
    };
    Frame::new()
        .fill(fill)
        .stroke(border)
        .corner_radius(RADIUS_WINDOW)
        .inner_margin(Margin::same(CARD_MARGIN))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).heading());
            ui.add_space(CARD_TITLE_GAP);
            add_contents(ui)
        })
}

pub fn section_label(ui: &mut Ui, text: &str) {
    let tokens = Tokens::get(ui.ctx());
    let font = egui::FontId::new(
        SECTION_LABEL_SIZE,
        egui::FontFamily::Name(FAMILY_MEDIUM.into()),
    );
    ui.label(RichText::new(text).font(font).color(tokens.text_faint));
}

/// `description` is the translated status name; it is the dot's accessible text and its tooltip.
pub fn status_dot(ui: &mut Ui, status: DeviceStatus, description: &str) {
    let tokens = Tokens::get(ui.ctx());
    let colour = match status {
        DeviceStatus::Online => tokens.success,
        DeviceStatus::Standby => tokens.text_dim,
        DeviceStatus::Connecting | DeviceStatus::Synchronising => tokens.warning,
        DeviceStatus::Offline => tokens.text_faint,
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(STATUS_DOT_DIAMETER), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, description));
    ui.painter()
        .circle_filled(rect.center(), STATUS_DOT_DIAMETER / 2.0, colour);
    response.on_hover_text(description);
}

/// The keyboard focus outline around `rect`, as the switches draw it.
pub fn focus_ring(ui: &Ui, rect: Rect, radius: f32) {
    let tokens = Tokens::get(ui.ctx());
    ui.painter().rect_stroke(
        rect.expand(FOCUS_RING_GAP),
        radius + FOCUS_RING_GAP,
        Stroke::new(FOCUS_RING_WIDTH, tokens.accent_foreground()),
        StrokeKind::Outside,
    );
}

/// A checkbox with a visible box: the theme's resting widgets have no frame and the card's own
/// fill, which hides an unticked box on a card.
pub fn check_box(ui: &mut Ui, checkbox: egui::Checkbox<'_>) -> Response {
    let tokens = Tokens::get(ui.ctx());
    ui.scope(|ui| {
        let resting = &mut ui.visuals_mut().widgets.inactive;
        resting.bg_fill = tokens.field;
        resting.weak_bg_fill = tokens.field;
        resting.bg_stroke = Stroke::new(1.0, tokens.field_border);
        ui.add(checkbox)
    })
    .inner
}

/// One tab of a tab row: the chosen one in full text colour and underlined in the accent, the
/// others dimmed. No accent fill: that is kept for what is switched on or playing.
pub fn tab(ui: &mut Ui, icon: Option<char>, label: &str, selected: bool) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let padding = ui.spacing().button_padding;
    let style = labels(ui.ctx());
    let icon = icon.filter(|_| style.shows_symbols());
    let shown = match icon {
        Some(icon) => format!("{icon}  {label}"),
        None => label.to_owned(),
    };
    let galley =
        egui::WidgetText::from(shown).into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button);
    let size = (galley.size() + 2.0 * padding).max(ui.spacing().interact_size);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, ui.is_enabled(), selected, label));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let hovered = response.hovered() && ui.is_enabled();
    let radius = f32::from(RADIUS_SMALL);
    let painter = ui.painter();
    if hovered && !selected {
        painter.rect_filled(rect, radius, tokens.hover);
    }
    let strong = selected || hovered;
    let colour = if strong { tokens.text } else { tokens.text_dim };
    let text_position = rect.center() - galley.size() / 2.0;
    painter.galley(text_position, galley, colour);
    if selected {
        let underline = Rect::from_min_max(
            egui::pos2(rect.left(), rect.bottom() - TAB_UNDERLINE_HEIGHT),
            rect.right_bottom(),
        );
        painter.rect_filled(underline, TAB_UNDERLINE_HEIGHT / 2.0, tokens.accent);
    }
    if response.has_focus() {
        focus_ring(ui, rect, radius);
    }
    response
}

/// Values as small framed chips in a wrapping line, each naming what it is on hover: the
/// signal line, whose values are short and read at a glance.
///
/// The lines are laid out here, from the measured widths: in a wrapped line a framed chip is not
/// one widget, so the line would not break before it and the frame would break its text
/// instead, a letter per line.
pub fn value_chips(ui: &mut Ui, chips: &[(Option<char>, &str, &str)]) {
    let tokens = Tokens::get(ui.ctx());
    let shows_symbols = labels(ui.ctx()).shows_symbols();
    let symbol_of = |icon: &Option<char>| icon.filter(|_| shows_symbols);
    let text_of = |value: &str| RichText::new(value).monospace().color(tokens.text_dim);
    let widths: Vec<f32> = chips
        .iter()
        .map(|(icon, _, value)| {
            let symbol = symbol_of(icon).map_or(0.0, |_| ROW_ICON_WIDTH + CHIP_LABEL_GAP);
            symbol + text_width(ui, text_of(value)) + CHIP_OUTLINE_WIDTH
        })
        .collect();
    let gap = ui.spacing().item_spacing.x;
    for line in chip_lines(&widths, ui.available_width(), gap) {
        ui.horizontal(|ui| {
            for (icon, hint, value) in &chips[line] {
                let frame = Frame::new()
                    .stroke(Stroke::new(CHIP_STROKE, tokens.card_border))
                    .corner_radius(RADIUS_WINDOW)
                    .inner_margin(Margin::symmetric(CHIP_MARGIN_X, CHIP_MARGIN_Y));
                frame.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = CHIP_LABEL_GAP;
                    if let Some(icon) = symbol_of(icon) {
                        let height = ui.text_style_height(&egui::TextStyle::Body);
                        painted_icon_sized(ui, icon, tokens.text_faint, height);
                    }
                    ui.label(text_of(value)).on_hover_text(*hint);
                });
            }
        });
    }
}

/// The chips of each line: as many as fit `room`; a chip wider than the room has a line of its
/// own.
fn chip_lines(widths: &[f32], room: f32, gap: f32) -> Vec<std::ops::Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut used = 0.0;
    for (index, width) in widths.iter().enumerate() {
        let needed = if index == start {
            *width
        } else {
            used + gap + width
        };
        if index > start && needed > room {
            lines.push(start..index);
            start = index;
            used = *width;
            continue;
        }
        used = needed;
    }
    if start < widths.len() {
        lines.push(start..widths.len());
    }
    lines
}

/// Read-only values as small framed chips in a wrapping line: the dimmed label with its value
/// right after it (the zone 2 line beside its switch).
pub fn status_chips(ui: &mut Ui, chips: &[(&str, &str)]) {
    if chips.is_empty() {
        return;
    }
    let tokens = Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        for (label, value) in chips {
            let label_text = RichText::new(*label).color(tokens.text_dim);
            let value_text = RichText::new(*value).monospace();
            // A framed chip is not one widget, so the wrapped line would not break before it.
            let chip_width = text_width(ui, label_text.clone())
                + CHIP_LABEL_GAP
                + text_width(ui, value_text.clone())
                + 2.0 * f32::from(CHIP_MARGIN_X);
            let starts_line = ui.available_width() >= ui.max_rect().width();
            if !starts_line && ui.available_width() < chip_width {
                ui.end_row();
            }
            let frame = Frame::new()
                .stroke(Stroke::new(1.0, tokens.card_border))
                .corner_radius(RADIUS_WINDOW)
                .inner_margin(Margin::symmetric(CHIP_MARGIN_X, CHIP_MARGIN_Y));
            // Exactly the measured width: a layout inside would stretch the chip, and with it
            // the column, to the rest of the line.
            let size = Vec2::new(chip_width, ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                frame.show(ui, |ui| {
                    ui.spacing_mut().item_spacing.x = CHIP_LABEL_GAP;
                    ui.label(label_text);
                    ui.label(value_text);
                });
            });
        }
    });
}

/// Read-only values as [`value_row`]s, one below the other (boxes beside each
/// other looked untidy); `faint` marks a hidden one in edit mode. One response per row, for its
/// context menu.
pub fn value_rows_marked(ui: &mut Ui, rows: &[(RowLabel, &str, bool)]) -> Vec<Response> {
    rows.iter()
        .map(|(label, value, faint)| {
            ui.scope(|ui| {
                if *faint {
                    ui.multiply_opacity(HIDDEN_OPACITY);
                }
                value_row(ui, *label, value);
            })
            .response
        })
        .collect()
}

fn button_width(ui: &Ui, text: &str) -> f32 {
    let width = text_width(ui, RichText::new(text)) + 2.0 * ui.spacing().button_padding.x;
    width.max(ui.spacing().interact_size.x)
}

pub(crate) fn text_width(ui: &Ui, text: RichText) -> f32 {
    egui::WidgetText::from(text)
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Body,
        )
        .size()
        .x
}

/// A dimmed label on the left, the value in the monospace font on the right.
pub fn value_row<'a>(ui: &mut Ui, label: impl Into<RowLabel<'a>>, value: &str) {
    labelled_row(ui, label, |ui| {
        ui.label(RichText::new(value).monospace());
    });
}

/// A switch row for a receiver setting. `pending` disables the switch and shows the marker
/// until the receiver confirms; a disabled `ui` disables it too.
pub fn toggle_row<'a>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    on: bool,
    pending: bool,
) -> Option<bool> {
    let label = label.into();
    let enabled = ui.is_enabled() && !pending;
    labelled_row(ui, label, |ui| {
        let requested = toggle(ui, label.text, on, enabled);
        pending_slot(ui, pending);
        requested
    })
}

/// A stepper row for a receiver setting, disabled like [`toggle_row`].
pub fn stepper_row<'a>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    value_text: &str,
    pending: bool,
) -> StepperResponse {
    let enabled = ui.is_enabled() && !pending;
    labelled_row(ui, label, |ui| {
        let response = stepper(ui, value_text, enabled);
        pending_slot(ui, pending);
        response
    })
}

/// A drop-down row named by its label, disabled like [`toggle_row`]. `add_choices` draws the
/// entries and returns what was picked.
pub fn combo_row<'a, R>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    id_salt: &str,
    selected_text: impl Into<egui::WidgetText>,
    pending: bool,
    add_choices: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let close = PopupCloseBehavior::CloseOnClick;
    combo_row_with(
        ui,
        label,
        id_salt,
        selected_text,
        pending,
        close,
        add_choices,
    )
}

/// Like [`combo_row`], with a choice of when the drop-down closes: one with buttons that only
/// change what it shows stays open on clicks inside and closes itself with `Ui::close`.
pub fn combo_row_with<'a, R>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    id_salt: &str,
    selected_text: impl Into<egui::WidgetText>,
    pending: bool,
    close: PopupCloseBehavior,
    add_choices: impl FnOnce(&mut Ui) -> Option<R>,
) -> Option<R> {
    let label = label.into();
    let selected_text = selected_text.into();
    let spoken = icons::without_symbols(selected_text.text());
    let row_width = ui.available_width();
    ui.horizontal(|ui| {
        let label_response = row_label(ui, label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let room = control_room(ui);
            let width = row_control_width(row_width).min(room);
            let picked = ui
                .add_enabled_ui(!pending, |ui| {
                    ui.set_max_width(room);
                    // egui's default height (about 200 points) hid the last of eleven sources below
                    // a scroll bar shown only on hover; the window height lets a list show whole.
                    let combo = ComboBox::from_id_salt(id_salt)
                        .close_behavior(close)
                        .width(width)
                        .truncate()
                        .height(ui.ctx().content_rect().height())
                        .selected_text(selected_text)
                        .show_ui(ui, |ui| {
                            // The open list is no child of the disabled row and would still
                            // take a choice.
                            if pending {
                                ui.close();
                                return None;
                            }
                            add_choices(ui)
                        });
                    // egui reports the shown text as the value, symbol included.
                    let enabled = ui.is_enabled();
                    combo.response.widget_info(|| {
                        let mut info = WidgetInfo::new(Role::ComboBox);
                        info.enabled = enabled;
                        info.current_text_value = Some(spoken.clone());
                        info
                    });
                    combo.response.labelled_by(label_response.id);
                    combo.inner.flatten()
                })
                .inner;
            pending_slot(ui, pending);
            picked
        })
        .inner
    })
    .inner
}

/// A drop-down row over a value's choices, disabled like [`toggle_row`]. Picking the current
/// value sends nothing.
pub fn choice_row<'a, T>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    selected_text: &str,
    choices: &[Choice<T>],
    text: impl Fn(&T) -> String,
    pending: bool,
) -> Option<Action> {
    let label = label.into();
    combo_row(ui, label, label.text, selected_text, pending, |ui| {
        let mut picked = None;
        for choice in choices {
            let response = ui.selectable_label(choice.current, text(&choice.text));
            // egui measures the list unseen when it opens; from then on the user scrolls.
            if choice.current && ui.is_sizing_pass() {
                let at_once = egui::style::ScrollAnimation::none();
                response.scroll_to_me_animation(Some(Align::Center), at_once);
            }
            if response.clicked() && !choice.current {
                picked = Some(choice.action.clone());
            }
        }
        picked
    })
}

/// A stepper row over a stepped value's neighbours, its ends disabled where there is none.
pub fn step_row<'a>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    value_text: &str,
    step: &Step,
    pending: bool,
) -> Option<Action> {
    let can_step = StepperLimits {
        down: step.down.is_some(),
        up: step.up.is_some(),
    };
    let response = limited_stepper_row(ui, label, value_text, pending, can_step);
    if response.up {
        return step.up.clone();
    }
    if response.down {
        return step.down.clone();
    }
    None
}

/// A stepper row whose ends are disabled at the receiver's range, otherwise like
/// [`stepper_row`].
pub fn limited_stepper_row<'a>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    value_text: &str,
    pending: bool,
    can_step: StepperLimits,
) -> StepperResponse {
    let enabled = ui.is_enabled() && !pending;
    labelled_row(ui, label, |ui| {
        let limits = StepperLimits {
            down: enabled && can_step.down,
            up: enabled && can_step.up,
        };
        let response = limited_stepper(ui, value_text, limits);
        pending_slot(ui, pending);
        response
    })
}

/// Which directions a stepper may move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StepperLimits {
    pub down: bool,
    pub up: bool,
}

impl StepperLimits {
    pub const NONE: Self = Self {
        down: false,
        up: false,
    };
}

impl<T> From<&Neighbours<T>> for StepperLimits {
    fn from(neighbours: &Neighbours<T>) -> Self {
        Self {
            down: neighbours.down.is_some(),
            up: neighbours.up.is_some(),
        }
    }
}

/// Minus, value and plus. It only reports clicks; the caller sends and the value shown stays
/// whatever the receiver last reported.
pub fn stepper(ui: &mut Ui, value_text: &str, enabled: bool) -> StepperResponse {
    limited_stepper(ui, value_text, both_ways(enabled))
}

/// [`stepper`] with each end enabled on its own.
pub fn limited_stepper(ui: &mut Ui, value_text: &str, limits: StepperLimits) -> StepperResponse {
    let value = RichText::new(value_text).monospace();
    let height = ui.spacing().interact_size.y;
    stepper_within(ui, value, height, limits)
}

/// [`stepper`] with the value in large type and in `colour`, for the one reading a card is opened
/// for.
pub fn reading_stepper(
    ui: &mut Ui,
    value_text: &str,
    colour: egui::Color32,
    enabled: bool,
) -> StepperResponse {
    let height = reading_row_height(ui);
    let reading = reading_text(value_text).color(colour);
    stepper_within(ui, reading, height, both_ways(enabled))
}

/// How tall a row with a [`reading_stepper`] is; the row is allocated at this height so its label
/// is centred on the reading.
pub fn reading_row_height(ui: &Ui) -> f32 {
    let galley = egui::WidgetText::from(reading_text(PLUS)).into_galley(
        ui,
        None,
        f32::INFINITY,
        egui::TextStyle::Monospace,
    );
    galley.size().y.max(ui.spacing().interact_size.y)
}

fn reading_text(value_text: &str) -> RichText {
    RichText::new(value_text).monospace().size(READING_SIZE)
}

fn both_ways(enabled: bool) -> StepperLimits {
    StepperLimits {
        down: enabled,
        up: enabled,
    }
}

fn stepper_within(
    ui: &mut Ui,
    value: RichText,
    height: f32,
    limits: StepperLimits,
) -> StepperResponse {
    // In a right-to-left parent the stepper lays out right to left too; adding in reverse there
    // keeps the minus on the left.
    let right_to_left = ui.layout().prefer_right_to_left();
    let (parts, layout) = if right_to_left {
        let parts = [StepperPart::Plus, StepperPart::Value, StepperPart::Minus];
        (parts, Layout::right_to_left(Align::Center))
    } else {
        let parts = [StepperPart::Minus, StepperPart::Value, StepperPart::Plus];
        (parts, Layout::left_to_right(Align::Center))
    };
    // A plain `horizontal` row starts as tall as a button and centres on that; the full height up
    // front centres the buttons on a taller value.
    let row = egui::vec2(ui.available_width(), height);
    // In a narrow card the value gives up the room around it before the stepper meets its label.
    let buttons = button_width(ui, MINUS) + button_width(ui, PLUS);
    let gaps = 2.0 * ui.spacing().item_spacing.x;
    let value_width = (control_room(ui) - buttons - gaps).min(STEPPER_VALUE_MINIMUM_WIDTH);
    ui.allocate_ui_with_layout(row, layout, |ui| {
        let mut response = StepperResponse::default();
        for part in parts {
            match part {
                StepperPart::Minus => {
                    response.down = ui.add_enabled(limits.down, Button::new(MINUS)).clicked();
                }
                StepperPart::Value => {
                    ui.add_sized(
                        [value_width.max(0.0), height],
                        egui::Label::new(value.clone()).extend(),
                    );
                }
                StepperPart::Plus => {
                    response.up = ui.add_enabled(limits.up, Button::new(PLUS)).clicked();
                }
            }
        }
        response
    })
    .inner
}

/// Choices joined in one frame, so the ones not chosen read as choices before they are hovered;
/// the chosen one is filled with the accent. `name` names the group for a screen reader. Returns
/// the choice clicked.
pub fn joined_choice<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    current: T,
    choices: &[(T, &str)],
) -> Option<T> {
    let tokens = Tokens::get(ui.ctx());
    let inset = JOINED_CHOICE_INSET + JOINED_CHOICE_STROKE;
    let words: f32 = choices
        .iter()
        .map(|(_, text)| text_width(ui, RichText::new(*text)) + 2.0 * JOINED_CHOICE_PADDING.x)
        .sum();
    let gaps = (choices.len().max(1) - 1) as f32 * JOINED_CHOICE_GAP;
    let height = ui.text_style_height(&egui::TextStyle::Button) + 2.0 * JOINED_CHOICE_PADDING.y;
    let size = Vec2::new(words + gaps, height) + Vec2::splat(2.0 * inset);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect(
        rect,
        JOINED_CHOICE_RADIUS,
        tokens.field,
        Stroke::new(JOINED_CHOICE_STROKE, tokens.field_border),
        StrokeKind::Inside,
    );
    // Laid out left to right whatever the row's layout, so Tab walks the choices as they read.
    let group = UiBuilder::new()
        .max_rect(rect.shrink(inset))
        .layout(Layout::left_to_right(Align::Center))
        .accessibility_role(Role::RadioGroup)
        .accessibility_label(name);
    ui.scope_builder(group, |ui| {
        ui.spacing_mut().item_spacing.x = JOINED_CHOICE_GAP;
        ui.spacing_mut().button_padding = JOINED_CHOICE_PADDING;
        ui.spacing_mut().interact_size.y = height;
        let mut picked = None;
        for (choice, text) in choices {
            let chosen = *choice == current;
            let colour = if chosen {
                tokens.accent_text
            } else {
                tokens.text_dim
            };
            let button = Button::selectable(chosen, RichText::new(*text).color(colour))
                .wrap_mode(egui::TextWrapMode::Extend);
            let response = ui.add(button);
            if response.has_focus() {
                focus_ring(ui, response.rect, f32::from(RADIUS_SMALL));
            }
            if response.clicked() {
                picked = Some(*choice);
            }
        }
        picked
    })
    .inner
}

/// A switch showing `on`. Returns the requested new state on a click, never changes by itself.
/// `label` is the accessible name only; it is not drawn.
pub fn toggle(ui: &mut Ui, label: &str, on: bool, enabled: bool) -> Option<bool> {
    let tokens = Tokens::get(ui.ctx());
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(TOGGLE_SIZE, sense);
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, on, label));

    let hovered = enabled && response.hovered();
    let track = match (on, hovered) {
        (true, true) => tokens.accent_hover,
        (true, false) => tokens.accent,
        (false, true) => tokens.hover,
        (false, false) => tokens.field_border,
    };
    let knob = if on {
        tokens.accent_text
    } else {
        tokens.text_dim
    };
    let radius = rect.height() / 2.0;
    let travel = rect.width() - rect.height();
    let knob_offset = if on { travel } else { 0.0 };
    let knob_x = rect.left() + radius + knob_offset;
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        track,
        Stroke::new(1.0, tokens.card_border),
        StrokeKind::Inside,
    );
    painter.circle_filled(
        egui::pos2(knob_x, rect.center().y),
        radius - TOGGLE_KNOB_INSET,
        knob,
    );
    if response.has_focus() {
        focus_ring(ui, rect, radius);
    }
    if !enabled {
        painter.rect_filled(rect, radius, tokens.card.gamma_multiply(DISABLED_OVERLAY));
    }
    response.clicked().then_some(!on)
}

/// A dimmed label on the left and the caller's control on the right; the control is added
/// right to left, so the first widget added ends up at the far right.
pub fn labelled_row<'a, R>(
    ui: &mut Ui,
    label: impl Into<RowLabel<'a>>,
    add_control: impl FnOnce(&mut Ui) -> R,
) -> R {
    let label = label.into();
    ui.horizontal(|ui| {
        row_label(ui, label);
        ui.with_layout(Layout::right_to_left(Align::Center), add_control)
            .inner
    })
    .inner
}

/// A row's label, optionally with a symbol in front of it. Only the text is the label's
/// name: the symbol is painted, so a screen reader does not read a private-use character.
/// A dashboard row without a symbol of its own shows the generic one, so the labels of a card
/// line up.
#[derive(Clone, Copy, Debug)]
pub struct RowLabel<'a> {
    pub icon: Option<char>,
    pub text: &'a str,
    keeps_symbol_room: bool,
}

impl<'a> RowLabel<'a> {
    pub fn with_icon(icon: char, text: &'a str) -> Self {
        Self {
            icon: Some(icon),
            text,
            keeps_symbol_room: true,
        }
    }

    /// A dashboard row named by `text`, with its symbol if it has one.
    pub fn of(language: Language, text: Text) -> RowLabel<'static> {
        RowLabel {
            icon: icons::for_text(text),
            text: tr(language, text),
            keeps_symbol_room: true,
        }
    }

    /// A dashboard row with a label of its own (a receiver's name, a numbered part).
    pub fn dashboard(icon: Option<char>, text: &'a str) -> Self {
        Self {
            icon,
            text,
            keeps_symbol_room: true,
        }
    }
}

impl<'a> From<&'a str> for RowLabel<'a> {
    fn from(text: &'a str) -> Self {
        Self {
            icon: None,
            text,
            keeps_symbol_room: false,
        }
    }
}

impl<'a> From<&'a String> for RowLabel<'a> {
    fn from(text: &'a String) -> Self {
        Self::from(text.as_str())
    }
}

/// The dimmed label of a row as the label style asks: symbol and text, or the text alone. A
/// dashboard row without a symbol of its own gets the generic one.
pub fn row_label(ui: &mut Ui, label: RowLabel) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let style = labels(ui.ctx());
    let text = || RichText::new(label.text).color(tokens.text_dim);
    // A dashboard row without a symbol of its own takes the generic one, so none looks empty.
    let generic = label.keeps_symbol_room.then_some(icons::GENERIC);
    let Some(icon) = label.icon.or(generic).filter(|_| style.shows_symbols()) else {
        return ui.label(text());
    };
    painted_icon(ui, icon, tokens.text_faint);
    ui.label(text())
}

/// A symbol painted in a slot of its own, without a name of its own: the widget beside it
/// names what it stands for.
pub fn painted_icon(ui: &mut Ui, icon: char, colour: egui::Color32) -> Response {
    let height = ui.spacing().interact_size.y;
    painted_icon_sized(ui, icon, colour, height)
}

fn painted_icon_sized(ui: &mut Ui, icon: char, colour: egui::Color32, height: f32) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ROW_ICON_WIDTH, height), Sense::hover());
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        icon,
        egui::FontId::proportional(ROW_ICON_SIZE),
        colour,
    );
    response
}

/// A slider whose rail shows the whole range, not only the part up to the handle: egui paints
/// the rail in the resting widget fill, which is the card's.
pub fn slider(ui: &mut Ui, slider: egui::Slider<'_>) -> Response {
    let rail = Tokens::get(ui.ctx()).rail();
    ui.scope(|ui| {
        ui.visuals_mut().widgets.inactive.bg_fill = rail;
        ui.add(slider)
    })
    .inner
}

/// Shown left of a control whose command is sent but not yet echoed by the receiver. Its room is
/// kept while nothing waits, so the control beside it does not jump when it comes and goes.
pub fn pending_slot(ui: &mut Ui, pending: bool) {
    let tokens = Tokens::get(ui.ctx());
    let marker = egui::Label::new(RichText::new(PENDING_MARKER).color(tokens.accent_foreground()));
    ui.add_visible(pending, marker);
}

/// How wide the drop-down or slots of a row of `row_width` are: [`COMBO_WIDTH`], in a narrow card
/// half the row, the same in every row so they still line up.
pub fn row_control_width(row_width: f32) -> f32 {
    COMBO_WIDTH.min(row_width / 2.0)
}

/// The room [`pending_slot`] takes with the gap beside it.
pub(super) fn pending_slot_width(ui: &Ui) -> f32 {
    text_width(ui, RichText::new(PENDING_MARKER)) + ui.spacing().item_spacing.x
}

/// The width left for a row's control once the label and the pending marker have theirs.
pub fn control_room(ui: &Ui) -> f32 {
    (ui.available_width() - pending_slot_width(ui)).max(0.0)
}

/// Space above a notice inside a dialog.
const DIALOG_NOTICE_GAP: f32 = 12.0;

/// A dialog's dimmed backdrop hides the dashboard's notice line, and in a floating window it is
/// missed: what sends commands shows the device's notice itself.
pub fn dialog_notice(ui: &mut Ui, language: Language, notice: Option<Text>) {
    let Some(notice) = notice else {
        return;
    };
    ui.add_space(DIALOG_NOTICE_GAP);
    notice_line(ui, tr(language, notice));
}

pub fn notice_line(ui: &mut Ui, text: &str) {
    ui.horizontal_wrapped(|ui| notice_words(ui, text));
}

/// A notice with the button that leads on; returns whether it was clicked.
pub fn notice_with_button(ui: &mut Ui, text: &str, button: &str) -> bool {
    ui.horizontal_wrapped(|ui| {
        notice_words(ui, text);
        ui.button(button).clicked()
    })
    .inner
}

fn notice_words(ui: &mut Ui, text: &str) {
    let tokens = Tokens::get(ui.ctx());
    ui.label(RichText::new(NOTICE_MARKER).color(tokens.warning));
    ui.label(RichText::new(text).color(tokens.warning));
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, RawInput, Shape};
    use egui_kittest::{Harness, kittest::Queryable};

    use super::*;
    use crate::ui::testing;
    use crate::ui::theme::{apply, install_fonts};

    fn collect(shape: &Shape, out: &mut Vec<egui::Color32>) {
        match shape {
            Shape::Rect(rect) => out.push(rect.fill),
            Shape::Circle(circle) => out.push(circle.fill),
            Shape::Vec(shapes) => shapes.iter().for_each(|inner| collect(inner, out)),
            _ => {}
        }
    }

    fn fills_of(dark: bool, draw: impl FnMut(&mut Ui)) -> Vec<egui::Color32> {
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        apply(&ctx, dark, &crate::appearance::Appearance::classic());
        let mut output = ctx.run_ui(RawInput::default(), draw);
        output.textures_delta.clear();
        let mut fills = Vec::new();
        output
            .shapes
            .iter()
            .for_each(|clipped| collect(&clipped.shape, &mut fills));
        fills
    }

    #[test]
    fn chips_go_to_the_next_line_whole() {
        assert_eq!(chip_lines(&[40.0, 40.0, 40.0], 100.0, 5.0), [0..2, 2..3]);
        let one_line = std::ops::Range { start: 0, end: 2 };
        assert_eq!(chip_lines(&[40.0, 40.0], 85.0, 5.0), [one_line]);
        assert_eq!(chip_lines(&[150.0, 20.0], 100.0, 5.0), [0..1, 1..2]);
        assert_eq!(
            chip_lines(&[], 100.0, 5.0),
            Vec::<std::ops::Range<usize>>::new()
        );
    }

    /// A setting row without a symbol of its own showed an empty gap; it gets a plain point.
    #[test]
    fn a_row_without_its_own_symbol_draws_the_generic_one() {
        fn texts(shape: &Shape, out: &mut String) {
            match shape {
                Shape::Text(text) => out.push_str(text.galley.text()),
                Shape::Vec(shapes) => shapes.iter().for_each(|inner| texts(inner, out)),
                _ => {}
            }
        }
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        apply(&ctx, true, &crate::appearance::Appearance::classic());
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            row_label(ui, RowLabel::dashboard(None, "Upscaler"));
        });
        output.textures_delta.clear();
        let mut painted = String::new();
        for clipped in &output.shapes {
            texts(&clipped.shape, &mut painted);
        }
        assert!(painted.contains(icons::GENERIC), "{painted:?}");
    }

    #[test]
    fn widgets_use_token_colours() {
        for dark in [true, false] {
            let tokens = Tokens::for_mode(dark);
            let fills = fills_of(dark, |ui| {
                card(ui, "Title", |ui| {
                    status_dot(ui, DeviceStatus::Online, "Online")
                });
            });
            assert!(fills.contains(&tokens.card), "card fill, dark={dark}");
            assert!(fills.contains(&tokens.success), "dot fill, dark={dark}");
        }
    }

    /// The colours a harness draws with: those of the first start.
    fn harness_tokens() -> Tokens {
        Tokens::built_in(crate::appearance::DashboardLayout::default(), true)
    }

    /// A harness with fonts and theme ready, accessibility check on.
    fn harness_with_state<S>(
        mut draw: impl FnMut(&mut Ui, &mut S) + 'static,
        state: S,
    ) -> Harness<'static, S> {
        let mut harness = Harness::builder().build_ui_state(
            move |ui, state| {
                if testing::ready(ui) {
                    draw(ui, state);
                }
            },
            state,
        );
        harness.step();
        harness
    }

    fn toggle_harness(on: bool, enabled: bool) -> Harness<'static, Option<bool>> {
        harness_with_state(
            move |ui, requested| {
                if let Some(value) = toggle(ui, "Mute", on, enabled) {
                    *requested = Some(value);
                }
            },
            None,
        )
    }

    /// Rectangles filled with `colour`, as their sizes.
    fn sizes_filled_with(
        dark: bool,
        colour: egui::Color32,
        draw: impl FnMut(&mut Ui),
    ) -> Vec<Vec2> {
        fn walk(shape: &Shape, colour: egui::Color32, out: &mut Vec<Vec2>) {
            match shape {
                Shape::Rect(rect) if rect.fill == colour => out.push(rect.rect.size()),
                Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, colour, out)),
                _ => {}
            }
        }
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        apply(&ctx, dark, &crate::appearance::Appearance::classic());
        let mut output = ctx.run_ui(RawInput::default(), draw);
        output.textures_delta.clear();
        let mut sizes = Vec::new();
        for clipped in &output.shapes {
            walk(&clipped.shape, colour, &mut sizes);
        }
        sizes
    }

    /// A filled accent behind the chosen tab competed with every switch and slider in the accent.
    #[test]
    fn a_selected_tab_is_underlined_not_filled() {
        for dark in [true, false] {
            let accent = Tokens::for_mode(dark).accent;
            let sizes = sizes_filled_with(dark, accent, |ui| {
                tab(ui, None, "Listen", true);
            });
            assert!(!sizes.is_empty(), "no accent mark, dark={dark}");
            for size in sizes {
                assert!(size.y <= 3.0, "accent area {size:?}, dark={dark}");
            }
        }
    }

    #[test]
    fn status_dot_has_the_token_colour_of_every_status() {
        for dark in [true, false] {
            let tokens = Tokens::for_mode(dark);
            let expected = [
                (DeviceStatus::Online, tokens.success),
                (DeviceStatus::Standby, tokens.text_dim),
                (DeviceStatus::Connecting, tokens.warning),
                (DeviceStatus::Synchronising, tokens.warning),
                (DeviceStatus::Offline, tokens.text_faint),
            ];
            for (status, colour) in expected {
                let fills = fills_of(dark, |ui| status_dot(ui, status, "status"));
                assert_eq!(fills, vec![colour], "{status:?}, dark={dark}");
            }
        }
    }

    #[test]
    fn toggle_requests_the_opposite_state_without_changing_itself() {
        for on in [false, true] {
            let mut harness = toggle_harness(on, true);
            harness.get_by_role(Role::Switch).click();
            harness.run();
            assert_eq!(*harness.state(), Some(!on), "from on={on}");
        }
    }

    fn painted_fills<S>(harness: &Harness<'_, S>) -> Vec<egui::Color32> {
        let mut fills = Vec::new();
        for clipped in &harness.output().shapes {
            collect(&clipped.shape, &mut fills);
        }
        fills
    }

    fn painted_ring_colours<S>(harness: &Harness<'_, S>) -> Vec<egui::Color32> {
        fn walk(shape: &Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                Shape::Rect(rect) if rect.stroke.width == FOCUS_RING_WIDTH => {
                    out.push(rect.stroke.color)
                }
                Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, out)),
                _ => {}
            }
        }
        let mut colours = Vec::new();
        for clipped in &harness.output().shapes {
            walk(&clipped.shape, &mut colours);
        }
        colours
    }

    #[test]
    fn hovered_enabled_toggle_draws_the_hover_colour() {
        let tokens = harness_tokens();
        let mut harness = toggle_harness(false, true);
        assert!(!painted_fills(&harness).contains(&tokens.hover));
        harness.get_by_role(Role::Switch).hover();
        harness.run();
        assert!(painted_fills(&harness).contains(&tokens.hover));
    }

    #[test]
    fn hovered_on_toggle_draws_the_hover_accent() {
        let tokens = harness_tokens();
        let mut harness = toggle_harness(true, true);
        assert!(painted_fills(&harness).contains(&tokens.accent));
        harness.get_by_role(Role::Switch).hover();
        harness.run();
        assert!(painted_fills(&harness).contains(&tokens.accent_hover));
    }

    #[test]
    fn hovered_disabled_toggle_draws_no_hover_colour() {
        let tokens = harness_tokens();
        for on in [false, true] {
            let mut harness = toggle_harness(on, false);
            harness.get_by_role(Role::Switch).hover();
            harness.run();
            let fills = painted_fills(&harness);
            assert!(!fills.contains(&tokens.hover), "off/on={on}");
            assert!(!fills.contains(&tokens.accent_hover), "off/on={on}");
        }
    }

    #[test]
    fn focused_toggle_draws_the_focus_ring() {
        let tokens = harness_tokens();
        let mut harness = toggle_harness(false, true);
        assert!(!painted_ring_colours(&harness).contains(&tokens.accent));
        harness.get_by_role(Role::Switch).focus();
        harness.run();
        assert!(painted_ring_colours(&harness).contains(&tokens.accent));
    }

    #[test]
    fn disabled_toggle_requests_nothing() {
        let mut harness = toggle_harness(false, false);
        harness.get_by_role(Role::Switch).click();
        harness.run();
        assert_eq!(*harness.state(), None);
    }

    #[test]
    fn stepper_reports_the_clicked_side_only() {
        for (label, expected) in [
            (
                "+",
                StepperResponse {
                    down: false,
                    up: true,
                },
            ),
            (
                "−",
                StepperResponse {
                    down: true,
                    up: false,
                },
            ),
        ] {
            let mut harness = harness_with_state(
                |ui, response: &mut StepperResponse| {
                    let clicked = stepper(ui, "-30,0 dB", true);
                    response.down |= clicked.down;
                    response.up |= clicked.up;
                },
                StepperResponse::default(),
            );
            harness.get_by_label(label).click();
            harness.run();
            assert_eq!(*harness.state(), expected, "clicked {label}");
        }
    }

    #[test]
    fn stepper_keeps_minus_on_the_left_in_a_right_to_left_row() {
        let mut harness = harness_with_state(
            |ui, response: &mut StepperResponse| {
                let clicked = labelled_row(ui, "Bass", |ui| stepper(ui, "0,0 dB", true));
                response.down |= clicked.down;
                response.up |= clicked.up;
            },
            StepperResponse::default(),
        );
        let minus = harness.get_by_label("−").rect();
        let plus = harness.get_by_label("+").rect();
        assert!(minus.right() < plus.left());
        harness.get_by_label("−").click();
        harness.run();
        assert_eq!(
            *harness.state(),
            StepperResponse {
                down: true,
                up: false
            }
        );
    }
    fn painted_strokes<S>(harness: &Harness<'_, S>) -> Vec<Stroke> {
        fn walk(shape: &Shape, out: &mut Vec<Stroke>) {
            match shape {
                Shape::Rect(rect) => out.push(rect.stroke),
                Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, out)),
                _ => {}
            }
        }
        let mut strokes = Vec::new();
        for clipped in &harness.output().shapes {
            walk(&clipped.shape, &mut strokes);
        }
        strokes
    }

    /// An unticked checkbox on a card had no visible box.
    #[test]
    fn an_unticked_checkbox_shows_its_box() {
        let tokens = harness_tokens();
        let harness = harness_with_state(
            |ui, checked: &mut bool| {
                check_box(ui, egui::Checkbox::new(checked, "Show"));
            },
            false,
        );
        assert!(
            painted_strokes(&harness)
                .iter()
                .any(|stroke| stroke.width > 0.0 && stroke.color == tokens.field_border),
            "{:?}",
            painted_strokes(&harness)
        );
    }

    /// Every checkbox goes through [`check_box`], so none is drawn without its box.
    #[test]
    fn no_checkbox_bypasses_the_framed_one() {
        let folder = std::path::Path::new(
            &std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
        )
        .join("src");
        let mut offenders = Vec::new();
        let mut pending = vec![folder];
        while let Some(current) = pending.pop() {
            for entry in std::fs::read_dir(&current).expect("readable folder") {
                let path = entry.expect("entry").path();
                if path.is_dir() {
                    pending.push(path);
                    continue;
                }
                if path.ends_with("widgets.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap_or_default();
                if source.contains(".checkbox(") || source.contains("add_enabled(enabled, Checkbox")
                {
                    offenders.push(path.display().to_string());
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "draw checkboxes with check_box: {offenders:?}"
        );
    }

    /// A light accent on the dark theme made the focus outline of text fields black.
    #[test]
    fn a_focused_text_field_outline_stays_visible() {
        use crate::appearance::{Appearance, Rgb};
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let appearance = Appearance {
            accent: Some(Rgb([0xff, 0xd4, 0x00])),
            ..Appearance::classic()
        };
        apply(&ctx, true, &appearance);
        let mut text = String::new();
        let mut draw = |ui: &mut Ui| {
            text_field(ui, TextEdit::singleline(&mut text)).request_focus();
        };
        ctx.run_ui(RawInput::default(), &mut draw)
            .textures_delta
            .clear();
        let mut output = ctx.run_ui(RawInput::default(), &mut draw);
        output.textures_delta.clear();
        let mut strokes = Vec::new();
        fn walk(shape: &Shape, out: &mut Vec<egui::Color32>) {
            match shape {
                Shape::Rect(rect) if rect.stroke.width > 0.0 => out.push(rect.stroke.color),
                Shape::Vec(shapes) => shapes.iter().for_each(|inner| walk(inner, out)),
                _ => {}
            }
        }
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut strokes);
        }
        assert!(!strokes.is_empty());
        assert!(!strokes.contains(&egui::Color32::BLACK), "{strokes:?}");
    }

    /// On a card or dialog, whose fill a resting button shared, buttons looked like plain text.
    #[test]
    fn a_button_stands_out_from_the_card() {
        for dark in [true, false] {
            let tokens = if dark {
                Tokens::dark()
            } else {
                Tokens::light()
            };
            let fills = fills_of(dark, |ui| {
                let _ = ui.button("Close");
            });
            assert!(fills.contains(&tokens.field), "dark={dark}: {fills:?}");
        }
    }

    /// Dragging the volume slider made the buttons above it jump, because the
    /// pending marker took its room only while a command was waiting.
    #[test]
    fn a_pending_step_keeps_the_buttons_in_place() {
        let mut harness = harness_with_state(
            |ui, pending: &mut bool| {
                stepper_row(ui, "Volume", "-30,0 dB", *pending);
            },
            false,
        );
        let before = harness.get_by_label(MINUS).rect();
        *harness.state_mut() = true;
        harness.run();
        let after = harness.get_by_label(MINUS).rect();
        assert_eq!(before, after);
    }

    /// The empty part of a slider's rail was the card's colour, so the range
    /// could not be seen.
    #[test]
    fn a_slider_rail_shows_the_whole_range() {
        let tokens = harness_tokens();
        let mut harness = harness_with_state(
            |ui, value: &mut f32| {
                let named = egui::Slider::new(value, 0.0..=1.0).text("Brightness");
                slider(ui, named.show_value(false));
            },
            0.0_f32,
        );
        harness.run();
        let fills = painted_fills(&harness);
        assert!(
            fills.contains(&tokens.rail()),
            "{fills:?} {:?}",
            tokens.rail()
        );
    }

    /// The kept room for the pending marker sits left of a control, so steppers end at the
    /// row's edge like switches do.
    #[test]
    fn a_stepper_ends_at_the_rows_edge_like_a_switch() {
        let mut harness = harness_with_state(
            |ui, _: &mut ()| {
                toggle_row(ui, "Mute", false, false);
                stepper_row(ui, "Volume", "-30,0 dB", false);
            },
            (),
        );
        harness.run();
        let switch = harness.get_by_role(Role::Switch).rect();
        let plus = harness.get_by_label(PLUS).rect();
        assert_eq!(switch.right(), plus.right());
    }
}
