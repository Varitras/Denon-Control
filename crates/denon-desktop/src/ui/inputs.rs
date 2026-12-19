//! The Inputs window (a header button, or the device menu when the header has no room): per
//! source the name, the connectors, the input mode, whether it is shown and its level, as a
//! table. Edits are collected and sent with Apply. Draws the model
//! (`model::inputs`) and reports what the user asked for.

use std::collections::BTreeSet;

use denon_core::{
    ConnectorKind, InputDefaults, InputField, InputSetupPage, InputSetupRead, KnownSource,
    ReceiverState, SOURCE_LEVEL_DECIBELS, SetupValueKind, SourceInputMode, SourceNameProblem,
};
use eframe::egui::{
    self, ComboBox, Context, Frame, Grid, Id, Modal, Response, RichText, Role, ScrollArea, Stroke,
    TextEdit, Ui, WidgetInfo,
};

use super::theme::Tokens;
use super::widgets::{DIALOG_SCREEN_GAP, SECTION_GAP, UNKNOWN_VALUE, notice_line};
use crate::model::action::Action;
use crate::model::device::{DeviceModel, InputSetupDetails};
use crate::model::inputs::{
    DraftProblem, FieldKey, InputDraft, InputNote, InputQuestion, InputRow, InputValue,
    InputWindow, column_text, connector_text, read_rows, shown_columns,
};
use crate::model::setup_values;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "inputs";
const QUESTION_ID: &str = "inputs-question";
const TABLE_WIDTH_ID: &str = "inputs-table-width";
/// The window is never narrower than this: the footer's buttons sit in one row.
const MODAL_MINIMUM_WIDTH: f32 = 720.0;
const LIST_MAXIMUM_HEIGHT: f32 = 480.0;
const LIST_MINIMUM_HEIGHT: f32 = 96.0;
const NAME_FIELD_WIDTH: f32 = 140.0;
const CHOICE_WIDTH: f32 = 80.0;
const EDITED_STROKE_WIDTH: f32 = 1.5;
const EDITED_STROKE_MARGIN: f32 = 1.0;
const ANALOG_VIDEO: SetupValueKind = SetupValueKind::AnalogVideoInputs;

/// What the window reports for one frame.
pub struct InputsResponse {
    pub closed: bool,
    /// The window started a read of its own; the app reads the receiver for it.
    pub read_again: bool,
    pub actions: Vec<Action>,
    pub defaults: Option<InputDefaults>,
}

/// Draws the window over the dashboard.
pub fn show(
    ctx: &Context,
    language: Language,
    model: &DeviceModel,
    window: &mut InputWindow,
) -> InputsResponse {
    let mut response = InputsResponse {
        closed: false,
        read_again: false,
        actions: Vec::new(),
        defaults: None,
    };
    let frame = Frame::popup(&ctx.global_style());
    let room = ctx.content_rect().size()
        - frame.total_margin().sum()
        - egui::Vec2::splat(2.0 * DIALOG_SCREEN_GAP);
    // The table's width depends on the language, the zoom and the longest choice: the window takes
    // the width it had in the last frame, as far as the screen allows.
    let table_width = ctx
        .data(|data| data.get_temp::<f32>(Id::unique(TABLE_WIDTH_ID)))
        .unwrap_or_default();
    let width = MODAL_MINIMUM_WIDTH.max(table_width).min(room.x);
    let modal = Modal::new(Id::unique(MODAL_ID))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(width);
            content(ui, language, model, window, room.y)
        });
    let should_close = modal.should_close();
    let drawn = modal.inner;
    if drawn.close_asked || should_close {
        response.closed = window.ask_to_close();
    }
    if drawn.read_again && !response.closed && window.can_read_again(model.can_control()) {
        window.read_again(model.input_setup_reads());
        response.read_again = true;
    }
    // A reset asked for while online is not confirmed once the receiver is unreachable.
    let reset_asked = matches!(window.question, Some(InputQuestion::Defaults(_)));
    if reset_asked && !model.can_control() {
        window.question = None;
    }
    question(ctx, language, window, &mut response);
    if let Some(defaults) = response.defaults {
        window.reset_sent(defaults, model.input_setup_reads());
    }
    // Only after the close request and the question: a Stop asked or confirmed in this frame
    // comes before the next change.
    let Some(current) = drawn.current.filter(|_| !response.closed) else {
        return response;
    };
    let is_pending = |control| model.pending().is_pending(control);
    response.actions = window.advance(&current, model.can_control(), is_pending);
    if window.needs_frame(model.can_control(), is_pending) {
        ctx.request_repaint();
    }
    response
}

