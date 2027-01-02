//! The changes of one session as entries: grouping of a gesture into one entry, which entry
//! Ctrl+Z takes back, and the words of each row. Recording and undoing are the device model's.

use std::collections::VecDeque;

use denon_core::{
    AutoStandby, CrossoverSetting, DeviceDetail, DimmerLevel, DistanceUnit, InputField,
    QueryTarget, SetupValueKind, Source, SpeakerPreset, SpeakerSetupKind, Zone, Zone2Setting,
    Zone2SettingKind, device_detail_refusal, graphic_eq_refusal, sound_detail_refusal,
};

use super::action::{Action, CHANNEL_STEP_DECIBELS, ControlId};
use super::device::{DeviceModel, sound_mode_text};
use super::device_details::{self, auto_standby_text, dimmer_text};
use super::graphic_eq;
use super::hdmi::{self, HdmiSettingKind};
use super::history_values::{
    GroupKey, Reported, Restore, group_key, is_of_the_graphic_eq, kept_per_source, reported,
};
use super::inputs::{InputValue, column_text, connector_text, field_list};
use super::setup_values;
use super::sound_details::{self, sound_detail_text};
use super::speaker_setup::{distance_text, is_speaker_list};
use super::zone2_settings::{self, auto_standby_text as zone2_standby_text};
use crate::appearance::VolumeScale;
use crate::text::{self, Language, Text, tr};

pub const HISTORY_LIMIT: usize = 500;
pub const HISTORY_GROUP_SECONDS: f64 = 2.0;

const ARROW: &str = " → ";

/// One confirmed change of one control.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub key: GroupKey,
    /// The action sent last; the first of a group when nothing merged into it.
    pub action: Action,
    /// The request that sent `action`; `None` for a change listed without being sent, a value
    /// the receiver took on by itself after an own write. A merge keeps the newest action and
    /// after.
    pub request: Option<u64>,
    pub restore: Restore,
    pub before: Option<Reported>,
    /// The value the receiver reported once it confirmed.
    pub after: Option<Reported>,
    /// The unit of a distance's raw values, from the speaker setup read the change was made
    /// on; that read is forgotten once its window closes, the history row stays.
    pub distance_unit: Option<DistanceUnit>,
    /// The speaker preset active when the change was filed: each preset holds its own speaker
    /// setup, so an undo must not write into another one.
    pub speaker_preset: Option<SpeakerPreset>,
    /// The Dirac slot active when a speaker setup value was changed, `Some(None)` for off: the
    /// receiver reports and sets the speaker setup of the active filter.
    pub dirac_slot: Option<Option<u8>>,
    /// The main zone's source when a value kept per source (`kept_per_source`) was changed: an
    /// undo must not write into another source's.
    pub source: Option<Source>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Change,
    Undo {
        of: u64,
    },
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
    /// Names an action filed without a change, such as a factory reset of the inputs.
    pub label: Option<Text>,
}

/// What taking back an entry needs first.
#[derive(Debug, Clone, PartialEq)]
pub enum UndoPlan {
    /// The values now are those after the change: the actions go out as they are. Empty when
    /// every value is back already; `start_undo` then only marks the entry undone.
    Send(Vec<Action>),
    /// Some value changed since, or is not known, or the undo leaves a change as it is: one line
    /// per such change, asked before the actions go out.
    Ask {
        lines: Vec<String>,
        actions: Vec<Action>,
    },
    /// A value has to be read first: the receiver does not tell every change of it.
    Read(UndoRead),
    /// Why the entry cannot be taken back now.
    Blocked(Text),
}

/// What an undo was decided on, compared again right before each change goes out.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DecidedValues {
    /// The value each change was compared against.
    pub values: Vec<(GroupKey, Option<Reported>)>,
    pub speaker_preset: Option<SpeakerPreset>,
    pub distance_unit: Option<DistanceUnit>,
    pub dirac_slot: Option<Option<u8>>,
    pub source: Option<Source>,
}

/// The read that brings the receiver's current values, where it does not tell every change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UndoRead {
    SourceSetup,
    SpeakerSetup,
    /// The value, or the graphic EQ's curve of every speaker.
    SetupValue(SetupValueKind),
}

impl UndoRead {
    /// Whether a setup window shows the values of this read in a draft of its own.
    pub fn belongs_to_a_window(self) -> bool {
        !matches!(self, Self::SetupValue(_))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub id: u64,
    pub time: String,
    pub label: String,
    pub values: String,
    pub details: Vec<String>,
    pub undo: Result<(), String>,
    /// Taking the entry back reads a setup window's values first.
    pub needs_setup_read: bool,
}

impl HistoryRow {
    /// A setup window that is open holds a draft the undo's read would make stale.
    pub fn undo_blocked(&self, setup_window_open: bool) -> bool {
        self.needs_setup_read && setup_window_open
    }
}

#[derive(Debug, Clone, Default)]
pub struct History {
    entries: VecDeque<Entry>,
    /// Entries still collecting changes; they are listed once closed.
    open_batches: Vec<Entry>,
    next_id: u64,
}

impl History {
    /// Files a confirmed change and returns the id of the entry that holds it.
    pub fn file(
        &mut self,
        at: f64,
        clock: String,
        kind: EntryKind,
        change: Change,
        batch: Option<u64>,
    ) -> u64 {
        let open = batch.and_then(|id| self.open_batches.iter_mut().find(|entry| entry.id == id));
        if let Some(entry) = open {
            if entry.changes.is_empty() {
                entry.clock = clock;
                entry.at = at;
                entry.kind = kind;
            }
            // One change in a batch makes it a change Ctrl+Z takes, whichever row came first.
            if kind == EntryKind::Change {
                entry.kind = kind;
            }
            // Consecutive changes of one control merge in every batch, not only the steps of an
            // undo.
            match entry.changes.last_mut() {
                Some(last) if same_group(last, &change) => merge(last, change),
                _ => entry.changes.push(change),
            }
            return entry.id;
        }
        if let Some(entry) = self.mergeable(kind, &change, at) {
            entry.at = at;
            merge(&mut entry.changes[0], change);
            return entry.id;
        }
        let id = self.take_id();
        self.push(Entry {
            id,
            clock,
            at,
            kind,
            changes: vec![change],
            undone: false,
            label: None,
        });
        id
    }

    /// Lists an action that has no value to take back, named by `label`.
    pub fn file_action(&mut self, at: f64, clock: String, label: Text) -> u64 {
        let id = self.take_id();
        self.push(Entry {
            id,
            clock,
            at,
            kind: EntryKind::Action,
            changes: Vec::new(),
            undone: false,
            label: Some(label),
        });
        id
    }

