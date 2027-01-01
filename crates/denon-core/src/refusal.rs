//! Which settings the receiver would not take now, and why. It ignores such a set without a word, so
//! an application asks here first and says the reason in its own words.

use denon_protocol::{
    AudioState, AudysseySettingKind, Availability, DeviceDetail, DeviceDetailKind, DeviceSettings,
    ReceiverState, SetupValue, SetupValueKind, SoundDetailKind, is_all_zone_stereo_mode,
    starts_all_zone_stereo,
};

use crate::graphic_eq::graphic_eq_refusal;

/// Why the receiver would not take a change of a setting now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingRefusal {
    MainZoneOff,
    /// A Dirac filter is on.
    DiracOn,
    MultEqOn,
    HeadphonesMissing,
    /// The receiver says that it does not offer the setting with the present signal or sound mode.
    NotOffered,
    BluetoothTransmitterOff,
    /// The receiver still looks for the Bluetooth headphones and ignores a disconnection until it
    /// found them.
    HeadphonesSearched,
}

/// Why the receiver would not take a change of `kind` now.
pub fn sound_detail_refusal(
    state: &ReceiverState,
    kind: SoundDetailKind,
) -> Option<SettingRefusal> {
    if kind == SoundDetailKind::GraphicEq {
        return graphic_eq_refusal(state);
    }
    missing_offer(&state.audio, kind)
}

/// What the receiver itself says about `kind`. Unknown availability gives no reason: some details
/// have none to read.
pub fn missing_offer(audio: &AudioState, kind: SoundDetailKind) -> Option<SettingRefusal> {
    let offer = audio.sound_detail_availability.get(&kind);
    let is_offered = offer.is_none_or(|offer| *offer == Availability::Available);
    let reason = match kind {
        SoundDetailKind::HeadphoneEq => SettingRefusal::HeadphonesMissing,
        _ => SettingRefusal::NotOffered,
    };
    (!is_offered).then_some(reason)
}

/// Why the receiver would not take a change of `kind` now. An unknown state gives no reason.
pub fn device_detail_refusal(
    device: &DeviceSettings,
    kind: DeviceDetailKind,
) -> Option<SettingRefusal> {
    let needs_transmitter = matches!(
        kind,
        DeviceDetailKind::BluetoothOutput | DeviceDetailKind::BluetoothHeadphones
    );
    let transmitter = device.details.get(&DeviceDetailKind::BluetoothTransmitter);
    let is_off = transmitter == Some(&DeviceDetail::BluetoothTransmitter(false));
    if needs_transmitter && is_off {
        return Some(SettingRefusal::BluetoothTransmitterOff);
    }
    let is_searched = kind == DeviceDetailKind::BluetoothHeadphones && device.headphones_searched;
    is_searched.then_some(SettingRefusal::HeadphonesSearched)
}

/// Why the receiver would not take a change of an Audyssey value now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudysseyRefusal {
    NotCalibrated,
    DynamicEqOff,
}

/// Why the receiver would not take a change of `kind` now; whether the model takes it at all is the
/// encoder's to say. Without an answer of the web page the calibration is not known and gives no
/// reason.
pub fn audyssey_refusal(
    state: &ReceiverState,
    kind: AudysseySettingKind,
) -> Option<AudysseyRefusal> {
    let audio = &state.audio;
    if audio.audyssey_calibrated == Some(false) {
        return Some(AudysseyRefusal::NotCalibrated);
    }
    let needs_dynamic_eq = kind == AudysseySettingKind::ReferenceLevel;
    let is_off = audio.dynamic_eq == Some(false);
    (needs_dynamic_eq && is_off).then_some(AudysseyRefusal::DynamicEqOff)
}

/// Whether the receiver takes a channel level step: with a Dirac filter on it ignored one without an
/// echo (X3800H, 2026-12-24).
pub fn takes_channel_levels(state: &ReceiverState) -> bool {
    !matches!(state.audio.dirac_active_slot, Some(Some(_)))
}

/// Whether All Zone Stereo runs, during which the receiver takes no sound mode (X3800H, 2026-12-20).
/// The sound mode tells it on a receiver not asked for the setting yet.
pub fn all_zone_stereo_runs(state: &ReceiverState) -> bool {
    let kind = SetupValueKind::AllZoneStereo;
    let told = state.setup_values.get(&kind).and_then(SetupValue::single);
    let is_told = told.is_some_and(|value| starts_all_zone_stereo(kind, value));
    let mode = state.audio.sound_mode.as_ref();
    is_told || mode.is_some_and(is_all_zone_stereo_mode)
}

#[cfg(test)]
mod tests {
    use denon_protocol::{ALL_ZONE_STEREO_MODE, SoundMode};

    use super::*;

    fn offering(kind: SoundDetailKind, offer: Availability) -> ReceiverState {
        let mut state = ReceiverState::default();
        state.audio.sound_detail_availability.insert(kind, offer);
        state
    }

    fn with_transmitter(on: bool) -> DeviceSettings {
        let mut device = DeviceSettings::default();
        let transmitter = DeviceDetail::BluetoothTransmitter(on);
        device.details.insert(transmitter.kind(), transmitter);
        device
    }

