use std::collections::BTreeMap;
use std::io::{self, Write};

use denon_core::{
    AudioState, DeviceDetailKind, DeviceSettings, Identity, Snapshot, SoundDetailKind,
    SoundModeMenu, Volume, VolumeDisplay, is_speaker_setup_value, menu_sound_mode,
};
use serde::Serialize;

use super::device_detail::device_detail_text;
use super::layout::{
    Rows, decibels, joined, on_off, or_unknown, row, write_json, write_rows, yes_no,
};
use super::media::NowPlayingReport;
use super::receiver_names::ReceiverNamesReport;
use super::setup_value::setup_value_text;
use super::sound_detail::{availability_name, sound_detail_text};
use super::speaker::SpeakerMapReport;
use super::status::StatusReport;
use super::zone2_setting::zone2_setting_list;

/// The model is reported with the status; this adds what identifies the unit.
#[derive(Debug, Serialize)]
struct IdentityReport {
    mac: Option<String>,
    serial: Option<String>,
    firmware: BTreeMap<String, String>,
}

impl From<&Identity> for IdentityReport {
    fn from(identity: &Identity) -> Self {
        Self {
            mac: identity.mac.clone(),
            serial: identity.serial.clone(),
            firmware: identity.firmware.clone(),
        }
    }
}

impl IdentityReport {
    fn rows(&self) -> Rows {
        let mut rows = vec![
            row("MAC address", or_unknown(self.mac.clone())),
            row("Serial number", or_unknown(self.serial.clone())),
        ];
        for (part, version) in &self.firmware {
            rows.push(row(format!("Firmware {part}"), version.clone()));
        }
        rows
    }
}

/// The receiver's own tokens (`AUTO`, `DAR`, `30M` …), like the sound mode.
#[derive(Debug, Serialize)]
struct DeviceSettingsReport {
    eco: Option<String>,
    dimmer: Option<String>,
    auto_standby: Option<String>,
    details: Vec<NamedValueReport>,
    services: DeviceServicesReport,
    names: ReceiverNamesReport,
}

/// One reported value by its stable name; used for the device details, zone 2
/// settings and setup values.
#[derive(Debug, Serialize)]
pub(super) struct NamedValueReport {
    pub(super) name: &'static str,
    pub(super) value: String,
}

/// `None` while unknown.
#[derive(Debug, Serialize)]
struct DeviceServicesReport {
    airplay: Option<bool>,
    spotify: Option<bool>,
    setup_lock: Option<bool>,
    menu_lock: Option<bool>,
}

impl From<&DeviceSettings> for DeviceSettingsReport {
    fn from(settings: &DeviceSettings) -> Self {
        Self {
            eco: settings.eco.as_ref().map(ToString::to_string),
            dimmer: settings.dimmer.as_ref().map(ToString::to_string),
            auto_standby: settings.auto_standby.as_ref().map(ToString::to_string),
            details: DeviceDetailKind::ALL
                .iter()
                .filter_map(|kind| {
                    let detail = settings.details.get(kind)?;
                    Some(NamedValueReport {
                        name: kind.slug(),
                        value: device_detail_text(detail),
                    })
                })
                .collect(),
            services: DeviceServicesReport {
                airplay: settings.services.airplay,
                spotify: settings.services.spotify,
                setup_lock: settings.services.setup_lock,
                menu_lock: settings.services.menu_lock,
            },
            names: ReceiverNamesReport::from(&settings.names),
        }
    }
}

impl DeviceSettingsReport {
    fn rows(&self) -> Rows {
        let mut rows = vec![
            row("ECO mode", or_unknown(self.eco.clone())),
            row("Dimmer", or_unknown(self.dimmer.clone())),
            row("Auto standby", or_unknown(self.auto_standby.clone())),
        ];
        rows.extend(
            self.details
                .iter()
                .map(|detail| row(format!("Device detail {}", detail.name), &detail.value)),
        );
        let services = [
            ("AirPlay", self.services.airplay),
            ("Spotify Connect", self.services.spotify),
            ("Setup lock", self.services.setup_lock),
            ("Menu lock", self.services.menu_lock),
        ];
        rows.extend(
            services
                .into_iter()
                .map(|(label, state)| row(label, or_unknown(state.map(on_off)))),
        );
        rows.extend(self.names.rows());
        rows
    }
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
struct MenuEntryReport {
    category: String,
    name: String,
    active: bool,
    /// The `MS` token the name table maps the name to; `None` when the name is not in it.
    mode: Option<String>,
}

#[derive(Debug, Serialize)]
struct SoundModeMenuReport {
    category: Option<String>,
    entries: Vec<MenuEntryReport>,
}

impl SoundModeMenuReport {
    fn from_menu(menu: &SoundModeMenu) -> Self {
        let entries = menu
            .entries
            .iter()
            .map(|entry| MenuEntryReport {
                category: entry.category.to_string(),
                name: entry.name.clone(),
                active: entry.active,
                mode: menu_sound_mode(&entry.name).map(|mode| mode.mode.token().to_owned()),
            })
            .collect();
        Self {
            category: menu.category.as_ref().map(ToString::to_string),
            entries,
        }
    }

