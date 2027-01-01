//! The graphic EQ's curves (X3800H, 2026-12-24).

use std::collections::BTreeSet;

use denon_protocol::{
    Capabilities, Changed, Command, CrossoverGroup, EQUALIZER_BAND_HERTZ, EQUALIZER_STEP_TENTHS,
    EQUALIZER_TENTHS, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, EqualizerTargets,
    KnownChannel, ProtocolError, QueryTarget, ReceiverState, SETTABLE_SETUP_VALUES, SetupQuery,
    SetupValue, SetupValueKind, SpeakerCurves, SpeakerMap, StateChange, encode, equalizer_targets,
    is_settable_setup_value, offers_hdmi_diagnostics, parse_line, parse_speaker_map,
    settable_setup_tokens, takes_equalizer_curves, takes_trigger_sets, unread_value_query,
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
    for other in [None, Some(model("AVC-TEST"))] {
        assert!(!takes_equalizer_curves(other.as_ref()));
        let refused = encode(&command, other.as_ref());
        assert!(
            matches!(refused, Err(ProtocolError::Unsupported { .. })),
            "{refused:?}"
        );
    }
}

/// Set there on 2027-01-01. Which speakers its own menu sets a curve for was not, and neither was
/// what else only the X3800H is offered.
#[test]
fn the_x3600h_takes_curves_and_nothing_else_of_the_x3800h() {
    let older = model("AVR-X3600H");
    for receiver in [&older, &x3800h()] {
        assert!(takes_equalizer_curves(Some(receiver)));
        for target in [EqualizerTarget::All, FRONT, FRONT_LEFT] {
            let line = encode(&set(target, RAISED_TENTHS), Some(receiver));
            assert!(line.is_ok(), "{target:?}: {line:?}");
        }
    }
    assert!(!takes_trigger_sets(Some(&older)));
    assert!(!offers_hdmi_diagnostics(Some(&older)));
    let speakers = SetupValueKind::EqualizerSpeakers;
    for kind in [speakers, SetupValueKind::VideoSelect] {
        for value in ["ALL", "LRS", "EAC", "OFF", "MPLAY"] {
            assert!(!is_settable_setup_value(kind, value, Some(&older)));
        }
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
    let mut state = state_with_each(&[("FL", FLAT), ("CEN", FLAT)]);
    let echo = format!("SSAEQEACFL {RAISED}");
    let changed = apply(&mut state, &[&echo]);
    assert!(
        matches!(
            changed.as_slice(),
            [Changed::SetupValue(SetupValueKind::EqualizerCurvesOfEach, SetupValue::List(entries))]
                if entries.len() == 2 && entries[0].name == "FL" && entries[0].value == RAISED
        ),
        "{changed:?}"
    );
    let curve = |channel| state.equalizer_curve(channel);
    assert_eq!(curve(KnownChannel::FrontLeft), Some(RAISED_TENTHS));
    assert_eq!(curve(KnownChannel::Center), Some([0; 9]));
    assert!(apply(&mut state, &[&echo, "SSAEQEACEND"]).is_empty());
}

#[test]
fn a_curve_missing_in_the_published_list_joins_it() {
    let mut state = state_with_each(&[("FL", FLAT)]);
    assert_eq!(state.equalizer_curve(KnownChannel::SurroundLeft), None);
    let line = format!("SSAEQEACSL {RAISED}");
    assert_eq!(apply(&mut state, &[&line]).len(), 1);
    let curve = |channel| state.equalizer_curve(channel);
    assert_eq!(curve(KnownChannel::SurroundLeft), Some(RAISED_TENTHS));
    assert_eq!(curve(KnownChannel::FrontLeft), Some([0; 9]));
}

#[test]
fn a_curve_waits_for_the_end_of_a_list_never_published() {
    let mut state = ReceiverState::default();
    let line = format!("SSAEQEACFL {RAISED}");
    assert!(apply(&mut state, &[&line]).is_empty());
    assert_eq!(state.equalizer_curve(KnownChannel::FrontLeft), None);
    assert_eq!(apply(&mut state, &["SSAEQEACEND"]).len(), 1);
    let told = state.equalizer_curve(KnownChannel::FrontLeft);
    assert_eq!(told, Some(RAISED_TENTHS));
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
        let state = state_with_each(&[("FL", told)]);
        let front_left = state.equalizer_curve(KnownChannel::FrontLeft);
        assert_eq!(front_left, None, "{told}");
    }
}

