/// Telnet line families that carry no part of the state model: exact family token (with the
/// separator where the device sends one) and the reason. Matching lines parse to
/// `StateChange::Ignored` without their payload, because several of these families carry
/// addresses or user-given names (`NSET`, `NSFRN`, `R1`, `R2`, `SSQS`). A parse rule with a
/// longer matching prefix wins over an entry here.
pub(super) const IGNORED_FAMILIES: &[(&str, &str)] = &[
    ("BTTX ", "Bluetooth transmitter setting"),
    ("CVEND", "end marker of the CV channel volume list"),
    (
        "DC",
        "digital input mode (DCAUTO; the device sends no separator)",
    ),
    ("DIM ", "front display dimmer"),
    ("ECO", "ECO mode setting (ECOAUTO; no separator)"),
    ("MNMEN ", "on-screen menu open or closed"),
    (
        "MNZST ",
        "zone status burst header; the lines that follow are parsed individually",
    ),
    ("NSAPY ", "network setup (AirPlay)"),
    ("NSET", "network setup with addresses; never stored"),
    ("NSFRN ", "network friendly name, user-given; never stored"),
    ("NSHEA ", "network setup"),
    ("NSSPO ", "network setup"),
    ("OPALS", "ALS video setting"),
    ("OPCLA ", "undocumented bitmap"),
    ("OPDLS END", "end marker of the Dirac slot list"),
    ("OPSML", "sound mode menu list, not the current sound mode"),
    ("OPSTS ", "status bitmap without documented layout"),
    ("OPTXM ", "undocumented list"),
    ("OPVSE", "video select setup per source"),
    ("PSAUROPR ", "Auro-Matic preset, outside the state model"),
    ("PSBSC ", "bass sync, outside the state model"),
    ("PSCES ", "sound mode parameter, outside the state model"),
    ("PSCNTAMT ", "sound mode parameter, outside the state model"),
    ("PSDEH ", "dialog enhancer, outside the state model"),
    ("PSDEL ", "audio delay, outside the state model"),
    ("PSDELAY ", "audio delay, outside the state model"),
    ("PSGEQ ", "graphic EQ on/off, outside the state model"),
    ("PSHEQ ", "headphone EQ, outside the state model"),
    ("PSINF1 ", "undocumented bitmap"),
    (
        "PSLFC ",
        "Audyssey low frequency containment, outside the state model",
    ),
    ("PSNEURAL ", "Neural:X setting, outside the state model"),
    (
        "PSRSTR ",
        "compressed audio restorer, outside the state model",
    ),
    ("PSSP:", "speaker output parameter, outside the state model"),
    ("PSSPV ", "speaker virtualizer, outside the state model"),
    (
        "PSSURLEV ",
        "surround level parameter, outside the state model",
    ),
    (
        "PSSWR ",
        "subwoofer on/off in a sound mode, outside the state model",
    ),
    (
        "R1",
        "main zone name, user-given (no separator); never stored",
    ),
    ("R2", "zone 2 name, user-given (no separator); never stored"),
    ("SD", "input mode setup (SDEARC; no separator)"),
    ("SPPR ", "speaker preset"),
    ("SSAEQLRS", "EQ curve dump"),
    ("SSANA", "analog input assignment setup"),
    ("SSAST ", "undocumented value"),
    ("SSAUDSTS ", "audio status bitmap without documented layout"),
    ("SSCFR", "crossover setup, read on demand via /ajax"),
    ("SSDIN", "digital input assignment setup"),
    ("SSEACSTS ", "status bitmap without documented layout"),
    ("SSECOSTS ", "ECO meter status"),
    ("SSFUN END", "end marker of the source name list"),
    ("SSFUNGAR", "source name group marker"),
    (
        "SSFUNGDN",
        "factory default source names, not the current names",
    ),
    ("SSGEQSPS ", "graphic EQ speaker selection setup"),
    ("SSHDM", "HDMI input assignment setup"),
    ("SSHOS", "HDMI control setup"),
    (
        "SSINFAISSIG ",
        "numeric signal code without documented mapping; input format comes from SYSDA",
    ),
    ("SSINFFRM END", "end marker of the firmware list"),
    ("SSINS ", "input signal notification without a value"),
    ("SSKPI ", "undocumented value"),
    ("SSLAN ", "menu language"),
    (
        "SSLEV",
        "speaker calibration levels, read on demand via /ajax; live levels come from CV",
    ),
    ("SSLOC ", "undocumented value"),
    ("SSLRSSTS ", "status bitmap without documented layout"),
    ("SSPAAMOD ", "undocumented value"),
    (
        "SSQS",
        "quick select memory setup with user-given slot names; never stored",
    ),
    ("SSSDPSTS ", "status bitmap without documented layout"),
    ("SSSIM ", "undocumented value"),
    (
        "SSSMG ",
        "sound mode group shown in the menu, not the sound mode",
    ),
    ("SSSOD END", "end marker of the source usage list"),
    (
        "SSSPC",
        "speaker configuration setup, read on demand via /ajax",
    ),
    ("SSTTR", "undocumented value"),
    (
        "SSVCTZ",
        "volume setup per zone (limits, power-on level), read on demand via /ajax",
    ),
    ("STBY", "auto standby setting (STBYOFF; no separator)"),
    ("SV", "video select (SVOFF, SVSAT/CBL; no separator)"),
    ("SYMNLOCK ", "menu lock"),
    ("SYMODTUN ", "tuner region"),
    (
        "SYSMI ",
        "display text of the sound mode; the sound mode comes from MS",
    ),
    ("TR1 ", "trigger output 1"),
    ("VSAUDIO ", "HDMI audio output setup"),
    (
        "VSMONI",
        "HDMI monitor output setup (VSMONIAUTO; no separator)",
    ),
    ("VSSCH", "video resolution setting (VSSCHOFF; no separator)"),
    ("VSVPM", "video processing mode (VSVPMAUTO; no separator)"),
    (
        "Z2CV",
        "zone 2 channel trim, not part of the zone state model",
    ),
    ("Z2HPF", "zone 2 high pass filter setup"),
    ("Z2STBY", "zone 2 auto standby setting"),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::PathBuf;

    use super::IGNORED_FAMILIES;
    use crate::StateChange;
    use crate::telnet::parse::{apply_rules, rule_prefixes};
    use crate::telnet::parse_line;

    const FIXTURE_FILES: &[&str] = &["x3800h.txt", "x3600h.txt"];

    fn fixture_lines() -> Vec<String> {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/telnet");
        FIXTURE_FILES
            .iter()
            .flat_map(|name| {
                let text = fs::read_to_string(directory.join(name)).expect("fixture");
                text.lines().map(str::to_owned).collect::<Vec<_>>()
            })
            .collect()
    }

    fn ignored_family(line: &str) -> Option<&'static str> {
        match parse_line(line.as_bytes()) {
            StateChange::Ignored { family } => Some(family),
            _ => None,
        }
    }

    #[test]
    fn every_family_has_a_reason_and_appears_once() {
        let mut seen = BTreeSet::new();
        for (family, reason) in IGNORED_FAMILIES {
            assert!(!reason.trim().is_empty(), "no reason for {family:?}");
            assert!(seen.insert(family), "{family:?} listed twice");
        }
    }

    #[test]
    fn every_ignored_family_matches_a_fixture_line() {
        let matched: BTreeSet<&str> = fixture_lines()
            .iter()
            .filter_map(|line| ignored_family(line))
            .collect();
        for (family, _) in IGNORED_FAMILIES {
            assert!(
                matched.contains(family),
                "{family:?} matches no fixture line; remove it"
            );
        }
    }

    #[test]
    fn no_ignored_family_shadows_a_parsed_family() {
        for (family, _) in IGNORED_FAMILIES {
            assert!(
                rule_prefixes().all(|prefix| prefix != *family),
                "{family:?} is also a rule prefix"
            );
        }
        let table: BTreeSet<&str> = IGNORED_FAMILIES.iter().map(|(family, _)| *family).collect();
        for line in fixture_lines() {
            let Some(family) = ignored_family(&line).filter(|family| table.contains(family)) else {
                continue;
            };
            assert_eq!(
                apply_rules(&line),
                None,
                "{family:?} hides a line a parse rule accepts: {line:?}"
            );
        }
    }
}
