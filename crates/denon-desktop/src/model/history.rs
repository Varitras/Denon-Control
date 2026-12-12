//! The changes of one session as entries: grouping of a gesture into one entry, which entry
//! Ctrl+Z takes back, and the words of each row. Recording and undoing are the device model's.

use denon_core::Zone;

use super::action::Action;
use super::device::DeviceModel;
use super::history_values::{GroupKey, Reported, Restore};
use crate::appearance::VolumeScale;
use crate::text::Language;

pub const HISTORY_LIMIT: usize = 500;
pub const HISTORY_GROUP_SECONDS: f64 = 2.0;

/// One confirmed change of one control.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub key: GroupKey,
    /// The action sent last; the first of a group when nothing merged into it.
    pub action: Action,
    pub restore: Restore,
    pub before: Option<Reported>,
    /// The value the receiver reported once it confirmed.
    pub after: Option<Reported>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Change,
    Undo { of: u64 },
    /// Something that changes the receiver but has no value to take back (playback, recall).
    Action,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub clock: String,
    pub at: f64,
    pub kind: EntryKind,
    pub changes: Vec<Change>,
    pub undone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: u64,
    pub time: String,
    pub label: String,
    pub values: String,
    pub details: Vec<String>,
    pub undo: Result<(), String>,
}

#[derive(Debug, Default)]
pub struct History {
    entries: Vec<Entry>,
}

impl History {
    pub fn file(
        &mut self,
        at: f64,
        clock: String,
        kind: EntryKind,
        change: Change,
        batch: Option<u64>,
    ) -> u64 {
        todo!("{at} {clock} {kind:?} {change:?} {batch:?}")
    }
    pub fn begin_batch(&mut self) -> u64 {
        todo!()
    }
    pub fn close_batch(&mut self, batch: u64) {
        todo!("{batch}")
    }
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().rev()
    }
    pub fn entry(&self, id: u64) -> Option<&Entry> {
        todo!("{id}")
    }
    pub fn newest_to_undo(&self) -> Option<u64> {
        todo!()
    }
    pub fn mark_undone(&mut self, id: u64) {
        todo!("{id}")
    }
    pub fn reopen(&mut self, id: u64, keys: &[GroupKey]) {
        todo!("{id} {keys:?}")
    }
    pub fn rows(
        &self,
        language: Language,
        scale: VolumeScale,
        model: &DeviceModel,
    ) -> Vec<HistoryRow> {
        todo!("{language:?} {scale:?} {}", model.name)
    }
}

#[cfg(test)]
mod tests {
    use denon_core::{
        ChannelLevel, ConnectionState, KnownChannel, ReceiverState, Snapshot, Volume, Zone,
    };

    use super::*;
    use crate::model::action::ControlId;

