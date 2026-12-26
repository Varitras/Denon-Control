//! Which sound settings apply right now, as digits over Telnet: one digit per entry of a receiver
//! menu, `2` for an entry that can be set, `1` for a greyed one, `0` for one that is not there.
//! The positions were matched with AppCommand0300's `control` flags in every recording of the
//! X3800H and the X3600H up to 2026-12-24. Those recordings cannot tell Loudness Management from
//! Dynamic Compression, see `LOUDNESS_POSITION`.

use std::collections::BTreeMap;

use crate::Capabilities;
use crate::sound_detail::{ImaxAudio, ImaxMode, SoundDetail, SoundDetailKind};
use crate::sound_detail_availability::Availability;

/// Another model may order its menus differently.
pub(crate) const COMPARED_MODELS: [&str; 2] = ["AVC-X3800H", "AVR-X3600H"];

const AUDIO_DIGITS: usize = 16;
/// The entries of the audio menu end here; what follows was always `0`.
const AUDIO_ENTRIES: usize = 12;
const SURROUND_DIGITS: usize = 32;
/// The positions seen with a digit other than `0`: LFE (5), Center Spread (7), Room Size (16),
/// Subwoofer (19) and a Dolby setting (29) beside the ones read below.
const SURROUND_POSITIONS: [usize; 13] = [1, 2, 4, 5, 7, 14, 15, 16, 19, 20, 21, 24, 29];
/// Loudness Management and Dynamic Compression always went together in the comparison with the web.
/// Which is which is inferred from the X3800H with Dolby (2026-12-24): after `PSLOM OFF` this digit
/// stayed `2` and the other one was `1`, `PSLOM ON` was then taken, and both were `2` again.
const LOUDNESS_POSITION: usize = 2;
const COMPRESSION_POSITION: usize = 4;
/// No other position of the surround menu was seen greyed.
const SURROUND_GREYED_POSITIONS: [usize; 2] = [LOUDNESS_POSITION, COMPRESSION_POSITION];

const SETTABLE: u8 = b'2';
const GREYED: u8 = b'1';
const ABSENT: u8 = b'0';

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MenuMask {
    Audio,
    SurroundParameters,
}

impl MenuMask {
    pub const ALL: [Self; 2] = [Self::Audio, Self::SurroundParameters];

    pub fn query(self) -> &'static str {
        match self {
            Self::Audio => "SSAUDSTS ?",
            Self::SurroundParameters => "SSSDPSTS ?",
        }
    }

    /// What the digits say, for the settings of this menu only. `None` for digits that were never
    /// compared: another length, a value at an unknown position, or two digits that always went
    /// together apart. Center Spread is left to the sound mode, see `center_spread_availability`.
    pub fn availability(self, digits: &str) -> Option<BTreeMap<SoundDetailKind, Availability>> {
        let digits = digits.as_bytes();
        match self {
            Self::Audio => audio_availability(digits),
            Self::SurroundParameters => surround_availability(digits),
        }
    }
}

/// Whether the digits of this model were compared with what it reports over the web.
pub fn tells_menu_masks(capabilities: Option<&Capabilities>) -> bool {
    capabilities.is_some_and(|capabilities| COMPARED_MODELS.contains(&capabilities.model.as_str()))
}

/// Whether the digits were compared with these IMAX settings. The settings behind a manual IMAX
/// sound may be offered with it, and no recording shows how the digits tell that.
pub fn imax_was_compared(sound_details: &BTreeMap<SoundDetailKind, SoundDetail>) -> bool {
    let imax = sound_details.get(&SoundDetailKind::Imax);
    let sound = sound_details.get(&SoundDetailKind::ImaxAudio);
    matches!(imax, None | Some(SoundDetail::Imax(ImaxMode::Auto)))
        && matches!(sound, None | Some(SoundDetail::ImaxAudio(ImaxAudio::Auto)))
}

/// Whether headphones are plugged in: Bass Sync and the surround parameters are greyed together only
/// then (X3800H, 2026-12-26). `None` for digits never compared and for the X3600H, which has no Bass
/// Sync entry and was never recorded with headphones.
pub fn headphones_plugged(mask: MenuMask, digits: &str) -> Option<bool> {
    let is_understood = mask == MenuMask::Audio && mask.availability(digits).is_some();
    if !is_understood {
        return None;
    }
    let digits = digits.as_bytes();
    (at(digits, 3) != ABSENT).then(|| has_headphones(digits))
}

fn has_headphones(digits: &[u8]) -> bool {
    at(digits, 3) == GREYED && at(digits, 4) == GREYED
}

