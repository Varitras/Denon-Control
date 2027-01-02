//! How often HEOS is asked for its queue by itself. A question it leaves unanswered may keep it
//! busy, also after the connection it came over has ended, so the next one waits longer and longer.

use std::time::Duration;

use tokio::time::Instant;

const PAUSES: [Duration; 5] = [
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(4 * 60),
    Duration::from_secs(8 * 60),
    Duration::from_secs(15 * 60),
];

/// Kept across the HEOS connections to one receiver.
#[derive(Debug, Default)]
pub(super) struct QueuePatience {
    is_asked: bool,
    unanswered: usize,
    ask_at: Option<Instant>,
}

impl QueuePatience {
    /// For a new connection: a question still open went with the one before.
    pub(super) fn start_connection(&mut self, now: Instant) {
        if self.is_asked {
            self.note_unanswered(now);
        }
    }

    /// When HEOS may be asked again without a person wanting it; `None` for now.
    pub(super) fn pause_until(&self, now: Instant) -> Option<Instant> {
        self.ask_at.filter(|ask_at| *ask_at > now)
    }

    pub(super) fn note_asked(&mut self) {
        self.is_asked = true;
    }

    /// A refusal is an answer, too.
    pub(super) fn note_answered(&mut self) {
        *self = Self::default();
    }

    pub(super) fn note_unanswered(&mut self, now: Instant) {
        let step = self.unanswered.min(PAUSES.len() - 1);
        self.is_asked = false;
        self.unanswered += 1;
        self.ask_at = Some(now + PAUSES[step]);
    }
}