/// What the window's content reports for one frame.
struct Drawn {
    close_asked: bool,
    read_again: bool,
    /// The rows as the receiver reports them, once the window's own read answered.
    current: Option<Vec<InputRow>>,
}

/// The receiver's name, its sources, their notes and the buttons.
fn content(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    window: &mut InputWindow,
    height: f32,
) -> Drawn {
    let without_rows = |close_asked| Drawn {
        close_asked,
        read_again: false,
        current: None,
    };
    let top = ui.min_rect().top();
    ui.strong(&model.name);
    ui.add_space(SECTION_GAP);
    let own = window.owns(model.input_setup_answered());
    let read = match model.input_setup() {
        Some(InputSetupDetails::Read(read)) if own => read,
        Some(InputSetupDetails::Failed) if own => {
            ui.label(tr(language, Text::InputsUnavailable));
            return without_rows(close_button(ui, language));
        }
        _ => {
            ui.label(tr(language, Text::InputsReading));
            return without_rows(close_button(ui, language));
        }
    };
    let page = read.page.as_ref();
    let current = read_rows(&model.state, read);
    window.follow(model.input_setup_answered(), &current);
    if page.is_none() {
        notice_line(ui, tr(language, Text::InputsNoPage));
    }
    match window.unverified_reset {
        Some(InputDefaults::Assignment) => {
            notice_line(ui, tr(language, Text::InputsResetUnverified));
        }
        Some(InputDefaults::Names) => {
            notice_line(ui, tr(language, Text::InputsNamesResetUnverified));
        }
        None => {}
    }
    // The smallest app window is lower than a full table and the buttons under it: the table
    // takes what the rest of the window left in the last frame.
    let others_id = ui.scope_id().with("inputs-others");
    let others = ui
        .data(|data| data.get_temp::<f32>(others_id))
        .unwrap_or_default();
    let list_height = (height - others).clamp(LIST_MINIMUM_HEIGHT, LIST_MAXIMUM_HEIGHT);
    let list = ScrollArea::vertical()
        .id_salt("inputs-list")
        .max_height(list_height)
        .show(ui, |ui| {
            // Only the table scrolls sideways; the notes under it wrap at the window's width.
            let columns = ScrollArea::horizontal()
                .id_salt("inputs-columns")
                .show(ui, |ui| {
                    // Edits made while Apply sends would be lost with the draft it rebuilds.
                    ui.add_enabled_ui(!window.is_applying(), |ui| {
                        table(ui, language, &model.state, read, window)
                    });
                });
            // Room for the vertical bar, which appears once the rows outgrow the list.
            let needed = columns.content_size.x + ui.spacing().scroll.allocated_width();
            let table_width_id = Id::unique(TABLE_WIDTH_ID);
            let known = ui.data(|data| data.get_temp::<f32>(table_width_id));
            if known != Some(needed) {
                ui.data_mut(|data| data.insert_temp(table_width_id, needed));
                ui.request_repaint();
            }
            row_notes(ui, language, &model.state, page, window);
        });
    ui.add_space(SECTION_GAP);
    let online = model.can_control();
    let asked = footer(ui, language, page, online, &current, window);
    let whole = ui.min_rect().bottom() - top;
    let others = whole - list.inner_rect.height();
    ui.data_mut(|data| data.insert_temp(others_id, others));
    Drawn {
        close_asked: asked.close,
        read_again: asked.read_again,
        current: Some(current),
    }
}

fn close_button(ui: &mut Ui, language: Language) -> bool {
    ui.add_space(SECTION_GAP);
    ui.button(tr(language, Text::Close)).clicked()
}

/// The source's name in labels: the receiver's own name where the page told it.
fn source_label(row: &InputRow) -> String {
    row.default_name
        .clone()
        .unwrap_or_else(|| row.source.token().to_owned())
}