    /// The id the batch's entry will have; its changes are filed with it.
    pub fn begin_batch(&mut self) -> u64 {
        let id = self.take_id();
        self.open_batches.push(Entry {
            id,
            clock: String::new(),
            at: 0.0,
            kind: EntryKind::Change,
            changes: Vec::new(),
            undone: false,
            label: None,
        });
        id
    }

    /// Drops every entry, open batches included. Ids are not given out again, so an id still held
    /// elsewhere names no new entry.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.open_batches.clear();
    }

    /// Lists every batch still collecting changes that has any.
    pub fn close_all_batches(&mut self) {
        for entry in std::mem::take(&mut self.open_batches) {
            if !entry.changes.is_empty() {
                self.push(entry);
            }
        }
    }

    pub fn close_batch(&mut self, batch: u64) {
        let Some(position) = self.open_batches.iter().position(|entry| entry.id == batch) else {
            return;
        };
        let entry = self.open_batches.remove(position);
        if !entry.changes.is_empty() {
            self.push(entry);
        }
    }

    /// The value the receiver reported for a change filed before that report arrived.
    pub fn set_after(&mut self, id: u64, key: &GroupKey, after: Reported) {
        let change = self.listed_or_open_mut(id).and_then(|entry| {
            entry
                .changes
                .iter_mut()
                .rev()
                .find(|change| change.key == *key)
        });
        if let Some(change) = change {
            change.after = Some(after);
        }
    }

    /// Adds to entry `id`, listed or still collecting, a change the receiver made by itself after
    /// one of the entry's own writes; it arrives after the change that caused it.
    pub fn add_moved(&mut self, id: u64, change: Change) {
        if let Some(entry) = self.listed_or_open_mut(id) {
            entry.changes.push(change);
        }
    }

    /// The changes of entry `id`, listed or still collecting.
    pub fn changes_of(&self, id: u64) -> &[Change] {
        self.entries
            .iter()
            .chain(&self.open_batches)
            .find(|entry| entry.id == id)
            .map_or(&[], |entry| &entry.changes)
    }

    fn listed_or_open_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .chain(self.open_batches.iter_mut())
            .find(|entry| entry.id == id)
    }

    /// Newest first.
    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().rev()
    }

    pub fn entry(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Whether entry `id` is still listed and not taken back: a cleared history or an undo
    /// already under way leaves nothing for a later confirmation to take back.
    pub fn is_live(&self, id: u64) -> bool {
        self.entry(id).is_some_and(|entry| !entry.undone)
    }

    /// The changes of entry `id` an undo sets back.
    pub fn reversible_changes(&self, id: u64) -> impl Iterator<Item = &Change> {
        self.entry(id)
            .into_iter()
            .flat_map(|entry| &entry.changes)
            .filter(|change| is_reversible(&change.restore))
    }

    /// What Ctrl+Z takes back: the newest change that is not undone and has something to set, or
    /// whose value before is unknown or cannot be set again; for that one the undo only shows a
    /// note (`takes_ctrl_z`).
    pub fn newest_to_undo(&self) -> Option<u64> {
        self.entries()
            .find(|entry| {
                entry.kind == EntryKind::Change
                    && !entry.undone
                    && entry
                        .changes
                        .iter()
                        .any(|change| takes_ctrl_z(&change.restore))
            })
            .map(|entry| entry.id)
    }

    pub fn mark_undone(&mut self, id: u64) {
        if let Some(entry) = self.entry_mut(id) {
            entry.undone = true;
        }
    }

    /// Opens an entry again for the changes that did not go back: `left` are the undo's actions
    /// not confirmed, each setting the control of its change. A change of steps keeps the steps
    /// still to go; a change that cannot be taken back stays listed.
    pub fn reopen(&mut self, id: u64, left: &[Action]) {
        let Some(entry) = self.entry_mut(id) else {
            return;
        };
        entry.changes.retain_mut(|change| {
            if !is_reversible(&change.restore) {
                return true;
            }
            let kept: Vec<Action> = left
                .iter()
                .filter(|action| group_key(action) == change.key)
                .cloned()
                .collect();
            if kept.is_empty() {
                return false;
            }
            if let Restore::Set(actions) | Restore::Steps(actions) = &mut change.restore {
                *actions = kept;
            }
            true
        });
        entry.undone = entry.changes.is_empty();
    }

    /// Compares each change with the receiver's value now: a value the receiver does not keep up
    /// to date here (`read_list`) is read first unless `read_done`, and then counts only if the
    /// receiver answered that read;
    /// a value already back at its before is left out, but for a Dirac slot (see
    /// `confirmed_by_the_core`); a value changed since or unknown, and a change the undo leaves
    /// as it is, are asked about. The actions keep the order the changes were filed in.
    pub fn plan_undo(
        &self,
        id: u64,
        language: Language,
        scale: VolumeScale,
        model: &DeviceModel,
        read_done: bool,
    ) -> UndoPlan {
        let Some(entry) = self.entry(id) else {
            return UndoPlan::Blocked(Text::HistoryReasonNotKept);
        };
        if let Some(reason) = undo_blocker(entry) {
            return UndoPlan::Blocked(reason);
        }
        // The preset is known without a read, so a read it would refuse anyway is not started.
        if on_other_preset_or_filter(entry, model) {
            return UndoPlan::Blocked(Text::HistoryReasonOtherSpeakerSetup);
        }
        if on_other_source(entry, model) {
            return UndoPlan::Blocked(Text::HistoryReasonOtherSource);
        }
        if restores_source_of_zone2_not_on(entry, model) {
            return UndoPlan::Blocked(Text::HistoryReasonZone2Off);
        }
        if let Some(reason) = refused_now(entry, model) {
            return UndoPlan::Blocked(reason);
        }
        let words = Words {
            language,
            scale,
            model,
        };
        let mut lines = Vec::new();
        let mut actions = Vec::new();
        for change in &entry.changes {
            let restore = match &change.restore {
                Restore::Set(restore) | Restore::Steps(restore) => restore,
                Restore::Unknown => {
                    lines.push(words.left_as_it_is(change, Text::HistoryReasonUnknown));
                    continue;
                }
                Restore::Blocked(reason) | Restore::NotReversible(reason) => {
                    lines.push(words.left_as_it_is(change, *reason));
                    continue;
                }
            };
            let list = read_list(&change.key);
            if let Some(list) = list
                && (!read_done || !model.setup_read_current(list))
            {
                return UndoPlan::Read(read_for(list));
            }
            if other_distance_unit(model, &change.key, change.distance_unit) {
                return UndoPlan::Blocked(Text::HistoryReasonOtherSpeakerSetup);
            }
            let now = undo_now(model, &change.key);
            // The receiver drops a set of the value it has, so the undo would never go out.
            // A mode listed after the connector write of its source is set after that write, which
            // resets it: its value now says nothing.
            let is_still = |value: &Option<Reported>| match (&now, value) {
                (Some(now), Some(value)) => now.is_still(value),
                _ => false,
            };
            let already_back =
                is_still(&change.before) && !follows_connector_write(&change.key, &actions);
            if already_back && !confirmed_by_the_core(&change.key) {
                continue;
            }
            // Two unknown values are no proof that nothing changed.
            let unchanged = already_back || is_still(&change.after);
            if !unchanged {
                lines.push(words.changed_since(change, now.as_ref()));
            }
            match (&change.restore, &now, &change.before) {
                (Restore::Steps(_), Some(now), Some(before)) => {
                    actions.extend(steps_between(restore, now, before));
                }
                _ => actions.extend(restore.iter().cloned()),
            }
        }
        if lines.is_empty() {
            return UndoPlan::Send(actions);
        }
        UndoPlan::Ask { lines, actions }
    }

    /// The value each reversible change of entry `id` is compared against now; kept with the
    /// undo decided on it, so each change is compared again right before it goes out.
    pub fn undo_decided(&self, id: u64, model: &DeviceModel) -> DecidedValues {
        let Some(entry) = self.entry(id) else {
            return DecidedValues::default();
        };
        let values = entry
            .changes
            .iter()
            .filter(|change| is_reversible(&change.restore))
            .map(|change| (change.key, undo_now(model, &change.key)))
            .collect();
        DecidedValues {
            values,
            speaker_preset: model.speaker_preset(),
            distance_unit: model.distance_unit(),
            dirac_slot: model.dirac_slot(),
            source: model.main_source(),
        }
    }

    /// Newest first, worded in `language` from the typed changes.
    pub fn rows(
        &self,
        language: Language,
        scale: VolumeScale,
        model: &DeviceModel,
    ) -> Vec<HistoryRow> {
        let words = Words {
            language,
            scale,
            model,
        };
        self.entries().map(|entry| words.row(entry)).collect()
    }

    /// A change without a known value before it does not join one that has a way back: another
    /// command moved the value since, so that way back no longer fits.
    fn mergeable(&mut self, kind: EntryKind, change: &Change, at: f64) -> Option<&mut Entry> {
        if kind != EntryKind::Change {
            return None;
        }
        self.entries.back_mut().filter(|entry| {
            entry.kind == EntryKind::Change
                && !entry.undone
                && entry.changes.len() == 1
                && same_group(&entry.changes[0], change)
                && (change.restore != Restore::Unknown
                    || entry.changes[0].restore == Restore::Unknown)
                && at - entry.at <= HISTORY_GROUP_SECONDS
        })
    }

    fn entry_mut(&mut self, id: u64) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|entry| entry.id == id)
    }

    fn take_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn push(&mut self, entry: Entry) {
        self.entries.push_back(entry);
        if self.entries.len() > HISTORY_LIMIT {
            self.entries.pop_front();
        }
    }
}

