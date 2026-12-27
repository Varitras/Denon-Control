//! The remote window for the receiver's on-screen menu: a floating window of keys beside the
//! dashboard, which stays usable. It only draws and reports the key pressed; the dashboard
//! decides what is sent and whether the window holds the keyboard.

use eframe::egui::{
    Align2, Color32, Context, FontFamily, FontId, Frame, Id, Key, LayerId, Rect, Response, Role,
    Sense, Stroke, StrokeKind, TextStyle, Ui, WidgetInfo, Window, pos2, vec2,
};

use super::icons;
use super::theme::{FAMILY_MEDIUM, RADIUS_SMALL, Tokens};
use super::widgets::{MINUS, PLUS};
use crate::model::remote::{RemoteAvailability, RemoteKey};
use crate::text::{Language, Text, tr};

/// One id in every language, so a language switch keeps the window open and in place.
const REMOTE_WINDOW_ID: &str = "remote-window";
const KEY_ID: &str = "remote-key";
const CLOSE_ID: &str = "remote-close";
/// The smallest key, large enough to hit; wider when a word needs it.
pub const REMOTE_KEY_WIDTH: f32 = 68.0;
pub const REMOTE_KEY_HEIGHT: f32 = 36.0;
/// Room left and right of the widest word on a key.
pub const KEY_PADDING: f32 = 10.0;
pub const KEY_TEXT_SIZE: f32 = 13.0;
/// Arrows and volume signs, larger than the words: thin outlines read small at text size.
const KEY_SYMBOL_SIZE: f32 = 20.0;
const KEY_GAP: f32 = 6.0;
/// Groups of keys sit apart, as on the receiver's own remote.
const GROUP_GAP: f32 = 14.0;
const COLUMNS: f32 = 3.0;
const LEFT: f32 = 0.0;
const MIDDLE: f32 = 1.0;
const RIGHT: f32 = 2.0;
const CAPTION_HEIGHT: f32 = 18.0;
const HINT_TEXT_SIZE: f32 = 12.0;
const HINT_LINE_HEIGHT: f32 = 17.0;
const DOT_RADIUS: f32 = 3.0;
const DOT_GAP: f32 = 6.0;
/// The window's frame while it holds the keyboard.
const FOCUS_STROKE: f32 = 1.5;
/// Room between the window and the right edge of the app window.
const REMOTE_EDGE_GAP: f32 = 12.0;
const CLOSE_SIZE: f32 = 20.0;
const CLOSE_ARM: f32 = 4.5;
const CLOSE_STROKE: f32 = 1.5;
const KEY_STROKE: f32 = 1.0;

/// The keyboard keys the remote takes while it holds the keyboard; Escape is not one of them.
pub const KEYBOARD_KEYS: [Key; 6] = [
    Key::ArrowUp,
    Key::ArrowDown,
    Key::ArrowLeft,
    Key::ArrowRight,
    Key::Enter,
    Key::Backspace,
];

pub fn keyboard_key(key: Key) -> Option<RemoteKey> {
    match key {
        Key::ArrowUp => Some(RemoteKey::Up),
        Key::ArrowDown => Some(RemoteKey::Down),
        Key::ArrowLeft => Some(RemoteKey::Left),
        Key::ArrowRight => Some(RemoteKey::Right),
        Key::Enter => Some(RemoteKey::Enter),
        Key::Backspace => Some(RemoteKey::Back),
        _ => None,
    }
}

/// What the window shows, decided by the dashboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RemoteView {
    pub availability: RemoteAvailability,
    pub menu_open: bool,
    /// The window holds the keyboard.
    pub keyboard: bool,
    /// Just below the header: where the window opens.
    pub top: f32,
    /// Its right edge when it opens; `None` for the app window's.
    pub right: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RemoteResponse {
    pub pressed: Option<RemoteKey>,
    /// The window's × was clicked.
    pub closed: bool,
    /// Where the window is, for the click that gives it the keyboard.
    pub area: Option<Rect>,
    /// Where the window was drawn, to tell whether another window lies over it.
    pub layer: Option<LayerId>,
}

