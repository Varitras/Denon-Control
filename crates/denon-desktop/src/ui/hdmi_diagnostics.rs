//! The window of the HDMI diagnostics and the row that opens it. What it shows is decided in
//! `model::hdmi_diagnostics`; this module only draws.

use std::time::Duration;

use eframe::egui::{
    Align, Button, Color32, Context, Frame, Grid, Id, Label, Layout, Margin, Modal, RichText,
    Stroke, TextStyle, Ui, Vec2, vec2,
};

use super::header::{Answer, Question, confirm};
use super::theme::{RADIUS_WINDOW, Tokens};
use super::widgets::{
    ROW_ICON_WIDTH, RowLabel, SECTION_GAP, labelled_row, notice_line, painted_icon, section_label,
};
use super::{dialog_list, icons};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::model::hdmi_diagnostics::{
    CableView, DiagnosticsView, HdmiDiagnosticsWindow, InputRow, LeftSettings, Step, TestRow, Tone,
    Toned, left_settings, report, test_name, view,
};
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "hdmi-diagnostics";
const WINDOW_WIDTH: f32 = 760.0;
/// The window's frame and the edge of the app around it.
const WINDOW_SURROUNDINGS: f32 = 48.0;
const LIST_MAXIMUM_HEIGHT: f32 = 680.0;
const STEP_MARGIN: i8 = 9;
/// The heading, the name and three values of one line each.
const STEP_HEIGHT: f32 = 106.0;
const TEST_BUTTON_WIDTH: f32 = 124.0;
/// The table needs this much; below it each input takes lines of its own.
const TABLE_MINIMUM_WIDTH: f32 = 690.0;
const COLUMN_GAP: f32 = 18.0;
/// The limits wrap instead of pushing the last column out of the window.
const LIMITS_WIDTH: f32 = 130.0;
const GUIDE_ID: &str = "hdmi-cable-guide";
const KEEP_QUESTION_ID: &str = "hdmi-keep-settings";
const GUIDE_WIDTH: f32 = 460.0;
const GUIDE_STEPS: [Text; 4] = [
    Text::HdmiCableGuideUnplug,
    Text::HdmiCableGuidePlug,
    Text::HdmiCableGuideStart,
    Text::HdmiCableGuideBack,
];
const GUIDE_NUMBER_WIDTH: f32 = 20.0;
/// How long the window says that the report was copied.
const COPIED_SECONDS: f64 = 2.0;
const HINT_MARKER: &str = "·";
const CELL_SEPARATOR: &str = "  ·  ";

/// What the window reports for one frame.
pub struct DiagnosticsResponse {
    pub closed: bool,
    /// A test, or the settings an earlier one left to put back.
    pub action: Option<Action>,
}

/// The last row of the TV and HDMI card, below what a cable test left to put back.
pub fn card_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    if let Some(left) = left_settings(model, language) {
        actions.extend(settings_left(ui, language, &left));
    }
    let label = RowLabel::of(language, Text::HdmiCheckConnection);
    labelled_row(ui, label, |ui| {
        if ui.button(tr(language, Text::HdmiDiagnosticsOpen)).clicked() {
            actions.push(Action::OpenHdmiDiagnostics);
        }
    });
}

/// What a cable test left changed, with the buttons that settle it.
fn settings_left(ui: &mut Ui, language: Language, left: &LeftSettings) -> Option<Action> {
    notice_line(ui, &left.text);
    let buttons = [
        (
            left.put_back,
            Text::HdmiPutBack,
            Action::PutHdmiSettingsBack,
        ),
        (left.keep, Text::HdmiKeep, Action::AskToKeepHdmiSettings),
    ];
    let mut asked = None;
    ui.horizontal(|ui| {
        for (is_usable, name, action) in buttons {
            let Some(is_usable) = is_usable else {
                continue;
            };
            let button = Button::new(tr(language, name));
            if ui.add_enabled(is_usable, button).clicked() {
                asked = Some(action);
            }
        }
    });
    ui.add_space(ui.spacing().item_spacing.y);
    asked
}

/// Asks before the settings left are given up.
pub fn confirm_keep(ctx: &Context, language: Language, question: String) -> Option<Answer> {
    let question = Question {
        id: KEEP_QUESTION_ID,
        text: question,
        confirm: Text::HdmiKeep,
    };
    confirm(ctx, language, &question)
}

