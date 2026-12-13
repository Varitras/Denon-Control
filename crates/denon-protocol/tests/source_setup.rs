//! The source setup lists and their sets, as measured on the X3800H (2026-12-11).

use denon_protocol::{
    Command, Connector, ConnectorKind, HDMI_SETTING_SOURCES, HdcpSetting, KnownSource, QueryTarget,
    ReceiverState, SignalFormat, Source, SourceInputMode, SourceName, SourceNameProblem,
    StateChange, encode, parse_line, unread_value_query,
};

fn aux2() -> Source {
    Source::from_token("AUX2")
}

fn state_after(lines: &[&str]) -> ReceiverState {
    let mut state = ReceiverState::default();
    for line in lines {
        state.apply(parse_line(line.as_bytes()));
    }
    state
}

#[test]
fn connector_lines_fill_the_source() {
    let state = state_after(&[
        "SSHDMAUX2 HD6",
        "SSDINCD OP2",
        "SSDINSAT/CBL CO1",
        "SSANAAUX2 AN4",
    ]);
    let aux2 = &state.sources["AUX2"];
    assert_eq!(aux2.connectors[&ConnectorKind::Hdmi], Connector::Hdmi(6));
    assert_eq!(
        aux2.connectors[&ConnectorKind::Analog],
        Connector::Analog(4)
    );
    assert_eq!(
        state.sources["CD"].connectors[&ConnectorKind::Digital],
        Connector::Optical(2)
    );
    assert_eq!(
        state.sources["SAT/CBL"].connectors[&ConnectorKind::Digital],
        Connector::Coaxial(1)
    );
}

#[test]
fn a_connector_set_to_off_is_read_as_off() {
    let state = state_after(&["SSHDMAUX2 HD6", "SSHDMAUX2 OFF"]);
    assert_eq!(
        state.sources["AUX2"].connectors[&ConnectorKind::Hdmi],
        Connector::Off
    );
}

#[test]
fn input_mode_line_fills_the_source() {
    let state = state_after(&["SSIPMTV EARC", "SSIPMAUX2 AUTO"]);
    assert_eq!(state.sources["TV"].input_mode, Some(SourceInputMode::Earc));
    assert_eq!(
        state.sources["AUX2"].input_mode,
        Some(SourceInputMode::Auto)
    );
}

/// `SSSLVTV 51` showed +1 on the Web Control level page.
#[test]
fn level_line_is_whole_decibels_from_fifty() {
    let state = state_after(&["SSSLVAUX2 51", "SSSLVCD 38"]);
    assert_eq!(state.sources["AUX2"].level, Some(1));
    assert_eq!(state.sources["CD"].level, Some(-12));
}

#[test]
fn end_lines_change_nothing() {
    for line in [
        "SSHDM END",
        "SSDIN END",
        "SSANA END",
        "SSIPM END",
        "SSSLV END",
    ] {
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::Ignored { .. }),
            "{line}"
        );
    }
}

/// The receiver answers names in UTF-8, padded with spaces to 16 characters.
#[test]
fn padded_utf8_name_is_trimmed() {
    let state = state_after(&["SSFUNAUX2 A&B Ü           "]);
    assert_eq!(state.sources["AUX2"].name.as_deref(), Some("A&B Ü"));
}

#[test]
fn set_lines_are_the_answer_form() {
    let name = SourceName::new("A&B Ü").unwrap();
    let cases = [
        (
            Command::SetSourceName {
                source: aux2(),
                name,
            },
            "SSFUNAUX2 A&B Ü           ",
        ),
        (
            Command::SetSourceUsage {
                source: aux2(),
                used: false,
            },
            "SSSODAUX2 DEL",
        ),
        (
            Command::SetSourceConnector {
                source: aux2(),
                kind: ConnectorKind::Digital,
                connector: Connector::Optical(1),
            },
            "SSDINAUX2 OP1",
        ),
        (
            Command::SetSourceConnector {
                source: aux2(),
                kind: ConnectorKind::Hdmi,
                connector: Connector::Off,
            },
            "SSHDMAUX2 OFF",
        ),
        (
            Command::SetSourceInputMode {
                source: aux2(),
                mode: SourceInputMode::Hdmi,
            },
            "SSIPMAUX2 HDMI",
        ),
        (
            Command::SetSourceLevel {
                source: aux2(),
                decibels: -3,
            },
            "SSSLVAUX2 47",
        ),
    ];
    for (command, line) in cases {
        assert_eq!(encode(&command, None).unwrap(), line);
    }
}

