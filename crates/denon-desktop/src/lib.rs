//! Desktop dashboard for Denon receivers.

pub mod app;
pub mod appearance;
pub mod bridge;
#[cfg(test)]
mod captured_log;
pub mod colour;
pub mod cover_image;
pub mod icon;
pub mod logging;
pub mod model;
pub mod settings;
pub mod text;
pub mod ui;
pub mod window;

pub use app::DenonApp;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use denon_core::{InputDefaults, KnownSource, LibrarySection, SetupValueKind};
use eframe::egui::{Context, Key, KeyboardShortcut, Modifiers, Popup, Pos2, Rect, Theme, Ui, pos2};

use crate::appearance::{Rgb, ThemeChoice, clamped_zoom, percent_of};
use crate::model::action::{Action, Origin, Question, Request, UndoRequest};
use crate::model::auto_columns::spread_if;
use crate::model::customisation::{
    Customisation, can_hide, can_remove_copy, hides_home, hides_tab, reported_model, shown_layout,
};
use crate::model::dashboard::{DashboardTab, shown_tab};
use crate::model::device::{DeviceModel, Notice, SpeakerSetupDetails};
use crate::model::graphic_eq::GraphicEqWindow;
use crate::model::hdmi::{HdmiSettingKind, value_text};
use crate::model::hdmi_diagnostics::{HdmiDiagnosticsWindow, keep_question};
use crate::model::history::{DecidedValues, UndoPlan, UndoRead};
use crate::model::inputs::InputWindow;
use crate::model::layout::{TabLayout, catalogue, dashboard_layout};
use crate::model::library::{LibraryQuestion, LibraryView};
use crate::model::order::{ShownTab, back_into_card, move_part, place_part, to_other_column};
use crate::model::player_header::{CoverAccents, HeaderStrip};
use crate::model::remote::{self as remote_model, RemoteAvailability};
use crate::model::setup_overview::OverviewScope;
use crate::model::sources::{ReadState, SourcesRead};
use crate::model::wide_moves::WideTab;
use crate::settings::{
    DesktopState, RECEIVER_NAMES_BY_DEFAULT, SavedWindow, StartTab, load_state, store_changes,
};
use crate::text::{Language, Text, hdmi_change_question, tr};
use crate::ui::add_parts::{self, AddPlace, ChooserPlace};
use crate::ui::customise::{CustomRequest, Edit};
use crate::ui::device_dialog::DialogKind;
use crate::ui::header::{self, AddButton, Answer, CustomiseButtons, HeaderRequest};
use crate::ui::history::HistoryAnswer;
use crate::ui::library::{LIBRARY_EDGE_GAP, LIBRARY_WINDOW_WIDTH};
use crate::ui::remote::{self, RemoteView};
use crate::ui::setup_overview::OverviewWindow;
use crate::ui::{ViewState, layout, theme};
use crate::window::remembered_window;

/// What the window remembers while it is open: the device shown, the view settings, what the
/// user hid per receiver model and whether the edit mode for that is on, and an open
/// confirmation. The devices themselves are passed in each frame.
pub struct Dashboard {
    /// Position of the shown device in the list passed to [`Dashboard::show`].
    pub selected: usize,
    pub view: ViewState,
    /// What the user hid or collected on Home, by receiver model.
    pub customisations: BTreeMap<String, Customisation>,
    /// Where the window is, followed every frame and stored with the rest, so the next start
    /// opens it there.
    window: Option<SavedWindow>,
    /// The edit mode for hiding parts of the dashboard; not remembered between runs.
    customising: bool,
    /// The chooser of parts to add is open, where the window has no room for the panel.
    adding: bool,
    /// The chooser opened this frame and takes the keyboard.
    adding_opened: bool,
    /// The tab stored in the state file: a hidden tab looked at while customising never is, and
    /// a tab picked while customising is remembered when the edit mode ends.
    remembered_tab: DashboardTab,
    /// Settle the tab once the shown receiver's model is known: at start (the stored tab may be
    /// hidden), after the app switched receivers while customising, and when the edit mode ended
    /// while the edited receiver's model was unknown.
    settle_pending: bool,
    /// A tab was picked in edit mode; it is remembered when the edit mode ends.
    picked_while_customising: bool,
    /// The receiver model whose customisation the "Default" confirmation was opened for.
    confirming_default: Option<String>,
    /// Where the choices are kept between runs; `None` keeps them for this run only.
    state_folder: Option<PathBuf>,
    /// The choices as this window loaded or last stored them; a save writes only what changed
    /// since, so another open window's choices stay.
    stored: DesktopState,
    /// The device the "switch whole receiver off" confirmation was opened for.
    confirming_power_off: Option<String>,
    /// An action that asks first (`Action::needs_confirmation`), held back until confirmed.
    confirming: Option<HeldAction>,
    /// The device whose TV and HDMI card was drawn this frame; the app answers it.
    hdmi_card_drawn: Option<String>,
    /// The setup menu values drawn this frame and their device; the app answers it.
    setup_values_drawn: Option<(String, BTreeSet<SetupValueKind>)>,
    /// The device whose info dialog is open.
    showing_info: Option<String>,
    /// The settings dialog is open.
    showing_settings: bool,
    /// The device whose Dirac details are open.
    showing_dirac: Option<String>,
    /// The Dirac details window was opened and asks for a read; the app answers it.
    dirac_read_requested: Option<String>,
    /// The device whose speaker setup is open.
    showing_speaker_setup: Option<String>,
    /// A speaker setup read was asked for, by opening the window or by an undo that needs the
    /// values; the app answers it.
    speaker_setup_read_requested: Option<String>,
    /// The device whose graphic EQ window is open, and what the window remembers.
    showing_graphic_eq: Option<String>,
    graphic_eq_window: GraphicEqWindow,
    /// The device whose curves the open window needs; the app answers it.
    graphic_eq_opened: Option<String>,
    /// The devices whose graphic EQ window closed; the app ends its reads.
    graphic_eq_closed: Vec<String>,
    /// The device whose HDMI diagnostics are open, and what the window remembers.
    showing_hdmi_diagnostics: Option<String>,
    hdmi_diagnostics_window: HdmiDiagnosticsWindow,
    /// The question whether to give up what a cable test left was open in the last frame.
    asks_to_keep_hdmi: bool,
    /// The device whose HDMI lists the open window needs; the app answers it.
    hdmi_diagnostics_opened: Option<String>,
    /// The device whose HDMI diagnostics closed; the app ends their reads.
    hdmi_diagnostics_closed: Option<String>,
    /// The device whose Inputs window is open, and the window's draft.
    showing_inputs: Option<String>,
    input_window: InputWindow,
    /// The Inputs window asked for a read; the app answers it.
    input_setup_read_requested: Option<String>,
    /// The setup value an undo asked to read, with its device; the app answers it.
    setup_value_read_requested: Option<(String, SetupValueKind)>,
    /// The setup value reads whose undo ended this frame, by device.
    setup_value_reads_ended: Vec<(String, SetupValueKind)>,
    /// A factory reset confirmed in the Inputs window, with its device; the app sends it.
    input_defaults_requested: Option<(String, InputDefaults)>,
    /// The devices whose Inputs reads ended this frame; the app forgets their details. Several
    /// can end in one frame (two receivers, a window and an undo).
    input_setup_closed: Vec<String>,
    /// The devices whose speaker setup reads ended this frame; the app forgets their details.
    speaker_setup_closed: Vec<String>,
    /// The last history batch token handed to an Inputs apply; tokens are never reused.
    last_history_batch: u64,
    /// History batch tokens of Inputs applies that ended, with their device; the app closes
    /// them after sending this frame's changes, which may still belong to them.
    ended_history_batches: Vec<(String, u64)>,
    /// The device whose overview of every setup value is open.
    showing_overview: Option<String>,
    overview_window: OverviewWindow,
    /// The overview asked for a read; the app answers it.
    overview_read_requested: Option<(String, OverviewScope)>,
    /// The device whose overview closed this frame; the app ends its reads.
    overview_closed: Option<String>,
    /// The device whose history window is open.
    showing_history: Option<String>,
    /// An undo whose values changed on the receiver since, held back until the user answers.
    confirming_undo: Option<UndoQuestion>,
    /// An undo waiting for the read of its values before it is planned again.
    pending_undo: Option<PendingUndo>,
    /// The device and entry whose undo its read refused, with the reason; see `undo`.
    refused_undo: Option<(String, u64, Text)>,
    /// Why an undo did nothing, with its device; see `take_undo_notice`.
    undo_notice: Option<(String, Notice)>,
    /// The reads undos were planned on, by device; see `end_undo_reads`.
    undo_reads: Vec<(String, UndoRead)>,
    /// Undos the app starts after this frame.
    undo_requests: Vec<UndoRequest>,
    /// Undos the model held for a new decision; see `undo_again`.
    undos_to_plan_again: Vec<(String, u64)>,
    /// The app shows a dialog of its own over the dashboard: rename, remove or the search.
    app_dialog_open: bool,
    /// The device the open library window shows: always the shown receiver.
    showing_library: Option<String>,
    /// The receiver was away since the library was last read; a failed read is then repeated
    /// once it is back.
    library_missed_receiver: bool,
    /// A library section to read; the app answers it.
    library_request: Option<(String, LibrarySection)>,
    /// The devices the library window no longer shows.
    library_closed: Vec<String>,
    /// Where the library window was drawn last.
    library_area: Option<Rect>,
    /// The pictures of the library rows drawn last, for the app to load.
    library_pictures: Option<(String, Vec<String>)>,
    /// A read for the library window's Sources tab; the app answers it.
    sources_request: Option<(String, SourcesRead)>,
    /// A library request held back until the user answers, with its device.
    confirming_library: Option<(String, LibraryQuestion)>,
    /// The device menu asked for the search for receivers; the app answers it.
    search_requested: bool,
    /// The device menu asked to rename or remove the shown device; the app answers it.
    dialog_requested: Option<DialogKind>,
    /// The remote window for the on-screen menu is open; not remembered between runs.
    showing_remote: bool,
    /// The remote window was clicked last and takes the menu keys from the keyboard.
    remote_has_keyboard: bool,
    /// Where the remote window was drawn last.
    remote_area: Option<Rect>,
    /// A text field had the keyboard at the end of the last frame: egui takes the focus away on
    /// Escape before anything is drawn.
    was_typing: bool,
    /// The accent of each receiver's cover.
    cover_accents: CoverAccents,
    /// The cover's accent the style was last applied with.
    applied_accent: Option<Rgb>,
    theme_applied: bool,
    /// The zoom egui reported last frame; a change not made here came from Ctrl + Plus/Minus.
    seen_zoom: f32,
}

