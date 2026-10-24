//! Column 2: the incoming signal and the receiver's "input signal / active speakers" grids.

use eframe::egui::Ui;

use super::ViewState;
use super::speaker_grid;
use super::widgets::{UNKNOWN_VALUE, card, section_label, value_row};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::model::device_details::signal_detail_rows;
use crate::text::{Text, tr};

/// Read-only: the actions are part of the common view signature only.
pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, _actions: &mut Vec<Action>) {
    let language = view.language;
    let signal = &model.state.signal;
    card(ui, tr(language, Text::Signal), |ui| {
        let rows = [
            (Text::InputFormat, &signal.input_format),
            (Text::SampleRate, &signal.sample_rate),
            (Text::ChannelLayout, &signal.channel_layout),
            (Text::InputResolution, &signal.input_resolution),
            (Text::OutputResolution, &signal.output_resolution),
        ];
        for (label, value) in rows {
            value_row(
                ui,
                tr(language, label),
                value.as_deref().unwrap_or(UNKNOWN_VALUE),
            );
        }
        for row in signal_detail_rows(&model.state.device) {
            let value = row.value.map_or(UNKNOWN_VALUE, |value| tr(language, value));
            value_row(ui, tr(language, row.label), value);
        }
        let Some(map) = &model.state.speaker_map else {
            return;
        };
        let grids = [
            (Text::InputSignal, &map.input_signal, "input-signal"),
            (
                Text::ActiveSpeakers,
                &map.active_speakers,
                "active-speakers",
            ),
        ];
        let mut skipped_entries = map.skipped_entries;
        for (title, cells, id_salt) in grids {
            ui.add_space(ui.spacing().item_spacing.y);
            section_label(ui, tr(language, title));
            skipped_entries += speaker_grid::show(ui, cells, id_salt);
        }
        if skipped_entries > 0 {
            let skipped = tr(language, Text::SkippedEntries);
            ui.label(format!("{skipped}: {skipped_entries}"));
        }
    });
}