    fn model() -> DeviceModel {
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state: ReceiverState::default(),
                capabilities: None,
                speaker_map_expected: false,
                hdmi_read: Default::default(),
            },
        )
    }

    fn volume(decibels: f32) -> Volume {
        Volume::from_decibels(decibels).unwrap()
    }

    fn volume_change(before: f32, after: f32) -> Change {
        Change {
            key: GroupKey::Control(ControlId::Volume(Zone::Main)),
            action: Action::SetVolume {
                zone: Zone::Main,
                decibels: after,
            },
            restore: Restore::Set(vec![Action::SetVolume {
                zone: Zone::Main,
                decibels: before,
            }]),
            before: Some(Reported::Volume(volume(before))),
            after: Some(Reported::Volume(volume(after))),
        }
    }

    fn mute_change(muted: bool) -> Change {
        Change {
            key: GroupKey::Control(ControlId::Mute(Zone::Main)),
            action: Action::Mute {
                zone: Zone::Main,
                muted,
            },
            restore: Restore::Set(vec![Action::Mute {
                zone: Zone::Main,
                muted: !muted,
            }]),
            before: Some(Reported::Flag(!muted)),
            after: Some(Reported::Flag(muted)),
        }
    }

    fn step_change(up: bool) -> Change {
        let level = |decibels| ChannelLevel::from_decibels(decibels).unwrap();
        Change {
            key: GroupKey::Control(ControlId::ChannelLevel(KnownChannel::Center)),
            action: Action::StepChannelLevel {
                channel: KnownChannel::Center,
                up,
            },
            restore: Restore::Steps(vec![Action::StepChannelLevel {
                channel: KnownChannel::Center,
                up: !up,
            }]),
            before: Some(Reported::Level(level(0.0))),
            after: Some(Reported::Level(level(0.5))),
        }
    }

    fn file(history: &mut History, at: f64, change: Change) -> u64 {
        history.file(at, "12:00:00".to_owned(), EntryKind::Change, change, None)
    }

    #[test]
    fn changes_of_one_control_within_two_seconds_are_one_entry() {
        let mut history = History::default();
        let first = file(&mut history, 0.0, volume_change(-35.0, -34.0));
        file(&mut history, 1.0, volume_change(-34.0, -33.0));
        let merged = file(&mut history, 2.5, volume_change(-33.0, -30.0));
        assert_eq!(first, merged);
        assert_eq!(history.entries().count(), 1);
        let entry = history.entry(first).unwrap();
        assert_eq!(entry.at, 2.5);
        let change = &entry.changes[0];
        assert_eq!(change.before, Some(Reported::Volume(volume(-35.0))));
        assert_eq!(change.after, Some(Reported::Volume(volume(-30.0))));
        assert_eq!(
            change.action,
            Action::SetVolume {
                zone: Zone::Main,
                decibels: -30.0
            }
        );
        assert_eq!(
            change.restore,
            Restore::Set(vec![Action::SetVolume {
                zone: Zone::Main,
                decibels: -35.0
            }])
        );

        file(&mut history, 5.0, volume_change(-30.0, -20.0));
        assert_eq!(history.entries().count(), 2);
    }

    #[test]
    fn another_control_in_between_splits_the_group() {
        let mut history = History::default();
        file(&mut history, 0.0, volume_change(-35.0, -34.0));
        file(&mut history, 0.5, mute_change(true));
        file(&mut history, 1.0, volume_change(-34.0, -33.0));
        assert_eq!(history.entries().count(), 3);
    }

    #[test]
    fn steps_add_up_when_grouped() {
        let mut history = History::default();
        let id = file(&mut history, 0.0, step_change(true));
        file(&mut history, 0.5, step_change(true));
        file(&mut history, 1.0, step_change(true));
        let down = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: false,
        };
        assert_eq!(history.entries().count(), 1);
        assert_eq!(
            history.entry(id).unwrap().changes[0].restore,
            Restore::Steps(vec![down.clone(), down.clone(), down])
        );
    }

    #[test]
    fn a_batch_is_one_entry_once_closed() {
        let mut history = History::default();
        let batch = history.begin_batch();
        let kind = EntryKind::Change;
        let clock = || "12:00:00".to_owned();
        let id = history.file(0.0, clock(), kind, volume_change(-35.0, -34.0), Some(batch));
        history.file(0.1, clock(), kind, mute_change(true), Some(batch));
        history.file(0.2, clock(), kind, step_change(true), Some(batch));
        assert_eq!(history.entries().count(), 0);
        history.close_batch(batch);
        assert_eq!(history.entries().count(), 1);
        assert_eq!(history.entry(id).unwrap().changes.len(), 3);
    }

    #[test]
    fn an_empty_batch_files_nothing() {
        let mut history = History::default();
        let batch = history.begin_batch();
        history.close_batch(batch);
        assert_eq!(history.entries().count(), 0);
    }

    #[test]
    fn the_oldest_entry_drops_beyond_the_limit() {
        let mut history = History::default();
        for number in 0..=HISTORY_LIMIT {
            let at = number as f64 * 10.0;
            file(&mut history, at, volume_change(-35.0, -34.0));
        }
        assert_eq!(history.entries().count(), HISTORY_LIMIT);
        let oldest = history.entries().last().unwrap();
        assert_eq!(oldest.at, 10.0);
    }

    #[test]
    fn ctrl_z_walks_back_past_undo_entries() {
        let mut history = History::default();
        let a = file(&mut history, 0.0, volume_change(-35.0, -34.0));
        let b = file(&mut history, 10.0, mute_change(true));
        let c = file(&mut history, 20.0, step_change(true));
        history.file(
            30.0,
            "12:00:30".to_owned(),
            EntryKind::Action,
            Change {
                restore: Restore::NotReversible(crate::text::Text::HistoryReasonPlayback),
                ..mute_change(false)
            },
            None,
        );
        assert_eq!(history.newest_to_undo(), Some(c));

        history.mark_undone(c);
        history.file(
            40.0,
            "12:00:40".to_owned(),
            EntryKind::Undo { of: c },
            step_change(false),
            None,
        );
        assert_eq!(history.newest_to_undo(), Some(b));

        history.mark_undone(b);
        history.file(
            50.0,
            "12:00:50".to_owned(),
            EntryKind::Undo { of: b },
            mute_change(false),
            None,
        );
        assert_eq!(history.newest_to_undo(), Some(a));

        history.mark_undone(a);
        assert_eq!(history.newest_to_undo(), None);
    }

    #[test]
    fn a_reopened_entry_can_be_undone_again() {
        let mut history = History::default();
        let id = file(&mut history, 0.0, volume_change(-35.0, -34.0));
        history.mark_undone(id);
        assert_eq!(history.newest_to_undo(), None);
        let key = GroupKey::Control(ControlId::Volume(Zone::Main));
        history.reopen(id, &[key]);
        assert_eq!(history.newest_to_undo(), Some(id));
        assert!(!history.entry(id).unwrap().undone);
    }

    #[test]
    fn rows_follow_the_language_and_volume_scale() {
        let mut history = History::default();
        file(&mut history, 0.0, volume_change(-35.0, -30.0));
        let device = model();

        let german = history.rows(Language::German, VolumeScale::Decibels, &device);
        assert_eq!(german[0].time, "12:00:00");
        assert_eq!(german[0].label, "Lautstärke Hauptzone");
        assert_eq!(german[0].values, "-35,0 dB → -30,0 dB");
        assert_eq!(german[0].undo, Ok(()));

        let english = history.rows(Language::English, VolumeScale::Decibels, &device);
        assert_eq!(english[0].label, "Volume Main zone");
        assert_eq!(english[0].values, "-35.0 dB → -30.0 dB");

        let absolute = history.rows(Language::English, VolumeScale::Absolute, &device);
        assert_eq!(absolute[0].values, "45.0 → 50.0");
    }

    #[test]
    fn an_undo_entry_is_prefixed_and_a_batch_lists_its_changes() {
        let mut history = History::default();
        let undone = file(&mut history, 0.0, mute_change(true));
        history.mark_undone(undone);
        history.file(
            5.0,
            "12:00:05".to_owned(),
            EntryKind::Undo { of: undone },
            mute_change(false),
            None,
        );
        let batch = history.begin_batch();
        let kind = EntryKind::Change;
        history.file(10.0, "12:00:10".to_owned(), kind, mute_change(true), Some(batch));
        history.file(10.0, "12:00:10".to_owned(), kind, volume_change(-35.0, -30.0), Some(batch));
        history.close_batch(batch);

        let rows = history.rows(Language::German, VolumeScale::Decibels, &model());
        assert_eq!(rows[0].label, "2 Änderungen");
        assert_eq!(rows[0].details.len(), 2);
        assert_eq!(rows[1].label, "Rückgängig: Stumm Hauptzone");
        assert_eq!(rows[2].undo, Err("Rückgängig gemacht".to_owned()));
    }

    #[test]
    fn an_unknown_before_has_no_undo() {
        let mut history = History::default();
        file(
            &mut history,
            0.0,
            Change {
                restore: Restore::Unknown,
                before: None,
                ..volume_change(-35.0, -30.0)
            },
        );
        let rows = history.rows(Language::English, VolumeScale::Decibels, &model());
        assert_eq!(rows[0].undo, Err("value before unknown".to_owned()));
        assert_eq!(rows[0].values, "– → -30.0 dB");
    }
}
