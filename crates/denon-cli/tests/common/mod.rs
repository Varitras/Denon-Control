use std::path::PathBuf;

use denon_cli::settings::CONFIGURATION_EXAMPLE;
use tempfile::TempDir;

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

    // Each test crate compiles this module on its own; binary.rs does not need the example file.
    #[allow(dead_code)]
    pub fn write_example_configuration(&self) -> PathBuf {
        let path = self.configuration_path();
        std::fs::write(&path, CONFIGURATION_EXAMPLE).unwrap();
        path
    }
}
