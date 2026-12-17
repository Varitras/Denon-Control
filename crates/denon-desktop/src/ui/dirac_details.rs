//! The Dirac details window (a header button, or the device menu when the header has no room):
//! every Dirac slot with its filter type and the gain and
//! delay per channel, as the receiver's Dirac service reports them. Shows the model only.

use eframe::egui::{Context, Id, Modal, ScrollArea, Ui};

use super::widgets::{
    SECTION_GAP, STANDARD_MODAL_MINIMUM_WIDTH, labelled_row, notice_line, section_label,
};
use crate::model::device::{DeviceModel, DiracDetails};
use crate::text::{Language, Text, decibels, milliseconds, tr};

const MODAL_ID: &str = "dirac-details";
/// Up to 3 slots with up to 30 channels do not fit the window; the list scrolls.
const LIST_MAXIMUM_HEIGHT: f32 = 480.0;

/// Draws the dialog over the window; `true` once it was closed.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel) -> bool {
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(STANDARD_MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        ui.add_space(SECTION_GAP);
        if model.dirac_filters_at_risk() {
            notice_line(ui, tr(language, Text::DiracFiltersAtRisk));
            ui.add_space(SECTION_GAP);
        }
        match &model.dirac_details {
            None | Some(DiracDetails::Reading) => {
                ui.label(tr(language, Text::DiracDetailsReading));
            }
            Some(DiracDetails::Failed) => {
                ui.label(tr(language, Text::DiracDetailsUnavailable));
            }
            Some(DiracDetails::Missing) => {
                ui.label(tr(language, Text::DiracDetailsMissing));
                known_slots(ui, model);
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

/// Name and filter type also arrive over Telnet, so they can be shown without the Dirac service.
fn known_slots(ui: &mut Ui, model: &DeviceModel) {
    for (index, name) in model.dirac_slots() {
        ui.add_space(SECTION_GAP);
        section_label(ui, &name);
        let slot = model.state.audio.dirac_slots.get(&index);
        if let Some(filter_type) = slot.and_then(|slot| slot.filter_type.as_deref()) {
            ui.label(filter_type);
        }
    }
}
