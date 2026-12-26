use std::collections::BTreeMap;

use denon_protocol::{Availability, MenuMask, SoundDetailKind, StateChange, parse_line};

use Availability::{Available, NotAdjustable, NotAvailable};
use SoundDetailKind as Kind;

fn told(line: &str) -> Option<BTreeMap<SoundDetailKind, Availability>> {
    let StateChange::MenuMask { mask, digits } = parse_line(line.as_bytes()) else {
        panic!("{line} is no menu mask");
    };
    mask.availability(&digits)
}

/// Recorded masks beside what AppCommand0300 said in the same state.
#[test]
fn the_digits_say_what_the_web_says() {
    let cases: [(&str, &[(Kind, Availability)]); 11] = [
        // X3800H, multichannel PCM, Dirac on (2026-12-24).
        (
            "SSAUDSTS 0222102011200000",
            &[
                (Kind::AudioDelay, Available),
                (Kind::BassSync, Available),
                (Kind::Restorer, NotAdjustable),
                (Kind::GraphicEq, NotAvailable),
                (Kind::DialogueEnhancer, NotAvailable),
                (Kind::AudysseyLfc, NotAvailable),
                (Kind::ContainmentAmount, NotAvailable),
            ],
        ),
        // The same with Dirac off.
        (
            "SSAUDSTS 0222102012200000",
            &[
                (Kind::GraphicEq, Available),
                (Kind::DialogueEnhancer, Available),
            ],
        ),
        // X3800H, stereo.
        (
            "SSAUDSTS 0212202011200000",
            &[(Kind::BassSync, NotAvailable), (Kind::Restorer, Available)],
        ),
        // X3600H, stereo PCM, Audyssey on (2026-12-18).
        (
            "SSAUDSTS 1101222021000000",
            &[
                (Kind::AudioDelay, Available),
                (Kind::BassSync, NotAvailable),
                (Kind::Restorer, Available),
                (Kind::GraphicEq, NotAvailable),
                (Kind::DialogueEnhancer, NotAvailable),
                (Kind::AudysseyLfc, Available),
                (Kind::ContainmentAmount, NotAdjustable),
            ],
        ),
        // X3800H: multichannel PCM, Dolby TrueHD, DTS-HD, DTS:X, Rock Arena, Matrix.
        (
            "SSSDPSTS 20002000000000000000000000000000",
            &[
                (Kind::CinemaEq, Available),
                (Kind::DynamicCompression, NotAvailable),
                (Kind::LoudnessManagement, NotAvailable),
                (Kind::Imax, NotAvailable),
            ],
        ),
        (
            "SSSDPSTS 22022000000000000000000000002000",
            &[
                (Kind::CinemaEq, Available),
                (Kind::DynamicCompression, Available),
                (Kind::LoudnessManagement, Available),
            ],
        ),
        (
            "SSSDPSTS 20002000000000000000000200000000",
            &[
                (Kind::CinemaEq, Available),
                (Kind::DynamicCompression, NotAvailable),
                (Kind::Imax, Available),
                (Kind::ImaxHighPass, NotAvailable),
            ],
        ),
        (
            "SSSDPSTS 20002000000000000002200200000000",
            &[
                (Kind::DialogControl, Available),
                (Kind::NeuralX, Available),
                (Kind::Imax, Available),
            ],
        ),
        (
            "SSSDPSTS 00002000000000220000000000000000",
            &[
                (Kind::EffectLevel, Available),
                (Kind::DelayTime, NotAvailable),
                (Kind::CinemaEq, NotAvailable),
            ],
        ),
        (
            "SSSDPSTS 00002000000002000000000000000000",
            &[
                (Kind::DelayTime, Available),
                (Kind::EffectLevel, NotAvailable),
            ],
        ),
        // X3600H, Dolby Surround.
        (
            "SSSDPSTS 20000020000000000000000000002000",
            &[
                (Kind::CinemaEq, Available),
                (Kind::DynamicCompression, NotAvailable),
            ],
        ),
    ];
    for (line, expected) in cases {
        let availability = told(line).unwrap_or_else(|| panic!("{line} is understood"));
        for (kind, wanted) in expected {
            assert_eq!(availability.get(kind), Some(wanted), "{line} {kind:?}");
        }
    }
}

/// X3800H, Dolby, after `PSLOM OFF` and `PSLOM ON` (2026-12-24): Loudness Management could still be
/// set while the other digit was greyed.
#[test]
fn dynamic_compression_is_greyed_without_loudness_management() {
    let cases = [
        ("SSSDPSTS 22012000000000000000000000000000", NotAdjustable),
        ("SSSDPSTS 22022000000000000000000000000000", Available),
    ];
    for (line, compression) in cases {
        let availability = told(line).unwrap_or_else(|| panic!("{line} is understood"));
        let loudness = availability.get(&Kind::LoudnessManagement);
        assert_eq!(loudness, Some(&Available), "{line}");
        let told_compression = availability.get(&Kind::DynamicCompression);
        assert_eq!(told_compression, Some(&compression), "{line}");
    }
}

