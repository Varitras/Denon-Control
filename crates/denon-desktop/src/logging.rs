//! The log file next to the executable, rolled at start (see `open_log`).

use std::io;
use std::path::Path;
use std::sync::Arc;

use denon_core::files::open_log;
use tracing_subscriber::filter::LevelFilter;

pub const LOG_FILE: &str = "denon-desktop.log";

/// Routes tracing output to the log file at `path`.
pub fn init(path: &Path) -> io::Result<()> {
    let file = open_log(path)?;
    tracing_subscriber::fmt()
        .with_writer(Arc::new(file))
        .with_ansi(false)
        .with_max_level(LevelFilter::INFO)
        .try_init()
        .map_err(io::Error::other)
}