fn table(
    ui: &mut Ui,
    language: Language,
    state: &ReceiverState,
    read: &InputSetupRead,
    window: &mut InputWindow,
) {
    let page = read.page.as_ref();
    let has_analog_video = setup_values::reported(state, ANALOG_VIDEO).is_some();
    let Some(draft) = window.draft.as_mut() else {
        return;
    };
    let columns = shown_columns(page, draft.rows());
    Grid::new("inputs-table").striped(true).show(ui, |ui| {
        ui.strong(tr(language, Text::InputsSource));
        ui.strong(tr(language, Text::InputsName));
        for kind in &columns {
            ui.strong(tr(language, column_text(*kind)));
        }
        if has_analog_video {
            ui.strong(tr(language, Text::InputsAnalogVideo));
        }
        ui.strong(tr(language, Text::InputsMode));
        ui.strong(tr(language, Text::InputsShow));
        ui.strong(tr(language, Text::InputsLevel));
        ui.end_row();
        let rows = draft.rows().to_vec();
        for row in &rows {
            let label = source_label(row);
            let response = ui.label(&label);
            if let Some(reason) = row.read_only_reason {
                response.on_hover_text(tr(language, reason));
            }
            name_cell(ui, language, draft, row, &label, page);
            for kind in &columns {
                connector_cell(ui, language, draft, row, &label, *kind, page);
            }
            if has_analog_video {
                analog_video_cell(ui, language, state, read, row, &label);
            }
            mode_cell(ui, language, draft, row, &label);
            show_cell(ui, language, draft, row, &label);
            level_cell(ui, language, draft, row, &label);
            ui.end_row();
        }
    });
}

fn window_notes(
    notes: &std::collections::BTreeMap<FieldKey, InputNote>,
    row: &InputRow,
) -> Vec<InputNote> {
    notes
        .iter()
        .filter(|((source, _), _)| *source == row.source)
        .map(|(_, note)| *note)
        .collect()
}

fn field_label(language: Language, source: &str, text: Text) -> String {
    format!("{source} {}", tr(language, text))
}

/// Marks a changed field with an accent outline.
fn mark_edited(ui: &Ui, response: &Response, edited: bool) {
    if !edited {
        return;
    }
    let tokens = Tokens::get(ui.ctx());
    ui.painter().rect_stroke(
        response.rect.expand(EDITED_STROKE_MARGIN),
        ui.visuals().widgets.inactive.corner_radius,
        Stroke::new(EDITED_STROKE_WIDTH, tokens.accent),
        egui::StrokeKind::Outside,
    );
}

fn labelled(response: Response, kind: Role, enabled: bool, label: &str) -> Response {
    response.widget_info(|| WidgetInfo::labeled(kind, enabled, label));
    response
}

/// A field whose list the read did not answer: greyed "not read" in place of the value known
/// before, and not editable. Returns whether the field is such a one.
fn unread_cell(
    ui: &mut Ui,
    language: Language,
    draft: &InputDraft,
    row: &InputRow,
    field: InputField,
    name: &str,
) -> bool {
    if row.is_read(field) {
        return false;
    }
    let response = greyed_cell(ui, tr(language, Text::SetupNotRead), name);
    mark_edited(ui, &response, draft.is_edited(row.source, field));
    true
}

/// A value shown in place of an editor, greyed and named for screen readers.
fn greyed_cell(ui: &mut Ui, marker: &str, name: &str) -> Response {
    let response = ui.add_enabled(false, egui::Label::new(marker));
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::Cell, false, name);
        info.current_text_value = Some(marker.to_owned());
        info
    });
    response
}

fn name_cell(
    ui: &mut Ui,
    language: Language,
    draft: &mut InputDraft,
    row: &InputRow,
    label: &str,
    page: Option<&InputSetupPage>,
) {
    let field_name = field_label(language, label, Text::InputsName);
    if unread_cell(ui, language, draft, row, InputField::Name, &field_name) {
        return;
    }
    let editable = row.can_edit(InputField::Name);
    let mut text = match draft.value(row.source, InputField::Name) {
        Some(InputValue::Name(name)) => name,
        _ => String::new(),
    };
    let limit = page.map_or(denon_core::SOURCE_NAME_LIMIT, |page| page.name_limit);
    // A grid cell offers only the width its column had in the last frame; the name field
    // takes its own.
    let field = TextEdit::singleline(&mut text).char_limit(limit);
    let size = [NAME_FIELD_WIDTH, ui.spacing().interact_size.y];
    let response = ui
        .add_enabled_ui(editable, |ui| ui.add_sized(size, field))
        .inner;
    let response = labelled(response, Role::TextInput, editable, &field_name);
    if response.changed() {
        let _ = draft.set(row.source, InputValue::Name(text));
    }
    mark_edited(ui, &response, draft.is_edited(row.source, InputField::Name));
}

