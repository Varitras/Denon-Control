//! Display names of the receiver's sound mode menu (`OPSMLALL`) mapped to `MS` tokens. Only
//! observed pairs, measured on the X3800H on 2026-10-23 and 2026-10-24 (including TrueHD and
//! DD+ streams): a name is listed when the receiver reported its token
//! while the name was the active entry, and `direct` only when an `MS<token>` set was echoed.
//! The upmixer and decoder tokens are reported but ignored as sets; the core selects those
//! entries over Web Control and falls back to stepping (`Command::StepSoundMode`).

use crate::change::{KnownSoundMode, SoundMode, SoundModeMenu};
use crate::setup_value::is_all_zone_stereo_mode;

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

const DOLBY_ATMOS_OR_SURROUND: &str = "Dolby Atmos/DSurr";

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
    (
        "Dolby Audio - Dolby TrueHD",
        reported(KnownSoundMode::DolbyAudioTrueHd),
    ),
    (
        "Dolby Audio - TrueHD + Neural:X",
        reported(KnownSoundMode::DolbyAudioTrueHdWithNeuralX),
    ),
    (
        "Dolby Audio - Dolby Digital Plus",
        reported(KnownSoundMode::DolbyAudioDolbyDigitalPlus),
    ),
    (
        "Dolby Audio - DD +   + Neural:X",
        reported(KnownSoundMode::DolbyAudioDolbyDigitalPlusWithNeuralX),
    ),
    // The same name for TrueHD and DD+: the receiver reports DOLBY AUDIO-TRUEHD+DSUR or
    // DOLBY AUDIO-DD+ +DSUR, and DOLBY ATMOS once the stream carries Atmos.
    (
        DOLBY_ATMOS_OR_SURROUND,
        reported(KnownSoundMode::DolbyAtmos),
    ),
    // Seen with their `MS` line: DTS clips 2026-11-14, Web Control sets 2026-10-27. Names only
    // ever listed (DTS Surround, the + DSurr and + Virtual:X variants) stay out.
    ("DTS-HD", reported(KnownSoundMode::DtsHd)),
    (
        "DTS-HD + Neural:X",
        reported(KnownSoundMode::DtsHdWithNeuralX),
    ),
    ("DTS:X", reported(KnownSoundMode::DtsX)),
    ("DTS + Neural:X", reported(KnownSoundMode::DtsWithNeuralX)),
    ("DTS Neural:X", reported(KnownSoundMode::NeuralX)),
    ("DTS Virtual:X", reported(KnownSoundMode::VirtualX)),
];

/// Exact match only: a name in another firmware language stays unmapped and is selected over
/// Web Control or, failing that, by stepping.
pub fn menu_sound_mode(name: &str) -> Option<MenuMode> {
    MENU_NAMES
        .iter()
        .find(|(listed, _)| *listed == name)
        .map(|(_, mode)| *mode)
}

/// Whether the active entry of `menu` can be the `reported` mode. The menu arrives about 1.5 s after
/// the mode, and the one sent while All Zone Stereo runs marks another mode. A name or a mode that
/// is not known contradicts nothing.
pub fn menu_matches_sound_mode(menu: &SoundModeMenu, reported: Option<&SoundMode>) -> bool {
    let Some(active) = menu.entries.iter().find(|entry| entry.active) else {
        return true;
    };
    match reported {
        Some(SoundMode::Known(mode)) => can_be_named(*mode, &active.name),
        Some(other) => !is_all_zone_stereo_mode(other),
        None => true,
    }
}

fn can_be_named(mode: KnownSoundMode, name: &str) -> bool {
    let shares_a_name = matches!(
        mode,
        KnownSoundMode::DolbyAudioTrueHdWithDolbySurround
            | KnownSoundMode::DolbyAudioDolbyDigitalPlusWithDolbySurround
    );
    menu_sound_mode(name).is_none_or(|listed| listed.mode == mode)
        || shares_a_name && name == DOLBY_ATMOS_OR_SURROUND
}

/// Whether an `MS<token>` set of `mode` was echoed; the encoder sends no other mode, since the
/// receiver ignores those sets or lands on another mode.
pub fn is_directly_settable(mode: KnownSoundMode) -> bool {
    MENU_NAMES
        .iter()
        .any(|(_, listed)| listed.direct && listed.mode == mode)
}
