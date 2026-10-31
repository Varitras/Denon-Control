use std::io::{self, Write};

use denon_core::FoundReceiver;
use denon_core::files::configuration_snippet;
use serde::Serialize;

use super::layout::{LABEL_GAP, one_line, write_json};

/// No MAC address: it identifies a device on the network and belongs only in the
/// `config.toml` text the user asked for.
#[derive(Debug, Serialize)]
pub struct FoundReceiverReport {
    name: String,
    model: String,
    host: String,
}

impl From<&FoundReceiver> for FoundReceiverReport {
    fn from(receiver: &FoundReceiver) -> Self {
        Self {
            name: receiver.name.clone(),
            model: receiver.model.clone(),
            host: receiver.host.clone(),
        }
    }
}

pub fn write_found_receivers(
    stdout: &mut impl Write,
    found: &[FoundReceiver],
    json: bool,
) -> io::Result<()> {
    if json {
        let reports: Vec<FoundReceiverReport> =
            found.iter().map(FoundReceiverReport::from).collect();
        return write_json(stdout, &reports);
    }
    if found.is_empty() {
        return writeln!(stdout, "No receivers found");
    }
    for receiver in found {
        writeln!(
            stdout,
            "{}{LABEL_GAP}{}{LABEL_GAP}{}",
            one_line(&receiver.name),
            one_line(&receiver.model),
            one_line(&receiver.host)
        )?;
    }
    writeln!(
        stdout,
        "
Add to config.toml:"
    )?;
    write!(stdout, "{}", configuration_snippet(found))
}
