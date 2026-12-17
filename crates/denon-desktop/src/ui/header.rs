//! The header: one tab per device with its status, the device menu and "Allow loud", plus the
//! confirmation before the whole receiver is switched off. It only reports what was asked for;
//! the dashboard applies it. The language is chosen in the settings; only the screens without a
//! header keep the language switch.

use eframe::egui::{
    Align, Button, Color32, Context, Frame, Id, IntoAtoms, Layout, Modal, Rect, Response, RichText,
    Role, ScrollArea, Stroke, TextStyle, TextWrapMode, Ui, WidgetInfo, WidgetText,
    containers::menu::MenuButton,
};

use super::theme::{RADIUS_SMALL, Tokens, labels};
use super::widgets::{
    DIALOG_SCREEN_GAP, PLUS, ROW_ICON_WIDTH, TOGGLE_SIZE, focus_ring, painted_icon, status_dot,
    tab, toggle,
};
use super::{ViewState, icons};
use crate::appearance::Appearance;
use crate::model::action::ControlId;
use crate::model::device::{DeviceModel, DeviceStatus};
use crate::settings::StartTab;
use crate::text::{Language, Text, tr};

const LANGUAGE_SEPARATOR: &str = "|";
const POWER_OFF_CONFIRMATION_ID: &str = "system-power-off-confirmation";
const HELD_ACTION_CONFIRMATION_ID: &str = "held-action-confirmation";
const CUSTOMISE_DEFAULT_CONFIRMATION_ID: &str = "customise-default-confirmation";
/// A label-only modal is as wide as its text; this keeps the question readable.
const CONFIRMATION_MINIMUM_WIDTH: f32 = 320.0;
const CONFIRMATION_BUTTON_GAP: f32 = 12.0;
/// The header's symbols, larger than the 13 point text: thin outlines read small at text size.
const HEADER_ICON_SIZE: f32 = 16.0;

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
    /// Read and show the source setup of the selected device.
    ShowInputs,
    /// Show the changes of this session on the selected device.
    ShowHistory,
    /// Read and show every setup value of the selected device.
    ShowOverview,
    /// Ask for a new name for the selected device.
    RenameDevice,
    /// Ask before removing the selected device from the configuration.
    RemoveDevice,
    /// Enter or leave the edit mode for hiding parts of the dashboard.
    Customise(bool),
    /// Open or close the chooser of parts to add.
    AddParts(bool),
    /// Ask before resetting the shown receiver model's customisation.
    AskCustomiseDefault,
    /// Store the tab the window opens on.
    StartTab(StartTab),
    /// Apply and store how the window looks.
    Appearance(Appearance),
    /// Show the settings dialog.
    OpenSettings,
    /// Open or close the remote window for the receiver's on-screen menu.
    ToggleRemote,
}

