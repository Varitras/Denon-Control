//! Draws detail rows of the Signal, Device and zone 2 cards: a drop-down where the receiver takes
//! a set, the plain value otherwise; read-only Signal and Device rows are status chips instead.

use denon_core::SetupValueKind;
use eframe::egui::{Checkbox, PopupCloseBehavior, Ui};

use super::widgets::{RowLabel, UNKNOWN_VALUE, check_box, choice_row, combo_row_with, value_row};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::device_details::DetailRow;
use crate::model::setup_values::{
    label, setup_choices, token_name, trigger_rows, value_text, warning,
};
use crate::text::{Language, Text, tr};

/// Draws `rows` and adds what the user picked to `actions`.
pub fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    rows: &[DetailRow],
    actions: &mut Vec<Action>,
) {
    for row in rows {
        let label = RowLabel::of(language, row.label);
        let value = row.value.map_or(UNKNOWN_VALUE, |value| tr(language, value));
        let Some(control) = row.control else {
            value_row(ui, label, value);
            continue;
        };
        let pending = model.pending().is_pending(control);
        let text = |text: &Text| tr(language, *text).to_owned();
        let drawn = ui.scope(|ui| {
            ui.add_enabled_ui(row.needs.is_none(), |ui| {
                choice_row(ui, label, value, &row.choices, text, pending)
            })
            .inner
        });
        if let Some(needs) = row.needs {
            drawn.response.on_hover_text(tr(language, needs));
        }
        actions.extend(drawn.inner);
    }
}

/// Draws a setting of the receiver's setup menu that can be changed; the others are status chips.
pub fn setup_value(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    kind: SetupValueKind,
    actions: &mut Vec<Action>,
) {
    let choices = setup_choices(model, kind);
    let label = RowLabel::of(language, label(kind));
    let value = value_text(model, language, kind);
    let value = value.as_deref().unwrap_or(UNKNOWN_VALUE);
    let pending = model.pending().is_pending(ControlId::SetupValue(kind));
    let text = |token: &String| token_name(model, language, kind, token);
    let drawn = ui.scope(|ui| choice_row(ui, label, value, &choices, text, pending));
    actions.extend(drawn.inner);
    if let Some(warning) = warning(kind) {
        drawn.response.on_hover_text(tr(language, warning));
    }
}

/// Draws what switches the trigger output as a list of check boxes that stays open.
pub fn trigger(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let kind = SetupValueKind::TriggerAssignments;
    let label = RowLabel::of(language, label(kind));
    let value = value_text(model, language, kind);
    let value = value.as_deref().unwrap_or(UNKNOWN_VALUE);
    let close = PopupCloseBehavior::CloseOnClickOutside;
    let drawn = ui.scope(|ui| {
        combo_row_with(ui, label, label.text, value, false, close, |ui| {
            let mut switched = None;
            for row in trigger_rows(model, language) {
                let is_pending = |entry| model.pending().is_pending(ControlId::TriggerEntry(entry));
                let is_settable = row.entry.is_some_and(|entry| !is_pending(entry));
                let mut is_on = row.is_on;
                let clicked = ui
                    .add_enabled_ui(is_settable, |ui| {
                        check_box(ui, Checkbox::new(&mut is_on, row.name)).changed()
                    })
                    .inner;
                let entry = row.entry.filter(|_| clicked);
                switched = entry
                    .map(|entry| Action::SetTriggerEntry { entry, is_on })
                    .or(switched);
            }
            switched
        })
    });
    actions.extend(drawn.inner);
    if let Some(warning) = warning(kind) {
        drawn.response.on_hover_text(tr(language, warning));
    }
}
