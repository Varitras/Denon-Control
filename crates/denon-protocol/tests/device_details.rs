use denon_protocol::{
    BluetoothOutput, Command, DeviceDetail, DeviceDetailKind, FrontSpeakers, HdmiAudioOutput,
    HdmiMonitor, InputMode, QueryTarget, SpeakerSelection, StateChange, VideoProcessing,
    parse_line,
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
        ("SPPR 1", DeviceDetail::SpeakerPreset(1)),
        ("SPPR 2", DeviceDetail::SpeakerPreset(2)),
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
