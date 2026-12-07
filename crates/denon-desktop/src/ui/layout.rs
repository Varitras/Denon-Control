//! The body below the header for one device: why it cannot be controlled, the last notice, the
//! tab row and the chosen tab: everyday controls first, the rest on tabs.

use std::collections::BTreeSet;

use denon_core::ConnectionState;
use eframe::egui::{Align, Layout, ScrollArea, Sense, Ui, vec2};

use super::ViewState;
use super::add_parts::{self, PANEL_WIDTH};
use super::customise::{Edit, HIDDEN_OPACITY};
use super::icons;
use super::items::draw_section;
use super::widgets::{CARD_GAP, notice_line, tab};
use crate::model::action::Action;
use crate::model::auto_columns::spread_if;
use crate::model::customisation::{Customisation, shown_layout, visible_layout};
use crate::model::dashboard::{DashboardTab, shown_tab};
use crate::model::device::DeviceModel;
use crate::model::layout::{
    CustomKey, ItemId, Section, SectionId, TAB_COLUMNS, TabLayout, dashboard_layout,
    layout_with_unavailable, spans_columns,
};
use crate::text::{Text, tr};

/// Below this width a tab's two columns are stacked.
pub const STACK_BELOW_WIDTH: f32 = 900.0;
/// No card grows wider than this: a control far from its label is hard to follow.
pub const CARD_WIDTH: f32 = 460.0;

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
    let now = dashboard_layout(model);
    // Customising works on what applies now; the greyed-out extras are only for reading.
    let greyed = view.appearance.show_unavailable && !edit.editing;
    let full = if greyed {
        tabs_shown_in(layout_with_unavailable(model), &now, edit.customisation)
    } else {
        now.clone()
    };
    edit.unavailable = missing_items(&full, &now);
    edit.model = Some(model);
    edit.spread = view.appearance.auto_columns && ui.available_width() >= STACK_BELOW_WIDTH;
    // The part menu and the add parts panel work on `now`: the app applies their requests to it.
    edit.move_layout = spread_if(
        shown_layout(now.clone(), edit.customisation, true),
        edit.spread,
    );
    edit.layout = now;
    let layout = spread_if(
        shown_layout(full.clone(), edit.customisation, edit.editing),
        edit.spread,
    );
    let shown = shown_tab(view.tab, &layout);
    edit.shown = shown;
    let copies = copy_cards(&full, &layout, shown);
    edit.copy_cards = copies;
    // Beside the tab only where the tab keeps its two columns next to the panel; changing the
    // arrangement on entering Customise would change what the user is arranging.
    let room_beside = STACK_BELOW_WIDTH + PANEL_WIDTH + ui.spacing().item_spacing.x;
    let beside = edit.editing && ui.available_width() >= room_beside;
    let picked = if beside {
        tab_row(ui, view, edit, &layout, shown)
    } else {
        centred(ui, |ui| tab_row(ui, view, edit, &layout, shown))
    };
    edit.on_home = shown == DashboardTab::Home;
    ui.add_space(CARD_GAP);
    let Some(tab_layout) = layout.iter().find(|tab| tab.tab == shown) else {
        edit.finish_drop(ui);
        return picked;
    };
    if beside {
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let body_width = ui.available_width() - PANEL_WIDTH - gap;
            column(ui, body_width, |ui| {
                tab_body(ui, model, view, edit, tab_layout, false, actions);
            });
            column(ui, PANEL_WIDTH, |ui| {
                ScrollArea::vertical()
                    .id_salt(("add-parts", model.name.as_str()))
                    .auto_shrink([false, false])
                    .show(ui, |ui| add_parts::panel(ui, edit, model, tab_layout));
            });
        });
    } else {
        tab_body(ui, model, view, edit, tab_layout, edit.editing, actions);
    }
    edit.finish_drop(ui);
    picked
}

