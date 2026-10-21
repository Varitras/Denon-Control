use std::collections::BTreeMap;
use std::io::{self, Write};
use std::time::Duration;

use denon_core::{
    AudioState, ChannelCell, ChannelPresence, Command, Confirmation, ConnectionState, DiracSlot,
    HeosPlayer, NowPlaying, SleepTimer, Snapshot, SpeakerMap, Volume, VolumeDisplay, XmlElement,
    Zone, ZoneState,
};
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

const UNKNOWN: &str = "-";
const UNREACHABLE: &str = "unreachable";
const INDENT: &str = "  ";
const LABEL_GAP: &str = "  ";
const TWO_ZONES: u8 = 2;

type Rows = Vec<(String, String)>;

fn row(label: impl Into<String>, value: impl Into<String>) -> (String, String) {
    (label.into(), value.into())
}

fn or_unknown(value: Option<String>) -> String {
    value.unwrap_or_else(|| UNKNOWN.to_owned())
}

fn connection_name(state: ConnectionState) -> &'static str {
    match state {
        ConnectionState::Disconnected => "disconnected",
        ConnectionState::Connecting => "connecting",
        ConnectionState::Synchronising => "synchronising",
        ConnectionState::Online => "online",
        ConnectionState::Waiting { .. } => "waiting",
    }
}

/// Label column padded to the longest label of the block.
fn write_rows(stdout: &mut impl Write, rows: &[(String, String)]) -> io::Result<()> {
    let width = rows.iter().map(|(label, _)| label.len()).max().unwrap_or(0);
    for (label, value) in rows {
        writeln!(stdout, "{INDENT}{label:<width$}{LABEL_GAP}{value}")?;
    }
    Ok(())
}

#[derive(Debug, Default, Serialize)]
pub struct ZoneReport {
    pub power: Option<bool>,
    pub volume_db: Option<f32>,
    pub muted: Option<bool>,
    pub source: Option<String>,
    /// 0 when the timer is off.
    pub sleep_minutes: Option<u16>,
}

impl ZoneReport {
    fn from_state(zone: &ZoneState) -> Self {
        Self {
            power: zone.power,
            volume_db: zone.volume.map(Volume::decibels),
            muted: zone.muted,
            source: zone.source.as_ref().map(ToString::to_string),
            sleep_minutes: zone.sleep.map(|timer| match timer {
                SleepTimer::Off => 0,
                SleepTimer::Minutes(minutes) => minutes,
            }),
        }
    }

    fn rows(&self, prefix: &str) -> Rows {
        let sleep = self.sleep_minutes.map(|minutes| match minutes {
            0 => "off".to_owned(),
            minutes => format!("{minutes} min"),
        });
        vec![
            row(
                format!("{prefix} power"),
                or_unknown(self.power.map(on_standby)),
            ),
            row(
                format!("{prefix} volume"),
                or_unknown(self.volume_db.map(decibels)),
            ),
            row(
                format!("{prefix} muted"),
                or_unknown(self.muted.map(on_off)),
            ),
            row(format!("{prefix} source"), or_unknown(self.source.clone())),
            row(format!("{prefix} sleep timer"), or_unknown(sleep)),
        ]
    }
}

#[derive(Debug, Default, Serialize)]
pub struct SignalReport {
    pub format: Option<String>,
    pub sample_rate: Option<String>,
    pub channels: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StatusReport {
    pub device: String,
    pub connection: String,
    pub model: Option<String>,
    pub system_power: Option<bool>,
    pub main: ZoneReport,
    /// Absent unless the capabilities report two zones.
    pub zone2: Option<ZoneReport>,
    pub sound_mode: Option<String>,
    pub input_signal: SignalReport,
    /// 0 when the Dirac filter is off.
    pub dirac_slot: Option<u8>,
}

impl StatusReport {
    pub fn from_snapshot(device: &str, snapshot: &Snapshot) -> Self {
        let state = &snapshot.state;
        let has_zone2 = snapshot
            .capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.zones >= TWO_ZONES);
        Self {
            device: device.to_owned(),
            connection: connection_name(snapshot.connection).to_owned(),
            model: state
                .identity
                .as_ref()
                .map(|identity| identity.model.clone()),
            system_power: state.system_power,
            main: ZoneReport::from_state(&state.main),
            zone2: has_zone2.then(|| ZoneReport::from_state(&state.zone2)),
            sound_mode: state.audio.sound_mode.as_ref().map(ToString::to_string),
            input_signal: SignalReport {
                format: state.signal.input_format.clone(),
                sample_rate: state.signal.sample_rate.clone(),
                channels: state.signal.channel_layout.clone(),
            },
            dirac_slot: state
                .audio
                .dirac_active_slot
                .map(|slot| slot.unwrap_or_default()),
        }
    }

