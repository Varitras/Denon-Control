use std::fs;
use std::path::PathBuf;

use denon_protocol::{
    AutoStandby, Changed, Channel, ChannelLevel, DeviceIdentifier, DimmerLevel, DynamicCompression,
    DynamicVolumeLevel, EcoMode, KnownAutoStandby, KnownChannel, KnownDimmerLevel,
    KnownDynamicVolumeLevel, KnownEcoMode, KnownMultEqMode, KnownSoundMode, KnownSoundModeCategory,
    KnownSource, MultEqMode, ReceiverState, SleepTimer, SoundDetail, SoundMode, SoundModeCategory,
    SoundModeMenuEntry, Source, SpeakerPreset, StateChange, Volume, Zone, Zone2AutoStandby,
    Zone2Setting, parse_line,
};

/// The preset switch burst (write probe 2026-10-25, `SPPR 2`) carries setup families no other
/// capture has.
const FIXTURE_FILES: &[&str] = &[
    "x3800h.txt",
    "x3600h.txt",
    "x3800h_speaker_preset_switch.txt",
    "x3800h_dirac_slots_per_source.txt",
    "x3800h_hdmi_page_burst.txt",
    "x3800h_setup_values.txt",
    "x3600h_setup_values.txt",
    "x3600h_sound_details.txt",
    "x3600h_device_details.txt",
    "x3600h_sound_settings.txt",
    "x3800h_all_zone_stereo.txt",
    "x3800h_bluetooth_headphones.txt",
];
fn telnet_fixture_directory() -> PathBuf {
    PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/telnet")
}

fn fixture_lines() -> impl Iterator<Item = String> {
    FIXTURE_FILES.iter().flat_map(|name| {
        let text = fs::read_to_string(telnet_fixture_directory().join(name)).expect("fixture");
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    })
}

fn is_unrecognised(line: &str) -> bool {
    matches!(parse_line(line.as_bytes()), StateChange::Unrecognised(_))
}

#[test]
fn every_fixture_line_is_parsed_or_deliberately_ignored() {
    let undecided: Vec<String> = fixture_lines()
        .filter(|line| is_unrecognised(line))
        .collect();
    assert!(
        undecided.is_empty(),
        "add a parser rule or an IGNORED_FAMILIES entry with a reason for: {undecided:?}"
    );
}

fn parsed(line: &str) -> StateChange {
    parse_line(line.as_bytes())
}

fn volume(digits: &str) -> Volume {
    Volume::from_telnet(digits).unwrap()
}

fn level(digits: &str) -> ChannelLevel {
    ChannelLevel::from_telnet(digits).unwrap()
}

#[test]
fn volume_lines() {
    assert_eq!(
        parsed("MV555"),
        StateChange::ZoneVolume {
            zone: Zone::Main,
            volume: volume("555")
        }
    );
    assert_eq!(parsed("MVMAX 84"), StateChange::MaximumVolume(volume("84")));
    assert_eq!(
        parsed("Z240"),
        StateChange::ZoneVolume {
            zone: Zone::Zone2,
            volume: volume("40")
        }
    );
    let StateChange::ZoneVolume { volume: main, .. } = parsed("MV555") else {
        panic!("not a volume");
    };
    assert_eq!(main.absolute(), 55.5);
    let StateChange::MaximumVolume(maximum) = parsed("MVMAX 84") else {
        panic!("not a maximum volume");
    };
    assert_eq!(maximum.absolute(), 84.0);
}

#[test]
fn power_lines() {
    assert_eq!(
        parsed("Z2OFF"),
        StateChange::ZonePower {
            zone: Zone::Zone2,
            on: false
        }
    );
    assert_eq!(
        parsed("ZMON"),
        StateChange::ZonePower {
            zone: Zone::Main,
            on: true
        }
    );
    assert_eq!(parsed("PWSTANDBY"), StateChange::SystemPower { on: false });
}

#[test]
fn source_and_sound_mode_lines() {
    assert_eq!(
        parsed("SITV"),
        StateChange::ZoneSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::Tv)
        }
    );
    assert_eq!(
        parsed("MSMULTI CH IN"),
        StateChange::SoundMode(SoundMode::Known(KnownSoundMode::MultiChIn))
    );
    assert_eq!(
        parsed("MSXYZ NEW"),
        StateChange::SoundMode(SoundMode::Unknown("XYZ NEW".to_owned()))
    );
}

