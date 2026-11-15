//! The HEOS library as the library dialog shows it: read when asked, since HEOS sends no
//! reliable event when it changes.

use denon_core::{Error, LibraryItem, LibraryPage, LibrarySection};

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

/// What a library action asks of HEOS; the bridge makes the matching handle call.
#[derive(Debug, Clone, PartialEq)]
pub enum LibraryChange {
    Play {
        item: LibraryItem,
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
    use crate::model::action::Action;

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
