use denon_protocol::{
    AuroMaticMode, AuroMaticPreset, Availability, Changed, ImaxAudio, ImaxMode,
    ImaxSubwooferOutput, Intensity, MAXIMUM_APP_COMMANDS_PER_REQUEST, QueryTarget, ReceiverState,
    SETTABLE_SOUND_DETAILS, SOUND_DETAIL_AVAILABILITY, SoundDetail, SoundDetailKind, StateChange,
    parse_app_command_response, parse_line, parse_sound_detail_availability,
    sound_detail_availability_requests,
};

fn detail(line: &str) -> Option<SoundDetail> {
    match parse_line(line.as_bytes()) {
        StateChange::SoundDetail(detail) => Some(detail),
        _ => None,
    }
}

/// The answers of the X3800H to every detail query (read probe 2026-10-24), plus sheet values
/// the probe did not show.
#[test]
fn parses_every_probe_line() {
    for (line, expected) in [
        ("PSDEH OFF", SoundDetail::DialogueEnhancer(Intensity::Off)),
        ("PSDEH HIGH", SoundDetail::DialogueEnhancer(Intensity::High)),
        ("PSDELAY 000", SoundDetail::AudioDelay(0)),
        ("PSDEL 000", SoundDetail::DelayTime(0)),
        ("PSBSC 00", SoundDetail::BassSync(0)),
        ("PSGEQ OFF", SoundDetail::GraphicEq(false)),
        ("PSHEQ OFF", SoundDetail::HeadphoneEq(false)),
        ("PSRSTR OFF", SoundDetail::Restorer(Intensity::Off)),
        ("PSRSTR HI", SoundDetail::Restorer(Intensity::High)),
        ("PSRSTR MED", SoundDetail::Restorer(Intensity::Medium)),
        ("PSLFC OFF", SoundDetail::AudysseyLfc(false)),
        ("PSCNTAMT 04", SoundDetail::ContainmentAmount(4)),
        ("PSCES OFF", SoundDetail::CenterSpread(false)),
        ("PSSPV ON", SoundDetail::SpeakerVirtualizer(true)),
        ("PSNEURAL ON", SoundDetail::NeuralX(true)),
        ("PSDIC 00", SoundDetail::DialogControl(0)),
        ("PSIMAX AUTO", SoundDetail::Imax(ImaxMode::Auto)),
        ("PSIMAXAUD AUTO", SoundDetail::ImaxAudio(ImaxAudio::Auto)),
        ("PSIMAXHPF 080", SoundDetail::ImaxHighPass(80)),
        ("PSIMAXLPF 120", SoundDetail::ImaxLowPass(120)),
        (
            "PSIMAXSWO LFE",
            SoundDetail::ImaxSubwooferOutput(ImaxSubwooferOutput::Lfe),
        ),
        (
            "PSIMAXSWO L+M",
            SoundDetail::ImaxSubwooferOutput(ImaxSubwooferOutput::LfeAndMain),
        ),
        ("PSEFF 00", SoundDetail::EffectLevel(0)),
        (
            "PSAUROPR MED",
            SoundDetail::AuroMaticPreset(AuroMaticPreset::Medium),
        ),
        (
            "PSAUROPR SPE",
            SoundDetail::AuroMaticPreset(AuroMaticPreset::Speech),
        ),
        ("PSAUROST 12", SoundDetail::AuroMaticStrength(12)),
        (
            "PSAUROMODE EXP",
            SoundDetail::AuroMaticMode(AuroMaticMode::Expansion),
        ),
        (
            "PSAUROMODE DRCT",
            SoundDetail::AuroMaticMode(AuroMaticMode::Direct),
        ),
    ] {
        assert_eq!(detail(line), Some(expected), "{line}");
    }
}

#[test]
fn rejects_values_outside_the_sheet() {
    for line in [
        "PSDEH XYZ",
        "PSDELAY 501",
        "PSBSC 17",
        "PSCNTAMT 08",
        "PSDIC 07",
        "PSIMAXHPF 70",
        "PSIMAXLPF OFF",
        "PSEFF 16",
        "PSDEL 301",
        "PSAUROST 00",
        "PSAUROST 17",
        "PSBSC 1",
    ] {
        let parsed = parse_line(line.as_bytes());
        assert!(
            matches!(parsed, StateChange::Unrecognised(_)),
            "{line}: {parsed:?}"
        );
    }
}

