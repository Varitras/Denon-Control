mod common;

use std::ffi::OsString;

use common::{SharedBuffer, Workspace, simulated};
use denon_cli::connector::Connector;
use denon_cli::{Environment, Outcome, arguments, run};
use denon_core::SimulatorProfile;
use tokio::time::{Duration, Instant};

/// Connecting gives up after ten seconds; the rest is slack for the simulated round trips.
const UNREACHABLE_BUDGET: Duration = Duration::from_secs(11);

struct Run {
    outcome: Outcome,
    stdout: String,
    stderr: String,
}

async fn run_in(environment: Environment, arguments_after_name: &[&str]) -> Run {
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

async fn run_with(workspace: &Workspace, arguments_after_name: &[&str]) -> Run {
    run_in(
        workspace.environment(Connector::new()),
        arguments_after_name,
    )
    .await
}

#[tokio::test]
async fn devices_lists_configuration() {
    let workspace = Workspace::new();
    let path = workspace.write_example_configuration();
    let shown = path.display().to_string();

    let text = run_with(&workspace, &["devices"]).await;
    assert_eq!(text.outcome, Outcome::Success, "{}", text.stderr);
    assert_eq!(
        text.stdout,
        format!("Living room  192.0.2.10\nBedroom  192.0.2.11\nconfiguration: {shown}\n")
    );

    let json = run_with(&workspace, &["devices", "--json"]).await;
    let escaped = serde_json::to_string(&shown).unwrap();
    assert_eq!(
        json.stdout,
        format!(
            "{{\"configuration\":{escaped},\"devices\":[{{\"name\":\"Living room\",\"host\":\"192.0.2.10\"}},{{\"name\":\"Bedroom\",\"host\":\"192.0.2.11\"}}]}}\n"
        )
    );
}

#[tokio::test]
async fn missing_configuration_reports_usage_outcome() {
    let workspace = Workspace::new();
    let result = run_with(&workspace, &["devices"]).await;
    assert_eq!(result.outcome, Outcome::Usage);
    assert!(result.stderr.starts_with("error: "), "{}", result.stderr);
    assert!(result.stdout.is_empty());
}

#[test]
fn device_flag_is_accepted_after_the_subcommand() {
    let cli = arguments::parse(["denon", "devices", "-d", "x"].map(OsString::from)).unwrap();
    assert_eq!(cli.device.as_deref(), Some("x"));
}

fn sent_lines(receiver: &denon_core::SimulatedReceiver) -> Vec<String> {
    receiver
        .sent_lines()
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

// Real clock: on the paused clock a loopback round trip takes no simulated time, and the core
// reports a zero latency as "already set".
#[tokio::test]
async fn volume_sets_and_confirms() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["volume", "-30"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        result
            .stdout
            .starts_with("Main zone volume: -30.0 dB (confirmed in "),
        "{}",
        result.stdout
    );
    assert!(sent_lines(&receivers[0]).contains(&"MV50".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn volume_in_standby_exits_refused() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_standby(true);
    let result = run_in(environment, &["volume", "-30"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.starts_with("error: "), "{}", result.stderr);
}

#[tokio::test(start_paused = true)]
async fn unreachable_receiver_exits_after_deadline() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    drop(receivers);
    let started = Instant::now();
    let result = run_in(environment, &["volume", "-30"]).await;
    assert_eq!(result.outcome, Outcome::Unreachable, "{}", result.stderr);
    assert!(started.elapsed() <= UNREACHABLE_BUDGET);
    assert!(
        result
            .stderr
            .contains("X3800h (127.0.0.1) not reachable within 10 s"),
        "{}",
        result.stderr
    );
}

#[tokio::test(start_paused = true)]
async fn all_is_refused_for_commands() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["-d", "all", "volume", "-30"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stderr);
    assert!(sent_lines(&receivers[0]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn dirac_refused_on_model_without_dirac() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let result = run_in(environment, &["dirac", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.starts_with("error: "), "{}", result.stderr);
}

// Real clock: on the paused clock a loopback round trip takes no simulated time, and the core
// reports a zero latency as "already set".
#[tokio::test]
async fn json_output_lists_each_command() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "volume", "up", "2"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let entries = report.as_array().unwrap();
    assert_eq!(entries.len(), 2);
    for entry in entries {
        assert_eq!(entry["device"], "X3800h");
        assert_eq!(entry["command"], "Main zone volume");
        assert_eq!(entry["line"], "MVUP");
        assert_eq!(entry["already_set"], false);
        assert!(entry["latency_ms"].is_u64());
    }
}

#[tokio::test(start_paused = true)]
async fn quick_slot_out_of_range_is_refused_by_the_core() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["quick", "9"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("out of range"), "{}", result.stderr);
    assert!(
        !sent_lines(&receivers[0])
            .iter()
            .any(|line| line.starts_with("MSQUICK"))
    );
}

#[tokio::test(start_paused = true)]
async fn volume_step_count_of_zero_is_a_usage_error() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["volume", "up", "0"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stdout);
    assert!(sent_lines(&receivers[0]).is_empty());
}
