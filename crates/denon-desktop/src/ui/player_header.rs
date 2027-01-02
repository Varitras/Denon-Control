//! The strip above the tabs in the "with header" layout: what plays, its buttons and the main
//! zone's volume, in one of three forms. Which parts of the tabs it stands in for is decided in
//! `model::player_header`; here it is only drawn, with the functions the rows use.

use denon_core::{Zone, is_heos_source};
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    Align, Align2, Button, CornerRadius, FontFamily, FontId, Id, Label, Layout, Rect, Response,
    RichText, Role, Sense, Stroke, StrokeKind, TextStyle, TextWrapMode, Ui, UiBuilder, WidgetInfo,
    pos2, vec2,
};

use super::cover::cover;
use super::playback::{self, HeaderButtons, ROUND_PLAY_SIDE};
use super::position_bar::{self, BarPlace};
use super::theme::{FAMILY_SEMI_BOLD, RADIUS_SMALL, RADIUS_WINDOW, Tokens, labels};
use super::widgets::{
    MINUS, PLUS, UNKNOWN_VALUE, focus_ring, pending_slot, pending_slot_width, text_width,
};
use super::{ViewState, controls, icons};
use crate::model::action::{Action, ControlId};
use crate::model::dashboard::signal_line;
use crate::model::device::DeviceModel;
use crate::model::player_header::{
    HeaderForm, HeaderStrip, HeaderWords, main_zone_control, playing_media,
};
use crate::text::{Text, tr};

const STRIP_ID: &str = "player-header";
const WIDE_HEIGHT: f32 = 150.0;
const NARROW_HEIGHT: f32 = 178.0;
const LOW_HEIGHT: f32 = 48.0;
const NARROW_COVER_SIDE: f32 = 104.0;
const WIDE_MARGIN: f32 = 20.0;
const TIGHT_MARGIN: f32 = 14.0;
const VOLUME_WIDTH: f32 = 300.0;
/// The large reading with its unit and the mark of a change on its way.
const READING_WIDTH: f32 = 130.0;
/// Between the words and the volume beside them.
const VOLUME_GAP: f32 = 28.0;
/// Brings the reading and the slider to the middle of the wide strip.
const VOLUME_TOP: f32 = 34.0;
const WORDS_TOP: f32 = 16.0;
const WORDS_BOTTOM: f32 = 12.0;
const NARROW_INSET: f32 = 5.0;
const PLAYER_ROW_HEIGHT: f32 = 38.0;
const NARROW_PLAYER_ROW_HEIGHT: f32 = 34.0;
/// Between the buttons and the time beside them.
const TIME_GAP: f32 = 12.0;
/// As many lines of small text as the buttons are tall.
const NOTE_LINES: usize = 2;
/// Two times of more than an hour stand clear of each other under a bar this wide.
const BAR_MINIMUM_WIDTH: f32 = 100.0;
/// Between the title and the buttons at its right.
const LIBRARY_GAP: f32 = 12.0;
/// The lines under the title stand closer than the rows of a card.
const LINE_GAP: f32 = 2.0;
const VOLUME_ROW_HEIGHT: f32 = 36.0;
const VOLUME_ROW_GAP: f32 = 10.0;
/// Larger than a row's buttons: these are the ones used most.
const BUTTON_SIDE: f32 = 26.0;
/// Of the low strip: the title gives way to the slider, which is useless when shorter.
const LOW_TITLE_SHARE: f32 = 0.45;
const SOURCE_ICON_SHARE: f32 = 0.3;
const SIGNAL_SEPARATOR: &str = "·";
const TIME_SEPARATOR: &str = " / ";

/// The type sizes of the words, per form.
struct WordSizes {
    title: f32,
    details: f32,
    origin: f32,
}

const WIDE_WORDS: WordSizes = WordSizes {
    title: 23.0,
    details: 14.0,
    origin: 12.0,
};
const NARROW_WORDS: WordSizes = WordSizes {
    title: 18.0,
    details: 13.0,
    origin: 11.0,
};
const LOW_TITLE_SIZE: f32 = 15.0;
const READING_SIZE: f32 = 31.0;

