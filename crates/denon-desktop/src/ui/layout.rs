//! The body below the header for one device: why it cannot be controlled, the last notice,
//! and the three columns side by side or stacked.

use denon_core::ConnectionState;
use eframe::egui::{Align, Layout, ScrollArea, Ui, vec2};

use super::widgets::{CARD_GAP, notice_line};
use super::{ViewState, controls, signal, sound};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::text::{Text, tr};

/// Below this width the columns are stacked.
pub const STACK_BELOW_WIDTH: f32 = 900.0;

type ColumnView = fn(&mut Ui, &DeviceModel, &ViewState, &mut Vec<Action>);

/// Controls · signal · sound and media, with their width shares and id scopes.
const COLUMNS: [(&str, f32, ColumnView); 3] = [
    ("controls", 1.0, controls::show),
    ("signal", 1.2, signal::show),
    ("sound", 1.0, sound::show),
];

pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    if let Some(reason) = unavailable_reason(model.connection) {
        notice_line(ui, tr(view.language, reason));
    }
    if let Some(notice) = model.notice() {
        notice_line(ui, tr(view.language, notice.text()));
    }
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Disabled controls are drawn dimmed: stale or missing values look stale.
            ui.add_enabled_ui(model.can_control(), |ui| {
                if ui.available_width() < STACK_BELOW_WIDTH {
                    stacked(ui, model, view, actions);
                } else {
                    side_by_side(ui, model, view, actions);
                }
            });
        });
}

fn unavailable_reason(connection: ConnectionState) -> Option<Text> {
    match connection {
        ConnectionState::Online => None,
        ConnectionState::Connecting => Some(Text::StatusConnecting),
        ConnectionState::Synchronising => Some(Text::SynchronisationRunning),
        ConnectionState::Disconnected | ConnectionState::Waiting { .. } => Some(Text::Reconnecting),
    }
}

fn stacked(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    for (index, (scope, _, column)) in COLUMNS.into_iter().enumerate() {
        if index > 0 {
            ui.add_space(CARD_GAP);
        }
        ui.push_id((model.name.as_str(), scope), |ui| {
            column(ui, model, view, actions);
        });
    }
}

fn side_by_side(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    let gaps = ui.spacing().item_spacing.x * (COLUMNS.len() - 1) as f32;
    let shares: f32 = COLUMNS.iter().map(|(_, share, _)| share).sum();
    let unit = (ui.available_width() - gaps) / shares;
    ui.horizontal_top(|ui| {
        for (scope, share, column) in COLUMNS {
            let width = unit * share;
            let size = vec2(width, ui.available_height());
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                ui.set_width(width);
                ui.push_id((model.name.as_str(), scope), |ui| {
                    column(ui, model, view, actions);
                });
            });
        }
    });
}