#[test]
fn every_set_is_confirmed_by_its_own_line() {
    let command = Command::SetSourceConnector {
        source: aux2(),
        kind: ConnectorKind::Hdmi,
        connector: Connector::Hdmi(1),
    };
    let rule = command.confirmation();
    assert!(rule.is_confirmed_by(&parse_line(b"SSHDMAUX2 HD1")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSHDMSAT/CBL HD1")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSHDMAUX2 HD6")));
}

#[test]
fn name_over_sixteen_characters_is_refused() {
    assert_eq!(
        SourceName::new("ABCDEFGHIJKLMNOPQ"),
        Err(SourceNameProblem::TooLong)
    );
    assert!(SourceName::new("ABCDEFGHIJKLMNOÜ").is_ok());
    assert_eq!(SourceName::new("   "), Err(SourceNameProblem::Empty));
    assert_eq!(
        SourceName::new("A\tB"),
        Err(SourceNameProblem::ControlCharacter)
    );
}

#[test]
fn unmeasured_input_modes_and_levels_out_of_range_are_not_sent() {
    let mode = Command::SetSourceInputMode {
        source: aux2(),
        mode: SourceInputMode::Other("DIGITAL".to_owned()),
    };
    assert!(encode(&mode, None).is_err());
    let level = Command::SetSourceLevel {
        source: aux2(),
        decibels: 13,
    };
    assert!(encode(&level, None).is_err());
}

/// `SSSLV` sets get no echo unless the source plays; the list query confirms them.
#[test]
fn level_set_queries_the_levels_after() {
    let level = Command::SetSourceLevel {
        source: aux2(),
        decibels: 1,
    };
    assert_eq!(level.query_after(), Some(QueryTarget::SourceLevels));
    let usage = Command::SetSourceUsage {
        source: aux2(),
        used: true,
    };
    assert_eq!(usage.query_after(), None);
}

#[test]
fn the_lists_have_their_queries() {
    let queries = [
        (
            QueryTarget::SourceConnectors(ConnectorKind::Hdmi),
            "SSHDM ?",
        ),
        (
            QueryTarget::SourceConnectors(ConnectorKind::Digital),
            "SSDIN ?",
        ),
        (
            QueryTarget::SourceConnectors(ConnectorKind::Analog),
            "SSANA ?",
        ),
        (QueryTarget::SourceInputModes, "SSIPM ?"),
        (QueryTarget::SourceLevels, "SSSLV ?"),
    ];
    for (target, line) in queries {
        assert_eq!(encode(&Command::Query(target), None).unwrap(), line);
    }
}

/// A raw level outside the page's range subtracted 50 from a signed byte (overflow below -78) and
/// reached the state as +77 dB.
#[test]
fn levels_outside_the_range_are_not_taken() {
    for line in [
        "SSSLVAUX2 -79",
        "SSSLVAUX2 -128",
        "SSSLVAUX2 0",
        "SSSLVAUX2 63",
        "SSSLVAUX2 127",
        "SSSLVAUX2 999",
    ] {
        let state = state_after(&["SSSLVAUX2 50", line]);
        assert_eq!(state.sources["AUX2"].level, Some(0), "{line}");
    }
    for (line, decibels) in [("SSSLVAUX2 38", -12), ("SSSLVAUX2 62", 12)] {
        assert_eq!(state_after(&[line]).sources["AUX2"].level, Some(decibels));
    }
}

