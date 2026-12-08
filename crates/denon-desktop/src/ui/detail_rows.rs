//! Draws detail rows of the Signal, Device and zone 2 cards: a drop-down where the receiver takes
//! a set, the plain value otherwise; read-only Signal and Device rows are status chips instead.

use eframe::egui::Ui;

use super::widgets::{RowLabel, UNKNOWN_VALUE, choice_row, value_row};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::model::device_details::DetailRow;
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
        if let Some(action) = choice_row(ui, label, value, &row.choices, text, pending) {
            actions.push(action);
        }
    }
}
