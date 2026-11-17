//! Draws the detail rows of the Signal, Device and zone 2 cards: a drop-down where the receiver
//! takes a set, the plain value otherwise.

use eframe::egui::Ui;

use super::widgets::{UNKNOWN_VALUE, choice_row, value_row};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::model::device_details::DetailRow;
use crate::text::{Language, Text, tr};

/// The rows without a control as status chips, label and value translated.
pub fn read_only_chips(
    language: Language,
    rows: &[DetailRow],
) -> Vec<(&'static str, &'static str)> {
    rows.iter()
        .filter(|row| row.control.is_none())
        .map(|row| {
            let value = row.value.map_or(UNKNOWN_VALUE, |value| tr(language, value));
            (tr(language, row.label), value)
        })
        .collect()
}

/// Draws the rows with a control; the others go to [`read_only_chips`].
pub fn show_settable(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    rows: &[DetailRow],
    actions: &mut Vec<Action>,
) {
    let settable: Vec<DetailRow> = rows
        .iter()
        .filter(|row| row.control.is_some())
        .cloned()
        .collect();
    show(ui, model, language, &settable, actions);
}

/// Draws `rows` and adds what the user picked to `actions`.
pub fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    rows: &[DetailRow],
    actions: &mut Vec<Action>,
) {
    for row in rows {
        let label = tr(language, row.label);
        let value = row.value.map_or(UNKNOWN_VALUE, |value| tr(language, value));
        let Some(control) = row.control else {
            value_row(ui, label, value);
            continue;
        };
        let pending = model.pending().is_pending(control);
        let text = |text: &Text| tr(language, *text).to_owned();
        if let Some(action) = choice_row(ui, label, value, &row.choices, text, pending) {
            actions.push(action);
        }
    }
}
