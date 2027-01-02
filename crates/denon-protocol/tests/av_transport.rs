use std::time::Duration;

use denon_protocol::{parse_seek_offered, seek_request, transport_actions_request};

/// As the X3800H answered on 2027-01-02.
fn answer(actions: &str) -> String {
    format!(
        "<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>\n\
         <u:GetCurrentTransportActionsResponse \
         xmlns:u=\"urn:schemas-upnp-org:service:AVTransport:1\">\r\n\
         <Actions>{actions}</Actions>\r\n\
         </u:GetCurrentTransportActionsResponse>\r\n</s:Body> </s:Envelope>"
    )
}

#[test]
fn only_the_action_itself_offers_a_jump() {
    let offered = |actions: &str| parse_seek_offered(&answer(actions)).expect("understood");
    assert!(offered(
        "Play,Stop,Restart,Previous,Pause,Seek,X_DLNA_SeekTime,Next"
    ));
    assert!(offered("Play, Seek"));
    assert!(!offered("Play,Stop"));
    assert!(!offered("Play,Stop,X_DLNA_SeekTime"));
    assert!(!offered(""));
}

#[test]
fn an_answer_without_actions_is_an_error() {
    for answer in ["", "<a/>", "not xml"] {
        assert!(parse_seek_offered(answer).is_err(), "{answer}");
    }
}

#[test]
fn a_jump_names_hours_minutes_and_whole_seconds() {
    let target = |seconds: f64| {
        let request = seek_request(Duration::from_secs_f64(seconds));
        let (_, target) = request.split_once("<Target>").expect("a target");
        let (target, _) = target.split_once("</Target>").expect("its end");
        target.to_owned()
    };
    assert_eq!(target(0.0), "0:00:00");
    assert_eq!(target(60.0), "0:01:00");
    assert_eq!(target(239.9), "0:03:59");
    assert_eq!(target(3_725.0), "1:02:05");
}

#[test]
fn both_requests_are_about_the_one_player() {
    for request in [transport_actions_request(), seek_request(Duration::ZERO)] {
        assert!(request.contains("<InstanceID>0</InstanceID>"), "{request}");
    }
}
