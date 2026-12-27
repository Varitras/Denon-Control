//! The Sources tab of the library dialog: HEOS music sources browsed and searched on demand.

use denon_core::{
    BrowseEntry, BrowseEntryKind, BrowseLocation, BrowsePage, Error, MusicSource, QueueMode,
    SearchCriterion,
};

use super::action::Action;
use super::library::LibraryQuestion;

/// Longer paths lose their outer names: the innermost level is the one the user looks at.
const PATH_MAXIMUM_CHARACTERS: usize = 60;
const PATH_SEPARATOR: &str = " › ";
const PATH_SHORTENED: &str = "…";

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
    fn starting_at(mut self, first: usize) -> Self {
        if let Self::Level { start, .. } | Self::Search { start, .. } = &mut self {
            *start = first;
        }
        self
    }

    fn start(&self) -> usize {
        match self {
            Self::List => 0,
            Self::Level { start, .. } | Self::Search { start, .. } => *start,
        }
    }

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

impl SourcesAnswer {
    /// The place of the page's first entry; the list of sources has no pages.
    fn start(&self) -> usize {
        match self {
            Self::Sources(_) => 0,
            Self::Page(page) | Self::TopLevel { page, .. } => page.start,
        }
    }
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
        /// HEOS's place for the next page.
        next: usize,
        /// Usable entries HEOS has after those shown.
        remaining: usize,
        /// The source's search criteria, kept on every level of it.
        criteria: Vec<SearchCriterion>,
        state: ReadState,
    },
    Search {
        location: BrowseLocation,
        criterion: SearchCriterion,
        text: String,
        entries: Vec<BrowseEntry>,
        next: usize,
        remaining: usize,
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
                next: 0,
                remaining: 0,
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
                next: 0,
                remaining: 0,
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

    pub fn has_failed(&self) -> bool {
        matches!(self.state(), ReadState::Failed(_))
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

    /// The read that shows the same place again from its first entry.
    pub fn again(&self) -> SourcesRead {
        match self {
            Self::Sources { .. } => SourcesRead::List,
            Self::Level { location, .. } => SourcesRead::Level {
                location: location.clone(),
                start: 0,
            },
            Self::Search {
                location,
                criterion,
                text,
                ..
            } => SourcesRead::Search {
                location: location.clone(),
                criterion: criterion.clone(),
                text: text.clone(),
                start: 0,
            },
        }
    }

    /// One step out: a search returns to its level, a top level to the list of sources.
    pub fn back(&self) -> Option<SourcesRead> {
        let location = match self {
            Self::Sources { .. } => return None,
            Self::Search { location, .. } => Some(location.clone()),
            Self::Level { location, .. } => location.back(),
        };
        let read = location.map_or(SourcesRead::List, |location| SourcesRead::Level {
            location,
            start: 0,
        });
        Some(read)
    }

    /// The next page once no read runs and HEOS reported more; after a failed next page it
    /// asks for that page again, the entries shown stay.
    pub fn more(&self) -> Option<SourcesRead> {
        let (next, remaining) = match self {
            Self::Sources { .. } => return None,
            Self::Level {
                next, remaining, ..
            }
            | Self::Search {
                next, remaining, ..
            } => (*next, *remaining),
        };
        if self.state() == ReadState::Reading || remaining == 0 {
            return None;
        }
        Some(self.again().starting_at(next))
    }

    /// The path line: source and levels, and a search's text.
    pub fn path(&self) -> String {
        let (location, search) = match self {
            Self::Sources { .. } => return String::new(),
            Self::Level { location, .. } => (location, None),
            Self::Search { location, text, .. } => (location, Some(format!("\"{text}\""))),
        };
        let mut names: Vec<&str> = location.names();
        names.extend(search.as_deref());
        path_line(&names)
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
    /// page at HEOS's place after the pages shown.
    fn awaits(&self, read: &SourcesRead) -> bool {
        match (self, read) {
            (Self::Sources { .. }, SourcesRead::List) => true,
            (
                Self::Level { location, next, .. },
                SourcesRead::Level {
                    location: wanted,
                    start,
                },
            ) => location == wanted && next == start,
            (
                Self::Search {
                    location,
                    criterion,
                    text,
                    next,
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
                    && next == start
            }
            _ => false,
        }
    }

    fn take_page(&mut self, page: BrowsePage) {
        let remaining_after = page.remaining();
        if let Self::Level {
            entries,
            next,
            remaining,
            ..
        }
        | Self::Search {
            entries,
            next,
            remaining,
            ..
        } = self
        {
            entries.extend(page.entries);
            *next = page.next;
            *remaining = remaining_after;
        }
    }
}

/// The names joined; a path too long for the dialog drops names at the front.
pub fn path_line(names: &[&str]) -> String {
    let whole = names.join(PATH_SEPARATOR);
    if whole.chars().count() <= PATH_MAXIMUM_CHARACTERS {
        return whole;
    }
    let mut kept = names;
    while kept.len() > 1 {
        kept = &kept[1..];
        let shortened = format!(
            "{PATH_SHORTENED}{PATH_SEPARATOR}{}",
            kept.join(PATH_SEPARATOR)
        );
        if shortened.chars().count() <= PATH_MAXIMUM_CHARACTERS {
            return shortened;
        }
    }
    format!(
        "{PATH_SHORTENED}{PATH_SEPARATOR}{}",
        kept.join(PATH_SEPARATOR)
    )
}

/// A station always plays at once; anything else playable also offers the queue modes.
pub fn offers_queue_modes(entry: &BrowseEntry) -> bool {
    entry.playable && entry.kind != BrowseEntryKind::Station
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
    // A reply without its range parses as starting at 0; appended as a later page, it would
    // list entries a second time.
    let (asked, answered) = (read.start(), answer.start());
    if answered != asked {
        tracing::warn!(asked, answered, "browse page from another place than asked");
        shown.fail(SourcesFailure::Other);
        return;
    }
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
            image_url: None,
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

    /// Albums and folders both open and play (measured with a USB stick): a click opens, the menu plays.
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
            next: start + names.len(),
            total,
        }
    }

    /// A next page that failed kept the entries shown, but Load more was gone until Refresh,
    /// which read everything again from the first page.
    #[test]
    fn a_failed_next_page_can_be_asked_again() {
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
        let next = view
            .as_ref()
            .and_then(SourcesView::more)
            .expect("load more");
        begin_read(&mut view, &next);
        let timeout = denon_core::Error::Connection("no reply".to_owned());
        apply_answer(&mut view, &next, Err(timeout));
        assert_eq!(view.as_ref().and_then(SourcesView::more), Some(next));
        let Some(SourcesView::Level { entries, .. }) = &view else {
            panic!("a level: {view:?}");
        };
        assert_eq!(entries.len(), 2);
    }

    /// One entry of the first page was left out: the next page starts after it, at 3.
    #[test]
    fn load_more_starts_where_heos_left_off() {
        let read = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&read));
        let mut first = level_page(&["A", "B"], 0, 4);
        first.next = 3;
        apply_answer(&mut view, &read, Ok(SourcesAnswer::Page(first)));
        let more = view.as_ref().and_then(SourcesView::more);
        let expected = SourcesRead::Level {
            location: tunein(),
            start: 3,
        };
        assert_eq!(more.as_ref(), Some(&expected));
        let second = level_page(&["D"], 3, 4);
        apply_answer(&mut view, &expected, Ok(SourcesAnswer::Page(second)));
        let Some(SourcesView::Level { entries, .. }) = &view else {
            panic!("a level: {view:?}");
        };
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["A", "B", "D"]);
        assert_eq!(view.as_ref().and_then(SourcesView::more), None);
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
        let Some(SourcesView::Level {
            entries, remaining, ..
        }) = &view
        else {
            panic!("a level: {view:?}");
        };
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!((names, *remaining), (vec!["A", "B", "C"], 0));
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

    /// A reply without its range parses as starting at 0; taken as the next page it would
    /// list the first entries a second time.
    #[test]
    fn a_next_page_from_another_place_is_not_appended() {
        let first = SourcesRead::Level {
            location: tunein(),
            start: 0,
        };
        let mut view = None;
        begin_read(&mut view, &first);
        let page = |start: usize, name: &str| BrowsePage {
            entries: vec![entry(name, BrowseEntryKind::Station, false, true)],
            start,
            next: start + 1,
            total: 2,
        };
        apply_answer(&mut view, &first, Ok(SourcesAnswer::Page(page(0, "One"))));
        let next = view
            .as_ref()
            .and_then(SourcesView::more)
            .expect("a next page");
        begin_read(&mut view, &next);
        apply_answer(&mut view, &next, Ok(SourcesAnswer::Page(page(0, "Two"))));
        let Some(SourcesView::Level { entries, state, .. }) = &view else {
            panic!("a level, got {view:?}");
        };
        assert_eq!(entries.len(), 1);
        assert_eq!(*state, ReadState::Failed(SourcesFailure::Other));
    }

    /// The log is shared with support material; what someone searched for is theirs.
    #[test]
    fn a_search_page_from_another_place_logs_no_search_text() {
        let first = SourcesRead::Search {
            location: BrowseLocation::source(3, "private-source"),
            criterion: SearchCriterion {
                id: 4,
                name: "Station".to_owned(),
                wildcard: false,
            },
            text: "private-text".to_owned(),
            start: 0,
        };
        let mut view = Some(SourcesView::reading(&first));
        let log = crate::captured_log::logged(|| {
            let page = level_page(&["A"], 7, 8);
            apply_answer(&mut view, &first, Ok(SourcesAnswer::Page(page)));
        });
        assert!(log.contains("browse page from another place"), "{log}");
        for part in ["private-text", "private-source"] {
            assert!(!log.contains(part), "{log}");
        }
    }
}
