//! `read speaker-setup` and the `watch` text of speaker setup changes.

use std::collections::BTreeMap;
use std::io::{self, Write};

use denon_core::{
    Channel, CrossoverSetting, QueryTarget, SetupValue, SetupValueKind, SpeakerLayout,
    SpeakerSetup, SpeakerSetupLine, SpeakerSetupRead, is_speaker_setup_value,
};
use serde::Serialize;

use super::layout::{Rows, decibels, on_off, or_unknown, row, write_json, write_rows};
use super::setup_value::setup_value_text;
use super::snapshot::NamedValueReport;

#[derive(Debug, Serialize)]
struct SpeakerReport {
    channel: &'static str,
    level_db: Option<f32>,
    distance_raw: Option<u16>,
    /// With the unit of the Web Control distances page; `None` without that page or in feet of
    /// an unknown ratio.
    distance: Option<String>,
}

/// Hertz as a number, Full Band as `"full_band"`.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(untagged)]
enum CrossoverReport {
    Hertz(u16),
    Text(&'static str),
}

const FULL_BAND: &str = "full_band";

impl From<CrossoverSetting> for CrossoverReport {
    fn from(setting: CrossoverSetting) -> Self {
        match setting {
            CrossoverSetting::Hertz(hertz) => Self::Hertz(hertz),
            CrossoverSetting::FullBand => Self::Text(FULL_BAND),
        }
    }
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
    surround_back_count: Option<String>,
    speakers: Vec<SpeakerReport>,
    /// As the speakers play them (`SpeakerSetup::present_crossovers`), not as stored.
    crossovers: BTreeMap<&'static str, CrossoverReport>,
    tactile_transducer: TactileTransducerReport,
    /// What the read answered; the groups of every speaker the receiver knows, present or not.
    setup_values: Vec<NamedValueReport>,
}

impl SpeakerSetupReport {
    fn new(
        setup: &SpeakerSetup,
        setup_values: &BTreeMap<SetupValueKind, SetupValue>,
        read: &SpeakerSetupRead,
    ) -> Self {
        let layout = read.layout.as_ref();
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
                        .and_then(|(raw, layout)| distance(raw, layout)),
                }
            })
            .collect();
        let output = SetupValueKind::SubwooferOutput;
        let subwoofer_output = setup_values
            .get(&output)
            .filter(|_| is_answered(read, output))
            .and_then(SetupValue::single);
        let tactile = setup.tactile_transducer;
        Self {
            unit: layout.map(|layout| layout.unit.symbol()),
            configuration: setup.configuration.clone(),
            surround_back_count: setup.surround_back_count.clone(),
            speakers,
            crossovers: setup
                .present_crossovers(layout, subwoofer_output)
                .into_iter()
                .map(|(group, setting)| (group.token(), CrossoverReport::from(setting)))
                .collect(),
            tactile_transducer: TactileTransducerReport {
                on: tactile.on,
                level_db: tactile.level,
                low_pass_hz: tactile.low_pass,
            },
            setup_values: setup_values
                .iter()
                .filter(|(kind, _)| is_speaker_setup_value(**kind) && is_answered(read, **kind))
                .map(|(kind, value)| NamedValueReport {
                    name: kind.slug(),
                    value: setup_value_text(*kind, value),
                })
                .collect(),
        }
    }

    fn rows(&self) -> Rows {
        let mut rows: Rows = self
            .configuration
            .iter()
            .map(|(name, value)| row(format!("Configuration {name}"), value))
            .collect();
        if let Some(count) = &self.surround_back_count {
            rows.push(row("Configuration SBK count".to_owned(), count));
        }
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
        for (group, setting) in &self.crossovers {
            rows.push(row(format!("Crossover {group}"), crossover_text(*setting)));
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
        rows.extend(
            self.setup_values
                .iter()
                .map(|setup| row(format!("Setup value {}", setup.name), &setup.value)),
        );
        rows
    }
}

fn is_answered(read: &SpeakerSetupRead, kind: SetupValueKind) -> bool {
    read.answered
        .iter()
        .any(|target| matches!(target, QueryTarget::SetupValues(query) if query.reads(kind)))
}

pub fn write_speaker_setup(
    stdout: &mut impl Write,
    setup: &SpeakerSetup,
    setup_values: &BTreeMap<SetupValueKind, SetupValue>,
    read: &SpeakerSetupRead,
    json: bool,
) -> io::Result<()> {
    let report = SpeakerSetupReport::new(setup, setup_values, read);
    if json {
        return write_json(stdout, &report);
    }
    write_rows(stdout, &report.rows())
}