    fn rows(&self) -> Rows {
        let mut rows = vec![row(
            "Sound mode category",
            or_unknown(self.category.clone()),
        )];
        for entry in &self.entries {
            let mode = entry.mode.as_deref().unwrap_or("unknown");
            let active = if entry.active { ", active" } else { "" };
            rows.push(row(
                format!("Sound mode menu {}", entry.category),
                format!("{} ({mode}{active})", entry.name),
            ));
        }
        rows
    }
}

#[derive(Debug, Serialize)]
struct SoundDetailReport {
    name: &'static str,
    value: String,
    /// `None` when unknown, as for the details without an AppCommand0300 parameter.
    availability: Option<&'static str>,
}

impl SoundDetailReport {
    /// In `SoundDetailKind::ALL` order, only the details the receiver reported.
    fn from_state(audio: &AudioState) -> Vec<Self> {
        SoundDetailKind::ALL
            .iter()
            .filter_map(|kind| {
                let detail = audio.sound_details.get(kind)?;
                Some(Self {
                    name: kind.slug(),
                    value: sound_detail_text(detail),
                    availability: audio
                        .sound_detail_availability
                        .get(kind)
                        .map(|availability| availability_name(*availability)),
                })
            })
            .collect()
    }

    fn row(&self) -> (String, String) {
        let availability = self.availability.unwrap_or("availability unknown");
        row(
            format!("Sound detail {}", self.name),
            format!("{} ({availability})", self.value),
        )
    }
}

#[derive(Debug, Serialize)]
struct AudioReport {
    audyssey_calibrated: Option<bool>,
    sound_mode_menu: Option<SoundModeMenuReport>,
    sound_details: Vec<SoundDetailReport>,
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
    /// By speaker preset: whether its layout changed since the Dirac filters were exported.
    dirac_layout_changed: BTreeMap<&'static str, bool>,
}

impl AudioReport {
    fn from_state(audio: &AudioState) -> Self {
        Self {
            audyssey_calibrated: audio.audyssey_calibrated,
            sound_mode_menu: audio
                .sound_mode_menu
                .as_ref()
                .map(SoundModeMenuReport::from_menu),
            sound_details: SoundDetailReport::from_state(audio),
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
            dirac_layout_changed: audio
                .dirac_layout_changed
                .iter()
                .map(|(preset, changed)| (preset.token(), *changed))
                .collect(),
        }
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

/// The receiver state the snapshot shows (not every field: the speaker setup and HEOS
/// playback, among others, have their own reads); the status fields come first and stay flat.
#[derive(Debug, Serialize)]
pub struct SnapshotReport {
    #[serde(flatten)]
    status: StatusReport,
    identity: Option<IdentityReport>,
    maximum_volume_db: Option<f32>,
    volume_display: Option<String>,
    quick_select: QuickSelectReport,
    signal_details: SignalDetailsReport,
    audio: AudioReport,
    device_settings: DeviceSettingsReport,
    zone2_settings: Vec<NamedValueReport>,
    setup_values: Vec<NamedValueReport>,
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
            identity: state.identity.as_ref().map(IdentityReport::from),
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
            device_settings: DeviceSettingsReport::from(&state.device),
            zone2_settings: zone2_setting_list(&state.zone2_settings)
                .into_iter()
                .map(|(name, value)| NamedValueReport { name, value })
                .collect(),
            setup_values: state
                .setup_values
                .iter()
                .filter(|(kind, _)| !is_speaker_setup_value(**kind))
                .map(|(kind, value)| NamedValueReport {
                    name: kind.slug(),
                    value: setup_value_text(*kind, value),
                })
                .collect(),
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
}

impl AudioReport {
    fn rows(&self) -> Rows {
        let decibel_row =
            |label: &str, value: Option<f32>| row(label, or_unknown(value.map(decibels)));
        let flag_row = |label: &str, value: Option<bool>| row(label, or_unknown(value.map(on_off)));
        let calibrated = self.audyssey_calibrated.map(yes_no);
        let mut rows = vec![
            row("Audyssey calibrated", or_unknown(calibrated)),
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
        if let Some(menu) = &self.sound_mode_menu {
            rows.extend(menu.rows());
        }
        rows.extend(self.sound_details.iter().map(SoundDetailReport::row));
        for (index, slot) in &self.dirac_slots {
            let loaded = slot
                .filter_loaded
                .map(|loaded| if loaded { "loaded" } else { "empty" });
            let detail = joined(&[slot.name.as_deref(), slot.filter_type.as_deref(), loaded]);
            rows.push(row(format!("Dirac slot {index}"), detail));
        }
        for (preset, changed) in &self.dirac_layout_changed {
            let label = format!("Dirac layout changed, preset {preset}");
            rows.push(row(label, yes_no(*changed)));
        }
        rows
    }
}

impl SnapshotReport {
    fn rows(&self) -> Rows {
        let details = &self.signal_details;
        let mut rows = self.status.rows();
        if let Some(identity) = &self.identity {
            rows.extend(identity.rows());
        }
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
        rows.extend(self.device_settings.rows());
        rows.extend(
            self.zone2_settings
                .iter()
                .map(|setting| row(format!("Zone 2 setting {}", setting.name), &setting.value)),
        );
        rows.extend(
            self.setup_values
                .iter()
                .map(|setup| row(format!("Setup value {}", setup.name), &setup.value)),
        );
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
