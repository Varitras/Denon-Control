//! The receiver's "input signal / active speakers" grids of the Signal card.

use eframe::egui::Ui;

use super::speaker_grid;
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, tr};

pub(crate) fn input_signal_grid(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let Some(map) = &model.state.speaker_map else {
        reading_placeholder(ui, model, language);
        return;
    };
    speaker_grid::show(ui, &map.input_signal, "input-signal");
}

/// The active speakers, then how many entries of both grids were left out.
pub(crate) fn active_speakers_grid(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let Some(map) = &model.state.speaker_map else {
        reading_placeholder(ui, model, language);
        return;
    };
    let skipped_active = speaker_grid::show(ui, &map.active_speakers, "active-speakers");
    let skipped_entries =
        map.skipped_entries + speaker_grid::off_grid_count(&map.input_signal) + skipped_active;
    if skipped_entries > 0 {
        let skipped = tr(language, Text::SkippedEntries);
        ui.label(format!("{skipped}: {skipped_entries}"));
    }
}

/// While the map is read, the grid's room with a note, so nothing moves when it arrives.
fn reading_placeholder(ui: &mut Ui, model: &DeviceModel, language: Language) {
    if model.awaits_speaker_map() {
        speaker_grid::reading(ui, tr(language, Text::BeingRead));
    }
}
