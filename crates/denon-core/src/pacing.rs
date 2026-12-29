//! How often an application may set or ask, so that a drag or an open page does not fill the line
//! all clients of the receiver share. Time is the caller's clock in seconds.

/// Seconds between the HDMI reads an application asks for while it shows their values: the receiver
/// reports neither an HDR start nor a TV switched on by itself (2026-12-12).
pub const HDMI_PERIODIC: f64 = 30.0;

/// At most one absolute volume per this many seconds; the last value of a drag is never lost.
pub const VOLUME_SEND_INTERVAL_SECONDS: f64 = 0.1;

#[derive(Debug, Clone, Default)]
pub struct VolumeThrottle {
    last_sent_at: Option<f64>,
    waiting: Option<f32>,
}

impl VolumeThrottle {
    /// Returns the value to send now, or keeps it as the waiting value and returns `None`.
    pub fn offer(&mut self, now: f64, decibels: f32) -> Option<f32> {
        if self.interval_has_passed(now) {
            self.last_sent_at = Some(now);
            self.waiting = None;
            return Some(decibels);
        }
        self.waiting = Some(decibels);
        None
    }

    /// Hands out the waiting value once the interval since the last send has passed.
    pub fn due(&mut self, now: f64) -> Option<f32> {
        if self.waiting.is_none() || !self.interval_has_passed(now) {
            return None;
        }
        self.last_sent_at = Some(now);
        self.waiting.take()
    }

    /// The value held back for the next send, if any.
    pub fn waiting(&self) -> Option<f32> {
        self.waiting
    }

    /// When `due` will next have something; `None` when idle.
    pub fn next_deadline(&self) -> Option<f64> {
        self.waiting?;
        self.last_sent_at
            .map(|sent_at| sent_at + VOLUME_SEND_INTERVAL_SECONDS)
    }

    /// Forgets the waiting value, for example when the connection dropped.
    pub fn discard_waiting(&mut self) {
        self.waiting = None;
    }

    // Same expression as in `next_deadline`, so a caller woken at the deadline always finds it due.
    fn interval_has_passed(&self, now: f64) -> bool {
        self.last_sent_at
            .is_none_or(|sent_at| now >= sent_at + VOLUME_SEND_INTERVAL_SECONDS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_sends_at_most_one_volume_per_interval_and_the_final_value() {
        let mut throttle = VolumeThrottle::default();
        let mut sent = Vec::new();
        let mut now = 0.0;
        let frames = 63;
        for frame in 0..=frames {
            let fraction = f64::from(frame) / f64::from(frames);
            let decibels = (-60.0 + 40.0 * fraction) as f32;
            sent.extend(throttle.offer(now, decibels));
            sent.extend(throttle.due(now));
            now += 0.016;
        }
        while let Some(deadline) = throttle.next_deadline() {
            sent.extend(throttle.due(deadline));
        }
        assert!(sent.len() <= 11, "{} sends", sent.len());
        assert_eq!(sent.last(), Some(&-20.0));
    }

    #[test]
    fn waiting_value_flushes_after_interval() {
        let mut throttle = VolumeThrottle::default();
        assert_eq!(throttle.offer(1.0, -40.0), Some(-40.0));
        assert_eq!(throttle.offer(1.05, -39.0), None);
        assert_eq!(throttle.offer(1.06, -38.0), None);
        assert_eq!(throttle.due(1.07), None);
        let deadline = throttle.next_deadline().unwrap();
        assert!((deadline - (1.0 + VOLUME_SEND_INTERVAL_SECONDS)).abs() < 1e-9);
        assert_eq!(throttle.due(deadline), Some(-38.0));
        assert_eq!(throttle.due(deadline + 1.0), None);
    }

    #[test]
    fn no_deadline_when_idle() {
        let mut throttle = VolumeThrottle::default();
        assert_eq!(throttle.next_deadline(), None);
        throttle.offer(1.0, -40.0);
        assert_eq!(throttle.next_deadline(), None);
    }

    #[test]
    fn discarding_the_waiting_value_clears_the_deadline() {
        let mut throttle = VolumeThrottle::default();
        throttle.offer(1.0, -40.0);
        throttle.offer(1.01, -39.0);
        throttle.discard_waiting();
        assert_eq!(throttle.next_deadline(), None);
        assert_eq!(throttle.due(5.0), None);
    }
}