/// A raw level near the bottom of the signed 16-bit range overflowed while 50 was subtracted.
#[test]
fn extreme_negative_levels_are_rejected_without_a_panic() {
    for line in [
        "SSSLVAUX2 -32769",
        "SSSLVAUX2 -32768",
        "SSSLVAUX2 -32719",
        "SSSLVAUX2 -32718",
        "SSSLVAUX2 32767",
    ] {
        let state = state_after(&["SSSLVAUX2 50", line]);
        assert_eq!(state.sources["AUX2"].level, Some(0), "{line}");
    }
    for (line, decibels) in [
        ("SSSLVAUX2 38", -12),
        ("SSSLVAUX2 50", 0),
        ("SSSLVAUX2 62", 12),
    ] {
        assert_eq!(state_after(&[line]).sources["AUX2"].level, Some(decibels));
    }
}

/// An optical token in the HDMI list was taken as AUX2's HDMI connector.
#[test]
fn a_connector_of_another_list_is_not_taken() {
    for line in ["SSHDMAUX2 OP2", "SSDINAUX2 HD1", "SSANAAUX2 CO1"] {
        let state = state_after(&["SSHDMAUX2 HD6", line]);
        let aux2 = &state.sources["AUX2"];
        assert_eq!(
            aux2.connectors.get(&ConnectorKind::Hdmi),
            Some(&Connector::Hdmi(6)),
            "{line}"
        );
        assert_eq!(aux2.connectors.len(), 1, "{line}");
    }
}

/// "AUX2 extra" as the source renamed AUX2 to "extra Player".
#[test]
fn a_source_the_sheet_does_not_name_is_not_set() {
    let odd = Source::from_token("AUX2 extra");
    let commands = [
        Command::SetSourceName {
            source: odd.clone(),
            name: SourceName::new("Player").unwrap(),
        },
        Command::SetSourceUsage {
            source: odd.clone(),
            used: true,
        },
        Command::SetSourceConnector {
            source: odd.clone(),
            kind: ConnectorKind::Hdmi,
            connector: Connector::Off,
        },
        Command::SetSourceInputMode {
            source: odd.clone(),
            mode: SourceInputMode::Auto,
        },
        Command::SetSourceLevel {
            source: odd,
            decibels: 0,
        },
    ];
    for command in commands {
        assert!(encode(&command, None).is_err(), "{command:?}");
    }
}

#[test]
fn hdcp_and_format_lines_reach_the_source() {
    let state = state_after(&["SSHDCAUX2 1P4", "SS48KAUX2 STD"]);
    let aux2 = &state.sources["AUX2"];
    assert_eq!(aux2.hdcp, Some(HdcpSetting::Hdcp14));
    assert_eq!(aux2.signal_format, Some(SignalFormat::Standard));
}

/// The lists carry `<src>LIM` and `<src>MRC` lines; read as sources they made `BDLIM` a source.
#[test]
fn limit_and_extra_lines_create_no_source() {
    let state = state_after(&[
        "SSHDCBDLIM OFF",
        "SS48KSAT/CBLMRC OFF",
        "SSHDC END",
        "SS48K END",
    ]);
    for key in ["BDLIM", "SAT/CBLMRC", "END"] {
        assert!(!state.sources.contains_key(key), "{key}");
    }
    assert_eq!(state.sources["BD"].hdcp_limit.as_deref(), Some("OFF"));
    assert_eq!(
        state.sources["SAT/CBL"].format_extra.as_deref(),
        Some("OFF")
    );
}

#[test]
fn unknown_tokens_are_kept_not_offered() {
    let hdcp = HdcpSetting::parse("2P3");
    assert_eq!(hdcp, HdcpSetting::Other("2P3".to_owned()));
    assert!(!hdcp.is_settable());
    let format = SignalFormat::parse("8KE");
    assert_eq!(format, SignalFormat::Other("8KE".to_owned()));
    assert!(!format.is_settable());
    assert!(HdcpSetting::Auto.is_settable());
    assert!(SignalFormat::Enhanced.is_settable());
}

