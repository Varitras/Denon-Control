//! The speaker setup window (a header button, or the device menu when the header has no room):
//! configuration, level and distance per present speaker,
//! crossovers and the tactile transducer, read on demand and set over Telnet. Shows the model
//! and reports actions; the rows come from `model::speaker_setup`.

use denon_core::{
    ChannelLevel, CrossoverSetting, SpeakerLayout, SpeakerSetup, SpeakerSetupKind,
    SpeakerSetupRead, offered_crossover_hertz,
};
use eframe::egui::{Context, Id, Label, Modal, RichText, ScrollArea, Ui};

use super::theme::Tokens;
use super::widgets::{
    RowLabel, SECTION_GAP, StepperLimits, UNKNOWN_VALUE, combo_row, dialog_notice,
    limited_stepper_row, notice_line, section_label, toggle_row, value_row, value_rows_marked,
};
use crate::model::action::{Action, ControlId};
use crate::model::device::{DeviceModel, SpeakerSetupDetails};
use crate::model::speaker_setup::{
    EQUALIZER_BANDS, SectionRow, SectionValue, SpeakerRow, configuration_rows, crossover_name,
    dirac_warning, distance_step, distance_text, is_read, speaker_rows, speaker_sections,
    subwoofer_output,
};
use crate::model::steps;
use crate::text::{Language, Text, decibels, tr};

const MODAL_ID: &str = "speaker-setup";
const MODAL_MINIMUM_WIDTH: f32 = 460.0;
/// Up to 34 speakers with two rows each do not fit the window; the list scrolls.
const LIST_MAXIMUM_HEIGHT: f32 = 520.0;

/// What the dialog reports for one frame.
pub struct SpeakerSetupResponse {
    pub closed: bool,
    pub actions: Vec<Action>,
}

/// Draws the dialog over the window.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel) -> SpeakerSetupResponse {
    let mut actions = Vec::new();
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        ui.add_space(SECTION_GAP);
        let editable = model.can_control() && !model.speaker_setup_switching();
        if let Some(reason) = model.unavailable_reason() {
            notice_line(ui, tr(language, reason));
        } else if !editable {
            notice_line(ui, tr(language, Text::SpeakerSetupSwitching));
        }
        match &model.speaker_setup_details {
            None | Some(SpeakerSetupDetails::Reading) => {
                ui.label(tr(language, Text::SpeakerSetupReading));
            }
            Some(SpeakerSetupDetails::Failed) => {
                ui.label(tr(language, Text::SpeakerSetupUnavailable));
            }
            Some(SpeakerSetupDetails::Read(read)) => {
                ScrollArea::vertical()
                    .max_height(LIST_MAXIMUM_HEIGHT)
                    .show(ui, |ui| {
                        ui.add_enabled_ui(editable, |ui| {
                            setup_sections(ui, language, model, read, &mut actions);
                        });
                    });
            }
        }
        dialog_notice(ui, language, model.notice_text());
        ui.add_space(SECTION_GAP);
        ui.button(tr(language, Text::Close)).clicked()
    });
    SpeakerSetupResponse {
        closed: modal.inner || modal.should_close(),
        actions,
    }
}