/// An action held back until the user confirms it. The question is built when the action is
/// picked, so a source switch or rename while it is open changes neither what is asked nor
/// what is sent.
struct HeldAction {
    device: String,
    action: Action,
    origin: Origin,
    question: String,
    confirm: Text,
    /// For an undo: the values it was decided on, compared again once it is confirmed.
    decided: DecidedValues,
}

impl HeldAction {
    /// `None` for an action that is sent without a question.
    fn new(
        model: &DeviceModel,
        language: Language,
        action: Action,
        origin: Origin,
    ) -> Option<Self> {
        let change = |kind: HdmiSettingKind, source: KnownSource, token: &str| {
            let value = value_text(language, kind, token);
            hdmi_change_question(language, kind, &model.source_name(source.token()), &value)
        };
        let fixed = |question: Text| tr(language, question).to_owned();
        let (question, confirm) = match action.question()? {
            Question::Hdcp(source, setting) => (
                change(HdmiSettingKind::Hdcp, source, setting.token()),
                Text::ChangeHdmiSetting,
            ),
            Question::SignalFormat(source, format) => (
                change(HdmiSettingKind::SignalFormat, source, format.token()),
                Text::ChangeHdmiSetting,
            ),
            Question::ReceiverOff => (fixed(Text::ConfirmSwitchReceiverOff), Text::SwitchOff),
            Question::SpeakerPreset => (fixed(Text::ConfirmSpeakerPreset), Text::LoadPreset),
            Question::AllZoneStereo => {
                (fixed(Text::ConfirmAllZoneStereo), Text::StartAllZoneStereo)
            }
            Question::HdmiControl => (fixed(Text::ConfirmHdmiControl), Text::SwitchOn),
        };
        Some(Self {
            device: model.name.clone(),
            action,
            origin,
            question,
            confirm,
            decided: DecidedValues::default(),
        })
    }
}

/// An undo asked about first; the question was built when it was planned.
struct UndoQuestion {
    device: String,
    entry: u64,
    question: String,
    actions: Vec<Action>,
    decided: DecidedValues,
}

/// An undo planned again once its own read, numbered `read_number`, answered. The app starts
/// that read after the frame that asked for it, so it is the model's next one.
struct PendingUndo {
    device: String,
    entry: u64,
    read: UndoRead,
    read_number: u64,
}

/// Ctrl+Z takes back the newest change.
const UNDO_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);

fn wide_tab<'a>(
    layout: &'a [TabLayout],
    customisation: &'a Customisation,
    shown: ShownTab,
) -> WideTab<'a> {
    WideTab {
        layout,
        customisation: Some(customisation),
        shown,
    }
}

/// Takes over a changed customisation; whether there is one.
fn adopt(customisation: &mut Customisation, changed: Option<Customisation>) -> bool {
    let Some(changed) = changed else {
        return false;
    };
    *customisation = changed;
    true
}

/// The "Open at start" choice, else the tab shown last.
fn opening_tab(stored: &DesktopState) -> DashboardTab {
    match stored.start_tab {
        StartTab::Tab(tab) => tab,
        StartTab::LastUsed => stored.dashboard_tab.unwrap_or_default(),
    }
}

/// egui's zoom before any is set.
const DEFAULT_ZOOM_FACTOR: f32 = 1.0;

impl Dashboard {
    pub fn new(language: Language, state_folder: impl Into<Option<PathBuf>>) -> Self {
        let state_folder = state_folder.into();
        let stored = state_folder.as_deref().map(load_state).unwrap_or_default();
        let receiver_names = stored.receiver_names.unwrap_or(RECEIVER_NAMES_BY_DEFAULT);
        let mut dashboard = Self {
            selected: 0,
            view: ViewState {
                language,
                loud: false,
                dark: true,
                receiver_names,
                tab: opening_tab(&stored),
                start_tab: stored.start_tab,
                appearance: stored.appearance,
            },
            customisations: stored.customisations,
            window: stored.window,
            customising: false,
            adding: false,
            adding_opened: false,
            remembered_tab: stored.dashboard_tab.unwrap_or_default(),
            settle_pending: true,
            picked_while_customising: false,
            confirming_default: None,
            state_folder,
            stored: DesktopState::default(),
            confirming_power_off: None,
            confirming: None,
            hdmi_card_drawn: None,
            setup_values_drawn: None,
            showing_info: None,
            showing_settings: false,
            showing_dirac: None,
            dirac_read_requested: None,
            showing_speaker_setup: None,
            speaker_setup_read_requested: None,
            showing_graphic_eq: None,
            graphic_eq_window: GraphicEqWindow::default(),
            graphic_eq_opened: None,
            graphic_eq_closed: Vec::new(),
            showing_hdmi_diagnostics: None,
            hdmi_diagnostics_window: HdmiDiagnosticsWindow::default(),
            asks_to_keep_hdmi: false,
            hdmi_diagnostics_opened: None,
            hdmi_diagnostics_closed: None,
            showing_inputs: None,
            input_window: InputWindow::default(),
            input_setup_read_requested: None,
            input_defaults_requested: None,
            input_setup_closed: Vec::new(),
            speaker_setup_closed: Vec::new(),
            setup_value_read_requested: None,
            setup_value_reads_ended: Vec::new(),
            last_history_batch: 0,
            ended_history_batches: Vec::new(),
            showing_overview: None,
            overview_window: OverviewWindow::default(),
            overview_read_requested: None,
            overview_closed: None,
            showing_history: None,
            confirming_undo: None,
            pending_undo: None,
            refused_undo: None,
            undo_notice: None,
            undo_requests: Vec::new(),
            undos_to_plan_again: Vec::new(),
            undo_reads: Vec::new(),
            app_dialog_open: false,
            showing_library: None,
            library_missed_receiver: false,
            library_request: None,
            library_closed: Vec::new(),
            library_area: None,
            library_pictures: None,
            sources_request: None,
            confirming_library: None,
            search_requested: false,
            dialog_requested: None,
            showing_remote: false,
            remote_has_keyboard: false,
            remote_area: None,
            was_typing: false,
            cover_accents: CoverAccents::default(),
            applied_accent: None,
            theme_applied: false,
            seen_zoom: DEFAULT_ZOOM_FACTOR,
        };
        dashboard.stored = dashboard.remembered();
        dashboard
    }

