use std::io::{self, Write};

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct DeviceLine {
    pub name: String,
    pub host: String,
}

#[derive(Debug, Serialize)]
pub struct DevicesReport {
    pub configuration: String,
    pub devices: Vec<DeviceLine>,
}

impl DevicesReport {
    pub fn write_text(&self, stdout: &mut impl Write) -> io::Result<()> {
        for device in &self.devices {
            writeln!(stdout, "{}  {}", device.name, device.host)?;
        }
        writeln!(stdout, "configuration: {}", self.configuration)
    }
}

pub fn write_json(stdout: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *stdout, value)?;
    writeln!(stdout)
}
