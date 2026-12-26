use denon_protocol::parse_headphones_searched;

/// Recorded 2026-12-26 on the X3800H with the headphones switched off.
const CONNECTING: &str = include_str!("fixtures/http/upnp_bluetooth_status_connecting.xml");

#[test]
fn only_a_sender_that_connects_looks_for_headphones() {
    let searched = |answer: &str| parse_headphones_searched(answer).expect("understood");
    assert!(searched(CONNECTING));
    assert!(!searched(&CONNECTING.replace("CONNECTING", "CONNECTED")));
    assert!(!searched(&CONNECTING.replace("CONNECTING", "DISCONNECTED")));
    // As a receiver it connects to a phone.
    assert!(!searched(&CONNECTING.replace("TX", "RX")));
}

#[test]
fn an_answer_without_a_status_is_an_error() {
    for answer in [
        "",
        "<a/>",
        "<a><BTConfig></BTConfig></a>",
        "<a><BTConfig>x</BTConfig></a>",
    ] {
        assert!(parse_headphones_searched(answer).is_err(), "{answer}");
    }
}
