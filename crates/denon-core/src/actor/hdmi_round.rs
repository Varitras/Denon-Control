//! The HDMI read round: one query per field of the TVs and the signal. The receiver pushes none
//! of these values, and a TV's own fields are asked only once its output reports a device.

use std::collections::HashMap;
use std::time::SystemTime;

use denon_protocol::QueryTarget;
use tokio::time::Instant;

/// Whether the model answers the HDMI field queries on this connection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HdmiOffered {
    /// No round has ended on this connection yet.
    #[default]
    Unknown,
    /// Some round of this connection got an answer.
    Offered,
    /// The first round of this connection got no answer at all.
    NotOffered,
}

/// How the last HDMI read rounds of this connection went.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HdmiRead {
    pub offered: HdmiOffered,
    /// The last round left a query unanswered; the values are those of an earlier round.
    pub failed: bool,
    /// When the last complete round ended.
    pub read_at: Option<SystemTime>,
}

/// The queries of one round and what came back.
#[derive(Debug, Default)]
pub(super) struct HdmiRound {
    outstanding: HashMap<u64, QueryTarget>,
    answered: bool,
    unanswered: bool,
}

impl HdmiRound {
    pub fn track(&mut self, ticket: u64, target: QueryTarget) {
        self.outstanding.insert(ticket, target);
    }

    /// The target of `ticket` when it belongs to this round.
    pub fn on_resolved(&mut self, ticket: u64) -> Option<QueryTarget> {
        self.outstanding.remove(&ticket)
    }

    /// `was_expected`: the receiver answered the field before, or may still.
    pub fn note(&mut self, confirmed: bool, was_expected: bool) {
        self.answered |= confirmed;
        self.unanswered |= !confirmed && was_expected;
    }

    pub fn is_done(&self) -> bool {
        self.outstanding.is_empty()
    }

    /// The read after this round ended, given the read before it.
    pub fn outcome(&self, before: &HdmiRead) -> HdmiRead {
        if !self.answered && before.offered != HdmiOffered::Offered {
            return HdmiRead {
                offered: HdmiOffered::NotOffered,
                failed: false,
                read_at: None,
            };
        }
        if self.unanswered {
            return HdmiRead {
                offered: HdmiOffered::Offered,
                failed: true,
                read_at: before.read_at,
            };
        }
        HdmiRead {
            offered: HdmiOffered::Offered,
            failed: false,
            read_at: Some(SystemTime::now()),
        }
    }
}

/// Where the reads stand; one enum, so a round can never run and wait at once.
#[derive(Debug)]
pub(super) enum HdmiReads {
    Idle {
        ended: Option<Instant>,
    },
    /// `queued`: a trigger came while the round ran, so one more round follows.
    Running {
        round: HdmiRound,
        queued: bool,
    },
    Waiting {
        until: Instant,
    },
    /// No round of this connection got an answer so far; the next one comes much later.
    NotOffered {
        until: Instant,
    },
}

impl Default for HdmiReads {
    fn default() -> Self {
        Self::Idle { ended: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_protocol::{HdmiSignalField, QueryTarget};

    const SIGNAL: QueryTarget = QueryTarget::HdmiSignal(HdmiSignalField::Hdr);

    #[test]
    fn a_first_round_without_any_answer_is_not_offered() {
        let mut round = HdmiRound::default();
        round.track(1, SIGNAL);
        assert_eq!(round.on_resolved(1), Some(SIGNAL));
        round.note(false, true);
        assert!(round.is_done());
        let read = round.outcome(&HdmiRead::default());
        assert_eq!(read.offered, HdmiOffered::NotOffered);
        assert!(!read.failed);
    }

    #[test]
    fn a_later_round_without_answer_only_fails() {
        let mut round = HdmiRound::default();
        round.track(1, SIGNAL);
        round.on_resolved(1);
        round.note(false, true);
        let before = HdmiRead {
            offered: HdmiOffered::Offered,
            failed: false,
            read_at: Some(SystemTime::UNIX_EPOCH),
        };
        let read = round.outcome(&before);
        assert_eq!(read.offered, HdmiOffered::Offered);
        assert!(read.failed);
        assert_eq!(read.read_at, before.read_at);
    }

    #[test]
    fn foreign_tickets_are_not_counted() {
        let mut round = HdmiRound::default();
        round.track(1, SIGNAL);
        assert_eq!(round.on_resolved(2), None);
        assert!(!round.is_done());
    }
}
