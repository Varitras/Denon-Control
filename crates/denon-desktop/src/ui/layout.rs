//! The body below the header for one device: why it cannot be controlled, the last notice, the
//! tab row and the chosen tab: everyday controls first, the rest on tabs.

use std::collections::BTreeSet;

use eframe::egui::{Align, Layout, ScrollArea, Sense, Ui, vec2};

use super::ViewState;
use super::add_parts::{self, AddPlace};
use super::customise::{Edit, HIDDEN_OPACITY};
use super::icons;
use super::items::draw_section;
use super::player_header;
use super::widgets::{CARD_GAP, notice_line, notice_with_button, tab};
use crate::appearance::Appearance;
use crate::model::action::Action;
use crate::model::auto_columns::{STACK_BELOW_WIDTH, WIDE_COLUMNS, spread_if, widen_tab};
use crate::model::customisation::shown_layout;
use crate::model::dashboard::{DashboardTab, shown_tab};
use crate::model::device::DeviceModel;
use crate::model::hdmi_diagnostics::left_notice;
use crate::model::layout::{
    CustomKey, ItemId, Section, SectionId, TAB_COLUMNS, TabLayout, dashboard_layout,
    layout_with_unavailable, spans_columns,
};
use crate::model::player_header::HeaderStrip;
use crate::text::{Text, tr};

/// No card grows wider than this: a control far from its label is hard to follow.
pub const CARD_WIDTH: f32 = 460.0;

/// While parts are added beside them, the columns may shrink to this, handle and checkbox included.
const NARROWEST_COLUMN: f32 = 385.0;
/// The add parts panel takes what the columns leave, between these.
const PANEL_MINIMUM_WIDTH: f32 = 240.0;
const PANEL_MAXIMUM_WIDTH: f32 = 270.0;

/// The width of the add parts panel beside the two columns, or `None` where they need the whole
/// width. `ui` still has the window's whole width; the header and the tab both follow this.
pub fn panel_width(ui: &Ui) -> Option<f32> {
    let spacing = ui.spacing();
    let gaps = TAB_COLUMNS as f32 * spacing.item_spacing.x;
    let room = ui.available_width() - gaps - spacing.scroll.allocated_width();
    let beside = |column: f32| room - TAB_COLUMNS as f32 * column;
    let fits = beside(NARROWEST_COLUMN) >= PANEL_MINIMUM_WIDTH;
    fits.then(|| beside(CARD_WIDTH).clamp(PANEL_MINIMUM_WIDTH, PANEL_MAXIMUM_WIDTH))
}

const TAB_ROW_ID: &str = "tab-row";
const FOCUS_RING_ROOM: f32 = 3.0;

/// From this width on the cards of the header layout stand in three columns: without frames they
/// may be narrower than [`CARD_WIDTH`].
const WIDE_FROM_WITH_HEADER: f32 = 1080.0;

/// Whether the settings and the window allow [`WIDE_COLUMNS`] columns.
fn shows_wide(ui: &Ui, appearance: &Appearance, strip: HeaderStrip) -> bool {
    if strip.is_shown() {
        return appearance.auto_columns && ui.available_width() >= WIDE_FROM_WITH_HEADER;
    }
    appearance.allows_third_column() && has_room_for_wide(ui)
}

/// Whether [`WIDE_COLUMNS`] cards at their full width fit beside the bar of the tab's scroll area.
fn has_room_for_wide(ui: &Ui) -> bool {
    let needed = columns_width(ui, WIDE_COLUMNS) + ui.spacing().scroll.allocated_width();
    ui.available_width() >= needed
}

/// How wide `columns` cards at their full width and the gaps between them are.
fn columns_width(ui: &Ui, columns: usize) -> f32 {
    let gaps = (columns - 1) as f32 * ui.spacing().item_spacing.x;
    columns as f32 * CARD_WIDTH + gaps
}

