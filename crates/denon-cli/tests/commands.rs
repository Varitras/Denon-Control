mod common;

use std::ffi::OsString;

use common::Workspace;
use denon_cli::paths::Paths;
use denon_cli::{Environment, Outcome, arguments, run};

struct Run {
    outcome: Outcome,
    stdout: String,
    stderr: String,
}

async fn run_with(workspace: &Workspace, arguments_after_name: &[&str]) -> Run {
    let mut all: Vec<OsString> = vec!["denon".into()];
    all.extend(arguments_after_name.iter().map(OsString::from));
    let cli = arguments::parse(all).unwrap();
    let environment = Environment {
        paths: Paths {
            base_folder: workspace.folder.path().to_path_buf(),
        },
    };
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let outcome = run(
        cli,
        environment,
        std::future::pending(),
        &mut stdout,
        &mut stderr,
    )
    .await;
    Run {
        outcome,
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
    }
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
