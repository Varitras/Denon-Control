//! The device menu's "Speaker setup": configuration, level and distance per present speaker,
//! crossovers and the tactile transducer, read on demand and set over Telnet. Shows the model
//! and reports actions; the rows come from `model::speaker_setup`.

use denon_core::{
    CROSSOVER_HERTZ, ChannelLevel, CrossoverSetting, KnownChannel, LEVEL_LIMIT_DECIBELS,
    SpeakerLayout, SpeakerSetup, TACTILE_LEVEL_DECIBELS,
};
use eframe::egui::{Context, Id, Modal, ScrollArea, Ui};

use super::widgets::{
    StepperLimits, UNKNOWN_VALUE, combo_row, dialog_notice, limited_stepper_row, section_label,
    value_row,
};
use crate::model::action::{Action, CHANNEL_STEP_DECIBELS, ControlId};
use crate::model::device::{DeviceModel, SpeakerSetupDetails};
use crate::model::speaker_setup::{crossover_groups, dirac_warning, distance_step, speaker_rows};
use crate::text::{Language, Text, decibels, measure, tr};

const MODAL_ID: &str = "speaker-setup";
const MODAL_MINIMUM_WIDTH: f32 = 460.0;
/// Up to 34 speakers with two rows each do not fit the window; the list scrolls.
const LIST_MAXIMUM_HEIGHT: f32 = 520.0;
const SECTION_GAP: f32 = 12.0;
const TACTILE_STEP_DECIBELS: i8 = 1;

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
        match &model.speaker_setup_details {
            None | Some(SpeakerSetupDetails::Reading) => {
                ui.label(tr(language, Text::SpeakerSetupReading));
            }
            Some(SpeakerSetupDetails::Failed) => {
                ui.label(tr(language, Text::SpeakerSetupUnavailable));
            }
            Some(SpeakerSetupDetails::Read(layout)) => {
                ScrollArea::vertical()
                    .max_height(LIST_MAXIMUM_HEIGHT)
                    .show(ui, |ui| {
                        setup_sections(ui, language, model, layout.as_ref(), &mut actions);
                    });
            }
        }
        dialog_notice(ui, language, model.notice());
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
    layout: Option<&SpeakerLayout>,
    actions: &mut Vec<Action>,
) {
    if dirac_warning(&model.state) {
        ui.label(tr(language, Text::DiracCalibrationWarning));
        ui.add_space(SECTION_GAP);
    }
    let setup = &model.state.speaker_setup;
    // A model that answers none of the setup queries (and no distances page) has nothing to show.
    let reported_nothing = *setup == SpeakerSetup::default() && layout.is_none();
    if reported_nothing {
        ui.label(tr(language, Text::SpeakerSetupEmpty));
        return;
    }
    section_label(ui, tr(language, Text::SpeakerConfiguration));
    for (name, value) in &setup.configuration {
        value_row(ui, name, value);
    }
    ui.add_space(SECTION_GAP);
    if layout.is_none() {
        ui.label(tr(language, Text::DistanceWithoutUnit));
    }
    for row in speaker_rows(setup, layout) {
        let token = row.channel.token();
        ui.push_id(("speaker", token), |ui| {
            level_row(ui, language, model, row.channel, row.level, actions);
            distance_row(
                ui,
                language,
                model,
                layout,
                row.channel,
                row.distance_raw,
                actions,
            );
        });
    }
    ui.add_space(SECTION_GAP);
    section_label(ui, tr(language, Text::Crossovers));
    for (group, setting) in crossover_groups(setup, layout) {
        // Full Band was never set in a probe; the group is shown, not offered frequencies.
        let CrossoverSetting::Hertz(current) = setting else {
            value_row(ui, group.token(), tr(language, Text::FullBand));
            continue;
        };
        let pending = model.pending().is_pending(ControlId::Crossover(group));
        let chosen = combo_row(
            ui,
            group.token(),
            group.token(),
            &hertz(current),
            pending,
            |ui| hertz_choices(ui, current),
        );
        if let Some(hertz) = chosen {
            actions.push(Action::Crossover { group, hertz });
        }
    }
    ui.add_space(SECTION_GAP);
    tactile_transducer(ui, language, model, actions);
}

