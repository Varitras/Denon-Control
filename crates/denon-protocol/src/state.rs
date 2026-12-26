use std::collections::{BTreeMap, VecDeque};
use std::fmt;

use crate::change::{
    AutoStandby, Changed, Channel, DimmerLevel, DynamicVolumeLevel, EcoMode, KnownChannel,
    MultEqMode, SleepTimer, SoundMode, SoundModeMenu, SoundModeMenuEntry, Source, StateChange,
    Zone, shortened,
};
use crate::device_detail::{DeviceDetail, DeviceDetailKind, SpeakerPreset};
use crate::device_services::DeviceServices;
use crate::equalizer::{
    EqualizerBands, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, SpeakerCurves,
};
use crate::hdmi_info::{
    HdmiOutput, HdmiSignal, HdmiState, HdmiTelevision, InOut, ResolutionEntry, SignalSide,
};
use crate::receiver_names::ReceiverNames;
use crate::setup_value::{
    SetupEntry, SetupLine, SetupQuery, SetupValue, SetupValueKind, VIDEO_SELECT_OFF,
    VIDEO_SELECT_ON,
};
use crate::sound_detail::{SoundDetail, SoundDetailKind};
use crate::sound_detail_availability::{Availability, center_spread_availability};
use crate::source_setup::{Connector, ConnectorKind, HdcpSetting, SignalFormat, SourceInputMode};
use crate::speaker_setup::SpeakerSetup;
use crate::zone2_setting::{
    Zone2AutoStandby, Zone2Channel, Zone2Channels, Zone2HdmiAudio, Zone2Setting,
};
use crate::{ChannelLevel, HeosPlayback, NowPlaying, SpeakerMap, Volume, VolumeDisplay};

pub const UNRECOGNISED_LINE_CAPACITY: usize = 200;
const WIRED_MAC_INTERFACE: &str = "MAC";

#[derive(Clone, PartialEq, Eq)]
pub struct Identity {
    pub model: String,
    pub mac: Option<String>,
    pub serial: Option<String>,
    /// Version per firmware part: the `SSINFFRM` parts (`AVR`, `DTS` …) and the version
    /// entries of the `VIALL` dump (`MAIN`, `DSP`, `HEOSVER` …) under the device's names.
    pub firmware: BTreeMap<String, String>,
}

impl fmt::Debug for Identity {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Identity")
            .field("model", &self.model)
            .field("mac", &self.mac.as_deref().map(shortened))
            .field("serial", &self.serial.as_deref().map(shortened))
            .field("firmware", &self.firmware)
            .finish()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ZoneState {
    pub power: Option<bool>,
    pub volume: Option<Volume>,
    /// The device's display preference for volume; read over HTTP during synchronisation,
    /// so only the main zone carries it.
    pub volume_display: Option<VolumeDisplay>,
    pub muted: Option<bool>,
    pub source: Option<Source>,
    pub sleep: Option<SleepTimer>,
    pub quick_select: Option<u8>,
}

/// Zone 2's tone and output settings; levels in decibels relative to flat.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Zone2Settings {
    pub bass: Option<i8>,
    pub treble: Option<i8>,
    pub front_left: Option<i8>,
    pub front_right: Option<i8>,
    pub channels: Option<Zone2Channels>,
    pub high_pass: Option<bool>,
    pub hdmi_audio: Option<Zone2HdmiAudio>,
    pub auto_standby: Option<Zone2AutoStandby>,
}

