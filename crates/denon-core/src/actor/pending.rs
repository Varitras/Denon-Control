//! Commands sent to the receiver that wait for the state line confirming them.

use std::collections::BTreeMap;
use std::mem::discriminant;
use std::time::Duration;

use denon_protocol::{
    ChangeFamily, Command, ConfirmationRule, DeviceDetail, DeviceDetailKind, QueryTarget,
    SetupQuery, SetupValueKind, StateChange, Zone,
};
use tokio::sync::oneshot;
use tokio::time::Instant;

use super::Confirmation;
use super::overtaking::{
    EVERY_ZONE, is_all_zone_stereo, moves_besides, moves_volume_besides, sets_sound_mode,
};
use crate::error::Error;

pub(crate) const COMMAND_CONFIRM_DEADLINE: Duration = Duration::from_secs(1);
/// Zone 2 answers `Z2ON`, `Z2<source>` and `Z2QUICK<n>` only after 2.04-2.10 s (measured on the
/// X3800H, 2026-10-23); every other command within the second.
pub(crate) const ZONE2_SLOW_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// Sound mode sets, steps and category selectors answer after 1.04-1.21 s, the whole menu list
/// after 1.55-1.7 s (measured on the X3800H, 2026-10-23/24).
pub(crate) const SOUND_MODE_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// A main zone source set answered after 0.07-1.2 s (`SIMPLAY` 1.07 s and 1.2 s) and a quick
/// select recall after 1.97 s (X3800H, 2026-11-15); the one-second deadline reported carried-out
/// switches as not confirmed.
pub(crate) const MAIN_ZONE_SLOW_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// A speaker setup list query is confirmed by its `END` line, 0.03-0.42 s after its first line;
/// lists queued together are answered one after the other, the last `END` ~0.6 s after its query
/// (device check 2026-10-25).
pub(crate) const SPEAKER_SETUP_LIST_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// A speaker preset switch is echoed after 0.97-1.94 s, behind the preset's whole speaker setup
/// (write probe 2026-10-25).
pub(crate) const SPEAKER_PRESET_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// Headphones that had just been connected were back after 0.6 s and gone after 0.8 s (X3800H,
/// 2026-12-26). The headphones take part in both, so others may be slower.
pub(crate) const BLUETOOTH_HEADPHONES_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// The receiver answers in order. `SSGEQSPS ?`, asked after a set of the graphic EQ's speakers, and
/// the set itself are each followed by all curves for up to 0.9 s (X3800H, 2026-12-24).
pub(crate) const EQUALIZER_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// The on-screen menu echoed its set after 0.17-0.21 s, but after 1.68 s during a state burst
/// (X3800H probes 2026-12-13).
pub(crate) const ON_SCREEN_MENU_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// All Zone Stereo echoes its start after 2.19 s, its stop after 0.17 s (X3800H, 2026-12-20).
pub(crate) const ALL_ZONE_STEREO_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// How long after its echo a requested Dirac slot is watched for the drop to Off. The receiver
/// echoes a slot it does not take and then sends `PSDIRAC OFF`: 0.2 s later in the probes of
/// 2026-12-13, 0.65 s later on another occasion, so the window is set well above the slower one.
/// Echo (within the one-second deadline) plus window stays under the longest deadline.
pub(crate) const DIRAC_DROP_WINDOW: Duration = Duration::from_secs(1);
/// How long after the echo of a command the other values it moves (`moves_besides`) may still
/// follow. Meanwhile a command for such a value is sent even when the receiver already reports
/// the asked value, as that report may be the one before. A source switch was followed by the
/// new source's Dirac slot 0.28-0.32 s later (X3800H, 2026-12-15), but up to 1.6 s later in later
/// recordings; the receiver's per-source lists and the wait for the new source's slot, which
/// asks the receiver when nothing tells it (`Snapshot::dirac_slot_awaited`), cover that late
/// case. A quick select recall sent its source line before the echo in every measurement.
pub(crate) const SIDE_EFFECT_WINDOW: Duration = Duration::from_secs(1);
/// How long after the echo of a command that may move a zone's volume that volume counts as
/// unknown when the receiver reports none. A step up from the level known before could pass the
/// quiet limit, so this is well above `SIDE_EFFECT_WINDOW`; it ends at all because the receiver
/// sends no volume line when the volume stays (quick selects recorded 2026-12-15).
pub(crate) const VOLUME_REPORT_DEADLINE: Duration = LONGEST_CONFIRM_DEADLINE;
/// No sent command waits longer for its echo; front ends keep their own safety nets above it.
/// A switch is asked about after that, see `SWITCH_ANSWER_DEADLINE`.
pub const LONGEST_CONFIRM_DEADLINE: Duration = Duration::from_secs(3);
/// How often a switch left without its echo is asked about. Each answers at once on a working
/// link, so one lost line is bridged and a receiver that answers none does not keep the caller.
const QUESTIONS: u32 = 3;
/// The longest a switch that is asked about (`is_asked_about`) waits for its answer.
pub const SWITCH_ANSWER_DEADLINE: Duration =
    LONGEST_CONFIRM_DEADLINE.saturating_add(COMMAND_CONFIRM_DEADLINE.saturating_mul(QUESTIONS));
