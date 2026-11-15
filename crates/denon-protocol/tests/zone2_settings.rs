use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, Changed, Command, ProtocolError, QueryTarget, ReceiverState, StateChange,
    Zone2AutoStandby, Zone2Channel, Zone2Channels, Zone2HdmiAudio, Zone2Setting, Zone2SettingKind,
    encode, parse_line,
};

fn setting(line: &str) -> Option<Zone2Setting> {
    match parse_line(line.as_bytes()) {
        StateChange::Zone2Setting(setting) => Some(setting),
        _ => None,
    }
}

fn level(channel: Zone2Channel, decibels: i8) -> Zone2Setting {
    Zone2Setting::ChannelLevel { channel, decibels }
}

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

/// The X3800H's answers (read probe 2026-10-25) and the sheet's other values.
#[test]
fn parses_every_probe_line() {
    for (line, expected) in [
        ("Z2PSBAS 50", Zone2Setting::Bass(0)),
        ("Z2PSBAS 40", Zone2Setting::Bass(-10)),
        ("Z2PSTRE 50", Zone2Setting::Treble(0)),
        ("Z2PSTRE 60", Zone2Setting::Treble(10)),
        ("Z2CVFL 50", level(Zone2Channel::FrontLeft, 0)),
        ("Z2CVFL 38", level(Zone2Channel::FrontLeft, -12)),
        ("Z2CVFR 50", level(Zone2Channel::FrontRight, 0)),
        ("Z2CVFR 62", level(Zone2Channel::FrontRight, 12)),
        ("Z2CSST", Zone2Setting::Channels(Zone2Channels::Stereo)),
        ("Z2CSMONO", Zone2Setting::Channels(Zone2Channels::Mono)),
        ("Z2HPFOFF", Zone2Setting::HighPass(false)),
        ("Z2HPFON", Zone2Setting::HighPass(true)),
        (
            "Z2HDA THR",
            Zone2Setting::HdmiAudio(Zone2HdmiAudio::Through),
        ),
        ("Z2HDA PCM", Zone2Setting::HdmiAudio(Zone2HdmiAudio::Pcm)),
        (
            "Z2STBY2H",
            Zone2Setting::AutoStandby(Zone2AutoStandby::TwoHours),
        ),
        (
            "Z2STBY4H",
            Zone2Setting::AutoStandby(Zone2AutoStandby::FourHours),
        ),
        (
            "Z2STBY8H",
            Zone2Setting::AutoStandby(Zone2AutoStandby::EightHours),
        ),
        (
            "Z2STBYOFF",
            Zone2Setting::AutoStandby(Zone2AutoStandby::Off),
        ),
    ] {
        assert_eq!(setting(line), Some(expected), "{line}");
    }
}

const OUTSIDE_THE_SHEET: &[&str] = &[
    "Z2PSBAS 39",
    "Z2PSBAS 61",
    "Z2PSTRE 39",
    "Z2PSTRE 61",
    "Z2CVFL 37",
    "Z2CVFR 63",
    "Z2CVFL 505",
    "Z2CVFL 5",
    "Z2CSXX",
    "Z2HPFAUTO",
    "Z2HDA XX",
    "Z2STBY3H",
];

#[test]
fn rejects_values_outside_the_sheet() {
    for line in OUTSIDE_THE_SHEET {
        assert_eq!(
            parse_line(line.as_bytes()),
            StateChange::Unrecognised((*line).to_owned()),
            "{line}"
        );
    }
}

#[test]
fn setting_lines_never_become_a_zone2_source() {
    let probe_lines = [
        "Z2PSBAS 50",
        "Z2CVFL 50",
        "Z2CSST",
        "Z2HPFOFF",
        "Z2HDA PCM",
        "Z2STBY2H",
    ];
    for line in probe_lines.iter().chain(OUTSIDE_THE_SHEET) {
        let change = parse_line(line.as_bytes());
        assert!(
            !matches!(change, StateChange::ZoneSource { .. }),
            "{line} parsed as {change:?}"
        );
    }
}

