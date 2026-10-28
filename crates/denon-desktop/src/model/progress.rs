//! The position the app shows between HEOS progress events, which come every five seconds.

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use denon_core::Progress;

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