/// What the header's customise buttons offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CustomiseButtons {
    /// The receiver has reported its model.
    pub available: bool,
    pub editing: bool,
    /// Whether the chooser of parts to add is open; `None` without its button, where the panel
    /// beside the cards serves.
    pub adding: Option<bool>,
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
                let tight = customise.editing && !customise_words_fit(ui, view.language);
                let loud = loud_switch(ui, view, !tight);
                let settings = settings_button(ui, view.language);
                let customising = customise_buttons(ui, view.language, customise, !tight);
                let model = devices.get(selected);
                let windows = setup_windows(model);
                let fit = header_fit(ui, &windows, view.language);
                let (in_header, in_menu) = windows.split_at(fit.setup_in_header);
                let reset = tight.then_some(RESET_CUSTOMISATION);
                let in_menu: Vec<SetupWindow> =
                    reset.into_iter().chain(in_menu.iter().copied()).collect();
                let menu = device_menu(ui, model, view.language, &in_menu, fit.menu_as_symbol);
                let setup = setup_buttons(ui, in_header, view.language);
                let can_control = model.is_some_and(DeviceModel::can_control);
                let remote = remote_button(ui, view.language, can_control, fit.remote_as_symbol);
                loud.or(settings)
                    .or(customising)
                    .or(menu)
                    .or(setup)
                    .or(remote)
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
            let response = tab(ui, None, &model.name, index == selected);
            if response.clicked() {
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

/// The switch with a loudspeaker symbol and, with `word`, its name; the switch carries the name
/// either way.
fn loud_switch(ui: &mut Ui, view: &ViewState, word: bool) -> Option<HeaderRequest> {
    let label = tr(view.language, Text::AllowLoud);
    let requested = toggle(ui, label, view.loud, true);
    let colour = loud_colour(&Tokens::get(ui.ctx()), view.loud);
    if !word || labels(ui.ctx()).shows_symbols() {
        painted_icon(ui, icons::VOLUME, colour);
    }
    if word {
        ui.label(RichText::new(label).color(colour));
    }
    requested.map(HeaderRequest::Loud)
}

/// Allowing loud volumes lifts the volume ceiling, so while on it reads as a warning.
fn loud_colour(tokens: &Tokens, on: bool) -> Color32 {
    if on { tokens.warning } else { tokens.text_dim }
}

/// "Default" in the device menu, where the header has no room for it.
const RESET_CUSTOMISATION: SetupWindow = SetupWindow {
    icon: icons::CUSTOMISE,
    text: Text::CustomiseDefault,
    request: HeaderRequest::AskCustomiseDefault,
};

/// Whether the edit mode's header has room for all its words beside the receiver tabs, with only
/// the plus of the add button and the symbols of the device menu and the remote.
fn customise_words_fit(ui: &Ui, language: Language) -> bool {
    let word = |text: Text| button_width(ui, RichText::new(tr(language, text)));
    let symbol = |icon: char| button_width(ui, symbol_text(icon));
    let parts = [
        TOGGLE_SIZE.x,
        ROW_ICON_WIDTH,
        word(Text::AllowLoud),
        header_button_width(ui, icons::SETTINGS, tr(language, Text::Settings)),
        word(Text::CustomiseDone),
        word(Text::CustomiseDefault),
        button_width(ui, RichText::new(PLUS)),
        symbol(icons::DEVICE_MENU),
        symbol(icons::REMOTE),
    ];
    let gaps = (parts.len() - 1) as f32 * ui.spacing().item_spacing.x;
    parts.iter().sum::<f32>() + gaps <= ui.available_width()
}

/// "Customise", or in edit mode "Done" and, with `show_default`, "Default"; disabled until the
/// receiver reported its model, because the customisation belongs to the model.
fn customise_buttons(
    ui: &mut Ui,
    language: Language,
    customise: CustomiseButtons,
    show_default: bool,
) -> Option<HeaderRequest> {
    if customise.editing {
        let done = ui
            .add(quiet_button(tr(language, Text::CustomiseDone)))
            .clicked();
        let default = show_default
            && ui
                .add(quiet_button(tr(language, Text::CustomiseDefault)))
                .clicked();
        let add = customise
            .adding
            .and_then(|open| add_button(ui, language, open));
        if add.is_some() {
            return add;
        }
        return [
            (done, HeaderRequest::Customise(false)),
            (default, HeaderRequest::AskCustomiseDefault),
        ]
        .into_iter()
        .find_map(|(clicked, request)| clicked.then_some(request));
    }
    let name = tr(language, Text::Customise);
    let start = header_button(ui, customise.available, icons::CUSTOMISE, name);
    let start = start.on_disabled_hover_text(tr(language, Text::CustomiseNeedsModel));
    start.clicked().then_some(HeaderRequest::Customise(true))
}

/// Where the button that opens the chooser of parts is kept between drawing and using it.
const ADD_BUTTON_ID: &str = "header-add-parts";

/// The button the chooser of parts opens under and gives the keyboard back to.
#[derive(Clone, Copy, Debug)]
pub struct AddButton {
    pub id: Id,
    pub rect: Rect,
}

impl AddButton {
    /// As last drawn; `None` before the first time.
    pub fn last_drawn(ctx: &Context) -> Option<Self> {
        ctx.data(|data| data.get_temp(Id::unique(ADD_BUTTON_ID)))
    }
}

/// "+ Add" in the accent, the one thing to do in this mode; only the plus where the header has no
/// room for the word.
fn add_button(ui: &mut Ui, language: Language, open: bool) -> Option<HeaderRequest> {
    let tokens = Tokens::get(ui.ctx());
    let name = tr(language, Text::AddParts);
    let word = format!("{PLUS} {}", tr(language, Text::Add));
    let shown = if add_word_fits(ui, &word, language) {
        word.as_str()
    } else {
        PLUS
    };
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for (state, fill) in [
                (&mut widgets.inactive, tokens.accent),
                (&mut widgets.hovered, tokens.accent_hover),
                (&mut widgets.active, tokens.accent_hover),
            ] {
                state.weak_bg_fill = fill;
                state.bg_stroke = Stroke::NONE;
                state.fg_stroke.color = tokens.accent_text;
            }
            ui.add(Button::new(shown))
        })
        .inner;
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, open, name));
    if response.has_focus() {
        focus_ring(ui, response.rect, f32::from(RADIUS_SMALL));
    }
    let button = AddButton {
        id: response.id,
        rect: response.rect,
    };
    ui.data_mut(|data| data.insert_temp(Id::unique(ADD_BUTTON_ID), button));
    let clicked = response.on_hover_text(name).clicked();
    clicked.then_some(HeaderRequest::AddParts(!open))
}

