//! Whether a sound detail applies in the current mode, from AppCommand0300's `control` flag.
//! Telnet reports a value even when the function does not apply (read probe 2026-10-24: Multi
//! Ch In with Dirac on answered `PSDEH OFF` while 0300 gave `control="0"`).

use std::collections::BTreeMap;

use crate::appcommand::{MAXIMUM_APP_COMMANDS_PER_REQUEST, app_command_0300_commands_request};
use crate::change::{KnownSoundMode, SoundMode};
use crate::sound_detail::SoundDetailKind;
use crate::xml_tree::XmlElement;

const COMMAND_ELEMENT: &str = "cmd";
const NAME_ELEMENT: &str = "name";
const LIST_ELEMENT: &str = "list";
const PARAMETER_NAME: &str = "name";
const CONTROL: &str = "control";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Availability {
    /// `control="2"`.
    Available,
    /// `control="1"`: the vendor app shows it but does not offer it for change (inferred).
    NotAdjustable,
    /// `control="0"`, which comes with an empty value.
    NotAvailable,
}

impl Availability {
    fn from_control(control: &str) -> Option<Self> {
        match control {
            "2" => Some(Self::Available),
            "1" => Some(Self::NotAdjustable),
            "0" => Some(Self::NotAvailable),
            _ => None,
        }
    }
}

/// AppCommand0300 command and parameter per kind, as the vendor app (AVR Remote 3.13) queries
/// them. The pairing with the Telnet families is inferred from the names. Headphone EQ, Speaker
/// Virtualizer and Auro-Matic mode have no parameter there and stay unknown; Center Spread follows
/// the sound mode instead (`center_spread_availability`).
pub const SOUND_DETAIL_AVAILABILITY: &[(&str, &str, SoundDetailKind)] = &[
    (
        "GetDialogEnhancer",
        "mode",
        SoundDetailKind::DialogueEnhancer,
    ),
    ("GetAudioDelay", "audiodelay", SoundDetailKind::AudioDelay),
    ("GetRestorerMode", "mode", SoundDetailKind::Restorer),
    ("GetBassSync", "basssync", SoundDetailKind::BassSync),
    ("GetEQSetting", "eqenable", SoundDetailKind::GraphicEq),
    ("GetAudyssey", "audysseylfc", SoundDetailKind::AudysseyLfc),
    (
        "GetAudyssey",
        "containamount",
        SoundDetailKind::ContainmentAmount,
    ),
    (
        "GetSurroundParameter",
        "dyncomp",
        SoundDetailKind::DynamicCompression,
    ),
    (
        "GetSurroundParameter",
        "loudness",
        SoundDetailKind::LoudnessManagement,
    ),
    (
        "GetSurroundParameter",
        "cinemaeq",
        SoundDetailKind::CinemaEq,
    ),
    ("GetSurroundParameter", "dtsneux", SoundDetailKind::NeuralX),
    (
        "GetSurroundParameter",
        "dialogcontrol",
        SoundDetailKind::DialogControl,
    ),
    ("GetSurroundParameter", "imax", SoundDetailKind::Imax),
    (
        "GetSurroundParameter",
        "imaxaud",
        SoundDetailKind::ImaxAudio,
    ),
    (
        "GetSurroundParameter",
        "imaxhpf",
        SoundDetailKind::ImaxHighPass,
    ),
    (
        "GetSurroundParameter",
        "imaxlpf",
        SoundDetailKind::ImaxLowPass,
    ),
    (
        "GetSurroundParameter",
        "imaxswo",
        SoundDetailKind::ImaxSubwooferOutput,
    ),
    (
        "GetSurroundParameter",
        "effectlev",
        SoundDetailKind::EffectLevel,
    ),
    (
        "GetSurroundParameter",
        "delaytime",
        SoundDetailKind::DelayTime,
    ),
    (
        "GetSurroundParameter",
        "auro3dpre",
        SoundDetailKind::AuroMaticPreset,
    ),
    (
        "GetSurroundParameter",
        "auro3dstr",
        SoundDetailKind::AuroMaticStrength,
    ),
];

/// The manual allows Center Spread only in the Dolby Surround mode, and the write probe of
/// 2026-10-27 saw it echoed there although `cspread` came with `control="0"`. `None` while the
/// sound mode is unknown.
pub(crate) fn center_spread_availability(sound_mode: Option<&SoundMode>) -> Option<Availability> {
    let dolby_surround = SoundMode::Known(KnownSoundMode::DolbyAudioDolbySurround);
    let mode = sound_mode?;
    if *mode == dolby_surround {
        return Some(Availability::Available);
    }
    Some(Availability::NotAvailable)
}

/// Every command of the table once, its parameters in table order, split into bodies of at most
/// `MAXIMUM_APP_COMMANDS_PER_REQUEST` commands.
pub fn sound_detail_availability_requests() -> Vec<String> {
    let mut commands: Vec<(&str, Vec<&str>)> = Vec::new();
    for (command, parameter, _) in SOUND_DETAIL_AVAILABILITY {
        match commands.iter_mut().find(|(name, _)| name == command) {
            Some((_, parameters)) => parameters.push(parameter),
            None => commands.push((command, vec![parameter])),
        }
    }
    let borrowed: Vec<(&str, &[&str])> = commands
        .iter()
        .map(|(name, parameters)| (*name, parameters.as_slice()))
        .collect();
    borrowed
        .chunks(MAXIMUM_APP_COMMANDS_PER_REQUEST)
        .map(app_command_0300_commands_request)
        .collect()
}

/// The children of `<rx>` (see `parse_app_command_response`). Unknown commands, parameters and
/// `control` values are left out.
pub fn parse_sound_detail_availability(
    commands: &[XmlElement],
) -> BTreeMap<SoundDetailKind, Availability> {
    let mut availability = BTreeMap::new();
    for command in commands
        .iter()
        .filter(|element| element.name == COMMAND_ELEMENT)
    {
        let Some(name) = command.child_text(NAME_ELEMENT) else {
            continue;
        };
        let Some(list) = command.child(LIST_ELEMENT) else {
            continue;
        };
        for parameter in &list.children {
            if let Some((kind, state)) = parameter_availability(name.trim(), parameter) {
                availability.insert(kind, state);
            }
        }
    }
    availability
}

fn parameter_availability(
    command: &str,
    parameter: &XmlElement,
) -> Option<(SoundDetailKind, Availability)> {
    let name = parameter.attributes.get(PARAMETER_NAME)?;
    let kind = SOUND_DETAIL_AVAILABILITY
        .iter()
        .find(|(listed_command, listed_parameter, _)| {
            *listed_command == command && listed_parameter == name
        })
        .map(|(_, _, kind)| *kind)?;
    let state = Availability::from_control(parameter.attributes.get(CONTROL)?)?;
    Some((kind, state))
}
