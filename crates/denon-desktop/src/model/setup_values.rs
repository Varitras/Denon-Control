//! Names and values of the settings of the receiver's own setup menu, and the card each is shown
//! on. Those a receiver was seen to take a set for offer choices; the others are shown only.

use std::iter;

use denon_core::{
    QueryTarget, ReceiverState, SUBWOOFER_OUTPUT_LFE, SetupEntry, SetupValue, SetupValueKind,
    TriggerEntry, graphic_eq_refusal, is_settable_setup_value, settable_setup_tokens, setup_volume,
    starts_all_zone_stereo, takes_trigger_sets,
};

use super::action::Action;
use super::device::DeviceModel;
use super::setting_control::{Choice, choices};
use crate::text::{Language, Text, measure, on_count, tr};

/// Here and below, what every receiver can change stands before what is only shown or can be changed
/// on some.
pub(crate) const ZONE2_KINDS: [SetupValueKind; 5] = [
    SetupValueKind::Zone2VolumeLevel,
    SetupValueKind::Zone2VolumeLimit,
    SetupValueKind::Zone2PowerOnVolume,
    SetupValueKind::Zone2MuteLevel,
    SetupValueKind::AllZoneStereo,
];
pub(crate) const VOLUME_KINDS: [SetupValueKind; 4] = [
    SetupValueKind::VolumeScale,
    SetupValueKind::PowerOnVolume,
    SetupValueKind::MuteLevel,
    SetupValueKind::VolumeLimit,
];
pub(crate) const HDMI_CONTROL_KINDS: [SetupValueKind; 8] = [
    SetupValueKind::HdmiControl,
    SetupValueKind::TvAudioSwitching,
    SetupValueKind::HdmiPowerOffControl,
    SetupValueKind::HdmiPowerSaving,
    SetupValueKind::HdmiArc,
    SetupValueKind::HdmiPassThrough,
    SetupValueKind::HdmiPassThroughSource,
    SetupValueKind::RemoteSourceSelect,
];
pub(crate) const ON_SCREEN_KINDS: [SetupValueKind; 6] = [
    SetupValueKind::OnScreenVolume,
    SetupValueKind::OnScreenInformation,
    SetupValueKind::NowPlayingDisplay,
    SetupValueKind::ScreenSaver,
    SetupValueKind::WideScreenDisplay,
    SetupValueKind::TelevisionFormat,
];
/// The menu language stands with the Device card's other settings instead.
pub(crate) const DEVICE_KINDS: [SetupValueKind; 4] = [
    SetupValueKind::TriggerOutput,
    SetupValueKind::TriggerAssignments,
    SetupValueKind::TimeZone,
    SetupValueKind::NetworkControl,
];

const ON: &str = "ON";
const OFF: &str = "OFF";
/// The X3600H tells the main zone's limit with three digits, a form never tried as a set.
const SETTABLE_LIMIT_DIGITS: usize = 2;
const ZONE2_VOLUME_VARIABLE: &str = "VAR";
const TRIGGER_MAIN_ZONE: &str = "ZMA";
const TRIGGER_ZONE2: &str = "Z2S";
const TRIGGER_HDMI_OUTPUT_PREFIX: &str = "MO";
const HDMI_INPUT_PREFIX: &str = "HD";
const CENTIMETRES_PER_METRE: f32 = 100.0;

/// Whether the name of `kind` needs the zone beside it outside the zone 2 card.
pub fn needs_zone_2_named(kind: SetupValueKind) -> bool {
    kind != SetupValueKind::AllZoneStereo && ZONE2_KINDS.contains(&kind)
}

pub fn label(kind: SetupValueKind) -> Text {
    match kind {
        SetupValueKind::AllZoneStereo => Text::AllZoneStereo,
        SetupValueKind::Zone2VolumeLevel => Text::Zone2VolumeLevel,
        SetupValueKind::Zone2VolumeLimit | SetupValueKind::VolumeLimit => Text::VolumeLimitSetting,
        SetupValueKind::Zone2PowerOnVolume | SetupValueKind::PowerOnVolume => Text::PowerOnVolume,
        SetupValueKind::Zone2MuteLevel | SetupValueKind::MuteLevel => Text::MuteLevel,
        SetupValueKind::VolumeScale => Text::VolumeDisplay,
        SetupValueKind::AutoLipSync => Text::AutoLipSync,
        SetupValueKind::EqualizerSpeakers => Text::EqualizerSpeakers,
        SetupValueKind::EqualizerCurves
        | SetupValueKind::EqualizerCurveOfAll
        | SetupValueKind::EqualizerCurvesOfEach => Text::EqualizerCurves,
        SetupValueKind::VideoSelect
        | SetupValueKind::VideoSelectSource
        | SetupValueKind::VideoSelectInputs
        | SetupValueKind::VideoSelectOffer => Text::VideoSelect,
        SetupValueKind::HdmiControl => Text::HdmiControl,
        SetupValueKind::HdmiArc => Text::Arc,
        SetupValueKind::HdmiPassThrough => Text::HdmiPassThrough,
        SetupValueKind::HdmiPassThroughSource => Text::HdmiPassThroughSource,
        SetupValueKind::TvAudioSwitching => Text::TvAudioSwitching,
        SetupValueKind::HdmiPowerOffControl => Text::HdmiPowerOffControl,
        SetupValueKind::HdmiPowerSaving => Text::HdmiPowerSaving,
        SetupValueKind::RemoteSourceSelect => Text::RemoteSourceSelect,
        SetupValueKind::OnScreenVolume => Text::OnScreenVolume,
        SetupValueKind::OnScreenInformation => Text::OnScreenInformation,
        SetupValueKind::TelevisionFormat => Text::TelevisionFormat,
        SetupValueKind::ScreenSaver => Text::ScreenSaver,
        SetupValueKind::NowPlayingDisplay => Text::NowPlayingDisplay,
        SetupValueKind::WideScreenDisplay => Text::WideScreenDisplay,
        SetupValueKind::TriggerOutput => Text::TriggerOutput,
        SetupValueKind::TriggerAssignments => Text::TriggerAssignments,
        SetupValueKind::MenuLanguage => Text::MenuLanguage,
        SetupValueKind::TimeZone => Text::TimeZone,
        SetupValueKind::NetworkControl => Text::NetworkControl,
        SetupValueKind::LfeLowPass => Text::LfeLowPass,
        SetupValueKind::SubwooferOutput => Text::SubwooferOutput,
        SetupValueKind::LfeDistribution => Text::LfeDistribution,
        SetupValueKind::BassExtraction => Text::BassExtraction,
        SetupValueKind::SpeakerOutputs => Text::SpeakerOutputs,
        SetupValueKind::AmplifierAssignment => Text::AmplifierAssignment,
        SetupValueKind::DolbySpeakerDistance => Text::DolbySpeakerDistance,
        SetupValueKind::AnalogVideoInputs => Text::InputsAnalogVideo,
        SetupValueKind::HdmiList(_) => Text::HdmiDiagnostics,
    }
}

