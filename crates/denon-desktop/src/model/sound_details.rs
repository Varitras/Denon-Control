//! The Sound tab's detail rows, derived from the state; the UI only formats and draws them.

use std::ops::{Add, RangeInclusive, Sub};

use denon_core::{
    AUDIO_DELAY_MILLISECONDS, AudioState, AuroMaticMode, AuroMaticPreset, Availability,
    BASS_SYNC_LEVELS, DELAY_TIME_MILLISECONDS, DynamicCompression, EFFECT_LEVEL_DECIBELS,
    IMAX_HIGH_PASS_HERTZ, IMAX_LOW_PASS_HERTZ, ImaxAudio, ImaxMode, ImaxSubwooferOutput, Intensity,
    ReceiverState, SETTABLE_SOUND_DETAILS, SoundDetail, SoundDetailKind,
};

use crate::model::action::{Action, ControlId};
use crate::model::graphic_eq;
use crate::model::layout::ItemId;
use crate::model::setting_control::{Choice, SWITCH_STATES, Step, choices};
use crate::text::{Language, Text, tr};

#[derive(Debug, Clone, PartialEq)]
pub struct SoundDetailRow {
    pub item: ItemId,
    pub label: Text,
    pub value: SoundDetailText,
    /// `None` for the details the receiver takes no set for, and while the current mode does
    /// not let it be adjusted.
    pub control: Option<ControlId>,
    pub choices: Vec<Choice<SoundDetailText>>,
    /// The stepped numbers (Audio Delay, Bass Sync) instead of choices.
    pub step: Option<Step>,
    /// What the user can do about a value that cannot be set now; its choices are then greyed.
    pub needs: Option<Text>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundDetailText {
    Fixed(Text),
    Amount { amount: u16, unit: Unit },
    Number(u16),
}

/// Units stay untranslated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Milliseconds,
    Decibels,
    Hertz,
}

/// In `SoundDetailKind::ALL` order, only the details the receiver reported and the current mode
/// offers; unknown availability keeps a detail.
pub fn sound_detail_rows(audio: &AudioState) -> Vec<SoundDetailRow> {
    SoundDetailKind::ALL
        .iter()
        .filter_map(|kind| {
            let detail = audio.sound_details.get(kind)?;
            let availability = audio.sound_detail_availability.get(kind);
            if availability == Some(&Availability::NotAvailable) {
                return None;
            }
            let refusal = not_offered_reason(audio, *kind);
            let is_settable = SETTABLE_SOUND_DETAILS.contains(kind) && refusal.is_none();
            let needs = refusal.filter(|reason| *reason != Text::ReasonNotOfferedNow);
            Some(SoundDetailRow {
                item: ItemId::SoundDetail(*kind),
                label: label(*kind),
                value: value(detail),
                control: is_settable.then_some(ControlId::SoundDetail(*kind)),
                choices: if is_settable || needs.is_some() {
                    sound_choices(*detail)
                } else {
                    Vec::new()
                },
                step: is_settable.then(|| sound_step(*detail)).flatten(),
                needs,
            })
        })
        .collect()
}

/// Why the receiver would not take a change of `kind` now.
pub fn refusal_now(state: &ReceiverState, kind: SoundDetailKind) -> Option<Text> {
    if kind == SoundDetailKind::GraphicEq {
        return graphic_eq::refusal_now(state);
    }
    not_offered_reason(&state.audio, kind)
}

/// Unknown availability gives no reason: some details have none to read.
pub fn not_offered_reason(audio: &AudioState, kind: SoundDetailKind) -> Option<Text> {
    let offer = audio.sound_detail_availability.get(&kind);
    let is_offered = offer.is_none_or(|offer| *offer == Availability::Available);
    let reason = match kind {
        SoundDetailKind::HeadphoneEq => Text::ReasonNeedsHeadphones,
        _ => Text::ReasonNotOfferedNow,
    };
    (!is_offered).then_some(reason)
}

