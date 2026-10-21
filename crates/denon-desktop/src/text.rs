//! User-visible strings in German and English. Presentation data only: no egui types, so the
//! model stays testable without a window. Denon tokens (STEREO, MULTI CH IN) are never translated.

use serde::{Deserialize, Serialize};

/// Low ten bits of a Windows language identifier; the rest is the sublanguage.
#[cfg(windows)]
const PRIMARY_LANGUAGE_MASK: u16 = 0x3ff;
#[cfg(windows)]
const PRIMARY_LANGUAGE_GERMAN: u16 = 0x07;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Language {
    German,
    English,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Text {
    MainZone,
    Zone2,
    Power,
    Volume,
    Mute,
    Source,
    SleepTimer,
    SleepOff,
    QuickSelect,
    AllowLoud,
    ZoneIsOff,
    Reconnecting,
    ReceiverDidNotConfirm,
    SynchronisationRunning,
    DeviceMenu,
    SwitchReceiverOff,
    ConfirmSwitchReceiverOff,
    Cancel,
    InputSignal,
    ActiveSpeakers,
    SoundMode,
    DiracSlot,
    DiracOff,
    ToneControl,
    Bass,
    Treble,
    Subwoofer,
    NowPlaying,
}

impl Text {
    pub const ALL: [Text; 28] = [
        Text::MainZone,
        Text::Zone2,
        Text::Power,
        Text::Volume,
        Text::Mute,
        Text::Source,
        Text::SleepTimer,
        Text::SleepOff,
        Text::QuickSelect,
        Text::AllowLoud,
        Text::ZoneIsOff,
        Text::Reconnecting,
        Text::ReceiverDidNotConfirm,
        Text::SynchronisationRunning,
        Text::DeviceMenu,
        Text::SwitchReceiverOff,
        Text::ConfirmSwitchReceiverOff,
        Text::Cancel,
        Text::InputSignal,
        Text::ActiveSpeakers,
        Text::SoundMode,
        Text::DiracSlot,
        Text::DiracOff,
        Text::ToneControl,
        Text::Bass,
        Text::Treble,
        Text::Subwoofer,
        Text::NowPlaying,
    ];
}

pub fn tr(language: Language, text: Text) -> &'static str {
    match language {
        Language::German => german(text),
        Language::English => english(text),
    }
}

fn german(text: Text) -> &'static str {
    match text {
        Text::MainZone => "Hauptzone",
        Text::Zone2 => "Zone 2",
        Text::Power => "Ein/Aus",
        Text::Volume => "Lautstärke",
        Text::Mute => "Stumm",
        Text::Source => "Quelle",
        Text::SleepTimer => "Einschlaf-Timer",
        Text::SleepOff => "Aus",
        Text::QuickSelect => "Schnellwahl",
        Text::AllowLoud => "Laut erlauben",
        Text::ZoneIsOff => "Zone ist aus",
        Text::Reconnecting => "Verbindung wird wiederhergestellt…",
        Text::ReceiverDidNotConfirm => "Receiver hat nicht bestätigt – Zone im Standby?",
        Text::SynchronisationRunning => "Synchronisierung läuft",
        Text::DeviceMenu => "Gerätemenü",
        Text::SwitchReceiverOff => "Ganzen Receiver ausschalten",
        Text::ConfirmSwitchReceiverOff => "Ganzen Receiver wirklich ausschalten?",
        Text::Cancel => "Abbrechen",
        Text::InputSignal => "Eingangssignal",
        Text::ActiveSpeakers => "Aktive Lautsprecher",
        Text::SoundMode => "Klangmodus",
        Text::DiracSlot => "Dirac-Speicher",
        Text::DiracOff => "Dirac aus",
        Text::ToneControl => "Klangregelung",
        Text::Bass => "Bass",
        Text::Treble => "Höhen",
        Text::Subwoofer => "Subwoofer",
        Text::NowPlaying => "Aktuelle Wiedergabe",
    }
}

fn english(text: Text) -> &'static str {
    match text {
        Text::MainZone => "Main zone",
        Text::Zone2 => "Zone 2",
        Text::Power => "Power",
        Text::Volume => "Volume",
        Text::Mute => "Mute",
        Text::Source => "Source",
        Text::SleepTimer => "Sleep timer",
        Text::SleepOff => "Off",
        Text::QuickSelect => "Quick select",
        Text::AllowLoud => "Allow loud",
        Text::ZoneIsOff => "Zone is off",
        Text::Reconnecting => "Reconnecting…",
        Text::ReceiverDidNotConfirm => "Receiver did not confirm – zone in standby?",
        Text::SynchronisationRunning => "Synchronisation running",
        Text::DeviceMenu => "Device menu",
        Text::SwitchReceiverOff => "Switch whole receiver off",
        Text::ConfirmSwitchReceiverOff => "Really switch the whole receiver off?",
        Text::Cancel => "Cancel",
        Text::InputSignal => "Input signal",
        Text::ActiveSpeakers => "Active speakers",
        Text::SoundMode => "Sound mode",
        Text::DiracSlot => "Dirac slot",
        Text::DiracOff => "Dirac off",
        Text::ToneControl => "Tone control",
        Text::Bass => "Bass",
        Text::Treble => "Treble",
        Text::Subwoofer => "Subwoofer",
        Text::NowPlaying => "Now playing",
    }
}

