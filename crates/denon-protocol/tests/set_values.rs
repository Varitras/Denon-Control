use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, Command, Connector, ConnectorKind, DeviceDetail, DeviceDetailKind, FrontSpeakers,
    HdmiAudioOutput, Intensity, ProtocolError, SoundDetail, SoundDetailKind, Source, SpeakerPreset,
    StateChange, VideoProcessing, Zone, Zone2Channel, Zone2HdmiAudio, Zone2Setting, encode,
    parse_line,
};

fn capabilities(zones: u8) -> Capabilities {
    Capabilities {
        model: "AVC-TEST".to_owned(),
        mac: None,
        zones,
        has_dirac: true,
        has_audyssey: false,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

fn encoded(command: Command) -> String {
    encode(&command, Some(&capabilities(2))).unwrap_or_else(|error| panic!("{command:?}: {error}"))
}

/// Probe lines of the three families (2026-10-24/25) and the sheet's other values.
const LINES: &[&str] = &[
    "PSDEH OFF",
    "PSDEH HIGH",
    "PSDELAY 000",
    "PSDELAY 500",
    "PSDEL 000",
    "PSBSC 00",
    "PSBSC 16",
    "PSGEQ OFF",
    "PSHEQ OFF",
    "PSRSTR OFF",
    "PSRSTR HI",
    "PSRSTR MED",
    "PSLFC OFF",
    "PSCNTAMT 04",
    "PSCES OFF",
    "PSSPV ON",
    "PSNEURAL ON",
    "PSDIC 00",
    "PSIMAX AUTO",
    "PSIMAXAUD AUTO",
    "PSIMAXAUD MANUAL",
    "PSIMAXHPF 080",
    "PSIMAXLPF 120",
    "PSIMAXSWO LFE",
    "PSIMAXSWO L+M",
    "PSEFF 00",
    "PSAUROPR MED",
    "PSAUROPR SPE",
    "PSAUROST 12",
    "PSAUROMODE EXP",
    "PSAUROMODE DRCT",
    "Z2PSBAS 50",
    "Z2PSTRE 60",
    "Z2CVFL 38",
    "Z2CVFR 62",
    "Z2CSST",
    "Z2CSMONO",
    "Z2HPFON",
    "Z2HPFOFF",
    "Z2HDA THR",
    "Z2HDA PCM",
    "Z2STBY2H",
    "Z2STBY8H",
    "Z2STBYOFF",
    "VSMONIAUTO",
    "VSMONI2",
    "VSAUDIO AMP",
    "VSAUDIO TV",
    "VSVPMAUTO",
    "VSVPMBYP",
    "VSSCHOFF",
    "VSSCHAUTO",
    "SDEARC",
    "SDNO",
    "SDAUTO",
    "BTTX OFF",
    "BTTX ON",
    "BTTX SP",
    "BTTX BT",
    "SPPR 1",
    "SPPR 2",
    "PSSP:HF",
    "PSSP:FL",
    "PSFRONT SPA",
    "PSFRONT A+B",
];

/// The set form is the answer form, so every value must come back as the line it was read from.
#[test]
fn every_value_round_trips_through_its_answer_form() {
    for line in LINES {
        let answer_form = match parse_line(line.as_bytes()) {
            StateChange::SoundDetail(detail) => detail.to_telnet(),
            StateChange::Zone2Setting(setting) => setting.to_telnet(),
            StateChange::DeviceDetail(detail) => detail.to_telnet(),
            other => panic!("{line} parsed as {other:?}"),
        };
        assert_eq!(&answer_form, line);
    }
}

#[test]
fn settable_values_encode_as_their_answer_form() {
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::AudioDelay(1))),
        "PSDELAY 001"
    );
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::ImaxHighPass(90))),
        "PSIMAXHPF 090"
    );
    assert_eq!(
        encoded(Command::SetZone2Setting(Zone2Setting::HdmiAudio(
            Zone2HdmiAudio::Pcm
        ))),
        "Z2HDA PCM"
    );
    assert_eq!(
        encoded(Command::SetDeviceDetail(DeviceDetail::HdmiAudioOutput(
            HdmiAudioOutput::Television
        ))),
        "VSAUDIO TV"
    );
    assert_eq!(
        encoded(Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(
            SpeakerPreset::Two
        ))),
        "SPPR 2"
    );
}

/// Taken while headphones are plugged in (X3800H, 2026-12-26).
#[test]
fn the_headphone_eq_can_be_set() {
    for (on, line) in [(true, "PSHEQ ON"), (false, "PSHEQ OFF")] {
        let command = Command::SetSoundDetail(SoundDetail::HeadphoneEq(on));
        assert_eq!(encoded(command), line);
    }
}

