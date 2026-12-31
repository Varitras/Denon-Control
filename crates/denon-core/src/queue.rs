use std::collections::VecDeque;
use std::time::Duration;

use denon_protocol::Command;
use tokio::time::Instant;

use crate::telnet_io::TELNET_COMMAND_INTERVAL;

/// A command arriving exactly one interval after the previous one can reach the receiver
/// slightly closer than that and be dropped, so sends keep a little extra distance.
pub(crate) const TELNET_SEND_MARGIN: Duration = Duration::from_millis(20);
/// The protocol sheet (note J) asks for at least one second after `PWON` before the next
/// command; the receiver is still starting up and may ignore what arrives earlier.
pub(crate) const POWER_ON_SETTLE: Duration = Duration::from_secs(1);
/// While the first round runs, this many of its queries go out after each command. A volume drag
/// hands on commands as fast as they can be sent; without a share for the queries the round would
/// not end before the connection's deadline.
const QUERIES_PER_EARLY_COMMAND: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Priority {
    Application,
    Internal,
}

/// What the send queue holds, for the reads and HEOS requests that wait for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueLoad {
    Empty,
    /// Only commands that wait behind a held source request.
    OnlyHeld,
    /// The receiver is being read; beside that only held commands wait.
    OnlyQueries,
    Sending,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct QueuedCommand {
    pub command: Command,
    /// Lets the actor match a coalesced-away item to the caller waiting for it.
    pub ticket: u64,
    /// Its place in the order the callers asked in; 0 for the actor's own queries.
    pub asked_at: u64,
    /// The caller allowed volumes above the quiet limit.
    pub loud: bool,
}

/// Paced send queue. Time is passed in (tokio's `Instant`, so the actor can run it on a
/// paused clock); the queue never reads a clock itself.
#[derive(Debug)]
pub(crate) struct CommandQueue {
    application: VecDeque<QueuedCommand>,
    internal: VecDeque<QueuedCommand>,
    ready_at: Instant,
    /// Queries that go before the next application command.
    queries_first: usize,
}

impl CommandQueue {
    pub fn new(now: Instant) -> Self {
        Self {
            application: VecDeque::new(),
            internal: VecDeque::new(),
            ready_at: now,
            queries_first: 0,
        }
    }

    /// Returns the older item that `item` replaced, if any, so its caller can be answered.
    /// Coalescing works within one priority lane only: application commands and internal
    /// queries never share a coalescing key, so merging across lanes would gain nothing.
    ///
    /// The replacement takes the older item's queue position: a volume drag must not jump
    /// behind commands that were queued after its first move. A command queued after the older
    /// item that may move the same value (`CoalescingKey::is_moved_by`) stops that, since the
    /// newest set must stay the last word.
    pub fn push(&mut self, item: QueuedCommand, priority: Priority) -> Option<QueuedCommand> {
        let lane = match priority {
            Priority::Application => &mut self.application,
            Priority::Internal => &mut self.internal,
        };
        let Some(key) = item.command.coalescing_key() else {
            lane.push_back(item);
            return None;
        };
        let existing = lane
            .iter()
            .rposition(|queued| queued.command.coalescing_key() == Some(key));
        let moved_after = |position: usize| {
            lane.iter()
                .skip(position + 1)
                .any(|queued| key.is_moved_by(&queued.command))
        };
        match existing {
            Some(position) if !moved_after(position) => {
                Some(std::mem::replace(&mut lane[position], item))
            }
            _ => {
                lane.push_back(item);
                None
            }
        }
    }

    /// Pops the first application command that `waits` lets go, else the first internal query.
    /// A waiting command keeps its place without blocking the ones behind it; `waits` sees the
    /// application lane in order, so it can keep later commands behind a waiting one.
    /// While `first_round_runs`, queries get their share between the commands.
    /// When nothing may go, the next try is one send interval later, so the actor does not spin.
    pub fn pop_ready(
        &mut self,
        now: Instant,
        first_round_runs: bool,
        mut waits: impl FnMut(&Command) -> bool,
    ) -> Option<QueuedCommand> {
        if now < self.ready_at || self.is_empty() {
            return None;
        }
        self.ready_at = now + TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN;
        if !first_round_runs {
            self.queries_first = 0;
        }
        if self.queries_first > 0
            && let Some(query) = self.internal.pop_front()
        {
            self.queries_first -= 1;
            return Some(query);
        }
        let passing = self
            .application
            .iter()
            .position(|queued| !waits(&queued.command));
        match passing {
            Some(position) => {
                self.queries_first = QUERIES_PER_EARLY_COMMAND;
                self.application.remove(position)
            }
            None => self.internal.pop_front(),
        }
    }

    /// Takes out the application commands `is_dropped` names, so their callers can be answered;
    /// it sees them in order.
    pub fn drop_commands(
        &mut self,
        mut is_dropped: impl FnMut(&Command) -> bool,
    ) -> Vec<QueuedCommand> {
        let (dropped, kept) = std::mem::take(&mut self.application)
            .into_iter()
            .partition(|queued| is_dropped(&queued.command));
        self.application = kept;
        dropped.into()
    }

