use std::io;
use std::path::Path;
use std::sync::Arc;

use denon_core::files::open_log;

use tracing_subscriber::filter::LevelFilter;

/// Routes tracing output to the log file, rolled at start (see `open_log`).
pub fn init(log_path: &Path, verbose: bool) -> io::Result<()> {
    let file = open_log(log_path)?;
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
