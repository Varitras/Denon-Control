//! Audyssey: the Web Control audio page (`audio`, type 9) that tells whether it is calibrated, and
//! the values that take a set. Telnet has no such flag: the Audyssey queries answer as usual and
//! their set commands are silently ignored while Audyssey is not calibrated.

use crate::change::{
    DynamicVolumeLevel, KnownDynamicVolumeLevel, KnownMultEqMode, MultEqMode, StateChange,
};
use crate::error::ProtocolError;
use crate::telnet::switch_token;
use crate::xml_tree::parse_xml_tree;

const SETUP_ELEMENT: &str = "Setup";
/// Compared on an X3600H with a calibrated, active Audyssey (`1`) and an X3800H without one
/// (`2`), 2026-10-23.
const CALIBRATED: &str = "1";
const NOT_CALIBRATED: &str = "2";
pub(crate) const DYNAMIC_EQ_PREFIX: &str = "PSDYNEQ ";
pub(crate) const DYNAMIC_VOLUME_PREFIX: &str = "PSDYNVOL ";
pub(crate) const MULT_EQ_PREFIX: &str = "PSMULTEQ:";
pub(crate) const REFERENCE_LEVEL_PREFIX: &str = "PSREFLEV ";

pub fn parse_audyssey_setup(audio_xml: &str) -> Result<bool, ProtocolError> {
    let root = parse_xml_tree(audio_xml)?;
    match root.child_text(SETUP_ELEMENT).map(str::trim) {
        Some(CALIBRATED) => Ok(true),
        Some(NOT_CALIBRATED) => Ok(false),
        _ => Err(ProtocolError::Malformed {
            reason: "Audyssey setup state missing or unknown".to_owned(),
        }),
    }
}

/// `PSREFLEV`: how far below the film reference the source was mixed.
pub const REFERENCE_LEVEL_DECIBELS: [u8; 4] = [0, 5, 10, 15];
/// The protocol sheet and the X3600H (2027-01-01) take these; `MANUAL` is only read.
pub const SETTABLE_MULT_EQ_MODES: [KnownMultEqMode; 4] = [
    KnownMultEqMode::Audyssey,
    KnownMultEqMode::BypassLeftRight,
    KnownMultEqMode::Flat,
    KnownMultEqMode::Off,
];

/// The values of Audyssey that take a set, each in the form the receiver tells it. All were echoed
/// by a calibrated X3600H within 0.13 s (2027-01-01).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudysseySetting {
    /// Switched on while MultEQ is off, it switches MultEQ on first.
    DynamicEq(bool),
    DynamicVolume(KnownDynamicVolumeLevel),
    /// Only `SETTABLE_MULT_EQ_MODES`.
    MultEq(KnownMultEqMode),
    /// Only `REFERENCE_LEVEL_DECIBELS`; silently ignored while Dynamic EQ is off.
    ReferenceLevel(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudysseySettingKind {
    DynamicEq,
    DynamicVolume,
    MultEq,
    ReferenceLevel,
}

impl AudysseySetting {
    pub fn kind(&self) -> AudysseySettingKind {
        match self {
            Self::DynamicEq(_) => AudysseySettingKind::DynamicEq,
            Self::DynamicVolume(_) => AudysseySettingKind::DynamicVolume,
            Self::MultEq(_) => AudysseySettingKind::MultEq,
            Self::ReferenceLevel(_) => AudysseySettingKind::ReferenceLevel,
        }
    }

    pub(crate) fn is_in_set_range(&self) -> bool {
        match self {
            Self::DynamicEq(_) | Self::DynamicVolume(_) => true,
            Self::MultEq(mode) => SETTABLE_MULT_EQ_MODES.contains(mode),
            Self::ReferenceLevel(decibels) => REFERENCE_LEVEL_DECIBELS.contains(decibels),
        }
    }

    pub(crate) fn to_telnet(self) -> String {
        match self {
            Self::DynamicEq(on) => format!("{DYNAMIC_EQ_PREFIX}{}", switch_token(on)),
            Self::DynamicVolume(level) => format!("{DYNAMIC_VOLUME_PREFIX}{}", level.token()),
            Self::MultEq(mode) => format!("{MULT_EQ_PREFIX}{}", mode.token()),
            Self::ReferenceLevel(decibels) => format!("{REFERENCE_LEVEL_PREFIX}{decibels}"),
        }
    }

    /// The change the receiver reports for this set.
    pub(crate) fn state_change(self) -> StateChange {
        match self {
            Self::DynamicEq(on) => StateChange::DynamicEq(on),
            Self::DynamicVolume(level) => {
                StateChange::DynamicVolume(DynamicVolumeLevel::Known(level))
            }
            Self::MultEq(mode) => StateChange::MultEq(MultEqMode::Known(mode)),
            Self::ReferenceLevel(decibels) => StateChange::ReferenceLevel(decibels),
        }
    }
}