/// Draws the tab row and the shown tab; returns the tab the user picked, if any.
pub fn show<'a>(
    ui: &mut Ui,
    model: &'a DeviceModel,
    view: &ViewState,
    edit: &mut Edit<'a>,
    actions: &mut Vec<Action>,
) -> Option<DashboardTab> {
    let window = vec2(ui.available_width(), ui.ctx().content_rect().height());
    let strip = HeaderStrip::of(&view.appearance, model, window.x, window.y);
    if let Some(reason) = model.unavailable_reason() {
        notice_line(ui, tr(view.language, reason));
    }
    if model.dirac_filters_at_risk() {
        notice_line(ui, tr(view.language, Text::DiracFiltersAtRisk));
    }
    // The card that names the settings may be hidden or on another tab.
    if let Some(notice) = left_notice(model) {
        let open = tr(view.language, Text::HdmiGoToDiagnostics);
        if notice_with_button(ui, tr(view.language, notice), open) {
            actions.push(Action::OpenHdmiDiagnostics);
        }
    }
    if let Some(notice) = model.notice_text() {
        notice_line(ui, tr(view.language, notice));
    }
    let now = dashboard_layout(model);
    // Customising works on what applies now; the greyed-out extras are only for reading.
    let greyed = view.appearance.show_unavailable && !edit.editing;
    let full = if greyed {
        layout_with_unavailable(model)
    } else {
        now.clone()
    };
    edit.unavailable = missing_items(&full, &now);
    edit.model = Some(model);
    edit.strip = strip;
    // Decided from the whole width, before the add parts panel takes its part of it: customising
    // must not change the arrangement being customised.
    let side_by_side = ui.available_width() >= STACK_BELOW_WIDTH;
    edit.spread = view.appearance.auto_columns && side_by_side;
    // The part menu and the add parts panel work on `now`: the app applies their requests to it.
    edit.move_layout = spread_if(
        shown_layout(now.clone(), edit.customisation, true),
        edit.spread,
    );
    let arranged = |layout: Vec<TabLayout>| {
        let layout = shown_layout(layout, edit.customisation, edit.editing);
        // After the spread, so a card dropped here lands in the column it is stored in.
        strip.without_parts(spread_if(layout, edit.spread))
    };
    let layout = if greyed {
        only_tabs_of(&arranged(now.clone()), arranged(full.clone()))
    } else {
        arranged(full.clone())
    };
    edit.layout = now;
    let shown = shown_tab(view.tab, &layout);
    edit.shown = shown;
    let panel_width = match edit.adding {
        AddPlace::Panel(width) if edit.editing => Some(width),
        _ => None,
    };
    let wide = !edit.editing && shows_wide(ui, &view.appearance, strip);
    // Decided by the window alone: a tab with too little for three columns keeps its place, or
    // the tab row would jump when the user switches tabs.
    let centred_columns = if wide { WIDE_COLUMNS } else { TAB_COLUMNS };
    let mut above_the_cards = |ui: &mut Ui| {
        if strip.is_shown() {
            player_header::show(ui, model, view, strip, actions);
            ui.add_space(CARD_GAP);
        }
        // Not in every frame: scrolling away from the chosen tab stays possible.
        let view_id = ui.scope_id().with(TAB_ROW_ID);
        let seen = (shown, ui.available_width());
        let is_new_view = ui.data_mut(|data| data.get_temp(view_id) != Some(seen));
        ui.data_mut(|data| data.insert_temp(view_id, seen));
        // A narrow or zoomed window can be less wide than the tabs. The bar shows only then.
        let picked = ScrollArea::horizontal()
            .id_salt(TAB_ROW_ID)
            .show(ui, |ui| {
                // The ring of a focused tab stands out of the row, which would cut it.
                let clip = ui.clip_rect().expand2(vec2(FOCUS_RING_ROOM, 0.0));
                ui.set_clip_rect(clip);
                tab_row(ui, view, edit, &layout, shown, is_new_view)
            })
            .inner;
        if let Some(note) = strip_note(strip, edit.editing, layout.is_empty()) {
            ui.weak(tr(view.language, note));
        }
        picked
    };
    let picked = if panel_width.is_some() {
        above_the_cards(ui)
    } else {
        centred(ui, centred_columns, ui.available_width(), above_the_cards)
    };
    edit.below_tabs = ui.cursor().top();
    edit.on_home = shown == DashboardTab::Home;
    ui.add_space(CARD_GAP);
    let Some(tab_layout) = layout.into_iter().find(|tab| tab.tab == shown) else {
        edit.finish_drop(ui);
        return picked;
    };
    let tab_layout = if wide {
        widen_tab(tab_layout, strip.column_limits())
    } else {
        tab_layout
    };
    edit.three_columns = tab_layout.columns.len() == WIDE_COLUMNS;
    edit.copy_cards = copy_cards(&full, &tab_layout);
    let frame = TabFrame {
        columns: centred_columns,
        side_by_side,
    };
    if let Some(panel_width) = panel_width {
        ui.horizontal_top(|ui| {
            let gap = ui.spacing().item_spacing.x;
            let body_width = ui.available_width() - panel_width - gap;
            column(ui, body_width, |ui| {
                tab_body(ui, model, view, edit, &tab_layout, &frame, actions);
            });
            column(ui, panel_width, |ui| {
                add_parts::panel(ui, edit, model, &tab_layout);
            });
        });
    } else {
        tab_body(ui, model, view, edit, &tab_layout, &frame, actions);
    }
    if let AddPlace::Chooser(anchor) = edit.adding {
        add_parts::chooser(ui.ctx(), edit, model, &tab_layout, anchor);
    }
    edit.finish_drop(ui);
    picked
}

