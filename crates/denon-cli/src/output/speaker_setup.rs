//! `read speaker-setup` and the `watch` text of speaker setup changes.

use std::collections::BTreeMap;
use std::io::{self, Write};

use denon_core::{Channel, SpeakerLayout, SpeakerSetup, SpeakerSetupLine};
use serde::Serialize;

use super::layout::{Rows, decibels, on_off, or_unknown, row, write_json, write_rows};

#[derive(Debug, Serialize)]
struct SpeakerReport {
    channel: &'static str,
    level_db: Option<f32>,
    distance_raw: Option<u16>,
    /// With the unit of the Web Control distances page; `None` without that page.
    distance: Option<String>,
}

#[derive(Debug, Serialize)]
struct TactileTransducerReport {
    on: Option<bool>,
    level_db: Option<i8>,
    low_pass_hz: Option<u16>,
}

/// The present speakers in the layout's order (every reported channel without a layout).
#[derive(Debug, Serialize)]
struct SpeakerSetupReport {
    unit: Option<&'static str>,
    configuration: BTreeMap<String, String>,
    speakers: Vec<SpeakerReport>,
    crossovers: BTreeMap<&'static str, u16>,
    tactile_transducer: TactileTransducerReport,
}

impl SpeakerSetupReport {
    fn new(setup: &SpeakerSetup, layout: Option<&SpeakerLayout>) -> Self {
        let speakers = setup
            .present_channels(layout)
            .into_iter()
            .map(|channel| {
                let key = Channel::Known(channel);
                let distance_raw = setup.distances.get(&key).copied();
                SpeakerReport {
                    channel: channel.token(),
                    level_db: setup.levels.get(&key).map(|level| level.decibels()),
                    distance_raw,
                    distance: distance_raw
                        .zip(layout)
                        .map(|(raw, layout)| distance(raw, layout)),
                }
            })
            .collect();
        let tactile = setup.tactile_transducer;
        Self {
            unit: layout.map(|layout| layout.unit.symbol()),
            configuration: setup.configuration.clone(),
            speakers,
            crossovers: setup
                .crossovers
                .iter()
                .map(|(group, hertz)| (group.token(), *hertz))
                .collect(),
            tactile_transducer: TactileTransducerReport {
                on: tactile.on,
                level_db: tactile.level,
                low_pass_hz: tactile.low_pass,
            },
        }
    }

    fn rows(&self) -> Rows {
        let mut rows: Rows = self
            .configuration
            .iter()
            .map(|(name, value)| row(format!("Configuration {name}"), value))
            .collect();
        for speaker in &self.speakers {
            rows.push(row(
                format!("Speaker {} level", speaker.channel),
                or_unknown(speaker.level_db.map(decibels)),
            ));
            let raw = speaker.distance_raw.map(|raw| format!("{raw} (raw)"));
            rows.push(row(
                format!("Speaker {} distance", speaker.channel),
                or_unknown(speaker.distance.clone().or(raw)),
            ));
        }
        for (group, hertz) in &self.crossovers {
            rows.push(row(format!("Crossover {group}"), hertz_text(*hertz)));
        }
        let tactile = &self.tactile_transducer;
        rows.push(row(
            "Tactile transducer",
            or_unknown(tactile.on.map(on_off)),
        ));
        rows.push(row(
            "Tactile transducer level",
            or_unknown(tactile.level_db.map(|level| decibels(f32::from(level)))),
        ));
        rows.push(row(
            "Tactile transducer low-pass",
            or_unknown(tactile.low_pass_hz.map(hertz_text)),
        ));
        rows
    }
}

pub fn write_speaker_setup(
    stdout: &mut impl Write,
    setup: &SpeakerSetup,
    layout: Option<&SpeakerLayout>,
    json: bool,
) -> io::Result<()> {
    let report = SpeakerSetupReport::new(setup, layout);
    if json {
        return write_json(stdout, &report);
    }
    write_rows(stdout, &report.rows())
}

/// `<what> <value>` for `watch`; distances raw, the unit is not part of the line.
pub fn speaker_setup_text(line: &SpeakerSetupLine) -> String {
    match line {
        SpeakerSetupLine::Configuration { name, value } => format!("configuration {name} {value}"),
        SpeakerSetupLine::Level { channel, level } => {
            format!("level {channel} {}", decibels(level.decibels()))
        }
        SpeakerSetupLine::Distance { channel, raw } => format!("distance {channel} {raw}"),
        SpeakerSetupLine::Crossover { group, hertz } => {
            format!("crossover {} {}", group.token(), hertz_text(*hertz))
        }
        SpeakerSetupLine::TactileTransducerOn(on) => format!("tactile_transducer {}", on_off(*on)),
        SpeakerSetupLine::TactileTransducerLevel(level) => {
            format!("tactile_transducer_level {}", decibels(f32::from(*level)))
        }
        SpeakerSetupLine::TactileTransducerLowPass(hertz) => {
            format!("tactile_transducer_low_pass {}", hertz_text(*hertz))
        }
    }
}

fn distance(raw: u16, layout: &SpeakerLayout) -> String {
    let unit = layout.unit;
    let decimals = unit.decimals();
    format!("{:.decimals$} {}", unit.value(raw), unit.symbol())
}

fn hertz_text(hertz: u16) -> String {
    format!("{hertz} Hz")
}
