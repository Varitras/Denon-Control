//! The query round that fills the state after every connect.

use std::collections::HashSet;

use denon_protocol::{QueryTarget, Zone};

/// Firmware comes first: its multi-line answer must be complete before the round ends, and
/// the identity it completes exists by then. Queries the model does not support (zone 2,
/// Dirac) are refused by the encoder and skipped.
/// What a person looks for first follows: the round takes seconds, and every answer shows at once.
pub(super) const SYNCHRONISATION_QUERIES: [QueryTarget; 38] = [
    QueryTarget::Firmware,
    QueryTarget::SystemPower,
    QueryTarget::MainZonePower,
    QueryTarget::MainVolume,
    QueryTarget::Mute(Zone::Main),
    QueryTarget::MainSource,
    QueryTarget::SoundMode,
    QueryTarget::SoundModeCategory,
    QueryTarget::SampleRate,
    QueryTarget::ChannelLayout,
    QueryTarget::InputChannels,
    QueryTarget::ActiveSpeakers,
    QueryTarget::Resolution,
    QueryTarget::SourceNames,
    QueryTarget::SourceUsage,
    QueryTarget::DiracSlot,
    QueryTarget::Zone2,
    QueryTarget::Mute(Zone::Zone2),
    QueryTarget::Sleep(Zone::Main),
    QueryTarget::Sleep(Zone::Zone2),
    QueryTarget::QuickSelect,
    QueryTarget::ToneControl,
    QueryTarget::Bass,
    QueryTarget::Treble,
    QueryTarget::SubwooferLevels,
    QueryTarget::SubwooferMode,
    QueryTarget::DynamicEq,
    QueryTarget::DynamicVolume,
    QueryTarget::MultEq,
    QueryTarget::ReferenceLevel,
    QueryTarget::Lfe,
    QueryTarget::Eco,
    QueryTarget::Dimmer,
    QueryTarget::AutoStandby,
    QueryTarget::OnScreenMenu,
    QueryTarget::Zone2QuickSelect,
    QueryTarget::DiracSlots,
    QueryTarget::DiracLayoutChanges,
];

/// What a remote control needs at once, and no device info is needed to ask for it.
pub(super) const VOLUME_FIRST_QUERIES: [QueryTarget; 2] =
    [QueryTarget::MainZonePower, QueryTarget::MainVolume];

/// The same for `Startup::FullEarly`: every model answers these.
pub(super) const ASKED_AHEAD_QUERIES: [QueryTarget; 5] = [
    QueryTarget::MainZonePower,
    QueryTarget::MainVolume,
    QueryTarget::Mute(Zone::Main),
    QueryTarget::MainSource,
    QueryTarget::SoundMode,
];

/// What a one-shot command needs: the power state it is refused on, and the volume of each
/// zone it compares against (the main zone's answer carries `MVMAX`). A model without zone 2
/// skips that query like in the full round.
pub(super) const QUICK_START_QUERIES: [QueryTarget; 3] = [
    QueryTarget::SystemPower,
    QueryTarget::MainVolume,
    QueryTarget::Zone2,
];

/// Answered in every power state; a receiver that leaves it unanswered is not listening, and
/// going online then would publish a state that was never read.
const REQUIRED_QUERY: QueryTarget = QueryTarget::SystemPower;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Progress {
    Running,
    Complete,
    Failed,
}

/// Tracks the queries of one round. Other queries may stay unanswered (a model without
/// that feature answers nothing); the round still ends once each was confirmed or expired.
#[derive(Debug, Default)]
pub(super) struct Synchronisation {
    outstanding: HashSet<u64>,
    required: Option<u64>,
    required_answered: bool,
}

impl Synchronisation {
    pub fn track(&mut self, ticket: u64, target: QueryTarget) {
        self.outstanding.insert(ticket);
        if target == REQUIRED_QUERY {
            self.required = Some(ticket);
        }
    }

    pub fn on_resolved(&mut self, ticket: u64, confirmed: bool) -> Progress {
        if !self.outstanding.remove(&ticket) {
            return Progress::Running;
        }
        if self.required == Some(ticket) {
            self.required_answered = confirmed;
        }
        self.progress()
    }

    pub fn progress(&self) -> Progress {
        if !self.outstanding.is_empty() {
            return Progress::Running;
        }
        if self.required_answered {
            return Progress::Complete;
        }
        Progress::Failed
    }
}

/// What became of the questions asked before the first round, so that it does not ask them again.
#[derive(Debug, Default)]
pub(super) struct AskedAhead {
    outstanding: Vec<(u64, QueryTarget)>,
    answered: Vec<QueryTarget>,
}

impl AskedAhead {
    pub fn track(&mut self, ticket: u64, target: QueryTarget) {
        self.outstanding.push((ticket, target));
    }

    /// One that stayed without an answer is forgotten, and the round asks it again.
    pub fn on_resolved(&mut self, ticket: u64, confirmed: bool) {
        let place = self.outstanding.iter().position(|(its, _)| *its == ticket);
        let Some((_, target)) = place.map(|place| self.outstanding.remove(place)) else {
            return;
        };
        if confirmed {
            self.answered.push(target);
        }
    }

    pub fn is_answered(&self, target: QueryTarget) -> bool {
        self.answered.contains(&target)
    }

    /// The ticket of a question still without an answer.
    pub fn ticket(&self, target: QueryTarget) -> Option<u64> {
        let mut outstanding = self.outstanding.iter();
        let found = outstanding.find(|(_, asked)| *asked == target);
        found.map(|(ticket, _)| *ticket)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_when_every_query_is_resolved() {
        let mut round = Synchronisation::default();
        round.track(1, QueryTarget::SystemPower);
        round.track(2, QueryTarget::Bass);
        assert_eq!(round.on_resolved(1, true), Progress::Running);
        assert_eq!(round.on_resolved(9, true), Progress::Running);
        assert_eq!(round.on_resolved(2, false), Progress::Complete);
    }

    #[test]
    fn fails_without_the_power_answer() {
        let mut round = Synchronisation::default();
        round.track(1, QueryTarget::SystemPower);
        round.track(2, QueryTarget::Bass);
        assert_eq!(round.on_resolved(2, true), Progress::Running);
        assert_eq!(round.on_resolved(1, false), Progress::Failed);
    }

    #[test]
    fn list_never_contains_a_query_twice() {
        let unique: HashSet<&str> = SYNCHRONISATION_QUERIES
            .iter()
            .map(QueryTarget::telnet)
            .collect();
        assert_eq!(unique.len(), SYNCHRONISATION_QUERIES.len());
    }
}
