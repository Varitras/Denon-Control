mod common;

use std::ffi::OsString;

use common::{SharedBuffer, Workspace, simulated};
use denon_cli::connector::Connector;
use denon_cli::{Environment, Outcome, arguments, run};
use denon_core::SimulatorProfile;
use tokio::time::{Duration, Instant};

/// Connecting gives up after ten seconds; the rest is slack for the simulated round trips.
const UNREACHABLE_BUDGET: Duration = Duration::from_secs(11);

/// Virtual time a watch test allows for its output to show up; a reconnect waits out its back-off.
const WATCH_BUDGET: Duration = Duration::from_secs(30);

/// What `MV45` reads as; the initial synchronisation reports other volumes first.
const CHANGED_VOLUME: &str = "-35.0 dB";

struct Run {
    outcome: Outcome,
    stdout: String,
    stderr: String,
}

/// The early volume queries, a full synchronisation, the menu query, the detail queries and the HDMI
/// read round pipelined: 21.04 s, with headroom. Awaited one by one the details cost 24 s more.
const SNAPSHOT_WITHOUT_DETAILS: std::time::Duration = std::time::Duration::from_secs(24);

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

#[tokio::test(start_paused = true)]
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
    assert_eq!(
        result.stderr,
        "error: `--device all` only applies to status and watch; name one device
"
    );
}

/// `MV79` and `Z279` read as -1.0 dB, `Z280` as 0.0 dB.
const MAIN_ONE_DECIBEL_BELOW_ZERO: &str = "MV79";
const ZONE2_AT_ZERO: &str = "Z280";

fn count_of(receiver: &denon_core::SimulatedReceiver, line: &str) -> usize {
    sent_lines(receiver)
        .iter()
        .filter(|sent| sent.as_str() == line)
        .count()
}

