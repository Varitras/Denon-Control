//! The body below the header for one device: why it cannot be controlled, the last notice, the
//! tab row and the chosen tab (everyday controls first, the rest on tabs).

use denon_core::ConnectionState;
use eframe::egui::{Align, Layout, RichText, ScrollArea, Ui, vec2};

use super::theme::Tokens;
use super::widgets::{CARD_GAP, notice_line, tab};
use super::{ViewState, controls, device_settings, signal, sound};
use crate::model::action::Action;
use crate::model::dashboard::{DashboardTab, shown_tab, signal_line, tabs_for};
use crate::model::device::DeviceModel;
use crate::text::{Text, tr};

/// Below this width the Listen tab's two columns are stacked.
pub const STACK_BELOW_WIDTH: f32 = 900.0;
/// The single-column tabs stop growing here: rows wider than this are hard to follow.
const READABLE_WIDTH: f32 = 760.0;
/// The Listen tab's columns: controls left, now playing right.
const LISTEN_LEFT_SHARE: f32 = 1.0;
const LISTEN_RIGHT_SHARE: f32 = 1.0;

type CardView = fn(&mut Ui, &DeviceModel, &ViewState, &mut Vec<Action>);

/// Draws the tab row and the shown tab; returns the tab the user picked, if any.
pub fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    actions: &mut Vec<Action>,
) -> Option<DashboardTab> {
    if let Some(reason) = unavailable_reason(model.connection) {
        notice_line(ui, tr(view.language, reason));
    }
    if let Some(notice) = model.notice() {
        notice_line(ui, tr(view.language, notice.text()));
    }
    let shown = shown_tab(view.tab, model);
    let picked = tab_row(ui, model, view, shown);
    ui.add_space(CARD_GAP);
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Disabled controls are drawn dimmed: stale or missing values look stale.
            ui.add_enabled_ui(model.can_control(), |ui| {
                ui.push_id((model.name.as_str(), shown), |ui| {
                    tab_content(ui, model, view, shown, actions);
                });
            });
        });
    picked
}

fn tab_row(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    shown: DashboardTab,
) -> Option<DashboardTab> {
    ui.horizontal(|ui| {
        let mut picked = None;
        for candidate in tabs_for(model) {
            let label = tr(view.language, candidate.title());
            if tab(ui, label, candidate == shown) {
                picked = Some(candidate);
            }
        }
        picked
    })
    .inner
}

fn tab_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    shown: DashboardTab,
    actions: &mut Vec<Action>,
) {
    let single: CardView = match shown {
        DashboardTab::Listen => return listen(ui, model, view, actions),
        DashboardTab::Sound => sound::show,
        DashboardTab::Signal => signal::show,
        DashboardTab::Zone2 => controls::zone2,
        DashboardTab::Device => device_settings::show,
    };
    let width = ui.available_width().min(READABLE_WIDTH);
    ui.allocate_ui_with_layout(
        vec2(width, ui.available_height()),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(width);
            single(ui, model, view, actions);
        },
    );
}

/// The signal line, then the controls beside what plays (stacked when narrow).
fn listen(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    if let Some(line) = signal_line(&model.state.signal) {
        let tokens = Tokens::get(ui.ctx());
        ui.label(RichText::new(line).monospace().color(tokens.text_dim));
        ui.add_space(CARD_GAP);
    }
    let left: [CardView; 2] = [controls::main_zone, sound::listening];
    if ui.available_width() < STACK_BELOW_WIDTH {
        for card in left {
            card(ui, model, view, actions);
            ui.add_space(CARD_GAP);
        }
        sound::now_playing(ui, model, view, actions);
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let unit = (ui.available_width() - gap) / (LISTEN_LEFT_SHARE + LISTEN_RIGHT_SHARE);
    ui.horizontal_top(|ui| {
        column(ui, unit * LISTEN_LEFT_SHARE, |ui| {
            for card in left {
                card(ui, model, view, actions);
                ui.add_space(CARD_GAP);
            }
        });
        column(ui, unit * LISTEN_RIGHT_SHARE, |ui| {
            sound::now_playing(ui, model, view, actions);
        });
    });
}

fn column(ui: &mut Ui, width: f32, add_contents: impl FnOnce(&mut Ui)) {
    let size = vec2(width, ui.available_height());
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        add_contents(ui);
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
