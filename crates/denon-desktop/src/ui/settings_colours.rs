//! The colours tab of the settings dialog: every colour the user can change at the left, the picker
//! of the selected one at the right. Where the dialog is narrow or short the picker stands above
//! the list and scrolls with it.

use eframe::egui::{
    Align, Button, Color32, CornerRadius, Grid, Id, Layout, Mesh, Pos2, Response, Role, ScrollArea,
    Sense, Shape, Slider, Stroke, StrokeKind, TextEdit, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};

use super::settings::{setting_note, switch_row};
use super::theme::{Tokens, colour_of};
use super::widgets::{SECTION_GAP, focus_ring, section_label, slider, text_field};
use crate::appearance::{Appearance, BaseColour, Rgb, StatusColour};
use crate::colour::{Hsv, hex_of, hsv_of, parse_hex, rgb_of, wheel_pick, wheel_point};
use crate::text::{Language, Text, tr};

/// Below this width the list and the picker do not fit side by side.
const SIDE_BY_SIDE_WIDTH: f32 = 400.0;
const PICKER_WIDTH: f32 = 180.0;
/// Room between the list, whose scroll bar stands at its right edge, and the picker.
const PICKER_GAP: f32 = 4.0;
/// Short enough that the slider and its name stay within the picker's width.
const BRIGHTNESS_SLIDER_WIDTH: f32 = 96.0;
/// The brightness slider, the hex code and the reset button under the wheel.
const ROWS_UNDER_WHEEL: f32 = 3.0;
const LIST_SCROLL_ID: &str = "settings-colour-list";
/// Where the accent being dragged is kept until the drag ends.
const ACCENT_EDIT_ID: &str = "accent-being-edited";
/// Where the wheel's last position is kept, so brightness 0 does not lose hue and saturation.
const ACCENT_LAST_ID: &str = "accent-last-position";
/// Where the hex code being typed is kept while the field has focus.
const ACCENT_HEX_ID: &str = "accent-hex-being-typed";
const WHEEL_DIAMETER: f32 = 160.0;
/// Enough quads that the hue and saturation steps are not visible at the largest zoom.
const WHEEL_SEGMENTS: usize = 72;
const WHEEL_RINGS: usize = 8;
const FULL_TURN_DEGREES: f32 = 360.0;
const MARKER_RADIUS: f32 = 6.0;
const MARKER_INNER_WIDTH: f32 = 2.0;
const MARKER_OUTER_WIDTH: f32 = 1.0;
const HEX_FIELD_WIDTH: f32 = 80.0;
const HEX_ERROR_WIDTH: f32 = 1.0;
const SWATCH_RADIUS: u8 = 3;

/// Which colour the picker edits; the accent at first.
const SELECTED_COLOUR_ID: &str = "settings-selected-colour";
const ACCENT_KEY: &str = "accent";
const STATUS_KEY: &str = "status";
const LIGHT_KEY: &str = "light";
const DARK_KEY: &str = "dark";
const BASE_GRID_ID: &str = "base-colours";
/// A swatch is a little wider than tall, so it reads as a colour sample.
const SWATCH_SIZE: Vec2 = Vec2::new(32.0, 18.0);
const SELECTED_SWATCH_WIDTH: f32 = 2.0;

/// One changeable colour: its key, its name and how to read and set it.
#[derive(Clone, Copy)]
enum ColourSlot {
    Accent,
    Status(StatusColour),
    Base { dark: bool, colour: BaseColour },
}

impl ColourSlot {
    fn key(self) -> String {
        match self {
            Self::Accent => ACCENT_KEY.to_owned(),
            Self::Status(colour) => format!("{STATUS_KEY}:{colour:?}"),
            Self::Base { dark, colour } => {
                let theme = if dark { DARK_KEY } else { LIGHT_KEY };
                format!("{theme}:{colour:?}")
            }
        }
    }