/// Draws the window over the dashboard. While a test runs it stays open and takes no input.
pub fn show(
    ctx: &Context,
    language: Language,
    model: &DeviceModel,
    window: &mut HdmiDiagnosticsWindow,
) -> DiagnosticsResponse {
    let view = view(model, language);
    let modal = dialog_list::show(ctx, MODAL_ID, |ui| {
        let room = ui.ctx().content_rect().width() - WINDOW_SURROUNDINGS;
        ui.set_width(room.min(WINDOW_WIDTH));
        ui.strong(tr(language, Text::HdmiDiagnostics));
        ui.add_space(SECTION_GAP);
        // Outside the list, so it is seen whatever part of that is shown.
        let left = view.left.as_ref();
        let restore = left.and_then(|left| settings_left(ui, language, left));
        let test = dialog_list::list(ui, MODAL_ID, LIST_MAXIMUM_HEIGHT, |ui| {
            way_of_the_signal(ui, language, &view);
            hints(ui, language, &view.hints);
            ui.add_space(SECTION_GAP);
            let test = tests(ui, language, &view);
            window.shows_guide |= cable_test(ui, language, &view.cable);
            ui.add_space(SECTION_GAP);
            section_label(ui, tr(language, Text::HdmiInputs));
            inputs(ui, language, &view.inputs);
            test
        });
        ui.add_space(SECTION_GAP);
        let closed = ui.add_enabled_ui(!view.is_locked, |ui| footer(ui, language, model, window));
        (restore.or(test), closed.inner)
    });
    let is_dismissed = modal.should_close();
    let (action, closed) = modal.inner;
    let is_started = window.shows_guide && guide(ctx, language, &view.cable, window);
    DiagnosticsResponse {
        closed: !view.is_locked && (closed || is_dismissed),
        action: action.or(is_started.then_some(Action::TestHdmiCable)),
    }
}

/// What to plug where before the cable test. Returns whether the test was started.
fn guide(
    ctx: &Context,
    language: Language,
    cable: &CableView,
    window: &mut HdmiDiagnosticsWindow,
) -> bool {
    let modal = Modal::new(Id::unique(GUIDE_ID)).show(ctx, |ui| {
        let room = ui.ctx().content_rect().width() - WINDOW_SURROUNDINGS;
        ui.set_width(room.min(GUIDE_WIDTH));
        ui.strong(tr(language, Text::HdmiCableTest));
        ui.add_space(SECTION_GAP);
        notice_line(ui, tr(language, Text::HdmiCableGuidePower));
        ui.add_space(ui.spacing().item_spacing.y);
        for (number, step) in (1..).zip(GUIDE_STEPS) {
            guide_step(ui, number, tr(language, step));
        }
        ui.add_space(SECTION_GAP);
        ui.horizontal(|ui| {
            let start = Button::new(tr(language, Text::HdmiCableStart));
            let is_started = ui.add_enabled(cable.is_usable, start).clicked();
            let is_cancelled = ui.button(tr(language, Text::Cancel)).clicked();
            (is_started, is_cancelled)
        })
        .inner
    });
    let is_dismissed = modal.should_close();
    let (is_started, is_cancelled) = modal.inner;
    window.shows_guide = !(is_started || is_cancelled || is_dismissed);
    is_started
}

fn guide_step(ui: &mut Ui, number: usize, text: &str) {
    let faint = Tokens::get(ui.ctx()).text_faint;
    ui.horizontal_top(|ui| {
        let size = vec2(GUIDE_NUMBER_WIDTH, ui.text_style_height(&TextStyle::Body));
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
            ui.set_min_width(GUIDE_NUMBER_WIDTH);
            ui.label(RichText::new(format!("{number}.")).color(faint));
        });
        ui.add(Label::new(text).wrap());
    });
}

/// Returns whether the window was closed.
fn footer(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    window: &mut HdmiDiagnosticsWindow,
) -> bool {
    ui.horizontal(|ui| {
        if ui.button(tr(language, Text::HdmiReport)).clicked() {
            ui.ctx().copy_text(report(model, language));
            window.copied_at = Some(ui.input(|input| input.time));
        }
        copied(ui, language, window);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.button(tr(language, Text::Close)).clicked()
        })
        .inner
    })
    .inner
}