    /// Draws one frame and returns what the user asked of which device, by device name.
    /// The app's fonts must be installed before the first frame: the theme names them.
    pub fn show(&mut self, ui: &mut Ui, devices: &[DeviceModel]) -> Vec<Request> {
        self.selected = self.selected.min(devices.len().saturating_sub(1));
        self.cover_accents.follow(devices);
        self.apply_looks(ui.ctx(), self.cover_accent(devices));
        self.stop_adding_on_escape(ui.ctx());
        self.close_library_on_escape(ui.ctx());
        let panel_width = layout::panel_width(ui);
        let header_buttons = self.customise_buttons(devices, panel_width);
        if let Some(request) = header::show(ui, devices, self.selected, &self.view, header_buttons)
        {
            self.handle(request, devices);
        }
        // A receiver switched to above has its own accent; the row above is still in the old one.
        if self.apply_looks(ui.ctx(), self.cover_accent(devices)) {
            ui.set_style(ui.ctx().global_style());
            ui.ctx().request_repaint();
        }
        ui.separator();
        let remote_top = ui.cursor().top();
        self.end_undo_reads(devices);
        self.resume_undo(devices);
        self.plan_held_undos(devices);
        // After the header: a receiver switch there already draws the new receiver's own view.
        let model_key = devices.get(self.selected).and_then(reported_model);
        let customise = self.customise_buttons(devices, panel_width);
        let adding = self.add_place(ui.ctx(), customise.editing, panel_width);
        let Some(model) = devices.get(self.selected) else {
            return Vec::new();
        };
        self.undo_shortcut(ui.ctx(), model);
        // Before the dashboard is drawn, so none of its widgets sees the keys taken here.
        let remote_actions = self.remote_keys(ui.ctx(), model);
        let mut actions = Vec::new();
        let mut edit = Edit::new(
            model_key
                .as_ref()
                .and_then(|key| self.customisations.get(key)),
            customise.available,
            customise.editing,
            self.view.language,
        );
        edit.adding = adding;
        let picked = layout::show(ui, model, &self.view, &mut edit, &mut actions);
        let requests = edit.requests;
        let spread = edit.spread;
        let three_columns = edit.three_columns;
        let strip = edit.strip;
        let below_tabs = edit.below_tabs;
        if edit.stop_adding {
            self.stop_adding(ui.ctx());
        }
        if let Some(tab) = picked {
            self.pick_tab(tab);
        }
        if let Some(key) = &model_key {
            let changed =
                self.apply_customisation(model, key, requests, spread, three_columns, strip);
            // While customising, the tab being edited stays on screen.
            let settles = (changed && !self.customising) || self.settle_pending;
            if settles {
                self.settle_pending = false;
                self.settle_tab(model, key);
            }
        }
        self.customise_default_confirmation(ui.ctx(), model);
        self.settings_dialog(ui.ctx(), devices);
        self.follow_keyboard_zoom(ui.ctx());
        if actions.contains(&Action::OpenLibrary) {
            if self.showing_library.is_some() {
                self.close_library();
            } else {
                self.open_library(model);
            }
        }
        actions.retain(|action| *action != Action::OpenLibrary);
        if actions.contains(&Action::OpenGraphicEq) {
            self.showing_graphic_eq = Some(model.name.clone());
        }
        actions.retain(|action| *action != Action::OpenGraphicEq);
        if actions.contains(&Action::OpenHdmiDiagnostics) {
            self.showing_hdmi_diagnostics = Some(model.name.clone());
        }
        actions.retain(|action| *action != Action::OpenHdmiDiagnostics);
        if actions.contains(&Action::RefreshHdmi) {
            self.hdmi_card_drawn = Some(model.name.clone());
        }
        actions.retain(|action| *action != Action::RefreshHdmi);
        let setup_values: BTreeSet<SetupValueKind> = actions
            .iter()
            .filter_map(|action| match action {
                Action::RefreshSetupValue(kind) => Some(*kind),
                _ => None,
            })
            .collect();
        actions.retain(|action| !matches!(action, Action::RefreshSetupValue(_)));
        if !setup_values.is_empty() {
            self.setup_values_drawn = Some((model.name.clone(), setup_values));
        }
        let (held, actions): (Vec<Action>, Vec<Action>) =
            actions.into_iter().partition(Action::needs_confirmation);
        if let Some(action) = held.into_iter().last() {
            self.confirming = HeldAction::new(model, self.view.language, action, Origin::Click);
        }
        let mut requests: Vec<Request> = actions
            .into_iter()
            .map(|action| Request::click(&model.name, action))
            .collect();
        // Before the questions: one an undo raises opens over the window.
        self.history(ui.ctx(), devices);
        self.setup_overview(ui.ctx(), devices);
        self.close_undo_questions_without_entry(devices);
        requests.extend(self.confirmation(ui.ctx()));
        requests.extend(self.held_confirmation(ui.ctx()));
        self.undo_confirmation(ui.ctx(), devices);
        self.device_info(ui.ctx(), devices);
        self.dirac_details(ui.ctx(), devices);
        requests.extend(self.speaker_setup(ui.ctx(), devices));
        requests.extend(self.graphic_eq(ui.ctx(), devices));
        requests.extend(self.hdmi_diagnostics(ui.ctx(), devices));
        requests.extend(self.keep_hdmi_question(ui.ctx(), devices));
        requests.extend(self.inputs(ui.ctx(), devices));
        requests.extend(self.library(ui.ctx(), model, below_tabs));
        requests.extend(self.library_confirmation(ui.ctx()));
        let remote_actions =
            remote_actions
                .into_iter()
                .chain(self.remote_window(ui.ctx(), model, remote_top));
        requests.extend(remote_actions.map(|action| Request::click(&model.name, action)));
        self.was_typing = ui.ctx().text_edit_focused();
        requests
    }

    /// The library section to read for which device since the last call.
    pub fn take_library_request(&mut self) -> Option<(String, LibrarySection)> {
        self.library_request.take()
    }