/// The receiver writes the rate in three characters (read 2026-11-14): `48K` and `96K`, but
/// `441` for 44.1 kHz and `192` for 192 kHz, so a 192 kHz stream showed as a bare "192".
#[test]
fn sample_rates_read_as_kilohertz() {
    for (line, text) in [
        ("SSINFAISFSV 441", "44.1 kHz"),
        ("SSINFAISFSV 48K", "48 kHz"),
        ("SSINFAISFSV 96K", "96 kHz"),
        ("SSINFAISFSV 192", "192 kHz"),
    ] {
        assert_eq!(
            parsed(line),
            StateChange::SampleRate(text.to_owned()),
            "{line}"
        );
    }
    // Without a signal the receiver sends `NON`; an unknown code stays as sent.
    assert_eq!(
        parsed("SSINFAISFSV NON"),
        StateChange::SampleRate("NON".to_owned())
    );
    assert_eq!(
        parsed("SSINFAISFSV 882"),
        StateChange::SampleRate("882".to_owned())
    );
}

#[test]
fn audio_and_signal_lines() {
    assert_eq!(parsed("PSDIRAC 2"), StateChange::DiracActiveSlot(Some(2)));
    assert_eq!(
        parsed("SSINFAISFSV 48K"),
        StateChange::SampleRate("48 kHz".to_owned())
    );
    assert_eq!(
        parsed("SSINFAISFOR 3/2/.1"),
        StateChange::ChannelLayout("3/2/.1".to_owned())
    );
    assert_eq!(
        parsed("CVFL 50"),
        StateChange::ChannelVolume {
            channel: Channel::Known(KnownChannel::FrontLeft),
            level: level("50")
        }
    );
    assert_eq!(
        parsed("PSSWL 50"),
        StateChange::SubwooferLevel {
            index: 1,
            level: level("50")
        }
    );
    assert_eq!(
        parsed("PSSWL2 51"),
        StateChange::SubwooferLevel {
            index: 2,
            level: level("51")
        }
    );
}

#[test]
fn invalid_utf8_source_name_is_kept_lossy() {
    assert_eq!(
        parse_line(b"SSFUNTV T\xffV"),
        StateChange::SourceName {
            source: Source::Known(KnownSource::Tv),
            name: "T\u{FFFD}V".to_owned()
        }
    );
}

#[test]
fn line_terminator_and_trailing_spaces_are_ignored() {
    assert_eq!(
        parse_line(b"SYSDA PCM                  \r"),
        StateChange::InputFormat("PCM".to_owned())
    );
}

#[test]
fn malformed_values_stay_unrecognised() {
    for line in [
        "MV5",
        "MVMAX",
        "PSBAS 5",
        "CVFL 5",
        "CVFL 5055",
        "CVFL 553",
        "OPDLSSL999NAME X",
        "SSPRSPR1",
        "SSPRSPR1 MAYBE",
        "SSPRSPR9 USE",
        "PCDIRACTV 1",
        "PCDIRACSP1 1",
        "PCDIRACTVSP9 1",
        "PCDIRACTVSP1 ON",
        "SLP12345",
        "MSQUICKX",
        "",
        "PSREFLEV +5",
        "PSDIRAC +2",
        "MSQUICK+1",
        "SLP+10",
    ] {
        assert!(is_unrecognised(line), "{line:?} -> {:?}", parsed(line));
    }
}

/// Answer to `SSPRS ?` and what the receiver sends after a change of the speaker layout (X3800H,
/// 2026-12-16).
#[test]
fn the_dirac_layout_list_is_recognised() {
    for line in ["SSPRSPR1 USE", "SSPRSPR1 NON", "SSPRSPR2 USE", "SSPRS END"] {
        assert!(!is_unrecognised(line), "{line:?}");
    }
}

/// Answer to `PCDIRAC ?` (X3800H, 2026-12-17).
#[test]
fn the_dirac_slots_per_source_are_read() {
    let expected = [
        (
            "PCDIRACSAT/CBLSP1 1",
            SpeakerPreset::One,
            "SAT/CBL",
            Some(1),
        ),
        ("PCDIRACTVSP2 OFF", SpeakerPreset::Two, "TV", None),
    ];
    for (line, preset, source, slot) in expected {
        let change = StateChange::DiracSlotOfSource {
            preset,
            source: Source::from_token(source),
            slot,
        };
        assert_eq!(parsed(line), change, "{line}");
    }
    assert!(!is_unrecognised("PCDIRAC END"));
}

