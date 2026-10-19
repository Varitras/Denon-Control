use std::collections::BTreeMap;

use quick_xml::XmlVersion;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use crate::error::ProtocolError;

/// Real payloads nest a dozen levels; the cap stops hostile input from exhausting memory.
const MAXIMUM_XML_DEPTH: usize = 64;

/// One XML element with its attributes, trimmed text and child elements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub text: Option<String>,
    pub children: Vec<XmlElement>,
}

impl XmlElement {
    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|child| child.name == name)
    }

    /// Every element at or below this one, in document order.
    pub fn descendants(&self) -> Vec<&XmlElement> {
        let mut found = Vec::new();
        let mut pending = vec![self];
        while let Some(element) = pending.pop() {
            found.push(element);
            pending.extend(element.children.iter().rev());
        }
        found
    }

    /// Trimmed text of the first child called `name`.
    pub fn child_text(&self, name: &str) -> Option<&str> {
        self.child(name)?.text.as_deref()
    }
}

/// An element that is still being read; `raw_text` collects text before trimming.
struct OpenElement {
    element: XmlElement,
    raw_text: String,
}

impl OpenElement {
    fn from_start(start: &BytesStart<'_>) -> Result<Self, ProtocolError> {
        let mut attributes = BTreeMap::new();
        for attribute in start.attributes() {
            let attribute = attribute.map_err(malformed)?;
            let key = attribute.key.as_ref().to_owned();
            let value = attribute
                .normalized_value(XmlVersion::Implicit1_0)
                .map_err(malformed)?
                .into_owned();
            attributes.insert(key, value);
        }
        Ok(Self {
            element: XmlElement {
                name: start.name().as_ref().to_owned(),
                attributes,
                text: None,
                children: Vec::new(),
            },
            raw_text: String::new(),
        })
    }

    fn finish(mut self) -> XmlElement {
        let trimmed = self.raw_text.trim();
        self.element.text = (!trimmed.is_empty()).then(|| trimmed.to_owned());
        self.element
    }
}

/// Error text of the XML reader describes the structure problem, never the payload.
fn malformed(error: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::Malformed {
        reason: format!("malformed XML: {error}"),
    }
}

fn structural(reason: &str) -> ProtocolError {
    ProtocolError::Malformed {
        reason: reason.to_owned(),
    }
}

fn resolve_reference(name: &str) -> Result<String, ProtocolError> {
    let character = if name.starts_with('#') {
        quick_xml::events::BytesRef::new(name)
            .resolve_char_ref()
            .map_err(malformed)?
            .ok_or_else(|| structural("malformed XML: bad character reference"))?
            .to_string()
    } else {
        resolve_predefined_entity(name)
            .ok_or_else(|| structural("malformed XML: unknown entity"))?
            .to_owned()
    };
    Ok(character)
}

pub fn parse_xml_tree(xml: &str) -> Result<XmlElement, ProtocolError> {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<OpenElement> = Vec::new();
    let mut root: Option<XmlElement> = None;
    loop {
        match reader.read_event().map_err(malformed)? {
            Event::Start(start) => {
                if open.len() >= MAXIMUM_XML_DEPTH {
                    return Err(structural("malformed XML: nesting too deep"));
                }
                open.push(OpenElement::from_start(&start)?);
            }
            Event::Empty(start) => {
                let element = OpenElement::from_start(&start)?.finish();
                attach(&mut open, &mut root, element)?;
            }
            Event::End(_) => {
                let finished = open
                    .pop()
                    .ok_or_else(|| structural("malformed XML: unbalanced end tag"))?
                    .finish();
                attach(&mut open, &mut root, finished)?;
            }
            Event::Text(text) => {
                if let Some(current) = open.last_mut() {
                    current
                        .raw_text
                        .push_str(&text.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::CData(data) => {
                if let Some(current) = open.last_mut() {
                    current
                        .raw_text
                        .push_str(&data.xml_content(XmlVersion::Implicit1_0));
                }
            }
            Event::GeneralRef(reference) => {
                let name = reference.xml_content(XmlVersion::Implicit1_0);
                if let Some(current) = open.last_mut() {
                    current.raw_text.push_str(&resolve_reference(&name)?);
                }
            }
            Event::Eof => break,
            Event::Decl(_) | Event::Comment(_) | Event::PI(_) | Event::DocType(_) => {}
        }
    }
    if !open.is_empty() {
        return Err(structural("malformed XML: unclosed element"));
    }
    root.ok_or_else(|| structural("XML document has no root element"))
}

fn attach(
    open: &mut [OpenElement],
    root: &mut Option<XmlElement>,
    element: XmlElement,
) -> Result<(), ProtocolError> {
    if let Some(parent) = open.last_mut() {
        parent.element.children.push(element);
        return Ok(());
    }
    if root.is_some() {
        return Err(structural("malformed XML: more than one root element"));
    }
    *root = Some(element);
    Ok(())
}