/// Whether `word` leaves room for what always stays beside it: the device menu and the remote,
/// at least as its symbol.
fn add_word_fits(ui: &Ui, word: &str, language: Language) -> bool {
    let gap = ui.spacing().item_spacing.x;
    let menu = header_button_width(ui, icons::DEVICE_MENU, tr(language, Text::DeviceMenu));
    let remote = button_width(ui, symbol_text(icons::REMOTE));
    let needed = button_width(ui, RichText::new(word)) + menu + remote + 2.0 * gap;
    needed <= ui.available_width()
}

/// The modal asking before the shown receiver model's customisation is reset.
pub fn confirm_customise_default(ctx: &Context, language: Language) -> Option<Answer> {
    let question = Question {
        id: CUSTOMISE_DEFAULT_CONFIRMATION_ID,
        text: tr(language, Text::CustomiseDefaultQuestion).to_owned(),
        confirm: Text::CustomiseResetConfirm,
    };
    confirm(ctx, language, &question)
}

/// Opens the settings dialog: window settings stored between runs, the language among them.
fn settings_button(ui: &mut Ui, language: Language) -> Option<HeaderRequest> {
    let open = header_button(ui, true, icons::SETTINGS, tr(language, Text::Settings)).clicked();
    open.then_some(HeaderRequest::OpenSettings)
}

fn device_menu(
    ui: &mut Ui,
    model: Option<&DeviceModel>,
    language: Language,
    setup: &[SetupWindow],
    as_symbol: bool,
) -> Option<HeaderRequest> {
    let can_switch_off = model.is_some_and(|model| {
        model.status() == DeviceStatus::Online
            && !model.pending().is_pending(ControlId::SystemPower)
    });
    let name = tr(language, Text::DeviceMenu);
    let symbols = as_symbol || labels(ui.ctx()).shows_symbols();
    let button = if symbols {
        symbol_button(icons::DEVICE_MENU)
    } else {
        quiet_button(name)
    };
    let menu = MenuButton::from_button(button);
    let (button, opened) = menu.ui(ui, |ui| {
        let search = ui.button(tr(language, Text::SearchFromMenu)).clicked();
        let has_device = model.is_some();
        // Searching concerns the app; what follows, the selected receiver.
        ui.separator();
        let mut chosen = None;
        for window in setup {
            if ui.button(tr(language, window.text)).clicked() {
                chosen = Some(window.request);
            }
        }
        let rename = Button::new(tr(language, Text::DeviceRename));
        let rename = ui.add_enabled(has_device, rename).clicked();
        let remove = Button::new(tr(language, Text::DeviceRemove));
        let remove = ui.add_enabled(has_device, remove).clicked();
        let button = Button::new(tr(language, Text::SwitchReceiverOff));
        let switch_off = ui.add_enabled(can_switch_off, button).clicked();
        if search || chosen.is_some() || rename || remove || switch_off {
            ui.close();
        }
        let requests = [
            (search, HeaderRequest::SearchForReceivers),
            (rename, HeaderRequest::RenameDevice),
            (remove, HeaderRequest::RemoveDevice),
            (switch_off, HeaderRequest::AskSystemPowerOff),
        ];
        requests
            .into_iter()
            .find_map(|(clicked, request)| clicked.then_some(request))
            .or(chosen)
    });
    if symbols {
        named(button, name);
    }
    opened.and_then(|inner| inner.inner)
}

/// A window that sets up or describes the selected receiver, as a header button or an entry of
/// the device menu.
#[derive(Clone, Copy)]
struct SetupWindow {
    icon: char,
    text: Text,
    request: HeaderRequest,
}