#[test]
fn zone_and_setting_families() {
    let expectations = [
        ("PWON", StateChange::SystemPower { on: true }),
        (
            "MUON",
            StateChange::ZoneMute {
                zone: Zone::Main,
                muted: true,
            },
        ),
        (
            "Z2MUOFF",
            StateChange::ZoneMute {
                zone: Zone::Zone2,
                muted: false,
            },
        ),
        (
            "Z2SOURCE",
            StateChange::ZoneSource {
                zone: Zone::Zone2,
                source: Source::Known(KnownSource::FollowMainZone),
            },
        ),
        (
            "SIDVD",
            StateChange::ZoneSource {
                zone: Zone::Main,
                source: Source::Unknown("DVD".to_owned()),
            },
        ),
        (
            "SLPOFF",
            StateChange::Sleep {
                zone: Zone::Main,
                timer: SleepTimer::Off,
            },
        ),
        (
            "Z2SLP120",
            StateChange::Sleep {
                zone: Zone::Zone2,
                timer: SleepTimer::Minutes(120),
            },
        ),
        (
            "MSQUICK0",
            StateChange::QuickSelect {
                zone: Zone::Main,
                slot: 0,
            },
        ),
        (
            "Z2QUICK3",
            StateChange::QuickSelect {
                zone: Zone::Zone2,
                slot: 3,
            },
        ),
        ("PSDYNEQ OFF", StateChange::DynamicEq(false)),
        (
            "PSDYNVOL LIT",
            StateChange::DynamicVolume(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Light)),
        ),
        (
            "PSMULTEQ:OFF",
            StateChange::MultEq(MultEqMode::Known(KnownMultEqMode::Off)),
        ),
        ("PSREFLEV 0", StateChange::ReferenceLevel(0)),
        ("PSTONE CTRL ON", StateChange::ToneControl(true)),
        ("PSSWR ON", StateChange::SubwooferMode(true)),
        ("PSSWR OFF", StateChange::SubwooferMode(false)),
        ("PSBAS 44", StateChange::Bass(-6)),
        ("PSTRE 56", StateChange::Treble(6)),
        ("PSLFE 10", StateChange::Lfe(-10)),
        (
            "PSDRC MID",
            StateChange::SoundDetail(SoundDetail::DynamicCompression(DynamicCompression::Medium)),
        ),
        (
            "PSCINEMA EQ.OFF",
            StateChange::SoundDetail(SoundDetail::CinemaEq(false)),
        ),
        (
            "PSLOM ON",
            StateChange::SoundDetail(SoundDetail::LoudnessManagement(true)),
        ),
        (
            "CVSW2 50",
            StateChange::ChannelVolume {
                channel: Channel::Known(KnownChannel::Subwoofer2),
                level: level("50"),
            },
        ),
    ];
    for (line, expected) in expectations {
        assert_eq!(parsed(line), expected, "{line:?}");
    }
}

#[test]
fn dirac_signal_source_and_identity_families() {
    let expectations = [
        (
            "OPDLSSL1NAME SLOT_A",
            StateChange::DiracSlotName {
                index: 1,
                name: "SLOT_A".to_owned(),
            },
        ),
        (
            "OPDLSSL3NAME",
            StateChange::DiracSlotName {
                index: 3,
                name: String::new(),
            },
        ),
        (
            "OPDLSSL3IMP OFF",
            StateChange::DiracSlotFilterLoaded {
                index: 3,
                loaded: false,
            },
        ),
        (
            "OPDLSSL1TYP ART",
            StateChange::DiracSlotFilterType {
                index: 1,
                filter_type: "ART".to_owned(),
            },
        ),
        (
            "SSPRSPR1 NON",
            StateChange::DiracLayoutChanged {
                preset: SpeakerPreset::One,
                changed: true,
            },
        ),
        (
            "SSPRSPR2 USE",
            StateChange::DiracLayoutChanged {
                preset: SpeakerPreset::Two,
                changed: false,
            },
        ),
        ("SYSDA PCM", StateChange::InputFormat("PCM".to_owned())),
        (
            "SSINFSIGRES I---",
            StateChange::InputResolution("---".to_owned()),
        ),
        (
            "SSINFSIGRES O1080p50",
            StateChange::OutputResolution("1080p50".to_owned()),
        ),
        (
            "SSFUNSAT/CBL CBL/SAT",
            StateChange::SourceName {
                source: Source::Known(KnownSource::SatelliteCable),
                name: "CBL/SAT".to_owned(),
            },
        ),
        (
            "SSSODNET USE",
            StateChange::SourceUsage {
                source: Source::Known(KnownSource::Network),
                used: true,
            },
        ),
        (
            "SSSODCD DEL",
            StateChange::SourceUsage {
                source: Source::Known(KnownSource::Cd),
                used: false,
            },
        ),
        (
            "SSINFFRMDTS 4.30.10.15",
            StateChange::Firmware {
                part: "DTS".to_owned(),
                version: "4.30.10.15".to_owned(),
            },
        ),
        (
            "VIALLHEOSVER:3.139.173",
            StateChange::Firmware {
                part: "HEOSVER".to_owned(),
                version: "3.139.173".to_owned(),
            },
        ),
        (
            "VIALLMAC:MAC_REDACTED",
            StateChange::MacAddress {
                interface: "MAC".to_owned(),
                address: DeviceIdentifier::new("MAC_REDACTED"),
            },
        ),
        (
            "VIALLS/N.SERIAL_REDACTED",
            StateChange::SerialNumber(DeviceIdentifier::new("SERIAL_REDACTED")),
        ),
    ];
    for (line, expected) in expectations {
        assert_eq!(parsed(line), expected, "{line:?}");
    }
}

