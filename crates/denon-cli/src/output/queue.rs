use std::io::{self, Write};

use denon_core::{QueueCommand, QueueEntry};
use serde::Serialize;

use super::layout::{LABEL_GAP, one_line, write_json};
use super::media::{CONFIRMED, PlaybackResultJson};

const EMPTY_QUEUE: &str = "The queue is empty";
const TITLE_SEPARATOR: &str = " – ";

#[derive(Serialize)]
struct QueueEntryJson<'a> {
    number: i64,
    song: Option<&'a str>,
    artist: Option<&'a str>,
    album: Option<&'a str>,
}

/// One line per entry, numbered by its qid: the number the edit commands take.
pub fn write_queue(stdout: &mut impl Write, entries: &[QueueEntry], json: bool) -> io::Result<()> {
    if json {
        let items: Vec<QueueEntryJson> = entries
            .iter()
            .map(|entry| QueueEntryJson {
                number: entry.queue_id,
                song: entry.song.as_deref(),
                artist: entry.artist.as_deref(),
                album: entry.album.as_deref(),
            })
            .collect();
        return write_json(stdout, &items);
    }
    if entries.is_empty() {
        return writeln!(stdout, "{EMPTY_QUEUE}");
    }
    let width = entries
        .iter()
        .map(|entry| entry.queue_id.to_string().len())
        .max()
        .unwrap_or_default();
    for entry in entries {
        let title: Vec<&str> = [entry.song.as_deref(), entry.artist.as_deref()]
            .into_iter()
            .flatten()
            .collect();
        let title = title.join(TITLE_SEPARATOR);
        let number = entry.queue_id;
        writeln!(stdout, "{number:>width$}{LABEL_GAP}{}", one_line(&title))?;
    }
    Ok(())
}

pub fn write_queue_result(
    stdout: &mut impl Write,
    device: &str,
    command: &QueueCommand,
    json: bool,
) -> io::Result<()> {
    let done = command_text(command);
    let done = one_line(&done);
    if json {
        let entry = PlaybackResultJson {
            device,
            command: &done,
            result: CONFIRMED,
        };
        return write_json(stdout, &entry);
    }
    writeln!(stdout, "HEOS queue: {done} ({CONFIRMED})")
}

fn command_text(command: &QueueCommand) -> String {
    match command {
        QueueCommand::Play { queue_id } => format!("play {queue_id}"),
        QueueCommand::Remove { queue_id } => format!("remove {queue_id}"),
        QueueCommand::Move { queue_id, to } => format!("move {queue_id} to {to}"),
        QueueCommand::Clear => "clear".to_owned(),
        QueueCommand::Save { name } => format!("save {name}"),
    }
}
