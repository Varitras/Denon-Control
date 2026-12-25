//! The per-source HDMI limits and input test results of the X3800H (recorded 2026-12-25).

use denon_protocol::{
    Capabilities, Command, HdmiList, KnownSource, LastInputTest, QueryTarget, ReceiverState,
    StateChange, encode, parse_line,
};

const LISTS: &str = include_str!("fixtures/telnet/x3800h_hdmi_diagnostics.txt");
const TEST_LINES: &str = include_str!("fixtures/telnet/x3800h_hdmi_tests.txt");

fn state_after(lines: &str) -> ReceiverState {
    let mut state = ReceiverState::default();
    for line in lines.lines() {
        state.apply(parse_line(line.as_bytes()));
    }
    state
}

#[test]
fn every_line_of_the_hdmi_lists_is_read() {
    for line in LISTS.lines() {
        let change = parse_line(line.as_bytes());
        let is_read = matches!(
            change,
            StateChange::SetupValue(_) | StateChange::SetupListEnd(_)
        );
        assert!(is_read, "{line}: {change:?}");
    }
}

#[test]
fn the_hdmi_lists_are_kept_per_source() {
    let state = state_after(LISTS);
    let holds = |name: &str, value: &str| {
        let mut entries = state.setup_values.values().flat_map(|list| list.entries());
        entries.any(|entry| entry.name == name && entry.value == value)
    };
    assert!(holds("MPLAY", "4K18G"), "maximum resolution");
    assert!(holds("SAT/CBL", "DEF"), "EDID");
    assert!(holds("STSMPLAY", "OK"), "input test status");
    assert!(
        holds("TRSMPLAY", "4K60 YCbCr 4:2:0 12bit"),
        "input test signal"
    );
}

/// The app reads the course of a test from the web page; these lines say the same again.
#[test]
fn the_lines_of_a_running_test_are_known_and_ignored() {
    for line in TEST_LINES.lines() {
        let change = parse_line(line.as_bytes());
        assert!(
            matches!(change, StateChange::Ignored { .. }),
            "{line}: {change:?}"
        );
    }
}

/// The older generation's web server hung on pages it does not know; its lists were never tried.
#[test]
fn no_other_model_is_asked_for_the_hdmi_lists() {
    for (model, is_asked) in [
        ("AVC-X3800H", true),
        ("AVR-X3600H", false),
        ("AVC-TEST", false),
    ] {
        let capabilities = Capabilities {
            model: model.to_owned(),
            mac: None,
            zones: 2,
            has_dirac: true,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        };
        for list in HdmiList::ALL {
            for target in [
                QueryTarget::SetupValues(list.setup_query()),
                QueryTarget::SetupValue(list.kind()),
            ] {
                let line = encode(&Command::Query(target), Some(&capabilities));
                assert_eq!(line.is_ok(), is_asked, "{model} {target:?}");
            }
        }
    }
}

#[test]
fn only_a_word_other_than_the_usual_one_is_a_limit() {
    for list in HdmiList::LIMITS {
        let usual = if list == HdmiList::Edid { "DEF" } else { "NO" };
        assert!(!list.is_limit(usual), "{list:?}");
        for word in ["OFF", "2P2", ""] {
            assert!(list.is_limit(word), "{list:?} {word:?}");
        }
    }
    assert!(HdmiList::Edid.is_limit("NO"));
    assert!(HdmiList::Hdcp.is_limit("DEF"));
}

/// The receiver tells `NG` and `Failed` for sources that were never tested.
#[test]
fn an_input_never_tested_is_not_told_from_a_failed_one() {
    let mut state = state_after(LISTS);
    let passed = LastInputTest::Passed("4K60 YCbCr 4:2:0 12bit".to_owned());
    assert_eq!(
        state.last_input_test(KnownSource::MediaPlayer),
        Some(passed)
    );
    assert_eq!(
        state.last_input_test(KnownSource::BluRay),
        Some(LastInputTest::NotPassed)
    );
    assert_eq!(state.last_input_test(KnownSource::Tuner), None);
    for line in ["SYIPTRESSTSBD XX", "SYIPTRESTRSBD later", "SYIPTRES END"] {
        state.apply(parse_line(line.as_bytes()));
    }
    let other = LastInputTest::Other("XX".to_owned());
    assert_eq!(state.last_input_test(KnownSource::BluRay), Some(other));
}
