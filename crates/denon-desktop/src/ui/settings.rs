//! The settings dialog: window settings that are stored between runs, the language among them.
//! A dialog of its own, so a choice does not close it. Every setting is one row: its name at the
//! left, its control at the right.

use eframe::egui::{
    Align, Button, ComboBox, Context, Id, Label, Layout, Modal, Response, RichText, ScrollArea, Ui,
    vec2,
};

use super::header::HeaderRequest;
use super::theme::Tokens;
use super::widgets::{
    COMBO_WIDTH, DIALOG_SCREEN_GAP, SECTION_GAP, StepperLimits, joined_choice, limited_stepper,
    section_label, tab, toggle,
};
use super::{ViewState, settings_colours};
use crate::appearance::{
    Appearance, DashboardLayout, LabelStyle, ThemeChoice, VolumeScale, ZOOM_MAX_PERCENT,
    ZOOM_MIN_PERCENT, ZOOM_STEP_PERCENT,
};
use crate::model::dashboard::DashboardTab;
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};
use crate::window::WINDOW_TITLE;

const MODAL_ID: &str = "settings";
const DIALOG_WIDTH: f32 = 480.0;
/// The dialog's frame and the room beside it in a small window.
const DIALOG_CHROME_WIDTH: f32 = 48.0;
/// The dialog's frame, title, tab bar and footer around its content.
const DIALOG_CHROME_HEIGHT: f32 = 140.0;
/// The content's height on every tab, as high as the colour picker needs with some air.
const CONTENT_HEIGHT: f32 = 330.0;
const SETTING_ROW_HEIGHT: f32 = 30.0;
const SCROLL_ID: &str = "settings-scroll";
const START_TAB_ID: &str = "settings-start-tab";
const VERSION: &str = env!("APP_VERSION");
const LICENCE: &str = "MIT";
const PROJECT_PAGE: &str = "github.com/Varitras/Denon-Control";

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
    About,
}

impl SettingsTab {
    fn chooses_looks(self) -> bool {
        matches!(self, Self::Appearance | Self::Colours)
    }
}

/// The tab shown, kept while the window is open.
const TAB_ID: &str = "settings-tab";

/// Draws the dialog over the window.
pub fn show(ctx: &Context, view: &ViewState) -> SettingsOutcome {
    let language = view.language;
    let window = ctx.content_rect().size();
    // One size for every tab: one that follows the content took many frames to settle inside the
    // modal, and the dialog slid meanwhile.
    let width = DIALOG_WIDTH.min(window.x - DIALOG_CHROME_WIDTH);
    let height = CONTENT_HEIGHT.min(window.y - DIALOG_CHROME_HEIGHT);
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_width(width);
        ui.heading(tr(language, Text::Settings));
        let tab = tab_bar(ui, language);
        ui.separator();
        let room = vec2(width, height);
        let request = ui
            .allocate_ui_with_layout(room, Layout::top_down(Align::Min), |ui| {
                ui.set_min_size(room);
                content(ui, view, tab, height)
            })
            .inner;
        ui.add_space(DIALOG_SCREEN_GAP);
        let (reset, close) = footer(ui, view, tab);
        (reset.or(request), close)
    });
    let (request, close) = modal.inner;
    SettingsOutcome {
        request,
        closed: close || modal.should_close(),
    }
}

fn content(ui: &mut Ui, view: &ViewState, tab: SettingsTab, height: f32) -> Option<HeaderRequest> {
    if tab == SettingsTab::Colours {
        let chosen = settings_colours::show(ui, view.language, &view.appearance, height);
        return chosen.map(HeaderRequest::Appearance);
    }
    ScrollArea::vertical()
        .id_salt(SCROLL_ID)
        .auto_shrink([false, false])
        .max_height(height)
        .show(ui, |ui| match tab {
            SettingsTab::General => general(ui, view),
            SettingsTab::Appearance => appearance(ui, view),
            SettingsTab::About => {
                about(ui, view.language);
                None
            }
            SettingsTab::Colours => None,
        })
        .inner
}

