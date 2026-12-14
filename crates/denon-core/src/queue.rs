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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Priority {
    Application,
    Internal,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct QueuedCommand {
    pub command: Command,
    /// Lets the actor match a coalesced-away item to the caller waiting for it.
    pub ticket: u64,
}

/// Paced send queue. Time is passed in (tokio's `Instant`, so the actor can run it on a
/// paused clock); the queue never reads a clock itself.
#[derive(Debug)]
pub(crate) struct CommandQueue {
    application: VecDeque<QueuedCommand>,
    internal: VecDeque<QueuedCommand>,
    ready_at: Instant,
}

impl CommandQueue {
    pub fn new(now: Instant) -> Self {
        Self {
            application: VecDeque::new(),
            internal: VecDeque::new(),
            ready_at: now,
        }
    }

    /// Returns the older item that `item` replaced, if any, so its caller can be answered.
    /// Coalescing works within one priority lane only: application commands and internal
    /// queries never share a coalescing key, so merging across lanes would gain nothing.
    ///
    /// The replacement takes the older item's queue position: a volume drag must not jump
    /// behind commands that were queued after its first move. A step of the same value queued
    /// after the older item stops that, since the newest set must stay the last word.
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

    pub fn pop_ready(&mut self, now: Instant) -> Option<QueuedCommand> {
        if now < self.ready_at {
            return None;
        }
        let popped = self
            .application
            .pop_front()
            .or_else(|| self.internal.pop_front())?;
        self.ready_at = now + TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN;
        Some(popped)
    }

    /// Puts back an application command that was popped but must wait; it stays first in line.
    pub fn put_back(&mut self, item: QueuedCommand) {
        self.application.push_front(item);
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
        QueuedCommand { command, ticket }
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

    fn drain(queue: &mut CommandQueue, start: Instant) -> Vec<(Duration, QueuedCommand)> {
        let mut popped = Vec::new();
        let mut now = start;
        while !queue.is_empty() {
            if let Some(entry) = queue.pop_ready(now) {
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
        queue.pop_ready(start).unwrap();
        let expected = start + TELNET_COMMAND_INTERVAL + TELNET_SEND_MARGIN;
        assert_eq!(queue.next_ready_at(), Some(expected));
        assert!(queue.pop_ready(expected - STEP).is_none());
        assert_eq!(queue.pop_ready(expected).unwrap().ticket, 2);
    }

    #[test]
    fn power_on_holds_the_next_send() {
        let start = Instant::now();
        let mut queue = CommandQueue::new(start);
        queue.push(mute(1), Priority::Application);
        queue.push(mute(2), Priority::Application);
        queue.pop_ready(start).unwrap();
        queue.hold_after_power_on(start);
        assert_eq!(queue.next_ready_at(), Some(start + POWER_ON_SETTLE));
        assert!(queue.pop_ready(start + POWER_ON_SETTLE - STEP).is_none());
        assert_eq!(queue.pop_ready(start + POWER_ON_SETTLE).unwrap().ticket, 2);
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
