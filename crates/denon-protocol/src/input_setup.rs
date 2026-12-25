//! What only the Web Control Inputs pages tell (types 2, 3 and 4 of `/ajax/inputs`): the
//! connectors a source can be given, which fields the receiver lets change, the name limit and
//! the default names. The values themselves come over Telnet (`source_setup`).

use std::collections::{BTreeMap, BTreeSet};

use crate::ProtocolError;
use crate::change::{KnownSource, Source};
use crate::heos::malformed;
use crate::source_setup::{Connector, ConnectorKind, SOURCE_NAME_LIMIT, SourceInputMode};
use crate::web_sound_mode::encode_uri_component;
use crate::xml_tree::XmlElement;

pub const INPUTS_AREA: &str = "inputs";
pub const INPUT_ASSIGN_TYPE: u16 = 2;
pub const SOURCE_RENAME_TYPE: u16 = 3;
pub const HIDE_SOURCES_TYPE: u16 = 4;

/// Web Control source index → Telnet source token, X3800H (pages of 2026-10-19 against the
/// Telnet lists of 2026-12-11).
const WEB_SOURCES: [(&str, &str); 10] = [
    ("1", "SAT/CBL"),
    ("3", "BD"),
    ("4", "GAME1"),
    ("5", "MPLAY"),
    ("6", "TV"),
    ("7", "AUX1"),
    ("8", "AUX2"),
    ("9", "CD"),
    ("10", "PHONO"),
    ("11", "TUNER"),
];
/// Web Control input mode index → mode, from the receiver's script labels; only `AUTO`, `HDMI`
/// and `EARC` are measured Telnet tokens, the others are shown under their label.
const WEB_INPUT_MODES: [(&str, &str); 7] = [
    ("1", "NO INPUT"),
    ("2", "AUTO"),
    ("3", "HDMI"),
    ("4", "DIGITAL"),
    ("5", "ANALOG"),
    ("6", "ARC"),
    ("8", "EARC"),
];
/// A field the page marks with this `display` can be changed; 2 is shown only (TV Audio).
const CHANGEABLE_DISPLAY: &str = "3";
/// `Hide` value of a source whose hiding the receiver fixes (TV Audio).
const FIXED_HIDE: &str = "3";
/// `Contents` value of a column the model has.
const PRESENT_COLUMN: &str = "3";
const NO_CONNECTOR: &str = "-";
const COAXIAL_LABEL: &str = "COAX";
const OPTICAL_LABEL: &str = "OPT";
const SET_DEFAULTS: &str = "<SetDefaults></SetDefaults>";
const INDEX: &str = "index";
const ASSIGN_ROOT: &str = "InputAssign";
const RENAME_ROOT: &str = "SourceRename";
const HIDE_ROOT: &str = "HideSources";
const DISPLAY: &str = "display";

/// One value of a source in the Inputs window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputField {
    Name,
    Usage,
    Connector(ConnectorKind),
    InputMode,
    Level,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPageSource {
    pub source: Source,
    /// The receiver's own name; `None` when the page leaves it out or empty.
    pub default_name: Option<String>,
    pub changeable: BTreeSet<InputField>,
    /// The modes the page allows this source; empty for a source without connectors.
    pub input_modes: Vec<SourceInputMode>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSetupPage {
    pub columns: BTreeSet<ConnectorKind>,
    /// In the order of the rename page, then the sources only the hide or assign page lists
    /// (the X3600H's rename page leaves out Phono and Tuner).
    pub sources: Vec<InputPageSource>,
    pub choices: BTreeMap<ConnectorKind, Vec<Connector>>,
    pub name_limit: usize,
}

/// What a factory reset of the Inputs pages resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputDefaults {
    Assignment,
    Names,
}

