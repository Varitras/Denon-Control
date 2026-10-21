use std::io::{self, Write};
use std::time::Duration;

use denon_core::{Command, Confirmation, Zone};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DeviceLine {
    pub name: String,
    pub host: String,
}

#[derive(Debug, Serialize)]
pub struct DevicesReport {
    pub configuration: String,
    pub devices: Vec<DeviceLine>,
}

impl DevicesReport {
    pub fn write_text(&self, stdout: &mut impl Write) -> io::Result<()> {
        for device in &self.devices {
            writeln!(stdout, "{}  {}", device.name, device.host)?;
        }
        writeln!(stdout, "configuration: {}", self.configuration)
    }
}

pub fn write_json(stdout: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *stdout, value)?;
    writeln!(stdout)
}

/// A confirmed command, ready to print.
#[derive(Debug)]
pub struct CommandResult {
    device: String,
    description: String,
    value: String,
    line: String,
    latency: Duration,
    sent: bool,
}

#[derive(Serialize)]
struct CommandResultJson<'a> {
    device: &'a str,
    command: &'a str,
    line: &'a str,
    latency_ms: u128,
    already_set: bool,
}

impl CommandResult {
    pub fn new(device: &str, command: &Command, confirmation: Confirmation) -> Self {
        let (description, value) = describe(command);
        Self {
            device: device.to_owned(),
            description,
            value,
            line: confirmation.line,
            latency: confirmation.latency,
            sent: confirmation.sent,
        }
    }

    fn already_set(&self) -> bool {
        !self.sent
    }

    fn write_text(&self, stdout: &mut impl Write) -> io::Result<()> {
        if self.already_set() {
            return writeln!(stdout, "{}: {} (already set)", self.description, self.value);
        }
        writeln!(
            stdout,
            "{}: {} (confirmed in {} ms)",
            self.description,
            self.value,
            self.latency.as_millis()
        )
    }

    fn json(&self) -> CommandResultJson<'_> {
        CommandResultJson {
            device: &self.device,
            command: &self.description,
            line: &self.line,
            latency_ms: self.latency.as_millis(),
            already_set: self.already_set(),
        }
    }
}

pub fn write_command_results(
    stdout: &mut impl Write,
    results: &[CommandResult],
    json: bool,
) -> io::Result<()> {
    if json {
        let entries: Vec<CommandResultJson<'_>> = results.iter().map(CommandResult::json).collect();
        return write_json(stdout, &entries);
    }
    for result in results {
        result.write_text(stdout)?;
    }
    Ok(())
}

fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "Main zone",
        Zone::Zone2 => "Zone 2",
    }
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.to_owned()
}

fn on_standby(on: bool) -> String {
    if on { "on" } else { "standby" }.to_owned()
}

fn decibels(value: f32) -> String {
    format!("{value:.1} dB")
}

/// What a command changes and to which value, for the confirmation line.
pub fn describe(command: &Command) -> (String, String) {
    match command {
        Command::ZonePower { zone, on } => (format!("{} power", zone_name(*zone)), on_standby(*on)),
        Command::SystemPower { on } => ("Receiver power".to_owned(), on_standby(*on)),
        Command::SetVolume { zone, volume } => (
            format!("{} volume", zone_name(*zone)),
            decibels(volume.decibels()),
        ),
        Command::StepVolume { zone, up } => (
            format!("{} volume", zone_name(*zone)),
            if *up { "step up" } else { "step down" }.to_owned(),
        ),
        Command::Mute { zone, muted } => (format!("{} mute", zone_name(*zone)), on_off(*muted)),
        Command::SelectSource { source } => ("Main zone source".to_owned(), source.to_string()),
        Command::SelectSoundMode(mode) => ("Sound mode".to_owned(), mode.to_string()),
        Command::ToneControl(on) => ("Tone control".to_owned(), on_off(*on)),
        Command::Bass(level) => ("Bass".to_owned(), decibels(f32::from(*level))),
        Command::Treble(level) => ("Treble".to_owned(), decibels(f32::from(*level))),
        Command::SubwooferLevel { index, level } => (
            format!("Subwoofer {index} level"),
            decibels(level.decibels()),
        ),
        Command::SubwooferMode(on) => ("Subwoofer output".to_owned(), on_off(*on)),
        Command::DiracSlot(slot) => (
            "Dirac filter".to_owned(),
            slot.map_or_else(|| "off".to_owned(), |number| format!("slot {number}")),
        ),
        Command::QuickSelectRecall(slot) => ("Quick select".to_owned(), format!("slot {slot}")),
        Command::Sleep { zone, minutes } => (
            format!("{} sleep timer", zone_name(*zone)),
            minutes.map_or_else(|| "off".to_owned(), |count| format!("{count} min")),
        ),
        Command::Query(target) => ("Query".to_owned(), format!("{target:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_core::Volume;

    #[test]
    fn describes_volume_in_decibels() {
        let volume = Volume::from_decibels(-30.0).unwrap();
        assert_eq!(
            describe(&Command::SetVolume {
                zone: Zone::Main,
                volume
            }),
            ("Main zone volume".to_owned(), "-30.0 dB".to_owned())
        );
    }

    #[test]
    fn every_decibel_value_has_one_decimal() {
        let level = denon_core::ChannelLevel::from_decibels(-3.5).unwrap();
        assert_eq!(describe(&Command::Bass(-6)).1, "-6.0 dB");
        assert_eq!(describe(&Command::Treble(4)).1, "4.0 dB");
        assert_eq!(
            describe(&Command::SubwooferLevel { index: 2, level }).1,
            "-3.5 dB"
        );
    }

    #[test]
    fn unsent_command_reads_as_already_set() {
        let result = CommandResult::new(
            "Living room",
            &Command::ToneControl(true),
            Confirmation {
                line: "PSTONE CTRL ON".to_owned(),
                latency: Duration::ZERO,
                sent: false,
            },
        );
        let mut text = Vec::new();
        result.write_text(&mut text).unwrap();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "Tone control: on (already set)\n"
        );
    }
}