fn setup_sections(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    read: &SpeakerSetupRead,
    actions: &mut Vec<Action>,
) {
    let layout = read.layout.as_ref();
    if dirac_warning(&model.state) {
        ui.label(tr(language, Text::DiracCalibrationWarning));
        ui.add_space(SECTION_GAP);
    }
    let setup = &model.state.speaker_setup;
    // A model that answers none of the setup queries (and no distances page) has nothing to show.
    let sections = speaker_sections(language, &model.state, read);
    let reported_nothing =
        *setup == SpeakerSetup::default() && layout.is_none() && sections.is_empty();
    if reported_nothing {
        ui.label(tr(language, Text::SpeakerSetupEmpty));
        return;
    }
    section_label(ui, tr(language, Text::SpeakerConfiguration));
    if !is_read(read, SpeakerSetupKind::Configuration) {
        not_read_label(ui, language);
    }
    if is_read(read, SpeakerSetupKind::Configuration) {
        for row in configuration_rows(setup) {
            value_row(ui, &row.label.text(language), &row.value.text(language));
        }
    }
    ui.add_space(SECTION_GAP);
    if layout.is_none() {
        ui.label(tr(language, Text::DistanceWithoutUnit));
    }
    let feet_shown_only = layout.is_some_and(|layout| !layout.unit.is_settable());
    if feet_shown_only {
        ui.label(tr(language, Text::DistanceFeetShownOnly));
    }
    for row in speaker_rows(setup, read) {
        let token = row.channel.token();
        ui.push_id(("speaker", token), |ui| {
            level_row(ui, language, model, &row, actions);
            distance_row(ui, language, model, layout, &row, actions);
        });
    }
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::Crossovers));
    let crossovers_read = is_read(read, SpeakerSetupKind::Crossovers);
    let offered = offered_crossover_hertz(model.capabilities.as_ref());
    let subwoofer_output = subwoofer_output(&model.state, read);
    for (group, setting) in setup.present_crossovers(layout, subwoofer_output) {
        let name = crossover_name(group).text(language);
        if !crossovers_read {
            not_read_row(ui, language, &name);
            continue;
        }
        // Setting Full Band was never tested on a receiver; the group is shown, not offered frequencies.
        let CrossoverSetting::Hertz(current) = setting else {
            value_row(ui, &name, tr(language, Text::FullBand));
            continue;
        };
        let pending = model.pending().is_pending(ControlId::Crossover(group));
        let chosen = combo_row(ui, &name, group.token(), hertz(current), pending, |ui| {
            hertz_choices(ui, current, offered)
        });
        if let Some(hertz) = chosen {
            actions.push(Action::Crossover { group, hertz });
        }
    }
    ui.add_space(SECTION_GAP);
    for section in &sections {
        section_label(ui, tr(language, section.title));
        for row in &section.rows {
            section_row(ui, language, row);
        }
        ui.add_space(SECTION_GAP);
    }
    if !is_read(read, SpeakerSetupKind::TactileTransducer) {
        section_label(ui, tr(language, Text::TactileTransducer));
        not_read_row(ui, language, tr(language, Text::TactileTransducer));
        return;
    }
    tactile_transducer(ui, language, model, actions);
}

fn section_row(ui: &mut Ui, language: Language, row: &SectionRow) {
    match &row.value {
        SectionValue::NotRead => not_read_row(ui, language, &row.label),
        SectionValue::Text(text) => {
            let marked = [(
                RowLabel::from(&row.label),
                text.as_str(),
                row.no_effect.is_some(),
            )];
            for response in value_rows_marked(ui, &marked) {
                if let Some(reason) = row.no_effect {
                    response.on_hover_text(tr(language, reason));
                }
            }
        }
        SectionValue::Bands(bands) => {
            value_row(ui, &row.label, "dB");
            equalizer_bands(ui, bands);
        }
    }
}

/// The bands under their frequencies, over the whole width of the window.
fn equalizer_bands(ui: &mut Ui, bands: &[String; EQUALIZER_BANDS.len()]) {
    let dim = Tokens::get(ui.ctx()).text_dim;
    ui.columns(EQUALIZER_BANDS.len(), |columns| {
        for ((column, frequency), decibels) in columns.iter_mut().zip(EQUALIZER_BANDS).zip(bands) {
            column.label(RichText::new(frequency).small().color(dim));
            column.label(RichText::new(decibels).monospace());
        }
    });
}

fn not_read_label(ui: &mut Ui, language: Language) {
    ui.add_enabled(false, Label::new(tr(language, Text::SetupNotRead)));
}

/// A value of a list the read did not answer: greyed "not read", nothing to change.
fn not_read_row(ui: &mut Ui, language: Language, label: &str) {
    ui.add_enabled_ui(false, |ui| {
        value_row(ui, label, tr(language, Text::SetupNotRead));
    });
}

fn level_row(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    row: &SpeakerRow,
    actions: &mut Vec<Action>,
) {
    let channel = row.channel;
    let label = format!("{} {}", channel.token(), tr(language, Text::SpeakerLevel));
    if !row.level_read {
        not_read_stepper(ui, language, &label);
        return;
    }
    let current = row.level.map(ChannelLevel::decibels);
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |value| decibels(language, value),
    );
    let neighbours = steps::level(current);
    let pending = model.pending().is_pending(ControlId::SpeakerLevel(channel));
    let can_step = StepperLimits::from(&neighbours);
    let step = limited_stepper_row(ui, &label, &value_text, pending, can_step);
    if let Some(decibels) = neighbours.chosen(step.up, step.down) {
        actions.push(Action::SpeakerLevel { channel, decibels });
    }
}

