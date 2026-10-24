use denon_protocol::{
    AudioReturn, BluetoothOutput, Command, DeviceDetail, DeviceDetailKind, FrontSpeakers,
    HdmiAudioOutput, HdmiMonitor, QueryTarget, SpeakerSelection, StateChange, VideoProcessing,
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
        (
            "SDEARC",
            DeviceDetail::AudioReturn(AudioReturn::EnhancedArc),
        ),
        ("SDNO", DeviceDetail::AudioReturn(AudioReturn::None)),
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

/// Input mode echoes share the `SD` prefix with the audio return channel events.
#[test]
fn input_mode_lines_stay_ignored() {
    for line in ["SDAUTO", "SDHDMI", "SDDIGITAL"] {
        let parsed = parse_line(line.as_bytes());
        assert!(
            matches!(parsed, StateChange::Ignored { .. }),
            "{line}: {parsed:?}"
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
        (DeviceDetailKind::AudioReturn, "SD?", "SDEARC"),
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
