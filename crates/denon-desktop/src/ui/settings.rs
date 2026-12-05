//! The settings dialog: window settings that are stored between runs, apart from the language
//! (a dialog of its own, so a choice does not close it).

use eframe::egui::{
    Button, Checkbox, Color32, Context, CornerRadius, Id, Mesh, Modal, Pos2, Response, Role, Sense,
    Shape, Slider, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, vec2,
};

use super::ViewState;
use super::header::HeaderRequest;
use super::theme::Tokens;
use super::widgets::{check_box, slider};
use crate::appearance::{
    Appearance, Rgb, ThemeChoice, ZOOM_MAX_PERCENT, ZOOM_MIN_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::colour::{Hsv, hex_of, hsv_of, parse_hex, rgb_of, wheel_pick, wheel_point};
use crate::model::dashboard::DashboardTab;
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "settings";
/// A modal is as wide as its content; this keeps the sections from changing width.
const MODAL_MINIMUM_WIDTH: f32 = 420.0;
const SECTION_GAP: f32 = 12.0;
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

/// What the dialog asked for this frame, and whether it was closed.
pub struct SettingsOutcome {
    pub request: Option<HeaderRequest>,
    pub closed: bool,
}

/// The dialog's tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SettingsTab {
    #[default]
    General,
    Appearance,
    Colours,
}

/// The tab shown, kept while the window is open.
const TAB_ID: &str = "settings-tab";

/// Draws the dialog over the window.
pub fn show(ctx: &Context, view: &ViewState) -> SettingsOutcome {
    let language = view.language;
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        let tab = tab_bar(ui, language);
        ui.separator();
        let request = match tab {
            SettingsTab::General => general(ui, view),
            SettingsTab::Appearance => appearance_choice(ui, view).map(HeaderRequest::Appearance),
            SettingsTab::Colours => colours_choice(ui, view).map(HeaderRequest::Appearance),
        };
        ui.add_space(SECTION_GAP);
        let close = ui.button(tr(language, Text::Close)).clicked();
        (request, close)
    });
    let (request, close) = modal.inner;
    SettingsOutcome {
        request,
        closed: close || modal.should_close(),
    }
}

fn tab_bar(ui: &mut Ui, language: Language) -> SettingsTab {
    let id = Id::unique(TAB_ID);
    let mut tab = ui
        .data(|data| data.get_temp::<SettingsTab>(id))
        .unwrap_or_default();
    let tabs = [
        (SettingsTab::General, Text::SettingsGeneral),
        (SettingsTab::Appearance, Text::Appearance),
        (SettingsTab::Colours, Text::Colours),
    ];
    ui.horizontal_wrapped(|ui| {
        for (choice, text) in tabs {
            ui.selectable_value(&mut tab, choice, tr(language, text));
        }
    });
    ui.data_mut(|data| data.insert_temp(id, tab));
    tab
}

/// Receiver names and the tab opened at start.
fn general(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let language = view.language;
    let mut request = None;
    let mut shown = view.receiver_names;
    let label = tr(language, Text::ShowReceiverNames);
    if check_box(ui, Checkbox::new(&mut shown, label)).changed() {
        request = Some(HeaderRequest::ReceiverNames(shown));
    }
    ui.add_space(SECTION_GAP);
    ui.label(tr(language, Text::OpenAtStart));
    if let Some(start_tab) = start_tab_choice(ui, view) {
        request = Some(HeaderRequest::StartTab(start_tab));
    }
    request
}

/// Light or dark, zoom and two columns; the changed appearance, if any. Its Default resets the
/// colours too.
fn appearance_choice(ui: &mut Ui, view: &ViewState) -> Option<Appearance> {
    let language = view.language;
    let current = view.appearance;
    let mut chosen = current;
    let themes = [
        (ThemeChoice::System, Text::ThemeSystem),
        (ThemeChoice::Light, Text::ThemeLight),
        (ThemeChoice::Dark, Text::ThemeDark),
    ];
    ui.horizontal_wrapped(|ui| {
        for (theme, text) in themes {
            if ui
                .selectable_label(current.theme == theme, tr(language, text))
                .clicked()
            {
                chosen.theme = theme;
            }
        }
    });
    ui.separator();
    ui.label(tr(language, Text::Zoom));
    ui.horizontal_wrapped(|ui| {
        let steps = (ZOOM_MIN_PERCENT..=ZOOM_MAX_PERCENT).step_by(usize::from(ZOOM_STEP_PERCENT));
        for percent in steps {
            let label = format!("{percent} %");
            if ui
                .selectable_label(current.zoom_percent == percent, label)
                .clicked()
            {
                chosen.zoom_percent = percent;
            }
        }
    });
    ui.separator();
    check_box(
        ui,
        Checkbox::new(&mut chosen.auto_columns, tr(language, Text::AutoColumns)),
    );
    ui.separator();
    if ui.button(tr(language, Text::AppearanceDefault)).clicked() {
        chosen = Appearance::default();
    }
    (chosen != current).then_some(chosen)
}

/// The accent colour; the changed appearance, if any.
fn colours_choice(ui: &mut Ui, view: &ViewState) -> Option<Appearance> {
    let language = view.language;
    let current = view.appearance;
    let mut chosen = current;
    ui.label(tr(language, Text::AccentColour));
    if let Some(accent) = accent_picker(ui, language, current.accent) {
        chosen.accent = Some(accent);
    }
    let reset = Button::new(tr(language, Text::AccentDefault));
    if ui.add_enabled(current.accent.is_some(), reset).clicked() {
        chosen.accent = None;
    }
    (chosen != current).then_some(chosen)
}

/// A colour wheel (hue around, saturation outwards), a brightness slider and a hex code field,
/// drawn inside the dialog. A colour is chosen when a drag ends (or on a click or key), so a drag
/// does not write the state file every frame; a typed code counts once it is complete.
fn accent_picker(ui: &mut Ui, language: Language, current: Option<Rgb>) -> Option<Rgb> {
    let id = Id::unique(ACCENT_EDIT_ID);
    let last_id = Id::unique(ACCENT_LAST_ID);
    let shown = current.unwrap_or_else(|| colour_rgb(Tokens::get(ui.ctx()).accent));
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
            ui.add(edit).labelled_by(label.id)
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

fn colour_of(rgb: Rgb) -> Color32 {
    let Rgb([red, green, blue]) = rgb;
    Color32::from_rgb(red, green, blue)
}

/// "Last used", Home and every receiver tab; a tab the shown receiver lacks falls back at start.
fn start_tab_choice(ui: &mut Ui, view: &ViewState) -> Option<StartTab> {
    let tabs = [DashboardTab::Home]
        .into_iter()
        .chain(DashboardTab::ALL)
        .map(|tab| (StartTab::Tab(tab), tab.title()));
    let mut picked = None;
    ui.horizontal_wrapped(|ui| {
        for (choice, text) in [(StartTab::LastUsed, Text::LastUsedTab)]
            .into_iter()
            .chain(tabs)
        {
            let selected = view.start_tab == choice;
            if ui
                .selectable_label(selected, tr(view.language, text))
                .clicked()
            {
                picked = Some(choice);
            }
        }
    });
    picked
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
