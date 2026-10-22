//! One channel grid of the receiver's info screen, drawn in the receiver's own arrangement.
//! Cells have a fixed size and are placed by row and column; no `Grid` widget, which would
//! repaint after every content change.

use denon_core::{ChannelCell, ChannelPresence};
use eframe::egui::{
    Align2, FontId, Pos2, Rect, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, vec2,
};

use super::theme::Tokens;

/// The info screen's grids are five cells wide.
const GRID_COLUMNS: u8 = 5;
const CELL_SIZE: Vec2 = Vec2::new(52.0, 28.0);
const CELL_GAP: f32 = 6.0;
const CELL_RADIUS: f32 = 3.0;
const CELL_TEXT_SIZE: f32 = 11.0;

/// `id_salt` keeps the cells of two grids apart.
pub fn show(ui: &mut Ui, cells: &[ChannelCell], id_salt: &str) {
    let Some(rows) = cells.iter().map(|cell| cell.row + 1).max() else {
        return;
    };
    let size = vec2(span(GRID_COLUMNS, CELL_SIZE.x), span(rows, CELL_SIZE.y));
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for cell in cells {
        draw_cell(ui, area.min, cell, id_salt);
    }
}

fn span(count: u8, cell_length: f32) -> f32 {
    let count = f32::from(count);
    count * cell_length + (count - 1.0) * CELL_GAP
}

fn cell_rect(origin: Pos2, cell: &ChannelCell) -> Rect {
    let offset = vec2(
        f32::from(cell.column) * (CELL_SIZE.x + CELL_GAP),
        f32::from(cell.row) * (CELL_SIZE.y + CELL_GAP),
    );
    Rect::from_min_size(origin + offset, CELL_SIZE)
}

fn draw_cell(ui: &Ui, origin: Pos2, cell: &ChannelCell, id_salt: &str) {
    let tokens = Tokens::get(ui.ctx());
    let rect = cell_rect(origin, cell);
    let active = cell.presence == ChannelPresence::Active;
    let response = ui.interact(
        rect,
        ui.make_persistent_id((id_salt, cell.index)),
        Sense::hover(),
    );
    response.widget_info(|| WidgetInfo::selected(Role::Cell, true, active, cell.label));

    let painter = ui.painter();
    let text_colour = if active {
        painter.rect_filled(rect, CELL_RADIUS, tokens.accent);
        tokens.accent_text
    } else {
        painter.rect_stroke(
            rect,
            CELL_RADIUS,
            Stroke::new(1.0, tokens.text_faint),
            StrokeKind::Inside,
        );
        tokens.text_dim
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        cell.label,
        FontId::monospace(CELL_TEXT_SIZE),
        text_colour,
    );
}

#[cfg(test)]
mod tests {
    use denon_core::{ChannelCell, ChannelPresence};
    use eframe::egui::Role;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::show;
    use crate::ui::testing;

    fn cell(label: &'static str, row: u8, column: u8) -> ChannelCell {
        ChannelCell {
            label,
            index: column,
            row,
            column,
            presence: ChannelPresence::Active,
        }
    }

    #[test]
    fn cells_beyond_the_grid_are_not_drawn() {
        let cells = vec![cell("FL", 0, 1), cell("X", 0, 5), cell("Y", u8::MAX, 0)];
        let mut harness = Harness::new_ui(move |ui| {
            if testing::ready(ui) {
                show(ui, &cells, "grid");
            }
        });
        harness.run_steps(3);
        assert!(harness.query_by_role_and_label(Role::Cell, "FL").is_some());
        assert!(harness.query_by_role_and_label(Role::Cell, "X").is_none());
    }
}
