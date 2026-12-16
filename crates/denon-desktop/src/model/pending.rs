//! Requests that were sent and have no result yet. Each request has an id that the result
//! carries back, so bookkeeping does not depend on the order results arrive in.

use std::collections::{BTreeMap, BTreeSet};

use super::action::ControlId;

/// Room for the queue pacing in front of a command.
const QUEUE_MARGIN_SECONDS: f64 = 1.0;
/// Above the core's longest confirmation deadline plus queue pacing. A UI safety net only:
/// normally the bridge reports the result first.
pub const PENDING_TIMEOUT_SECONDS: f64 =
    denon_core::LONGEST_CONFIRM_DEADLINE.as_secs_f64() + QUEUE_MARGIN_SECONDS;
/// For a source or speaker preset switch: without an echo the core asks the receiver and answers
/// within `SWITCH_ANSWER_DEADLINE`.
pub const SWITCH_PENDING_TIMEOUT_SECONDS: f64 =
    denon_core::SWITCH_ANSWER_DEADLINE.as_secs_f64() + QUEUE_MARGIN_SECONDS;
/// For a source request made while a quick select recall of its zone runs: the core holds it
/// until the recall settled and answers within `HELD_SOURCE_ANSWER_DEADLINE`.
pub const HELD_SOURCE_PENDING_TIMEOUT_SECONDS: f64 =
    denon_core::HELD_SOURCE_ANSWER_DEADLINE.as_secs_f64() + QUEUE_MARGIN_SECONDS;

/// Names one sent request; the bridge hands it back with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RequestId(u64);

impl RequestId {
    /// Ids only grow, so a larger number was sent later.
    pub fn number(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy)]
struct Request {
    control: ControlId,
    /// Seconds on the caller's clock.
    sent_at: f64,
    timeout: f64,
}

impl Request {
    fn expires_at(&self) -> f64 {
        self.sent_at + self.timeout
    }
}

#[derive(Debug, Clone, Default)]
pub struct PendingRequests {
    next_id: u64,
    in_flight: BTreeMap<RequestId, Request>,
    /// Ids given up on whose result may still arrive; kept so that a late result is recognised
    /// and cannot release a newer request. Removed when the result arrives.
    expired: BTreeSet<RequestId>,
}

impl PendingRequests {
    pub fn register(&mut self, control: ControlId, now: f64) -> RequestId {
        self.register_with_timeout(control, now, PENDING_TIMEOUT_SECONDS)
    }

    /// For a request that runs several commands, such as a sound mode menu selection.
    pub fn register_with_timeout(
        &mut self,
        control: ControlId,
        now: f64,
        timeout: f64,
    ) -> RequestId {
        let id = RequestId(self.next_id);
        self.next_id += 1;
        self.in_flight.insert(
            id,
            Request {
                control,
                sent_at: now,
                timeout,
            },
        );
        id
    }

    /// Whether the request still awaits its result: not answered, cancelled or given up on.
    pub fn is_in_flight(&self, id: RequestId) -> bool {
        self.in_flight.contains_key(&id)
    }

    pub fn is_pending(&self, control: ControlId) -> bool {
        self.of(control).next().is_some()
    }

    /// When the oldest still unanswered request of the control was sent.
    pub fn since(&self, control: ControlId) -> Option<f64> {
        self.of(control).copied().reduce(f64::min)
    }

    pub fn in_flight(&self, control: ControlId) -> usize {
        self.of(control).count()
    }

    /// Releases the request a result belongs to and names its control. `None` when the request
    /// had already expired or is unknown: that result must not change anything.
    pub fn answer(&mut self, id: RequestId) -> Option<ControlId> {
        if let Some(request) = self.in_flight.remove(&id) {
            return Some(request.control);
        }
        let was_expired = self.expired.remove(&id);
        tracing::debug!(
            ?id,
            was_expired,
            "result for a request that is no longer pending"
        );
        None
    }

    /// Releases a request that was submitted but never reached the receiver.
    pub fn cancel(&mut self, id: RequestId) {
        self.in_flight.remove(&id);
        self.expired.remove(&id);
    }

