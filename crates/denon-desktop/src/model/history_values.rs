//! What the session history knows about each action: the group it joins, the value the receiver
//! reports for that control, and the actions that take the change back. These three rules are
//! decided here only; the history and its window ask.

use denon_core::{
    AutoStandby, Channel, ChannelLevel, CrossoverSetting, DeviceDetail, DeviceDetailKind,
    DimmerLevel, HdcpSetting, InputField, KnownAutoStandby, KnownDimmerLevel, KnownSource,
    ReceiverState, SetupValue, SetupValueKind, SignalFormat, SleepTimer, SoundDetail,
    SoundDetailKind, SoundMode, SoundModeCategory, Source, SpeakerCurves, Volume, Zone,
    Zone2Channel, Zone2Setting, Zone2SettingKind, Zone2Settings, ZoneState, is_directly_settable,
    is_settable_setup_value, menu_sound_mode,
};

use super::action::{Action, ControlId, is_selectable_source};
use super::device::DeviceModel;
use super::hdmi::HdmiSettingKind;
use super::inputs::{InputValue, source_row};
use super::setup_values;
use crate::text::Text;

/// What changes of one gesture share: the control, plus the source where `ControlId` names none
/// (HDCP of Blu-ray and of Game never group).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum GroupKey {
    Control(ControlId),
    Hdmi(HdmiSettingKind, KnownSource),
}

/// How a change is taken back.
#[derive(Debug, Clone, PartialEq)]
pub enum Restore {
    /// Sets the values from before.
    Set(Vec<Action>),
    /// Steps once opposite to the change; the caller repeats it as often as the change stepped.
    Steps(Vec<Action>),
    /// The value before was not reported, or cannot be set back meaningfully.
    Unknown,
    /// A setting whose value before the app cannot set again (a value no command can name, a
    /// sleep timer counting down): it is still the newest change, which Ctrl+Z explains.
    Blocked(Text),
    /// An action with no value to take back (playback, a recall).
    NotReversible(Text),
}

/// The receiver's current value of one control, in the state's own types.
#[derive(Debug, Clone, PartialEq)]
pub enum Reported {
    /// Power, mute, switches; for a sleep timer whether it runs.
    Flag(bool),
    Volume(Volume),
    /// A level in half dB steps.
    Level(ChannelLevel),
    /// Whole dB relative to flat.
    Decibels(i8),
    Distance(u16),
    Hertz(u16),
    Crossover(CrossoverSetting),
    Dirac(Option<u8>),
    Source(Source),
    SoundMode(SoundMode),
    Dimmer(DimmerLevel),
    AutoStandby(AutoStandby),
    SoundDetail(SoundDetail),
    Zone2Setting(Zone2Setting),
    DeviceDetail(DeviceDetail),
    SetupValue(SetupValueKind, String),
    EqualizerCurves(SpeakerCurves),
    SourceValue(InputValue),
    Hdcp(HdcpSetting),
    SignalFormat(SignalFormat),
}

impl Reported {
    /// Whether this is still `value`. Of curves the speakers named in `value` count: which ones
    /// the receiver tells varies from read to read.
    pub fn is_still(&self, value: &Self) -> bool {
        match (self, value) {
            (Self::EqualizerCurves(now), Self::EqualizerCurves(value)) => now.holds(value),
            _ => self == value,
        }
    }
}

/// `None` for an action that changes nothing on the receiver.
fn recorded_key(action: &Action) -> Option<GroupKey> {
    match action {
        Action::SetHdcp { source, .. } => Some(GroupKey::Hdmi(HdmiSettingKind::Hdcp, *source)),
        Action::SetSignalFormat { source, .. } => {
            Some(GroupKey::Hdmi(HdmiSettingKind::SignalFormat, *source))
        }
        // A jump is no change to take back.
        Action::Seek { .. }
        | Action::RefreshHdmi
        | Action::OpenHdmiDiagnostics
        | Action::RunHdmiTest(_)
        | Action::TestHdmiCable
        | Action::PutHdmiSettingsBack
        | Action::AskToKeepHdmiSettings
        | Action::KeepHdmiSettings
        | Action::DropKeepQuestion
        | Action::RefreshSetupValue(_)
        | Action::ExtendQueue
        | Action::OpenLibrary
        | Action::OpenGraphicEq
        | Action::OnScreenMenu { .. }
        | Action::MenuKey(_) => None,
        Action::ZonePower { .. }
        | Action::SystemPower { .. }
        | Action::SetVolume { .. }
        | Action::StepVolume { .. }
        | Action::Mute { .. }
        | Action::Source(_)
        | Action::SoundMode(_)
        | Action::SoundModeEntry { .. }
        | Action::ToneControl(_)
        | Action::Bass(_)
        | Action::Treble(_)
        | Action::SubwooferLevel { .. }
        | Action::SubwooferMode(_)
        | Action::Dirac(_)
        | Action::QuickSelect(_)
        | Action::Sleep { .. }
        | Action::Zone2Source(_)
        | Action::Zone2QuickSelect(_)
        | Action::Lfe(_)
        | Action::Dimmer(_)
        | Action::AutoStandby(_)
        | Action::StepChannelLevel { .. }
        | Action::Zone2Bass(_)
        | Action::Zone2Treble(_)
        | Action::Zone2ChannelLevel { .. }
        | Action::SpeakerLevel { .. }
        | Action::SpeakerDistance { .. }
        | Action::Crossover { .. }
        | Action::TactileTransducer(_)
        | Action::TactileTransducerLevel(_)
        | Action::TactileTransducerLowPass(_)
        | Action::SetSoundDetail(_)
        | Action::SetZone2Setting(_)
        | Action::SetDeviceDetail(_)
        | Action::SetSetupValue { .. }
        | Action::SetEqualizerCurves(_)
        | Action::SetTriggerEntry { .. }
        | Action::Playback(_)
        | Action::PlayLibraryItem { .. }
        | Action::PlayBrowseEntry { .. }
        | Action::AddFavourite
        | Action::RemoveFavourite(_)
        | Action::Queue(_)
        | Action::SetSourceValue { .. } => Some(GroupKey::Control(action.control())),
    }
}

/// Whether the history lists the action; reads and window openings are not changes.
pub fn records(action: &Action) -> bool {
    recorded_key(action).is_some()
}

pub fn group_key(action: &Action) -> GroupKey {
    recorded_key(action).unwrap_or_else(|| GroupKey::Control(action.control()))
}

