use std::time::Duration;

use tokio::time::Instant;

pub(crate) const LIVENESS_SILENCE: Duration = Duration::from_secs(30);
pub(crate) const LIVENESS_DEADLINE: Duration = Duration::from_secs(3);
pub(crate) const CONNECT_DEADLINE: Duration = Duration::from_secs(10);
pub(crate) const BACKOFF_STEPS: [Duration; 6] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
    Duration::from_secs(30),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Synchronising,
    Online,
    Waiting { retry_at: Instant },
}

#[derive(Debug)]
pub(crate) struct ConnectionMachine {
    state: ConnectionState,
    consecutive_failures: usize,
    connect_started: Option<Instant>,
    last_line: Option<Instant>,
    probe_sent: Option<Instant>,
}

impl ConnectionMachine {
    pub fn new() -> Self {
        Self {
            state: ConnectionState::Disconnected,
            consecutive_failures: 0,
            connect_started: None,
            last_line: None,
            probe_sent: None,
        }
    }

    pub fn state(&self) -> ConnectionState {
        self.state
    }

    pub fn on_connect_started(&mut self, now: Instant) {
        self.state = ConnectionState::Connecting;
        self.connect_started = Some(now);
        self.last_line = None;
        self.probe_sent = None;
    }

    /// Returns false, changing nothing, unless an attempt is connecting: a result that
    /// arrives after the attempt failed belongs to a connection that no longer exists.
    pub fn on_connected(&mut self) -> bool {
        if self.state != ConnectionState::Connecting {
            return false;
        }
        self.state = ConnectionState::Synchronising;
        true
    }

    /// Returns false, changing nothing, unless the connection is synchronising. Liveness
    /// counts from here, so a receiver that never sent a line is still probed.
    pub fn on_synchronised(&mut self, now: Instant) -> bool {
        if self.state != ConnectionState::Synchronising {
            return false;
        }
        self.state = ConnectionState::Online;
        self.consecutive_failures = 0;
        self.last_line = Some(now);
        self.probe_sent = None;
        true
    }

    /// Returns when the next connection attempt is due.
    pub fn on_failure(&mut self, now: Instant) -> Instant {
        let step = self.consecutive_failures.min(BACKOFF_STEPS.len() - 1);
        let retry_at = now + BACKOFF_STEPS[step];
        self.consecutive_failures += 1;
        self.connect_started = None;
        self.probe_sent = None;
        self.state = ConnectionState::Waiting { retry_at };
        retry_at
    }

    pub fn on_shutdown(&mut self) {
        self.state = ConnectionState::Disconnected;
        self.connect_started = None;
        self.probe_sent = None;
    }

    pub fn on_line_received(&mut self, now: Instant) {
        self.last_line = Some(now);
        self.probe_sent = None;
    }

    pub fn on_liveness_probe_sent(&mut self, now: Instant) {
        self.probe_sent = Some(now);
    }

    pub fn liveness_due(&self, now: Instant) -> bool {
        let silent_since = self.last_line.filter(|_| self.probe_sent.is_none());
        self.state == ConnectionState::Online
            && silent_since.is_some_and(|last| now >= last + LIVENESS_SILENCE)
    }

    pub fn liveness_failed(&self, now: Instant) -> bool {
        self.probe_sent
            .is_some_and(|sent| now >= sent + LIVENESS_DEADLINE)
    }

    /// The earliest instant at which one of the checks above can change its answer.
    pub fn next_check_at(&self) -> Option<Instant> {
        match self.state {
            ConnectionState::Disconnected => None,
            ConnectionState::Waiting { retry_at } => Some(retry_at),
            ConnectionState::Connecting | ConnectionState::Synchronising => self
                .connect_started
                .map(|started| started + CONNECT_DEADLINE),
            ConnectionState::Online => match self.probe_sent {
                Some(sent) => Some(sent + LIVENESS_DEADLINE),
                None => self.last_line.map(|last| last + LIVENESS_SILENCE),
            },
        }
    }

    /// The round gets the whole deadline: connecting and the reads before it take seconds of
    /// their own, and commands sent meanwhile make the round longer.
    pub fn on_first_round_started(&mut self, now: Instant) {
        self.connect_started = Some(now);
    }

