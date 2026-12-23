use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, Channel, ChannelLevel, Command, CrossoverGroup, CrossoverSetting, DistanceUnit,
    FeetRatio, KnownChannel, ProtocolError, QueryTarget, ReceiverState, SpeakerSetupKind,
    SpeakerSetupLine, StateChange, TactileTransducer, encode, parse_line, parse_speaker_layout,
    parse_xml_tree,
};

fn setup_line(line: &str) -> Option<SpeakerSetupLine> {
    match parse_line(line.as_bytes()) {
        StateChange::SpeakerSetup(setup) => Some(setup),
        _ => None,
    }
}

fn known(channel: KnownChannel) -> Channel {
    Channel::Known(channel)
}

fn level(digits: &str) -> ChannelLevel {
    ChannelLevel::from_telnet(digits).unwrap()
}

/// After `SPPR 2` the receiver sent `SSCFRFRO FUL` (Full Band, the Web
/// Control's other crossover choice); it stayed unparsed and the old frequency stayed shown.
#[test]
fn full_band_crossover_is_read() {
    assert_eq!(
        setup_line("SSCFRFRO FUL"),
        Some(SpeakerSetupLine::Crossover {
            group: CrossoverGroup::Front,
            setting: CrossoverSetting::FullBand,
        })
    );
    let mut state = ReceiverState::default();
    state.apply(parse_line(b"SSCFRFRO 080"));
    state.apply(parse_line(b"SSCFRFRO FUL"));
    assert_eq!(
        state.speaker_setup.crossovers.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::FullBand)
    );
}

/// The X3800H's answers (probes 2026-10-25).
#[test]
fn parses_every_probe_line() {
    let expected = [
        (
            "SSLEVFL 495",
            SpeakerSetupLine::Level {
                channel: known(KnownChannel::FrontLeft),
                level: level("495"),
            },
        ),
        (
            "SSLEVSW2 51",
            SpeakerSetupLine::Level {
                channel: known(KnownChannel::Subwoofer2),
                level: level("51"),
            },
        ),
        (
            "SSSDESL 0040",
            SpeakerSetupLine::Distance {
                channel: known(KnownChannel::SurroundLeft),
                raw: 40,
            },
        ),
        (
            "SSSDEC 0360",
            SpeakerSetupLine::Distance {
                channel: known(KnownChannel::Center),
                raw: 360,
            },
        ),
        (
            "SSCFRFRO 080",
            SpeakerSetupLine::Crossover {
                group: CrossoverGroup::Front,
                setting: CrossoverSetting::Hertz(80),
            },
        ),
        ("SSTTR OFF", SpeakerSetupLine::TactileTransducerOn(false)),
        ("SSTTRLEV 50", SpeakerSetupLine::TactileTransducerLevel(0)),
        ("SSTTRLEV 40", SpeakerSetupLine::TactileTransducerLevel(-10)),
        (
            "SSTTRLPF 080",
            SpeakerSetupLine::TactileTransducerLowPass(80),
        ),
        (
            "SSSPCSWM STD",
            SpeakerSetupLine::Configuration {
                name: "SWM".to_owned(),
                value: "STD".to_owned(),
            },
        ),
    ];
    for (line, setup) in expected {
        assert_eq!(setup_line(line), Some(setup), "{line}");
    }
    assert_eq!(level("495").decibels(), -0.5);
    assert_eq!(level("51").decibels(), 1.0);
}

#[test]
fn rejects_values_outside_the_sheet() {
    for line in [
        "SSLEVFL 375",
        "SSSDESL 41",
        "SSSDESL 00041",
        "SSCFRFRO 050",
        "SSCFRXXX 080",
        "SSTTRLEV 39",
        "SSTTRLEV 61",
        "SSTTRLPF 050",
    ] {
        assert_eq!(
            parse_line(line.as_bytes()),
            StateChange::Unrecognised(line.to_owned()),
            "{line}"
        );
    }
}

/// The unexplained `SSSDESTP` and the `SSTTL` mirror of `SSLEV` are no values.
#[test]
fn unexplained_lines_and_mirrors_stay_ignored() {
    for line in ["SSSDESTP 01S", "SSTTLFL 495", "SSTTL END"] {
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::Ignored { .. }),
            "{line}"
        );
    }
}