    pub fn unreachable(device: &str) -> Self {
        Self {
            device: device.to_owned(),
            connection: UNREACHABLE.to_owned(),
            model: None,
            system_power: None,
            main: ZoneReport::default(),
            zone2: None,
            sound_mode: None,
            input_signal: SignalReport::default(),
            dirac_slot: None,
        }
    }

    fn rows(&self) -> Rows {
        let dirac = self.dirac_slot.map(|slot| match slot {
            0 => "off".to_owned(),
            slot => format!("slot {slot}"),
        });
        let signal = &self.input_signal;
        let mut rows = vec![
            row("Connection", self.connection.clone()),
            row("Model", or_unknown(self.model.clone())),
            row(
                "Receiver power",
                or_unknown(self.system_power.map(on_standby)),
            ),
        ];
        rows.extend(self.main.rows("Main zone"));
        if let Some(zone2) = &self.zone2 {
            rows.extend(zone2.rows("Zone 2"));
        }
        rows.push(row("Sound mode", or_unknown(self.sound_mode.clone())));
        rows.push(row("Signal format", or_unknown(signal.format.clone())));
        rows.push(row("Sample rate", or_unknown(signal.sample_rate.clone())));
        rows.push(row("Channels", or_unknown(signal.channels.clone())));
        rows.push(row("Dirac filter", or_unknown(dirac)));
        rows
    }
}

