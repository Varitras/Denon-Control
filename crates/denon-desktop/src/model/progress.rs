//! The position the app shows between HEOS progress events, which come every five seconds.

use std::time::Duration;

use denon_core::{HeosPlayback, PlayState, Progress};

/// The reported position plus the time since it was reported while playing, never past the
/// duration.
pub fn shown_position(progress: &Progress, since_event: Duration, playing: bool) -> Duration {
    let elapsed = if playing { since_event } else { Duration::ZERO };
    let position = progress.position + elapsed;
    progress
        .duration
        .map_or(position, |duration| position.min(duration))
}

/// A position HEOS told or a jump reached. The same one after a jump is another, or the time played
/// before the jump would still count.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToldPosition {
    pub progress: Progress,
    jump_count: u64,
}

impl ToldPosition {
    pub fn of(playback: &HeosPlayback) -> Option<Self> {
        Some(Self {
            progress: playback.progress?,
            jump_count: playback.jump_count,
        })
    }
}

/// Where the shown position counts from. Progress events carry no time and HEOS reports no
/// position on pause or resume, so a state change continues from the position shown at that
/// moment instead of the last report.
#[derive(Debug, Clone, PartialEq)]
pub struct ProgressAnchor {
    reported: ToldPosition,
    state: PlayState,
    seen_at: f64,
    base: Duration,
}

impl ProgressAnchor {
    /// The anchor after a tick at `now`: kept while report and state stay, restarted at the
    /// report when a new one arrived, `age` before the tick, continued from the shown position on a
    /// state change.
    pub fn follow(
        previous: Option<&Self>,
        reported: ToldPosition,
        age: Duration,
        state: PlayState,
        now: f64,
    ) -> Self {
        let restarted = Self {
            reported,
            state: state.clone(),
            seen_at: now - age.as_secs_f64(),
            base: reported.progress.position,
        };
        let Some(previous) = previous.filter(|previous| previous.reported == reported) else {
            return restarted;
        };
        if previous.state == state {
            return previous.clone();
        }
        Self {
            seen_at: now,
            base: previous.shown(now),
            ..restarted
        }
    }

    /// The anchor still describes this report and state.
    pub fn describes(&self, reported: &ToldPosition, state: &PlayState) -> bool {
        self.reported == *reported && self.state == *state
    }

    pub fn shown(&self, now: f64) -> Duration {
        let since_anchor = Duration::from_secs_f64((now - self.seen_at).max(0.0));
        let from_base = Progress {
            position: self.base,
            duration: self.reported.progress.duration,
        };
        shown_position(&from_base, since_anchor, self.state == PlayState::Play)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(position: u64, duration: Option<u64>) -> Progress {
        Progress {
            position: Duration::from_secs(position),
            duration: duration.map(Duration::from_secs),
        }
    }

    #[test]
    fn local_progress_advances_while_playing() {
        let shown = shown_position(&progress(198, Some(245)), Duration::from_secs(3), true);
        assert_eq!(shown, Duration::from_secs(201));
    }

    #[test]
    fn local_progress_holds_while_paused() {
        let shown = shown_position(&progress(198, Some(245)), Duration::from_secs(3), false);
        assert_eq!(shown, Duration::from_secs(198));
    }

    /// Never past the duration, also when HEOS reports a position beyond it.
    #[test]
    fn local_progress_stops_at_the_duration() {
        let near_end = shown_position(&progress(244, Some(245)), Duration::from_secs(10), true);
        assert_eq!(near_end, Duration::from_secs(245));
        let beyond = shown_position(&progress(300, Some(245)), Duration::ZERO, true);
        assert_eq!(beyond, Duration::from_secs(245));
    }

    #[test]
    fn progress_without_duration_counts_up() {
        let shown = shown_position(&progress(198, None), Duration::from_secs(5), true);
        assert_eq!(shown, Duration::from_secs(203));
    }
}
