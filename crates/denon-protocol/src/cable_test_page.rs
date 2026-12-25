//! The web pages behind the receiver's cable test (`/ajax/advanced/`, X3800H, 2026-12-25): the
//! test itself and the limits of the HDMI inputs, one of which the test lifts.

use std::collections::BTreeMap;

use crate::ProtocolError;
use crate::hdmi_diagnostics::HdmiList;
use crate::hdmi_test_page::advanced_set_query;
use crate::heos::malformed;
use crate::xml_tree::{XmlElement, parse_xml_tree};

const LIMITS_TYPE: u16 = 8;
/// The limit the cable test lifts.
pub const MAXIMUM_RESOLUTION_ITEM: &str = "2";
/// The code of that limit when there is none.
pub const UNLIMITED_RESOLUTION: &str = "1";
/// The limits in the order the page numbers them, from 1.
const LIMIT_LISTS: [HdmiList; 9] = [
    HdmiList::Edid,
    HdmiList::MaximumResolution,
    HdmiList::Hdcp,
    HdmiList::Hdr,
    HdmiList::DeepColour,
    HdmiList::DolbyVision,
    HdmiList::DtsX,
    HdmiList::DolbyAtmos,
    HdmiList::TwoChannelPcm,
];
/// The page's number for a cable from HDMI 6 to MONITOR 1. Other models have other sockets.
pub const TESTED_SOCKETS: &str = "2";
const RATE_PASSED: &str = "1";
const RATE_FAILED: &str = "2";

/// What a cable carries, the most first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CableRate {
    Gigabits40,
    Gigabits32,
    Gigabits24,
    Gigabits18,
    Gigabits9,
    Lines1080,
    Lines720,
    Lines480,
}

impl CableRate {
    pub const ALL: [Self; 8] = [
        Self::Gigabits40,
        Self::Gigabits32,
        Self::Gigabits24,
        Self::Gigabits18,
        Self::Gigabits9,
        Self::Lines1080,
        Self::Lines720,
        Self::Lines480,
    ];

    fn element(self) -> &'static str {
        match self {
            Self::Gigabits40 => "Ct8K40G",
            Self::Gigabits32 => "Ct8K32G",
            Self::Gigabits24 => "Ct8K24G",
            Self::Gigabits18 => "Ct4K18G",
            Self::Gigabits9 => "Ct4K9G",
            Self::Lines1080 => "Ct1080p",
            Self::Lines720 => "Ct720p",
            Self::Lines480 => "Ct480p",
        }
    }
}

/// The page of the cable test. Before the first test the rates are missing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CableTestPage {
    /// Which sockets the cable goes between, see `TESTED_SOCKETS`.
    pub sockets: String,
    /// The web index of the source playing, whose maximum resolution the test lifts.
    pub source: String,
    /// The code of that maximum resolution.
    pub maximum: String,
    /// Whether each rate passed.
    pub rates: BTreeMap<CableRate, bool>,
}

/// The code of each limit, by the web index of the source and the number of the limit.
pub type HdmiLimits = BTreeMap<String, BTreeMap<String, String>>;

/// The Telnet list that tells the limit the page numbers `item`.
pub fn hdmi_limit_list(item: &str) -> Option<HdmiList> {
    let place = item.parse::<usize>().ok()?.checked_sub(1)?;
    LIMIT_LISTS.get(place).copied()
}

/// The query that reads the limits of every input.
pub fn hdmi_limits_query() -> String {
    format!("type={LIMITS_TYPE}")
}

/// The query that sets one limit of one source.
pub fn hdmi_limit_query(source: &str, item: &str, code: &str) -> String {
    let limit = format!("<Source index=\"{source}\"><Item index=\"{item}\">{code}</Item></Source>");
    advanced_set_query(LIMITS_TYPE, &limit)
}

pub fn parse_cable_test(body: &str) -> Result<CableTestPage, ProtocolError> {
    let page = parse_xml_tree(body)?;
    let missing = || malformed("cable test page without its sockets, source or maximum");
    let text = |name: &str| page.child_text(name).map(str::to_owned);
    let rates = CableRate::ALL
        .into_iter()
        .filter_map(|rate| match page.child_text(rate.element())? {
            RATE_PASSED => Some((rate, true)),
            RATE_FAILED => Some((rate, false)),
            _ => None,
        })
        .collect();
    Ok(CableTestPage {
        sockets: page.attributes.get("group").cloned().ok_or_else(missing)?,
        source: text("Source").ok_or_else(missing)?,
        maximum: text("MaxResolution").ok_or_else(missing)?,
        rates,
    })
}

/// A page with a limit that cannot be read is refused as a whole: a missing one could not be put
/// back.
pub fn parse_hdmi_limits(body: &str) -> Result<HdmiLimits, ProtocolError> {
    let page = parse_xml_tree(body)?;
    let entries = page.children.iter().filter(|child| child.name == "Source");
    let limits: Option<HdmiLimits> = entries.map(limits_of_source).collect();
    limits
        .filter(|limits| !limits.is_empty())
        .ok_or_else(|| malformed("page of the HDMI limits with an unreadable entry"))
}

fn limits_of_source(source: &XmlElement) -> Option<(String, BTreeMap<String, String>)> {
    let index = |element: &XmlElement| element.attributes.get("index").cloned();
    let items = &source.child("List")?.children;
    let codes: Option<BTreeMap<String, String>> = items
        .iter()
        .map(|item| {
            let code = item.text.clone().filter(|code| !code.is_empty())?;
            Some((index(item)?, code))
        })
        .collect();
    Some((index(source)?, codes.filter(|codes| !codes.is_empty())?))
}
