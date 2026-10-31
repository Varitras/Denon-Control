use std::io::{self, Write};

use denon_core::HeosPlayer;
use serde::Serialize;

use super::layout::{LABEL_GAP, one_line, write_json};

#[derive(Debug, Serialize)]
pub struct PlayerReport {
    name: String,
    model: String,
    ip: String,
    pid: i64,
    version: String,
}

impl From<&HeosPlayer> for PlayerReport {
    fn from(player: &HeosPlayer) -> Self {
        Self {
            name: player.name.clone(),
            model: player.model.clone(),
            ip: player.ip.clone(),
            pid: player.pid,
            version: player.version.clone(),
        }
    }
}

pub fn write_players(
    stdout: &mut impl Write,
    players: &[HeosPlayer],
    json: bool,
) -> io::Result<()> {
    let reports: Vec<PlayerReport> = players.iter().map(PlayerReport::from).collect();
    if json {
        return write_json(stdout, &reports);
    }
    if reports.is_empty() {
        return writeln!(stdout, "No receivers found");
    }
    for player in &reports {
        writeln!(
            stdout,
            "{}{LABEL_GAP}{}{LABEL_GAP}{}",
            one_line(&player.name),
            one_line(&player.model),
            one_line(&player.ip)
        )?;
    }
    Ok(())
}
