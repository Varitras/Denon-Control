//! The last signal changes of one receiver, gathered from its reports and kept in memory only.
//! Nothing here reads a clock: every call is told when it is.

use std::collections::VecDeque;
use std::time::Duration;

use denon_core::{ConnectionState, Snapshot, Source};
use tokio::time::Instant;

use crate::types::{HistoryEntry, Reading};
use crate::view::signal;

const CAPACITY: usize = 50;
/// A signal is noted once it stayed the same this long: the receiver tells its parts one by one.
const SETTLE: Duration = Duration::from_secs(1);
/// After a source change the receiver answers the new resolution only seconds later. What changes
/// until then still belongs to the same change.
const SOURCE_CHANGE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Eq)]
struct Signal {
    format: Reading,
    channels: Reading,
    sample_rate: Reading,
    resolution: Reading,
}

impl Signal {
    fn of(snapshot: &Snapshot) -> Self {
        let signal = signal(snapshot);
        Self {
            format: signal.format,
            channels: signal.channels_in,
            sample_rate: signal.sample_rate,
            resolution: signal.resolution.input,
        }
    }

    fn is_unknown(&self) -> bool {
        let parts = [
            &self.format,
            &self.channels,
            &self.sample_rate,
            &self.resolution,
        ];
        parts.into_iter().all(|part| *part == Reading::Unknown)
    }

    fn entry(self, at_unix_ms: u64) -> HistoryEntry {
        HistoryEntry {
            at_unix_ms,
            format: self.format,
            channels: self.channels,
            sample_rate: self.sample_rate,
            resolution: self.resolution,
        }
    }

    fn is_noted_in(&self, entry: &HistoryEntry) -> bool {
        self.clone().entry(entry.at_unix_ms) == *entry
    }
}

/// A signal that has not lasted long enough yet.
#[derive(Debug)]
struct Candidate {
    signal: Signal,
    since: Instant,
    since_unix_ms: u64,
}

#[derive(Debug)]
struct SourceChange {
    ends_at: Instant,
    /// The newest entry is of this change, so what follows completes it.
    is_noted: bool,
}

#[derive(Debug, Default)]
pub(crate) struct SignalHistory {
    /// Newest first.
    entries: VecDeque<HistoryEntry>,
    candidate: Option<Candidate>,
    source: Option<Source>,
    source_change: Option<SourceChange>,
}

impl SignalHistory {
    pub fn entries(&self) -> Vec<HistoryEntry> {
        self.entries.iter().cloned().collect()
    }

    /// Takes in what the receiver tells now. While it is still being read, its channel grid
    /// included, and in standby, its values say nothing about the signal.
    pub fn observe(&mut self, snapshot: &Snapshot, now: Instant, unix_ms: u64) {
        let state = &snapshot.state;
        let is_read =
            snapshot.connection == ConnectionState::Online && !snapshot.speaker_map_expected;
        let is_playing = is_read && state.main.power != Some(false);
        let signal = Signal::of(snapshot);
        if !is_playing || signal.is_unknown() {
            self.candidate = None;
            return;
        }
        self.note_source(state.main.source.as_ref(), now);
        let is_same = |candidate: &Candidate| candidate.signal == signal;
        if !self.candidate.as_ref().is_some_and(is_same) {
            self.candidate = Some(Candidate {
                signal,
                since: now,
                since_unix_ms: unix_ms,
            });
        }
        self.settle(now);
    }

    /// When `settle` will next have something to do.
    pub fn next_deadline(&self) -> Option<Instant> {
        let candidate = self.candidate.as_ref()?;
        let newest = self.entries.front();
        let is_noted = newest.is_some_and(|newest| candidate.signal.is_noted_in(newest));
        (!is_noted).then_some(candidate.since + SETTLE)
    }

    /// Notes the present signal once it has lasted.
    pub fn settle(&mut self, now: Instant) {
        if self.next_deadline().is_none_or(|deadline| now < deadline) {
            return;
        }
        let Some(candidate) = &self.candidate else {
            return;
        };
        let since = candidate.since;
        let entry = candidate.signal.clone().entry(candidate.since_unix_ms);
        let change = self.source_change.take_if(|change| since <= change.ends_at);
        let completes_newest = change.as_ref().is_some_and(|change| change.is_noted);
        let is_noted = if completes_newest {
            self.complete_newest(entry)
        } else {
            self.push(entry)
        };
        self.source_change = change.map(|change| SourceChange { is_noted, ..change });
    }

