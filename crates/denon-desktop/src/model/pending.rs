//! Requests that were sent and have no result yet, per control.

use std::collections::{BTreeMap, VecDeque};

use super::action::ControlId;

/// Above the core's one second confirmation deadline plus queue pacing. A UI safety net only:
/// normally the bridge reports the result first.
pub const PENDING_TIMEOUT_SECONDS: f64 = 3.0;

/// Requests of one control that were sent and have no result yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub control: ControlId,
    /// Send times on the caller's clock, oldest first; a slider drag can have several in flight.
    sent_at: VecDeque<f64>,
}

impl Pending {
    /// When the oldest still unanswered request was sent. The timeout counts from here, so a
    /// request that was answered never keeps it running.
    pub fn since(&self) -> Option<f64> {
        self.sent_at.front().copied()
    }

    pub fn in_flight(&self) -> usize {
        self.sent_at.len()
    }
}

#[derive(Debug, Clone, Default)]
pub struct PendingRequests {
    by_control: BTreeMap<ControlId, Pending>,
}

impl PendingRequests {
    pub fn register(&mut self, control: ControlId, now: f64) {
        self.by_control
            .entry(control)
            .or_insert_with(|| Pending {
                control,
                sent_at: VecDeque::new(),
            })
            .sent_at
            .push_back(now);
    }

    pub fn get(&self, control: ControlId) -> Option<&Pending> {
        self.by_control.get(&control)
    }

    pub fn is_pending(&self, control: ControlId) -> bool {
        self.by_control.contains_key(&control)
    }

    /// Releases the oldest request of a control; results arrive in send order.
    pub fn answer(&mut self, control: ControlId) {
        self.release(control, VecDeque::pop_front);
    }

    /// Releases the newest request, one that was submitted but never reached the receiver.
    pub fn cancel(&mut self, control: ControlId) {
        self.release(control, VecDeque::pop_back);
    }

    /// Drops controls whose oldest request is older than the timeout; true if any was dropped.
    pub fn expire(&mut self, now: f64) -> bool {
        let before = self.by_control.len();
        self.by_control.retain(|_, pending| {
            let expires_at = pending.since().map(|since| since + PENDING_TIMEOUT_SECONDS);
            expires_at.is_none_or(|expires_at| now < expires_at)
        });
        self.by_control.len() < before
    }

    pub fn next_deadline(&self) -> Option<f64> {
        self.by_control
            .values()
            .filter_map(Pending::since)
            .map(|since| since + PENDING_TIMEOUT_SECONDS)
            .reduce(f64::min)
    }

    fn release(&mut self, control: ControlId, take: fn(&mut VecDeque<f64>) -> Option<f64>) {
        let Some(pending) = self.by_control.get_mut(&control) else {
            return;
        };
        take(&mut pending.sent_at);
        if pending.sent_at.is_empty() {
            self.by_control.remove(&control);
        }
    }
}
