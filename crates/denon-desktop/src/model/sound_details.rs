//! The Sound tab's detail rows, derived from the state; the UI only formats and draws them.

use denon_core::{AudioState, SoundDetailKind};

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

pub fn sound_detail_rows(_audio: &AudioState) -> Vec<SoundDetailRow> {
    Vec::new()
}

#[allow(dead_code)]
fn label(_kind: SoundDetailKind) -> Text {
    Text::Sound
}

#[cfg(test)]
mod tests {
    use denon_core::{Availability, Intensity, SoundDetail};

    use super::*;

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
    fn unknown_availability_keeps_the_row_enabled() {
        let audio = audio_with(&[SoundDetail::HeadphoneEq(true)]);
        let rows = sound_detail_rows(&audio);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].enabled);
        assert_eq!(rows[0].value, SoundDetailText::Fixed(Text::On));
    }
}
