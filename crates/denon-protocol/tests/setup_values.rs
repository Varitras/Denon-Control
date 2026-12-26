use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, ChangeFamily, Changed, Command, HdmiList, KnownSource, QueryTarget,
    ReceiverState, SETTABLE_SETUP_VALUES, SetupEntry, SetupLine, SetupQuery, SetupValue,
    SetupValueKind, SoundMode, Source, SpeakerSetupLine, StateChange, encode,
    is_settable_setup_value, parse_line, settable_setup_tokens, setup_volume, unread_value_query,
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
        (
            "SSAEQALLALL 500:500:500:500:510:500:500:500:500",
            Kind::EqualizerCurveOfAll,
            "500:500:500:500:510:500:500:500:500",
        ),
        ("SVOFF", Kind::VideoSelect, "OFF"),
        ("SVON", Kind::VideoSelect, "ON"),
        ("SVSAT/CBL", Kind::VideoSelectSource, "SAT/CBL"),
        ("SVDVD", Kind::VideoSelectSource, "DVD"),
        // With the source NET, with TV, and digits of a shape never seen.
        (
            "OPSTS 0000000000000022020002222020",
            Kind::VideoSelectOffer,
            "ON",
        ),
        (
            "OPSTS 0000000000000022020002220020",
            Kind::VideoSelectOffer,
            "OFF",
        ),
        (
            "OPSTS 00000000000000220200022220200",
            Kind::VideoSelectOffer,
            "OFF",
        ),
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
    let curve_of_each = format!("SSAEQEACCEN {flat}");
    for (line, kind, name, value) in [
        (curve.as_str(), Kind::EqualizerCurves, "FRO", flat),
        (
            curve_of_each.as_str(),
            Kind::EqualizerCurvesOfEach,
            "CEN",
            flat,
        ),
        ("SSTO1ZMA ON", Kind::TriggerAssignments, "ZMA", "ON"),
        ("SSTO1SAT/CBL ON", Kind::TriggerAssignments, "SAT/CBL", "ON"),
        ("SSLDSFRO OFF", Kind::LfeDistribution, "FRO", "OFF"),
        ("SSBELFRO 080", Kind::BassExtraction, "FRO", "080"),
        ("SSSCOCEN S+P", Kind::SpeakerOutputs, "CEN", "S+P"),
        ("SSDSSFRD 0180", Kind::DolbySpeakerDistance, "FRD", "0180"),
        ("SSVDOBD VD2", Kind::AnalogVideoInputs, "BD", "VD2"),
        (
            "SYHDDEDIBD DEF",
            Kind::HdmiList(HdmiList::Edid),
            "BD",
            "DEF",
        ),
    ] {
        assert_eq!(parsed(line), entry(kind, name, value), "{line}");
    }
}