/// The clipboard shows nothing by itself.
fn copied(ui: &mut Ui, language: Language, window: &mut HdmiDiagnosticsWindow) {
    let Some(copied_at) = window.copied_at else {
        return;
    };
    let left = copied_at + COPIED_SECONDS - ui.input(|input| input.time);
    if left <= 0.0 {
        window.copied_at = None;
        return;
    }
    let success = Tokens::get(ui.ctx()).success;
    ui.label(RichText::new(tr(language, Text::HdmiReportCopied)).color(success));
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64(left));
}

/// The player, the receiver and the TV beside each other.
fn way_of_the_signal(ui: &mut Ui, language: Language, view: &DiagnosticsView) {
    let tokens = Tokens::get(ui.ctx());
    let gap = ui.spacing().item_spacing.x;
    let arrows = 2.0 * (ROW_ICON_WIDTH + 2.0 * gap);
    let width = ((ui.available_width() - arrows) / view.steps.len() as f32).floor();
    let inside = width - 2.0 * f32::from(STEP_MARGIN) - 2.0;
    // One height for all: the row would centre each box lower than the last.
    let further_lines = view
        .steps
        .iter()
        .map(|step| further_lines(ui, step, inside));
    let height = STEP_HEIGHT + further_lines.fold(0.0, f32::max);
    let player = view.source.as_deref().map(icons::source);
    let symbols = [
        player,
        Some(icons::DEVICE),
        icons::for_text(Text::Television),
    ];
    ui.horizontal(|ui| {
        for (index, (step, symbol)) in view.steps.iter().zip(symbols).enumerate() {
            if index > 0 {
                painted_icon(ui, icons::CHEVRON_RIGHT, tokens.text_dim);
            }
            Frame::new()
                .stroke(Stroke::new(1.0, tokens.card_border))
                .corner_radius(RADIUS_WINDOW)
                .inner_margin(Margin::same(STEP_MARGIN))
                .show(ui, |ui| {
                    one_step(ui, language, step, symbol, vec2(inside, height));
                });
        }
    });
}

/// The height the values of `step` take beyond one line each in a box `width` wide.
fn further_lines(ui: &Ui, step: &Step, width: f32) -> f32 {
    let font = TextStyle::Monospace.resolve(ui.style());
    let lines = step.values.iter().map(|value| {
        let text = value.text.clone();
        let galley = ui
            .painter()
            .layout(text, font.clone(), Color32::PLACEHOLDER, width);
        galley.size().y - ui.text_style_height(&TextStyle::Monospace)
    });
    lines.map(|further| further.max(0.0)).sum()
}

fn one_step(ui: &mut Ui, language: Language, step: &Step, symbol: Option<char>, size: Vec2) {
    let tokens = Tokens::get(ui.ctx());
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_min_size(size);
        ui.set_max_width(size.x);
        section_label(ui, tr(language, step.heading));
        ui.horizontal(|ui| {
            if let Some(symbol) = symbol {
                painted_icon(ui, symbol, tokens.text_faint);
            }
            ui.add(Label::new(RichText::new(&step.name).strong()).truncate());
        });
        for value in &step.values {
            let text = toned(ui, value).monospace();
            ui.add(Label::new(text).wrap());
        }
    });
}

fn hints(ui: &mut Ui, language: Language, hints: &[Toned]) {
    if hints.is_empty() {
        return;
    }
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::HdmiHints));
    for hint in hints {
        note(ui, hint);
    }
}

fn note(ui: &mut Ui, note: &Toned) {
    if note.tone == Tone::Warning {
        notice_line(ui, &note.text);
        return;
    }
    let faint = Tokens::get(ui.ctx()).text_faint;
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(HINT_MARKER).color(faint));
        ui.label(&note.text);
    });
}

/// One line per test, the button first; returns the test asked for.
fn tests(ui: &mut Ui, language: Language, view: &DiagnosticsView) -> Option<Action> {
    section_label(ui, tr(language, Text::HdmiTests));
    if view.tests_note.tone == Tone::Warning {
        notice_line(ui, &view.tests_note.text);
    } else {
        let dim = Tokens::get(ui.ctx()).text_dim;
        ui.label(RichText::new(&view.tests_note.text).color(dim));
    }
    let mut asked = None;
    for row in &view.tests {
        if test_row(ui, language, row, view.tests_usable) {
            asked = Some(Action::RunHdmiTest(row.test));
        }
    }
    asked
}

fn test_row(ui: &mut Ui, language: Language, row: &TestRow, is_usable: bool) -> bool {
    let name = tr(language, test_name(row.test));
    button_row(ui, name, is_usable, std::slice::from_ref(&row.result))
}

