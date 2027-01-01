use std::io::{self, Write};
use std::time::Duration;

use denon_core::{
    AudysseySetting, Command, Confirmation, EQUALIZER_BAND_HERTZ, EqualizerCurve, EqualizerTarget,
    SetupValue, Zone, equalizer_decibels,
};
use serde::Serialize;

use super::device_detail::device_detail_text;
use super::layout::{decibels, on_off, on_standby, write_json};
use super::setup_value::setup_value_text;
use super::sound_detail::sound_detail_text;
use super::zone2_setting::zone2_setting_text;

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

fn equalizer_target_name(target: EqualizerTarget) -> String {
    let name = target.name().unwrap_or_default();
    match target {
        EqualizerTarget::All => "all speakers".to_owned(),
        EqualizerTarget::Group(_) => format!("group {name}"),
        EqualizerTarget::Channel(_) => format!("speaker {name}"),
    }
}

fn equalizer_bands(curve: &EqualizerCurve) -> String {
    let bands: Vec<String> = EQUALIZER_BAND_HERTZ
        .iter()
        .zip(curve.tenths)
        .map(|(hertz, tenths)| {
            let level = decibels(equalizer_decibels(tenths));
            format!("{hertz} Hz {level}")
        })
        .collect();
    bands.join(", ")
}

