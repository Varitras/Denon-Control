use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use denon_cli::Environment;
use denon_cli::connector::Connector;
use denon_cli::paths::Paths;
use denon_cli::settings::CONFIGURATION_EXAMPLE;
use denon_core::{DevicePorts, SimulatedReceiver, SimulatorProfile};
use tempfile::TempDir;

const SIMULATOR_HOST: &str = "127.0.0.1";

pub struct Workspace {
    pub folder: TempDir,
}

impl Workspace {
    pub fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
        }
    }

    pub fn configuration_path(&self) -> PathBuf {
        self.folder.path().join("config.toml")
    }

    // Each test crate compiles this module on its own; not every one uses every helper.
    #[allow(dead_code)]
    pub fn write_example_configuration(&self) -> PathBuf {
        let path = self.configuration_path();
        std::fs::write(&path, CONFIGURATION_EXAMPLE).unwrap();
        path
    }

    #[allow(dead_code)]
    pub fn environment(&self, connector: Connector) -> Environment {
        Environment {
            paths: Paths {
                base_folder: self.folder.path().to_path_buf(),
            },
            connector,
            answers: None,
        }
    }
}

/// Output that stays readable after the run has borrowed it as a `Write`.
#[allow(dead_code)]
#[derive(Clone, Default)]
pub struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    #[allow(dead_code)]
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for SharedBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// One simulator per `(device name, profile)`, a `config.toml` naming them all, and a connector
/// that reaches each by its simulator ports.
#[allow(dead_code)]
pub async fn simulated(
    profiles: &[(&str, SimulatorProfile)],
) -> (Vec<SimulatedReceiver>, Environment, Workspace) {
    let workspace = Workspace::new();
    let mut receivers = Vec::new();
    let mut ports = std::collections::BTreeMap::<String, DevicePorts>::new();
    let mut configuration = String::new();
    for (name, profile) in profiles {
        let receiver = SimulatedReceiver::start(*profile).await;
        ports.insert((*name).to_owned(), receiver.device_ports());
        configuration.push_str(&format!(
            "[[devices]]\nname = \"{name}\"\nhost = \"{SIMULATOR_HOST}\"\n\n"
        ));
        receivers.push(receiver);
    }
    std::fs::write(workspace.configuration_path(), configuration).unwrap();
    let environment = workspace.environment(Connector::with_ports(ports));
    (receivers, environment, workspace)
}