#[test]
fn every_kind_has_a_query_whose_answer_is_that_kind() {
    let answers = [
        "PSDEH OFF",
        "PSDELAY 000",
        "PSBSC 00",
        "PSGEQ OFF",
        "PSHEQ OFF",
        "PSRSTR OFF",
        "PSDRC OFF",
        "PSLOM ON",
        "PSCINEMA EQ.OFF",
        "PSLFC OFF",
        "PSCNTAMT 04",
        "PSCES OFF",
        "PSSPV ON",
        "PSNEURAL ON",
        "PSDIC 00",
        "PSIMAX AUTO",
        "PSIMAXAUD AUTO",
        "PSIMAXHPF 080",
        "PSIMAXLPF 120",
        "PSIMAXSWO LFE",
        "PSEFF 00",
        "PSDEL 000",
        "PSAUROPR MED",
        "PSAUROST 12",
        "PSAUROMODE EXP",
    ];
    assert_eq!(SoundDetailKind::ALL.len(), answers.len());
    for (kind, answer) in SoundDetailKind::ALL.into_iter().zip(answers) {
        assert_eq!(QueryTarget::SoundDetail(kind).telnet(), kind.query());
        assert!(answer.starts_with(kind.prefix()), "{kind:?}");
        assert_eq!(
            kind.query(),
            format!("{} ?", kind.prefix().trim_end()),
            "{kind:?}"
        );
        assert_eq!(detail(answer).map(|parsed| parsed.kind()), Some(kind));
    }
}

/// `PSSURLEV` answers on the X3800H but is not in the sheet, so its meaning is unknown.
#[test]
fn surround_level_stays_ignored() {
    assert!(matches!(
        parse_line(b"PSSURLEV HEV"),
        StateChange::Ignored { .. }
    ));
}

#[test]
fn longer_prefixes_win() {
    assert_eq!(detail("PSDELAY 010"), Some(SoundDetail::AudioDelay(10)));
    assert_eq!(detail("PSDEL 010"), Some(SoundDetail::DelayTime(10)));
    assert_eq!(
        detail("PSIMAXAUD MANUAL"),
        Some(SoundDetail::ImaxAudio(ImaxAudio::Manual))
    );
}

const AVAILABILITY_FIXTURE: &str = include_str!("fixtures/http/appcommand0300_sound_details.xml");

fn availability_of(xml: &str) -> std::collections::BTreeMap<SoundDetailKind, Availability> {
    let elements = parse_app_command_response(xml).expect("response");
    parse_sound_detail_availability(&elements)
}

#[test]
fn state_keeps_the_latest_value_per_kind() {
    let mut state = ReceiverState::default();
    let low = SoundDetail::DialogueEnhancer(Intensity::Low);
    let high = SoundDetail::DialogueEnhancer(Intensity::High);
    assert_eq!(
        state.apply(StateChange::SoundDetail(low)),
        Some(Changed::SoundDetail(low))
    );
    assert_eq!(
        state.apply(StateChange::SoundDetail(high)),
        Some(Changed::SoundDetail(high))
    );
    assert_eq!(state.apply(StateChange::SoundDetail(high)), None);
    assert_eq!(state.audio.sound_details.len(), 1);
    assert_eq!(
        state
            .audio
            .sound_details
            .get(&SoundDetailKind::DialogueEnhancer),
        Some(&high)
    );
}

/// Multi Ch In with Dirac on (read probe 2026-10-24).
#[test]
fn availability_from_the_probe_response() {
    let availability = availability_of(AVAILABILITY_FIXTURE);
    for (kind, expected) in [
        (SoundDetailKind::AudioDelay, Availability::Available),
        (SoundDetailKind::BassSync, Availability::Available),
        (
            SoundDetailKind::DialogueEnhancer,
            Availability::NotAvailable,
        ),
        (SoundDetailKind::Restorer, Availability::NotAdjustable),
        (SoundDetailKind::GraphicEq, Availability::NotAvailable),
        (
            SoundDetailKind::ContainmentAmount,
            Availability::NotAvailable,
        ),
    ] {
        assert_eq!(availability.get(&kind), Some(&expected), "{kind:?}");
    }
    for kind in [
        SoundDetailKind::HeadphoneEq,
        SoundDetailKind::SpeakerVirtualizer,
        SoundDetailKind::AuroMaticMode,
        SoundDetailKind::CenterSpread,
    ] {
        assert_eq!(
            availability.get(&kind),
            None,
            "{kind:?} has no 0300 parameter"
        );
    }
}

