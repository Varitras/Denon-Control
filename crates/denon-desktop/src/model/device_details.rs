//! Rows for the Signal and Device cards from the device details and services; the UI only
//! translates and draws them.

use denon_core::DeviceSettings;

use crate::text::Text;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetailRow {
    pub label: Text,
    /// `None` while unknown.
    pub value: Option<Text>,
}

pub fn signal_detail_rows(_device: &DeviceSettings) -> Vec<DetailRow> {
    Vec::new()
}

pub fn device_detail_rows(_device: &DeviceSettings) -> Vec<DetailRow> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use denon_core::{
        BluetoothOutput, DeviceDetail, DeviceServices, HdmiAudioOutput, InputMode, VideoProcessing,
    };

    use super::*;

    fn settings_with(details: &[DeviceDetail]) -> DeviceSettings {
        let mut settings = DeviceSettings::default();
        for detail in details {
            settings.details.insert(detail.kind(), *detail);
        }
        settings
    }

    #[test]
    fn signal_rows_follow_the_kind_order() {
        let settings = settings_with(&[
            DeviceDetail::InputMode(InputMode::EnhancedArc),
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
            DeviceDetail::VideoProcessing(VideoProcessing::Auto),
        ]);
        assert_eq!(
            signal_detail_rows(&settings),
            [
                DetailRow {
                    label: Text::HdmiAudioOutput,
                    value: Some(Text::Amplifier)
                },
                DetailRow {
                    label: Text::VideoProcessing,
                    value: Some(Text::Automatic)
                },
                DetailRow {
                    label: Text::InputMode,
                    value: Some(Text::Earc)
                },
            ]
        );
    }

    /// Services are always listed: an unknown one shows as unknown, not as off.
    #[test]
    fn device_rows_include_services_and_skip_missing_details() {
        let mut settings =
            settings_with(&[DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers)]);
        settings.services = DeviceServices {
            airplay: Some(false),
            spotify: None,
            setup_lock: Some(true),
            menu_lock: Some(false),
        };
        assert_eq!(
            device_detail_rows(&settings),
            [
                DetailRow {
                    label: Text::BluetoothOutput,
                    value: Some(Text::WithSpeakers)
                },
                DetailRow {
                    label: Text::AirPlay,
                    value: Some(Text::Off)
                },
                DetailRow {
                    label: Text::SpotifyConnect,
                    value: None
                },
                DetailRow {
                    label: Text::SetupLock,
                    value: Some(Text::On)
                },
                DetailRow {
                    label: Text::MenuLock,
                    value: Some(Text::Off)
                },
            ]
        );
    }
}
