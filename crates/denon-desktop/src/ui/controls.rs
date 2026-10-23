//! Column 1: one card per zone with power, volume, mute, source, quick select and sleep timer.

use denon_core::{SleepTimer, Volume, Zone, ZoneState};
use eframe::egui::{Align, Button, Layout, RichText, Slider, SliderClamping, Ui};

use super::ViewState;
use super::theme::Tokens;
use super::widgets::{
    CARD_GAP, UNKNOWN_VALUE, card, combo_row, labelled_row, pending_marker, stepper, toggle_row,
    value_row,
};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, decibels, tr};

/// Bottom of the volume slider; the receiver's scale starts here.
const VOLUME_MINIMUM_DECIBELS: f32 = -80.0;
/// Sleep timer choices besides "off".
const SLEEP_CHOICES_MINUTES: [u16; 4] = [30, 60, 90, 120];
const QUICK_SELECT_SLOTS: u8 = 5;

pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    zone_card(ui, model, view, Zone::Main, actions);
    if model.zone_available(Zone::Zone2) {
        ui.add_space(CARD_GAP);
        zone_card(ui, model, view, Zone::Zone2, actions);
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
) {
    let language = view.language;
    let pending = |control| model.pending().is_pending(control);
    let state = zone_state(model, zone);
    ui.push_id((model.name.as_str(), format!("{zone:?}")), |ui| {
        card(ui, tr(language, zone_title(zone)), |ui| {
            let power = state.power.unwrap_or(false);
            let power_pending = pending(ControlId::ZonePower(zone));
            if let Some(on) = toggle_row(ui, tr(language, Text::Power), power, power_pending) {
                actions.push(Action::ZonePower { zone, on });
            }
            let zone_off = model.zone_is_on(zone) == Some(false);
            if zone_off {
                ui.label(tr(language, Text::ZoneIsOff));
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
                    quick_select_row(ui, model, language, actions);
                } else {
                    zone2_selection_rows(ui, model, language);
                }
                sleep_row(ui, model, language, zone, actions);
            });
        });
    });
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
    let mut value = current.unwrap_or(VOLUME_MINIMUM_DECIBELS);
    // `Edits` reports a receiver volume above the ceiling as it is; `Always` would report the
    // ceiling instead of the receiver's real value.
    let slider = Slider::new(&mut value, VOLUME_MINIMUM_DECIBELS..=ceiling)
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
            chosen
        },
    );
    if let Some(token) = chosen {
        actions.push(Action::Source(token));
    }
}

/// Zone 2's source and quick select are shown only: the core cannot select a zone 2 source,
/// and quick select recalls act on the main zone.
fn zone2_selection_rows(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let zone2 = &model.state.zone2;
    let source = zone2.source.as_ref().map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |source| model.source_name(&source.to_string()),
    );
    value_row(ui, tr(language, Text::Source), &source);
    let quick_select = zone2
        .quick_select
        .map_or_else(|| UNKNOWN_VALUE.to_owned(), |slot| slot.to_string());
    value_row(ui, tr(language, Text::QuickSelect), &quick_select);
}

fn quick_select_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let pending = model.pending().is_pending(ControlId::QuickSelect);
    let current = model.state.main.quick_select;
    let enabled = ui.is_enabled() && !pending;
    labelled_row(ui, tr(language, Text::QuickSelect), |ui| {
        if pending {
            pending_marker(ui);
        }
        // The row lays out right to left, so the last slot goes first.
        for slot in (1..=QUICK_SELECT_SLOTS).rev() {
            let button = Button::selectable(current == Some(slot), slot.to_string());
            if ui.add_enabled(enabled, button).clicked() {
                actions.push(Action::QuickSelect(slot));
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
