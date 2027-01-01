//! The graphic EQ as an application shows it: why it cannot be set now, which speakers a curve can be
//! set for, and which of the told curves count.

use denon_protocol::{
    DeviceDetail, DeviceDetailKind, EqualizerBands, EqualizerSpeakers, EqualizerTarget,
    KnownChannel, KnownMultEqMode, MultEqMode, ReceiverState, SoundDetailKind, Source,
    SpeakerCurves, equalizer_targets,
};

use crate::refusal::{SettingRefusal, missing_offer};

/// What the receiver may keep curves of its own for; not measured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EqualizerPlace {
    source: Option<Source>,
    speaker_preset: Option<DeviceDetail>,
    dirac_slot: Option<Option<u8>>,
}

impl EqualizerPlace {
    pub fn of(state: &ReceiverState) -> Self {
        let details = &state.device.details;
        Self {
            source: state.main.source.clone(),
            speaker_preset: details.get(&DeviceDetailKind::SpeakerPreset).copied(),
            dirac_slot: state.audio.dirac_active_slot,
        }
    }
}

/// Why the receiver would not take a change of the graphic EQ now. With Dirac on it ignored
/// switching the EQ on (X3800H, 2026-10-25 and 2026-11-15), and so it did with MultEQ on (X3600H,
/// 2027-01-01). The main zone is inferred: with it off the receiver ignored sets of other settings
/// (2026-12-23).
pub fn graphic_eq_refusal(state: &ReceiverState) -> Option<SettingRefusal> {
    if state.main.power == Some(false) {
        return Some(SettingRefusal::MainZoneOff);
    }
    let audio = &state.audio;
    if matches!(audio.dirac_active_slot, Some(Some(_))) {
        return Some(SettingRefusal::DiracOn);
    }
    let mult_eq_off = MultEqMode::Known(KnownMultEqMode::Off);
    let mult_eq = audio.mult_eq.as_ref();
    if mult_eq.is_some_and(|mode| *mode != mult_eq_off) {
        return Some(SettingRefusal::MultEqOn);
    }
    missing_offer(audio, SoundDetailKind::GraphicEq)
}

