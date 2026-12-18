mod common;

use std::process::Command;

use common::Workspace;

fn denon() -> Command {
    Command::new(env!("CARGO_BIN_EXE_denon"))
}

#[test]
fn help_exits_zero() {
    let output = denon().arg("--help").output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&output.stdout).contains("Usage:"));
}

#[test]
fn missing_configuration_exits_two() {
    let workspace = Workspace::new();
    let path = workspace.configuration_path();
    let output = denon()
        .arg("--config")
        .arg(&path)
        .arg("devices")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains(&path.display().to_string()), "{stderr}");
    assert!(stderr.contains("[[devices]]"), "{stderr}");
}

#[test]
fn the_version_flag_prints_the_version_file() {
    let version_file = std::path::Path::new(
        &std::env::var("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    )
    .join("../../VERSION");
    let version = std::fs::read_to_string(&version_file).expect("VERSION in the repository root");
    let output = denon().arg("--version").output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("denon {}", version.trim())
    );
}