/// The probe of 2026-10-25 got no echo for these; zone 2 bass has its own command.
#[test]
fn values_outside_the_settable_lists_are_refused() {
    for command in [
        Command::SetSoundDetail(SoundDetail::NeuralX(true)),
        Command::SetZone2Setting(Zone2Setting::Bass(1)),
        Command::SetDeviceDetail(DeviceDetail::VideoProcessing(VideoProcessing::Game)),
        Command::SetDeviceDetail(DeviceDetail::FrontSpeakers(FrontSpeakers::B)),
    ] {
        assert!(
            matches!(
                encode(&command, Some(&capabilities(2))),
                Err(ProtocolError::Unsupported { .. })
            ),
            "{command:?}"
        );
    }
}

/// A value the parser would not take back is never sent.
#[test]
fn values_outside_the_sheet_are_refused() {
    for command in [
        Command::SetSoundDetail(SoundDetail::AudioDelay(501)),
        Command::SetSoundDetail(SoundDetail::BassSync(17)),
        Command::SetSoundDetail(SoundDetail::ImaxHighPass(50)),
        Command::SetSoundDetail(SoundDetail::ImaxLowPass(1000)),
    ] {
        assert!(
            matches!(
                encode(&command, Some(&capabilities(2))),
                Err(ProtocolError::Unsupported { .. })
            ),
            "{command:?}"
        );
    }
}

/// `BTTX ON` is echoed together with `BTTX SP` and `OPTXM` lines (probe 2026-10-25).
#[test]
fn bluetooth_transmitter_is_confirmed_only_by_its_own_line() {
    let rule = Command::SetDeviceDetail(DeviceDetail::BluetoothTransmitter(true)).confirmation();
    assert!(rule.is_confirmed_by(&parse_line(b"BTTX ON")));
    assert!(!rule.is_confirmed_by(&parse_line(b"BTTX SP")));
    assert!(!rule.is_confirmed_by(&parse_line(b"OPTXM ACT")));
}

/// Each was answered while headphones were connected (X3800H, 2026-12-26).
#[test]
fn the_bluetooth_output_and_connection_can_be_set() {
    for line in ["BTTX BT", "BTTX SP", "OPTXM CON", "OPTXM DIS"] {
        let StateChange::DeviceDetail(detail) = parse_line(line.as_bytes()) else {
            panic!("{line} is no device detail");
        };
        assert_eq!(encoded(Command::SetDeviceDetail(detail)), line);
    }
}

/// The answer can start with a block that still tells the old state (X3800H, 2026-12-26).
#[test]
fn a_reconnection_is_confirmed_only_by_the_connected_line() {
    let StateChange::DeviceDetail(connected) = parse_line(b"OPTXM CON") else {
        panic!("no device detail");
    };
    let rule = Command::SetDeviceDetail(connected).confirmation();
    for line in ["BTTX ON", "BTTX SP", "OPTXM ACT", "OPTXM DIS", "OPTXM END"] {
        assert!(
            !rule.is_confirmed_by(&parse_line(line.as_bytes())),
            "{line}"
        );
    }
    assert!(rule.is_confirmed_by(&parse_line(b"OPTXM CON")));
}

#[test]
fn zone2_settings_need_zone2() {
    let command = Command::SetZone2Setting(Zone2Setting::HighPass(true));
    assert!(encode(&command, Some(&capabilities(1))).is_err());
}

/// Each prefix is written three times (parse rule, query, set prefix);
/// the round trip above ties the set prefix to the parse rule, this ties it to the query.
#[test]
fn queries_and_set_prefixes_agree() {
    let stem = |line: &str| line.trim_end_matches('?').trim_end().to_owned();
    for kind in SoundDetailKind::ALL {
        assert_eq!(stem(kind.query()), stem(kind.prefix()), "{kind:?}");
    }
    for kind in DeviceDetailKind::ALL {
        assert_eq!(
            stem(kind.answering_query()),
            stem(kind.prefix()),
            "{kind:?}"
        );
    }
}

