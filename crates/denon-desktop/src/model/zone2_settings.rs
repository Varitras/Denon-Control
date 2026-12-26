//! Steppers and rows for the zone 2 card from the zone 2 settings; the UI only translates and
//! draws them.

use std::ops::RangeInclusive;

use denon_core::{
    SETTABLE_ZONE2_SETTINGS, ZONE2_BASS_TREBLE_DECIBELS, ZONE2_CHANNEL_LEVEL_DECIBELS,
    Zone2AutoStandby, Zone2Channel, Zone2Channels, Zone2HdmiAudio, Zone2Setting, Zone2Settings,
};

use crate::model::action::{Action, ControlId};
use crate::model::device_details::DetailRow;
use crate::model::layout::{ItemId, Zone2Row};
use crate::model::setting_control::{SWITCH_STATES, choices};
use crate::model::steps::{Neighbours, whole_decibels};
use crate::text::Text;

/// What a zone 2 stepper sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone2StepTarget {
    Bass,
    Treble,
    ChannelLevel(Zone2Channel),
}

impl Zone2StepTarget {
    pub fn row(self) -> Zone2Row {
        match self {
            Self::Bass => Zone2Row::Bass,
            Self::Treble => Zone2Row::Treble,
            Self::ChannelLevel(Zone2Channel::FrontLeft) => Zone2Row::FrontLeft,
            Self::ChannelLevel(Zone2Channel::FrontRight) => Zone2Row::FrontRight,
        }
    }

    pub fn control(self) -> ControlId {
        match self {
            Self::Bass => ControlId::Zone2Bass,
            Self::Treble => ControlId::Zone2Treble,
            Self::ChannelLevel(channel) => ControlId::Zone2ChannelLevel(channel),
        }
    }

    fn action(self, decibels: i8) -> Action {
        match self {
            Self::Bass => Action::Zone2Bass(decibels),
            Self::Treble => Action::Zone2Treble(decibels),
            Self::ChannelLevel(channel) => Action::Zone2ChannelLevel { channel, decibels },
        }
    }
}

/// One 1 dB stepper; `None` while the receiver has not reported the value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Zone2Stepper {
    pub target: Zone2StepTarget,
    pub label: Text,
    pub decibels: Option<i8>,
    pub can_step_down: bool,
    pub can_step_up: bool,
    neighbours: Neighbours<i8>,
}

impl Zone2Stepper {
    fn new(
        target: Zone2StepTarget,
        label: Text,
        decibels: Option<i8>,
        range: &RangeInclusive<i8>,
    ) -> Self {
        let neighbours = whole_decibels(decibels, range);
        Self {
            target,
            label,
            decibels,
            can_step_down: neighbours.down.is_some(),
            can_step_up: neighbours.up.is_some(),
            neighbours,
        }
    }

    /// The action for one step from the reported value; `None` while it is unknown.
    pub fn step(&self, up: bool) -> Option<Action> {
        let decibels = self.neighbours.chosen(up, !up)?;
        Some(self.target.action(decibels))
    }
}

/// Bass, treble, front left, front right.
pub fn zone2_steppers(settings: &Zone2Settings) -> [Zone2Stepper; 4] {
    [
        Zone2Stepper::new(
            Zone2StepTarget::Bass,
            Text::Bass,
            settings.bass,
            &ZONE2_BASS_TREBLE_DECIBELS,
        ),
        Zone2Stepper::new(
            Zone2StepTarget::Treble,
            Text::Treble,
            settings.treble,
            &ZONE2_BASS_TREBLE_DECIBELS,
        ),
        Zone2Stepper::new(
            Zone2StepTarget::ChannelLevel(Zone2Channel::FrontLeft),
            Text::FrontLeft,
            settings.front_left,
            &ZONE2_CHANNEL_LEVEL_DECIBELS,
        ),
        Zone2Stepper::new(
            Zone2StepTarget::ChannelLevel(Zone2Channel::FrontRight),
            Text::FrontRight,
            settings.front_right,
            &ZONE2_CHANNEL_LEVEL_DECIBELS,
        ),
    ]
}

