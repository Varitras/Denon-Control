//! Captures what a test writes to the log.

use std::io;
use std::sync::{Arc, Mutex};

/// What the log received while `run` ran.
pub(crate) fn logged(run: impl FnOnce()) -> String {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let writer = Arc::clone(&buffer);
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || LogBuffer(Arc::clone(&writer)))
        .finish();
    tracing::subscriber::with_default(subscriber, run);
    let bytes = buffer.lock().expect("log buffer").clone();
    String::from_utf8(bytes).expect("log text")
}

struct LogBuffer(Arc<Mutex<Vec<u8>>>);

impl io::Write for LogBuffer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().expect("log buffer").extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