    #[test]
    fn a_sound_detail_the_receiver_does_not_offer_is_refused() {
        let kind = SoundDetailKind::CinemaEq;
        for (offer, expected) in [
            (Availability::Available, None),
            (
                Availability::NotAdjustable,
                Some(SettingRefusal::NotOffered),
            ),
            (Availability::NotAvailable, Some(SettingRefusal::NotOffered)),
        ] {
            let state = offering(kind, offer);
            assert_eq!(sound_detail_refusal(&state, kind), expected, "{offer:?}");
        }
        let untold = ReceiverState::default();
        assert_eq!(sound_detail_refusal(&untold, kind), None);
    }

    #[test]
    fn the_headphone_equalizer_waits_for_headphones() {
        let kind = SoundDetailKind::HeadphoneEq;
        let state = offering(kind, Availability::NotAdjustable);
        let reason = Some(SettingRefusal::HeadphonesMissing);
        assert_eq!(sound_detail_refusal(&state, kind), reason);
    }

    #[test]
    fn bluetooth_settings_need_the_transmitter() {
        let off = Some(SettingRefusal::BluetoothTransmitterOff);
        for (kind, expected) in [
            (DeviceDetailKind::BluetoothOutput, off),
            (DeviceDetailKind::BluetoothHeadphones, off),
            (DeviceDetailKind::BluetoothTransmitter, None),
            (DeviceDetailKind::HdmiMonitor, None),
        ] {
            let refusal = |device: &DeviceSettings| device_detail_refusal(device, kind);
            assert_eq!(refusal(&with_transmitter(false)), expected, "{kind:?}");
            assert_eq!(refusal(&with_transmitter(true)), None, "{kind:?}");
            assert_eq!(refusal(&DeviceSettings::default()), None, "{kind:?}");
        }
    }

    #[test]
    fn headphones_still_searched_cannot_be_disconnected() {
        let searching = DeviceSettings {
            headphones_searched: true,
            ..with_transmitter(true)
        };
        let refusal = |kind| device_detail_refusal(&searching, kind);
        let searched = Some(SettingRefusal::HeadphonesSearched);
        assert_eq!(refusal(DeviceDetailKind::BluetoothHeadphones), searched);
        assert_eq!(refusal(DeviceDetailKind::BluetoothOutput), None);
    }

    #[test]
    fn only_the_reference_level_needs_dynamic_eq() {
        let mut state = ReceiverState::default();
        let reference = AudysseySettingKind::ReferenceLevel;
        let others = [
            AudysseySettingKind::DynamicEq,
            AudysseySettingKind::DynamicVolume,
            AudysseySettingKind::MultEq,
        ];
        for (dynamic_eq, expected) in [
            (None, None),
            (Some(true), None),
            (Some(false), Some(AudysseyRefusal::DynamicEqOff)),
        ] {
            state.audio.dynamic_eq = dynamic_eq;
            assert_eq!(audyssey_refusal(&state, reference), expected);
            let refusals = others.map(|kind| audyssey_refusal(&state, kind));
            assert_eq!(refusals, [None; 3], "{dynamic_eq:?}");
        }
        state.audio.audyssey_calibrated = Some(true);
        let off = Some(AudysseyRefusal::DynamicEqOff);
        assert_eq!(audyssey_refusal(&state, reference), off);
    }

    #[test]
    fn audyssey_needs_a_calibration_before_anything_else() {
        let mut state = ReceiverState::default();
        state.audio.dynamic_eq = Some(false);
        state.audio.audyssey_calibrated = Some(false);
        for kind in [
            AudysseySettingKind::DynamicEq,
            AudysseySettingKind::DynamicVolume,
            AudysseySettingKind::MultEq,
            AudysseySettingKind::ReferenceLevel,
        ] {
            let refusal = audyssey_refusal(&state, kind);
            assert_eq!(refusal, Some(AudysseyRefusal::NotCalibrated), "{kind:?}");
        }
    }

    #[test]
    fn channel_levels_stand_still_while_a_dirac_filter_is_on() {
        let mut state = ReceiverState::default();
        for (slot, takes) in [(None, true), (Some(None), true), (Some(Some(1)), false)] {
            state.audio.dirac_active_slot = slot;
            assert_eq!(takes_channel_levels(&state), takes, "{slot:?}");
        }
    }

    #[test]
    fn all_zone_stereo_is_told_by_its_setting_or_the_sound_mode() {
        let mut state = ReceiverState::default();
        assert!(!all_zone_stereo_runs(&state));
        state.audio.sound_mode = Some(SoundMode::Unknown(ALL_ZONE_STEREO_MODE.to_owned()));
        assert!(all_zone_stereo_runs(&state));
        state.audio.sound_mode = None;
        for (value, runs) in [("OFF", false), ("ON", true)] {
            let value = SetupValue::Single(value.to_owned());
            state
                .setup_values
                .insert(SetupValueKind::AllZoneStereo, value);
            assert_eq!(all_zone_stereo_runs(&state), runs);
        }
    }
}