/// Draws the strip, unless the layout has none. Offline it is dimmed and locked like the cards.
pub(super) fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    strip: HeaderStrip,
    actions: &mut Vec<Action>,
) {
    let HeaderStrip::Shown { form, .. } = strip else {
        return;
    };
    let height = match form {
        HeaderForm::Wide => WIDE_HEIGHT,
        HeaderForm::Narrow => NARROW_HEIGHT,
        HeaderForm::Low => LOW_HEIGHT,
    };
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint_background(ui, rect);
    // The parts have ids of their own, not counted from the widgets above: a notice that comes or
    // goes there would otherwise end a drag of the volume.
    let id = Id::unique((STRIP_ID, model.name.as_str()));
    let ui = &mut ui.new_child(UiBuilder::new().max_rect(rect));
    ui.add_enabled_ui(model.can_control(), |ui| match form {
        HeaderForm::Wide => wide(ui, model, view, rect, id, actions),
        HeaderForm::Narrow => narrow(ui, model, view, rect, id, actions),
        HeaderForm::Low => low(ui, model, view, rect, id, actions),
    });
}

fn paint_background(ui: &Ui, rect: Rect) {
    let tokens = Tokens::get(ui.ctx());
    let border = if tokens.flat_cards {
        Stroke::NONE
    } else {
        Stroke::new(1.0, tokens.card_border)
    };
    let radius = CornerRadius::same(RADIUS_WINDOW);
    ui.painter()
        .rect(rect, radius, tokens.card, border, StrokeKind::Inside);
}

/// The parts of the strip, each drawn in a place and under an id of its own.
#[derive(Clone, Copy, Debug, Hash)]
enum Part {
    Picture,
    Player,
    Library,
    Words,
    Headphones,
    Reading,
    Buttons,
    Slider,
}

fn part<R>(
    ui: &mut Ui,
    strip: Id,
    part: Part,
    rect: Rect,
    layout: Layout,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let place = UiBuilder::new()
        .scope_id(strip.with(part))
        .max_rect(rect)
        .layout(layout);
    add_contents(&mut ui.new_child(place))
}

fn top_down() -> Layout {
    Layout::top_down(Align::Min)
}

fn in_a_row() -> Layout {
    Layout::left_to_right(Align::Center)
}

fn wide(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    rect: Rect,
    id: Id,
    actions: &mut Vec<Action>,
) {
    let cover = Rect::from_min_size(rect.min, vec2(rect.height(), rect.height()));
    // Words in place of the symbols need more room than the volume otherwise has.
    let beside_buttons = READING_WIDTH + controls::headphone_symbols_room(ui);
    let volume_width = VOLUME_WIDTH.max(beside_buttons + volume_buttons_width(ui, view));
    let volume_left = rect.right() - WIDE_MARGIN - volume_width;
    let volume = Rect::from_min_max(
        pos2(volume_left, rect.top() + VOLUME_TOP),
        pos2(rect.right() - WIDE_MARGIN, rect.bottom()),
    );
    let words = Rect::from_min_max(
        pos2(cover.right() + WIDE_MARGIN, rect.top() + WORDS_TOP),
        pos2(volume.left() - VOLUME_GAP, rect.bottom() - WORDS_BOTTOM),
    );
    part(ui, id, Part::Picture, cover, top_down(), |ui| {
        picture(ui, model, view)
    });
    playing(ui, model, view, HeaderForm::Wide, words, id, actions);
    volume_block(ui, model, view, volume, id, actions);
}

fn narrow(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    rect: Rect,
    id: Id,
    actions: &mut Vec<Action>,
) {
    let cover = Rect::from_min_size(rect.min, vec2(NARROW_COVER_SIDE, NARROW_COVER_SIDE));
    let words = Rect::from_min_max(
        pos2(cover.right() + TIGHT_MARGIN, rect.top() + NARROW_INSET),
        pos2(rect.right() - TIGHT_MARGIN, cover.bottom()),
    );
    let volume = Rect::from_min_max(
        pos2(rect.left() + TIGHT_MARGIN, cover.bottom() + NARROW_INSET),
        pos2(rect.right() - TIGHT_MARGIN, rect.bottom()),
    );
    part(ui, id, Part::Picture, cover, top_down(), |ui| {
        picture(ui, model, view)
    });
    playing(ui, model, view, HeaderForm::Narrow, words, id, actions);
    volume_block(ui, model, view, volume, id, actions);
}