#[test]
fn hdmi_sets_encode_as_measured() {
    let cases = [
        (
            Command::SetSourceHdcp {
                source: aux2(),
                setting: HdcpSetting::Hdcp14,
            },
            "SSHDCAUX2 1P4",
        ),
        (
            Command::SetSourceSignalFormat {
                source: aux2(),
                format: SignalFormat::Standard,
            },
            "SS48KAUX2 STD",
        ),
        (
            Command::SetSourceHdcp {
                source: Source::from_token("BD"),
                setting: HdcpSetting::Auto,
            },
            "SSHDCBD AUT",
        ),
        (
            Command::SetSourceSignalFormat {
                source: Source::from_token("SAT/CBL"),
                format: SignalFormat::Enhanced,
            },
            "SS48KSAT/CBL ENH",
        ),
    ];
    for (command, line) in cases {
        assert_eq!(encode(&command, None).unwrap(), line);
    }
    let refused = [
        Command::SetSourceHdcp {
            source: aux2(),
            setting: HdcpSetting::Other("2P3".to_owned()),
        },
        Command::SetSourceSignalFormat {
            source: aux2(),
            format: SignalFormat::Other("8KE".to_owned()),
        },
        Command::SetSourceHdcp {
            source: Source::from_token("AUX2 extra"),
            setting: HdcpSetting::Auto,
        },
        Command::SetSourceSignalFormat {
            source: Source::from_token("AUX2 extra"),
            format: SignalFormat::Standard,
        },
    ];
    for command in refused {
        assert!(encode(&command, None).is_err(), "{command:?}");
    }
    for token in ["TV", "CD", "TUNER"] {
        let hdcp = Command::SetSourceHdcp {
            source: Source::from_token(token),
            setting: HdcpSetting::Auto,
        };
        let format = Command::SetSourceSignalFormat {
            source: Source::from_token(token),
            format: SignalFormat::Standard,
        };
        assert!(encode(&hdcp, None).is_err(), "{token}");
        assert!(encode(&format, None).is_err(), "{token}");
    }
}

#[test]
fn hdmi_sets_are_confirmed_by_their_own_line() {
    let hdcp = Command::SetSourceHdcp {
        source: aux2(),
        setting: HdcpSetting::Hdcp14,
    };
    let rule = hdcp.confirmation();
    assert!(rule.is_confirmed_by(&parse_line(b"SSHDCAUX2 1P4")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSHDCBD 1P4")));
    assert!(!rule.is_confirmed_by(&parse_line(b"SSHDCAUX2 AUT")));
    let format = Command::SetSourceSignalFormat {
        source: aux2(),
        format: SignalFormat::Standard,
    };
    assert!(
        format
            .confirmation()
            .is_confirmed_by(&parse_line(b"SS48KAUX2 STD"))
    );
    assert_eq!(hdcp.query_after(), None);
    assert_eq!(format.query_after(), None);
}

#[test]
fn an_unread_hdmi_value_is_read_before_the_set() {
    let hdcp = Command::SetSourceHdcp {
        source: aux2(),
        setting: HdcpSetting::Hdcp14,
    };
    let format = Command::SetSourceSignalFormat {
        source: aux2(),
        format: SignalFormat::Standard,
    };
    let empty = ReceiverState::default();
    assert_eq!(
        unread_value_query(&empty, &hdcp),
        Some(QueryTarget::SourceHdcp)
    );
    assert_eq!(
        unread_value_query(&empty, &format),
        Some(QueryTarget::SourceSignalFormats)
    );
    let known = state_after(&["SSHDCAUX2 AUT", "SS48KAUX2 ENH"]);
    assert_eq!(unread_value_query(&known, &hdcp), None);
    assert_eq!(unread_value_query(&known, &format), None);
}

/// Without the space before `?` the receiver does not answer these two lists (2026-12-12).
#[test]
fn hdmi_queries_keep_the_space() {
    for (target, line) in [
        (QueryTarget::SourceHdcp, "SSHDC ?"),
        (QueryTarget::SourceSignalFormats, "SS48K ?"),
    ] {
        assert_eq!(encode(&Command::Query(target), None).unwrap(), line);
    }
}

#[test]
fn the_settable_sources_are_the_six_of_both_lists() {
    assert_eq!(
        HDMI_SETTING_SOURCES,
        [
            KnownSource::SatelliteCable,
            KnownSource::MediaPlayer,
            KnownSource::BluRay,
            KnownSource::Game1,
            KnownSource::Aux1,
            KnownSource::Aux2,
        ]
    );
}