#[test]
fn half_step_levels_and_dirac_off() {
    let StateChange::ChannelVolume { level: plus, .. } = parsed("CVFL 505") else {
        panic!("not a channel volume");
    };
    assert_eq!(plus.decibels(), 0.5);
    let StateChange::SubwooferLevel {
        index,
        level: minus,
    } = parsed("PSSWL 495")
    else {
        panic!("not a subwoofer level");
    };
    assert_eq!((index, minus.decibels()), (1, -0.5));
    assert_eq!(level("51").decibels(), 1.0);
    assert_eq!(parsed("PSDIRAC OFF"), StateChange::DiracActiveSlot(None));
}

fn menu_entry(category: SoundModeCategory, number: u8, active: bool, name: &str) -> StateChange {
    StateChange::SoundModeMenuEntry(SoundModeMenuEntry {
        category,
        number,
        active,
        name: name.to_owned(),
    })
}

#[test]
fn sound_mode_menu_lines() {
    let music = SoundModeCategory::Known(KnownSoundModeCategory::Music);
    let movie = SoundModeCategory::Known(KnownSoundModeCategory::Movie);
    assert_eq!(
        parsed("OPSMLALL MUS091Stereo"),
        menu_entry(music.clone(), 9, true, "Stereo")
    );
    assert_eq!(
        parsed("OPSMLALL MOV031Dolby Audio - DD + DSurr"),
        menu_entry(movie, 3, true, "Dolby Audio - DD + DSurr")
    );
    assert_eq!(
        parsed("OPSMLALL MOV010Stereo"),
        menu_entry(
            SoundModeCategory::Known(KnownSoundModeCategory::Movie),
            1,
            false,
            "Stereo"
        )
    );
    assert_eq!(parsed("OPSMLALL END"), StateChange::SoundModeMenuEnd);
    assert_eq!(parsed("SSSMG MUS"), StateChange::SoundModeCategory(music));
    assert_eq!(
        parsed("OPSMLALL XYZ010Foo"),
        menu_entry(
            SoundModeCategory::Unknown("XYZ".to_owned()),
            1,
            false,
            "Foo"
        )
    );
    for malformed in [
        "OPSMLALL MUS0",
        "OPSMLALL MUS091",
        "OPSMLALL MUSAB1Stereo",
        "OPSMLALL MUS097Stereo",
    ] {
        assert!(is_unrecognised(malformed), "{malformed}");
    }
}

#[test]
fn zone2_unknown_source_is_kept() {
    assert_eq!(
        parsed("Z2DVD"),
        StateChange::ZoneSource {
            zone: Zone::Zone2,
            source: Source::Unknown("DVD".to_owned())
        }
    );
    for line in ["Z2CVFL 50", "Z2STBY2H", "Z2HPFOFF", "Z2PSBAS 50"] {
        assert!(
            !matches!(parsed(line), StateChange::ZoneSource { .. }),
            "{line:?} -> {:?}",
            parsed(line)
        );
    }
}

#[test]
fn zone2_channel_mode_and_hdmi_audio_are_no_sources() {
    for line in ["Z2CSST", "Z2CSMONO", "Z2HDATHR", "Z2HDAPCM"] {
        assert!(
            !matches!(parsed(line), StateChange::ZoneSource { .. }),
            "{line:?} -> {:?}",
            parsed(line)
        );
    }
}

