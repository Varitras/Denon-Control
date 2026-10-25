//! Steppers and rows for the zone 2 card from the zone 2 settings; the UI only translates and
//! draws them.

#[cfg(test)]
mod tests {
    use denon_core::{Zone2AutoStandby, Zone2Channels, Zone2HdmiAudio, Zone2Settings};

    use super::*;
    use crate::model::action::ControlId;
    use crate::model::device_details::DetailRow;
    use crate::text::Text;

    #[test]
    fn steppers_stop_at_the_range_ends() {
        let settings = Zone2Settings {
            bass: Some(10),
            treble: Some(-10),
            front_left: Some(-12),
            front_right: None,
            ..Zone2Settings::default()
        };
        let [bass, treble, left, right] = zone2_steppers(&settings);
        assert_eq!(bass.control, ControlId::Zone2Bass);
        assert_eq!((bass.can_step_down, bass.can_step_up), (true, false));
        assert_eq!((treble.can_step_down, treble.can_step_up), (false, true));
        assert_eq!(left.label, Text::FrontLeft);
        assert_eq!((left.can_step_down, left.can_step_up), (false, true));
        assert_eq!(right.decibels, None);
        assert_eq!((right.can_step_down, right.can_step_up), (false, false));
    }

    #[test]
    fn read_only_rows_skip_unknown_values() {
        let settings = Zone2Settings {
            channels: Some(Zone2Channels::Mono),
            hdmi_audio: Some(Zone2HdmiAudio::Through),
            auto_standby: Some(Zone2AutoStandby::EightHours),
            ..Zone2Settings::default()
        };
        assert_eq!(
            zone2_setting_rows(&settings),
            [
                DetailRow {
                    label: Text::Zone2Channels,
                    value: Some(Text::Mono)
                },
                DetailRow {
                    label: Text::HdmiAudio,
                    value: Some(Text::Through)
                },
                DetailRow {
                    label: Text::AutoStandby,
                    value: Some(Text::EightHours)
                },
            ]
        );
    }
}
