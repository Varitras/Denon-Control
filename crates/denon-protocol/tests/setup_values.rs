use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, ChangeFamily, Changed, Command, QueryTarget, ReceiverState, SetupEntry,
    SetupLine, SetupQuery, SetupValue, SetupValueKind, SpeakerSetupLine, StateChange, encode,
    parse_line, setup_volume,
};

fn parsed(line: &str) -> StateChange {
    parse_line(line.as_bytes())
}

fn single(kind: SetupValueKind, value: &str) -> StateChange {
    StateChange::SetupValue(SetupLine {
        kind,
        entry: None,
        value: value.to_owned(),
    })
}

fn entry(kind: SetupValueKind, name: &str, value: &str) -> StateChange {
    StateChange::SetupValue(SetupLine {
        kind,
        entry: Some(name.to_owned()),
        value: value.to_owned(),
    })
}

fn state_after(lines: &[&str]) -> ReceiverState {
    let mut state = ReceiverState::default();
    for line in lines {
        state.apply(parsed(line));
    }
    state
}

fn value(state: &ReceiverState, kind: SetupValueKind) -> Option<&str> {
    state.setup_values.get(&kind).and_then(SetupValue::single)
}

fn entries(state: &ReceiverState, kind: SetupValueKind) -> Vec<(&str, &str)> {
    state
        .setup_values
        .get(&kind)
        .map(SetupValue::entries)
        .unwrap_or_default()
        .iter()
        .map(|entry| (entry.name.as_str(), entry.value.as_str()))
        .collect()
}

fn query(query: SetupQuery) -> Command {
    Command::Query(QueryTarget::SetupValues(query))
}

/// The lines of the reads of both receivers (2026-12-18/19).
#[test]
fn parses_every_single_value() {
    use SetupValueKind as Kind;
    for (line, kind, value) in [
        ("MNZST OFF", Kind::AllZoneStereo, "OFF"),
        ("SSVCTZ2SLEV VAR", Kind::Zone2VolumeLevel, "VAR"),
        ("SSVCTZ2SLIM 070", Kind::Zone2VolumeLimit, "070"),
        ("SSVCTZ2SPON LAS", Kind::Zone2PowerOnVolume, "LAS"),
        ("SSVCTZ2SMLV MUT", Kind::Zone2MuteLevel, "MUT"),
        ("SSVCTZMADIS REL", Kind::VolumeScale, "REL"),
        ("SSVCTZMALIM OFF", Kind::VolumeLimit, "OFF"),
        ("SSVCTZMAPON 47", Kind::PowerOnVolume, "47"),
        ("SSVCTZMAMLV MUT", Kind::MuteLevel, "MUT"),
        ("OPALSSET ON", Kind::AutoLipSync, "ON"),
        ("SSALSSET OFF", Kind::AutoLipSync, "OFF"),
        ("SSGEQSPS LRS", Kind::EqualizerSpeakers, "LRS"),
        ("SVOFF", Kind::VideoSelect, "OFF"),
        ("SVON", Kind::VideoSelect, "ON"),
        ("SVSAT/CBL", Kind::VideoSelectSource, "SAT/CBL"),
        ("SVDVD", Kind::VideoSelectSource, "DVD"),
        ("SSHOSCON OFF", Kind::HdmiControl, "OFF"),
        ("SSHOSCONARC ON", Kind::HdmiArc, "ON"),
        ("SSHOSPAS OFF", Kind::HdmiPassThrough, "OFF"),
        ("SSHOSCONSTS HD6", Kind::HdmiPassThroughSource, "HD6"),
        ("SSHOSTAS ON", Kind::TvAudioSwitching, "ON"),
        ("SSHOSCONPOF ALL", Kind::HdmiPowerOffControl, "ALL"),
        ("SSHOSCONPSV OFF", Kind::HdmiPowerSaving, "OFF"),
        ("SSHOSRSS POS", Kind::RemoteSourceSelect, "POS"),
        ("SSOSDVOL BOT", Kind::OnScreenVolume, "BOT"),
        ("SSOSDTXT ON", Kind::OnScreenInformation, "ON"),
        ("SSOSDFMT PAL", Kind::TelevisionFormat, "PAL"),
        ("SSOSDSCR OFF", Kind::ScreenSaver, "OFF"),
        ("SSOSDPBS 30S", Kind::NowPlayingDisplay, "30S"),
        ("SSOSD219 OFF", Kind::WideScreenDisplay, "OFF"),
        ("TR1 ON", Kind::TriggerOutput, "ON"),
        ("SSLAN DEU", Kind::MenuLanguage, "DEU"),
        ("SSTIZ Europe/Example", Kind::TimeZone, "Europe/Example"),
        ("NSNST ON", Kind::NetworkControl, "ON"),
        ("SSLFL 120", Kind::LfeLowPass, "120"),
        ("SSSWO LFE", Kind::SubwooferOutput, "LFE"),
        ("SSSWM L+M", Kind::SubwooferOutput, "L+M"),
        ("SSPAAMOD PRE", Kind::AmplifierAssignment, "PRE"),
    ] {
        assert_eq!(parsed(line), single(kind, value), "{line}");
    }
}

