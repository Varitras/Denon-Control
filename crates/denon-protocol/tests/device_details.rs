use denon_protocol::{
    BluetoothOutput, Changed, Command, DeviceDetail, DeviceDetailKind, DeviceServices,
    FrontSpeakers, HdmiAudioOutput, HdmiMonitor, InputMode, MAXIMUM_APP_COMMANDS_PER_REQUEST,
    QueryTarget, ReceiverState, SpeakerPreset, SpeakerSelection, StateChange, VideoProcessing,
    device_services_request, parse_app_command_response, parse_device_services, parse_line,
};

fn detail(line: &str) -> Option<DeviceDetail> {
    match parse_line(line.as_bytes()) {
        StateChange::DeviceDetail(detail) => Some(detail),
        _ => None,
    }
}

/// The X3800H's answers (read probe 2026-10-24) and the sheet's other values.
#[test]
fn parses_every_probe_line() {
    for (line, expected) in [
        ("VSMONIAUTO", DeviceDetail::HdmiMonitor(HdmiMonitor::Auto)),
        ("VSMONI2", DeviceDetail::HdmiMonitor(HdmiMonitor::Second)),
        (
            "VSAUDIO AMP",
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
        ),
        (
            "VSAUDIO TV",
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Television),
        ),
        (
            "VSVPMAUTO",
            DeviceDetail::VideoProcessing(VideoProcessing::Auto),
        ),
        (
            "VSVPMBYP",
            DeviceDetail::VideoProcessing(VideoProcessing::Bypass),
        ),
        ("VSSCHOFF", DeviceDetail::Upscaler(false)),
        ("VSSCHAUTO", DeviceDetail::Upscaler(true)),
        ("SDEARC", DeviceDetail::InputMode(InputMode::EnhancedArc)),
        ("SDNO", DeviceDetail::InputMode(InputMode::None)),
        ("BTTX OFF", DeviceDetail::BluetoothTransmitter(false)),
        (
            "BTTX SP",
            DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers),
        ),
        (
            "BTTX BT",
            DeviceDetail::BluetoothOutput(BluetoothOutput::BluetoothOnly),
        ),
        ("SPPR 1", DeviceDetail::SpeakerPreset(SpeakerPreset::One)),
        ("SPPR 2", DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
        (
            "PSSP:HF",
            DeviceDetail::SpeakerSelection(SpeakerSelection::HeightAndFloor),
        ),
        (
            "PSSP:FL",
            DeviceDetail::SpeakerSelection(SpeakerSelection::Floor),
        ),
        ("PSFRONT SPA", DeviceDetail::FrontSpeakers(FrontSpeakers::A)),
        (
            "PSFRONT A+B",
            DeviceDetail::FrontSpeakers(FrontSpeakers::AAndB),
        ),
    ] {
        assert_eq!(detail(line), Some(expected), "{line}");
    }
}

/// The X3800H sent `SDAUTO` after a switch to NET and `SDEARC` after a switch to TV: one input
/// mode, of which ARC and eARC are values, so a source change never leaves a stale eARC.
#[test]
fn every_input_mode_line_is_the_same_detail() {
    for (line, expected) in [
        ("SDAUTO", InputMode::Auto),
        ("SDHDMI", InputMode::Hdmi),
        ("SDDIGITAL", InputMode::Digital),
        ("SDANALOG", InputMode::Analog),
        ("SDARC", InputMode::Arc),
    ] {
        assert_eq!(
            detail(line),
            Some(DeviceDetail::InputMode(expected)),
            "{line}"
        );
    }
}

/// `PSFRONT?` also sends this line; it is no front speaker change.
#[test]
fn front_speaker_status_line_stays_ignored() {
    let parsed = parse_line(b"SSFRSDST SPA");
    assert!(matches!(parsed, StateChange::Ignored { .. }), "{parsed:?}");
}

#[test]
fn rejects_values_outside_the_sheet() {
    for line in [
        "VSMONI3",
        "VSAUDIO XX",
        "VSVPMFAST",
        "SPPR 3",
        "PSSP:XX",
        "PSFRONT SPC",
        "BTTX MAYBE",
        "SD7.1IN",
    ] {
        let parsed = parse_line(line.as_bytes());
        assert!(
            matches!(parsed, StateChange::Unrecognised(_)),
            "{line}: {parsed:?}"
        );
    }
}

/// `OPTXM ?` tells the transmitter's state in up to three lines (X3800H, 2026-12-26).
#[test]
fn the_transmitter_state_tells_whether_headphones_are_connected() {
    let connected = detail("OPTXM CON").expect("understood");
    assert_eq!(connected.kind().slug(), "bluetooth_headphones");
    for line in ["OPTXM DIS", "OPTXM AVL", "OPTXM NSA"] {
        let told = detail(line).unwrap_or_else(|| panic!("{line} is understood"));
        assert_eq!(told.kind(), connected.kind(), "{line}");
        assert_ne!(told, connected, "{line}");
    }
    for line in ["OPTXM ACT", "OPTXM END"] {
        let parsed = parse_line(line.as_bytes());
        assert!(matches!(parsed, StateChange::Ignored { .. }), "{line}");
    }
}

