//! The resolutions a TV takes as the information page of Web Control lists them
//! (`/ajax/general/get_config?type=12`), for models that leave `SSINFMO1RES ?` unanswered.

use std::collections::BTreeMap;

use crate::error::ProtocolError;
use crate::hdmi_info::{HdmiOutput, ResolutionEntry, split_resolution};
use crate::xml_tree::{XmlElement, parse_xml_tree};

const VIDEO_ELEMENT: &str = "Video";
const MONITOR_ELEMENT: &str = "HDMIMonitor";
const RESOLUTIONS_ELEMENT: &str = "Resolutions";
/// The X3600H writes `1080p:24/60Hz` where the X3800H writes `1080p24/60`.
const RATE_MARK: char = ':';
const RATE_UNIT: &str = "Hz";

/// Per output with a TV the resolutions in the receiver's order.
pub fn parse_hdmi_resolutions(
    information_xml: &str,
) -> Result<BTreeMap<HdmiOutput, Vec<ResolutionEntry>>, ProtocolError> {
    let root = parse_xml_tree(information_xml)?;
    let video = root
        .child(VIDEO_ELEMENT)
        .ok_or_else(|| ProtocolError::Malformed {
            reason: format!("information page lacks {VIDEO_ELEMENT}"),
        })?;
    let lists = HdmiOutput::ALL.map(|output| (output, resolutions_of(video, output)));
    Ok(lists
        .into_iter()
        .filter(|(_, resolutions)| !resolutions.is_empty())
        .collect())
}

fn resolutions_of(video: &XmlElement, output: HdmiOutput) -> Vec<ResolutionEntry> {
    let monitor = format!("{MONITOR_ELEMENT}{}", output.number());
    let list = video
        .child(&monitor)
        .and_then(|monitor| monitor.child(RESOLUTIONS_ELEMENT));
    let values = list.into_iter().flat_map(|list| &list.children);
    values
        .filter_map(|value| value.text.as_deref())
        .map(|value| {
            let value = value.strip_suffix(RATE_UNIT).unwrap_or(value);
            split_resolution(&value.replace(RATE_MARK, ""))
        })
        .collect()
}
