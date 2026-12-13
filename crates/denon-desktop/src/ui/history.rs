//! The history window: the changes of this session on the shown receiver, newest first, each
//! with its undo or the reason it has none. Draws the rows the model words; sends nothing.

use eframe::egui::{
    self, Align, Button, Context, Frame, Id, Layout, Modal, RichText, ScrollArea, TextStyle, Ui,
};

use super::header::{Answer, Question, confirm};
use crate::model::history::HistoryRow;
use crate::text::{Language, Text, tr};

const MODAL_ID: &str = "history";
const UNDO_CONFIRMATION_ID: &str = "history-undo-confirmation";
const MODAL_WIDTH: f32 = 560.0;
/// Room kept between the window's frame and the edge of the app window.
const SCREEN_GAP: f32 = 8.0;
const SECTION_GAP: f32 = 12.0;
/// The list never shrinks below a few rows, also in the smallest window.
const LIST_MINIMUM_HEIGHT: f32 = 120.0;

/// What the user did in the window this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HistoryAnswer {
    None,
    Close,
    /// Take back the entry with this id.
    Undo(u64),
}

/// Draws the window over the dashboard. While a setup window is open (`setup_window_open`) its
/// draft must not go stale, so the undo buttons of entries that read a setup are off and say so.
pub fn show(
    ctx: &Context,
    language: Language,
    rows: &[HistoryRow],
    setup_window_open: bool,
) -> HistoryAnswer {
    let frame = Frame::popup(&ctx.global_style());
    let room = ctx.content_rect().size()
        - frame.total_margin().sum()
        - egui::Vec2::splat(2.0 * SCREEN_GAP);
    let modal = Modal::new(Id::unique(MODAL_ID))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(MODAL_WIDTH.min(room.x));
            ui.strong(tr(language, Text::HistoryTitle));
            ui.add_space(SECTION_GAP);
            let mut answer = HistoryAnswer::None;
            if rows.is_empty() {
                ui.label(tr(language, Text::HistoryEmpty));
            } else {
                let height = list_height(ui, room.y);
                ScrollArea::vertical().max_height(height).show(ui, |ui| {
                    for (index, row) in rows.iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        let clicked =
                            ui.push_id(row.id, |ui| row_ui(ui, language, row, setup_window_open));
                        if clicked.inner {
                            answer = HistoryAnswer::Undo(row.id);
                        }
                    }
                });
            }
            ui.add_space(SECTION_GAP);
            if ui.button(tr(language, Text::Close)).clicked() {
                answer = HistoryAnswer::Close;
            }
            answer
        });
    if modal.should_close() {
        return HistoryAnswer::Close;
    }
    modal.inner
}

/// The height the list may take: the window's room less the title, the gaps and Close.
fn list_height(ui: &Ui, room: f32) -> f32 {
    let spacing = ui.spacing();
    let title = ui.text_style_height(&TextStyle::Body);
    let chrome = title + spacing.interact_size.y + 2.0 * SECTION_GAP + 4.0 * spacing.item_spacing.y;
    (room - chrome).max(LIST_MINIMUM_HEIGHT)
}

/// Time, label and values, the reason there is no undo, and the undo button at the right.
/// Returns whether the button was clicked.
fn row_ui(ui: &mut Ui, language: Language, row: &HistoryRow, setup_window_open: bool) -> bool {
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        let clicked =
            row.undo.is_ok() && undo_button(ui, language, !row.undo_blocked(setup_window_open));
        ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
            ui.label(RichText::new(&row.time).monospace().weak());
            ui.vertical(|ui| {
                let label = ui.label(&row.label);
                if !row.details.is_empty() {
                    label.on_hover_text(row.details.join("\n"));
                }
                if !row.values.is_empty() {
                    ui.weak(&row.values);
                }
                if let Err(reason) = &row.undo {
                    ui.weak(reason);
                }
            });
        });
        clicked
    })
    .inner
}

fn undo_button(ui: &mut Ui, language: Language, enabled: bool) -> bool {
    let button = ui.add_enabled(enabled, Button::new(tr(language, Text::Undo)));
    button
        .on_disabled_hover_text(tr(language, Text::HistorySetupWindowOpen))
        .clicked()
}

/// The question before an undo whose values changed on the receiver since; `question` names
/// them. `None` while it stays open.
pub fn confirm_undo(ctx: &Context, language: Language, question: &str) -> Option<Answer> {
    let question = Question {
        id: UNDO_CONFIRMATION_ID,
        text: question.to_owned(),
        confirm: Text::HistoryUndoAnyway,
    };
    confirm(ctx, language, &question)
}