/// The shown tab in its own scroll area; `panel_below` puts the add parts panel under it (the
/// edit mode on a narrow window).
fn tab_body(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    panel_below: bool,
    actions: &mut Vec<Action>,
) {
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The scroll area keeps the whole width, so its bar stays at the window's edge.
            centred(ui, |ui| {
                ui.push_id((model.name.as_str(), tab_layout.tab), |ui| {
                    tab_content(ui, model, view, edit, tab_layout, actions);
                });
                if panel_below {
                    ui.add_space(CARD_GAP);
                    add_parts::panel(ui, edit, model, tab_layout);
                }
            });
        });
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
                    tab(ui, Some(icons::tab(candidate)), label, candidate == shown)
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

/// What a column holds: its cards, or while customising the drop area of an empty one.
enum ColumnContent<'a> {
    Sections(&'a [Section]),
    DropArea(usize),
}

/// One column at a readable width; two columns side by side, stacked when narrow. Sections that
/// span the columns (the signal line) come first, or last where the user put them below; a column the user emptied takes no room, except
/// that customising shows an empty right column as a drop area.
fn tab_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    actions: &mut Vec<Action>,
) {
    let (spanning, columns) = split_spanning(&tab_layout.columns);
    let offers_drop_area = edit.editing && columns.len() == TAB_COLUMNS;
    let line_below = edit
        .customisation
        .is_some_and(|customisation| customisation.line_below(tab_layout.tab));
    if !line_below {
        for section in &spanning {
            draw_section(ui, model, view, edit, section, actions);
            ui.add_space(CARD_GAP);
        }
    }
    // The real index of each column survives, so a drop area always targets the empty one.
    let filled: Vec<(usize, &[Section])> = columns
        .iter()
        .enumerate()
        .filter(|(_, column)| !column.is_empty())
        .map(|(index, column)| (index, column.as_slice()))
        .collect();
    let content = |index: usize| match filled.iter().find(|(filled, _)| *filled == index) {
        Some((_, sections)) => ColumnContent::Sections(sections),
        None => ColumnContent::DropArea(index),
    };
    match filled.as_slice() {
        [_, _] => columns_side_by_side(ui, model, view, edit, content(0), content(1), actions),
        [_] if offers_drop_area => {
            columns_side_by_side(ui, model, view, edit, content(0), content(1), actions);
        }
        [(_, single)] => readable_column(ui, model, view, edit, single, actions),
        _ => {
            for (_, sections) in &filled {
                draw_column(ui, model, view, edit, sections, actions);
            }
        }
    }
    if line_below {
        for section in &spanning {
            ui.add_space(CARD_GAP);
            draw_section(ui, model, view, edit, section, actions);
        }
    }
}

fn readable_column(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    sections: &[Section],
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width().min(CARD_WIDTH);
    ui.allocate_ui_with_layout(
        vec2(width, ui.available_height()),
        Layout::top_down(Align::Min),
        |ui| {
            ui.set_width(width);
            draw_column(ui, model, view, edit, sections, actions);
        },
    );
}

/// The cards drawn on `shown` that do not come from that tab of the receiver's own layout:
/// copies added from other tabs. Home's parts are copies anyway and handled as Home's.
fn copy_cards(full: &[TabLayout], layout: &[TabLayout], shown: DashboardTab) -> BTreeSet<String> {
    let native: Vec<SectionId> = full
        .iter()
        .filter(|tab| tab.tab == shown)
        .flat_map(|tab| tab.columns.iter().flatten())
        .flat_map(section_ids)
        .collect();
    layout
        .iter()
        .filter(|tab| tab.tab == shown && shown != DashboardTab::Home)
        .flat_map(|tab| tab.columns.iter().flatten())
        .filter(|card| !native.contains(&card.id))
        .map(|card| CustomKey::Section(card.id).key())
        .collect()
}

fn section_ids(section: &Section) -> Vec<SectionId> {
    std::iter::once(section.id)
        .chain(section.subsections.iter().flat_map(section_ids))
        .collect()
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
            ui.add_space(CARD_GAP);
        }
        draw_section(ui, model, view, edit, section, actions);
    }
}

