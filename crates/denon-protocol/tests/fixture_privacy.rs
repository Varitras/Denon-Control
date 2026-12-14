//! Guards that no device identifier reaches the repository through test fixtures.
//! Same rules the recordings are sanitised by before they become fixtures.

use std::fs;
use std::path::{Path, PathBuf};

const MAC_HEX_DIGITS: usize = 12;
const MAC_HALF_HEX_DIGITS: usize = 6;
const MAC_PAIR_COUNT: usize = 6;
const MAC_PAIR_HEX_DIGITS: usize = 2;
const MAC_SEPARATORS: [char; 2] = ['-', ':'];
const IPV4_PARTS: usize = 4;
const IPV4_PART_MAXIMUM_DIGITS: usize = 3;
const SERIAL_LETTERS: std::ops::RangeInclusive<usize> = 3..=4;
const SERIAL_MINIMUM_DIGITS: usize = 6;
/// Firmware versions are dotted quads (DTS 4.30.10.15), not addresses.
const FIRMWARE_VERSION_LINE: &str = "SSINFFRM";

fn is_hex_run(text: &str, length: usize) -> bool {
    text.len() == length && text.chars().all(|character| character.is_ascii_hexdigit())
}

/// Alphanumeric words with the separators `-`, `:` and `.` kept inside, e.g. `0200AA-BBCC01`.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|character: char| {
        !(character.is_ascii_alphanumeric()
            || MAC_SEPARATORS.contains(&character)
            || character == '.')
    })
    .filter(|word| !word.is_empty())
}

fn is_mac_like(word: &str) -> bool {
    let parts: Vec<&str> = word
        .split(|character: char| MAC_SEPARATORS.contains(&character) || character == '.')
        .collect();
    parts.iter().any(|part| is_hex_run(part, MAC_HEX_DIGITS))
        || parts.windows(2).any(|pair| {
            pair.iter()
                .all(|part| is_hex_run(part, MAC_HALF_HEX_DIGITS))
        })
        || parts.windows(MAC_PAIR_COUNT).any(|group| {
            group
                .iter()
                .all(|part| is_hex_run(part, MAC_PAIR_HEX_DIGITS))
        })
}

fn is_ipv4_like(word: &str) -> bool {
    word.split(|character: char| !(character.is_ascii_digit() || character == '.'))
        .any(|candidate| {
            let parts: Vec<&str> = candidate.split('.').collect();
            parts.len() == IPV4_PARTS
                && parts.iter().all(|part| {
                    (1..=IPV4_PART_MAXIMUM_DIGITS).contains(&part.len())
                        && part.chars().all(|character| character.is_ascii_digit())
                })
        })
}

/// Three or four capital letters directly followed by at least six digits, anywhere in the line.
fn contains_serial_like(line: &str) -> bool {
    let bytes = line.as_bytes();
    (0..bytes.len()).any(|start| {
        let letters = bytes[start..]
            .iter()
            .take_while(|byte| byte.is_ascii_uppercase())
            .count();
        let digits = bytes[start + letters..]
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        SERIAL_LETTERS.contains(&letters) && digits >= SERIAL_MINIMUM_DIGITS
    })
}

/// Reasons why `line` looks like it carries a device identifier.
fn privacy_findings(line: &str) -> Vec<&'static str> {
    let mut findings = Vec::new();
    if words(line).any(is_mac_like) {
        findings.push("MAC-like");
    }
    if !line.starts_with(FIRMWARE_VERSION_LINE) && words(line).any(is_ipv4_like) {
        findings.push("IPv4");
    }
    if contains_serial_like(line) {
        findings.push("serial-like");
    }
    findings
}

fn files_below(directory: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(directory).expect("readable directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            files.extend(files_below(&path));
        } else {
            files.push(path);
        }
    }
    files
}

#[test]
fn fixtures_contain_no_device_identifiers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut violations = Vec::new();
    for file in files_below(&root) {
        let text =
            String::from_utf8_lossy(&fs::read(&file).expect("readable fixture")).into_owned();
        for line in text.lines() {
            let findings = privacy_findings(line);
            if !findings.is_empty() {
                violations.push(format!("{}: {line:?} {findings:?}", file.display()));
            }
        }
    }
    assert!(
        violations.is_empty(),
        "sanitise these fixture lines: {violations:#?}"
    );
}

#[test]
fn guard_detects_identifiers() {
    for (line, finding) in [
        ("8CA96F000000", "MAC-like"),
        ("VIALLMAC:0200AA-BBCC01", "MAC-like"),
        ("mac 02:00:aa:bb:cc:01", "MAC-like"),
        ("NSET1IPA 192.0.2.10", "IPv4"),
        ("VIALLS/N.ABCD012345678", "serial-like"),
        (
            "system/check_account?signed_in&un=listener@example.com",
            "account-like",
        ),
        ("system/sign_in?un=listener&pw=", "account-like"),
    ] {
        assert!(
            privacy_findings(line).contains(&finding),
            "{line:?} not flagged as {finding}"
        );
    }
}

#[test]
fn guard_accepts_sanitised_and_ordinary_lines() {
    for line in [
        "VIALLMAC:MAC_REDACTED",
        "SSINFFRMDTS 4.30.10.15",
        "SSINFFRMAVR 6000-1060-0071-9831",
        "OPINFINS 22222211111111000000",
        "VIALLMAIN:0202607010306",
        "VIALLHEOSVER:3.139.173",
        "SSAEQLRSFRO 500:500:500:500:500:500:500:500:500",
        "MV555",
        "system/check_account?signed_out",
        "system/check_account?signed_in&un=ACCOUNT_REDACTED",
    ] {
        assert!(
            privacy_findings(line).is_empty(),
            "{line:?} -> {:?}",
            privacy_findings(line)
        );
    }
}