/// JSON is always a list, so its shape does not depend on how many devices were selected.
pub fn write_status(
    stdout: &mut impl Write,
    reports: &[StatusReport],
    json: bool,
) -> io::Result<()> {
    if json {
        return write_json(stdout, &reports);
    }
    for (position, report) in reports.iter().enumerate() {
        if position > 0 {
            writeln!(stdout)?;
        }
        writeln!(stdout, "{}", report.device)?;
        write_rows(stdout, &report.rows())?;
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct XmlReport {
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub text: Option<String>,
    pub children: Vec<XmlReport>,
}

impl From<&XmlElement> for XmlReport {
    fn from(element: &XmlElement) -> Self {
        Self {
            name: element.name.clone(),
            attributes: element.attributes.clone(),
            text: element.text.clone(),
            children: element.children.iter().map(Self::from).collect(),
        }
    }
}

fn write_xml_text(stdout: &mut impl Write, element: &XmlElement, depth: usize) -> io::Result<()> {
    let indent = INDENT.repeat(depth);
    write!(stdout, "{indent}{}", element.name)?;
    for (name, value) in &element.attributes {
        write!(stdout, " {name}=\"{value}\"")?;
    }
    if let Some(text) = &element.text {
        write!(stdout, ": {text}")?;
    }
    writeln!(stdout)?;
    for child in &element.children {
        write_xml_text(stdout, child, depth + 1)?;
    }
    Ok(())
}

pub fn write_xml_tree(stdout: &mut impl Write, element: &XmlElement, json: bool) -> io::Result<()> {
    if json {
        return write_json(stdout, &XmlReport::from(element));
    }
    write_xml_text(stdout, element, 0)
}

pub fn write_xml_trees(
    stdout: &mut impl Write,
    elements: &[XmlElement],
    json: bool,
) -> io::Result<()> {
    if json {
        let reports: Vec<XmlReport> = elements.iter().map(XmlReport::from).collect();
        return write_json(stdout, &reports);
    }
    for element in elements {
        write_xml_text(stdout, element, 0)?;
    }
    Ok(())
}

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
            slot.index, slot.name, slot.filter_type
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

#[derive(Debug, Serialize)]
pub struct NowPlayingReport {
    song: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    station: Option<String>,
    source_id: Option<i64>,
}

impl From<&NowPlaying> for NowPlayingReport {
    fn from(playing: &NowPlaying) -> Self {
        Self {
            song: playing.song.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
            station: playing.station.clone(),
            source_id: playing.source_id,
        }
    }
}

impl NowPlayingReport {
    fn rows(&self) -> Rows {
        vec![
            row("Song", or_unknown(self.song.clone())),
            row("Artist", or_unknown(self.artist.clone())),
            row("Album", or_unknown(self.album.clone())),
            row("Station", or_unknown(self.station.clone())),
            row(
                "Source id",
                or_unknown(self.source_id.map(|identifier| identifier.to_string())),
            ),
        ]
    }
}

/// `None` is the main zone playing no HEOS source: JSON `null`, text a plain statement.
pub fn write_now_playing(
    stdout: &mut impl Write,
    playing: Option<&NowPlaying>,
    json: bool,
) -> io::Result<()> {
    let report = playing.map(NowPlayingReport::from);
    if json {
        return write_json(stdout, &report);
    }
    match report {
        Some(report) => write_rows(stdout, &report.rows()),
        None => writeln!(stdout, "Nothing playing"),
    }
}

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

impl From<&SpeakerMap> for SpeakerMapReport {
    fn from(map: &SpeakerMap) -> Self {
        Self {
            input_signal: cell_reports(&map.input_signal),
            active_speakers: cell_reports(&map.active_speakers),
            skipped_entries: map.skipped_entries,
        }
    }
}

impl SpeakerMapReport {
    fn rows(&self) -> Rows {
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

#[derive(Debug, Serialize)]
struct QuickSelectReport {
    main: Option<u8>,
    zone2: Option<u8>,
}

#[derive(Debug, Serialize)]
struct SignalDetailsReport {
    input_resolution: Option<String>,
    output_resolution: Option<String>,
    active_speakers: Option<String>,
    input_channels: Option<String>,
}

#[derive(Debug, Serialize)]
struct DiracSlotStateReport {
    name: Option<String>,
    filter_loaded: Option<bool>,
    filter_type: Option<String>,
}

#[derive(Debug, Serialize)]
struct AudioReport {
    dynamic_eq: Option<bool>,
    dynamic_volume: Option<String>,
    mult_eq: Option<String>,
    reference_level: Option<u8>,
    tone_control: Option<bool>,
    subwoofer_mode: Option<bool>,
    bass_db: Option<f32>,
    treble_db: Option<f32>,
    lfe_db: Option<f32>,
    dynamic_compression: Option<String>,
    cinema_eq: Option<bool>,
    loudness_management: Option<bool>,
    subwoofer_levels_db: BTreeMap<u8, f32>,
    channel_volumes_db: BTreeMap<String, f32>,
    dirac_slots: BTreeMap<u8, DiracSlotStateReport>,
}

fn joined(parts: &[Option<&str>]) -> String {
    let present: Vec<&str> = parts.iter().copied().flatten().collect();
    present.join(", ")
}

impl AudioReport {
    fn from_state(audio: &AudioState) -> Self {
        Self {
            dynamic_eq: audio.dynamic_eq,
            dynamic_volume: audio.dynamic_volume.as_ref().map(ToString::to_string),
            mult_eq: audio.mult_eq.as_ref().map(ToString::to_string),
            reference_level: audio.reference_level,
            tone_control: audio.tone_control,
            subwoofer_mode: audio.subwoofer_mode,
            bass_db: audio.bass.map(f32::from),
            treble_db: audio.treble.map(f32::from),
            lfe_db: audio.lfe.map(f32::from),
            dynamic_compression: audio.dynamic_compression.as_ref().map(ToString::to_string),
            cinema_eq: audio.cinema_eq,
            loudness_management: audio.loudness_management,
            subwoofer_levels_db: audio
                .subwoofer_levels
                .iter()
                .map(|(index, level)| (*index, level.decibels()))
                .collect(),
            channel_volumes_db: audio
                .channel_volumes
                .iter()
                .map(|(channel, level)| (channel.to_string(), level.decibels()))
                .collect(),
            dirac_slots: audio
                .dirac_slots
                .iter()
                .map(|(index, slot)| {
                    (
                        *index,
                        DiracSlotStateReport {
                            name: slot.name.clone(),
                            filter_loaded: slot.filter_loaded,
                            filter_type: slot.filter_type.clone(),
                        },
                    )
                })
                .collect(),
        }
    }

    fn rows(&self) -> Rows {
        let decibel_row =
            |label: &str, value: Option<f32>| row(label, or_unknown(value.map(decibels)));
        let flag_row = |label: &str, value: Option<bool>| row(label, or_unknown(value.map(on_off)));
        let mut rows = vec![
            flag_row("Dynamic EQ", self.dynamic_eq),
            row("Dynamic volume", or_unknown(self.dynamic_volume.clone())),
            row("MultEQ", or_unknown(self.mult_eq.clone())),
            row(
                "Reference level",
                or_unknown(self.reference_level.map(|level| level.to_string())),
            ),
            flag_row("Tone control", self.tone_control),
            flag_row("Subwoofer output", self.subwoofer_mode),
            decibel_row("Bass", self.bass_db),
            decibel_row("Treble", self.treble_db),
            decibel_row("LFE", self.lfe_db),
            row(
                "Dynamic compression",
                or_unknown(self.dynamic_compression.clone()),
            ),
            flag_row("Cinema EQ", self.cinema_eq),
            flag_row("Loudness management", self.loudness_management),
        ];
        for (index, level) in &self.subwoofer_levels_db {
            rows.push(row(format!("Subwoofer {index} level"), decibels(*level)));
        }
        for (channel, level) in &self.channel_volumes_db {
            rows.push(row(format!("Channel {channel} level"), decibels(*level)));
        }
        for (index, slot) in &self.dirac_slots {
            let loaded = slot
                .filter_loaded
                .map(|loaded| if loaded { "loaded" } else { "empty" });
            let detail = joined(&[slot.name.as_deref(), slot.filter_type.as_deref(), loaded]);
            rows.push(row(format!("Dirac slot {index}"), detail));
        }
        rows
    }
}

#[derive(Debug, Serialize)]
struct SourceReport {
    name: Option<String>,
    used: Option<bool>,
}

#[derive(Debug, Serialize)]
struct CapabilitiesReport {
    model: String,
    zones: u8,
    has_dirac: bool,
    has_audyssey: bool,
}

/// Everything the receiver state holds; the status fields come first and stay flat.
#[derive(Debug, Serialize)]
pub struct SnapshotReport {
    #[serde(flatten)]
    status: StatusReport,
    maximum_volume_db: Option<f32>,
    volume_display: Option<String>,
    quick_select: QuickSelectReport,
    signal_details: SignalDetailsReport,
    audio: AudioReport,
    sources: BTreeMap<String, SourceReport>,
    media: Option<NowPlayingReport>,
    speaker_map: Option<SpeakerMapReport>,
    unrecognised: Vec<String>,
    capabilities: Option<CapabilitiesReport>,
}

impl SnapshotReport {
    pub fn from_snapshot(device: &str, snapshot: &Snapshot) -> Self {
        let state = &snapshot.state;
        Self {
            status: StatusReport::from_snapshot(device, snapshot),
            maximum_volume_db: state.maximum_volume.map(Volume::decibels),
            volume_display: state.main.volume_display.map(|display| match display {
                VolumeDisplay::Absolute => "absolute".to_owned(),
                VolumeDisplay::Relative => "relative".to_owned(),
            }),
            quick_select: QuickSelectReport {
                main: state.main.quick_select,
                zone2: state.zone2.quick_select,
            },
            signal_details: SignalDetailsReport {
                input_resolution: state.signal.input_resolution.clone(),
                output_resolution: state.signal.output_resolution.clone(),
                active_speakers: state.signal.active_speakers.clone(),
                input_channels: state.signal.input_channels.clone(),
            },
            audio: AudioReport::from_state(&state.audio),
            sources: state
                .sources
                .iter()
                .map(|(token, info)| {
                    (
                        token.clone(),
                        SourceReport {
                            name: info.name.clone(),
                            used: info.used,
                        },
                    )
                })
                .collect(),
            media: state.media.as_ref().map(NowPlayingReport::from),
            speaker_map: state.speaker_map.as_ref().map(SpeakerMapReport::from),
            unrecognised: state.unrecognised.iter().cloned().collect(),
            capabilities: snapshot
                .capabilities
                .as_ref()
                .map(|capabilities| CapabilitiesReport {
                    model: capabilities.model.clone(),
                    zones: capabilities.zones,
                    has_dirac: capabilities.has_dirac,
                    has_audyssey: capabilities.has_audyssey,
                }),
        }
    }

    fn rows(&self) -> Rows {
        let details = &self.signal_details;
        let mut rows = self.status.rows();
        rows.push(row(
            "Maximum volume",
            or_unknown(self.maximum_volume_db.map(decibels)),
        ));
        rows.push(row(
            "Volume display",
            or_unknown(self.volume_display.clone()),
        ));
        rows.push(row(
            "Main quick select",
            or_unknown(self.quick_select.main.map(|slot| slot.to_string())),
        ));
        rows.push(row(
            "Zone 2 quick select",
            or_unknown(self.quick_select.zone2.map(|slot| slot.to_string())),
        ));
        rows.push(row(
            "Input resolution",
            or_unknown(details.input_resolution.clone()),
        ));
        rows.push(row(
            "Output resolution",
            or_unknown(details.output_resolution.clone()),
        ));
        rows.push(row(
            "Active speaker map",
            or_unknown(details.active_speakers.clone()),
        ));
        rows.push(row(
            "Input channel map",
            or_unknown(details.input_channels.clone()),
        ));
        rows.extend(self.audio.rows());
        for (token, source) in &self.sources {
            let used = source.used.map(|used| if used { "used" } else { "unused" });
            rows.push(row(
                format!("Source {token}"),
                joined(&[source.name.as_deref(), used]),
            ));
        }
        if let Some(media) = &self.media {
            rows.extend(media.rows());
        }
        if let Some(map) = &self.speaker_map {
            rows.extend(map.rows());
        }
        for line in &self.unrecognised {
            rows.push(row("Unrecognised", line.clone()));
        }
        rows
    }

    pub fn write(&self, stdout: &mut impl Write, json: bool) -> io::Result<()> {
        if json {
            return write_json(stdout, self);
        }
        writeln!(stdout, "{}", self.status.device)?;
        write_rows(stdout, &self.rows())
    }
}

#[derive(Debug, Serialize)]
pub struct PlayerReport {
    name: String,
    model: String,
    ip: String,
    pid: i64,
    version: String,
}

impl From<&HeosPlayer> for PlayerReport {
    fn from(player: &HeosPlayer) -> Self {
        Self {
            name: player.name.clone(),
            model: player.model.clone(),
            ip: player.ip.clone(),
            pid: player.pid,
            version: player.version.clone(),
        }
    }
}

pub fn write_players(
    stdout: &mut impl Write,
    players: &[HeosPlayer],
    json: bool,
) -> io::Result<()> {
    let reports: Vec<PlayerReport> = players.iter().map(PlayerReport::from).collect();
    if json {
        return write_json(stdout, &reports);
    }
    if reports.is_empty() {
        return writeln!(stdout, "No receivers found");
    }
    for player in &reports {
        writeln!(
            stdout,
            "{}{LABEL_GAP}{}{LABEL_GAP}{}",
            player.name, player.model, player.ip
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    use denon_core::{
        Capabilities, ConnectionState, ReceiverState, SleepTimer, SoundMode, Source, Volume,
    };

    fn snapshot(zones: u8) -> Snapshot {
        let mut state = ReceiverState {
            identity: Some(denon_core::Identity {
                model: "AVR-X3800H".to_owned(),
                mac: None,
                serial: None,
                firmware: Default::default(),
            }),
            system_power: Some(true),
            ..ReceiverState::default()
        };
        state.main.power = Some(true);
        state.main.volume = Some(Volume::from_decibels(-30.0).unwrap());
        state.main.muted = Some(false);
        state.main.source = Some(Source::from_token("SAT/CBL"));
        state.main.sleep = Some(SleepTimer::Minutes(30));
        state.audio.sound_mode = Some(SoundMode::from_token("DOLBY ATMOS"));
        state.audio.dirac_active_slot = Some(Some(2));
        state.signal.input_format = Some("Dolby TrueHD".to_owned());
        state.signal.sample_rate = Some("48 kHz".to_owned());
        Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: Some(Capabilities {
                model: "AVR-X3800H".to_owned(),
                mac: None,
                zones,
                has_dirac: true,
                has_audyssey: true,
                maximum_volume: None,
                supported_commands: BTreeSet::new(),
                sources: Vec::new(),
            }),
        }
    }

    const STATUS_TEXT: &str = "Living room
  Connection             online
  Model                  AVR-X3800H
  Receiver power         on
  Main zone power        on
  Main zone volume       -30.0 dB
  Main zone muted        off
  Main zone source       SAT/CBL
  Main zone sleep timer  30 min
  Sound mode             DOLBY ATMOS
  Signal format          Dolby TrueHD
  Sample rate            48 kHz
  Channels               -
  Dirac filter           slot 2
";

    #[test]
    fn status_text_layout() {
        let report = StatusReport::from_snapshot("Living room", &snapshot(1));
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        assert_eq!(String::from_utf8(text).unwrap(), STATUS_TEXT);
    }

    #[test]
    fn status_json_fields() {
        let report = StatusReport::from_snapshot("Living room", &snapshot(1));
        let mut json = Vec::new();
        write_status(&mut json, &[report], true).unwrap();
        assert_eq!(
            String::from_utf8(json).unwrap(),
            "[{\"device\":\"Living room\",\"connection\":\"online\",\"model\":\"AVR-X3800H\",\"system_power\":true,\"main\":{\"power\":true,\"volume_db\":-30.0,\"muted\":false,\"source\":\"SAT/CBL\",\"sleep_minutes\":30},\"zone2\":null,\"sound_mode\":\"DOLBY ATMOS\",\"input_signal\":{\"format\":\"Dolby TrueHD\",\"sample_rate\":\"48 kHz\",\"channels\":null},\"dirac_slot\":2}]
"
        );
    }

    #[test]
    fn unknown_values_render_as_dash() {
        let unknown = Snapshot {
            connection: ConnectionState::Online,
            state: ReceiverState::default(),
            capabilities: None,
        };
        let report = StatusReport::from_snapshot("Living room", &unknown);
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.contains(
                "  Model                  -
"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "  Main zone volume       -
"
            ),
            "{text}"
        );
        assert!(
            text.contains(
                "  Dirac filter           -
"
            ),
            "{text}"
        );
    }

    #[test]
    fn zone2_is_reported_only_for_two_zone_models() {
        let one = StatusReport::from_snapshot("A", &snapshot(1));
        let two = StatusReport::from_snapshot("A", &snapshot(2));
        assert!(one.zone2.is_none());
        assert!(two.zone2.is_some());
    }

    #[test]
    fn unreachable_device_keeps_its_name_and_blank_values() {
        let report = StatusReport::unreachable("Bedroom");
        let mut text = Vec::new();
        write_status(&mut text, &[report], false).unwrap();
        let text = String::from_utf8(text).unwrap();
        assert!(
            text.starts_with(
                "Bedroom
  Connection"
            ),
            "{text}"
        );
        assert!(text.contains("unreachable"), "{text}");
    }

    #[test]
    fn xml_tree_is_indented_with_attributes_and_text() {
        let leaf = denon_core::XmlElement {
            name: "item".to_owned(),
            attributes: [("id".to_owned(), "7".to_owned())].into(),
            text: Some("on".to_owned()),
            children: Vec::new(),
        };
        let root = denon_core::XmlElement {
            name: "page".to_owned(),
            attributes: Default::default(),
            text: None,
            children: vec![leaf],
        };
        let mut text = Vec::new();
        write_xml_trees(&mut text, &[root], false).unwrap();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "page
  item id=\"7\": on
"
        );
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