fn audio_availability(digits: &[u8]) -> Option<BTreeMap<SoundDetailKind, Availability>> {
    if digits.len() != AUDIO_DIGITS {
        return None;
    }
    let (entries, rest) = digits.split_at(AUDIO_ENTRIES);
    let known_entries = entries
        .iter()
        .all(|digit| [ABSENT, GREYED, SETTABLE].contains(digit));
    if !known_entries || rest.iter().any(|digit| *digit != ABSENT) {
        return None;
    }
    let restorer = settable_or_greyed(at(digits, 5));
    let bass_sync = settable(at(digits, 3));
    let audyssey = settable(at(digits, 9));
    let has_headphones = has_headphones(digits);
    let equalizer = settable(at(digits, 10));
    // Dialogue Enhancer has no digit of its own but goes with Graphic EQ: both only without room
    // correction (Dirac switched off and on, 2026-12-24). With headphones the entry is their EQ's.
    let without_room_correction = if has_headphones {
        Availability::NotAvailable
    } else {
        equalizer
    };
    // Without a digit of its own: greyed whenever Audyssey LFC could be set.
    let containment_amount = match audyssey {
        Availability::Available => Availability::NotAdjustable,
        other => other,
    };
    let mut availability = BTreeMap::from([
        // The X3800H lists it in another menu; it could be set in every recorded state.
        (SoundDetailKind::AudioDelay, Availability::Available),
        (SoundDetailKind::BassSync, bass_sync),
        (SoundDetailKind::Restorer, restorer),
        (SoundDetailKind::AudysseyLfc, audyssey),
        (SoundDetailKind::ContainmentAmount, containment_amount),
        (SoundDetailKind::GraphicEq, without_room_correction),
        (SoundDetailKind::DialogueEnhancer, without_room_correction),
    ]);
    // What headphones change on the X3600H was never recorded.
    let tells_headphones = at(digits, 3) != ABSENT;
    if tells_headphones {
        let headphone_eq = if has_headphones && equalizer == Availability::Available {
            Availability::Available
        } else {
            Availability::NotAdjustable
        };
        availability.insert(SoundDetailKind::HeadphoneEq, headphone_eq);
    }
    Some(availability)
}

fn surround_availability(digits: &[u8]) -> Option<BTreeMap<SoundDetailKind, Availability>> {
    let is_known = |(index, digit): (usize, &u8)| {
        let position = index + 1;
        match *digit {
            ABSENT => true,
            GREYED => SURROUND_GREYED_POSITIONS.contains(&position),
            SETTABLE => SURROUND_POSITIONS.contains(&position),
            _ => false,
        }
    };
    if digits.len() != SURROUND_DIGITS || !digits.iter().enumerate().all(is_known) {
        return None;
    }
    // One is Effect Level and one Room Size; which is not known.
    let effect_and_room = at(digits, 15);
    if at(digits, 16) != effect_and_room {
        return None;
    }
    let mut availability = BTreeMap::from([
        (SoundDetailKind::CinemaEq, settable(at(digits, 1))),
        (
            SoundDetailKind::DynamicCompression,
            settable_or_greyed(at(digits, COMPRESSION_POSITION)),
        ),
        (
            SoundDetailKind::LoudnessManagement,
            settable_or_greyed(at(digits, LOUDNESS_POSITION)),
        ),
        (SoundDetailKind::DelayTime, settable(at(digits, 14))),
        (SoundDetailKind::EffectLevel, settable(effect_and_room)),
        (SoundDetailKind::DialogControl, settable(at(digits, 20))),
        (SoundDetailKind::NeuralX, settable(at(digits, 21))),
        (SoundDetailKind::Imax, settable(at(digits, 24))),
    ]);
    // Never offered in a recording, also not with IMAX itself offered. IMAX and its sound were on
    // Auto then, see `imax_was_compared`.
    availability.extend(
        [
            SoundDetailKind::ImaxAudio,
            SoundDetailKind::ImaxHighPass,
            SoundDetailKind::ImaxLowPass,
            SoundDetailKind::ImaxSubwooferOutput,
            SoundDetailKind::AuroMaticPreset,
            SoundDetailKind::AuroMaticStrength,
        ]
        .map(|kind| (kind, Availability::NotAvailable)),
    );
    Some(availability)
}

/// The digit at `position`, counted from 1 like the menu entries.
fn at(digits: &[u8], position: usize) -> u8 {
    digits[position - 1]
}

fn settable_or_greyed(digit: u8) -> Availability {
    if digit == GREYED {
        return Availability::NotAdjustable;
    }
    settable(digit)
}

fn settable(digit: u8) -> Availability {
    if digit == SETTABLE {
        return Availability::Available;
    }
    Availability::NotAvailable
}