/// The longest a source request held behind a quick select recall of its zone waits for its
/// answer: the recall's deadline, the source window after the recall's echo, then the source's
/// own deadline.
pub const HELD_SOURCE_ANSWER_DEADLINE: Duration = LONGEST_CONFIRM_DEADLINE
    .saturating_add(SIDE_EFFECT_WINDOW)
    .saturating_add(SWITCH_ANSWER_DEADLINE);

/// Whether the receiver is asked where it ended up when the echo of `command` does not come: a
/// speaker preset and a source decide what later values belong to, so not knowing them would
/// send those to the wrong place.
pub fn is_asked_about(command: &Command) -> bool {
    question(&command.confirmation()).is_some()
}

/// The query about a switch that waits for `rule`, and the lines that answer it.
fn question(rule: &ConfirmationRule) -> Option<(QueryTarget, ChangeFamily)> {
    let ConfirmationRule::Exact(expected) = rule else {
        return None;
    };
    match expected {
        StateChange::ZoneSource { zone, .. } => {
            let query = match zone {
                Zone::Main => QueryTarget::MainSource,
                Zone::Zone2 => QueryTarget::Zone2,
            };
            Some((query, ChangeFamily::ZoneSource(*zone)))
        }
        StateChange::DeviceDetail(DeviceDetail::SpeakerPreset(_)) => {
            let preset = DeviceDetailKind::SpeakerPreset;
            Some((
                QueryTarget::DeviceDetail(preset),
                ChangeFamily::DeviceDetail(preset),
            ))
        }
        _ => None,
    }
}

/// How long the receiver may take to confirm `command`.
pub(crate) fn confirm_deadline(command: &Command) -> Duration {
    let is_sound_mode_command = matches!(
        command,
        Command::SelectSoundMode(_)
            | Command::SelectSoundModeCategory(_)
            | Command::StepSoundMode { .. }
            | Command::Query(QueryTarget::SoundModeMenu)
    );
    if is_sound_mode_command {
        return SOUND_MODE_CONFIRM_DEADLINE;
    }
    let is_slow_zone2_command = matches!(
        command,
        Command::ZonePower {
            zone: Zone::Zone2,
            on: true
        } | Command::SelectSource {
            zone: Zone::Zone2,
            ..
        } | Command::QuickSelectRecall {
            zone: Zone::Zone2,
            ..
        }
    );
    if is_slow_zone2_command {
        return ZONE2_SLOW_CONFIRM_DEADLINE;
    }
    let is_slow_main_zone_command = matches!(
        command,
        Command::SelectSource {
            zone: Zone::Main,
            ..
        } | Command::QuickSelectRecall {
            zone: Zone::Main,
            ..
        }
    );
    if is_slow_main_zone_command {
        return MAIN_ZONE_SLOW_CONFIRM_DEADLINE;
    }
    let is_speaker_setup_list = matches!(
        command,
        Command::Query(QueryTarget::SpeakerSetup(kind)) if kind.has_end_marker()
    );
    let is_setup_value_list = matches!(
        command,
        Command::Query(QueryTarget::SetupValues(query)) if query.has_end_marker()
    ) || matches!(
        command,
        Command::Query(QueryTarget::SetupValue(kind)) if kind.query().has_end_marker()
    );
    let is_source_list = matches!(
        command,
        Command::Query(QueryTarget::SourceHdcp | QueryTarget::SourceSignalFormats)
    );
    let is_trigger_list = matches!(command, Command::SetTriggerEntry { .. });
    if is_speaker_setup_list || is_setup_value_list || is_source_list || is_trigger_list {
        return SPEAKER_SETUP_LIST_CONFIRM_DEADLINE;
    }
    let is_speaker_preset = matches!(
        command,
        Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(_))
    );
    if is_speaker_preset {
        return SPEAKER_PRESET_CONFIRM_DEADLINE;
    }
    let is_headphones_connection = matches!(
        command,
        Command::SetDeviceDetail(DeviceDetail::BluetoothHeadphones(_))
    );
    if is_headphones_connection {
        return BLUETOOTH_HEADPHONES_CONFIRM_DEADLINE;
    }
    if waits_behind_equalizer_curves(command) {
        return EQUALIZER_CONFIRM_DEADLINE;
    }
    if is_all_zone_stereo(command) {
        return ALL_ZONE_STEREO_CONFIRM_DEADLINE;
    }
    if matches!(command, Command::OnScreenMenu { .. }) {
        return ON_SCREEN_MENU_CONFIRM_DEADLINE;
    }
    COMMAND_CONFIRM_DEADLINE
}

