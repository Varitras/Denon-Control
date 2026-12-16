//! The settings overview: what was read of the receiver's own printout of every setup value,
//! one page after the other while the window is open. It lives as long as the window.

use std::collections::BTreeSet;

use denon_core::{Error, OverviewArea, OverviewPage};

use crate::model::overview_cards::{Card, cards, source_names};
use crate::text::Text;

/// One entry of the window's area list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OverviewSection {
    #[default]
    Audio,
    Video,
    Inputs,
    Speakers,
    Network,
    General,
    ControlInterface,
}

impl OverviewSection {
    pub const ALL: [Self; 7] = [
        Self::Audio,
        Self::Video,
        Self::Inputs,
        Self::Speakers,
        Self::Network,
        Self::General,
        Self::ControlInterface,
    ];

    pub fn title(self) -> Text {
        match self {
            Self::Audio => Text::OverviewAudio,
            Self::Video => Text::OverviewVideo,
            Self::Inputs => Text::OverviewInputs,
            Self::Speakers => Text::OverviewSpeakers,
            Self::Network => Text::OverviewNetwork,
            Self::General => Text::OverviewGeneral,
            Self::ControlInterface => Text::OverviewControlInterface,
        }
    }

    /// The HEOS account is one line; it belongs to the network.
    fn areas(self) -> &'static [OverviewArea] {
        match self {
            Self::Audio => &[OverviewArea::Audio],
            Self::Video => &[OverviewArea::Video],
            Self::Inputs => &[OverviewArea::Inputs],
            Self::Speakers => &[OverviewArea::Speakers],
            Self::Network => &[OverviewArea::Network, OverviewArea::Account],
            Self::General => &[OverviewArea::General],
            Self::ControlInterface => &[OverviewArea::Advanced],
        }
    }
}

/// How far one section is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionState {
    /// The reads ended before its turn.
    NotRead,
    /// Read now, or waiting for its turn.
    Reading,
    Read,
    /// At least one of its pages could not be read.
    Failed,
}

#[derive(Clone, Debug)]
enum PageState {
    NotRead,
    Reading,
    Read(OverviewPage),
    Failed,
}

/// A page to ask the receiver for, and the round of reads it belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverviewRead {
    pub round: u64,
    pub area: OverviewArea,
}

#[derive(Clone, Debug, Default)]
pub struct SetupOverview {
    /// Counts on when the window closes and opens, so a late answer fits no later round.
    round: u64,
    /// Empty while the window is closed.
    pages: Vec<(OverviewArea, PageState)>,
    web_control_unreachable: bool,
}

impl SetupOverview {
    /// Starts reading every page anew; returns the first one to ask for, or `None` while the
    /// receiver cannot be read.
    pub fn start(&mut self, can_read: bool) -> Option<OverviewRead> {
        self.round += 1;
        self.web_control_unreachable = false;
        self.pages = OverviewArea::ALL
            .map(|area| (area, PageState::NotRead))
            .to_vec();
        self.next(can_read)
    }

    /// Takes the answer to `read`; returns the next page to ask for. An answer of an earlier
    /// round, or after the window closed, is dropped.
    pub fn answer(
        &mut self,
        read: OverviewRead,
        result: Result<OverviewPage, Error>,
        can_read: bool,
    ) -> Option<OverviewRead> {
        if read.round != self.round {
            return None;
        }
        let nothing_read = !self
            .pages
            .iter()
            .any(|(_, state)| matches!(state, PageState::Read(_)));
        let (_, state) = self.pages.iter_mut().find(|(area, _)| *area == read.area)?;
        match result {
            Ok(page) => *state = PageState::Read(page),
            // The receiver went away under the read: the page did not fail, it is still to come.
            Err(_) if !can_read => *state = PageState::NotRead,
            // Without one answer so far, Web Control was not found or does not answer: each
            // further page would wait for its time limit for nothing.
            Err(Error::Connection(_)) if nothing_read => {
                *state = PageState::NotRead;
                self.web_control_unreachable = true;
                return None;
            }
            Err(_) => *state = PageState::Failed,
        }
        self.next(can_read)
    }

    /// The window closed: nothing more is asked for.
    pub fn close(&mut self) {
        self.round += 1;
        self.pages.clear();
        self.web_control_unreachable = false;
    }

    fn next(&mut self, can_read: bool) -> Option<OverviewRead> {
        if !can_read {
            return None;
        }
        let (area, state) = self
            .pages
            .iter_mut()
            .find(|(_, state)| matches!(state, PageState::NotRead))?;
        *state = PageState::Reading;
        Some(OverviewRead {
            round: self.round,
            area: *area,
        })
    }

    pub fn is_reading(&self) -> bool {
        self.pages
            .iter()
            .any(|(_, state)| matches!(state, PageState::Reading))
    }

