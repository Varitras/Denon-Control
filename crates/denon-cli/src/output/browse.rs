//! Search hits of a HEOS music source, numbered like the library lists.

use std::io::{self, Write};

use denon_core::{BrowseEntryKind, BrowsePage};

use super::library::write_numbered;

const NO_HITS: &str = "No hits";

fn kind_name(kind: BrowseEntryKind) -> &'static str {
    match kind {
        BrowseEntryKind::Container => "folder",
        BrowseEntryKind::Server => "server",
        BrowseEntryKind::Station => "station",
        BrowseEntryKind::Track => "track",
        BrowseEntryKind::Album => "album",
        BrowseEntryKind::Playlist => "playlist",
        BrowseEntryKind::Artist => "artist",
        BrowseEntryKind::Other => "other",
    }
}

pub fn write_browse_page(stdout: &mut impl Write, page: &BrowsePage, json: bool) -> io::Result<()> {
    let entries: Vec<(&str, &'static str)> = page
        .entries
        .iter()
        .map(|entry| (entry.name.as_str(), kind_name(entry.kind)))
        .collect();
    write_numbered(stdout, &entries, page.total, NO_HITS, json)
}