#[test]
fn parses_every_list_entry() {
    use SetupValueKind as Kind;
    let flat = "500:500:500:500:500:500:500:500:500";
    let curve = format!("SSAEQLRSFRO {flat}");
    for (line, kind, name, value) in [
        (curve.as_str(), Kind::EqualizerCurves, "FRO", flat),
        ("SSTO1ZMA ON", Kind::TriggerAssignments, "ZMA", "ON"),
        ("SSTO1SAT/CBL ON", Kind::TriggerAssignments, "SAT/CBL", "ON"),
        ("SSLDSFRO OFF", Kind::LfeDistribution, "FRO", "OFF"),
        ("SSBELFRO 080", Kind::BassExtraction, "FRO", "080"),
        ("SSSCOCEN S+P", Kind::SpeakerOutputs, "CEN", "S+P"),
        ("SSDSSFRD 0180", Kind::DolbySpeakerDistance, "FRD", "0180"),
        ("SSVDOBD VD2", Kind::AnalogVideoInputs, "BD", "VD2"),
    ] {
        assert_eq!(parsed(line), entry(kind, name, value), "{line}");
    }
}

#[test]
fn an_end_line_is_no_entry() {
    for (line, query) in [
        ("SSAEQLRSEND", SetupQuery::EqualizerCurves),
        ("SSHOS END", SetupQuery::HdmiControl),
        ("SSTO1 END", SetupQuery::TriggerAssignments),
        ("SSLDS END", SetupQuery::LfeDistribution),
        ("SSBEL END", SetupQuery::BassExtraction),
        ("SSSCO END", SetupQuery::SpeakerOutputs),
        ("SSDSS END", SetupQuery::DolbySpeakerDistance),
        ("SSVDO END", SetupQuery::AnalogVideoInputs),
    ] {
        assert_eq!(parsed(line), StateChange::SetupListEnd(query), "{line}");
        assert!(query.has_end_marker(), "{query:?}");
    }
    let with_end = SetupQuery::ALL
        .into_iter()
        .filter(|query| query.has_end_marker());
    assert_eq!(with_end.count(), 8);
}

#[test]
fn a_value_without_known_meaning_is_kept() {
    assert_eq!(
        parsed("SSOSDVOL MID"),
        single(SetupValueKind::OnScreenVolume, "MID")
    );
    assert_eq!(
        parsed("SSSCOXYZ NEW"),
        entry(SetupValueKind::SpeakerOutputs, "XYZ", "NEW")
    );
}

#[test]
fn sub_lines_without_a_known_meaning_stay_ignored() {
    for line in [
        "OPALSDSP OFF",
        "OPALSVAL 000",
        "SSALSDSP OFF",
        "SSALSVAL 000",
        "SSHOSIPS OFF",
        "SSHOSIPM AUT",
        "SSHOSSMN OFF",
        "SSHOSSHP OFF",
        "SSPAAFSL 5CH",
        "SSPAAHDS NNS",
        "SSPAAHEL 2H0",
        "SSPAALAY NN1",
    ] {
        assert!(
            matches!(parsed(line), StateChange::Ignored { .. }),
            "{line}"
        );
    }
}