    /// How many sections are no longer read or waited for.
    pub fn finished_sections(&self) -> usize {
        let finished = |section: &OverviewSection| {
            matches!(
                self.section_state(*section),
                SectionState::Read | SectionState::Failed
            )
        };
        OverviewSection::ALL
            .iter()
            .filter(|section| finished(section))
            .count()
    }

    /// The reads ended because Web Control did not answer.
    pub fn web_control_unreachable(&self) -> bool {
        self.web_control_unreachable
    }

    pub fn section_state(&self, section: OverviewSection) -> SectionState {
        // The window is drawn once before the app starts its reads.
        if self.pages.is_empty() {
            return SectionState::Reading;
        }
        let holds = |wanted: fn(&PageState) -> bool| self.states(section).any(wanted);
        let waits = holds(|state| matches!(state, PageState::NotRead));
        if holds(|state| matches!(state, PageState::Reading)) || (waits && self.is_reading()) {
            return SectionState::Reading;
        }
        if holds(|state| matches!(state, PageState::Failed)) {
            return SectionState::Failed;
        }
        if waits {
            return SectionState::NotRead;
        }
        SectionState::Read
    }

    /// What was read of `section` so far. `reported_sources` are the names the receiver reports
    /// for its sources.
    pub fn cards(&self, section: OverviewSection, reported_sources: BTreeSet<String>) -> Vec<Card> {
        let inputs: Vec<&OverviewPage> = self.read_pages(OverviewSection::Inputs).collect();
        let sources = source_names(&inputs, reported_sources);
        cards(self.read_pages(section), &sources)
    }

    fn read_pages(&self, section: OverviewSection) -> impl Iterator<Item = &OverviewPage> {
        self.states(section).filter_map(|state| match state {
            PageState::Read(page) => Some(page),
            PageState::NotRead | PageState::Reading | PageState::Failed => None,
        })
    }