fn draw_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    content: ColumnContent,
    actions: &mut Vec<Action>,
) {
    match content {
        ColumnContent::Sections(sections) => draw_column(ui, model, view, edit, sections, actions),
        ColumnContent::DropArea(column) => edit.column_drop_area(ui, column),
    }
}

/// Two columns of equal width, at most `CARD_WIDTH` each, side by side; the right below the
/// left when narrow.
fn columns_side_by_side(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    left: ColumnContent,
    right: ColumnContent,
    actions: &mut Vec<Action>,
) {
    if ui.available_width() < STACK_BELOW_WIDTH {
        let width = ui.available_width().min(CARD_WIDTH);
        column(ui, width, |ui| {
            draw_content(ui, model, view, edit, left, actions);
            ui.add_space(CARD_GAP);
            draw_content(ui, model, view, edit, right, actions);
        });
        return;
    }
    let gap = ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - gap) / TAB_COLUMNS as f32).min(CARD_WIDTH);
    ui.horizontal_top(|ui| {
        column(ui, width, |ui| {
            draw_content(ui, model, view, edit, left, actions);
        });
        column(ui, width, |ui| {
            draw_content(ui, model, view, edit, right, actions);
        });
    });
}

/// The tab row and cards as wide as two cards side by side, in the middle of a wider window,
/// so a wide window has its room left and right instead of all at the right.
fn centred<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    let gap = ui.spacing().item_spacing.x;
    let full = ui.available_width();
    let width = (TAB_COLUMNS as f32 * CARD_WIDTH + gap).min(full);
    let margin = (full - width) / 2.0;
    ui.horizontal_top(|ui| {
        // The gap `horizontal_top` puts after the space counts towards the margin.
        ui.add_space((margin - gap).max(0.0));
        let size = vec2(width, ui.available_height());
        ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
            ui.set_width(width);
            add_contents(ui)
        })
        .inner
    })
    .inner
}

fn column(ui: &mut Ui, width: f32, add_contents: impl FnOnce(&mut Ui)) {
    let size = vec2(width, ui.available_height());
    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
        ui.set_width(width);
        add_contents(ui);
    });
}

/// The tabs of `full` that `now` shows too. A tab with only greyed-out parts would stand on screen
/// while menu moves, worked out on `now`, pass over it as empty.
fn tabs_shown_in(
    full: Vec<TabLayout>,
    now: &[TabLayout],
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let shown: Vec<DashboardTab> = visible_layout(now.to_vec(), customisation)
        .iter()
        .map(|tab| tab.tab)
        .collect();
    full.into_iter()
        .filter(|tab| shown.contains(&tab.tab))
        .collect()
}

/// The items of `full` that `now` does not have.
fn missing_items(full: &[TabLayout], now: &[TabLayout]) -> Vec<ItemId> {
    let present = items_of(now);
    items_of(full)
        .into_iter()
        .filter(|item| !present.contains(item))
        .collect()
}

fn items_of(layout: &[TabLayout]) -> Vec<ItemId> {
    fn walk(section: &Section, out: &mut Vec<ItemId>) {
        out.extend(section.items.iter().cloned());
        section
            .subsections
            .iter()
            .for_each(|inner| walk(inner, out));
    }
    let mut items = Vec::new();
    for section in layout.iter().flat_map(|tab| tab.columns.iter().flatten()) {
        walk(section, &mut items);
    }
    items
}

fn unavailable_reason(connection: ConnectionState) -> Option<Text> {
    match connection {
        ConnectionState::Online => None,
        ConnectionState::Connecting => Some(Text::StatusConnecting),
        ConnectionState::Synchronising => Some(Text::SynchronisationRunning),
        ConnectionState::Disconnected | ConnectionState::Waiting { .. } => Some(Text::Reconnecting),
    }
}