    /// The devices whose library is no longer shown since the last call; to be ended before a
    /// new read starts.
    pub fn take_library_closes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.library_closed)
    }

    /// The Sources tab's read for which device since the last call.
    pub fn take_sources_request(&mut self) -> Option<(String, SourcesRead)> {
        self.sources_request.take()
    }

    /// The addresses of the pictures of the library rows on screen, top to bottom.
    pub fn take_library_pictures(&mut self) -> Option<(String, Vec<String>)> {
        self.library_pictures.take()
    }

    /// Where the library window stands, while it is open.
    pub fn library_area(&self) -> Option<Rect> {
        self.library_area.filter(|_| self.showing_library.is_some())
    }

    fn open_library(&mut self, model: &DeviceModel) {
        self.showing_library = Some(model.name.clone());
        self.library_missed_receiver = !model.can_control();
        self.library_request = Some((model.name.clone(), LibrarySection::Favourites));
    }

    /// Also drops what was asked for in this frame: it would bring the ended view back.
    fn close_library(&mut self) {
        self.library_closed.extend(self.showing_library.take());
        self.library_request = None;
        self.sources_request = None;
        self.library_pictures = None;
    }

    /// Before anything is drawn. A question, a menu and a text field each take Escape for
    /// themselves first.
    fn close_library_on_escape(&mut self, ctx: &Context) {
        let covered =
            Popup::is_any_open(ctx) || ctx.memory(|memory| memory.top_modal_layer().is_some());
        if self.showing_library.is_none() || covered || self.was_typing {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.close_library();
        }
    }

    /// Where the library window opens: below the tab row at the right edge, or left of the
    /// remote where there is room.
    fn library_corner(&self, ctx: &Context, below_tabs: f32) -> Pos2 {
        let screen = ctx.content_rect();
        let beside_remote = self
            .remote_area
            .filter(|_| self.showing_remote)
            .map(|remote| remote.left() - LIBRARY_EDGE_GAP)
            .filter(|right| right - LIBRARY_WINDOW_WIDTH >= screen.left() + LIBRARY_EDGE_GAP);
        let right = beside_remote.unwrap_or(screen.right() - LIBRARY_EDGE_GAP);
        pos2(right, below_tabs)
    }

    /// The right edge for the remote where the library window leaves it room at its left; the
    /// same way round as [`Self::library_corner`].
    fn beside_library(&self, ctx: &Context) -> Option<f32> {
        let right = self.library_area()?.left() - LIBRARY_EDGE_GAP;
        let has_room = right - LIBRARY_WINDOW_WIDTH >= ctx.content_rect().left();
        has_room.then_some(right)
    }

    /// Draws the library window over the shown receiver's dashboard and follows it to another
    /// receiver.
    fn library(&mut self, ctx: &Context, model: &DeviceModel, below_tabs: f32) -> Vec<Request> {
        let Some(shown) = &self.showing_library else {
            return Vec::new();
        };
        if *shown != model.name {
            self.close_library();
            self.open_library(model);
        }
        self.read_missing_library(model);
        let corner = self.library_corner(ctx, below_tabs);
        let response = ui::library::show(ctx, self.view.language, model, corner);
        self.library_area = response.area;
        let name = model.name.clone();
        if let Some(section) = response.read {
            self.library_request = Some((name.clone(), section));
        }
        if let Some(read) = response.sources {
            self.sources_request = Some((name.clone(), read));
        }
        if let Some(question) = response.question {
            self.confirming_library = Some((name.clone(), question));
        }
        self.library_pictures = Some((name.clone(), response.pictures));
        if response.closed {
            self.close_library();
        }
        response
            .actions
            .into_iter()
            .map(|action| Request::click(&name, action))
            .collect()
    }

    /// The model was replaced under the open window, or the receiver is back and a read begun
    /// without it has failed, before its return or after.
    fn read_missing_library(&mut self, model: &DeviceModel) {
        if !model.can_control() {
            self.library_missed_receiver = true;
        }
        let name = model.name.clone();
        match (&model.library, &model.sources) {
            (None, None) if self.library_request.is_none() => {
                self.library_request = Some((name, LibrarySection::Favourites));
            }
            _ if !model.can_control() || !self.library_missed_receiver => {}
            (Some(LibraryView::Failed(section, _)), _) => {
                self.library_request = Some((name, *section));
                self.library_missed_receiver = false;
            }
            (Some(LibraryView::Read(..)), _) => self.library_missed_receiver = false,
            (None, Some(sources)) if sources.has_failed() => {
                self.sources_request = Some((name, sources.again()));
                self.library_missed_receiver = false;
            }
            (None, Some(sources)) if sources.state() == ReadState::Read => {
                self.library_missed_receiver = false;
            }
            _ => {}
        }
    }

    fn library_confirmation(&mut self, ctx: &Context) -> Option<Request> {
        let (_, question) = self.confirming_library.as_ref()?;
        let answer = ui::library::confirm(ctx, self.view.language, question)?;
        let (device, question) = self.confirming_library.take()?;
        (answer == Answer::Confirmed).then(|| Request::click(device, question.action()))
    }

    /// Whether the user asked for the search for receivers since the last call.
    pub fn take_search_request(&mut self) -> bool {
        std::mem::take(&mut self.search_requested)
    }

    /// The dialog the device menu asked for since the last call.
    pub fn take_dialog_request(&mut self) -> Option<DialogKind> {
        self.dialog_requested.take()
    }

    /// The accent the shown receiver's cover gives, if the settings want it.
    fn cover_accent(&self, devices: &[DeviceModel]) -> Option<Rgb> {
        let model = devices.get(self.selected)?;
        let accent = self.cover_accents.of(model);
        accent.filter(|_| self.view.appearance.shows_cover_accent())
    }

    /// Applies the chosen appearance as the screens without a receiver show it: no cover sets the
    /// accent there.
    pub fn apply_appearance(&mut self, ctx: &Context) {
        self.apply_looks(ctx, None);
    }

    /// Applies the chosen appearance with the accent of a cover; whether anything had changed.
    /// With `ThemeChoice::System` the tokens follow the OS light or dark mode, as egui keeps a
    /// style per OS theme.
    fn apply_looks(&mut self, ctx: &Context, cover: Option<Rgb>) -> bool {
        let dark = match self.view.appearance.theme {
            ThemeChoice::Dark => true,
            ThemeChoice::Light => false,
            ThemeChoice::System => ctx
                .system_theme()
                .map_or(self.view.dark, |theme| theme == Theme::Dark),
        };
        let unchanged =
            self.theme_applied && dark == self.view.dark && cover == self.applied_accent;
        if unchanged {
            return false;
        }
        theme::apply_with_cover(ctx, dark, &self.view.appearance, cover);
        self.view.dark = dark;
        self.applied_accent = cover;
        self.theme_applied = true;
        true
    }

    fn handle(&mut self, request: HeaderRequest, devices: &[DeviceModel]) {
        match request {
            HeaderRequest::Select(index) => {
                self.finish_editing(devices);
                self.select(index);
            }
            HeaderRequest::Loud(loud) => self.view.loud = loud,
            HeaderRequest::ReceiverNames(shown) => {
                self.view.receiver_names = shown;
                self.store_state();
            }
            HeaderRequest::Language(language) => self.change_language(language),
            HeaderRequest::OpenSettings => self.showing_settings = true,
            HeaderRequest::Appearance(appearance) => {
                self.view.appearance = appearance;
                self.theme_applied = false;
                self.store_state();
            }
            HeaderRequest::StartTab(start_tab) => {
                self.view.start_tab = start_tab;
                self.store_state();
            }
            HeaderRequest::SearchForReceivers => self.search_requested = true,
            HeaderRequest::ShowDeviceInfo => {
                self.showing_info = devices.get(self.selected).map(|model| model.name.clone());
            }
            HeaderRequest::ShowDiracDetails => {
                let device = devices.get(self.selected).map(|model| model.name.clone());
                self.showing_dirac.clone_from(&device);
                self.dirac_read_requested = device;
            }
            HeaderRequest::ShowSpeakerSetup => {
                let device = devices.get(self.selected).map(|model| model.name.clone());
                self.showing_speaker_setup.clone_from(&device);
                self.speaker_setup_read_requested = device;
            }
            HeaderRequest::ShowInputs => {
                let selected = devices.get(self.selected);
                let reads = selected.map_or(0, DeviceModel::input_setup_reads);
                let device = selected.map(|model| model.name.clone());
                self.showing_inputs.clone_from(&device);
                self.input_window = InputWindow::opened_after(reads);
                self.input_setup_read_requested = device;
            }
            HeaderRequest::ShowHistory => {
                self.showing_history = devices.get(self.selected).map(|model| model.name.clone());
            }
            HeaderRequest::ShowOverview => {
                let device = devices.get(self.selected).map(|model| model.name.clone());
                self.showing_overview.clone_from(&device);
                self.overview_window = OverviewWindow::default();
                self.overview_read_requested = device.map(|device| (device, OverviewScope::All));
            }
            HeaderRequest::RenameDevice => self.dialog_requested = Some(DialogKind::Rename),
            HeaderRequest::RemoveDevice => self.dialog_requested = Some(DialogKind::Remove),
            HeaderRequest::Customise(true) => self.customising = true,
            HeaderRequest::Customise(false) => self.finish_editing(devices),
            HeaderRequest::AddParts(open) => {
                self.adding = open;
                self.adding_opened = open;
            }
            HeaderRequest::AskCustomiseDefault => {
                self.confirming_default = devices.get(self.selected).and_then(reported_model);
            }
            HeaderRequest::AskSystemPowerOff => {
                self.confirming_power_off =
                    devices.get(self.selected).map(|model| model.name.clone());
            }
            HeaderRequest::ToggleRemote => {
                self.showing_remote = !self.showing_remote;
                self.remote_has_keyboard = false;
            }
        }
    }

    /// Shows the device at `index`; the edit mode belongs to the receiver it was started on. The
    /// app's own switch (after a configuration change) settles against the receiver shown then,
    /// because the edited one may be gone.
    pub fn select(&mut self, index: usize) {
        self.selected = index;
        self.settle_pending |= self.customising;
        self.customising = false;
    }

    /// Ends the edit mode and settles the tab against the receiver being edited.
    fn finish_editing(&mut self, devices: &[DeviceModel]) {
        if !self.customising {
            return;
        }
        self.customising = false;
        let edited = devices
            .get(self.selected)
            .and_then(|model| reported_model(model).map(|key| (model, key)));
        let Some((model, key)) = edited else {
            self.settle_pending = true;
            return;
        };
        self.settle_tab(model, &key);
    }

    /// How parts are added now: in the panel where it has room, else in the chooser while that is
    /// open. Leaving the edit mode, a lost model and room for the panel close the chooser.
    fn add_place(&mut self, ctx: &Context, editing: bool, panel_width: Option<f32>) -> AddPlace {
        self.adding &= editing && panel_width.is_none();
        let opened = std::mem::take(&mut self.adding_opened);
        if !editing {
            add_parts::forget_search(ctx);
            return AddPlace::Nowhere;
        }
        if let Some(width) = panel_width {
            return AddPlace::Panel(width);
        }
        AddButton::last_drawn(ctx)
            .filter(|_| self.adding)
            .map_or(AddPlace::Nowhere, |button| {
                AddPlace::Chooser(ChooserPlace {
                    button: button.rect,
                    opened,
                })
            })
    }

    /// Closes the chooser; the keyboard goes back to the button that opened it.
    fn stop_adding(&mut self, ctx: &Context) {
        self.adding = false;
        if let Some(button) = AddButton::last_drawn(ctx) {
            ctx.memory_mut(|memory| memory.request_focus(button.id));
        }
    }

    /// Asked before anything is drawn: a menu or dialog open then takes the key for itself, and
    /// once it has closed on it nothing tells that it was there.
    fn stop_adding_on_escape(&mut self, ctx: &Context) {
        let covered =
            Popup::is_any_open(ctx) || ctx.memory(|memory| memory.top_modal_layer().is_some());
        if !self.adding || covered {
            return;
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            self.stop_adding(ctx);
        }
    }

    /// The header's Customise state for the shown receiver.
    fn customise_buttons(
        &self,
        devices: &[DeviceModel],
        panel_width: Option<f32>,
    ) -> CustomiseButtons {
        let available = devices
            .get(self.selected)
            .and_then(reported_model)
            .is_some();
        CustomiseButtons {
            available,
            editing: self.customising && available,
            adding: panel_width.is_none().then_some(self.adding),
        }
    }

    /// Hides, shows or collects parts for the receiver model `key`, or enters the edit mode;
    /// returns whether a part changed (then the state file is written). A hide that would leave
    /// nothing to show is refused here, where every way of hiding meets. Moves work on the
    /// columns drawn this frame, spread over two if `spread`; with `three_columns` drawn, only moves
    /// that show there are made.
    fn apply_customisation(
        &mut self,
        model: &DeviceModel,
        key: &str,
        requests: Vec<CustomRequest>,
        spread: bool,
        three_columns: bool,
        strip: HeaderStrip,
    ) -> bool {
        let layout = dashboard_layout(model);
        let below_strip = |tab: DashboardTab| ShownTab { tab, strip };
        let mut changed = false;
        let mut uncollected = false;
        for request in requests {
            let customisation = self.customisations.entry(key.to_owned()).or_default();
            changed |= match request {
                CustomRequest::Hide(part) => {
                    can_hide(&layout, Some(customisation), &part) && customisation.hide(&part)
                }
                CustomRequest::Show(part) => customisation.show(&part),
                CustomRequest::Collect(part) => customisation.collect(&part),
                CustomRequest::Uncollect(part) => {
                    let removed = customisation.remove_from_home(&catalogue(model), &part);
                    uncollected |= removed;
                    removed
                }
                CustomRequest::Move {
                    key, step, shown, ..
                } if three_columns => {
                    let moved = wide_tab(&layout, customisation, below_strip(shown))
                        .moved(model, &key, step);
                    adopt(customisation, moved)
                }
                CustomRequest::ToOtherColumn { key, shown, .. } if three_columns => {
                    let moved =
                        wide_tab(&layout, customisation, below_strip(shown)).in_other_column(&key);
                    adopt(customisation, moved)
                }
                CustomRequest::BackIntoCard { key, shown } if three_columns => {
                    let moved =
                        wide_tab(&layout, customisation, below_strip(shown)).back_in_card(&key);
                    adopt(customisation, moved)
                }
                CustomRequest::Move {
                    key,
                    step,
                    shown,
                    skip_hidden,
                } => {
                    let move_layout = spread_if(
                        shown_layout(layout.clone(), Some(customisation), true),
                        spread,
                    );
                    move_part(
                        customisation,
                        model,
                        &move_layout,
                        below_strip(shown),
                        &key,
                        step,
                        skip_hidden,
                    )
                }
                CustomRequest::Place { key, shown, target } => {
                    let move_layout = spread_if(
                        shown_layout(layout.clone(), Some(customisation), true),
                        spread,
                    );
                    place_part(
                        customisation,
                        &move_layout,
                        below_strip(shown),
                        &key,
                        &target,
                    )
                }
                CustomRequest::ToOtherColumn {
                    key,
                    shown,
                    skip_hidden,
                } => {
                    let move_layout = spread_if(
                        shown_layout(layout.clone(), Some(customisation), true),
                        spread,
                    );
                    to_other_column(
                        customisation,
                        &move_layout,
                        below_strip(shown),
                        &key,
                        skip_hidden,
                    )
                }
                CustomRequest::AddToTab { key, tab } => customisation.add_to_tab(tab, &key),
                // The catalogue holds every part, so added parts not offered now go too.
                CustomRequest::RemoveFromTab { key, tab } => {
                    can_remove_copy(&layout, Some(customisation), tab, &key)
                        && customisation.remove_copy(&catalogue(model), tab, &key)
                }
                CustomRequest::BackIntoCard { key, shown } => {
                    back_into_card(customisation, shown, &key)
                }
                CustomRequest::StartEditing => {
                    self.customising = true;
                    false
                }
            };
        }
        // No entry means the normal view; an empty one would only clutter the state file.
        self.customisations
            .retain(|_, customisation| !customisation.is_empty());
        if uncollected {
            self.leave_emptied_home(layout, key);
        }
        if changed {
            self.store_state();
        }
        changed
    }

    /// The user took the last part off Home (or reset it with Default): the tab shown instead is
    /// remembered, also while customising, since an empty Home cannot stay on screen.
    fn leave_emptied_home(&mut self, layout: Vec<TabLayout>, key: &str) {
        let customisation = self.customisations.get(key);
        if self.view.tab != DashboardTab::Home || !hides_home(customisation) {
            return;
        }
        let shown = shown_layout(layout, customisation, false);
        self.view.tab = shown_tab(self.view.tab, &shown);
        self.remembered_tab = self.view.tab;
    }

    /// Shows `tab`; it is remembered unless picked while customising, where it may be hidden.
    fn pick_tab(&mut self, tab: DashboardTab) {
        self.view.tab = tab;
        if self.customising {
            self.picked_while_customising = true;
            return;
        }
        if tab == self.remembered_tab {
            return;
        }
        self.remembered_tab = tab;
        self.store_state();
    }

    /// A tab the user's hiding took off the screen gives way to the tab shown instead;
    /// a tab the receiver lacks (zone 2) or its data left empty stays.
    /// The tab shown instead is remembered only when the remembered tab itself was taken off: the
    /// "Open at start" choice never replaces the last used tab. A tab picked in edit mode is
    /// remembered now.
    fn settle_tab(&mut self, model: &DeviceModel, key: &str) {
        let was_remembered = self.view.tab == self.remembered_tab;
        let picked = std::mem::take(&mut self.picked_while_customising);
        let full = dashboard_layout(model);
        let customisation = self.customisations.get(key);
        // Home is left where it is emptied (`leave_emptied_home`); elsewhere its fallback is drawn.
        let taken_off = full
            .iter()
            .find(|tab| tab.tab == self.view.tab)
            .is_some_and(|tab| hides_tab(customisation, tab));
        if taken_off {
            let shown = shown_layout(full, customisation, false);
            self.view.tab = shown_tab(self.view.tab, &shown);
        }
        let remembers = (taken_off && was_remembered) || picked;
        if !remembers || self.view.tab == self.remembered_tab {
            return;
        }
        self.remembered_tab = self.view.tab;
        self.store_state();
    }

    fn customise_default_confirmation(&mut self, ctx: &Context, model: &DeviceModel) {
        let Some(key) = &self.confirming_default else {
            return;
        };
        let Some(answer) = header::confirm_customise_default(ctx, self.view.language) else {
            return;
        };
        let key = key.clone();
        self.confirming_default = None;
        if answer != Answer::Confirmed {
            return;
        }
        if self.customisations.remove(&key).is_none() {
            return;
        }
        self.leave_emptied_home(dashboard_layout(model), &key);
        self.store_state();
    }

    fn settings_dialog(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        if !self.showing_settings {
            return;
        }
        let outcome = ui::settings::show(ctx, &self.view);
        if let Some(request) = outcome.request {
            self.handle(request, devices);
        }
        if outcome.closed {
            self.showing_settings = false;
        }
    }

    /// Ctrl + Plus/Minus zoom (egui's own) is kept within the allowed range and stored.
    pub fn follow_keyboard_zoom(&mut self, ctx: &Context) {
        let current = ctx.zoom_factor();
        let changed = (current - self.seen_zoom).abs() > f32::EPSILON;
        self.seen_zoom = current;
        if !changed {
            return;
        }
        let percent = clamped_zoom(percent_of(current));
        if percent != self.view.appearance.zoom_percent {
            self.view.appearance.zoom_percent = percent;
            self.store_state();
        }
        let allowed = self.view.appearance.zoom_factor();
        if (current - allowed).abs() > f32::EPSILON {
            ctx.set_zoom_factor(allowed);
        }
    }

    /// Applies and stores the language chosen on any screen.
    pub fn change_language(&mut self, language: Language) {
        self.view.language = language;
        self.store_state();
    }

    /// Follows where the window is, so the next start opens it there.
    pub fn follow_window(&mut self, ctx: &Context) {
        let (info, content) =
            ctx.input(|input| (input.viewport().clone(), input.viewport_rect().size()));
        self.window = remembered_window(&info, content, ctx.zoom_factor(), self.window);
    }

    /// Stores the window's place with the rest; when the app closes.
    pub fn store_window(&mut self) {
        if self.window.is_some() {
            self.store_state();
        }
    }

    /// Every choice this window remembers.
    fn remembered(&self) -> DesktopState {
        DesktopState {
            language: Some(self.view.language),
            receiver_names: Some(self.view.receiver_names),
            dashboard_tab: Some(self.remembered_tab),
            start_tab: self.view.start_tab,
            appearance: self.view.appearance,
            customisations: self.customisations.clone(),
            window: self.window,
        }
    }

    /// Stores the choices changed since the last store. One that could not be stored stays a
    /// change, so the next store tries it again.
    fn store_state(&mut self) {
        let Some(folder) = &self.state_folder else {
            return;
        };
        let now = self.remembered();
        if let Err(error) = store_changes(folder, &self.stored, &now) {
            tracing::warn!(%error, "cannot store the window settings");
            return;
        }
        self.stored = now;
    }

    /// The device whose TV and HDMI card was drawn since the last call.
    pub fn take_hdmi_card_drawn(&mut self) -> Option<String> {
        self.hdmi_card_drawn.take()
    }

    /// The setup menu values drawn since the last call and their device.
    pub fn take_setup_values_drawn(&mut self) -> Option<(String, BTreeSet<SetupValueKind>)> {
        self.setup_values_drawn.take()
    }

    /// The device whose Dirac slots were asked to be read since the last call.
    pub fn take_dirac_read_request(&mut self) -> Option<String> {
        self.dirac_read_requested.take()
    }

    /// The device whose speaker setup was asked to be read since the last call.
    pub fn take_speaker_setup_read_request(&mut self) -> Option<String> {
        self.speaker_setup_read_requested.take()
    }

    /// The device whose graphic EQ window opened since the last call.
    pub fn take_graphic_eq_opened(&mut self) -> Option<String> {
        self.graphic_eq_opened.take()
    }

    /// The devices whose graphic EQ window closed since the last call.
    pub fn take_graphic_eq_closes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.graphic_eq_closed)
    }

    /// The device whose HDMI diagnostics opened since the last call.
    pub fn take_hdmi_diagnostics_opened(&mut self) -> Option<String> {
        self.hdmi_diagnostics_opened.take()
    }

    /// The device whose HDMI diagnostics closed since the last call.
    pub fn take_hdmi_diagnostics_close(&mut self) -> Option<String> {
        self.hdmi_diagnostics_closed.take()
    }

    /// The device whose source setup the Inputs window asked to read since the last call.
    pub fn take_input_setup_read_request(&mut self) -> Option<String> {
        self.input_setup_read_requested.take()
    }

    /// The devices whose Inputs reads ended since the last call.
    pub fn take_input_setup_closes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.input_setup_closed)
    }

    /// The devices whose speaker setup reads ended since the last call.
    pub fn take_speaker_setup_closes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.speaker_setup_closed)
    }

    /// The setup value an undo asked to read since the last call, with its device.
    pub fn take_setup_value_read_request(&mut self) -> Option<(String, SetupValueKind)> {
        self.setup_value_read_requested.take()
    }

    /// The setup value reads whose undo ended since the last call, by device.
    pub fn take_setup_value_read_ends(&mut self) -> Vec<(String, SetupValueKind)> {
        std::mem::take(&mut self.setup_value_reads_ended)
    }

    /// The device whose overview was asked to be read since the last call, and how much of it.
    pub fn take_overview_read_request(&mut self) -> Option<(String, OverviewScope)> {
        self.overview_read_requested.take()
    }

    /// The device whose overview closed since the last call.
    pub fn take_overview_close(&mut self) -> Option<String> {
        self.overview_closed.take()
    }

    /// A factory reset the Inputs window confirmed since the last call, with its device.
    pub fn take_input_defaults_request(&mut self) -> Option<(String, InputDefaults)> {
        self.input_defaults_requested.take()
    }

    /// The undos the user started since the last call; the app hands them to the models.
    pub fn take_undo_requests(&mut self) -> Vec<UndoRequest> {
        std::mem::take(&mut self.undo_requests)
    }

    /// Whether the app shows a dialog of its own over the dashboard (rename, remove, the search
    /// for receivers); Ctrl+Z waits while it is open.
    pub fn set_app_dialog_open(&mut self, open: bool) {
        self.app_dialog_open = open;
    }

    /// History batch tokens the app closes after this frame's changes are sent.
    pub fn take_ended_history_batches(&mut self) -> Vec<(String, u64)> {
        std::mem::take(&mut self.ended_history_batches)
    }

    /// The window's changes go to its device, whichever tab is shown; the changes of one apply
    /// are one history entry.
    fn inputs(&mut self, ctx: &Context, devices: &[DeviceModel]) -> Vec<Request> {
        let Some(name) = &self.showing_inputs else {
            return Vec::new();
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_inputs = None;
            self.input_window.close();
            return Vec::new();
        };
        let response = ui::inputs::show(ctx, self.view.language, model, &mut self.input_window);
        if response.read_again {
            self.input_setup_read_requested = Some(model.name.clone());
        }
        if let Some(defaults) = response.defaults {
            self.input_defaults_requested = Some((model.name.clone(), defaults));
        }
        let last_token = &mut self.last_history_batch;
        let origin = self
            .input_window
            .history_batch(|| {
                *last_token += 1;
                *last_token
            })
            .map_or(Origin::Click, Origin::Batch);
        let requests = response
            .actions
            .into_iter()
            .map(|action| Request {
                device: model.name.clone(),
                action,
                origin,
            })
            .collect();
        if response.closed {
            self.showing_inputs = None;
            self.input_setup_closed.push(model.name.clone());
            self.input_window.close();
        }
        let ended = self.input_window.take_ended_batches();
        self.ended_history_batches
            .extend(ended.into_iter().map(|batch| (model.name.clone(), batch)));
        requests
    }

    /// The dialog's steps go to its device, whichever tab is shown.
    fn speaker_setup(&mut self, ctx: &Context, devices: &[DeviceModel]) -> Vec<Request> {
        let Some(name) = &self.showing_speaker_setup else {
            return Vec::new();
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_speaker_setup = None;
            return Vec::new();
        };
        let response = ui::speaker_setup::show(ctx, self.view.language, model);
        let requests = response
            .actions
            .into_iter()
            .map(|action| Request::click(&model.name, action))
            .collect();
        if response.closed {
            self.showing_speaker_setup = None;
            self.speaker_setup_closed.push(model.name.clone());
        }
        requests
    }

    fn graphic_eq(&mut self, ctx: &Context, devices: &[DeviceModel]) -> Vec<Request> {
        let Some(name) = &self.showing_graphic_eq else {
            return Vec::new();
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_graphic_eq = None;
            return Vec::new();
        };
        let window = &mut self.graphic_eq_window;
        let response = ui::graphic_eq::show(ctx, self.view.language, model, window);
        if response.closed {
            self.showing_graphic_eq = None;
            self.graphic_eq_window = GraphicEqWindow::default();
            self.graphic_eq_closed.push(model.name.clone());
        } else if response.read_again || model.graphic_eq_read().is_none() {
            // Also just opened, or the model was replaced under the open window.
            self.graphic_eq_opened = Some(model.name.clone());
        }
        let actions = response.actions.into_iter();
        actions
            .map(|action| Request::click(&model.name, action))
            .collect()
    }

    fn hdmi_diagnostics(&mut self, ctx: &Context, devices: &[DeviceModel]) -> Vec<Request> {
        let Some(name) = &self.showing_hdmi_diagnostics else {
            return Vec::new();
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_hdmi_diagnostics = None;
            self.hdmi_diagnostics_window = HdmiDiagnosticsWindow::default();
            return Vec::new();
        };
        let window = &mut self.hdmi_diagnostics_window;
        let response = ui::hdmi_diagnostics::show(ctx, self.view.language, model, window);
        // The window shows the values of the TV and HDMI card, which may not be drawn itself.
        self.hdmi_card_drawn = Some(model.name.clone());
        if response.closed {
            self.hdmi_diagnostics_closed = self.showing_hdmi_diagnostics.take();
            self.hdmi_diagnostics_window = HdmiDiagnosticsWindow::default();
        } else if model.hdmi_diagnostics.reads.state().is_none() {
            // Just opened, or the model was replaced under the open window.
            self.hdmi_diagnostics_opened = Some(model.name.clone());
        }
        let action = response.action;
        let requests = action.map(|action| Request::click(&model.name, action));
        requests.into_iter().collect()
    }

    /// Goes to the device it was asked for, whichever tab is shown by then.
    fn keep_hdmi_question(&mut self, ctx: &Context, devices: &[DeviceModel]) -> Option<Request> {
        let language = self.view.language;
        let asked = devices
            .iter()
            .find_map(|model| Some((model, keep_question(model, language)?)));
        self.asks_to_keep_hdmi = asked.is_some();
        let (model, question) = asked?;
        let action = match ui::hdmi_diagnostics::confirm_keep(ctx, language, question)? {
            Answer::Confirmed => Action::KeepHdmiSettings,
            Answer::Cancelled => Action::DropKeepQuestion,
        };
        Some(Request::click(&model.name, action))
    }

    fn dirac_details(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        let Some(name) = &self.showing_dirac else {
            return;
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_dirac = None;
            return;
        };
        if ui::dirac_details::show(ctx, self.view.language, model) {
            self.showing_dirac = None;
        }
    }

    fn setup_overview(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        let Some(name) = &self.showing_overview else {
            return;
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_overview = None;
            return;
        };
        let window = &mut self.overview_window;
        let response = ui::setup_overview::show(ctx, self.view.language, model, window);
        if response.closed {
            self.overview_closed = self.showing_overview.take();
            return;
        }
        if let Some(scope) = response.read {
            self.overview_read_requested = Some((model.name.clone(), scope));
        }
    }

    /// The dialog closes by itself when its device is gone, e.g. after a removal.
    fn device_info(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        let Some(name) = &self.showing_info else {
            return;
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_info = None;
            return;
        };
        if ui::device_info::show(
            ctx,
            self.view.language,
            model,
            self.view.appearance.volume_scale,
        ) {
            self.showing_info = None;
        }
    }

    /// The held action goes to the device it was picked on, whichever tab is shown by then; a
    /// held undo is started there.
    fn held_confirmation(&mut self, ctx: &Context) -> Option<Request> {
        let held = self.confirming.as_ref()?;
        let answer =
            header::confirm_held_action(ctx, self.view.language, &held.question, held.confirm)?;
        let held = self.confirming.take()?;
        if answer != Answer::Confirmed {
            return None;
        }
        if let Origin::Undo(entry) = held.origin {
            self.undo_requests.push(UndoRequest {
                device: held.device,
                entry,
                actions: vec![held.action],
                decided: held.decided,
            });
            return None;
        }
        Some(Request {
            device: held.device,
            action: held.action,
            origin: held.origin,
        })
    }

    /// Whether a question or dialog is open over the dashboard.
    fn any_modal_open(&self) -> bool {
        self.confirming_power_off.is_some()
            || self.confirming.is_some()
            || self.confirming_undo.is_some()
            || self.confirming_library.is_some()
            || self.confirming_default.is_some()
            || self.showing_settings
            || self.app_dialog_open
            || self.showing_graphic_eq.is_some()
            || self.showing_hdmi_diagnostics.is_some()
            || self.asks_to_keep_hdmi
            || self.inputs_question_open()
    }

    fn inputs_question_open(&self) -> bool {
        self.showing_inputs.is_some() && self.input_window.question.is_some()
    }

    /// The Inputs or speaker setup window is open: its draft was read before an undo would
    /// change the values under it.
    fn setup_window_open(&self) -> bool {
        self.showing_inputs.is_some() || self.showing_speaker_setup.is_some()
    }

    /// Ctrl+Z takes back the shown receiver's newest change, unless the user types, answers a
    /// question or edits a setup window.
    fn undo_shortcut(&mut self, ctx: &Context, model: &DeviceModel) {
        // A button reached with Tab has the focus too; only a text field keeps Ctrl+Z for itself.
        let busy = ctx.text_edit_focused() || self.any_modal_open() || self.setup_window_open();
        if busy {
            return;
        }
        // Ctrl+Shift+Z is the usual redo and Ctrl+Alt+Z is not ours either.
        let pressed = ctx.input_mut(|input| {
            input.modifiers.matches_exact(UNDO_SHORTCUT.modifiers)
                && input.consume_shortcut(&UNDO_SHORTCUT)
        });
        if !pressed {
            return;
        }
        // The entry's own plan first: it knows a reason that waiting would not change.
        if let Some(entry) = model.newest_to_undo() {
            self.undo(model, entry, false);
        } else if model.newest_undo_waits() {
            self.undo_notice = Some((model.name.clone(), Notice::UndoWaiting));
        }
    }

    /// Why an undo asked for since the last call did nothing, with its device.
    pub fn take_undo_notice(&mut self) -> Option<(String, Notice)> {
        self.undo_notice.take()
    }

    /// The keyboard belongs to whatever the user types into or answers, which every window
    /// drawn as a modal over the dashboard is.
    fn remote_keyboard_blocked(&self, ctx: &Context) -> bool {
        ctx.text_edit_focused()
            || self.any_modal_open()
            || self.setup_window_open()
            || self.showing_history.is_some()
            || self.showing_info.is_some()
            || self.showing_overview.is_some()
            || self.showing_dirac.is_some()
    }

    /// Whether keys reach the remote: it holds the keyboard, the receiver can take menu keys
    /// and nothing else owns the keyboard. The window shows the same answer.
    fn remote_listening(&self, ctx: &Context, model: &DeviceModel) -> bool {
        let available = remote_model::availability(model) == RemoteAvailability::Available;
        self.showing_remote
            && self.remote_has_keyboard
            && available
            && !self.remote_keyboard_blocked(ctx)
    }

    /// The menu keys pressed on the keyboard while the remote holds it, one action per key and
    /// frame. A press while the same key's previous press is still on its way is dropped by the
    /// model, so a key held down goes out again only after the last press was sent.
    fn remote_keys(&self, ctx: &Context, model: &DeviceModel) -> Vec<Action> {
        if !self.remote_listening(ctx, model) {
            return Vec::new();
        }
        let mut actions = Vec::new();
        for key in remote::KEYBOARD_KEYS {
            // Counting takes every press of the frame out of the input, so none is left for a
            // widget; a key pressed with Shift, Alt or Ctrl is another shortcut, which the
            // logical match would also take.
            let pressed = ctx.input_mut(|input| {
                let plain = input.modifiers.matches_exact(Modifiers::NONE);
                if plain {
                    input.count_and_consume_key(Modifiers::NONE, key) > 0
                } else {
                    false
                }
            });
            if !pressed {
                continue;
            }
            let Some(remote_key) = remote::keyboard_key(key) else {
                continue;
            };
            actions.push(remote_model::action(remote_key, model));
        }
        actions
    }

    /// Draws the remote window for the shown receiver and returns the key clicked in it. A
    /// click anywhere gives the window the keyboard or takes it back.
    fn remote_window(&mut self, ctx: &Context, model: &DeviceModel, top: f32) -> Option<Action> {
        if !self.showing_remote {
            return None;
        }
        let availability = remote_model::availability(model);
        let view = RemoteView {
            availability,
            menu_open: remote_model::menu_shown_open(model),
            keyboard: self.remote_listening(ctx, model),
            top,
            right: self.beside_library(ctx),
        };
        let response = remote::show(ctx, self.view.language, view);
        let click = ctx.input(|input| {
            let clicked = input.pointer.any_click();
            clicked.then(|| input.pointer.interact_pos()).flatten()
        });
        if let (Some(place), Some(area)) = (click, response.area) {
            // Another window can lie over it.
            let on_top = ctx.layer_id_at(place) == response.layer;
            self.remote_has_keyboard = area.contains(place) && on_top;
        }
        if response.closed {
            self.showing_remote = false;
            self.remote_has_keyboard = false;
        }
        self.remote_area = response.area.filter(|_| self.showing_remote);
        response.pressed.map(|key| remote_model::action(key, model))
    }

    fn history(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        let Some(name) = &self.showing_history else {
            return;
        };
        let Some(model) = devices.iter().find(|model| &model.name == name) else {
            self.showing_history = None;
            return;
        };
        let language = self.view.language;
        let reading = self
            .pending_undo
            .as_ref()
            .filter(|pending| pending.device == model.name)
            .map(|pending| pending.entry);
        let mut rows = model.history_rows(language, self.view.appearance.volume_scale, reading);
        if let Some((device, entry, reason)) = &self.refused_undo
            && *device == model.name
        {
            for row in rows.iter_mut().filter(|row| row.id == *entry) {
                row.undo = Err(tr(language, *reason).to_owned());
            }
        }
        match ui::history::show(ctx, language, &rows, self.setup_window_open()) {
            HistoryAnswer::None => {}
            HistoryAnswer::Close => {
                self.showing_history = None;
                self.refused_undo = None;
            }
            HistoryAnswer::Undo(entry) => self.undo(model, entry, false),
        }
    }

    /// Plans taking back `entry` of `model` as a click is checked: values changed since are
    /// asked about, values the receiver does not keep up to date here are read first
    /// (`read_done` once they were), an entry that cannot be taken back now does nothing.
    fn undo(&mut self, model: &DeviceModel, entry: u64, read_done: bool) {
        let waits_for_its_read = self
            .pending_undo
            .as_ref()
            .is_some_and(|pending| pending.device == model.name && pending.entry == entry);
        if waits_for_its_read {
            return;
        }
        self.refused_undo = None;
        let language = self.view.language;
        let scale = self.view.appearance.volume_scale;
        match model.plan_undo(language, scale, entry, read_done) {
            UndoPlan::Send(actions) => {
                let decided = model.undo_decided(entry);
                self.hand_undo(model, entry, actions, decided);
            }
            UndoPlan::Ask { lines, actions } => {
                let heading = tr(language, Text::HistoryChangedSince).to_owned();
                let question = std::iter::once(heading)
                    .chain(lines)
                    .collect::<Vec<_>>()
                    .join("\n");
                self.confirming_undo = Some(UndoQuestion {
                    device: model.name.clone(),
                    entry,
                    question,
                    actions,
                    decided: model.undo_decided(entry),
                });
            }
            UndoPlan::Read(read) => {
                let device = model.name.clone();
                let started = match read {
                    UndoRead::SourceSetup => {
                        self.input_setup_read_requested = Some(device);
                        model.input_setup_reads()
                    }
                    UndoRead::SpeakerSetup => {
                        self.speaker_setup_read_requested = Some(device);
                        model.speaker_setup_reads()
                    }
                    UndoRead::SetupValue(kind) => {
                        self.setup_value_read_requested = Some((device, kind));
                        model.setup_value_reads()
                    }
                };
                self.drop_pending_undo();
                self.pending_undo = Some(PendingUndo {
                    device: model.name.clone(),
                    entry,
                    read,
                    read_number: started + 1,
                });
            }
            // A reason only the undo's read found is gone from the row once that read ends, so
            // the row keeps it until the next plan or until the window closes; without it a click
            // did nothing visible and read again.
            UndoPlan::Blocked(reason) => {
                // The open history tells it in the row, the line above the tabs when offline.
                if self.showing_history.is_none() && model.can_control() {
                    let notice = match reason {
                        Text::HistoryUndoWaiting => Notice::UndoWaiting,
                        reason => Notice::UndoBlocked(reason),
                    };
                    self.undo_notice = Some((model.name.clone(), notice));
                }
                if read_done {
                    self.refused_undo = Some((model.name.clone(), entry, reason));
                }
            }
        }
    }

    /// An undo goes out unless its action asks first (`Action::question`):
    /// that one is held for the same question as a click. Such an action is always filed as an
    /// entry's only change, so it is the undo's only action; the model sends the actions after
    /// the first without asking.
    fn hand_undo(
        &mut self,
        model: &DeviceModel,
        entry: u64,
        actions: Vec<Action>,
        decided: DecidedValues,
    ) {
        let origin = Origin::Undo(entry);
        if let [action] = actions.as_slice()
            && let Some(held) = HeldAction::new(model, self.view.language, action.clone(), origin)
        {
            self.confirming = Some(HeldAction { decided, ..held });
            return;
        }
        self.undo_requests.push(UndoRequest {
            device: model.name.clone(),
            entry,
            actions,
            decided,
        });
    }

    /// The model held the undo of `entry` on `device`: a value changed since it was decided, or
    /// a speaker preset switch is on its way. It is planned again on the next frame, which asks
    /// about that value or waits for the switch.
    pub fn undo_again(&mut self, device: String, entry: u64) {
        self.undos_to_plan_again.push((device, entry));
    }

    /// Forgets every undo on its way, when the app replaced the device models: a read an undo
    /// waits for belonged to a connection that is gone, and the new model counts its reads from
    /// the start, so a history that goes on would meet a wrong read number.
    pub fn forget_undos(&mut self) {
        self.pending_undo = None;
        self.confirming_undo = None;
        self.refused_undo = None;
        self.undos_to_plan_again.clear();
        self.undo_requests.clear();
        self.undo_reads.clear();
        let holds_undo = self
            .confirming
            .as_ref()
            .is_some_and(|held| matches!(held.origin, Origin::Undo(_)));
        if holds_undo {
            self.confirming = None;
        }
    }

    /// Closes an open undo question whose entry is gone or already taken back: another receiver
    /// answering at the address clears the history while the question is open.
    fn close_undo_questions_without_entry(&mut self, devices: &[DeviceModel]) {
        let is_live = |device: &str, entry: u64| {
            devices
                .iter()
                .find(|model| model.name == device)
                .is_some_and(|model| model.history().is_live(entry))
        };
        let undo_question_stale = self
            .confirming_undo
            .as_ref()
            .is_some_and(|question| !is_live(&question.device, question.entry));
        if undo_question_stale {
            self.confirming_undo = None;
        }
        let held_undo_stale = self
            .confirming
            .as_ref()
            .is_some_and(|held| match held.origin {
                Origin::Undo(entry) => !is_live(&held.device, entry),
                _ => false,
            });
        if held_undo_stale {
            self.confirming = None;
        }
    }

    fn plan_held_undos(&mut self, devices: &[DeviceModel]) {
        for (device, entry) in std::mem::take(&mut self.undos_to_plan_again) {
            if let Some(model) = devices.iter().find(|model| model.name == device) {
                self.undo(model, entry, false);
            }
        }
    }

    /// Plans a pending undo again once its own read answered, failed reads included: the
    /// question then says the value is unknown. A setup window opened meanwhile, or a later
    /// read that replaced the undo's own, drops the undo: the window's draft would go stale
    /// under it, and a later read is no answer to this Ctrl+Z. A dropped undo still hands its
    /// read to `end_undo_reads`, which ends it unless a window of that kind owns it.
    fn resume_undo(&mut self, devices: &[DeviceModel]) {
        let Some(pending) = &self.pending_undo else {
            return;
        };
        let model = devices.iter().find(|model| model.name == pending.device);
        let is_overtaken = pending.read.belongs_to_a_window() && self.setup_window_open();
        let Some(model) = model.filter(|_| !is_overtaken) else {
            self.drop_pending_undo();
            return;
        };
        let (started, answered) = match pending.read {
            UndoRead::SourceSetup => (
                model.input_setup_reads(),
                model.input_setup_answered() == pending.read_number,
            ),
            UndoRead::SpeakerSetup => (
                model.speaker_setup_reads(),
                !matches!(
                    model.speaker_setup_details,
                    None | Some(SpeakerSetupDetails::Reading)
                ),
            ),
            UndoRead::SetupValue(kind) => (
                model.setup_value_reads(),
                model.setup_value_read_ended(kind),
            ),
        };
        if started > pending.read_number {
            self.drop_pending_undo();
            return;
        }
        if started < pending.read_number || !answered {
            return;
        }
        let entry = pending.entry;
        self.drop_pending_undo();
        self.undo(model, entry, true);
    }

    /// Ends the wait of the pending undo and registers its read, which only `end_undo_reads`
    /// ends: nothing else knows it.
    fn drop_pending_undo(&mut self) {
        let Some(pending) = self.pending_undo.take() else {
            return;
        };
        let used = (pending.device, pending.read);
        if !self.undo_reads.contains(&used) {
            self.undo_reads.push(used);
        }
    }

    /// Ends each setup read an undo was planned on once nothing of that undo is left: no
    /// question open, no undo under way or planned again. No window shows such a read, so
    /// nothing else would end it; ended earlier, the values the undo compares before each action
    /// would be unknown, and an unknown value counts as changed since. A setup window opened
    /// meanwhile owns the read and ends it when it closes.
    fn end_undo_reads(&mut self, devices: &[DeviceModel]) {
        for (device, read) in std::mem::take(&mut self.undo_reads) {
            let window = match read {
                UndoRead::SourceSetup => &self.showing_inputs,
                UndoRead::SpeakerSetup => &self.showing_speaker_setup,
                UndoRead::SetupValue(_) => &None,
            };
            if window.as_ref() == Some(&device) {
                continue;
            }
            if self.undo_uses_read(devices, &device, read) {
                self.undo_reads.push((device, read));
                continue;
            }
            match read {
                UndoRead::SourceSetup => self.input_setup_closed.push(device),
                UndoRead::SpeakerSetup => self.speaker_setup_closed.push(device),
                UndoRead::SetupValue(kind) => self.setup_value_reads_ended.push((device, kind)),
            }
        }
    }

    /// Whether an undo on `device` still needs the values of `read`.
    fn undo_uses_read(&self, devices: &[DeviceModel], device: &str, read: UndoRead) -> bool {
        let asking = self
            .confirming_undo
            .as_ref()
            .is_some_and(|question| question.device == device);
        let asking_about_its_action = self
            .confirming
            .as_ref()
            .is_some_and(|held| held.device == device && matches!(held.origin, Origin::Undo(_)));
        let reading_again = self
            .pending_undo
            .as_ref()
            .is_some_and(|pending| pending.device == device && pending.read == read);
        let planned_again = self
            .undos_to_plan_again
            .iter()
            .any(|(name, _)| name == device);
        let under_way = devices
            .iter()
            .find(|model| model.name == device)
            .is_some_and(DeviceModel::undo_under_way);
        asking || asking_about_its_action || reading_again || planned_again || under_way
    }

    fn undo_confirmation(&mut self, ctx: &Context, devices: &[DeviceModel]) {
        let Some(asked) = &self.confirming_undo else {
            return;
        };
        let Some(answer) = ui::history::confirm_undo(ctx, self.view.language, &asked.question)
        else {
            return;
        };
        let Some(asked) = self.confirming_undo.take() else {
            return;
        };
        if answer != Answer::Confirmed {
            return;
        }
        if let Some(model) = devices.iter().find(|model| model.name == asked.device) {
            self.hand_undo(model, asked.entry, asked.actions, asked.decided);
        }
    }

    fn confirmation(&mut self, ctx: &Context) -> Option<Request> {
        let device = self.confirming_power_off.as_ref()?;
        let answer = header::confirm_system_power_off(ctx, self.view.language)?;
        let device = device.clone();
        self.confirming_power_off = None;
        let confirmed = answer == Answer::Confirmed;
        confirmed.then(|| Request::click(device, Action::SystemPower { on: false }))
    }
}
