//! The last step before the terminal: text from the receiver (titles, names, raw lines) goes out
//! through here, and a control sequence in it must not act on the terminal.

use std::io::{self, Write};

/// Shown in place of a control character.
const REPLACEMENT: u8 = b'?';
const DELETE: u8 = 0x7f;

/// Writes through to `W` with every ASCII control character except line feed and tab replaced.
/// JSON output is unchanged: serialisation escapes control characters already.
pub struct Printable<W>(pub W);

impl<W: Write> Write for Printable<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let cleaned: Vec<u8> = bytes
            .iter()
            .map(|&byte| if is_control(byte) { REPLACEMENT } else { byte })
            .collect();
        self.0.write_all(&cleaned)?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn is_control(byte: u8) -> bool {
    let kept = byte == b'\n' || byte == b'\t';
    (byte.is_ascii_control() || byte == DELETE) && !kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_text_line_breaks_and_tabs() {
        let mut written = Vec::new();
        Printable(&mut written)
            .write_all("Ä\tb\n\u{1b}[2J\r\u{7f}".as_bytes())
            .unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), "Ä\tb\n?[2J??");
    }
}