#[test]
fn lines_of_another_form_are_not_taken() {
    for line in [
        "SVXYZ",
        "SV",
        "SSTIZ",
        "SSTO1",
        "SSTO1 ENDX",
        "SSTO1 ZMA ON",
        "SSVDOBD",
        "SSAEQLRSENDX",
    ] {
        assert_eq!(
            parsed(line),
            StateChange::Unrecognised(line.to_owned()),
            "{line}"
        );
    }
}

#[test]
fn every_kind_is_read_by_a_query() {
    for kind in SetupValueKind::ALL {
        let reading = SetupQuery::ALL
            .into_iter()
            .filter(|query| query.reads(kind));
        let expected = match kind {
            SetupValueKind::AutoLipSync | SetupValueKind::SubwooferOutput => 2,
            _ => 1,
        };
        assert_eq!(reading.count(), expected, "{kind:?}");
    }
    let slugs: BTreeSet<&str> = SetupValueKind::ALL.map(SetupValueKind::slug).into();
    assert_eq!(slugs.len(), SetupValueKind::ALL.len());
}

#[test]
fn a_query_without_end_is_confirmed_by_its_own_line() {
    let family = ChangeFamily::SetupValues(SetupQuery::OnScreenDisplay);
    assert!(family.contains(&parsed("SSOSD219 OFF")));
    assert!(!family.contains(&parsed("SSHOSCON OFF")));
    let video = query(SetupQuery::VideoSelect).confirmation();
    assert!(video.is_confirmed_by(&parsed("SVOFF")));
    let older = query(SetupQuery::SubwooferOutputX3600h).confirmation();
    assert!(older.is_confirmed_by(&parsed("SSSWM LFE")));
}

#[test]
fn a_query_with_end_is_confirmed_only_by_its_end() {
    let rule = query(SetupQuery::HdmiControl).confirmation();
    assert!(!rule.is_confirmed_by(&parsed("SSHOSCON OFF")));
    assert!(!rule.is_confirmed_by(&parsed("SSTO1 END")));
    assert!(rule.is_confirmed_by(&parsed("SSHOS END")));
}