fn connector_cell(
    ui: &mut Ui,
    language: Language,
    draft: &mut InputDraft,
    row: &InputRow,
    label: &str,
    kind: ConnectorKind,
    page: Option<&InputSetupPage>,
) {
    let field = InputField::Connector(kind);
    let name = field_label(language, label, column_text(kind));
    if unread_cell(ui, language, draft, row, field, &name) {
        return;
    }
    let current = match draft.value(row.source, field) {
        Some(InputValue::Connector(_, connector)) => Some(connector),
        _ => None,
    };
    let text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |connector| connector_text(language, connector),
    );
    let choices = page
        .and_then(|page| page.choices.get(&kind))
        .cloned()
        .unwrap_or_default();
    if !row.can_edit(field) || choices.is_empty() {
        ui.label(text);
        return;
    }
    let mut chosen = None;
    let inner = ComboBox::from_id_salt((MODAL_ID, row.source.token(), kind))
        .selected_text(&text)
        .width(CHOICE_WIDTH)
        .show_ui(ui, |ui| {
            for connector in choices {
                let selected = Some(connector) == current;
                if ui
                    .selectable_label(selected, connector_text(language, connector))
                    .clicked()
                {
                    chosen = Some(connector);
                }
            }
        });
    let response = labelled(inner.response, Role::ComboBox, true, &name);
    if let Some(connector) = chosen {
        let _ = draft.set(row.source, InputValue::Connector(kind, connector));
    }
    mark_edited(ui, &response, draft.is_edited(row.source, field));
}

/// Shown only: no set of it was ever tried on a receiver.
fn analog_video_cell(
    ui: &mut Ui,
    language: Language,
    state: &ReceiverState,
    read: &InputSetupRead,
    row: &InputRow,
    label: &str,
) {
    if !setup_values::is_answered(&read.answered, ANALOG_VIDEO) {
        let name = field_label(language, label, Text::InputsAnalogVideo);
        greyed_cell(ui, tr(language, Text::SetupNotRead), &name);
        return;
    }
    let connector = setup_values::entry_text(state, language, ANALOG_VIDEO, row.source.token());
    ui.label(connector.as_deref().unwrap_or(UNKNOWN_VALUE));
}

fn mode_cell(ui: &mut Ui, language: Language, draft: &mut InputDraft, row: &InputRow, label: &str) {
    let name = field_label(language, label, Text::InputsMode);
    if unread_cell(ui, language, draft, row, InputField::InputMode, &name) {
        return;
    }
    let current = match draft.value(row.source, InputField::InputMode) {
        Some(InputValue::InputMode(mode)) => Some(mode),
        _ => None,
    };
    let text = current
        .as_ref()
        .map_or_else(|| UNKNOWN_VALUE.to_owned(), SourceInputMode::to_string);
    let can_choose = row.can_edit(InputField::InputMode)
        && !row.settable_modes.is_empty()
        && current.as_ref().is_some_and(SourceInputMode::is_settable);
    if !can_choose {
        ui.label(text);
        return;
    }
    let mut chosen = None;
    let inner = ComboBox::from_id_salt((MODAL_ID, row.source.token(), "mode"))
        .selected_text(&text)
        .width(CHOICE_WIDTH)
        .show_ui(ui, |ui| {
            for mode in &row.settable_modes {
                let selected = Some(mode) == current.as_ref();
                if ui.selectable_label(selected, mode.to_string()).clicked() {
                    chosen = Some(mode.clone());
                }
            }
        });
    let response = labelled(inner.response, Role::ComboBox, true, &name);
    if let Some(mode) = chosen {
        let _ = draft.set(row.source, InputValue::InputMode(mode));
    }
    mark_edited(
        ui,
        &response,
        draft.is_edited(row.source, InputField::InputMode),
    );
}

fn show_cell(ui: &mut Ui, language: Language, draft: &mut InputDraft, row: &InputRow, label: &str) {
    let name = field_label(language, label, Text::InputsShow);
    if unread_cell(ui, language, draft, row, InputField::Usage, &name) {
        return;
    }
    // An empty box would read as "not shown" for a source whose usage the receiver never
    // reported (the X3600H's `GAME` under the page's `GAME1`).
    let Some(InputValue::Used(used)) = draft.value(row.source, InputField::Usage) else {
        greyed_cell(ui, UNKNOWN_VALUE, &name);
        return;
    };
    let editable = row.can_edit(InputField::Usage);
    let mut shown = used;
    let response = ui.add_enabled(editable, egui::Checkbox::without_text(&mut shown));
    let response = labelled(response, Role::CheckBox, editable, &name);
    if response.changed() {
        let _ = draft.set(row.source, InputValue::Used(shown));
    }
    mark_edited(
        ui,
        &response,
        draft.is_edited(row.source, InputField::Usage),
    );
}

