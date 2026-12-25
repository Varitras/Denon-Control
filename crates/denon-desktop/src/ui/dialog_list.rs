//! A dialog with a scrolling list that takes at most what the app window leaves beside the
//! dialog's other parts, so the buttons under the list stay on screen.

use eframe::egui::{Context, Id, Modal, ModalResponse, ScrollArea, Ui};

use super::widgets::DIALOG_SCREEN_GAP;

/// A list stays usable in a window that is too low for it.
const LIST_MINIMUM_HEIGHT: f32 = 96.0;
/// Heights closer than this are the same; rounding must not ask for another frame forever.
const SAME_HEIGHT: f32 = 0.5;

/// Draws the dialog `modal_id`; `contents` draws its list with [`list`], or asks for the [`room`]
/// of another part and says how high it [`drew`] it.
pub(super) fn show<R>(
    ctx: &Context,
    modal_id: &'static str,
    contents: impl FnOnce(&mut Ui) -> R,
) -> ModalResponse<R> {
    let modal = Modal::new(Id::unique(modal_id)).show(ctx, contents);
    let drawn = ctx.data_mut(|data| data.remove_temp::<f32>(list_id(modal_id)));
    let Some(list_height) = drawn else {
        return modal;
    };
    let others = modal.response.rect.height() - list_height;
    let changed = (others - others_height(ctx, modal_id)).abs() > SAME_HEIGHT;
    if changed {
        ctx.data_mut(|data| data.insert_temp(others_id(modal_id), others));
        ctx.request_repaint();
    }
    modal
}

/// The list of the dialog `modal_id`, at most `maximum` high. What the rest of the dialog takes is
/// known from the last frame.
pub(super) fn list<R>(
    ui: &mut Ui,
    modal_id: &'static str,
    maximum: f32,
    contents: impl FnOnce(&mut Ui) -> R,
) -> R {
    let height = room(ui, modal_id, LIST_MINIMUM_HEIGHT, maximum);
    // Without it a dialog just opened grows to its list by a few lines a frame, and a click lands
    // beside its button meanwhile.
    let drawn = ScrollArea::vertical()
        .max_height(height)
        .min_scrolled_height(height)
        .show(ui, contents);
    drew(ui, modal_id, drawn.inner_rect.height());
    drawn.inner
}

/// How high the part of the dialog `modal_id` that gives way in a low window can be.
pub(super) fn room(ui: &Ui, modal_id: &'static str, minimum: f32, maximum: f32) -> f32 {
    let room = ui.ctx().content_rect().height() - 2.0 * DIALOG_SCREEN_GAP;
    (room - others_height(ui.ctx(), modal_id)).clamp(minimum, maximum)
}

pub(super) fn drew(ui: &Ui, modal_id: &'static str, height: f32) {
    ui.data_mut(|data| data.insert_temp(list_id(modal_id), height));
}

fn others_height(ctx: &Context, modal_id: &'static str) -> f32 {
    ctx.data(|data| data.get_temp(others_id(modal_id)))
        .unwrap_or_default()
}

fn list_id(modal_id: &'static str) -> Id {
    Id::unique(modal_id).with("list-height")
}

fn others_id(modal_id: &'static str) -> Id {
    Id::unique(modal_id).with("others-height")
}
