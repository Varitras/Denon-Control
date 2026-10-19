use crate::error::ProtocolError;
use crate::volume::VolumeDisplay;
use crate::xml_tree::{XmlElement, parse_xml_tree};

/// The few fields `…XmlStatusLite.xml` carries; values the parser does not know stay `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusLite {
    pub power: Option<bool>,
    pub source: Option<String>,
    pub volume_display: Option<VolumeDisplay>,
    pub mute: Option<bool>,
}

fn value<'tree>(root: &'tree XmlElement, field: &str) -> Option<&'tree str> {
    root.child(field)?.child_text("value")
}

fn switch(text: Option<&str>, on: &str, off: &str) -> Option<bool> {
    let text = text?;
    if text.eq_ignore_ascii_case(on) {
        return Some(true);
    }
    text.eq_ignore_ascii_case(off).then_some(false)
}

fn volume_display(text: Option<&str>) -> Option<VolumeDisplay> {
    match text? {
        "Absolute" => Some(VolumeDisplay::Absolute),
        "Relative" => Some(VolumeDisplay::Relative),
        _ => None,
    }
}

pub fn parse_status_lite(xml: &str) -> Result<StatusLite, ProtocolError> {
    let root = parse_xml_tree(xml)?;
    Ok(StatusLite {
        power: switch(value(&root, "Power"), "ON", "STANDBY"),
        source: value(&root, "InputFuncSelect").map(str::to_owned),
        volume_display: volume_display(value(&root, "VolumeDisplay")),
        mute: switch(value(&root, "Mute"), "on", "off"),
    })
}
