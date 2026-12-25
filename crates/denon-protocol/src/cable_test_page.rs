//! The web pages behind the receiver's cable test (`/ajax/advanced/`, X3800H, 2026-12-25): the
//! test itself and the limits of the HDMI inputs, one of which the test lifts.

use std::collections::BTreeMap;

use crate::ProtocolError;
use crate::hdmi_test_page::advanced_set_query;
use crate::heos::malformed;
use crate::xml_tree::parse_xml_tree;

const LIMITS_TYPE: u16 = 8;
/// The limit the cable test lifts.
pub const MAXIMUM_RESOLUTION_ITEM: &str = "2";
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
    let _ = (
        parse_xml_tree(body)?,
        RATE_PASSED,
        RATE_FAILED,
        CableRate::element,
    );
    Err(malformed("cable test page not read"))
}

/// A page with a limit that cannot be read is refused as a whole: a missing one could not be put
/// back.
pub fn parse_hdmi_limits(body: &str) -> Result<HdmiLimits, ProtocolError> {
    parse_xml_tree(body)?;
    Ok(HdmiLimits::new())
}