/// One row: play, the title, the volume and the zone's switches. The rest stays in the tabs.
fn low(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    rect: Rect,
    id: Id,
    actions: &mut Vec<Action>,
) {
    let row = rect.shrink2(vec2(TIGHT_MARGIN, 0.0));
    let left = part(ui, id, Part::Player, row, in_a_row(), |ui| {
        playback::header_buttons(ui, model, view.language, HeaderButtons::OnlyPlay, actions);
        ui.min_rect().right()
    });
    let gap = ui.spacing().item_spacing.x;
    let switches = switches_width(ui, view);
    let reading = controls::volume_reading(ui, model, view, Zone::Main);
    let reading_text = RichText::new(&reading.text).color(reading.colour);
    // The slider keeps its place whatever comes and goes beside it: a rail that grows under a held
    // pointer asks for another volume.
    let reading_width = controls::volume_reading_room(ui, view, Zone::Main);
    let beside = ROUND_PLAY_SIDE + switches + reading_width + pending_slot_width(ui) + 5.0 * gap;
    let slider_width = (row.width() - beside) * (1.0 - LOW_TITLE_SHARE);
    let slider = Rect::from_min_max(
        pos2(row.right() - switches - gap - slider_width, row.top()),
        pos2(row.right() - switches - gap, row.bottom()),
    );
    let reading_left = slider.left() - gap - pending_slot_width(ui) - reading_width;
    // The symbols take their room from the title, for the same reason.
    let to_the_left = Layout::right_to_left(Align::Center);
    let before_reading = row.with_max_x(reading_left - gap);
    let words_right = part(
        ui,
        id,
        Part::Headphones,
        before_reading,
        to_the_left,
        |ui| {
            controls::headphone_symbols(ui, model, view.language);
            ui.available_rect_before_wrap().right()
        },
    );
    let words = Rect::from_min_max(pos2(left + gap, row.top()), pos2(words_right, row.bottom()));
    part(ui, id, Part::Words, words, in_a_row(), |ui| {
        let words = HeaderWords::of(model, view.language);
        title(ui, words.title.as_deref(), LOW_TITLE_SIZE);
    });
    let buttons = Rect::from_min_max(pos2(row.right() - switches, row.top()), row.max);
    part(ui, id, Part::Buttons, buttons, in_a_row(), |ui| {
        ui.spacing_mut().interact_size.y = BUTTON_SIDE;
        ui.add_enabled_ui(volume_applies(model), |ui| {
            let name = main_zone_control(view.language, Text::Mute);
            controls::mute_button(ui, model, view.language, Zone::Main, &name, actions);
        });
        power(ui, model, view, actions);
    });
    let reading_rect = Rect::from_min_max(
        pos2(reading_left, row.top()),
        pos2(slider.left() - gap, row.bottom()),
    );
    part(ui, id, Part::Reading, reading_rect, in_a_row(), |ui| {
        ui.label(reading_text);
        pending_slot(ui, waits(model));
    });
    part(ui, id, Part::Slider, slider, in_a_row(), |ui| {
        slider_of_main_zone(ui, model, view, actions);
    });
}

/// The cover, or for a source without one its symbol, as large as the place it has.
fn picture(ui: &mut Ui, model: &DeviceModel, view: &ViewState) {
    let source = model.state.main.source.as_ref();
    let side = ui.available_width();
    if is_heos_source(source) {
        let url = playing_media(model).and_then(|media| media.image_url.as_deref());
        cover(ui, &model.covers, url, side, view.language);
        return;
    }
    let tokens = Tokens::get(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let radius = CornerRadius::same(RADIUS_WINDOW);
    ui.painter().rect_filled(rect, radius, tokens.field);
    let Some(token) = source.map(ToString::to_string) else {
        return;
    };
    let name = model.source_name(&token);
    response.widget_info(|| WidgetInfo::labeled(Role::Image, true, &name));
    let font = FontId::proportional(side * SOURCE_ICON_SHARE);
    let icon = icons::source(&token);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        font,
        tokens.text_dim,
    );
}