/// The lists of curves have the longer deadline of a list anyway.
fn waits_behind_equalizer_curves(command: &Command) -> bool {
    matches!(
        command,
        Command::SetEqualizerCurve(_)
            | Command::SetSetupValue {
                kind: SetupValueKind::EqualizerSpeakers,
                ..
            }
            | Command::Query(QueryTarget::SetupValues(
                SetupQuery::EqualizerSpeakers | SetupQuery::EqualizerCurveOfAll,
            ))
    )
}

pub(super) type Reply = oneshot::Sender<Result<Confirmation, Error>>;

/// The outcome for one sent command, so synchronisation can follow its own queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Resolved {
    pub ticket: u64,
    pub confirmed: bool,
}

struct Awaited {
    ticket: u64,
    line: String,
    command: Command,
    rule: ConfirmationRule,
    sent_at: Instant,
    expires_at: Instant,
    /// How often the receiver was asked about the switch; see `ask_again`.
    questions: u32,
    /// The zones whose volume the receiver reported while the command waited.
    reported_volumes: Vec<Zone>,
    /// A later command of the same kind went out since; see `overtakes`.
    is_overtaken: bool,
    replies: Vec<Reply>,
}

impl Awaited {
    /// The receiver was asked and names another value: it did not take the switch. The line may
    /// repeat the value already known.
    fn is_denied_by(&self, change: &StateChange) -> bool {
        let was_asked = self.questions > 0;
        was_asked && question(&self.rule).is_some_and(|(_, answers)| answers.contains(change))
    }
}

/// A requested Dirac slot that was echoed and is watched for the receiver dropping it to Off.
struct Settling {
    ticket: u64,
    line: String,
    latency: Duration,
    settled_at: Instant,
    replies: Vec<Reply>,
}

#[derive(Default)]
pub(super) struct Confirmations {
    awaited: Vec<Awaited>,
    settling: Vec<Settling>,
    /// The echoed commands that may still move other values, each with the end of its window.
    side_effects: Vec<(Command, Instant)>,
    /// The zones whose volume an echoed command may have moved and that reported none since,
    /// each with the end of that wait.
    unreported_volumes: BTreeMap<Zone, Instant>,
}

impl Confirmations {
    pub fn expect(
        &mut self,
        ticket: u64,
        line: String,
        command: Command,
        sent_at: Instant,
        replies: Vec<Reply>,
    ) {
        for earlier in &mut self.awaited {
            earlier.is_overtaken |= overtakes(&command, &earlier.command);
        }
        self.awaited.push(Awaited {
            ticket,
            line,
            rule: command.confirmation(),
            sent_at,
            expires_at: sent_at + confirm_deadline(&command),
            command,
            questions: 0,
            reported_volumes: Vec::new(),
            is_overtaken: false,
            replies,
        });
    }

    /// Every command the line confirms is answered: the receiver echoes a value once, even
    /// when two waiting commands asked for it.
    pub fn on_change(&mut self, change: &StateChange, now: Instant) -> Vec<Resolved> {
        let mut resolved = self.refuse_dropped_slots(change);
        self.note_volume_report(change);
        let (confirmed, waiting): (Vec<Awaited>, Vec<Awaited>) = std::mem::take(&mut self.awaited)
            .into_iter()
            .partition(|awaited: &Awaited| awaited.rule.is_confirmed_by(change));
        let (denied, waiting) = waiting
            .into_iter()
            .partition(|awaited: &Awaited| awaited.is_denied_by(change));
        self.awaited = waiting;
        resolved.extend(unconfirmed(denied));
        for awaited in confirmed {
            self.expect_moved_volumes(&awaited, now);
            self.side_effects
                .push((awaited.command, now + SIDE_EFFECT_WINDOW));
            let latency = now.duration_since(awaited.sent_at);
            if is_dirac_slot_request(&awaited.rule) {
                self.settling.push(Settling {
                    ticket: awaited.ticket,
                    line: awaited.line,
                    latency,
                    settled_at: now + DIRAC_DROP_WINDOW,
                    replies: awaited.replies,
                });
                continue;
            }
            let confirmation = Confirmation {
                line: awaited.line,
                latency,
                sent: true,
            };
            answer(awaited.replies, &Ok(confirmation));
            resolved.push(Resolved {
                ticket: awaited.ticket,
                confirmed: true,
            });
        }
        resolved
    }

    /// The answer to an own command still waiting, such as a step sent before the recall took
    /// effect, tells the volume before the waiting commands moved it.
    fn note_volume_report(&mut self, change: &StateChange) {
        let StateChange::ZoneVolume { zone, .. } = change else {
            return;
        };
        self.unreported_volumes.remove(zone);
        let is_answer = |awaited: &Awaited| awaited.rule.is_confirmed_by(change);
        if self.awaited.iter().any(is_answer) {
            return;
        }
        for awaited in &mut self.awaited {
            awaited.reported_volumes.push(*zone);
        }
    }

