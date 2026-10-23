//! The device menu's "Dirac details": every Dirac slot with its filter type and the gain and
//! delay per channel, as the receiver's Dirac service reports them. Shows the model only.

use eframe::egui::{Context, Id, Modal, ScrollArea};

use super::widgets::{labelled_row, section_label};
use crate::model::device::{DeviceModel, DiracDetails};
use crate::text::{Language, Text, decibels, milliseconds, tr};

const MODAL_ID: &str = "dirac-details";
const MODAL_MINIMUM_WIDTH: f32 = 420.0;
/// Up to 3 slots with up to 30 channels do not fit the window; the list scrolls.
const LIST_MAXIMUM_HEIGHT: f32 = 480.0;
const SECTION_GAP: f32 = 12.0;

/// Draws the dialog over the window; `true` once it was closed.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel) -> bool {
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        ui.add_space(SECTION_GAP);
        match &model.dirac_details {
            None | Some(DiracDetails::Reading) => {
                ui.label(tr(language, Text::DiracDetailsReading));
            }
            Some(DiracDetails::Failed) => {
                ui.label(tr(language, Text::DiracDetailsUnavailable));
            }
            Some(DiracDetails::Read(slots)) => {
                ScrollArea::vertical()
                    .max_height(LIST_MAXIMUM_HEIGHT)
                    .show(ui, |ui| {
                        for slot in slots {
                            section_label(ui, &slot.name);
                            ui.label(&slot.filter_type);
                            for channel in &slot.gains_delays {
                                let label = format!(
                                    "{} {}",
                                    tr(language, Text::DiracChannel),
                                    channel.index
                                );
                                ui.push_id((slot.index, channel.index), |ui| {
                                    labelled_row(ui, &label, |ui| {
                                        ui.monospace(milliseconds(language, channel.delay_ms));
                                        ui.monospace(decibels(language, channel.gain_db as f32));
                                    });
                                });
                            }
                            ui.add_space(SECTION_GAP);
                        }
                    });
            }
        }
        ui.add_space(SECTION_GAP);
        ui.button(tr(language, Text::Close)).clicked()
    });
    modal.inner || modal.should_close()
}