    fn name(self, language: Language) -> String {
        match self {
            Self::Accent => tr(language, Text::AccentColour).to_owned(),
            Self::Status(colour) => tr(language, status_text(colour)).to_owned(),
            Self::Base { dark, colour } => {
                let theme = if dark {
                    Text::ThemeDark
                } else {
                    Text::ThemeLight
                };
                format!(
                    "{} ({})",
                    tr(language, base_text(colour)),
                    tr(language, theme)
                )
            }
        }
    }

    /// The colour the settings have for it now: chosen, or the built-in one of its theme. The
    /// accent of a cover is not one of them: the picker would jump at the next title.
    fn shown(self, current: &Appearance, tokens: &Tokens) -> Color32 {
        match self {
            Self::Accent => Tokens::of_settings(current, tokens.dark).accent,
            Self::Status(colour) => tokens.status(colour),
            Self::Base { dark, colour } => Tokens::of_settings(current, dark).base(colour),
        }
    }

    /// The user's own choice for it; `None` while it has its built-in colour.
    fn chosen(self, current: &Appearance) -> Option<Rgb> {
        match self {
            Self::Accent => current.accent,
            Self::Status(colour) => current.colours.status.get(colour),
            Self::Base { dark, colour } => current.colours.base(dark).get(colour),
        }
    }

    /// `None` brings the built-in colour back.
    fn set(self, appearance: &mut Appearance, chosen: Option<Rgb>) {
        let colours = &mut appearance.colours;
        match self {
            Self::Accent => appearance.choose_accent(chosen),
            Self::Status(colour) => colours.status.set(colour, chosen),
            Self::Base { dark: true, colour } => colours.dark.set(colour, chosen),
            Self::Base {
                dark: false,
                colour,
            } => colours.light.set(colour, chosen),
        }
    }

    fn all() -> Vec<Self> {
        let statuses = StatusColour::ALL.into_iter().map(Self::Status);
        let bases = [false, true].into_iter().flat_map(|dark| {
            BaseColour::ALL
                .into_iter()
                .map(move |colour| Self::Base { dark, colour })
        });
        std::iter::once(Self::Accent)
            .chain(statuses)
            .chain(bases)
            .collect()
    }
}

/// The list of colours with the picker of the selected one; the changed appearance, if any.
pub(super) fn show(
    ui: &mut Ui,
    language: Language,
    current: &Appearance,
    height: f32,
) -> Option<Appearance> {
    let beside = ui.available_width() >= SIDE_BY_SIDE_WIDTH && height >= picker_height(ui);
    if !beside {
        return ScrollArea::vertical()
            .id_salt(LIST_SCROLL_ID)
            .auto_shrink([false, false])
            .max_height(height)
            .show(ui, |ui| {
                let picked = picker_side(ui, language, current);
                ui.add_space(SECTION_GAP);
                picked.or(colour_list(ui, language, current))
            })
            .inner;
    }
    ui.horizontal_top(|ui| {
        let gaps = PICKER_GAP + 2.0 * ui.spacing().item_spacing.x;
        let list = vec2(ui.available_width() - PICKER_WIDTH - gaps, height);
        let switched = ui
            .allocate_ui_with_layout(list, Layout::top_down(Align::Min), |ui| {
                ScrollArea::vertical()
                    .id_salt(LIST_SCROLL_ID)
                    .auto_shrink([false, false])
                    .max_height(height)
                    .show(ui, |ui| colour_list(ui, language, current))
                    .inner
            })
            .inner;
        ui.add_space(PICKER_GAP);
        let picked = ui.vertical(|ui| picker_side(ui, language, current)).inner;
        picked.or(switched)
    })
    .inner
}

/// How tall the picker is with its name above and its rows below.
fn picker_height(ui: &Ui) -> f32 {
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    let name = ui.text_style_height(&TextStyle::Body) + ui.spacing().item_spacing.y;
    name + WHEEL_DIAMETER + ui.spacing().item_spacing.y + ROWS_UNDER_WHEEL * row
}