    fn expect_moved_volumes(&mut self, echoed: &Awaited, now: Instant) {
        let unreported = EVERY_ZONE.iter().filter(|zone| {
            moves_volume_besides(&echoed.command, **zone) && !echoed.reported_volumes.contains(zone)
        });
        for zone in unreported {
            self.unreported_volumes
                .insert(*zone, now + VOLUME_REPORT_DEADLINE);
        }
    }

    /// `PSDIRAC OFF` while a requested slot is still watched: the receiver did not take it.
    fn refuse_dropped_slots(&mut self, change: &StateChange) -> Vec<Resolved> {
        if *change != StateChange::DiracActiveSlot(None) {
            return Vec::new();
        }
        std::mem::take(&mut self.settling)
            .into_iter()
            .map(|settling| {
                let error = Error::Unconfirmed {
                    command: settling.line,
                };
                answer(settling.replies, &Err(error));
                Resolved {
                    ticket: settling.ticket,
                    confirmed: false,
                }
            })
            .collect()
    }

    /// A command the receiver never answers is carried out once its line is written; `None`
    /// for every other command, which waits for its line.
    pub fn written(&mut self, ticket: u64) -> Option<Resolved> {
        let position = self.awaited.iter().position(|awaited| {
            awaited.ticket == ticket && awaited.rule == ConfirmationRule::Unanswered
        })?;
        let awaited = self.awaited.remove(position);
        let confirmation = Confirmation {
            line: awaited.line,
            latency: Duration::ZERO,
            sent: true,
        };
        answer(awaited.replies, &Ok(confirmation));
        Some(Resolved {
            ticket,
            confirmed: true,
        })
    }

    pub fn expire(&mut self, now: Instant) -> Vec<Resolved> {
        self.side_effects
            .retain(|(_, window_ends)| now < *window_ends);
        self.unreported_volumes.retain(|_, ends| now < *ends);
        let mut resolved = self.settle_kept_slots(now);
        let (expired, waiting) = std::mem::take(&mut self.awaited)
            .into_iter()
            .partition(|awaited: &Awaited| now >= awaited.expires_at);
        self.awaited = waiting;
        resolved.extend(unconfirmed(expired));
        resolved
    }

    /// The queries about the switches whose echo is overdue; each then waits for its answer.
    /// Call before `expire`, which gives up on those asked about often enough.
    pub fn ask_again(&mut self, now: Instant) -> Vec<QueryTarget> {
        let overdue = self
            .awaited
            .iter_mut()
            .filter(|awaited| now >= awaited.expires_at && awaited.questions < QUESTIONS);
        overdue
            .filter_map(|awaited| {
                let (query, _) = question(&awaited.rule)?;
                awaited.questions += 1;
                awaited.expires_at = now + COMMAND_CONFIRM_DEADLINE;
                Some(query)
            })
            .collect()
    }

    /// A requested slot still active when its window ends was taken.
    fn settle_kept_slots(&mut self, now: Instant) -> Vec<Resolved> {
        let (kept, watched) = std::mem::take(&mut self.settling)
            .into_iter()
            .partition(|settling: &Settling| now >= settling.settled_at);
        self.settling = watched;
        kept.into_iter()
            .map(|settling| {
                let confirmation = Confirmation {
                    line: settling.line,
                    latency: settling.latency,
                    sent: true,
                };
                answer(settling.replies, &Ok(confirmation));
                Resolved {
                    ticket: settling.ticket,
                    confirmed: true,
                }
            })
            .collect()
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        let awaited = self.awaited.iter().map(|awaited| awaited.expires_at);
        let settling = self.settling.iter().map(|settling| settling.settled_at);
        awaited.chain(settling).min()
    }

    /// Whether `change` confirms a waiting set of a graphic EQ curve.
    pub fn sets_equalizer_curve(&self, change: &StateChange) -> bool {
        self.awaited.iter().any(|awaited| {
            matches!(awaited.command, Command::SetEqualizerCurve(_))
                && awaited.rule.is_confirmed_by(change)
        })
    }

    /// True while a sent command could still move the value `change` describes, so the
    /// current state does not yet say where the receiver ends up.
    pub fn may_change(&self, change: &StateChange) -> bool {
        let slot_is_watched = !self.settling.is_empty();
        if slot_is_watched && matches!(change, StateChange::DiracActiveSlot(_)) {
            return true;
        }
        self.awaited.iter().any(|awaited| match &awaited.rule {
            ConfirmationRule::Exact(expected) => discriminant(expected) == discriminant(change),
            ConfirmationRule::Family(family) => family.contains(change),
            ConfirmationRule::Unanswered => false,
        })
    }