/// Returns whether the guide is asked for.
fn cable_test(ui: &mut Ui, language: Language, cable: &CableView) -> bool {
    let name = tr(language, Text::HdmiCableTestOpen);
    let reminder = cable.reminder.map(|text| Toned {
        text: text.to_owned(),
        tone: Tone::Warning,
    });
    let lines = [&cable.result].into_iter().chain(&cable.details);
    let lines: Vec<Toned> = lines.cloned().chain(reminder).collect();
    button_row(ui, name, cable.is_usable, &lines)
}

/// The button of a test with what is known about it beside it.
fn button_row(ui: &mut Ui, name: &str, is_usable: bool, lines: &[Toned]) -> bool {
    ui.horizontal(|ui| {
        let button = Button::new(name).min_size(vec2(TEST_BUTTON_WIDTH, 0.0));
        let button = ui.add_enabled(is_usable, button);
        ui.add_space(ui.spacing().item_spacing.x);
        let above = (button.rect.height() - ui.text_style_height(&TextStyle::Body)) / 2.0;
        ui.vertical(|ui| {
            // The first line stands level with the words of the button.
            ui.add_space(above);
            for line in lines {
                ui.add(Label::new(toned(ui, line)).wrap());
            }
        });
        button.clicked()
    })
    .inner
}

fn inputs(ui: &mut Ui, language: Language, rows: &[InputRow]) {
    if ui.available_width() < TABLE_MINIMUM_WIDTH {
        for row in rows {
            input_lines(ui, language, row);
        }
        return;
    }
    let columns = [
        Text::Source,
        Text::SignalFormatLabel,
        Text::HdcpLabel,
        Text::HdmiMaximumResolution,
        Text::HdmiLimit,
        Text::HdmiLastInputTest,
    ];
    Grid::new("hdmi-inputs")
        .striped(true)
        .spacing(vec2(COLUMN_GAP, ui.spacing().item_spacing.y))
        .show(ui, |ui| {
            for column in columns {
                ui.strong(tr(language, column));
            }
            ui.end_row();
            for row in rows {
                ui.label(input_name(ui, row));
                for cell in [&row.format, &row.hdcp, &row.maximum] {
                    ui.label(toned(ui, cell));
                }
                ui.scope(|ui| {
                    ui.set_max_width(LIMITS_WIDTH);
                    ui.add(Label::new(toned(ui, &row.limits)).wrap());
                });
                ui.label(toned(ui, &row.last_test));
                ui.end_row();
            }
        });
}

/// An input in a narrow window: its name, then every value under its heading's name.
fn input_lines(ui: &mut Ui, language: Language, row: &InputRow) {
    let name = |text: Text| tr(language, text);
    ui.add_space(ui.spacing().item_spacing.y);
    ui.label(input_name(ui, row));
    ui.indent(("hdmi-input", &row.name), |ui| {
        for cells in [
            &[
                (name(Text::SignalFormatLabel), &row.format),
                (name(Text::HdcpLabel), &row.hdcp),
                (name(Text::HdmiMaximumResolution), &row.maximum),
            ][..],
            &[
                (name(Text::HdmiLimit), &row.limits),
                (name(Text::HdmiLastInputTest), &row.last_test),
            ][..],
        ] {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let faint = Tokens::get(ui.ctx()).text_faint;
                for (index, (name, cell)) in cells.iter().enumerate() {
                    if index > 0 {
                        ui.label(RichText::new(CELL_SEPARATOR).color(faint));
                    }
                    ui.label(RichText::new(format!("{name}: ")).color(faint));
                    ui.label(toned(ui, cell));
                }
            });
        }
    });
}

/// The input of the source playing stands out.
fn input_name(ui: &Ui, row: &InputRow) -> RichText {
    let tokens = Tokens::get(ui.ctx());
    if row.is_playing {
        return RichText::new(&row.name).strong();
    }
    RichText::new(&row.name).color(tokens.text_dim)
}

fn toned(ui: &Ui, value: &Toned) -> RichText {
    RichText::new(&value.text).color(colour(ui, value.tone))
}

fn colour(ui: &Ui, tone: Tone) -> Color32 {
    let tokens = Tokens::get(ui.ctx());
    match tone {
        Tone::Plain => tokens.text,
        Tone::Quiet => tokens.text_faint,
        Tone::Good => tokens.success,
        Tone::Warning => tokens.warning,
        Tone::Bad => tokens.danger,
    }
}