fn capabilities(zones: u8) -> Capabilities {
    Capabilities {
        model: "AVC-TEST".to_owned(),
        mac: None,
        zones,
        has_dirac: true,
        has_audyssey: false,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

#[test]
fn a_one_zone_model_is_not_asked_for_zone_2() {
    let one_zone = capabilities(1);
    let refused: Vec<SetupQuery> = SetupQuery::ALL
        .into_iter()
        .filter(|target| encode(&query(*target), Some(&one_zone)).is_err())
        .collect();
    assert_eq!(
        refused,
        [SetupQuery::AllZoneStereo, SetupQuery::Zone2Volume]
    );
    for target in SetupQuery::ALL {
        let line = encode(&query(target), Some(&capabilities(2)));
        assert_eq!(line.as_deref(), Ok(target.query()));
    }
}

#[test]
fn the_state_reports_a_single_value_once() {
    let mut state = ReceiverState::default();
    let kind = SetupValueKind::HdmiArc;
    assert_eq!(
        state.apply(parsed("SSHOSCONARC ON")),
        Some(Changed::SetupValue(
            kind,
            SetupValue::Single("ON".to_owned())
        ))
    );
    assert_eq!(state.apply(parsed("SSHOSCONARC ON")), None);
    assert_eq!(value(&state, kind), Some("ON"));
    assert_eq!(state.apply(parsed("SSHOS END")), None);
}

#[test]
fn a_list_replaces_the_stored_one_at_its_end() {
    let kind = SetupValueKind::TriggerAssignments;
    let mut state = state_after(&["SSTO1ZMA ON", "SSTO1Z2S OFF", "SSTO1BD ON", "SSTO1 END"]);
    let before = [("ZMA", "ON"), ("Z2S", "OFF"), ("BD", "ON")];
    assert_eq!(entries(&state, kind), before);

    assert_eq!(state.apply(parsed("SSTO1ZMA OFF")), None);
    assert_eq!(state.apply(parsed("SSTO1BD ON")), None);
    assert_eq!(entries(&state, kind), before);
    let list = [("ZMA", "OFF"), ("BD", "ON")].map(|(name, value)| SetupEntry {
        name: name.to_owned(),
        value: value.to_owned(),
    });
    assert_eq!(
        state.apply(parsed("SSTO1 END")),
        Some(Changed::SetupValue(kind, SetupValue::List(list.to_vec())))
    );
}

#[test]
fn an_unchanged_list_is_no_change() {
    let mut state = state_after(&["SSLDSFRO OFF", "SSLDS END", "SSLDSFRO OFF"]);
    assert_eq!(state.apply(parsed("SSLDS END")), None);
}

/// Two clients asking at once get their answers mixed: both lists, then both ends.
#[test]
fn a_second_end_keeps_the_list() {
    let state = state_after(&[
        "SSBELFRO 080",
        "SSBELFRO 080",
        "SSBELCEN 100",
        "SSBELCEN 100",
        "SSBEL END",
        "SSBEL END",
    ]);
    assert_eq!(
        entries(&state, SetupValueKind::BassExtraction),
        [("FRO", "080"), ("CEN", "100")]
    );
}

#[test]
fn a_leftover_entry_does_not_spoil_the_next_list() {
    let state = state_after(&[
        "SSDSSSUD 0200",
        "SSDSSFRD 0180",
        "SSDSSSUD 0210",
        "SSDSS END",
    ]);
    assert_eq!(
        entries(&state, SetupValueKind::DolbySpeakerDistance),
        [("FRD", "0180"), ("SUD", "0210")]
    );
}

/// `SV?` answers `SVOFF` and the stored source in two lines, which can come apart.
#[test]
fn the_video_select_source_does_not_switch_it_on() {
    for lines in [["SVOFF", "SVSAT/CBL"], ["SVSAT/CBL", "SVOFF"]] {
        let state = state_after(&lines);
        assert_eq!(value(&state, SetupValueKind::VideoSelect), Some("OFF"));
        assert_eq!(
            value(&state, SetupValueKind::VideoSelectSource),
            Some("SAT/CBL")
        );
    }
    let source_only = state_after(&["SVSAT/CBL"]);
    assert_eq!(value(&source_only, SetupValueKind::VideoSelect), None);
}

/// The X3600H answers `SSPAA ?` with `SSSPC` lines too; they belong to the speaker setup.
#[test]
fn speaker_lines_after_the_amplifier_assignment_are_configuration() {
    let state = state_after(&["SSPAAMOD NOR", "SSPAAHDS NNS", "SSSPCFRH NON"]);
    assert_eq!(
        parsed("SSSPCFRH NON"),
        StateChange::SpeakerSetup(SpeakerSetupLine::Configuration {
            name: "FRH".to_owned(),
            value: "NON".to_owned(),
        })
    );
    assert_eq!(
        state.speaker_setup.configuration.get("FRH"),
        Some(&"NON".to_owned())
    );
    assert_eq!(
        value(&state, SetupValueKind::AmplifierAssignment),
        Some("NOR")
    );
}

#[test]
fn volume_settings_are_whole_numbers() {
    for (value, expected) in [
        ("070", Some(70)),
        ("080", Some(80)),
        ("47", Some(47)),
        ("0", Some(0)),
        ("98", Some(98)),
        ("99", None),
        ("805", None),
        ("OFF", None),
        ("LAS", None),
        ("MUT", None),
        ("XYZ", None),
        ("+47", None),
        ("", None),
    ] {
        assert_eq!(setup_volume(value), expected, "{value:?}");
    }
}

/// The digits of a mute level are no volume: `040` was never explained by a capture.
#[test]
fn a_mute_level_is_no_volume() {
    use SetupValueKind as Kind;
    let volumes: Vec<Kind> = Kind::ALL
        .into_iter()
        .filter(|kind| kind.is_volume())
        .collect();
    assert_eq!(
        volumes,
        [
            Kind::Zone2VolumeLevel,
            Kind::Zone2VolumeLimit,
            Kind::Zone2PowerOnVolume,
            Kind::VolumeLimit,
            Kind::PowerOnVolume,
        ]
    );
}
