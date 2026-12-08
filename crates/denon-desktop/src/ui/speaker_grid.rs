//! One channel grid of the receiver's info screen, drawn in the receiver's own arrangement.
//! Cells have a fixed size and are placed by row and column; no `Grid` widget, which would
//! repaint after every content change.

use denon_core::{ChannelCell, ChannelPresence};
use eframe::egui::{
    Align2, FontId, Label, Pos2, Rect, RichText, Role, Sense, Spinner, Stroke, StrokeKind, Ui,
    Vec2, WidgetInfo, vec2,
};

use super::theme::Tokens;

/// The info screen's grids are five cells wide.
const GRID_COLUMNS: u8 = 5;
const CELL_SIZE: Vec2 = Vec2::new(52.0, 28.0);
const CELL_GAP: f32 = 6.0;
const CELL_RADIUS: f32 = 3.0;
const CELL_TEXT_SIZE: f32 = 11.0;
/// Rows kept for a grid that is still read: the front, middle and surround rows most layouts
/// use, so the card rarely changes height when the cells arrive.
const READING_ROWS: u8 = 3;
const READING_SPINNER_SIZE: f32 = 16.0;
const READING_NOTE_SIZE: f32 = 12.0;

/// Cells outside the five columns, which [`show`] leaves out.
pub fn off_grid_count(cells: &[ChannelCell]) -> usize {
    cells
        .iter()
        .filter(|cell| cell.column >= GRID_COLUMNS)
        .count()
}

/// `id_salt` keeps the cells of two grids apart. Returns how many cells lay outside the five
/// columns and were left out, so the caller counts them with the other skipped entries.
pub fn show(ui: &mut Ui, cells: &[ChannelCell], id_salt: &str) -> usize {
    let (on_grid, off_grid): (Vec<&ChannelCell>, Vec<&ChannelCell>) =
        cells.iter().partition(|cell| cell.column < GRID_COLUMNS);
    let Some(rows) = on_grid.iter().map(|cell| cell.row.saturating_add(1)).max() else {
        return off_grid.len();
    };
    let size = vec2(span(GRID_COLUMNS, CELL_SIZE.x), span(rows, CELL_SIZE.y));
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for cell in on_grid {
        draw_cell(ui, area.min, cell, id_salt);
    }
    off_grid.len()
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

/// The room of a grid of `READING_ROWS` rows, framed, with a spinner and `note` in its middle.
pub fn reading(ui: &mut Ui, note: &str) {
    let tokens = Tokens::get(ui.ctx());
    let size = vec2(
        span(GRID_COLUMNS, CELL_SIZE.x),
        span(READING_ROWS, CELL_SIZE.y),
    );
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_stroke(
        rect,
        CELL_RADIUS,
        Stroke::new(1.0, tokens.card_border),
        StrokeKind::Inside,
    );
    let spinner_centre = rect.center() - vec2(0.0, READING_SPINNER_SIZE / 2.0 + CELL_GAP / 2.0);
    let spinner = Rect::from_center_size(spinner_centre, Vec2::splat(READING_SPINNER_SIZE));
    ui.put(spinner, Spinner::new().size(READING_SPINNER_SIZE))
        .widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, note));
    // A label, not painted text: a screen reader reads the note too.
    let note_centre = rect.center() + vec2(0.0, READING_NOTE_SIZE / 2.0 + CELL_GAP / 2.0);
    let note_rect =
        Rect::from_center_size(note_centre, vec2(rect.width(), READING_NOTE_SIZE * 2.0));
    let text = RichText::new(note)
        .size(READING_NOTE_SIZE)
        .color(tokens.text_faint);
    ui.put(note_rect, Label::new(text));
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
