//! What the dashboard shows: only the controls that apply now.

use denon_core::{AudioState, Zone};

use super::device::DeviceModel;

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
    use denon_core::{AudioState, ConnectionState, ReceiverState, Snapshot};

    use crate::model::device::DeviceModel;

    use super::*;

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
        };
        let mut model = DeviceModel::from_snapshot("Test", snapshot);
        assert!(shows_zone2_controls(&model), "unknown keeps them");
        model.state.zone2.power = Some(false);
        assert!(!shows_zone2_controls(&model));
        model.state.zone2.power = Some(true);
        assert!(shows_zone2_controls(&model));
    }
}
