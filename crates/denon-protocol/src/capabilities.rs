use std::collections::BTreeSet;

use crate::change::DeviceIdentifier;
use crate::error::ProtocolError;
use crate::volume::Volume;
use crate::xml_tree::{XmlElement, parse_xml_tree};

const DIRAC_FUNCTION: &str = "DiracLive";
const AUDYSSEY_FUNCTION: &str = "Audyssey";
const COMMAND_PREFIXES: [&str; 2] = ["Get", "Set"];
const ZONES_WITH_ZONE2: u8 = 2;

/// What a receiver reports about itself in `Deviceinfo.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Capabilities {
    pub model: String,
    /// Wired MAC address.
    pub mac: Option<DeviceIdentifier>,
    pub zones: u8,
    pub has_dirac: bool,
    pub has_audyssey: bool,
    /// Deviceinfo only lists selectable limits, not the active one; Telnet `MVMAX` fills it later.
    pub maximum_volume: Option<Volume>,
    pub supported_commands: BTreeSet<String>,
    pub sources: Vec<String>,
    /// From `MaxQuickSelect`; `None` when the device info names none.
    pub quick_select_slots: Option<u8>,
}

impl Capabilities {
    /// Whether the receiver has a second zone, by the zone count its device info reports.
    pub fn has_zone2(&self) -> bool {
        self.zones >= ZONES_WITH_ZONE2
    }
}

fn required_text<'tree>(root: &'tree XmlElement, name: &str) -> Result<&'tree str, ProtocolError> {
    root.child_text(name)
        .ok_or_else(|| ProtocolError::Malformed {
            reason: format!("device info lacks {name}"),
        })
}

/// `GetFoo`/`SetFoo`, but not words such as `Setup` that merely start with the prefix.
fn is_command_tag(name: &str) -> bool {
    COMMAND_PREFIXES.iter().any(|prefix| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|first| first.is_ascii_uppercase())
    })
}

fn has_function(elements: &[&XmlElement], function: &str) -> bool {
    elements
        .iter()
        .any(|element| element.name == "FuncName" && element.text.as_deref() == Some(function))
}

/// Source entries repeat per zone; keep the first occurrence of each.
fn source_names(elements: &[&XmlElement]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for element in elements.iter().filter(|element| element.name == "Source") {
        let Some(name) = element.child_text("FuncName") else {
            continue;
        };
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Each zone has its own block; the X3800H and X3600H give both the same count (4).
const MAXIMUM_QUICK_SELECT: &str = "MaxQuickSelect";

pub fn parse_device_info(xml: &str) -> Result<Capabilities, ProtocolError> {
    let root = parse_xml_tree(xml)?;
    let model = required_text(&root, "ModelName")?.to_owned();
    let zones_text = required_text(&root, "DeviceZones")?;
    let zones = zones_text
        .parse::<u8>()
        .map_err(|_| ProtocolError::Unreadable {
            raw: zones_text.to_owned(),
        })?;
    let elements = root.descendants();
    Ok(Capabilities {
        model,
        mac: root.child_text("MacAddress").map(DeviceIdentifier::new),
        zones,
        has_dirac: has_function(&elements, DIRAC_FUNCTION),
        has_audyssey: has_function(&elements, AUDYSSEY_FUNCTION),
        maximum_volume: None,
        supported_commands: elements
            .iter()
            .filter(|element| is_command_tag(&element.name))
            .map(|element| element.name.clone())
            .collect(),
        sources: source_names(&elements),
        quick_select_slots: elements
            .iter()
            .find(|element| element.name == MAXIMUM_QUICK_SELECT)
            .and_then(|element| element.text.as_deref())
            .and_then(|text| text.trim().parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_zones(zones: u8) -> Capabilities {
        Capabilities {
            model: "Test".to_owned(),
            mac: None,
            zones,
            has_dirac: false,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: BTreeSet::new(),
            sources: Vec::new(),
            quick_select_slots: None,
        }
    }

    #[test]
    fn only_a_receiver_with_two_zones_has_zone2() {
        assert!(!with_zones(1).has_zone2());
        assert!(with_zones(2).has_zone2());
    }
}
