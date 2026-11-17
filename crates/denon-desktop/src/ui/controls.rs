//! The zone cards: power, volume, mute, source, quick select and sleep timer; the zone 2 card
//! adds its tone, levels and output settings. The main zone card on the Listen tab ends with a
//! zone 2 line.

use denon_core::{
    KnownSource, MINIMUM_VOLUME_DECIBELS, SleepTimer, Source, Volume, Zone, ZoneState,
};
use eframe::egui::{Align, Button, Layout, RichText, Slider, SliderClamping, Ui};

use super::theme::Tokens;
use super::widgets::{
    StepperLimits, UNKNOWN_VALUE, card, combo_row, labelled_row, limited_stepper_row,
    pending_marker, section_label, status_chips, stepper, toggle_row,
};
use super::{ViewState, detail_rows};
use crate::model::action::{Action, ControlId};
use crate::model::dashboard::shows_zone2_controls;
use crate::model::device::DeviceModel;
use crate::model::names::{custom_zone_name, quick_select_label};
use crate::model::zone2_settings::{zone2_setting_rows, zone2_steppers};
use crate::text::{Language, Text, decibels, tr};

/// Sleep timer choices besides "off".
const SLEEP_CHOICES_MINUTES: [u16; 4] = [30, 60, 90, 120];

/// The main zone card with the zone 2 line at its end.
pub fn main_zone(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    zone_card(ui, model, view, Zone::Main, actions, zone2_line);
}

pub fn zone2(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    zone_card(ui, model, view, Zone::Zone2, actions, |_, _, _, _| {});
}

/// Zone 2 at a glance: its switch, and while it plays its source and volume.
fn zone2_line(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    if !model.zone_available(Zone::Zone2) {
        return;
    }
    let language = view.language;
    ui.separator();
    let state = &model.state.zone2;
    let pending = model
        .pending()
        .is_pending(ControlId::ZonePower(Zone::Zone2));
    let heading = zone_heading(model, view, Zone::Zone2);
    let on = state.power.unwrap_or(false);
    if let Some(on) = toggle_row(ui, &heading, on, pending) {
        actions.push(Action::ZonePower {
            zone: Zone::Zone2,
            on,
        });
    }
    if state.power != Some(true) {
        return;
    }
    let source = zone2_source_name(model, language);
    let volume = state.volume.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |volume| decibels(language, volume.decibels()),
    );
    status_chips(
        ui,
        &[
            (tr(language, Text::Source), source.as_str()),
            (tr(language, Text::Volume), volume.as_str()),
        ],
    );
}

/// The zone's name, with the receiver's own name in front when shown.
fn zone_heading(model: &DeviceModel, view: &ViewState, zone: Zone) -> String {
    let label = tr(view.language, zone_title(zone));
    match custom_zone_name(model, zone, view.receiver_names) {
        Some(name) => format!("{name} ({label})"),
        None => label.to_owned(),
    }
}

fn zone_title(zone: Zone) -> Text {
    match zone {
        Zone::Main => Text::MainZone,
        Zone::Zone2 => Text::Zone2,
    }
}

fn zone_state(model: &DeviceModel, zone: Zone) -> &ZoneState {
    match zone {
        Zone::Main => &model.state.main,
        Zone::Zone2 => &model.state.zone2,
    }
}

fn zone_card(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    actions: &mut Vec<Action>,
    footer: fn(&mut Ui, &DeviceModel, &ViewState, &mut Vec<Action>),
) {
    let language = view.language;
    let pending = |control| model.pending().is_pending(control);
    let state = zone_state(model, zone);
    ui.push_id((model.name.as_str(), format!("{zone:?}")), |ui| {
        let title = zone_heading(model, view, zone);
        card(ui, &title, |ui| {
            let power = state.power.unwrap_or(false);
            let power_pending = pending(ControlId::ZonePower(zone));
            if let Some(on) = toggle_row(ui, tr(language, Text::Power), power, power_pending) {
                actions.push(Action::ZonePower { zone, on });
            }
            let zone_off = model.zone_is_on(zone) == Some(false);
            if zone_off {
                ui.label(tr(language, Text::ZoneIsOff));
            }
            let hides_zone_controls = zone == Zone::Zone2 && !shows_zone2_controls(model);
            if hides_zone_controls {
                zone2_setting_controls(ui, model, language, actions);
                return;
            }
            ui.add_enabled_ui(!zone_off, |ui| {
                volume_rows(ui, model, view, zone, actions);
                let muted = state.muted.unwrap_or(false);
                let mute_pending = pending(ControlId::Mute(zone));
                if let Some(muted) = toggle_row(ui, tr(language, Text::Mute), muted, mute_pending) {
                    actions.push(Action::Mute { zone, muted });
                }
                if zone == Zone::Main {
                    source_row(ui, model, language, actions);
                } else {
                    zone2_source_row(ui, model, language, actions);
                }
                quick_select_row(ui, model, view, zone, actions);
                sleep_row(ui, model, language, zone, actions);
            });
            if zone == Zone::Zone2 {
                zone2_setting_controls(ui, model, language, actions);
            }
            footer(ui, model, view, actions);
        });
    });
}

