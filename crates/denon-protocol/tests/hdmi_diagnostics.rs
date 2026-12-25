//! The per-source HDMI limits and input test results of the X3800H (recorded 2026-12-25).

use denon_protocol::{ReceiverState, StateChange, parse_line};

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