/// What a curve can be set for among the speakers of the receiver's layout, as far as it told a
/// curve of them.
pub fn offered_equalizer_targets(
    state: &ReceiverState,
    speakers: EqualizerSpeakers,
) -> Vec<EqualizerTarget> {
    let target_of = |label: &str| match speakers {
        EqualizerSpeakers::All => Some(EqualizerTarget::All),
        EqualizerSpeakers::LeftRight => equalizer_targets(label).group,
        EqualizerSpeakers::Each => equalizer_targets(label).channel,
    };
    let mut targets: Vec<EqualizerTarget> = speaker_labels(state)
        .into_iter()
        .filter_map(target_of)
        .filter(|target| state.speaker_curves(*target).is_some())
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

/// The curves in `told` of the speakers in the receiver's layout, front left first; those of its
/// other speakers when none is there.
pub fn shown_equalizer_curves(state: &ReceiverState, told: &SpeakerCurves) -> Vec<EqualizerBands> {
    let speakers = speakers_with_a_curve(state);
    let curves = |is_shown: &dyn Fn(KnownChannel) -> bool| -> Vec<EqualizerBands> {
        let shown = told.curves.iter().filter(|(channel, _)| is_shown(*channel));
        shown.map(|(_, curve)| *curve).collect()
    };
    let present = curves(&|channel| speakers.contains(&channel));
    if present.is_empty() {
        return curves(&|_| true);
    }
    present
}

/// The names under which the receiver tells the curves of its speakers: for a single surround back
/// speaker those of the pair.
fn speakers_with_a_curve(state: &ReceiverState) -> Vec<KnownChannel> {
    let names = |label: &str| {
        let targets = equalizer_targets(label);
        let named = targets.channel.or(targets.group);
        named.map(EqualizerTarget::channels).unwrap_or_default()
    };
    speaker_labels(state).into_iter().flat_map(names).collect()
}

/// The speakers of the receiver's layout; every one the program knows without it.
fn speaker_labels(state: &ReceiverState) -> Vec<&'static str> {
    match &state.speaker_map {
        Some(map) => map.active_speakers.iter().map(|cell| cell.label).collect(),
        None => KnownChannel::ALL
            .iter()
            .map(|channel| channel.token())
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use denon_protocol::{
        Availability, ChannelCell, ChannelPresence, CrossoverGroup, SetupEntry, SetupValue,
        SetupValueKind, SpeakerMap,
    };

    use super::*;

    const FLAT: &str = "500:500:500:500:500:500:500:500:500";
    const RAISED: &str = "510:500:500:500:500:500:500:500:500";
    const FRONT: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Front);
    const CENTER: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Center);

    fn state_with(labels: &[&'static str], curves: &[(&str, &str)]) -> ReceiverState {
        let cell = |label: &&'static str| ChannelCell {
            label,
            index: 0,
            row: 0,
            column: 0,
            presence: ChannelPresence::Active,
        };
        let entry = |(name, value): &(&str, &str)| SetupEntry {
            name: (*name).to_owned(),
            value: (*value).to_owned(),
        };
        let mut state = ReceiverState {
            speaker_map: Some(SpeakerMap {
                input_signal: Vec::new(),
                active_speakers: labels.iter().map(cell).collect(),
                skipped_entries: 0,
            }),
            ..ReceiverState::default()
        };
        let curves = SetupValue::List(curves.iter().map(entry).collect());
        state
            .setup_values
            .insert(SetupValueKind::EqualizerCurvesOfEach, curves);
        state
    }

    #[test]
    fn each_hindrance_is_named_the_most_general_first() {
        let mut state = ReceiverState::default();
        assert_eq!(graphic_eq_refusal(&state), None);
        let offers = &mut state.audio.sound_detail_availability;
        offers.insert(SoundDetailKind::GraphicEq, Availability::NotAvailable);
        assert_eq!(graphic_eq_refusal(&state), Some(SettingRefusal::NotOffered));
        for (mode, expected) in [
            (KnownMultEqMode::Off, SettingRefusal::NotOffered),
            (KnownMultEqMode::Flat, SettingRefusal::MultEqOn),
        ] {
            state.audio.mult_eq = Some(MultEqMode::Known(mode));
            assert_eq!(graphic_eq_refusal(&state), Some(expected), "{mode:?}");
        }
        state.audio.dirac_active_slot = Some(None);
        assert_eq!(graphic_eq_refusal(&state), Some(SettingRefusal::MultEqOn));
        state.audio.dirac_active_slot = Some(Some(2));
        assert_eq!(graphic_eq_refusal(&state), Some(SettingRefusal::DiracOn));
        state.main.power = Some(false);
        assert_eq!(
            graphic_eq_refusal(&state),
            Some(SettingRefusal::MainZoneOff)
        );
    }

    #[test]
    fn only_speakers_of_the_layout_with_a_told_curve_are_offered() {
        let told = [("FL", FLAT), ("FR", FLAT), ("CEN", FLAT), ("SL", FLAT)];
        let state = state_with(&["FL", "FR", "C", "SW", "TFL"], &told);
        let offered = |speakers| offered_equalizer_targets(&state, speakers);
        assert_eq!(offered(EqualizerSpeakers::All), [EqualizerTarget::All]);
        assert_eq!(offered(EqualizerSpeakers::LeftRight), [FRONT, CENTER]);
        let each = [
            KnownChannel::FrontLeft,
            KnownChannel::FrontRight,
            KnownChannel::Center,
        ];
        assert_eq!(
            offered(EqualizerSpeakers::Each),
            each.map(EqualizerTarget::Channel)
        );
    }

    #[test]
    fn the_curve_of_a_speaker_that_is_not_there_is_not_shown() {
        let told = [("FL", FLAT), ("FR", FLAT), ("SL", RAISED)];
        let all = |state: &ReceiverState| {
            let told = state.speaker_curves(EqualizerTarget::All).unwrap();
            shown_equalizer_curves(state, &told)
        };
        assert_eq!(all(&state_with(&["FL", "FR"], &told)), [[0; 9]; 2]);
        assert_eq!(all(&state_with(&["FL", "FR", "SL"], &told)).len(), 3);
        assert_eq!(all(&state_with(&["SW"], &told)).len(), 3);
    }
}