/// The arrows keep their symbols in every label style: a word per arrow would not fit a key.
enum Face {
    Word,
    Symbol(char),
    Sign(&'static str),
}

fn key_text(key: RemoteKey) -> Text {
    match key {
        RemoteKey::Setup => Text::RemoteSetup,
        RemoteKey::ChannelLevel => Text::RemoteChannelLevel,
        RemoteKey::Info => Text::RemoteInfo,
        RemoteKey::Up => Text::RemoteUp,
        RemoteKey::Down => Text::RemoteDown,
        RemoteKey::Left => Text::RemoteLeft,
        RemoteKey::Right => Text::RemoteRight,
        RemoteKey::Enter => Text::RemoteEnter,
        RemoteKey::Back => Text::RemoteBack,
        RemoteKey::Options => Text::RemoteOptions,
        RemoteKey::VolumeDown => Text::RemoteVolumeDown,
        RemoteKey::Mute => Text::Mute,
        RemoteKey::VolumeUp => Text::RemoteVolumeUp,
    }
}

/// Volume steps show the same signs as the app's steppers.
fn face(key: RemoteKey) -> Face {
    match key {
        RemoteKey::Up => Face::Symbol(icons::CHEVRON_UP),
        RemoteKey::Down => Face::Symbol(icons::CHEVRON_DOWN),
        RemoteKey::Left => Face::Symbol(icons::CHEVRON_LEFT),
        RemoteKey::Right => Face::Symbol(icons::CHEVRON_RIGHT),
        RemoteKey::VolumeDown => Face::Sign(MINUS),
        RemoteKey::VolumeUp => Face::Sign(PLUS),
        RemoteKey::Setup
        | RemoteKey::ChannelLevel
        | RemoteKey::Info
        | RemoteKey::Enter
        | RemoteKey::Back
        | RemoteKey::Options
        | RemoteKey::Mute => Face::Word,
    }
}

const WORD_KEYS: [RemoteKey; 7] = [
    RemoteKey::Setup,
    RemoteKey::ChannelLevel,
    RemoteKey::Info,
    RemoteKey::Enter,
    RemoteKey::Back,
    RemoteKey::Options,
    RemoteKey::Mute,
];

fn key_font() -> FontId {
    FontId::new(KEY_TEXT_SIZE, FontFamily::Name(FAMILY_MEDIUM.into()))
}

fn symbol_font() -> FontId {
    FontId::proportional(KEY_SYMBOL_SIZE)
}

/// The width of a key column: the widest word of either language plus padding, so the window
/// keeps its size and place when the language changes.
fn column_width(ui: &Ui) -> f32 {
    let widest = Language::ALL
        .into_iter()
        .flat_map(|language| WORD_KEYS.map(|key| tr(language, key_text(key))))
        .map(|word| {
            ui.painter()
                .layout_no_wrap(word.to_owned(), key_font(), Color32::WHITE)
                .size()
                .x
        })
        .fold(0.0, f32::max);
    (widest + 2.0 * KEY_PADDING).max(REMOTE_KEY_WIDTH)
}

fn grid_width(column: f32) -> f32 {
    COLUMNS * column + (COLUMNS - 1.0) * KEY_GAP
}

pub fn show(ctx: &Context, language: Language, view: RemoteView) -> RemoteResponse {
    let tokens = Tokens::get(ctx);
    let mut frame = Frame::window(&ctx.global_style());
    if view.keyboard {
        frame = frame.stroke(Stroke::new(FOCUS_STROKE, tokens.accent_foreground()));
    }
    let edge = ctx.content_rect().right() - REMOTE_EDGE_GAP;
    let right = view.right.unwrap_or(edge);
    let mut response = RemoteResponse::default();
    let shown = Window::new(tr(language, Text::RemoteTitle))
        .id(Id::unique(REMOTE_WINDOW_ID))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(true)
        .frame(frame)
        .pivot(Align2::RIGHT_TOP)
        .default_pos(pos2(right, view.top))
        .show(ctx, |ui| {
            let width = grid_width(column_width(ui));
            response.closed = title_row(ui, language, width);
            ui.add_space(GROUP_GAP - ui.spacing().item_spacing.y);
            let available = view.availability == RemoteAvailability::Available;
            response.pressed = ui
                .add_enabled_ui(available, |ui| keys(ui, language, view.menu_open))
                .inner;
            hints(ui, language, width, view);
        });
    let shown = shown.map(|shown| shown.response);
    response.area = shown.as_ref().map(|shown| shown.rect);
    response.layer = shown.map(|shown| shown.layer_id);
    response
}

/// The title and the window's ×, named like every other window's close button; returns
/// whether it was clicked.
fn title_row(ui: &mut Ui, language: Language, width: f32) -> bool {
    let (row, _) = ui.allocate_exact_size(vec2(width, CLOSE_SIZE), Sense::hover());
    let tokens = Tokens::get(ui.ctx());
    let title = tr(language, Text::RemoteTitle);
    let font = TextStyle::Heading.resolve(ui.style());
    ui.painter().text(
        row.center(),
        Align2::CENTER_CENTER,
        title,
        font,
        tokens.text,
    );
    let close = Rect::from_min_size(
        pos2(row.right() - CLOSE_SIZE, row.top()),
        vec2(CLOSE_SIZE, CLOSE_SIZE),
    );
    let name = tr(language, Text::Close);
    let response = ui.interact(close, ui.scope_id().with(CLOSE_ID), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let colour = if response.hovered() {
        tokens.text
    } else {
        tokens.text_dim
    };
    let stroke = Stroke::new(CLOSE_STROKE, colour);
    let centre = close.center();
    let painter = ui.painter();
    painter.line_segment(
        [
            centre + vec2(-CLOSE_ARM, -CLOSE_ARM),
            centre + vec2(CLOSE_ARM, CLOSE_ARM),
        ],
        stroke,
    );
    painter.line_segment(
        [
            centre + vec2(-CLOSE_ARM, CLOSE_ARM),
            centre + vec2(CLOSE_ARM, -CLOSE_ARM),
        ],
        stroke,
    );
    response.on_hover_text(name).clicked()
}

/// Setup, channel level and Info; the cross with OK in the middle, Back and Option in its
/// lower corners; the volume row below its caption.
fn keys(ui: &mut Ui, language: Language, menu_open: bool) -> Option<RemoteKey> {
    let column = column_width(ui);
    let width = grid_width(column);
    let row = REMOTE_KEY_HEIGHT + KEY_GAP;
    let cross = REMOTE_KEY_HEIGHT + GROUP_GAP;
    let caption = cross + 2.0 * row + REMOTE_KEY_HEIGHT + GROUP_GAP;
    let volume = caption + CAPTION_HEIGHT;
    let height = volume + REMOTE_KEY_HEIGHT;
    let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let cell = |position: f32, top: f32| {
        let left = position * (column + KEY_GAP);
        Rect::from_min_size(area.min + vec2(left, top), vec2(column, REMOTE_KEY_HEIGHT))
    };
    let placed = [
        (RemoteKey::Setup, cell(LEFT, 0.0)),
        (RemoteKey::ChannelLevel, cell(MIDDLE, 0.0)),
        (RemoteKey::Info, cell(RIGHT, 0.0)),
        (RemoteKey::Up, cell(MIDDLE, cross)),
        (RemoteKey::Left, cell(LEFT, cross + row)),
        (RemoteKey::Enter, cell(MIDDLE, cross + row)),
        (RemoteKey::Right, cell(RIGHT, cross + row)),
        (RemoteKey::Back, cell(LEFT, cross + 2.0 * row)),
        (RemoteKey::Down, cell(MIDDLE, cross + 2.0 * row)),
        (RemoteKey::Options, cell(RIGHT, cross + 2.0 * row)),
        (RemoteKey::VolumeDown, cell(LEFT, volume)),
        (RemoteKey::Mute, cell(MIDDLE, volume)),
        (RemoteKey::VolumeUp, cell(RIGHT, volume)),
    ];
    let caption = Rect::from_min_size(area.min + vec2(0.0, caption), vec2(width, CAPTION_HEIGHT));
    centred_text(
        ui,
        caption,
        tr(language, Text::Volume),
        dim_colour(ui),
        None,
    );
    let mut pressed = None;
    for (key, rect) in placed {
        if remote_key(ui, rect, language, key, menu_open).clicked() {
            pressed = Some(key);
        }
    }
    pressed
}

struct KeyLook {
    fill: Color32,
    stroke: Stroke,
    text: Color32,
}

fn key_look(ui: &Ui, response: &Response, selected: bool) -> KeyLook {
    let tokens = Tokens::get(ui.ctx());
    if !ui.is_enabled() {
        return KeyLook {
            fill: tokens.canvas,
            stroke: Stroke::new(KEY_STROKE, tokens.card_border),
            text: tokens.text_faint,
        };
    }
    if selected {
        return KeyLook {
            fill: tokens.accent,
            stroke: Stroke::new(KEY_STROKE, tokens.accent),
            text: tokens.accent_text,
        };
    }
    let fill = if response.is_pointer_button_down_on() {
        tokens.pressed
    } else if response.hovered() {
        tokens.hover
    } else {
        tokens.field
    };
    KeyLook {
        fill,
        stroke: Stroke::new(KEY_STROKE, tokens.field_border),
        text: tokens.text,
    }
}

/// One key; Setup looks toggled while the menu is open and says so to a screen reader.
fn remote_key(
    ui: &mut Ui,
    rect: Rect,
    language: Language,
    key: RemoteKey,
    menu_open: bool,
) -> Response {
    let name = tr(language, key_text(key));
    let response = ui.interact(rect, ui.scope_id().with((KEY_ID, key)), Sense::click());
    let enabled = ui.is_enabled();
    let toggles = key == RemoteKey::Setup;
    let selected = toggles && menu_open;
    response.widget_info(|| {
        if toggles {
            return WidgetInfo::selected(Role::Button, enabled, selected, name);
        }
        WidgetInfo::labeled(Role::Button, enabled, name)
    });
    let look = key_look(ui, &response, selected);
    let painter = ui.painter();
    painter.rect(
        rect,
        RADIUS_SMALL,
        look.fill,
        look.stroke,
        StrokeKind::Inside,
    );
    let centre = rect.center();
    match face(key) {
        Face::Word => {
            painter.text(centre, Align2::CENTER_CENTER, name, key_font(), look.text);
            response
        }
        Face::Symbol(symbol) => {
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                symbol,
                symbol_font(),
                look.text,
            );
            response.on_hover_text(name)
        }
        Face::Sign(sign) => {
            painter.text(
                centre,
                Align2::CENTER_CENTER,
                sign,
                symbol_font(),
                look.text,
            );
            response.on_hover_text(name)
        }
    }
}

fn dim_colour(ui: &Ui) -> Color32 {
    let tokens = Tokens::get(ui.ctx());
    if ui.is_enabled() {
        tokens.text_dim
    } else {
        tokens.text_faint
    }
}

/// Below the keys: why nothing can be sent, or which keyboard keys work and whether the
/// window holds the keyboard now.
fn hints(ui: &mut Ui, language: Language, width: f32, view: RemoteView) {
    let tokens = Tokens::get(ui.ctx());
    ui.add_space(GROUP_GAP - ui.spacing().item_spacing.y);
    let notice = match view.availability {
        RemoteAvailability::Available => None,
        RemoteAvailability::NotConnected => Some(Text::RemoteNotConnected),
        RemoteAvailability::ReceiverOff => Some(Text::RemoteReceiverOff),
    };
    if let Some(notice) = notice {
        hint_line(ui, width, tr(language, notice), tokens.text_dim, None);
        return;
    }
    hint_line(
        ui,
        width,
        tr(language, Text::RemoteKeys),
        tokens.text_dim,
        None,
    );
    if view.keyboard {
        let active = tr(language, Text::RemoteKeyboardActive);
        hint_line(
            ui,
            width,
            active,
            tokens.text,
            Some(tokens.accent_foreground()),
        );
        return;
    }
    let click = tr(language, Text::RemoteClickToUse);
    hint_line(ui, width, click, tokens.text_dim, None);
}

fn hint_line(ui: &mut Ui, width: f32, text: &str, colour: Color32, dot: Option<Color32>) {
    let font = FontId::proportional(HINT_TEXT_SIZE);
    let galley = ui.painter().layout(text.to_owned(), font, colour, width);
    let height = galley.size().y.max(HINT_LINE_HEIGHT);
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    centred_text(ui, rect, text, colour, dot);
}

/// `text` centred in `rect`, after a dot if given; a screen reader reads it as a label.
fn centred_text(ui: &Ui, rect: Rect, text: &str, colour: Color32, dot: Option<Color32>) {
    let response = ui.interact(rect, ui.scope_id().with(text), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), text));
    let font = FontId::proportional(HINT_TEXT_SIZE);
    let galley = ui
        .painter()
        .layout(text.to_owned(), font, colour, rect.width());
    let dot_room = dot.map_or(0.0, |_| 2.0 * DOT_RADIUS + DOT_GAP);
    let left = rect.center().x - (galley.size().x + dot_room) / 2.0;
    let painter = ui.painter();
    if let Some(dot) = dot {
        painter.circle_filled(pos2(left + DOT_RADIUS, rect.center().y), DOT_RADIUS, dot);
    }
    let top = rect.center().y - galley.size().y / 2.0;
    painter.galley(pos2(left + dot_room, top), galley, colour);
}
