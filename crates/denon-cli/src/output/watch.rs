use std::io::{self, Write};

use denon_core::{
    Changed, Colorimetry, ColourSpace, Event, HdmiSignal, HdmiTelevision, HeosPlayback, InOut,
    PixelDepth, SleepTimer, SoundDetailKind, SoundModeMenu, Zone,
};
use jiff::ZonedDateTime;

use super::media::{playback_mode_text, playback_state_name, progress_text};
use serde::Serialize;

use super::device_detail::{device_detail_text, device_services_list};
use super::layout::{
    UNKNOWN, decibels, dirac_slot, joined, on_off, on_standby, one_line, or_unknown, sleep_minutes,
    write_json, yes_no,
};
use super::receiver_names::receiver_names_text;
use super::setup_value::setup_value_text;
use super::sound_detail::{availability_name, sound_detail_text};
use super::speaker_setup::speaker_setup_text;
use super::status::{StatusReport, connection_name};
use super::zone2_setting::zone2_setting_text;

const CLOCK_FORMAT: &str = "%H:%M:%S%.3f";
/// RFC 3339; without the zone name that the type's own text form adds.
const TIME_FORMAT: &str = "%Y-%m-%dT%H:%M:%S%.3f%:z";
const SEPARATOR: &str = "  ";
const SYNCHRONISING_EVENT: &str = "synchronising";
const CONNECTION_EVENT: &str = "connection";
const UNRECOGNISED_EVENT: &str = "unrecognised";
const PLAYBACK_FAILED_EVENT: &str = "playback_failed";
const STATE_EVENT: &str = "state";
const LAGGED_EVENT: &str = "lagged";
const NOTHING_PLAYING: &str = "nothing playing";

/// One line of the watch stream.
#[derive(Debug, Serialize)]
pub struct WatchLine {
    /// RFC 3339 in local time; empty until [`WatchLine::stamped`].
    time: String,
    #[serde(skip)]
    clock: String,
    device: String,
    event: String,
    zone: Option<&'static str>,
    value: String,
    /// Only on `state` lines: the full status report.
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<StatusReport>,
}

impl WatchLine {
    fn new(event: &str, zone: Option<Zone>, value: impl Into<String>) -> Self {
        Self {
            time: String::new(),
            clock: String::new(),
            device: String::new(),
            event: event.to_owned(),
            zone: zone.map(zone_name),
            value: value.into(),
            state: None,
        }
    }

    pub fn lagged(skipped: u64) -> Self {
        Self::new(LAGGED_EVENT, None, format!("{skipped} events skipped"))
    }

    /// The device's current state, after events were skipped: a one-line summary in text, the
    /// whole report in JSON.
    pub fn state(report: &StatusReport) -> Self {
        let main = &report.main;
        let summary = format!(
            "power {}, volume {}, muted {}, source {}, sound mode {}",
            or_unknown(main.power.map(on_standby)),
            or_unknown(main.volume_db.map(decibels)),
            or_unknown(main.muted.map(on_off)),
            or_unknown(main.source.clone()),
            or_unknown(report.sound_mode.clone()),
        );
        let mut line = Self::new(STATE_EVENT, None, summary);
        line.state = Some(report.clone());
        line
    }

    pub fn stamped(mut self, device: &str, now: &ZonedDateTime) -> Self {
        self.time = now.strftime(TIME_FORMAT).to_string();
        self.clock = now.strftime(CLOCK_FORMAT).to_string();
        self.device = device.to_owned();
        self
    }

    /// The device column only shows when several devices share the stream. Flushes, so a
    /// pipe sees each line as it happens.
    pub fn write(&self, stdout: &mut impl Write, json: bool, show_device: bool) -> io::Result<()> {
        if json {
            write_json(stdout, self)?;
            return stdout.flush();
        }
        write!(stdout, "{}", self.clock)?;
        if show_device {
            write!(stdout, "{SEPARATOR}[{}]", self.device)?;
        }
        let zone = self.zone.unwrap_or(UNKNOWN);
        writeln!(
            stdout,
            "{SEPARATOR}{}{SEPARATOR}{zone}{SEPARATOR}{}",
            self.event,
            one_line(&self.value)
        )?;
        stdout.flush()
    }
}

fn zone_name(zone: Zone) -> &'static str {
    match zone {
        Zone::Main => "main",
        Zone::Zone2 => "zone2",
    }
}