fn describe_audyssey(setting: &AudysseySetting) -> (String, String) {
    let (name, value) = match setting {
        AudysseySetting::DynamicEq(on) => ("Dynamic EQ", on_off(*on)),
        AudysseySetting::DynamicVolume(level) => ("Dynamic Volume", level.token().to_owned()),
        AudysseySetting::MultEq(mode) => ("MultEQ", mode.token().to_owned()),
        AudysseySetting::ReferenceLevel(level) => ("Reference level", decibels(f32::from(*level))),
    };
    (name.to_owned(), value)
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
        Command::SelectSource { zone, source } => {
            (format!("{} source", zone_name(*zone)), source.to_string())
        }
        Command::SelectSoundMode(mode) => ("Sound mode".to_owned(), mode.to_string()),
        Command::SelectSoundModeCategory(category) => (
            "Sound mode category".to_owned(),
            category.token().to_owned(),
        ),
        Command::StepSoundMode { forward } => (
            "Sound mode".to_owned(),
            if *forward {
                "step forward"
            } else {
                "step back"
            }
            .to_owned(),
        ),
        Command::SetAudyssey(setting) => describe_audyssey(setting),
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
        Command::QuickSelectRecall { zone, slot } => (
            format!("{} quick select", zone_name(*zone)),
            format!("slot {slot}"),
        ),
        Command::Lfe(level) => ("LFE".to_owned(), decibels(f32::from(*level))),
        Command::Dimmer(level) => ("Dimmer".to_owned(), level.token().to_owned()),
        Command::AutoStandby(setting) => ("Auto standby".to_owned(), setting.token().to_owned()),
        Command::StepChannelLevel { channel, up } => (
            format!("Channel {} level", channel.token()),
            if *up { "step up" } else { "step down" }.to_owned(),
        ),
        Command::Sleep { zone, minutes } => (
            format!("{} sleep timer", zone_name(*zone)),
            minutes.map_or_else(|| "off".to_owned(), |count| format!("{count} min")),
        ),
        Command::Zone2Bass(level) => ("Zone 2 bass".to_owned(), decibels(f32::from(*level))),
        Command::Zone2Treble(level) => ("Zone 2 treble".to_owned(), decibels(f32::from(*level))),
        Command::Zone2ChannelLevel {
            channel,
            decibels: level,
        } => (
            format!("Zone 2 channel {} level", channel.token()),
            decibels(f32::from(*level)),
        ),
        Command::SpeakerLevel { channel, level } => (
            format!("Speaker {} setup level", channel.token()),
            decibels(level.decibels()),
        ),
        Command::SpeakerDistance { channel, raw } => (
            format!("Speaker {} distance", channel.token()),
            format!("{raw} (raw)"),
        ),
        Command::Crossover { group, hertz } => (
            format!("Crossover {}", group.token()),
            format!("{hertz} Hz"),
        ),
        Command::TactileTransducer(on) => ("Tactile transducer".to_owned(), on_off(*on)),
        Command::TactileTransducerLevel(level) => (
            "Tactile transducer level".to_owned(),
            decibels(f32::from(*level)),
        ),
        Command::TactileTransducerLowPass(hertz) => (
            "Tactile transducer low-pass".to_owned(),
            format!("{hertz} Hz"),
        ),
        Command::SetSoundDetail(detail) => (
            format!("Sound detail {}", detail.kind().slug()),
            sound_detail_text(detail),
        ),
        Command::SetZone2Setting(setting) => (
            format!("Zone 2 setting {}", setting.slug()),
            zone2_setting_text(setting),
        ),
        Command::SetDeviceDetail(detail) => (
            format!("Device detail {}", detail.kind().slug()),
            device_detail_text(detail),
        ),
        Command::SetSetupValue { kind, value } => (
            format!("Setup value {}", kind.slug()),
            setup_value_text(*kind, &SetupValue::Single(value.clone())),
        ),
        Command::SetEqualizerCurve(curve) => (
            format!(
                "Graphic EQ curve of {}",
                equalizer_target_name(curve.target)
            ),
            equalizer_bands(curve),
        ),
        Command::SetTriggerEntry { entry, is_on } => (
            format!("Trigger with {}", entry.token()),
            on_off(*is_on).to_owned(),
        ),
        Command::SetSourceName { source, name } => {
            (format!("Source {source} name"), name.as_str().to_owned())
        }
        Command::SetSourceUsage { source, used } => (
            format!("Source {source}"),
            if *used { "shown" } else { "hidden" }.to_owned(),
        ),
        Command::SetSourceConnector {
            source,
            kind,
            connector,
        } => (
            format!("Source {source} {}", kind.prefix()),
            connector.token(),
        ),
        Command::SetSourceInputMode { source, mode } => {
            (format!("Source {source} input mode"), mode.to_string())
        }
        Command::SetSourceLevel {
            source,
            decibels: level,
        } => (
            format!("Source {source} level"),
            decibels(f32::from(*level)),
        ),
        Command::SetSourceHdcp { source, setting } => {
            (format!("Source {source} HDCP"), setting.to_string())
        }
        Command::SetSourceSignalFormat { source, format } => {
            (format!("Source {source} 4K/8K format"), format.to_string())
        }
        Command::MenuKey(key) => ("Menu key".to_owned(), format!("{key:?}")),
        Command::OnScreenMenu { open } => ("On-screen menu".to_owned(), on_off(*open)),
        Command::Query(target) => ("Query".to_owned(), format!("{target:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_core::{KnownSoundModeCategory, Volume};

    #[test]
    fn describes_sound_mode_categories_and_steps() {
        let category = Command::SelectSoundModeCategory(KnownSoundModeCategory::Music);
        assert_eq!(
            describe(&category),
            ("Sound mode category".to_owned(), "MUS".to_owned())
        );
        let step = Command::StepSoundMode { forward: false };
        assert_eq!(
            describe(&step),
            ("Sound mode".to_owned(), "step back".to_owned())
        );
    }

    #[test]
    fn describes_audyssey_values() {
        for (setting, name, value) in [
            (AudysseySetting::DynamicEq(true), "Dynamic EQ", "on"),
            (
                AudysseySetting::MultEq(denon_core::KnownMultEqMode::Flat),
                "MultEQ",
                "FLAT",
            ),
            (
                AudysseySetting::ReferenceLevel(5),
                "Reference level",
                "5.0 dB",
            ),
        ] {
            let expected = (name.to_owned(), value.to_owned());
            assert_eq!(describe(&Command::SetAudyssey(setting)), expected);
        }
    }

    #[test]
    fn describes_menu_keys_and_the_setup_menu() {
        assert_eq!(
            describe(&Command::OnScreenMenu { open: true }),
            ("On-screen menu".to_owned(), "on".to_owned())
        );
        assert_eq!(
            describe(&Command::MenuKey(denon_core::MenuKey::CursorUp)),
            ("Menu key".to_owned(), "CursorUp".to_owned())
        );
    }

    #[test]
    fn describes_a_setup_value_as_the_snapshot_prints_it() {
        assert_eq!(
            describe(&Command::SetSetupValue {
                kind: denon_core::SetupValueKind::ScreenSaver,
                value: "ON".to_owned(),
            }),
            ("Setup value screen_saver".to_owned(), "on".to_owned())
        );
    }

    #[test]
    fn describes_an_equalizer_curve_by_its_speakers_and_bands() {
        let bands = "63 Hz -20.0 dB, 125 Hz 0.0 dB, 250 Hz 0.0 dB, 500 Hz 0.0 dB, 1000 Hz 0.5 dB, \
                     2000 Hz 0.0 dB, 4000 Hz 0.0 dB, 8000 Hz 0.0 dB, 16000 Hz 6.0 dB";
        for (target, name) in [
            (EqualizerTarget::All, "all speakers"),
            (
                EqualizerTarget::Group(denon_core::CrossoverGroup::Surround),
                "group SUR",
            ),
            (
                EqualizerTarget::Channel(denon_core::KnownChannel::Center),
                "speaker CEN",
            ),
        ] {
            let command = Command::SetEqualizerCurve(EqualizerCurve {
                target,
                tenths: [-200, 0, 0, 0, 5, 0, 0, 0, 60],
            });
            let expected = (format!("Graphic EQ curve of {name}"), bands.to_owned());
            assert_eq!(describe(&command), expected);
        }
    }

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