/// The value of `kind` once the receiver told one; an empty list tells none.
pub fn reported(state: &ReceiverState, kind: SetupValueKind) -> Option<&SetupValue> {
    let value = state.setup_values.get(&kind)?;
    let is_empty = value.single().is_none() && value.entries().is_empty();
    (!is_empty).then_some(value)
}

/// What the dashboard shows for `kind`; `None` until the receiver told it.
pub fn value_text(model: &DeviceModel, language: Language, kind: SetupValueKind) -> Option<String> {
    let value = reported(&model.state, kind)?;
    let Some(token) = value.single() else {
        let entries = value.entries();
        let on = entries.iter().filter(|entry| entry.value == ON).count();
        return Some(on_count(language, on, entries.len()));
    };
    Some(token_name(model, language, kind, token))
}

/// Like [`token_text`], with a source by the user's name for it.
pub fn token_name(
    model: &DeviceModel,
    language: Language,
    kind: SetupValueKind,
    token: &str,
) -> String {
    let is_source = kind == SetupValueKind::VideoSelect && token != ON && token != OFF;
    if is_source {
        return model.source_name(token);
    }
    token_text(language, kind, token)
}

fn is_set_to(state: &ReceiverState, kind: SetupValueKind, token: &str) -> bool {
    let value = state.setup_values.get(&kind);
    value.and_then(SetupValue::single) == Some(token)
}

pub fn switches_hdmi_control_on(kind: SetupValueKind, value: &str) -> bool {
    kind == SetupValueKind::HdmiControl && value == ON
}

/// Whether zone 2 plays at a fixed volume, which the receiver's menu then offers no limit and no
/// power-on volume for (owner's manual).
fn has_fixed_zone2_volume(state: &ReceiverState) -> bool {
    let level = state.setup_values.get(&SetupValueKind::Zone2VolumeLevel);
    let level = level.and_then(SetupValue::single);
    level.is_some_and(|level| level != ZONE2_VOLUME_VARIABLE)
}

/// Why `kind` cannot be set to `value` now although this model takes it; an unknown state counts
/// as the wrong one, except for zone 2's volume level.
pub fn refusal_now(state: &ReceiverState, kind: SetupValueKind, value: &str) -> Option<Text> {
    let (takes_it, reason) = match kind {
        SetupValueKind::TvAudioSwitching
        | SetupValueKind::HdmiPowerOffControl
        | SetupValueKind::HdmiPowerSaving => (
            is_set_to(state, SetupValueKind::HdmiControl, ON),
            Text::ReasonHdmiControlOff,
        ),
        SetupValueKind::AllZoneStereo => (
            !starts_all_zone_stereo(kind, value) || state.main.power == Some(true),
            Text::ReasonMainZoneOff,
        ),
        SetupValueKind::Zone2VolumeLimit | SetupValueKind::Zone2PowerOnVolume => {
            (!has_fixed_zone2_volume(state), Text::ReasonZone2VolumeFixed)
        }
        SetupValueKind::VideoSelect => (
            is_set_to(state, SetupValueKind::VideoSelectOffer, ON),
            Text::ReasonVideoSelectNotOffered,
        ),
        // Set while pass-through was on; with both off the receiver's own page greys it.
        SetupValueKind::HdmiPassThroughSource => (
            is_set_to(state, SetupValueKind::HdmiPassThrough, ON)
                || is_set_to(state, SetupValueKind::HdmiControl, ON),
            Text::NoEffectHdmiControlAndPassThroughOff,
        ),
        SetupValueKind::EqualizerSpeakers => return graphic_eq_refusal(state).map(Text::from),
        SetupValueKind::VolumeLimit => {
            let told = state.setup_values.get(&kind).and_then(SetupValue::single);
            let has_known_form = told.is_some_and(|told| {
                let is_number = setup_volume(told).is_some();
                told == OFF || (is_number && told.len() == SETTABLE_LIMIT_DIGITS)
            });
            (has_known_form, Text::NoticeUnsupported)
        }
        _ => return None,
    };
    (!takes_it).then_some(reason)
}