/// Outside the zone's enabled block: the receiver sets these while zone 2 is off (probe
/// 2026-10-25).
fn zone2_setting_controls(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let settings = &model.state.zone2_settings;
    // Like the device detail rows: a model that never answers shows no empty steppers.
    for stepper in zone2_steppers(settings) {
        let Some(level) = stepper.decibels else {
            continue;
        };
        let value_text = decibels(language, f32::from(level));
        let can_step = StepperLimits {
            down: stepper.can_step_down,
            up: stepper.can_step_up,
        };
        let pending = model.pending().is_pending(stepper.target.control());
        let label = tr(language, stepper.label);
        let step = ui
            .push_id(("zone2-setting", label), |ui| {
                limited_stepper_row(ui, label, &value_text, pending, can_step)
            })
            .inner;
        let requested = step.up || step.down;
        if !requested {
            continue;
        }
        if let Some(action) = stepper.step(step.up) {
            actions.push(action);
        }
    }
    let rows = zone2_setting_rows(settings);
    detail_rows::show(ui, model, language, &rows, actions);
}

/// The slider is never disabled while a volume is pending: the model paces a drag itself.
fn volume_rows(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let language = view.language;
    let tokens = Tokens::get(ui.ctx());
    let current = zone_state(model, zone).volume.map(Volume::decibels);
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, level),
    );
    let step_pending = model.pending().is_pending(ControlId::Volume(zone));
    let enabled = ui.is_enabled() && !step_pending;
    let (label, step) = ui
        .horizontal(|ui| {
            let label = ui.label(RichText::new(tr(language, Text::Volume)).color(tokens.text_dim));
            let step = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if step_pending {
                        pending_marker(ui);
                    }
                    stepper(ui, &value_text, enabled)
                })
                .inner;
            (label, step)
        })
        .inner;
    if step.down {
        actions.push(Action::StepVolume { zone, up: false });
    }
    if step.up {
        actions.push(Action::StepVolume { zone, up: true });
    }

    let ceiling = model.volume_ceiling(zone, view.loud);
    let mut value = current.unwrap_or(MINIMUM_VOLUME_DECIBELS);
    // `Edits` reports a receiver volume above the ceiling as it is; `Always` would report the
    // ceiling instead of the receiver's real value.
    let slider = Slider::new(&mut value, MINIMUM_VOLUME_DECIBELS..=ceiling)
        .step_by(f64::from(zone.volume_step_decibels()))
        .clamping(SliderClamping::Edits)
        .show_value(false);
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add_enabled(current.is_some(), slider)
        })
        .inner
        .labelled_by(label.id);
    if response.changed() {
        actions.push(Action::SetVolume {
            zone,
            decibels: value,
        });
    }
}

fn source_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let sources = model.sources_in_use();
    let hidden = model.hidden_sources();
    let current = model.state.main.source.as_ref().map(ToString::to_string);
    let current_name = current.as_deref().map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |token| model.source_name(token),
    );
    let pending = model.pending().is_pending(ControlId::Source);
    let chosen = combo_row(
        ui,
        tr(language, Text::Source),
        "source",
        &current_name,
        pending,
        |ui| {
            let mut chosen = None;
            for (token, name) in &sources {
                let selected = current.as_deref() == Some(token.as_str());
                if ui.selectable_label(selected, name).clicked() {
                    chosen = Some(token.clone());
                }
            }
            if !hidden.is_empty() {
                section_label(ui, tr(language, Text::HiddenSources));
            }
            for (token, name) in &hidden {
                let selected = current.as_deref() == Some(token.as_str());
                if ui.selectable_label(selected, name).clicked() {
                    chosen = Some(token.clone());
                }
            }
            chosen
        },
    );
    if let Some(token) = chosen {
        actions.push(Action::Source(token));
    }
}

