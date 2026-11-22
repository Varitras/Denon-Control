//! The header: one tab per device with its status, the device menu, "Allow loud" and the
//! language switch, plus the confirmation before the whole receiver is switched off. It only
//! reports what was asked for; the dashboard applies it.

use eframe::egui::ecolor::Hsva;
use eframe::egui::{
    Align, Button, Checkbox, Color32, Context, CornerRadius, Id, Layout, Modal, Sense, Slider, Ui,
    Vec2,
};

use super::ViewState;
use super::theme::Tokens;
use super::widgets::{check_box, status_dot, toggle};
use crate::appearance::{
    Appearance, Density, Rgb, ThemeChoice, ZOOM_MAX_PERCENT, ZOOM_MIN_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::model::action::ControlId;
use crate::model::dashboard::DashboardTab;
use crate::model::device::{DeviceModel, DeviceStatus};
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};

const LANGUAGE_SEPARATOR: &str = "|";
const POWER_OFF_CONFIRMATION_ID: &str = "system-power-off-confirmation";
const SPEAKER_PRESET_CONFIRMATION_ID: &str = "speaker-preset-confirmation";
const CUSTOMISE_DEFAULT_CONFIRMATION_ID: &str = "customise-default-confirmation";
/// Where the accent being dragged is kept until the drag ends.
const ACCENT_EDIT_ID: &str = "accent-being-edited";
const ACCENT_SWATCH_SIZE: Vec2 = Vec2::new(48.0, 16.0);
const ACCENT_SWATCH_RADIUS: u8 = 3;
/// A label-only modal is as wide as its text; this keeps the question readable.
const CONFIRMATION_MINIMUM_WIDTH: f32 = 320.0;
const CONFIRMATION_BUTTON_GAP: f32 = 12.0;

/// What a click in the header asks the dashboard to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderRequest {
    /// Show the device at this position.
    Select(usize),
    Language(Language),
    Loud(bool),
    /// Show or hide zone and quick select names from the receiver.
    ReceiverNames(bool),
    /// Ask before switching the selected receiver off as a whole.
    AskSystemPowerOff,
    /// Open the search for receivers over the dashboard.
    SearchForReceivers,
    /// Show what identifies the selected device.
    ShowDeviceInfo,
    /// Read and show the Dirac slots of the selected device.
    ShowDiracDetails,
    /// Read and show the speaker setup of the selected device.
    ShowSpeakerSetup,
    /// Ask for a new name for the selected device.
    RenameDevice,
    /// Ask before removing the selected device from the configuration.
    RemoveDevice,
    /// Enter or leave the edit mode for hiding parts of the dashboard.
    Customise(bool),
    /// Ask before resetting the shown receiver model's customisation.
    AskCustomiseDefault,
    /// Store the tab the window opens on.
    StartTab(StartTab),
    /// Apply and store how the window looks.
    Appearance(Appearance),
}

/// What the header's customise buttons offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomiseButtons {
    /// The receiver has reported its model.
    pub available: bool,
    pub editing: bool,
}

/// How the confirmation was closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Confirmed,
    Cancelled,
}

fn status_text(status: DeviceStatus) -> Text {
    match status {
        DeviceStatus::Online => Text::StatusOnline,
        DeviceStatus::Standby => Text::StatusStandby,
        DeviceStatus::Connecting => Text::StatusConnecting,
        DeviceStatus::Synchronising => Text::SynchronisationRunning,
        DeviceStatus::Offline => Text::StatusUnreachable,
    }
}

pub fn show(
    ui: &mut Ui,
    devices: &[DeviceModel],
    selected: usize,
    view: &ViewState,
    customise: CustomiseButtons,
) -> Option<HeaderRequest> {
    ui.horizontal(|ui| {
        let tab = tabs(ui, devices, selected, view.language);
        let settings = ui
            .with_layout(Layout::right_to_left(Align::Center), |ui| {
                let language = language_switch(ui, view.language).map(HeaderRequest::Language);
                let loud = loud_switch(ui, view);
                let settings = settings_menu(ui, view);
                let customising = customise_buttons(ui, view.language, customise);
                let menu = device_menu(ui, devices.get(selected), view.language);
                language.or(loud).or(settings).or(customising).or(menu)
            })
            .inner;
        tab.or(settings)
    })
    .inner
}