/// The menu entry of the graphic EQ is the headphone EQ's while headphones are plugged in, also with
/// Dirac on (X3800H, stereo, 2026-12-26: without and with headphones).
#[test]
fn plugged_headphones_offer_their_eq_instead_of_the_graphic_one() {
    let cases = [
        ("SSAUDSTS 0212202011200000", NotAdjustable, NotAvailable),
        ("SSAUDSTS 0222102012200000", NotAdjustable, Available),
        ("SSAUDSTS 0111202012100000", Available, NotAvailable),
        // Not recorded: the entry greyed although headphones are plugged in.
        ("SSAUDSTS 0111202011100000", NotAdjustable, NotAvailable),
    ];
    for (line, headphone_eq, without_headphones) in cases {
        let availability = told(line).unwrap_or_else(|| panic!("{line} is understood"));
        for (kind, wanted) in [
            (Kind::HeadphoneEq, headphone_eq),
            (Kind::GraphicEq, without_headphones),
            (Kind::DialogueEnhancer, without_headphones),
        ] {
            assert_eq!(availability.get(&kind), Some(&wanted), "{line} {kind:?}");
        }
    }
}

/// Its menu greys the same entry without headphones, and what they change there was never recorded.
#[test]
fn the_x3600h_tells_nothing_about_the_headphone_eq() {
    let availability = told("SSAUDSTS 1101222022000000").expect("understood");
    assert_eq!(availability.get(&Kind::HeadphoneEq), None);
    assert_eq!(availability.get(&Kind::GraphicEq), Some(&Available));
}

/// Each follows its own digit, whatever the other says.
#[test]
fn loudness_management_and_dynamic_compression_are_read_apart() {
    let digits = [('0', NotAvailable), ('1', NotAdjustable), ('2', Available)];
    for (loudness_digit, loudness) in digits {
        for (compression_digit, compression) in digits {
            let line = format!(
                "SSSDPSTS 2{loudness_digit}0{compression_digit}2{}",
                "0".repeat(27)
            );
            let availability = told(&line).unwrap_or_else(|| panic!("{line} is understood"));
            let told_loudness = availability.get(&Kind::LoudnessManagement);
            assert_eq!(told_loudness, Some(&loudness), "{line}");
            let told_compression = availability.get(&Kind::DynamicCompression);
            assert_eq!(told_compression, Some(&compression), "{line}");
        }
    }
}

/// What the digits cannot tell stays out, so a value from another source is kept.
#[test]
fn settings_without_a_digit_are_not_told() {
    let audio = told("SSAUDSTS 1101222021000000").expect("understood");
    assert_eq!(audio.get(&Kind::CinemaEq), None);
    let surround = told("SSSDPSTS 20000020000000000000000000002000").expect("understood");
    for kind in [
        Kind::CenterSpread,
        Kind::SpeakerVirtualizer,
        Kind::HeadphoneEq,
        Kind::AuroMaticMode,
        Kind::BassSync,
    ] {
        assert_eq!(surround.get(&kind), None, "{kind:?}");
    }
}

/// Never guessed: another length, an unknown position, an unknown digit, or a pair apart.
#[test]
fn digits_never_seen_are_not_read() {
    for line in [
        "SSAUDSTS 022210201120",
        "SSAUDSTS 02221020112000000",
        "SSAUDSTS 0222102011201000",
        "SSAUDSTS 0222302011200000",
        "SSAUDSTS 0232102011200000",
        "SSAUDSTS 0222102031200000",
        "SSAUDSTS 0222102013200000",
        "SSAUDSTS 9222102011200000",
        "SSSDPSTS 2000200000000000",
        "SSSDPSTS 20202000000000000000000000000000",
        "SSSDPSTS 20002000000000000000000020000000",
        "SSSDPSTS 10002000000000000000000000000000",
        "SSSDPSTS 20001000000000000000000000000000",
        "SSSDPSTS 23022000000000000000000000000000",
        "SSSDPSTS 00002000000000110000000000000000",
        "SSSDPSTS 00002000000000200000000000000000",
    ] {
        assert_eq!(told(line), None, "{line}");
    }
    assert!(matches!(
        parse_line(b"SSSDPSTS 2000X"),
        StateChange::Unrecognised(_)
    ));
}

#[test]
fn each_mask_is_answered_by_its_own_line() {
    for mask in MenuMask::ALL {
        let family = mask.query().trim_end_matches(" ?");
        let line = format!("{family} 0000");
        assert!(
            matches!(parse_line(line.as_bytes()), StateChange::MenuMask { mask: told, .. } if told == mask),
            "{line}"
        );
    }
}