/// `type=…&data=<SetDefaults></SetDefaults>` for `/ajax/inputs/set_config`, as the receiver's
/// own script sends it (not tried on a device: it would drop the owner's names).
pub fn input_defaults_request(defaults: InputDefaults) -> String {
    let kind = match defaults {
        InputDefaults::Assignment => INPUT_ASSIGN_TYPE,
        InputDefaults::Names => SOURCE_RENAME_TYPE,
    };
    format!("type={kind}&data={}", encode_uri_component(SET_DEFAULTS))
}

/// The assign (type 2), rename (type 3) and hide (type 4) pages. Every source on any of them
/// gets a row, in the rename page's order and then the others'; each field is changeable only
/// where its page lists the source. Sources with an index outside the measured table are left
/// out; a rename page without one known source is no inputs page, so the caller keeps what
/// Telnet tells.
pub fn parse_input_setup(
    assign: &XmlElement,
    rename: &XmlElement,
    hide: &XmlElement,
) -> Result<InputSetupPage, ProtocolError> {
    for (page, root) in [
        (assign, ASSIGN_ROOT),
        (rename, RENAME_ROOT),
        (hide, HIDE_ROOT),
    ] {
        if page.name != root {
            return Err(malformed(format!(
                "expected an {root} page, got {}",
                page.name
            )));
        }
    }
    let has_unindexed_name =
        source_entries(rename).any(|entry| !entry.attributes.contains_key(INDEX));
    if has_unindexed_name {
        return Err(malformed("rename page source without an index"));
    }
    let renamed = sources_by_index(rename);
    let has_known_name = renamed
        .keys()
        .any(|index| web_source_token(index).is_some());
    if !has_known_name {
        return Err(malformed("rename page without a known source"));
    }
    let name_limit = rename
        .child_text("CharacterMax")
        .and_then(|limit| limit.parse().ok())
        .unwrap_or(SOURCE_NAME_LIMIT);
    let columns = present_columns(assign);
    let assigned = sources_by_index(assign);
    let hidden = sources_by_index(hide);
    let sources = indices_in_page_order([rename, hide, assign])
        .into_iter()
        .filter_map(|index| {
            let token = web_source_token(index)?;
            let renamed_entry = renamed.get(index).copied();
            let mut changeable = BTreeSet::from([InputField::Level]);
            if renamed_entry.is_some() {
                changeable.insert(InputField::Name);
            }
            let can_hide = hidden.get(index).is_some_and(|entry| {
                displayed(entry) && entry.child_text("Hide") != Some(FIXED_HIDE)
            });
            if can_hide {
                changeable.insert(InputField::Usage);
            }
            let mut input_modes = Vec::new();
            if let Some(assigned) = assigned.get(index) {
                changeable.extend(assigned_fields(assigned, &columns));
                input_modes = allowed_input_modes(assign, index);
            }
            Some(InputPageSource {
                source: Source::from_token(token),
                default_name: renamed_entry
                    .and_then(|entry| entry.child_text("Default"))
                    .filter(|name| !name.trim().is_empty())
                    .map(str::to_owned),
                changeable,
                input_modes,
            })
        })
        .collect();
    let choices = columns
        .iter()
        .map(|kind| (*kind, connector_choices(assign, *kind)))
        .collect();
    Ok(InputSetupPage {
        columns,
        sources,
        choices,
        name_limit,
    })
}

/// Each source index once, in the order the pages list them.
fn indices_in_page_order(pages: [&XmlElement; 3]) -> Vec<&str> {
    let mut indices: Vec<&str> = Vec::new();
    let listed = pages
        .into_iter()
        .flat_map(source_entries)
        .filter_map(|entry| entry.attributes.get(INDEX));
    for index in listed {
        if !indices.contains(&index.as_str()) {
            indices.push(index);
        }
    }
    indices
}

/// The connector columns and the input mode the assign page lets change for one source.
fn assigned_fields(
    assigned: &XmlElement,
    columns: &BTreeSet<ConnectorKind>,
) -> BTreeSet<InputField> {
    let connectors = columns
        .iter()
        .filter(|kind| {
            assigned
                .child(column_element(**kind))
                .is_some_and(displayed)
        })
        .map(|kind| InputField::Connector(*kind));
    let input_mode = assigned
        .child("InputMode")
        .is_some_and(displayed)
        .then_some(InputField::InputMode);
    connectors.chain(input_mode).collect()
}