    fn note_source(&mut self, source: Option<&Source>, now: Instant) {
        if self.source.as_ref() == source {
            return;
        }
        self.source = source.cloned();
        self.source_change = Some(SourceChange {
            ends_at: now + SOURCE_CHANGE,
            is_noted: false,
        });
    }

    fn push(&mut self, entry: HistoryEntry) -> bool {
        self.entries.push_front(entry);
        self.entries.truncate(CAPACITY);
        true
    }

    /// The change keeps the time it began. It is dropped when it ends in the signal before it, and
    /// is then not noted any more.
    fn complete_newest(&mut self, entry: HistoryEntry) -> bool {
        let Some(newest) = self.entries.pop_front() else {
            return self.push(entry);
        };
        let at_unix_ms = newest.at_unix_ms;
        let entry = HistoryEntry {
            at_unix_ms,
            ..entry
        };
        let is_as_before = self.entries.front().is_some_and(|before| {
            let before = before.clone();
            HistoryEntry {
                at_unix_ms,
                ..before
            } == entry
        });
        !is_as_before && self.push(entry)
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{
        ChannelCell, ChannelPresence, HdmiRead, NO_RESOLUTION, ReceiverState, SpeakerMap,
    };

    use super::*;

    /// Tells the history one state after another on a clock of its own.
    struct Course {
        history: SignalHistory,
        snapshot: Snapshot,
        started: Instant,
        elapsed: Duration,
    }

    impl Course {
        fn new() -> Self {
            let mut state = ReceiverState::default();
            state.main.source = Some(Source::from_token("BD"));
            state.signal.input_format = Some("PCM".to_owned());
            state.signal.sample_rate = Some("48 kHz".to_owned());
            state.signal.input_resolution = Some("1080p50".to_owned());
            Self {
                history: SignalHistory::default(),
                snapshot: Snapshot {
                    connection: ConnectionState::Online,
                    state,
                    capabilities: None,
                    speaker_map_expected: false,
                    details_expected: false,
                    hdmi_read: HdmiRead::default(),
                    dirac_slot_awaited: false,
                },
                started: Instant::now(),
                elapsed: Duration::ZERO,
            }
        }

        /// A course whose first signal is noted already and whose source change is over.
        fn settled() -> Self {
            let mut course = Self::new();
            course.change(|_| {});
            course.wait(10_000);
            assert_eq!(course.formats(), ["PCM"]);
            course
        }

        fn change(&mut self, change: impl FnOnce(&mut Snapshot)) {
            change(&mut self.snapshot);
            let milliseconds = u64::try_from(self.elapsed.as_millis()).unwrap();
            let now = self.started + self.elapsed;
            self.history.observe(&self.snapshot, now, milliseconds);
        }

        fn wait(&mut self, milliseconds: u64) {
            self.elapsed += Duration::from_millis(milliseconds);
            self.history.settle(self.started + self.elapsed);
        }

        fn format(&mut self, format: &str) {
            self.change(|snapshot| snapshot.state.signal.input_format = Some(format.to_owned()));
        }

        fn resolution(&mut self, resolution: &str) {
            let resolution = Some(resolution.to_owned());
            self.change(|snapshot| snapshot.state.signal.input_resolution = resolution);
        }

        fn source(&mut self, token: &str) {
            let source = Some(Source::from_token(token));
            self.change(|snapshot| snapshot.state.main.source = source);
        }

        fn formats(&self) -> Vec<String> {
            let text = |entry: HistoryEntry| match entry.format {
                Reading::Value { text } => text,
                other => format!("{other:?}"),
            };
            self.history.entries().into_iter().map(text).collect()
        }
    }

    #[test]
    fn a_signal_is_noted_once_it_lasted_a_second() {
        let mut course = Course::settled();
        course.format("Dolby Digital");
        course.wait(999);
        assert_eq!(course.formats(), ["PCM"]);
        course.wait(1);
        assert_eq!(course.formats(), ["Dolby Digital", "PCM"]);
        let newest = &course.history.entries()[0];
        assert_eq!(newest.at_unix_ms, 10_000, "when it began");
        assert_eq!(newest.sample_rate, Reading::value("48 kHz"));
        assert_eq!(course.history.next_deadline(), None);
    }

    #[test]
    fn a_signal_that_only_passes_is_not_noted() {
        let mut course = Course::settled();
        course.format("Dolby Digital");
        course.wait(400);
        course.format("PCM");
        course.wait(5_000);
        assert_eq!(course.formats(), ["PCM"]);
    }

    #[test]
    fn a_source_change_is_one_entry_although_the_resolution_comes_late() {
        let mut course = Course::settled();
        course.source("MPLAY");
        course.wait(300);
        course.format("Dolby Atmos");
        course.wait(2_700);
        assert_eq!(course.formats(), ["Dolby Atmos", "PCM"]);
        course.resolution("4K60");
        course.wait(1_000);
        let entries = course.history.entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].resolution, Reading::value("4K60"));
        assert_eq!(entries[0].at_unix_ms, 10_300);
        course.wait(4_000);
        course.resolution("1080p60");
        course.wait(1_000);
        assert_eq!(course.history.entries().len(), 3, "a change of its own");
    }

    #[test]
    fn a_source_change_back_to_the_same_signal_leaves_nothing() {
        let mut course = Course::settled();
        course.source("MPLAY");
        course.resolution(NO_RESOLUTION);
        course.wait(1_500);
        assert_eq!(course.history.entries().len(), 2);
        course.resolution("1080p50");
        course.wait(1_000);
        assert_eq!(course.formats(), ["PCM"]);
    }

    #[test]
    fn a_new_connection_notes_no_signal_again() {
        let mut course = Course::settled();
        let state = course.snapshot.state.clone();
        course.change(|snapshot| {
            snapshot.connection = ConnectionState::Synchronising;
            snapshot.state = ReceiverState::default();
        });
        course.wait(2_000);
        course.change(|snapshot| {
            snapshot.connection = ConnectionState::Online;
            snapshot.state = state;
        });
        course.wait(2_000);
        assert_eq!(course.formats(), ["PCM"]);
    }

    /// Until it is read the channels come from the layout, which tells them another way.
    #[test]
    fn a_channel_grid_that_comes_late_is_no_signal_change() {
        let cell = |label| ChannelCell {
            label,
            index: 0,
            row: 0,
            column: 0,
            presence: ChannelPresence::Active,
        };
        let grid = SpeakerMap {
            input_signal: vec![cell("FL"), cell("FR")],
            active_speakers: Vec::new(),
            skipped_entries: 0,
        };
        let mut course = Course::new();
        for _ in 0..2 {
            course.change(|snapshot| {
                snapshot.state.signal.channel_layout = Some("3/4/.1".to_owned());
                snapshot.state.speaker_map = None;
                snapshot.speaker_map_expected = true;
            });
            course.wait(5_000);
            course.change(|snapshot| {
                snapshot.state.speaker_map = Some(grid.clone());
                snapshot.speaker_map_expected = false;
            });
            course.wait(5_000);
        }
        let entries = course.history.entries();
        let channels: Vec<_> = entries.into_iter().map(|entry| entry.channels).collect();
        assert_eq!(channels, [Reading::value("2.0")]);
    }

    #[test]
    fn standby_is_no_signal_change() {
        let mut course = Course::settled();
        course.change(|snapshot| snapshot.state.main.power = Some(false));
        course.resolution(NO_RESOLUTION);
        course.wait(2_000);
        assert_eq!(course.history.entries().len(), 1);
    }

    #[test]
    fn only_the_newest_fifty_are_kept() {
        let mut course = Course::settled();
        for number in 0..60 {
            course.format(&format!("Format {number}"));
            course.wait(1_000);
        }
        let formats = course.formats();
        assert_eq!(
            (formats.len(), formats[0].as_str()),
            (CAPACITY, "Format 59")
        );
    }
}
