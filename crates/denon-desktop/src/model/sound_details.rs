//! The Sound tab's detail rows, derived from the state; the UI only formats and draws them.

use denon_core::{
    AudioState, AuroMaticMode, AuroMaticPreset, Availability, ImaxAudio, ImaxMode,
    ImaxSubwooferOutput, Intensity, SoundDetail, SoundDetailKind,
};

use crate::text::Text;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SoundDetailRow {
    pub label: Text,
    pub value: SoundDetailText,
    /// False when the receiver reported the detail as not available or not adjustable in the
    /// current mode; unknown availability keeps it enabled.
    pub enabled: bool,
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

/// In `SoundDetailKind::ALL` order, only the details the receiver reported.
pub fn sound_detail_rows(audio: &AudioState) -> Vec<SoundDetailRow> {
    SoundDetailKind::ALL
        .iter()
        .filter_map(|kind| {
            let detail = audio.sound_details.get(kind)?;
            let availability = audio.sound_detail_availability.get(kind);
            let enabled = !matches!(
                availability,
                Some(Availability::NotAvailable | Availability::NotAdjustable)
            );
            Some(SoundDetailRow {
                label: label(*kind),
                value: value(detail),
                enabled,
            })
        })
        .collect()
}

fn label(kind: SoundDetailKind) -> Text {
    match kind {
        SoundDetailKind::DialogueEnhancer => Text::DialogueEnhancer,
        SoundDetailKind::AudioDelay => Text::AudioDelay,
        SoundDetailKind::BassSync => Text::BassSync,
        SoundDetailKind::GraphicEq => Text::GraphicEq,
        SoundDetailKind::HeadphoneEq => Text::HeadphoneEq,
        SoundDetailKind::Restorer => Text::Restorer,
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

fn value(detail: &SoundDetail) -> SoundDetailText {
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
        SoundDetail::GraphicEq(on)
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

#[cfg(test)]
mod tests {
    use denon_core::{Availability, Intensity, SoundDetail};

    use super::*;
    use crate::model::action::{Action, ControlId};
    use crate::model::setting_control::Step;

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

    #[test]
    fn not_available_and_not_adjustable_rows_are_disabled() {
        let mut audio = audio_with(&[
            SoundDetail::DialogueEnhancer(Intensity::Off),
            SoundDetail::Restorer(Intensity::Off),
            SoundDetail::AudioDelay(0),
        ]);
        audio.sound_detail_availability.insert(
            SoundDetailKind::DialogueEnhancer,
            Availability::NotAvailable,
        );
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::Restorer, Availability::NotAdjustable);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::AudioDelay, Availability::Available);
        let enabled: Vec<bool> = sound_detail_rows(&audio)
            .iter()
            .map(|row| row.enabled)
            .collect();
        assert_eq!(enabled, [false, true, false]);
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
        assert_eq!(rows[0].choices.len(), 11);
        assert_eq!(rows[1].choices.len(), 9);
        assert_eq!(
            rows[0].choices[0].text,
            SoundDetailText::Amount {
                amount: 40,
                unit: Unit::Hertz
            }
        );
    }

    #[test]
    fn shown_only_sound_details_get_no_control() {
        let audio = audio_with(&[SoundDetail::GraphicEq(false), SoundDetail::NeuralX(true)]);
        for row in sound_detail_rows(&audio) {
            assert_eq!(row.control, None);
            assert!(row.choices.is_empty());
            assert_eq!(row.step, None);
        }
    }

    #[test]
    fn unavailable_settable_detail_stays_disabled() {
        let mut audio = audio_with(&[SoundDetail::Imax(ImaxMode::Auto)]);
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::Imax, Availability::NotAvailable);
        let row = &sound_detail_rows(&audio)[0];
        assert!(!row.enabled);
        assert_eq!(
            row.control,
            Some(ControlId::SoundDetail(SoundDetailKind::Imax))
        );
        assert_eq!(row.choices.len(), 2);
    }

    #[test]
    fn unknown_availability_keeps_the_row_enabled() {
        let audio = audio_with(&[SoundDetail::HeadphoneEq(true)]);
        let rows = sound_detail_rows(&audio);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].enabled);
        assert_eq!(rows[0].value, SoundDetailText::Fixed(Text::On));
    }
}