/// One decimal place with the language's separator; the only place numbers are formatted.
pub fn decibels(language: Language, value: f32) -> String {
    let formatted = format!("{value:.1}");
    let number = if formatted == "-0.0" {
        "0.0"
    } else {
        &formatted
    };
    match language {
        Language::German => format!("{} dB", number.replace('.', ",")),
        Language::English => format!("{number} dB"),
    }
}

/// The Windows UI language decides the first start; everything else falls back to English.
#[cfg(windows)]
pub fn system_language() -> Language {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and has no failure mode.
    let identifier = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    language_for(identifier)
}

#[cfg(not(windows))]
pub fn system_language() -> Language {
    Language::English
}

/// Maps a Windows language identifier to the closest supported language.
#[cfg(windows)]
fn language_for(identifier: u16) -> Language {
    if identifier & PRIMARY_LANGUAGE_MASK == PRIMARY_LANGUAGE_GERMAN {
        return Language::German;
    }
    Language::English
}

#[cfg(test)]
mod tests {
    use super::*;

    const LANGUAGES: [Language; 2] = [Language::German, Language::English];

    /// Exhaustive on purpose: adding a variant fails to compile until `ALL` and this list follow.
    fn position(text: Text) -> usize {
        match text {
            Text::MainZone => 0,
            Text::Zone2 => 1,
            Text::Power => 2,
            Text::Volume => 3,
            Text::Mute => 4,
            Text::Source => 5,
            Text::SleepTimer => 6,
            Text::SleepOff => 7,
            Text::QuickSelect => 8,
            Text::AllowLoud => 9,
            Text::ZoneIsOff => 10,
            Text::Reconnecting => 11,
            Text::ReceiverDidNotConfirm => 12,
            Text::SynchronisationRunning => 13,
            Text::DeviceMenu => 14,
            Text::SwitchReceiverOff => 15,
            Text::ConfirmSwitchReceiverOff => 16,
            Text::Cancel => 17,
            Text::InputSignal => 18,
            Text::ActiveSpeakers => 19,
            Text::SoundMode => 20,
            Text::DiracSlot => 21,
            Text::DiracOff => 22,
            Text::ToneControl => 23,
            Text::Bass => 24,
            Text::Treble => 25,
            Text::Subwoofer => 26,
            Text::NowPlaying => 27,
        }
    }

    #[test]
    fn all_lists_every_text_once_in_declaration_order() {
        for (index, text) in Text::ALL.iter().enumerate() {
            assert_eq!(position(*text), index, "{text:?} is out of place in ALL");
        }
        let last = position(Text::NowPlaying);
        assert_eq!(Text::ALL.len(), last + 1);
    }

    #[test]
    fn every_text_is_non_empty_in_both_languages() {
        for language in LANGUAGES {
            for text in Text::ALL {
                assert!(!tr(language, text).is_empty(), "{text:?} in {language:?}");
            }
        }
    }

    #[test]
    fn languages_differ_for_translated_texts() {
        let translated = Text::ALL
            .iter()
            .filter(|text| tr(Language::German, **text) != tr(Language::English, **text))
            .count();
        assert!(translated > Text::ALL.len() / 2);
    }

    #[cfg(windows)]
    #[test]
    fn every_german_variant_selects_german() {
        assert_eq!(language_for(0x0407), Language::German);
        assert_eq!(language_for(0x0C07), Language::German);
        assert_eq!(language_for(0x0807), Language::German);
        assert_eq!(language_for(0x0409), Language::English);
    }

    #[test]
    fn decibels_follow_language() {
        assert_eq!(decibels(Language::German, -25.0), "-25,0 dB");
        assert_eq!(decibels(Language::English, -25.0), "-25.0 dB");
        assert_eq!(decibels(Language::German, 0.5), "0,5 dB");
    }

    #[test]
    fn decibels_never_show_negative_zero() {
        assert_eq!(decibels(Language::English, -0.0), "0.0 dB");
        assert_eq!(decibels(Language::English, -0.04), "0.0 dB");
    }
}