/// The receiver's value of `key` as an undo compares it. A list the last setup read left
/// unanswered keeps the value known before, which can be the value after the change while the
/// receiver holds another: such a value is unknown.
pub fn undo_now(model: &DeviceModel, key: &GroupKey) -> Option<Reported> {
    reported(model, key).filter(|_| is_up_to_date(model, key))
}

/// Whether the value shown for `key` is the receiver's: a setup window's value is only as long as
/// the last read answered its list, a setup value unless an undo's read of it went unanswered.
pub fn is_up_to_date(model: &DeviceModel, key: &GroupKey) -> bool {
    read_list(key).is_none_or(|list| model.setup_list_answered(list))
}

/// Whether a speaker setup value of `key`, known while `preset` and Dirac slot `dirac_slot`
/// were active and its distances were in `distance_unit`, belongs to another setup now: another
/// preset or filter holds another calibration, and a distance's raw number means another length
/// in another unit. Two unknown presets are a receiver without presets.
pub fn other_speaker_setup(
    model: &DeviceModel,
    key: &GroupKey,
    preset: Option<SpeakerPreset>,
    dirac_slot: Option<Option<u8>>,
    distance_unit: Option<DistanceUnit>,
) -> bool {
    other_speaker_preset(model, key, preset)
        || other_dirac_filter(model, key, dirac_slot)
        || other_distance_unit(model, key, distance_unit)
}

/// A preset unknown when the change was filed and known now blocks too: nothing tells that it
/// was the same one.
fn other_speaker_preset(
    model: &DeviceModel,
    key: &GroupKey,
    preset: Option<SpeakerPreset>,
) -> bool {
    kept_per_speaker_preset(key) && model.speaker_preset() != preset
}

/// Whether each speaker preset holds its own value of `key`: the speaker setup, and the Dirac
/// slot the receiver keeps per source and preset. For the graphic EQ that was not measured.
fn kept_per_speaker_preset(key: &GroupKey) -> bool {
    is_speaker_setup(key)
        || *key == GroupKey::Control(ControlId::Dirac)
        || is_of_the_graphic_eq(key)
}

/// Like the preset, a slot unknown then and known now blocks.
fn other_dirac_filter(model: &DeviceModel, key: &GroupKey, slot: Option<Option<u8>>) -> bool {
    is_speaker_setup(key) && model.dirac_slot() != slot
}

/// Whether `key` is a value each speaker preset holds its own of.
pub fn is_speaker_setup(key: &GroupKey) -> bool {
    matches!(read_list(key), Some(QueryTarget::SpeakerSetup(_)))
}

fn other_distance_unit(
    model: &DeviceModel,
    key: &GroupKey,
    distance_unit: Option<DistanceUnit>,
) -> bool {
    let is_distance = matches!(key, GroupKey::Control(ControlId::SpeakerDistance(_)));
    is_distance && model.distance_unit() != distance_unit
}

/// Whether the value of `key`, changed while `source` was selected, is another source's now. A
/// source that is not known, then or now, cannot be told from another one.
pub fn other_source(model: &DeviceModel, key: &GroupKey, source: Option<&Source>) -> bool {
    let same_known_source =
        matches!(source, Some(Source::Known(_))) && model.main_source().as_ref() == source;
    kept_per_source(key) && !same_known_source
}