fn tabs(
    ui: &mut Ui,
    devices: &[DeviceModel],
    selected: usize,
    language: Language,
) -> Option<HeaderRequest> {
    let mut request = None;
    for (index, model) in devices.iter().enumerate() {
        ui.push_id(("tab", model.name.as_str()), |ui| {
            let status = model.status();
            status_dot(ui, status, tr(language, status_text(status)));
            let tab = ui.selectable_label(index == selected, &model.name);
            if tab.clicked() {
                request = Some(HeaderRequest::Select(index));
            }
        });
    }
    request
}

/// The switch alone in a row at the right edge, for the screens that have no header.
pub fn language_bar(ui: &mut Ui, current: Language) -> Option<Language> {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            language_switch(ui, current)
        })
        .inner
    })
    .inner
}

/// Drawn right to left: "DE | EN" reads left to right.
fn language_switch(ui: &mut Ui, current: Language) -> Option<Language> {
    let mut request = None;
    let choices = [
        (Language::English, Text::LanguageEnglish),
        (Language::German, Text::LanguageGerman),
    ];
    for (position, (language, text)) in choices.into_iter().enumerate() {
        if position > 0 {
            ui.label(LANGUAGE_SEPARATOR);
        }
        let selected = language == current;
        let clicked = ui.selectable_label(selected, tr(current, text)).clicked();
        if clicked && !selected {
            request = Some(language);
        }
    }
    request
}

fn loud_switch(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let label = tr(view.language, Text::AllowLoud);
    let requested = toggle(ui, label, view.loud, true);
    ui.label(label);
    requested.map(HeaderRequest::Loud)
}

/// "Customise", or in edit mode "Done" and "Default"; disabled until the receiver reported its
/// model, because the customisation belongs to the model.
fn customise_buttons(
    ui: &mut Ui,
    language: Language,
    customise: CustomiseButtons,
) -> Option<HeaderRequest> {
    if customise.editing {
        let done = ui.button(tr(language, Text::CustomiseDone)).clicked();
        let default = ui.button(tr(language, Text::CustomiseDefault)).clicked();
        return [
            (done, HeaderRequest::Customise(false)),
            (default, HeaderRequest::AskCustomiseDefault),
        ]
        .into_iter()
        .find_map(|(clicked, request)| clicked.then_some(request));
    }
    let start = ui
        .add_enabled(
            customise.available,
            Button::new(tr(language, Text::Customise)),
        )
        .on_disabled_hover_text(tr(language, Text::CustomiseNeedsModel));
    start.clicked().then_some(HeaderRequest::Customise(true))
}

/// The modal asking before the shown receiver model's customisation is reset.
pub fn confirm_customise_default(ctx: &Context, language: Language) -> Option<Answer> {
    let question = Question {
        id: CUSTOMISE_DEFAULT_CONFIRMATION_ID,
        text: Text::CustomiseDefaultQuestion,
        confirm: Text::CustomiseResetConfirm,
    };
    confirm(ctx, language, &question)
}

/// Window settings that are stored between runs, apart from the language.
fn settings_menu(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let mut request = None;
    ui.menu_button(tr(view.language, Text::Settings), |ui| {
        let mut shown = view.receiver_names;
        let label = tr(view.language, Text::ShowReceiverNames);
        if check_box(ui, Checkbox::new(&mut shown, label)).changed() {
            request = Some(HeaderRequest::ReceiverNames(shown));
        }
        ui.menu_button(tr(view.language, Text::OpenAtStart), |ui| {
            if let Some(start_tab) = start_tab_choice(ui, view) {
                request = Some(HeaderRequest::StartTab(start_tab));
            }
        });
        ui.menu_button(tr(view.language, Text::Appearance), |ui| {
            if let Some(appearance) = appearance_choice(ui, view) {
                request = Some(HeaderRequest::Appearance(appearance));
            }
        });
    });
    request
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
    for (theme, text) in themes {
        if ui
            .selectable_label(current.theme == theme, tr(language, text))
            .clicked()
        {
            chosen.theme = theme;
        }
    }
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
    let reset = Button::new(tr(language, Text::AccentDefault));
    if ui.add_enabled(current.accent.is_some(), reset).clicked() {
        chosen.accent = None;
    }
    ui.separator();
    ui.label(tr(language, Text::Density));
    let densities = [
        (Density::Compact, Text::DensityCompact),
        (Density::Normal, Text::DensityNormal),
        (Density::Spacious, Text::DensitySpacious),
    ];
    for (density, text) in densities {
        if ui
            .selectable_label(current.density == density, tr(language, text))
            .clicked()
        {
            chosen.density = density;
        }
    }
    ui.separator();
    if ui.button(tr(language, Text::AppearanceDefault)).clicked() {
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
            ui.close();
        }
    }
    picked
}