    /// Gives up on requests older than the timeout; the controls of those given up, oldest
    /// request first.
    pub fn expire(&mut self, now: f64) -> Vec<ControlId> {
        let stale: Vec<RequestId> = self
            .in_flight
            .iter()
            .filter(|(_, request)| now >= request.expires_at())
            .map(|(id, _)| *id)
            .collect();
        let mut controls = Vec::new();
        for id in stale {
            if let Some(request) = self.in_flight.remove(&id) {
                controls.push(request.control);
            }
            self.expired.insert(id);
        }
        controls
    }

    pub fn next_deadline(&self) -> Option<f64> {
        self.in_flight
            .values()
            .map(Request::expires_at)
            .reduce(f64::min)
    }

    fn of(&self, control: ControlId) -> impl Iterator<Item = &f64> {
        self.in_flight
            .values()
            .filter(move |request| request.control == control)
            .map(|request| &request.sent_at)
    }
}

#[cfg(test)]
mod tests {
    use denon_core::Zone;

    use super::*;

    const CONTROL: ControlId = ControlId::Volume(Zone::Main);

    #[test]
    fn safety_net_outlasts_the_core_confirmation_deadline() {
        let deadline = denon_core::LONGEST_CONFIRM_DEADLINE.as_secs_f64();
        assert!(PENDING_TIMEOUT_SECONDS > deadline);
    }

    #[test]
    fn results_out_of_order_release_the_right_requests() {
        let mut pending = PendingRequests::default();
        let first = pending.register(CONTROL, 1.0);
        let second = pending.register(CONTROL, 2.0);
        assert!(pending.answer(second).is_some());
        assert_eq!(pending.since(CONTROL), Some(1.0));
        assert_eq!(pending.in_flight(CONTROL), 1);
        assert!(pending.answer(first).is_some());
        assert!(!pending.is_pending(CONTROL));
    }

    #[test]
    fn an_answered_request_cannot_be_answered_twice() {
        let mut pending = PendingRequests::default();
        let first = pending.register(CONTROL, 1.0);
        let second = pending.register(CONTROL, 2.0);
        assert!(pending.answer(first).is_some());
        assert!(pending.answer(first).is_none());
        assert!(pending.is_pending(CONTROL));
        pending.cancel(second);
        assert!(!pending.is_pending(CONTROL));
    }

    #[test]
    fn an_expired_request_is_forgotten_after_its_late_result() {
        let mut pending = PendingRequests::default();
        let old = pending.register(CONTROL, 1.0);
        assert_eq!(pending.expire(1.0 + PENDING_TIMEOUT_SECONDS), [CONTROL]);
        let newer = pending.register(CONTROL, 5.0);
        assert!(pending.answer(old).is_none());
        assert!(pending.is_pending(CONTROL));
        assert!(pending.answer(newer).is_some());
        assert!(pending.expired.is_empty());
    }

    #[test]
    fn requests_expire_one_by_one() {
        let mut pending = PendingRequests::default();
        pending.register(CONTROL, 1.0);
        pending.register(CONTROL, 3.5);
        assert_eq!(pending.expire(1.0 + PENDING_TIMEOUT_SECONDS), [CONTROL]);
        assert_eq!(pending.since(CONTROL), Some(3.5));
        assert_eq!(pending.next_deadline(), Some(3.5 + PENDING_TIMEOUT_SECONDS));
        assert!(
            pending
                .expire(3.5 + PENDING_TIMEOUT_SECONDS - 0.1)
                .is_empty()
        );
    }

    #[test]
    fn a_long_request_keeps_its_own_timeout() {
        let mut pending = PendingRequests::default();
        let long_timeout = 30.0;
        pending.register_with_timeout(CONTROL, 1.0, long_timeout);
        assert!(pending.expire(1.0 + PENDING_TIMEOUT_SECONDS).is_empty());
        assert_eq!(pending.next_deadline(), Some(1.0 + long_timeout));
        assert_eq!(pending.expire(1.0 + long_timeout), [CONTROL]);
    }

    #[test]
    fn cancelling_an_expired_request_forgets_it() {
        let mut pending = PendingRequests::default();
        let request = pending.register(CONTROL, 1.0);
        assert_eq!(pending.expire(1.0 + PENDING_TIMEOUT_SECONDS), [CONTROL]);
        pending.cancel(request);
        assert!(pending.expired.is_empty());
    }
}