#[test]
fn list_end_markers_complete_their_list() {
    for (line, kind) in [
        ("SSLEV END", SpeakerSetupKind::Levels),
        ("SSSDE END", SpeakerSetupKind::Distances),
        ("SSCFR END", SpeakerSetupKind::Crossovers),
        ("SSTTR END", SpeakerSetupKind::TactileTransducer),
    ] {
        assert_eq!(
            parse_line(line.as_bytes()),
            StateChange::SpeakerSetupEnd(kind),
            "{line}"
        );
    }
}

#[test]
fn every_kind_is_answered_by_its_query() {
    // A list is answered only by its end marker, the configuration (no marker) by any line.
    let answers = [
        (SpeakerSetupKind::Configuration, "SSSPC ?", "SSSPCFRO YES"),
        (SpeakerSetupKind::Levels, "SSLEV ?", "SSLEV END"),
        (SpeakerSetupKind::Distances, "SSSDE ?", "SSSDE END"),
        (SpeakerSetupKind::Crossovers, "SSCFR ?", "SSCFR END"),
        (SpeakerSetupKind::TactileTransducer, "SSTTR ?", "SSTTR END"),
    ];
    for (kind, query, answer) in answers {
        assert_eq!(kind.query(), query, "{kind:?}");
        let command = Command::Query(QueryTarget::SpeakerSetup(kind));
        assert_eq!(QueryTarget::SpeakerSetup(kind).telnet(), query);
        let change = parse_line(answer.as_bytes());
        assert!(command.confirmation().is_confirmed_by(&change), "{answer}");
    }
    let levels = Command::Query(QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels));
    assert!(
        !levels
            .confirmation()
            .is_confirmed_by(&parse_line(b"SSLEVFL 495"))
    );
    assert_eq!(SpeakerSetupKind::ALL.len(), 5);
}

const LAYOUT_PAGE: &str = include_str!("fixtures/http/ajax_speakers_4_x3800h.xml");
const X3600H_LAYOUT_PAGE: &str = include_str!("fixtures/http/ajax_speakers_4_x3600h.xml");

fn setup(line: &str) -> StateChange {
    StateChange::SpeakerSetup(setup_line(line).unwrap_or_else(|| panic!("{line}")))
}

/// A repeated state change keeps the latest value.
#[test]
fn state_keeps_the_latest_speaker_setup_value() {
    let mut state = ReceiverState::default();
    assert!(state.apply(setup("SSLEVFL 495")).is_some());
    assert_eq!(state.apply(setup("SSLEVFL 495")), None);
    state.apply(setup("SSSDESL 0040"));
    state.apply(setup("SSCFRFRO 080"));
    state.apply(setup("SSTTRLEV 40"));
    state.apply(setup("SSTTRLPF 090"));
    state.apply(setup("SSTTR OFF"));
    state.apply(setup("SSSPCSWF 2SP"));
    state.apply(setup("SSSPCSWF NON"));
    let speakers = &state.speaker_setup;
    assert_eq!(
        speakers.levels.get(&known(KnownChannel::FrontLeft)),
        Some(&level("495"))
    );
    assert_eq!(
        speakers.distances.get(&known(KnownChannel::SurroundLeft)),
        Some(&40)
    );
    assert_eq!(
        speakers.crossovers.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::Hertz(80))
    );
    assert_eq!(
        speakers.tactile_transducer,
        TactileTransducer {
            on: Some(false),
            level: Some(-10),
            low_pass: Some(90),
        }
    );
    assert_eq!(
        speakers.configuration.get("SWF").map(String::as_str),
        Some("NON")
    );
}

fn capabilities() -> Capabilities {
    Capabilities {
        model: "AVC-TEST".to_owned(),
        mac: None,
        zones: 2,
        has_dirac: true,
        has_audyssey: false,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

fn encoded(command: Command) -> String {
    encode(&command, Some(&capabilities())).unwrap_or_else(|error| panic!("{command:?}: {error}"))
}

#[test]
fn encodes_speaker_setup_sets() {
    let decibels = |value: f32| ChannelLevel::from_decibels(value).unwrap();
    assert_eq!(
        encoded(Command::SpeakerLevel {
            channel: KnownChannel::FrontLeft,
            level: decibels(0.0)
        }),
        "SSLEVFL 50"
    );
    assert_eq!(
        encoded(Command::SpeakerLevel {
            channel: KnownChannel::FrontLeft,
            level: decibels(-12.0)
        }),
        "SSLEVFL 38"
    );
    assert_eq!(
        encoded(Command::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 41
        }),
        "SSSDESL 0041"
    );
    assert_eq!(
        encoded(Command::Crossover {
            group: CrossoverGroup::Front,
            hertz: 90
        }),
        "SSCFRFRO 090"
    );
    assert_eq!(encoded(Command::TactileTransducer(true)), "SSTTR ON");
    assert_eq!(encoded(Command::TactileTransducer(false)), "SSTTR OFF");
    assert_eq!(encoded(Command::TactileTransducerLevel(-10)), "SSTTRLEV 40");
    assert_eq!(
        encoded(Command::TactileTransducerLowPass(90)),
        "SSTTRLPF 090"
    );
}

#[test]
fn refuses_speaker_setup_sets_out_of_range() {
    let refused = [
        Command::SpeakerLevel {
            channel: KnownChannel::FrontLeft,
            level: ChannelLevel::from_decibels(-12.5).unwrap(),
        },
        Command::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 1801,
        },
        Command::Crossover {
            group: CrossoverGroup::Front,
            hertz: 50,
        },
        Command::TactileTransducerLevel(11),
        Command::TactileTransducerLowPass(50),
    ];
    for command in refused {
        assert!(
            matches!(
                encode(&command, Some(&capabilities())),
                Err(ProtocolError::OutOfRange { .. })
            ),
            "{command:?}"
        );
    }
}