/// The manual allows Center Spread only in Dolby Surround, and the write probe of 2026-10-27 saw
/// it echoed there although AppCommand0300 reported `cspread` with `control="0"`.
#[test]
fn center_spread_follows_the_dolby_surround_mode() {
    let mut state = ReceiverState::default();
    state.apply(parse_line(b"MSDOLBY AUDIO-DSUR"));
    state.set_sound_detail_availability(availability_of(AVAILABILITY_FIXTURE));
    let center_spread = |state: &ReceiverState| {
        state
            .audio
            .sound_detail_availability
            .get(&SoundDetailKind::CenterSpread)
            .copied()
    };
    assert_eq!(center_spread(&state), Some(Availability::Available));
    state.apply(parse_line(b"MSSTEREO"));
    assert_eq!(center_spread(&state), Some(Availability::NotAvailable));
    state.apply(parse_line(b"MSDOLBY AUDIO-DSUR"));
    assert_eq!(center_spread(&state), Some(Availability::Available));
}

#[test]
fn availability_state_reports_a_change_only_when_it_differs() {
    let mut state = ReceiverState::default();
    let availability = availability_of(AVAILABILITY_FIXTURE);
    assert_eq!(
        state.set_sound_detail_availability(availability.clone()),
        Some(Changed::SoundDetailAvailability(availability.clone()))
    );
    assert_eq!(state.set_sound_detail_availability(availability), None);
}

#[test]
fn requests_list_every_command_once_on_its_own_lines() {
    let bodies = sound_detail_availability_requests();
    for body in &bodies {
        assert!(body.matches("<cmd ").count() <= MAXIMUM_APP_COMMANDS_PER_REQUEST);
    }
    let body = bodies.concat();
    for command in [
        "GetDialogEnhancer",
        "GetAudioDelay",
        "GetRestorerMode",
        "GetBassSync",
        "GetEQSetting",
        "GetSurroundParameter",
        "GetAudyssey",
    ] {
        assert_eq!(
            body.matches(&format!("<name>{command}</name>")).count(),
            1,
            "{command}"
        );
    }
    for (_, parameter, _) in SOUND_DETAIL_AVAILABILITY {
        assert!(
            body.contains(&format!("<param name=\"{parameter}\"/>")),
            "{parameter}"
        );
    }
    assert!(
        body.lines()
            .filter(|line| line.contains("<cmd"))
            .all(|line| line.trim_start().starts_with("<cmd"))
    );
}

#[test]
fn unknown_control_value_is_left_out() {
    let xml = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<name>GetAudioDelay</name>\n<list>\n<param name=\"audiodelay\" control=\"7\">0</param>\n</list>\n</cmd>\n</rx>\n";
    assert_eq!(availability_of(xml).get(&SoundDetailKind::AudioDelay), None);
}

/// Dolby TrueHD on the X3800H (write probe 2026-12-21): every value was echoed and read back.
#[test]
fn surround_parameters_can_be_set() {
    for (line, name) in [
        ("PSDRC OFF", "dynamic_compression"),
        ("PSDRC AUTO", "dynamic_compression"),
        ("PSDRC LOW", "dynamic_compression"),
        ("PSDRC MID", "dynamic_compression"),
        ("PSDRC HI", "dynamic_compression"),
        ("PSCINEMA EQ.ON", "cinema_eq"),
        ("PSCINEMA EQ.OFF", "cinema_eq"),
        ("PSLOM ON", "loudness_management"),
        ("PSLOM OFF", "loudness_management"),
    ] {
        let Some(parsed) = detail(line) else {
            panic!("{line} is no sound detail");
        };
        assert_eq!(parsed.kind().slug(), name, "{line}");
        assert!(SETTABLE_SOUND_DETAILS.contains(&parsed.kind()), "{line}");
        assert_eq!(parsed.to_telnet(), line);
    }
}

/// The same three with PCM multichannel (`control="0"` for two of them) and with Dolby TrueHD.
#[test]
fn surround_parameter_availability_follows_the_signal() {
    let dolby = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<name>GetSurroundParameter</name>\n<list>\n<param name=\"cinemaeq\" control=\"2\">0</param>\n<param name=\"loudness\" control=\"2\">1</param>\n<param name=\"dyncomp\" control=\"2\">0</param>\n</list>\n</cmd>\n</rx>\n";
    let named = |xml: &str| -> Vec<(&'static str, Availability)> {
        availability_of(xml)
            .into_iter()
            .map(|(kind, availability)| (kind.slug(), availability))
            .collect()
    };
    let pcm = named(AVAILABILITY_FIXTURE);
    let bitstream = named(dolby);
    for (name, with_pcm) in [
        ("cinema_eq", Availability::Available),
        ("loudness_management", Availability::NotAvailable),
        ("dynamic_compression", Availability::NotAvailable),
    ] {
        assert!(pcm.contains(&(name, with_pcm)), "{name}: {pcm:?}");
        assert!(
            bitstream.contains(&(name, Availability::Available)),
            "{name}: {bitstream:?}"
        );
    }
}