/// The buttons with the time below, the words above and the library at their right. The buttons
/// come first, so Tab walks them before the library.
fn playing(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    form: HeaderForm,
    rect: Rect,
    id: Id,
    actions: &mut Vec<Action>,
) {
    let (row_height, sizes) = if form == HeaderForm::Wide {
        (PLAYER_ROW_HEIGHT, WIDE_WORDS)
    } else {
        (NARROW_PLAYER_ROW_HEIGHT, NARROW_WORDS)
    };
    let row = Rect::from_min_max(pos2(rect.left(), rect.bottom() - row_height), rect.max);
    part(ui, id, Part::Player, row, in_a_row(), |ui| {
        if is_heos_source(model.state.main.source.as_ref()) {
            let all = HeaderButtons::All;
            playback::header_buttons(ui, model, view.language, all, actions);
            ui.add_space(TIME_GAP);
            time(ui, model, view, form, actions);
        } else {
            signal(ui, model, view);
        }
    });
    let above = Rect::from_min_max(rect.min, pos2(rect.right(), row.top()));
    let width = library_width(ui, model, view);
    let library = Rect::from_min_max(pos2(above.right() - width, above.top()), above.max);
    let to_the_right = Layout::top_down(Align::Max);
    part(ui, id, Part::Library, library, to_the_right, |ui| {
        // The place is as wide as the longest text; rounded down, that text would wrap.
        ui.style_mut().wrap_mode = Some(TextWrapMode::Extend);
        let media = playing_media(model);
        let buttons = playback::library_buttons(ui, model, media, view.language, actions);
        buttons.iter().for_each(|button| ring(ui, button));
    });
    let words = above.with_max_x(library.left() - LIBRARY_GAP);
    part(ui, id, Part::Words, words, top_down(), |ui| {
        ui.spacing_mut().item_spacing.y = LINE_GAP;
        let words = HeaderWords::of(model, view.language);
        title(ui, words.title.as_deref(), sizes.title);
        line(ui, &words.details, sizes.details);
        line(ui, &words.origin, sizes.origin);
    });
}

fn library_width(ui: &Ui, model: &DeviceModel, view: &ViewState) -> f32 {
    let mut texts = vec![Text::Library];
    if playback::is_station(playing_media(model)) {
        texts.push(Text::SaveFavourite);
    }
    let widths = texts
        .into_iter()
        .map(|text| text_width(ui, RichText::new(tr(view.language, text))));
    widths.fold(0.0, f32::max) + 2.0 * ui.spacing().button_padding.x
}

fn title(ui: &mut Ui, text: Option<&str>, size: f32) {
    let font = FontId::new(size, FontFamily::Name(FAMILY_SEMI_BOLD.into()));
    let text = RichText::new(text.unwrap_or(UNKNOWN_VALUE)).font(font);
    ui.add(Label::new(text).truncate());
}

fn line(ui: &mut Ui, text: &str, size: f32) {
    if text.is_empty() {
        return;
    }
    let dim = Tokens::get(ui.ctx()).text_dim;
    ui.add(Label::new(RichText::new(text).size(size).color(dim)).truncate());
}

/// How far the title is; on a station also why two of the buttons are off.
fn time(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    form: HeaderForm,
    actions: &mut Vec<Action>,
) {
    let now = ui.input(|input| input.time);
    let progress = model.shown_progress(now);
    let has_buttons = model.state.playback.is_some();
    let note = (has_buttons && playback::is_station(playing_media(model)))
        .then(|| tr(view.language, Text::NotForStation).to_owned());
    if let Some(progress) = progress
        && form == HeaderForm::Wide
        && progress.remaining_text().is_some()
        && note.is_none()
        && ui.available_width() >= BAR_MINIMUM_WIDTH
    {
        let bar_height = position_bar::height(ui);
        let size = vec2(ui.available_width(), bar_height);
        ui.allocate_ui_with_layout(size, top_down(), |ui| {
            let place = BarPlace::Header;
            position_bar::show(ui, model, view.language, place, &progress, actions);
        });
        return;
    }
    let time = progress.map(|progress| {
        let elapsed = progress.elapsed_text();
        let remaining = progress.remaining_text();
        remaining.map_or(elapsed.clone(), |left| [elapsed, left].join(TIME_SEPARATOR))
    });
    let words: Vec<String> = time.into_iter().chain(note).collect();
    if words.is_empty() {
        return;
    }
    let separator = format!(" {SIGNAL_SEPARATOR} ");
    note_beside_buttons(ui, words.join(&separator));
}

/// Small text beside the buttons, cut where the strip has no more lines for it; whole on hover.
fn note_beside_buttons(ui: &mut Ui, text: String) {
    let dim = Tokens::get(ui.ctx()).text_dim;
    let font = TextStyle::Small.resolve(ui.style());
    let mut lines = LayoutJob::simple(text, font, dim, ui.available_width());
    lines.wrap.max_rows = NOTE_LINES;
    ui.add(Label::new(lines).wrap());
}

/// What arrives from a source without HEOS, each value named on hover as in the signal line.
fn signal(ui: &mut Ui, model: &DeviceModel, view: &ViewState) {
    let tokens = Tokens::get(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        for (index, (kind, value)) in signal_line(&model.state.signal).into_iter().enumerate() {
            if index > 0 {
                ui.label(RichText::new(SIGNAL_SEPARATOR).color(tokens.text_faint));
            }
            ui.label(RichText::new(value).color(tokens.text_dim))
                .on_hover_text(tr(view.language, kind.label()));
        }
    });
}