/// The actions that put the values from before back, read from the receiver's reported state
/// at the time of the call.
pub fn restore_for(model: &DeviceModel, action: &Action) -> Restore {
    let state = &model.state;
    match action {
        Action::ZonePower { zone, .. } => set_from(zone_of(state, *zone).power, |on| {
            Action::ZonePower { zone: *zone, on }
        }),
        Action::SystemPower { .. } => set_from(state.system_power, |on| Action::SystemPower { on }),
        Action::SetVolume { zone, .. } | Action::StepVolume { zone, .. } => {
            set_from(zone_of(state, *zone).volume, |before| Action::SetVolume {
                zone: *zone,
                decibels: before.decibels(),
            })
        }
        Action::Mute { zone, .. } => set_from(zone_of(state, *zone).muted, |muted| Action::Mute {
            zone: *zone,
            muted,
        }),
        Action::Source(_) => set_from(state.main.source.as_ref(), |source| {
            Action::Source(source.to_string())
        }),
        Action::Zone2Source(_) => set_from(state.zone2.source.as_ref(), |source| {
            Action::Zone2Source(source.to_string())
        }),
        Action::SoundMode(_) | Action::SoundModeEntry { .. } => sound_mode_restore(state),
        Action::ToneControl(_) => set_from(state.audio.tone_control, Action::ToneControl),
        Action::Bass(_) => set_from(state.audio.bass, Action::Bass),
        Action::Treble(_) => set_from(state.audio.treble, Action::Treble),
        Action::SubwooferLevel { index, .. } => {
            set_from(state.audio.subwoofer_levels.get(index), |before| {
                Action::SubwooferLevel {
                    index: *index,
                    decibels: before.decibels(),
                }
            })
        }
        Action::SubwooferMode(_) => set_from(state.audio.subwoofer_mode, Action::SubwooferMode),
        Action::Dirac(_) => set_from(state.audio.dirac_active_slot, Action::Dirac),
        Action::Sleep { zone, .. } => sleep_restore(*zone, zone_of(state, *zone)),
        Action::Lfe(_) => set_from(state.audio.lfe, Action::Lfe),
        Action::Dimmer(_) => set_from(known_dimmer(state), Action::Dimmer),
        Action::AutoStandby(_) => set_from(known_auto_standby(state), Action::AutoStandby),
        Action::StepChannelLevel { channel, up } => {
            Restore::Steps(vec![Action::StepChannelLevel {
                channel: *channel,
                up: !*up,
            }])
        }
        Action::Zone2Bass(_) => set_from(state.zone2_settings.bass, Action::Zone2Bass),
        Action::Zone2Treble(_) => set_from(state.zone2_settings.treble, Action::Zone2Treble),
        Action::Zone2ChannelLevel { channel, .. } => set_from(
            zone2_channel_level(&state.zone2_settings, *channel),
            |decibels| Action::Zone2ChannelLevel {
                channel: *channel,
                decibels,
            },
        ),
        Action::SpeakerLevel { channel, .. } => {
            let before = state.speaker_setup.levels.get(&Channel::Known(*channel));
            set_from(before, |before| Action::SpeakerLevel {
                channel: *channel,
                decibels: before.decibels(),
            })
        }
        Action::SpeakerDistance { channel, .. } => {
            let before = state.speaker_setup.distances.get(&Channel::Known(*channel));
            set_from(before, |raw| Action::SpeakerDistance {
                channel: *channel,
                raw: *raw,
            })
        }
        Action::Crossover { group, .. } => {
            let before = match state.speaker_setup.crossovers.get(group) {
                Some(CrossoverSetting::Hertz(hertz)) => Some(*hertz),
                Some(CrossoverSetting::FullBand) | None => None,
            };
            set_from(before, |hertz| Action::Crossover {
                group: *group,
                hertz,
            })
        }
        Action::TactileTransducer(_) => set_from(
            state.speaker_setup.tactile_transducer.on,
            Action::TactileTransducer,
        ),
        Action::TactileTransducerLevel(_) => set_from(
            state.speaker_setup.tactile_transducer.level,
            Action::TactileTransducerLevel,
        ),
        Action::TactileTransducerLowPass(_) => set_from(
            state.speaker_setup.tactile_transducer.low_pass,
            Action::TactileTransducerLowPass,
        ),
        Action::SetSoundDetail(detail) => {
            set_from(state.audio.sound_details.get(&detail.kind()), |before| {
                Action::SetSoundDetail(*before)
            })
        }
        Action::SetZone2Setting(Zone2Setting::ChannelLevel { channel, .. }) => set_from(
            zone2_channel_level(&state.zone2_settings, *channel),
            |decibels| {
                Action::SetZone2Setting(Zone2Setting::ChannelLevel {
                    channel: *channel,
                    decibels,
                })
            },
        ),
        Action::SetZone2Setting(setting) => set_from(
            zone2_setting_value(&state.zone2_settings, setting.kind()),
            Action::SetZone2Setting,
        ),
        Action::SetDeviceDetail(detail) => {
            set_from(state.device.details.get(&detail.kind()), |before| {
                Action::SetDeviceDetail(*before)
            })
        }
        Action::SetSetupValue { kind, .. } => setup_value_restore(model, *kind),
        Action::SetEqualizerCurves(curves) => set_from(
            state.speaker_curves(curves.target),
            Action::SetEqualizerCurves,
        ),
        Action::SetTriggerEntry { entry, .. } => {
            set_from(setup_values::trigger_entry(state, *entry), |is_on| {
                Action::SetTriggerEntry {
                    entry: *entry,
                    is_on,
                }
            })
        }
        Action::SetSourceValue { source, value } => {
            source_restore(*source, source_value(state, *source, value.field()))
        }
        Action::SetHdcp { source, .. } => {
            set_from(hdcp_of(state, *source), |setting| Action::SetHdcp {
                source: *source,
                setting: setting.clone(),
            })
        }
        Action::SetSignalFormat { source, .. } => {
            set_from(signal_format_of(state, *source), |format| {
                Action::SetSignalFormat {
                    source: *source,
                    format: format.clone(),
                }
            })
        }
        Action::QuickSelect(_) | Action::Zone2QuickSelect(_) => {
            Restore::NotReversible(Text::HistoryReasonNotKept)
        }
        Action::Playback(_) | Action::PlayLibraryItem { .. } | Action::PlayBrowseEntry { .. } => {
            Restore::NotReversible(Text::HistoryReasonPlayback)
        }
        Action::AddFavourite | Action::RemoveFavourite(_) => {
            Restore::NotReversible(Text::HistoryReasonFavourite)
        }
        Action::Queue(_) => Restore::NotReversible(Text::HistoryReasonQueue),
        Action::OpenLibrary
        | Action::Seek { .. }
        | Action::OpenGraphicEq
        | Action::ExtendQueue
        | Action::RefreshHdmi
        | Action::OpenHdmiDiagnostics
        | Action::RunHdmiTest(_)
        | Action::TestHdmiCable
        | Action::PutHdmiSettingsBack
        | Action::AskToKeepHdmiSettings
        | Action::KeepHdmiSettings
        | Action::DropKeepQuestion
        | Action::RefreshSetupValue(_)
        | Action::OnScreenMenu { .. }
        | Action::MenuKey(_) => Restore::NotReversible(Text::HistoryReasonNothingChanged),
    }
}

pub const ALL_ZONE_STEREO: ControlId = ControlId::SetupValue(SetupValueKind::AllZoneStereo);

/// The controls whose commands move the value of `key` besides their own: by switching the
/// source it belongs to, or the power or volume it describes. While such a command is on its
/// way, the reported value says nothing about where the receiver ends up.
pub fn moved_by(key: &GroupKey) -> &'static [ControlId] {
    let GroupKey::Control(control) = key else {
        return &[];
    };
    match control {
        ControlId::Dirac
        | ControlId::EqualizerCurve(_)
        | ControlId::SetupValue(SetupValueKind::EqualizerSpeakers) => &[
            ControlId::Source,
            ControlId::QuickSelect,
            ControlId::Library,
            ControlId::ZonePower(Zone::Main),
            ControlId::SystemPower,
            ControlId::DeviceDetail(DeviceDetailKind::SpeakerPreset),
        ],
        ControlId::SoundMode => &[
            ControlId::Source,
            ControlId::QuickSelect,
            ControlId::Library,
            ControlId::ZonePower(Zone::Main),
            ControlId::SystemPower,
            ALL_ZONE_STEREO,
        ],
        ControlId::Source
        | ControlId::SubwooferLevel(_)
        | ControlId::SoundDetail(SoundDetailKind::BassSync)
        | ControlId::DeviceDetail(DeviceDetailKind::Upscaler)
        | ControlId::SetupValue(SetupValueKind::AutoLipSync | SetupValueKind::VideoSelect) => &[
            ControlId::Source,
            ControlId::QuickSelect,
            ControlId::Library,
            ControlId::ZonePower(Zone::Main),
            ControlId::SystemPower,
        ],
        ControlId::Zone2Source => &[
            ControlId::Zone2QuickSelect,
            ControlId::ZonePower(Zone::Zone2),
            ControlId::SystemPower,
            ALL_ZONE_STEREO,
        ],
        ControlId::Volume(Zone::Main) => &[ControlId::QuickSelect],
        ControlId::Volume(Zone::Zone2) => &[
            ControlId::Zone2QuickSelect,
            ControlId::SetupValue(SetupValueKind::Zone2VolumeLevel),
            ALL_ZONE_STEREO,
        ],
        // Known headphones connect by themselves some time after the transmitter was switched on.
        ControlId::DeviceDetail(DeviceDetailKind::BluetoothHeadphones) => {
            &[ControlId::DeviceDetail(
                DeviceDetailKind::BluetoothTransmitter,
            )]
        }
        ControlId::ZonePower(Zone::Main) => &[ControlId::SystemPower],
        ControlId::ZonePower(Zone::Zone2) => &[
            ControlId::SystemPower,
            ControlId::Zone2Source,
            ALL_ZONE_STEREO,
        ],
        ControlId::SystemPower => &[
            ControlId::ZonePower(Zone::Main),
            ControlId::ZonePower(Zone::Zone2),
        ],
        _ => &[],
    }
}

/// Whether the receiver keeps a value of its own for `key` per main zone source.
pub fn kept_per_source(key: &GroupKey) -> bool {
    *key != GroupKey::Control(ControlId::Source) && moved_by(key).contains(&ControlId::Source)
}

/// Whether `key` is the graphic EQ's setting or one of its curves.
pub fn is_of_the_graphic_eq(key: &GroupKey) -> bool {
    matches!(
        key,
        GroupKey::Control(
            ControlId::EqualizerCurve(_) | ControlId::SetupValue(SetupValueKind::EqualizerSpeakers)
        )
    )
}

/// Whether `action` moves other values besides its own control's; see `moved_by`.
pub fn moves_others(action: &Action) -> bool {
    match action {
        Action::PlayLibraryItem { switch_to_net, .. }
        | Action::PlayBrowseEntry { switch_to_net, .. } => *switch_to_net,
        Action::Source(_)
        | Action::QuickSelect(_)
        | Action::Zone2Source(_)
        | Action::Zone2QuickSelect(_)
        | Action::ZonePower { .. }
        | Action::SystemPower { .. } => true,
        Action::SetDeviceDetail(detail) => matches!(
            detail.kind(),
            DeviceDetailKind::SpeakerPreset | DeviceDetailKind::BluetoothTransmitter
        ),
        Action::SetSetupValue { kind, .. } => matches!(
            kind,
            SetupValueKind::AllZoneStereo | SetupValueKind::Zone2VolumeLevel
        ),
        _ => false,
    }
}

