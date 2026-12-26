//! Text for the device details and services, shared by `read snapshot` and `watch`.

use denon_core::{
    BluetoothOutput, DeviceDetail, DeviceServices, FrontSpeakers, HdmiAudioOutput, HdmiMonitor,
    InputMode, SpeakerSelection, VideoProcessing,
};

/// Choices in lower snake case.
pub fn device_detail_text(detail: &DeviceDetail) -> String {
    let text = match detail {
        DeviceDetail::HdmiMonitor(monitor) => match monitor {
            HdmiMonitor::Auto => "auto",
            HdmiMonitor::First => "1",
            HdmiMonitor::Second => "2",
        },
        DeviceDetail::HdmiAudioOutput(output) => match output {
            HdmiAudioOutput::Amplifier => "amplifier",
            HdmiAudioOutput::Television => "tv",
        },
        DeviceDetail::VideoProcessing(mode) => match mode {
            VideoProcessing::Auto => "auto",
            VideoProcessing::Game => "game",
            VideoProcessing::Movie => "movie",
            VideoProcessing::Bypass => "bypass",
        },
        // Denon's control protocol and the receiver both call the switched-on upscaler Auto.
        DeviceDetail::Upscaler(true) => "auto",
        DeviceDetail::Upscaler(false) => "off",
        DeviceDetail::BluetoothTransmitter(on) => on_off(*on),
        DeviceDetail::InputMode(mode) => match mode {
            InputMode::Auto => "auto",
            InputMode::Hdmi => "hdmi",
            InputMode::Digital => "digital",
            InputMode::Analog => "analog",
            InputMode::Arc => "arc",
            InputMode::EnhancedArc => "earc",
            InputMode::None => "none",
        },
        DeviceDetail::BluetoothOutput(output) => match output {
            BluetoothOutput::WithSpeakers => "with_speakers",
            BluetoothOutput::BluetoothOnly => "bluetooth_only",
        },
        DeviceDetail::BluetoothHeadphones(true) => "connected",
        DeviceDetail::BluetoothHeadphones(false) => "disconnected",
        DeviceDetail::SpeakerPreset(preset) => preset.token(),
        DeviceDetail::SpeakerSelection(selection) => match selection {
            SpeakerSelection::Floor => "floor",
            SpeakerSelection::HeightAndFloor => "height_and_floor",
        },
        DeviceDetail::FrontSpeakers(front) => match front {
            FrontSpeakers::A => "a",
            FrontSpeakers::B => "b",
            FrontSpeakers::AAndB => "a_and_b",
        },
    };
    text.to_owned()
}

/// Name and state of each service, unknown ones included.
pub fn device_services_list(services: &DeviceServices) -> [(&'static str, &'static str); 4] {
    let state = |value: Option<bool>| value.map_or("unknown", on_off);
    [
        ("airplay", state(services.airplay)),
        ("spotify", state(services.spotify)),
        ("setup_lock", state(services.setup_lock)),
        ("menu_lock", state(services.menu_lock)),
    ]
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}