/// The volume does nothing while the zone is off, as in its row.
fn volume_applies(model: &DeviceModel) -> bool {
    model.zone_is_on(Zone::Main) != Some(false)
}

/// Whether one of the block's controls waits for the receiver.
fn waits(model: &DeviceModel) -> bool {
    [
        ControlId::Volume(Zone::Main),
        ControlId::Mute(Zone::Main),
        ControlId::ZonePower(Zone::Main),
    ]
    .into_iter()
    .any(|control| model.pending().is_pending(control))
}

/// The large reading, its buttons at the right and the slider below.
fn volume_block(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    rect: Rect,
    id: Id,
    actions: &mut Vec<Action>,
) {
    let reading = controls::volume_reading(ui, model, view, Zone::Main);
    let row = Rect::from_min_size(rect.min, vec2(rect.width(), VOLUME_ROW_HEIGHT));
    let buttons = row.with_min_x(row.right() - volume_buttons_width(ui, view));
    part(ui, id, Part::Buttons, buttons, in_a_row(), |ui| {
        ui.spacing_mut().interact_size.y = BUTTON_SIDE;
        ui.add_enabled_ui(volume_applies(model), |ui| {
            steps(ui, view, !reading.step_pending, actions);
            let name = main_zone_control(view.language, Text::Mute);
            controls::mute_button(ui, model, view.language, Zone::Main, &name, actions);
        });
        power(ui, model, view, actions);
    });
    let words = row.with_max_x(buttons.left());
    ui.scope_builder(UiBuilder::new().max_rect(words).layout(in_a_row()), |ui| {
        let (number, unit) = reading.text.split_once(' ').unwrap_or((&reading.text, ""));
        let font = FontId::new(READING_SIZE, FontFamily::Name(FAMILY_SEMI_BOLD.into()));
        ui.label(RichText::new(number).font(font).color(reading.colour));
        if !unit.is_empty() {
            ui.label(RichText::new(unit).color(reading.colour));
        }
        controls::headphone_symbols(ui, model, view.language);
        pending_slot(ui, waits(model));
    });
    let slider = rect.with_min_y(row.bottom() + VOLUME_ROW_GAP);
    part(ui, id, Part::Slider, slider, top_down(), |ui| {
        slider_of_main_zone(ui, model, view, actions);
    });
}

fn slider_of_main_zone(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
    let name = main_zone_control(view.language, Text::Volume);
    ui.add_enabled_ui(volume_applies(model), |ui| {
        controls::volume_slider(ui, model, view, Zone::Main, &name, actions);
    });
}

fn steps(ui: &mut Ui, view: &ViewState, enabled: bool, actions: &mut Vec<Action>) {
    for (sign, part, up) in [(MINUS, Text::Quieter, false), (PLUS, Text::Louder, true)] {
        let button = Button::new(sign).min_size(vec2(BUTTON_SIDE, BUTTON_SIDE));
        let response = ui.add_enabled(enabled, button);
        let name = main_zone_control(view.language, part);
        let enabled = response.enabled();
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &name));
        ring(ui, &response);
        if response.clicked() {
            let zone = Zone::Main;
            actions.push(Action::StepVolume { zone, up });
        }
    }
}

fn power(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    let name = main_zone_control(view.language, Text::Power);
    controls::power_button(ui, model, view.language, Zone::Main, &name, actions);
}

/// How wide minus, plus, mute and power are with the gaps between them.
fn volume_buttons_width(ui: &Ui, view: &ViewState) -> f32 {
    2.0 * (BUTTON_SIDE + ui.spacing().item_spacing.x) + switches_width(ui, view)
}

/// How wide mute and power are with the gap between them: symbols, or their words.
fn switches_width(ui: &Ui, view: &ViewState) -> f32 {
    let shows_symbols = labels(ui.ctx()).shows_symbols();
    let width = |text: Text| {
        if shows_symbols {
            return BUTTON_SIDE;
        }
        let word = text_width(ui, RichText::new(tr(view.language, text)));
        (word + 2.0 * ui.spacing().button_padding.x).max(BUTTON_SIDE)
    };
    width(Text::Mute) + ui.spacing().item_spacing.x + width(Text::Power)
}

fn ring(ui: &Ui, response: &Response) {
    if response.has_focus() {
        focus_ring(ui, response.rect, f32::from(RADIUS_SMALL));
    }
}
