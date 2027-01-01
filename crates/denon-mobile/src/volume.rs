//! Paces a dragged volume: the line to the receiver is shared by all its clients.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use denon_core::VolumeThrottle;
use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::session::locked;

/// The throttle counts in fractions of a second. Turned into a time its deadline can come out a
/// little too early, and waiting for it again would not take any time.
const ROUNDING: Duration = Duration::from_millis(1);

/// The dragged volumes of one zone. Whoever asks for a turn either sends his value or learns that a
/// newer one took his place, so the last value of a drag always goes out.
#[derive(Debug)]
pub(crate) struct VolumeLane {
    started: Instant,
    state: Mutex<LaneState>,
}

#[derive(Debug, Default)]
struct LaneState {
    throttle: VolumeThrottle,
    /// Dropped when the value held back is overtaken.
    waiting: Option<oneshot::Sender<()>>,
}

impl LaneState {
    fn discard(&mut self) {
        self.throttle.discard_waiting();
        self.waiting = None;
    }
}

impl VolumeLane {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            state: Mutex::default(),
        }
    }

    /// Waits until `decibels` may be sent; `false` when it is not to be sent any more.
    pub async fn turn(&self, decibels: f32) -> bool {
        let Some(mut overtaken) = self.offer(decibels) else {
            return true;
        };
        loop {
            let Some(deadline) = self.next_deadline() else {
                return false;
            };
            tokio::select! {
                biased;
                _ = &mut overtaken => return false,
                () = tokio::time::sleep_until(deadline) => {}
            }
            if self.take(&mut overtaken) {
                return true;
            }
        }
    }

    /// Forgets the value held back: something else moves the volume now.
    pub fn discard(&self) {
        self.lock().discard();
    }

    /// `None` when the value may go at once, else what ends when it is overtaken.
    fn offer(&self, decibels: f32) -> Option<oneshot::Receiver<()>> {
        let mut state = self.lock();
        state.waiting = None;
        if state.throttle.offer(self.now(), decibels).is_some() {
            return None;
        }
        let (waiting, overtaken) = oneshot::channel();
        state.waiting = Some(waiting);
        Some(overtaken)
    }

    /// Whether the value held back is still the caller's and its time has come.
    fn take(&self, overtaken: &mut oneshot::Receiver<()>) -> bool {
        let mut state = self.lock();
        let is_overtaken = overtaken.try_recv() == Err(oneshot::error::TryRecvError::Closed);
        if is_overtaken || state.throttle.due(self.now()).is_none() {
            return false;
        }
        state.waiting = None;
        true
    }

    fn next_deadline(&self) -> Option<Instant> {
        let deadline = self.lock().throttle.next_deadline()?;
        Some(self.started + Duration::from_secs_f64(deadline) + ROUNDING)
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    fn lock(&self) -> MutexGuard<'_, LaneState> {
        locked(&self.state)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const INTERVAL: Duration = Duration::from_millis(100);

    #[tokio::test(start_paused = true)]
    async fn a_drag_sends_ten_values_a_second_and_its_last_one() {
        let lane = Arc::new(VolumeLane::new());
        let started = Instant::now();
        let mut turns = Vec::new();
        for step in 0_u8..50 {
            let lane = Arc::clone(&lane);
            turns.push(tokio::spawn(
                async move { lane.turn(f32::from(step)).await },
            ));
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut sent = Vec::new();
        for (step, turn) in turns.into_iter().enumerate() {
            if turn.await.unwrap() {
                sent.push(step);
            }
        }
        assert_eq!(sent.first(), Some(&0));
        assert_eq!(sent.last(), Some(&49), "the last value is never lost");
        assert!((5..=6).contains(&sent.len()), "{sent:?}");
        assert!(started.elapsed() <= Duration::from_millis(500) + INTERVAL);
    }

    #[tokio::test(start_paused = true)]
    async fn a_value_held_back_is_dropped_when_something_else_moves_the_volume() {
        let lane = Arc::new(VolumeLane::new());
        assert!(lane.turn(-40.0).await);
        let held_back = {
            let lane = Arc::clone(&lane);
            tokio::spawn(async move { lane.turn(-39.0).await })
        };
        tokio::time::sleep(Duration::from_millis(10)).await;
        lane.discard();
        assert!(!held_back.await.unwrap());
        tokio::time::sleep(INTERVAL).await;
        assert!(lane.turn(-38.0).await, "the lane goes on");
    }
}