fn on_other_source(entry: &Entry, model: &DeviceModel) -> bool {
    entry
        .changes
        .iter()
        .filter(|change| is_reversible(&change.restore))
        .any(|change| other_source(model, &change.key, change.source.as_ref()))
}

/// A value listed only so that an undo puts it back after a write that resets it: it did not
/// move, so a row naming it would read as a change that did nothing.
fn is_kept_value(change: &Change) -> bool {
    change.request.is_none() && change.before == change.after
}

/// Whether `key` is the input mode of a source whose connector `actions` set first: the receiver
/// resets the mode when a connector is put back (probe 2026-12-13).
fn follows_connector_write(key: &GroupKey, actions: &[Action]) -> bool {
    let GroupKey::Control(ControlId::SourceSetup(source, InputField::InputMode)) = key else {
        return false;
    };
    actions.iter().any(|action| {
        matches!(
            action,
            Action::SetSourceValue { source: written, value: InputValue::Connector(..) }
                if written == source
        )
    })
}

/// Whether a set of `key` to the value shown still goes to the core: the Dirac slot shown can be
/// the one the receiver's list names for the source, not yet reported, and the core sends the set
/// then and confirms it without sending once the slot is reported.
fn confirmed_by_the_core(key: &GroupKey) -> bool {
    *key == GroupKey::Control(ControlId::Dirac)
}

/// Whether the entry would put back the source of zone 2 while zone 2 is off or its power is
/// not known: the receiver switches zone 2 on for a source command.
fn restores_source_of_zone2_not_on(entry: &Entry, model: &DeviceModel) -> bool {
    let restores_zone2_source = entry.changes.iter().any(|change| {
        is_reversible(&change.restore) && change.key == GroupKey::Control(ControlId::Zone2Source)
    });
    restores_zone2_source && !model.takes_zone2_source()
}

/// Why the receiver would not take a value of the entry back now.
fn refused_now(entry: &Entry, model: &DeviceModel) -> Option<Text> {
    let restores = entry.changes.iter().filter_map(|change| {
        let (Restore::Set(restore) | Restore::Steps(restore)) = &change.restore else {
            return None;
        };
        Some(restore)
    });
    restores.flatten().find_map(|action| match action {
        Action::StepChannelLevel { .. } => {
            (!model.takes_channel_levels()).then_some(Text::ReasonDiracOn)
        }
        Action::SetSetupValue { kind, value } => {
            setup_values::refusal_now(&model.state, *kind, value)
        }
        Action::SetEqualizerCurves(_) => graphic_eq_refusal(&model.state).map(Text::from),
        Action::SetSoundDetail(detail) => {
            sound_detail_refusal(&model.state, detail.kind()).map(Text::from)
        }
        Action::SetDeviceDetail(detail) => {
            device_detail_refusal(&model.state.device, detail.kind()).map(Text::from)
        }
        Action::SoundMode(_) | Action::SoundModeEntry { .. } => model
            .all_zone_stereo_runs()
            .then_some(Text::ReasonAllZoneStereoRuns),
        _ => None,
    })
}

/// Whether a change of the entry belongs to another speaker preset or Dirac filter now; both
/// are known without a read.
fn on_other_preset_or_filter(entry: &Entry, model: &DeviceModel) -> bool {
    entry
        .changes
        .iter()
        .filter(|change| is_reversible(&change.restore))
        .any(|change| {
            other_speaker_preset(model, &change.key, change.speaker_preset)
                || other_dirac_filter(model, &change.key, change.dirac_slot)
        })
}

/// Whether Ctrl+Z means a change with `restore`. One without a known value before, or with one
/// the app cannot set again, is not passed over, or Ctrl+Z would take back an older change the
/// user is not thinking of; an action that never had a way back, such as a quick select, is.
pub fn takes_ctrl_z(restore: &Restore) -> bool {
    !matches!(restore, Restore::NotReversible(_))
}

/// Whether an undo has something to set.
pub fn is_reversible(restore: &Restore) -> bool {
    matches!(restore, Restore::Set(_) | Restore::Steps(_))
}

/// Why an entry offers no undo; `None` when it does.
fn undo_blocker(entry: &Entry) -> Option<Text> {
    if entry.undone {
        return Some(Text::HistoryReasonUndone);
    }
    if entry
        .changes
        .iter()
        .any(|change| is_reversible(&change.restore))
    {
        return None;
    }
    // Only a named action is filed without changes; nothing before it was kept.
    let reason = match entry.changes.first().map(|change| &change.restore) {
        Some(Restore::Blocked(reason) | Restore::NotReversible(reason)) => *reason,
        Some(Restore::Set(_) | Restore::Steps(_) | Restore::Unknown) => Text::HistoryReasonUnknown,
        None => Text::HistoryReasonNotKept,
    };
    Some(reason)
}

/// The steps from `now` to `before` when both are known, so the level lands on `before` and
/// not as far from `now` as the change stepped. `restore` holds one step of the right
/// channel; other values keep it as stored.
fn steps_between(restore: &[Action], now: &Reported, before: &Reported) -> Vec<Action> {
    let (
        Some(Action::StepChannelLevel { channel, .. }),
        Reported::Level(now),
        Reported::Level(before),
    ) = (restore.first(), now, before)
    else {
        return restore.to_vec();
    };
    let difference = before.decibels() - now.decibels();
    let count = (difference.abs() / CHANNEL_STEP_DECIBELS).round() as usize;
    let step = Action::StepChannelLevel {
        channel: *channel,
        up: difference > 0.0,
    };
    vec![step; count]
}

/// The list or value to read before the value of `key` counts: source and speaker setup values
/// are read when their window opens, not kept up to date, and the receiver changes a setup value
/// in its own menu without a line. All Zone Stereo it tells by itself.
fn read_list(key: &GroupKey) -> Option<QueryTarget> {
    let GroupKey::Control(control) = key else {
        return None;
    };
    let speaker = |kind| Some(QueryTarget::SpeakerSetup(kind));
    match control {
        ControlId::SourceSetup(_, field) => Some(field_list(*field)),
        ControlId::SpeakerLevel(_) => speaker(SpeakerSetupKind::Levels),
        ControlId::SpeakerDistance(_) => speaker(SpeakerSetupKind::Distances),
        ControlId::Crossover(_) => speaker(SpeakerSetupKind::Crossovers),
        ControlId::TactileTransducer
        | ControlId::TactileTransducerLevel
        | ControlId::TactileTransducerLowPass => speaker(SpeakerSetupKind::TactileTransducer),
        ControlId::SetupValue(SetupValueKind::AllZoneStereo) => None,
        ControlId::SetupValue(kind) => Some(QueryTarget::SetupValue(*kind)),
        // What the receiver tells for a pair or all may be one speaker's curve only.
        ControlId::EqualizerCurve(_) => Some(QueryTarget::SetupValue(
            SetupValueKind::EqualizerCurvesOfEach,
        )),
        ControlId::TriggerEntry(_) => {
            Some(QueryTarget::SetupValue(SetupValueKind::TriggerAssignments))
        }
        _ => None,
    }
}