fn level_cell(
    ui: &mut Ui,
    language: Language,
    draft: &mut InputDraft,
    row: &InputRow,
    label: &str,
) {
    let name = field_label(language, label, Text::InputsLevel);
    if unread_cell(ui, language, draft, row, InputField::Level, &name) {
        return;
    }
    let current = match draft.value(row.source, InputField::Level) {
        Some(InputValue::Level(decibels)) => Some(decibels),
        _ => None,
    };
    let text = current.map_or_else(|| UNKNOWN_VALUE.to_owned(), level_text);
    if !row.can_edit(InputField::Level) || current.is_none() {
        ui.label(text);
        return;
    }
    let mut chosen = None;
    let inner = ComboBox::from_id_salt((MODAL_ID, row.source.token(), "level"))
        .selected_text(&text)
        .width(CHOICE_WIDTH)
        .show_ui(ui, |ui| {
            for decibels in SOURCE_LEVEL_DECIBELS {
                let selected = Some(decibels) == current;
                if ui
                    .selectable_label(selected, level_text(decibels))
                    .clicked()
                {
                    chosen = Some(decibels);
                }
            }
        });
    let response = labelled(inner.response, Role::ComboBox, true, &name);
    if let Some(decibels) = chosen {
        let _ = draft.set(row.source, InputValue::Level(decibels));
    }
    mark_edited(
        ui,
        &response,
        draft.is_edited(row.source, InputField::Level),
    );
}

fn level_text(decibels: i8) -> String {
    format!("{decibels:+} dB")
}

/// "also on CBL/SAT" once for each other source that uses a connector of the row as well, with
/// the edits of every row applied.
fn shared_notes(
    language: Language,
    state: &ReceiverState,
    draft: &InputDraft,
    row: &InputRow,
    columns: &[ConnectorKind],
) -> Vec<String> {
    let label_of = |other: KnownSource| {
        let rows = draft.rows();
        rows.iter()
            .find(|candidate| candidate.source == other)
            .map(source_label)
    };
    let mut peers = Vec::new();
    for kind in columns {
        let listed = draft.shared_with(row.source, *kind);
        let without_row = draft.shared_without_row(state, row.source, *kind);
        peers.extend(listed.into_iter().filter_map(label_of).chain(without_row));
    }
    let mut named = BTreeSet::new();
    peers.retain(|peer| named.insert(peer.clone()));
    peers
        .into_iter()
        .map(|peer| format!("{} {peer}", tr(language, Text::InputsAlsoOn)))
        .collect()
}

/// The notes of each row, under the table: a column beside it was out of sight in a small
/// window.
fn row_notes(
    ui: &mut Ui,
    language: Language,
    state: &ReceiverState,
    page: Option<&InputSetupPage>,
    window: &InputWindow,
) {
    let Some(draft) = window.draft.as_ref() else {
        return;
    };
    let tokens = Tokens::get(ui.ctx());
    let columns = shown_columns(page, draft.rows());
    for row in draft.rows() {
        let mut warnings: Vec<&str> = window_notes(&window.notes, row)
            .into_iter()
            .map(|note| match note {
                InputNote::NotTaken => tr(language, Text::InputsNotTaken),
                InputNote::ChangedOnReceiver => tr(language, Text::InputsChangedOnReceiver),
                InputNote::CannotBeChecked => tr(language, Text::InputsCannotBeChecked),
                InputNote::NotReset => tr(language, Text::InputsNotReset),
                InputNote::ResetUnverifiable => tr(language, Text::InputsNameResetUnverifiable),
            })
            .collect();
        if draft.leaves_unsendable_value(row.source) {
            warnings.push(tr(language, Text::InputsNoWayBack));
        }
        warnings.dedup();
        let shared = shared_notes(language, state, draft, row, &columns);
        if warnings.is_empty() && shared.is_empty() {
            continue;
        }
        ui.horizontal_wrapped(|ui| {
            ui.strong(source_label(row));
            for text in warnings {
                ui.label(RichText::new(text).color(tokens.warning));
            }
            for text in shared {
                ui.label(RichText::new(text).color(tokens.text_faint));
            }
        });
    }
}