    /// Whether `command` is still to be sent.
    pub fn contains(&self, command: &Command) -> bool {
        let mut queued = self.application.iter().chain(&self.internal);
        queued.any(|queued| queued.command == *command)
    }

    /// `waits` as in `pop_ready`.
    pub fn load(&self, mut waits: impl FnMut(&Command) -> bool) -> QueueLoad {
        if self.is_empty() {
            return QueueLoad::Empty;
        }
        if !self.application.iter().all(|queued| waits(&queued.command)) {
            return QueueLoad::Sending;
        }
        if self.internal.is_empty() {
            QueueLoad::OnlyHeld
        } else {
            QueueLoad::OnlyQueries
        }
    }

    /// Holds the next send until `POWER_ON_SETTLE` after `sent_at`, the moment `PWON` went out.
    pub fn hold_after_power_on(&mut self, sent_at: Instant) {
        self.ready_at = self.ready_at.max(sent_at + POWER_ON_SETTLE);
    }

    pub fn next_ready_at(&self) -> Option<Instant> {
        if self.is_empty() {
            return None;
        }
        Some(self.ready_at)
    }

    pub fn is_empty(&self) -> bool {
        self.application.is_empty() && self.internal.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use denon_protocol::{Volume, Zone};

    fn set_volume(zone: Zone, digits: &str) -> Command {
        Command::SetVolume {
            zone,
            volume: Volume::from_telnet(digits).unwrap(),
        }
    }

    fn item(command: Command, ticket: u64) -> QueuedCommand {
        QueuedCommand {
            command,
            ticket,
            asked_at: ticket,
            loud: false,
        }
    }

    fn mute(ticket: u64) -> QueuedCommand {
        item(
            Command::Mute {
                zone: Zone::Main,
                muted: true,
            },
            ticket,
        )
    }

    const STEP: Duration = Duration::from_millis(10);

    fn never_waits(_: &Command) -> bool {
        false
    }

    fn drain(queue: &mut CommandQueue, start: Instant) -> Vec<(Duration, QueuedCommand)> {
        let mut popped = Vec::new();
        let mut now = start;
        while !queue.is_empty() {
            if let Some(entry) = queue.pop_ready(now, false, never_waits) {
                popped.push((now - start, entry));
            }
            now += STEP;
        }
        popped
    }

    #[test]
    fn never_two_pops_within_interval() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        for ticket in 0..5 {
            queue.push(mute(ticket), Priority::Application);
        }
        let pops = drain(&mut queue, start);
        assert_eq!(pops.len(), 5);
        assert_eq!(pops[0].0, Duration::ZERO);
        for pair in pops.windows(2) {
            assert!(pair[1].0 - pair[0].0 >= TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN);
        }
    }