/// `<what> <value>` for `watch`; distances raw, the unit is not part of the line.
pub fn speaker_setup_text(line: &SpeakerSetupLine) -> String {
    match line {
        SpeakerSetupLine::Configuration { name, value } => format!("configuration {name} {value}"),
        SpeakerSetupLine::SurroundBackCount(count) => format!("configuration SBK count {count}"),
        SpeakerSetupLine::Level { channel, level } => {
            format!("level {channel} {}", decibels(level.decibels()))
        }
        SpeakerSetupLine::Distance { channel, raw } => format!("distance {channel} {raw}"),
        SpeakerSetupLine::Crossover { group, setting } => {
            let setting = crossover_text(CrossoverReport::from(*setting));
            format!("crossover {} {setting}", group.token())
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

/// `None` for feet of an unknown ratio; the report then gives the raw value only.
fn distance(raw: u16, layout: &SpeakerLayout) -> Option<String> {
    let unit = layout.unit;
    let decimals = unit.decimals();
    let value = unit.value(raw)?;
    Some(format!("{value:.decimals$} {}", unit.symbol()))
}

fn crossover_text(setting: CrossoverReport) -> String {
    match setting {
        CrossoverReport::Hertz(hertz) => hertz_text(hertz),
        CrossoverReport::Text(text) => text.to_owned(),
    }
}

fn hertz_text(hertz: u16) -> String {
    format!("{hertz} Hz")
}

#[cfg(test)]
mod tests {
    use denon_core::{CrossoverGroup, DistanceUnit, FeetRatio, KnownChannel, SetupQuery};

    use super::*;

    fn read(layout: Option<SpeakerLayout>) -> SpeakerSetupRead {
        SpeakerSetupRead {
            layout,
            answered: Vec::new(),
        }
    }

    /// A value the last read did not answer may be out of date.
    #[test]
    fn a_setup_value_the_read_did_not_answer_is_left_out() {
        let single = |token: &str| SetupValue::Single(token.to_owned());
        let held = BTreeMap::from([
            (SetupValueKind::LfeLowPass, single("120")),
            (SetupValueKind::SubwooferOutput, single("LFE")),
            (SetupValueKind::TimeZone, single("Europe/Example")),
        ]);
        let mut read = read(None);
        read.answered = [SetupQuery::SubwooferOutputX3600h, SetupQuery::TimeZone]
            .map(QueryTarget::SetupValues)
            .to_vec();
        let mut json = Vec::new();
        write_speaker_setup(&mut json, &SpeakerSetup::default(), &held, &read, true).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let only_output = serde_json::json!([{ "name": "subwoofer_output", "value": "LFE" }]);
        assert_eq!(report["setup_values"], only_output);
    }

    /// Full Band is a value of its own, not a frequency.
    #[test]
    fn full_band_crossover_is_reported_as_text() {
        let mut setup = SpeakerSetup::default();
        setup
            .crossovers
            .insert(CrossoverGroup::Front, CrossoverSetting::FullBand);
        setup
            .crossovers
            .insert(CrossoverGroup::Center, CrossoverSetting::Hertz(80));
        let mut json = Vec::new();
        write_speaker_setup(&mut json, &setup, &BTreeMap::new(), &read(None), true).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(report["crossovers"]["FRO"], "full_band");
        assert_eq!(report["crossovers"]["CEN"], 80);
        let mut text = Vec::new();
        write_speaker_setup(&mut text, &setup, &BTreeMap::new(), &read(None), false).unwrap();
        assert!(String::from_utf8(text).unwrap().contains("full_band"));
    }

    /// The X3600H converts feet with a 30 cm foot: 420 cm read 13.8 ft instead of its 14.0 ft.
    /// Feet of an unknown ratio give the raw value only.
    #[test]
    fn distances_in_feet_follow_the_pages_ratio() {
        let mut setup = SpeakerSetup::default();
        setup
            .distances
            .insert(Channel::Known(KnownChannel::FrontLeft), 420);
        let report = |ratio| {
            let layout = SpeakerLayout {
                unit: DistanceUnit::Feet(ratio),
                maximum_milliseconds: 50,
                channels: vec![KnownChannel::FrontLeft],
            };
            let mut json = Vec::new();
            write_speaker_setup(
                &mut json,
                &setup,
                &BTreeMap::new(),
                &read(Some(layout.clone())),
                true,
            )
            .unwrap();
            let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
            report["speakers"][0]["distance"].clone()
        };
        assert_eq!(report(FeetRatio::ThirtyCentimetres), "14.0 ft");
        assert_eq!(report(FeetRatio::TrueFoot), "13.8 ft");
        assert_eq!(report(FeetRatio::Unknown), serde_json::Value::Null);
    }

    /// The X3600H's Large fronts without a subwoofer play Full Band, as its Web Control page
    /// shows; the report gave the stored `040`.
    #[test]
    fn large_front_without_a_subwoofer_is_reported_as_full_band() {
        let mut setup = SpeakerSetup::default();
        for (name, value) in [("FRO", "LAR"), ("CEN", "SMA"), ("SWF", "NON")] {
            setup
                .configuration
                .insert(name.to_owned(), value.to_owned());
        }
        setup
            .crossovers
            .insert(CrossoverGroup::Front, CrossoverSetting::Hertz(40));
        setup
            .crossovers
            .insert(CrossoverGroup::Center, CrossoverSetting::Hertz(80));
        let mut json = Vec::new();
        write_speaker_setup(&mut json, &setup, &BTreeMap::new(), &read(None), true).unwrap();
        let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(report["crossovers"]["FRO"], "full_band");
        assert_eq!(report["crossovers"]["CEN"], 80);
    }

    /// With the subwoofer output on LFE a Large speaker plays Full Band although a subwoofer is
    /// there. An output the read did not answer may be out of date.
    #[test]
    fn a_large_front_is_reported_as_the_subwoofer_output_lets_it_play() {
        let mut setup = SpeakerSetup::default();
        for (name, value) in [("FRO", "LAR"), ("SWF", "1SP")] {
            let configuration = &mut setup.configuration;
            configuration.insert(name.to_owned(), value.to_owned());
        }
        let stored = CrossoverSetting::Hertz(40);
        setup.crossovers.insert(CrossoverGroup::Front, stored);
        let output = SetupQuery::SubwooferOutputX3600h;
        for (told, answered, json_value, text_value) in [
            (
                "LFE",
                vec![output],
                serde_json::json!("full_band"),
                "full_band",
            ),
            ("L+M", vec![output], serde_json::json!(40), "40 Hz"),
            ("LFE", vec![], serde_json::json!(40), "40 Hz"),
        ] {
            let told = SetupValue::Single(told.to_owned());
            let values = BTreeMap::from([(SetupValueKind::SubwooferOutput, told)]);
            let mut read = read(None);
            read.answered = answered.into_iter().map(QueryTarget::SetupValues).collect();
            let mut json = Vec::new();
            write_speaker_setup(&mut json, &setup, &values, &read, true).unwrap();
            let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
            assert_eq!(report["crossovers"]["FRO"], json_value, "{values:?}");
            let mut text = Vec::new();
            write_speaker_setup(&mut text, &setup, &values, &read, false).unwrap();
            let text = String::from_utf8(text).unwrap();
            let line = text.lines().find(|line| line.contains("Crossover FRO"));
            assert!(line.is_some_and(|line| line.contains(text_value)), "{text}");
        }
    }

    /// The X3600H stores a crossover for every group (recording 2026-12-17), also for speakers it
    /// does not have: its page shows front, center and surround only.
    #[test]
    fn crossovers_of_absent_speakers_are_left_out() {
        let mut setup = SpeakerSetup::default();
        for (name, value) in [("FRO", "LAR"), ("SBK", "NON"), ("SWF", "NON")] {
            setup
                .configuration
                .insert(name.to_owned(), value.to_owned());
        }
        for (group, hertz) in [
            (CrossoverGroup::Front, 40),
            (CrossoverGroup::Center, 80),
            (CrossoverGroup::Surround, 200),
            (CrossoverGroup::SurroundBack, 80),
        ] {
            setup
                .crossovers
                .insert(group, CrossoverSetting::Hertz(hertz));
        }
        let layout = SpeakerLayout {
            unit: DistanceUnit::Metres,
            maximum_milliseconds: 50,
            channels: vec![
                KnownChannel::FrontLeft,
                KnownChannel::FrontRight,
                KnownChannel::Center,
                KnownChannel::SurroundLeft,
                KnownChannel::SurroundRight,
            ],
        };
        let mut json = Vec::new();
        write_speaker_setup(
            &mut json,
            &setup,
            &BTreeMap::new(),
            &read(Some(layout.clone())),
            true,
        )
        .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&json).unwrap();
        let present = serde_json::json!({ "FRO": "full_band", "CEN": 80, "SUA": 200 });
        assert_eq!(report["crossovers"], present);

        let mut text = Vec::new();
        write_speaker_setup(
            &mut text,
            &setup,
            &BTreeMap::new(),
            &read(Some(layout.clone())),
            false,
        )
        .unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains("Crossover SUA"), "{text}");
        assert!(!text.contains("Crossover SBK"), "{text}");
    }
}
