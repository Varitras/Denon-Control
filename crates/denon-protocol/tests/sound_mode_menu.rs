use std::collections::BTreeSet;

use denon_protocol::{Command, KnownSoundMode, MenuMode, SoundMode, encode, menu_sound_mode};

fn mode(name: &str) -> Option<MenuMode> {
    menu_sound_mode(name)
}

#[test]
fn directly_settable_names() {
    for (name, known) in [
        ("Stereo", KnownSoundMode::Stereo),
        ("Auro-2D Surround", KnownSoundMode::Auro2dSurround),
        ("Multi Ch Stereo", KnownSoundMode::MultiChannelStereo),
        ("Mono Movie", KnownSoundMode::MonoMovie),
        ("Rock Arena", KnownSoundMode::RockArena),
        ("Jazz Club", KnownSoundMode::JazzClub),
        ("Matrix", KnownSoundMode::Matrix),
        ("Video Game", KnownSoundMode::VideoGame),
        ("Direct", KnownSoundMode::Direct),
        ("Pure Direct", KnownSoundMode::PureDirect),
    ] {
        assert_eq!(
            mode(name),
            Some(MenuMode {
                mode: known,
                direct: true
            }),
            "{name}"
        );
    }
}

#[test]
fn reported_only_names() {
    for (name, known) in [
        ("Multi Ch In", KnownSoundMode::MultiChIn),
        ("Dolby Surround", KnownSoundMode::DolbyAudioDolbySurround),
        (
            "Multi In + DSurr",
            KnownSoundMode::MultiChInWithDolbySurround,
        ),
        (
            "Dolby Audio - Dolby Digital",
            KnownSoundMode::DolbyAudioDolbyDigital,
        ),
        (
            "Dolby Audio - DD + DSurr",
            KnownSoundMode::DolbyAudioDolbyDigitalWithDolbySurround,
        ),
        (
            "Dolby Audio - DD + Neural:X",
            KnownSoundMode::DolbyAudioDolbyDigitalWithNeuralX,
        ),
        (
            "Dolby Audio - Dolby TrueHD",
            KnownSoundMode::DolbyAudioTrueHd,
        ),
        (
            "Dolby Audio - TrueHD + Neural:X",
            KnownSoundMode::DolbyAudioTrueHdWithNeuralX,
        ),
        (
            "Dolby Audio - Dolby Digital Plus",
            KnownSoundMode::DolbyAudioDolbyDigitalPlus,
        ),
        (
            "Dolby Audio - DD +   + Neural:X",
            KnownSoundMode::DolbyAudioDolbyDigitalPlusWithNeuralX,
        ),
        ("Dolby Atmos/DSurr", KnownSoundMode::DolbyAtmos),
    ] {
        assert_eq!(
            mode(name),
            Some(MenuMode {
                mode: known,
                direct: false
            }),
            "{name}"
        );
    }
}

#[test]
fn unknown_or_differently_written_names_are_not_mapped() {
    assert_eq!(mode("Unbekannt"), None);
    assert_eq!(mode("stereo"), None);
    // Listed with DTS signals, but the receiver never reported the mode it stands for.
    assert_eq!(mode("DTS Surround"), None);
    assert_eq!(mode("DTS-HD + Virtual:X"), None);
}

/// Each pair was seen together on the device: the `MS` line and the active menu entry (DTS-HD,
/// DTS:X, DTS 5.1 and DTS 2.0 clips 2026-11-14; DTS Neural:X and DTS Virtual:X set over Web
/// Control 2026-10-27). None is a direct set.
#[test]
fn dts_names_seen_with_their_mode_are_mapped() {
    for (name, known) in [
        ("DTS-HD", KnownSoundMode::DtsHd),
        ("DTS-HD + Neural:X", KnownSoundMode::DtsHdWithNeuralX),
        ("DTS:X", KnownSoundMode::DtsX),
        ("DTS + Neural:X", KnownSoundMode::DtsWithNeuralX),
        ("DTS Neural:X", KnownSoundMode::NeuralX),
        ("DTS Virtual:X", KnownSoundMode::VirtualX),
    ] {
        assert_eq!(
            mode(name),
            Some(MenuMode {
                mode: known,
                direct: false
            }),
            "{name}"
        );
    }
}

#[test]
fn every_direct_mode_encodes() {
    for name in denon_protocol::MENU_NAMES.iter().map(|(name, _)| *name) {
        let entry = mode(name).expect("listed");
        if entry.direct {
            let command = Command::SelectSoundMode(SoundMode::Known(entry.mode));
            assert!(encode(&command, None).is_ok(), "{name}");
        }
    }
}

#[test]
fn table_names_are_unique() {
    let names: BTreeSet<&str> = denon_protocol::MENU_NAMES
        .iter()
        .map(|(name, _)| *name)
        .collect();
    assert_eq!(names.len(), denon_protocol::MENU_NAMES.len());
}