/// `None` for events the stream does not show: unrecognised lines unless asked for.
pub fn describe_event(event: &Event, show_unrecognised: bool) -> Option<WatchLine> {
    match event {
        Event::Changed(change) => Some(describe_change(change)),
        Event::Connection(state) => Some(WatchLine::new(
            CONNECTION_EVENT,
            None,
            connection_name(*state),
        )),
        Event::StateReset => Some(WatchLine::new(SYNCHRONISING_EVENT, None, "")),
        // A hint for applications that keep room for the grids; the map itself is reported.
        Event::SpeakerMapExpected(_) => None,
        // The values a round read are reported by their own changes.
        Event::HdmiRead => None,
        // A slot that changed is reported by its own change.
        Event::DiracSlotReported => None,
        Event::PlaybackFailed { reason } => Some(WatchLine::new(
            PLAYBACK_FAILED_EVENT,
            None,
            reason.as_deref().unwrap_or(UNKNOWN),
        )),
        Event::UnrecognisedLine(line) => {
            show_unrecognised.then(|| WatchLine::new(UNRECOGNISED_EVENT, None, line.as_str()))
        }
    }
}

fn timer_text(timer: SleepTimer) -> String {
    match timer {
        SleepTimer::Off => sleep_minutes(0),
        SleepTimer::Minutes(minutes) => sleep_minutes(minutes),
    }
}

/// The active entry and the list length; the whole list is in `read snapshot`.
fn menu_text(menu: &SoundModeMenu) -> String {
    let active = menu
        .entries
        .iter()
        .find(|entry| entry.active)
        .map_or(UNKNOWN, |entry| entry.name.as_str());
    format!("{active} ({} entries)", menu.entries.len())
}

/// State, mode, position and queue length, the parts HEOS reported.
fn playback_text(playback: &HeosPlayback) -> String {
    let mut parts = vec![playback_state_name(&playback.state).to_owned()];
    parts.extend(playback.mode.map(playback_mode_text));
    parts.extend(playback.progress.map(progress_text));
    parts.push(format!("queue {}", playback.queue_count));
    parts.join(", ")
}

fn signed_decibels(decibels: i8) -> String {
    format!("{decibels:+} dB")
}

fn used_text(used: bool) -> &'static str {
    if used { "used" } else { "unused" }
}

fn television_text(television: &HdmiTelevision) -> String {
    if television.connected == Some(false) {
        return "nothing connected".to_owned();
    }
    let families: Vec<&str> = television
        .resolutions
        .iter()
        .map(|resolution| resolution.family.as_str())
        .chain(television.unread.iter().map(String::as_str))
        .collect();
    let mut parts = vec![families.join(", "), television.hdr.join(", ")];
    parts.push(television.features.join(", "));
    parts.extend(television.max_frl.clone());
    parts.retain(|part| !part.is_empty());
    parts.join("; ")
}

fn signal_text(signal: &HdmiSignal) -> String {
    let rows = [
        ("hdr", side_texts(&signal.hdr, String::clone)),
        (
            "colour_space",
            side_texts(&signal.colour_space, |space| colour_space_text(*space)),
        ),
        (
            "depth",
            side_texts(&signal.depth, |depth| depth_text(*depth)),
        ),
        (
            "colorimetry",
            side_texts(&signal.colorimetry, |colorimetry| {
                colorimetry_text(*colorimetry)
            }),
        ),
        ("frl", side_texts(&signal.frl, String::clone)),
    ];
    let shown: Vec<String> = rows
        .into_iter()
        .filter(|(_, sides)| !sides.is_empty())
        .map(|(name, sides)| format!("{name} {}", sides.join(", ")))
        .collect();
    if shown.is_empty() {
        return "no signal".to_owned();
    }
    shown.join("; ")
}

/// "in X" and "out Y" for the sides the receiver reports.
fn side_texts<T>(values: &InOut<T>, text: impl Fn(&T) -> String) -> Vec<String> {
    let input = values
        .input
        .as_ref()
        .map(|value| format!("in {}", text(value)));
    let output = values
        .output
        .as_ref()
        .map(|value| format!("out {}", text(value)));
    input.into_iter().chain(output).collect()
}

