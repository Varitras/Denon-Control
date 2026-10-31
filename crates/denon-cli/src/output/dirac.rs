use std::io::{self, Write};

use denon_core::DiracSlot;
use serde::Serialize;

use super::layout::{INDENT, decibels, one_line, write_json};

#[derive(Debug, Serialize)]
struct DiracChannelReport {
    index: u8,
    gain_db: f64,
    delay_ms: f64,
}

#[derive(Debug, Serialize)]
struct DiracSlotReport {
    index: u8,
    name: String,
    filter_type: String,
    channels: Vec<DiracChannelReport>,
}

impl From<&DiracSlot> for DiracSlotReport {
    fn from(slot: &DiracSlot) -> Self {
        Self {
            index: slot.index,
            name: slot.name.clone(),
            filter_type: slot.filter_type.clone(),
            channels: slot
                .gains_delays
                .iter()
                .map(|channel| DiracChannelReport {
                    index: channel.index,
                    gain_db: channel.gain_db,
                    delay_ms: channel.delay_ms,
                })
                .collect(),
        }
    }
}

pub fn write_dirac_slots(
    stdout: &mut impl Write,
    slots: &[DiracSlot],
    json: bool,
) -> io::Result<()> {
    let reports: Vec<DiracSlotReport> = slots.iter().map(DiracSlotReport::from).collect();
    if json {
        return write_json(stdout, &reports);
    }
    for slot in &reports {
        writeln!(
            stdout,
            "Slot {}: {} ({})",
            slot.index,
            one_line(&slot.name),
            one_line(&slot.filter_type)
        )?;
        for channel in &slot.channels {
            writeln!(
                stdout,
                "{INDENT}channel {}: {}, {:.2} ms",
                channel.index,
                decibels(channel.gain_db as f32),
                channel.delay_ms
            )?;
        }
    }
    Ok(())
}
