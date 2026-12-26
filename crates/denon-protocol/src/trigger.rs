//! What switches the trigger output on: zones, HDMI outputs and sources.

use crate::capabilities::Capabilities;
use crate::change::{KnownSource, Source};
use crate::hdmi_info::HdmiOutput;
use crate::setup_value::{SetupLine, SetupValueKind, takes_tried_sets};

const MAIN_ZONE: &str = "ZMA";
const ZONE2: &str = "Z2S";
const HDMI_OUTPUT_1: &str = "MO1";
const HDMI_OUTPUT_2: &str = "MO2";
const ON: &str = "ON";
const OFF: &str = "OFF";
/// Sources the receiver's list does not have.
const SOURCES_WITHOUT_AN_ENTRY: [KnownSource; 2] =
    [KnownSource::Bluetooth, KnownSource::FollowMainZone];

/// One entry of `SetupValueKind::TriggerAssignments`. Set on the X3800H for a source that was not
/// playing (2026-12-26): the whole list came back with only that entry changed, and the output kept
/// its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TriggerEntry {
    MainZone,
    Zone2,
    HdmiOutput(HdmiOutput),
    Source(KnownSource),
}

impl TriggerEntry {
    pub fn token(self) -> &'static str {
        match self {
            Self::MainZone => MAIN_ZONE,
            Self::Zone2 => ZONE2,
            Self::HdmiOutput(HdmiOutput::One) => HDMI_OUTPUT_1,
            Self::HdmiOutput(HdmiOutput::Two) => HDMI_OUTPUT_2,
            Self::Source(source) => source.token(),
        }
    }

    /// `None` for an entry only shown, such as a source other models have.
    pub fn from_token(token: &str) -> Option<Self> {
        let entry = match token {
            MAIN_ZONE => Self::MainZone,
            ZONE2 => Self::Zone2,
            HDMI_OUTPUT_1 => Self::HdmiOutput(HdmiOutput::One),
            HDMI_OUTPUT_2 => Self::HdmiOutput(HdmiOutput::Two),
            _ => match Source::from_token(token) {
                Source::Known(source) => Self::Source(source),
                Source::Unknown(_) => return None,
            },
        };
        entry.is_settable().then_some(entry)
    }

    pub(crate) fn is_settable(self) -> bool {
        !matches!(self, Self::Source(source) if SOURCES_WITHOUT_AN_ENTRY.contains(&source))
    }

    /// The line that sets this entry, as the receiver reports it.
    pub(crate) fn setup_line(self, is_on: bool) -> SetupLine {
        SetupLine {
            kind: SetupValueKind::TriggerAssignments,
            entry: Some(self.token().to_owned()),
            value: if is_on { ON } else { OFF }.to_owned(),
        }
    }
}

/// Whether this is the model on which an entry was set.
pub fn takes_trigger_sets(capabilities: Option<&Capabilities>) -> bool {
    takes_tried_sets(capabilities)
}
