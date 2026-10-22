//! Read-only checks of the command-line program against a physical receiver. They run only with
//! `DENON_TEST_HOST=<address>` and `--ignored`; the address never enters the repository.

mod common;

use std::ffi::OsString;
use std::time::Instant;

use common::{SharedBuffer, Workspace};
use denon_cli::connector::Connector;
use denon_cli::{Environment, Outcome, arguments, run};
use denon_core::{DeviceConfiguration, Receiver};

const HOST_VARIABLE: &str = "DENON_TEST_HOST";
const DEVICE_NAME: &str = "Real receiver";

struct Run {
    outcome: Outcome,
    stdout: String,
    stderr: String,
}

fn host() -> Option<String> {
    let host = std::env::var(HOST_VARIABLE)
        .ok()
        .filter(|host| !host.is_empty());
    if host.is_none() {
        println!("SKIPPED: {HOST_VARIABLE} is not set");
    }
    host
}

fn real_environment(workspace: &Workspace, host: &str) -> Environment {
    std::fs::write(
        workspace.configuration_path(),
        format!("[[devices]]\nname = \"{DEVICE_NAME}\"\nhost = \"{host}\"\n"),
    )
    .unwrap();
    workspace.environment(Connector::new())
}

async fn run_against(host: &str, arguments_after_name: &[&str]) -> Run {
    let workspace = Workspace::new();
    let environment = real_environment(&workspace, host);
    let mut all: Vec<OsString> = vec!["denon".into()];
    all.extend(arguments_after_name.iter().map(OsString::from));
    let cli = arguments::parse(all).unwrap();
    let (stdout, stderr) = (SharedBuffer::default(), SharedBuffer::default());
    let (mut stdout_writer, mut stderr_writer) = (stdout.clone(), stderr.clone());
    let outcome = run(
        cli,
        environment,
        std::future::pending(),
        &mut stdout_writer,
        &mut stderr_writer,
    )
    .await;
    Run {
        outcome,
        stdout: stdout.text(),
        stderr: stderr.text(),
    }
}

async fn current_main_volume(host: &str) -> f32 {
    let handle = Receiver::spawn(DeviceConfiguration {
        name: DEVICE_NAME.to_owned(),
        host: host.to_owned(),
        mac: None,
        web_control_url: None,
    });
    let mut events = handle.subscribe();
    while handle.snapshot().state.main.volume.is_none() {
        let _ = events.recv().await;
    }
    let volume = handle.snapshot().state.main.volume.unwrap().decibels();
    handle.shutdown().await;
    volume
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn status_against_real_receiver() {
    let Some(host) = host() else { return };
    let result = run_against(&host, &["status"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    println!("{}", result.stdout);
    assert!(result.stdout.contains(DEVICE_NAME), "{}", result.stdout);
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn read_speaker_map_against_real_receiver() {
    let Some(host) = host() else { return };
    let result = run_against(&host, &["read", "speaker-map"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    println!("{}", result.stdout);
    assert!(!result.stdout.trim().is_empty());
}

/// Sets the volume the receiver already has, so the core sends nothing and only the quick
/// start is timed.
#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn quick_start_latency_is_measured() {
    let Some(host) = host() else { return };
    let volume = current_main_volume(&host).await;
    let decibels = format!("{volume:.1}");
    let mut arguments = vec!["volume", decibels.as_str()];
    if volume > 0.0 {
        arguments.push("--loud");
    }
    let started = Instant::now();
    let result = run_against(&host, &arguments).await;
    println!(
        "quick start wall time: {} ms",
        started.elapsed().as_millis()
    );
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("already set"), "{}", result.stdout);
}