/// The read that brings `list`.
fn read_for(list: QueryTarget) -> UndoRead {
    match list {
        QueryTarget::SetupValue(kind) => UndoRead::SetupValue(kind),
        _ if is_speaker_list(list) => UndoRead::SpeakerSetup,
        _ => UndoRead::SourceSetup,
    }
}

/// Whether `newer` continues `kept`: the same control, for a value kept per source the same
/// source, for a value kept per speaker preset the same preset, and for a distance the same
/// unit, and for a speaker setup value the same Dirac filter. A switch between them would leave
/// one entry no undo can write back.
fn same_group(kept: &Change, newer: &Change) -> bool {
    let key = &kept.key;
    let same_source = !kept_per_source(key) || kept.source == newer.source;
    let same_preset = !kept_per_speaker_preset(key) || kept.speaker_preset == newer.speaker_preset;
    let same_setup =
        kept.distance_unit == newer.distance_unit && kept.dirac_slot == newer.dirac_slot;
    *key == newer.key && same_source && same_preset && same_setup
}

/// The first change's way back stays (its before is the group's before); steps add up.
fn merge(kept: &mut Change, newer: Change) {
    if is_newer(newer.request, kept.request) {
        kept.action = newer.action;
        kept.after = newer.after;
        kept.request = newer.request;
    }
    if let (Restore::Steps(kept_steps), Restore::Steps(added)) = (&mut kept.restore, newer.restore)
    {
        kept_steps.extend(added);
    }
}

/// Whether a change filed after another one holds the later value. The core answers merged
/// requests in either order, so between two sent changes only the newer request knows it; a
/// change listed without being sent was filed when the receiver showed its value.
fn is_newer(newer: Option<u64>, kept: Option<u64>) -> bool {
    match (newer, kept) {
        (Some(newer), Some(kept)) => newer >= kept,
        _ => true,
    }
}

struct Words<'a> {
    language: Language,
    scale: VolumeScale,
    model: &'a DeviceModel,
}