fn problem_text(problem: DraftProblem) -> Text {
    match problem {
        DraftProblem::Name(SourceNameProblem::Empty) => Text::InputsNameEmpty,
        DraftProblem::Name(SourceNameProblem::TooLong) => Text::InputsNameTooLong,
        DraftProblem::Name(SourceNameProblem::ControlCharacter) => Text::InputsNameControl,
        DraftProblem::NotEditable | DraftProblem::LevelOutOfRange => Text::InputsNotTaken,
    }
}

/// What the footer's buttons asked for in one frame.
struct FooterAsked {
    close: bool,
    read_again: bool,
}

/// The count of changes, Apply, Cancel, Read again and the factory defaults.
fn footer(
    ui: &mut Ui,
    language: Language,
    page: Option<&InputSetupPage>,
    online: bool,
    current: &[InputRow],
    window: &mut InputWindow,
) -> FooterAsked {
    let mut asked = FooterAsked {
        close: false,
        read_again: false,
    };
    let Some(draft) = window.draft.as_ref() else {
        return asked;
    };
    let count = draft.changes_count();
    let problems = draft.problems();
    for (_, problem) in &problems {
        notice_line(ui, tr(language, problem_text(*problem)));
    }
    let applying = window.is_applying();
    let can_apply = window.can_apply(current, online);
    ui.horizontal(|ui| {
        let noun = if count == 1 {
            Text::InputsChange
        } else {
            Text::InputsChanges
        };
        ui.label(format!("{count} {}", tr(language, noun)));
        if applying {
            ui.label(tr(language, Text::InputsApplying));
        }
        if ui
            .add_enabled(can_apply, egui::Button::new(tr(language, Text::Apply)))
            .clicked()
        {
            window.apply(current);
        }
        asked.close = ui.button(tr(language, Text::Cancel)).clicked();
    });
    ui.add_space(SECTION_GAP);
    ui.horizontal(|ui| {
        let again = egui::Button::new(tr(language, Text::InputsReadAgain));
        asked.read_again = ui
            .add_enabled(window.can_read_again(online), again)
            .clicked();
        let can_reset = page.is_some() && online && !applying;
        let assignment = egui::Button::new(tr(language, Text::InputsAssignmentDefaults));
        if ui.add_enabled(can_reset, assignment).clicked() {
            window.question = Some(InputQuestion::Defaults(InputDefaults::Assignment));
        }
        let names = egui::Button::new(tr(language, Text::InputsNamesDefaults));
        if ui.add_enabled(can_reset, names).clicked() {
            window.question = Some(InputQuestion::Defaults(InputDefaults::Names));
        }
    });
    asked
}

fn question(
    ctx: &Context,
    language: Language,
    window: &mut InputWindow,
    response: &mut InputsResponse,
) {
    let Some(asked) = window.question else {
        return;
    };
    let (text, confirm, keep) = match asked {
        InputQuestion::Discard => (
            Text::InputsDiscardQuestion,
            Text::InputsDiscard,
            Text::InputsKeepEditing,
        ),
        InputQuestion::Stop => (Text::InputsStopQuestion, Text::InputsStop, Text::InputsWait),
        InputQuestion::Defaults(InputDefaults::Assignment) => (
            Text::InputsAssignmentDefaultsQuestion,
            Text::InputsReset,
            Text::Cancel,
        ),
        InputQuestion::Defaults(InputDefaults::Names) => (
            Text::InputsNamesDefaultsQuestion,
            Text::InputsReset,
            Text::Cancel,
        ),
    };
    let modal = Modal::new(Id::unique(QUESTION_ID)).show(ctx, |ui| {
        ui.label(tr(language, text));
        ui.add_space(SECTION_GAP);
        ui.horizontal(|ui| {
            let confirmed = ui.button(tr(language, confirm)).clicked();
            let kept = ui.button(tr(language, keep)).clicked();
            (confirmed, kept)
        })
        .inner
    });
    let (confirmed, kept) = modal.inner;
    if confirmed {
        match asked {
            InputQuestion::Discard => {
                response.closed = true;
            }
            InputQuestion::Stop => {
                window.stop();
                response.closed = true;
            }
            InputQuestion::Defaults(defaults) => {
                window.question = None;
                response.defaults = Some(defaults);
            }
        }
        return;
    }
    if kept || modal.should_close() {
        window.question = None;
    }
}
