//! The body below the header for one device: why it cannot be controlled, the last notice, the
//! tab row and the chosen tab (everyday controls first, the rest on tabs).

use denon_core::ConnectionState;
use eframe::egui::{Align, Layout, ScrollArea, Ui, vec2};

use super::ViewState;
use super::customise::{Edit, HIDDEN_OPACITY};
use super::items::draw_section;
use super::widgets::{CARD_GAP, notice_line, tab};
use crate::model::action::Action;
use crate::model::customisation::{can_hide_tab, visible_layout};
use crate::model::dashboard::{DashboardTab, shown_tab};
use crate::model::device::DeviceModel;
use crate::model::layout::{CustomKey, Section, SectionId, TabLayout, dashboard_layout};
use crate::text::{Text, tr};

/// Below this width the Listen tab's two columns are stacked.
pub const STACK_BELOW_WIDTH: f32 = 900.0;
/// The single-column tabs stop growing here: rows wider than this are hard to follow.
const READABLE_WIDTH: f32 = 760.0;
/// The Listen tab's columns: controls left, now playing right.
const LISTEN_LEFT_SHARE: f32 = 1.0;
const LISTEN_RIGHT_SHARE: f32 = 1.0;

/// Draws the tab row and the shown tab; returns the tab the user picked, if any.
pub fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    actions: &mut Vec<Action>,
) -> Option<DashboardTab> {
    if let Some(reason) = unavailable_reason(model.connection) {
        notice_line(ui, tr(view.language, reason));
    }
    if let Some(notice) = model.notice() {
        notice_line(ui, tr(view.language, notice.text()));
    }
    let full = dashboard_layout(model);
    let layout = if edit.editing {
        full.clone()
    } else {
        visible_layout(full.clone(), edit.customisation)
    };
    let shown = shown_tab(view.tab, &layout);
    let picked = tab_row(ui, view, edit, &full, &layout, shown);
    ui.add_space(CARD_GAP);
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // Disabled controls are drawn dimmed: stale or missing values look stale.
            ui.add_enabled_ui(model.can_control(), |ui| {
                ui.push_id((model.name.as_str(), shown), |ui| {
                    let Some(tab_layout) = layout.iter().find(|tab| tab.tab == shown) else {
                        return;
                    };
                    tab_content(ui, model, view, edit, tab_layout, actions);
                });
            });
        });
    picked
}

/// In edit mode a hidden tab is faint and each tab has its checkbox.
fn tab_row(
    ui: &mut Ui,
    view: &ViewState,
    edit: &mut Edit,
    full: &[TabLayout],
    layout: &[TabLayout],
    shown: DashboardTab,
) -> Option<DashboardTab> {
    ui.horizontal(|ui| {
        let mut picked = None;
        for candidate in layout.iter().map(|tab| tab.tab) {
            let key = CustomKey::Tab(candidate);
            let can_hide = can_hide_tab(full, edit.customisation, candidate);
            let hidden = edit.is_hidden(&key);
            let label = tr(view.language, candidate.title());
            let response = ui
                .scope(|ui| {
                    if hidden {
                        ui.multiply_opacity(HIDDEN_OPACITY);
                    }
                    tab(ui, label, candidate == shown)
                })
                .inner;
            if response.clicked() {
                picked = Some(candidate);
            }
            edit.context_menu(&response, &key, can_hide);
            if edit.editing {
                edit.show_checkbox(ui, &key, can_hide);
            }
        }
        picked
    })
    .inner
}

/// One column at a readable width; two columns side by side, stacked when narrow. Sections that
/// span the columns (the signal line) come first.
fn tab_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    actions: &mut Vec<Action>,
) {
    let (spanning, columns) = split_spanning(&tab_layout.columns);
    for section in &spanning {
        draw_section(ui, model, view, edit, section, actions);
    }
    let [single] = columns.as_slice() else {
        return columns_side_by_side(ui, model, view, edit, &columns, actions);
    };
    let width = ui.available_width().min(READABLE_WIDTH);
    ui.allocate_ui_with_layout(
        vec2(width, ui.available_height()),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(width);
            draw_column(ui, model, view, edit, single, actions);
        },
    );
}

fn split_spanning(columns: &[Vec<Section>]) -> (Vec<Section>, Vec<Vec<Section>>) {
    let spans = |section: &Section| section.id == SectionId::SignalLine;
    let spanning = columns
        .iter()
        .flatten()
        .filter(|section| spans(section))
        .cloned()
        .collect();
    let rest = columns
        .iter()
        .map(|column| {
            column
                .iter()
                .filter(|section| !spans(section))
                .cloned()
                .collect()
        })
        .collect();
    (spanning, rest)
}

/// Cards one below the other with a gap; a single card needs none.
fn draw_column(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    sections: &[Section],
    actions: &mut Vec<Action>,
) {
    let several = sections.len() > 1;
    for section in sections {
        draw_section(ui, model, view, edit, section, actions);
        if several {
            ui.add_space(CARD_GAP);
        }
    }
}

/// The Listen tab: controls beside what plays (stacked when narrow).
fn columns_side_by_side(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    columns: &[Vec<Section>],
    actions: &mut Vec<Action>,
) {
    let [left, right] = columns else {
        for sections in columns {
            draw_column(ui, model, view, edit, sections, actions);
        }
        return;
    };
    if ui.available_width() < STACK_BELOW_WIDTH {
        draw_column(ui, model, view, edit, left, actions);
        draw_column(ui, model, view, edit, right, actions);
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let unit = (ui.available_width() - gap) / (LISTEN_LEFT_SHARE + LISTEN_RIGHT_SHARE);
    ui.horizontal_top(|ui| {
        column(ui, unit * LISTEN_LEFT_SHARE, |ui| {
            draw_column(ui, model, view, edit, left, actions);
        });
        column(ui, unit * LISTEN_RIGHT_SHARE, |ui| {
            draw_column(ui, model, view, edit, right, actions);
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