    /// True while a quick select recall on `zone` runs or has just been echoed: the recall
    /// switches the zone's source by itself, so the source held now says nothing about where
    /// the zone ends up.
    pub fn source_may_move(&self, zone: Zone, now: Instant) -> bool {
        let running = self.awaited.iter().map(|awaited| &awaited.command);
        running.chain(self.just_echoed(now)).any(|command| {
            matches!(command, Command::QuickSelectRecall { zone: recalled, .. } if *recalled == zone)
        })
    }

    pub fn all_zone_stereo_runs(&self) -> bool {
        self.runs(is_all_zone_stereo)
    }

    pub fn sound_mode_command_runs(&self) -> bool {
        self.runs(sets_sound_mode)
    }

    fn runs(&self, wanted: fn(&Command) -> bool) -> bool {
        self.awaited.iter().any(|awaited| wanted(&awaited.command))
    }

    /// True while a sent command for another value could move the one `change` describes, or
    /// has been echoed and could still do so: a volume until it is reported, any other value
    /// for a short while.
    pub fn may_move_besides(&self, change: &StateChange, now: Instant) -> bool {
        let running = self
            .awaited
            .iter()
            .any(|awaited| moves_besides(&awaited.command, change));
        let may_follow = match change {
            StateChange::ZoneVolume { zone, .. } => self
                .unreported_volumes
                .get(zone)
                .is_some_and(|ends| now < *ends),
            _ => self
                .just_echoed(now)
                .any(|command| moves_besides(command, change)),
        };
        running || may_follow
    }

    fn just_echoed(&self, now: Instant) -> impl Iterator<Item = &Command> {
        self.side_effects
            .iter()
            .filter(move |(_, window_ends)| now < *window_ends)
            .map(|(command, _)| command)
    }

    pub fn fail_all(&mut self, error: &Error) {
        self.side_effects.clear();
        self.unreported_volumes.clear();
        for awaited in self.awaited.drain(..) {
            answer(awaited.replies, &Err(error.clone()));
        }
        for settling in self.settling.drain(..) {
            answer(settling.replies, &Err(error.clone()));
        }
    }
}

/// Whether `later` decides where the receiver ends up, so that a missing echo of `earlier` is no
/// failure: the receiver may leave out a switch the next one follows closely.
fn overtakes(later: &Command, earlier: &Command) -> bool {
    let is_speaker_preset = |command: &Command| {
        matches!(
            command,
            Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(_))
        )
    };
    let switches_same_zone =
        switched_zone(later).is_some_and(|zone| switched_zone(earlier) == Some(zone));
    switches_same_zone || (is_speaker_preset(later) && is_speaker_preset(earlier))
}

/// The zone whose source `command` chooses, by itself or with a quick select.
fn switched_zone(command: &Command) -> Option<Zone> {
    match command {
        Command::SelectSource { zone, .. } | Command::QuickSelectRecall { zone, .. } => Some(*zone),
        _ => None,
    }
}

/// Answers commands the receiver did not carry out or never confirmed.
fn unconfirmed(failed: Vec<Awaited>) -> Vec<Resolved> {
    failed
        .into_iter()
        .map(|awaited| {
            let error = if awaited.is_overtaken {
                Error::Superseded
            } else {
                Error::Unconfirmed {
                    command: awaited.line,
                }
            };
            answer(awaited.replies, &Err(error));
            Resolved {
                ticket: awaited.ticket,
                confirmed: false,
            }
        })
        .collect()
}

fn is_dirac_slot_request(rule: &ConfirmationRule) -> bool {
    matches!(
        rule,
        ConfirmationRule::Exact(StateChange::DiracActiveSlot(Some(_)))
    )
}

pub(super) fn answer(replies: Vec<Reply>, result: &Result<Confirmation, Error>) {
    for reply in replies {
        // A caller that stopped waiting needs no answer.
        let _ = reply.send(result.clone());
    }
}

#[cfg(test)]
mod tests {
    use denon_protocol::{EqualizerCurve, EqualizerTarget, Volume};

    use super::*;

    #[test]
    fn no_command_waits_longer_than_the_longest_deadline() {
        for deadline in [
            COMMAND_CONFIRM_DEADLINE,
            ZONE2_SLOW_CONFIRM_DEADLINE,
            SOUND_MODE_CONFIRM_DEADLINE,
            MAIN_ZONE_SLOW_CONFIRM_DEADLINE,
            SPEAKER_SETUP_LIST_CONFIRM_DEADLINE,
            SPEAKER_PRESET_CONFIRM_DEADLINE,
            ON_SCREEN_MENU_CONFIRM_DEADLINE,
        ] {
            assert!(deadline <= LONGEST_CONFIRM_DEADLINE);
        }
    }

