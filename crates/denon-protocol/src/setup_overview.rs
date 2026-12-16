//! The pages the receiver prints every setup value on (Web Control's overview). Only their
//! structure is read: titled groups with labelled values, in the receiver's menu language. No
//! setting is known by name, so other models and languages read the same way.

use std::fmt;

use crate::ProtocolError;
use crate::heos::malformed;
use crate::xml_tree::{XmlElement, parse_xml_tree};

const ROOT: &str = "Print";
const ENTRY: &str = "Param";
const HEADINGS: &str = "Label";
const NAME: &str = "name";
/// The attributes of the two values of an entry, and of their headings.
const SIDES: [&str; 2] = ["left", "right"];
/// A group's title is in `layer1`, `layer2` … by its depth.
const TITLE_PREFIX: &str = "layer";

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
    /// In the order to read them: as Web Control prints them, but the speakers last, because
    /// the receiver takes longer for them than for all others together.
    pub const ALL: [Self; 8] = [
        Self::Audio,
        Self::Video,
        Self::Inputs,
        Self::Network,
        Self::Account,
        Self::General,
        Self::Advanced,
        Self::Speakers,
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
    /// What each value of an entry is, for a group whose entries have several: one per value,
    /// empty where only the other value has one.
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
pub fn parse_overview_page(xml: &str) -> Result<OverviewPage, ProtocolError> {
    // The reader's own message can quote the page (an unknown entity), so it is left out.
    let root = parse_xml_tree(xml).map_err(|_| malformed("overview page is no readable XML"))?;
    if root.name != ROOT {
        return Err(malformed("not an overview page"));
    }
    Ok(OverviewPage {
        groups: subgroups(&root),
    })
}

fn subgroups(element: &XmlElement) -> Vec<OverviewGroup> {
    element
        .children
        .iter()
        .filter(|child| child.name != ENTRY && child.name != HEADINGS)
        .map(group)
        .filter(|group| !group.entries.is_empty() || !group.groups.is_empty())
        .collect()
}

fn group(element: &XmlElement) -> OverviewGroup {
    let title = element
        .attributes
        .iter()
        .find(|(name, _)| name.starts_with(TITLE_PREFIX))
        .map_or_else(String::new, |(_, title)| unbracketed(title));
    let value_headings = element.child(HEADINGS).map(headings).unwrap_or_default();
    let entries = element.children.iter().filter(|child| child.name == ENTRY);
    OverviewGroup {
        title,
        value_headings,
        entries: entries.map(entry).collect(),
        groups: subgroups(element),
    }
}

fn headings(element: &XmlElement) -> Vec<String> {
    let heading = |side: &str| element.attributes.get(side).map(|text| unbracketed(text));
    let headings = SIDES.map(|side| heading(side).unwrap_or_default());
    if headings.iter().all(String::is_empty) {
        return Vec::new();
    }
    headings.to_vec()
}

/// `<Param name="label">value</Param>`, or `<Param left="value" right="value">label</Param>`.
fn entry(element: &XmlElement) -> OverviewEntry {
    let text = element.text.clone().unwrap_or_default();
    if let Some(name) = element.attributes.get(NAME) {
        let label = name.trim_start_matches(' ');
        return OverviewEntry {
            label: label.trim().to_owned(),
            indentation: name.len() - label.len(),
            values: vec![text],
        };
    }
    let side = |name: &str| {
        element
            .attributes
            .get(name)
            .map(|value| value.trim().to_owned())
    };
    let values = SIDES.map(side);
    let has_values = values.iter().any(Option::is_some);
    OverviewEntry {
        label: text,
        indentation: 0,
        values: if has_values {
            values.map(Option::unwrap_or_default).to_vec()
        } else {
            Vec::new()
        },
    }
}

/// The receiver puts some headings in square brackets (`[ECO-Modus]`, `[ Verbindung ]`) and pads
/// the name of a Dirac filter inside a title with spaces.
fn unbracketed(title: &str) -> String {
    let title = title.trim();
    let inner = title
        .strip_prefix('[')
        .and_then(|title| title.strip_suffix(']'));
    let words: Vec<&str> = inner.unwrap_or(title).split_whitespace().collect();
    words.join(" ")
}