/// The accent, the status colours and the base colours of both themes, each on a swatch that
/// selects it. The changed appearance, if the switch under the accent was used.
fn colour_list(ui: &mut Ui, language: Language, current: &Appearance) -> Option<Appearance> {
    let tokens = Tokens::get(ui.ctx());
    section_label(ui, tr(language, Text::AccentAndStatus));
    colour_row(ui, ColourSlot::Accent, language, current, &tokens);
    let switched = cover_switch(ui, language, current);
    for colour in StatusColour::ALL {
        colour_row(ui, ColourSlot::Status(colour), language, current, &tokens);
    }
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::BaseColours));
    base_colours(ui, language, current, &tokens);
    switched
}

/// Whether the cover sets the accent. The classic layout shows what would apply, locked.
fn cover_switch(ui: &mut Ui, language: Language, current: &Appearance) -> Option<Appearance> {
    let has_header = current.has_player_header();
    let name = tr(language, Text::AccentFromCover);
    let on = current.takes_accent_from_cover();
    let switched = switch_row(ui, name, on, has_header).map(|on| Appearance {
        accent_from_cover: Some(on),
        ..*current
    });
    if !has_header {
        setting_note(ui, tr(language, Text::AccentFromCoverNeedsHeader));
    }
    switched
}

/// The picker of the selected colour and the button that brings its built-in value back.
fn picker_side(ui: &mut Ui, language: Language, current: &Appearance) -> Option<Appearance> {
    let tokens = Tokens::get(ui.ctx());
    let mut chosen = *current;
    let selected = selected_slot(ui);
    ui.label(selected.name(language));
    ui.spacing_mut().slider_width = BRIGHTNESS_SLIDER_WIDTH;
    let shown = colour_rgb(selected.shown(current, &tokens));
    if let Some(picked) = colour_picker(ui, language, shown) {
        selected.set(&mut chosen, Some(picked));
    }
    let reset = Button::new(tr(language, Text::ResetColour));
    if ui
        .add_enabled(selected.chosen(current).is_some(), reset)
        .clicked()
    {
        selected.set(&mut chosen, None);
    }
    (chosen != *current).then_some(chosen)
}

/// The base colours in a table, a column per theme.
fn base_colours(ui: &mut Ui, language: Language, current: &Appearance, tokens: &Tokens) {
    let themes = [(false, Text::ThemeLight), (true, Text::ThemeDark)];
    Grid::new(BASE_GRID_ID).show(ui, |ui| {
        ui.label("");
        for (_, theme) in themes {
            ui.label(tr(language, theme));
        }
        ui.end_row();
        for colour in BaseColour::ALL {
            ui.label(tr(language, base_text(colour)));
            for (dark, _) in themes {
                swatch(
                    ui,
                    ColourSlot::Base { dark, colour },
                    language,
                    current,
                    tokens,
                );
            }
            ui.end_row();
        }
    });
}

/// A swatch with the colour's name beside it.
fn colour_row(
    ui: &mut Ui,
    slot: ColourSlot,
    language: Language,
    current: &Appearance,
    tokens: &Tokens,
) {
    ui.horizontal(|ui| {
        swatch(ui, slot, language, current, tokens);
        ui.label(slot.name(language));
    });
}

/// A sample of the slot's colour, framed in the accent while the picker edits it; a click
/// selects it.
fn swatch(
    ui: &mut Ui,
    slot: ColourSlot,
    language: Language,
    current: &Appearance,
    tokens: &Tokens,
) {
    let (rect, response) = ui.allocate_exact_size(SWATCH_SIZE, Sense::click());
    let enabled = ui.is_enabled();
    let name = slot.name(language);
    let selected = selected_slot(ui).key() == slot.key();
    response.widget_info(|| WidgetInfo::selected(Role::ColorWell, enabled, selected, &name));
    let border = if selected {
        Stroke::new(SELECTED_SWATCH_WIDTH, tokens.accent_foreground())
    } else {
        Stroke::new(1.0, tokens.field_border)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(SWATCH_RADIUS),
        slot.shown(current, tokens),
        border,
        StrokeKind::Inside,
    );
    if response.has_focus() {
        focus_ring(ui, rect, f32::from(SWATCH_RADIUS));
    }
    if response.clicked() {
        let id = Id::unique(SELECTED_COLOUR_ID);
        ui.data_mut(|data| data.insert_temp(id, slot.key()));
    }
}

