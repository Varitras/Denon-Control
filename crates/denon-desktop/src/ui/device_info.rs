//! The device info window (a header button, or the device menu when the header has no room): what
//! identifies the receiver and how its volume is limited
//! and displayed. Shows the model only; nothing here sends.

use denon_core::{VolumeDisplay, Zone};
use eframe::egui::{Context, Id, Modal};

use super::widgets::{SECTION_GAP, UNKNOWN_VALUE, value_row};
use crate::appearance::VolumeScale;
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, tr, volume};

const MODAL_ID: &str = "device-info";
/// A modal is as wide as its content; this keeps label and value apart.
const MODAL_MINIMUM_WIDTH: f32 = 380.0;

fn volume_display_text(language: Language, display: Option<VolumeDisplay>) -> &'static str {
    match display {
        None => UNKNOWN_VALUE,
        Some(VolumeDisplay::Absolute) => tr(language, Text::VolumeDisplayAbsolute),
        Some(VolumeDisplay::Relative) => tr(language, Text::VolumeDisplayRelative),
    }
}

/// Draws the dialog over the window; `true` once it was closed.
pub fn show(ctx: &Context, language: Language, model: &DeviceModel, scale: VolumeScale) -> bool {
    let state = &model.state;
    let identity = state.identity.as_ref();
    let known = |value: Option<&String>| value.map_or(UNKNOWN_VALUE, String::as_str).to_owned();
    let modal = Modal::new(Id::unique(MODAL_ID)).show(ctx, |ui| {
        ui.set_min_width(MODAL_MINIMUM_WIDTH);
        ui.strong(&model.name);
        ui.add_space(SECTION_GAP);
        let model_name = identity.map(|identity| &identity.model).or_else(|| {
            model
                .capabilities
                .as_ref()
                .map(|capabilities| &capabilities.model)
        });
        value_row(ui, tr(language, Text::Model), &known(model_name));
        let mac = identity.and_then(|identity| identity.mac.as_ref());
        value_row(ui, tr(language, Text::MacAddress), &known(mac));
        let serial = identity.and_then(|identity| identity.serial.as_ref());
        value_row(ui, tr(language, Text::SerialNumber), &known(serial));
        for (part, version) in identity.iter().flat_map(|identity| &identity.firmware) {
            let label = format!("{} {part}", tr(language, Text::Firmware));
            value_row(ui, &label, version);
        }
        let maximum = state.maximum_volume.map_or_else(
            || UNKNOWN_VALUE.to_owned(),
            |maximum| volume(language, maximum, scale, Zone::Main),
        );
        value_row(ui, tr(language, Text::MaximumVolume), &maximum);
        let display = volume_display_text(language, state.main.volume_display);
        value_row(ui, tr(language, Text::VolumeDisplay), display);
        ui.add_space(SECTION_GAP);
        ui.button(tr(language, Text::Close)).clicked()
    });
    modal.inner || modal.should_close()
}
