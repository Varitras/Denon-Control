//! How long to go on asking for something a receiver does not answer.

use std::time::Duration;

use tokio::time::Instant;

/// One or two misses happen while a receiver is busy.
const GIVE_UP_AFTER: u32 = 3;
const FIRST_PAUSE: Duration = Duration::from_secs(5 * 60);
/// The pause doubles this often at most, up to 40 minutes.
const DOUBLINGS: u32 = 3;

/// Counts the misses in a row of one thing asked for. After the third it is left alone for a
/// while, then tried once; each further miss makes the next pause longer, any answer ends it.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Patience {
    misses: u32,
    paused_until: Option<Instant>,
    has_answered: bool,
}

impl Patience {
    pub fn may_try(&self, now: Instant) -> bool {
        self.paused_until.is_none_or(|until| now >= until)
    }

    pub fn has_given_up(&self) -> bool {
        self.misses >= GIVE_UP_AFTER
    }

    /// Whether there was any answer since this was created.
    pub fn has_answered(&self) -> bool {
        self.has_answered
    }

    pub fn answered(&mut self) {
        *self = Self {
            has_answered: true,
            ..Self::default()
        };
    }

    /// A miss during a pause belongs to a try that began before it and changes nothing.
    pub fn missed(&mut self, now: Instant) {
        if !self.may_try(now) {
            return;
        }
        self.misses += 1;
        if let Some(further) = self.misses.checked_sub(GIVE_UP_AFTER) {
            let pause = FIRST_PAUSE * 2_u32.pow(further.min(DOUBLINGS));
            self.paused_until = Some(now + pause);
        }
    }

    pub fn paused_until(&self) -> Option<Instant> {
        self.paused_until
    }

    /// Whether a pause is over; `true` once per pause.
    pub fn take_retry(&mut self, now: Instant) -> bool {
        self.paused_until.take_if(|until| now >= *until).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn the_third_miss_in_a_row_starts_a_pause() {
        let now = Instant::now();
        let mut patience = Patience::default();
        patience.missed(now);
        patience.missed(now);
        patience.answered();
        patience.missed(now);
        patience.missed(now);
        assert!(patience.may_try(now), "an answer came in between");
        patience.missed(now);
        assert!(patience.has_given_up() && !patience.may_try(now));
        assert!(patience.may_try(now + 5 * MINUTE));
    }

    #[test]
    fn each_further_miss_doubles_the_pause_up_to_a_limit() {
        let mut now = Instant::now();
        let mut patience = Patience::default();
        patience.missed(now);
        patience.missed(now);
        for minutes in [5, 10, 20, 40, 40] {
            patience.missed(now);
            patience.missed(now);
            assert!(!patience.may_try(now + minutes * MINUTE - Duration::from_secs(1)));
            now += minutes * MINUTE;
            assert!(patience.take_retry(now), "{minutes}");
            assert!(!patience.take_retry(now), "once per pause");
        }
        patience.answered();
        assert!(!patience.has_given_up() && patience.has_answered());
    }
}
