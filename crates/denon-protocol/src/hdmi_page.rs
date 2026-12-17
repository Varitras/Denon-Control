//! The resolutions a TV takes as the information page of Web Control lists them
//! (`/ajax/general/get_config?type=12`), for models that leave `SSINFMO1RES ?` unanswered.

use std::collections::BTreeMap;

use crate::error::ProtocolError;
use crate::hdmi_info::{HdmiOutput, ResolutionEntry};

pub fn parse_hdmi_resolutions(
    _information_xml: &str,
) -> Result<BTreeMap<HdmiOutput, Vec<ResolutionEntry>>, ProtocolError> {
    Ok(BTreeMap::new())
}
