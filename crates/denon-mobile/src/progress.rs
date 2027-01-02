//! Where the playing title stands between two progress reports of the receiver.

use std::time::Duration;

use denon_core::{NowPlaying, PlayState, Progress, ReceiverState};
use tokio::time::Instant;

/// Counts on while the title plays, and holds its place while it is paused.
#[derive(Debug, Default)]
pub(crate) struct ProgressClock {
    told: Option<Progress>,
    /// A jump can end at the place told last, and the title counts on from there again.
    jump_count: u64,
    media: Option<NowPlaying>,
    is_playing: bool,
    /// Where the title stood at `since`.
    base: Duration,
    since: Option<Instant>,
}

impl ProgressClock {
    pub fn follow(&mut self, state: &ReceiverState, now: Instant) {
        let playback = state.playback.as_ref();
        let told = playback.and_then(|playback| playback.progress);
        let is_playing = playback.is_some_and(|playback| playback.state == PlayState::Play);
        let jump_count = playback.map_or(0, |playback| playback.jump_count);
        let has_jumped = jump_count != self.jump_count;
        let is_new = told != self.told || state.media != self.media || has_jumped;
        if !is_new && is_playing == self.is_playing {
            return;
        }
        self.base = match told {
            Some(progress) if is_new => progress.position,
            _ => self.position(now).unwrap_or_default(),
        };
        self.since = Some(now);
        self.told = told;
        self.jump_count = jump_count;
        self.is_playing = is_playing;
        self.media.clone_from(&state.media);
    }

    /// `None` while the receiver has told no position of this title.
    pub fn position(&self, now: Instant) -> Option<Duration> {
        let told = self.told?;
        let since = self.since.filter(|_| self.is_playing);
        let played = since.map_or(Duration::ZERO, |since| now.saturating_duration_since(since));
        let position = self.base + played;
        Some(told.duration.map_or(position, |end| position.min(end)))
    }

    /// The position at the last thing told, which does not move by itself, with the jump it
    /// belongs to.
    pub fn anchor(&self) -> (Option<Duration>, u64) {
        (self.told.map(|_| self.base), self.jump_count)
    }
}

#[cfg(test)]
mod tests {
    use denon_core::HeosPlayback;

    use super::*;

    fn playing(state: PlayState, seconds: u64) -> ReceiverState {
        let progress = Progress {
            position: Duration::from_secs(seconds),
            duration: Some(Duration::from_secs(100)),
        };
        ReceiverState {
            media: Some(NowPlaying::default()),
            playback: Some(HeosPlayback {
                state,
                progress: Some(progress),
                ..HeosPlayback::default()
            }),
            ..ReceiverState::default()
        }
    }

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn a_playing_title_counts_on_to_its_end() {
        let start = Instant::now();
        let mut clock = ProgressClock::default();
        assert_eq!(clock.position(start), None);
        clock.follow(&playing(PlayState::Play, 90), start);
        clock.follow(&playing(PlayState::Play, 90), after(start, 3));
        let at = |seconds| clock.position(after(start, seconds));
        assert_eq!(at(4), Some(Duration::from_secs(94)));
        assert_eq!(at(30), Some(Duration::from_secs(100)));
        assert_eq!(clock.anchor().0, Some(Duration::from_secs(90)));
    }

    #[test]
    fn a_pause_holds_the_place_and_playing_goes_on_from_there() {
        let start = Instant::now();
        let mut clock = ProgressClock::default();
        clock.follow(&playing(PlayState::Play, 10), start);
        clock.follow(&playing(PlayState::Pause, 10), after(start, 5));
        let paused = clock.position(after(start, 60));
        assert_eq!(paused, Some(Duration::from_secs(15)));
        clock.follow(&playing(PlayState::Play, 10), after(start, 60));
        let resumed = clock.position(after(start, 62));
        assert_eq!(resumed, Some(Duration::from_secs(17)));
    }

    #[test]
    fn a_jump_to_the_place_told_last_counts_from_there_again() {
        let start = Instant::now();
        let mut clock = ProgressClock::default();
        clock.follow(&playing(PlayState::Play, 50), start);
        let before = clock.anchor();
        let mut jumped = playing(PlayState::Play, 50);
        jumped.playback.as_mut().unwrap().jump_count = 1;
        clock.follow(&jumped, after(start, 4));
        assert_ne!(clock.anchor(), before);
        let position = clock.position(after(start, 5));
        assert_eq!(position, Some(Duration::from_secs(51)));
    }

    #[test]
    fn a_new_title_forgets_the_position() {
        let start = Instant::now();
        let mut clock = ProgressClock::default();
        clock.follow(&playing(PlayState::Play, 50), start);
        let mut next = playing(PlayState::Play, 0);
        next.playback.as_mut().unwrap().progress = None;
        clock.follow(&next, after(start, 1));
        assert_eq!(clock.position(after(start, 2)), None);
    }
}
