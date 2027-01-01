//! Portable file rules shared by the applications: configuration loading with distinct
//! failure kinds, and the append-only log file, rolled at start above a threshold.

use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::{Configuration, Error};

mod edit;

pub use edit::{
    ConfigurationEditError, DeviceChange, HostAddresses, NameProblem, apply_changes, backup_file,
    check_device_name, configuration_snippet, create_configuration, plan_addition, plan_changes,
    remove_device, rename_device,
};

pub const CONFIGURATION_FILE: &str = "config.toml";

/// A valid two-device configuration, shown to users whose file is missing.
pub const CONFIGURATION_EXAMPLE: &str = r#"[[devices]]
name = "Living room"
host = "192.0.2.10"

[[devices]]
name = "Bedroom"
host = "192.0.2.11"
"#;

/// serde's messages about a wrong value: `invalid type: string "…", expected a sequence`.
const WRONG_VALUE_PREFIXES: [&str; 2] = ["invalid type: ", "invalid value: "];
const EXPECTED: &str = ", expected ";
const VALUE_QUOTES: [char; 2] = ['"', '`'];

/// `message` with what kind of value was found and expected, but without the value.
fn without_value(message: &str) -> String {
    let names_a_value = WRONG_VALUE_PREFIXES
        .iter()
        .any(|prefix| message.starts_with(prefix));
    let parts = message.rsplit_once(EXPECTED).filter(|_| names_a_value);
    let Some((found, expected)) = parts else {
        return message.to_owned();
    };
    let kind = found.split(VALUE_QUOTES).next().unwrap_or_default();
    format!("{}{EXPECTED}{expected}", kind.trim_end())
}

/// A TOML error in `text` as its position and reason. The parsers' own text quotes the line or
/// the value, which can be a MAC address or a receiver's address, and these texts end up in
/// logs.
pub fn toml_problem(text: &str, message: &str, span: Option<Range<usize>>) -> String {
    let message = without_value(message);
    let Some(before) = span.and_then(|span| text.get(..span.start)) else {
        return message;
    };
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .unwrap_or_default()
        .chars()
        .count()
        + 1;
    format!("line {line}, column {column}: {message}")
}

const ROLL_THRESHOLD_BYTES: u64 = 1_048_576;
const ROLLED_SUFFIX: &str = ".1";

/// Why a configuration file could not be used; each kind needs a different message.
#[derive(Debug)]
pub enum ConfigurationLoadError {
    Missing { path: PathBuf },
    Unreadable { path: PathBuf, error: io::Error },
    Invalid { path: PathBuf, error: Error },
}

impl fmt::Display for ConfigurationLoadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { path } => write!(formatter, "{} does not exist", path.display()),
            Self::Unreadable { path, error } => {
                write!(formatter, "cannot read {}: {error}", path.display())
            }
            Self::Invalid { path, error } => {
                write!(formatter, "{} is invalid: {error}", path.display())
            }
        }
    }
}

/// The folder of the running executable, where portable applications keep their files.
pub fn executable_folder() -> io::Result<PathBuf> {
    let executable = std::env::current_exe()?;
    let folder = executable
        .parent()
        .ok_or_else(|| io::Error::new(ErrorKind::NotFound, "executable has no parent folder"))?;
    Ok(folder.to_path_buf())
}

/// Reads and parses the configuration file at `path`.
pub fn load_configuration(path: &Path) -> Result<Configuration, ConfigurationLoadError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(ConfigurationLoadError::Missing {
                path: path.to_path_buf(),
            });
        }
        Err(error) => {
            return Err(ConfigurationLoadError::Unreadable {
                path: path.to_path_buf(),
                error,
            });
        }
    };
    Configuration::from_toml(&text).map_err(|error| ConfigurationLoadError::Invalid {
        path: path.to_path_buf(),
        error,
    })
}

/// Opens the log for appending; a file above the threshold is first moved aside to
/// `<name>.1`. Checked once when the program starts: no background task, so the file can grow
/// beyond the threshold during a run.
pub fn open_log(path: &Path) -> io::Result<File> {
    roll_if_large(path)?;
    OpenOptions::new().create(true).append(true).open(path)
}

fn roll_if_large(path: &Path) -> io::Result<()> {
    let size = match fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if size <= ROLL_THRESHOLD_BYTES {
        return Ok(());
    }
    fs::rename(path, rolled_path(path))
}

fn rolled_path(path: &Path) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(ROLLED_SUFFIX);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toml_problem_names_line_and_column_but_not_the_text() {
        let text = "a = 1\nmäc = \"secret\"\n";
        let start = text.find("\"secret").unwrap();
        assert_eq!(
            toml_problem(text, "bad value", Some(start..start + 8)),
            "line 2, column 7: bad value"
        );
        assert_eq!(toml_problem(text, "bad value", None), "bad value");
    }

    #[test]
    fn missing_configuration_is_missing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        let error = load_configuration(&path).unwrap_err();
        assert!(
            matches!(error, ConfigurationLoadError::Missing { path: ref reported } if *reported == path)
        );
    }

    #[test]
    fn folder_as_configuration_is_unreadable_not_missing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::create_dir(&path).unwrap();
        let error = load_configuration(&path).unwrap_err();
        assert!(
            matches!(error, ConfigurationLoadError::Unreadable { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn invalid_toml_is_invalid() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, "[[devices]\nnot toml").unwrap();
        let error = load_configuration(&path).unwrap_err();
        assert!(
            matches!(error, ConfigurationLoadError::Invalid { .. }),
            "{error:?}"
        );
    }

    #[test]
    fn valid_configuration_loads() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, CONFIGURATION_EXAMPLE).unwrap();
        assert_eq!(load_configuration(&path).unwrap().devices.len(), 2);
    }

    #[test]
    fn large_log_is_rolled_once() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("denon.log");
        let rolled = folder.path().join("denon.log.1");
        fs::write(&rolled, b"older").unwrap();
        let content = vec![b'x'; ROLL_THRESHOLD_BYTES as usize + 1];
        fs::write(&log, &content).unwrap();

        drop(open_log(&log).unwrap());

        assert_eq!(fs::read(&rolled).unwrap(), content);
        assert_eq!(fs::read(&log).unwrap(), b"");
    }

    #[test]
    fn small_or_missing_log_stays() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("denon.log");
        drop(open_log(&log).unwrap());
        fs::write(&log, b"small").unwrap();
        drop(open_log(&log).unwrap());
        assert_eq!(fs::read(&log).unwrap(), b"small");
        assert!(!folder.path().join("denon.log.1").exists());
    }
}