fn tab_bar(ui: &mut Ui, language: Language) -> SettingsTab {
    let id = Id::unique(TAB_ID);
    let mut shown = ui
        .data(|data| data.get_temp::<SettingsTab>(id))
        .unwrap_or_default();
    let tabs = [
        (SettingsTab::General, Text::SettingsGeneral),
        (SettingsTab::Appearance, Text::Appearance),
        (SettingsTab::Colours, Text::Colours),
        (SettingsTab::About, Text::SettingsAbout),
    ];
    ui.horizontal(|ui| {
        for (choice, text) in tabs {
            if tab(ui, None, tr(language, text), shown == choice).clicked() {
                shown = choice;
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(id, shown));
    shown
}

/// Close at the right; where the looks are chosen, their reset at the left. Returns the reset's
/// request and whether Close was clicked.
fn footer(ui: &mut Ui, view: &ViewState, tab: SettingsTab) -> (Option<HeaderRequest>, bool) {
    let language = view.language;
    ui.horizontal(|ui| {
        let mut request = None;
        if tab.chooses_looks() {
            let built_in = built_in_looks(&view.appearance);
            let reset = Button::new(tr(language, Text::ResetAppearance));
            let can_reset = built_in != view.appearance;
            if ui.add_enabled(can_reset, reset).clicked() {
                request = Some(HeaderRequest::Appearance(built_in));
            }
        }
        let close = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.button(tr(language, Text::Close)).clicked()
        });
        (request, close.inner)
    })
    .inner
}

/// The built-in looks with the settings General shows as they are: a reset on the other tabs must
/// not change what is not seen there.
fn built_in_looks(current: &Appearance) -> Appearance {
    Appearance {
        volume_scale: current.volume_scale,
        show_unavailable: current.show_unavailable,
        ..Appearance::default()
    }
}

/// The name of a setting at the left in the full text colour (faint while `enabled` is false),
/// its control at the right. The control gets the name's response, to
/// be labelled by it.
fn setting_row<R>(
    ui: &mut Ui,
    name: &str,
    enabled: bool,
    add_control: impl FnOnce(&mut Ui, &Response) -> R,
) -> R {
    let tokens = Tokens::get(ui.ctx());
    let colour = if enabled {
        tokens.text
    } else {
        tokens.text_faint
    };
    let size = vec2(ui.available_width(), SETTING_ROW_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        let label = ui.label(RichText::new(name).color(colour));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add_control(ui, &label)
        })
        .inner
    })
    .inner
}

/// Why the setting above cannot be changed.
pub(super) fn setting_note(ui: &mut Ui, text: &str) {
    let dim = Tokens::get(ui.ctx()).text_dim;
    ui.label(RichText::new(text).small().color(dim));
}

pub(super) fn switch_row(ui: &mut Ui, name: &str, on: bool, enabled: bool) -> Option<bool> {
    setting_row(ui, name, enabled, |ui, _| toggle(ui, name, on, enabled))
}

fn choice_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    current: T,
    choices: &[(T, &str)],
) -> Option<T> {
    setting_row(ui, name, true, |ui, _| {
        joined_choice(ui, name, current, choices)
    })
}

/// What concerns the program, then how the receiver's values are shown.
fn general(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let language = view.language;
    section_label(ui, tr(language, Text::SettingsProgram));
    let languages = [
        (Language::German, tr(language, Text::LanguageNameGerman)),
        (Language::English, tr(language, Text::LanguageNameEnglish)),
    ];
    let name = tr(language, Text::LanguageSetting);
    let language_request = choice_row(ui, name, language, &languages).map(HeaderRequest::Language);
    let start_request = start_tab_row(ui, view).map(HeaderRequest::StartTab);
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::SettingsReceiverValues));
    let current = view.appearance;
    let mut chosen = current;
    let scales = [
        (
            VolumeScale::Decibels,
            tr(language, Text::VolumeScaleDecibels),
        ),
        (
            VolumeScale::Absolute,
            tr(language, Text::VolumeScaleAbsolute),
        ),
    ];
    let name = tr(language, Text::VolumeScale);
    if let Some(scale) = choice_row(ui, name, current.volume_scale, &scales) {
        chosen.volume_scale = scale;
    }
    let name = tr(language, Text::ShowReceiverNames);
    let names_request =
        switch_row(ui, name, view.receiver_names, true).map(HeaderRequest::ReceiverNames);
    let name = tr(language, Text::ShowUnavailable);
    if let Some(shown) = switch_row(ui, name, current.show_unavailable, true) {
        chosen.show_unavailable = shown;
    }
    let appearance_request = (chosen != current).then_some(HeaderRequest::Appearance(chosen));
    language_request
        .or(start_request)
        .or(names_request)
        .or(appearance_request)
}

