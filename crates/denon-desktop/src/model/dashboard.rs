//! What the dashboard shows: only the controls that apply now.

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
