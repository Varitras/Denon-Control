//! The settings dialog: window settings that are stored between runs, the language among them.
//! A dialog of its own, so a choice does not close it.

use eframe::egui::containers::scroll_area;
use eframe::egui::{
    Button, Checkbox, Color32, Context, CornerRadius, Grid, Id, Mesh, Modal, Pos2, Response, Role,
    ScrollArea, Sense, Shape, Slider, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, vec2,
};

use super::ViewState;
use super::header::HeaderRequest;
use super::theme::{Tokens, colour_of};
use super::widgets::{SECTION_GAP, STANDARD_MODAL_MINIMUM_WIDTH, check_box, slider};
use crate::appearance::{
    Appearance, BaseColour, ColourChoices, LabelStyle, Rgb, StatusColour, ThemeChoice, VolumeScale,
    ZOOM_MAX_PERCENT, ZOOM_MIN_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::colour::{Hsv, hex_of, hsv_of, parse_hex, rgb_of, wheel_pick, wheel_point};
use crate::model::dashboard::DashboardTab;
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "settings";
/// The dialog's frame, tab bar and Close button around its scrolling part.
const DIALOG_CHROME_HEIGHT: f32 = 160.0;
const SCROLL_ID: &str = "settings-scroll";
/// The height of a tab's content: the colour picker and the start of the colour table.
const CONTENT_HEIGHT: f32 = 520.0;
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
        ui.set_min_width(STANDARD_MODAL_MINIMUM_WIDTH);
        let tab = tab_bar(ui, language);
        ui.separator();
        // One height for every tab: a height that follows the content
        // took many frames to settle inside the modal, and the dialog slid meanwhile. The colours
        // tab scrolls; on a small window the tab bar and Close stay in view.
        let room = ui.ctx().content_rect().height() - DIALOG_CHROME_HEIGHT;
        let height = room.min(CONTENT_HEIGHT);
        let request = ScrollArea::vertical()
            .id_salt(SCROLL_ID)
            .auto_shrink([false, false])
            .min_scrolled_height(height)
            .scroll_source(scroll_area::ScrollSource {
                drag: scroll_area::ScrollSource::NONE.drag,
                ..scroll_area::ScrollSource::ALL
            })
            .max_height(height)
            .show(ui, |ui| match tab {
                SettingsTab::General => general(ui, view),
                SettingsTab::Appearance => {
                    appearance_choice(ui, view).map(HeaderRequest::Appearance)
                }
                SettingsTab::Colours => colours_choice(ui, view).map(HeaderRequest::Appearance),
            })
            .inner;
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

/// The language, receiver names and the tab opened at start.
fn general(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let language = view.language;
    let mut request = None;
    ui.label(tr(language, Text::LanguageSetting));
    let languages = [
        (Language::German, Text::LanguageNameGerman),
        (Language::English, Text::LanguageNameEnglish),
    ];
    ui.horizontal_wrapped(|ui| {
        for (choice, text) in languages {
            if ui
                .selectable_label(language == choice, tr(language, text))
                .clicked()
            {
                request = Some(HeaderRequest::Language(choice));
            }
        }
    });
    ui.add_space(SECTION_GAP);
    let mut shown = view.receiver_names;
    let label = tr(language, Text::ShowReceiverNames);
    if check_box(ui, Checkbox::new(&mut shown, label)).changed() {
        request = Some(HeaderRequest::ReceiverNames(shown));
    }
    ui.add_space(SECTION_GAP);
    if let Some(appearance) = receiver_value_choices(ui, view) {
        request = Some(HeaderRequest::Appearance(appearance));
    }
    ui.add_space(SECTION_GAP);
    ui.label(tr(language, Text::OpenAtStart));
    if let Some(start_tab) = start_tab_choice(ui, view) {
        request = Some(HeaderRequest::StartTab(start_tab));
    }
    request
}

/// How the receiver's values are shown: the volume scale and whether settings that do not
/// apply right now stay visible, greyed out. Stored with the appearance.
fn receiver_value_choices(ui: &mut Ui, view: &ViewState) -> Option<Appearance> {
    let language = view.language;
    let current = view.appearance;
    let mut chosen = current;
    ui.label(tr(language, Text::VolumeScale));
    let scales = [
        (VolumeScale::Decibels, Text::VolumeScaleDecibels),
        (VolumeScale::Absolute, Text::VolumeScaleAbsolute),
    ];
    ui.horizontal_wrapped(|ui| {
        for (scale, text) in scales {
            if ui
                .selectable_label(current.volume_scale == scale, tr(language, text))
                .clicked()
            {
                chosen.volume_scale = scale;
            }
        }
    });
    ui.add_space(SECTION_GAP);
    let label = tr(language, Text::ShowUnavailable);
    check_box(ui, Checkbox::new(&mut chosen.show_unavailable, label));
    (chosen != current).then_some(chosen)
}

/// Light or dark, zoom and columns; the changed appearance, if any. Its Default resets the
/// colours too, but not the volume scale and greyed-out settings, which General shows.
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
    ui.label(tr(language, Text::Labels));
    let label_styles = [
        (LabelStyle::SymbolsAndText, Text::LabelsSymbolsAndText),
        (LabelStyle::Text, Text::LabelsText),
    ];
    ui.horizontal_wrapped(|ui| {
        for (style, text) in label_styles {
            if ui
                .selectable_label(current.labels == style, tr(language, text))
                .clicked()
            {
                chosen.labels = style;
            }
        }
    });
    ui.separator();
    check_box(
        ui,
        Checkbox::new(&mut chosen.auto_columns, tr(language, Text::AutoColumns)),
    );
    ui.add_enabled_ui(chosen.auto_columns, |ui| {
        check_box(
            ui,
            Checkbox::new(&mut chosen.third_column, tr(language, Text::ThirdColumn)),
        );
    });
    ui.separator();
    if ui.button(tr(language, Text::AppearanceDefault)).clicked() {
        chosen = Appearance {
            volume_scale: current.volume_scale,
            show_unavailable: current.show_unavailable,
            ..Appearance::default()
        };
    }
    (chosen != current).then_some(chosen)
}

