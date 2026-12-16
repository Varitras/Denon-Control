use std::io::{self, Write};

use denon_core::{LibraryItemKind, LibraryPage};
use serde::Serialize;

use super::layout::{LABEL_GAP, one_line, write_json};

const NO_ENTRIES: &str = "No entries";
use super::media::{CONFIRMED, PlaybackResultJson};

#[derive(Serialize)]
pub(super) struct LibraryEntryJson<'a> {
    pub(super) number: usize,
    pub(super) name: &'a str,
    pub(super) kind: &'static str,
}

#[derive(Serialize)]
pub(super) struct LibraryPageJson<'a> {
    pub(super) items: Vec<LibraryEntryJson<'a>>,
    pub(super) total: usize,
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
    let entries: Vec<(&str, &'static str)> = page
        .items
        .iter()
        .map(|item| (item.name.as_str(), kind_name(item.kind)))
        .collect();
    write_numbered(stdout, &entries, page.total, NO_ENTRIES, json)
}

/// One numbered line per `(name, kind)`; what HEOS has beyond them is counted, not listed.
pub(super) fn write_numbered(
    stdout: &mut impl Write,
    entries: &[(&str, &'static str)],
    total: usize,
    empty: &str,
    json: bool,
) -> io::Result<()> {
    if json {
        let items = entries
            .iter()
            .enumerate()
            .map(|(index, (name, kind))| LibraryEntryJson {
                number: index + 1,
                name,
                kind,
            })
            .collect();
        return write_json(stdout, &LibraryPageJson { items, total });
    }
    if entries.is_empty() && total == 0 {
        return writeln!(stdout, "{empty}");
    }
    let width = entries.len().to_string().len();
    for (index, (name, _)) in entries.iter().enumerate() {
        let number = index + 1;
        let name = one_line(name);
        writeln!(stdout, "{number:>width$}{LABEL_GAP}{name}")?;
    }
    let more = total.saturating_sub(entries.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The first page held only entries that cannot be played, with more behind it.
    #[test]
    fn a_page_without_usable_entries_counts_those_left_instead_of_saying_empty() {
        let mut written = Vec::new();
        let page = LibraryPage {
            items: Vec::new(),
            total: 20,
        };
        write_library_page(&mut written, &page, false).unwrap();
        assert_eq!(String::from_utf8(written).unwrap(), "+ 20 more\n");
    }
}
