use std::io::{self, Write};

use denon_core::{ChannelCell, ChannelPresence, SpeakerMap};
use serde::Serialize;

use super::layout::{Rows, UNKNOWN, row, write_json, write_rows};

#[derive(Debug, Serialize)]
struct CellReport {
    label: &'static str,
    index: u8,
    row: u8,
    column: u8,
    active: bool,
}

#[derive(Debug, Serialize)]
pub struct SpeakerMapReport {
    input_signal: Vec<CellReport>,
    active_speakers: Vec<CellReport>,
    skipped_entries: usize,
}

fn cell_reports(cells: &[ChannelCell]) -> Vec<CellReport> {
    cells
        .iter()
        .map(|cell| CellReport {
            label: cell.label,
            index: cell.index,
            row: cell.row,
            column: cell.column,
            active: cell.presence == ChannelPresence::Active,
        })
        .collect()
}

impl From<&SpeakerMap> for SpeakerMapReport {
    fn from(map: &SpeakerMap) -> Self {
        Self {
            input_signal: cell_reports(&map.input_signal),
            active_speakers: cell_reports(&map.active_speakers),
            skipped_entries: map.skipped_entries,
        }
    }
}

fn labels(cells: &[CellReport], active: bool) -> String {
    let wanted: Vec<&str> = cells
        .iter()
        .filter(|cell| cell.active == active)
        .map(|cell| cell.label)
        .collect();
    if wanted.is_empty() {
        return UNKNOWN.to_owned();
    }
    wanted.join(" ")
}

impl SpeakerMapReport {
    pub(super) fn rows(&self) -> Rows {
        let mut rows = vec![
            row("Input signal", labels(&self.input_signal, true)),
            row("Active speakers", labels(&self.active_speakers, true)),
            row("Idle speakers", labels(&self.active_speakers, false)),
        ];
        if self.skipped_entries > 0 {
            rows.push(row("Skipped entries", self.skipped_entries.to_string()));
        }
        rows
    }
}

pub fn write_speaker_map(stdout: &mut impl Write, map: &SpeakerMap, json: bool) -> io::Result<()> {
    let report = SpeakerMapReport::from(map);
    if json {
        return write_json(stdout, &report);
    }
    write_rows(stdout, &report.rows())
}