/// Only reachable while zone 2 is on (the card disables it otherwise): with zone 2 off, a
/// source command switches zone 2 on.
fn zone2_source_name(model: &DeviceModel, language: Language) -> String {
    let follow_main = Source::Known(KnownSource::FollowMainZone).to_string();
    match model.state.zone2.source.as_ref().map(ToString::to_string) {
        None => UNKNOWN_VALUE.to_owned(),
        Some(token) if token == follow_main => tr(language, Text::FollowMainZone).to_owned(),
        Some(token) => model.source_name(&token),
    }
}

fn zone2_source_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let follow_main = Source::Known(KnownSource::FollowMainZone).to_string();
    let follow_main_name = tr(language, Text::FollowMainZone).to_owned();
    let mut choices = vec![(follow_main.clone(), follow_main_name)];
    choices.extend(model.zone2_sources());
    let current = model.state.zone2.source.as_ref().map(ToString::to_string);
    let current_name = zone2_source_name(model, language);
    let pending = model.pending().is_pending(ControlId::Zone2Source);
    let chosen = combo_row(
        ui,
        tr(language, Text::Source),
        "zone2-source",
        &current_name,
        pending,
        |ui| {
            let mut chosen = None;
            for (token, name) in &choices {
                let selected = current.as_deref() == Some(token.as_str());
                if ui.selectable_label(selected, name).clicked() {
                    chosen = Some(token.clone());
                }
            }
            chosen
        },
    );
    if let Some(token) = chosen {
        actions.push(Action::Zone2Source(token));
    }
}

fn quick_select_row(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let language = view.language;
    let control = match zone {
        Zone::Main => ControlId::QuickSelect,
        Zone::Zone2 => ControlId::Zone2QuickSelect,
    };
    let pending = model.pending().is_pending(control);
    let current = zone_state(model, zone).quick_select;
    let enabled = ui.is_enabled() && !pending;
    labelled_row(ui, tr(language, Text::QuickSelect), |ui| {
        if pending {
            pending_marker(ui);
        }
        // The row lays out right to left, so the last slot goes first.
        for slot in model.quick_select_slots().rev() {
            let label = quick_select_label(model, zone, slot, view.receiver_names);
            let text = label
                .custom_name
                .map_or_else(|| slot.to_string(), str::to_owned);
            let button = Button::selectable(current == Some(slot), text);
            let mut response = ui.add_enabled(enabled, button);
            if let Some(details) = &label.details {
                response = response.on_hover_text(details);
            }
            if response.clicked() {
                let action = match zone {
                    Zone::Main => Action::QuickSelect(slot),
                    Zone::Zone2 => Action::Zone2QuickSelect(slot),
                };
                actions.push(action);
            }
        }
    });
}

fn sleep_text(language: Language, sleep: Option<SleepTimer>) -> String {
    match sleep {
        None => UNKNOWN_VALUE.to_owned(),
        Some(SleepTimer::Off) => tr(language, Text::SleepOff).to_owned(),
        Some(SleepTimer::Minutes(minutes)) => minutes_text(language, minutes),
    }
}

fn minutes_text(language: Language, minutes: u16) -> String {
    format!("{minutes} {}", tr(language, Text::Minutes))
}

fn sleep_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let current = zone_state(model, zone).sleep;
    let pending = model.pending().is_pending(ControlId::Sleep(zone));
    let chosen = combo_row(
        ui,
        tr(language, Text::SleepTimer),
        "sleep",
        &sleep_text(language, current),
        pending,
        |ui| {
            let off = ui.selectable_label(
                current == Some(SleepTimer::Off),
                tr(language, Text::SleepOff),
            );
            let mut chosen = off.clicked().then_some(None);
            for minutes in SLEEP_CHOICES_MINUTES {
                let selected = current == Some(SleepTimer::Minutes(minutes));
                let choice = ui.selectable_label(selected, minutes_text(language, minutes));
                if choice.clicked() {
                    chosen = Some(Some(minutes));
                }
            }
            chosen
        },
    );
    if let Some(minutes) = chosen {
        actions.push(Action::Sleep { zone, minutes });
    }
}