/// The receiver's value of the control now; `None` when it is not known or is no setting.
pub fn reported(model: &DeviceModel, key: &GroupKey) -> Option<Reported> {
    let state = &model.state;
    match key {
        GroupKey::Hdmi(HdmiSettingKind::Hdcp, source) => {
            hdcp_of(state, *source).cloned().map(Reported::Hdcp)
        }
        GroupKey::Hdmi(HdmiSettingKind::SignalFormat, source) => signal_format_of(state, *source)
            .cloned()
            .map(Reported::SignalFormat),
        GroupKey::Control(control) => control_reported(state, *control),
    }
}

/// The value the receiver reports once it confirmed the action, known from the action itself:
/// a set is confirmed by its exact echo. `None` where only the receiver's report tells: a step,
/// a menu entry (the core picks the mode), a name (the receiver pads it), and actions that set
/// no value.
pub fn sent_value(action: &Action) -> Option<Reported> {
    let value = match action {
        Action::ZonePower { on, .. }
        | Action::SystemPower { on }
        | Action::SetTriggerEntry { is_on: on, .. } => Reported::Flag(*on),
        Action::Mute { muted, .. } => Reported::Flag(*muted),
        Action::ToneControl(on) | Action::SubwooferMode(on) | Action::TactileTransducer(on) => {
            Reported::Flag(*on)
        }
        Action::SetVolume { decibels, .. } => {
            Reported::Volume(Volume::from_decibels(*decibels).ok()?)
        }
        Action::Source(token) | Action::Zone2Source(token) => {
            Reported::Source(Source::from_token(token))
        }
        Action::SoundMode(mode) => Reported::SoundMode(SoundMode::Known(*mode)),
        Action::Bass(decibels)
        | Action::Treble(decibels)
        | Action::Lfe(decibels)
        | Action::Zone2Bass(decibels)
        | Action::Zone2Treble(decibels)
        | Action::Zone2ChannelLevel { decibels, .. }
        | Action::TactileTransducerLevel(decibels) => Reported::Decibels(*decibels),
        Action::SubwooferLevel { decibels, .. } | Action::SpeakerLevel { decibels, .. } => {
            Reported::Level(ChannelLevel::from_decibels(*decibels).ok()?)
        }
        Action::Dirac(slot) => Reported::Dirac(*slot),
        Action::Sleep { minutes, .. } => Reported::Flag(minutes.is_some()),
        Action::Dimmer(level) => Reported::Dimmer(DimmerLevel::Known(*level)),
        Action::AutoStandby(setting) => Reported::AutoStandby(AutoStandby::Known(*setting)),
        Action::SpeakerDistance { raw, .. } => Reported::Distance(*raw),
        Action::Crossover { hertz, .. } => Reported::Crossover(CrossoverSetting::Hertz(*hertz)),
        Action::TactileTransducerLowPass(hertz) => Reported::Hertz(*hertz),
        Action::SetSoundDetail(detail) => Reported::SoundDetail(*detail),
        Action::SetZone2Setting(Zone2Setting::ChannelLevel { .. }) => return None,
        Action::SetZone2Setting(setting) => Reported::Zone2Setting(*setting),
        Action::SetDeviceDetail(detail) => Reported::DeviceDetail(*detail),
        Action::SetSetupValue { kind, value } => Reported::SetupValue(*kind, value.clone()),
        Action::SetEqualizerCurves(curves) => Reported::EqualizerCurves(curves.clone()),
        Action::SetSourceValue {
            value: InputValue::Name(_),
            ..
        } => return None,
        Action::SetSourceValue { value, .. } => Reported::SourceValue(value.clone()),
        Action::SetHdcp { setting, .. } => Reported::Hdcp(setting.clone()),
        Action::SetSignalFormat { format, .. } => Reported::SignalFormat(format.clone()),
        Action::StepVolume { .. }
        | Action::StepChannelLevel { .. }
        | Action::SoundModeEntry { .. }
        | Action::QuickSelect(_)
        | Action::Zone2QuickSelect(_)
        | Action::Playback(_)
        | Action::Seek { .. }
        | Action::PlayLibraryItem { .. }
        | Action::PlayBrowseEntry { .. }
        | Action::AddFavourite
        | Action::RemoveFavourite(_)
        | Action::OpenLibrary
        | Action::OpenGraphicEq
        | Action::Queue(_)
        | Action::ExtendQueue
        | Action::RefreshHdmi
        | Action::OpenHdmiDiagnostics
        | Action::RunHdmiTest(_)
        | Action::TestHdmiCable
        | Action::PutHdmiSettingsBack
        | Action::AskToKeepHdmiSettings
        | Action::KeepHdmiSettings
        | Action::DropKeepQuestion
        | Action::RefreshSetupValue(_)
        | Action::OnScreenMenu { .. }
        | Action::MenuKey(_) => return None,
    };
    Some(value)
}

fn control_reported(state: &ReceiverState, control: ControlId) -> Option<Reported> {
    let audio = &state.audio;
    let setup = &state.speaker_setup;
    match control {
        ControlId::ZonePower(zone) => zone_of(state, zone).power.map(Reported::Flag),
        ControlId::SystemPower => state.system_power.map(Reported::Flag),
        ControlId::Volume(zone) => zone_of(state, zone).volume.map(Reported::Volume),
        ControlId::Mute(zone) => zone_of(state, zone).muted.map(Reported::Flag),
        ControlId::Source => state.main.source.clone().map(Reported::Source),
        ControlId::Zone2Source => state.zone2.source.clone().map(Reported::Source),
        ControlId::SoundMode => audio.sound_mode.clone().map(Reported::SoundMode),
        ControlId::ToneControl => audio.tone_control.map(Reported::Flag),
        ControlId::Bass => audio.bass.map(Reported::Decibels),
        ControlId::Treble => audio.treble.map(Reported::Decibels),
        ControlId::SubwooferLevel(index) => audio
            .subwoofer_levels
            .get(&index)
            .copied()
            .map(Reported::Level),
        ControlId::SubwooferMode => audio.subwoofer_mode.map(Reported::Flag),
        ControlId::Dirac => audio.dirac_active_slot.map(Reported::Dirac),
        ControlId::Sleep(zone) => zone_of(state, zone)
            .sleep
            .map(|timer| Reported::Flag(timer_runs(timer))),
        ControlId::Lfe => audio.lfe.map(Reported::Decibels),
        ControlId::Dimmer => state.device.dimmer.clone().map(Reported::Dimmer),
        ControlId::AutoStandby => state.device.auto_standby.clone().map(Reported::AutoStandby),
        ControlId::ChannelLevel(channel) => audio
            .channel_volumes
            .get(&Channel::Known(channel))
            .copied()
            .map(Reported::Level),
        ControlId::Zone2Bass => state.zone2_settings.bass.map(Reported::Decibels),
        ControlId::Zone2Treble => state.zone2_settings.treble.map(Reported::Decibels),
        ControlId::Zone2ChannelLevel(channel) => {
            zone2_channel_level(&state.zone2_settings, channel).map(Reported::Decibels)
        }
        ControlId::SpeakerLevel(channel) => setup
            .levels
            .get(&Channel::Known(channel))
            .copied()
            .map(Reported::Level),
        ControlId::SpeakerDistance(channel) => setup
            .distances
            .get(&Channel::Known(channel))
            .copied()
            .map(Reported::Distance),
        ControlId::Crossover(group) => setup
            .crossovers
            .get(&group)
            .copied()
            .map(Reported::Crossover),
        ControlId::TactileTransducer => setup.tactile_transducer.on.map(Reported::Flag),
        ControlId::TactileTransducerLevel => setup.tactile_transducer.level.map(Reported::Decibels),
        ControlId::TactileTransducerLowPass => {
            setup.tactile_transducer.low_pass.map(Reported::Hertz)
        }
        ControlId::SoundDetail(kind) => audio
            .sound_details
            .get(&kind)
            .copied()
            .map(Reported::SoundDetail),
        ControlId::Zone2Setting(kind) => {
            zone2_setting_value(&state.zone2_settings, kind).map(Reported::Zone2Setting)
        }
        ControlId::DeviceDetail(kind) => state
            .device
            .details
            .get(&kind)
            .copied()
            .map(Reported::DeviceDetail),
        ControlId::SetupValue(kind) => {
            setup_token(state, kind).map(|value| Reported::SetupValue(kind, value.to_owned()))
        }
        ControlId::EqualizerCurve(target) => {
            state.speaker_curves(target).map(Reported::EqualizerCurves)
        }
        ControlId::TriggerEntry(entry) => {
            setup_values::trigger_entry(state, entry).map(Reported::Flag)
        }
        ControlId::SourceSetup(source, field) => {
            source_value(state, source, field).map(Reported::SourceValue)
        }
        ControlId::QuickSelect
        | ControlId::Zone2QuickSelect
        | ControlId::Playback
        | ControlId::Seek
        | ControlId::Library
        | ControlId::Queue
        | ControlId::QueueLoad
        | ControlId::HdmiSetting(_)
        | ControlId::HdmiRead
        | ControlId::HdmiTest
        | ControlId::OnScreenMenu
        | ControlId::MenuKey(_) => None,
    }
}

