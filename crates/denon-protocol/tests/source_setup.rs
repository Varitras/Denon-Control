//! The source setup lists and their sets, as measured on the X3800H (2026-12-11).

use denon_protocol::{
    Command, Connector, ConnectorKind, QueryTarget, ReceiverState, Source, SourceInputMode,
    SourceName, SourceNameProblem, StateChange, encode, parse_line,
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