    fn states(&self, section: OverviewSection) -> impl Iterator<Item = &PageState> {
        self.pages
            .iter()
            .filter(move |(area, _)| section.areas().contains(area))
            .map(|(_, state)| state)
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{OverviewEntry, OverviewGroup};

    use super::*;
    use crate::model::overview_cards::testing::lines;

    fn page(label: &str) -> OverviewPage {
        let entry = OverviewEntry {
            label: label.to_owned(),
            indentation: 0,
            values: vec!["1".to_owned()],
        };
        let group = OverviewGroup {
            title: label.to_owned(),
            value_headings: Vec::new(),
            entries: vec![entry],
            groups: Vec::new(),
        };
        OverviewPage {
            groups: vec![group],
        }
    }

    fn cards_of(overview: &SetupOverview, section: OverviewSection) -> Vec<Card> {
        overview.cards(section, BTreeSet::new())
    }

    fn unreachable() -> Error {
        Error::Connection("refused".to_owned())
    }

    fn missing() -> Error {
        Error::Unsupported("no such page".to_owned())
    }

    /// Opened, with the pages up to and without `until` read.
    fn read_until(until: OverviewArea) -> (SetupOverview, OverviewRead) {
        let mut overview = SetupOverview::default();
        let mut read = overview.start(true).expect("the first page");
        while read.area != until {
            read = overview
                .answer(read, Ok(page("Setting")), true)
                .expect("the next page");
        }
        (overview, read)
    }

    #[test]
    fn the_pages_are_asked_for_one_after_the_other() {
        let mut overview = SetupOverview::default();
        let mut next = overview.start(true);
        for area in OverviewArea::ALL {
            let read = next.expect("a page to ask for");
            assert_eq!(read.area, area);
            assert!(overview.is_reading());
            next = overview.answer(read, Ok(page("Setting")), true);
        }
        assert_eq!(next, None);
        assert!(!overview.is_reading());
        for section in OverviewSection::ALL {
            assert_eq!(overview.section_state(section), SectionState::Read);
            assert!(!cards_of(&overview, section).is_empty(), "{section:?}");
        }
    }

    #[test]
    fn a_read_section_is_shown_while_the_others_wait() {
        let (overview, _) = read_until(OverviewArea::Video);
        assert_eq!(
            overview.section_state(OverviewSection::Audio),
            SectionState::Read
        );
        for waiting in [OverviewSection::Video, OverviewSection::General] {
            assert_eq!(overview.section_state(waiting), SectionState::Reading);
        }
    }

    #[test]
    fn a_failed_page_does_not_stop_the_next_one() {
        let (mut overview, read) = read_until(OverviewArea::Speakers);
        let next = overview.answer(read, Err(unreachable()), true);
        assert_eq!(next.map(|read| read.area), Some(OverviewArea::Network));
        assert_eq!(
            overview.section_state(OverviewSection::Speakers),
            SectionState::Failed
        );
        assert!(!overview.web_control_unreachable());
    }

    /// A model without one page still shows the others, also when the first is the missing one.
    #[test]
    fn a_missing_first_page_does_not_stop_the_reads() {
        let (mut overview, read) = read_until(OverviewArea::Audio);
        let next = overview.answer(read, Err(missing()), true);
        assert_eq!(next.map(|read| read.area), Some(OverviewArea::Video));
        assert!(!overview.web_control_unreachable());
    }

    #[test]
    fn without_web_control_only_the_first_page_is_tried() {
        let (mut overview, read) = read_until(OverviewArea::Audio);
        assert_eq!(overview.answer(read, Err(unreachable()), true), None);
        assert!(overview.web_control_unreachable());
        assert!(!overview.is_reading());
        for section in OverviewSection::ALL {
            assert_eq!(overview.section_state(section), SectionState::NotRead);
        }
        assert!(overview.start(true).is_some());
        assert!(!overview.web_control_unreachable(), "tried again");
    }

    #[test]
    fn a_lost_connection_keeps_what_was_read() {
        let (mut overview, read) = read_until(OverviewArea::Speakers);
        assert_eq!(overview.answer(read, Err(unreachable()), false), None);
        assert!(!overview.is_reading());
        assert!(!cards_of(&overview, OverviewSection::Inputs).is_empty());
        for open in [OverviewSection::Speakers, OverviewSection::General] {
            assert_eq!(overview.section_state(open), SectionState::NotRead);
        }
    }

    #[test]
    fn nothing_is_asked_for_while_the_receiver_cannot_be_read() {
        let mut overview = SetupOverview::default();
        assert_eq!(overview.start(false), None);
        assert!(!overview.is_reading());
        assert!(!overview.web_control_unreachable());
    }

    #[test]
    fn closing_stops_the_reads_and_drops_a_late_answer() {
        let (mut overview, read) = read_until(OverviewArea::Inputs);
        overview.close();
        assert_eq!(overview.answer(read, Ok(page("Late")), true), None);
        assert!(cards_of(&overview, OverviewSection::Inputs).is_empty());
        assert!(cards_of(&overview, OverviewSection::Audio).is_empty());
    }

    /// Closed and opened again while a page is on its way: the old answer is none of the new
    /// round, which would ask for two pages at a time otherwise.
    #[test]
    fn an_answer_of_an_earlier_round_is_dropped() {
        let (mut overview, late) = read_until(OverviewArea::Audio);
        overview.close();
        let current = overview.start(true).expect("the first page");
        assert_eq!(overview.answer(late, Ok(page("Late")), true), None);
        assert!(cards_of(&overview, OverviewSection::Audio).is_empty());
        assert!(
            overview
                .answer(current, Ok(page("Setting")), true)
                .is_some()
        );
    }

    fn all_read() -> SetupOverview {
        let (mut overview, last) = read_until(OverviewArea::Advanced);
        assert_eq!(overview.answer(last, Ok(page("Old")), true), None);
        overview
    }

    #[test]
    fn reading_again_keeps_the_old_values_until_the_new_ones_arrive() {
        let mut overview = all_read();
        let first = overview.start(true).expect("the first page");
        for section in OverviewSection::ALL {
            assert_eq!(overview.section_state(section), SectionState::Reading);
            assert!(!cards_of(&overview, section).is_empty(), "{section:?}");
        }
        assert_eq!(overview.finished_sections(), 0);
        overview.answer(first, Ok(page("New")), true);
        let audio = cards_of(&overview, OverviewSection::Audio);
        assert_eq!(lines(&audio), ["# New", "New = 1"]);
    }

    #[test]
    fn old_values_stay_when_they_cannot_be_read_again() {
        let mut overview = all_read();
        let first = overview.start(true).expect("the first page");
        assert_eq!(overview.answer(first, Err(unreachable()), true), None);
        assert!(overview.web_control_unreachable(), "nothing answered now");
        let mut overview_failed = all_read();
        let first = overview_failed.start(true).expect("the first page");
        overview_failed.answer(first, Err(missing()), true);
        let audio = OverviewSection::Audio;
        assert_eq!(overview_failed.section_state(audio), SectionState::Failed);
        for overview in [&overview, &overview_failed] {
            assert!(!cards_of(overview, audio).is_empty());
        }
    }

    #[test]
    fn closing_forgets_the_old_values() {
        let mut overview = all_read();
        overview.close();
        overview.start(true);
        assert!(cards_of(&overview, OverviewSection::Audio).is_empty());
    }

    #[test]
    fn the_heos_account_is_shown_with_the_network() {
        let (mut overview, read) = read_until(OverviewArea::Account);
        assert_eq!(
            overview.section_state(OverviewSection::Network),
            SectionState::Reading
        );
        overview.answer(read, Err(missing()), true);
        assert_eq!(
            overview.section_state(OverviewSection::Network),
            SectionState::Failed
        );
        assert!(!cards_of(&overview, OverviewSection::Network).is_empty());
    }
}
