use crate::error::ProtocolError;
use crate::xml_tree::{XmlElement, parse_xml_tree};

const XML_DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n";
const ERROR_ELEMENT: &str = "error";
/// The X3800H answered six commands in one body with `<error>1</error>`, on AppCommand and
/// AppCommand0300 alike; five always worked (device check 2026-10-24).
pub const MAXIMUM_APP_COMMANDS_PER_REQUEST: usize = 5;

/// The receiver answers a single-line body with an empty `<rx>`, so every element gets its own line.
pub fn app_command_request(commands: &[&str]) -> String {
    let mut body = format!("{XML_DECLARATION}<tx>\n");
    for command in commands {
        body.push_str(&format!("<cmd id=\"1\">{}</cmd>\n", escape(command)));
    }
    body.push_str("</tx>\n");
    body
}

pub fn app_command_0300_request(name: &str, parameters: &[&str]) -> String {
    app_command_0300_commands_request(&[(name, parameters)])
}

/// Several `Get…` commands in one body; the receiver answers them in one `<rx>`.
pub fn app_command_0300_commands_request(commands: &[(&str, &[&str])]) -> String {
    let mut body = format!("{XML_DECLARATION}<tx>\n");
    for (name, parameters) in commands {
        body.push_str(&format!(
            "<cmd id=\"3\">\n<name>{}</name>\n<list>\n",
            escape(name)
        ));
        for parameter in *parameters {
            body.push_str(&format!("<param name=\"{}\"/>\n", escape(parameter)));
        }
        body.push_str("</list>\n</cmd>\n");
    }
    body.push_str("</tx>\n");
    body
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The children of `<rx>`; an `<error>N</error>` reply becomes `DeviceReported`.
pub fn parse_app_command_response(xml: &str) -> Result<Vec<XmlElement>, ProtocolError> {
    let root = parse_xml_tree(xml)?;
    if let Some(error) = root.child(ERROR_ELEMENT) {
        let raw = error.text.clone().unwrap_or_default();
        let code = raw
            .parse::<u32>()
            .map_err(|_| ProtocolError::Unreadable { raw })?;
        return Err(ProtocolError::DeviceReported { code });
    }
    Ok(root.children)
}
