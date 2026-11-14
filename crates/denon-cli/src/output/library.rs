use std::io::{self, Write};

use denon_core::{LibraryItemKind, LibraryPage};
use serde::Serialize;

use super::layout::{LABEL_GAP, one_line, write_json};
use super::media::{CONFIRMED, PlaybackResultJson};

#[derive(Serialize)]
struct LibraryEntryJson<'a> {
    number: usize,
    name: &'a str,
    kind: &'static str,
}

#[derive(Serialize)]
struct LibraryPageJson<'a> {
    items: Vec<LibraryEntryJson<'a>>,
    total: usize,
}

fn kind_name(kind: LibraryItemKind) -> &'static str {
    match kind {
        LibraryItemKind::Station => "station",
        LibraryItemKind::Track => "track",
        LibraryItemKind::Playlist => "playlist",
    }
}

/// One numbered line per entry; what HEOS has beyond the page is counted, not listed.
pub fn write_library_page(
    stdout: &mut impl Write,
    page: &LibraryPage,
    json: bool,
) -> io::Result<()> {
    if json {
        let items = page
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| LibraryEntryJson {
                number: index + 1,
                name: &item.name,
                kind: kind_name(item.kind),
            })
            .collect();
        let report = LibraryPageJson {
            items,
            total: page.total,
        };
        return write_json(stdout, &report);
    }
    if page.items.is_empty() {
        return writeln!(stdout, "No entries");
    }
    let width = page.items.len().to_string().len();
    for (index, item) in page.items.iter().enumerate() {
        let number = index + 1;
        let name = one_line(&item.name);
        writeln!(stdout, "{number:>width$}{LABEL_GAP}{name}")?;
    }
    let more = page.total.saturating_sub(page.items.len());
    if more > 0 {
        writeln!(stdout, "+ {more} more")?;
    }
    Ok(())
}

pub fn write_library_result(
    stdout: &mut impl Write,
    device: &str,
    done: &str,
    json: bool,
) -> io::Result<()> {
    let done = one_line(done);
    if json {
        let entry = PlaybackResultJson {
            device,
            command: &done,
            result: CONFIRMED,
        };
        return write_json(stdout, &entry);
    }
    writeln!(stdout, "HEOS library: {done} ({CONFIRMED})")
}