impl Words<'_> {
    fn row(&self, entry: &Entry) -> HistoryRow {
        let mut shown: Vec<&Change> = entry
            .changes
            .iter()
            .filter(|change| !is_kept_value(change))
            .collect();
        // What an undo cut short left to set back is all the entry is about now.
        if shown.is_empty() {
            shown = entry.changes.iter().collect();
        }
        let several = shown.len() > 1;
        let details = if several {
            shown.iter().map(|change| self.detail(change)).collect()
        } else {
            Vec::new()
        };
        let values = match (entry.kind, shown.as_slice()) {
            (EntryKind::Action, _) | (_, []) => String::new(),
            (_, [change]) => self.values(change),
            _ => String::new(),
        };
        let label = self.entry_label(entry, &shown);
        let label = match entry.kind {
            EntryKind::Undo { .. } => format!("{}{label}", self.tr(Text::HistoryUndoPrefix)),
            EntryKind::Change | EntryKind::Action => label,
        };
        HistoryRow {
            id: entry.id,
            time: entry.clock.clone(),
            label,
            values,
            details,
            undo: self.undo_availability(entry),
            needs_setup_read: entry
                .changes
                .iter()
                .filter(|change| is_reversible(&change.restore))
                .filter_map(|change| read_list(&change.key))
                .any(|list| read_for(list).belongs_to_a_window()),
        }
    }

    fn entry_label(&self, entry: &Entry, shown: &[&Change]) -> String {
        if let Some(label) = entry.label {
            return self.tr(label);
        }
        match shown {
            [change] => self.change_label(change),
            changes => {
                let noun = tr(self.language, Text::InputsChanges);
                format!("{} {noun}", changes.len())
            }
        }
    }

    fn detail(&self, change: &Change) -> String {
        format!("{}: {}", self.change_label(change), self.values(change))
    }

    /// The control's label; a recall also names the slot it recalled.
    fn change_label(&self, change: &Change) -> String {
        match change.action {
            Action::QuickSelect(slot) => format!("{} {slot}", self.tr(Text::QuickSelect)),
            Action::Zone2QuickSelect(slot) => format!(
                "{} {slot} {}",
                self.tr(Text::QuickSelect),
                self.tr(Text::Zone2)
            ),
            _ => self.label(&change.key),
        }
    }

    fn values(&self, change: &Change) -> String {
        if let (Some(Reported::EqualizerCurves(before)), Some(Reported::EqualizerCurves(after))) =
            (&change.before, &change.after)
        {
            return graphic_eq::change_text(self.language, before, after);
        }
        let word = |value: &Option<Reported>| match value {
            Some(value) => self.value(change, value),
            None => self.tr(Text::HistoryValueUnknown),
        };
        if is_kept_value(change) {
            return word(&change.before);
        }
        format!("{}{ARROW}{}", word(&change.before), word(&change.after))
    }

    fn undo_availability(&self, entry: &Entry) -> Result<(), String> {
        let reason = undo_blocker(entry)
            .or_else(|| self.speaker_setup_blocker(entry))
            .or_else(|| {
                on_other_source(entry, self.model).then_some(Text::HistoryReasonOtherSource)
            })
            .or_else(|| {
                restores_source_of_zone2_not_on(entry, self.model)
                    .then_some(Text::HistoryReasonZone2Off)
            })
            .or_else(|| refused_now(entry, self.model));
        match reason {
            Some(reason) => Err(self.tr(reason)),
            None => Ok(()),
        }
    }

    /// The row tells what the undo's plan refuses as far as it is known before the read: the
    /// preset and the Dirac slot are always reported, the distance unit only by the last speaker
    /// setup read still kept.
    fn speaker_setup_blocker(&self, entry: &Entry) -> Option<Text> {
        let unit_known = self.model.distance_unit().is_some();
        let other_unit = entry
            .changes
            .iter()
            .filter(|change| is_reversible(&change.restore))
            .any(|change| other_distance_unit(self.model, &change.key, change.distance_unit));
        let other = on_other_preset_or_filter(entry, self.model) || (unit_known && other_unit);
        other.then_some(Text::HistoryReasonOtherSpeakerSetup)
    }

    /// "Volume Main zone: now -20.0 dB, after the change -28.0 dB".
    fn changed_since(&self, change: &Change, now: Option<&Reported>) -> String {
        let word = |value: Option<&Reported>| match value {
            Some(value) => self.value(change, value),
            None => self.tr(Text::HistoryValueNotKnown),
        };
        let after = change.after.as_ref();
        let (mut now_text, mut after_text) = (word(now), word(after));
        // Two sets of different curves have the same words.
        if let (Some(Reported::EqualizerCurves(now)), Some(Reported::EqualizerCurves(after))) =
            (now, after)
            && now_text == after_text
            && let Some(now_bands) = graphic_eq::differing_text(self.language, now, after)
            && let Some(after_bands) = graphic_eq::differing_text(self.language, after, now)
        {
            (now_text, after_text) = (now_bands, after_bands);
        }
        format!(
            "{}: {} {now_text}, {} {after_text}",
            self.label(&change.key),
            self.tr(Text::HistoryNow),
            self.tr(Text::HistoryAfterChange),
        )
    }

    /// "Level (BD): stays as it is. The previous value is unknown".
    fn left_as_it_is(&self, change: &Change, reason: Text) -> String {
        format!(
            "{}: {}. {}",
            self.label(&change.key),
            self.tr(Text::HistoryStaysAsItIs),
            self.tr(reason),
        )
    }

    fn tr(&self, text: Text) -> String {
        tr(self.language, text).to_owned()
    }

    fn named(&self, text: Text, suffix: &str) -> String {
        format!("{} {suffix}", self.tr(text))
    }

    fn zone(&self, text: Text, zone: Zone) -> String {
        let name = match zone {
            Zone::Main => Text::MainZone,
            Zone::Zone2 => Text::Zone2,
        };
        self.named(text, tr(self.language, name))
    }

    fn of_source(&self, text: Text, source: denon_core::KnownSource) -> String {
        format!(
            "{} ({})",
            self.tr(text),
            self.model.source_name(source.token())
        )
    }

    fn label(&self, key: &GroupKey) -> String {
        match key {
            GroupKey::Hdmi(kind, source) => self.of_source(kind.label(), *source),
            GroupKey::Control(control) => self.control_label(*control),
        }
    }

    fn control_label(&self, control: ControlId) -> String {
        match control {
            ControlId::ZonePower(zone) => self.zone(Text::Power, zone),
            ControlId::SystemPower => self.tr(Text::HistorySystemPower),
            ControlId::Volume(zone) => self.zone(Text::Volume, zone),
            ControlId::Mute(zone) => self.zone(Text::Mute, zone),
            ControlId::Source => self.tr(Text::Source),
            ControlId::Zone2Source => self.zone(Text::Source, Zone::Zone2),
            ControlId::SoundMode => self.tr(Text::SoundMode),
            ControlId::ToneControl => self.tr(Text::ToneControl),
            ControlId::Bass => self.tr(Text::Bass),
            ControlId::Treble => self.tr(Text::Treble),
            ControlId::SubwooferLevel(index) => self.named(Text::Subwoofer, &index.to_string()),
            ControlId::SubwooferMode => self.tr(Text::SubwooferMode),
            ControlId::Dirac => self.tr(Text::DiracSlot),
            ControlId::QuickSelect => self.tr(Text::QuickSelect),
            ControlId::Zone2QuickSelect => self.zone(Text::QuickSelect, Zone::Zone2),
            ControlId::Sleep(zone) => self.zone(Text::SleepTimer, zone),
            ControlId::Lfe => self.tr(Text::Lfe),
            ControlId::Dimmer => self.tr(Text::Dimmer),
            ControlId::AutoStandby => self.tr(Text::AutoStandby),
            ControlId::ChannelLevel(channel) => self.named(Text::ChannelLevels, channel.token()),
            ControlId::Zone2Bass => self.zone(Text::Bass, Zone::Zone2),
            ControlId::Zone2Treble => self.zone(Text::Treble, Zone::Zone2),
            ControlId::Zone2ChannelLevel(channel) => {
                let side = match channel {
                    denon_core::Zone2Channel::FrontLeft => Text::FrontLeft,
                    denon_core::Zone2Channel::FrontRight => Text::FrontRight,
                };
                self.zone(side, Zone::Zone2)
            }
            ControlId::SpeakerLevel(channel) => self.named(Text::SpeakerLevel, channel.token()),
            ControlId::SpeakerDistance(channel) => {
                self.named(Text::SpeakerDistance, channel.token())
            }
            ControlId::Crossover(group) => self.named(Text::Crossovers, group.token()),
            ControlId::TactileTransducer => self.tr(Text::TactileTransducer),
            ControlId::TactileTransducerLevel => self.named(
                Text::TactileTransducer,
                tr(self.language, Text::SpeakerLevel),
            ),
            ControlId::TactileTransducerLowPass => {
                self.named(Text::TactileTransducer, tr(self.language, Text::LowPass))
            }
            ControlId::SoundDetail(kind) => self.tr(sound_details::label(kind)),
            ControlId::Zone2Setting(kind) => self.zone(zone2_label(kind), Zone::Zone2),
            ControlId::DeviceDetail(kind) => self.tr(device_details::label(kind)),
            ControlId::SetupValue(kind) if setup_values::needs_zone_2_named(kind) => {
                self.zone(setup_values::label(kind), Zone::Zone2)
            }
            ControlId::SetupValue(kind) => self.tr(setup_values::label(kind)),
            ControlId::EqualizerCurve(target) => {
                let speakers = graphic_eq::target_name(target).text(self.language);
                self.named(Text::GraphicEq, &speakers)
            }
            ControlId::TriggerEntry(entry) => {
                let name = setup_values::trigger_name(self.model, self.language, entry.token());
                self.named(Text::TriggerAssignments, &name)
            }
            ControlId::SourceSetup(source, field) => self.of_source(input_label(field), source),
            ControlId::Playback | ControlId::Seek => self.tr(Text::Playback),
            ControlId::Library => self.tr(Text::Library),
            ControlId::Queue | ControlId::QueueLoad => self.tr(Text::Queue),
            ControlId::HdmiSetting(kind) => self.tr(kind.label()),
            ControlId::HdmiRead | ControlId::HdmiTest => self.tr(Text::HdmiCard),
            ControlId::OnScreenMenu | ControlId::MenuKey(_) => self.tr(Text::RemoteTitle),
        }
    }

    fn value(&self, change: &Change, value: &Reported) -> String {
        let key = &change.key;
        let language = self.language;
        let switch = |on: bool| self.tr(if on { Text::On } else { Text::Off });
        match value {
            Reported::Flag(on) => switch(*on),
            Reported::Volume(volume) => {
                let zone = match key {
                    GroupKey::Control(ControlId::Volume(zone)) => *zone,
                    GroupKey::Control(_) | GroupKey::Hdmi(..) => Zone::Main,
                };
                text::volume(language, *volume, self.scale, zone)
            }
            Reported::Level(level) => text::decibels(language, level.decibels()),
            Reported::Decibels(decibels) => text::decibels(language, f32::from(*decibels)),
            Reported::Distance(raw) => distance_text(language, *raw, change.distance_unit),
            Reported::Hertz(hertz) => hertz_text(language, *hertz),
            Reported::Crossover(CrossoverSetting::Hertz(hertz)) => hertz_text(language, *hertz),
            Reported::Crossover(CrossoverSetting::FullBand) => self.tr(Text::FullBand),
            Reported::Dirac(None) => self.tr(Text::DiracOff),
            Reported::Dirac(Some(slot)) => self.model.dirac_slot_name(*slot),
            Reported::Source(source) => self.model.source_name(&source.to_string()),
            Reported::SoundMode(mode) => sound_mode_text(language, mode),
            Reported::Dimmer(DimmerLevel::Known(level)) => dimmer_text(language, *level),
            Reported::Dimmer(DimmerLevel::Unknown(raw)) => raw.clone(),
            Reported::AutoStandby(AutoStandby::Known(setting)) => {
                auto_standby_text(language, *setting)
            }
            Reported::AutoStandby(AutoStandby::Unknown(raw)) => raw.clone(),
            Reported::SoundDetail(detail) => {
                sound_detail_text(language, sound_details::value(detail))
            }
            Reported::Zone2Setting(setting) => self.zone2_setting(*setting),
            Reported::DeviceDetail(detail) => self.device_detail(detail),
            Reported::SetupValue(kind, token) => {
                setup_values::token_name(self.model, language, *kind, token)
            }
            Reported::EqualizerCurves(curves) => graphic_eq::curves_text(language, curves),
            Reported::SourceValue(value) => self.input_value(value),
            Reported::Hdcp(setting) => {
                hdmi::value_text(language, HdmiSettingKind::Hdcp, setting.token())
            }
            Reported::SignalFormat(format) => {
                hdmi::value_text(language, HdmiSettingKind::SignalFormat, format.token())
            }
        }
    }

    fn device_detail(&self, detail: &DeviceDetail) -> String {
        self.tr(device_details::value(detail))
    }

    fn zone2_setting(&self, setting: Zone2Setting) -> String {
        let language = self.language;
        match setting {
            Zone2Setting::Bass(decibels)
            | Zone2Setting::Treble(decibels)
            | Zone2Setting::ChannelLevel { decibels, .. } => {
                text::decibels(language, f32::from(decibels))
            }
            Zone2Setting::Channels(channels) => self.tr(zone2_settings::channels_text(channels)),
            Zone2Setting::HighPass(on) => self.tr(zone2_settings::switch_text(on)),
            Zone2Setting::HdmiAudio(audio) => self.tr(zone2_settings::hdmi_audio_text(audio)),
            Zone2Setting::AutoStandby(standby) => self.tr(zone2_standby_text(standby)),
        }
    }

    fn input_value(&self, value: &InputValue) -> String {
        match value {
            InputValue::Name(name) => name.clone(),
            InputValue::Used(used) => self.tr(if *used { Text::On } else { Text::Off }),
            InputValue::Connector(_, connector) => connector_text(self.language, *connector),
            InputValue::InputMode(mode) => mode.to_string(),
            InputValue::Level(decibels) => text::decibels(self.language, f32::from(*decibels)),
        }
    }
}

