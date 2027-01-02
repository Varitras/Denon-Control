//! What the dashboard shows: only the controls that apply now.

use denon_core::{
    AudioState, DeviceDetail, DeviceDetailKind, NO_RESOLUTION, NO_SAMPLE_RATE, SignalState, Zone,
    is_empty_channel_layout,
};
use serde::{Deserialize, Serialize};

use super::device::DeviceModel;
use super::layout::{SignalValue, TabLayout};
use crate::text::Text;

/// The dashboard's tabs; the window remembers the last one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardTab {
    #[default]
    Listen,
    Sound,
    Signal,
    Zone2,
    Device,
    /// The parts the user collected from the other tabs; not a receiver tab, so not in `ALL`.
    Home,
}

impl DashboardTab {
    pub const ALL: [Self; 5] = [
        Self::Listen,
        Self::Sound,
        Self::Signal,
        Self::Zone2,
        Self::Device,
    ];
    pub fn title(self) -> Text {
        match self {
            Self::Listen => Text::TabListen,
            Self::Sound => Text::TabSound,
            Self::Signal => Text::TabSignal,
            Self::Zone2 => Text::TabZone2,
            Self::Device => Text::TabDevice,
            Self::Home => Text::TabHome,
        }
    }
}

/// The tabs `model` offers: zone 2 only on a receiver with a second zone.
pub fn tabs_for(model: &DeviceModel) -> Vec<DashboardTab> {
    let has_zone2 = model.zone_available(Zone::Zone2);
    DashboardTab::ALL
        .into_iter()
        .filter(|tab| *tab != DashboardTab::Zone2 || has_zone2)
        .collect()
}

/// `chosen` where the layout has it, else its first tab (a remembered zone 2 tab on a receiver
/// without zone 2, a tab the user hid).
pub fn shown_tab(chosen: DashboardTab, layout: &[TabLayout]) -> DashboardTab {
    let tabs = || layout.iter().map(|tab| tab.tab);
    if tabs().any(|tab| tab == chosen) {
        return chosen;
    }
    tabs().next().unwrap_or_default()
}

/// The receiver's words for "no signal" are not values to read.
fn means_no_signal(value: &str) -> bool {
    value == NO_SAMPLE_RATE || value == NO_RESOLUTION || is_empty_channel_layout(value)
}

/// What arrives, for the line on the Listen tab: the known values only, each with what it is.
pub fn signal_line(signal: &SignalState) -> Vec<(SignalValue, &str)> {
    [
        (SignalValue::InputFormat, &signal.input_format),
        (SignalValue::SampleRate, &signal.sample_rate),
        (SignalValue::ChannelLayout, &signal.channel_layout),
        (SignalValue::OutputResolution, &signal.output_resolution),
    ]
    .into_iter()
    .filter_map(|(kind, value)| Some((kind, value.as_deref()?)))
    .filter(|(_, value)| !means_no_signal(value))
    .collect()
}

/// The signal values as status chips; `None` is a value not known yet, a "no signal" value is
/// left out.
pub fn signal_chips(signal: &SignalState) -> Vec<(SignalValue, Option<&str>)> {
    [
        (SignalValue::InputFormat, &signal.input_format),
        (SignalValue::SampleRate, &signal.sample_rate),
        (SignalValue::ChannelLayout, &signal.channel_layout),
        (SignalValue::InputResolution, &signal.input_resolution),
        (SignalValue::OutputResolution, &signal.output_resolution),
    ]
    .into_iter()
    .map(|(label, value)| (label, value.as_deref()))
    .filter(|(_, value)| !value.is_some_and(means_no_signal))
    .collect()
}

/// Which headphones play the main zone's sound; none while it is off.
pub fn connected_headphones(model: &DeviceModel) -> Vec<Text> {
    if model.zone_is_on(Zone::Main) == Some(false) {
        return Vec::new();
    }
    let state = &model.state;
    let bluetooth = state
        .device
        .details
        .get(&DeviceDetailKind::BluetoothHeadphones);
    [
        (
            state.audio.headphones_plugged == Some(true),
            Text::HeadphonesPluggedIn,
        ),
        (
            bluetooth == Some(&DeviceDetail::BluetoothHeadphones(true))
                && !state.device.headphones_searched,
            Text::BluetoothHeadphonesConnected,
        ),
    ]
    .into_iter()
    .filter_map(|(is_connected, name)| is_connected.then_some(name))
    .collect()
}

/// The receiver ignores bass and treble while tone control is off; unknown keeps them.
pub fn shows_tone_levels(audio: &AudioState) -> bool {
    audio.tone_control != Some(false)
}