#[tokio::test(start_paused = true)]
async fn volume_steps_stop_at_zero_db_without_loud() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line(MAIN_ONE_DECIBEL_BELOW_ZERO);
    let result = run_in(environment, &["volume", "up", "3"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stdout);
    assert!(result.stderr.contains("--loud"), "{}", result.stderr);
    assert_eq!(count_of(&receivers[0], "MVUP"), 2);
    assert_eq!(result.stdout.lines().count(), 2, "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn volume_steps_pass_zero_db_with_loud() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line(MAIN_ONE_DECIBEL_BELOW_ZERO);
    let result = run_in(environment, &["volume", "up", "3", "--loud"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(count_of(&receivers[0], "MVUP"), 3);
}

#[tokio::test(start_paused = true)]
async fn zone2_step_at_zero_db_is_refused_before_sending() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line(ZONE2_AT_ZERO);
    let result = run_in(environment, &["volume", "up", "-z", "2"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stdout);
    assert!(result.stderr.contains("--loud"), "{}", result.stderr);
    assert_eq!(count_of(&receivers[0], "Z2UP"), 0);
}

#[tokio::test(start_paused = true)]
async fn volume_step_up_from_unknown_volume_is_refused() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    // Without the capabilities the quick start skips the zone 2 query.
    receivers[0].set_http_available(false);
    let result = run_in(environment, &["volume", "up", "-z", "2"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stdout);
    assert!(result.stderr.contains("--loud"), "{}", result.stderr);
    assert_eq!(count_of(&receivers[0], "Z2UP"), 0);
}

#[tokio::test(start_paused = true)]
async fn dirac_refused_on_model_without_dirac() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let result = run_in(environment, &["dirac", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.starts_with("error: "), "{}", result.stderr);
}

/// `denon mute off` on an unmuted receiver ended "not confirmed" with exit 1: the quick start
/// had not read the mute, and the receiver sends no echo for a value it already has.
#[tokio::test(start_paused = true)]
async fn mute_off_while_unmuted_is_already_set() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["mute", "off"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("already set"), "{}", result.stdout);
    assert!(!sent_lines(&receivers[0]).contains(&"MUOFF".to_owned()));
}

#[tokio::test(start_paused = true)]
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
async fn quick_slot_out_of_range_is_refused_before_sending() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["quick", "9"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("1..=5"), "{}", result.stderr);
    assert!(
        !sent_lines(&receivers[0])
            .iter()
            .any(|line| line.starts_with("MSQUICK"))
    );
}

/// Out-of-range values exit 1 with the settable range, whichever side of the wire range they
/// fall on; a malformed value exits 2.
#[tokio::test(start_paused = true)]
async fn out_of_range_values_are_refused_and_malformed_ones_are_usage_errors() {
    let refused = [
        (vec!["subwoofer", "1", "60"], "-12"),
        (vec!["subwoofer", "1", "40"], "-12"),
        (vec!["bass", "200"], "-6"),
        (vec!["volume", "20", "--loud"], "18"),
        (vec!["dirac", "300"], "1..=3"),
        (vec!["sleep", "70000"], "1..=120"),
        (vec!["quick", "300"], "1..=5"),
        (vec!["subwoofer", "1", "12.25"], "-12"),
    ];
    let malformed = [
        vec!["subwoofer", "1", "0.3"],
        vec!["bass", "1.5"],
        vec!["volume", "-30.5", "-z", "2"],
    ];
    for (arguments, range) in refused {
        let (receivers, environment, _workspace) =
            simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
        let result = run_in(environment, &arguments).await;
        assert_eq!(result.outcome, Outcome::Refused, "{arguments:?}");
        assert!(
            result.stderr.contains(range),
            "{arguments:?}: {}",
            result.stderr
        );
        let sent = sent_lines(&receivers[0]);
        assert!(
            !sent.iter().any(|line| !line.ends_with('?')),
            "{arguments:?}: {sent:?}"
        );
    }
    for arguments in malformed {
        let (receivers, environment, _workspace) =
            simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
        let result = run_in(environment, &arguments).await;
        assert_eq!(result.outcome, Outcome::Usage, "{arguments:?}");
        assert!(sent_lines(&receivers[0]).is_empty(), "{arguments:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn volume_step_count_of_zero_is_a_usage_error() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["volume", "up", "0"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stdout);
    assert!(sent_lines(&receivers[0]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn status_reads_full_state() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["status"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.starts_with("X3800h\n"), "{}", result.stdout);
    assert!(result.stdout.contains("AVC-X3800H"), "{}", result.stdout);
    assert!(result.stdout.contains("TV"), "{}", result.stdout);
    assert!(result.stdout.contains("Zone 2 power"), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn status_json_is_a_list_of_reports() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "status"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let reports: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(reports[0]["device"], "X3800h");
    assert_eq!(reports[0]["connection"], "online");
    assert_eq!(reports[0]["model"], "AVC-X3800H");
    assert_eq!(reports[0]["main"]["source"], "TV");
}

#[tokio::test(start_paused = true)]
async fn status_all_reports_unreachable_device() {
    let (receivers, environment, _workspace) = simulated(&[
        ("X3800h", SimulatorProfile::X3800h),
        ("X3600h", SimulatorProfile::X3600h),
    ])
    .await;
    // The first configured simulator stops listening, so the device that finishes first
    // is the second one and a result in completion order would swap the blocks.
    let mut receivers = receivers.into_iter();
    drop(receivers.next().unwrap());
    let _running = receivers.next().unwrap();
    let started = Instant::now();
    let result = run_in(environment, &["-d", "all", "status"]).await;
    assert_eq!(result.outcome, Outcome::Unreachable, "{}", result.stderr);
    assert!(started.elapsed() <= UNREACHABLE_BUDGET);
    assert_eq!(result.stdout.matches("unreachable").count(), 1);
    assert!(result.stdout.contains("AVR-X3600H"), "{}", result.stdout);
    let unreachable_block = result.stdout.find("X3800h").unwrap();
    let online_block = result.stdout.find("X3600h").unwrap();
    assert!(unreachable_block < online_block, "{}", result.stdout);
    assert_eq!(
        result.stderr,
        "error: X3800h (127.0.0.1) not reachable within 10 s
"
    );
}

#[tokio::test(start_paused = true)]
async fn status_of_unreachable_single_device_says_why() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    drop(receivers);
    let result = run_in(environment, &["status"]).await;
    assert_eq!(result.outcome, Outcome::Unreachable);
    assert!(result.stdout.contains("unreachable"), "{}", result.stdout);
    assert!(
        result.stderr.contains("X3800h (127.0.0.1) not reachable"),
        "{}",
        result.stderr
    );
}

#[tokio::test(start_paused = true)]
async fn read_setup_renders_tree() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "setup", "globals", "4"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(!result.stdout.trim().is_empty());
    assert!(
        result.stdout.lines().any(|line| line.starts_with("  ")),
        "{}",
        result.stdout
    );
}

/// `advanced` 15 stopped the X3600H's web interface for more than ten minutes (2026-12-17).
#[tokio::test(start_paused = true)]
async fn an_unoffered_page_of_the_older_web_control_is_not_read_without_a_terminal() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let result = run_in(environment, &["read", "setup", "audio", "15"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("--anyway"), "{}", result.stderr);
    assert_eq!(receivers[0].ajax_reads("audio", "15"), 0);
}

#[tokio::test(start_paused = true)]
async fn an_unoffered_page_of_the_older_web_control_is_read_after_a_yes_or_with_anyway() {
    let (receivers, mut environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    environment.answers = Some(Box::new(std::io::Cursor::new("y\n")));
    let result = run_in(environment, &["read", "setup", "audio", "15"]).await;
    assert!(
        result.stderr.contains("Read it anyway? [y/N]"),
        "{}",
        result.stderr
    );
    assert_eq!(receivers[0].ajax_reads("audio", "15"), 1);

    let (receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let result = run_in(environment, &["read", "setup", "audio", "15", "--anyway"]).await;
    assert!(
        !result.stderr.contains("Read it anyway"),
        "{}",
        result.stderr
    );
    assert_eq!(receivers[0].ajax_reads("audio", "15"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_no_leaves_the_unoffered_page_of_the_older_web_control_unread() {
    let (receivers, mut environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    environment.answers = Some(Box::new(std::io::Cursor::new("n\n")));
    let result = run_in(environment, &["read", "setup", "audio", "15"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert_eq!(receivers[0].ajax_reads("audio", "15"), 0);
}

/// The question came after the Telnet and HEOS connections were opened, and they stayed open
/// while it waited for an answer.
#[tokio::test(start_paused = true)]
async fn the_question_about_an_unoffered_page_comes_before_any_connection() {
    let (receivers, mut environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    environment.answers = Some(Box::new(std::io::Cursor::new("n\n")));
    let result = run_in(environment, &["read", "setup", "audio", "15"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(
        result.stderr.contains("Read it anyway? [y/N]"),
        "{}",
        result.stderr
    );
    assert_eq!(receivers[0].sent_lines(), Vec::new());
    assert_eq!(receivers[0].heos_connections_opened(), 0);
}

#[tokio::test(start_paused = true)]
async fn read_setup_json_nests_children() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "setup", "globals", "4"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let tree: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert!(tree["name"].is_string());
    assert!(tree["attributes"].is_object());
    assert!(tree["children"].is_array());
}

#[tokio::test(start_paused = true)]
async fn read_dirac_slots_lists_slots_on_x3800h() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "dirac-slots"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let slots: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert!(!slots.as_array().unwrap().is_empty(), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn read_dirac_slots_on_x3600h_is_refused() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let result = run_in(environment, &["read", "dirac-slots"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.starts_with("error: "), "{}", result.stderr);
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_all_state() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(snapshot["model"], "AVC-X3800H");
    assert!(snapshot["audio"].is_object());
    assert!(snapshot["sources"].is_object());
    assert!(snapshot["unrecognised"].is_array());
}

#[tokio::test(start_paused = true)]
async fn all_is_refused_for_reads_of_one_device() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["-d", "all", "read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Usage, "{}", result.stderr);
}

#[tokio::test(start_paused = true)]
async fn discover_lists_receivers() {
    let receiver = denon_core::SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let workspace = Workspace::new();
    let connector = Connector::new().with_heos_port(receiver.device_ports().heos);
    // No configuration file: discovery starts from the host on the command line.
    let result = run_in(workspace.environment(connector), &["discover", "127.0.0.1"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    // The sanitised player list keeps a placeholder address for the second model.
    assert_eq!(
        result.stdout,
        "PLAYER_NAME_1  Denon AVC-X3800H  127.0.0.1\nPLAYER_NAME_2  Denon AVR-X3600H  HOST_2\n"
    );
}

#[tokio::test(start_paused = true)]
async fn discover_json_carries_every_player_field() {
    let receiver = denon_core::SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let workspace = Workspace::new();
    let connector = Connector::new().with_heos_port(receiver.device_ports().heos);
    let result = run_in(
        workspace.environment(connector),
        &["--json", "discover", "127.0.0.1"],
    )
    .await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let players: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(players[0]["name"], "PLAYER_NAME_1");
    assert_eq!(players[0]["pid"], 1);
    assert_eq!(players[0]["version"], "3.139.173");
}

/// Real timers: the search waits on a UDP socket, which paused time would skip over.
const SEARCH_WAIT: std::time::Duration = std::time::Duration::from_millis(400);

fn searching_connector(receiver: &denon_core::SimulatedReceiver) -> Connector {
    Connector::new().with_ssdp(
        receiver.ssdp_address(),
        receiver.device_ports(),
        SEARCH_WAIT,
    )
}

#[tokio::test]
async fn discover_without_host_lists_and_prints_snippet() {
    let receiver = denon_core::SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let workspace = Workspace::new();
    let environment = workspace.environment(searching_connector(&receiver));
    let result = run_in(environment, &["discover"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let lines: Vec<&str> = result.stdout.lines().collect();
    assert!(lines[0].ends_with("  127.0.0.1"), "{}", result.stdout);
    assert!(lines[0].contains("AVC-X3800H"), "{}", result.stdout);
    let snippet = result.stdout.split_once("[[devices]]").expect("snippet").1;
    assert!(snippet.contains("host = \"127.0.0.1\""), "{snippet}");
}

#[tokio::test]
async fn discover_without_host_json() {
    let receiver = denon_core::SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let workspace = Workspace::new();
    let environment = workspace.environment(searching_connector(&receiver));
    let result = run_in(environment, &["--json", "discover"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let found: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(found[0]["host"], "127.0.0.1");
    assert_eq!(found[0]["model"], "AVC-X3800H");
    assert!(found[0]["name"].is_string());
    assert!(found[0].get("mac").is_none(), "{}", result.stdout);
}

#[tokio::test]
async fn discover_finds_nothing() {
    let silent = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let workspace = Workspace::new();
    let connector = Connector::new().with_ssdp(
        silent.local_addr().unwrap(),
        denon_core::DevicePorts::default(),
        SEARCH_WAIT,
    );
    let result = run_in(workspace.environment(connector), &["discover"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "No receivers found
"
    );
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_the_sound_mode_menu() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let menu = &snapshot["audio"]["sound_mode_menu"];
    assert_eq!(menu["category"], "MOV");
    let entries = menu["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 28);
    let active: Vec<&serde_json::Value> = entries
        .iter()
        .filter(|entry| entry["active"] == true)
        .collect();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0]["name"], "Multi Ch In");
    assert_eq!(active[0]["mode"], "MULTI CH IN");
    let unknown = entries
        .iter()
        .find(|entry| entry["name"] == "Multi In + Neural:X")
        .expect("listed");
    assert!(unknown["mode"].is_null());
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_the_sound_mode_menu() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in [
        "Sound mode category",
        "Multi Ch In (MULTI CH IN, active)",
        "Multi In + Neural:X (unknown)",
    ] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_the_dirac_layout_per_speaker_preset() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(
        snapshot["audio"]["dirac_layout_changed"],
        serde_json::json!({"1": false, "2": false})
    );

    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    let row = result
        .stdout
        .lines()
        .find(|line| {
            line.trim_start()
                .starts_with("Dirac layout changed, preset 1")
        })
        .unwrap_or_else(|| panic!("no row: {}", result.stdout));
    assert!(row.ends_with("no"), "{row}");
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_state_rows() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        result.stdout.contains("Maximum volume"),
        "{}",
        result.stdout
    );
    assert!(result.stdout.contains("Dynamic EQ"), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_the_device_identity() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let identity = &snapshot["identity"];
    assert_eq!(
        identity["firmware"]["AVR"], "6000-1060-0071-9831",
        "{identity}"
    );
    // The receiver sends its serial number only in an unsolicited `VIALL` burst.
    assert!(identity.get("serial").is_some(), "{identity}");
    assert!(identity["mac"].is_string(), "{identity}");
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_device_settings() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let device = &snapshot["device_settings"];
    assert_eq!(device["eco"], "AUTO", "{device}");
    assert_eq!(device["dimmer"], "DAR", "{device}");
    assert_eq!(device["auto_standby"], "OFF", "{device}");
    assert!(snapshot["audio"].get("audyssey_calibrated").is_some());
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_the_device_identity() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("Firmware AVR"), "{}", result.stdout);
    assert!(result.stdout.contains("Serial number"), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn now_playing_names_its_music_source() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("TuneIn"), "{}", result.stdout);
}

/// Text from the receiver reached the terminal raw, so a control sequence in
/// a title could clear the screen or recolour it.
#[tokio::test(start_paused = true)]
async fn control_characters_from_the_receiver_do_not_reach_the_terminal() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    receivers[0].set_now_playing_song("SONG\u{1b}[2J\u{7}");
    let result = run_in(environment, &["read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("SONG"), "{}", result.stdout);
    assert!(
        !result.stdout.contains(['\u{1b}', '\u{7}']),
        "{:?}",
        result.stdout
    );
}

/// A line break in a title split the row, and an 8-bit control
/// (CSI) passed.
#[tokio::test(start_paused = true)]
async fn a_title_with_a_line_break_stays_one_row() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    receivers[0].set_now_playing_song("FIRST\nSECOND\u{9b}2J");
    let result = run_in(environment, &["read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let song = result
        .stdout
        .lines()
        .find(|line| line.contains("Song"))
        .expect("song row");
    assert!(song.contains("FIRST SECOND"), "{:?}", result.stdout);
    assert!(!result.stdout.contains('\u{9b}'), "{:?}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn read_now_playing_without_heos_source_says_so() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(result.stdout, "Nothing playing\n");
}

#[tokio::test(start_paused = true)]
async fn now_playing_reports_heos_media_while_source_is_net() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["read", "now-playing"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(result.stdout.contains("SONG_TITLE"), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn read_speaker_map_lists_channels() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "speaker-map"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        result.stdout.contains("Active speakers"),
        "{}",
        result.stdout
    );
}

#[tokio::test(start_paused = true)]
async fn read_speaker_setup_reports_levels_and_distances() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "speaker-setup"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(report["unit"], "ms");
    let speakers = report["speakers"].as_array().expect("speakers");
    assert_eq!(speakers.len(), 6);
    let surround_left = speakers
        .iter()
        .find(|speaker| speaker["channel"] == "SL")
        .expect("SL listed");
    assert_eq!(surround_left["distance_raw"], 40);
    assert_eq!(surround_left["distance"], "4.0 ms");
    assert_eq!(report["crossovers"]["FRO"], 80);
    assert_eq!(report["tactile_transducer"]["low_pass_hz"], 80);
}

#[tokio::test(start_paused = true)]
async fn read_speaker_setup_text_lists_crossovers() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "speaker-setup"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in ["Speaker SL distance", "4.0 ms", "Crossover FRO", "80 Hz"] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

/// The read asked for nine more settings and printed none of them.
#[tokio::test(start_paused = true)]
async fn read_speaker_setup_reports_its_setup_values() {
    for (profile, lfe_distribution) in [
        (
            SimulatorProfile::X3800h,
            Some("FRO off, CEN off, SUR on, SBK off"),
        ),
        (SimulatorProfile::X3600h, None),
    ] {
        let (_receivers, environment, _workspace) = simulated(&[("Receiver", profile)]).await;
        let result = run_in(environment, &["--json", "read", "speaker-setup"]).await;
        assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
        let report: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
        let values = report["setup_values"].as_array().expect("setup values");
        let value = |name: &str| {
            let found = values.iter().find(|value| value["name"] == name)?;
            found["value"].as_str().map(str::to_owned)
        };
        assert_eq!(value("subwoofer_output").as_deref(), Some("LFE"));
        assert!(value("equalizer_curves").is_some());
        assert_eq!(value("lfe_distribution").as_deref(), lfe_distribution);
        assert_eq!(value("time_zone"), None, "part of the snapshot");
    }
}

#[tokio::test(start_paused = true)]
async fn read_speaker_setup_text_lists_its_setup_values() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "speaker-setup"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in ["Setup value lfe_low_pass", "Setup value speaker_outputs"] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

#[tokio::test(start_paused = true)]
async fn read_app_command_renders_each_answer() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(
        environment,
        &["--json", "read", "app-command", "GetAllZonePowerStatus"],
    )
    .await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let answers: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(answers.as_array().unwrap().len(), 1, "{}", result.stdout);
    assert!(answers[0]["name"].is_string());
}

#[tokio::test(start_paused = true)]
async fn read_app_command_refuses_a_setter_name() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "app-command", "SetAudyssey"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("SetAudyssey"), "{}", result.stderr);
    assert!(result.stdout.is_empty(), "{}", result.stdout);
}

/// Runs `watch` until `ready` holds for the output, then stops it the way Ctrl+C does.
async fn watch_until(
    environment: Environment,
    arguments_after_name: &[&str],
    inject: impl FnOnce(),
    ready: impl Fn(&str) -> bool,
) -> Run {
    let mut all: Vec<OsString> = vec!["denon".into()];
    all.extend(arguments_after_name.iter().map(OsString::from));
    let cli = arguments::parse(all).unwrap();
    let (stdout, stderr) = (SharedBuffer::default(), SharedBuffer::default());
    let (mut stdout_writer, mut stderr_writer) = (stdout.clone(), stderr.clone());
    let (stop_sender, stop_receiver) = tokio::sync::oneshot::channel::<()>();
    let stop = async move {
        let _ = stop_receiver.await;
    };
    let watching = run(
        cli,
        environment,
        stop,
        &mut stdout_writer,
        &mut stderr_writer,
    );
    let steering = async {
        let wait = async {
            // Events published before the watch subscribed are lost, so wait for the first one.
            while !stdout.text().contains("online") {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            inject();
            while !ready(&stdout.text()) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        tokio::time::timeout(WATCH_BUDGET, wait)
            .await
            .unwrap_or_else(|_| panic!("watch output never became ready: {}", stdout.text()));
        stop_sender.send(()).unwrap();
    };
    let (outcome, ()) = tokio::join!(watching, steering);
    Run {
        outcome,
        stdout: stdout.text(),
        stderr: stderr.text(),
    }
}

#[tokio::test(start_paused = true)]
async fn watch_streams_changes_until_stopped() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = watch_until(
        environment,
        &["watch"],
        || receivers[0].inject_line("MV45"),
        |text| text.contains(CHANGED_VOLUME),
    )
    .await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let line = result
        .stdout
        .lines()
        .find(|line| line.contains(CHANGED_VOLUME))
        .unwrap();
    assert!(line.ends_with("zone_volume  main  -35.0 dB"), "{line}");
}

#[tokio::test(start_paused = true)]
async fn watch_json_lines_carry_device_and_local_time() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = watch_until(
        environment,
        &["--json", "watch"],
        || receivers[0].inject_line("MV45"),
        |text| text.contains(CHANGED_VOLUME),
    )
    .await;
    let line = result
        .stdout
        .lines()
        .find(|line| line.contains(CHANGED_VOLUME))
        .unwrap();
    let value: serde_json::Value = serde_json::from_str(line).unwrap();
    assert_eq!(value["device"], "X3800h");
    assert_eq!(value["zone"], "main");
    assert_eq!(value["value"], "-35.0 dB");
    let time = value["time"].as_str().unwrap();
    assert!(time.parse::<jiff::Timestamp>().is_ok(), "{time}");
}

/// Sent by the receiver itself after a change of the speaker layout.
#[tokio::test(start_paused = true)]
async fn watch_shows_a_layout_change_that_puts_the_dirac_filters_at_risk() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let changed = "dirac_layout_changed  -  1: yes";
    let result = watch_until(
        environment,
        &["watch"],
        || receivers[0].inject_line("SSPRSPR1 NON"),
        |text| text.contains(changed),
    )
    .await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
}

#[tokio::test(start_paused = true)]
async fn watch_hides_unrecognised_by_default() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = watch_until(
        environment,
        &["watch"],
        || {
            receivers[0].inject_line("XYZZY");
            receivers[0].inject_line("MV45");
        },
        |text| text.contains(CHANGED_VOLUME),
    )
    .await;
    assert!(!result.stdout.contains("XYZZY"), "{}", result.stdout);
}

#[tokio::test(start_paused = true)]
async fn watch_shows_unrecognised_on_request() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = watch_until(
        environment,
        &["watch", "--unrecognised"],
        || receivers[0].inject_line("XYZZY"),
        |text| text.contains("XYZZY"),
    )
    .await;
    assert!(
        result.stdout.contains("unrecognised  -  XYZZY"),
        "{}",
        result.stdout
    );
}

#[tokio::test(start_paused = true)]
async fn watch_names_the_device_only_with_several() {
    let (receivers, environment, _workspace) = simulated(&[
        ("Living", SimulatorProfile::X3800h),
        ("Bedroom", SimulatorProfile::X3800h),
    ])
    .await;
    let result = watch_until(
        environment,
        &["--device", "all", "watch"],
        || receivers[1].inject_line("MV45"),
        |text| text.contains(CHANGED_VOLUME),
    )
    .await;
    assert!(
        result.stdout.contains("[Bedroom]  zone_volume"),
        "{}",
        result.stdout
    );
}

struct ClosedPipe;

impl std::io::Write for ClosedPipe {
    fn write(&mut self, _bytes: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn watch_ends_quietly_when_stdout_closes() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let cli = arguments::parse(["denon", "watch"].map(OsString::from)).unwrap();
    let stderr = SharedBuffer::default();
    let mut stderr_writer = stderr.clone();
    let outcome = tokio::time::timeout(
        WATCH_BUDGET,
        run(
            cli,
            environment,
            std::future::pending(),
            &mut ClosedPipe,
            &mut stderr_writer,
        ),
    )
    .await
    .expect("watch kept running after stdout closed");
    assert_eq!(outcome, Outcome::Success);
    assert_eq!(stderr.text(), "");
}

#[tokio::test(start_paused = true)]
async fn watch_reports_a_lost_connection_and_keeps_running() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let injected = std::cell::Cell::new(false);
    let result = watch_until(
        environment,
        &["watch"],
        || receivers[0].drop_connections(),
        |text| {
            let reconnected = text.matches("connection  -  online").count() >= 2;
            if reconnected && !injected.replace(true) {
                receivers[0].inject_line("MV45");
            }
            text.contains(CHANGED_VOLUME)
        },
    )
    .await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        result.stdout.contains("connection  -  waiting"),
        "{}",
        result.stdout
    );
}

#[tokio::test(start_paused = true)]
async fn watch_shows_current_state_after_events_were_skipped() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let burst = || {
        for round in 0..2 * denon_core::EVENT_CHANNEL_CAPACITY {
            let volume = if round % 2 == 0 { "MV40" } else { "MV45" };
            receivers[0].inject_line(volume);
        }
    };
    let result = watch_until(environment, &["watch"], burst, |text| {
        text.contains("  state  ")
    })
    .await;
    assert!(
        result.stdout.contains("events skipped"),
        "{}",
        result.stdout
    );
    assert!(
        result.stdout.contains("power on, volume"),
        "{}",
        result.stdout
    );
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_sound_details_with_availability() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let details = snapshot["audio"]["sound_details"]
        .as_array()
        .expect("sound details");
    assert_eq!(details.len(), 25);
    let detail = |name: &str| {
        details
            .iter()
            .find(|detail| detail["name"] == name)
            .unwrap_or_else(|| panic!("{name} listed"))
    };
    assert_eq!(detail("audio_delay")["value"], "0 ms");
    assert_eq!(detail("audio_delay")["availability"], "available");
    assert_eq!(detail("dialogue_enhancer")["value"], "off");
    assert_eq!(detail("dialogue_enhancer")["availability"], "not_available");
    assert_eq!(detail("restorer")["availability"], "not_adjustable");
    assert_eq!(detail("dynamic_compression")["value"], "off");
    assert_eq!(
        detail("dynamic_compression")["availability"],
        "not_available"
    );
    assert_eq!(detail("cinema_eq")["availability"], "available");
    assert_eq!(detail("imax_high_pass")["value"], "80 Hz");
    assert_eq!(detail("imax_subwoofer_output")["value"], "lfe");
    assert!(detail("headphone_eq")["availability"].is_null());
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_sound_details() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in [
        "Sound detail audio_delay",
        "0 ms (available)",
        "Sound detail auro_matic_strength",
    ] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

/// The detail queries were awaited one by one: 22 unanswered queries cost about 24 s before the
/// snapshot on a receiver without them.
#[tokio::test(start_paused = true)]
async fn read_snapshot_does_not_wait_per_unanswered_sound_detail() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3600h", SimulatorProfile::X3600h)]).await;
    let started = tokio::time::Instant::now();
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    let elapsed = started.elapsed();
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(elapsed < SNAPSHOT_WITHOUT_DETAILS, "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_device_details() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let settings = &snapshot["device_settings"];
    let details = settings["details"].as_array().expect("device details");
    assert_eq!(details.len(), 11);
    let detail = |name: &str| {
        details
            .iter()
            .find(|detail| detail["name"] == name)
            .unwrap_or_else(|| panic!("{name} listed"))["value"]
            .clone()
    };
    assert_eq!(detail("hdmi_audio_output"), "amplifier");
    assert_eq!(detail("input_mode"), "earc");
    assert_eq!(detail("bluetooth_output"), "with_speakers");
    assert_eq!(detail("bluetooth_headphones"), "disconnected");
    assert_eq!(detail("upscaler"), "off");
    assert_eq!(settings["services"]["airplay"], false);
    assert_eq!(settings["services"]["menu_lock"], false);
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_zone2_settings() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let settings = snapshot["zone2_settings"]
        .as_array()
        .expect("zone 2 settings");
    assert_eq!(settings.len(), 8);
    let setting = |name: &str| {
        settings
            .iter()
            .find(|setting| setting["name"] == name)
            .unwrap_or_else(|| panic!("{name} listed"))["value"]
            .clone()
    };
    assert_eq!(setting("hdmi_audio"), "through");
    assert_eq!(setting("channels"), "stereo");
    assert_eq!(setting("front_left"), "0.0 dB");
    assert_eq!(setting("auto_standby"), "2h");
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_zone2_settings() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in ["Zone 2 setting front_left", "Zone 2 setting hdmi_audio"] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_reports_setup_values() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let values = snapshot["setup_values"].as_array().expect("setup values");
    let value = |name: &str| {
        values
            .iter()
            .find(|value| value["name"] == name)
            .unwrap_or_else(|| panic!("{name} listed"))["value"]
            .clone()
    };
    // The X3800H sends the curves along with the equaliser's speakers.
    let curves = values
        .iter()
        .find(|value| value["name"] == "equalizer_curves");
    assert_eq!(curves, None, "part of `read speaker-setup`");
    assert_eq!(value("zone2_volume_limit"), "70");
    assert_eq!(value("hdmi_arc"), "on");
    assert_eq!(value("all_zone_stereo"), "off");
    assert_eq!(
        value("trigger_assignments"),
        "ZMA on, Z2S on, MO1 off, MO2 off, SAT/CBL on, BD on, GAME1 on"
    );
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_setup_values() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        result.stdout.contains("Setup value now_playing_display"),
        "{}",
        result.stdout
    );
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_text_lists_device_details() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    for expected in ["Device detail hdmi_audio_output", "amplifier", "AirPlay"] {
        assert!(
            result.stdout.contains(expected),
            "{expected}: {}",
            result.stdout
        );
    }
}

/// HEOS runs over a real loopback socket, so these tests use the real clock.
#[tokio::test]
async fn pause_sends_one_heos_command() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["pause"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_playback_requests(),
        ["player/set_play_state?pid=1&state=pause"]
    );
    assert_eq!(result.stdout, "HEOS playback: pause (confirmed)\n");
}

/// `previous` on a station reported success although HEOS did nothing.
#[tokio::test]
async fn next_and_previous_on_a_station_exit_refused() {
    for skip in ["next", "previous"] {
        let (receivers, environment, _workspace) =
            simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
        receivers[0].inject_line("SINET");
        let result = run_in(environment, &[skip]).await;
        assert_eq!(
            result.outcome,
            Outcome::Refused,
            "{skip}: {}",
            result.stdout
        );
        assert!(
            result.stderr.contains("not available for a station"),
            "{skip}: {}",
            result.stderr
        );
        assert!(receivers[0].heos_playback_requests().is_empty(), "{skip}");
    }
}

#[tokio::test]
async fn playback_on_another_source_exits_refused() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["play"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert_eq!(receivers[0].heos_connections_opened(), 0);
}

#[tokio::test]
async fn repeat_all_sends_on_all() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["repeat", "all", "--json"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_playback_requests(),
        ["player/set_play_mode?pid=1&repeat=on_all"]
    );
    assert_eq!(
        result.stdout,
        "{\"device\":\"X3800h\",\"command\":\"repeat all\",\"result\":\"confirmed\"}\n"
    );
}

#[tokio::test]
async fn shuffle_on_sends_shuffle_on() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["shuffle", "on"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_playback_requests(),
        ["player/set_play_mode?pid=1&shuffle=on"]
    );
}

/// The receiver plays no HEOS source; the HEOS module answers anyway.
#[tokio::test]
async fn playback_command_without_heos_session_uses_a_one_shot_link() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(receivers[0].heos_connections_opened(), 1);
}

/// The snapshot keeps what the state derives (Center Spread follows the
/// sound mode; the simulator plays MULTI CH IN, so it does not apply).
#[tokio::test(start_paused = true)]
async fn read_snapshot_keeps_center_spread_derived_from_the_sound_mode() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let details = snapshot["audio"]["sound_details"]
        .as_array()
        .expect("sound details");
    let center_spread = details
        .iter()
        .find(|detail| detail["name"] == "center_spread")
        .expect("center spread reported");
    assert_eq!(
        center_spread["availability"], "not_available",
        "{center_spread}"
    );
}

// The HEOS library: HEOS runs over a real loopback socket, so these tests use the real clock.

/// The library requests that played or queued an item.
fn played_from_library(receiver: &denon_core::SimulatedReceiver) -> Vec<String> {
    receiver
        .heos_library_requests()
        .into_iter()
        .filter(|request| request.starts_with("browse/play") || request.contains("add_to_queue"))
        .collect()
}

#[tokio::test]
async fn read_favourites_lists_numbered_entries() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_favourites(&["Morning", "Evening"]);
    let result = run_in(environment, &["read", "favourites"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(result.stdout, "1  Morning\n2  Evening\n");
}

#[tokio::test]
async fn read_favourites_as_json_carries_number_kind_and_total() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_favourites(&["Morning"]);
    let result = run_in(environment, &["--json", "read", "favourites"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "{\"items\":[{\"number\":1,\"name\":\"Morning\",\"kind\":\"station\"}],\"total\":1}\n"
    );
}

#[tokio::test]
async fn read_history_tracks_lists_the_tracks() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_history(&["Late"], &["First Song"]);
    let result = run_in(environment, &["read", "history", "tracks"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(result.stdout, "1  First Song\n");
}

#[tokio::test]
async fn a_name_with_a_line_break_stays_on_its_line() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_favourites(&["Two\nLines"]);
    let result = run_in(environment, &["read", "favourites"]).await;
    assert_eq!(result.stdout, "1  Two Lines\n", "{}", result.stderr);
}

#[tokio::test]
async fn play_favourite_off_net_is_refused_and_names_the_switch() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["play", "favourite", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(
        result.stderr.contains("--switch-to-net"),
        "{}",
        result.stderr
    );
    assert!(played_from_library(&receivers[0]).is_empty());
}

#[tokio::test]
async fn play_favourite_with_switch_to_net_starts_it() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_favourites(&["Morning", "Evening"]);
    let result = run_in(environment, &["play", "favourite", "2", "--switch-to-net"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        played_from_library(&receivers[0]),
        ["browse/play_preset?pid=1&preset=2"]
    );
    assert_eq!(result.stdout, "HEOS library: play Evening (confirmed)\n");
}

#[tokio::test]
async fn play_history_track_adds_it_to_the_queue() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_history(&[], &["First Song"]);
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play", "history", "tracks", "1"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        played_from_library(&receivers[0]),
        ["browse/add_to_queue?pid=1&sid=1026&cid=TRACKS&mid=track-1&aid=1"]
    );
}

#[tokio::test]
async fn play_history_without_a_kind_plays_a_station() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_history(&["Late"], &[]);
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play", "history", "1"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        played_from_library(&receivers[0]),
        ["browse/play_stream?pid=1&sid=1026&cid=STATIONS&mid=history-1&name=Late"]
    );
}

#[tokio::test]
async fn a_number_outside_the_list_is_refused_before_sending() {
    for number in ["0", "3"] {
        let (receivers, environment, _workspace) =
            simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
        receivers[0].set_heos_favourites(&["Morning", "Evening"]);
        receivers[0].inject_line("SINET");
        let result = run_in(environment, &["play", "favourite", number]).await;
        assert_eq!(
            result.outcome,
            Outcome::Refused,
            "{number}: {}",
            result.stdout
        );
        assert!(
            result.stderr.contains("2 entries"),
            "{number}: {}",
            result.stderr
        );
        assert!(played_from_library(&receivers[0]).is_empty(), "{number}");
    }
}

#[tokio::test]
async fn plain_play_still_resumes_playback() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_playback_requests(),
        ["player/set_play_state?pid=1&state=play"]
    );
    assert!(played_from_library(&receivers[0]).is_empty());
}

#[tokio::test]
async fn favourite_add_saves_what_plays() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["favourite", "add"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        receivers[0]
            .heos_library_requests()
            .contains(&"browse/set_service_option?option=19&pid=1".to_owned())
    );
    assert_eq!(result.stdout, "HEOS library: add favourite (confirmed)\n");
}

#[tokio::test]
async fn favourite_add_without_heos_playback_is_refused() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["favourite", "add"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(
        !receivers[0]
            .heos_library_requests()
            .iter()
            .any(|request| request.contains("set_service_option"))
    );
}

#[tokio::test]
async fn favourite_remove_takes_the_list_number() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_favourites(&["Morning", "Evening"]);
    let result = run_in(environment, &["favourite", "remove", "2"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(
        receivers[0]
            .heos_library_requests()
            .contains(&"browse/set_service_option?option=20&mid=favourite-2".to_owned())
    );
    assert_eq!(result.stdout, "HEOS library: remove Evening (confirmed)\n");
}

/// Off the HEOS source the refusal came only after reading the whole list over HEOS.
#[tokio::test]
async fn play_off_net_is_refused_before_any_heos_request() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["play", "favourite", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(
        result.stderr.contains("--switch-to-net"),
        "{}",
        result.stderr
    );
    assert_eq!(receivers[0].heos_connections_opened(), 0);
}

/// Beyond the first 100 entries the CLI said "the list has 100 entries" while `read` printed
/// "+ n more".
#[tokio::test]
async fn a_number_beyond_the_listed_entries_names_the_limit() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let names: Vec<String> = (1..=105)
        .map(|number| format!("Station {number}"))
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    receivers[0].set_heos_favourites(&names);
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play", "favourite", "101"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("first 100"), "{}", result.stderr);
    assert!(played_from_library(&receivers[0]).is_empty());
}

#[tokio::test(start_paused = true)]
async fn read_snapshot_names_zones_and_quick_selects() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["--json", "read", "snapshot"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let snapshot: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    let names = &snapshot["device_settings"]["names"];
    assert_eq!(names["main_zone"], "MAIN ZONE", "{names}");
    assert_eq!(names["quick_selects"][0]["slot"], 1, "{names}");
    assert_eq!(names["quick_selects"][0]["source"], "CBL/SAT", "{names}");
}

/// Searching HEOS music sources; real clock, as HEOS runs over loopback.
#[tokio::test]
async fn search_lists_numbered_hits() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(3, &["Jazz FM", "Smooth Jazz", "Talk"]);
    let result = run_in(environment, &["search", "tunein", "jazz"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(result.stdout, "1  Jazz FM\n2  Smooth Jazz\n");
}

/// A search without hits says "No hits"; "No entries" belongs to the library.
#[tokio::test]
async fn an_empty_search_says_no_hits() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(3, &["Talk"]);
    let result = run_in(environment, &["search", "tunein", "jazz"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "No hits
"
    );
}

#[tokio::test]
async fn search_as_json_carries_kind_and_total() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(3, &["Jazz FM"]);
    let result = run_in(environment, &["--json", "search", "TuneIn", "Jazz"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "{\"items\":[{\"number\":1,\"name\":\"Jazz FM\",\"kind\":\"station\"}],\"total\":1}\n"
    );
}

#[tokio::test]
async fn an_unknown_source_is_refused_with_the_known_names() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["search", "radio", "jazz"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("TuneIn"), "{}", result.stderr);
}

#[tokio::test]
async fn play_search_plays_hit_n_on_net() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(3, &["Jazz FM", "Smooth Jazz"]);
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play", "search", "tunein", "jazz", "2"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "HEOS library: play Smooth Jazz (confirmed)\n"
    );
    assert!(
        played_from_library(&receivers[0])
            .iter()
            .any(|request| request.contains("name=Smooth Jazz"))
    );
}

#[tokio::test]
async fn play_search_off_net_names_the_switch() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["play", "search", "tunein", "jazz", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(
        result.stderr.contains("--switch-to-net"),
        "{}",
        result.stderr
    );
    assert_eq!(receivers[0].heos_connections_opened(), 0);
}

#[tokio::test]
async fn play_search_in_a_source_without_search_is_refused() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(13, &["Song One"]);
    receivers[0].set_heos_service_refusing(13, false);
    receivers[0].inject_line("SINET");
    let result = run_in(
        environment,
        &["play", "search", "amazon", "song", "1", "--next"],
    )
    .await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("no search"), "{}", result.stderr);
}

