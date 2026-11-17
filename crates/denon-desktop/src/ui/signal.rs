//! Column 2: the incoming signal and the receiver's "input signal / active speakers" grids.

use eframe::egui::Ui;

use super::ViewState;
use super::widgets::{UNKNOWN_VALUE, card, section_label, status_chips};
use super::{detail_rows, speaker_grid};
use crate::model::action::Action;
use crate::model::device::DeviceModel;
use crate::model::device_details::signal_detail_rows;
use crate::text::{Text, tr};

pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    let language = view.language;
    let signal = &model.state.signal;
    card(ui, tr(language, Text::Signal), |ui| {
        let values = [
            (Text::InputFormat, &signal.input_format),
            (Text::SampleRate, &signal.sample_rate),
            (Text::ChannelLayout, &signal.channel_layout),
            (Text::InputResolution, &signal.input_resolution),
            (Text::OutputResolution, &signal.output_resolution),
        ];
        let mut chips: Vec<(&str, &str)> = values
            .iter()
            .map(|(label, value)| {
                (
                    tr(language, *label),
                    value.as_deref().unwrap_or(UNKNOWN_VALUE),
                )
            })
            .collect();
        let rows = signal_detail_rows(&model.state.device);
        chips.extend(detail_rows::read_only_chips(language, &rows));
        status_chips(ui, &chips);
        detail_rows::show_settable(ui, model, language, &rows, actions);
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