/// Why the value of `kind` the receiver tells has no effect now. An unknown state gives no reason.
pub fn no_effect_reason(state: &ReceiverState, kind: SetupValueKind) -> Option<Text> {
    let is_set_to = |setting: SetupValueKind, token: &str| is_set_to(state, setting, token);
    let control_off = is_set_to(SetupValueKind::HdmiControl, OFF);
    let (stored_only, reason) = match kind {
        SetupValueKind::TvAudioSwitching
        | SetupValueKind::HdmiPowerOffControl
        | SetupValueKind::HdmiPowerSaving => (control_off, Text::NoEffectHdmiControlOff),
        SetupValueKind::HdmiPassThroughSource | SetupValueKind::RemoteSourceSelect => (
            control_off && is_set_to(SetupValueKind::HdmiPassThrough, OFF),
            Text::NoEffectHdmiControlAndPassThroughOff,
        ),
        SetupValueKind::Zone2VolumeLimit | SetupValueKind::Zone2PowerOnVolume => {
            (has_fixed_zone2_volume(state), Text::ReasonZone2VolumeFixed)
        }
        SetupValueKind::BassExtraction => (
            is_set_to(SetupValueKind::SubwooferOutput, SUBWOOFER_OUTPUT_LFE),
            Text::NoEffectSubwooferOutputLfe,
        ),
        _ => return None,
    };
    stored_only.then_some(reason)
}

/// The choices of a setting the receiver takes a set for now, each named by its token; empty for a
/// value that is only shown or was never told.
pub fn setup_choices(model: &DeviceModel, kind: SetupValueKind) -> Vec<Choice<String>> {
    let Some(current) = reported(&model.state, kind).and_then(SetupValue::single) else {
        return Vec::new();
    };
    let mut tokens = offered_tokens(model, kind);
    tokens.retain(|token| *token == current || refusal_now(&model.state, kind, token).is_none());
    if tokens.iter().all(|token| *token == current) {
        return Vec::new();
    }
    // Set at the receiver to a value the app does not offer: between its neighbours.
    if !tokens.contains(&current) {
        let volume = setup_volume(current);
        let place = tokens.iter().position(|token| setup_volume(token) > volume);
        tokens.insert(place.unwrap_or(tokens.len()), current);
    }
    choices(tokens, current, str::to_owned, |token| {
        Action::SetSetupValue {
            kind,
            value: token.to_owned(),
        }
    })
}

/// What this receiver takes for `kind`; the sources of Video Select are told by itself.
fn offered_tokens(model: &DeviceModel, kind: SetupValueKind) -> Vec<&str> {
    let receiver = model.capabilities.as_ref();
    if kind != SetupValueKind::VideoSelect {
        return settable_setup_tokens(kind, receiver).to_vec();
    }
    let inputs = reported(&model.state, SetupValueKind::VideoSelectInputs);
    let inputs = inputs.map(SetupValue::entries).unwrap_or_default();
    let shown = inputs.iter().filter(|input| input.value == ON);
    iter::once(OFF)
        .chain(shown.map(|input| input.name.as_str()))
        .filter(|token| is_settable_setup_value(kind, token, receiver))
        .collect()
}

