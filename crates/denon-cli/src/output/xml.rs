use std::collections::BTreeMap;
use std::io::{self, Write};

use denon_core::XmlElement;
use serde::Serialize;

use super::layout::{INDENT, one_line, write_json};

#[derive(Debug, Serialize)]
pub struct XmlReport {
    pub name: String,
    pub attributes: BTreeMap<String, String>,
    pub text: Option<String>,
    pub children: Vec<XmlReport>,
}

impl From<&XmlElement> for XmlReport {
    fn from(element: &XmlElement) -> Self {
        Self {
            name: element.name.clone(),
            attributes: element.attributes.clone(),
            text: element.text.clone(),
            children: element.children.iter().map(Self::from).collect(),
        }
    }
}

fn write_xml_text(stdout: &mut impl Write, element: &XmlElement, depth: usize) -> io::Result<()> {
    let indent = INDENT.repeat(depth);
    write!(stdout, "{indent}{}", element.name)?;
    for (name, value) in &element.attributes {
        write!(stdout, " {}=\"{}\"", one_line(name), one_line(value))?;
    }
    if let Some(text) = &element.text {
        write!(stdout, ": {}", one_line(text))?;
    }
    writeln!(stdout)?;
    for child in &element.children {
        write_xml_text(stdout, child, depth + 1)?;
    }
    Ok(())
}

pub fn write_xml_tree(stdout: &mut impl Write, element: &XmlElement, json: bool) -> io::Result<()> {
    if json {
        return write_json(stdout, &XmlReport::from(element));
    }
    write_xml_text(stdout, element, 0)
}

pub fn write_xml_trees(
    stdout: &mut impl Write,
    elements: &[XmlElement],
    json: bool,
) -> io::Result<()> {
    if json {
        let reports: Vec<XmlReport> = elements.iter().map(XmlReport::from).collect();
        return write_json(stdout, &reports);
    }
    for element in elements {
        write_xml_text(stdout, element, 0)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_tree_is_indented_with_attributes_and_text() {
        let leaf = denon_core::XmlElement {
            name: "item".to_owned(),
            attributes: [("id".to_owned(), "7".to_owned())].into(),
            text: Some("on".to_owned()),
            children: Vec::new(),
        };
        let root = denon_core::XmlElement {
            name: "page".to_owned(),
            attributes: Default::default(),
            text: None,
            children: vec![leaf],
        };
        let mut text = Vec::new();
        write_xml_trees(&mut text, &[root], false).unwrap();
        assert_eq!(
            String::from_utf8(text).unwrap(),
            "page
  item id=\"7\": on
"
        );
    }
}