/// Without a calibration the Audyssey values cannot change; one sentence says so instead.
pub fn shows_audyssey_values(audio: &AudioState) -> bool {
    audio.audyssey_calibrated != Some(false)
}

/// Volume, mute, source, quick select and timer of zone 2 do not apply while it is off; its
/// tone and levels do (the receiver takes them, measured 2026-10-25).
pub fn shows_zone2_controls(model: &DeviceModel) -> bool {
    model.zone_is_on(Zone::Zone2) != Some(false)
}

#[cfg(test)]
mod tests {
    use denon_core::{
        AudioState, ConnectionState, NO_RESOLUTION, NO_SAMPLE_RATE, ReceiverState, SignalState,
        Snapshot,
    };

    use crate::model::device::DeviceModel;

    use super::*;

    /// The line once read "PCM ZERO · NON · 2/0/.0 · 1080p50"; `NON` is the
    /// receiver's "no signal" sample rate, not a value to read.
    #[test]
    fn the_signal_line_leaves_out_a_missing_sample_rate() {
        let signal = SignalState {
            input_format: Some("PCM ZERO".to_owned()),
            sample_rate: Some(NO_SAMPLE_RATE.to_owned()),
            channel_layout: Some("2/0/.0".to_owned()),
            output_resolution: Some("1080p50".to_owned()),
            ..SignalState::default()
        };
        assert_eq!(
            signal_line(&signal),
            vec![
                (SignalValue::InputFormat, "PCM ZERO"),
                (SignalValue::ChannelLayout, "2/0/.0"),
                (SignalValue::OutputResolution, "1080p50"),
            ]
        );
    }

    /// "Eingangsauflösung ---" once read as a value; `---` is the receiver's
    /// "no video signal".
    #[test]
    fn the_signal_line_leaves_out_a_missing_resolution() {
        let signal = SignalState {
            input_format: Some("PCM".to_owned()),
            output_resolution: Some(NO_RESOLUTION.to_owned()),
            ..SignalState::default()
        };
        assert_eq!(
            signal_line(&signal),
            vec![(SignalValue::InputFormat, "PCM")]
        );
    }

    #[test]
    fn an_empty_channel_layout_is_not_shown() {
        let signal = SignalState {
            input_format: Some("PCM".to_owned()),
            channel_layout: Some(" / /.0".to_owned()),
            ..SignalState::default()
        };
        assert_eq!(
            signal_line(&signal),
            vec![(SignalValue::InputFormat, "PCM")]
        );
        let shown = signal_chips(&signal);
        assert!(!shown.contains(&(SignalValue::ChannelLayout, Some(" / /.0"))));
    }

    #[test]
    fn signal_chips_leave_out_values_that_mean_no_signal() {
        let signal = SignalState {
            input_format: Some("PCM".to_owned()),
            sample_rate: Some(NO_SAMPLE_RATE.to_owned()),
            input_resolution: Some(NO_RESOLUTION.to_owned()),
            output_resolution: Some("1080p50".to_owned()),
            ..SignalState::default()
        };
        assert_eq!(
            signal_chips(&signal),
            vec![
                (SignalValue::InputFormat, Some("PCM")),
                (SignalValue::ChannelLayout, None),
                (SignalValue::OutputResolution, Some("1080p50")),
            ]
        );
    }

    #[test]
    fn tone_levels_are_hidden_while_tone_control_is_off() {
        let mut audio = AudioState::default();
        assert!(shows_tone_levels(&audio), "unknown keeps them");
        audio.tone_control = Some(false);
        assert!(!shows_tone_levels(&audio));
        audio.tone_control = Some(true);
        assert!(shows_tone_levels(&audio));
    }

    #[test]
    fn audyssey_values_are_hidden_without_a_calibration() {
        let mut audio = AudioState::default();
        assert!(shows_audyssey_values(&audio), "unknown keeps them");
        audio.audyssey_calibrated = Some(false);
        assert!(!shows_audyssey_values(&audio));
    }

    #[test]
    fn zone2_controls_are_hidden_while_zone2_is_off() {
        let snapshot = Snapshot {
            connection: ConnectionState::Online,
            state: ReceiverState::default(),
            capabilities: None,
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        };
        let mut model = DeviceModel::from_snapshot("Test", snapshot);
        assert!(shows_zone2_controls(&model), "unknown keeps them");
        model.state.zone2.power = Some(false);
        assert!(!shows_zone2_controls(&model));
        model.state.zone2.power = Some(true);
        assert!(shows_zone2_controls(&model));
    }
}