fn sound_choices(detail: SoundDetail) -> Vec<Choice<SoundDetailText>> {
    let candidates: Vec<SoundDetail> = match detail {
        SoundDetail::DialogueEnhancer(_) => {
            Intensity::ALL.map(SoundDetail::DialogueEnhancer).to_vec()
        }
        SoundDetail::Restorer(_) => Intensity::ALL.map(SoundDetail::Restorer).to_vec(),
        SoundDetail::DynamicCompression(_) => DynamicCompression::ALL
            .map(SoundDetail::DynamicCompression)
            .to_vec(),
        SoundDetail::LoudnessManagement(_) => {
            SWITCH_STATES.map(SoundDetail::LoudnessManagement).to_vec()
        }
        SoundDetail::CinemaEq(_) => SWITCH_STATES.map(SoundDetail::CinemaEq).to_vec(),
        SoundDetail::CenterSpread(_) => SWITCH_STATES.map(SoundDetail::CenterSpread).to_vec(),
        SoundDetail::GraphicEq(_) => SWITCH_STATES.map(SoundDetail::GraphicEq).to_vec(),
        SoundDetail::HeadphoneEq(_) => SWITCH_STATES.map(SoundDetail::HeadphoneEq).to_vec(),
        SoundDetail::SpeakerVirtualizer(_) => {
            SWITCH_STATES.map(SoundDetail::SpeakerVirtualizer).to_vec()
        }
        SoundDetail::Imax(_) => ImaxMode::ALL.map(SoundDetail::Imax).to_vec(),
        SoundDetail::ImaxAudio(_) => ImaxAudio::ALL.map(SoundDetail::ImaxAudio).to_vec(),
        SoundDetail::ImaxHighPass(_) => {
            IMAX_HIGH_PASS_HERTZ.map(SoundDetail::ImaxHighPass).to_vec()
        }
        SoundDetail::ImaxLowPass(_) => IMAX_LOW_PASS_HERTZ.map(SoundDetail::ImaxLowPass).to_vec(),
        SoundDetail::ImaxSubwooferOutput(_) => ImaxSubwooferOutput::ALL
            .map(SoundDetail::ImaxSubwooferOutput)
            .to_vec(),
        // Stepped instead, or shown only: the receiver takes no set for them.
        SoundDetail::AudioDelay(_)
        | SoundDetail::BassSync(_)
        | SoundDetail::AudysseyLfc(_)
        | SoundDetail::ContainmentAmount(_)
        | SoundDetail::NeuralX(_)
        | SoundDetail::DialogControl(_)
        | SoundDetail::EffectLevel(_)
        | SoundDetail::DelayTime(_)
        | SoundDetail::AuroMaticPreset(_)
        | SoundDetail::AuroMaticStrength(_)
        | SoundDetail::AuroMaticMode(_) => Vec::new(),
    };
    choices(
        candidates,
        detail,
        |candidate| value(&candidate),
        Action::SetSoundDetail,
    )
}

fn sound_step(detail: SoundDetail) -> Option<Step> {
    match detail {
        SoundDetail::AudioDelay(milliseconds) => Some(step(
            milliseconds,
            &AUDIO_DELAY_MILLISECONDS,
            SoundDetail::AudioDelay,
        )),
        SoundDetail::BassSync(level) => Some(step(level, &BASS_SYNC_LEVELS, SoundDetail::BassSync)),
        SoundDetail::EffectLevel(decibels) => Some(step(
            decibels,
            &EFFECT_LEVEL_DECIBELS,
            SoundDetail::EffectLevel,
        )),
        SoundDetail::DelayTime(milliseconds) => Some(step(
            milliseconds,
            &DELAY_TIME_MILLISECONDS,
            SoundDetail::DelayTime,
        )),
        // Choices instead, or shown only.
        SoundDetail::DialogueEnhancer(_)
        | SoundDetail::SpeakerVirtualizer(_)
        | SoundDetail::Imax(_)
        | SoundDetail::ImaxAudio(_)
        | SoundDetail::ImaxHighPass(_)
        | SoundDetail::ImaxLowPass(_)
        | SoundDetail::ImaxSubwooferOutput(_)
        | SoundDetail::GraphicEq(_)
        | SoundDetail::HeadphoneEq(_)
        | SoundDetail::Restorer(_)
        | SoundDetail::DynamicCompression(_)
        | SoundDetail::LoudnessManagement(_)
        | SoundDetail::CinemaEq(_)
        | SoundDetail::AudysseyLfc(_)
        | SoundDetail::ContainmentAmount(_)
        | SoundDetail::CenterSpread(_)
        | SoundDetail::NeuralX(_)
        | SoundDetail::DialogControl(_)
        | SoundDetail::AuroMaticPreset(_)
        | SoundDetail::AuroMaticStrength(_)
        | SoundDetail::AuroMaticMode(_) => None,
    }
}