/// Every way to address a speaker sets its own curve, which only this list tells.
#[test]
fn a_speaker_whose_curve_was_never_told_is_read_before_it_is_set() {
    let wanted = |state: &ReceiverState, target| unread_value_query(state, &set(target, [0; 9]));
    let read = QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach);
    let pairs_only = state_with_left_right_list();
    let front_left_only = state_with_each(&[("FL", FLAT)]);
    for target in [EqualizerTarget::All, FRONT, FRONT_LEFT] {
        assert_eq!(wanted(&pairs_only, target), Some(read), "{target:?}");
        assert_eq!(wanted(&front_left_only, target), None, "{target:?}");
    }
    assert_eq!(wanted(&front_left_only, CENTER), Some(read));
}

/// The curves of single speakers as the receiver told them.
fn state_with_each(curves: &[(&str, &str)]) -> ReceiverState {
    let mut lines: Vec<String> = curves
        .iter()
        .map(|(name, curve)| format!("SSAEQEAC{name} {curve}"))
        .collect();
    lines.push("SSAEQEACEND".to_owned());
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    state_after(&lines)
}

/// The told curves of `target` by their value at 1 kHz.
fn told(state: &ReceiverState, target: EqualizerTarget) -> Vec<(KnownChannel, i16)> {
    let curves = state.speaker_curves(target);
    let curves = curves.into_iter().flat_map(|told| told.curves);
    curves.map(|(channel, bands)| (channel, bands[4])).collect()
}

#[test]
fn a_target_covers_the_speakers_with_a_curve() {
    use KnownChannel as Speaker;
    let of_group = |group| EqualizerTarget::Group(group).channels();
    assert_eq!(FRONT.channels(), [Speaker::FrontLeft, Speaker::FrontRight]);
    assert_eq!(
        of_group(CrossoverGroup::SurroundBack),
        [Speaker::SurroundBackLeft, Speaker::SurroundBackRight],
        "a single one has no curve of its own"
    );
    assert_eq!(FRONT_LEFT.channels(), [Speaker::FrontLeft]);
    let all = EqualizerTarget::All.channels();
    assert_eq!(all.len(), 27, "as many as the receiver lists");
    assert_eq!(all[0], Speaker::FrontLeft, "whose curve it tells for all");
}

/// Such a line may answer a query and then tells the curve of one speaker only.
#[test]
fn a_line_for_a_pair_or_all_changes_no_speakers_curve() {
    let mut state = state_with_each(&[("FL", FLAT), ("FR", FLAT)]);
    apply(
        &mut state,
        &[
            &format!("SSAEQALLALL {RAISED}"),
            &format!("SSAEQLRSFRO {RAISED}"),
            "SSAEQLRSEND",
        ],
    );
    let flat = [(KnownChannel::FrontLeft, 0), (KnownChannel::FrontRight, 0)];
    assert_eq!(told(&state, FRONT), flat);
    assert_eq!(told(&state, EqualizerTarget::All), flat);
}

#[test]
fn a_set_taken_reaches_the_told_speakers_it_covers_at_once() {
    let taken = |target| EqualizerCurve {
        target,
        tenths: RAISED_TENTHS,
    };
    let each = [("CEN", FLAT), ("FR", FLAT), ("FL", FLAT)];
    let [left, right, center] = [
        KnownChannel::FrontLeft,
        KnownChannel::FrontRight,
        KnownChannel::Center,
    ];
    for (target, expected) in [
        (FRONT, [(left, 10), (right, 10), (center, 0)]),
        (
            EqualizerTarget::All,
            [(left, 10), (right, 10), (center, 10)],
        ),
        (FRONT_LEFT, [(left, 10), (right, 0), (center, 0)]),
    ] {
        let mut state = state_with_each(&each);
        let changed = state.take_equalizer_curve(&taken(target));
        let is_the_list = matches!(
            &changed,
            Some(Changed::SetupValue(SetupValueKind::EqualizerCurvesOfEach, SetupValue::List(told)))
                if told.len() == each.len()
        );
        assert!(is_the_list, "{changed:?}");
        assert_eq!(told(&state, EqualizerTarget::All), expected, "{target:?}");
        assert_eq!(state.take_equalizer_curve(&taken(target)), None, "again");
    }
    let mut never_told = state_with_left_right_list();
    assert_eq!(never_told.take_equalizer_curve(&taken(FRONT)), None);
    assert_eq!(never_told.speaker_curves(FRONT), None);
}

/// One curve each, named by its value at 1 kHz.
fn curves(target: EqualizerTarget, wanted: &[(KnownChannel, i16)]) -> SpeakerCurves {
    let bands = |tenths| [0, 0, 0, 0, tenths, 0, 0, 0, 0];
    let of_each = wanted.iter().map(|(channel, at)| (*channel, bands(*at)));
    SpeakerCurves {
        target,
        curves: of_each.collect(),
    }
}

