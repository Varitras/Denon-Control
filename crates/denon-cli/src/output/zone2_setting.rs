//! Text for the zone 2 settings, shared by `read snapshot` and `watch`.

use denon_core::{
    Zone2AutoStandby, Zone2Channel, Zone2Channels, Zone2HdmiAudio, Zone2Setting, Zone2Settings,
};

use super::layout::{decibels, on_off};

/// Levels in dB, choices in lower case.
pub fn zone2_setting_text(setting: &Zone2Setting) -> String {
    match setting {
        Zone2Setting::Bass(level)
        | Zone2Setting::Treble(level)
        | Zone2Setting::ChannelLevel {
            decibels: level, ..
        } => decibels(f32::from(*level)),
        Zone2Setting::Channels(channels) => match channels {
            Zone2Channels::Stereo => "stereo",
            Zone2Channels::Mono => "mono",
        }
        .to_owned(),
        Zone2Setting::HighPass(on) => on_off(*on),
        Zone2Setting::HdmiAudio(audio) => match audio {
            Zone2HdmiAudio::Through => "through",
            Zone2HdmiAudio::Pcm => "pcm",
        }
        .to_owned(),
        Zone2Setting::AutoStandby(standby) => match standby {
            Zone2AutoStandby::TwoHours => "2h",
            Zone2AutoStandby::FourHours => "4h",
            Zone2AutoStandby::EightHours => "8h",
            Zone2AutoStandby::Off => "off",
        }
        .to_owned(),
    }
}

/// The reported settings as (slug, text), in the order of the zone 2 card.
pub fn zone2_setting_list(settings: &Zone2Settings) -> Vec<(&'static str, String)> {
    let level = |channel, decibels: Option<i8>| {
        decibels.map(|decibels| Zone2Setting::ChannelLevel { channel, decibels })
    };
    [
        settings.bass.map(Zone2Setting::Bass),
        settings.treble.map(Zone2Setting::Treble),
        level(Zone2Channel::FrontLeft, settings.front_left),
        level(Zone2Channel::FrontRight, settings.front_right),
        settings.channels.map(Zone2Setting::Channels),
        settings.high_pass.map(Zone2Setting::HighPass),
        settings.hdmi_audio.map(Zone2Setting::HdmiAudio),
        settings.auto_standby.map(Zone2Setting::AutoStandby),
    ]
    .into_iter()
    .flatten()
    .map(|setting| (setting.slug(), zone2_setting_text(&setting)))
    .collect()
}
