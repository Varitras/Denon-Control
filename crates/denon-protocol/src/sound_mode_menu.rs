//! Display names of the receiver's sound mode menu (`OPSMLALL`) mapped to `MS` tokens. Only
//! observed pairs, from the X3800H captures //! : a name is listed when the receiver reported its token
//! while the name was the active entry, and `direct` only when an `MS<token>` set was echoed.
//! The upmixer and decoder tokens are reported but ignored as sets; they are reached by
//! stepping (`Command::StepSoundMode`).

use crate::change::KnownSoundMode;

/// The token the receiver reports for a menu name and whether it can be set directly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuMode {
    pub mode: KnownSoundMode,
    pub direct: bool,
}

const fn direct(mode: KnownSoundMode) -> MenuMode {
    MenuMode { mode, direct: true }
}

const fn reported(mode: KnownSoundMode) -> MenuMode {
    MenuMode {
        mode,
        direct: false,
    }
}

pub const MENU_NAMES: &[(&str, MenuMode)] = &[
    ("Stereo", direct(KnownSoundMode::Stereo)),
    // `MSMULTI CH IN` was echoed once, but it recalls the multi-channel variant used last (app
    // check 2026-10-24: in Game it landed on Multi In + Virtual:X), so it is no direct set.
    ("Multi Ch In", reported(KnownSoundMode::MultiChIn)),
    ("Auro-2D Surround", direct(KnownSoundMode::Auro2dSurround)),
    (
        "Multi Ch Stereo",
        direct(KnownSoundMode::MultiChannelStereo),
    ),
    ("Mono Movie", direct(KnownSoundMode::MonoMovie)),
    ("Rock Arena", direct(KnownSoundMode::RockArena)),
    ("Jazz Club", direct(KnownSoundMode::JazzClub)),
    ("Matrix", direct(KnownSoundMode::Matrix)),
    ("Video Game", direct(KnownSoundMode::VideoGame)),
    ("Direct", direct(KnownSoundMode::Direct)),
    ("Pure Direct", direct(KnownSoundMode::PureDirect)),
    (
        "Dolby Surround",
        reported(KnownSoundMode::DolbyAudioDolbySurround),
    ),
    (
        "Multi In + DSurr",
        reported(KnownSoundMode::MultiChInWithDolbySurround),
    ),
    (
        "Dolby Audio - Dolby Digital",
        reported(KnownSoundMode::DolbyAudioDolbyDigital),
    ),
    (
        "Dolby Audio - DD + DSurr",
        reported(KnownSoundMode::DolbyAudioDolbyDigitalWithDolbySurround),
    ),
    (
        "Dolby Audio - DD + Neural:X",
        reported(KnownSoundMode::DolbyAudioDolbyDigitalWithNeuralX),
    ),
];

/// Exact match only: a name in another firmware language stays unmapped and is reached by
/// stepping.
pub fn menu_sound_mode(name: &str) -> Option<MenuMode> {
    MENU_NAMES
        .iter()
        .find(|(listed, _)| *listed == name)
        .map(|(_, mode)| *mode)
}
