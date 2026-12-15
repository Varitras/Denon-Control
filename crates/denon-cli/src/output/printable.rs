//! The last step before the terminal: text from the receiver (titles, names, raw lines) goes out
//! through here, and a control sequence in it must not act on the terminal.

use std::io::{self, Write};

/// Shown in place of a control character.
const REPLACEMENT: char = '?';

/// Writes through to `W` with every control character (C0, DEL and the 8-bit C1 set) except
/// line feed and tab replaced. JSON output goes through here too: serialisation escapes C0
/// control characters itself, but DEL and the C1 set reach this writer raw and become `?`.
/// Formatting hands over whole strings, so no character is split across two writes.
pub struct Printable<W>(pub W);

impl<W: Write> Write for Printable<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let cleaned: String = String::from_utf8_lossy(bytes)
            .chars()
            .map(|character| {
                if is_control(character) {
                    REPLACEMENT
                } else {
                    character
                }
            })
            .collect();
        self.0.write_all(cleaned.as_bytes())?;
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

fn is_control(character: char) -> bool {
    let kept = character == '\n' || character == '\t';
    character.is_control() && !kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_text_line_breaks_and_tabs() {
        let mut written = Vec::new();
        Printable(&mut written)
            .write_all("Ä\tb\n\u{1b}[2J\r\u{7f}\u{9b}".as_bytes())
            .unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), "Ä\tb\n?[2J???");
    }

    #[test]
    fn json_keeps_its_escapes_and_loses_del_and_c1() {
        let mut written = Vec::new();
        serde_json::to_writer(Printable(&mut written), &"a\u{1b}b\u{7f}c\u{9b}d").unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), "\"a\\u001bb?c?d\"");
    }
}