fn selected_slot(ui: &Ui) -> ColourSlot {
    let id = Id::unique(SELECTED_COLOUR_ID);
    let key = ui.data(|data| data.get_temp::<String>(id));
    key.and_then(|key| ColourSlot::all().into_iter().find(|slot| slot.key() == key))
        .unwrap_or(ColourSlot::Accent)
}

fn status_text(colour: StatusColour) -> Text {
    match colour {
        StatusColour::Success => Text::ColourSuccess,
        StatusColour::Warning => Text::ColourWarning,
        StatusColour::Danger => Text::ColourDanger,
    }
}

fn base_text(colour: BaseColour) -> Text {
    match colour {
        BaseColour::Canvas => Text::ColourCanvas,
        BaseColour::Card => Text::ColourCard,
        BaseColour::CardBorder => Text::ColourCardBorder,
        BaseColour::Field => Text::ColourField,
        BaseColour::FieldBorder => Text::ColourFieldBorder,
        BaseColour::Hover => Text::ColourHover,
        BaseColour::Pressed => Text::ColourPressed,
        BaseColour::Text => Text::ColourText,
        BaseColour::TextDim => Text::ColourTextDim,
        BaseColour::TextFaint => Text::ColourTextFaint,
    }
}

/// A colour wheel (hue around, saturation outwards), a brightness slider and a hex code field,
/// drawn inside the dialog. A colour is chosen when a drag ends (or on a click or key), so a drag
/// does not write the state file every frame; a typed code counts once it is complete. Only one
/// picker is open at a time, so all of them share the remembered drag and typing.
fn colour_picker(ui: &mut Ui, language: Language, shown: Rgb) -> Option<Rgb> {
    let id = Id::unique(ACCENT_EDIT_ID);
    let last_id = Id::unique(ACCENT_LAST_ID);
    let remembered = ui.data(|data| data.get_temp::<Hsv>(last_id));
    let mut hsv = ui
        .data(|data| data.get_temp::<Hsv>(id))
        .unwrap_or_else(|| remembered_hsv(remembered, shown));
    let mut dragging = false;
    let mut chosen = false;
    let wheel = colour_wheel(ui, language, &mut hsv);
    dragging |= wheel.dragged();
    // A click from the keyboard has no point on the wheel to pick.
    let pointed = wheel.interact_pointer_pos().is_some();
    chosen |= wheel.drag_stopped() || (wheel.clicked() && pointed);
    let brightness_slider = Slider::new(&mut hsv.value, 0.0..=1.0)
        .show_value(false)
        .text(tr(language, Text::AccentBrightness));
    let brightness = slider(ui, brightness_slider);
    dragging |= brightness.dragged();
    chosen |= brightness.drag_stopped() || (brightness.changed() && !brightness.dragged());
    if dragging {
        ui.data_mut(|data| data.insert_temp(id, hsv));
    } else {
        ui.data_mut(|data| data.remove_temp::<Hsv>(id));
    }
    ui.data_mut(|data| data.insert_temp(last_id, hsv));
    let typed = hex_field(ui, language, rgb_of(hsv));
    typed.or_else(|| chosen.then(|| rgb_of(hsv)))
}

fn colour_wheel(ui: &mut Ui, language: Language, hsv: &mut Hsv) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::splat(WHEEL_DIAMETER), Sense::click_and_drag());
    let label = tr(language, Text::AccentWheel);
    let enabled = ui.is_enabled();
    let value = hex_of(rgb_of(*hsv));
    response.widget_info(|| WidgetInfo {
        current_text_value: Some(value.clone()),
        ..WidgetInfo::labeled(Role::ColorWell, enabled, label)
    });
    let centre = rect.center();
    let radius = rect.width() / 2.0;
    if let Some(pointer) = response.interact_pointer_pos() {
        let offset = (pointer - centre) / radius;
        (hsv.hue, hsv.saturation) = wheel_pick(offset.x, offset.y);
    }
    ui.painter()
        .add(Shape::mesh(wheel_mesh(centre, radius, hsv.value)));
    let (x, y) = wheel_point(hsv.hue, hsv.saturation);
    let marker = centre + vec2(x, y) * radius;
    let painter = ui.painter();
    painter.circle_stroke(
        marker,
        MARKER_RADIUS,
        Stroke::new(MARKER_INNER_WIDTH, Color32::WHITE),
    );
    painter.circle_stroke(
        marker,
        MARKER_RADIUS + MARKER_INNER_WIDTH,
        Stroke::new(MARKER_OUTER_WIDTH, Color32::BLACK),
    );
    response
}

