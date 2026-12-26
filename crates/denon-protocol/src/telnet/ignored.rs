/// Families seen only in the burst after `SPPR <n>` (write probe 2026-10-25).
const PRESET_SWITCH_SETUP: &str =
    "speaker setup value sent after a speaker preset switch; meaning undocumented, not modelled";

const AUTO_LIP_SYNC_DETAIL: &str = "sent with the Auto Lip Sync setting; meaning unknown";
const HDMI_TEST_COURSE: &str = "course of an HDMI test, which the app reads from the web page";
const HDMI_SETUP_DETAIL: &str = "sent with the HDMI setup by the X3600H; meaning unknown";
const AMPLIFIER_DETAIL: &str = "sent with the amplifier assignment by the X3600H; meaning unknown";

/// Telnet line families that carry no part of the state model: exact family token (with the
/// separator where the device sends one) and the reason. Matching lines parse to
/// `StateChange::Ignored` without their payload, because several of these families carry
/// addresses or user-given names (`NSET`, `NSFRN`, `R1`, `R2`, `SSQS`). A parse rule with a
/// longer matching prefix wins over an entry here.
pub(super) const IGNORED_FAMILIES: &[(&str, &str)] = &[
    ("CVEND", "end marker of the CV channel volume list"),
    (
        "DC",
        "digital input mode (DCAUTO; the device sends no separator)",
    ),
    ("NSAPY ", "network setup (AirPlay)"),
    ("NSET", "network setup with addresses; never stored"),
    ("NSFRN ", "network friendly name, user-given; never stored"),
    ("NSHEA ", "network setup"),
    ("NSSPO ", "network setup"),
    ("OPALSDSP", AUTO_LIP_SYNC_DETAIL),
    ("OPALSVAL", AUTO_LIP_SYNC_DETAIL),
    ("OPCLA ", "undocumented bitmap"),
    ("OPDLS END", "end marker of the Dirac slot list"),
    (
        "OPSML",
        "sound mode menu of the current category; the whole menu comes as OPSMLALL",
    ),
    (
        "OPTXM ACT",
        "Bluetooth transmitter on; the BTTX lines carry the state",
    ),
    ("OPTXM END", "end marker of the Bluetooth transmitter state"),
    (
        "OPZST",
        "zones taking part in All Zone Stereo; MNZST and the zone 2 lines carry the state",
    ),
    ("PSINF1 ", "undocumented bitmap"),
    (
        "PSSURLEV ",
        "surround level parameter, outside the state model",
    ),
    (
        "R1",
        "main zone name, user-given (no separator); never stored",
    ),
    ("R2", "zone 2 name, user-given (no separator); never stored"),
    ("SSAUSCHS", PRESET_SWITCH_SETUP),
    ("SSDYNEQ ", PRESET_SWITCH_SETUP),
    ("SSDYNVOL ", PRESET_SWITCH_SETUP),
    (
        "SSFRSDST ",
        "front speaker status sent with PSFRONT; PSFRONT carries the value",
    ),
    ("SSALSDSP", AUTO_LIP_SYNC_DETAIL),
    ("SSALSVAL", AUTO_LIP_SYNC_DETAIL),
    ("SSANA END", "end marker of the analog connector list"),
    ("SSAST ", "undocumented value"),
    ("SSDIN END", "end marker of the digital connector list"),
    ("SSEACSTS ", "status bitmap without documented layout"),
    ("SSECOSTS ", "ECO meter status"),
    ("SSFUN END", "end marker of the source name list"),
    ("SSFUNGAR", "source name group marker"),
    (
        "SSFUNGDN",
        "factory default source names, not the current names",
    ),
    ("SSHDM END", "end marker of the HDMI connector list"),
    ("SSHOSIPM", HDMI_SETUP_DETAIL),
    ("SSHOSIPS", HDMI_SETUP_DETAIL),
    ("SSHOSSHP", HDMI_SETUP_DETAIL),
    ("SSHOSSMN", HDMI_SETUP_DETAIL),
    (
        "SSINFAISSIG ",
        "numeric signal code without documented mapping; input format comes from SYSDA",
    ),
    ("SSINFFRM END", "end marker of the firmware list"),
    ("SSINS ", "input signal notification without a value"),
    ("SSKPI ", "undocumented value"),
    ("SSLOC ", "undocumented value"),
    ("SSLRSSTS ", "status bitmap without documented layout"),
    ("SSPAAHSP ", PRESET_SWITCH_SETUP),
    ("SSPAALAY ", PRESET_SWITCH_SETUP),
    ("SSPAAFSL", AMPLIFIER_DETAIL),
    ("SSPAAHDS", AMPLIFIER_DETAIL),
    ("SSPAAHEL", AMPLIFIER_DETAIL),
    ("SSPAATER", PRESET_SWITCH_SETUP),
    (
        "PCDIRAC END",
        "end marker of the list of Dirac slots per source",
    ),
    (
        "SSPRS END",
        "end marker of the list that tells per speaker preset whether the layout changed",
    ),
    (
        "SSQS",
        "quick select memory setup with user-given slot names; never stored",
    ),
    ("SSSIM ", "undocumented value"),
    ("SSSOD END", "end marker of the source usage list"),
    ("SSIPM END", "end marker of the source input mode list"),
    ("SSSLV END", "end marker of the source level list"),
    (
        "SSINFAISSTS ",
        "audio input status digits sent with the HDMI information page; meaning unknown",
    ),
    (
        "SSINFSIGGMS ",
        "HDMI signal field always 00000000 in every reading; meaning unknown",
    ),
    (
        "SYSDV",
        "video resolution lines sent with the HDMI information page; SSINFSIGRES carries them",
    ),
    (
        "SYHDMIDIAG",
        "HDMI diagnosis list of the information page; not shown",
    ),
    ("SYHDDVDT ", HDMI_TEST_COURSE),
    ("SYHDDADT ", HDMI_TEST_COURSE),
    ("SYHDDCBT", HDMI_TEST_COURSE),
    ("SYIPT", HDMI_TEST_COURSE),
    (
        "SYDT",
        "what the TVs take, sent after the search for devices of an HDMI input test",
    ),
    (
        "SSINFINA ",
        "line sent with the HDMI information page; meaning unknown",
    ),
    (
        "SSSDESTP ",
        "step of the distance list: 01S with the delays of a Dirac filter, 01M with distances",
    ),
    ("SSTTL", "mirror of the SSLEV setup levels, same values"),
    ("SYMNLOCK ", "menu lock"),
    ("SYMODTUN ", "tuner region"),
    (
        "SYSMI ",
        "display text of the sound mode; the sound mode comes from MS",
    ),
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

    const FIXTURE_FILES: &[&str] = &[
        "x3800h.txt",
        "x3600h.txt",
        "x3800h_device_details.txt",
        "x3800h_speaker_preset_switch.txt",
        "x3800h_dirac_slots_per_source.txt",
        "x3800h_hdmi_page_burst.txt",
        "x3800h_hdmi_diagnostics.txt",
        "x3800h_hdmi_tests.txt",
        "x3800h_speaker_setup.txt",
        "x3800h_setup_values.txt",
        "x3600h_setup_values.txt",
        "x3800h_all_zone_stereo.txt",
        "x3800h_bluetooth_headphones.txt",
    ];

    fn fixture_lines() -> Vec<String> {
        let directory = PathBuf::from(
            std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
        )
        .join("tests/fixtures/telnet");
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