#[test]
fn different_curves_are_brought_back_with_few_sets() {
    use KnownChannel::{Center, FrontLeft, FrontRight, SurroundLeft};
    let all = EqualizerTarget::All;
    let single = EqualizerTarget::Channel;
    type Speakers = &'static [(KnownChannel, i16)];
    type Sets<'a> = &'a [(EqualizerTarget, i16)];
    type Case<'a> = (&'a str, EqualizerTarget, Speakers, Speakers, Sets<'a>);
    let cases: [Case<'_>; 7] = [
        (
            "one curve for all",
            all,
            &[(FrontLeft, 5), (FrontRight, 5), (Center, 10)],
            &[(FrontLeft, 0), (FrontRight, 0), (Center, 0)],
            &[(all, 0)],
        ),
        (
            "most speakers first, the others after",
            all,
            &[(FrontLeft, 5), (FrontRight, 5), (Center, 5)],
            &[(FrontLeft, 10), (FrontRight, 0), (Center, 0)],
            &[(all, 0), (single(FrontLeft), 10)],
        ),
        (
            "most have theirs already",
            all,
            &[(FrontLeft, 0), (FrontRight, 0), (Center, 0)],
            &[(FrontLeft, 10), (FrontRight, 0), (Center, 0)],
            &[(single(FrontLeft), 10)],
        ),
        (
            "as many each: the first speaker's",
            all,
            &[
                (FrontLeft, 5),
                (FrontRight, 5),
                (Center, 5),
                (SurroundLeft, 5),
            ],
            &[
                (FrontLeft, 10),
                (FrontRight, 0),
                (Center, 10),
                (SurroundLeft, 0),
            ],
            &[
                (all, 10),
                (single(FrontRight), 0),
                (single(SurroundLeft), 0),
            ],
        ),
        (
            "a pair, each speaker by itself",
            FRONT,
            &[(FrontLeft, 0), (FrontRight, 0)],
            &[(FrontLeft, 10), (FrontRight, 5)],
            &[(single(FrontLeft), 10), (single(FrontRight), 5)],
        ),
        (
            "a pair of which one is right",
            FRONT,
            &[(FrontLeft, 0), (FrontRight, 0)],
            &[(FrontLeft, 10), (FrontRight, 0)],
            &[(single(FrontLeft), 10)],
        ),
        (
            "a speaker not told now",
            FRONT,
            &[(FrontLeft, 10)],
            &[(FrontLeft, 10), (FrontRight, 0)],
            &[(single(FrontRight), 0)],
        ),
    ];
    for (case, target, now, wanted, expected) in cases {
        let mut state = state_with_each(&[("FL", FLAT)]);
        let token = |channel: KnownChannel| match channel {
            Center => "CEN",
            other => other.token(),
        };
        let lines: Vec<String> = now
            .iter()
            .map(|(channel, at)| {
                let value = FLAT.replacen(
                    "500:500:500:500:500",
                    &format!("500:500:500:500:{}", 500 + at),
                    1,
                );
                format!("SSAEQEAC{} {value}", token(*channel))
            })
            .collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        apply(&mut state, &lines);
        let sets = curves(target, wanted).sets_from(&state);
        let sets: Vec<(EqualizerTarget, i16)> = sets
            .into_iter()
            .map(|set| (set.target, set.tenths[4]))
            .collect();
        assert_eq!(sets, expected, "{case}");
    }
}

/// Compared are only the speakers told back then; one missing now is unknown.
#[test]
fn curves_hold_others_when_each_of_their_speakers_has_its_curve() {
    use KnownChannel::{Center, FrontLeft, FrontRight};
    let now = curves(
        EqualizerTarget::All,
        &[(FrontLeft, 10), (FrontRight, 0), (Center, 0)],
    );
    let holds = |wanted: &[(KnownChannel, i16)]| now.holds(&curves(EqualizerTarget::All, wanted));
    assert!(holds(&[(FrontLeft, 10), (Center, 0)]));
    assert!(!holds(&[(FrontLeft, 10), (Center, 5)]));
    assert!(!holds(&[(FrontLeft, 10), (KnownChannel::SurroundLeft, 0)]));
    assert_eq!(now.common(), None);
    let raised = now.with_all(RAISED_TENTHS);
    assert_eq!(raised.common(), Some(RAISED_TENTHS));
    assert_eq!(raised.curves.len(), 3);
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