#[test]
fn device_setting_lines_are_parsed() {
    let expectations = [
        (
            "ECOAUTO",
            StateChange::Eco(EcoMode::Known(KnownEcoMode::Auto)),
        ),
        ("ECOON", StateChange::Eco(EcoMode::Known(KnownEcoMode::On))),
        (
            "DIM DAR",
            StateChange::Dimmer(DimmerLevel::Known(KnownDimmerLevel::Dark)),
        ),
        (
            "DIM BRI",
            StateChange::Dimmer(DimmerLevel::Known(KnownDimmerLevel::Bright)),
        ),
        (
            "STBY30M",
            StateChange::AutoStandby(AutoStandby::Known(KnownAutoStandby::Minutes30)),
        ),
        (
            "STBYOFF",
            StateChange::AutoStandby(AutoStandby::Known(KnownAutoStandby::Off)),
        ),
        (
            "STBY4H",
            StateChange::AutoStandby(AutoStandby::Unknown("4H".to_owned())),
        ),
    ];
    for (line, expected) in expectations {
        assert_eq!(parsed(line), expected, "{line:?}");
    }
    // Zone 2's own auto standby, never the main zone's.
    assert_eq!(
        parsed("Z2STBY2H"),
        StateChange::Zone2Setting(Zone2Setting::AutoStandby(Zone2AutoStandby::TwoHours))
    );
    assert_eq!(
        parsed("SSECOSTS ON"),
        StateChange::Ignored {
            family: "SSECOSTS "
        }
    );
}

#[test]
fn device_settings_are_applied_once() {
    let mut state = ReceiverState::default();
    let dark = DimmerLevel::Known(KnownDimmerLevel::Dark);
    assert_eq!(
        state.apply(StateChange::Dimmer(dark.clone())),
        Some(Changed::Dimmer(dark.clone()))
    );
    assert_eq!(state.apply(StateChange::Dimmer(dark.clone())), None);
    assert_eq!(state.device.dimmer, Some(dark));
    let auto = EcoMode::Known(KnownEcoMode::Auto);
    state.apply(StateChange::Eco(auto.clone()));
    assert_eq!(state.device.eco, Some(auto));
    let off = AutoStandby::Known(KnownAutoStandby::Off);
    state.apply(StateChange::AutoStandby(off.clone()));
    assert_eq!(state.device.auto_standby, Some(off));
}

#[test]
fn dynamic_compression_auto_is_known() {
    assert_eq!(
        parsed("PSDRC AUTO"),
        StateChange::SoundDetail(SoundDetail::DynamicCompression(DynamicCompression::Auto))
    );
}

#[test]
fn speaker_maps_are_kept_raw() {
    assert_eq!(
        parsed("OPINFASP 22022200000000000000000000000000"),
        StateChange::ActiveSpeakers("22022200000000000000000000000000".to_owned())
    );
    assert_eq!(
        parsed("OPINFINS 22222211111111000000"),
        StateChange::InputChannels("22222211111111000000".to_owned())
    );
}

#[test]
fn sensitive_families_never_reach_diagnostics() {
    let lines = [
        ("NSET1IPA 192.0.2.10", "192.0.2.10"),
        ("NSFRN Living Room Receiver", "Living Room"),
        ("R1Cinema Hall", "Cinema Hall"),
        ("SSQS1QSN Movie Night", "Movie Night"),
        ("VIALLPRODUCTID:000100000001", "000100000001"),
        ("VIALLRSTR:000000000001", "000000000001"),
    ];
    let mut state = ReceiverState::default();
    for (line, secret) in lines {
        let change = parsed(line);
        assert!(
            matches!(change, StateChange::Ignored { .. }),
            "{line:?} -> {change:?}"
        );
        assert!(!format!("{change:?}").contains(secret), "{change:?}");
        assert_eq!(state.apply(change), None);
    }
    assert!(state.unrecognised.is_empty(), "{:?}", state.unrecognised);
    let debug = format!("{state:?}");
    for (_, secret) in lines {
        assert!(!debug.contains(secret), "{secret} in {debug}");
    }
}

#[test]
fn on_screen_menu_lines_are_parsed() {
    assert_eq!(parsed("MNMEN ON"), StateChange::OnScreenMenu(true));
    assert_eq!(parsed("MNMEN OFF"), StateChange::OnScreenMenu(false));
    assert_eq!(
        parsed("MNMEN XX"),
        StateChange::Unrecognised("MNMEN XX".to_owned())
    );
    let mut state = ReceiverState::default();
    assert_eq!(
        state.apply(StateChange::OnScreenMenu(true)),
        Some(Changed::OnScreenMenu(true))
    );
    assert_eq!(state.apply(StateChange::OnScreenMenu(true)), None);
    assert_eq!(state.on_screen_menu, Some(true));
}