/// Inputs, speakers, Dirac (on a receiver that has it), the device info, the history and the
/// overview (where Web Control has its pages), left to right. Where the header has no room for all, the last move into the menu
/// first.
fn setup_windows(model: Option<&DeviceModel>) -> Vec<SetupWindow> {
    let Some(model) = model else {
        return Vec::new();
    };
    let has_dirac = model
        .capabilities
        .as_ref()
        .is_some_and(|capabilities| capabilities.has_dirac);
    let window = |icon, text, request| SetupWindow {
        icon,
        text,
        request,
    };
    let mut windows = vec![
        window(icons::PLUG, Text::Inputs, HeaderRequest::ShowInputs),
        window(
            icons::SPEAKER,
            Text::SpeakerSetup,
            HeaderRequest::ShowSpeakerSetup,
        ),
    ];
    if has_dirac {
        windows.push(window(
            icons::ROOM,
            Text::DiracDetails,
            HeaderRequest::ShowDiracDetails,
        ));
    }
    windows.push(window(
        icons::DEVICE,
        Text::DeviceInfo,
        HeaderRequest::ShowDeviceInfo,
    ));
    windows.push(window(
        icons::HISTORY,
        Text::History,
        HeaderRequest::ShowHistory,
    ));
    let has_overview_pages = model.state.device.offers_setup_overview != Some(false);
    if has_overview_pages {
        windows.push(window(
            icons::OVERVIEW,
            Text::OverviewOpen,
            HeaderRequest::ShowOverview,
        ));
    }
    windows
}

/// The width a header button takes: its symbol, or its word when the style is text only.
fn header_button_width(ui: &Ui, icon: char, name: &str) -> f32 {
    let content = if labels(ui.ctx()).shows_symbols() {
        symbol_text(icon)
    } else {
        RichText::new(name)
    };
    button_width(ui, content)
}

fn button_width(ui: &Ui, content: RichText) -> f32 {
    let galley = WidgetText::from(content).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Button,
    );
    galley.size().x + 2.0 * ui.spacing().button_padding.x
}

/// How the buttons beside the receiver tabs are drawn so they fit.
struct HeaderFit {
    /// How many of the setup windows, from the first on, are header buttons; the device menu
    /// lists the others.
    setup_in_header: usize,
    /// The remote button shows its symbol even when the style is text only.
    remote_as_symbol: bool,
    /// The same for the device menu.
    menu_as_symbol: bool,
}

/// Spelled out in a small window the setup windows do not all fit; the menu lists the ones
/// without room, as a toolbar's overflow does. The remote button stays in the header, which it would be hard to
/// find without: when even its word does not fit, it shows its symbol, as the remote's arrow
/// keys do, and then the device menu does too.
fn header_fit(ui: &Ui, windows: &[SetupWindow], language: Language) -> HeaderFit {
    let gap = ui.spacing().item_spacing.x;
    let available = ui.available_width();
    let menu = header_button_width(ui, icons::DEVICE_MENU, tr(language, Text::DeviceMenu));
    let remote = header_button_width(ui, icons::REMOTE, tr(language, Text::RemoteTitle)) + gap;
    let mut used = menu + gap + remote;
    let remote_word_fits = used <= available;
    let remote_symbol = button_width(ui, symbol_text(icons::REMOTE));
    let menu_word_fits = menu + gap + remote_symbol <= available;
    let fits = |window: &&SetupWindow| {
        used += header_button_width(ui, window.icon, tr(language, window.text)) + gap;
        used <= available
    };
    let setup_in_header = windows.iter().take_while(fits).count();
    HeaderFit {
        setup_in_header,
        remote_as_symbol: !remote_word_fits,
        menu_as_symbol: !menu_word_fits,
    }
}

/// The setup windows as header buttons, left of the device menu so they are found without
/// opening it. Added right to left.
fn setup_buttons(
    ui: &mut Ui,
    windows: &[SetupWindow],
    language: Language,
) -> Option<HeaderRequest> {
    let mut request = None;
    for window in windows.iter().rev() {
        if header_button(ui, true, window.icon, tr(language, window.text)).clicked() {
            request = Some(window.request);
        }
    }
    request
}