/// One unit down and up, within `range`.
fn step<T>(value: T, range: &RangeInclusive<T>, detail: fn(T) -> SoundDetail) -> Step
where
    T: Copy + PartialOrd + Add<Output = T> + Sub<Output = T> + From<u8>,
{
    let one = T::from(1);
    let set = |value| Action::SetSoundDetail(detail(value));
    Step {
        down: (value > *range.start()).then(|| set(value - one)),
        up: (value < *range.end()).then(|| set(value + one)),
    }
}

pub fn label(kind: SoundDetailKind) -> Text {
    match kind {
        SoundDetailKind::DialogueEnhancer => Text::DialogueEnhancer,
        SoundDetailKind::AudioDelay => Text::AudioDelay,
        SoundDetailKind::BassSync => Text::BassSync,
        SoundDetailKind::GraphicEq => Text::GraphicEq,
        SoundDetailKind::HeadphoneEq => Text::HeadphoneEq,
        SoundDetailKind::Restorer => Text::Restorer,
        SoundDetailKind::DynamicCompression => Text::DynamicCompression,
        SoundDetailKind::LoudnessManagement => Text::LoudnessManagement,
        SoundDetailKind::CinemaEq => Text::CinemaEq,
        SoundDetailKind::AudysseyLfc => Text::AudysseyLfc,
        SoundDetailKind::ContainmentAmount => Text::ContainmentAmount,
        SoundDetailKind::CenterSpread => Text::CenterSpread,
        SoundDetailKind::SpeakerVirtualizer => Text::SpeakerVirtualizer,
        SoundDetailKind::NeuralX => Text::NeuralX,
        SoundDetailKind::DialogControl => Text::DialogControl,
        SoundDetailKind::Imax => Text::Imax,
        SoundDetailKind::ImaxAudio => Text::ImaxAudio,
        SoundDetailKind::ImaxHighPass => Text::ImaxHighPass,
        SoundDetailKind::ImaxLowPass => Text::ImaxLowPass,
        SoundDetailKind::ImaxSubwooferOutput => Text::ImaxSubwooferOutput,
        SoundDetailKind::EffectLevel => Text::EffectLevel,
        SoundDetailKind::DelayTime => Text::DelayTime,
        SoundDetailKind::AuroMaticPreset => Text::AuroMaticPreset,
        SoundDetailKind::AuroMaticStrength => Text::AuroMaticStrength,
        SoundDetailKind::AuroMaticMode => Text::AuroMaticMode,
    }
}

pub(crate) fn value(detail: &SoundDetail) -> SoundDetailText {
    let amount = |amount: u16, unit: Unit| SoundDetailText::Amount { amount, unit };
    match detail {
        SoundDetail::DialogueEnhancer(level) | SoundDetail::Restorer(level) => {
            SoundDetailText::Fixed(intensity(*level))
        }
        SoundDetail::AudioDelay(milliseconds) | SoundDetail::DelayTime(milliseconds) => {
            amount(*milliseconds, Unit::Milliseconds)
        }
        SoundDetail::ImaxHighPass(hertz) | SoundDetail::ImaxLowPass(hertz) => {
            amount(*hertz, Unit::Hertz)
        }
        SoundDetail::EffectLevel(decibels) => amount(u16::from(*decibels), Unit::Decibels),
        SoundDetail::BassSync(number)
        | SoundDetail::ContainmentAmount(number)
        | SoundDetail::DialogControl(number)
        | SoundDetail::AuroMaticStrength(number) => SoundDetailText::Number(u16::from(*number)),
        SoundDetail::DynamicCompression(level) => SoundDetailText::Fixed(match level {
            DynamicCompression::Off => Text::Off,
            DynamicCompression::Auto => Text::Automatic,
            DynamicCompression::Low => Text::CompressionLow,
            DynamicCompression::Medium => Text::CompressionMiddle,
            DynamicCompression::High => Text::CompressionHigh,
        }),
        SoundDetail::GraphicEq(on)
        | SoundDetail::LoudnessManagement(on)
        | SoundDetail::CinemaEq(on)
        | SoundDetail::HeadphoneEq(on)
        | SoundDetail::AudysseyLfc(on)
        | SoundDetail::CenterSpread(on)
        | SoundDetail::SpeakerVirtualizer(on)
        | SoundDetail::NeuralX(on) => {
            SoundDetailText::Fixed(if *on { Text::On } else { Text::Off })
        }
        SoundDetail::Imax(mode) => SoundDetailText::Fixed(match mode {
            ImaxMode::Auto => Text::Automatic,
            ImaxMode::Off => Text::Off,
        }),
        SoundDetail::ImaxAudio(audio) => SoundDetailText::Fixed(match audio {
            ImaxAudio::Auto => Text::Automatic,
            ImaxAudio::Manual => Text::Manual,
        }),
        SoundDetail::ImaxSubwooferOutput(output) => SoundDetailText::Fixed(match output {
            ImaxSubwooferOutput::LfeAndMain => Text::LfeAndMain,
            ImaxSubwooferOutput::Lfe => Text::Lfe,
        }),
        SoundDetail::AuroMaticPreset(preset) => SoundDetailText::Fixed(match preset {
            AuroMaticPreset::Small => Text::Small,
            AuroMaticPreset::Medium => Text::CompressionMiddle,
            AuroMaticPreset::Large => Text::Large,
            AuroMaticPreset::Speech => Text::Speech,
            AuroMaticPreset::Movie => Text::SoundCategoryMovie,
        }),
        SoundDetail::AuroMaticMode(mode) => SoundDetailText::Fixed(match mode {
            AuroMaticMode::Direct => Text::Direct,
            AuroMaticMode::Expansion => Text::Expansion,
        }),
    }
}