/// The answer form was built before the settable check, and a level
/// far outside the range overflowed (a panic in debug builds).
#[test]
fn extreme_zone2_levels_are_refused_without_a_panic() {
    for decibels in [i8::MIN, -51, 78, i8::MAX] {
        for setting in [
            Zone2Setting::Bass(decibels),
            Zone2Setting::Treble(decibels),
            Zone2Setting::ChannelLevel {
                channel: Zone2Channel::FrontLeft,
                decibels,
            },
        ] {
            let _ = setting.to_telnet();
            let command = Command::SetZone2Setting(setting);
            assert!(
                encode(&command, Some(&capabilities(2))).is_err(),
                "{setting:?}"
            );
        }
        let bass = Command::Zone2Bass(decibels);
        assert!(encode(&bass, Some(&capabilities(2))).is_err(), "{decibels}");
    }
}

/// Write probe 2026-10-26: Effect Level is echoed in Rock Arena, Jazz Club, Video Game and Mono
/// Movie, Delay Time in Matrix, exactly where AppCommand0300 reports them as available.
#[test]
fn effect_level_and_delay_time_are_settable() {
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::EffectLevel(11))),
        "PSEFF 11"
    );
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::DelayTime(31))),
        "PSDEL 031"
    );
    let too_high = Command::SetSoundDetail(SoundDetail::EffectLevel(16));
    assert!(encode(&too_high, Some(&capabilities(2))).is_err());
}

/// The receiver reports `PSEFF 00` in Multi Ch In, but the sheet sets 1-15: the value read is no
/// value to send.
#[test]
fn effect_level_zero_is_read_but_not_sent() {
    assert_eq!(
        parse_line(b"PSEFF 00"),
        StateChange::SoundDetail(SoundDetail::EffectLevel(0))
    );
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::EffectLevel(1))),
        "PSEFF 01"
    );
    let zero = Command::SetSoundDetail(SoundDetail::EffectLevel(0));
    assert!(encode(&zero, Some(&capabilities(2))).is_err());
}

/// The X3600H reports values that the sheet does not offer (2026-12-17): the receiver's word
/// counts when reading, the sheet when sending.
#[test]
fn values_outside_the_sheet_are_read_but_not_sent() {
    for (line, detail) in [
        ("PSCNTAMT 00", SoundDetail::ContainmentAmount(0)),
        ("PSIMAXHPF 050", SoundDetail::ImaxHighPass(50)),
        ("PSIMAXLPF 060", SoundDetail::ImaxLowPass(60)),
    ] {
        assert_eq!(
            parse_line(line.as_bytes()),
            StateChange::SoundDetail(detail)
        );
        let set = Command::SetSoundDetail(detail);
        assert!(encode(&set, Some(&capabilities(2))).is_err(), "{line}");
    }
}

/// The sheet leaves 70 Hz out; the X3800H took it for both filters (2026-12-20).
#[test]
fn the_imax_filters_take_seventy_hertz() {
    for (detail, line) in [
        (SoundDetail::ImaxHighPass(70), "PSIMAXHPF 070"),
        (SoundDetail::ImaxLowPass(70), "PSIMAXLPF 070"),
    ] {
        assert_eq!(encoded(Command::SetSoundDetail(detail)), line);
    }
}

/// Write probe 2026-10-27: Restorer is echoed in the upmixer modes (where AppCommand0300 offers
/// it), Center Spread in Dolby Surround.
#[test]
fn restorer_and_center_spread_are_settable() {
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::Restorer(
            Intensity::Low
        ))),
        "PSRSTR LOW"
    );
    assert_eq!(
        encoded(Command::SetSoundDetail(SoundDetail::CenterSpread(true))),
        "PSCES ON"
    );
}

/// The receiver ignores a slot it does not have, so the recall could only end unconfirmed.
#[test]
fn a_quick_select_slot_beyond_the_receivers_is_refused() {
    let mut four_slots = capabilities(2);
    four_slots.quick_select_slots = Some(4);
    let recall = |slot| Command::QuickSelectRecall {
        zone: Zone::Main,
        slot,
    };
    assert!(matches!(
        encode(&recall(5), Some(&four_slots)),
        Err(ProtocolError::Unsupported { .. })
    ));
    assert_eq!(
        encode(&recall(4), Some(&four_slots)).expect("slot 4"),
        "MSQUICK4"
    );
}

/// The X3600H reports AUX1 on its front socket (`SSHDMAUX1 FRO`); that assignment is only read.
#[test]
fn front_hdmi_is_read_but_never_sent() {
    let command = Command::SetSourceConnector {
        source: Source::from_token("AUX1"),
        kind: ConnectorKind::Hdmi,
        connector: Connector::FrontHdmi,
    };
    assert!(matches!(
        encode(&command, Some(&capabilities(2))),
        Err(ProtocolError::Unsupported { .. })
    ));
}
