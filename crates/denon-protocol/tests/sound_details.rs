use denon_protocol::{
    AuroMaticMode, AuroMaticPreset, ImaxAudio, ImaxMode, ImaxSubwooferOutput, Intensity,
    QueryTarget, SoundDetail, SoundDetailKind, StateChange, parse_line,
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
        "PSCNTAMT 00",
        "PSCNTAMT 08",
        "PSDIC 07",
        "PSIMAXHPF 070",
        "PSIMAXLPF 060",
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
        let prefix = answer.split(' ').next().unwrap_or_default();
        assert_eq!(kind.query(), format!("{prefix} ?"), "{kind:?}");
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
