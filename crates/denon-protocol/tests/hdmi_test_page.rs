//! The web pages of the receiver's HDMI tests, against the pages of an X3800H (2026-12-25).

use denon_protocol::{
    HdmiFault, HdmiFaultPart, HdmiOutput, HdmiTestCourse, HdmiTestPage, TestedSignal,
    TestedSignals, course_before_start, parse_found_devices, parse_hdmi_test_status,
    parse_tested_signals,
};

const VIDEO: &str = include_str!("fixtures/http/ajax_advanced_5_x3800h.xml");
const AUDIO: &str = include_str!("fixtures/http/ajax_advanced_6_x3800h.xml");
const DEVICES: &str = include_str!("fixtures/http/ajax_advanced_10_x3800h.xml");
const INPUT: &str = include_str!("fixtures/http/ajax_advanced_11_x3800h.xml");
const INPUT_RUNNING: &str = include_str!("fixtures/http/ajax_advanced_11_running_x3800h.xml");
const MEDIA_PLAYER: HdmiTestPage = HdmiTestPage::Input("5");

#[test]
fn the_queries_are_those_of_the_receivers_own_page() {
    for (page, read, start, end) in [
        (
            HdmiTestPage::Video,
            "type=5",
            "type=5&data=%3Cvalue%3E0%3C%2Fvalue%3E",
            vec!["type=5&data=%3Cvalue%3E1%3C%2Fvalue%3E"],
        ),
        (
            HdmiTestPage::Audio,
            "type=6",
            "type=6&data=%3Cvalue%3E0%3C%2Fvalue%3E",
            vec!["type=6&data=%3Cvalue%3E1%3C%2Fvalue%3E"],
        ),
        (
            HdmiTestPage::Cable,
            "type=7",
            "type=7&data=%3Cvalue%3E0%3C%2Fvalue%3E",
            vec!["type=7&data=%3Cvalue%3E1%3C%2Fvalue%3E"],
        ),
        (
            HdmiTestPage::DeviceSearch,
            "type=10",
            "type=10&data=%3CDeviceDetect%3E%3CValue%3E0%3C%2FValue%3E%3C%2FDeviceDetect%3E",
            vec!["type=10&data=%3CDeviceDetect%3E%3CValue%3E1%3C%2FValue%3E%3C%2FDeviceDetect%3E"],
        ),
        (
            MEDIA_PLAYER,
            "type=11&opt1=5",
            "type=11&data=%3CSourceTest%20index%3D%225%22%3E0%3C%2FSourceTest%3E",
            vec![
                "type=11&data=%3CSourceTest%20index%3D%225%22%3E4%3C%2FSourceTest%3E",
                "type=11&data=%3CSourceTestCancel%3E1%3C%2FSourceTestCancel%3E",
            ],
        ),
    ] {
        assert_eq!(page.read_query(), read, "{page:?}");
        assert_eq!(page.start_query(), start, "{page:?}");
        assert_eq!(page.end_queries(), end, "{page:?}");
    }
}

#[test]
fn a_status_means_something_else_on_the_page_of_an_input() {
    use HdmiTestCourse::{Failed, Idle, Passed, Running};
    for (page, courses) in [
        (HdmiTestPage::Video, [Idle, Idle, Running, Passed, Failed]),
        (HdmiTestPage::Audio, [Idle, Idle, Running, Passed, Failed]),
        (HdmiTestPage::Cable, [Idle, Idle, Running, Passed, Failed]),
        (
            HdmiTestPage::DeviceSearch,
            [Idle, Idle, Running, Passed, Failed],
        ),
        (MEDIA_PLAYER, [Running, Failed, Running, Passed, Failed]),
    ] {
        for (status, course) in (0..).zip(courses) {
            assert_eq!(page.course(status), course, "{page:?} {status}");
        }
        assert_eq!(page.course(99), Failed, "{page:?}");
    }
}

#[test]
fn a_fault_has_the_code_of_the_receivers_page() {
    for (page, status, code) in [
        (HdmiTestPage::Video, 4, "V1-01"),
        (HdmiTestPage::Video, 14, "V1-11"),
        (HdmiTestPage::Video, 15, "V2-01"),
        (HdmiTestPage::Video, 21, "V2-07"),
        (HdmiTestPage::Video, 22, "V3-01"),
        (HdmiTestPage::Video, 28, "V3-07"),
        (HdmiTestPage::Audio, 4, "A1-01"),
        (HdmiTestPage::Audio, 7, "A1-04"),
    ] {
        assert_eq!(page.fault(status).to_string(), code, "{page:?} {status}");
    }
    for (page, status) in [
        (HdmiTestPage::Video, 29),
        (HdmiTestPage::Audio, 8),
        (MEDIA_PLAYER, 4),
        (MEDIA_PLAYER, 1),
    ] {
        assert_eq!(page.fault(status), HdmiFault::Other(status), "{page:?}");
        assert_eq!(page.fault(status).to_string(), status.to_string());
    }
    assert_eq!(
        HdmiTestPage::Video.fault(22),
        HdmiFault::Known(HdmiFaultPart::Television(HdmiOutput::Two), 1)
    );
}

#[test]
fn the_status_is_read_from_every_test_page() {
    for (page, status) in [
        (VIDEO, 1),
        (AUDIO, 1),
        (DEVICES, 3),
        (INPUT_RUNNING, 2),
        (INPUT, 3),
    ] {
        assert_eq!(parse_hdmi_test_status(page), Ok(Some(status)), "{page}");
    }
    assert_eq!(
        parse_hdmi_test_status("<SourceTest></SourceTest>"),
        Ok(None)
    );
    for broken in ["", "<html>", "<A><Status>x</Status></A>"] {
        assert!(parse_hdmi_test_status(broken).is_err(), "{broken}");
    }
}

#[test]
fn an_input_test_tells_the_signal_in_and_out() {
    let told = |text: &str| Some(text.to_owned());
    let input = TestedSignal {
        resolution: told("4K60"),
        colour_space: told("YCbCr 4:2:0"),
        depth: told("12bit"),
        hdcp: None,
    };
    let output = TestedSignal {
        hdcp: told("2.3"),
        ..input.clone()
    };
    assert_eq!(
        parse_tested_signals(INPUT),
        Ok(TestedSignals { input, output })
    );
    assert_eq!(
        parse_tested_signals(INPUT_RUNNING),
        Ok(TestedSignals::default())
    );
}

#[test]
fn the_device_search_tells_the_inputs_with_a_device_and_the_tvs() {
    let found = parse_found_devices(DEVICES).expect("the recorded page");
    assert_eq!(found.inputs.into_iter().collect::<Vec<_>>(), ["5"]);
    let hdcp: Vec<_> = found.television_hdcp.into_iter().collect();
    assert_eq!(hdcp, [(HdmiOutput::One, "2.3".to_owned())]);
    let without_a_list = "<DeviceDetect><Status>1</Status></DeviceDetect>";
    assert!(parse_found_devices(without_a_list).is_err());
}

#[test]
fn before_a_start_every_page_tells_the_same() {
    use HdmiTestCourse::{Failed, Idle, Passed, Running};
    let courses = [0, 1, 2, 3, 4, 28].map(course_before_start);
    assert_eq!(courses, [Idle, Idle, Running, Passed, Failed, Failed]);
}