/// The X3600H's crossover page lists no 70 Hz; the X3800H's does.
#[test]
fn seventy_hertz_is_refused_where_the_model_does_not_offer_it() {
    let with_model = |model: &str| Capabilities {
        model: model.to_owned(),
        ..capabilities()
    };
    let x3600h = with_model("AVR-X3600H");
    for command in [
        Command::Crossover {
            group: CrossoverGroup::Front,
            hertz: 70,
        },
        Command::TactileTransducerLowPass(70),
    ] {
        assert!(
            matches!(
                encode(&command, Some(&x3600h)),
                Err(ProtocolError::OutOfRange { .. })
            ),
            "{command:?}"
        );
        assert!(encode(&command, Some(&with_model("AVC-X3800H"))).is_ok());
    }
    let sixty = Command::Crossover {
        group: CrossoverGroup::Front,
        hertz: 60,
    };
    assert_eq!(encode(&sixty, Some(&x3600h)).unwrap(), "SSCFRFRO 060");
}

/// The echo of the set channel confirms, another channel's line does not.
#[test]
fn distance_set_is_confirmed_by_its_echo() {
    let rule = Command::SpeakerDistance {
        channel: KnownChannel::SurroundLeft,
        raw: 41,
    }
    .confirmation();
    assert!(rule.is_confirmed_by(&parse_line(b"SSSDESL 0041")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSSDESR 0041")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSSDESL 0040")));
}

#[test]
fn layout_from_the_probe_page() {
    let page = parse_xml_tree(LAYOUT_PAGE).unwrap();
    let layout = parse_speaker_layout(&page).expect("layout");
    assert_eq!(layout.unit, DistanceUnit::Milliseconds);
    assert_eq!(layout.maximum_milliseconds, 50);
    assert_eq!(
        layout.channels,
        [
            KnownChannel::FrontLeft,
            KnownChannel::FrontRight,
            KnownChannel::Subwoofer,
            KnownChannel::Subwoofer2,
            KnownChannel::SurroundLeft,
            KnownChannel::SurroundRight,
        ]
    );
}

#[test]
fn layout_units() {
    let with_unit = |unit: &str| {
        let page = LAYOUT_PAGE.replace("<Unit>3</Unit>", &format!("<Unit>{unit}</Unit>"));
        parse_speaker_layout(&parse_xml_tree(&page).unwrap()).map(|layout| layout.unit)
    };
    assert_eq!(with_unit("1"), Some(DistanceUnit::Metres));
    assert_eq!(
        with_unit("2"),
        Some(DistanceUnit::Feet(FeetRatio::TrueFoot))
    );
    assert_eq!(with_unit("9"), None);
}

#[test]
fn distance_units_convert_like_the_web_control_app() {
    let feet = DistanceUnit::Feet(FeetRatio::TrueFoot);
    assert_eq!(DistanceUnit::Metres.value(40), Some(0.4));
    assert_eq!(feet.value(40), Some(1.3));
    assert_eq!(DistanceUnit::Milliseconds.value(40), Some(4.0));
    assert_eq!(feet.raw(1.4), Some(43));
    assert_eq!(DistanceUnit::Metres.raw(-0.01), None);
    assert_eq!(
        [DistanceUnit::Metres, feet, DistanceUnit::Milliseconds]
            .map(|unit| (unit.decimals(), unit.symbol())),
        [(2, "m"), (1, "ft"), (1, "ms")]
    );
    assert_eq!(DistanceUnit::Milliseconds.maximum_raw(50), 500);
    assert_eq!(feet.maximum_raw(50), 1800);
}

