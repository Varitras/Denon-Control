use denon_protocol::{
    Channel, ChannelLevel, Command, CrossoverGroup, KnownChannel, QueryTarget, SpeakerSetupKind,
    SpeakerSetupLine, StateChange, parse_line,
};

fn setup_line(line: &str) -> Option<SpeakerSetupLine> {
    match parse_line(line.as_bytes()) {
        StateChange::SpeakerSetup(setup) => Some(setup),
        _ => None,
    }
}

fn known(channel: KnownChannel) -> Channel {
    Channel::Known(channel)
}

fn level(digits: &str) -> ChannelLevel {
    ChannelLevel::from_telnet(digits).unwrap()
}

/// The X3800H's answers (probes 2026-10-25).
#[test]
fn parses_every_probe_line() {
    let expected = [
        (
            "SSLEVFL 495",
            SpeakerSetupLine::Level {
                channel: known(KnownChannel::FrontLeft),
                level: level("495"),
            },
        ),
        (
            "SSLEVSW2 51",
            SpeakerSetupLine::Level {
                channel: known(KnownChannel::Subwoofer2),
                level: level("51"),
            },
        ),
        (
            "SSSDESL 0040",
            SpeakerSetupLine::Distance {
                channel: known(KnownChannel::SurroundLeft),
                raw: 40,
            },
        ),
        (
            "SSSDEC 0360",
            SpeakerSetupLine::Distance {
                channel: known(KnownChannel::Center),
                raw: 360,
            },
        ),
        (
            "SSCFRFRO 080",
            SpeakerSetupLine::Crossover {
                group: CrossoverGroup::Front,
                hertz: 80,
            },
        ),
        ("SSTTR OFF", SpeakerSetupLine::TactileTransducerOn(false)),
        ("SSTTRLEV 50", SpeakerSetupLine::TactileTransducerLevel(0)),
        ("SSTTRLEV 40", SpeakerSetupLine::TactileTransducerLevel(-10)),
        (
            "SSTTRLPF 080",
            SpeakerSetupLine::TactileTransducerLowPass(80),
        ),
        (
            "SSSPCSWM STD",
            SpeakerSetupLine::Configuration {
                name: "SWM".to_owned(),
                value: "STD".to_owned(),
            },
        ),
    ];
    for (line, setup) in expected {
        assert_eq!(setup_line(line), Some(setup), "{line}");
    }
    assert_eq!(level("495").decibels(), -0.5);
    assert_eq!(level("51").decibels(), 1.0);
}

#[test]
fn rejects_values_outside_the_sheet() {
    for line in [
        "SSLEVFL 375",
        "SSSDESL 41",
        "SSSDESL 00041",
        "SSCFRFRO 050",
        "SSCFRXXX 080",
        "SSTTRLEV 39",
        "SSTTRLEV 61",
        "SSTTRLPF 050",
    ] {
        assert_eq!(
            parse_line(line.as_bytes()),
            StateChange::Unrecognised(line.to_owned()),
            "{line}"
        );
    }
}

/// List end markers, the unexplained `SSSDESTP` and the `SSTTL` mirror of `SSLEV` are no values.
#[test]
fn list_markers_and_mirrors_stay_ignored() {
    for line in [
        "SSLEV END",
        "SSCFR END",
        "SSTTR END",
        "SSSDE END",
        "SSSDESTP 01S",
        "SSTTLFL 495",
        "SSTTL END",
    ] {
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::Ignored { .. }),
            "{line}"
        );
    }
}

#[test]
fn every_kind_is_answered_by_its_query() {
    let answers = [
        (SpeakerSetupKind::Configuration, "SSSPC ?", "SSSPCFRO YES"),
        (SpeakerSetupKind::Levels, "SSLEV ?", "SSLEVFL 495"),
        (SpeakerSetupKind::Distances, "SSSDE ?", "SSSDESL 0040"),
        (SpeakerSetupKind::Crossovers, "SSCFR ?", "SSCFRFRO 080"),
        (SpeakerSetupKind::TactileTransducer, "SSTTR ?", "SSTTR OFF"),
        (
            SpeakerSetupKind::TactileTransducer,
            "SSTTR ?",
            "SSTTRLPF 080",
        ),
    ];
    for (kind, query, answer) in answers {
        assert_eq!(kind.query(), query, "{kind:?}");
        let command = Command::Query(QueryTarget::SpeakerSetup(kind));
        assert_eq!(QueryTarget::SpeakerSetup(kind).telnet(), query);
        let change = parse_line(answer.as_bytes());
        assert!(command.confirmation().is_confirmed_by(&change), "{answer}");
    }
    assert_eq!(SpeakerSetupKind::ALL.len(), 5);
}
