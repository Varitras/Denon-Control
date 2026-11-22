//! The settings dialog: window settings that are stored between runs, apart from the language
//! (a dialog of its own, so a choice does not close it).

use eframe::egui::ecolor::Hsva;
use eframe::egui::{Checkbox, Color32, Context, CornerRadius, Id, Modal, Sense, Slider, Ui, Vec2};

use super::ViewState;
use super::header::HeaderRequest;
use super::theme::Tokens;
use super::widgets::{check_box, framed_button};
use crate::appearance::{
    Appearance, Density, Rgb, ThemeChoice, ZOOM_MAX_PERCENT, ZOOM_MIN_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::model::dashboard::DashboardTab;
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "settings";
/// A modal is as wide as its content; this keeps the sections from changing width.
const MODAL_MINIMUM_WIDTH: f32 = 420.0;
const SECTION_GAP: f32 = 12.0;
/// Where the accent being dragged is kept until the drag ends.
const ACCENT_EDIT_ID: &str = "accent-being-edited";
const ACCENT_SWATCH_SIZE: Vec2 = Vec2::new(48.0, 16.0);
const ACCENT_SWATCH_RADIUS: u8 = 3;

/// What the dialog asked for this frame, and whether it was closed.
pub struct SettingsOutcome {
    pub request: Option<HeaderRequest>,
    pub closed: bool,
}

/// Draws the dialog over the window.
pub fn show(ctx: &Context, view: &ViewState) -> SettingsOutcome {
    let language = view.language;
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        let mut request = None;
        ui.heading(tr(language, Text::SettingsGeneral));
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
        ui.add_space(SECTION_GAP);
        ui.heading(tr(language, Text::Appearance));
        if let Some(appearance) = appearance_choice(ui, view) {
            request = Some(HeaderRequest::Appearance(appearance));
        }
        ui.add_space(SECTION_GAP);
        let close = framed_button(ui, tr(language, Text::Close), true).clicked();
        (request, close)
    });
    let (request, close) = modal.inner;
    SettingsOutcome {
        request,
        closed: close || modal.should_close(),
    }
}

/// Light or dark, zoom, accent colour and density; the changed appearance, if any.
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
    ui.label(tr(language, Text::AccentColour));
    if let Some(accent) = accent_picker(ui, language, current.accent) {
        chosen.accent = Some(accent);
    }
    let reset = tr(language, Text::AccentDefault);
    if framed_button(ui, reset, current.accent.is_some()).clicked() {
        chosen.accent = None;
    }
    ui.separator();
    ui.label(tr(language, Text::Density));
    let densities = [
        (Density::Compact, Text::DensityCompact),
        (Density::Normal, Text::DensityNormal),
        (Density::Spacious, Text::DensitySpacious),
    ];
    ui.horizontal_wrapped(|ui| {
        for (density, text) in densities {
            if ui
                .selectable_label(current.density == density, tr(language, text))
                .clicked()
            {
                chosen.density = density;
            }
        }
    });
    ui.separator();
    if framed_button(ui, tr(language, Text::AppearanceDefault), true).clicked() {
        chosen = Appearance::default();
    }
    (chosen != current).then_some(chosen)
}

/// Hue, saturation and brightness sliders with a swatch, drawn inside the menu: egui keeps one
/// popup per window, so its colour button would close the menu. A colour is chosen when a drag
/// ends (or on a click or key), so a drag does not write the state file every frame.
fn accent_picker(ui: &mut Ui, language: Language, current: Option<Rgb>) -> Option<Rgb> {
    let id = Id::unique(ACCENT_EDIT_ID);
    let shown = current.map_or_else(|| Tokens::get(ui.ctx()).accent, rgb_colour);
    let mut hsva = ui
        .data(|data| data.get_temp::<Hsva>(id))
        .unwrap_or_else(|| Hsva::from(shown));
    let mut dragging = false;
    let mut chosen = false;
    let (swatch, _) = ui.allocate_exact_size(ACCENT_SWATCH_SIZE, Sense::hover());
    ui.painter().rect_filled(
        swatch,
        CornerRadius::same(ACCENT_SWATCH_RADIUS),
        Color32::from(hsva),
    );
    let channels = [
        (&mut hsva.h, Text::AccentHue),
        (&mut hsva.s, Text::AccentSaturation),
        (&mut hsva.v, Text::AccentBrightness),
    ];
    for (value, text) in channels {
        let slider = Slider::new(value, 0.0..=1.0)
            .show_value(false)
            .text(tr(language, text));
        let response = ui.add(slider);
        dragging |= response.dragged();
        chosen |= response.drag_stopped() || (response.changed() && !response.dragged());
    }
    if dragging {
        ui.data_mut(|data| data.insert_temp(id, hsva));
    } else {
        ui.data_mut(|data| data.remove_temp::<Hsva>(id));
    }
    let colour = Color32::from(hsva);
    chosen.then_some(Rgb([colour.r(), colour.g(), colour.b()]))
}

fn rgb_colour(rgb: Rgb) -> Color32 {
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