/// "Last used", Home and every receiver tab; a tab the shown receiver lacks falls back at start.
fn start_tab_row(ui: &mut Ui, view: &ViewState) -> Option<StartTab> {
    let language = view.language;
    let tabs = std::iter::once(DashboardTab::Home)
        .chain(DashboardTab::ALL)
        .map(|tab| (StartTab::Tab(tab), tab.title()));
    let choices: Vec<(StartTab, Text)> = std::iter::once((StartTab::LastUsed, Text::LastUsedTab))
        .chain(tabs)
        .collect();
    let current = choices
        .iter()
        .find(|(choice, _)| *choice == view.start_tab)
        .map_or("", |(_, text)| tr(language, *text));
    setting_row(ui, tr(language, Text::OpenAtStart), true, |ui, label| {
        let combo = ComboBox::from_id_salt(START_TAB_ID)
            .width(COMBO_WIDTH)
            .height(ui.ctx().content_rect().height())
            .selected_text(current)
            .show_ui(ui, |ui| {
                let mut picked = None;
                for (choice, text) in &choices {
                    let chosen = view.start_tab == *choice;
                    if ui.selectable_label(chosen, tr(language, *text)).clicked() {
                        picked = Some(*choice);
                    }
                }
                picked
            });
        combo.response.labelled_by(label.id);
        combo.inner.flatten()
    })
}

/// How the window looks: theme, zoom and labels, then the columns the cards stand in.
fn appearance(ui: &mut Ui, view: &ViewState) -> Option<HeaderRequest> {
    let language = view.language;
    let current = view.appearance;
    let mut chosen = current;
    section_label(ui, tr(language, Text::SettingsDisplay));
    let themes = [
        (ThemeChoice::System, tr(language, Text::ThemeSystem)),
        (ThemeChoice::Light, tr(language, Text::ThemeLight)),
        (ThemeChoice::Dark, tr(language, Text::ThemeDark)),
    ];
    if let Some(theme) = choice_row(ui, tr(language, Text::Theme), current.theme, &themes) {
        chosen.theme = theme;
    }
    let layouts = [
        (
            DashboardLayout::PlayerHeader,
            tr(language, Text::LayoutPlayerHeader),
        ),
        (DashboardLayout::Classic, tr(language, Text::LayoutClassic)),
    ];
    let name = tr(language, Text::DashboardLayout);
    if let Some(layout) = choice_row(ui, name, current.layout, &layouts) {
        chosen.layout = layout;
    }
    if let Some(percent) = zoom_row(ui, language, current.zoom_percent) {
        chosen.zoom_percent = percent;
    }
    let styles = [
        (
            LabelStyle::SymbolsAndText,
            tr(language, Text::LabelsSymbolsAndText),
        ),
        (LabelStyle::Text, tr(language, Text::LabelsText)),
    ];
    if let Some(style) = choice_row(ui, tr(language, Text::Labels), current.labels, &styles) {
        chosen.labels = style;
    }
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::SettingsCards));
    let two_columns = current.auto_columns;
    let name = tr(language, Text::AutoColumns);
    if let Some(on) = switch_row(ui, name, two_columns, true) {
        chosen.auto_columns = on;
    }
    let name = tr(language, Text::ThirdColumn);
    let has_header = current.has_player_header();
    if let Some(on) = switch_row(ui, name, current.third_column, two_columns && !has_header) {
        chosen.third_column = on;
    }
    if has_header {
        setting_note(ui, tr(language, Text::ThirdColumnWithHeader));
    }
    (chosen != current).then_some(HeaderRequest::Appearance(chosen))
}

fn zoom_row(ui: &mut Ui, language: Language, percent: u16) -> Option<u16> {
    let limits = StepperLimits {
        down: percent > ZOOM_MIN_PERCENT,
        up: percent < ZOOM_MAX_PERCENT,
    };
    let value = format!("{percent} %");
    let clicked = setting_row(ui, tr(language, Text::Zoom), true, |ui, _| {
        limited_stepper(ui, &value, limits)
    });
    let wanted = match (clicked.down, clicked.up) {
        (true, _) => percent - ZOOM_STEP_PERCENT,
        (false, true) => percent + ZOOM_STEP_PERCENT,
        (false, false) => return None,
    };
    Some(wanted.clamp(ZOOM_MIN_PERCENT, ZOOM_MAX_PERCENT))
}

/// Which program this is. The values can be selected, to copy them into a report.
fn about(ui: &mut Ui, language: Language) {
    section_label(ui, WINDOW_TITLE);
    let facts = [
        (Text::ProgramVersion, VERSION),
        (Text::ProgramLicence, LICENCE),
        (Text::ProjectPage, PROJECT_PAGE),
    ];
    for (name, value) in facts {
        setting_row(ui, tr(language, name), true, |ui, _| {
            ui.add(Label::new(value).selectable(true))
        });
    }
}
