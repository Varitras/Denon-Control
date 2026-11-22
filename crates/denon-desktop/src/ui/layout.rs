//! The body below the header for one device: why it cannot be controlled, the last notice, the
//! tab row and the chosen tab (everyday controls first, the rest on tabs).

use denon_core::ConnectionState;
use eframe::egui::{Align, Layout, ScrollArea, Sense, Ui, vec2};

use super::ViewState;
use super::customise::{Edit, HIDDEN_OPACITY};
use super::items::draw_section;
use super::widgets::{card_gap, notice_line, tab};
use crate::model::action::Action;
use crate::model::customisation::shown_layout;
use crate::model::dashboard::{DashboardTab, shown_tab};
use crate::model::device::DeviceModel;
use crate::model::layout::{CustomKey, Section, TabLayout, dashboard_layout, spans_columns};
use crate::text::{Text, tr};

/// Below this width the Listen tab's two columns are stacked.
pub const STACK_BELOW_WIDTH: f32 = 900.0;
/// The single-column tabs stop growing here: rows wider than this are hard to follow.
const READABLE_WIDTH: f32 = 760.0;
/// The Listen tab's columns: controls left, now playing right.
const LISTEN_LEFT_SHARE: f32 = 1.0;
const LISTEN_RIGHT_SHARE: f32 = 1.0;

/// Draws the tab row and the shown tab; returns the tab the user picked, if any.
pub fn show<'a>(
    ui: &mut Ui,
    model: &'a DeviceModel,
    view: &ViewState,
    edit: &mut Edit<'a>,
    actions: &mut Vec<Action>,
) -> Option<DashboardTab> {
    if let Some(reason) = unavailable_reason(model.connection) {
        notice_line(ui, tr(view.language, reason));
    }
    if let Some(notice) = model.notice() {
        notice_line(ui, tr(view.language, notice.text()));
    }
    let full = dashboard_layout(model);
    edit.layout = full.clone();
    edit.model = Some(model);
    edit.move_layout = shown_layout(full.clone(), edit.customisation, true);
    let layout = shown_layout(full, edit.customisation, edit.editing);
    let shown = shown_tab(view.tab, &layout);
    edit.shown = shown;
    let picked = tab_row(ui, view, edit, &layout, shown);
    edit.on_home = shown == DashboardTab::Home;
    ui.add_space(card_gap(ui));
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.push_id((model.name.as_str(), shown), |ui| {
                let Some(tab_layout) = layout.iter().find(|tab| tab.tab == shown) else {
                    return;
                };
                tab_content(ui, model, view, edit, tab_layout, actions);
            });
        });
    edit.finish_drop(ui);
    picked
}

/// In edit mode a hidden tab is faint and each tab has its checkbox.
fn tab_row(
    ui: &mut Ui,
    view: &ViewState,
    edit: &mut Edit,
    layout: &[TabLayout],
    shown: DashboardTab,
) -> Option<DashboardTab> {
    ui.horizontal(|ui| {
        let mut picked = None;
        for candidate in layout.iter().map(|tab| tab.tab) {
            let key = CustomKey::Tab(candidate);
            let can_hide = edit.can_hide(&key);
            let faint = edit.fades(&key);
            let label = tr(view.language, candidate.title());
            let response = ui
                .scope(|ui| {
                    if faint {
                        ui.multiply_opacity(HIDDEN_OPACITY);
                    }
                    tab(ui, label, candidate == shown)
                })
                .inner;
            if response.clicked() {
                picked = Some(candidate);
            }
            if edit.editing && candidate != DashboardTab::Home {
                // The tab itself senses the drag, so a click still picks it.
                let drag = response.interact(Sense::click_and_drag());
                edit.start_drag(ui, &drag, &key);
                edit.drop_slot(ui, &key, response.rect, true);
            }
            edit.context_menu(&response, &key, can_hide);
            // Home is never hidden, only emptied.
            if edit.editing && candidate != DashboardTab::Home {
                edit.show_checkbox(ui, &key, can_hide);
            }
        }
        picked
    })
    .inner
}

/// One column at a readable width; two columns side by side, stacked when narrow. Sections that
/// span the columns (the signal line) come first; a column the user emptied takes no room.
fn tab_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    actions: &mut Vec<Action>,
) {
    let (spanning, columns) = split_spanning(&tab_layout.columns);
    let columns: Vec<Vec<Section>> = columns
        .into_iter()
        .filter(|column| !column.is_empty())
        .collect();
    for section in &spanning {
        draw_section(ui, model, view, edit, section, actions);
        ui.add_space(card_gap(ui));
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
    let spans = |section: &Section| spans_columns(section.id);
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

/// Cards one below the other with a gap between them.
fn draw_column(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    sections: &[Section],
    actions: &mut Vec<Action>,
) {
    for (index, section) in sections.iter().enumerate() {
        if index > 0 {
            ui.add_space(card_gap(ui));
        }
        draw_section(ui, model, view, edit, section, actions);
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
        ui.add_space(card_gap(ui));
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
