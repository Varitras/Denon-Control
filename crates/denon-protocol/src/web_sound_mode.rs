//! The Web Control sound mode menu (`control`, type 9) and the app's own requests that set an
//! entry or a category (the receiver's Web Control script). Unlike `MS`, an entry set reaches
//! the upmixer entries directly (measured 2026-10-27).

use crate::change::KnownSoundModeCategory;
use crate::error::ProtocolError;
use crate::xml_tree::{XmlElement, parse_xml_tree};

pub const WEB_SOUND_MODE_AREA: &str = "control";
pub const WEB_SOUND_MODE_LIST_TYPE: u16 = 9;
const SET_TYPE: u16 = 4;
const CATEGORY_ELEMENT: &str = "Genre";
const SOUND_MODE_ELEMENT: &str = "SoundMode";
const LIST_ELEMENT: &str = "List";
const ITEM_ELEMENT: &str = "Item";
const INDEX_ATTRIBUTE: &str = "index";
const SELECTED_ATTRIBUTE: &str = "selected";
const SELECTED: &str = "1";

/// The entries of the category the receiver shows now, in the page's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSoundModeList {
    pub category: KnownSoundModeCategory,
    pub entries: Vec<WebSoundModeEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebSoundModeEntry {
    pub index: u16,
    pub name: String,
    pub active: bool,
}

/// The app's `<Genre>` value, measured with `SSSMG` after each set (probe 2026-10-27).
pub fn web_category_number(category: KnownSoundModeCategory) -> u8 {
    match category {
        KnownSoundModeCategory::Movie => 1,
        KnownSoundModeCategory::Music => 2,
        KnownSoundModeCategory::Game => 3,
        KnownSoundModeCategory::Pure => 4,
    }
}

pub fn parse_web_sound_mode_list(body: &str) -> Result<WebSoundModeList, ProtocolError> {
    let root = parse_xml_tree(body)?;
    let number = root
        .child_text(CATEGORY_ELEMENT)
        .and_then(|text| text.trim().parse::<u8>().ok())
        .ok_or_else(|| malformed("sound mode page without a category"))?;
    let category = KnownSoundModeCategory::ALL
        .iter()
        .copied()
        .find(|category| web_category_number(*category) == number)
        .ok_or_else(|| malformed("sound mode page with an unknown category"))?;
    let items = root
        .child(SOUND_MODE_ELEMENT)
        .and_then(|sound_mode| sound_mode.child(LIST_ELEMENT))
        .map_or_else(Vec::new, |list| list.children.iter().collect());
    let entries = items
        .into_iter()
        .filter(|element| element.name == ITEM_ELEMENT)
        .map(entry)
        .collect::<Result<_, _>>()?;
    Ok(WebSoundModeList { category, entries })
}

/// `type=4&data=<SoundMode>index</SoundMode>`, encoded like the app.
pub fn web_sound_mode_entry_query(index: u16) -> String {
    set_query(SOUND_MODE_ELEMENT, &index.to_string())
}

/// `type=4&data=<Genre>n</Genre>`; the receiver then selects that category's default mode.
pub fn web_sound_mode_category_query(category: KnownSoundModeCategory) -> String {
    set_query(CATEGORY_ELEMENT, &web_category_number(category).to_string())
}

fn entry(element: &XmlElement) -> Result<WebSoundModeEntry, ProtocolError> {
    let index = element
        .attributes
        .get(INDEX_ATTRIBUTE)
        .and_then(|index| index.parse().ok())
        .ok_or_else(|| malformed("sound mode entry without an index"))?;
    let active = element
        .attributes
        .get(SELECTED_ATTRIBUTE)
        .map(String::as_str)
        == Some(SELECTED);
    Ok(WebSoundModeEntry {
        index,
        name: element.text.clone().unwrap_or_default(),
        active,
    })
}

fn set_query(element: &str, value: &str) -> String {
    let data = encode_uri_component(&format!("<{element}>{value}</{element}>"));
    format!("type={SET_TYPE}&data={data}")
}

/// JavaScript's `encodeURIComponent`, which the app applies to `data`.
pub(crate) fn encode_uri_component(text: &str) -> String {
    const UNRESERVED: &[u8] = b"-_.!~*'()";
    let mut encoded = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || UNRESERVED.contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

fn malformed(reason: &str) -> ProtocolError {
    ProtocolError::Malformed {
        reason: reason.to_owned(),
    }
}