    #[test]
    fn sound_mode_steps_and_category_selectors_wait_like_mode_sets() {
        for command in [
            Command::Query(denon_protocol::QueryTarget::SoundModeMenu),
            Command::StepSoundMode { forward: true },
            Command::SelectSoundModeCategory(denon_protocol::KnownSoundModeCategory::Music),
        ] {
            assert_eq!(confirm_deadline(&command), SOUND_MODE_CONFIRM_DEADLINE);
        }
    }

    /// A list query is confirmed only by its `END` line; queued behind
    /// the other lists that came ~0.6 s after sending, too close to the normal second.
    #[test]
    fn speaker_setup_lists_get_the_list_deadline() {
        use denon_protocol::SpeakerSetupKind;
        for kind in SpeakerSetupKind::ALL {
            let command = Command::Query(QueryTarget::SpeakerSetup(kind));
            let expected = if kind.has_end_marker() {
                SPEAKER_SETUP_LIST_CONFIRM_DEADLINE
            } else {
                COMMAND_CONFIRM_DEADLINE
            };
            assert_eq!(confirm_deadline(&command), expected, "{kind:?}");
        }
        for query in SetupQuery::ALL {
            let command = Command::Query(QueryTarget::SetupValues(query));
            let waits_behind_curves = matches!(
                query,
                SetupQuery::EqualizerSpeakers | SetupQuery::EqualizerCurveOfAll
            );
            let expected = if waits_behind_curves {
                EQUALIZER_CONFIRM_DEADLINE
            } else if query.has_end_marker() {
                SPEAKER_SETUP_LIST_CONFIRM_DEADLINE
            } else {
                COMMAND_CONFIRM_DEADLINE
            };
            assert_eq!(confirm_deadline(&command), expected, "{query:?}");
        }
        assert!(SPEAKER_SETUP_LIST_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
    }

    /// Each set of the trigger is answered with the whole list, twice with its query, and several
    /// entries can be switched one right after another.
    #[test]
    fn a_trigger_entry_waits_like_the_list_that_answers_it() {
        let set = Command::SetTriggerEntry {
            entry: denon_protocol::TriggerEntry::MainZone,
            is_on: true,
        };
        assert_eq!(confirm_deadline(&set), SPEAKER_SETUP_LIST_CONFIRM_DEADLINE);
    }

    /// Probe 2026-10-25: a preset switch is echoed after 0.97-1.94 s.
    #[test]
    fn speaker_preset_gets_the_preset_deadline() {
        use denon_protocol::SpeakerPreset;
        let preset = Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two));
        assert_eq!(confirm_deadline(&preset), SPEAKER_PRESET_CONFIRM_DEADLINE);
        let upscaler = Command::SetDeviceDetail(DeviceDetail::Upscaler(true));
        assert_eq!(confirm_deadline(&upscaler), COMMAND_CONFIRM_DEADLINE);
        assert!(SPEAKER_PRESET_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
    }

    #[test]
    fn a_headphones_connection_gets_its_own_deadline() {
        for connected in [true, false] {
            let command = Command::SetDeviceDetail(DeviceDetail::BluetoothHeadphones(connected));
            assert_eq!(
                confirm_deadline(&command),
                BLUETOOTH_HEADPHONES_CONFIRM_DEADLINE
            );
        }
        assert!(BLUETOOTH_HEADPHONES_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
    }

    /// The receiver echoes `MNZST ON` after 2.19 s.
    #[test]
    fn all_zone_stereo_gets_its_own_deadline() {
        for (kind, expected) in [
            (
                SetupValueKind::AllZoneStereo,
                ALL_ZONE_STEREO_CONFIRM_DEADLINE,
            ),
            (SetupValueKind::ScreenSaver, COMMAND_CONFIRM_DEADLINE),
        ] {
            let value = "ON".to_owned();
            let command = Command::SetSetupValue { kind, value };
            assert_eq!(confirm_deadline(&command), expected, "{kind:?}");
        }
        assert!(ALL_ZONE_STEREO_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
    }

    /// The receiver answers in order, and sends its curves after each of these for up to 0.9 s.
    #[test]
    fn an_equalizer_set_waits_for_the_curves_sent_before_its_echo() {
        let curve = Command::SetEqualizerCurve(EqualizerCurve {
            target: EqualizerTarget::All,
            tenths: [0; 9],
        });
        let speakers = Command::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "ALL".to_owned(),
        };
        for command in [curve, speakers] {
            assert_eq!(confirm_deadline(&command), EQUALIZER_CONFIRM_DEADLINE);
        }
        assert!(EQUALIZER_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
    }

    fn volume_set(digits: &str) -> Command {
        Command::SetVolume {
            zone: Zone::Main,
            volume: Volume::from_telnet(digits).unwrap(),
        }
    }

    fn volume_change(digits: &str) -> StateChange {
        StateChange::ZoneVolume {
            zone: Zone::Main,
            volume: Volume::from_telnet(digits).unwrap(),
        }
    }

    #[tokio::test]
    async fn exact_rule_waits_for_its_value() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (reply, answer) = oneshot::channel();
        confirmations.expect(1, "MV50".to_owned(), volume_set("50"), start, vec![reply]);
        assert!(
            confirmations
                .on_change(&volume_change("55"), start)
                .is_empty()
        );
        let later = start + Duration::from_millis(40);
        let resolved = confirmations.on_change(&volume_change("50"), later);
        assert_eq!(
            resolved,
            [Resolved {
                ticket: 1,
                confirmed: true
            }]
        );
        let confirmation = answer.await.unwrap().unwrap();
        assert_eq!(confirmation.line, "MV50");
        assert_eq!(confirmation.latency, Duration::from_millis(40));
        assert_eq!(confirmations.next_deadline(), None);
    }

    #[tokio::test]
    async fn deadline_answers_unconfirmed() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (reply, answer) = oneshot::channel();
        confirmations.expect(7, "MV50".to_owned(), volume_set("50"), start, vec![reply]);
        assert_eq!(
            confirmations.next_deadline(),
            Some(start + COMMAND_CONFIRM_DEADLINE)
        );
        let almost = start + COMMAND_CONFIRM_DEADLINE - Duration::from_millis(1);
        assert!(confirmations.expire(almost).is_empty());
        let resolved = confirmations.expire(start + COMMAND_CONFIRM_DEADLINE);
        assert_eq!(
            resolved,
            [Resolved {
                ticket: 7,
                confirmed: false
            }]
        );
        assert_eq!(
            answer.await.unwrap(),
            Err(Error::Unconfirmed {
                command: "MV50".to_owned()
            })
        );
    }

