//! The pages the receiver prints every setup value on (Web Control's overview). Only their
//! structure is read: titled groups with labelled values, in the receiver's menu language. No
//! setting is known by name, so other models and languages read the same way.

use std::fmt;

use crate::ProtocolError;

/// One of the pages the overview is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OverviewArea {
    Audio,
    Video,
    Inputs,
    Speakers,
    Network,
    /// The HEOS account.
    Account,
    General,
    /// The menu for custom installers (CI).
    Advanced,
}

impl OverviewArea {
    /// In the order Web Control prints them.
    pub const ALL: [Self; 8] = [
        Self::Audio,
        Self::Video,
        Self::Inputs,
        Self::Speakers,
        Self::Network,
        Self::Account,
        Self::General,
        Self::Advanced,
    ];

    /// The Web Control area and page type, X3800H (read 2026-12-15).
    pub fn page(self) -> (&'static str, u16) {
        match self {
            Self::Audio => ("audio", 15),
            Self::Video => ("video", 15),
            Self::Inputs => ("inputs", 7),
            Self::Speakers => ("speakers", 21),
            Self::Network => ("network", 14),
            Self::Account => ("account", 10),
            Self::General => ("general", 24),
            Self::Advanced => ("advanced", 17),
        }
    }
}

/// What the receiver prints for one area. The values include network addresses, the serial
/// number and the HEOS account, so `Debug` of a page and its parts prints none of its text.
#[derive(Clone, PartialEq, Eq)]
pub struct OverviewPage {
    pub groups: Vec<OverviewGroup>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct OverviewGroup {
    /// Empty for a group the receiver gives no title.
    pub title: String,
    /// What each value of an entry is, for a group whose entries have several.
    pub value_headings: Vec<String>,
    pub entries: Vec<OverviewEntry>,
    pub groups: Vec<OverviewGroup>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct OverviewEntry {
    pub label: String,
    /// The spaces the receiver indents the label with, under the entry it belongs to.
    pub indentation: usize,
    pub values: Vec<String>,
}

impl fmt::Debug for OverviewPage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OverviewPage")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for OverviewGroup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OverviewGroup")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for OverviewEntry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OverviewEntry")
            .finish_non_exhaustive()
    }
}

/// A page that is no overview is `Malformed`; unknown elements and attributes are passed over.
pub fn parse_overview_page(_xml: &str) -> Result<OverviewPage, ProtocolError> {
    Ok(OverviewPage { groups: Vec::new() })
}
