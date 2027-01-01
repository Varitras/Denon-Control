use crate::audyssey::AudysseySettingKind;
use crate::change::Source;
use crate::change::{Channel, Zone};
use crate::command::{Command, QueryTarget};
use crate::setup_value::{SetupQuery, SetupValueKind, set_form};
use crate::speaker_setup::SpeakerSetupKind;
use crate::state::{ReceiverState, SourceInfo, Zone2Settings};
use crate::zone2_setting::{Zone2Channel, Zone2Setting, Zone2SettingKind};

/// The query that reads the value `command` sets, when `state` does not know that value yet.
/// The receiver sends no echo for a value it already has, so a set compared against an unknown
/// value can only end unconfirmed; reading it first lets the set resolve as already current.
/// `None` for steps, selectors, actions and queries, which have no value to compare. For
/// denon-core's own use.
#[doc(hidden)]
pub fn unread_value_query(state: &ReceiverState, command: &Command) -> Option<QueryTarget> {
    let (known, query) = match command {
        Command::ZonePower { zone, .. } => (
            state.zone(*zone).power.is_some(),
            zone_query(*zone, QueryTarget::MainZonePower),
        ),
        Command::SystemPower { .. } => (state.system_power.is_some(), QueryTarget::SystemPower),
        Command::SetVolume { zone, .. } => (
            state.zone(*zone).volume.is_some(),
            zone_query(*zone, QueryTarget::MainVolume),
        ),
        Command::Mute { zone, .. } => (state.zone(*zone).muted.is_some(), QueryTarget::Mute(*zone)),
        Command::SelectSource { zone, .. } => (
            state.zone(*zone).source.is_some(),
            zone_query(*zone, QueryTarget::MainSource),
        ),
        Command::SelectSoundMode(_) => (state.audio.sound_mode.is_some(), QueryTarget::SoundMode),
        Command::SetAudyssey(setting) => audyssey(state, setting.kind()),
        Command::ToneControl(_) => (state.audio.tone_control.is_some(), QueryTarget::ToneControl),
        Command::Bass(_) => (state.audio.bass.is_some(), QueryTarget::Bass),
        Command::Treble(_) => (state.audio.treble.is_some(), QueryTarget::Treble),
        Command::SubwooferLevel { index, .. } => (
            state.audio.subwoofer_levels.contains_key(index),
            QueryTarget::SubwooferLevels,
        ),
        Command::SubwooferMode(_) => (
            state.audio.subwoofer_mode.is_some(),
            QueryTarget::SubwooferMode,
        ),
        Command::DiracSlot(_) => (
            state.audio.dirac_active_slot.is_some(),
            QueryTarget::DiracSlot,
        ),
        Command::Lfe(_) => (state.audio.lfe.is_some(), QueryTarget::Lfe),
        Command::Dimmer(_) => (state.device.dimmer.is_some(), QueryTarget::Dimmer),
        Command::AutoStandby(_) => (
            state.device.auto_standby.is_some(),
            QueryTarget::AutoStandby,
        ),
        Command::Zone2Bass(_) => zone2(state.zone2_settings.bass.is_some(), Zone2SettingKind::Bass),
        Command::Zone2Treble(_) => zone2(
            state.zone2_settings.treble.is_some(),
            Zone2SettingKind::Treble,
        ),
        Command::Zone2ChannelLevel { channel, .. } => zone2(
            zone2_level(&state.zone2_settings, *channel).is_some(),
            Zone2SettingKind::ChannelLevels,
        ),
        Command::SetZone2Setting(setting) => {
            zone2(holds(&state.zone2_settings, setting), setting.kind())
        }
        Command::SetSourceName { source, .. } => (
            source_info(state, source).is_some_and(|info| info.name.is_some()),
            QueryTarget::SourceNames,
        ),
        Command::SetSourceUsage { source, .. } => (
            source_info(state, source).is_some_and(|info| info.used.is_some()),
            QueryTarget::SourceUsage,
        ),
        Command::SetSourceConnector { source, kind, .. } => (
            source_info(state, source).is_some_and(|info| info.connectors.contains_key(kind)),
            QueryTarget::SourceConnectors(*kind),
        ),
        Command::SetSourceInputMode { source, .. } => (
            source_info(state, source).is_some_and(|info| info.input_mode.is_some()),
            QueryTarget::SourceInputModes,
        ),
        Command::SetSourceLevel { source, .. } => (
            source_info(state, source).is_some_and(|info| info.level.is_some()),
            QueryTarget::SourceLevels,
        ),
        Command::SetSourceHdcp { source, .. } => (
            source_info(state, source).is_some_and(|info| info.hdcp.is_some()),
            QueryTarget::SourceHdcp,
        ),
        Command::SetSourceSignalFormat { source, .. } => (
            source_info(state, source).is_some_and(|info| info.signal_format.is_some()),
            QueryTarget::SourceSignalFormats,
        ),
        Command::SpeakerLevel { channel, .. } => speaker(
            state
                .speaker_setup
                .levels
                .contains_key(&Channel::Known(*channel)),
            SpeakerSetupKind::Levels,
        ),
        Command::SpeakerDistance { channel, .. } => speaker(
            state
                .speaker_setup
                .distances
                .contains_key(&Channel::Known(*channel)),
            SpeakerSetupKind::Distances,
        ),
        Command::Crossover { group, .. } => speaker(
            state.speaker_setup.crossovers.contains_key(group),
            SpeakerSetupKind::Crossovers,
        ),
        Command::TactileTransducer(_) => speaker(
            state.speaker_setup.tactile_transducer.on.is_some(),
            SpeakerSetupKind::TactileTransducer,
        ),
        Command::TactileTransducerLevel(_) => speaker(
            state.speaker_setup.tactile_transducer.level.is_some(),
            SpeakerSetupKind::TactileTransducer,
        ),
        Command::TactileTransducerLowPass(_) => speaker(
            state.speaker_setup.tactile_transducer.low_pass.is_some(),
            SpeakerSetupKind::TactileTransducer,
        ),
        Command::SetSoundDetail(detail) => (
            state.audio.sound_details.contains_key(&detail.kind()),
            QueryTarget::SoundDetail(detail.kind()),
        ),
        Command::SetDeviceDetail(detail) => (
            state.device.details.contains_key(&detail.kind()),
            QueryTarget::DeviceDetail(detail.kind()),
        ),
        Command::SetSetupValue { kind, .. } => {
            let (_, query) = set_form(*kind)?;
            (
                state.setup_values.contains_key(kind),
                QueryTarget::SetupValues(query),
            )
        }
        Command::SetEqualizerCurve(curve) => (
            state.speaker_curves(curve.target).is_some(),
            QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach),
        ),
        Command::SetTriggerEntry { .. } => (
            state
                .setup_values
                .contains_key(&SetupValueKind::TriggerAssignments),
            QueryTarget::SetupValues(SetupQuery::TriggerAssignments),
        ),
        // Recalling a slot and setting the sleep timer are actions the receiver always takes.
        // The menu set is always sent and followed by its query.
        Command::StepVolume { .. }
        | Command::SelectSoundModeCategory(_)
        | Command::StepSoundMode { .. }
        | Command::StepChannelLevel { .. }
        | Command::QuickSelectRecall { .. }
        | Command::Sleep { .. }
        | Command::MenuKey(_)
        | Command::OnScreenMenu { .. }
        | Command::Query(_) => return None,
    };
    (!known).then_some(query)
}