#[test]
fn an_end_line_is_no_entry() {
    for (line, query) in [
        ("SSAEQLRSEND", SetupQuery::EqualizerCurves),
        ("SSAEQEACEND", SetupQuery::EqualizerCurvesOfEach),
        ("SSHOS END", SetupQuery::HdmiControl),
        ("SSTO1 END", SetupQuery::TriggerAssignments),
        ("SSLDS END", SetupQuery::LfeDistribution),
        ("SSBEL END", SetupQuery::BassExtraction),
        ("SSSCO END", SetupQuery::SpeakerOutputs),
        ("SSDSS END", SetupQuery::DolbySpeakerDistance),
        ("SSVDO END", SetupQuery::AnalogVideoInputs),
        ("OPVSELAST AVL", SetupQuery::VideoSelectInputs),
        ("SYIPTRES END", SetupQuery::HdmiList(HdmiList::InputTests)),
    ] {
        assert_eq!(parsed(line), StateChange::SetupListEnd(query), "{line}");
        assert!(query.has_end_marker(), "{query:?}");
    }
    let with_end = SetupQuery::ALL
        .into_iter()
        .filter(|query| query.has_end_marker());
    assert_eq!(with_end.count(), 10 + HdmiList::ALL.len());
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

/// The answer to a query of several values starts with another one, which says nothing about the
/// value asked for.
#[test]
fn a_query_of_one_value_is_confirmed_only_by_its_own_line() {
    let command = Command::Query(QueryTarget::SetupValue(SetupValueKind::PowerOnVolume));
    let line = encode(&command, Some(&capabilities(2)));
    assert_eq!(line.as_deref(), Ok("SSVCTZMA ?"));
    let rule = command.confirmation();
    assert!(!rule.is_confirmed_by(&parsed("SSVCTZMADIS ABS")));
    assert!(rule.is_confirmed_by(&parsed("SSVCTZMAPON 45")));
    for kind in SetupValueKind::ALL {
        assert!(kind.query().reads(kind), "{kind:?}");
    }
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
    let for_every_model = || {
        let queries = SetupQuery::ALL.into_iter();
        queries.filter(|query| !matches!(query, SetupQuery::HdmiList(_)))
    };
    let refused: Vec<SetupQuery> = for_every_model()
        .filter(|target| encode(&query(*target), Some(&one_zone)).is_err())
        .collect();
    assert_eq!(
        refused,
        [SetupQuery::AllZoneStereo, SetupQuery::Zone2Volume]
    );
    for target in for_every_model() {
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
    let kind = SetupValueKind::LfeDistribution;
    let mut state = state_after(&["SSLDSFRO ON", "SSLDSCEN OFF", "SSLDSSUR ON", "SSLDS END"]);
    let before = [("FRO", "ON"), ("CEN", "OFF"), ("SUR", "ON")];
    assert_eq!(entries(&state, kind), before);

    assert_eq!(state.apply(parsed("SSLDSFRO OFF")), None);
    assert_eq!(state.apply(parsed("SSLDSSUR ON")), None);
    assert_eq!(entries(&state, kind), before);
    let list = [("FRO", "OFF"), ("SUR", "ON")].map(|(name, value)| SetupEntry {
        name: name.to_owned(),
        value: value.to_owned(),
    });
    assert_eq!(
        state.apply(parsed("SSLDS END")),
        Some(Changed::SetupValue(kind, SetupValue::List(list.to_vec())))
    );
}

/// The entry's line confirms a set, so the value must be there with it and not only at the end.
#[test]
fn a_trigger_entry_counts_at_once_and_the_end_still_drops_missing_ones() {
    let kind = SetupValueKind::TriggerAssignments;
    let mut state = state_after(&["SSTO1ZMA ON", "SSTO1Z2S OFF"]);
    assert!(!state.setup_values.contains_key(&kind), "not complete");
    state.apply(parsed("SSTO1 END"));

    assert!(state.apply(parsed("SSTO1ZMA OFF")).is_some());
    assert_eq!(entries(&state, kind), [("ZMA", "OFF"), ("Z2S", "OFF")]);
    assert!(state.apply(parsed("SSTO1 END")).is_some());
    assert_eq!(entries(&state, kind), [("ZMA", "OFF")]);
}

/// The other models list the trigger as well, but no set was tried there.
#[test]
fn a_trigger_entry_is_set_on_the_measured_model_only() {
    use denon_protocol::{KnownSource, TriggerEntry};
    let set = |entry, is_on| Command::SetTriggerEntry { entry, is_on };
    let phono = TriggerEntry::Source(KnownSource::Phono);
    let model = |name: &str| Capabilities {
        model: name.to_owned(),
        ..capabilities(2)
    };
    let measured = model("AVC-X3800H");
    for (command, line) in [
        (set(phono, false), "SSTO1PHONO OFF"),
        (set(phono, true), "SSTO1PHONO ON"),
        (set(TriggerEntry::MainZone, false), "SSTO1ZMA OFF"),
    ] {
        assert_eq!(encode(&command, Some(&measured)).as_deref(), Ok(line));
        for other in [Some(&model("AVR-X3600H")), None] {
            assert!(encode(&command, other).is_err(), "{line}");
        }
    }
    let follow = TriggerEntry::Source(KnownSource::FollowMainZone);
    assert!(encode(&set(follow, true), Some(&measured)).is_err());
}

/// Taken by the X3800H on 2026-12-26; never tried on another model.
#[test]
fn pass_through_arc_and_the_trigger_output_are_set_on_the_measured_model_only() {
    use SetupValueKind as Kind;
    let model = |name: &str| Capabilities {
        model: name.to_owned(),
        ..capabilities(2)
    };
    let measured = model("AVC-X3800H");
    let other = model("AVR-X3600H");
    for (kind, value, line) in [
        (Kind::HdmiPassThrough, "ON", "SSHOSPAS ON"),
        (Kind::HdmiPassThroughSource, "HD2", "SSHOSCONSTS HD2"),
        (Kind::HdmiPassThroughSource, "LAS", "SSHOSCONSTS LAS"),
        (Kind::HdmiArc, "OFF", "SSHOSCONARC OFF"),
        (Kind::TriggerOutput, "OFF", "TR1 OFF"),
    ] {
        let command = set(kind, value);
        assert_eq!(encode(&command, Some(&measured)).as_deref(), Ok(line));
        assert!(encode(&command, Some(&other)).is_err(), "{line}");
        assert!(encode(&command, None).is_err(), "{line}");
    }
    let missing_socket = set(Kind::HdmiPassThroughSource, "HD7");
    assert!(encode(&missing_socket, Some(&measured)).is_err());
}

#[test]
fn a_trigger_entry_is_found_by_its_token() {
    use denon_protocol::TriggerEntry;
    for token in [
        "ZMA", "Z2S", "MO1", "MO2", "TUNER", "PHONO", "CD", "BD", "TV", "SAT/CBL", "GAME1",
        "MPLAY", "AUX2", "AUX1", "NET",
    ] {
        let entry = TriggerEntry::from_token(token);
        assert_eq!(entry.map(TriggerEntry::token), Some(token));
    }
    for unknown in ["DVD", "BT", "SOURCE", "MO3", ""] {
        assert_eq!(TriggerEntry::from_token(unknown), None, "{unknown}");
    }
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

/// The source follows on or off, after a set it also comes before (X3800H, 2026-12-24). The one
/// stored before may be another main source's: it was shown until the new one came.
#[test]
fn video_select_is_the_source_shown_while_it_is_on() {
    let shown = |lines: &[&str]| {
        let state = state_after(lines);
        value(&state, SetupValueKind::VideoSelect).map(str::to_owned)
    };
    let off = ["SVOFF", "SVSAT/CBL"];
    for (lines, expected) in [
        (vec!["SVON"], "ON"),
        (vec!["SVMPLAY", "SVON", "SVMPLAY"], "MPLAY"),
        (vec!["SVON", "SVMPLAY"], "MPLAY"),
        (vec!["SVMPLAY"], "OFF"),
        (vec!["SVON", "SVMPLAY", "SVBD"], "BD"),
        (vec!["SVON", "SVMPLAY", "SVON"], "MPLAY"),
        (vec!["SVON", "SVMPLAY", "SVOFF", "SVMPLAY"], "OFF"),
    ] {
        let lines = [&off[..], &lines].concat();
        assert_eq!(shown(&lines).as_deref(), Some(expected), "{lines:?}");
    }
}

/// The list has no `END`; its last line ends in a word of unknown meaning.
#[test]
fn the_sources_video_select_can_show_are_a_list() {
    let lines = ["OPVSESAT/CBL ON", "OPVSETV OFF", "OPVSELAST AVL"];
    let kind = SetupValueKind::VideoSelectInputs;
    let expected = [("SAT/CBL", "ON"), ("TV", "OFF")];
    assert_eq!(entries(&state_after(&lines), kind), expected);
    let rule = query(SetupQuery::VideoSelectInputs).confirmation();
    assert!(!rule.is_confirmed_by(&parsed("OPVSETV OFF")));
    assert!(rule.is_confirmed_by(&parsed("OPVSELAST NSA")));
}

/// An undo reads first: on or off alone would tell the source shown before.
#[test]
fn a_read_of_video_select_ends_with_its_source() {
    let read = Command::Query(QueryTarget::SetupValue(SetupValueKind::VideoSelect));
    assert!(!read.confirmation().is_confirmed_by(&parsed("SVON")));
    assert!(read.confirmation().is_confirmed_by(&parsed("SVBD")));
}

/// Set on the X3800H only.
#[test]
fn video_select_is_set_by_its_source_on_the_tried_model() {
    let x3800h = Capabilities {
        model: "AVC-X3800H".to_owned(),
        ..capabilities(2)
    };
    for (value, line) in [
        ("MPLAY", Some("SVMPLAY")),
        ("SAT/CBL", Some("SVSAT/CBL")),
        ("OFF", Some("SVOFF")),
        ("ON", None),
        ("NET", None),
        ("GAME2", None),
        ("", None),
    ] {
        let command = set(SetupValueKind::VideoSelect, value);
        let sent = encode(&command, Some(&x3800h)).ok();
        assert_eq!(sent.as_deref(), line, "{value}");
        for other in [None, Some(x3600h())] {
            assert!(encode(&command, other.as_ref()).is_err(), "{value}");
        }
    }
    let picture = set(SetupValueKind::VideoSelect, "MPLAY");
    let rule = picture.confirmation();
    let shown = |source| single(SetupValueKind::VideoSelect, source);
    assert!(rule.is_confirmed_by(&shown("MPLAY")));
    assert!(!rule.is_confirmed_by(&shown("BD")));
    assert!(
        !rule.is_confirmed_by(&parsed("SVMPLAY")),
        "also the stored source"
    );
    let query = QueryTarget::SetupValues(SetupQuery::VideoSelect);
    assert_eq!(picture.query_after(), Some(query));
    let off = set(SetupValueKind::VideoSelect, "OFF").confirmation();
    assert!(off.is_confirmed_by(&parsed("SVOFF")));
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

/// The receiver answers a set of a value it already has with nothing, and the value known may be
/// an old one: it does not tell a change made in its own menu.
#[test]
fn a_setup_value_set_is_followed_by_the_query_that_reads_it() {
    for (kind, tokens) in SETTABLE_SETUP_VALUES {
        if *kind == SetupValueKind::AllZoneStereo {
            continue;
        }
        let Some(QueryTarget::SetupValues(query)) = set(*kind, tokens[0]).query_after() else {
            panic!("{kind:?} is not followed by a query");
        };
        assert!(query.reads(*kind), "{kind:?}");
        assert_ne!(query, SetupQuery::AutoLipSyncX3600h);
    }
}

/// `MNZST?` is answered with a burst of sound lines, and the receiver tells the start and the
/// stop by itself.
#[test]
fn an_all_zone_stereo_set_is_followed_by_no_query() {
    for value in ["ON", "OFF"] {
        let command = set(SetupValueKind::AllZoneStereo, value);
        assert_eq!(command.query_after(), None, "{value}");
    }
}

/// The number of a mute level is not the attenuation itself: `040` is -40 dB, `060` is -20 dB.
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

fn set(kind: SetupValueKind, value: &str) -> Command {
    Command::SetSetupValue {
        kind,
        value: value.to_owned(),
    }
}

fn x3600h() -> Capabilities {
    Capabilities {
        model: "AVR-X3600H".to_owned(),
        ..capabilities(2)
    }
}

const FIXED_LEVELS: [&str; 11] = [
    "10", "15", "20", "25", "30", "35", "40", "45", "50", "55", "60",
];

/// The lines of the write probes of 2026-12-19/20 and the volumes derived from them.
#[test]
fn every_offered_setup_value_encodes_to_its_line() {
    use SetupValueKind as Kind;
    let volumes: Vec<String> = (1..=60).map(|volume| format!("{volume:02}")).collect();
    let volumes: Vec<&str> = volumes.iter().map(String::as_str).collect();
    let with_volumes = |words: &[&'static str]| [words, &volumes].concat();
    let cases: [(Kind, &str, Vec<&str>); 20] = [
        (Kind::VolumeScale, "SSVCTZMADIS ", vec!["ABS", "REL"]),
        (
            Kind::PowerOnVolume,
            "SSVCTZMAPON ",
            with_volumes(&["LAS", "MUT"]),
        ),
        (Kind::MuteLevel, "SSVCTZMAMLV ", vec!["MUT", "040", "060"]),
        (
            Kind::VolumeLimit,
            "SSVCTZMALIM ",
            vec!["60", "70", "80", "OFF"],
        ),
        (Kind::AllZoneStereo, "MNZST ", vec!["ON", "OFF"]),
        (
            Kind::Zone2VolumeLevel,
            "SSVCTZ2SLEV ",
            [&["VAR"], &FIXED_LEVELS[..]].concat(),
        ),
        (Kind::HdmiControl, "SSHOSCON ", vec!["ON", "OFF"]),
        (Kind::TvAudioSwitching, "SSHOSTAS ", vec!["ON", "OFF"]),
        (
            Kind::HdmiPowerOffControl,
            "SSHOSCONPOF ",
            vec!["ALL", "VDO", "OFF"],
        ),
        (Kind::HdmiPowerSaving, "SSHOSCONPSV ", vec!["ON", "OFF"]),
        (Kind::Zone2VolumeLimit, "SSVCTZ2SLIM ", vec!["070", "080"]),
        (
            Kind::Zone2PowerOnVolume,
            "SSVCTZ2SPON ",
            with_volumes(&["LAS"]),
        ),
        (
            Kind::Zone2MuteLevel,
            "SSVCTZ2SMLV ",
            vec!["MUT", "040", "060"],
        ),
        (Kind::AutoLipSync, "OPALSSET ", vec!["ON", "OFF"]),
        (Kind::OnScreenVolume, "SSOSDVOL ", vec!["BOT", "TOP", "OFF"]),
        (Kind::OnScreenInformation, "SSOSDTXT ", vec!["ON", "OFF"]),
        (Kind::ScreenSaver, "SSOSDSCR ", vec!["ON", "OFF"]),
        (Kind::NowPlayingDisplay, "SSOSDPBS ", vec!["ALW", "30S"]),
        (Kind::WideScreenDisplay, "SSOSD219 ", vec!["ON", "OFF"]),
        (Kind::MenuLanguage, "SSLAN ", vec!["DEU", "ENG"]),
    ];
    let receiver = capabilities(2);
    for (kind, prefix, values) in &cases {
        let offered = settable_setup_tokens(*kind, Some(&receiver));
        assert_eq!(offered, values, "{kind:?}");
        for value in values {
            let line = encode(&set(*kind, value), Some(&receiver));
            assert_eq!(line, Ok(format!("{prefix}{value}")), "{kind:?}");
        }
    }
    for kind in Kind::ALL {
        let is_listed = cases.iter().any(|(listed, _, _)| *listed == kind);
        let offered = settable_setup_tokens(kind, Some(&receiver));
        assert_eq!(!offered.is_empty(), is_listed, "{kind:?}");
    }
}

/// `SSVCTZMALIM 080` (the main zone's limit has two digits) and `SSOSDPBS OFF` got no echo; the
/// others were never tried, or could widen the line.
#[test]
fn any_other_setup_value_is_refused() {
    use SetupValueKind as Kind;
    for (kind, value) in [
        (Kind::VolumeLimit, "080"),
        (Kind::VolumeLimit, "90"),
        (Kind::AllZoneStereo, "XYZ"),
        (Kind::NowPlayingDisplay, "OFF"),
        (Kind::HdmiArc, "ON"),
        (Kind::HdmiPassThrough, "ON"),
        (Kind::HdmiPowerOffControl, "ON"),
        (Kind::TimeZone, "Europe/Example"),
        (Kind::SpeakerOutputs, "PRE"),
        (Kind::Zone2PowerOnVolume, "MUT"),
        (Kind::Zone2VolumeLimit, "OFF"),
        (Kind::MuteLevel, "40"),
        (Kind::MenuLanguage, "FRA"),
        (Kind::VolumeScale, "ABS\rPWSTANDBY"),
        (Kind::VolumeScale, ""),
    ] {
        let line = encode(&set(kind, value), Some(&capabilities(2)));
        assert!(line.is_err(), "{kind:?} {value:?}: {line:?}");
    }
}

/// An undo goes back to a volume set at the receiver, which steps by one; a loud one is never
/// sent.
#[test]
fn a_quiet_volume_is_sent_with_two_digits() {
    for (kind, takes_the_quietest) in [
        (SetupValueKind::Zone2VolumeLevel, false),
        (SetupValueKind::PowerOnVolume, true),
        (SetupValueKind::Zone2PowerOnVolume, true),
    ] {
        for (value, is_settable) in [
            ("10", true),
            ("47", true),
            ("60", true),
            ("01", takes_the_quietest),
            ("09", takes_the_quietest),
            ("00", false),
            ("9", false),
            ("61", false),
            ("75", false),
            ("047", false),
            ("+47", false),
            ("4 7", false),
        ] {
            let line = encode(&set(kind, value), Some(&capabilities(2)));
            assert_eq!(line.is_ok(), is_settable, "{kind:?} {value:?}: {line:?}");
        }
    }
}

/// The X3600H has another spelling (`SSALS`), for which a set was never tried.
#[test]
fn the_lip_sync_is_settable_only_on_a_receiver_known_to_use_its_spelling() {
    let kind = SetupValueKind::AutoLipSync;
    for (receiver, is_settable) in [
        (Some(capabilities(2)), true),
        (Some(x3600h()), false),
        (None, false),
    ] {
        let receiver = receiver.as_ref();
        let tokens = settable_setup_tokens(kind, receiver);
        assert_eq!(!tokens.is_empty(), is_settable, "{receiver:?}");
        assert_eq!(is_settable_setup_value(kind, "ON", receiver), is_settable);
        assert_eq!(encode(&set(kind, "ON"), receiver).is_ok(), is_settable);
    }
    let language = set(SetupValueKind::MenuLanguage, "ENG");
    for receiver in [Some(x3600h()), None] {
        let line = encode(&language, receiver.as_ref());
        assert_eq!(line.as_deref(), Ok("SSLAN ENG"));
    }
}

/// The X3600H tells its limit with three digits (`080`), a form that was never tried as a set.
#[test]
fn the_main_volume_limit_is_settable_only_on_a_receiver_known_to_use_two_digits() {
    let kind = SetupValueKind::VolumeLimit;
    for (receiver, is_settable) in [
        (Some(capabilities(2)), true),
        (Some(x3600h()), false),
        (None, false),
    ] {
        let receiver = receiver.as_ref();
        let tokens = settable_setup_tokens(kind, receiver);
        assert_eq!(!tokens.is_empty(), is_settable, "{receiver:?}");
        for value in ["70", "OFF"] {
            let line = encode(&set(kind, value), receiver);
            assert_eq!(line.is_ok(), is_settable, "{receiver:?}: {line:?}");
        }
    }
}

#[test]
fn a_one_zone_model_takes_no_zone_2_setup_value() {
    use SetupValueKind as Kind;
    for (kind, value) in [
        (Kind::Zone2VolumeLimit, "070"),
        (Kind::Zone2PowerOnVolume, "40"),
        (Kind::Zone2MuteLevel, "MUT"),
        (Kind::Zone2VolumeLevel, "VAR"),
        (Kind::AllZoneStereo, "ON"),
        (Kind::AllZoneStereo, "OFF"),
    ] {
        assert!(encode(&set(kind, value), Some(&capabilities(1))).is_err());
    }
    let main = set(Kind::MuteLevel, "MUT");
    assert!(encode(&main, Some(&capabilities(1))).is_ok());
}

#[test]
fn only_the_echo_of_the_same_setup_value_confirms_it() {
    let rule = set(SetupValueKind::PowerOnVolume, "40").confirmation();
    assert!(rule.is_confirmed_by(&parsed("SSVCTZMAPON 40")));
    assert!(!rule.is_confirmed_by(&parsed("SSVCTZMAPON LAS")));
    assert!(!rule.is_confirmed_by(&parsed("SSVCTZ2SPON 40")));
}

#[test]
fn an_unknown_lip_sync_is_read_in_the_spelling_it_is_set_in() {
    let lip_sync = set(SetupValueKind::AutoLipSync, "ON");
    assert_eq!(
        unread_value_query(&ReceiverState::default(), &lip_sync),
        Some(QueryTarget::SetupValues(SetupQuery::AutoLipSync))
    );
    let known = state_after(&["OPALSSET OFF"]);
    assert_eq!(unread_value_query(&known, &lip_sync), None);
}

/// What an X3800H sent when All Zone Stereo was started and stopped at the receiver (2026-12-19),
/// with zone 2 off on SAT/CBL before.
const ALL_ZONE_STEREO_LINES: &str = include_str!("fixtures/telnet/x3800h_all_zone_stereo.txt");
const FIRST_LINE_OF_THE_STOP: &str = "Z2OFF";

#[test]
fn all_zone_stereo_started_and_stopped_at_the_receiver_is_followed() {
    let before = state_after(&["SIMPLAY", "MSSTEREO", "Z2SAT/CBL", "Z2OFF", "MNZST OFF"]);
    let lines: Vec<&str> = ALL_ZONE_STEREO_LINES.lines().collect();
    let stop = lines
        .iter()
        .position(|line| *line == FIRST_LINE_OF_THE_STOP)
        .expect("the stop");
    let mut state = before.clone();
    for line in &lines[..stop] {
        state.apply(parsed(line));
    }
    assert_eq!(value(&state, SetupValueKind::AllZoneStereo), Some("ON"));
    assert_eq!(
        state.audio.sound_mode,
        Some(SoundMode::from_token("ALL ZONE STEREO"))
    );
    assert_eq!(state.zone2.power, Some(true));
    assert_eq!(
        state.zone2.source,
        Some(Source::Known(KnownSource::MediaPlayer))
    );

    for line in &lines[stop..] {
        state.apply(parsed(line));
    }
    assert_eq!(state, before);
}

#[test]
fn a_line_names_the_query_of_its_receiver_generation() {
    for (line, query) in [
        ("OPALSSET ON", Some(SetupQuery::AutoLipSync)),
        ("SSALSSET OFF", Some(SetupQuery::AutoLipSyncX3600h)),
        ("SSHOS END", Some(SetupQuery::HdmiControl)),
        ("MV50", None),
    ] {
        assert_eq!(SetupQuery::answered_by(line.as_bytes()), query, "{line}");
    }
}