/// Rings of quads with vertex colours: saturation grows with the ring, hue with the angle.
fn wheel_mesh(centre: Pos2, radius: f32, value: f32) -> Mesh {
    let mut mesh = Mesh::default();
    let point = |ring: usize, segment: usize| {
        let saturation = ring as f32 / WHEEL_RINGS as f32;
        let hue = segment as f32 * FULL_TURN_DEGREES / WHEEL_SEGMENTS as f32;
        let (x, y) = wheel_point(hue, saturation);
        let colour = colour_of(rgb_of(Hsv {
            hue,
            saturation,
            value,
        }));
        (centre + vec2(x, y) * radius, colour)
    };
    for ring in 0..WHEEL_RINGS {
        for segment in 0..WHEEL_SEGMENTS {
            let first = mesh.vertices.len() as u32;
            for (corner_ring, corner_segment) in [
                (ring, segment),
                (ring + 1, segment),
                (ring + 1, segment + 1),
                (ring, segment + 1),
            ] {
                let (position, colour) = point(corner_ring, corner_segment);
                mesh.colored_vertex(position, colour);
            }
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first, first + 2, first + 3);
        }
    }
    mesh
}

/// The code being typed stays in the field while it has focus; without focus it shows `shown`.
/// An incomplete or wrong code gets a red frame and chooses nothing.
fn hex_field(ui: &mut Ui, language: Language, shown: Rgb) -> Option<Rgb> {
    let id = Id::unique(ACCENT_HEX_ID);
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_else(|| hex_of(shown));
    let response = ui
        .horizontal(|ui| {
            let label = ui.label(tr(language, Text::HexCode));
            let edit = TextEdit::singleline(&mut text).desired_width(HEX_FIELD_WIDTH);
            text_field(ui, edit).labelled_by(label.id)
        })
        .inner;
    let parsed = parse_hex(&text);
    if parsed.is_none() {
        let error = ui.visuals().error_fg_color;
        ui.painter().rect_stroke(
            response.rect,
            CornerRadius::ZERO,
            Stroke::new(HEX_ERROR_WIDTH, error),
            StrokeKind::Outside,
        );
    }
    if response.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text));
    } else {
        ui.data_mut(|data| data.remove_temp::<String>(id));
    }
    let typed_new = response.changed() && parsed != Some(shown);
    parsed.filter(|_| typed_new)
}

/// The wheel's last position while its colour is still the one shown; otherwise the shown
/// colour's. Brightness 0 turns every colour black, so without this hue and saturation were lost.
fn remembered_hsv(remembered: Option<Hsv>, shown: Rgb) -> Hsv {
    match remembered {
        Some(hsv) if rgb_of(hsv) == shown => hsv,
        _ => hsv_of(shown),
    }
}

fn colour_rgb(colour: Color32) -> Rgb {
    Rgb([colour.r(), colour.g(), colour.b()])
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK: Hsv = Hsv {
        hue: 200.0,
        saturation: 0.5,
        value: 0.0,
    };

    #[test]
    fn brightness_zero_keeps_hue_and_saturation() {
        assert_eq!(remembered_hsv(Some(DARK), Rgb([0, 0, 0])), DARK);
    }

    #[test]
    fn another_shown_colour_wins_over_the_remembered_one() {
        let red = Rgb([255, 0, 0]);
        assert_eq!(remembered_hsv(Some(DARK), red), hsv_of(red));
    }
}
