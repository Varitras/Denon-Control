//! The pages behind the cable test, against those of an X3800H (2026-12-25).

use denon_protocol::{
    CableRate, HdmiList, MAXIMUM_RESOLUTION_ITEM, TESTED_SOCKETS, hdmi_limit_list,
    hdmi_limit_query, hdmi_limits_query, parse_cable_test, parse_hdmi_limits,
};

const IDLE: &str = include_str!("fixtures/http/ajax_advanced_7_x3800h.xml");
const FINISHED: &str = include_str!("fixtures/http/ajax_advanced_7_finished_x3800h.xml");
const LIMITS: &str = include_str!("fixtures/http/ajax_advanced_8_x3800h.xml");

#[test]
fn an_idle_page_tells_sockets_source_and_maximum_but_no_rate() {
    let page = parse_cable_test(IDLE).expect("page");
    assert_eq!(page.sockets, TESTED_SOCKETS);
    assert_eq!(page.source, "5");
    assert_eq!(page.maximum, "6");
    assert!(page.rates.is_empty(), "{:?}", page.rates);
}

#[test]
fn a_finished_test_tells_which_rates_passed() {
    let page = parse_cable_test(FINISHED).expect("page");
    assert_eq!(page.maximum, "1", "the test lifted it");
    let passed: Vec<bool> = CableRate::ALL.iter().map(|rate| page.rates[rate]).collect();
    assert_eq!(passed, [false, false, false, true, true, true, true, true]);
}

#[test]
fn a_cable_page_without_its_source_or_maximum_is_refused() {
    for missing in [
        "<Source>5</Source>",
        "<MaxResolution>6</MaxResolution>",
        " group=\"2\"",
    ] {
        let page = IDLE.replace(missing, "");
        assert_ne!(page, IDLE, "{missing}");
        assert!(parse_cable_test(&page).is_err(), "{missing}");
    }
}

#[test]
fn the_limits_of_every_input_are_read_by_index() {
    let limits = parse_hdmi_limits(LIMITS).expect("limits");
    let sources: Vec<&str> = limits.keys().map(String::as_str).collect();
    assert_eq!(sources, ["1", "22", "3", "4", "5", "7", "8"]);
    assert!(limits.values().all(|items| items.len() == 9));
    assert_eq!(limits["5"][MAXIMUM_RESOLUTION_ITEM], "6");
    assert_eq!(limits["22"][MAXIMUM_RESOLUTION_ITEM], "3");
    assert_eq!(limits["5"]["1"], "1");
}

/// A limit left out could not be put back after the test.
#[test]
fn limits_that_are_not_all_readable_are_refused() {
    let item = "<Item index=\"2\" display=\"3\">6</Item>";
    for damaged in [
        LIMITS.replacen(item, "<Item index=\"2\" display=\"3\"></Item>", 1),
        LIMITS.replacen(item, "<Item display=\"3\">6</Item>", 1),
        LIMITS.replacen("<Source index=\"5\"", "<Source", 1),
        "<HDMIDiagLimitMode></HDMIDiagLimitMode>".to_owned(),
        "<HDMIDiagLimitMode><Source index=\"5\"></Source></HDMIDiagLimitMode>".to_owned(),
    ] {
        assert_ne!(damaged, LIMITS);
        assert!(parse_hdmi_limits(&damaged).is_err(), "{damaged}");
    }
}

#[test]
fn each_limit_of_the_page_has_its_list() {
    assert_eq!(hdmi_limit_list("1"), Some(HdmiList::Edid));
    let maximum = hdmi_limit_list(MAXIMUM_RESOLUTION_ITEM);
    assert_eq!(maximum, Some(HdmiList::MaximumResolution));
    assert_eq!(hdmi_limit_list("9"), Some(HdmiList::TwoChannelPcm));
    for unknown in ["0", "10", "x"] {
        assert_eq!(hdmi_limit_list(unknown), None);
    }
}

#[test]
fn a_limit_is_set_as_the_receivers_own_page_does() {
    assert_eq!(hdmi_limits_query(), "type=8");
    assert_eq!(
        hdmi_limit_query("5", "2", "6"),
        "type=8&data=%3CSource%20index%3D%225%22%3E%3CItem%20index%3D%222%22%3E6%3C%2FItem%3E%3C%2FSource%3E"
    );
}
