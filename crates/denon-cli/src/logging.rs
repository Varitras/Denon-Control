use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use tracing_subscriber::filter::LevelFilter;

const ROLL_THRESHOLD_BYTES: u64 = 1_048_576;
const ROLLED_SUFFIX: &str = ".1";

/// Appends to the log file; a file above the threshold at start is first moved aside, so the
/// log stays bounded without a background task.
pub fn init(log_path: &Path, verbose: bool) -> io::Result<()> {
    roll_if_large(log_path)?;
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let level = if verbose {
        LevelFilter::DEBUG
    } else {
        LevelFilter::INFO
    };
    tracing_subscriber::fmt()
        .with_writer(Arc::new(file))
        .with_ansi(false)
        .with_max_level(level)
        .try_init()
        .map_err(io::Error::other)
}

fn roll_if_large(log_path: &Path) -> io::Result<()> {
    let size = match fs::metadata(log_path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if size <= ROLL_THRESHOLD_BYTES {
        return Ok(());
    }
    fs::rename(log_path, rolled_path(log_path))
}

fn rolled_path(log_path: &Path) -> PathBuf {
    let mut name = OsString::from(log_path.as_os_str());
    name.push(ROLLED_SUFFIX);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_log_is_rolled_once() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("denon.log");
        let rolled = folder.path().join("denon.log.1");
        fs::write(&rolled, b"older").unwrap();
        let content = vec![b'x'; ROLL_THRESHOLD_BYTES as usize + 1];
        fs::write(&log, &content).unwrap();

        roll_if_large(&log).unwrap();

        assert_eq!(fs::read(&rolled).unwrap(), content);
        assert!(!log.exists());
    }

    #[test]
    fn small_or_missing_log_stays() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("denon.log");
        roll_if_large(&log).unwrap();
        fs::write(&log, b"small").unwrap();
        roll_if_large(&log).unwrap();
        assert!(log.exists());
        assert!(!folder.path().join("denon.log.1").exists());
    }
}