/// Puts a field of `source` back to `before`.
pub fn source_restore(source: KnownSource, before: Option<InputValue>) -> Restore {
    set_from(before, |value| Action::SetSourceValue { source, value })
}

fn set_from<T>(before: Option<T>, build: impl FnOnce(T) -> Action) -> Restore {
    let Some(value) = before else {
        return Restore::Unknown;
    };
    let action = build(value);
    if !is_sendable_value(&action) {
        return Restore::Blocked(Text::HistoryReasonReadOnlyValue);
    }
    Restore::Set(vec![action])
}

/// Receivers report some values the encoder never sends (the X3600H's front HDMI socket, its
/// `GAME` source); a restore to one would only be refused when sent. The values' own
/// checks decide; for a source it is the app's test for a token the encoder can name.
pub fn is_sendable_value(action: &Action) -> bool {
    match action {
        Action::Source(token) | Action::Zone2Source(token) => is_selectable_source(token),
        Action::SetSoundDetail(detail) => detail.is_in_set_range(),
        Action::SetSourceValue {
            value: InputValue::Connector(_, connector),
            ..
        } => connector.is_settable(),
        Action::SetSourceValue {
            value: InputValue::InputMode(mode),
            ..
        } => mode.is_settable(),
        Action::SetHdcp { setting, .. } => setting.is_settable(),
        Action::SetSignalFormat { format, .. } => format.is_settable(),
        _ => true,
    }
}

fn zone_of(state: &ReceiverState, zone: Zone) -> &ZoneState {
    match zone {
        Zone::Main => &state.main,
        Zone::Zone2 => &state.zone2,
    }
}

fn timer_runs(timer: SleepTimer) -> bool {
    match timer {
        SleepTimer::Off => false,
        SleepTimer::Minutes(_) => true,
    }
}

/// Whether the value before can be sent depends on the model, too.
fn setup_value_restore(model: &DeviceModel, kind: SetupValueKind) -> Restore {
    let Some(before) = setup_token(&model.state, kind) else {
        return Restore::Unknown;
    };
    if !is_settable_setup_value(kind, before, model.capabilities.as_ref()) {
        return Restore::Blocked(Text::HistoryReasonReadOnlyValue);
    }
    Restore::Set(vec![Action::SetSetupValue {
        kind,
        value: before.to_owned(),
    }])
}

/// Only "off" can be set back: the minutes then left keep counting down, so a restore would
/// start the timer again with the wrong time.
fn sleep_restore(zone: Zone, values: &ZoneState) -> Restore {
    match values.sleep {
        Some(SleepTimer::Off) => Restore::Set(vec![Action::Sleep {
            zone,
            minutes: None,
        }]),
        Some(SleepTimer::Minutes(_)) => Restore::Blocked(Text::HistoryReasonSleepRunning),
        None => Restore::Unknown,
    }
}

/// A mode the receiver takes as a set is set; any other goes back through the menu entry that
/// is active and names the same mode, which the core selects over Web Control.
fn sound_mode_restore(state: &ReceiverState) -> Restore {
    let Some(before) = state.audio.sound_mode.as_ref() else {
        return Restore::Unknown;
    };
    if let SoundMode::Known(mode) = before
        && is_directly_settable(*mode)
    {
        return Restore::Set(vec![Action::SoundMode(*mode)]);
    }
    match active_menu_entry(state, before) {
        Some(entry) => Restore::Set(vec![entry]),
        None => Restore::Unknown,
    }
}

fn active_menu_entry(state: &ReceiverState, mode: &SoundMode) -> Option<Action> {
    let menu = state.audio.sound_mode_menu.as_ref()?;
    let entry = menu.entries.iter().find(|entry| entry.active)?;
    let SoundModeCategory::Known(category) = entry.category else {
        return None;
    };
    let named_mode = SoundMode::Known(menu_sound_mode(&entry.name)?.mode);
    (named_mode == *mode).then(|| Action::SoundModeEntry {
        category,
        name: entry.name.clone(),
    })
}

fn setup_token(state: &ReceiverState, kind: SetupValueKind) -> Option<&str> {
    state.setup_values.get(&kind).and_then(SetupValue::single)
}

fn known_dimmer(state: &ReceiverState) -> Option<KnownDimmerLevel> {
    match state.device.dimmer {
        Some(DimmerLevel::Known(level)) => Some(level),
        Some(DimmerLevel::Unknown(_)) | None => None,
    }
}

fn known_auto_standby(state: &ReceiverState) -> Option<KnownAutoStandby> {
    match state.device.auto_standby {
        Some(AutoStandby::Known(setting)) => Some(setting),
        Some(AutoStandby::Unknown(_)) | None => None,
    }
}

fn zone2_channel_level(settings: &Zone2Settings, channel: Zone2Channel) -> Option<i8> {
    match channel {
        Zone2Channel::FrontLeft => settings.front_left,
        Zone2Channel::FrontRight => settings.front_right,
    }
}

/// The two channel levels share one kind and have their own actions, so none is answered here.
fn zone2_setting_value(settings: &Zone2Settings, kind: Zone2SettingKind) -> Option<Zone2Setting> {
    match kind {
        Zone2SettingKind::Bass => settings.bass.map(Zone2Setting::Bass),
        Zone2SettingKind::Treble => settings.treble.map(Zone2Setting::Treble),
        Zone2SettingKind::ChannelLevels => None,
        Zone2SettingKind::Channels => settings.channels.map(Zone2Setting::Channels),
        Zone2SettingKind::HighPass => settings.high_pass.map(Zone2Setting::HighPass),
        Zone2SettingKind::HdmiAudio => settings.hdmi_audio.map(Zone2Setting::HdmiAudio),
        Zone2SettingKind::AutoStandby => settings.auto_standby.map(Zone2Setting::AutoStandby),
    }
}

fn source_value(
    state: &ReceiverState,
    source: KnownSource,
    field: InputField,
) -> Option<InputValue> {
    source_row(state, source).value(field)
}

fn hdcp_of(state: &ReceiverState, source: KnownSource) -> Option<&HdcpSetting> {
    state.sources.get(source.token())?.hdcp.as_ref()
}

fn signal_format_of(state: &ReceiverState, source: KnownSource) -> Option<&SignalFormat> {
    state.sources.get(source.token())?.signal_format.as_ref()
}

#[cfg(test)]
mod tests {
    use denon_core::{
        BrowseEntry, BrowseEntryKind, Capabilities, Channel, ChannelLevel, Command,
        ConnectionState, Connector, ConnectorKind, CrossoverGroup, CrossoverSetting, DeviceDetail,
        EqualizerCurve, EqualizerTarget, HdcpSetting, HdmiTest, KnownAutoStandby, KnownChannel,
        KnownDimmerLevel, KnownSoundMode, KnownSoundModeCategory, KnownSource, LibraryIds,
        LibraryItem, LibraryItemKind, MenuKey, MenuMode, PlaybackCommand, QueueCommand, QueueMode,
        ReceiverState, SETTABLE_DEVICE_DETAILS, SETTABLE_SOUND_DETAILS, SetupEntry, SignalFormat,
        SleepTimer, Snapshot, SoundDetail, SoundMode, SoundModeCategory, SoundModeMenu,
        SoundModeMenuEntry, Source, SourceInfo, SourceInputMode, Volume, Zone, Zone2Channel,
        Zone2Setting, ZoneState, menu_sound_mode, waits_behind_source,
    };

    use super::*;
    use crate::model::action::{CHANNEL_STEP_DECIBELS, to_command};
    use crate::model::device::DeviceModel;
    use crate::model::hdmi::HdmiSettingKind;
    use crate::model::inputs::InputValue;

