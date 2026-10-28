use std::io::{self, Write};

use std::time::Duration;

use denon_core::{NowPlaying, PlayMode, PlayState, PlaybackCommand, Progress, Repeat};
use serde::Serialize;

use super::layout::{Rows, or_unknown, row, write_json, write_rows};

#[derive(Debug, Serialize)]
pub struct NowPlayingReport {
    song: Option<String>,
    artist: Option<String>,
    album: Option<String>,
    station: Option<String>,
    source_id: Option<i64>,
    source: Option<String>,
}

impl From<&NowPlaying> for NowPlayingReport {
    fn from(playing: &NowPlaying) -> Self {
        Self {
            song: playing.song.clone(),
            artist: playing.artist.clone(),
            album: playing.album.clone(),
            station: playing.station.clone(),
            source_id: playing.source_id,
            source: playing.source_name.clone(),
        }
    }
}

impl NowPlayingReport {
    pub(super) fn rows(&self) -> Rows {
        vec![
            row("Song", or_unknown(self.song.clone())),
            row("Artist", or_unknown(self.artist.clone())),
            row("Album", or_unknown(self.album.clone())),
            row("Station", or_unknown(self.station.clone())),
            row("Source", or_unknown(self.source.clone())),
            row(
                "Source id",
                or_unknown(self.source_id.map(|identifier| identifier.to_string())),
            ),
        ]
    }
}

/// `None` is the main zone playing no HEOS source: JSON `null`, text a plain statement.
pub fn write_now_playing(
    stdout: &mut impl Write,
    playing: Option<&NowPlaying>,
    json: bool,
) -> io::Result<()> {
    let report = playing.map(NowPlayingReport::from);
    if json {
        return write_json(stdout, &report);
    }
    match report {
        Some(report) => write_rows(stdout, &report.rows()),
        None => writeln!(stdout, "Nothing playing"),
    }
}

const SECONDS_PER_MINUTE: u64 = 60;
/// HEOS confirmed the command with its reply.
const CONFIRMED: &str = "confirmed";

#[derive(Serialize)]
struct PlaybackResultJson<'a> {
    device: &'a str,
    command: &'a str,
    result: &'a str,
}

fn playback_command_text(command: PlaybackCommand) -> String {
    match command {
        PlaybackCommand::Play => "play".to_owned(),
        PlaybackCommand::Pause => "pause".to_owned(),
        PlaybackCommand::Stop => "stop".to_owned(),
        PlaybackCommand::Next => "next".to_owned(),
        PlaybackCommand::Previous => "previous".to_owned(),
        PlaybackCommand::SetRepeat(repeat) => format!("repeat {}", repeat_name(repeat)),
        PlaybackCommand::SetShuffle(on) => format!("shuffle {}", if on { "on" } else { "off" }),
    }
}

pub fn write_playback_result(
    stdout: &mut impl Write,
    device: &str,
    command: PlaybackCommand,
    json: bool,
) -> io::Result<()> {
    let command = playback_command_text(command);
    if json {
        let entry = PlaybackResultJson {
            device,
            command: &command,
            result: CONFIRMED,
        };
        return write_json(stdout, &entry);
    }
    writeln!(stdout, "HEOS playback: {command} ({CONFIRMED})")
}

pub(super) fn playback_state_name(state: &PlayState) -> &str {
    match state {
        PlayState::Play => "play",
        PlayState::Pause => "pause",
        PlayState::Stop => "stop",
        PlayState::Unknown(raw) => raw,
    }
}

pub(super) fn repeat_name(repeat: Repeat) -> &'static str {
    match repeat {
        Repeat::Off => "off",
        Repeat::All => "all",
        Repeat::One => "one",
    }
}

pub(super) fn playback_mode_text(mode: PlayMode) -> String {
    let shuffle = if mode.shuffle { "on" } else { "off" };
    format!("repeat {}, shuffle {shuffle}", repeat_name(mode.repeat))
}

fn minutes_and_seconds(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{}:{:02}",
        seconds / SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE
    )
}

/// `m:ss / m:ss`, or `m:ss` alone when HEOS reports no duration (a station).
pub(super) fn progress_text(progress: Progress) -> String {
    let position = minutes_and_seconds(progress.position);
    match progress.duration {
        Some(duration) => format!("{position} / {}", minutes_and_seconds(duration)),
        None => position,
    }
}