/// Opens or closes the remote window; only for a receiver the app can send to.
fn remote_button(
    ui: &mut Ui,
    language: Language,
    enabled: bool,
    as_symbol: bool,
) -> Option<HeaderRequest> {
    let name = tr(language, Text::RemoteTitle);
    let response = if as_symbol {
        named(ui.add_enabled(enabled, symbol_button(icons::REMOTE)), name)
    } else {
        header_button(ui, enabled, icons::REMOTE, name)
    };
    response.clicked().then_some(HeaderRequest::ToggleRemote)
}

/// The header's buttons get a frame only under the pointer, so the receiver tabs lead the row.
fn quiet_button<'a>(content: impl IntoAtoms<'a>) -> Button<'a> {
    Button::new(content).frame_when_inactive(false)
}

/// A quiet button showing only a symbol; [`named`] gives it its name.
fn symbol_button(icon: char) -> Button<'static> {
    quiet_button(symbol_text(icon))
}

fn symbol_text(icon: char) -> RichText {
    RichText::new(icon.to_string()).size(HEADER_ICON_SIZE)
}

/// A header button as the label style asks: its symbol (named for a screen reader and the
/// tooltip), or its word when the style is text only.
fn header_button(ui: &mut Ui, enabled: bool, icon: char, name: &str) -> Response {
    if !labels(ui.ctx()).shows_symbols() {
        return ui.add_enabled(enabled, quiet_button(name));
    }
    let button = ui.add_enabled(enabled, symbol_button(icon));
    named(button, name)
}

/// The name a screen reader says and the tooltip, for a button that shows only a symbol.
fn named(response: Response, name: &str) -> Response {
    response.widget_info(|| WidgetInfo::labeled(Role::Button, response.enabled(), name));
    response.on_hover_text(name)
}

/// The modal asking before the whole receiver goes off; `None` while it stays open.
pub fn confirm_system_power_off(ctx: &Context, language: Language) -> Option<Answer> {
    let question = Question {
        id: POWER_OFF_CONFIRMATION_ID,
        text: tr(language, Text::ConfirmSwitchReceiverOff).to_owned(),
        confirm: Text::SwitchOff,
    };
    confirm(ctx, language, &question)
}

/// The modal asking before a held action (a speaker preset switch, an HDMI setting change, an
/// undo that switches the receiver to standby) is sent; `question` was built when it was picked.
pub fn confirm_held_action(
    ctx: &Context,
    language: Language,
    question: &str,
    confirm_word: Text,
) -> Option<Answer> {
    let question = Question {
        id: HELD_ACTION_CONFIRMATION_ID,
        text: question.to_owned(),
        confirm: confirm_word,
    };
    confirm(ctx, language, &question)
}

pub(crate) struct Question {
    pub(crate) id: &'static str,
    pub(crate) text: String,
    pub(crate) confirm: Text,
}

/// A yes/cancel modal; closing it counts as cancelled, `None` while it stays open.
pub(crate) fn confirm(ctx: &Context, language: Language, question: &Question) -> Option<Answer> {
    let frame = Frame::popup(&ctx.global_style());
    let room = ctx.content_rect().height() - frame.total_margin().sum().y - 2.0 * DIALOG_SCREEN_GAP;
    let modal = Modal::new(Id::unique(question.id))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_min_width(CONFIRMATION_MINIMUM_WIDTH);
            // An undo of many values asks about each one: its text scrolls, the buttons stay in the
            // window.
            ScrollArea::vertical()
                .max_height(question_height(ui, room))
                .show(ui, |ui| ui.label(&question.text));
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

/// The height the question's text may take: the room less the gap and the buttons, at least
/// one line.
fn question_height(ui: &Ui, room: f32) -> f32 {
    let spacing = ui.spacing();
    let line = ui.text_style_height(&TextStyle::Body);
    let button_text = ui.text_style_height(&TextStyle::Button);
    let buttons = spacing
        .interact_size
        .y
        .max(button_text + 2.0 * spacing.button_padding.y);
    let chrome = CONFIRMATION_BUTTON_GAP + buttons + 2.0 * spacing.item_spacing.y;
    (room - chrome).max(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Allowing loud volumes lifts the ceiling; while on it is a warning, while off a quiet label.
    #[test]
    fn allow_loud_stands_out_only_while_on() {
        for tokens in [Tokens::dark(), Tokens::light()] {
            assert_eq!(loud_colour(&tokens, true), tokens.warning);
            assert_eq!(loud_colour(&tokens, false), tokens.text_dim);
        }
    }
}