/// The entries behind a value that only counts them, one per line; `None` for every other value.
pub fn list_text(model: &DeviceModel, language: Language, kind: SetupValueKind) -> Option<String> {
    let entries = reported(&model.state, kind)?.entries();
    let lines: Vec<String> = entries
        .iter()
        .map(|entry| {
            let name = trigger_name(model, language, &entry.name);
            format!("{name}: {}", token_text(language, kind, &entry.value))
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// One line of the list behind the trigger output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggerRow {
    pub name: String,
    pub is_on: bool,
    /// `None` for one only shown.
    pub entry: Option<TriggerEntry>,
}

/// What switches the trigger output, for a receiver that takes a set; empty for any other and
/// until the list was told.
pub fn trigger_rows(model: &DeviceModel, language: Language) -> Vec<TriggerRow> {
    if !takes_trigger_sets(model.capabilities.as_ref()) {
        return Vec::new();
    }
    let told = reported(&model.state, SetupValueKind::TriggerAssignments);
    let entries = told.map(SetupValue::entries).unwrap_or_default();
    let row = |told: &SetupEntry| {
        let name = trigger_name(model, language, &told.name);
        let state = switch(&told.value);
        TriggerRow {
            // An empty box alone would read as "off".
            name: match state {
                Some(_) => name,
                None => format!("{name}: {}", told.value),
            },
            is_on: state == Some(true),
            entry: state.and_then(|_| TriggerEntry::from_token(&told.name)),
        }
    };
    entries.iter().map(row).collect()
}

/// Whether the trigger output is on with `entry`; `None` while the receiver did not tell.
pub fn trigger_entry(state: &ReceiverState, entry: TriggerEntry) -> Option<bool> {
    let entries = reported(state, SetupValueKind::TriggerAssignments)?.entries();
    let told = entries.iter().find(|told| told.name == entry.token())?;
    switch(&told.value)
}

fn switch(value: &str) -> Option<bool> {
    match value {
        ON => Some(true),
        OFF => Some(false),
        _ => None,
    }
}

/// What a change of `kind` can cost, shown on hover.
pub fn warning(kind: SetupValueKind) -> Option<Text> {
    match kind {
        SetupValueKind::HdmiArc => Some(Text::ArcHint),
        SetupValueKind::TriggerOutput | SetupValueKind::TriggerAssignments => {
            Some(Text::TriggerHint)
        }
        _ => None,
    }
}

/// Whether the value of `kind` is only shown on this receiver now.
pub fn is_only_shown(model: &DeviceModel, kind: SetupValueKind) -> bool {
    match kind {
        SetupValueKind::TriggerAssignments => trigger_rows(model, Language::English).is_empty(),
        _ => setup_choices(model, kind).is_empty(),
    }
}

/// The value of entry `name` of a list of settings.
pub fn entry_text(
    state: &ReceiverState,
    language: Language,
    kind: SetupValueKind,
    name: &str,
) -> Option<String> {
    let entries = reported(state, kind)?.entries();
    let entry = entries.iter().find(|entry| entry.name == name)?;
    Some(token_text(language, kind, &entry.value))
}

/// Whether one of the `answered` queries tells `kind`: some kinds have a query per receiver
/// generation, and each receiver answers only its own.
pub fn is_answered(answered: &[QueryTarget], kind: SetupValueKind) -> bool {
    answered
        .iter()
        .any(|target| matches!(target, QueryTarget::SetupValues(query) if query.reads(kind)))
}

pub(crate) fn trigger_name(model: &DeviceModel, language: Language, token: &str) -> String {
    match token {
        TRIGGER_MAIN_ZONE => tr(language, Text::MainZone).to_owned(),
        TRIGGER_ZONE2 => tr(language, Text::Zone2).to_owned(),
        _ => numbered(
            language,
            token,
            TRIGGER_HDMI_OUTPUT_PREFIX,
            Text::HdmiMonitor,
        )
        .unwrap_or_else(|| model.source_name(token)),
    }
}

/// One value in words or with its unit; a token without a known meaning stays as received.
pub fn token_text(language: Language, kind: SetupValueKind, token: &str) -> String {
    known_word(kind, token)
        .map(|word| tr(language, word).to_owned())
        .or_else(|| amount_text(language, kind, token))
        .unwrap_or_else(|| token.to_owned())
}

fn known_word(kind: SetupValueKind, token: &str) -> Option<Text> {
    use SetupValueKind as Kind;
    let word = match (kind, token) {
        (Kind::AnalogVideoInputs, OFF) => Text::InputsNoConnector,
        (_, ON) => Text::On,
        (_, OFF) => Text::Off,
        (Kind::Zone2VolumeLevel, ZONE2_VOLUME_VARIABLE) => Text::VolumeVariable,
        (Kind::PowerOnVolume | Kind::Zone2PowerOnVolume | Kind::HdmiPassThroughSource, "LAS") => {
            Text::LastUsed
        }
        (Kind::PowerOnVolume | Kind::Zone2PowerOnVolume, "MUT") => Text::Mute,
        (Kind::MuteLevel | Kind::Zone2MuteLevel, "MUT") => Text::FullMute,
        (Kind::MuteLevel | Kind::Zone2MuteLevel, "040") => Text::MuteLevelMinus40,
        (Kind::MuteLevel | Kind::Zone2MuteLevel, "060") => Text::MuteLevelMinus20,
        (Kind::VolumeScale, "ABS") => Text::VolumeDisplayAbsolute,
        (Kind::VolumeScale, "REL") => Text::VolumeDisplayRelative,
        (Kind::EqualizerSpeakers, "ALL") => Text::AllSpeakers,
        (Kind::EqualizerSpeakers, "LRS") => Text::LeftRight,
        (Kind::EqualizerSpeakers, "EAC") => Text::EachSpeaker,
        (Kind::HdmiPowerOffControl, "ALL") => Text::PowerOffControlAll,
        (Kind::HdmiPowerOffControl, "VDO") => Text::ConnectorVideo,
        (Kind::HdmiPassThroughSource, "FRO") => Text::InputsHdmiFront,
        (Kind::RemoteSourceSelect, "POS") => Text::PowerOnAndSource,
        (Kind::OnScreenVolume, "BOT") => Text::OnScreenBottom,
        (Kind::OnScreenVolume, "TOP") => Text::OnScreenTop,
        (Kind::NowPlayingDisplay, "ALW") => Text::AlwaysOn,
        (Kind::NowPlayingDisplay, "30S") => Text::ThirtySeconds,
        (Kind::MenuLanguage, "DEU") => Text::MenuLanguageGerman,
        (Kind::MenuLanguage, "ENG") => Text::MenuLanguageEnglish,
        (Kind::SubwooferOutput, SUBWOOFER_OUTPUT_LFE) => Text::Lfe,
        (Kind::SubwooferOutput, "L+M") => Text::LfeAndMain,
        (Kind::SpeakerOutputs, "PRE") => Text::PreOutOnly,
        (Kind::SpeakerOutputs, "S+P") => Text::SpeakerAndPreOut,
        (Kind::AmplifierAssignment, "PRE") => Text::Preamplifier,
        (Kind::AmplifierAssignment, "NOR") => Text::AmplifierNormal,
        _ => return None,
    };
    Some(word)
}

fn amount_text(language: Language, kind: SetupValueKind, token: &str) -> Option<String> {
    if kind.is_volume() {
        return setup_volume(token).map(|volume| volume.to_string());
    }
    match kind {
        SetupValueKind::LfeLowPass | SetupValueKind::BassExtraction => {
            Some(measure(language, digits(token)?, 0, "Hz"))
        }
        SetupValueKind::DolbySpeakerDistance => {
            let metres = digits(token)? / CENTIMETRES_PER_METRE;
            Some(measure(language, metres, 2, "m"))
        }
        SetupValueKind::HdmiPassThroughSource => {
            numbered(language, token, HDMI_INPUT_PREFIX, Text::Hdmi)
        }
        SetupValueKind::AnalogVideoInputs => numbered(language, token, "VD", Text::ConnectorVideo)
            .or_else(|| numbered(language, token, "CO", Text::ConnectorComponent)),
        _ => None,
    }
}

/// `HD6` → "HDMI 6".
fn numbered(language: Language, token: &str, prefix: &str, noun: Text) -> Option<String> {
    let number = token.strip_prefix(prefix)?;
    digits(number)?;
    Some(format!("{} {number}", tr(language, noun)))
}

fn digits(token: &str) -> Option<f32> {
    token.parse::<u16>().ok().map(f32::from)
}

#[cfg(test)]
mod tests {
    use denon_core::{
        Capabilities, ConnectionState, SETTABLE_SETUP_VALUES, SetupEntry, SetupQuery, Snapshot,
        SourceInfo,
    };

    use super::*;
    use crate::model::action::{Refusal, to_command};

    fn model(state: ReceiverState) -> DeviceModel {
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn single(token: &str) -> SetupValue {
        SetupValue::Single(token.to_owned())
    }

    fn list(entries: &[(&str, &str)]) -> SetupValue {
        let entry = |(name, value): &(&str, &str)| SetupEntry {
            name: (*name).to_owned(),
            value: (*value).to_owned(),
        };
        SetupValue::List(entries.iter().map(entry).collect())
    }

    #[test]
    fn known_tokens_read_as_words_and_amounts() {
        use SetupValueKind as Kind;
        for (kind, token, german, english) in [
            (Kind::AllZoneStereo, "OFF", "Aus", "Off"),
            (Kind::HdmiArc, "ON", "Ein", "On"),
            (Kind::Zone2VolumeLevel, "VAR", "Variabel", "Variable"),
            (Kind::Zone2VolumeLevel, "040", "40", "40"),
            (Kind::VolumeLimit, "070", "70", "70"),
            (Kind::Zone2VolumeLimit, "080", "80", "80"),
            (Kind::PowerOnVolume, "47", "47", "47"),
            (Kind::PowerOnVolume, "LAS", "Zuletzt verwendet", "Last used"),
            (Kind::Zone2PowerOnVolume, "MUT", "Stumm", "Mute"),
            (Kind::MuteLevel, "MUT", "Ganz stumm", "Full mute"),
            (
                Kind::VolumeScale,
                "ABS",
                "Absolut (0–98)",
                "Absolute (0–98)",
            ),
            (Kind::VolumeScale, "REL", "Relativ (dB)", "Relative (dB)"),
            (Kind::EqualizerSpeakers, "LRS", "Links/Rechts", "Left/right"),
            (
                Kind::EqualizerSpeakers,
                "ALL",
                "Alle Lautsprecher",
                "All speakers",
            ),
            (Kind::EqualizerSpeakers, "EAC", "Einzeln", "Each speaker"),
            (Kind::HdmiPowerOffControl, "ALL", "Alle", "All"),
            (Kind::HdmiPowerOffControl, "VDO", "Video", "Video"),
            (
                Kind::HdmiPassThroughSource,
                "LAS",
                "Zuletzt verwendet",
                "Last used",
            ),
            (Kind::HdmiPassThroughSource, "HD6", "HDMI 6", "HDMI 6"),
            (
                Kind::HdmiPassThroughSource,
                "FRO",
                "HDMI vorn",
                "HDMI front",
            ),
            (
                Kind::RemoteSourceSelect,
                "POS",
                "Ein + Quellenwahl",
                "Power on + source",
            ),
            (Kind::OnScreenVolume, "BOT", "Unten", "Bottom"),
            (Kind::OnScreenVolume, "TOP", "Oben", "Top"),
            (Kind::NowPlayingDisplay, "ALW", "Immer ein", "Always on"),
            (Kind::NowPlayingDisplay, "30S", "30 s", "30 s"),
            (Kind::MuteLevel, "040", "-40 dB", "-40 dB"),
            (Kind::Zone2MuteLevel, "060", "-20 dB", "-20 dB"),
            (Kind::MenuLanguage, "DEU", "Deutsch", "German"),
            (Kind::MenuLanguage, "ENG", "Englisch", "English"),
            (Kind::LfeLowPass, "080", "80 Hz", "80 Hz"),
            (Kind::BassExtraction, "120", "120 Hz", "120 Hz"),
            (Kind::SubwooferOutput, "LFE", "LFE", "LFE"),
            (Kind::SubwooferOutput, "L+M", "LFE + Main", "LFE + Main"),
            (Kind::SpeakerOutputs, "PRE", "Nur Pre-Out", "Pre-out only"),
            (
                Kind::SpeakerOutputs,
                "S+P",
                "Lautsprecher + Pre-Out",
                "Speaker + pre-out",
            ),
            (
                Kind::AmplifierAssignment,
                "PRE",
                "Vorverstärker",
                "Preamplifier",
            ),
            (Kind::AmplifierAssignment, "NOR", "Normal", "Normal"),
            (Kind::DolbySpeakerDistance, "0180", "1,80 m", "1.80 m"),
            (Kind::AnalogVideoInputs, "OFF", "Keiner", "None"),
            (Kind::AnalogVideoInputs, "VD2", "Video 2", "Video 2"),
            (
                Kind::AnalogVideoInputs,
                "CO1",
                "Komponente 1",
                "Component 1",
            ),
        ] {
            assert_eq!(
                token_text(Language::German, kind, token),
                german,
                "{kind:?}"
            );
            assert_eq!(
                token_text(Language::English, kind, token),
                english,
                "{kind:?}"
            );
        }
    }

    /// Neither dropped nor guessed; a word of another setting means nothing here.
    #[test]
    fn a_token_without_a_known_meaning_is_shown_as_received() {
        for kind in SetupValueKind::ALL {
            for token in ["XYZ", "HDX", "VD", "12A"] {
                assert_eq!(token_text(Language::German, kind, token), token, "{kind:?}");
            }
        }
        for (kind, token) in [
            (SetupValueKind::MuteLevel, "020"),
            (SetupValueKind::VolumeLimit, "99"),
            (SetupValueKind::VolumeLimit, "MUT"),
            (SetupValueKind::HdmiPassThroughSource, "VD1"),
            (SetupValueKind::MenuLanguage, "FRA"),
            (SetupValueKind::TelevisionFormat, "PAL"),
            (SetupValueKind::TimeZone, "Europe/Example"),
        ] {
            assert_eq!(
                token_text(Language::English, kind, token),
                token,
                "{kind:?}"
            );
        }
    }

    fn receiver(name: &str, kind: SetupValueKind, value: SetupValue) -> DeviceModel {
        let mut state = ReceiverState::default();
        state.main.power = Some(true);
        let control_on = (SetupValueKind::HdmiControl, single("ON"));
        state.setup_values.extend([control_on, (kind, value)]);
        let mut model = model(state);
        model.capabilities = Some(Capabilities {
            model: name.to_owned(),
            mac: None,
            zones: 2,
            has_dirac: true,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        });
        model
    }

    fn offered(model: &DeviceModel, kind: SetupValueKind) -> Vec<String> {
        let choices = setup_choices(model, kind);
        choices.into_iter().map(|choice| choice.text).collect()
    }

    #[test]
    fn a_settable_value_offers_what_the_receiver_takes() {
        for kind in SetupValueKind::ALL {
            let tokens = SETTABLE_SETUP_VALUES
                .iter()
                .find(|(settable, _)| *settable == kind)
                .map_or(&[][..], |(_, tokens)| tokens);
            let current = tokens.first().copied().unwrap_or("ON");
            let model = receiver("AVC-TEST", kind, single(current));
            assert_eq!(offered(&model, kind), tokens, "{kind:?}");
            for choice in setup_choices(&model, kind) {
                let value = choice.text.clone();
                assert_eq!(choice.current, choice.text == current, "{kind:?}");
                assert_eq!(choice.action, Action::SetSetupValue { kind, value });
            }
        }
    }

    /// The X3600H tells its limit with three digits, which was never tried as a set.
    #[test]
    fn the_main_volume_limit_is_offered_only_where_it_has_two_digits() {
        let kind = SetupValueKind::VolumeLimit;
        for (name, told, is_offered) in [
            ("AVC-TEST", "70", true),
            ("AVC-TEST", "OFF", true),
            ("AVC-TEST", "070", false),
            ("AVC-TEST", "XYZ", false),
            ("AVR-X3600H", "70", false),
        ] {
            let model = receiver(name, kind, single(told));
            let choices = offered(&model, kind);
            assert_eq!(!choices.is_empty(), is_offered, "{name} {told}");
            let set = Action::SetSetupValue {
                kind,
                value: "80".to_owned(),
            };
            let command = to_command(&set, &model, false);
            assert_eq!(command.is_ok(), is_offered, "{name} {told}");
        }
    }

    /// Its own page greys the source while neither switch is on.
    #[test]
    fn the_pass_through_source_is_offered_only_while_something_uses_it() {
        use SetupValueKind as Kind;
        let kind = Kind::HdmiPassThroughSource;
        for (control, pass_through, is_offered) in [
            ("OFF", "OFF", false),
            ("OFF", "ON", true),
            ("ON", "OFF", true),
        ] {
            let mut model = receiver("AVC-X3800H", kind, single("LAS"));
            model.state.setup_values.extend([
                (Kind::HdmiControl, single(control)),
                (Kind::HdmiPassThrough, single(pass_through)),
            ]);
            let choices = setup_choices(&model, kind);
            assert_eq!(!choices.is_empty(), is_offered, "{control} {pass_through}");
        }
    }

    #[test]
    fn the_hdmi_settings_are_offered_only_while_hdmi_control_is_on() {
        use SetupValueKind as Kind;
        for (kind, token) in [
            (Kind::TvAudioSwitching, "OFF"),
            (Kind::HdmiPowerOffControl, "VDO"),
            (Kind::HdmiPowerSaving, "ON"),
        ] {
            for (control, is_offered) in [
                (Some("ON"), true),
                (Some("OFF"), false),
                (Some("XYZ"), false),
                (None, false),
            ] {
                let mut model = receiver("AVC-TEST", kind, single(token));
                let told = &mut model.state.setup_values;
                told.remove(&Kind::HdmiControl);
                told.extend(control.map(|control| (Kind::HdmiControl, single(control))));
                let choices = setup_choices(&model, kind);
                assert_eq!(!choices.is_empty(), is_offered, "{kind:?} {control:?}");
                let set = Action::SetSetupValue {
                    kind,
                    value: "OFF".to_owned(),
                };
                let refused = Err(Refusal::NotNow(Text::ReasonHdmiControlOff));
                let command = to_command(&set, &model, false).map(|_| ());
                let expected = if is_offered { Ok(()) } else { refused };
                assert_eq!(command, expected, "{kind:?} {control:?}");
            }
        }
    }

    /// The receiver still tells both while the volume is fixed; its menu then offers neither.
    #[test]
    fn zone_2s_limit_and_power_on_volume_are_offered_only_while_its_volume_can_vary() {
        use SetupValueKind as Kind;
        let reason = Text::ReasonZone2VolumeFixed;
        for (kind, token, other) in [
            (Kind::Zone2VolumeLimit, "070", "080"),
            (Kind::Zone2PowerOnVolume, "LAS", "40"),
        ] {
            for (level, is_fixed) in [
                (Some("VAR"), false),
                (Some("40"), true),
                (Some("040"), true),
                (None, false),
            ] {
                let mut model = receiver("AVC-TEST", kind, single(token));
                let level = level.map(|level| (Kind::Zone2VolumeLevel, single(level)));
                model.state.setup_values.extend(level.clone());
                let is_offered = !setup_choices(&model, kind).is_empty();
                assert_eq!(is_offered, !is_fixed, "{kind:?} {level:?}");
                let no_effect = no_effect_reason(&model.state, kind);
                assert_eq!(no_effect, is_fixed.then_some(reason), "{kind:?} {level:?}");
                let set = Action::SetSetupValue {
                    kind,
                    value: other.to_owned(),
                };
                let command = to_command(&set, &model, false).map(|_| ());
                let refused = Err(Refusal::NotNow(reason));
                let expected = if is_fixed { refused } else { Ok(()) };
                assert_eq!(command, expected, "{kind:?} {level:?}");
            }
        }
    }

    /// Zone 2 would play the source of a main zone that is off.
    #[test]
    fn all_zone_stereo_starts_only_with_the_main_zone_on_and_stops_always() {
        let kind = SetupValueKind::AllZoneStereo;
        for (power, told, expected) in [
            (Some(true), "OFF", vec!["ON", "OFF"]),
            (Some(true), "ON", vec!["ON", "OFF"]),
            (Some(false), "OFF", vec![]),
            (None, "OFF", vec![]),
            (Some(false), "ON", vec!["ON", "OFF"]),
        ] {
            let mut model = receiver("AVC-TEST", kind, single(told));
            model.state.main.power = power;
            assert_eq!(offered(&model, kind), expected, "{power:?} {told}");
            let set = |value: &str| Action::SetSetupValue {
                kind,
                value: value.to_owned(),
            };
            assert!(to_command(&set("OFF"), &model, false).is_ok());
            let start = to_command(&set("ON"), &model, false);
            assert_eq!(start.is_ok(), power == Some(true), "{power:?}");
        }
    }

    /// Set at the receiver, it stays visible as the selected one, between its neighbours.
    #[test]
    fn a_value_that_is_not_offered_is_a_choice_while_it_is_current() {
        use SetupValueKind as Kind;
        for (kind, current, before, after) in [
            (Kind::Zone2VolumeLevel, "47", Some("45"), Some("50")),
            (Kind::PowerOnVolume, "75", Some("60"), None),
            (Kind::Zone2VolumeLevel, "05", Some("VAR"), Some("10")),
            (Kind::Zone2VolumeLimit, "OFF", None, Some("070")),
            (Kind::OnScreenVolume, "XYZ", Some("OFF"), None),
        ] {
            let model = receiver("AVC-TEST", kind, single(current));
            let choices = setup_choices(&model, kind);
            let place = choices.iter().position(|choice| choice.current);
            let place = place.expect("the current value");
            let at = |index: Option<usize>| Some(choices.get(index?)?.text.as_str());
            assert_eq!(at(Some(place)), Some(current), "{kind:?}");
            assert_eq!(at(place.checked_sub(1)), before, "{kind:?} {current}");
            assert_eq!(at(Some(place + 1)), after, "{kind:?} {current}");
        }
    }

    #[test]
    fn a_value_never_told_or_never_tried_on_this_receiver_offers_nothing() {
        let lip_sync = SetupValueKind::AutoLipSync;
        let mut older = receiver("AVR-X3600H", lip_sync, single("ON"));
        assert_eq!(offered(&older, lip_sync), [""; 0]);
        older.capabilities = None;
        assert_eq!(offered(&older, lip_sync), [""; 0]);
        let newer = receiver("AVC-X3800H", lip_sync, single("ON"));
        assert_eq!(offered(&newer, lip_sync), ["ON", "OFF"]);
        assert_eq!(offered(&newer, SetupValueKind::ScreenSaver), [""; 0]);
    }

    /// `SVOFF` and the stored source are two lines, in any order: a stored source alone says
    /// nothing about the state.
    #[test]
    fn video_select_shows_its_source_only_while_it_is_on() {
        let blu_ray = SourceInfo {
            name: Some("Player".to_owned()),
            ..SourceInfo::default()
        };
        for (state, source, shown) in [
            (None, Some("BD"), None),
            (Some("OFF"), None, Some("Off")),
            (Some("OFF"), Some("BD"), Some("Off")),
            (Some("ON"), None, Some("On")),
            (Some("BD"), Some("BD"), Some("Player")),
            (Some("DVD"), Some("DVD"), Some("DVD")),
        ] {
            let mut receiver = ReceiverState::default();
            receiver.sources.insert("BD".to_owned(), blu_ray.clone());
            for (kind, token) in [
                (SetupValueKind::VideoSelect, state),
                (SetupValueKind::VideoSelectSource, source),
            ] {
                receiver
                    .setup_values
                    .extend(token.map(|token| (kind, single(token))));
            }
            let kind = SetupValueKind::VideoSelect;
            let text = value_text(&model(receiver), Language::English, kind);
            assert_eq!(text.as_deref(), shown, "{state:?} {source:?}");
        }
    }

    const VIDEO_INPUTS: [(&str, &str); 4] = [
        ("SAT/CBL", "ON"),
        ("BD", "ON"),
        ("TV", "OFF"),
        ("XYZ", "ON"),
    ];

    fn with_video_select(name: &str, shown: &str, offer: Option<&str>) -> DeviceModel {
        let mut model = receiver(name, SetupValueKind::VideoSelect, single(shown));
        let inputs = (SetupValueKind::VideoSelectInputs, list(&VIDEO_INPUTS));
        model.state.setup_values.extend([inputs]);
        let offer = offer.map(|offer| (SetupValueKind::VideoSelectOffer, single(offer)));
        model.state.setup_values.extend(offer);
        model
    }

    /// The receiver tells which sources it can show and whether it does with the one playing.
    #[test]
    fn video_select_offers_the_sources_the_receiver_names_while_it_takes_one() {
        let kind = SetupValueKind::VideoSelect;
        for (name, shown, offer, expected) in [
            (
                "AVC-X3800H",
                "OFF",
                Some("ON"),
                vec!["OFF", "SAT/CBL", "BD"],
            ),
            ("AVC-X3800H", "BD", Some("ON"), vec!["OFF", "SAT/CBL", "BD"]),
            (
                "AVC-X3800H",
                "TV",
                Some("ON"),
                vec!["OFF", "SAT/CBL", "BD", "TV"],
            ),
            ("AVC-X3800H", "OFF", Some("OFF"), vec![]),
            ("AVC-X3800H", "OFF", None, vec![]),
            ("AVR-X3600H", "OFF", Some("ON"), vec![]),
        ] {
            let model = with_video_select(name, shown, offer);
            assert_eq!(offered(&model, kind), expected, "{name} {shown} {offer:?}");
        }
    }

    /// An undo asks the same: a set the receiver ignores would only fail.
    #[test]
    fn video_select_is_refused_with_a_source_that_does_not_offer_it() {
        let kind = SetupValueKind::VideoSelect;
        for value in ["OFF", "BD"] {
            for (offer, reason) in [
                ("ON", None),
                ("OFF", Some(Text::ReasonVideoSelectNotOffered)),
            ] {
                let model = with_video_select("AVC-X3800H", "SAT/CBL", Some(offer));
                assert_eq!(refusal_now(&model.state, kind, value), reason, "{value}");
            }
        }
    }

    #[test]
    fn the_trigger_counts_what_switches_it_and_lists_it_by_name() {
        let kind = SetupValueKind::TriggerAssignments;
        let mut state = ReceiverState::default();
        let player = SourceInfo {
            name: Some("Player".to_owned()),
            ..SourceInfo::default()
        };
        state.sources.insert("BD".to_owned(), player);
        let entries = [
            ("ZMA", "ON"),
            ("Z2S", "ON"),
            ("MO2", "OFF"),
            ("BD", "ON"),
            ("NEW", "ABC"),
        ];
        state.setup_values.insert(kind, list(&entries));
        let model = model(state);
        let text = |language| value_text(&model, language, kind);
        assert_eq!(text(Language::German).as_deref(), Some("3 von 5 an"));
        assert_eq!(text(Language::English).as_deref(), Some("3 of 5 on"));
        assert_eq!(
            list_text(&model, Language::German, kind).as_deref(),
            Some("Hauptzone: Ein\nZone 2: Ein\nHDMI-Ausgang 2: Aus\nPlayer: Ein\nNEW: ABC")
        );
        assert_eq!(
            list_text(&model, Language::German, SetupValueKind::TimeZone),
            None
        );
    }

    #[test]
    fn a_trigger_entry_without_a_known_name_or_value_is_only_shown() {
        let entries = [("ZMA", "ON"), ("CD", "OFF"), ("NEW", "ON"), ("BD", "ABC")];
        let kind = SetupValueKind::TriggerAssignments;
        let other = receiver("AVR-X3600H", kind, list(&entries));
        assert!(is_only_shown(&other, kind));
        let model = receiver("AVC-X3800H", kind, list(&entries));
        assert!(!is_only_shown(&model, kind));
        let rows = trigger_rows(&model, Language::English);
        let shown: Vec<_> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.is_on, row.entry.is_some()))
            .collect();
        let expected = [
            ("Main zone", true, true),
            ("CD", false, true),
            ("NEW", true, false),
            ("BD: ABC", false, false),
        ];
        assert_eq!(shown, expected);
    }

    /// The receiver's own web pages grey these settings out in the same states.
    #[test]
    fn a_setting_the_receiver_does_not_apply_names_the_reason() {
        use SetupValueKind as Kind;
        let control = [
            Kind::TvAudioSwitching,
            Kind::HdmiPowerOffControl,
            Kind::HdmiPowerSaving,
        ];
        let either = [Kind::HdmiPassThroughSource, Kind::RemoteSourceSelect];
        let control_off = Some(Text::NoEffectHdmiControlOff);
        let both_off = Some(Text::NoEffectHdmiControlAndPassThroughOff);
        for (hdmi_control, pass_through, for_control, for_either) in [
            (Some("OFF"), Some("OFF"), control_off, both_off),
            (Some("OFF"), Some("ON"), control_off, None),
            (Some("OFF"), None, control_off, None),
            (Some("ON"), Some("OFF"), None, None),
            (None, Some("OFF"), None, None),
            (Some("XYZ"), Some("OFF"), None, None),
        ] {
            let mut state = ReceiverState::default();
            for (kind, token) in [
                (Kind::HdmiControl, hdmi_control),
                (Kind::HdmiPassThrough, pass_through),
            ] {
                state
                    .setup_values
                    .extend(token.map(|token| (kind, single(token))));
            }
            for kind in Kind::ALL {
                let expected = match kind {
                    _ if control.contains(&kind) => for_control,
                    _ if either.contains(&kind) => for_either,
                    _ => None,
                };
                let reason = no_effect_reason(&state, kind);
                assert_eq!(
                    reason, expected,
                    "{kind:?} {hdmi_control:?} {pass_through:?}"
                );
            }
        }
        for (output, expected) in [
            (None, None),
            (Some("LFE"), Some(Text::NoEffectSubwooferOutputLfe)),
            (Some("L+M"), None),
        ] {
            let mut state = ReceiverState::default();
            let told = output.map(|token| (Kind::SubwooferOutput, single(token)));
            state.setup_values.extend(told);
            let reason = no_effect_reason(&state, Kind::BassExtraction);
            assert_eq!(reason, expected, "{output:?}");
        }
    }

    #[test]
    fn a_value_never_told_is_not_shown() {
        let mut state = ReceiverState::default();
        state
            .setup_values
            .insert(SetupValueKind::TriggerAssignments, list(&[]));
        let model = model(state);
        for kind in SetupValueKind::ALL {
            assert_eq!(
                value_text(&model, Language::English, kind),
                None,
                "{kind:?}"
            );
        }
    }

    #[test]
    fn either_spelling_of_a_query_answers_its_kind() {
        for query in [
            SetupQuery::SubwooferOutput,
            SetupQuery::SubwooferOutputX3600h,
        ] {
            let answered = [QueryTarget::SetupValues(query)];
            assert!(is_answered(&answered, SetupValueKind::SubwooferOutput));
            assert!(!is_answered(&answered, SetupValueKind::LfeLowPass));
        }
        assert!(!is_answered(&[], SetupValueKind::SubwooferOutput));
    }
}
