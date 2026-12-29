//! What kind of player an input is, for its picture and for the page the app shows with it.

use denon_core::{KnownSource, Source};

/// What usually sits at an input. The receiver only names inputs, so a renamed one keeps the kind
/// of its socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SourceKind {
    /// The TV's own sound, or a cable or satellite box.
    Television,
    /// A media player or stick.
    Player,
    /// A Blu-ray or DVD player.
    Disc,
    Cd,
    Game,
    /// The receiver's own streaming module (HEOS).
    Streaming,
    Turntable,
    Radio,
    Bluetooth,
    /// An auxiliary input, or one this version does not know.
    Other,
}

/// The X3600H calls its game input this; it takes no set for it.
const PLAIN_GAME_TOKEN: &str = "GAME";

pub(crate) fn kind_of(source: &Source) -> SourceKind {
    let known = match source {
        Source::Known(known) => known,
        Source::Unknown(token) if token == PLAIN_GAME_TOKEN => return SourceKind::Game,
        Source::Unknown(_) => return SourceKind::Other,
    };
    match known {
        KnownSource::Tv | KnownSource::SatelliteCable => SourceKind::Television,
        KnownSource::MediaPlayer => SourceKind::Player,
        KnownSource::BluRay => SourceKind::Disc,
        KnownSource::Cd => SourceKind::Cd,
        KnownSource::Game1 => SourceKind::Game,
        KnownSource::Network => SourceKind::Streaming,
        KnownSource::Phono => SourceKind::Turntable,
        KnownSource::Tuner => SourceKind::Radio,
        KnownSource::Bluetooth => SourceKind::Bluetooth,
        KnownSource::Aux1 | KnownSource::Aux2 | KnownSource::FollowMainZone => SourceKind::Other,
    }
}

/// The kind of the input `token`, as in `SourceView::token`; for inputs the app remembers and shows
/// before the receiver has answered.
#[uniffi::export]
pub fn source_kind(token: String) -> SourceKind {
    kind_of(&Source::from_token(&token))
}

/// Whether an input of this kind never brings a picture, so the app shows its music page.
#[uniffi::export]
pub fn is_sound_only(kind: SourceKind) -> bool {
    match kind {
        SourceKind::Cd
        | SourceKind::Streaming
        | SourceKind::Turntable
        | SourceKind::Radio
        | SourceKind::Bluetooth => true,
        SourceKind::Television
        | SourceKind::Player
        | SourceKind::Disc
        | SourceKind::Game
        | SourceKind::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_inputs_are_sound_only_and_film_inputs_are_not() {
        let sound_only = |token: &str| is_sound_only(source_kind(token.to_owned()));
        for token in ["NET", "PHONO", "CD", "TUNER", "BT"] {
            assert!(sound_only(token), "{token}");
        }
        for token in ["TV", "SAT/CBL", "BD", "MPLAY", "GAME1", "GAME", "AUX1", "X"] {
            assert!(!sound_only(token), "{token}");
        }
    }

    #[test]
    fn an_input_nobody_knows_is_other() {
        assert_eq!(source_kind("8K".to_owned()), SourceKind::Other);
        assert_eq!(source_kind("GAME".to_owned()), SourceKind::Game);
    }
}