/// The X3600H's page converts with `<M2FConvertRatio>3000</M2FConvertRatio>` (3 m are 10 ft, as
/// in its manual), the X3800H's with 3048; feet were 30.48 cm for both, so the X3600H's front
/// left at 420 cm showed 13.8 instead of the receiver's 14.0 ft.
#[test]
fn x3600h_feet_use_the_pages_ratio() {
    let in_feet = |page: &str| {
        let page = page.replace("<Unit>1</Unit>", "<Unit>2</Unit>");
        parse_speaker_layout(&parse_xml_tree(&page).unwrap())
            .expect("layout")
            .unit
    };
    let x3600h = in_feet(X3600H_LAYOUT_PAGE);
    assert_eq!(x3600h.value(420), Some(14.0));
    assert_eq!(x3600h.value(422), Some(14.0));
    assert_eq!(x3600h.value(1800), Some(60.0));
    assert_eq!(x3600h.raw(14.1), Some(423));
    let x3800h = in_feet(&X3600H_LAYOUT_PAGE.replace(">3000<", ">3048<"));
    assert_eq!(x3800h.value(420), Some(13.8));
    assert_eq!(x3800h.raw(14.1), Some(430));
    assert_ne!(x3600h, x3800h, "the ratio belongs to the unit");
}

/// Without a ratio the page's feet cannot be told: no value, no raw value from feet, no set.
/// The 30 cm foot was never seen in feet mode on a receiver, so it is not set either.
#[test]
fn feet_of_an_unknown_ratio_have_no_value_and_only_the_true_foot_is_settable() {
    let page = X3600H_LAYOUT_PAGE
        .replace("<Unit>1</Unit>", "<Unit>2</Unit>")
        .replace("<M2FConvertRatio>3000</M2FConvertRatio>", "");
    let unknown = parse_speaker_layout(&parse_xml_tree(&page).unwrap())
        .expect("layout")
        .unit;
    assert_eq!(unknown, DistanceUnit::Feet(FeetRatio::Unknown));
    assert_eq!(unknown.value(420), None);
    assert_eq!(unknown.raw(14.0), None);
    let settable = [
        DistanceUnit::Metres,
        DistanceUnit::Milliseconds,
        DistanceUnit::Feet(FeetRatio::TrueFoot),
        DistanceUnit::Feet(FeetRatio::ThirtyCentimetres),
        unknown,
    ]
    .map(DistanceUnit::is_settable);
    assert_eq!(settable, [true, true, true, false, false]);
}

/// The Web Control app draws a speaker only with `display` 2 (editable) or
/// 3 (shown); any other or no `display` is not a present speaker.
#[test]
fn layout_skips_speakers_the_page_does_not_show() {
    let page = LAYOUT_PAGE.replace(
        "<Speaker index=\"0\" display=\"3\">0</Speaker>",
        "<Speaker index=\"0\" display=\"2\">0</Speaker><Speaker index=\"2\" display=\"1\">0</Speaker><Speaker index=\"9\">0</Speaker>",
    );
    assert_ne!(
        page, LAYOUT_PAGE,
        "the fixture changed; the replacement hit nothing"
    );
    let layout = parse_speaker_layout(&parse_xml_tree(&page).unwrap()).expect("layout");
    assert_eq!(layout.channels[0], KnownChannel::FrontLeft);
    assert!(!layout.channels.contains(&KnownChannel::Center));
    assert!(!layout.channels.contains(&KnownChannel::SurroundBackLeft));
    assert_eq!(layout.channels.len(), 6);
}

/// `SSSPC ?` sends `SSSPCSBK NO`, then `SSSPCSBK 2SP`: the first line tells whether surround back
/// speakers are present, the second is their count. The count must not replace the presence.
#[test]
fn surround_back_count_does_not_replace_the_presence() {
    let mut state = ReceiverState::default();
    state.apply(setup("SSSPCSBK NO"));
    state.apply(setup("SSSPCSBK 2SP"));
    let speakers = &state.speaker_setup;
    assert_eq!(
        speakers.configuration.get("SBK").map(String::as_str),
        Some("NO")
    );
    assert_eq!(speakers.surround_back_count.as_deref(), Some("2SP"));
}