    #[test]
    fn next_ready_at_reports_the_paced_instant() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        assert_eq!(queue.next_ready_at(), None);
        queue.push(mute(1), Priority::Application);
        queue.push(mute(2), Priority::Application);
        assert_eq!(queue.next_ready_at(), Some(start));
        queue.pop_ready(start, false, never_waits).unwrap();
        let expected = start + TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN;
        assert_eq!(queue.next_ready_at(), Some(expected));
        assert!(
            queue
                .pop_ready(expected - STEP, false, never_waits)
                .is_none()
        );
        assert_eq!(
            queue
                .pop_ready(expected, false, never_waits)
                .unwrap()
                .ticket,
            2
        );
    }

    #[test]
    fn power_on_holds_the_next_send() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        queue.push(mute(1), Priority::Application);
        queue.push(mute(2), Priority::Application);
        queue.pop_ready(start, false, never_waits).unwrap();
        queue.hold_after_power_on(start);
        assert_eq!(queue.next_ready_at(), Some(start + POWER_ON_SETTLE));
        assert!(
            queue
                .pop_ready(start + POWER_ON_SETTLE - STEP, false, never_waits)
                .is_none()
        );
        assert_eq!(
            queue
                .pop_ready(start + POWER_ON_SETTLE, false, never_waits)
                .unwrap()
                .ticket,
            2
        );
    }

    #[test]
    fn application_before_internal() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        queue.push(mute(1), Priority::Internal);
        queue.push(mute(2), Priority::Application);
        queue.push(mute(3), Priority::Application);
        let order: Vec<u64> = drain(&mut queue, start)
            .into_iter()
            .map(|(_, popped)| popped.ticket)
            .collect();
        assert_eq!(order, vec![2, 3, 1]);
    }

    #[test]
    fn a_waiting_command_lets_later_commands_and_queries_pass() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        let waiting = Command::SelectSource {
            zone: Zone::Main,
            source: denon_protocol::Source::Known(denon_protocol::KnownSource::Tv),
        };
        queue.push(item(waiting.clone(), 1), Priority::Application);
        queue.push(mute(2), Priority::Application);
        queue.push(mute(3), Priority::Internal);
        let holds_the_source = |command: &Command| *command == waiting;
        let pace = TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN;
        let first = queue.pop_ready(start, false, holds_the_source).unwrap();
        let second = queue
            .pop_ready(start + pace, false, holds_the_source)
            .unwrap();
        assert_eq!((first.ticket, second.ticket), (2, 3));
        let only_the_held_left = start + pace * 2;
        assert!(
            queue
                .pop_ready(only_the_held_left, false, holds_the_source)
                .is_none()
        );
        let retry_at = only_the_held_left + pace;
        assert_eq!(queue.next_ready_at(), Some(retry_at));
        let released = queue.pop_ready(retry_at, false, never_waits);
        assert_eq!(released.map(|popped| popped.ticket), Some(1));
    }

    /// Replacing the first set in place moved the newest set ahead of the
    /// step, so the receiver ended one step away from the last requested volume.
    #[test]
    fn a_volume_step_between_two_sets_keeps_the_last_set_last() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        let step = Command::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        queue.push(item(set_volume(Zone::Main, "40"), 1), Priority::Application);
        queue.push(item(step.clone(), 2), Priority::Application);
        queue.push(item(set_volume(Zone::Main, "60"), 3), Priority::Application);
        let replaced = queue.push(item(set_volume(Zone::Main, "70"), 4), Priority::Application);
        assert_eq!(replaced.map(|older| older.ticket), Some(3));
        let sent: Vec<Command> = drain(&mut queue, start)
            .into_iter()
            .map(|(_, popped)| popped.command)
            .collect();
        assert_eq!(
            sent,
            vec![
                set_volume(Zone::Main, "40"),
                step,
                set_volume(Zone::Main, "70"),
            ]
        );
    }

    /// Tickets in the order sent, after volume 1, `between` as 2 and volume 3 of `zone`.
    fn order_around(zone: Zone, between: Command) -> Vec<u64> {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        queue.push(item(set_volume(zone, "55"), 1), Priority::Application);
        queue.push(item(between, 2), Priority::Application);
        queue.push(item(set_volume(zone, "40"), 3), Priority::Application);
        drain(&mut queue, start)
            .into_iter()
            .map(|(_, popped)| popped.ticket)
            .collect()
    }

    /// Put in the first set's place, the last volume asked for went out before a recall, which
    /// then set the louder one stored with it. Switched on, a zone may take a power-on volume.
    #[test]
    fn a_volume_stays_behind_what_may_set_another_one() {
        let recall = |zone| Command::QuickSelectRecall { zone, slot: 1 };
        let switch_on = |zone| Command::ZonePower { zone, on: true };
        let select = |zone| Command::SelectSource {
            zone,
            source: denon_protocol::Source::Known(denon_protocol::KnownSource::Tv),
        };
        let all_on = Command::SystemPower { on: true };
        let both = [(Zone::Main, Zone::Zone2), (Zone::Zone2, Zone::Main)];
        for (zone, other) in both {
            for between in [recall(zone), switch_on(zone), all_on.clone()] {
                let order = order_around(zone, between.clone());
                assert_eq!(order, [1, 2, 3], "{between:?} for {zone:?}");
            }
            for between in [recall(other), switch_on(other)] {
                let order = order_around(zone, between.clone());
                assert_eq!(order, [3, 2], "{between:?} for {zone:?}");
            }
        }
        // A source switches zone 2 on, the main zone not.
        assert_eq!(order_around(Zone::Zone2, select(Zone::Zone2)), [1, 2, 3]);
        assert_eq!(order_around(Zone::Main, select(Zone::Main)), [3, 2]);
        assert_eq!(order_around(Zone::Main, select(Zone::Zone2)), [3, 2]);
    }

    #[test]
    fn volume_commands_coalesce_per_zone() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        assert!(
            queue
                .push(item(set_volume(Zone::Main, "40"), 1), Priority::Application)
                .is_none()
        );
        queue.push(
            item(set_volume(Zone::Zone2, "30"), 2),
            Priority::Application,
        );
        let first = queue
            .push(item(set_volume(Zone::Main, "41"), 3), Priority::Application)
            .unwrap();
        let second = queue
            .push(item(set_volume(Zone::Main, "42"), 4), Priority::Application)
            .unwrap();
        assert_eq!((first.ticket, second.ticket), (1, 3));

        let remaining: Vec<QueuedCommand> = drain(&mut queue, start)
            .into_iter()
            .map(|(_, popped)| popped)
            .collect();
        // The merged item keeps the first item's position (ahead of Zone2) but carries the
        // newest content, so a volume drag does not jump behind later commands.
        assert_eq!(
            remaining,
            vec![
                item(set_volume(Zone::Main, "42"), 4),
                item(set_volume(Zone::Zone2, "30"), 2),
            ]
        );
    }

    #[test]
    fn step_volume_never_coalesces() {
        let mut queue = CommandQueue::new(Instant::now());
        let step = |ticket| {
            item(
                Command::StepVolume {
                    zone: Zone::Main,
                    up: true,
                },
                ticket,
            )
        };
        assert!(queue.push(step(1), Priority::Application).is_none());
        assert!(queue.push(step(2), Priority::Application).is_none());
        assert!(!queue.is_empty());
    }
}