/// What has to be said about the parts the strip took out of the tabs.
fn strip_note(strip: HeaderStrip, editing: bool, no_tab_left: bool) -> Option<Text> {
    if !strip.is_shown() {
        return None;
    }
    if no_tab_left {
        return Some(Text::HeaderHoldsEverything);
    }
    editing.then_some(Text::HeaderPartsNote)
}

/// How the shown tab stands in its scroll area.
struct TabFrame {
    /// Centred at the width of this many cards.
    columns: usize,
    /// The tab's columns stand beside each other instead of stacked.
    side_by_side: bool,
}

/// The shown tab in its own scroll area.
fn tab_body(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    frame: &TabFrame,
    actions: &mut Vec<Action>,
) {
    let window_width = ui.available_width();
    ScrollArea::vertical()
        .id_salt(("body", model.name.as_str()))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // The scroll area keeps the whole width, so its bar stays at the window's edge.
            centred(ui, frame.columns, window_width, |ui| {
                ui.push_id((model.name.as_str(), tab_layout.tab), |ui| {
                    tab_content(
                        ui,
                        model,
                        view,
                        edit,
                        tab_layout,
                        frame.side_by_side,
                        actions,
                    );
                });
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
    is_new_view: bool,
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
            if response.gained_focus() || (is_new_view && candidate == shown) {
                response.scroll_to_me(None);
            }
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

/// One column at a readable width; several side by side, stacked when narrow. Sections that
/// span the columns (the signal line) come first, or last where the user put them below; a column the user emptied takes no room, except
/// that customising shows an empty right column as a drop area.
fn tab_content(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    tab_layout: &TabLayout,
    side_by_side: bool,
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
        [] => {}
        [(_, single)] if !offers_drop_area => {
            readable_column(ui, model, view, edit, single, actions);
        }
        _ => {
            let contents: Vec<ColumnContent> = (0..columns.len()).map(content).collect();
            if side_by_side {
                columns_side_by_side(ui, model, view, edit, &contents, actions);
            } else {
                columns_stacked(ui, model, view, edit, &contents, actions);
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

/// The cards drawn on the `drawn` tab that do not come from that tab of the receiver's own layout:
/// copies added from other tabs. Home's parts are copies anyway and handled as Home's.
fn copy_cards(full: &[TabLayout], drawn: &TabLayout) -> BTreeSet<String> {
    if drawn.tab == DashboardTab::Home {
        return BTreeSet::new();
    }
    let native: Vec<SectionId> = full
        .iter()
        .filter(|tab| tab.tab == drawn.tab)
        .flat_map(|tab| tab.columns.iter().flatten())
        .flat_map(section_ids)
        .collect();
    drawn
        .columns
        .iter()
        .flatten()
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
    content: &ColumnContent,
    actions: &mut Vec<Action>,
) {
    match content {
        ColumnContent::Sections(sections) => draw_column(ui, model, view, edit, sections, actions),
        ColumnContent::DropArea(column) => edit.column_drop_area(ui, *column),
    }
}

/// The columns one below the other, at most `CARD_WIDTH` wide.
fn columns_stacked(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    contents: &[ColumnContent],
    actions: &mut Vec<Action>,
) {
    let width = ui.available_width().min(CARD_WIDTH);
    column(ui, width, |ui| {
        for (index, content) in contents.iter().enumerate() {
            if index > 0 {
                ui.add_space(CARD_GAP);
            }
            draw_content(ui, model, view, edit, content, actions);
        }
    });
}

/// Columns of equal width, at most `CARD_WIDTH` each, side by side.
fn columns_side_by_side(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    contents: &[ColumnContent],
    actions: &mut Vec<Action>,
) {
    let gaps = (contents.len() - 1) as f32 * ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - gaps) / contents.len() as f32).min(CARD_WIDTH);
    ui.horizontal_top(|ui| {
        for content in contents {
            column(ui, width, |ui| {
                draw_content(ui, model, view, edit, content, actions);
            });
        }
    });
}

/// The tab row and cards as wide as `columns` cards side by side, in the middle of a wider window,
/// so a wide window has its room left and right instead of all at the right. The middle is that of
/// `window_width`, which a scroll bar beside the cards does not move.
fn centred<R>(
    ui: &mut Ui,
    columns: usize,
    window_width: f32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let gap = ui.spacing().item_spacing.x;
    let margin = ((window_width - columns_width(ui, columns)) / 2.0).max(0.0);
    let width = columns_width(ui, columns).min(ui.available_width() - margin);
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

/// The tabs of `now`, with what `greyed` adds to them. A tab with only greyed-out parts would stand
/// on screen while menu moves, worked out on `now`, pass over it as empty.
fn only_tabs_of(now: &[TabLayout], greyed: Vec<TabLayout>) -> Vec<TabLayout> {
    let with_greyed = |tab: &TabLayout| greyed.iter().find(|other| other.tab == tab.tab);
    now.iter()
        .map(|tab| with_greyed(tab).unwrap_or(tab).clone())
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