fn hertz_text(language: Language, hertz: u16) -> String {
    text::measure(language, f32::from(hertz), 0, "Hz")
}

fn zone2_label(kind: Zone2SettingKind) -> Text {
    match kind {
        Zone2SettingKind::Bass => Text::Bass,
        Zone2SettingKind::Treble => Text::Treble,
        Zone2SettingKind::ChannelLevels => Text::ChannelLevels,
        Zone2SettingKind::Channels => Text::Zone2Channels,
        Zone2SettingKind::HighPass => Text::HighPassFilter,
        Zone2SettingKind::HdmiAudio => Text::HdmiAudio,
        Zone2SettingKind::AutoStandby => Text::AutoStandby,
    }
}

fn input_label(field: InputField) -> Text {
    match field {
        InputField::Name => Text::InputsName,
        InputField::Usage => Text::InputsShow,
        InputField::Connector(kind) => column_text(kind),
        InputField::InputMode => Text::InputsMode,
        InputField::Level => Text::InputsLevel,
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
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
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
            request: Some(0),
            restore: Restore::Set(vec![Action::SetVolume {
                zone: Zone::Main,
                decibels: before,
            }]),
            before: Some(Reported::Volume(volume(before))),
            after: Some(Reported::Volume(volume(after))),
            distance_unit: None,
            speaker_preset: None,
            dirac_slot: None,
            source: None,
        }
    }

    fn mute_change(muted: bool) -> Change {
        Change {
            key: GroupKey::Control(ControlId::Mute(Zone::Main)),
            action: Action::Mute {
                zone: Zone::Main,
                muted,
            },
            request: Some(0),
            restore: Restore::Set(vec![Action::Mute {
                zone: Zone::Main,
                muted: !muted,
            }]),
            before: Some(Reported::Flag(!muted)),
            after: Some(Reported::Flag(muted)),
            distance_unit: None,
            speaker_preset: None,
            dirac_slot: None,
            source: None,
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
            request: Some(0),
            restore: Restore::Steps(vec![Action::StepChannelLevel {
                channel: KnownChannel::Center,
                up: !up,
            }]),
            before: Some(Reported::Level(level(0.0))),
            after: Some(Reported::Level(level(0.5))),
            distance_unit: None,
            speaker_preset: None,
            dirac_slot: None,
            source: None,
        }
    }

    fn file(history: &mut History, at: f64, change: Change) -> u64 {
        history.file(at, "12:00:00".to_owned(), EntryKind::Change, change, None)
    }

    #[test]
    fn a_setup_value_names_its_zone_and_its_meaning() {
        use denon_core::SetupValueKind as Kind;
        let model = model();
        for (kind, token, label, value) in [
            (Kind::MuteLevel, "060", "Mute level", "-20 dB"),
            (
                Kind::Zone2MuteLevel,
                "MUT",
                "Mute level Zone 2",
                "Full mute",
            ),
            (
                Kind::Zone2VolumeLimit,
                "070",
                "Volume limit (setting) Zone 2",
                "70",
            ),
            (
                Kind::Zone2PowerOnVolume,
                "40",
                "Power-on volume Zone 2",
                "40",
            ),
            (Kind::MenuLanguage, "ENG", "Menu language", "English"),
            (Kind::AllZoneStereo, "ON", "All Zone Stereo", "On"),
            (
                Kind::Zone2VolumeLevel,
                "VAR",
                "Volume fixed or variable Zone 2",
                "Variable",
            ),
            (Kind::HdmiPowerOffControl, "ALL", "Power-off control", "All"),
        ] {
            let mut change = mute_change(true);
            change.key = GroupKey::Control(ControlId::SetupValue(kind));
            let words = Words {
                model: &model,
                language: Language::English,
                scale: VolumeScale::default(),
            };
            assert_eq!(words.label(&change.key), label);
            let reported = Reported::SetupValue(kind, token.to_owned());
            assert_eq!(words.value(&change, &reported), value, "{kind:?}");
        }
    }

    /// An entry the undo takes back only in part names the change it leaves, with the reason,
    /// so that the undo of the rest is not taken for the whole entry.
    #[test]
    fn an_undo_names_a_change_it_cannot_set_back() {
        let mut model = model();
        model.state.main.volume = Some(volume(-30.0));
        let mut history = History::default();
        let batch = history.begin_batch();
        let mut read_only = mute_change(true);
        read_only.restore = Restore::Blocked(Text::HistoryReasonReadOnlyValue);
        for change in [volume_change(-35.0, -30.0), read_only] {
            let clock = "12:00:00".to_owned();
            history.file(0.0, clock, EntryKind::Change, change, Some(batch));
        }
        history.close_batch(batch);
        let planned = history.plan_undo(
            batch,
            Language::English,
            VolumeScale::Decibels,
            &model,
            true,
        );
        let UndoPlan::Ask { lines, actions } = planned else {
            panic!("the change left is named, got {planned:?}");
        };
        let reason = tr(Language::English, Text::HistoryReasonReadOnlyValue);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].ends_with(reason), "{lines:?}");
        let back = Action::SetVolume {
            zone: Zone::Main,
            decibels: -35.0,
        };
        assert_eq!(actions, [back]);
    }

    /// A batch took the kind of its first row: one starting with a row that has nothing to set
    /// back was listed as an action, and Ctrl+Z passed over it to an older change.
    #[test]
    fn ctrl_z_takes_a_batch_whatever_kind_its_first_row_has() {
        let mut model = model();
        model.state.main.volume = Some(volume(-30.0));
        let action_row = Change {
            restore: Restore::NotReversible(Text::HistoryReasonPlayback),
            ..mute_change(true)
        };
        let rows = [
            (EntryKind::Action, action_row),
            (EntryKind::Change, volume_change(-35.0, -30.0)),
        ];
        let reversed = [rows[1].clone(), rows[0].clone()];
        for rows in [rows, reversed] {
            let mut history = History::default();
            file(&mut history, 0.0, step_change(true));
            let batch = history.begin_batch();
            for (kind, change) in rows {
                history.file(10.0, "12:00:10".to_owned(), kind, change, Some(batch));
            }
            history.close_batch(batch);

            assert_eq!(history.newest_to_undo(), Some(batch));
            let planned = history.plan_undo(
                batch,
                Language::English,
                VolumeScale::Decibels,
                &model,
                true,
            );
            let back = Action::SetVolume {
                zone: Zone::Main,
                decibels: -35.0,
            };
            assert!(
                matches!(&planned, UndoPlan::Ask { lines, actions }
                    if lines.len() == 1 && *actions == [back]),
                "{planned:?}"
            );
        }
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

    /// A restart hands the history on while an Inputs apply may still collect its changes.
    #[test]
    fn closing_all_batches_lists_those_with_changes() {
        let mut history = History::default();
        let filled = history.begin_batch();
        history.begin_batch();
        let kind = EntryKind::Change;
        let id = history.file(
            0.0,
            "12:00:00".to_owned(),
            kind,
            mute_change(true),
            Some(filled),
        );
        history.close_all_batches();
        assert_eq!(
            history.entries().map(|entry| entry.id).collect::<Vec<_>>(),
            [id]
        );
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
        let restore = Action::SetVolume {
            zone: Zone::Main,
            decibels: -35.0,
        };
        history.reopen(id, &[restore]);
        assert_eq!(history.newest_to_undo(), Some(id));
        assert!(!history.entry(id).unwrap().undone);
    }

    #[test]
    fn a_reopened_change_of_steps_keeps_the_steps_still_to_go() {
        let mut history = History::default();
        let id = file(&mut history, 0.0, step_change(true));
        file(&mut history, 0.5, step_change(true));
        file(&mut history, 1.0, step_change(true));
        history.mark_undone(id);
        let down = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: false,
        };
        history.reopen(id, std::slice::from_ref(&down));
        let entry = history.entry(id).unwrap();
        assert!(!entry.undone);
        assert_eq!(entry.changes[0].restore, Restore::Steps(vec![down]));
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
        history.file(
            10.0,
            "12:00:10".to_owned(),
            kind,
            mute_change(true),
            Some(batch),
        );
        history.file(
            10.0,
            "12:00:10".to_owned(),
            kind,
            volume_change(-35.0, -30.0),
            Some(batch),
        );
        history.close_batch(batch);

        let rows = history.rows(Language::German, VolumeScale::Decibels, &model());
        assert_eq!(rows[0].label, "2 Änderungen");
        assert_eq!(rows[0].details.len(), 2);
        assert_eq!(rows[1].label, "Rückgängig: Stumm Hauptzone");
        assert_eq!(rows[2].undo, Err("Rückgängig gemacht".to_owned()));
    }

    #[test]
    fn the_reasons_start_with_a_capital_in_both_languages() {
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
        let undone = file(&mut history, 10.0, mute_change(true));
        history.mark_undone(undone);
        for language in [Language::German, Language::English] {
            for row in history.rows(language, VolumeScale::Decibels, &model()) {
                let Err(reason) = row.undo else {
                    panic!("a reason is expected");
                };
                assert!(reason.chars().next().unwrap().is_uppercase(), "{reason}");
            }
        }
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
        assert_eq!(
            rows[0].undo,
            Err("The previous value is unknown".to_owned())
        );
        assert_eq!(rows[0].values, "– → -30.0 dB");
    }
}