fn source_info<'state>(
    state: &'state ReceiverState,
    source: &Source,
) -> Option<&'state SourceInfo> {
    state.sources.get(&source.to_string())
}

/// Zone 2 reports power, volume and source in one answer to `Z2?`.
fn zone_query(zone: Zone, main: QueryTarget) -> QueryTarget {
    match zone {
        Zone::Main => main,
        Zone::Zone2 => QueryTarget::Zone2,
    }
}

fn audyssey(state: &ReceiverState, kind: AudysseySettingKind) -> (bool, QueryTarget) {
    let audio = &state.audio;
    match kind {
        AudysseySettingKind::DynamicEq => (audio.dynamic_eq.is_some(), QueryTarget::DynamicEq),
        AudysseySettingKind::DynamicVolume => {
            (audio.dynamic_volume.is_some(), QueryTarget::DynamicVolume)
        }
        AudysseySettingKind::MultEq => (audio.mult_eq.is_some(), QueryTarget::MultEq),
        AudysseySettingKind::ReferenceLevel => {
            (audio.reference_level.is_some(), QueryTarget::ReferenceLevel)
        }
    }
}

fn zone2(known: bool, kind: Zone2SettingKind) -> (bool, QueryTarget) {
    (known, QueryTarget::Zone2Setting(kind))
}

fn speaker(known: bool, kind: SpeakerSetupKind) -> (bool, QueryTarget) {
    (known, QueryTarget::SpeakerSetup(kind))
}

fn zone2_level(settings: &Zone2Settings, channel: Zone2Channel) -> Option<i8> {
    match channel {
        Zone2Channel::FrontLeft => settings.front_left,
        Zone2Channel::FrontRight => settings.front_right,
    }
}

fn holds(settings: &Zone2Settings, setting: &Zone2Setting) -> bool {
    match setting {
        Zone2Setting::Bass(_) => settings.bass.is_some(),
        Zone2Setting::Treble(_) => settings.treble.is_some(),
        Zone2Setting::ChannelLevel { channel, .. } => zone2_level(settings, *channel).is_some(),
        Zone2Setting::Channels(_) => settings.channels.is_some(),
        Zone2Setting::HighPass(_) => settings.high_pass.is_some(),
        Zone2Setting::HdmiAudio(_) => settings.hdmi_audio.is_some(),
        Zone2Setting::AutoStandby(_) => settings.auto_standby.is_some(),
    }
}