#[test]
fn every_kind_is_answered_by_its_query() {
    let answers = [
        (Zone2SettingKind::Bass, "Z2PSBAS ?", "Z2PSBAS 50"),
        (Zone2SettingKind::Treble, "Z2PSTRE ?", "Z2PSTRE 50"),
        (Zone2SettingKind::ChannelLevels, "Z2CV?", "Z2CVFL 50"),
        (Zone2SettingKind::ChannelLevels, "Z2CV?", "Z2CVFR 50"),
        (Zone2SettingKind::Channels, "Z2CS?", "Z2CSST"),
        (Zone2SettingKind::HighPass, "Z2HPF?", "Z2HPFOFF"),
        (Zone2SettingKind::HdmiAudio, "Z2HDA?", "Z2HDA THR"),
        (Zone2SettingKind::AutoStandby, "Z2STBY?", "Z2STBY2H"),
    ];
    for (kind, query, answer) in answers {
        assert_eq!(kind.query(), query, "{kind:?}");
        let command = Command::Query(QueryTarget::Zone2Setting(kind));
        assert_eq!(
            encode(&command, Some(&capabilities(2))).as_deref(),
            Ok(query)
        );
        let change = parse_line(answer.as_bytes());
        assert!(command.confirmation().is_confirmed_by(&change), "{answer}");
    }
    assert_eq!(Zone2SettingKind::ALL.len(), 7);
}

#[test]
fn zone2_setting_queries_need_zone2() {
    for kind in Zone2SettingKind::ALL {
        let command = Command::Query(QueryTarget::Zone2Setting(kind));
        assert!(
            encode(&command, Some(&capabilities(1))).is_err(),
            "{kind:?}"
        );
    }
}

#[test]
fn state_keeps_the_latest_zone2_setting() {
    let mut state = ReceiverState::default();
    let left = level(Zone2Channel::FrontLeft, 1);
    let right = level(Zone2Channel::FrontRight, 0);
    assert_eq!(
        state.apply(StateChange::Zone2Setting(left)),
        Some(Changed::Zone2Setting(left))
    );
    assert_eq!(
        state.apply(StateChange::Zone2Setting(right)),
        Some(Changed::Zone2Setting(right))
    );
    assert_eq!(state.zone2_settings.front_left, Some(1));
    assert_eq!(state.zone2_settings.front_right, Some(0));
    assert_eq!(state.apply(StateChange::Zone2Setting(left)), None);
    let hdmi = Zone2Setting::HdmiAudio(Zone2HdmiAudio::Pcm);
    state.apply(StateChange::Zone2Setting(hdmi));
    assert_eq!(state.zone2_settings.hdmi_audio, Some(Zone2HdmiAudio::Pcm));
}

fn encoded(command: Command) -> String {
    encode(&command, Some(&capabilities(2))).unwrap_or_else(|error| panic!("{command:?}: {error}"))
}

#[test]
fn encodes_zone2_sets() {
    assert_eq!(encoded(Command::Zone2Bass(2)), "Z2PSBAS 52");
    assert_eq!(encoded(Command::Zone2Treble(-3)), "Z2PSTRE 47");
    assert_eq!(
        encoded(Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontLeft,
            decibels: 1
        }),
        "Z2CVFL 51"
    );
    assert_eq!(
        encoded(Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels: -12
        }),
        "Z2CVFR 38"
    );
}

#[test]
fn refuses_zone2_sets_out_of_range() {
    let refused = [
        Command::Zone2Bass(11),
        Command::Zone2Treble(-11),
        Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontLeft,
            decibels: 13,
        },
        Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels: -13,
        },
    ];
    for command in refused {
        assert!(
            matches!(
                encode(&command, Some(&capabilities(2))),
                Err(ProtocolError::OutOfRange { .. })
            ),
            "{command:?}"
        );
    }
    assert!(encode(&Command::Zone2Bass(0), Some(&capabilities(1))).is_err());
}

/// A level set's echo carries both channels; only the set channel's line confirms it.
#[test]
fn zone2_level_set_is_confirmed_by_its_own_line() {
    let command = Command::Zone2ChannelLevel {
        channel: Zone2Channel::FrontLeft,
        decibels: 1,
    };
    let rule = command.confirmation();
    assert!(rule.is_confirmed_by(&parse_line(b"Z2CVFL 51")));
    assert!(!rule.is_confirmed_by(&parse_line(b"Z2CVFR 50")));
    assert!(!rule.is_confirmed_by(&parse_line(b"Z2CVFL 50")));
    assert!(
        Command::Zone2Bass(2)
            .confirmation()
            .is_confirmed_by(&parse_line(b"Z2PSBAS 52"))
    );
}