fn device_menu(
    ui: &mut Ui,
    model: Option<&DeviceModel>,
    language: Language,
) -> Option<HeaderRequest> {
    let can_switch_off = model.is_some_and(|model| {
        model.status() == DeviceStatus::Online
            && !model.pending().is_pending(ControlId::SystemPower)
    });
    ui.menu_button(tr(language, Text::DeviceMenu), |ui| {
        let search = ui.button(tr(language, Text::SearchFromMenu)).clicked();
        let has_device = model.is_some();
        let info = Button::new(tr(language, Text::DeviceInfo));
        let info = ui.add_enabled(has_device, info).clicked();
        let has_dirac = model
            .and_then(|model| model.capabilities.as_ref())
            .is_some_and(|capabilities| capabilities.has_dirac);
        let dirac = Button::new(tr(language, Text::DiracDetails));
        let dirac = ui.add_enabled(has_dirac, dirac).clicked();
        let speakers = Button::new(tr(language, Text::SpeakerSetup));
        let speakers = ui.add_enabled(has_device, speakers).clicked();
        let rename = Button::new(tr(language, Text::DeviceRename));
        let rename = ui.add_enabled(has_device, rename).clicked();
        let remove = Button::new(tr(language, Text::DeviceRemove));
        let remove = ui.add_enabled(has_device, remove).clicked();
        let button = Button::new(tr(language, Text::SwitchReceiverOff));
        let switch_off = ui.add_enabled(can_switch_off, button).clicked();
        if search || info || dirac || speakers || rename || remove || switch_off {
            ui.close();
        }
        let requests = [
            (search, HeaderRequest::SearchForReceivers),
            (info, HeaderRequest::ShowDeviceInfo),
            (dirac, HeaderRequest::ShowDiracDetails),
            (speakers, HeaderRequest::ShowSpeakerSetup),
            (rename, HeaderRequest::RenameDevice),
            (remove, HeaderRequest::RemoveDevice),
            (switch_off, HeaderRequest::AskSystemPowerOff),
        ];
        requests
            .into_iter()
            .find_map(|(clicked, request)| clicked.then_some(request))
    })
    .inner
    .flatten()
}

/// The modal asking before the whole receiver goes off; `None` while it stays open.
pub fn confirm_system_power_off(ctx: &Context, language: Language) -> Option<Answer> {
    let question = Question {
        id: POWER_OFF_CONFIRMATION_ID,
        text: Text::ConfirmSwitchReceiverOff,
        confirm: Text::SwitchOff,
    };
    confirm(ctx, language, &question)
}

/// The modal asking before the other speaker preset replaces the whole speaker setup.
pub fn confirm_speaker_preset(ctx: &Context, language: Language) -> Option<Answer> {
    let question = Question {
        id: SPEAKER_PRESET_CONFIRMATION_ID,
        text: Text::ConfirmSpeakerPreset,
        confirm: Text::LoadPreset,
    };
    confirm(ctx, language, &question)
}

pub(crate) struct Question {
    pub(crate) id: &'static str,
    pub(crate) text: Text,
    pub(crate) confirm: Text,
}

/// A yes/cancel modal; closing it counts as cancelled, `None` while it stays open.
pub(crate) fn confirm(ctx: &Context, language: Language, question: &Question) -> Option<Answer> {
    let modal = Modal::new(Id::unique(question.id)).show(ctx, |ui| {
        ui.set_min_width(CONFIRMATION_MINIMUM_WIDTH);
        ui.label(tr(language, question.text));
        ui.add_space(CONFIRMATION_BUTTON_GAP);
        ui.horizontal(|ui| {
            let confirmed = ui.button(tr(language, question.confirm)).clicked();
            let cancelled = ui.button(tr(language, Text::Cancel)).clicked();
            if confirmed {
                return Some(Answer::Confirmed);
            }
            cancelled.then_some(Answer::Cancelled)
        })
        .inner
    });
    let dismissed = modal.should_close().then_some(Answer::Cancelled);
    modal.inner.or(dismissed)
}