    fn model_with(state: ReceiverState) -> DeviceModel {
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: Some(Capabilities {
                    model: "AVC-TEST".to_owned(),
                    mac: None,
                    zones: 2,
                    has_dirac: true,
                    has_audyssey: false,
                    maximum_volume: None,
                    supported_commands: Default::default(),
                    sources: Vec::new(),
                    quick_select_slots: None,
                }),
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn volume(decibels: f32) -> Volume {
        Volume::from_decibels(decibels).unwrap()
    }

    fn level(decibels: f32) -> ChannelLevel {
        ChannelLevel::from_decibels(decibels).unwrap()
    }

    fn zone_state(state: &mut ReceiverState, zone: Zone) -> &mut ZoneState {
        match zone {
            Zone::Main => &mut state.main,
            Zone::Zone2 => &mut state.zone2,
        }
    }

    fn menu_with(name: &str, active: bool) -> SoundModeMenu {
        SoundModeMenu {
            entries: vec![SoundModeMenuEntry {
                category: SoundModeCategory::from_token("MOV"),
                number: 1,
                active,
                name: name.to_owned(),
            }],
            category: Some(SoundModeCategory::from_token("MOV")),
        }
    }

    fn restored(state: ReceiverState, action: &Action) -> Restore {
        restore_for(&model_with(state), action)
    }

    #[test]
    fn settings_restore_to_the_value_before() {
        let mut state = ReceiverState::default();
        state.main.volume = Some(volume(-35.0));
        state.zone2.volume = Some(volume(-42.0));
        state.main.muted = Some(false);
        state.main.source = Some(Source::from_token("TV"));
        let info = SourceInfo {
            hdcp: Some(HdcpSetting::Auto),
            level: Some(0),
            ..Default::default()
        };
        state.sources.insert("BD".to_owned(), info.clone());
        state.sources.insert("AUX2".to_owned(), info);

        let set = |action: Action| Restore::Set(vec![action]);
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetVolume {
                    zone: Zone::Main,
                    decibels: -28.0
                }
            ),
            set(Action::SetVolume {
                zone: Zone::Main,
                decibels: -35.0
            })
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetVolume {
                    zone: Zone::Zone2,
                    decibels: -30.0
                }
            ),
            set(Action::SetVolume {
                zone: Zone::Zone2,
                decibels: -42.0
            })
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::Mute {
                    zone: Zone::Main,
                    muted: true
                }
            ),
            set(Action::Mute {
                zone: Zone::Main,
                muted: false
            })
        );
        assert_eq!(
            restored(state.clone(), &Action::Source("BD".to_owned())),
            set(Action::Source("TV".to_owned()))
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetHdcp {
                    source: KnownSource::BluRay,
                    setting: HdcpSetting::Hdcp14
                }
            ),
            set(Action::SetHdcp {
                source: KnownSource::BluRay,
                setting: HdcpSetting::Auto
            })
        );
        assert_eq!(
            restored(
                state,
                &Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Level(3)
                }
            ),
            set(Action::SetSourceValue {
                source: KnownSource::Aux2,
                value: InputValue::Level(0)
            })
        );
    }

    /// The encoder sets neither an IMAX high pass of 75 Hz nor AUX1 on the front socket, so taking a
    /// change back to them would only fail when sent.
    #[test]
    fn imax_undo_to_a_value_the_sheet_does_not_set_is_not_offered() {
        let mut state = ReceiverState::default();
        let read_only_details = [
            (SoundDetail::ImaxHighPass(75), SoundDetail::ImaxHighPass(80)),
            (SoundDetail::EffectLevel(0), SoundDetail::EffectLevel(5)),
            (
                SoundDetail::ContainmentAmount(0),
                SoundDetail::ContainmentAmount(3),
            ),
        ];
        for (before, _) in read_only_details {
            state.audio.sound_details.insert(before.kind(), before);
        }
        let mut aux1 = SourceInfo::default();
        aux1.connectors
            .insert(ConnectorKind::Hdmi, Connector::FrontHdmi);
        aux1.input_mode = Some(SourceInputMode::Other("DIGITAL".to_owned()));
        state.sources.insert("AUX1".to_owned(), aux1);
        let mut actions: Vec<Action> = read_only_details
            .map(|(_, after)| Action::SetSoundDetail(after))
            .to_vec();
        actions.push(Action::SetSourceValue {
            source: KnownSource::Aux1,
            value: InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(2)),
        });
        actions.push(Action::SetSourceValue {
            source: KnownSource::Aux1,
            value: InputValue::InputMode(SourceInputMode::Auto),
        });
        for action in actions {
            assert!(
                matches!(restored(state.clone(), &action), Restore::Blocked(_)),
                "{action:?}"
            );
        }
    }

    /// The X3600H reports its game input as `GAME`, which no select line can name: Undo back to
    /// it would only fail when sent.
    #[test]
    fn undo_to_a_source_the_app_cannot_select_is_not_offered() {
        let mut state = ReceiverState::default();
        state.main.source = Some(Source::from_token("GAME"));
        state.zone2.source = Some(Source::from_token("GAME"));
        for action in [
            Action::Source("BD".to_owned()),
            Action::Zone2Source("BD".to_owned()),
        ] {
            assert!(
                matches!(restored(state.clone(), &action), Restore::Blocked(_)),
                "{action:?}"
            );
        }
    }

    #[test]
    fn steps_restore_with_opposite_steps() {
        let mut state = ReceiverState::default();
        state.main.volume = Some(volume(-30.0));
        let channel_step = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: true,
        };
        assert_eq!(
            restored(state.clone(), &channel_step),
            Restore::Steps(vec![Action::StepChannelLevel {
                channel: KnownChannel::Center,
                up: false
            }])
        );
        let volume_step = Action::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert_eq!(
            restored(state, &volume_step),
            Restore::Set(vec![Action::SetVolume {
                zone: Zone::Main,
                decibels: -30.0
            }])
        );
    }

    #[test]
    fn sound_mode_restores_through_the_menu_when_not_directly_settable() {
        let menu_mode = KnownSoundMode::DolbyAudioDolbySurround;
        assert_eq!(
            menu_sound_mode("Dolby Surround"),
            Some(MenuMode {
                mode: menu_mode,
                direct: false
            })
        );
        let action = Action::SoundMode(KnownSoundMode::Matrix);

        let mut direct = ReceiverState::default();
        direct.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        assert_eq!(
            restored(direct, &action),
            Restore::Set(vec![Action::SoundMode(KnownSoundMode::Stereo)])
        );

        let mut through_menu = ReceiverState::default();
        through_menu.audio.sound_mode = Some(SoundMode::Known(menu_mode));
        through_menu.audio.sound_mode_menu = Some(menu_with("Dolby Surround", true));
        let entry = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Music,
            name: "Stereo".to_owned(),
        };
        let expected = Restore::Set(vec![Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Dolby Surround".to_owned(),
        }]);
        assert_eq!(restored(through_menu.clone(), &action), expected);
        assert_eq!(restored(through_menu.clone(), &entry), expected);

        through_menu.audio.sound_mode_menu = None;
        assert_eq!(restored(through_menu.clone(), &action), Restore::Unknown);
        through_menu.audio.sound_mode_menu = Some(menu_with("Dolby Surround", false));
        assert_eq!(restored(through_menu, &action), Restore::Unknown);
        assert_eq!(
            restored(ReceiverState::default(), &action),
            Restore::Unknown
        );
    }

    #[test]
    fn an_unread_value_is_unknown() {
        let state = ReceiverState::default();
        let unread = [
            Action::SetVolume {
                zone: Zone::Main,
                decibels: -20.0,
            },
            Action::Mute {
                zone: Zone::Zone2,
                muted: true,
            },
            Action::Dirac(Some(1)),
            Action::SpeakerDistance {
                channel: KnownChannel::Center,
                raw: 300,
            },
            Action::SetHdcp {
                source: KnownSource::Game1,
                setting: HdcpSetting::Auto,
            },
            Action::SetSourceValue {
                source: KnownSource::Aux1,
                value: InputValue::Used(true),
            },
        ];
        for action in unread {
            assert_eq!(
                restored(state.clone(), &action),
                Restore::Unknown,
                "{action:?}"
            );
        }
        let model = model_with(state);
        assert_eq!(
            reported(&model, &group_key(&Action::Lfe(-3))),
            None::<Reported>
        );
    }

    #[test]
    fn a_running_sleep_timer_cannot_be_set_back() {
        let sleep = Action::Sleep {
            zone: Zone::Main,
            minutes: Some(30),
        };
        let mut state = ReceiverState::default();
        state.main.sleep = Some(SleepTimer::Minutes(45));
        assert_eq!(
            restored(state.clone(), &sleep),
            Restore::Blocked(Text::HistoryReasonSleepRunning)
        );
        state.main.sleep = Some(SleepTimer::Off);
        assert_eq!(
            restored(state, &sleep),
            Restore::Set(vec![Action::Sleep {
                zone: Zone::Main,
                minutes: None
            }])
        );
    }

    fn ids() -> LibraryIds {
        LibraryIds {
            source_id: 1,
            container_id: None,
            media_id: None,
            preset: None,
        }
    }

    fn library_item() -> LibraryItem {
        LibraryItem {
            name: "Station".to_owned(),
            kind: LibraryItemKind::Station,
            ids: ids(),
            image_url: None,
        }
    }

    fn browse_entry() -> BrowseEntry {
        BrowseEntry {
            name: "Track".to_owned(),
            kind: BrowseEntryKind::Track,
            ids: ids(),
            playable: true,
            container: false,
            image_url: None,
        }
    }

    #[test]
    fn actions_without_a_value_are_not_reversible() {
        let state = ReceiverState::default();
        let without_value = [
            Action::QuickSelect(2),
            Action::Zone2QuickSelect(1),
            Action::Playback(PlaybackCommand::Next),
            Action::PlayLibraryItem {
                item: library_item(),
                switch_to_net: false,
            },
            Action::PlayBrowseEntry {
                entry: browse_entry(),
                mode: QueueMode::PlayNow,
                switch_to_net: false,
            },
            Action::AddFavourite,
            Action::RemoveFavourite(library_item()),
            Action::Queue(QueueCommand::Clear),
        ];
        for action in without_value {
            assert!(records(&action), "{action:?}");
            assert!(
                matches!(restored(state.clone(), &action), Restore::NotReversible(_)),
                "{action:?}"
            );
        }
        for action in [
            Action::RefreshHdmi,
            Action::RefreshSetupValue(SetupValueKind::ScreenSaver),
            Action::ExtendQueue,
            Action::OpenLibrary,
        ] {
            assert!(!records(&action), "{action:?}");
        }
    }

    #[test]
    fn hdcp_of_two_sources_has_two_keys() {
        let hdcp = |source| Action::SetHdcp {
            source,
            setting: HdcpSetting::Auto,
        };
        let blu_ray = group_key(&hdcp(KnownSource::BluRay));
        assert_eq!(
            blu_ray,
            GroupKey::Hdmi(HdmiSettingKind::Hdcp, KnownSource::BluRay)
        );
        assert_ne!(blu_ray, group_key(&hdcp(KnownSource::Game1)));
        assert_eq!(blu_ray, group_key(&hdcp(KnownSource::BluRay)));
        let format = Action::SetSignalFormat {
            source: KnownSource::BluRay,
            format: SignalFormat::Standard,
        };
        assert_ne!(blu_ray, group_key(&format));
    }

    #[test]
    fn a_zone_groups_by_its_control() {
        let volume_set = Action::SetVolume {
            zone: Zone::Main,
            decibels: -20.0,
        };
        let volume_step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert_eq!(group_key(&volume_set), group_key(&volume_step));
        assert_eq!(
            group_key(&volume_set),
            GroupKey::Control(volume_set.control())
        );
    }

    fn baseline() -> ReceiverState {
        let mut state = ReceiverState {
            system_power: Some(true),
            ..Default::default()
        };
        let phono = SetupEntry {
            name: "PHONO".to_owned(),
            value: "ON".to_owned(),
        };
        state.setup_values.insert(
            SetupValueKind::TriggerAssignments,
            SetupValue::List(vec![phono]),
        );
        for zone in [Zone::Main, Zone::Zone2] {
            let zone_values = zone_state(&mut state, zone);
            zone_values.power = Some(true);
            zone_values.volume = Some(volume(-35.0));
            zone_values.muted = Some(false);
            zone_values.source = Some(Source::from_token("TV"));
            zone_values.sleep = Some(SleepTimer::Off);
        }
        let audio = &mut state.audio;
        audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        audio.sound_mode_menu = Some(menu_with("Dolby Surround", false));
        audio.tone_control = Some(false);
        audio.bass = Some(0);
        audio.treble = Some(0);
        audio.subwoofer_mode = Some(false);
        audio.subwoofer_levels.insert(1, level(0.0));
        audio.dirac_active_slot = Some(None);
        audio.lfe = Some(0);
        audio
            .channel_volumes
            .insert(Channel::Known(KnownChannel::FrontLeft), level(0.0));
        audio.sound_details.insert(
            SoundDetail::AudioDelay(0).kind(),
            SoundDetail::AudioDelay(0),
        );
        state.zone2_settings.bass = Some(0);
        state.zone2_settings.treble = Some(0);
        state.zone2_settings.front_left = Some(0);
        state.zone2_settings.front_right = Some(0);
        state.zone2_settings.high_pass = Some(false);
        let setup = &mut state.speaker_setup;
        setup
            .levels
            .insert(Channel::Known(KnownChannel::FrontLeft), level(0.0));
        setup
            .distances
            .insert(Channel::Known(KnownChannel::FrontLeft), 300);
        setup
            .crossovers
            .insert(CrossoverGroup::Front, CrossoverSetting::Hertz(80));
        setup.tactile_transducer.on = Some(false);
        setup.tactile_transducer.level = Some(0);
        setup.tactile_transducer.low_pass = Some(80);
        state.device.dimmer = Some(denon_core::DimmerLevel::Known(KnownDimmerLevel::Bright));
        state.device.auto_standby = Some(denon_core::AutoStandby::Known(KnownAutoStandby::Off));
        for (kind, value) in [
            (SetupValueKind::PowerOnVolume, "47"),
            (SetupValueKind::AutoLipSync, "OFF"),
        ] {
            let value = SetupValue::Single(value.to_owned());
            state.setup_values.insert(kind, value);
        }
        let flat = ["FL", "FR", "CEN"].map(|name| SetupEntry {
            name: name.to_owned(),
            value: "500:500:500:500:500:500:500:500:500".to_owned(),
        });
        state.setup_values.insert(
            SetupValueKind::EqualizerCurvesOfEach,
            SetupValue::List(flat.to_vec()),
        );
        state.device.details.insert(
            DeviceDetail::Upscaler(false).kind(),
            DeviceDetail::Upscaler(false),
        );
        let info = SourceInfo {
            name: Some("Source".to_owned()),
            used: Some(true),
            level: Some(0),
            hdcp: Some(HdcpSetting::Auto),
            signal_format: Some(SignalFormat::Standard),
            ..Default::default()
        };
        let mut info = info;
        info.connectors
            .insert(ConnectorKind::Hdmi, Connector::Hdmi(1));
        for source in [KnownSource::BluRay, KnownSource::Aux2] {
            state
                .sources
                .insert(source.token().to_owned(), info.clone());
        }
        state
    }

    /// What the action does to the state once the receiver took it, as the receiver echoes it.
    /// Every `Action` is named, so a new variant fails to compile here until it is decided.
    fn apply(state: &mut ReceiverState, action: &Action) {
        match action {
            Action::ZonePower { zone, on } => zone_state(state, *zone).power = Some(*on),
            Action::SystemPower { on } => state.system_power = Some(*on),
            Action::SetVolume { zone, decibels } => {
                zone_state(state, *zone).volume = Some(volume(*decibels));
            }
            Action::StepVolume { zone, up } => {
                let step = zone.volume_step_decibels();
                let values = zone_state(state, *zone);
                let current = values.volume.unwrap().decibels();
                values.volume = Some(volume(if *up { current + step } else { current - step }));
            }
            Action::Mute { zone, muted } => zone_state(state, *zone).muted = Some(*muted),
            Action::Source(token) => state.main.source = Some(Source::from_token(token)),
            Action::SoundMode(mode) => state.audio.sound_mode = Some(SoundMode::Known(*mode)),
            Action::SoundModeEntry { category, name } => {
                let category = SoundModeCategory::Known(*category);
                let menu = state.audio.sound_mode_menu.as_mut().unwrap();
                for entry in &mut menu.entries {
                    entry.active = entry.name == *name && entry.category == category;
                }
                let mode = menu_sound_mode(name).unwrap().mode;
                state.audio.sound_mode = Some(SoundMode::Known(mode));
            }
            Action::ToneControl(on) => state.audio.tone_control = Some(*on),
            Action::Bass(decibels) => state.audio.bass = Some(*decibels),
            Action::Treble(decibels) => state.audio.treble = Some(*decibels),
            Action::SubwooferLevel { index, decibels } => {
                state
                    .audio
                    .subwoofer_levels
                    .insert(*index, level(*decibels));
            }
            Action::SubwooferMode(on) => state.audio.subwoofer_mode = Some(*on),
            Action::Dirac(slot) => state.audio.dirac_active_slot = Some(*slot),
            Action::Sleep { zone, minutes } => {
                zone_state(state, *zone).sleep = Some(match minutes {
                    Some(minutes) => SleepTimer::Minutes(*minutes),
                    None => SleepTimer::Off,
                });
            }
            Action::Zone2Source(token) => state.zone2.source = Some(Source::from_token(token)),
            Action::Lfe(decibels) => state.audio.lfe = Some(*decibels),
            Action::Dimmer(dimmer) => {
                state.device.dimmer = Some(denon_core::DimmerLevel::Known(*dimmer));
            }
            Action::AutoStandby(standby) => {
                state.device.auto_standby = Some(denon_core::AutoStandby::Known(*standby));
            }
            Action::StepChannelLevel { channel, up } => {
                let key = Channel::Known(*channel);
                let step = if *up {
                    CHANNEL_STEP_DECIBELS
                } else {
                    -CHANNEL_STEP_DECIBELS
                };
                let current = state.audio.channel_volumes[&key].decibels();
                state
                    .audio
                    .channel_volumes
                    .insert(key, level(current + step));
            }
            Action::Zone2Bass(decibels) => state.zone2_settings.bass = Some(*decibels),
            Action::Zone2Treble(decibels) => state.zone2_settings.treble = Some(*decibels),
            Action::Zone2ChannelLevel { channel, decibels } => match channel {
                Zone2Channel::FrontLeft => state.zone2_settings.front_left = Some(*decibels),
                Zone2Channel::FrontRight => state.zone2_settings.front_right = Some(*decibels),
            },
            Action::SpeakerLevel { channel, decibels } => {
                let key = Channel::Known(*channel);
                state.speaker_setup.levels.insert(key, level(*decibels));
            }
            Action::SpeakerDistance { channel, raw } => {
                let key = Channel::Known(*channel);
                state.speaker_setup.distances.insert(key, *raw);
            }
            Action::Crossover { group, hertz } => {
                let setting = CrossoverSetting::Hertz(*hertz);
                state.speaker_setup.crossovers.insert(*group, setting);
            }
            Action::TactileTransducer(on) => {
                state.speaker_setup.tactile_transducer.on = Some(*on);
            }
            Action::TactileTransducerLevel(decibels) => {
                state.speaker_setup.tactile_transducer.level = Some(*decibels);
            }
            Action::TactileTransducerLowPass(hertz) => {
                state.speaker_setup.tactile_transducer.low_pass = Some(*hertz);
            }
            Action::SetSoundDetail(detail) => {
                state.audio.sound_details.insert(detail.kind(), *detail);
            }
            Action::SetZone2Setting(setting) => apply_zone2_setting(state, *setting),
            Action::SetDeviceDetail(detail) => {
                state.device.details.insert(detail.kind(), *detail);
            }
            Action::SetSetupValue { kind, value } => {
                let value = SetupValue::Single(value.clone());
                state.setup_values.insert(*kind, value);
            }
            Action::SetEqualizerCurves(curves) => {
                for (channel, tenths) in &curves.curves {
                    state.take_equalizer_curve(&EqualizerCurve {
                        target: EqualizerTarget::Channel(*channel),
                        tenths: *tenths,
                    });
                }
            }
            Action::SetTriggerEntry { entry, is_on } => {
                let told = SetupEntry {
                    name: entry.token().to_owned(),
                    value: if *is_on { "ON" } else { "OFF" }.to_owned(),
                };
                let list = SetupValue::List(vec![told]);
                state
                    .setup_values
                    .insert(SetupValueKind::TriggerAssignments, list);
            }
            Action::SetSourceValue { source, value } => {
                let info = state.sources.get_mut(source.token()).unwrap();
                match value {
                    InputValue::Name(name) => info.name = Some(name.clone()),
                    InputValue::Used(used) => info.used = Some(*used),
                    InputValue::Connector(kind, connector) => {
                        info.connectors.insert(*kind, *connector);
                    }
                    InputValue::InputMode(mode) => info.input_mode = Some(mode.clone()),
                    InputValue::Level(level) => info.level = Some(*level),
                }
            }
            Action::SetHdcp { source, setting } => {
                state.sources.get_mut(source.token()).unwrap().hdcp = Some(setting.clone());
            }
            Action::SetSignalFormat { source, format } => {
                state.sources.get_mut(source.token()).unwrap().signal_format = Some(format.clone());
            }
            Action::QuickSelect(_)
            | Action::Zone2QuickSelect(_)
            | Action::Playback(_)
            | Action::Seek { .. }
            | Action::PlayLibraryItem { .. }
            | Action::PlayBrowseEntry { .. }
            | Action::AddFavourite
            | Action::RemoveFavourite(_)
            | Action::OpenLibrary
            | Action::OpenGraphicEq
            | Action::Queue(_)
            | Action::ExtendQueue
            | Action::RefreshHdmi
            | Action::OpenHdmiDiagnostics
            | Action::RunHdmiTest(_)
            | Action::TestHdmiCable
            | Action::PutHdmiSettingsBack
            | Action::AskToKeepHdmiSettings
            | Action::KeepHdmiSettings
            | Action::DropKeepQuestion
            | Action::RefreshSetupValue(_)
            | Action::MenuKey(_)
            | Action::OnScreenMenu { .. } => {}
        }
    }

    fn apply_zone2_setting(state: &mut ReceiverState, setting: Zone2Setting) {
        let settings = &mut state.zone2_settings;
        match setting {
            Zone2Setting::Bass(decibels) => settings.bass = Some(decibels),
            Zone2Setting::Treble(decibels) => settings.treble = Some(decibels),
            Zone2Setting::ChannelLevel { channel, decibels } => match channel {
                Zone2Channel::FrontLeft => settings.front_left = Some(decibels),
                Zone2Channel::FrontRight => settings.front_right = Some(decibels),
            },
            Zone2Setting::Channels(channels) => settings.channels = Some(channels),
            Zone2Setting::HighPass(on) => settings.high_pass = Some(on),
            Zone2Setting::HdmiAudio(audio) => settings.hdmi_audio = Some(audio),
            Zone2Setting::AutoStandby(standby) => settings.auto_standby = Some(standby),
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Expected {
        Set,
        Steps,
        NotReversible,
        Unrecorded,
    }

    fn setup_set(kind: SetupValueKind, value: &str) -> Action {
        Action::SetSetupValue {
            kind,
            value: value.to_owned(),
        }
    }

    /// The power-on volume steps by one at the receiver; what the app never sends stays.
    #[test]
    fn a_setup_value_goes_back_only_to_what_can_be_sent() {
        let kind = SetupValueKind::PowerOnVolume;
        for (before, can_go_back) in [("47", true), ("75", false), ("XYZ", false)] {
            let mut state = baseline();
            apply(&mut state, &setup_set(kind, before));
            let expected = if can_go_back {
                Restore::Set(vec![setup_set(kind, before)])
            } else {
                Restore::Blocked(Text::HistoryReasonReadOnlyValue)
            };
            let restore = restore_for(&model_with(state), &setup_set(kind, "LAS"));
            assert_eq!(restore, expected, "{before}");
        }
        let never_told = setup_set(SetupValueKind::ScreenSaver, "ON");
        let restore = restore_for(&model_with(baseline()), &never_told);
        assert_eq!(restore, Restore::Unknown);
    }

    #[test]
    fn what_all_zone_stereo_moves_waits_for_it() {
        let start = setup_set(SetupValueKind::AllZoneStereo, "ON");
        let stop = setup_set(SetupValueKind::AllZoneStereo, "OFF");
        let scale = setup_set(SetupValueKind::VolumeScale, "ABS");
        assert!(moves_others(&start) && moves_others(&stop));
        assert!(!moves_others(&scale));
        let all_zone_stereo = ControlId::SetupValue(SetupValueKind::AllZoneStereo);
        for (control, is_moved) in [
            (ControlId::SoundMode, true),
            (ControlId::Zone2Source, true),
            (ControlId::Volume(Zone::Zone2), true),
            (ControlId::ZonePower(Zone::Zone2), true),
            (ControlId::Source, false),
            (ControlId::Volume(Zone::Main), false),
            (ControlId::ZonePower(Zone::Main), false),
        ] {
            let moved = moved_by(&GroupKey::Control(control)).contains(&all_zone_stereo);
            assert_eq!(moved, is_moved, "{control:?}");
        }
    }

    /// One sample per `Action` variant, each changing a value of `baseline`.
    fn samples() -> Vec<(Action, Expected)> {
        use Expected::{NotReversible, Set, Steps, Unrecorded};
        let down = Zone::Main;
        vec![
            (
                Action::ZonePower {
                    zone: Zone::Zone2,
                    on: false,
                },
                Set,
            ),
            (Action::SystemPower { on: false }, Set),
            (
                Action::SetVolume {
                    zone: down,
                    decibels: -20.0,
                },
                Set,
            ),
            (
                Action::StepVolume {
                    zone: Zone::Zone2,
                    up: true,
                },
                Set,
            ),
            (
                Action::Mute {
                    zone: down,
                    muted: true,
                },
                Set,
            ),
            (Action::Source("BD".to_owned()), Set),
            (Action::SoundMode(KnownSoundMode::Matrix), Set),
            (
                Action::SoundModeEntry {
                    category: KnownSoundModeCategory::Movie,
                    name: "Dolby Surround".to_owned(),
                },
                Set,
            ),
            (Action::ToneControl(true), Set),
            (Action::Bass(4), Set),
            (Action::Treble(-2), Set),
            (
                Action::SubwooferLevel {
                    index: 1,
                    decibels: 2.5,
                },
                Set,
            ),
            (Action::SubwooferMode(true), Set),
            (Action::Dirac(Some(2)), Set),
            (Action::QuickSelect(2), NotReversible),
            (
                Action::Sleep {
                    zone: down,
                    minutes: Some(30),
                },
                Set,
            ),
            (Action::Zone2Source("NET".to_owned()), Set),
            (Action::Zone2QuickSelect(1), NotReversible),
            (Action::Lfe(-4), Set),
            (Action::Dimmer(KnownDimmerLevel::Dark), Set),
            (Action::AutoStandby(KnownAutoStandby::Minutes30), Set),
            (
                Action::StepChannelLevel {
                    channel: KnownChannel::FrontLeft,
                    up: true,
                },
                Steps,
            ),
            (Action::Zone2Bass(3), Set),
            (Action::Zone2Treble(3), Set),
            (
                Action::Zone2ChannelLevel {
                    channel: Zone2Channel::FrontRight,
                    decibels: 2,
                },
                Set,
            ),
            (
                Action::SpeakerLevel {
                    channel: KnownChannel::FrontLeft,
                    decibels: -1.5,
                },
                Set,
            ),
            (
                Action::SpeakerDistance {
                    channel: KnownChannel::FrontLeft,
                    raw: 350,
                },
                Set,
            ),
            (
                Action::Crossover {
                    group: CrossoverGroup::Front,
                    hertz: 100,
                },
                Set,
            ),
            (Action::TactileTransducer(true), Set),
            (Action::TactileTransducerLevel(4), Set),
            (Action::TactileTransducerLowPass(120), Set),
            (Action::SetSoundDetail(SoundDetail::AudioDelay(40)), Set),
            (Action::SetZone2Setting(Zone2Setting::HighPass(true)), Set),
            (Action::SetDeviceDetail(DeviceDetail::Upscaler(true)), Set),
            (setup_set(SetupValueKind::PowerOnVolume, "LAS"), Set),
            (setup_set(SetupValueKind::AutoLipSync, "ON"), Set),
            (
                Action::SetEqualizerCurves(SpeakerCurves {
                    target: EqualizerTarget::All,
                    curves: vec![
                        (KnownChannel::FrontLeft, [0, 0, 0, 0, 10, 0, 0, 0, -200]),
                        (KnownChannel::FrontRight, [0; 9]),
                        (KnownChannel::Center, [0, 0, 0, 0, 10, 0, 0, 0, -200]),
                    ],
                }),
                Set,
            ),
            (
                Action::SetTriggerEntry {
                    entry: denon_core::TriggerEntry::Source(KnownSource::Phono),
                    is_on: false,
                },
                Set,
            ),
            (Action::Playback(PlaybackCommand::Next), NotReversible),
            (
                Action::PlayLibraryItem {
                    item: library_item(),
                    switch_to_net: false,
                },
                NotReversible,
            ),
            (
                Action::PlayBrowseEntry {
                    entry: browse_entry(),
                    mode: QueueMode::PlayNow,
                    switch_to_net: false,
                },
                NotReversible,
            ),
            (Action::AddFavourite, NotReversible),
            (Action::RemoveFavourite(library_item()), NotReversible),
            (Action::OpenLibrary, Unrecorded),
            (Action::OpenGraphicEq, Unrecorded),
            (Action::Queue(QueueCommand::Clear), NotReversible),
            (Action::ExtendQueue, Unrecorded),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Level(3),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Name("Turntable".to_owned()),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Used(false),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(2)),
                },
                Set,
            ),
            (
                Action::SetHdcp {
                    source: KnownSource::BluRay,
                    setting: HdcpSetting::Hdcp14,
                },
                Set,
            ),
            (
                Action::SetSignalFormat {
                    source: KnownSource::BluRay,
                    format: SignalFormat::Enhanced,
                },
                Set,
            ),
            (Action::RefreshHdmi, Unrecorded),
            (Action::OpenHdmiDiagnostics, Unrecorded),
            (Action::RunHdmiTest(HdmiTest::Video), Unrecorded),
            (Action::TestHdmiCable, Unrecorded),
            (Action::PutHdmiSettingsBack, Unrecorded),
            (Action::AskToKeepHdmiSettings, Unrecorded),
            (Action::KeepHdmiSettings, Unrecorded),
            (Action::DropKeepQuestion, Unrecorded),
            (
                Action::RefreshSetupValue(SetupValueKind::ScreenSaver),
                Unrecorded,
            ),
            (Action::MenuKey(MenuKey::Enter), Unrecorded),
            (Action::OnScreenMenu { open: true }, Unrecorded),
        ]
    }

    #[test]
    fn every_action_is_decided() {
        for (action, expected) in samples() {
            let before_state = baseline();
            let model = model_with(before_state.clone());
            assert_eq!(
                records(&action),
                expected != Expected::Unrecorded,
                "{action:?}"
            );
            let restore = restore_for(&model, &action);
            let actions = match (expected, restore) {
                (Expected::Set, Restore::Set(actions))
                | (Expected::Steps, Restore::Steps(actions)) => actions,
                (Expected::NotReversible | Expected::Unrecorded, Restore::NotReversible(_)) => {
                    continue;
                }
                (expected, restore) => panic!("{action:?}: expected {expected:?}, got {restore:?}"),
            };
            let key = group_key(&action);
            let before = reported(&model, &key).expect("a reported value before");
            let mut state = before_state;
            apply(&mut state, &action);
            let after = reported(&model_with(state.clone()), &key);
            assert_ne!(
                after,
                Some(before.clone()),
                "{action:?} must change the value"
            );
            for restore in &actions {
                apply(&mut state, restore);
            }
            assert_eq!(
                reported(&model_with(state), &key),
                Some(before),
                "{action:?} must round trip"
            );
        }
    }

    /// The core sends a value kept per source after the source request before it; the app must not
    /// put one back on another source. Both name the same values.
    #[test]
    fn the_values_kept_per_source_are_the_ones_the_core_keeps_behind_a_source() {
        let mut model = model_with(baseline());
        let receiver = model.capabilities.as_mut().expect("known");
        // The only model that takes the graphic EQ's speakers and curves.
        receiver.model = "AVC-X3800H".to_owned();
        let sound_details = crate::model::sound_details::tests::one_of_each()
            .into_iter()
            .filter(|detail| SETTABLE_SOUND_DETAILS.contains(&detail.kind()))
            .map(|detail| {
                (
                    Action::SetSoundDetail(detail),
                    Command::SetSoundDetail(detail),
                )
            });
        let device_details = crate::model::device_details::tests::one_of_each()
            .into_iter()
            .filter(|detail| SETTABLE_DEVICE_DETAILS.contains(&detail.kind()))
            .map(|detail| {
                (
                    Action::SetDeviceDetail(detail),
                    Command::SetDeviceDetail(detail),
                )
            });
        let speakers = setup_set(SetupValueKind::EqualizerSpeakers, "EAC");
        let samples = samples().into_iter().map(|(action, _)| action);
        let others = samples.chain([speakers]).filter_map(|action| {
            let command = match &action {
                // The core sends them as single curves.
                Action::SetEqualizerCurves(curves) => {
                    let mut sets = curves.sets_from(&model.state).into_iter();
                    Command::SetEqualizerCurve(sets.next()?)
                }
                _ => to_command(&action, &model, true).ok()?,
            };
            Some((action, command))
        });
        let mut kept = Vec::new();
        for (action, command) in sound_details.chain(device_details).chain(others) {
            let switches = matches!(
                command,
                Command::SelectSource { .. }
                    | Command::QuickSelectRecall { .. }
                    | Command::ZonePower { .. }
                    | Command::SystemPower { .. }
            );
            let moved_by_a_recall = matches!(
                command,
                Command::SetVolume { .. } | Command::StepVolume { .. }
            );
            let is_kept =
                waits_behind_source(&command, Zone::Main) && !switches && !moved_by_a_recall;
            assert_eq!(kept_per_source(&group_key(&action)), is_kept, "{action:?}");
            if is_kept && !kept.contains(&group_key(&action)) {
                kept.push(group_key(&action));
            }
        }
        assert_eq!(kept.len(), 8, "{kept:?}");
        let entry = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Dolby Surround".to_owned(),
        };
        assert!(kept.contains(&group_key(&entry)), "a mode from the menu");
    }

    /// A set is echoed as sent, so its value is known without waiting for the echo. A step
    /// (also a volume step, whose sample restores with a set), a menu entry and a name (the
    /// receiver pads it) are taken from the receiver's report.
    #[test]
    fn a_set_reports_the_value_it_sent() {
        for (action, expected) in samples() {
            let from_report_only = matches!(
                action,
                Action::StepVolume { .. }
                    | Action::SoundModeEntry { .. }
                    | Action::SetSourceValue {
                        value: InputValue::Name(_),
                        ..
                    }
            );
            let sent = sent_value(&action);
            if expected != Expected::Set || from_report_only {
                assert_eq!(sent, None, "{action:?}");
                continue;
            }
            let mut state = baseline();
            apply(&mut state, &action);
            let after = reported(&model_with(state), &group_key(&action));
            assert!(after.is_some(), "{action:?}");
            assert_eq!(sent, after, "{action:?}");
        }
    }
}
