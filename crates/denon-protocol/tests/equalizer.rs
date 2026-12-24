//! The graphic EQ's curves (X3800H, 2026-12-24).

use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, Changed, Command, CrossoverGroup, EQUALIZER_BAND_HERTZ, EQUALIZER_STEP_TENTHS,
    EQUALIZER_TENTHS, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, EqualizerTargets,
    KnownChannel, ProtocolError, QueryTarget, ReceiverState, SETTABLE_SETUP_VALUES, SetupQuery,
    SetupValue, SetupValueKind, SpeakerMap, StateChange, encode, equalizer_targets,
    is_settable_setup_value, parse_line, parse_speaker_map, settable_setup_tokens,
    unread_value_query,
};

const FLAT: &str = "500:500:500:500:500:500:500:500:500";
const RAISED: &str = "500:500:500:500:510:500:500:500:500";
const RAISED_TENTHS: [i16; 9] = [0, 0, 0, 0, 10, 0, 0, 0, 0];
const FRONT: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Front);
const CENTER: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Center);
const FRONT_LEFT: EqualizerTarget = EqualizerTarget::Channel(KnownChannel::FrontLeft);

fn model(name: &str) -> Capabilities {
    Capabilities {
        model: name.to_owned(),
        mac: None,
        zones: 2,
        has_dirac: true,
        has_audyssey: false,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

fn x3800h() -> Capabilities {
    model("AVC-X3800H")
}

fn set(target: EqualizerTarget, tenths: [i16; 9]) -> Command {
    Command::SetEqualizerCurve(EqualizerCurve { target, tenths })
}

fn parsed(line: &str) -> StateChange {
    parse_line(line.as_bytes())
}

fn apply(state: &mut ReceiverState, lines: &[&str]) -> Vec<Changed> {
    lines
        .iter()
        .filter_map(|line| state.apply(parsed(line)))
        .collect()
}

fn state_after(lines: &[&str]) -> ReceiverState {
    let mut state = ReceiverState::default();
    apply(&mut state, lines);
    state
}

fn tenths(state: &ReceiverState, target: EqualizerTarget) -> Option<[i16; 9]> {
    state.equalizer_curve(target).map(|curve| curve.tenths)
}

/// `flat FRO` and `flat CEN` with the end of the list.
fn left_right_list() -> [String; 3] {
    [
        format!("SSAEQLRSFRO {FLAT}"),
        format!("SSAEQLRSCEN {FLAT}"),
        "SSAEQLRSEND".to_owned(),
    ]
}

fn state_with_left_right_list() -> ReceiverState {
    state_after(&left_right_list().each_ref().map(String::as_str))
}

#[test]
fn a_curve_is_set_in_the_form_the_receiver_tells_it() {
    for (target, line) in [
        (EqualizerTarget::All, "SSAEQALLALL "),
        (FRONT, "SSAEQLRSFRO "),
        (CENTER, "SSAEQLRSCEN "),
        (
            EqualizerTarget::Group(CrossoverGroup::Surround),
            "SSAEQLRSSUR ",
        ),
        (FRONT_LEFT, "SSAEQEACFL "),
        (
            EqualizerTarget::Channel(KnownChannel::Center),
            "SSAEQEACCEN ",
        ),
    ] {
        let command = set(target, RAISED_TENTHS);
        let sent = encode(&command, Some(&x3800h())).expect("settable");
        assert_eq!(sent, format!("{line}{RAISED}"));
        let rule = command.confirmation();
        assert!(rule.is_confirmed_by(&parsed(&sent)));
        assert!(!rule.is_confirmed_by(&parsed(&format!("{line}{FLAT}"))));
        assert_eq!(command.query_after(), None, "the echo confirms it");
    }
    let lowest_and_highest = [-200, 60, -195, 55, 0, 5, -5, -200, 60];
    let sent = encode(
        &set(EqualizerTarget::All, lowest_and_highest),
        Some(&x3800h()),
    );
    assert_eq!(
        sent.as_deref(),
        Ok("SSAEQALLALL 300:560:305:555:500:505:495:300:560")
    );
}

#[test]
fn a_curve_is_refused_where_it_was_never_set() {
    let command = set(FRONT, RAISED_TENTHS);
    for other in [None, Some(model("AVR-X3600H")), Some(model("AVC-TEST"))] {
        let refused = encode(&command, other.as_ref());
        assert!(
            matches!(refused, Err(ProtocolError::Unsupported { .. })),
            "{refused:?}"
        );
    }
}

#[test]
fn a_value_outside_the_range_or_between_the_steps_is_refused() {
    assert_eq!(EQUALIZER_TENTHS, -200..=60);
    assert_eq!(EQUALIZER_STEP_TENTHS, 5);
    for outside in [-205, 65, i16::MIN, i16::MAX] {
        for band in 0..EQUALIZER_BAND_HERTZ.len() {
            let mut values = [0; 9];
            values[band] = outside;
            let refused = encode(&set(FRONT, values), Some(&x3800h()));
            assert!(
                matches!(refused, Err(ProtocolError::OutOfRange { .. })),
                "{outside}: {refused:?}"
            );
        }
    }
    for between in [-199, 1, 4, 59] {
        let refused = encode(
            &set(FRONT, [0, 0, 0, 0, 0, 0, 0, 0, between]),
            Some(&x3800h()),
        );
        assert!(refused.is_err(), "{between}");
    }
}

/// The recordings list no curve for these.
#[test]
fn a_speaker_without_a_curve_of_its_own_is_refused() {
    let refused: Vec<KnownChannel> = KnownChannel::ALL
        .iter()
        .copied()
        .filter(|channel| {
            let command = set(EqualizerTarget::Channel(*channel), [0; 9]);
            encode(&command, Some(&x3800h())).is_err()
        })
        .collect();
    assert_eq!(
        refused,
        [
            KnownChannel::Subwoofer,
            KnownChannel::Subwoofer2,
            KnownChannel::Subwoofer3,
            KnownChannel::Subwoofer4,
            KnownChannel::SurroundBack,
            KnownChannel::FrontWideLeft,
            KnownChannel::FrontWideRight,
        ]
    );
}

/// Both recorded lists, name by name: every curve told can be read and set, and no other.
#[test]
fn every_recorded_curve_belongs_to_one_target() {
    let groups = CrossoverGroup::ALL.map(EqualizerTarget::Group);
    let channels = KnownChannel::ALL
        .iter()
        .map(|channel| EqualizerTarget::Channel(*channel));
    let settable: BTreeSet<String> = groups
        .into_iter()
        .chain(channels)
        .chain([EqualizerTarget::All])
        .filter_map(|target| encode(&set(target, [0; 9]), Some(&x3800h())).ok())
        .collect();
    let recordings = [
        include_str!("fixtures/telnet/x3800h.txt"),
        include_str!("fixtures/telnet/x3800h_setup_values.txt"),
    ];
    let recorded: BTreeSet<String> = recordings
        .iter()
        .flat_map(|recording| recording.lines())
        .filter(|line| line.starts_with("SSAEQ") && line.ends_with(FLAT))
        .map(str::to_owned)
        .collect();
    assert_eq!(settable, recorded);
}

#[test]
fn a_published_curve_is_replaced_by_its_echo_at_once() {
    let mut state = state_with_left_right_list();
    let echo = format!("SSAEQLRSFRO {RAISED}");
    let changed = apply(&mut state, &[&echo]);
    assert!(
        matches!(
            changed.as_slice(),
            [Changed::SetupValue(SetupValueKind::EqualizerCurves, SetupValue::List(entries))]
                if entries.len() == 2 && entries[0].name == "FRO" && entries[0].value == RAISED
        ),
        "{changed:?}"
    );
    assert_eq!(tenths(&state, FRONT), Some(RAISED_TENTHS));
    assert_eq!(tenths(&state, CENTER), Some([0; 9]));
    assert!(apply(&mut state, &[&echo, "SSAEQLRSEND"]).is_empty());
}

#[test]
fn a_curve_missing_in_the_published_list_joins_it() {
    let mut state = state_with_left_right_list();
    let surround = EqualizerTarget::Group(CrossoverGroup::Surround);
    assert_eq!(tenths(&state, surround), None);
    let line = format!("SSAEQLRSSUR {RAISED}");
    assert_eq!(apply(&mut state, &[&line]).len(), 1);
    assert_eq!(tenths(&state, surround), Some(RAISED_TENTHS));
    assert_eq!(tenths(&state, FRONT), Some([0; 9]));
}

#[test]
fn a_curve_waits_for_the_end_of_a_list_never_published() {
    let mut state = ReceiverState::default();
    let line = format!("SSAEQEACFL {RAISED}");
    assert!(apply(&mut state, &[&line]).is_empty());
    assert_eq!(tenths(&state, FRONT_LEFT), None);
    assert_eq!(apply(&mut state, &["SSAEQEACEND"]).len(), 1);
    assert_eq!(tenths(&state, FRONT_LEFT), Some(RAISED_TENTHS));
}

#[test]
fn the_curve_of_all_speakers_needs_no_end() {
    let state = state_after(&[&format!("SSAEQALLALL {RAISED}")]);
    assert_eq!(tenths(&state, EqualizerTarget::All), Some(RAISED_TENTHS));
}

/// Each long list held one or two lines that had lost their beginning.
#[test]
fn a_garbled_line_changes_nothing() {
    for garbled in [
        "0:500:500:500:500:500:500:500",
        "0:500:500:500:500:500:500:500:500",
    ] {
        assert_eq!(
            parsed(garbled),
            StateChange::Unrecognised(garbled.to_owned())
        );
        let [front, center, end] = left_right_list();
        let state = state_after(&[&front, garbled, &center, &end, garbled]);
        assert_eq!(
            state.setup_values,
            state_with_left_right_list().setup_values
        );
    }
}

/// Nothing is guessed: a curve the receiver would not take counts as not told.
#[test]
fn a_curve_of_another_form_is_not_read() {
    for told in [
        "500:500:500:500:500:500:500:500",
        "500:500:500:500:500:500:500:500:500:500",
        "0:500:500:500:500:500:500:500:500",
        "500:500:500:500:+50:500:500:500:500",
        "500:500:500:500:561:500:500:500:500",
        "500:500:500:500:295:500:500:500:500",
        "500:500:500:500:501:500:500:500:500",
        "XYZ",
    ] {
        let state = state_after(&[&format!("SSAEQALLALL {told}")]);
        assert_eq!(tenths(&state, EqualizerTarget::All), None, "{told}");
    }
}

#[test]
fn a_curve_never_told_is_read_before_it_is_set() {
    let wanted = |target| unread_value_query(&state_with_left_right_list(), &set(target, [0; 9]));
    assert_eq!(wanted(FRONT), None);
    for (target, query) in [
        (
            EqualizerTarget::Group(CrossoverGroup::Surround),
            SetupQuery::EqualizerCurves,
        ),
        (FRONT_LEFT, SetupQuery::EqualizerCurvesOfEach),
        (EqualizerTarget::All, SetupQuery::EqualizerCurveOfAll),
    ] {
        assert_eq!(
            wanted(target),
            Some(QueryTarget::SetupValues(query)),
            "{target:?}"
        );
    }
}

#[test]
fn which_speakers_a_curve_is_for_is_set_on_the_tried_model() {
    let kind = SetupValueKind::EqualizerSpeakers;
    for speakers in EqualizerSpeakers::ALL {
        let value = speakers.token();
        let command = Command::SetSetupValue {
            kind,
            value: value.to_owned(),
        };
        let line = encode(&command, Some(&x3800h()));
        assert_eq!(line, Ok(format!("SSGEQSPS {value}")));
        for other in [None, Some(model("AVR-X3600H"))] {
            assert!(!is_settable_setup_value(kind, value, other.as_ref()));
            assert!(encode(&command, other.as_ref()).is_err());
        }
        assert_eq!(
            command.query_after(),
            Some(QueryTarget::SetupValues(SetupQuery::EqualizerSpeakers))
        );
        let state = state_after(&[&format!("SSGEQSPS {value}")]);
        assert_eq!(state.equalizer_speakers(), Some(speakers));
    }
    assert!(!is_settable_setup_value(kind, "ON", Some(&x3800h())));
    assert_eq!(
        state_after(&["SSGEQSPS XYZ"]).equalizer_speakers(),
        None,
        "not guessed"
    );
    let is_in_the_table = SETTABLE_SETUP_VALUES
        .iter()
        .any(|(settable, _)| *settable == kind);
    assert!(!is_in_the_table);
    assert!(settable_setup_tokens(kind, Some(&x3800h())).is_empty());
}

#[test]
fn a_target_belongs_to_the_setting_that_uses_it() {
    for (target, speakers, kind) in [
        (
            EqualizerTarget::All,
            EqualizerSpeakers::All,
            SetupValueKind::EqualizerCurveOfAll,
        ),
        (
            FRONT,
            EqualizerSpeakers::LeftRight,
            SetupValueKind::EqualizerCurves,
        ),
        (
            FRONT_LEFT,
            EqualizerSpeakers::Each,
            SetupValueKind::EqualizerCurvesOfEach,
        ),
    ] {
        assert_eq!(target.speakers(), speakers);
        assert_eq!(speakers.curves(), kind);
    }
}

/// An info page that lists `indices` on both grids.
fn map_of(indices: &[u8]) -> SpeakerMap {
    let listed: String = indices
        .iter()
        .map(|index| format!("<Speaker index=\"{index}\">2</Speaker>"))
        .collect();
    let page = format!(
        "<Audio><InputSignal><List>{listed}</List></InputSignal>\
         <ActiveSpeaker><List>{listed}</List></ActiveSpeaker></Audio>"
    );
    parse_speaker_map(&page).expect("decodes")
}

/// Alternatives share a cell, so each index is laid out alone.
fn every_grid_label() -> BTreeSet<&'static str> {
    (0..=u8::MAX)
        .flat_map(|index| {
            let map = map_of(&[index]);
            map.input_signal.into_iter().chain(map.active_speakers)
        })
        .map(|cell| cell.label)
        .collect()
}

#[test]
fn every_grid_label_has_its_curves_or_is_left_out() {
    use CrossoverGroup as Group;
    use KnownChannel as Speaker;
    let cases: [(&str, Option<Group>, Option<Speaker>); 33] = [
        ("FL", Some(Group::Front), Some(Speaker::FrontLeft)),
        ("FR", Some(Group::Front), Some(Speaker::FrontRight)),
        ("C", Some(Group::Center), Some(Speaker::Center)),
        ("SL", Some(Group::Surround), Some(Speaker::SurroundLeft)),
        ("SR", Some(Group::Surround), Some(Speaker::SurroundRight)),
        (
            "SBL",
            Some(Group::SurroundBack),
            Some(Speaker::SurroundBackLeft),
        ),
        (
            "SBR",
            Some(Group::SurroundBack),
            Some(Speaker::SurroundBackRight),
        ),
        ("SB", Some(Group::SurroundBack), None),
        (
            "FHL",
            Some(Group::FrontHeight),
            Some(Speaker::FrontHeightLeft),
        ),
        (
            "FHR",
            Some(Group::FrontHeight),
            Some(Speaker::FrontHeightRight),
        ),
        ("TFL", Some(Group::TopFront), Some(Speaker::TopFrontLeft)),
        ("TFR", Some(Group::TopFront), Some(Speaker::TopFrontRight)),
        ("TML", Some(Group::TopMiddle), Some(Speaker::TopMiddleLeft)),
        ("TMR", Some(Group::TopMiddle), Some(Speaker::TopMiddleRight)),
        (
            "FDL",
            Some(Group::FrontDolby),
            Some(Speaker::FrontDolbyLeft),
        ),
        (
            "FDR",
            Some(Group::FrontDolby),
            Some(Speaker::FrontDolbyRight),
        ),
        (
            "SDL",
            Some(Group::SurroundDolby),
            Some(Speaker::SurroundDolbyLeft),
        ),
        (
            "SDR",
            Some(Group::SurroundDolby),
            Some(Speaker::SurroundDolbyRight),
        ),
        ("TRL", Some(Group::TopRear), Some(Speaker::TopRearLeft)),
        ("TRR", Some(Group::TopRear), Some(Speaker::TopRearRight)),
        (
            "RHL",
            Some(Group::RearHeight),
            Some(Speaker::RearHeightLeft),
        ),
        (
            "RHR",
            Some(Group::RearHeight),
            Some(Speaker::RearHeightRight),
        ),
        ("BDL", Some(Group::BackDolby), Some(Speaker::BackDolbyLeft)),
        ("BDR", Some(Group::BackDolby), Some(Speaker::BackDolbyRight)),
        (
            "SHL",
            Some(Group::SurroundHeight),
            Some(Speaker::SurroundHeightLeft),
        ),
        (
            "SHR",
            Some(Group::SurroundHeight),
            Some(Speaker::SurroundHeightRight),
        ),
        ("TS", Some(Group::TopSurround), Some(Speaker::TopSurround)),
        ("CH", Some(Group::CenterHeight), Some(Speaker::CenterHeight)),
        ("FWL", None, None),
        ("FWR", None, None),
        ("SW", None, None),
        // Channels of the input signal, not speakers.
        ("LFE", None, None),
        ("EXT", None, None),
    ];
    for (label, group, channel) in cases {
        let expected = EqualizerTargets {
            group: group.map(EqualizerTarget::Group),
            channel: channel.map(EqualizerTarget::Channel),
        };
        assert_eq!(equalizer_targets(label), expected, "{label}");
        let targets = [expected.group, expected.channel];
        for target in targets.into_iter().flatten() {
            assert!(
                encode(&set(target, [0; 9]), Some(&x3800h())).is_ok(),
                "{label}"
            );
        }
    }
    let listed: BTreeSet<&str> = cases.iter().map(|(label, _, _)| *label).collect();
    assert_eq!(listed, every_grid_label());
}