/// The choice settings the receiver reported, in card order.
pub fn zone2_setting_rows(settings: &Zone2Settings) -> Vec<DetailRow> {
    [
        choice_row(
            ItemId::Zone2Setting(Zone2Row::Channels),
            Text::Zone2Channels,
            settings.channels,
            Zone2Channels::ALL,
            Zone2Setting::Channels,
            channels_text,
        ),
        choice_row(
            ItemId::Zone2Setting(Zone2Row::HighPass),
            Text::HighPassFilter,
            settings.high_pass,
            SWITCH_STATES,
            Zone2Setting::HighPass,
            switch_text,
        ),
        choice_row(
            ItemId::Zone2Setting(Zone2Row::HdmiAudio),
            Text::HdmiAudio,
            settings.hdmi_audio,
            Zone2HdmiAudio::ALL,
            Zone2Setting::HdmiAudio,
            hdmi_audio_text,
        ),
        choice_row(
            ItemId::Zone2Setting(Zone2Row::AutoStandby),
            Text::AutoStandby,
            settings.auto_standby,
            Zone2AutoStandby::ALL,
            Zone2Setting::AutoStandby,
            auto_standby_text,
        ),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `None` while the receiver has not reported the value.
fn choice_row<V: Copy + PartialEq>(
    item: ItemId,
    label: Text,
    current: Option<V>,
    candidates: impl IntoIterator<Item = V>,
    setting: fn(V) -> Zone2Setting,
    text: fn(V) -> Text,
) -> Option<DetailRow> {
    let current = current?;
    let kind = setting(current).kind();
    let is_settable = SETTABLE_ZONE2_SETTINGS.contains(&kind);
    let choices = if is_settable {
        choices(candidates, current, text, |value| {
            Action::SetZone2Setting(setting(value))
        })
    } else {
        Vec::new()
    };
    Some(DetailRow {
        item,
        label,
        value: Some(text(current)),
        control: is_settable.then_some(ControlId::Zone2Setting(kind)),
        choices,
        needs: None,
    })
}

pub(crate) fn channels_text(channels: Zone2Channels) -> Text {
    match channels {
        Zone2Channels::Stereo => Text::Stereo,
        Zone2Channels::Mono => Text::Mono,
    }
}

pub(crate) fn switch_text(on: bool) -> Text {
    if on { Text::On } else { Text::Off }
}

pub(crate) fn hdmi_audio_text(audio: Zone2HdmiAudio) -> Text {
    match audio {
        Zone2HdmiAudio::Through => Text::Through,
        Zone2HdmiAudio::Pcm => Text::Pcm,
    }
}

pub(crate) fn auto_standby_text(standby: Zone2AutoStandby) -> Text {
    match standby {
        Zone2AutoStandby::TwoHours => Text::TwoHours,
        Zone2AutoStandby::FourHours => Text::FourHours,
        Zone2AutoStandby::EightHours => Text::EightHours,
        Zone2AutoStandby::Off => Text::Off,
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{Zone2Setting, Zone2SettingKind};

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
        assert_eq!(bass.target.control(), ControlId::Zone2Bass);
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
    fn zone2_rows_offer_their_choices() {
        let settings = Zone2Settings {
            channels: Some(Zone2Channels::Stereo),
            high_pass: Some(false),
            hdmi_audio: Some(Zone2HdmiAudio::Pcm),
            auto_standby: Some(Zone2AutoStandby::TwoHours),
            ..Zone2Settings::default()
        };
        let rows = zone2_setting_rows(&settings);
        let counts: Vec<usize> = rows.iter().map(|row| row.choices.len()).collect();
        assert_eq!(counts, [2, 2, 2, 4]);
        assert_eq!(
            rows[0].control,
            Some(ControlId::Zone2Setting(Zone2SettingKind::Channels))
        );
        assert_eq!(
            rows[0].choices[1].action,
            Action::SetZone2Setting(Zone2Setting::Channels(Zone2Channels::Mono))
        );
        assert!(rows[1].choices.iter().any(|choice| choice.current
            && choice.action == Action::SetZone2Setting(Zone2Setting::HighPass(false))));
        assert_eq!(
            rows[3].choices[3].action,
            Action::SetZone2Setting(Zone2Setting::AutoStandby(Zone2AutoStandby::Off))
        );
    }

    #[test]
    fn rows_skip_unknown_values() {
        let settings = Zone2Settings {
            channels: Some(Zone2Channels::Mono),
            hdmi_audio: Some(Zone2HdmiAudio::Through),
            auto_standby: Some(Zone2AutoStandby::EightHours),
            ..Zone2Settings::default()
        };
        let shown: Vec<(Text, Option<Text>)> = zone2_setting_rows(&settings)
            .into_iter()
            .map(|row| (row.label, row.value))
            .collect();
        assert_eq!(
            shown,
            [
                (Text::Zone2Channels, Some(Text::Mono)),
                (Text::HdmiAudio, Some(Text::Through)),
                (Text::AutoStandby, Some(Text::EightHours)),
            ]
        );
    }
}
