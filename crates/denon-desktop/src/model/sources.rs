//! The Sources tab of the library dialog: HEOS music sources browsed and searched on demand.

use denon_core::{
    BrowseEntry, BrowseLocation, BrowsePage, Error, MusicSource, QueueMode, SearchCriterion,
};

use super::action::Action;
use super::library::LibraryQuestion;

/// One read the tab asks for; its answer only shows while the tab still shows that read.
#[derive(Debug, Clone, PartialEq)]
pub enum SourcesRead {
    List,
    Level {
        location: BrowseLocation,
        start: usize,
    },
    Search {
        /// The level the search started from; back returns to it.
        location: BrowseLocation,
        criterion: SearchCriterion,
        text: String,
        start: usize,
    },
}

impl SourcesRead {
    /// A source's top level also brings its search criteria: search is offered per source.
    pub fn reads_criteria(&self) -> bool {
        matches!(self, Self::Level { location, start: 0 } if location.containers.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SourcesAnswer {
    Sources(Vec<MusicSource>),
    Page(BrowsePage),
    TopLevel {
        page: BrowsePage,
        criteria: Vec<SearchCriterion>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadState {
    Reading,
    Read,
    Failed(SourcesFailure),
}

/// A refused service and a signed-out account each have a sentence the user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourcesFailure {
    ServiceRefused,
    SignedOut,
    Other,
}

impl From<&Error> for SourcesFailure {
    fn from(error: &Error) -> Self {
        match error {
            Error::HeosServiceUnavailable(_) => Self::ServiceRefused,
            Error::HeosSignedOut(_) => Self::SignedOut,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SourcesView {
    Sources {
        sources: Vec<MusicSource>,
        state: ReadState,
    },
    Level {
        location: BrowseLocation,
        entries: Vec<BrowseEntry>,
        total: usize,
        /// The source's search criteria, kept on every level of it.
        criteria: Vec<SearchCriterion>,
        state: ReadState,
    },
    Search {
        location: BrowseLocation,
        criterion: SearchCriterion,
        text: String,
        entries: Vec<BrowseEntry>,
        total: usize,
        criteria: Vec<SearchCriterion>,
        state: ReadState,
    },
}

impl SourcesView {
    /// A fresh view for `read`, empty until its answer arrives.
    pub fn reading(read: &SourcesRead) -> Self {
        Self::started(read, Vec::new())
    }

    fn started(read: &SourcesRead, criteria: Vec<SearchCriterion>) -> Self {
        match read {
            SourcesRead::List => Self::Sources {
                sources: Vec::new(),
                state: ReadState::Reading,
            },
            SourcesRead::Level { location, .. } => Self::Level {
                location: location.clone(),
                entries: Vec::new(),
                total: 0,
                criteria,
                state: ReadState::Reading,
            },
            SourcesRead::Search {
                location,
                criterion,
                text,
                ..
            } => Self::Search {
                location: location.clone(),
                criterion: criterion.clone(),
                text: text.clone(),
                entries: Vec::new(),
                total: 0,
                criteria,
                state: ReadState::Reading,
            },
        }
    }

    pub fn state(&self) -> ReadState {
        match self {
            Self::Sources { state, .. }
            | Self::Level { state, .. }
            | Self::Search { state, .. } => *state,
        }
    }

    pub fn fail(&mut self, failure: SourcesFailure) {
        *self.state_mut() = ReadState::Failed(failure);
    }

    fn state_mut(&mut self) -> &mut ReadState {
        match self {
            Self::Sources { state, .. }
            | Self::Level { state, .. }
            | Self::Search { state, .. } => state,
        }
    }

    /// The criteria of the source shown, for a level or search started from here.
    fn criteria_of(&self, source_id: i64) -> Vec<SearchCriterion> {
        match self {
            Self::Level {
                location, criteria, ..
            }
            | Self::Search {
                location, criteria, ..
            } if location.source_id == source_id => criteria.clone(),
            _ => Vec::new(),
        }
    }

    /// Whether `read` is the read this view waits for: the same place, and for a next page the
    /// page right after the entries shown.
    fn awaits(&self, read: &SourcesRead) -> bool {
        match (self, read) {
            (Self::Sources { .. }, SourcesRead::List) => true,
            (
                Self::Level {
                    location, entries, ..
                },
                SourcesRead::Level {
                    location: wanted,
                    start,
                },
            ) => location == wanted && entries.len() == *start,
            (
                Self::Search {
                    location,
                    criterion,
                    text,
                    entries,
                    ..
                },
                SourcesRead::Search {
                    location: wanted,
                    criterion: wanted_criterion,
                    text: wanted_text,
                    start,
                },
            ) => {
                location == wanted
                    && criterion == wanted_criterion
                    && text == wanted_text
                    && entries.len() == *start
            }
            _ => false,
        }
    }

    fn take_page(&mut self, page: BrowsePage) {
        if let Self::Level { entries, total, .. } | Self::Search { entries, total, .. } = self {
            entries.extend(page.entries);
            *total = page.total;
        }
    }
}

/// Marks `read` as running: a next page keeps the entries shown, anything else starts afresh.
pub fn begin_read(view: &mut Option<SourcesView>, read: &SourcesRead) {
    let continues = view.as_ref().is_some_and(|shown| shown.awaits(read));
    if let (true, Some(shown)) = (continues, view.as_mut()) {
        *shown.state_mut() = ReadState::Reading;
        return;
    }
    let source_id = match read {
        SourcesRead::List => None,
        SourcesRead::Level { location, .. } | SourcesRead::Search { location, .. } => {
            Some(location.source_id)
        }
    };
    let criteria = source_id
        .and_then(|source_id| view.as_ref().map(|shown| shown.criteria_of(source_id)))
        .unwrap_or_default();
    *view = Some(SourcesView::started(read, criteria));
}

/// Shows the answer to `read`; an answer for a place no longer shown is dropped.
pub fn apply_answer(
    view: &mut Option<SourcesView>,
    read: &SourcesRead,
    result: Result<SourcesAnswer, Error>,
) {
    let Some(shown) = view.as_mut().filter(|shown| shown.awaits(read)) else {
        return;
    };
    let answer = match result {
        Ok(answer) => answer,
        Err(error) => {
            shown.fail(SourcesFailure::from(&error));
            return;
        }
    };
    match answer {
        SourcesAnswer::Sources(read_sources) => {
            if let SourcesView::Sources { sources, .. } = shown {
                *sources = read_sources
                    .into_iter()
                    .filter(MusicSource::is_browsable)
                    .collect();
            }
        }
        SourcesAnswer::Page(page) => shown.take_page(page),
        SourcesAnswer::TopLevel {
            page,
            criteria: read_criteria,
        } => {
            if let SourcesView::Level { criteria, .. } = shown {
                *criteria = read_criteria;
            }
            shown.take_page(page);
        }
    }
    *shown.state_mut() = ReadState::Read;
}

/// What a click on an entry does: a container opens, anything else plays; off the HEOS source
/// the user is asked to switch first.
#[derive(Debug, Clone, PartialEq)]
pub enum SourcesClick {
    Open(BrowseLocation),
    Play(Action),
    Ask(LibraryQuestion),
}

impl SourcesClick {
    /// Albums and folders open on click although they play too; the "…" menu plays them.
    pub fn of(location: &BrowseLocation, entry: &BrowseEntry, on_heos: bool) -> Self {
        if let Some(opened) = location.entered(entry) {
            return Self::Open(opened);
        }
        Self::queue(entry, QueueMode::PlayNow, on_heos)
    }

    pub fn queue(entry: &BrowseEntry, mode: QueueMode, on_heos: bool) -> Self {
        if !on_heos {
            return Self::Ask(LibraryQuestion::SwitchAndPlayEntry {
                entry: entry.clone(),
                mode,
            });
        }
        Self::Play(Action::PlayBrowseEntry {
            entry: entry.clone(),
            mode,
            switch_to_net: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{
        BrowseContainer, BrowseEntry, BrowseEntryKind, BrowseLocation, BrowsePage, LibraryIds,
        QueueMode,
    };

    use super::*;
    use crate::model::action::Action;
    use crate::model::library::LibraryQuestion;

    fn tunein() -> BrowseLocation {
        BrowseLocation::source(3, "TuneIn")
    }

    fn entry(name: &str, kind: BrowseEntryKind, container: bool, playable: bool) -> BrowseEntry {
        BrowseEntry {
            name: name.to_owned(),
            kind,
            ids: LibraryIds {
                source_id: 3,
                container_id: Some(format!("{name}-id")),
                media_id: Some("s1".to_owned()),
                preset: None,
            },
            playable,
            container,
        }
    }

    fn station() -> BrowseEntry {
        entry("CNBC", BrowseEntryKind::Station, false, true)
    }

    #[test]
    fn a_container_click_opens_it() {
        let folder = entry("Trending", BrowseEntryKind::Container, true, false);
        assert_eq!(
            SourcesClick::of(&tunein(), &folder, true),
            SourcesClick::Open(tunein().opened(BrowseContainer {
                id: "Trending-id".to_owned(),
                name: "Trending".to_owned(),
            }))
        );
    }

    /// Albums and folders both open and play (USB stick, 2026-11-15): a click opens, the menu plays.
    #[test]
    fn a_playable_container_opens_on_click() {
        let album = entry("Album 1", BrowseEntryKind::Album, true, true);
        assert!(matches!(
            SourcesClick::of(&tunein(), &album, true),
            SourcesClick::Open(_)
        ));
    }

    #[test]
    fn an_entry_off_net_asks_before_playing() {
        assert_eq!(
            SourcesClick::of(&tunein(), &station(), false),
            SourcesClick::Ask(LibraryQuestion::SwitchAndPlayEntry {
                entry: station(),
                mode: QueueMode::PlayNow,
            })
        );
        assert_eq!(
            SourcesClick::of(&tunein(), &station(), true),
            SourcesClick::Play(Action::PlayBrowseEntry {
                entry: station(),
                mode: QueueMode::PlayNow,
                switch_to_net: false,
            })
        );
    }

    #[test]
    fn a_menu_choice_queues_with_its_mode() {
        let song = entry("Song 1", BrowseEntryKind::Track, false, true);
        assert_eq!(
            SourcesClick::queue(&song, QueueMode::AddToEnd, true),
            SourcesClick::Play(Action::PlayBrowseEntry {
                entry: song.clone(),
                mode: QueueMode::AddToEnd,
                switch_to_net: false,
            })
        );
    }

    fn level_page(names: &[&str], start: usize, total: usize) -> BrowsePage {
        BrowsePage {
            entries: names
                .iter()
                .map(|name| entry(name, BrowseEntryKind::Station, false, true))
                .collect(),
            start,
            total,
        }
    }

    #[test]
    fn load_more_appends_the_next_page() {
        let read = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&read));
        apply_answer(
            &mut view,
            &read,
            Ok(SourcesAnswer::Page(level_page(&["A", "B"], 0, 3))),
        );
        let more = SourcesRead::Level {
            location: tunein(),
            start: 2,
        };
        apply_answer(
            &mut view,
            &more,
            Ok(SourcesAnswer::Page(level_page(&["C"], 2, 3))),
        );
        let Some(SourcesView::Level { entries, total, .. }) = &view else {
            panic!("a level: {view:?}");
        };
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!((names, *total), (vec!["A", "B", "C"], 3));
    }

    #[test]
    fn a_late_answer_for_a_level_left_is_dropped() {
        let left = SourcesRead::Level {
            location: tunein().opened(BrowseContainer {
                id: "deep".to_owned(),
                name: "Deep".to_owned(),
            }),
            start: 0,
        };
        let shown = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&shown));
        apply_answer(
            &mut view,
            &left,
            Ok(SourcesAnswer::Page(level_page(&["Late"], 0, 1))),
        );
        assert!(matches!(
            &view,
            Some(SourcesView::Level { state: ReadState::Reading, entries, .. }) if entries.is_empty()
        ));
    }

    #[test]
    fn a_refusing_service_shows_as_refused() {
        let read = SourcesRead::Level {
            location: BrowseLocation::source(13, "Amazon"),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&read));
        let refused = denon_core::Error::HeosServiceUnavailable("System error".to_owned());
        apply_answer(&mut view, &read, Err(refused));
        assert!(matches!(
            &view,
            Some(SourcesView::Level {
                state: ReadState::Failed(SourcesFailure::ServiceRefused),
                ..
            })
        ));
    }
}