fn colour_space_text(space: ColourSpace) -> String {
    match space {
        ColourSpace::YCbCr422 => "YCbCr 4:2:2".to_owned(),
        ColourSpace::YCbCr444 => "YCbCr 4:4:4".to_owned(),
        ColourSpace::Rgb => "RGB".to_owned(),
        ColourSpace::YCbCr420 => "YCbCr 4:2:0".to_owned(),
        ColourSpace::Bt2020 => "BT.2020".to_owned(),
        ColourSpace::Other(code) => format!("code {code}"),
    }
}

fn depth_text(depth: PixelDepth) -> String {
    match depth {
        PixelDepth::Bits8 => "8 bit".to_owned(),
        PixelDepth::Bits12 => "12 bit".to_owned(),
        PixelDepth::Other(code) => format!("code {code}"),
    }
}

fn colorimetry_text(colorimetry: Colorimetry) -> String {
    match colorimetry {
        Colorimetry::Bt2020 => "BT.2020".to_owned(),
        Colorimetry::Other(code) => format!("code {code}"),
    }
}

fn loaded_text(loaded: bool) -> &'static str {
    if loaded { "loaded" } else { "not loaded" }
}

/// Event names are the `Changed` variants in snake case; values read like the `status` rows.
pub fn describe_change(change: &Changed) -> WatchLine {
    match change {
        Changed::SystemPower { on } => WatchLine::new("system_power", None, on_standby(*on)),
        Changed::ZonePower { zone, on } => {
            WatchLine::new("zone_power", Some(*zone), on_standby(*on))
        }
        Changed::ZoneVolume { zone, volume } => {
            WatchLine::new("zone_volume", Some(*zone), decibels(volume.decibels()))
        }
        Changed::MaximumVolume(volume) => {
            WatchLine::new("maximum_volume", None, decibels(volume.decibels()))
        }
        Changed::ZoneMute { zone, muted } => {
            WatchLine::new("zone_mute", Some(*zone), on_off(*muted))
        }
        Changed::ZoneSource { zone, source } => {
            WatchLine::new("zone_source", Some(*zone), source.to_string())
        }
        Changed::Sleep { zone, timer } => WatchLine::new("sleep", Some(*zone), timer_text(*timer)),
        Changed::QuickSelect { zone, slot } => {
            WatchLine::new("quick_select", Some(*zone), slot.to_string())
        }
        Changed::SoundMode(mode) => WatchLine::new("sound_mode", None, mode.to_string()),
        Changed::SoundModeMenu(menu) => WatchLine::new("sound_mode_menu", None, menu_text(menu)),
        Changed::SoundModeCategory(category) => {
            WatchLine::new("sound_mode_category", None, category.to_string())
        }
        Changed::DynamicEq(on) => WatchLine::new("dynamic_eq", None, on_off(*on)),
        Changed::DynamicVolume(level) => WatchLine::new("dynamic_volume", None, level.to_string()),
        Changed::MultEq(mode) => WatchLine::new("mult_eq", None, mode.to_string()),
        Changed::ReferenceLevel(level) => {
            WatchLine::new("reference_level", None, decibels(f32::from(*level)))
        }
        Changed::ToneControl(on) => WatchLine::new("tone_control", None, on_off(*on)),
        Changed::SubwooferMode(on) => WatchLine::new("subwoofer_mode", None, on_off(*on)),
        Changed::Bass(level) => WatchLine::new("bass", None, decibels(f32::from(*level))),
        Changed::Treble(level) => WatchLine::new("treble", None, decibels(f32::from(*level))),
        Changed::SubwooferLevel { index, level } => WatchLine::new(
            "subwoofer_level",
            None,
            format!("{index}: {}", decibels(level.decibels())),
        ),
        Changed::ChannelVolume { channel, level } => WatchLine::new(
            "channel_volume",
            None,
            format!("{channel}: {}", decibels(level.decibels())),
        ),
        Changed::Lfe(level) => WatchLine::new("lfe", None, decibels(f32::from(*level))),
        Changed::Eco(mode) => WatchLine::new("eco", None, mode.to_string()),
        Changed::Dimmer(level) => WatchLine::new("dimmer", None, level.to_string()),
        Changed::AutoStandby(setting) => WatchLine::new("auto_standby", None, setting.to_string()),
        Changed::OnScreenMenu(open) => WatchLine::new("on_screen_menu", None, on_off(*open)),
        Changed::SoundDetail(detail) => WatchLine::new(
            "sound_detail",
            None,
            format!("{} {}", detail.kind().slug(), sound_detail_text(detail)),
        ),
        Changed::SpeakerSetup(line) => {
            WatchLine::new("speaker_setup", None, speaker_setup_text(line))
        }
        Changed::Zone2Setting(setting) => WatchLine::new(
            "zone2_setting",
            None,
            format!("{} {}", setting.slug(), zone2_setting_text(setting)),
        ),
        Changed::SetupValue(kind, value) => WatchLine::new(
            "setup_value",
            None,
            format!("{} {}", kind.slug(), setup_value_text(*kind, value)),
        ),
        Changed::DeviceDetail(detail) => WatchLine::new(
            "device_detail",
            None,
            format!("{} {}", detail.kind().slug(), device_detail_text(detail)),
        ),
        Changed::DeviceServices(services) => {
            let listed: Vec<String> = device_services_list(services)
                .iter()
                .map(|(name, state)| format!("{name} {state}"))
                .collect();
            WatchLine::new("device_services", None, listed.join(", "))
        }
        Changed::ReceiverNames(names) => {
            WatchLine::new("receiver_names", None, receiver_names_text(names))
        }
        Changed::SetupOverviewOffered(offered) => {
            WatchLine::new("setup_overview_offered", None, yes_no(*offered))
        }
        Changed::SoundDetailAvailability(availability) => {
            let listed: Vec<String> = SoundDetailKind::ALL
                .iter()
                .filter_map(|kind| {
                    let state = availability.get(kind)?;
                    Some(format!("{} {}", kind.slug(), availability_name(*state)))
                })
                .collect();
            WatchLine::new("sound_detail_availability", None, listed.join(", "))
        }
        Changed::AudysseyCalibrated(calibrated) => {
            WatchLine::new("audyssey_calibrated", None, yes_no(*calibrated))
        }
        Changed::HeadphonesPlugged(plugged) => {
            WatchLine::new("headphones_plugged", None, yes_no(*plugged))
        }
        Changed::HeadphonesSearched(searched) => {
            WatchLine::new("bluetooth_headphones_searched", None, yes_no(*searched))
        }
        Changed::DiracActiveSlot(slot) => WatchLine::new(
            "dirac_active_slot",
            None,
            dirac_slot(slot.unwrap_or_default()),
        ),
        Changed::DiracSlotName { index, name } => {
            WatchLine::new("dirac_slot_name", None, format!("{index}: {name}"))
        }
        Changed::DiracSlotFilterLoaded { index, loaded } => WatchLine::new(
            "dirac_slot_filter_loaded",
            None,
            format!("{index}: {}", loaded_text(*loaded)),
        ),
        Changed::DiracSlotFilterType { index, filter_type } => WatchLine::new(
            "dirac_slot_filter_type",
            None,
            format!("{index}: {filter_type}"),
        ),
        Changed::DiracLayoutChanged { preset, changed } => WatchLine::new(
            "dirac_layout_changed",
            None,
            format!("{}: {}", preset.token(), yes_no(*changed)),
        ),
        Changed::InputFormat(text) => WatchLine::new("input_format", None, text.as_str()),
        Changed::SampleRate(text) => WatchLine::new("sample_rate", None, text.as_str()),
        Changed::ChannelLayout(text) => WatchLine::new("channel_layout", None, text.as_str()),
        Changed::InputResolution(text) => WatchLine::new("input_resolution", None, text.as_str()),
        Changed::OutputResolution(text) => WatchLine::new("output_resolution", None, text.as_str()),
        Changed::HdmiTelevision(output, television) => WatchLine::new(
            "hdmi_television",
            None,
            format!("HDMI {}: {}", output.number(), television_text(television)),
        ),
        Changed::HdmiSignal(signal) => WatchLine::new("hdmi_signal", None, signal_text(signal)),
        Changed::ActiveSpeakers(map) => WatchLine::new("active_speakers", None, map.as_str()),
        Changed::InputChannels(map) => WatchLine::new("input_channels", None, map.as_str()),
        Changed::SourceName { source, name } => {
            WatchLine::new("source_name", None, format!("{source}: {name}"))
        }
        Changed::SourceUsage { source, used } => WatchLine::new(
            "source_usage",
            None,
            format!("{source}: {}", used_text(*used)),
        ),
        Changed::SourceConnector {
            source,
            kind,
            connector,
        } => WatchLine::new(
            "source_connector",
            None,
            format!("{source}: {} {}", kind.prefix(), connector.token()),
        ),
        Changed::SourceInputMode { source, mode } => {
            WatchLine::new("source_input_mode", None, format!("{source}: {mode}"))
        }
        Changed::SourceLevel { source, decibels } => WatchLine::new(
            "source_level",
            None,
            format!("{source}: {}", signed_decibels(*decibels)),
        ),
        Changed::SourceHdcp { source, setting } => {
            WatchLine::new("source_hdcp", None, format!("{source}: {setting}"))
        }
        Changed::SourceHdcpLimit { source, value } => {
            WatchLine::new("source_hdcp_limit", None, format!("{source}: {value}"))
        }
        Changed::SourceSignalFormat { source, format } => {
            WatchLine::new("source_signal_format", None, format!("{source}: {format}"))
        }
        Changed::SourceFormatExtra { source, value } => {
            WatchLine::new("source_format_extra", None, format!("{source}: {value}"))
        }
        Changed::Firmware { part, version } => {
            WatchLine::new("firmware", None, format!("{part} {version}"))
        }
        // The Debug form of an identifier is the shortened one; the full address stays out.
        Changed::MacAddress(address) => WatchLine::new("mac_address", None, format!("{address:?}")),
        Changed::SerialNumber(serial) => {
            WatchLine::new("serial_number", None, format!("{serial:?}"))
        }
        Changed::Media(playing) => {
            let text = playing.as_ref().map(|playing| {
                joined(&[
                    playing.song.as_deref(),
                    playing.artist.as_deref(),
                    playing.album.as_deref(),
                    playing.station.as_deref(),
                ])
            });
            WatchLine::new(
                "media",
                None,
                text.unwrap_or_else(|| NOTHING_PLAYING.to_owned()),
            )
        }
        Changed::Playback(playback) => WatchLine::new(
            "playback",
            None,
            playback
                .as_ref()
                .map_or_else(|| NOTHING_PLAYING.to_owned(), playback_text),
        ),
        Changed::SpeakerMap(map) => WatchLine::new(
            "speaker_map",
            None,
            format!(
                "{} input channels, {} speakers",
                map.input_signal.len(),
                map.active_speakers.len()
            ),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;
    use std::time::Duration;

    use denon_core::{
        Availability, ChannelLevel, Colorimetry, ColourSpace, ConnectionState, Connector,
        ConnectorKind, CrossoverGroup, DeviceDetail, DeviceServices, HdmiSignal, InOut,
        KnownSoundModeCategory, PixelDepth, PlayMode, PlayState, Progress, Repeat, SetupValue,
        SetupValueKind, SoundDetail, SoundDetailKind, SoundModeCategory, SoundModeMenu,
        SoundModeMenuEntry, Source, SpeakerPreset, SpeakerSetupLine, Volume, Zone2Channel,
        Zone2HdmiAudio, Zone2Setting,
    };

    #[test]
    fn describe_change_hdmi_signal_reads_as_words_not_debug_text() {
        let signal = HdmiSignal {
            hdr: InOut {
                input: Some("HDR10".to_owned()),
                output: Some("HDR10".to_owned()),
            },
            colour_space: InOut {
                input: Some(ColourSpace::Rgb),
                output: Some(ColourSpace::YCbCr420),
            },
            depth: InOut {
                input: Some(PixelDepth::Bits12),
                output: None,
            },
            colorimetry: InOut {
                input: None,
                output: Some(Colorimetry::Other(9)),
            },
            ..HdmiSignal::default()
        };
        let line = describe_change(&Changed::HdmiSignal(signal));
        assert_eq!(line.event, "hdmi_signal");
        assert_eq!(
            line.value,
            "hdr in HDR10, out HDR10; colour_space in RGB, out YCbCr 4:2:0; \
             depth in 12 bit; colorimetry out code 9"
        );
        let silent = describe_change(&Changed::HdmiSignal(HdmiSignal::default()));
        assert_eq!(silent.value, "no signal");
    }

    #[test]
    fn describe_change_names_the_bt2020_colour_space() {
        let signal = HdmiSignal {
            colour_space: InOut {
                input: ColourSpace::from_code(9),
                output: None,
            },
            ..HdmiSignal::default()
        };
        let line = describe_change(&Changed::HdmiSignal(signal));
        assert_eq!(line.value, "colour_space in BT.2020");
    }

    #[test]
    fn describe_change_source_setup() {
        let aux2 = Source::from_token("AUX2");
        let connector = describe_change(&Changed::SourceConnector {
            source: aux2.clone(),
            kind: ConnectorKind::Digital,
            connector: Connector::Optical(1),
        });
        assert_eq!(
            (connector.event.as_str(), connector.value.as_str()),
            ("source_connector", "AUX2: SSDIN OP1")
        );
        let level = describe_change(&Changed::SourceLevel {
            source: aux2,
            decibels: -3,
        });
        assert_eq!(level.value, "AUX2: -3 dB");
    }

    #[test]
    fn describe_change_volume() {
        let change = Changed::ZoneVolume {
            zone: Zone::Main,
            volume: Volume::from_decibels(-30.0).unwrap(),
        };
        let line = describe_change(&change);
        assert_eq!(line.event, "zone_volume");
        assert_eq!(line.zone, Some("main"));
        assert_eq!(line.value, "-30.0 dB");
    }

    #[test]
    fn describe_change_sound_mode_menu() {
        let movie = SoundModeCategory::Known(KnownSoundModeCategory::Movie);
        let entry = |number, active, name: &str| SoundModeMenuEntry {
            category: movie.clone(),
            number,
            active,
            name: name.to_owned(),
        };
        let menu = SoundModeMenu {
            entries: vec![
                entry(1, false, "Stereo"),
                entry(3, true, "Dolby Audio - DD + DSurr"),
            ],
            category: Some(movie.clone()),
        };
        let line = describe_change(&Changed::SoundModeMenu(menu));
        assert_eq!(line.event, "sound_mode_menu");
        assert_eq!(line.value, "Dolby Audio - DD + DSurr (2 entries)");
        let line = describe_change(&Changed::SoundModeCategory(movie));
        assert_eq!(line.event, "sound_mode_category");
        assert_eq!(line.value, "MOV");
    }

    #[test]
    fn describe_change_sound_detail() {
        let line = describe_change(&Changed::SoundDetail(SoundDetail::BassSync(3)));
        assert_eq!(line.event, "sound_detail");
        assert_eq!(line.value, "bass_sync 3");
    }

    #[test]
    fn describe_change_speaker_setup() {
        let line = describe_change(&Changed::SpeakerSetup(SpeakerSetupLine::Crossover {
            group: CrossoverGroup::Front,
            setting: denon_core::CrossoverSetting::Hertz(90),
        }));
        assert_eq!(line.event, "speaker_setup");
        assert_eq!(line.value, "crossover FRO 90 Hz");
        let line = describe_change(&Changed::SpeakerSetup(SpeakerSetupLine::Crossover {
            group: CrossoverGroup::Front,
            setting: denon_core::CrossoverSetting::FullBand,
        }));
        assert_eq!(line.value, "crossover FRO full_band");
    }

    #[test]
    fn describe_change_zone2_setting() {
        let line = describe_change(&Changed::Zone2Setting(Zone2Setting::ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels: -3,
        }));
        assert_eq!(line.event, "zone2_setting");
        assert_eq!(line.value, "front_right -3.0 dB");
        let line = describe_change(&Changed::Zone2Setting(Zone2Setting::HdmiAudio(
            Zone2HdmiAudio::Pcm,
        )));
        assert_eq!(line.value, "hdmi_audio pcm");
    }

    #[test]
    fn describe_change_device_detail() {
        let line = describe_change(&Changed::DeviceDetail(DeviceDetail::SpeakerPreset(
            SpeakerPreset::Two,
        )));
        assert_eq!(line.event, "device_detail");
        assert_eq!(line.value, "speaker_preset 2");
    }

    #[test]
    fn describe_change_setup_value() {
        let line = describe_change(&Changed::SetupValue(
            SetupValueKind::Zone2VolumeLimit,
            SetupValue::Single("070".to_owned()),
        ));
        assert_eq!(line.event, "setup_value");
        assert_eq!(line.value, "zone2_volume_limit 70");
    }

    /// The receiver and Denon's control protocol call the setting Auto.
    #[test]
    fn describe_change_upscaler_auto() {
        let line = describe_change(&Changed::DeviceDetail(DeviceDetail::Upscaler(true)));
        assert_eq!(line.value, "upscaler auto");
    }

    #[test]
    fn describe_change_device_services() {
        let services = DeviceServices {
            airplay: Some(false),
            spotify: Some(true),
            setup_lock: None,
            menu_lock: Some(false),
        };
        let line = describe_change(&Changed::DeviceServices(services));
        assert_eq!(line.event, "device_services");
        assert_eq!(
            line.value,
            "airplay off, spotify on, setup_lock unknown, menu_lock off"
        );
    }

    #[test]
    fn receiver_names_print_zones_then_slots_with_source() {
        let mut names = denon_core::ReceiverNames {
            main_zone: Some("Living room".to_owned()),
            ..Default::default()
        };
        names.quick_selects.insert(
            1,
            denon_core::QuickSelectName {
                name: "Film".to_owned(),
                source: Some("Blu-ray".to_owned()),
            },
        );
        let line = describe_change(&Changed::ReceiverNames(names));
        assert_eq!(line.event, "receiver_names");
        assert_eq!(
            line.value,
            "main_zone Living room, zone2 -, quick_select_1 Film (Blu-ray)"
        );
    }

    /// The event carried no value, so `watch` could not tell what changed.
    #[test]
    fn describe_change_sound_detail_availability_lists_each_detail() {
        let availability = BTreeMap::from([
            (
                SoundDetailKind::DialogueEnhancer,
                Availability::NotAvailable,
            ),
            (SoundDetailKind::AudioDelay, Availability::Available),
        ]);
        let line = describe_change(&Changed::SoundDetailAvailability(availability));
        assert_eq!(line.event, "sound_detail_availability");
        assert_eq!(
            line.value,
            "dialogue_enhancer not_available, audio_delay available"
        );
    }

    #[test]
    fn describe_change_power() {
        let line = describe_change(&Changed::ZonePower {
            zone: Zone::Zone2,
            on: false,
        });
        assert_eq!(line.event, "zone_power");
        assert_eq!(line.zone, Some("zone2"));
        assert_eq!(line.value, "standby");
        let line = describe_change(&Changed::SystemPower { on: true });
        assert_eq!((line.zone, line.value.as_str()), (None, "on"));
    }

    #[test]
    fn describe_change_source() {
        let line = describe_change(&Changed::ZoneSource {
            zone: Zone::Main,
            source: Source::from_token("TV"),
        });
        assert_eq!(line.event, "zone_source");
        assert_eq!(line.value, "TV");
    }

    #[test]
    fn describe_change_indexed_and_named_values() {
        let level = ChannelLevel::from_decibels(-3.5).unwrap();
        let line = describe_change(&Changed::SubwooferLevel { index: 2, level });
        assert_eq!(line.value, "2: -3.5 dB");
        let line = describe_change(&Changed::DiracActiveSlot(None));
        assert_eq!(line.value, "off");
        let line = describe_change(&Changed::DiracActiveSlot(Some(3)));
        assert_eq!(line.value, "slot 3");
        let line = describe_change(&Changed::Sleep {
            zone: Zone::Main,
            timer: SleepTimer::Minutes(30),
        });
        assert_eq!(line.value, "30 min");
        let line = describe_change(&Changed::Media(None));
        assert_eq!(line.value, "nothing playing");
    }

    #[test]
    fn playback_change_names_state_mode_position_and_queue() {
        let playback = HeosPlayback {
            state: PlayState::Play,
            mode: Some(PlayMode {
                repeat: Repeat::All,
                shuffle: false,
            }),
            progress: Some(Progress {
                position: Duration::from_secs(198),
                duration: Some(Duration::from_secs(245)),
            }),
            queue_count: 3,
            ..HeosPlayback::default()
        };
        let line = describe_change(&Changed::Playback(Some(playback)));
        assert_eq!(line.event, "playback");
        assert_eq!(
            line.value,
            "play, repeat all, shuffle off, 3:18 / 4:05, queue 3"
        );
        let line = describe_change(&Changed::Playback(None));
        assert_eq!(line.value, "nothing playing");
    }

    #[test]
    fn identifiers_are_shortened() {
        let identifier = denon_core::DeviceIdentifier::new("0005CD123456");
        let line = describe_change(&Changed::MacAddress(identifier));
        assert_eq!(line.value, "…3456");
    }

    #[test]
    fn connection_and_reset_events() {
        let line = describe_event(&Event::Connection(ConnectionState::Online), false).unwrap();
        assert_eq!(
            (line.event.as_str(), line.value.as_str()),
            ("connection", "online")
        );
        let line = describe_event(&Event::StateReset, false).unwrap();
        assert_eq!(line.event, "synchronising");
    }

    #[test]
    fn a_failed_playback_names_its_reason() {
        let value = |reason: Option<&str>| {
            let reason = reason.map(str::to_owned);
            let line = describe_event(&Event::PlaybackFailed { reason }, false).unwrap();
            assert_eq!(line.event, "playback_failed");
            line.value
        };
        assert_eq!(value(Some("Could Not Download")), "Could Not Download");
        assert_eq!(value(None), "-");
    }

    #[test]
    fn unrecognised_lines_need_the_flag() {
        let event = Event::UnrecognisedLine("XYZZY".to_owned());
        assert!(describe_event(&event, false).is_none());
        let line = describe_event(&event, true).unwrap();
        assert_eq!(
            (line.event.as_str(), line.value.as_str()),
            ("unrecognised", "XYZZY")
        );
    }

    #[test]
    fn lagged_reports_the_skipped_count() {
        let line = WatchLine::lagged(7);
        assert_eq!(
            (line.event.as_str(), line.value.as_str()),
            ("lagged", "7 events skipped")
        );
    }

    #[test]
    fn state_line_summarises_text_and_carries_the_report_in_json() {
        let mut report = StatusReport::unreachable("Living");
        report.main.power = Some(true);
        report.main.volume_db = Some(-30.0);
        report.main.source = Some("TV".to_owned());
        let line = WatchLine::state(&report).stamped("Living", &fixed_time());
        assert_eq!(
            line.value,
            "power on, volume -30.0 dB, muted -, source TV, sound mode -"
        );
        let mut json = Vec::new();
        line.write(&mut json, true, false).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["event"], "state");
        assert_eq!(value["state"]["main"]["volume_db"], -30.0);
        assert_eq!(value["state"]["device"], "Living");
        let plain = WatchLine::lagged(1).stamped("Living", &fixed_time());
        let mut json = Vec::new();
        plain.write(&mut json, true, false).unwrap();
        assert!(!String::from_utf8(json).unwrap().contains("\"state\""));
    }

    fn fixed_time() -> ZonedDateTime {
        jiff::civil::date(2026, 10, 21)
            .at(8, 5, 3, 0)
            .to_zoned_datetime(jiff::tz::offset(2).to_time_zone())
            .unwrap()
    }

    /// Scripts read this: milliseconds always, the offset as digits, also without one.
    #[test]
    fn stamped_time_has_milliseconds_and_a_numeric_offset() {
        let line = WatchLine::lagged(1).stamped("Living", &fixed_time());
        assert_eq!(line.time, "2026-10-21T08:05:03.000+02:00");
        assert_eq!(line.clock, "08:05:03.000");
        let without_offset = fixed_time().with_time_zone(jiff::tz::TimeZone::UTC);
        let line = WatchLine::lagged(1).stamped("Living", &without_offset);
        assert_eq!(line.time, "2026-10-21T06:05:03.000+00:00");
    }

    #[test]
    fn text_layout_shows_the_device_only_on_request() {
        let line = WatchLine::new("zone_volume", Some(Zone::Main), "-30.0 dB")
            .stamped("Living", &fixed_time());
        let mut text = Vec::new();
        line.write(&mut text, false, false).unwrap();
        line.write(&mut text, false, true).unwrap();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "08:05:03.000  zone_volume  main  -30.0 dB\n\
             08:05:03.000  [Living]  zone_volume  main  -30.0 dB\n"
        );
    }

    #[test]
    fn json_line_has_a_null_zone_when_there_is_none() {
        let line = WatchLine::lagged(1).stamped("Living", &fixed_time());
        let mut json = Vec::new();
        line.write(&mut json, true, false).unwrap();
        let text = String::from_utf8(json).unwrap();
        assert!(text.contains("\"zone\":null"), "{text}");
        assert!(text.contains("\"device\":\"Living\""), "{text}");
        assert!(!text.contains("clock"), "{text}");
    }
}