fn level_row(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    channel: KnownChannel,
    level: Option<ChannelLevel>,
    actions: &mut Vec<Action>,
) {
    let label = format!("{} {}", channel.token(), tr(language, Text::SpeakerLevel));
    let current = level.map(|level| level.decibels());
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |value| decibels(language, value),
    );
    let can_step = StepperLimits {
        down: current.is_some_and(|value| value - CHANNEL_STEP_DECIBELS >= -LEVEL_LIMIT_DECIBELS),
        up: current.is_some_and(|value| value + CHANNEL_STEP_DECIBELS <= LEVEL_LIMIT_DECIBELS),
    };
    let pending = model.pending().is_pending(ControlId::SpeakerLevel(channel));
    let step = limited_stepper_row(ui, &label, &value_text, pending, can_step);
    let Some(current) = current else {
        return;
    };
    let requested = step.up || step.down;
    if !requested {
        return;
    }
    let change = if step.up {
        CHANNEL_STEP_DECIBELS
    } else {
        -CHANNEL_STEP_DECIBELS
    };
    actions.push(Action::SpeakerLevel {
        channel,
        decibels: current + change,
    });
}

/// Without the distances page there is no unit: the raw value is shown only.
fn distance_row(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    layout: Option<&SpeakerLayout>,
    channel: KnownChannel,
    raw: Option<u16>,
    actions: &mut Vec<Action>,
) {
    let label = format!(
        "{} {}",
        channel.token(),
        tr(language, Text::SpeakerDistance)
    );
    let Some(layout) = layout else {
        let value = raw.map_or_else(|| UNKNOWN_VALUE.to_owned(), |raw| raw.to_string());
        value_row(ui, &label, &value);
        return;
    };
    let value_text = raw.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |raw| {
            let unit = layout.unit;
            measure(language, unit.value(raw), unit.decimals(), unit.symbol())
        },
    );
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

fn tactile_transducer(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    actions: &mut Vec<Action>,
) {
    let tactile = model.state.speaker_setup.tactile_transducer;
    section_label(ui, tr(language, Text::TactileTransducer));
    let switch = tactile.on.map_or(UNKNOWN_VALUE, |on| {
        tr(language, if on { Text::On } else { Text::Off })
    });
    value_row(ui, tr(language, Text::TactileTransducer), switch);
    let value_text = tactile.level.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let can_step = StepperLimits {
        down: tactile
            .level
            .is_some_and(|level| level > *TACTILE_LEVEL_DECIBELS.start()),
        up: tactile
            .level
            .is_some_and(|level| level < *TACTILE_LEVEL_DECIBELS.end()),
    };
    let pending = model
        .pending()
        .is_pending(ControlId::TactileTransducerLevel);
    let label = tr(language, Text::SpeakerLevel);
    let step = limited_stepper_row(ui, label, &value_text, pending, can_step);
    if let Some(level) = tactile.level {
        if step.up {
            actions.push(Action::TactileTransducerLevel(
                level + TACTILE_STEP_DECIBELS,
            ));
        }
        if step.down {
            actions.push(Action::TactileTransducerLevel(
                level - TACTILE_STEP_DECIBELS,
            ));
        }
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
        &hertz(low_pass),
        pending,
        |ui| hertz_choices(ui, low_pass),
    );
    if let Some(hertz) = chosen {
        actions.push(Action::TactileTransducerLowPass(hertz));
    }
}

fn hertz(value: u16) -> String {
    format!("{value} Hz")
}

fn hertz_choices(ui: &mut Ui, current: u16) -> Option<u16> {
    let mut chosen = None;
    for choice in CROSSOVER_HERTZ {
        let clicked = ui
            .selectable_label(choice == current, hertz(choice))
            .clicked();
        if clicked && choice != current {
            chosen = Some(choice);
        }
    }
    chosen
}