fn web_source_token(index: &str) -> Option<&'static str> {
    WEB_SOURCES
        .iter()
        .find(|(web, _)| *web == index)
        .map(|(_, token)| *token)
}

/// The index the Web Control pages name `source` by; `None` for one they were never seen with.
pub fn web_source_index(source: KnownSource) -> Option<&'static str> {
    WEB_SOURCES
        .iter()
        .find(|(_, token)| *token == source.token())
        .map(|(web, _)| *web)
}

fn column_element(kind: ConnectorKind) -> &'static str {
    match kind {
        ConnectorKind::Hdmi => "HDMI",
        ConnectorKind::Digital => "Digital",
        ConnectorKind::Analog => "Analog",
    }
}

fn present_columns(assign: &XmlElement) -> BTreeSet<ConnectorKind> {
    let Some(contents) = assign.child("Contents") else {
        return BTreeSet::new();
    };
    ConnectorKind::ALL
        .into_iter()
        .filter(|kind| contents.child_text(column_element(*kind)) == Some(PRESENT_COLUMN))
        .collect()
}

fn source_entries(page: &XmlElement) -> impl Iterator<Item = &XmlElement> {
    page.children.iter().filter(|child| child.name == "Source")
}

fn sources_by_index(page: &XmlElement) -> BTreeMap<&str, &XmlElement> {
    source_entries(page)
        .filter_map(|source| Some((source.attributes.get(INDEX)?.as_str(), source)))
        .collect()
}

fn displayed(element: &XmlElement) -> bool {
    element.attributes.get(DISPLAY).map(String::as_str) == Some(CHANGEABLE_DISPLAY)
}

fn selection_list<'page>(assign: &'page XmlElement, element: &str) -> Option<&'page XmlElement> {
    assign.child("SelectionList")?.child(element)
}

fn connector_choices(assign: &XmlElement, kind: ConnectorKind) -> Vec<Connector> {
    let Some(list) =
        selection_list(assign, column_element(kind)).and_then(|list| list.child("List"))
    else {
        return Vec::new();
    };
    list.children
        .iter()
        .filter_map(|item| connector_of_label(kind, item.text.as_deref()?))
        .collect()
}

/// `-` is none; HDMI and analog items are numbers, digital ones `COAX1`, `OPT2`.
fn connector_of_label(kind: ConnectorKind, label: &str) -> Option<Connector> {
    if label == NO_CONNECTOR {
        return Some(Connector::Off);
    }
    match kind {
        ConnectorKind::Hdmi => Some(Connector::Hdmi(label.parse().ok()?)),
        ConnectorKind::Analog => Some(Connector::Analog(label.parse().ok()?)),
        ConnectorKind::Digital => {
            if let Some(number) = label.strip_prefix(COAXIAL_LABEL) {
                return Some(Connector::Coaxial(number.parse().ok()?));
            }
            Some(Connector::Optical(
                label.strip_prefix(OPTICAL_LABEL)?.parse().ok()?,
            ))
        }
    }
}

fn allowed_input_modes(assign: &XmlElement, index: &str) -> Vec<SourceInputMode> {
    let Some(per_source) = selection_list(assign, "InputMode") else {
        return Vec::new();
    };
    let Some(source) = per_source
        .children
        .iter()
        .find(|source| source.attributes.get(INDEX).map(String::as_str) == Some(index))
    else {
        return Vec::new();
    };
    let Some(list) = source.child("List") else {
        return Vec::new();
    };
    list.children
        .iter()
        .filter_map(|item| item.attributes.get(INDEX))
        .filter_map(|mode| {
            WEB_INPUT_MODES
                .iter()
                .find(|(web, _)| web == mode)
                .map(|(_, token)| SourceInputMode::parse(token))
        })
        .collect()
}
