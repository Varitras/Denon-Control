//! Asking for setup menu values again while somebody looks at them: the receiver does not tell a
//! change made in its own menu.

use std::collections::BTreeSet;

use denon_protocol::SetupQuery;

/// Which queries may be asked again, and the one round that may be under way.
#[derive(Debug, Default)]
pub(super) struct SetupRereads {
    /// The queries of which a line arrived on this connection, asked for or not; the others would
    /// go unanswered with every round.
    answered: BTreeSet<SetupQuery>,
    outstanding: BTreeSet<u64>,
    /// Asked for while a round ran; they make up the next one.
    queued: BTreeSet<SetupQuery>,
}

impl SetupRereads {
    pub fn note_answer(&mut self, query: SetupQuery) {
        self.answered.insert(query);
    }

    /// `MNZST?` is left out: the receiver tells by itself when All Zone Stereo starts and stops,
    /// and answers the query with a burst of sound lines.
    pub fn request(&mut self, queries: impl IntoIterator<Item = SetupQuery>) {
        let askable = queries
            .into_iter()
            .filter(|query| *query != SetupQuery::AllZoneStereo && self.answered.contains(query));
        self.queued.extend(askable);
    }

    /// The queries of the next round; empty while one is under way.
    pub fn take_round(&mut self) -> BTreeSet<SetupQuery> {
        if !self.outstanding.is_empty() {
            return BTreeSet::new();
        }
        std::mem::take(&mut self.queued)
    }

    pub fn track(&mut self, ticket: u64) {
        self.outstanding.insert(ticket);
    }

    /// Whether `ticket` was the last one of the round.
    pub fn ends_round(&mut self, ticket: u64) -> bool {
        self.outstanding.remove(&ticket) && self.outstanding.is_empty()
    }
}