impl Zone2Settings {
    /// `true` when the stored value changed.
    fn store(&mut self, setting: Zone2Setting) -> bool {
        match setting {
            Zone2Setting::Bass(decibels) => update(&mut self.bass, decibels),
            Zone2Setting::Treble(decibels) => update(&mut self.treble, decibels),
            Zone2Setting::ChannelLevel {
                channel: Zone2Channel::FrontLeft,
                decibels,
            } => update(&mut self.front_left, decibels),
            Zone2Setting::ChannelLevel {
                channel: Zone2Channel::FrontRight,
                decibels,
            } => update(&mut self.front_right, decibels),
            Zone2Setting::Channels(channels) => update(&mut self.channels, channels),
            Zone2Setting::HighPass(on) => update(&mut self.high_pass, on),
            Zone2Setting::HdmiAudio(audio) => update(&mut self.hdmi_audio, audio),
            Zone2Setting::AutoStandby(standby) => update(&mut self.auto_standby, standby),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiracSlotState {
    pub name: Option<String>,
    pub filter_loaded: Option<bool>,
    pub filter_type: Option<String>,
}

/// Receiver settings outside the audio path.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DeviceSettings {
    pub eco: Option<EcoMode>,
    pub dimmer: Option<DimmerLevel>,
    pub auto_standby: Option<AutoStandby>,
    pub details: BTreeMap<DeviceDetailKind, DeviceDetail>,
    /// The receiver still looks for the Bluetooth headphones it already tells as connected.
    pub headphones_searched: bool,
    /// From AppCommand0300, read once per connection.
    pub services: DeviceServices,
    /// From AppCommand, read once per connection.
    pub names: ReceiverNames,
    /// Whether Web Control has the pages that print all setup values; `None` until Web Control
    /// was found on this connection.
    pub offers_setup_overview: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AudioState {
    /// From the Web Control audio page; `None` until it was read or on models without it.
    pub audyssey_calibrated: Option<bool>,
    pub sound_mode: Option<SoundMode>,
    /// `None` until the receiver sent a menu or its category; older models send neither.
    pub sound_mode_menu: Option<SoundModeMenu>,
    pub dynamic_eq: Option<bool>,
    pub dynamic_volume: Option<DynamicVolumeLevel>,
    pub mult_eq: Option<MultEqMode>,
    pub reference_level: Option<u8>,
    /// `Some(None)` when the receiver reported the Dirac filter off.
    pub dirac_active_slot: Option<Option<u8>>,
    pub dirac_slots: BTreeMap<u8, DiracSlotState>,
    /// Whether the speaker layout of a preset changed since the Dirac filters were exported: the
    /// receiver can then lose them with its next power cut, although it still lists them as loaded
    /// (X3800H, 2026-12-16). `false` does not tell that there are filters.
    pub dirac_layout_changed: BTreeMap<SpeakerPreset, bool>,
    /// The slot the receiver keeps per speaker preset and source token, for `kept_dirac_slot`. A
    /// change of it is told to nobody: only the one of the current source counts, and that is
    /// `dirac_active_slot`.
    #[doc(hidden)]
    pub dirac_slots_per_source: BTreeMap<(SpeakerPreset, String), Option<u8>>,
    pub tone_control: Option<bool>,
    pub subwoofer_mode: Option<bool>,
    pub bass: Option<i8>,
    pub treble: Option<i8>,
    pub subwoofer_levels: BTreeMap<u8, ChannelLevel>,
    pub channel_volumes: BTreeMap<Channel, ChannelLevel>,
    pub lfe: Option<i8>,
    pub sound_details: BTreeMap<SoundDetailKind, SoundDetail>,
    /// From the menu masks over Telnet or from AppCommand0300; a kind neither tells is missing
    /// here and unknown.
    pub sound_detail_availability: BTreeMap<SoundDetailKind, Availability>,
    /// Whether headphones are plugged into the receiver's jack; only the X3800H is known to tell.
    pub headphones_plugged: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SignalState {
    pub input_format: Option<String>,
    pub sample_rate: Option<String>,
    pub channel_layout: Option<String>,
    pub input_resolution: Option<String>,
    pub output_resolution: Option<String>,
    /// Raw `OPINFASP` digit map, decoded in `speaker_map`.
    pub active_speakers: Option<String>,
    /// Raw `OPINFINS` digit map, decoded in `speaker_map`.
    pub input_channels: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceInfo {
    pub name: Option<String>,
    pub used: Option<bool>,
    pub connectors: BTreeMap<ConnectorKind, Connector>,
    pub input_mode: Option<SourceInputMode>,
    /// Whole dB relative to the source's reference (`SSSLV`, 50 = 0 dB).
    pub level: Option<i8>,
    pub hdcp: Option<HdcpSetting>,
    /// `SSHDC<src>LIM`, meaning unknown.
    pub hdcp_limit: Option<String>,
    pub signal_format: Option<SignalFormat>,
    /// `SS48K<src>MRC`, meaning unknown.
    pub format_extra: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceiverState {
    /// Established by synchronisation from `Deviceinfo.xml`; firmware, MAC and serial lines
    /// only complete it and are dropped while it is `None`, because a model is always required.
    pub identity: Option<Identity>,
    pub system_power: Option<bool>,
    /// Main zone volume limit (`MVMAX`); the receiver reports none for zone 2.
    pub maximum_volume: Option<Volume>,
    pub main: ZoneState,
    pub zone2: ZoneState,
    pub zone2_settings: Zone2Settings,
    pub audio: AudioState,
    /// Queried on demand only; until then it holds what the receiver pushed on its own (setup
    /// levels on a source switch, other clients' setup changes).
    pub speaker_setup: SpeakerSetup,
    /// Values of the receiver's own setup menu; one it never told is missing. Those of the
    /// speakers and the analog video inputs are queried on demand only.
    pub setup_values: BTreeMap<SetupValueKind, SetupValue>,
    pub device: DeviceSettings,
    pub signal: SignalState,
    /// Whether the on-screen setup menu is open; `None` until read. It also closes by timeout
    /// and from the physical remote, so it can be stale until the next line or read.
    pub on_screen_menu: Option<bool>,
    /// The TVs on the HDMI outputs and the HDMI signal, read field by field.
    pub hdmi: HdmiState,
    /// Keyed by the device source token (`Source`'s `Display`).
    pub sources: BTreeMap<String, SourceInfo>,
    /// HEOS now playing, kept only while the main zone plays a HEOS source.
    pub media: Option<NowPlaying>,
    /// HEOS play state, mode, progress and queue, kept while the main zone plays a HEOS source;
    /// HEOS may report no title (`media` `None`) while this is known, for example after stop.
    pub playback: Option<HeosPlayback>,
    /// Input signal and active speakers as the receiver's info screen shows them; from the Telnet
    /// digits or its info page, so `None` until one of them told it.
    pub speaker_map: Option<SpeakerMap>,
    /// The most recent lines no parser rule recognised, oldest first. Diagnostics, not a
    /// value change, so `apply` returns `None` for them.
    pub unrecognised: VecDeque<String>,
    /// Entries of an `OPSMLALL` list still arriving; empty whenever no list is in flight.
    pub sound_mode_menu_incoming: Vec<SoundModeMenuEntry>,
    /// Lines of `SSINFMO<n>RES` lists still arriving, per output; a list replaces the stored
    /// one only at its `END`.
    #[doc(hidden)]
    pub hdmi_resolutions_incoming: BTreeMap<HdmiOutput, Vec<ResolutionEntry>>,
    /// Entries of setup lists still arriving; a list replaces the stored one only at its `END`.
    #[doc(hidden)]
    pub setup_lists_incoming: BTreeMap<SetupValueKind, Vec<SetupEntry>>,
}

impl ReceiverState {
    /// The Dirac slot the receiver keeps for the main zone's source with the active speaker preset,
    /// `Some(None)` for off. `None` while that is not known, and for a slot without a loaded
    /// filter: the receiver lists one for a preset that has none, and stays off.
    pub fn kept_dirac_slot(&self) -> Option<Option<u8>> {
        let source = self.main.source.as_ref()?.to_string();
        let preset = self.device.details.get(&DeviceDetailKind::SpeakerPreset)?;
        let DeviceDetail::SpeakerPreset(preset) = preset else {
            return None;
        };
        let slot = *self.audio.dirac_slots_per_source.get(&(*preset, source))?;
        let is_usable = slot.is_none_or(|slot| {
            let known = self.audio.dirac_slots.get(&slot);
            known.is_some_and(|known| known.filter_loaded == Some(true))
        });
        is_usable.then_some(slot)
    }

    /// Which speakers a graphic EQ curve is set for at once; `None` while the receiver has not told.
    pub fn equalizer_speakers(&self) -> Option<EqualizerSpeakers> {
        let told = self.setup_values.get(&SetupValueKind::EqualizerSpeakers)?;
        EqualizerSpeakers::from_token(told.single()?)
    }

    /// The curve of one speaker, the only thing the receiver stores. `None` while it has not told
    /// it, or not in a form it could be set back in.
    pub fn equalizer_curve(&self, channel: KnownChannel) -> Option<EqualizerBands> {
        let target = EqualizerTarget::Channel(channel);
        let told = self.setup_values.get(&target.speakers().curves())?;
        let mut entries = told.entries().iter();
        let entry = entries.find(|entry| Some(entry.name.as_str()) == target.name())?;
        Some(EqualizerCurve::from_told(target, &entry.value)?.tenths)
    }

    /// The curves of the speakers `target` covers, from the receiver's list of single speakers:
    /// what it tells for a pair or all may be one speaker's curve only. `None` while it told none
    /// of them.
    pub fn speaker_curves(&self, target: EqualizerTarget) -> Option<SpeakerCurves> {
        let told = |channel| Some((channel, self.equalizer_curve(channel)?));
        let curves: Vec<_> = target.channels().into_iter().filter_map(told).collect();
        (!curves.is_empty()).then_some(SpeakerCurves { target, curves })
    }

    /// Writes a set the receiver confirmed into the curves of the told speakers it covers: only
    /// the line of the set is echoed. For denon-core's own use.
    #[doc(hidden)]
    pub fn take_equalizer_curve(&mut self, set: &EqualizerCurve) -> Option<Changed> {
        let kind = SetupValueKind::EqualizerCurvesOfEach;
        let mut entries = self.setup_values.get(&kind)?.entries().to_vec();
        for channel in set.target.channels() {
            let target = EqualizerTarget::Channel(channel);
            let known = entries
                .iter_mut()
                .find(|entry| target.name() == Some(entry.name.as_str()));
            if let Some(known) = known {
                known.value = set.setup_line().value;
            }
        }
        self.store_setup_value(kind, SetupValue::List(entries))
    }

    /// Applies one parsed line; returns `Some` only when a stored value changed. For
    /// denon-core's own use; `StateChange` is not part of the application surface.
    #[doc(hidden)]
    pub fn apply(&mut self, change: StateChange) -> Option<Changed> {
        match change {
            StateChange::SystemPower { on } => {
                update(&mut self.system_power, on).then_some(Changed::SystemPower { on })
            }
            StateChange::ZonePower { zone, on } => update(&mut self.zone_mut(zone).power, on)
                .then_some(Changed::ZonePower { zone, on }),
            StateChange::ZoneVolume { zone, volume } => {
                update(&mut self.zone_mut(zone).volume, volume)
                    .then_some(Changed::ZoneVolume { zone, volume })
            }
            StateChange::MaximumVolume(volume) => {
                update(&mut self.maximum_volume, volume).then_some(Changed::MaximumVolume(volume))
            }
            StateChange::ZoneMute { zone, muted } => update(&mut self.zone_mut(zone).muted, muted)
                .then_some(Changed::ZoneMute { zone, muted }),
            StateChange::ZoneSource { zone, source } => {
                update(&mut self.zone_mut(zone).source, source.clone())
                    .then_some(Changed::ZoneSource { zone, source })
            }
            StateChange::Sleep { zone, timer } => update(&mut self.zone_mut(zone).sleep, timer)
                .then_some(Changed::Sleep { zone, timer }),
            StateChange::QuickSelect { zone, slot } => {
                update(&mut self.zone_mut(zone).quick_select, slot)
                    .then_some(Changed::QuickSelect { zone, slot })
            }
            StateChange::SoundMode(mode) => {
                let changed = update(&mut self.audio.sound_mode, mode.clone());
                let availability = with_center_spread(
                    self.audio.sound_detail_availability.clone(),
                    self.audio.sound_mode.as_ref(),
                );
                self.audio.sound_detail_availability = availability;
                changed.then_some(Changed::SoundMode(mode))
            }
            StateChange::DynamicEq(on) => {
                update(&mut self.audio.dynamic_eq, on).then_some(Changed::DynamicEq(on))
            }
            StateChange::DynamicVolume(level) => {
                update(&mut self.audio.dynamic_volume, level.clone())
                    .then_some(Changed::DynamicVolume(level))
            }
            StateChange::MultEq(mode) => {
                update(&mut self.audio.mult_eq, mode.clone()).then_some(Changed::MultEq(mode))
            }
            StateChange::ReferenceLevel(level) => update(&mut self.audio.reference_level, level)
                .then_some(Changed::ReferenceLevel(level)),
            StateChange::ToneControl(on) => {
                update(&mut self.audio.tone_control, on).then_some(Changed::ToneControl(on))
            }
            StateChange::SubwooferMode(on) => {
                update(&mut self.audio.subwoofer_mode, on).then_some(Changed::SubwooferMode(on))
            }
            StateChange::Bass(level) => {
                update(&mut self.audio.bass, level).then_some(Changed::Bass(level))
            }
            StateChange::Treble(level) => {
                update(&mut self.audio.treble, level).then_some(Changed::Treble(level))
            }
            StateChange::SubwooferLevel { index, level } => {
                update_entry(&mut self.audio.subwoofer_levels, index, level)
                    .then_some(Changed::SubwooferLevel { index, level })
            }
            StateChange::ChannelVolume { channel, level } => {
                update_entry(&mut self.audio.channel_volumes, channel.clone(), level)
                    .then_some(Changed::ChannelVolume { channel, level })
            }
            StateChange::Lfe(level) => {
                update(&mut self.audio.lfe, level).then_some(Changed::Lfe(level))
            }
            StateChange::Eco(mode) => {
                update(&mut self.device.eco, mode.clone()).then_some(Changed::Eco(mode))
            }
            StateChange::Dimmer(level) => {
                update(&mut self.device.dimmer, level.clone()).then_some(Changed::Dimmer(level))
            }
            StateChange::AutoStandby(setting) => {
                update(&mut self.device.auto_standby, setting.clone())
                    .then_some(Changed::AutoStandby(setting))
            }
            StateChange::OnScreenMenu(open) => {
                update(&mut self.on_screen_menu, open).then_some(Changed::OnScreenMenu(open))
            }
            StateChange::DiracActiveSlot(slot) => update(&mut self.audio.dirac_active_slot, slot)
                .then_some(Changed::DiracActiveSlot(slot)),
            StateChange::DiracSlotName { index, name } => {
                update(&mut self.dirac_slot_mut(index).name, name.clone())
                    .then_some(Changed::DiracSlotName { index, name })
            }
            StateChange::DiracSlotFilterLoaded { index, loaded } => {
                update(&mut self.dirac_slot_mut(index).filter_loaded, loaded)
                    .then_some(Changed::DiracSlotFilterLoaded { index, loaded })
            }
            StateChange::DiracSlotFilterType { index, filter_type } => update(
                &mut self.dirac_slot_mut(index).filter_type,
                filter_type.clone(),
            )
            .then_some(Changed::DiracSlotFilterType { index, filter_type }),
            StateChange::DiracLayoutChanged { preset, changed } => {
                update_entry(&mut self.audio.dirac_layout_changed, preset, changed)
                    .then_some(Changed::DiracLayoutChanged { preset, changed })
            }
            StateChange::DiracSlotOfSource {
                preset,
                source,
                slot,
            } => {
                let slots = &mut self.audio.dirac_slots_per_source;
                slots.insert((preset, source.to_string()), slot);
                None
            }
            StateChange::InputFormat(format) => {
                update(&mut self.signal.input_format, format.clone())
                    .then_some(Changed::InputFormat(format))
            }
            StateChange::SampleRate(rate) => update(&mut self.signal.sample_rate, rate.clone())
                .then_some(Changed::SampleRate(rate)),
            StateChange::ChannelLayout(layout) => {
                update(&mut self.signal.channel_layout, layout.clone())
                    .then_some(Changed::ChannelLayout(layout))
            }
            StateChange::InputResolution(resolution) => {
                update(&mut self.signal.input_resolution, resolution.clone())
                    .then_some(Changed::InputResolution(resolution))
            }
            StateChange::OutputResolution(resolution) => {
                update(&mut self.signal.output_resolution, resolution.clone())
                    .then_some(Changed::OutputResolution(resolution))
            }
            StateChange::ActiveSpeakers(map) => {
                update(&mut self.signal.active_speakers, map.clone())
                    .then_some(Changed::ActiveSpeakers(map))
            }
            StateChange::InputChannels(map) => update(&mut self.signal.input_channels, map.clone())
                .then_some(Changed::InputChannels(map)),
            StateChange::SourceName { source, name } => {
                update(&mut self.source_mut(&source).name, name.clone())
                    .then_some(Changed::SourceName { source, name })
            }
            StateChange::SourceUsage { source, used } => {
                update(&mut self.source_mut(&source).used, used)
                    .then_some(Changed::SourceUsage { source, used })
            }
            StateChange::SourceConnector {
                source,
                kind,
                connector,
            } => update_entry(&mut self.source_mut(&source).connectors, kind, connector).then_some(
                Changed::SourceConnector {
                    source,
                    kind,
                    connector,
                },
            ),
            StateChange::SourceInputMode { source, mode } => {
                update(&mut self.source_mut(&source).input_mode, mode.clone())
                    .then_some(Changed::SourceInputMode { source, mode })
            }
            StateChange::SourceLevel { source, decibels } => {
                update(&mut self.source_mut(&source).level, decibels)
                    .then_some(Changed::SourceLevel { source, decibels })
            }
            StateChange::SourceHdcp { source, setting } => {
                update(&mut self.source_mut(&source).hdcp, setting.clone())
                    .then_some(Changed::SourceHdcp { source, setting })
            }
            StateChange::SourceHdcpLimit { source, value } => {
                update(&mut self.source_mut(&source).hdcp_limit, value.clone())
                    .then_some(Changed::SourceHdcpLimit { source, value })
            }
            StateChange::SourceSignalFormat { source, format } => {
                update(&mut self.source_mut(&source).signal_format, format.clone())
                    .then_some(Changed::SourceSignalFormat { source, format })
            }
            StateChange::SourceFormatExtra { source, value } => {
                update(&mut self.source_mut(&source).format_extra, value.clone())
                    .then_some(Changed::SourceFormatExtra { source, value })
            }
            // What the receiver reported belongs to the TV unplugged, not to the next one.
            StateChange::HdmiInterface { output, connected } => {
                if !connected {
                    self.hdmi_resolutions_incoming.remove(&output);
                }
                self.update_television(output, |television| {
                    if !connected {
                        *television = HdmiTelevision::default();
                    }
                    television.connected = Some(connected);
                })
            }
            StateChange::HdmiTelevisionHdr { output, formats } => {
                self.update_television(output, |television| television.hdr = formats)
            }
            StateChange::HdmiFeatures { output, features } => {
                self.update_television(output, |television| television.features = features)
            }
            StateChange::HdmiMaxFrl { output, rate } => {
                self.update_television(output, |television| television.max_frl = rate)
            }
            StateChange::HdmiResolution { output, entry } => {
                self.stage_resolution(output, entry);
                None
            }
            StateChange::HdmiResolutionsEnd { output } => {
                let entries = self
                    .hdmi_resolutions_incoming
                    .remove(&output)
                    .unwrap_or_default();
                self.show_resolutions(output, entries)
            }
            StateChange::HdmiSignalHdr { side, value } => {
                self.update_signal(|signal| *side_mut(&mut signal.hdr, side) = value)
            }
            StateChange::HdmiSignalFrl { side, value } => {
                self.update_signal(|signal| *side_mut(&mut signal.frl, side) = value)
            }
            StateChange::HdmiColourSpace(value) => {
                self.update_signal(|signal| signal.colour_space = value)
            }
            StateChange::HdmiPixelDepth(value) => self.update_signal(|signal| signal.depth = value),
            StateChange::HdmiColorimetry(value) => {
                self.update_signal(|signal| signal.colorimetry = value)
            }
            StateChange::Firmware { part, version } => {
                let firmware = &mut self.identity.as_mut()?.firmware;
                update_entry(firmware, part.clone(), version.clone())
                    .then_some(Changed::Firmware { part, version })
            }
            StateChange::MacAddress { interface, address } => {
                // Identity holds the wired MAC only; Wi-Fi and Bluetooth addresses are dropped.
                if interface != WIRED_MAC_INTERFACE {
                    return None;
                }
                let mac = &mut self.identity.as_mut()?.mac;
                update(mac, address.as_str().to_owned()).then_some(Changed::MacAddress(address))
            }
            StateChange::SerialNumber(serial) => {
                let stored = &mut self.identity.as_mut()?.serial;
                update(stored, serial.as_str().to_owned()).then_some(Changed::SerialNumber(serial))
            }
            StateChange::SoundModeMenuEntry(entry) => {
                self.stage_menu_entry(entry);
                None
            }
            StateChange::SoundModeMenuEnd => self.publish_menu(),
            StateChange::SoundModeCategory(category) => {
                let menu = self
                    .audio
                    .sound_mode_menu
                    .get_or_insert_with(SoundModeMenu::default);
                update(&mut menu.category, category.clone())
                    .then_some(Changed::SoundModeCategory(category))
            }
            StateChange::SoundDetail(detail) => {
                let unchanged = self.audio.sound_details.get(&detail.kind()) == Some(&detail);
                if unchanged {
                    return None;
                }
                self.audio.sound_details.insert(detail.kind(), detail);
                Some(Changed::SoundDetail(detail))
            }
            StateChange::DeviceDetail(detail) => {
                let unchanged = self.device.details.get(&detail.kind()) == Some(&detail);
                if unchanged {
                    return None;
                }
                if detail == DeviceDetail::BluetoothHeadphones(false) {
                    self.device.headphones_searched = false;
                }
                self.device.details.insert(detail.kind(), detail);
                Some(Changed::DeviceDetail(detail))
            }
            StateChange::Zone2Setting(setting) => self
                .zone2_settings
                .store(setting)
                .then_some(Changed::Zone2Setting(setting)),
            StateChange::SpeakerSetup(line) => self
                .speaker_setup
                .store(&line)
                .then_some(Changed::SpeakerSetup(line)),
            StateChange::SetupValue(SetupLine { kind, entry, value }) => {
                let Some(name) = entry else {
                    return self.store_single_setup_value(kind, value);
                };
                self.store_setup_entry(kind, SetupEntry { name, value })
            }
            StateChange::SetupListEnd(query) => self.publish_setup_list(query),
            // What the digits mean depends on the model, which the state does not know.
            StateChange::MenuMask { .. }
            | StateChange::SpeakerSetupEnd(_)
            | StateChange::SourceHdcpListEnd
            | StateChange::SourceSignalFormatListEnd
            | StateChange::Ignored { .. } => None,
            StateChange::Unrecognised(line) => {
                self.remember_unrecognised(line);
                None
            }
        }
    }

    /// Media comes from HEOS, not from a Telnet line, so it has its own entry point.
    pub fn set_media(&mut self, media: Option<NowPlaying>) -> Option<Changed> {
        if self.media == media {
            return None;
        }
        self.media.clone_from(&media);
        Some(Changed::Media(media))
    }

    /// Playback comes from the same HEOS session as `media`.
    pub fn set_playback(&mut self, playback: Option<HeosPlayback>) -> Option<Changed> {
        if self.playback == playback {
            return None;
        }
        self.playback.clone_from(&playback);
        Some(Changed::Playback(playback))
    }

    /// Whether Audyssey is calibrated comes from the Web Control audio page, not from a Telnet
    /// line.
    pub fn set_audyssey_calibrated(&mut self, calibrated: bool) -> Option<Changed> {
        update(&mut self.audio.audyssey_calibrated, calibrated)
            .then_some(Changed::AudysseyCalibrated(calibrated))
    }

    /// Read from the menu masks, see `headphones_plugged`.
    pub fn set_headphones_plugged(&mut self, plugged: bool) -> Option<Changed> {
        update(&mut self.audio.headphones_plugged, plugged)
            .then_some(Changed::HeadphonesPlugged(plugged))
    }

    pub fn set_sound_detail_availability(
        &mut self,
        availability: BTreeMap<SoundDetailKind, Availability>,
    ) -> Option<Changed> {
        let availability = with_center_spread(availability, self.audio.sound_mode.as_ref());
        if self.audio.sound_detail_availability == availability {
            return None;
        }
        self.audio.sound_detail_availability = availability.clone();
        Some(Changed::SoundDetailAvailability(availability))
    }

    /// Takes what one menu tells and keeps the settings it does not tell.
    pub fn merge_sound_detail_availability(
        &mut self,
        told: BTreeMap<SoundDetailKind, Availability>,
    ) -> Option<Changed> {
        let mut availability = self.audio.sound_detail_availability.clone();
        availability.extend(told);
        self.set_sound_detail_availability(availability)
    }

    /// An answer that arrives after the headphones were told as disconnected says nothing any more.
    pub fn set_headphones_searched(&mut self, searched: bool) -> Option<Changed> {
        let told = self
            .device
            .details
            .get(&DeviceDetailKind::BluetoothHeadphones);
        let searched = searched && told == Some(&DeviceDetail::BluetoothHeadphones(true));
        let has_changed = self.device.headphones_searched != searched;
        self.device.headphones_searched = searched;
        has_changed.then_some(Changed::HeadphonesSearched(searched))
    }

    pub fn set_device_services(&mut self, services: DeviceServices) -> Option<Changed> {
        if self.device.services == services {
            return None;
        }
        self.device.services = services;
        Some(Changed::DeviceServices(services))
    }

    pub fn set_receiver_names(&mut self, names: ReceiverNames) -> Option<Changed> {
        if self.device.names == names {
            return None;
        }
        self.device.names = names.clone();
        Some(Changed::ReceiverNames(names))
    }

    pub fn set_setup_overview_offered(&mut self, offered: bool) -> Option<Changed> {
        update(&mut self.device.offers_setup_overview, offered)
            .then_some(Changed::SetupOverviewOffered(offered))
    }

    /// A whole list read elsewhere (the information page); a list begun over Telnet and not
    /// ended is dropped, or it would cut this one short. Only for an output with a TV now: the
    /// page may have been read before the TV was unplugged.
    pub fn set_hdmi_resolutions(
        &mut self,
        output: HdmiOutput,
        entries: Vec<ResolutionEntry>,
    ) -> Option<Changed> {
        let connected = self
            .hdmi
            .televisions
            .get(&output)
            .and_then(|television| television.connected);
        if connected != Some(true) {
            return None;
        }
        self.hdmi_resolutions_incoming.remove(&output);
        self.show_resolutions(output, entries)
    }

    fn show_resolutions(
        &mut self,
        output: HdmiOutput,
        entries: Vec<ResolutionEntry>,
    ) -> Option<Changed> {
        self.update_television(output, |television| {
            television.resolutions.clear();
            television.unread.clear();
            for entry in entries {
                match entry {
                    ResolutionEntry::Family(resolution) => {
                        television.resolutions.push(resolution);
                    }
                    ResolutionEntry::Unread(text) => television.unread.push(text),
                }
            }
        })
    }

    pub fn set_speaker_map(&mut self, map: SpeakerMap) -> Option<Changed> {
        update(&mut self.speaker_map, map.clone()).then_some(Changed::SpeakerMap(map))
    }

    /// `Some` with the output's new TV when `change` altered it, or added the output.
    fn update_television(
        &mut self,
        output: HdmiOutput,
        change: impl FnOnce(&mut HdmiTelevision),
    ) -> Option<Changed> {
        let before = self.hdmi.televisions.get(&output).cloned();
        let television = self.hdmi.televisions.entry(output).or_default();
        change(television);
        (before.as_ref() != Some(television))
            .then(|| Changed::HdmiTelevision(output, television.clone()))
    }

    fn update_signal(&mut self, change: impl FnOnce(&mut HdmiSignal)) -> Option<Changed> {
        let before = self.hdmi.signal.clone();
        change(&mut self.hdmi.signal);
        (before != self.hdmi.signal).then(|| Changed::HdmiSignal(self.hdmi.signal.clone()))
    }

    /// An entry already staged starts a new list: the previous one never ended.
    fn stage_resolution(&mut self, output: HdmiOutput, entry: ResolutionEntry) {
        let staged = self.hdmi_resolutions_incoming.entry(output).or_default();
        if staged.contains(&entry) {
            staged.clear();
        }
        staged.push(entry);
    }

    /// The echo of a curve is a single line without the end of its list, so it goes into the list
    /// already complete. A trigger entry comes with its whole list: it counts at once, too, and the
    /// end of the list then drops what the receiver no longer names.
    fn store_setup_entry(&mut self, kind: SetupValueKind, entry: SetupEntry) -> Option<Changed> {
        let stored = self.setup_values.get(&kind);
        let Some(SetupValue::List(entries)) = stored.filter(|_| kind.is_set_by_entry()) else {
            self.stage_setup_entry(kind, entry);
            return None;
        };
        let mut entries = entries.clone();
        if !kind.is_of_the_graphic_eq() {
            self.stage_setup_entry(kind, entry.clone());
        }
        match entries.iter_mut().find(|known| known.name == entry.name) {
            Some(known) => *known = entry,
            None => entries.push(entry),
        }
        self.store_setup_value(kind, SetupValue::List(entries))
    }

    /// An entry sent again moves to the end: the staged one is left over from a single pushed
    /// line or from a list without its end, as `SSDSS` after a speaker preset switch.
    fn stage_setup_entry(&mut self, kind: SetupValueKind, entry: SetupEntry) {
        let staged = self.setup_lists_incoming.entry(kind).or_default();
        staged.retain(|known| known.name != entry.name);
        staged.push(entry);
    }

    /// Without staged entries the stored list stays: two clients asking at once get two ends,
    /// and the second must not empty what the first completed.
    fn publish_setup_list(&mut self, query: SetupQuery) -> Option<Changed> {
        let kind = self
            .setup_lists_incoming
            .keys()
            .copied()
            .find(|kind| query.reads(*kind))?;
        let entries = self.setup_lists_incoming.remove(&kind)?;
        self.store_setup_value(kind, SetupValue::List(entries))
    }

    fn store_single_setup_value(&mut self, kind: SetupValueKind, value: String) -> Option<Changed> {
        match kind {
            SetupValueKind::VideoSelect => self.store_video_select(value),
            SetupValueKind::VideoSelectSource => self.store_video_select_source(value),
            _ => self.store_setup_value(kind, SetupValue::Single(value)),
        }
    }

    /// The source follows in a line of its own. The one stored before may belong to another main
    /// source, so it does not stand in for it.
    fn store_video_select(&mut self, word: String) -> Option<Changed> {
        if word == VIDEO_SELECT_ON && self.video_select_is_on() {
            return None;
        }
        self.store_setup_value(SetupValueKind::VideoSelect, SetupValue::Single(word))
    }

    fn video_select_is_on(&self) -> bool {
        let shown = self.setup_values.get(&SetupValueKind::VideoSelect);
        shown
            .and_then(SetupValue::single)
            .is_some_and(|shown| shown != VIDEO_SELECT_OFF)
    }

    fn store_video_select_source(&mut self, source: String) -> Option<Changed> {
        let source = SetupValue::Single(source);
        let stored = self.store_setup_value(SetupValueKind::VideoSelectSource, source.clone());
        if !self.video_select_is_on() {
            return stored;
        }
        self.store_setup_value(SetupValueKind::VideoSelect, source)
            .or(stored)
    }

    fn store_setup_value(&mut self, kind: SetupValueKind, value: SetupValue) -> Option<Changed> {
        update_entry(&mut self.setup_values, kind, value.clone())
            .then_some(Changed::SetupValue(kind, value))
    }

    /// A number not above the last staged one starts a new list: the previous one never ended.
    fn stage_menu_entry(&mut self, entry: SoundModeMenuEntry) {
        let starts_new_list = self
            .sound_mode_menu_incoming
            .last()
            .is_some_and(|last| entry.number <= last.number);
        if starts_new_list {
            self.sound_mode_menu_incoming.clear();
        }
        self.sound_mode_menu_incoming.push(entry);
    }

    fn publish_menu(&mut self) -> Option<Changed> {
        let entries = std::mem::take(&mut self.sound_mode_menu_incoming);
        let menu = self
            .audio
            .sound_mode_menu
            .get_or_insert_with(SoundModeMenu::default);
        if menu.entries == entries {
            return None;
        }
        menu.entries = entries;
        Some(Changed::SoundModeMenu(menu.clone()))
    }

    pub(crate) fn zone(&self, zone: Zone) -> &ZoneState {
        match zone {
            Zone::Main => &self.main,
            Zone::Zone2 => &self.zone2,
        }
    }

    fn zone_mut(&mut self, zone: Zone) -> &mut ZoneState {
        match zone {
            Zone::Main => &mut self.main,
            Zone::Zone2 => &mut self.zone2,
        }
    }

    fn dirac_slot_mut(&mut self, index: u8) -> &mut DiracSlotState {
        self.audio.dirac_slots.entry(index).or_default()
    }

    fn source_mut(&mut self, source: &Source) -> &mut SourceInfo {
        self.sources.entry(source.to_string()).or_default()
    }

    fn remember_unrecognised(&mut self, line: String) {
        if self.unrecognised.len() >= UNRECOGNISED_LINE_CAPACITY {
            self.unrecognised.pop_front();
        }
        self.unrecognised.push_back(line);
    }
}

/// Stores `value`; true when it differs from what was stored before.
fn update<T: PartialEq>(slot: &mut Option<T>, value: T) -> bool {
    if slot.as_ref() == Some(&value) {
        return false;
    }
    *slot = Some(value);
    true
}

fn update_entry<K: Ord, V: PartialEq>(map: &mut BTreeMap<K, V>, key: K, value: V) -> bool {
    if map.get(&key) == Some(&value) {
        return false;
    }
    map.insert(key, value);
    true
}

/// `availability` with the Center Spread entry the sound mode decides.
fn with_center_spread(
    mut availability: BTreeMap<SoundDetailKind, Availability>,
    sound_mode: Option<&SoundMode>,
) -> BTreeMap<SoundDetailKind, Availability> {
    match center_spread_availability(sound_mode) {
        Some(center_spread) => {
            availability.insert(SoundDetailKind::CenterSpread, center_spread);
        }
        None => {
            availability.remove(&SoundDetailKind::CenterSpread);
        }
    }
    availability
}

fn side_mut<T>(value: &mut InOut<T>, side: SignalSide) -> &mut Option<T> {
    match side {
        SignalSide::Input => &mut value.input,
        SignalSide::Output => &mut value.output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::change::{KnownSoundModeCategory, SoundModeCategory, SoundModeMenuEntry};

    fn volume(digits: &str) -> Volume {
        Volume::from_telnet(digits).unwrap()
    }

    fn entry(number: u8, active: bool, name: &str) -> SoundModeMenuEntry {
        SoundModeMenuEntry {
            category: SoundModeCategory::Known(KnownSoundModeCategory::Movie),
            number,
            active,
            name: name.to_owned(),
        }
    }

    fn receive_menu(state: &mut ReceiverState, entries: &[SoundModeMenuEntry]) -> Option<Changed> {
        for entry in entries {
            assert_eq!(
                state.apply(StateChange::SoundModeMenuEntry(entry.clone())),
                None
            );
        }
        state.apply(StateChange::SoundModeMenuEnd)
    }

    #[test]
    fn menu_is_published_on_end() {
        let mut state = ReceiverState::default();
        let entries = [entry(1, false, "Stereo"), entry(2, true, "Mono Movie")];
        let changed = receive_menu(&mut state, &entries);
        let menu = state.audio.sound_mode_menu.clone().expect("menu");
        assert_eq!(menu.entries, entries);
        assert_eq!(changed, Some(Changed::SoundModeMenu(menu)));
        assert!(state.sound_mode_menu_incoming.is_empty());
    }

    #[test]
    fn menu_without_end_is_not_published() {
        let mut state = ReceiverState::default();
        state.apply(StateChange::SoundModeMenuEntry(entry(1, true, "Stereo")));
        assert_eq!(state.audio.sound_mode_menu, None);
    }

    #[test]
    fn shorter_menu_replaces_longer_one() {
        let mut state = ReceiverState::default();
        receive_menu(
            &mut state,
            &[
                entry(1, true, "Stereo"),
                entry(2, false, "Dolby Surround"),
                entry(3, false, "Matrix"),
            ],
        );
        // An interrupted list followed by a new one starting at a lower number.
        state.apply(StateChange::SoundModeMenuEntry(entry(1, false, "Stereo")));
        let shorter = [entry(1, true, "Stereo"), entry(2, false, "Matrix")];
        receive_menu(&mut state, &shorter);
        assert_eq!(state.audio.sound_mode_menu.expect("menu").entries, shorter);
    }

    #[test]
    fn same_menu_again_reports_no_change() {
        let mut state = ReceiverState::default();
        let entries = [entry(1, true, "Stereo")];
        receive_menu(&mut state, &entries);
        assert_eq!(receive_menu(&mut state, &entries), None);
    }

    #[test]
    fn category_without_menu_creates_menu() {
        let mut state = ReceiverState::default();
        let music = SoundModeCategory::Known(KnownSoundModeCategory::Music);
        assert_eq!(
            state.apply(StateChange::SoundModeCategory(music.clone())),
            Some(Changed::SoundModeCategory(music.clone()))
        );
        let menu = state.audio.sound_mode_menu.expect("menu");
        assert!(menu.entries.is_empty());
        assert_eq!(menu.category, Some(music));
    }

    #[test]
    fn apply_reports_change_only_once() {
        let mut state = ReceiverState::default();
        let change = StateChange::ZoneVolume {
            zone: Zone::Main,
            volume: volume("55"),
        };
        assert_eq!(
            state.apply(change.clone()),
            Some(Changed::ZoneVolume {
                zone: Zone::Main,
                volume: volume("55")
            })
        );
        assert_eq!(state.apply(change), None);
        assert_eq!(state.main.volume, Some(volume("55")));
        assert_eq!(state.zone2.volume, None);
    }

    #[test]
    fn unknown_values_stay_none() {
        let state = ReceiverState::default();
        assert_eq!(state.main.volume, None);
        assert_eq!(state.main.power, None);
        assert_eq!(state.audio.sound_mode, None);
        assert_eq!(state.signal.sample_rate, None);
        assert!(state.identity.is_none());
    }

    #[test]
    fn unrecognised_buffer_is_capped() {
        let mut state = ReceiverState::default();
        for number in 0..250 {
            state.apply(StateChange::Unrecognised(format!("LINE{number}")));
        }
        assert_eq!(state.unrecognised.len(), UNRECOGNISED_LINE_CAPACITY);
        assert_eq!(
            state.unrecognised.front().map(String::as_str),
            Some("LINE50")
        );
        assert_eq!(
            state.unrecognised.back().map(String::as_str),
            Some("LINE249")
        );
    }

    #[test]
    fn identity_debug_hides_mac_and_serial() {
        let identity = Identity {
            model: "AVC-X3800H".to_owned(),
            mac: Some("020000000001".to_owned()),
            serial: Some("ABCD0123456789".to_owned()),
            firmware: BTreeMap::new(),
        };
        let debug = format!("{identity:?}");
        assert!(!debug.contains("02000000"), "{debug}");
        assert!(!debug.contains("ABCD012345"), "{debug}");
        assert!(debug.contains("0001") && debug.contains("6789"), "{debug}");
    }

    #[test]
    fn identity_details_complete_an_established_identity_only() {
        let mut state = ReceiverState::default();
        let firmware = StateChange::Firmware {
            part: "AVR".to_owned(),
            version: "1.0".to_owned(),
        };
        assert_eq!(state.apply(firmware.clone()), None);
        assert!(state.identity.is_none());

        state.identity = Some(Identity {
            model: "AVC-X3800H".to_owned(),
            mac: None,
            serial: None,
            firmware: BTreeMap::new(),
        });
        assert!(state.apply(firmware).is_some());
        let mac = crate::DeviceIdentifier::new("020000000001");
        assert_eq!(
            state.apply(StateChange::MacAddress {
                interface: "WIFIMAC".to_owned(),
                address: mac.clone()
            }),
            None
        );
        assert_eq!(
            state.apply(StateChange::MacAddress {
                interface: "MAC".to_owned(),
                address: mac.clone()
            }),
            Some(Changed::MacAddress(mac))
        );
        let identity = state.identity.unwrap();
        assert_eq!(
            identity.firmware.get("AVR").map(String::as_str),
            Some("1.0")
        );
        assert_eq!(identity.mac.as_deref(), Some("020000000001"));
    }

    #[test]
    fn map_entries_report_changes_per_key() {
        let mut state = ReceiverState::default();
        let zero = ChannelLevel::from_telnet("50").unwrap();
        let first = StateChange::SubwooferLevel {
            index: 1,
            level: zero,
        };
        let second = StateChange::SubwooferLevel {
            index: 2,
            level: zero,
        };
        assert!(state.apply(first.clone()).is_some());
        assert!(state.apply(second).is_some());
        assert_eq!(state.apply(first), None);
        assert_eq!(state.audio.subwoofer_levels.len(), 2);

        let tv = Source::from_token("TV");
        assert!(
            state
                .apply(StateChange::SourceName {
                    source: tv.clone(),
                    name: "TV Audio".to_owned()
                })
                .is_some()
        );
        assert!(
            state
                .apply(StateChange::SourceUsage {
                    source: tv,
                    used: true
                })
                .is_some()
        );
        assert_eq!(
            state.sources.get("TV"),
            Some(&SourceInfo {
                name: Some("TV Audio".to_owned()),
                used: Some(true),
                ..SourceInfo::default()
            })
        );
    }

    #[test]
    fn undocumented_device_info_never_reaches_identity() {
        let mut state = ReceiverState {
            identity: Some(Identity {
                model: "AVC-X3800H".to_owned(),
                mac: None,
                serial: None,
                firmware: BTreeMap::new(),
            }),
            ..ReceiverState::default()
        };
        for line in [
            "VIALLPRODUCTID:000100000001",
            "VIALLRSTR:000000000001",
            "VIALLHEOSLCL:en_EU",
            "VIALLHEOSCNF:Production",
            "VIALLCMP:NG",
        ] {
            assert_eq!(
                state.apply(crate::parse_line(line.as_bytes())),
                None,
                "{line}"
            );
        }
        assert!(state.apply(crate::parse_line(b"VIALLDSP:39.30")).is_some());
        let firmware = &state.identity.as_ref().unwrap().firmware;
        assert_eq!(firmware.keys().collect::<Vec<_>>(), ["DSP"]);
        assert!(state.unrecognised.is_empty(), "{:?}", state.unrecognised);
    }

    #[test]
    fn dirac_slot_details_are_stored_per_slot() {
        let mut state = ReceiverState::default();
        for line in [
            "OPDLSSL1NAME SLOT_ONE",
            "OPDLSSL1IMP ON",
            "OPDLSSL2TYP FULL",
        ] {
            assert!(
                state.apply(crate::parse_line(line.as_bytes())).is_some(),
                "{line}"
            );
        }
        assert_eq!(
            state.audio.dirac_slots.get(&1),
            Some(&DiracSlotState {
                name: Some("SLOT_ONE".to_owned()),
                filter_loaded: Some(true),
                filter_type: None,
            })
        );
        assert_eq!(
            state
                .audio
                .dirac_slots
                .get(&2)
                .and_then(|slot| slot.filter_type.as_deref()),
            Some("FULL")
        );
    }

    #[test]
    fn a_layout_change_is_stored_per_speaker_preset() {
        let mut state = ReceiverState::default();
        let mut apply = |line: &str| state.apply(crate::parse_line(line.as_bytes()));
        assert!(apply("SSPRSPR1 USE").is_some());
        assert!(apply("SSPRSPR2 USE").is_some());
        assert_eq!(
            apply("SSPRSPR1 NON"),
            Some(Changed::DiracLayoutChanged {
                preset: SpeakerPreset::One,
                changed: true
            })
        );
        assert_eq!(apply("SSPRSPR1 NON"), None);
        assert_eq!(
            state.audio.dirac_layout_changed,
            BTreeMap::from([(SpeakerPreset::One, true), (SpeakerPreset::Two, false)])
        );
    }

    #[test]
    fn subwoofer_mode_is_stored() {
        let mut state = ReceiverState::default();
        assert_eq!(
            state.apply(StateChange::SubwooferMode(false)),
            Some(Changed::SubwooferMode(false))
        );
        assert_eq!(state.audio.subwoofer_mode, Some(false));
    }

    #[test]
    fn media_change_is_reported_once() {
        let mut state = ReceiverState::default();
        let playing = NowPlaying {
            song: Some("SONG".to_owned()),
            ..NowPlaying::default()
        };
        assert_eq!(
            state.set_media(Some(playing.clone())),
            Some(Changed::Media(Some(playing.clone())))
        );
        assert_eq!(state.set_media(Some(playing)), None);
        assert_eq!(state.set_media(None), Some(Changed::Media(None)));
        assert_eq!(state.set_media(None), None);
        assert_eq!(state.media, None);
    }

    #[test]
    fn speaker_map_change_is_reported_once() {
        let mut state = ReceiverState::default();
        let map = SpeakerMap {
            input_signal: Vec::new(),
            active_speakers: Vec::new(),
            skipped_entries: 0,
        };
        assert_eq!(
            state.set_speaker_map(map.clone()),
            Some(Changed::SpeakerMap(map.clone()))
        );
        assert_eq!(state.set_speaker_map(map.clone()), None);
        assert_eq!(state.speaker_map, Some(map));
    }

    #[test]
    fn maximum_volume_belongs_to_the_receiver() {
        let mut state = ReceiverState::default();
        state.apply(StateChange::MaximumVolume(volume("84")));
        assert_eq!(state.maximum_volume, Some(volume("84")));
    }
}