#[test]
fn every_kind_with_a_query_is_answered_by_its_kind() {
    let answers = [
        (DeviceDetailKind::HdmiMonitor, "VSMONI ?", "VSMONIAUTO"),
        (
            DeviceDetailKind::HdmiAudioOutput,
            "VSAUDIO ?",
            "VSAUDIO AMP",
        ),
        (DeviceDetailKind::VideoProcessing, "VSVPM ?", "VSVPMAUTO"),
        (DeviceDetailKind::Upscaler, "VSSCH ?", "VSSCHOFF"),
        (DeviceDetailKind::InputMode, "SD?", "SDEARC"),
        (DeviceDetailKind::BluetoothTransmitter, "BTTX ?", "BTTX OFF"),
        (
            DeviceDetailKind::BluetoothHeadphones,
            "OPTXM ?",
            "OPTXM AVL",
        ),
        (DeviceDetailKind::SpeakerPreset, "SPPR ?", "SPPR 1"),
        (DeviceDetailKind::SpeakerSelection, "PSSP: ?", "PSSP:HF"),
        (DeviceDetailKind::FrontSpeakers, "PSFRONT?", "PSFRONT SPA"),
    ];
    for (kind, query, answer) in answers {
        assert_eq!(kind.query(), Some(query), "{kind:?}");
        assert_eq!(QueryTarget::DeviceDetail(kind).telnet(), query);
        assert_eq!(detail(answer).map(|parsed| parsed.kind()), Some(kind));
    }
    assert_eq!(DeviceDetailKind::BluetoothOutput.query(), None);
    let with_query = DeviceDetailKind::ALL
        .iter()
        .filter(|kind| kind.query().is_some())
        .count();
    assert_eq!(with_query, answers.len());
}

/// `BTTX ?` answers `BTTX OFF` and `BTTX SP`: either line confirms the one query.
#[test]
fn bluetooth_query_is_confirmed_by_either_line() {
    let query = Command::Query(QueryTarget::DeviceDetail(
        DeviceDetailKind::BluetoothTransmitter,
    ));
    for line in ["BTTX OFF", "BTTX SP"] {
        let change = parse_line(line.as_bytes());
        assert!(query.confirmation().is_confirmed_by(&change), "{line}");
    }
}

const SERVICES_FIXTURE: &str = include_str!("fixtures/http/appcommand0300_device_services.xml");

fn services_of(xml: &str) -> DeviceServices {
    parse_device_services(&parse_app_command_response(xml).expect("response"))
}

#[test]
fn state_keeps_the_latest_device_detail() {
    let mut state = ReceiverState::default();
    let first = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
    let second = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
    assert_eq!(
        state.apply(StateChange::DeviceDetail(first)),
        Some(Changed::DeviceDetail(first))
    );
    assert_eq!(
        state.apply(StateChange::DeviceDetail(second)),
        Some(Changed::DeviceDetail(second))
    );
    assert_eq!(state.apply(StateChange::DeviceDetail(second)), None);
    assert_eq!(
        state.device.details.get(&DeviceDetailKind::SpeakerPreset),
        Some(&second)
    );
}

/// AirPlay and Spotify are off while both read 0 (measured 2026-10-24).
#[test]
fn services_from_the_probe_response() {
    let services = services_of(SERVICES_FIXTURE);
    assert_eq!(
        services,
        DeviceServices {
            airplay: Some(false),
            spotify: Some(false),
            setup_lock: Some(false),
            menu_lock: Some(false),
        }
    );
    let mut state = ReceiverState::default();
    assert_eq!(
        state.set_device_services(services),
        Some(Changed::DeviceServices(services))
    );
    assert_eq!(state.set_device_services(services), None);
}

#[test]
fn service_value_other_than_zero_or_one_is_unknown() {
    for value in ["2", ""] {
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<name>GetAirPlay</name>\n<list>\n<param name=\"airplay\" control=\"2\">{value}</param>\n</list>\n</cmd>\n</rx>\n"
        );
        assert_eq!(services_of(&xml).airplay, None, "{value:?}");
    }
    let on = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<name>GetSpotify</name>\n<list>\n<param name=\"spotify\" control=\"2\">1</param>\n</list>\n</cmd>\n</rx>\n";
    assert_eq!(services_of(on).spotify, Some(true));
}

#[test]
fn services_request_stays_within_the_command_limit() {
    let body = device_services_request();
    let commands = body.matches("<cmd ").count();
    assert_eq!(commands, 4);
    assert!(commands <= MAXIMUM_APP_COMMANDS_PER_REQUEST);
    for name in ["GetAirPlay", "GetSpotify", "GetSetupLock", "GetMenuLock"] {
        assert!(body.contains(&format!("<name>{name}</name>")), "{name}");
    }
}