    pub fn connect_deadline_passed(&self, now: Instant) -> bool {
        let connecting = matches!(
            self.state,
            ConnectionState::Connecting | ConnectionState::Synchronising
        );
        connecting
            && self
                .connect_started
                .is_some_and(|started| now >= started + CONNECT_DEADLINE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(count: u64) -> Duration {
        Duration::from_secs(count)
    }

    fn millis(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    fn online_machine(start: Instant) -> ConnectionMachine {
        let mut machine = ConnectionMachine::new();
        machine.on_connect_started(start);
        machine.on_connected();
        machine.on_synchronised(start);
        machine
    }

    #[test]
    fn backoff_sequence() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        let delays: Vec<Duration> = (0..7)
            .map(|_| {
                machine.on_connect_started(start);
                machine.on_failure(start) - start
            })
            .collect();
        let expected = [1, 2, 4, 8, 16, 30, 30].map(seconds);
        assert_eq!(delays, expected);
        assert_eq!(
            machine.state(),
            ConnectionState::Waiting {
                retry_at: start + seconds(30)
            }
        );
    }

    #[test]
    fn backoff_resets_after_sync() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        machine.on_failure(start);
        machine.on_failure(start);
        machine.on_connect_started(start);
        machine.on_connected();
        machine.on_synchronised(start);
        assert_eq!(machine.state(), ConnectionState::Online);
        assert_eq!(machine.on_failure(start) - start, seconds(1));
    }

    #[test]
    fn state_follows_the_connect_sequence() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        assert_eq!(machine.state(), ConnectionState::Disconnected);
        machine.on_connect_started(start);
        assert_eq!(machine.state(), ConnectionState::Connecting);
        machine.on_connected();
        assert_eq!(machine.state(), ConnectionState::Synchronising);
    }

    #[test]
    fn liveness_probe_after_silence() {
        let start = Instant::now();
        let machine = online_machine(start);
        assert!(!machine.liveness_due(start + millis(29_900)));
        assert!(machine.liveness_due(start + seconds(30)));
    }

    #[test]
    fn received_line_postpones_the_probe() {
        let start = Instant::now();
        let mut machine = online_machine(start);
        machine.on_line_received(start + seconds(20));
        assert!(!machine.liveness_due(start + seconds(30)));
        assert!(machine.liveness_due(start + seconds(50)));
    }

    #[test]
    fn liveness_failure_after_deadline() {
        let start = Instant::now();
        let mut machine = online_machine(start);
        let probe_at = start + seconds(30);
        assert!(!machine.liveness_failed(probe_at + seconds(10)));
        machine.on_liveness_probe_sent(probe_at);
        assert!(!machine.liveness_due(probe_at + seconds(1)));
        assert!(!machine.liveness_failed(probe_at + millis(2_900)));
        assert!(machine.liveness_failed(probe_at + seconds(3)));
    }

    #[test]
    fn answer_to_probe_clears_the_failure() {
        let start = Instant::now();
        let mut machine = online_machine(start);
        let probe_at = start + seconds(30);
        machine.on_liveness_probe_sent(probe_at);
        machine.on_line_received(probe_at + seconds(1));
        assert!(!machine.liveness_failed(probe_at + seconds(5)));
    }

    #[test]
    fn connect_deadline_covers_sync() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        machine.on_connect_started(start);
        machine.on_connected();
        assert_eq!(machine.state(), ConnectionState::Synchronising);
        assert!(!machine.connect_deadline_passed(start + millis(9_900)));
        assert!(machine.connect_deadline_passed(start + seconds(10)));
    }

    #[test]
    fn late_sync_completion_after_failure_is_ignored() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        machine.on_connect_started(start);
        machine.on_connected();
        let retry_at = machine.on_failure(start);
        assert!(!machine.on_synchronised(start));
        assert!(!machine.on_connected());
        assert_eq!(machine.state(), ConnectionState::Waiting { retry_at });
    }

    #[test]
    fn liveness_is_seeded_at_synchronisation() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        machine.on_connect_started(start);
        machine.on_connected();
        assert!(machine.on_synchronised(start));
        assert!(machine.liveness_due(start + seconds(30)));
    }

    #[test]
    fn next_check_follows_the_state() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        assert_eq!(machine.next_check_at(), None);
        machine.on_connect_started(start);
        assert_eq!(machine.next_check_at(), Some(start + CONNECT_DEADLINE));
        machine.on_connected();
        machine.on_synchronised(start + seconds(2));
        assert_eq!(
            machine.next_check_at(),
            Some(start + seconds(2) + LIVENESS_SILENCE)
        );
        machine.on_liveness_probe_sent(start + seconds(40));
        assert_eq!(
            machine.next_check_at(),
            Some(start + seconds(40) + LIVENESS_DEADLINE)
        );
        let retry_at = machine.on_failure(start + seconds(43));
        assert_eq!(machine.next_check_at(), Some(retry_at));
        machine.on_shutdown();
        assert_eq!(machine.state(), ConnectionState::Disconnected);
        assert_eq!(machine.next_check_at(), None);
    }

    /// The device info read before the round can take seconds of its own.
    #[test]
    fn the_first_round_has_its_own_deadline() {
        let start = Instant::now();
        let mut machine = ConnectionMachine::new();
        machine.on_connect_started(start);
        machine.on_connected();
        machine.on_first_round_started(start + seconds(4));
        assert!(!machine.connect_deadline_passed(start + seconds(13)));
        assert!(machine.connect_deadline_passed(start + seconds(14)));
    }

    #[test]
    fn connect_deadline_ignored_once_online() {
        let start = Instant::now();
        let machine = online_machine(start);
        assert!(!machine.connect_deadline_passed(start + seconds(60)));
    }
}
