//! Steppers and rows for the zone 2 card from the zone 2 settings; the UI only translates and
//! draws them.

use std::ops::RangeInclusive;

use denon_core::{
    ZONE2_BASS_TREBLE_DECIBELS, ZONE2_CHANNEL_LEVEL_DECIBELS, Zone2AutoStandby, Zone2Channel,
    Zone2Channels, Zone2HdmiAudio, Zone2Settings,
};

use crate::model::action::{Action, ControlId};
use crate::model::device_details::DetailRow;
use crate::text::Text;

/// One 1 dB stepper; `None` while the receiver has not reported the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone2Stepper {
    pub control: ControlId,
    pub label: Text,
    pub decibels: Option<i8>,
    pub can_step_down: bool,
    pub can_step_up: bool,
}

impl Zone2Stepper {
    fn new(
        control: ControlId,
        label: Text,
        decibels: Option<i8>,
        range: &RangeInclusive<i8>,
    ) -> Self {
        Self {
            control,
            label,
            decibels,
            can_step_down: decibels.is_some_and(|level| level > *range.start()),
            can_step_up: decibels.is_some_and(|level| level < *range.end()),
        }
    }

    /// The action for one step from the reported value; `None` while it is unknown.
    pub fn step(&self, up: bool) -> Option<Action> {
        let step = if up { 1 } else { -1 };
        let decibels = self.decibels? + step;
        let action = match self.control {
            ControlId::Zone2Bass => Action::Zone2Bass(decibels),
            ControlId::Zone2Treble => Action::Zone2Treble(decibels),
            ControlId::Zone2ChannelLevel(channel) => {
                Action::Zone2ChannelLevel { channel, decibels }
            }
            _ => return None,
        };
        Some(action)
    }
}

/// Bass, treble, front left, front right.
pub fn zone2_steppers(settings: &Zone2Settings) -> [Zone2Stepper; 4] {
    [
        Zone2Stepper::new(
            ControlId::Zone2Bass,
            Text::Bass,
            settings.bass,
            &ZONE2_BASS_TREBLE_DECIBELS,
        ),
        Zone2Stepper::new(
            ControlId::Zone2Treble,
            Text::Treble,
            settings.treble,
            &ZONE2_BASS_TREBLE_DECIBELS,
        ),
        Zone2Stepper::new(
            ControlId::Zone2ChannelLevel(Zone2Channel::FrontLeft),
            Text::FrontLeft,
            settings.front_left,
            &ZONE2_CHANNEL_LEVEL_DECIBELS,
        ),
        Zone2Stepper::new(
            ControlId::Zone2ChannelLevel(Zone2Channel::FrontRight),
            Text::FrontRight,
            settings.front_right,
            &ZONE2_CHANNEL_LEVEL_DECIBELS,
        ),
    ]
}

/// The read-only settings the receiver reported, in card order.
pub fn zone2_setting_rows(settings: &Zone2Settings) -> Vec<DetailRow> {
    let switch = |on: bool| if on { Text::On } else { Text::Off };
    let rows = [
        (
            Text::Zone2Channels,
            settings.channels.map(|channels| match channels {
                Zone2Channels::Stereo => Text::Stereo,
                Zone2Channels::Mono => Text::Mono,
            }),
        ),
        (Text::HighPassFilter, settings.high_pass.map(switch)),
        (
            Text::HdmiAudio,
            settings.hdmi_audio.map(|audio| match audio {
                Zone2HdmiAudio::Through => Text::Through,
                Zone2HdmiAudio::Pcm => Text::Pcm,
            }),
        ),
        (
            Text::AutoStandby,
            settings.auto_standby.map(|standby| match standby {
                Zone2AutoStandby::TwoHours => Text::TwoHours,
                Zone2AutoStandby::FourHours => Text::FourHours,
                Zone2AutoStandby::EightHours => Text::EightHours,
                Zone2AutoStandby::Off => Text::Off,
            }),
        ),
    ];
    rows.into_iter()
        .filter_map(|(label, value)| {
            value.map(|value| DetailRow {
                label,
                value: Some(value),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_step_sets_the_neighbouring_value() {
        let settings = Zone2Settings {
            treble: Some(3),
            front_right: Some(-1),
            ..Zone2Settings::default()
        };
        let [bass, treble, _, right] = zone2_steppers(&settings);
        assert_eq!(treble.step(false), Some(Action::Zone2Treble(2)));
        assert_eq!(
            right.step(true),
            Some(Action::Zone2ChannelLevel {
                channel: Zone2Channel::FrontRight,
                decibels: 0
            })
        );
        assert_eq!(bass.step(true), None);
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
