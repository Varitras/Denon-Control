use std::io;
use std::path::{Path, PathBuf};

use denon_core::files::{self, CONFIGURATION_FILE};

const LOG_FILE: &str = "denon.log";

/// Portable layout: configuration and log live next to the executable. This is the only place
/// that computes file locations.
#[derive(Debug, Clone)]
pub struct Paths {
    pub base_folder: PathBuf,
}

impl Paths {
    pub fn from_executable() -> io::Result<Self> {
        Ok(Self {
            base_folder: files::executable_folder()?,
        })
    }

    pub fn configuration(&self, override_path: Option<&Path>) -> PathBuf {
        match override_path {
            Some(path) => path.to_path_buf(),
            None => self.base_folder.join(CONFIGURATION_FILE),
        }
    }

    pub fn log(&self) -> PathBuf {
        self.base_folder.join(LOG_FILE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn override_wins_over_default() {
        let paths = Paths {
            base_folder: PathBuf::from("base"),
        };
        assert_eq!(
            paths.configuration(None),
            PathBuf::from("base").join("config.toml")
        );
        assert_eq!(
            paths.configuration(Some(Path::new("other.toml"))),
            PathBuf::from("other.toml")
        );
        assert_eq!(paths.log(), PathBuf::from("base").join("denon.log"));
    }
}