#[tokio::test]
async fn a_hit_number_outside_is_refused_before_sending() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].set_heos_search_results(3, &["Jazz FM"]);
    receivers[0].inject_line("SINET");
    let result = run_in(environment, &["play", "search", "tunein", "jazz", "2"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(played_from_library(&receivers[0]).is_empty());
}

/// Amazon offered no search criteria without a sign-in (2026-11-15).
#[tokio::test]
async fn a_refusing_service_names_the_reason() {
    let (_receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    let result = run_in(environment, &["search", "amazon", "song"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(result.stderr.contains("HEOS app"), "{}", result.stderr);
}

fn queue_of(receiver: &denon_core::SimulatedReceiver, count: usize) {
    let songs: Vec<String> = (1..=count).map(|index| format!("S{index}")).collect();
    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
    receiver.set_heos_queue(&songs);
}

/// The numbers are the qids the edit commands take, and every page is read.
#[tokio::test]
async fn queue_lists_every_entry_numbered() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    queue_of(&receivers[0], 55);
    let result = run_in(environment, &["queue"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    let lines: Vec<&str> = result.stdout.lines().collect();
    assert_eq!(lines.len(), 55, "{}", result.stdout);
    assert_eq!(lines[0], " 1  S1 – ARTIST_NAME");
    assert_eq!(lines[54], "55  S55 – ARTIST_NAME");
}

#[tokio::test]
async fn queue_lists_as_json() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    queue_of(&receivers[0], 1);
    let result = run_in(environment, &["queue", "--json"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        result.stdout,
        "[{\"number\":1,\"song\":\"S1\",\"artist\":\"ARTIST_NAME\",\"album\":null}]\n"
    );
}

#[tokio::test]
async fn queue_move_sends_the_target_position() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    queue_of(&receivers[0], 4);
    let result = run_in(environment, &["queue", "move", "4", "1"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_queue_requests(),
        ["player/move_queue_item?pid=1&sqid=4&dqid=1"]
    );
    assert_eq!(result.stdout, "HEOS queue: move 4 to 1 (confirmed)\n");
}

#[tokio::test]
async fn queue_save_takes_the_name_as_typed() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    queue_of(&receivers[0], 2);
    let result = run_in(environment, &["queue", "save", "Rock & Roll"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert_eq!(
        receivers[0].heos_queue_requests(),
        ["player/save_queue?pid=1&name=Rock %26 Roll"]
    );
}

#[tokio::test]
async fn queue_clear_empties_the_queue() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    receivers[0].inject_line("SINET");
    queue_of(&receivers[0], 3);
    let result = run_in(environment, &["queue", "clear"]).await;
    assert_eq!(result.outcome, Outcome::Success, "{}", result.stderr);
    assert!(receivers[0].heos_queue().is_empty());
}

#[tokio::test]
async fn queue_edits_need_the_heos_source() {
    let (receivers, environment, _workspace) =
        simulated(&[("X3800h", SimulatorProfile::X3800h)]).await;
    queue_of(&receivers[0], 3);
    let result = run_in(environment, &["queue", "remove", "1"]).await;
    assert_eq!(result.outcome, Outcome::Refused, "{}", result.stdout);
    assert!(receivers[0].heos_queue_requests().is_empty());
}

#[test]
fn queue_numbers_start_at_one() {
    for arguments in [
        ["denon", "queue", "play", "0"],
        ["denon", "queue", "remove", "-1"],
    ] {
        assert!(arguments::parse(arguments.map(OsString::from)).is_err());
    }
}

/// The desktop refuses a blank playlist name; the CLI must not save one either.
#[test]
fn queue_save_needs_a_name() {
    for name in ["", "   "] {
        let arguments = ["denon", "queue", "save", name].map(OsString::from);
        assert!(arguments::parse(arguments).is_err(), "{name:?}");
    }
}