/// The X3600H without surround back speakers sends `SSSPCSBK NON`, then `SSSPCSBK 1SP`; `NON`
/// was taken for a count and the second line then made the app show a back speaker.
#[test]
fn surround_back_none_is_absent_in_either_order() {
    for lines in [
        ["SSSPCSBK NON", "SSSPCSBK 1SP"],
        ["SSSPCSBK 1SP", "SSSPCSBK NON"],
    ] {
        let mut state = ReceiverState::default();
        for line in lines {
            state.apply(setup(line));
        }
        let speakers = &state.speaker_setup;
        assert_eq!(
            speakers.configuration.get("SBK").map(String::as_str),
            Some("NON"),
            "{lines:?}"
        );
        assert_eq!(speakers.surround_back_count.as_deref(), Some("1SP"));
    }
    assert_eq!(
        setup_line("SSSPCSBK NON"),
        Some(SpeakerSetupLine::Configuration {
            name: "SBK".to_owned(),
            value: "NON".to_owned(),
        })
    );
}

/// The X3600H's recorded configuration and crossovers: the Large front plays Full Band while
/// the state keeps the frequency the receiver reported.
#[test]
fn large_front_without_subwoofer_keeps_its_stored_frequency() {
    let mut state = ReceiverState::default();
    for line in [
        "SSSPCFRO LAR",
        "SSSPCCEN SMA",
        "SSSPCSWF NON",
        "SSCFRFRO 040",
        "SSCFRCEN 080",
    ] {
        state.apply(setup(line));
    }
    let speakers = &state.speaker_setup;
    assert_eq!(
        speakers.crossovers.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::Hertz(40))
    );
    let effective = speakers.effective_crossovers(None);
    assert_eq!(
        effective.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::FullBand)
    );
    assert_eq!(
        effective.get(&CrossoverGroup::Center),
        Some(&CrossoverSetting::Hertz(80))
    );
}

/// The X3800H says `NO` for a speaker the X3600H calls `NON`; a subwoofer set to `NO` still
/// counted as present, and the Large front showed its stored frequency.
#[test]
fn large_front_with_the_subwoofer_set_to_no_plays_full_band() {
    let mut state = ReceiverState::default();
    for line in ["SSSPCFRO LAR", "SSSPCSWF NO", "SSCFRFRO 040"] {
        state.apply(setup(line));
    }
    let effective = state.speaker_setup.effective_crossovers(None);
    assert_eq!(
        effective.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::FullBand)
    );
}

/// The owner's manual of the X3600H: with the mode "LFE" a Large speaker plays Full Band, with
/// "LFE+Main" every speaker has a crossover.
#[test]
fn the_subwoofer_output_decides_about_the_crossover_of_large_speakers() {
    let mut state = ReceiverState::default();
    for line in [
        "SSSPCFRO LAR",
        "SSSPCCEN SMA",
        "SSSPCSWF 1SP",
        "SSCFRFRO 040",
        "SSCFRCEN 080",
    ] {
        state.apply(setup(line));
    }
    let (stored, full_band) = (CrossoverSetting::Hertz(40), CrossoverSetting::FullBand);
    for (output, front) in [
        (Some("LFE"), full_band),
        (Some("L+M"), stored),
        (Some("XYZ"), stored),
        (None, stored),
    ] {
        let effective = state.speaker_setup.effective_crossovers(output);
        assert_eq!(effective[&CrossoverGroup::Front], front, "{output:?}");
        let center = effective[&CrossoverGroup::Center];
        assert_eq!(center, CrossoverSetting::Hertz(80), "{output:?}");
    }
}

/// The read of 2026-12-13 with the menu on "Directional" and "Front/back".
#[test]
fn recorded_configuration_keeps_every_name() {
    let mut state = ReceiverState::default();
    for line in [
        "SSSPCFRO YES",
        "SSSPCCEN NO",
        "SSSPCSUA YES",
        "SSSPCSBK NO",
        "SSSPCSBK 2SP",
        "SSSPCSWM DRC",
        "SSSPCSWL 2FR",
        "SSSPCSWF 2SP",
    ] {
        state.apply(setup(line));
    }
    let speakers = &state.speaker_setup;
    let stored: Vec<(&str, &str)> = speakers
        .configuration
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    assert_eq!(
        stored,
        [
            ("CEN", "NO"),
            ("FRO", "YES"),
            ("SBK", "NO"),
            ("SUA", "YES"),
            ("SWF", "2SP"),
            ("SWL", "2FR"),
            ("SWM", "DRC"),
        ]
    );
    assert_eq!(speakers.surround_back_count.as_deref(), Some("2SP"));
}
