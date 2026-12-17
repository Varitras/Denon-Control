use std::borrow::Cow;
use std::io::{self, Write};

use serde::Serialize;

pub(super) const UNKNOWN: &str = "-";
pub(super) const INDENT: &str = "  ";
pub(super) const LABEL_GAP: &str = "  ";

pub(super) type Rows = Vec<(String, String)>;

pub(super) fn row(label: impl Into<String>, value: impl Into<String>) -> (String, String) {
    (label.into(), value.into())
}

pub(super) fn or_unknown(value: Option<String>) -> String {
    value.unwrap_or_else(|| UNKNOWN.to_owned())
}

/// Label column padded to the longest label of the block.
pub(super) fn write_rows(stdout: &mut impl Write, rows: &[(String, String)]) -> io::Result<()> {
    let width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
    for (label, value) in rows {
        let value = one_line(value);
        writeln!(stdout, "{INDENT}{label:<width$}{LABEL_GAP}{value}")?;
    }
    Ok(())
}

/// A row or a watch line is one line: a line break inside a value from the receiver (a title,
/// a name) would split it.
pub(super) fn one_line(value: &str) -> Cow<'_, str> {
    if value.contains(LINE_BREAK) {
        return Cow::Owned(value.replace(LINE_BREAK, " "));
    }
    Cow::Borrowed(value)
}

const LINE_BREAK: char = '\n';

pub(super) fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

pub(super) fn yes_no(yes: bool) -> String {
    if yes { "yes" } else { "no" }.to_owned()
}

pub(super) fn on_standby(on: bool) -> String {
    if on { "on" } else { "standby" }.to_owned()
}

/// Dirac slot 0 means the filter is off.
pub(super) fn dirac_slot(slot: u8) -> String {
    match slot {
        0 => "off".to_owned(),
        slot => format!("slot {slot}"),
    }
}

/// A sleep timer of 0 minutes means it is off.
pub(super) fn sleep_minutes(minutes: u16) -> String {
    match minutes {
        0 => "off".to_owned(),
        minutes => format!("{minutes} min"),
    }
}

pub(super) fn decibels(value: f32) -> String {
    format!("{value:.1} dB")
}

pub fn write_json(stdout: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *stdout, value)?;
    writeln!(stdout)
}

pub(super) fn joined(parts: &[Option<&str>]) -> String {
    let present: Vec<&str> = parts.iter().copied().flatten().collect();
    present.join(", ")
}
