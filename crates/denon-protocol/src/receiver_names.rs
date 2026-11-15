//! Zone and quick select names the user can set on the receiver. Only AppCommand reports them;
//! the protocol sheet has no Telnet query for them.

use std::collections::BTreeMap;

use crate::appcommand::app_command_request;
use crate::change::Zone;
use crate::xml_tree::XmlElement;

const ZONE_NAME_COMMAND: &str = "GetZoneName";
const QUICK_SELECT_NAME_COMMAND: &str = "GetQuickSelectName";
const MAIN_ZONE_ELEMENT: &str = "zone1";
const ZONE2_ELEMENT: &str = "zone2";
const QUICK_SELECT_NAME_PREFIX: &str = "Name";
const QUICK_SELECT_SOURCE_PREFIX: &str = "Source";
/// The names the X3800H answered before anything was renamed (2026-10-24).
const FACTORY_MAIN_ZONE: &str = "MAIN ZONE";
const FACTORY_ZONE2: &str = "ZONE2";
const FACTORY_QUICK_SELECT_PREFIX: &str = "Quick Select ";

/// A quick select slot's name and the source it switches to, as the receiver shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSelectName {
    pub name: String,
    pub source: Option<String>,
}

/// `None` and missing slots while unknown: not read yet or not in the answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceiverNames {
    pub main_zone: Option<String>,
    pub zone2: Option<String>,
    pub quick_selects: BTreeMap<u8, QuickSelectName>,
}

impl ReceiverNames {
    pub fn zone(&self, zone: Zone) -> Option<&str> {
        match zone {
            Zone::Main => self.main_zone.as_deref(),
            Zone::Zone2 => self.zone2.as_deref(),
        }
    }

    /// The zone's name when the user set one; a factory name says nothing the app's own label
    /// does not say better, in either language.
    pub fn custom_zone(&self, zone: Zone) -> Option<&str> {
        let factory = match zone {
            Zone::Main => FACTORY_MAIN_ZONE,
            Zone::Zone2 => FACTORY_ZONE2,
        };
        self.zone(zone).filter(|name| *name != factory)
    }

    /// The slot's name when the user set one.
    pub fn custom_quick_select(&self, slot: u8) -> Option<&str> {
        let name = self.quick_selects.get(&slot)?.name.as_str();
        let factory = format!("{FACTORY_QUICK_SELECT_PREFIX}{slot}");
        (name != factory).then_some(name)
    }
}

pub fn receiver_names_request() -> String {
    app_command_request(&[ZONE_NAME_COMMAND, QUICK_SELECT_NAME_COMMAND])
}

/// The children of `<rx>` (see `parse_app_command_response`). The answers carry no command
/// name, so each list is found by its elements.
pub fn parse_receiver_names(commands: &[XmlElement]) -> ReceiverNames {
    let zones = commands
        .iter()
        .find(|command| command.child(MAIN_ZONE_ELEMENT).is_some());
    let first_slot = format!("{QUICK_SELECT_NAME_PREFIX}1");
    let quick_selects = commands
        .iter()
        .find(|command| command.child(&first_slot).is_some())
        .map(quick_select_names)
        .unwrap_or_default();
    ReceiverNames {
        main_zone: zones.and_then(|command| trimmed(command, MAIN_ZONE_ELEMENT)),
        zone2: zones.and_then(|command| trimmed(command, ZONE2_ELEMENT)),
        quick_selects,
    }
}

/// Slots from 1 upwards until the first without a name.
fn quick_select_names(command: &XmlElement) -> BTreeMap<u8, QuickSelectName> {
    (1..=u8::MAX)
        .map_while(|slot| {
            let name = trimmed(command, &format!("{QUICK_SELECT_NAME_PREFIX}{slot}"))?;
            let source = trimmed(command, &format!("{QUICK_SELECT_SOURCE_PREFIX}{slot}"));
            Some((slot, QuickSelectName { name, source }))
        })
        .collect()
}

/// The receiver pads names with spaces to a fixed width.
fn trimmed(command: &XmlElement, element: &str) -> Option<String> {
    command
        .child_text(element)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}