/// A stepper of a list the read did not answer: greyed "not read", both directions disabled.
fn not_read_stepper(ui: &mut Ui, language: Language, label: &str) {
    let neither = StepperLimits {
        down: false,
        up: false,
    };
    ui.add_enabled_ui(false, |ui| {
        let marker = tr(language, Text::SetupNotRead);
        limited_stepper_row(ui, label, marker, false, neither)
    });
}

/// Without the distances page there is no unit: the raw value is shown only. A unit that is not
/// settable is shown only as well.
fn distance_row(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    layout: Option<&SpeakerLayout>,
    row: &SpeakerRow,
    actions: &mut Vec<Action>,
) {
    let channel = row.channel;
    let raw = row.distance_raw;
    let label = format!(
        "{} {}",
        channel.token(),
        tr(language, Text::SpeakerDistance)
    );
    if !row.distance_read {
        match layout {
            Some(_) => not_read_stepper(ui, language, &label),
            None => not_read_row(ui, language, &label),
        }
        return;
    }
    let value_text = raw.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |raw| distance_text(language, raw, layout.map(|layout| layout.unit)),
    );
    let Some(layout) = layout.filter(|layout| layout.unit.is_settable()) else {
        value_row(ui, &label, &value_text);
        return;
    };
    let next = |up: bool| distance_step(raw?, layout, up);
    let can_step = StepperLimits {
        down: next(false).is_some(),
        up: next(true).is_some(),
    };
    let pending = model
        .pending()
        .is_pending(ControlId::SpeakerDistance(channel));
    let step = limited_stepper_row(ui, &label, &value_text, pending, can_step);
    let requested = step.up || step.down;
    if !requested {
        return;
    }
    if let Some(raw) = next(step.up) {
        actions.push(Action::SpeakerDistance { channel, raw });
    }
}

/// Without a reported state there is nothing to switch from.
fn tactile_switch(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    on: Option<bool>,
    actions: &mut Vec<Action>,
) {
    let label = tr(language, Text::TactileTransducer);
    let Some(on) = on else {
        value_row(ui, label, UNKNOWN_VALUE);
        return;
    };
    let pending = model.pending().is_pending(ControlId::TactileTransducer);
    if let Some(on) = toggle_row(ui, label, on, pending) {
        actions.push(Action::TactileTransducer(on));
    }
}

fn tactile_transducer(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let tactile = model.state.speaker_setup.tactile_transducer;
    section_label(ui, tr(language, Text::TactileTransducer));
    tactile_switch(ui, language, model, tactile.on, actions);
    let value_text = tactile.level.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let neighbours = steps::tactile_level(tactile.level);
    let can_step = StepperLimits::from(&neighbours);
    let pending = model
        .pending()
        .is_pending(ControlId::TactileTransducerLevel);
    let label = tr(language, Text::SpeakerLevel);
    let step = limited_stepper_row(ui, label, &value_text, pending, can_step);
    if let Some(level) = neighbours.chosen(step.up, step.down) {
        actions.push(Action::TactileTransducerLevel(level));
    }
    let Some(low_pass) = tactile.low_pass else {
        value_row(ui, tr(language, Text::LowPass), UNKNOWN_VALUE);
        return;
    };
    let pending = model
        .pending()
        .is_pending(ControlId::TactileTransducerLowPass);
    let chosen = combo_row(
        ui,
        tr(language, Text::LowPass),
        "tactile-low-pass",
        hertz(low_pass),
        pending,
        |ui| {
            hertz_choices(
                ui,
                low_pass,
                offered_crossover_hertz(model.capabilities.as_ref()),
            )
        },
    );
    if let Some(hertz) = chosen {
        actions.push(Action::TactileTransducerLowPass(hertz));
    }
}

fn hertz(value: u16) -> String {
    format!("{value} Hz")
}

fn hertz_choices(ui: &mut Ui, current: u16, offered: &[u16]) -> Option<u16> {
    let mut chosen = None;
    for &choice in offered {
        let clicked = ui
            .selectable_label(choice == current, hertz(choice))
            .clicked();
        if clicked && choice != current {
            chosen = Some(choice);
        }
    }
    chosen
}