/// The compression texts already say Off/Low/Medium/High in both languages.
fn intensity(level: Intensity) -> Text {
    match level {
        Intensity::Off => Text::Off,
        Intensity::Low => Text::CompressionLow,
        Intensity::Medium => Text::CompressionMiddle,
        Intensity::High => Text::CompressionHigh,
    }
}

pub fn sound_detail_text(language: Language, text: SoundDetailText) -> String {
    match text {
        SoundDetailText::Fixed(text) => tr(language, text).to_owned(),
        SoundDetailText::Number(number) => number.to_string(),
        SoundDetailText::Amount { amount, unit } => {
            let unit = match unit {
                Unit::Milliseconds => "ms",
                Unit::Decibels => "dB",
                Unit::Hertz => "Hz",
            };
            format!("{amount} {unit}")
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use denon_core::{Availability, Intensity, SoundDetail};

    use super::*;
    use crate::model::action::{Action, ControlId};
    use crate::model::setting_control::Step;

    /// A value of every kind, in the order of `SoundDetailKind::ALL`.
    pub fn one_of_each() -> [SoundDetail; 25] {
        [
            SoundDetail::DialogueEnhancer(Intensity::Off),
            SoundDetail::AudioDelay(0),
            SoundDetail::BassSync(0),
            SoundDetail::GraphicEq(false),
            SoundDetail::HeadphoneEq(false),
            SoundDetail::Restorer(Intensity::Off),
            SoundDetail::DynamicCompression(DynamicCompression::Off),
            SoundDetail::LoudnessManagement(true),
            SoundDetail::CinemaEq(false),
            SoundDetail::AudysseyLfc(false),
            SoundDetail::ContainmentAmount(1),
            SoundDetail::CenterSpread(false),
            SoundDetail::SpeakerVirtualizer(true),
            SoundDetail::NeuralX(true),
            SoundDetail::DialogControl(0),
            SoundDetail::Imax(ImaxMode::Auto),
            SoundDetail::ImaxAudio(ImaxAudio::Auto),
            SoundDetail::ImaxHighPass(80),
            SoundDetail::ImaxLowPass(120),
            SoundDetail::ImaxSubwooferOutput(ImaxSubwooferOutput::Lfe),
            SoundDetail::EffectLevel(0),
            SoundDetail::DelayTime(0),
            SoundDetail::AuroMaticPreset(AuroMaticPreset::Medium),
            SoundDetail::AuroMaticStrength(12),
            SoundDetail::AuroMaticMode(AuroMaticMode::Expansion),
        ]
    }

    fn audio_with(details: &[SoundDetail]) -> AudioState {
        let mut audio = AudioState::default();
        for detail in details {
            audio.sound_details.insert(detail.kind(), *detail);
        }
        audio
    }

    #[test]
    fn rows_follow_the_kind_order_and_skip_missing_values() {
        let audio = audio_with(&[
            SoundDetail::AuroMaticStrength(12),
            SoundDetail::DialogueEnhancer(Intensity::Low),
            SoundDetail::AudioDelay(40),
        ]);
        let rows = sound_detail_rows(&audio);
        let labels: Vec<Text> = rows.iter().map(|row| row.label).collect();
        assert_eq!(
            labels,
            [
                Text::DialogueEnhancer,
                Text::AudioDelay,
                Text::AuroMaticStrength
            ]
        );
        assert_eq!(rows[0].value, SoundDetailText::Fixed(Text::CompressionLow));
        assert_eq!(
            rows[1].value,
            SoundDetailText::Amount {
                amount: 40,
                unit: Unit::Milliseconds
            }
        );
        assert_eq!(rows[2].value, SoundDetailText::Number(12));
    }

    /// The dashboard shows only what applies: a detail the current mode does
    /// not offer is left out instead of greyed.
    #[test]
    fn an_unavailable_sound_detail_is_hidden() {
        let mut audio = audio_with(&[
            SoundDetail::DialogueEnhancer(Intensity::Off),
            SoundDetail::AudioDelay(0),
        ]);
        audio.sound_detail_availability.insert(
            SoundDetailKind::DialogueEnhancer,
            Availability::NotAvailable,
        );
        let labels: Vec<Text> = sound_detail_rows(&audio)
            .iter()
            .map(|row| row.label)
            .collect();
        assert_eq!(labels, [Text::AudioDelay]);
    }

    /// Not adjustable in this mode: the value stays as information, without a control.
    #[test]
    fn a_sound_detail_that_is_not_adjustable_is_only_shown() {
        let mut audio = audio_with(&[SoundDetail::Restorer(Intensity::Low)]);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::Restorer, Availability::NotAdjustable);
        let row = &sound_detail_rows(&audio)[0];
        assert_eq!(row.control, None);
        assert!(row.choices.is_empty());
        assert_eq!(row.step, None);
    }

    /// The receiver offers Graphic EQ only without room correction (probe 2026-11-15).
    #[test]
    fn graphic_eq_is_switchable_only_while_the_receiver_offers_it() {
        let mut audio = audio_with(&[SoundDetail::GraphicEq(false)]);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::GraphicEq, Availability::Available);
        let row = &sound_detail_rows(&audio)[0];
        assert_eq!(
            row.control,
            Some(ControlId::SoundDetail(SoundDetailKind::GraphicEq))
        );
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::GraphicEq, Availability::NotAvailable);
        assert!(sound_detail_rows(&audio).is_empty());
    }

    #[test]
    fn settable_sound_details_get_controls() {
        let audio = audio_with(&[SoundDetail::DialogueEnhancer(Intensity::Off)]);
        let row = &sound_detail_rows(&audio)[0];
        assert_eq!(
            row.control,
            Some(ControlId::SoundDetail(SoundDetailKind::DialogueEnhancer))
        );
        assert_eq!(row.choices.len(), 4);
        let current: Vec<bool> = row.choices.iter().map(|choice| choice.current).collect();
        assert_eq!(current, [true, false, false, false]);
        assert_eq!(
            row.choices[1].action,
            Action::SetSoundDetail(SoundDetail::DialogueEnhancer(Intensity::Low))
        );
        assert_eq!(row.step, None);

        let lowest = &sound_detail_rows(&audio_with(&[SoundDetail::AudioDelay(0)]))[0];
        assert!(lowest.choices.is_empty());
        assert_eq!(
            lowest.step,
            Some(Step {
                down: None,
                up: Some(Action::SetSoundDetail(SoundDetail::AudioDelay(1)))
            })
        );
        let highest = &sound_detail_rows(&audio_with(&[SoundDetail::AudioDelay(500)]))[0];
        assert_eq!(highest.step.as_ref().and_then(|step| step.up.clone()), None);
    }

    #[test]
    fn imax_filters_offer_the_sheet_frequencies() {
        let audio = audio_with(&[SoundDetail::ImaxHighPass(80), SoundDetail::ImaxLowPass(120)]);
        let rows = sound_detail_rows(&audio);
        assert_eq!(rows[0].choices.len(), 12);
        assert_eq!(rows[1].choices.len(), 10);
        assert_eq!(
            rows[0].choices[0].text,
            SoundDetailText::Amount {
                amount: 40,
                unit: Unit::Hertz
            }
        );
        for row in &rows {
            let seventy = SoundDetailText::Amount {
                amount: 70,
                unit: Unit::Hertz,
            };
            let offers_it = row.choices.iter().any(|choice| choice.text == seventy);
            assert!(offers_it, "the receivers' menus offer 70 Hz");
        }
    }

    /// A kind added to the settable list needs its own choices or step.
    #[test]
    fn every_settable_sound_detail_offers_a_control() {
        let samples = one_of_each();
        let kinds: Vec<SoundDetailKind> = samples.iter().map(SoundDetail::kind).collect();
        assert_eq!(kinds, SoundDetailKind::ALL);
        for row in sound_detail_rows(&audio_with(&samples)) {
            let has_control = !row.choices.is_empty() || row.step.is_some();
            assert_eq!(has_control, row.control.is_some(), "{:?}", row.label);
        }
        let controls = sound_detail_rows(&audio_with(&samples))
            .iter()
            .filter(|row| row.control.is_some())
            .count();
        assert_eq!(controls, SETTABLE_SOUND_DETAILS.len());
    }

    /// 0 is read in Multi Ch In, but only 1-15 can be set.
    #[test]
    fn effect_level_does_not_step_below_one() {
        let rows = |decibels| {
            let mut audio = audio_with(&[SoundDetail::EffectLevel(decibels)]);
            audio
                .sound_detail_availability
                .insert(SoundDetailKind::EffectLevel, Availability::Available);
            sound_detail_rows(&audio)[0].step.clone()
        };
        assert_eq!(rows(1).and_then(|step| step.down), None);
        assert_eq!(
            rows(0).and_then(|step| step.up),
            Some(Action::SetSoundDetail(SoundDetail::EffectLevel(1)))
        );
    }

    /// Write probe 2026-10-26: both are taken in the modes where AppCommand0300 offers them;
    /// elsewhere the row is left out.
    #[test]
    fn effect_level_and_delay_time_step() {
        let mut audio = audio_with(&[SoundDetail::EffectLevel(10), SoundDetail::DelayTime(300)]);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::EffectLevel, Availability::Available);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::DelayTime, Availability::NotAvailable);
        let rows = sound_detail_rows(&audio);
        assert_eq!(
            rows[0].step,
            Some(Step {
                down: Some(Action::SetSoundDetail(SoundDetail::EffectLevel(9))),
                up: Some(Action::SetSoundDetail(SoundDetail::EffectLevel(11))),
            })
        );
        assert_eq!(rows.len(), 1, "delay time is not offered");
    }

    /// Write probe 2026-10-27: Restorer in the upmixers, Center Spread in Dolby Surround.
    #[test]
    fn restorer_and_center_spread_offer_choices() {
        let audio = audio_with(&[
            SoundDetail::Restorer(Intensity::Off),
            SoundDetail::CenterSpread(false),
        ]);
        let rows = sound_detail_rows(&audio);
        assert_eq!(rows[0].choices.len(), 4);
        assert_eq!(
            rows[0].choices[3].action,
            Action::SetSoundDetail(SoundDetail::Restorer(Intensity::High))
        );
        assert_eq!(rows[1].choices.len(), 2);
        assert_eq!(
            rows[1].choices[0].action,
            Action::SetSoundDetail(SoundDetail::CenterSpread(true))
        );
    }

    /// Write probe 2026-12-21: taken with Dolby TrueHD, where AppCommand0300 offers all three.
    #[test]
    fn compression_loudness_and_cinema_eq_offer_choices() {
        let audio = audio_with(&[
            SoundDetail::DynamicCompression(DynamicCompression::Off),
            SoundDetail::LoudnessManagement(true),
            SoundDetail::CinemaEq(false),
        ]);
        let rows = sound_detail_rows(&audio);
        let texts: Vec<SoundDetailText> =
            rows[0].choices.iter().map(|choice| choice.text).collect();
        assert_eq!(
            texts,
            [
                Text::Off,
                Text::Automatic,
                Text::CompressionLow,
                Text::CompressionMiddle,
                Text::CompressionHigh
            ]
            .map(SoundDetailText::Fixed)
        );
        assert_eq!(
            rows[0].choices[4].action,
            Action::SetSoundDetail(SoundDetail::DynamicCompression(DynamicCompression::High))
        );
        assert_eq!(rows[1].choices.len(), 2);
        assert_eq!(rows[2].choices.len(), 2);
    }

    #[test]
    fn shown_only_sound_details_get_no_control() {
        let audio = audio_with(&[SoundDetail::AudysseyLfc(false), SoundDetail::NeuralX(true)]);
        for row in sound_detail_rows(&audio) {
            assert_eq!(row.control, None);
            assert!(row.choices.is_empty());
            assert_eq!(row.step, None);
        }
    }

    #[test]
    fn unknown_availability_keeps_the_row() {
        let audio = audio_with(&[SoundDetail::HeadphoneEq(true)]);
        let rows = sound_detail_rows(&audio);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].value, SoundDetailText::Fixed(Text::On));
    }
}
