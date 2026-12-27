//! The HEOS library as the library window shows it: read when asked, since HEOS sends no
//! reliable event when it changes.

use denon_core::{BrowseEntry, Error, LibraryItem, LibraryPage, LibrarySection, QueueMode};

use super::action::Action;

#[derive(Debug, Clone, PartialEq)]
pub enum LibraryView {
    Reading(LibrarySection),
    Read(LibrarySection, LibraryPage),
    Failed(LibrarySection, LibraryFailure),
}

impl LibraryView {
    pub fn section(&self) -> LibrarySection {
        match self {
            Self::Reading(section) | Self::Read(section, _) | Self::Failed(section, _) => *section,
        }
    }
}

/// A signed-out account is the one failure the user can fix: in the HEOS app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LibraryFailure {
    SignedOut,
    Other,
}

impl From<&Error> for LibraryFailure {
    fn from(error: &Error) -> Self {
        match error {
            Error::HeosSignedOut(_) => Self::SignedOut,
            _ => Self::Other,
        }
    }
}

/// A station's name and what HEOS adds to it in brackets, such as "Radio One (Jazz)". Only for
/// stations: a track's brackets belong to its title.
pub fn station_name_and_genre(name: &str) -> (&str, Option<&str>) {
    let parts = name
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        // Brackets within the brackets: no telling where the genre starts.
        .filter(|(station, genre)| {
            !station.trim().is_empty() && !genre.trim().is_empty() && !genre.contains(')')
        });
    match parts {
        Some((station, genre)) => (station, Some(genre)),
        None => (name, None),
    }
}

/// Asked before the request goes out: switching the source and removing a favourite change
/// more than the window shows.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryQuestion {
    SwitchAndPlay(LibraryItem),
    SwitchAndPlayEntry { entry: BrowseEntry, mode: QueueMode },
    Remove(LibraryItem),
}

impl LibraryQuestion {
    pub fn action(self) -> Action {
        match self {
            Self::SwitchAndPlay(item) => Action::PlayLibraryItem {
                item,
                switch_to_net: true,
            },
            Self::SwitchAndPlayEntry { entry, mode } => Action::PlayBrowseEntry {
                entry,
                mode,
                switch_to_net: true,
            },
            Self::Remove(item) => Action::RemoveFavourite(item),
        }
    }
}

/// What clicking an entry does: on the HEOS source it plays, otherwise the user is asked to
/// switch first.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryClick {
    Play(Action),
    Ask(LibraryQuestion),
}

impl LibraryClick {
    pub fn of(item: &LibraryItem, on_heos: bool) -> Self {
        if !on_heos {
            return Self::Ask(LibraryQuestion::SwitchAndPlay(item.clone()));
        }
        Self::Play(Action::PlayLibraryItem {
            item: item.clone(),
            switch_to_net: false,
        })
    }
}

/// What a library action asks of HEOS; the bridge makes the matching handle call.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryChange {
    Play {
        item: LibraryItem,
        switch_to_net: bool,
    },
    PlayBrowseEntry {
        entry: BrowseEntry,
        mode: QueueMode,
        switch_to_net: bool,
    },
    AddFavourite,
    RemoveFavourite(LibraryItem),
}

impl LibraryChange {
    /// The favourites list differs afterwards, so a shown list is read again.
    pub fn changes_favourites(&self) -> bool {
        matches!(self, Self::AddFavourite | Self::RemoveFavourite(_))
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{LibraryIds, LibraryItemKind};

    use super::*;

    fn morning() -> LibraryItem {
        LibraryItem {
            name: "Morning".to_owned(),
            kind: LibraryItemKind::Station,
            ids: LibraryIds {
                source_id: 1028,
                container_id: None,
                media_id: Some("s1".to_owned()),
                preset: Some(1),
            },
            image_url: None,
        }
    }

    #[test]
    fn a_stations_genre_is_what_its_last_brackets_hold() {
        for (name, parts) in [
            ("Radio One (Jazz)", ("Radio One", Some("Jazz"))),
            ("One (HD) (Jazz)", ("One (HD)", Some("Jazz"))),
            ("Radio One", ("Radio One", None)),
            ("(Jazz)", ("(Jazz)", None)),
            ("One ( )", ("One ( )", None)),
            ("One (A (B))", ("One (A (B))", None)),
        ] {
            assert_eq!(station_name_and_genre(name), parts, "{name}");
        }
    }

    #[test]
    fn an_entry_off_net_asks_before_playing() {
        assert_eq!(
            LibraryClick::of(&morning(), false),
            LibraryClick::Ask(LibraryQuestion::SwitchAndPlay(morning()))
        );
    }

    #[test]
    fn an_entry_on_net_plays_at_once() {
        let play = Action::PlayLibraryItem {
            item: morning(),
            switch_to_net: false,
        };
        assert_eq!(LibraryClick::of(&morning(), true), LibraryClick::Play(play));
    }
}