    fn expect_dirac_slot(confirmations: &mut Confirmations, start: Instant) -> DiracAnswer {
        let (reply, answer) = oneshot::channel();
        confirmations.expect(
            1,
            "PSDIRAC 1".to_owned(),
            Command::DiracSlot(Some(1)),
            start,
            vec![reply],
        );
        answer
    }

    type DiracAnswer = oneshot::Receiver<Result<Confirmation, Error>>;

    #[tokio::test]
    async fn a_dirac_slot_echo_is_confirmed_once_no_off_follows_within_the_window() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let answer = expect_dirac_slot(&mut confirmations, start);
        let echoed = start + Duration::from_millis(200);
        assert!(
            confirmations
                .on_change(&StateChange::DiracActiveSlot(Some(1)), echoed)
                .is_empty()
        );
        assert!(confirmations.may_change(&StateChange::DiracActiveSlot(None)));
        let settled_at = echoed + DIRAC_DROP_WINDOW;
        assert_eq!(confirmations.next_deadline(), Some(settled_at));
        assert!(
            confirmations
                .expire(settled_at - Duration::from_millis(1))
                .is_empty()
        );
        let resolved = confirmations.expire(settled_at);
        assert_eq!(
            resolved,
            [Resolved {
                ticket: 1,
                confirmed: true
            }]
        );
        let confirmation = answer.await.unwrap().unwrap();
        assert_eq!(confirmation.latency, Duration::from_millis(200));
        assert!(!confirmations.may_change(&StateChange::DiracActiveSlot(None)));
    }

    #[tokio::test]
    async fn a_zones_source_may_move_while_its_quick_select_runs_and_for_a_window_after() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let recall = StateChange::QuickSelect {
            zone: Zone::Main,
            slot: 3,
        };
        confirmations.expect(
            1,
            "MSQUICK3".to_owned(),
            Command::QuickSelectRecall {
                zone: Zone::Main,
                slot: 3,
            },
            start,
            Vec::new(),
        );
        assert!(confirmations.source_may_move(Zone::Main, start));
        assert!(!confirmations.source_may_move(Zone::Zone2, start));
        let echoed = start + Duration::from_millis(1970);
        confirmations.on_change(&recall, echoed);
        let window_ends = echoed + SIDE_EFFECT_WINDOW;
        assert!(confirmations.source_may_move(Zone::Main, window_ends - Duration::from_millis(1)));
        assert!(!confirmations.source_may_move(Zone::Main, window_ends));
    }

    #[test]
    fn a_held_source_request_is_answered_within_its_deadline_in_both_zones() {
        for zone in [Zone::Main, Zone::Zone2] {
            let recall = Command::QuickSelectRecall { zone, slot: 1 };
            let source = Command::SelectSource {
                zone,
                source: denon_protocol::Source::Known(denon_protocol::KnownSource::Tv),
            };
            let longest_hold =
                confirm_deadline(&recall) + SIDE_EFFECT_WINDOW + confirm_deadline(&source);
            assert!(longest_hold <= HELD_SOURCE_ANSWER_DEADLINE, "{zone:?}");
        }
    }

    #[tokio::test]
    async fn off_within_the_window_refuses_the_echoed_dirac_slot() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let answer = expect_dirac_slot(&mut confirmations, start);
        let echoed = start + Duration::from_millis(200);
        confirmations.on_change(&StateChange::DiracActiveSlot(Some(1)), echoed);
        let slowest_seen = echoed + Duration::from_millis(650);
        let resolved = confirmations.on_change(&StateChange::DiracActiveSlot(None), slowest_seen);
        assert_eq!(
            resolved,
            [Resolved {
                ticket: 1,
                confirmed: false
            }]
        );
        assert_eq!(
            answer.await.unwrap(),
            Err(Error::Unconfirmed {
                command: "PSDIRAC 1".to_owned()
            })
        );
        assert!(DIRAC_DROP_WINDOW > Duration::from_millis(650));
        assert!(COMMAND_CONFIRM_DEADLINE + DIRAC_DROP_WINDOW <= LONGEST_CONFIRM_DEADLINE);
    }

    #[tokio::test]
    async fn dirac_off_itself_is_confirmed_at_once() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (reply, answer) = oneshot::channel();
        confirmations.expect(
            1,
            "PSDIRAC OFF".to_owned(),
            Command::DiracSlot(None),
            start,
            vec![reply],
        );
        let resolved = confirmations.on_change(&StateChange::DiracActiveSlot(None), start);
        assert_eq!(resolved.len(), 1);
        assert!(answer.await.unwrap().is_ok());
    }

    #[test]
    fn waiting_commands_mark_their_values_as_moving() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        assert!(!confirmations.may_change(&volume_change("50")));
        confirmations.expect(
            1,
            "MVUP".to_owned(),
            Command::StepVolume {
                zone: Zone::Main,
                up: true,
            },
            start,
            Vec::new(),
        );
        assert!(confirmations.may_change(&volume_change("50")));
        assert!(!confirmations.may_change(&StateChange::ZoneMute {
            zone: Zone::Main,
            muted: true
        }));
    }

    #[tokio::test]
    async fn failing_all_answers_every_caller() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (first, first_answer) = oneshot::channel();
        let (second, second_answer) = oneshot::channel();
        confirmations.expect(
            1,
            "MUON".to_owned(),
            Command::Mute {
                zone: Zone::Main,
                muted: true,
            },
            start,
            vec![first, second],
        );
        confirmations.fail_all(&Error::Shutdown);
        assert_eq!(first_answer.await.unwrap(), Err(Error::Shutdown));
        assert_eq!(second_answer.await.unwrap(), Err(Error::Shutdown));
        assert_eq!(confirmations.next_deadline(), None);
    }

    /// Probe 150739: the receiver echoed `MNMEN ON` after 1.68 s during a state burst.
    #[test]
    fn the_setup_menu_waits_for_its_slow_echo() {
        for open in [true, false] {
            let command = Command::OnScreenMenu { open };
            assert_eq!(confirm_deadline(&command), ON_SCREEN_MENU_CONFIRM_DEADLINE);
        }
        assert!(ON_SCREEN_MENU_CONFIRM_DEADLINE <= LONGEST_CONFIRM_DEADLINE);
        let key = Command::MenuKey(denon_protocol::MenuKey::Enter);
        assert_eq!(confirm_deadline(&key), COMMAND_CONFIRM_DEADLINE);
    }

    #[tokio::test]
    async fn a_written_menu_key_is_answered_at_once() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (reply, answer) = oneshot::channel();
        confirmations.expect(
            3,
            "MNENT".to_owned(),
            Command::MenuKey(denon_protocol::MenuKey::Enter),
            start,
            vec![reply],
        );
        let menu_closed = StateChange::OnScreenMenu(false);
        assert!(confirmations.on_change(&menu_closed, start).is_empty());
        for change in [menu_closed, volume_change("50")] {
            assert!(!confirmations.may_change(&change), "{change:?}");
        }
        assert_eq!(
            confirmations.written(3),
            Some(Resolved {
                ticket: 3,
                confirmed: true
            })
        );
        let confirmation = answer.await.unwrap().unwrap();
        assert_eq!(confirmation.line, "MNENT");
        assert!(confirmation.sent);
        assert_eq!(confirmation.latency, Duration::ZERO);
        assert_eq!(confirmations.next_deadline(), None);
        assert_eq!(confirmations.written(3), None);
    }

    /// The entry exists before the line is written, so a failed write reaches the caller.
    #[tokio::test]
    async fn a_menu_key_whose_write_failed_reports_the_connection_error() {
        let start = Instant::now();
        let mut confirmations = Confirmations::default();
        let (reply, answer) = oneshot::channel();
        confirmations.expect(
            3,
            "MNENT".to_owned(),
            Command::MenuKey(denon_protocol::MenuKey::Enter),
            start,
            vec![reply],
        );
        let lost = Error::Connection("broken pipe".to_owned());
        confirmations.fail_all(&lost);
        assert_eq!(answer.await.unwrap(), Err(lost));
        assert_eq!(confirmations.written(3), None);
    }
}