/// Which colour the picker at the top of the tab edits; the accent at first.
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

    /// The colour shown for it now: chosen, or the built-in one of its theme.
    fn shown(self, current: &Appearance, tokens: &Tokens) -> Color32 {
        match self {
            Self::Accent => tokens.accent,
            Self::Status(colour) => tokens.status(colour),
            Self::Base { dark, colour } => Tokens::for_mode(dark)
                .with_colours(&current.colours)
                .base(colour),
        }
    }

    fn set(self, appearance: &mut Appearance, chosen: Rgb) {
        match self {
            Self::Accent => appearance.accent = Some(chosen),
            Self::Status(colour) => appearance.colours.status.set(colour, Some(chosen)),
            Self::Base { dark: true, colour } => appearance.colours.dark.set(colour, Some(chosen)),
            Self::Base {
                dark: false,
                colour,
            } => appearance.colours.light.set(colour, Some(chosen)),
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

/// The picker of the selected colour at the top, then the accent, the status colours and the
/// base colours of both themes, each on a swatch that selects it; the changed appearance, if any.
/// The picker stays in one place, so a click on a swatch does not move the dialog.
fn colours_choice(ui: &mut Ui, view: &ViewState) -> Option<Appearance> {
    let language = view.language;
    let current = view.appearance;
    let mut chosen = current;
    let tokens = Tokens::get(ui.ctx());
    let selected = selected_slot(ui);
    ui.strong(selected.name(language));
    let shown = colour_rgb(selected.shown(&current, &tokens));
    if let Some(picked) = colour_picker(ui, language, shown) {
        selected.set(&mut chosen, picked);
    }
    ui.separator();
    colour_row(ui, ColourSlot::Accent, language, &current, &tokens);
    let reset = Button::new(tr(language, Text::AccentDefault));
    if ui.add_enabled(current.accent.is_some(), reset).clicked() {
        chosen.accent = None;
    }
    ui.separator();
    ui.strong(tr(language, Text::StatusColours));
    for colour in StatusColour::ALL {
        colour_row(ui, ColourSlot::Status(colour), language, &current, &tokens);
    }
    ui.separator();
    ui.strong(tr(language, Text::BaseColours));
    base_colours(ui, language, &current, &tokens);
    let reset_all = Button::new(tr(language, Text::DefaultColours));
    if ui
        .add_enabled(!current.colours.is_empty(), reset_all)
        .clicked()
    {
        chosen.colours = ColourChoices::default();
    }
    (chosen != current).then_some(chosen)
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
