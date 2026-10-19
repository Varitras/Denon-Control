use std::fs;
use std::path::PathBuf;

use denon_protocol::{
    Channel, DeviceIdentifier, DynamicCompression, DynamicVolumeLevel, KnownChannel,
    KnownDynamicCompression, KnownDynamicVolumeLevel, KnownMultEqMode, KnownSoundMode, KnownSource,
    MultEqMode, SleepTimer, SoundMode, Source, StateChange, Volume, Zone, parse_line,
};

const FIXTURE_FILES: &[&str] = &["x3800h.txt", "x3600h.txt"];
const IGNORED_FILE: &str = "ignored.txt";
const REASON_SEPARATOR: &str = " | ";
const COMMENT_MARKER: char = '#';

fn telnet_fixture_directory() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/telnet")
}

fn fixture_lines() -> impl Iterator<Item = String> {
    FIXTURE_FILES.iter().flat_map(|name| {
        let text = fs::read_to_string(telnet_fixture_directory().join(name)).expect("fixture");
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    })
}

/// `(prefix, reason)` pairs from `ignored.txt`, one `PREFIX | reason` entry per line.
fn ignored_entries() -> Vec<(String, String)> {
    let text = fs::read_to_string(telnet_fixture_directory().join(IGNORED_FILE)).expect("ignored");
    text.lines()
        .filter(|line| !line.is_empty() && !line.starts_with(COMMENT_MARKER))
        .map(|line| {
            let (prefix, reason) = line
                .split_once(REASON_SEPARATOR)
                .unwrap_or_else(|| panic!("entry without reason: {line:?}"));
            (prefix.to_owned(), reason.trim().to_owned())
        })
        .collect()
}

fn load_ignored_prefixes() -> Vec<String> {
    ignored_entries()
        .into_iter()
        .map(|(prefix, _)| prefix)
        .collect()
}

fn is_unrecognised(line: &str) -> bool {
    matches!(parse_line(line.as_bytes()), StateChange::Unrecognised(_))
}

#[test]
fn every_fixture_line_is_parsed_or_deliberately_ignored() {
    let ignored = load_ignored_prefixes();
    let undecided: Vec<String> = fixture_lines()
        .filter(|line| is_unrecognised(line))
        .filter(|line| !ignored.iter().any(|prefix| line.starts_with(prefix)))
        .collect();
    assert!(
        undecided.is_empty(),
        "add a parser rule or an ignored.txt entry with a reason for: {undecided:?}"
    );
}

#[test]
fn every_ignored_entry_has_a_reason_and_is_still_needed() {
    let unrecognised: Vec<String> = fixture_lines()
        .filter(|line| is_unrecognised(line))
        .collect();
    for (prefix, reason) in ignored_entries() {
        assert!(!reason.is_empty(), "no reason for {prefix:?}");
        assert!(
            unrecognised.iter().any(|line| line.starts_with(&prefix)),
            "ignored.txt entry {prefix:?} matches no unrecognised fixture line; remove it"
        );
    }
}

fn parsed(line: &str) -> StateChange {
    parse_line(line.as_bytes())
}

fn volume(digits: &str) -> Volume {
    Volume::from_telnet(digits).unwrap()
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

#[test]
fn audio_and_signal_lines() {
    assert_eq!(parsed("PSDIRAC 2"), StateChange::DiracActiveSlot(2));
    assert_eq!(
        parsed("SSINFAISFSV 48K"),
        StateChange::SampleRate("48K".to_owned())
    );
    assert_eq!(
        parsed("SSINFAISFOR 3/2/.1"),
        StateChange::ChannelLayout("3/2/.1".to_owned())
    );
    assert_eq!(
        parsed("CVFL 50"),
        StateChange::ChannelVolume {
            channel: Channel::Known(KnownChannel::FrontLeft),
            level: 0
        }
    );
    assert_eq!(
        parsed("PSSWL 50"),
        StateChange::SubwooferLevel { index: 1, level: 0 }
    );
    assert_eq!(
        parsed("PSSWL2 51"),
        StateChange::SubwooferLevel { index: 2, level: 1 }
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
        "PSDIRAC OFF",
        "CVEND",
        "SSFUN END",
        "SSINFFRM END",
        "OPDLSSL999NAME X",
        "Z2STBY2H",
        "SLP12345",
        "MSQUICKX",
        "",
        "VIALLEND:END",
        "PSREFLEV +5",
        "PSDIRAC +2",
        "MSQUICK+1",
        "SLP+10",
    ] {
        assert!(is_unrecognised(line), "{line:?} -> {:?}", parsed(line));
    }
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
        ("PSBAS 44", StateChange::Bass(-6)),
        ("PSTRE 56", StateChange::Treble(6)),
        ("PSLFE 10", StateChange::Lfe(-10)),
        (
            "PSDRC MID",
            StateChange::DynamicCompression(DynamicCompression::Known(
                KnownDynamicCompression::Middle,
            )),
        ),
        ("PSCINEMA EQ.OFF", StateChange::CinemaEq(false)),
        ("PSLOM ON", StateChange::LoudnessManagement(true)),
        (
            "CVSW2 50",
            StateChange::ChannelVolume {
                channel: Channel::Known(KnownChannel::Subwoofer2),
                level: 0,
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
