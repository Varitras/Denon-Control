//! The Inputs window's rows and the draft of collected changes; the UI only draws them and
//! passes edits back. Values come from the receiver state (Telnet), what may be changed and the
//! choices from the Web Control pages when they could be read.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use denon_core::{
    Connector, ConnectorKind, InputDefaults, InputField, InputSetupPage, InputSetupRead,
    KnownSource, QueryTarget, ReceiverState, SOURCE_LEVEL_DECIBELS, Source, SourceInputMode,
    SourceName, SourceNameProblem,
};

use super::action::{Action, ControlId};
use super::history_values::is_sendable_value;
use crate::text::{Language, Text, tr};

/// One value of a source as the window shows and edits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InputValue {
    Name(String),
    Used(bool),
    Connector(ConnectorKind, Connector),
    InputMode(SourceInputMode),
    Level(i8),
}

impl InputValue {
    pub fn field(&self) -> InputField {
        match self {
            Self::Name(_) => InputField::Name,
            Self::Used(_) => InputField::Usage,
            Self::Connector(kind, _) => InputField::Connector(*kind),
            Self::InputMode(_) => InputField::InputMode,
            Self::Level(_) => InputField::Level,
        }
    }
}

/// A field of one source.
pub type FieldKey = (KnownSource, InputField);

/// One source of the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputRow {
    pub source: KnownSource,
    pub name: Option<String>,
    /// The receiver's own name, when the Web Control page told it.
    pub default_name: Option<String>,
    pub used: Option<bool>,
    pub connectors: BTreeMap<ConnectorKind, Connector>,
    pub input_mode: Option<SourceInputMode>,
    pub level: Option<i8>,
    pub editable: BTreeSet<InputField>,
    /// The modes a source may be given that can also be sent.
    pub settable_modes: Vec<SourceInputMode>,
    /// Fields whose list the read did not answer: their value is the one known before, which
    /// may be out of date or empty after a reconnect, so it is neither shown nor edited.
    pub unread: BTreeSet<InputField>,
    /// Why the whole row is only shown.
    pub read_only_reason: Option<Text>,
}

impl InputRow {
    pub fn is_read(&self, field: InputField) -> bool {
        !self.unread.contains(&field)
    }

    /// Whether the user may change the field: the page allows it and the read answered it.
    pub fn can_edit(&self, field: InputField) -> bool {
        self.editable.contains(&field) && self.is_read(field)
    }

    /// Takes `field`'s value from `other`, leaving whether it is read as it is.
    fn copy_field(&mut self, other: &InputRow, field: InputField) {
        match field {
            InputField::Name => self.name.clone_from(&other.name),
            InputField::Usage => self.used = other.used,
            InputField::Connector(kind) => match other.connectors.get(&kind) {
                Some(connector) => {
                    self.connectors.insert(kind, *connector);
                }
                None => {
                    self.connectors.remove(&kind);
                }
            },
            InputField::InputMode => self.input_mode.clone_from(&other.input_mode),
            InputField::Level => self.level = other.level,
        }
    }

    pub fn value(&self, field: InputField) -> Option<InputValue> {
        match field {
            InputField::Name => self.name.clone().map(InputValue::Name),
            InputField::Usage => self.used.map(InputValue::Used),
            InputField::Connector(kind) => self
                .connectors
                .get(&kind)
                .map(|connector| InputValue::Connector(kind, *connector)),
            InputField::InputMode => self.input_mode.clone().map(InputValue::InputMode),
            InputField::Level => self.level.map(InputValue::Level),
        }
    }
}

/// One source's row as the receiver state reports it, without the page's editing rules.
pub fn source_row(state: &ReceiverState, source: KnownSource) -> InputRow {
    let info = state
        .sources
        .get(source.token())
        .cloned()
        .unwrap_or_default();
    InputRow {
        source,
        name: info.name,
        default_name: None,
        used: info.used,
        connectors: info.connectors,
        input_mode: info.input_mode,
        level: info.level,
        editable: BTreeSet::new(),
        settable_modes: Vec::new(),
        unread: BTreeSet::new(),
        read_only_reason: None,
    }
}

/// The Telnet list that reports `field`.
pub fn field_list(field: InputField) -> QueryTarget {
    match field {
        InputField::Name => QueryTarget::SourceNames,
        InputField::Usage => QueryTarget::SourceUsage,
        InputField::Connector(kind) => QueryTarget::SourceConnectors(kind),
        InputField::InputMode => QueryTarget::SourceInputModes,
        InputField::Level => QueryTarget::SourceLevels,
    }
}

/// The field of the same source the receiver may change by itself when `written` is set: taking
/// a connector away or giving one back moves the source's input mode (probe 2026-12-11). A batch
/// that sets both sends the connector first, and the mode's move is its own doing.
pub fn moved_by_write(written: InputField) -> Option<InputField> {
    match written {
        InputField::Connector(_) => Some(InputField::InputMode),
        InputField::Name | InputField::Usage | InputField::InputMode | InputField::Level => None,
    }
}

fn every_field() -> impl Iterator<Item = InputField> {
    [InputField::Name, InputField::Usage]
        .into_iter()
        .chain(ConnectorKind::ALL.map(InputField::Connector))
        .chain([InputField::InputMode, InputField::Level])
}

/// The window's rows after `read`, each field of a list the read left unanswered marked unread.
pub fn read_rows(state: &ReceiverState, read: &InputSetupRead) -> Vec<InputRow> {
    let mut rows = input_rows(state, read.page.as_ref());
    let unread: BTreeSet<InputField> = every_field()
        .filter(|field| !read.answered.contains(&field_list(*field)))
        .collect();
    for row in &mut rows {
        row.unread.clone_from(&unread);
    }
    rows
}

/// Sources without a connector to assign. The receiver has a level for them, but not every model's
/// pages list them, and none lists the network player.
const LEVEL_ONLY_SOURCES: [KnownSource; 3] =
    [KnownSource::Network, KnownSource::Tuner, KnownSource::Phono];

/// The window's rows: those of `listed_rows`, then the sources left out there that have a level.
pub fn input_rows(state: &ReceiverState, page: Option<&InputSetupPage>) -> Vec<InputRow> {
    let mut rows = listed_rows(state, page);
    for source in LEVEL_ONLY_SOURCES {
        let is_listed = rows.iter().any(|row| row.source == source);
        let mut row = source_row(state, source);
        if is_listed || row.level.is_none() {
            continue;
        }
        row.editable = BTreeSet::from([InputField::Level]);
        rows.push(row);
    }
    rows
}

/// The page's sources in its order, or without the page every source the
/// receiver named. A source whose token the app does not know is left out (no set can name it).
fn listed_rows(state: &ReceiverState, page: Option<&InputSetupPage>) -> Vec<InputRow> {
    let row = |source: KnownSource| source_row(state, source);
    let Some(page) = page else {
        return state
            .sources
            .iter()
            .filter(|(_, info)| info.name.is_some())
            .filter_map(|(token, _)| known(&Source::from_token(token)))
            .map(|source| {
                // Which modes a source may take only the page tells.
                let mut row = row(source);
                row.editable =
                    BTreeSet::from([InputField::Name, InputField::Usage, InputField::Level]);
                row
            })
            .collect();
    };
    page.sources
        .iter()
        .filter_map(|entry| {
            let source = known(&entry.source)?;
            let mut row = row(source);
            row.default_name = entry.default_name.clone();
            row.settable_modes = settable(entry.input_modes.iter().cloned());
            if is_reported(state, source) {
                row.editable = entry.changeable.clone();
            } else {
                row.read_only_reason = Some(Text::InputsSourceNotReported);
            }
            Some(row)
        })
        .collect()
}

/// The page's index table is the X3800H's: the X3600H reports its game input as `GAME`, not
/// the `GAME1` the table names, and a set under a token the receiver does not report reaches
/// no source. Before the receiver named any source nothing can be compared.
fn is_reported(state: &ReceiverState, source: KnownSource) -> bool {
    state.sources.is_empty() || state.sources.contains_key(source.token())
}

fn known(source: &Source) -> Option<KnownSource> {
    match source {
        Source::Known(known) => Some(*known),
        Source::Unknown(_) => None,
    }
}

fn settable(modes: impl IntoIterator<Item = SourceInputMode>) -> Vec<SourceInputMode> {
    modes
        .into_iter()
        .filter(SourceInputMode::is_settable)
        .collect()
}

/// The connector columns to show: the page's; without it the kinds the receiver reported.
pub fn shown_columns(page: Option<&InputSetupPage>, rows: &[InputRow]) -> Vec<ConnectorKind> {
    if let Some(page) = page {
        return page.columns.iter().copied().collect();
    }
    ConnectorKind::ALL
        .into_iter()
        .filter(|kind| rows.iter().any(|row| row.connectors.contains_key(kind)))
        .collect()
}

/// Why an edit cannot be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftProblem {
    Name(SourceNameProblem),
    NotEditable,
    LevelOutOfRange,
}

/// What Apply sends, and the edits it leaves out: because the receiver changed that value since
/// the window read it, or because the last read did not answer it.
#[derive(Debug, Clone, PartialEq)]
pub struct ApplyPlan {
    pub actions: Vec<(FieldKey, Action)>,
    pub stale: Vec<FieldKey>,
    pub unchecked: Vec<FieldKey>,
}

/// How a field the user edited compares with the value the edit was made against.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinceRead {
    Same,
    Changed,
    /// The read did not answer the field's list, so whether the receiver changed it is unknown.
    Unknown,
}

/// The values read when the window opened (or last applied) and the user's edits on top.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputDraft {
    base: Vec<InputRow>,
    edits: BTreeMap<FieldKey, InputValue>,
}

impl InputDraft {
    pub fn new(base: Vec<InputRow>) -> Self {
        Self {
            base,
            edits: BTreeMap::new(),
        }
    }

    /// The other sources that use, with the edits applied, the connector `source` has; `Off`
    /// is shared by no one.
    pub fn shared_with(&self, source: KnownSource, kind: ConnectorKind) -> Vec<KnownSource> {
        let field = InputField::Connector(kind);
        let Some(connector) = self.used_connector(source, kind) else {
            return Vec::new();
        };
        self.base
            .iter()
            .map(|row| row.source)
            .filter(|other| *other != source)
            .filter(|other| {
                self.known_value(*other, field) == Some(InputValue::Connector(kind, connector))
            })
            .collect()
    }

    /// The tokens of the sources without a row that `state` reports on the connector `source`
    /// has, such as the X3600H's `GAME` and `DVD`: no command can name them, so they only warn.
    pub fn shared_without_row(
        &self,
        state: &ReceiverState,
        source: KnownSource,
        kind: ConnectorKind,
    ) -> Vec<String> {
        let Some(connector) = self.used_connector(source, kind) else {
            return Vec::new();
        };
        let has_row = |token: &str| self.base.iter().any(|row| row.source.token() == token);
        state
            .sources
            .iter()
            .filter(|(token, _)| !has_row(token))
            .filter(|(_, info)| info.connectors.get(&kind) == Some(&connector))
            .map(|(token, _)| token.clone())
            .collect()
    }

    /// The connector `source` has, with the edits applied; `None` while unread or `Off`.
    fn used_connector(&self, source: KnownSource, kind: ConnectorKind) -> Option<Connector> {
        match self.known_value(source, InputField::Connector(kind)) {
            Some(InputValue::Connector(_, connector)) if connector != Connector::Off => {
                Some(connector)
            }
            _ => None,
        }
    }

    pub fn rows(&self) -> &[InputRow] {
        &self.base
    }

    /// The edit, else the value read.
    pub fn value(&self, source: KnownSource, field: InputField) -> Option<InputValue> {
        self.edits
            .get(&(source, field))
            .cloned()
            .or_else(|| self.base_row(source)?.value(field))
    }

    pub fn is_edited(&self, source: KnownSource, field: InputField) -> bool {
        self.edits.contains_key(&(source, field))
    }

    /// Edits that would send something: a name that differs from the read one only by spaces
    /// at its ends is still being typed, not a change.
    pub fn changes_count(&self) -> usize {
        self.edits
            .iter()
            .filter(|(key, value)| self.sends(key, value))
            .count()
    }

    fn sends(&self, (source, field): &FieldKey, value: &InputValue) -> bool {
        let read = self.base_row(*source).and_then(|row| row.value(*field));
        !matches_sent(value, read.as_ref())
    }

    /// Records an edit; one back to the value read removes it. A name is kept as typed, so the
    /// field can show it while it is not valid yet (`problems`).
    pub fn set(&mut self, source: KnownSource, value: InputValue) -> Result<(), DraftProblem> {
        let field = value.field();
        let row = self.base_row(source).ok_or(DraftProblem::NotEditable)?;
        if !row.can_edit(field) {
            return Err(DraftProblem::NotEditable);
        }
        if let InputValue::Level(decibels) = value
            && !SOURCE_LEVEL_DECIBELS.contains(&decibels)
        {
            return Err(DraftProblem::LevelOutOfRange);
        }
        // The text is kept exactly as typed; `sends` decides what goes out.
        if row.value(field).as_ref() == Some(&value) {
            self.edits.remove(&(source, field));
            return Ok(());
        }
        self.edits.insert((source, field), value);
        Ok(())
    }

    /// Whether an edit of `source` replaces a value read that no command can name (the X3600H's
    /// front HDMI socket): once applied, neither this window nor an undo brings it back.
    pub fn leaves_unsendable_value(&self, source: KnownSource) -> bool {
        let Some(row) = self.base_row(source) else {
            return false;
        };
        self.edits
            .iter()
            .filter(|((edited, _), value)| {
                *edited == source && self.sends(&(source, value.field()), value)
            })
            .filter_map(|((_, field), _)| row.value(*field))
            .any(|read| {
                !is_sendable_value(&Action::SetSourceValue {
                    source,
                    value: read,
                })
            })
    }

    /// Edits that cannot be sent as they are.
    pub fn problems(&self) -> Vec<(FieldKey, DraftProblem)> {
        self.edits
            .iter()
            .filter(|(key, value)| self.sends(key, value))
            .filter_map(|(key, value)| match value {
                InputValue::Name(name) => SourceName::new(name.as_str())
                    .err()
                    .map(|problem| (*key, DraftProblem::Name(problem))),
                _ => None,
            })
            .collect()
    }

    /// Whether the receiver changed the field since the read the edit was made against: its
    /// value in `current` is not the value read. Unknown while `current` has no answer for it.
    pub fn since_read(&self, (source, field): FieldKey, current: &[InputRow]) -> SinceRead {
        let Some(now_row) = current.iter().find(|row| row.source == source) else {
            return SinceRead::Unknown;
        };
        if !now_row.is_read(field) {
            return SinceRead::Unknown;
        }
        let read = self.base_row(source).and_then(|row| row.value(field));
        if read == now_row.value(field) {
            return SinceRead::Same;
        }
        SinceRead::Changed
    }

    /// The edits carried onto a new read `current`: an edit whose field the receiver did not
    /// change stays; one the receiver now holds is done; one whose field the read did not answer
    /// or no longer lets the user change is held, not sent, until a read allows it; any other is
    /// dropped. Returns the note of each held or dropped edit.
    pub fn carried_onto(&self, current: &[InputRow]) -> (Self, BTreeMap<FieldKey, InputNote>) {
        let mut carried = Self::new(current.to_vec());
        let mut notes = BTreeMap::new();
        for (key, value) in &self.edits {
            match self.since_read(*key, current) {
                SinceRead::Same => {
                    // A read that no longer allows the edit (no Web Control page) cannot say
                    // whether it may be sent, so it is held like an unanswered list.
                    if carried.set(key.0, value.clone()).is_err() {
                        carried.hold(self, *key, value.clone());
                        notes.insert(*key, InputNote::CannotBeChecked);
                    }
                }
                SinceRead::Unknown => {
                    carried.hold(self, *key, value.clone());
                    notes.insert(*key, InputNote::CannotBeChecked);
                }
                SinceRead::Changed => {
                    let now = current
                        .iter()
                        .find(|row| row.source == key.0)
                        .and_then(|row| row.value(key.1));
                    if !matches_sent(value, now.as_ref()) {
                        notes.insert(*key, InputNote::ChangedOnReceiver);
                    }
                }
            }
        }
        (carried, notes)
    }

    /// A draft on `current` with only the edits of `unchecked`, each against the value it was
    /// made against.
    fn held_onto(&self, current: &[InputRow], unchecked: &BTreeSet<FieldKey>) -> Self {
        let mut held = Self::new(current.to_vec());
        for (key, value) in &self.edits {
            if unchecked.contains(key) {
                held.hold(self, *key, value.clone());
            }
        }
        held
    }

    /// Keeps an edit made in `earlier` whose field this draft's read did not answer, against the
    /// value it was made against, so a later read that answers it can still tell whether the
    /// receiver changed it meanwhile.
    fn hold(&mut self, earlier: &Self, (source, field): FieldKey, value: InputValue) {
        let Some(made_against) = earlier.base_row(source) else {
            return;
        };
        match self.base.iter_mut().find(|row| row.source == source) {
            Some(row) => row.copy_field(made_against, field),
            None => {
                let mut row = made_against.clone();
                row.unread = every_field().collect();
                self.base.push(row);
            }
        }
        self.edits.insert((source, field), value);
    }

    /// The value the window may show as known: the edit, else the value read; `None` for a
    /// field the read did not answer.
    fn known_value(&self, source: KnownSource, field: InputField) -> Option<InputValue> {
        if let Some(edit) = self.edits.get(&(source, field)) {
            return Some(edit.clone());
        }
        let row = self.base_row(source)?;
        if !row.is_read(field) {
            return None;
        }
        row.value(field)
    }

    /// Sends in a fixed order: names, hiding, connectors, input modes, levels; within a field
    /// in the order of the rows. A field whose value in `current` differs from the value read
    /// is left out as stale, one `current` has no answer for as unchecked.
    pub fn plan(&self, current: &[InputRow]) -> ApplyPlan {
        let mut keys: Vec<&FieldKey> = self.edits.keys().collect();
        keys.sort_by_key(|(source, field)| (*field, self.row_position(*source)));
        let mut plan = ApplyPlan {
            actions: Vec::new(),
            stale: Vec::new(),
            unchecked: Vec::new(),
        };
        for key in keys {
            if !self.sends(key, &self.edits[key]) {
                continue;
            }
            match self.since_read(*key, current) {
                SinceRead::Changed => plan.stale.push(*key),
                SinceRead::Unknown => plan.unchecked.push(*key),
                SinceRead::Same if !can_edit_now(*key, current) => plan.unchecked.push(*key),
                SinceRead::Same => {
                    let (source, _) = *key;
                    let value = self.edits[key].clone();
                    plan.actions
                        .push((*key, Action::SetSourceValue { source, value }));
                }
            }
        }
        plan
    }

    /// The sent fields whose value in `current` is not what was sent.
    pub fn not_taken(sent: &[(FieldKey, Action)], current: &[InputRow]) -> Vec<FieldKey> {
        sent.iter()
            .filter(|change| !already_holds(change, current))
            .map(|(key, _)| *key)
            .collect()
    }

    fn base_row(&self, source: KnownSource) -> Option<&InputRow> {
        self.base.iter().find(|row| row.source == source)
    }

    fn row_position(&self, source: KnownSource) -> usize {
        self.base
            .iter()
            .position(|row| row.source == source)
            .unwrap_or(usize::MAX)
    }
}

/// What a row shows next to a field after Apply or a reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputNote {
    NotTaken,
    ChangedOnReceiver,
    /// The read did not answer the field's list: the edit is kept and not sent until one does.
    CannotBeChecked,
    /// The read after a name reset still shows a name other than the receiver's own.
    NotReset,
    /// After a name reset, without the receiver's own name or the name read, nothing tells
    /// whether this one was reset.
    ResetUnverifiable,
}

/// The confirmation the window shows over itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputQuestion {
    Discard,
    /// Closing while Apply still sends.
    Stop,
    Defaults(InputDefaults),
}

/// Apply in progress: one change at a time, the next once the receiver answered the last.
#[derive(Debug, Clone, PartialEq)]
struct Applying {
    waiting: VecDeque<(FieldKey, Action)>,
    sent: Vec<(FieldKey, Action)>,
    /// The frame the last change was handed out in: the app registers it as pending only after
    /// the frame, so "nothing pending" does not mean "answered" yet.
    just_sent: bool,
    /// The token that makes the apply's changes one history entry.
    history_batch: Option<u64>,
    /// Fields an own earlier write of this apply may have moved (`moved_by_write`), each still
    /// as read when that write went out: a later difference there is not another control's.
    moved_by_own_write: BTreeSet<FieldKey>,
}

/// The Inputs window between frames: the draft, the notes of the last Apply or reset and an open
/// question. It belongs to one opening: only a read started after it opened is its own.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputWindow {
    pub draft: Option<InputDraft>,
    pub notes: BTreeMap<FieldKey, InputNote>,
    pub question: Option<InputQuestion>,
    /// A reset the read after it cannot confirm: for connectors nothing tells what the reset
    /// should give, for names only the receiver's web interface does.
    pub unverified_reset: Option<InputDefaults>,
    applying: Option<Applying>,
    /// A reset sent, with the number of reads the model had started then.
    reset: Option<(InputDefaults, u64)>,
    /// The number of the model's last read when the window opened.
    opened_after: u64,
    /// The read the draft was built from.
    draft_read: Option<u64>,
    /// History batch tokens of applies that ended; see `take_ended_batches`.
    ended_batches: Vec<u64>,
}

impl InputWindow {
    /// A window opened while the model had started `reads_started` reads.
    pub fn opened_after(reads_started: u64) -> Self {
        let mut window = Self::default();
        window.read_again(reads_started);
        window
    }

    /// Whether the read numbered `answered` began after this window opened.
    pub fn owns(&self, answered: u64) -> bool {
        answered > self.opened_after
    }

    /// Called every frame, before the window is drawn, with the number of the answered read and
    /// the rows as the receiver reports them now. A new read ends Apply, drops the notes, keeps
    /// the edits whose values the receiver did not change (an edit typed before a reconnect
    /// survives the read after it), holds with a note those whose list it did not answer, marks
    /// the others, and checks a reset sent before it.
    pub fn follow(&mut self, answered: u64, current: &[InputRow]) {
        if self.draft_read == Some(answered) {
            return;
        }
        self.notes.clear();
        self.unverified_reset = None;
        let (draft, notes) = match &self.draft {
            Some(draft) => draft.carried_onto(current),
            None => (InputDraft::new(current.to_vec()), BTreeMap::new()),
        };
        self.notes.extend(notes);
        self.check_reset(answered, current);
        self.draft = Some(draft);
        self.draft_read = Some(answered);
        self.end_apply();
    }

    /// Called every frame once the window and its question are handled; returns the change of
    /// Apply to send next. Nothing new goes out while a question is open: the user may be about
    /// to stop, and the answer comes first. Nor while offline: the model would drop the change
    /// and the field would look refused; the read after the reconnect ends Apply and keeps what
    /// was not sent.
    pub fn advance(
        &mut self,
        current: &[InputRow],
        online: bool,
        is_pending: impl Fn(ControlId) -> bool,
    ) -> Vec<Action> {
        if self.question.is_some() || !online {
            return Vec::new();
        }
        let Some(applying) = &mut self.applying else {
            return Vec::new();
        };
        let last_pending = applying
            .sent
            .last()
            .is_some_and(|(_, action)| is_pending(action.control()));
        if applying.just_sent || last_pending {
            applying.just_sent = false;
            return Vec::new();
        }
        // Another control can change a field while an earlier one waits for its answer: each is
        // compared again right before it goes out, not only when Apply was clicked.
        while let Some(next) = applying.waiting.pop_front() {
            let since_read = self
                .draft
                .as_ref()
                .map_or(SinceRead::Same, |draft| draft.since_read(next.0, current));
            let moved_by_own_write = applying.moved_by_own_write.contains(&next.0);
            match since_read {
                // The receiver's own move after this apply's write: the device model lists the
                // user's value and sends it unless the receiver holds it already.
                SinceRead::Changed if moved_by_own_write => {}
                SinceRead::Same => {}
                SinceRead::Changed => {
                    self.notes.insert(next.0, InputNote::ChangedOnReceiver);
                    continue;
                }
                SinceRead::Unknown => {
                    self.notes.insert(next.0, InputNote::CannotBeChecked);
                    continue;
                }
            }
            let (source, field) = next.0;
            let moved = moved_by_write(field).map(|moved| (source, moved));
            let still_as_read = |key: &FieldKey| {
                self.draft
                    .as_ref()
                    .is_some_and(|draft| draft.since_read(*key, current) == SinceRead::Same)
            };
            applying
                .moved_by_own_write
                .extend(moved.filter(still_as_read));
            let action = next.1.clone();
            applying.sent.push(next);
            applying.just_sent = true;
            return vec![action];
        }
        for key in InputDraft::not_taken(&applying.sent, current) {
            self.notes.insert(key, InputNote::NotTaken);
        }
        self.end_apply();
        let unchecked: BTreeSet<FieldKey> = self
            .notes
            .iter()
            .filter(|(_, note)| **note == InputNote::CannotBeChecked)
            .map(|(key, _)| *key)
            .collect();
        let held = self.draft.as_ref().map_or_else(
            || InputDraft::new(current.to_vec()),
            |draft| draft.held_onto(current, &unchecked),
        );
        self.draft = Some(held);
        Vec::new()
    }

    pub fn is_applying(&self) -> bool {
        self.applying.is_some()
    }

    /// Whether Apply's next step needs another frame: the app draws only on demand, and only an
    /// answer from the receiver wakes it, so a step that waits for nothing must ask for one. An
    /// open question or a lost connection holds the steps.
    pub fn needs_frame(&self, online: bool, is_pending: impl Fn(ControlId) -> bool) -> bool {
        if self.question.is_some() || !online {
            return false;
        }
        self.applying.as_ref().is_some_and(|applying| {
            let last_pending = applying
                .sent
                .last()
                .is_some_and(|(_, action)| is_pending(action.control()));
            applying.just_sent || !last_pending
        })
    }

    /// Starts sending the draft; `advance` hands out its changes one by one, the first in the
    /// same frame. Edits of values the receiver changed meanwhile are dropped with a note; edits
    /// of values the read did not answer stay in the draft with a note.
    pub fn apply(&mut self, current: &[InputRow]) {
        let Some(draft) = &self.draft else {
            return;
        };
        let plan = draft.plan(current);
        self.notes.clear();
        for key in &plan.stale {
            self.notes.insert(*key, InputNote::ChangedOnReceiver);
        }
        for key in &plan.unchecked {
            self.notes.insert(*key, InputNote::CannotBeChecked);
        }
        self.end_apply();
        self.applying = Some(Applying {
            waiting: plan.actions.into(),
            sent: Vec::new(),
            just_sent: false,
            history_batch: None,
            moved_by_own_write: BTreeSet::new(),
        });
    }

    /// Whether Apply has a change to send or to report: a change whose value the receiver
    /// changed meanwhile sends nothing, but Apply drops it with a note. Not while Apply sends,
    /// offline, with a name that is not valid, or when every change is held because the read
    /// did not answer its list.
    pub fn can_apply(&self, current: &[InputRow], online: bool) -> bool {
        let Some(draft) = &self.draft else {
            return false;
        };
        if self.is_applying() || !online || !draft.problems().is_empty() {
            return false;
        }
        let plan = draft.plan(current);
        !plan.actions.is_empty() || !plan.stale.is_empty()
    }

    /// Whether the window may read the receiver again: not while Apply sends, while a question
    /// waits for its answer, or offline.
    pub fn can_read_again(&self, online: bool) -> bool {
        online && !self.is_applying() && self.question.is_none()
    }

    /// The window starts a read of its own, after `reads_started` reads: only a later answer is
    /// its own. The draft stays; `follow` carries it onto the answer.
    pub fn read_again(&mut self, reads_started: u64) {
        self.opened_after = reads_started;
    }

    /// The user asked to close: while Apply sends, the Stop question opens, with edits not
    /// applied the Discard question; returns whether the window closes now.
    pub fn ask_to_close(&mut self) -> bool {
        let has_changes = self
            .draft
            .as_ref()
            .is_some_and(|draft| draft.changes_count() > 0);
        if self.is_applying() {
            self.question = Some(InputQuestion::Stop);
            return false;
        }
        if has_changes {
            self.question = Some(InputQuestion::Discard);
            return false;
        }
        true
    }

    /// The history batch token of the apply in progress, taken from `next_token` the first
    /// time; `None` while not applying.
    pub fn history_batch(&mut self, next_token: impl FnOnce() -> u64) -> Option<u64> {
        let applying = self.applying.as_mut()?;
        Some(*applying.history_batch.get_or_insert_with(next_token))
    }

    /// The batch tokens of the applies that ended since the last call. Closed only after the changes
    /// handed out in the same frame are sent, so these still join them.
    pub fn take_ended_batches(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.ended_batches)
    }

    /// Ends the apply in progress and hands its history batch to `take_ended_batches`. What is
    /// sent stays on its way.
    pub fn end_apply(&mut self) {
        let batch = self
            .applying
            .take()
            .and_then(|applying| applying.history_batch);
        self.ended_batches.extend(batch);
    }

    /// The window closed: Apply ends and no question outlives it. A confirmed Discard or Stop
    /// closes with its question still set.
    pub fn close(&mut self) {
        self.question = None;
        self.end_apply();
    }

    /// A reset was sent after the model had started `reads_started` reads; the next read
    /// answered after it is checked against the reset.
    pub fn reset_sent(&mut self, defaults: InputDefaults, reads_started: u64) {
        self.reset = Some((defaults, reads_started));
    }

    /// A reset's answer does not tell whether the receiver carried it out, so the read after it
    /// is compared with the receiver's own names from its web interface; for connectors nothing
    /// tells what the reset gives.
    fn check_reset(&mut self, answered: u64, current: &[InputRow]) {
        let Some((defaults, reads_started)) = self.reset else {
            return;
        };
        if answered <= reads_started {
            return;
        }
        self.reset = None;
        let names_known = current.iter().any(|row| row.default_name.is_some());
        if defaults == InputDefaults::Assignment || !names_known {
            self.unverified_reset = Some(defaults);
            return;
        }
        // The reset leaves a source alone whose name nobody can change.
        let has_own_name = |row: &&InputRow| {
            row.editable.contains(&InputField::Name) || row.read_only_reason.is_some()
        };
        for row in current.iter().filter(has_own_name) {
            let name = row.name.as_ref().filter(|_| row.is_read(InputField::Name));
            let (Some(name), Some(default)) = (name, &row.default_name) else {
                self.notes
                    .insert((row.source, InputField::Name), InputNote::ResetUnverifiable);
                continue;
            };
            if name.trim() != default.trim() {
                self.notes
                    .insert((row.source, InputField::Name), InputNote::NotReset);
            }
        }
    }

    /// Stops sending what Apply has not sent yet; what is sent stays on its way.
    pub fn stop(&mut self) {
        if let Some(applying) = &mut self.applying {
            applying.waiting.clear();
        }
    }
}

/// Whether the page of the read behind `current` lets the user change the field.
fn can_edit_now((source, field): FieldKey, current: &[InputRow]) -> bool {
    current
        .iter()
        .find(|row| row.source == source)
        .is_some_and(|row| row.can_edit(field))
}

/// Whether `current` already holds the value of the change `(key, action)`; an action without
/// a source value has nothing to compare.
fn already_holds((key, action): &(FieldKey, Action), current: &[InputRow]) -> bool {
    let Action::SetSourceValue { value, .. } = action else {
        return true;
    };
    let now = current
        .iter()
        .find(|row| row.source == key.0)
        .and_then(|row| row.value(key.1));
    matches_sent(value, now.as_ref())
}

/// A name is compared trimmed: the receiver pads it with spaces.
fn matches_sent(sent: &InputValue, now: Option<&InputValue>) -> bool {
    match (sent, now) {
        (InputValue::Name(typed), Some(InputValue::Name(name))) => typed.trim() == name,
        _ => Some(sent) == now,
    }
}

/// The history's name for a factory reset.
pub fn reset_history_text(defaults: InputDefaults) -> Text {
    match defaults {
        InputDefaults::Names => Text::HistoryNamesResetRequested,
        InputDefaults::Assignment => Text::HistoryConnectorsResetRequested,
    }
}

/// Written out ("Optical 2", not the receiver's "OP2"). "None" for no connector, so it cannot
/// be taken for a value not read yet (`UNKNOWN_VALUE`).
pub fn connector_text(language: Language, connector: Connector) -> String {
    let (kind, number) = match connector {
        Connector::Off => return tr(language, Text::InputsNoConnector).to_owned(),
        Connector::FrontHdmi => return tr(language, Text::InputsHdmiFront).to_owned(),
        Connector::Hdmi(number) => (Text::InputsHdmi, number),
        Connector::Coaxial(number) => (Text::ConnectorCoaxial, number),
        Connector::Optical(number) => (Text::ConnectorOptical, number),
        Connector::Analog(number) => (Text::InputsAnalog, number),
    };
    format!("{} {number}", tr(language, kind))
}

pub fn column_text(kind: ConnectorKind) -> Text {
    match kind {
        ConnectorKind::Hdmi => Text::InputsHdmi,
        ConnectorKind::Digital => Text::InputsDigital,
        ConnectorKind::Analog => Text::InputsAnalog,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use denon_core::{InputPageSource, SourceInfo};

    const AUX2: KnownSource = KnownSource::Aux2;
    const CD: KnownSource = KnownSource::Cd;
    const SAT: KnownSource = KnownSource::SatelliteCable;

    fn state() -> ReceiverState {
        let mut state = ReceiverState::default();
        for (source, name, hdmi) in [
            (SAT, "CBL/SAT", Connector::Hdmi(1)),
            (CD, "CD", Connector::Off),
            (AUX2, "AUX2", Connector::Hdmi(6)),
        ] {
            state.sources.insert(
                source.token().to_owned(),
                SourceInfo {
                    name: Some(name.to_owned()),
                    used: Some(true),
                    connectors: BTreeMap::from([(ConnectorKind::Hdmi, hdmi)]),
                    input_mode: Some(SourceInputMode::Auto),
                    level: Some(0),
                    ..SourceInfo::default()
                },
            );
        }
        state
    }

    fn source_mut(state: &mut ReceiverState, source: KnownSource) -> &mut SourceInfo {
        state
            .sources
            .get_mut(source.token())
            .expect("a source of the test state")
    }

    fn page() -> InputSetupPage {
        let entry = |source: KnownSource| InputPageSource {
            source: Source::Known(source),
            default_name: Some(source.token().to_owned()),
            changeable: BTreeSet::from([
                InputField::Name,
                InputField::Usage,
                InputField::Connector(ConnectorKind::Hdmi),
                InputField::InputMode,
                InputField::Level,
            ]),
            input_modes: vec![
                SourceInputMode::Auto,
                SourceInputMode::Hdmi,
                SourceInputMode::Other("DIGITAL".to_owned()),
            ],
        };
        InputSetupPage {
            columns: BTreeSet::from([ConnectorKind::Hdmi]),
            sources: vec![entry(SAT), entry(CD), entry(AUX2)],
            choices: BTreeMap::from([(
                ConnectorKind::Hdmi,
                vec![Connector::Off, Connector::Hdmi(1), Connector::Hdmi(6)],
            )]),
            name_limit: 16,
        }
    }

    fn draft() -> InputDraft {
        InputDraft::new(input_rows(&state(), Some(&page())))
    }

    /// The pages list only what has a connector or a name of its own, but the receiver has a level
    /// for these as well (`SSSLVNET 50`).
    #[test]
    fn a_source_the_page_leaves_out_is_shown_with_its_level() {
        let mut state = state();
        let info = SourceInfo {
            used: Some(true),
            level: Some(-3),
            ..SourceInfo::default()
        };
        state.sources.insert("NET".to_owned(), info.clone());
        state.sources.insert("DVD".to_owned(), info);
        let rows = input_rows(&state, Some(&page()));
        let sources: Vec<KnownSource> = rows.iter().map(|row| row.source).collect();
        assert_eq!(sources, [SAT, CD, AUX2, KnownSource::Network]);
        let network = rows.last().expect("a row");
        assert_eq!(network.level, Some(-3));
        assert_eq!(network.editable, BTreeSet::from([InputField::Level]));
        let without_page = input_rows(&state, None);
        assert!(without_page.contains(network));
    }

    #[test]
    fn a_source_the_page_lists_is_not_shown_twice() {
        let mut page = page();
        page.sources.push(InputPageSource {
            source: Source::Known(KnownSource::Tuner),
            default_name: None,
            changeable: BTreeSet::from([InputField::Name]),
            input_modes: Vec::new(),
        });
        let mut state = state();
        let info = SourceInfo {
            level: Some(0),
            ..SourceInfo::default()
        };
        state.sources.insert("TUNER".to_owned(), info);
        assert_eq!(input_rows(&state, Some(&page)).len(), 4);
    }

    /// The X3600H reports its game input as `GAME`, which the Web Control page's index maps to
    /// `GAME1`: Apply would have sent `GAME1` lines the receiver does not know.
    #[test]
    fn the_x3600h_game_input_is_not_edited_under_game1() {
        let mut state = state();
        let game = source_mut(&mut state, SAT).clone();
        state.sources.insert("GAME".to_owned(), game);
        let mut page = page();
        page.sources.push(InputPageSource {
            source: Source::Known(KnownSource::Game1),
            ..page.sources[0].clone()
        });
        let rows = input_rows(&state, Some(&page));
        let game1 = rows
            .iter()
            .find(|row| row.source == KnownSource::Game1)
            .expect("the page's game row");
        assert!(game1.editable.is_empty(), "{:?}", game1.editable);
        assert_eq!(game1.read_only_reason, Some(Text::InputsSourceNotReported));
        let mut draft = InputDraft::new(rows);
        assert!(draft.set(KnownSource::Game1, InputValue::Level(2)).is_err());
    }

    /// The X3600H's front HDMI socket cannot be named in a command: leaving it gave no warning,
    /// though neither the window nor an undo can choose it again.
    #[test]
    fn leaving_the_front_hdmi_socket_warns_that_it_cannot_be_chosen_again() {
        let mut state = state();
        source_mut(&mut state, AUX2)
            .connectors
            .insert(ConnectorKind::Hdmi, Connector::FrontHdmi);
        let mut draft = InputDraft::new(input_rows(&state, Some(&page())));
        assert!(!draft.leaves_unsendable_value(AUX2));

        let hdmi = |connector| InputValue::Connector(ConnectorKind::Hdmi, connector);
        draft.set(AUX2, hdmi(Connector::Hdmi(6))).unwrap();
        draft.set(SAT, hdmi(Connector::Hdmi(6))).unwrap();

        assert!(draft.leaves_unsendable_value(AUX2));
        assert!(
            !draft.leaves_unsendable_value(SAT),
            "HDMI 1 can be chosen again"
        );
        draft.set(AUX2, hdmi(Connector::FrontHdmi)).unwrap();
        assert!(
            !draft.leaves_unsendable_value(AUX2),
            "back to the value read"
        );
    }

    #[test]
    fn an_edit_back_to_the_value_leaves_no_difference() {
        let mut draft = draft();
        draft.set(AUX2, InputValue::Level(3)).unwrap();
        assert_eq!(draft.changes_count(), 1);
        draft.set(AUX2, InputValue::Level(0)).unwrap();
        draft.set(CD, InputValue::Name(" CD ".to_owned())).unwrap();
        assert_eq!(draft.changes_count(), 0);
    }

    #[test]
    fn differences_come_in_the_fixed_order() {
        let mut draft = draft();
        draft.set(AUX2, InputValue::Level(2)).unwrap();
        draft
            .set(
                AUX2,
                InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(1)),
            )
            .unwrap();
        draft
            .set(CD, InputValue::Name("Player".to_owned()))
            .unwrap();
        draft.set(SAT, InputValue::Level(1)).unwrap();
        let fields: Vec<FieldKey> = draft
            .plan(&input_rows(&state(), Some(&page())))
            .actions
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(
            fields,
            [
                (CD, InputField::Name),
                (AUX2, InputField::Connector(ConnectorKind::Hdmi)),
                (SAT, InputField::Level),
                (AUX2, InputField::Level),
            ]
        );
    }

    #[test]
    fn a_value_changed_on_the_receiver_is_stale_and_not_sent() {
        let mut draft = draft();
        draft.set(AUX2, InputValue::Level(2)).unwrap();
        draft.set(CD, InputValue::Used(false)).unwrap();
        let mut now = state();
        source_mut(&mut now, AUX2).level = Some(-4);
        let plan = draft.plan(&input_rows(&now, Some(&page())));
        assert_eq!(plan.stale, [(AUX2, InputField::Level)]);
        assert_eq!(plan.actions.len(), 1);
    }

    #[test]
    fn a_connector_used_twice_names_the_other_source() {
        let mut draft = draft();
        draft
            .set(
                AUX2,
                InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(1)),
            )
            .unwrap();
        assert_eq!(draft.shared_with(AUX2, ConnectorKind::Hdmi), [SAT]);
        draft
            .set(
                AUX2,
                InputValue::Connector(ConnectorKind::Hdmi, Connector::Off),
            )
            .unwrap();
        assert!(draft.shared_with(AUX2, ConnectorKind::Hdmi).is_empty());
    }

    #[test]
    fn without_the_page_connectors_are_read_only() {
        let mut draft = InputDraft::new(input_rows(&state(), None));
        let connector = InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(1));
        assert_eq!(draft.set(AUX2, connector), Err(DraftProblem::NotEditable));
        assert!(draft.set(AUX2, InputValue::Level(1)).is_ok());
        // The page alone tells which modes a source may take.
        let mode = InputValue::InputMode(SourceInputMode::Hdmi);
        assert_eq!(draft.set(AUX2, mode), Err(DraftProblem::NotEditable));
    }

    #[test]
    fn only_measured_input_modes_can_be_chosen() {
        let rows = input_rows(&state(), Some(&page()));
        assert_eq!(
            rows[0].settable_modes,
            [SourceInputMode::Auto, SourceInputMode::Hdmi]
        );
    }

    #[test]
    fn a_name_over_the_limit_is_a_problem() {
        let mut draft = draft();
        draft
            .set(CD, InputValue::Name("ABCDEFGHIJKLMNOPQ".to_owned()))
            .unwrap();
        assert_eq!(
            draft.problems(),
            [(
                (CD, InputField::Name),
                DraftProblem::Name(SourceNameProblem::TooLong)
            )]
        );
    }

    #[test]
    fn a_change_the_receiver_did_not_take_is_reported() {
        let mut draft = draft();
        draft.set(AUX2, InputValue::Level(2)).unwrap();
        draft
            .set(CD, InputValue::Name("Player".to_owned()))
            .unwrap();
        let rows = input_rows(&state(), Some(&page()));
        let plan = draft.plan(&rows);
        let mut now = state();
        source_mut(&mut now, CD).name = Some("Player".to_owned());
        let current = input_rows(&now, Some(&page()));
        assert_eq!(
            InputDraft::not_taken(&plan.actions, &current),
            [(AUX2, InputField::Level)]
        );
    }

    /// A space typed after "CD" vanished: the draft dropped text equal to the name once trimmed.
    #[test]
    fn a_name_keeps_what_was_typed_while_editing() {
        let mut draft = draft();
        draft.set(CD, InputValue::Name("CD ".to_owned())).unwrap();
        assert_eq!(
            draft.value(CD, InputField::Name),
            Some(InputValue::Name("CD ".to_owned()))
        );
        assert_eq!(
            draft.changes_count(),
            0,
            "only spaces added: nothing to send"
        );
        assert!(
            draft
                .plan(&input_rows(&state(), Some(&page())))
                .actions
                .is_empty()
        );
        draft
            .set(CD, InputValue::Name("CD Player".to_owned()))
            .unwrap();
        assert_eq!(draft.changes_count(), 1);
        draft.set(CD, InputValue::Name("CD".to_owned())).unwrap();
        assert!(!draft.is_edited(CD, InputField::Name));
    }

    /// The "also on" note compared a new choice with the other rows' old values.
    #[test]
    fn shared_connectors_follow_the_edits_of_every_row() {
        let mut draft = draft();
        draft
            .set(
                AUX2,
                InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(1)),
            )
            .unwrap();
        assert_eq!(draft.shared_with(SAT, ConnectorKind::Hdmi), [AUX2]);
        assert_eq!(draft.shared_with(AUX2, ConnectorKind::Hdmi), [SAT]);
        draft
            .set(
                SAT,
                InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(6)),
            )
            .unwrap();
        assert!(
            draft.shared_with(SAT, ConnectorKind::Hdmi).is_empty(),
            "a swap"
        );
        assert!(draft.shared_with(AUX2, ConnectorKind::Hdmi).is_empty());
    }

    /// Without the page the window showed no connector column, although Telnet reported them.
    #[test]
    fn without_the_page_the_reported_connector_kinds_are_shown() {
        let rows = input_rows(&state(), None);
        assert_eq!(shown_columns(None, &rows), [ConnectorKind::Hdmi]);
        assert_eq!(shown_columns(Some(&page()), &rows), [ConnectorKind::Hdmi]);
    }
    /// While the receiver has not answered, its answer wakes the app: no frame of its own.
    #[test]
    fn apply_asks_for_frames_only_while_nothing_is_pending() {
        let rows = || input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows());
        assert!(!window.needs_frame(true, |_| false), "not applying");
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        window.apply(&rows());
        let sent = window.advance(&rows(), true, |_| false);
        assert_eq!(sent.len(), 1);
        assert!(
            window.needs_frame(true, |_| true),
            "the frame it was handed out in"
        );
        let _ = window.advance(&rows(), true, |_| true);
        assert!(
            !window.needs_frame(true, |_| true),
            "waiting for the answer"
        );
        assert!(window.needs_frame(true, |_| false), "answered");
    }

    #[test]
    fn an_apply_hands_its_history_batch_over_once_answered() {
        const BATCH: u64 = 7;
        let rows = || input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows());
        assert_eq!(window.history_batch(|| BATCH), None, "not applying");
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        window.apply(&rows());
        assert_eq!(window.history_batch(|| BATCH), Some(BATCH));
        assert_eq!(
            window.history_batch(|| BATCH + 1),
            Some(BATCH),
            "opened once"
        );
        assert_eq!(window.advance(&rows(), true, |_| false).len(), 1);
        let _ = window.advance(&rows(), true, |_| true);
        let _ = window.advance(&rows(), true, |_| true);
        assert!(window.take_ended_batches().is_empty(), "still unanswered");
        let _ = window.advance(&rows(), true, |_| false);
        assert_eq!(window.take_ended_batches(), vec![BATCH]);
        assert!(window.take_ended_batches().is_empty(), "handed over once");
    }

    #[test]
    fn closing_the_window_ends_its_apply() {
        const BATCH: u64 = 7;
        let rows = || input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows());
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        window.apply(&rows());
        let _ = window.history_batch(|| BATCH);
        window.end_apply();
        assert!(!window.is_applying());
        assert_eq!(window.take_ended_batches(), vec![BATCH]);
    }

    /// A window that applies new levels for AUX2 and CD and handed out the first, which the
    /// receiver answered.
    fn applying_two_levels() -> InputWindow {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows);
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
            draft.set(CD, InputValue::Level(2)).unwrap();
        }
        window.apply(&rows);
        assert_eq!(window.advance(&rows, true, |_| false).len(), 1);
        let _ = window.advance(&rows, true, |_| false);
        window
    }

    /// The Stop question holds the next change, and asks for no frames, until it is answered;
    /// "Wait" lets it go out.
    #[test]
    fn the_stop_question_holds_the_next_change() {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = applying_two_levels();
        assert!(!window.ask_to_close(), "Stop is asked first");
        assert_eq!(window.question, Some(InputQuestion::Stop));
        assert!(window.advance(&rows, true, |_| false).is_empty());
        assert!(!window.needs_frame(true, |_| false));
        window.question = None;
        assert!(window.needs_frame(true, |_| false));
        assert_eq!(
            window.advance(&rows, true, |_| false).len(),
            1,
            "the rest goes out"
        );
    }

    /// Offline, Apply holds the next change and asks for no frames; it goes out once online.
    #[test]
    fn apply_holds_the_next_change_while_offline() {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = applying_two_levels();
        assert!(window.advance(&rows, false, |_| false).is_empty());
        assert!(!window.needs_frame(false, |_| false));
        assert_eq!(window.advance(&rows, true, |_| false).len(), 1);
        assert!(window.notes.is_empty(), "{:?}", window.notes);
    }

    /// Stop sends nothing more, also once the question is gone.
    #[test]
    fn stop_sends_nothing_more() {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = applying_two_levels();
        assert!(!window.ask_to_close());
        window.stop();
        window.question = None;
        assert!(window.advance(&rows, true, |_| false).is_empty());
    }

    #[test]
    fn closing_asks_only_with_edits_or_while_applying() {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows);
        assert!(window.ask_to_close(), "nothing to lose");
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        assert!(!window.ask_to_close());
        assert_eq!(window.question, Some(InputQuestion::Discard));
    }

    #[test]
    fn closing_leaves_no_question_and_ends_apply() {
        let mut window = applying_two_levels();
        assert!(!window.ask_to_close());
        window.stop();
        window.close();
        assert_eq!(window.question, None);
        assert!(!window.is_applying());
    }

    fn set_aux2(value: InputValue) -> Action {
        Action::SetSourceValue {
            source: AUX2,
            value,
        }
    }

    fn hdmi(connector: Connector) -> InputValue {
        InputValue::Connector(ConnectorKind::Hdmi, connector)
    }

    /// The mode the receiver gives a source whose HDMI connector it lost (probe 2026-12-11).
    fn moved_mode() -> SourceInputMode {
        SourceInputMode::Other("ANA".to_owned())
    }

    /// A window that applies `edits` from the test state; the receiver answers every change.
    fn applying(edits: &[(KnownSource, InputValue)]) -> InputWindow {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows);
        if let Some(draft) = window.draft.as_mut() {
            for (source, value) in edits {
                draft.set(*source, value.clone()).unwrap();
            }
        }
        window.apply(&rows);
        window
    }

    /// Hands out Apply's next change against `now`, after the frame its predecessor went out in.
    fn next_change(window: &mut InputWindow, now: &ReceiverState) -> Vec<Action> {
        let rows = input_rows(now, Some(&page()));
        let _ = window.advance(&rows, true, |_| false);
        window.advance(&rows, true, |_| false)
    }

    /// Taking AUX2's HDMI connector away made the receiver move AUX2's input mode by itself;
    /// Apply then skipped the user's own mode as changed on the receiver.
    #[test]
    fn a_connector_and_mode_of_one_source_are_both_sent_and_nothing_is_marked() {
        let mode = InputValue::InputMode(SourceInputMode::Hdmi);
        let mut window = applying(&[(AUX2, hdmi(Connector::Off)), (AUX2, mode.clone())]);
        let rows = input_rows(&state(), Some(&page()));
        assert_eq!(
            window.advance(&rows, true, |_| false),
            [set_aux2(hdmi(Connector::Off))],
            "the connector first"
        );
        let mut now = state();
        let aux2 = source_mut(&mut now, AUX2);
        aux2.connectors.insert(ConnectorKind::Hdmi, Connector::Off);
        aux2.input_mode = Some(moved_mode());
        assert_eq!(next_change(&mut window, &now), [set_aux2(mode)]);
        source_mut(&mut now, AUX2).input_mode = Some(SourceInputMode::Hdmi);
        assert!(next_change(&mut window, &now).is_empty());
        assert!(!window.is_applying());
        assert!(window.notes.is_empty(), "{:?}", window.notes);
    }

    /// After the apply's own connector the receiver may already hold the mode the user chose.
    /// Apply dropped that mode, so the history never listed it and its undo lost the mode the
    /// source had before; the model decides whether it goes out and lists it either way.
    #[test]
    fn a_mode_the_receiver_took_on_after_the_own_connector_still_goes_to_the_model() {
        let mode = InputValue::InputMode(SourceInputMode::Hdmi);
        let mut window = applying(&[(AUX2, hdmi(Connector::Off)), (AUX2, mode.clone())]);
        let rows = input_rows(&state(), Some(&page()));
        assert_eq!(
            window.advance(&rows, true, |_| false).len(),
            1,
            "the connector"
        );
        let mut now = state();
        let aux2 = source_mut(&mut now, AUX2);
        aux2.connectors.insert(ConnectorKind::Hdmi, Connector::Off);
        aux2.input_mode = Some(SourceInputMode::Hdmi);
        assert_eq!(next_change(&mut window, &now), [set_aux2(mode)]);
        assert!(next_change(&mut window, &now).is_empty());
        assert!(!window.is_applying());
        assert!(window.notes.is_empty(), "{:?}", window.notes);
    }

    /// Another control changing an input mode stays a change on the receiver, unless this
    /// apply's own connector write of that source came first and found the mode unchanged.
    #[test]
    fn an_input_mode_changed_by_another_control_during_apply_is_still_skipped() {
        let mode = InputValue::InputMode(SourceInputMode::Hdmi);
        let changed_on_receiver =
            BTreeMap::from([((AUX2, InputField::InputMode), InputNote::ChangedOnReceiver)]);

        // No connector of AUX2 in the apply: CD's connector goes first.
        let mut window = applying(&[(CD, hdmi(Connector::Hdmi(1))), (AUX2, mode.clone())]);
        let rows = input_rows(&state(), Some(&page()));
        assert_eq!(
            window.advance(&rows, true, |_| false).len(),
            1,
            "CD's connector"
        );
        let mut now = state();
        source_mut(&mut now, CD)
            .connectors
            .insert(ConnectorKind::Hdmi, Connector::Hdmi(1));
        source_mut(&mut now, AUX2).input_mode = Some(moved_mode());
        assert!(next_change(&mut window, &now).is_empty(), "not sent");
        assert_eq!(window.notes, changed_on_receiver);

        // The mode changed before the apply's own connector of AUX2 went out.
        let mut window = applying(&[
            (CD, InputValue::Name("Player".to_owned())),
            (AUX2, hdmi(Connector::Off)),
            (AUX2, mode),
        ]);
        assert_eq!(window.advance(&rows, true, |_| false).len(), 1, "CD's name");
        let mut now = state();
        source_mut(&mut now, CD).name = Some("Player".to_owned());
        source_mut(&mut now, AUX2).input_mode = Some(SourceInputMode::Earc);
        assert_eq!(
            next_change(&mut window, &now),
            [set_aux2(hdmi(Connector::Off))]
        );
        source_mut(&mut now, AUX2)
            .connectors
            .insert(ConnectorKind::Hdmi, Connector::Off);
        assert!(next_change(&mut window, &now).is_empty(), "not sent");
        assert_eq!(window.notes, changed_on_receiver);
    }

    /// The rows of a read that left `unanswered` unanswered.
    fn rows_without(state: &ReceiverState, unanswered: &[QueryTarget]) -> Vec<InputRow> {
        let read = InputSetupRead {
            page: Some(page()),
            answered: denon_core::SOURCE_SETUP_LISTS
                .into_iter()
                .filter(|list| !unanswered.contains(list))
                .collect(),
        };
        read_rows(state, &read)
    }

    #[test]
    fn a_partly_answered_read_marks_the_fields_of_its_unanswered_lists_only() {
        let rows = rows_without(&state(), &[QueryTarget::SourceLevels]);
        assert!(
            rows.iter()
                .all(|row| row.unread == BTreeSet::from([InputField::Level]))
        );
        let mut draft = InputDraft::new(rows);
        assert_eq!(
            draft.set(AUX2, InputValue::Level(2)),
            Err(DraftProblem::NotEditable)
        );
        assert!(draft.set(AUX2, InputValue::Used(false)).is_ok());
        let full = rows_without(&state(), &[]);
        assert!(full.iter().all(|row| row.unread.is_empty()), "all answered");
        assert_eq!(full, input_rows(&state(), Some(&page())));
    }

    /// A window with a level edit for AUX2, then a read that left the levels unanswered and,
    /// as after a reconnect, without the levels.
    fn held_level() -> InputWindow {
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &input_rows(&state(), Some(&page())));
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        let mut emptied = state();
        for info in emptied.sources.values_mut() {
            info.level = None;
        }
        window.follow(2, &rows_without(&emptied, &[QueryTarget::SourceLevels]));
        window
    }

    #[test]
    fn an_edit_of_an_unanswered_list_is_held_with_a_note_and_not_sent() {
        let mut window = held_level();
        assert_eq!(
            window.notes,
            BTreeMap::from([((AUX2, InputField::Level), InputNote::CannotBeChecked)])
        );
        let draft = window.draft.as_ref().expect("a draft");
        assert_eq!(draft.changes_count(), 1);
        let mut emptied = state();
        for info in emptied.sources.values_mut() {
            info.level = None;
        }
        let current = rows_without(&emptied, &[QueryTarget::SourceLevels]);
        assert_eq!(draft.plan(&current).unchecked, [(AUX2, InputField::Level)]);
        window.apply(&current);
        assert!(
            window.advance(&current, true, |_| false).is_empty(),
            "not sent"
        );
        assert!(!window.is_applying());
        assert_eq!(
            window.draft.as_ref().map(InputDraft::changes_count),
            Some(1),
            "still held after Apply"
        );
    }

    /// Apply is offered while it sends a change or reports one the receiver made meanwhile,
    /// not when every change is held.
    #[test]
    fn apply_is_offered_only_with_a_change_to_send_or_report() {
        let window = held_level();
        let mut emptied = state();
        for info in emptied.sources.values_mut() {
            info.level = None;
        }
        let held = rows_without(&emptied, &[QueryTarget::SourceLevels]);
        assert!(!window.can_apply(&held, true), "every change held");
        let rows = input_rows(&state(), Some(&page()));
        let mut window = applying(&[]);
        window.end_apply();
        assert!(!window.can_apply(&rows, true), "no change");
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        assert!(window.can_apply(&rows, true));
        assert!(!window.can_apply(&rows, false), "offline");
        let mut changed = state();
        source_mut(&mut changed, AUX2).level = Some(-4);
        let changed = input_rows(&changed, Some(&page()));
        assert!(window.can_apply(&changed, true), "reports the change");
    }

    /// The button's own read replaces what the window shows, but not its draft.
    #[test]
    fn read_again_owns_only_newer_answers_and_keeps_the_draft() {
        let mut window = held_level();
        assert!(window.owns(2));
        window.read_again(2);
        assert!(!window.owns(2), "the old answer is not the new read's");
        assert!(window.owns(3));
        assert_eq!(
            window.draft.as_ref().map(InputDraft::changes_count),
            Some(1),
            "draft kept"
        );
        window.follow(3, &input_rows(&state(), Some(&page())));
        let draft = window.draft.as_ref().expect("a draft");
        assert_eq!(
            draft
                .plan(&input_rows(&state(), Some(&page())))
                .actions
                .len(),
            1
        );
    }

    #[test]
    fn read_again_is_off_while_applying_asking_or_offline() {
        let rows = input_rows(&state(), Some(&page()));
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &rows);
        assert!(window.can_read_again(true));
        assert!(!window.can_read_again(false), "offline");
        window.question = Some(InputQuestion::Discard);
        assert!(!window.can_read_again(true), "question open");
        window.question = None;
        let window = applying(&[(AUX2, InputValue::Level(2))]);
        assert!(!window.can_read_again(true), "applying");
    }

    #[test]
    fn a_held_edit_is_checked_against_the_value_it_was_made_against() {
        let mut window = held_level();
        window.follow(3, &input_rows(&state(), Some(&page())));
        assert!(window.notes.is_empty(), "{:?}", window.notes);
        let draft = window.draft.as_ref().expect("a draft");
        assert_eq!(
            draft
                .plan(&input_rows(&state(), Some(&page())))
                .actions
                .len(),
            1
        );
        let mut window = held_level();
        let mut changed = state();
        source_mut(&mut changed, AUX2).level = Some(-4);
        window.follow(3, &input_rows(&changed, Some(&page())));
        assert_eq!(
            window.notes,
            BTreeMap::from([((AUX2, InputField::Level), InputNote::ChangedOnReceiver)])
        );
        assert_eq!(
            window.draft.as_ref().map(InputDraft::changes_count),
            Some(0)
        );
    }

    /// A read without the names and without the page lists no source: the edit of one is held
    /// on the row it was made on, every field of it unread.
    #[test]
    fn an_edit_of_a_source_the_read_did_not_list_is_held() {
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &input_rows(&state(), None));
        if let Some(draft) = window.draft.as_mut() {
            draft.set(AUX2, InputValue::Level(2)).unwrap();
        }
        window.follow(2, &[]);
        assert_eq!(
            window.notes,
            BTreeMap::from([((AUX2, InputField::Level), InputNote::CannotBeChecked)])
        );
        let draft = window.draft.as_ref().expect("a draft");
        assert_eq!(draft.rows().len(), 1);
        assert!(!draft.rows()[0].is_read(InputField::Name));
    }

    /// An unread connector is not known: it names no other source as sharing it.
    #[test]
    fn an_unread_connector_is_shared_with_no_one() {
        let mut both_on_one = state();
        source_mut(&mut both_on_one, AUX2)
            .connectors
            .insert(ConnectorKind::Hdmi, Connector::Hdmi(1));
        let read = InputDraft::new(rows_without(&both_on_one, &[]));
        assert_eq!(read.shared_with(SAT, ConnectorKind::Hdmi), [AUX2]);
        let unread = InputDraft::new(rows_without(
            &both_on_one,
            &[QueryTarget::SourceConnectors(ConnectorKind::Hdmi)],
        ));
        assert!(unread.shared_with(SAT, ConnectorKind::Hdmi).is_empty());
    }

    /// Choosing a connector that a source without a row uses warns before it is applied.
    #[test]
    fn an_edit_onto_the_connector_of_a_source_without_a_row_names_it() {
        let mut state = state();
        let mut dvd = source_mut(&mut state, AUX2).clone();
        dvd.connectors
            .insert(ConnectorKind::Hdmi, Connector::Hdmi(2));
        state.sources.insert("DVD".to_owned(), dvd);
        let mut draft = draft();
        let shared = |draft: &InputDraft| draft.shared_without_row(&state, CD, ConnectorKind::Hdmi);
        assert!(shared(&draft).is_empty());
        let hdmi = |connector| InputValue::Connector(ConnectorKind::Hdmi, connector);
        draft.set(CD, hdmi(Connector::Hdmi(2))).unwrap();
        assert_eq!(shared(&draft), ["DVD"]);
        draft.set(CD, hdmi(Connector::Hdmi(1))).unwrap();
        assert!(shared(&draft).is_empty());
    }

    /// The receiver's names as the page gives them, with AUX2 renamed to "Player".
    fn renamed() -> ReceiverState {
        let mut state = state();
        source_mut(&mut state, SAT).name = Some(SAT.token().to_owned());
        source_mut(&mut state, AUX2).name = Some("Player".to_owned());
        state
    }

    /// A window that has its draft from read 1 and sent the reset after it.
    fn reset_window(defaults: InputDefaults) -> InputWindow {
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &input_rows(&renamed(), Some(&page())));
        window.reset_sent(defaults, 1);
        window
    }

    /// A name reset that left a name unchanged looked like a success.
    #[test]
    fn an_ignored_name_reset_is_reported() {
        let mut window = reset_window(InputDefaults::Names);
        window.follow(2, &input_rows(&renamed(), Some(&page())));
        assert_eq!(
            window.notes,
            BTreeMap::from([((AUX2, InputField::Name), InputNote::NotReset)])
        );
    }

    #[test]
    fn a_partial_name_reset_marks_only_the_names_left() {
        let mut state = renamed();
        source_mut(&mut state, CD).name = Some("Turntable".to_owned());
        let mut window = InputWindow::opened_after(0);
        window.follow(1, &input_rows(&state, Some(&page())));
        window.reset_sent(InputDefaults::Names, 1);
        source_mut(&mut state, CD).name = Some(CD.token().to_owned());
        window.follow(2, &input_rows(&state, Some(&page())));
        assert_eq!(
            window.notes,
            BTreeMap::from([((AUX2, InputField::Name), InputNote::NotReset)])
        );
    }

    #[test]
    fn a_name_reset_to_the_factory_names_leaves_no_note() {
        let mut window = reset_window(InputDefaults::Names);
        let mut state = renamed();
        source_mut(&mut state, AUX2).name = Some(format!("{:<16}", AUX2.token()));
        window.follow(2, &input_rows(&state, Some(&page())));
        assert!(window.notes.is_empty(), "{:?}", window.notes);
        assert_eq!(window.unverified_reset, None);
    }

    /// A read that began before the reset shows the names before it.
    #[test]
    fn only_the_read_after_the_reset_is_checked() {
        let mut window = reset_window(InputDefaults::Names);
        window.follow(1, &input_rows(&renamed(), Some(&page())));
        assert!(window.notes.is_empty());
        window.follow(2, &input_rows(&renamed(), Some(&page())));
        assert_eq!(window.notes.len(), 1);
        window.follow(3, &input_rows(&renamed(), Some(&page())));
        assert!(window.notes.is_empty(), "checked once");
    }

    /// The page with the receiver's own names could not be read after a name reset: no name was
    /// marked and nothing said the reset went unchecked.
    #[test]
    fn a_name_reset_without_the_page_is_reported_as_unverified() {
        let mut window = reset_window(InputDefaults::Names);
        window.follow(2, &input_rows(&renamed(), None));
        assert!(window.notes.is_empty());
        assert_eq!(window.unverified_reset, Some(InputDefaults::Names));
    }

    /// The read after a name reset left the names unanswered: the names known before were taken
    /// as the receiver's answer and marked "not reset".
    #[test]
    fn a_name_reset_whose_read_left_the_names_unanswered_is_not_checked() {
        let mut window = reset_window(InputDefaults::Names);
        window.follow(2, &rows_without(&renamed(), &[QueryTarget::SourceNames]));
        assert!(
            window
                .notes
                .values()
                .all(|note| *note == InputNote::ResetUnverifiable),
            "{:?}",
            window.notes
        );
        assert_eq!(window.notes.len(), 3);
    }

    /// The factory connectors are not known, so the read after the reset cannot confirm it.
    #[test]
    fn an_assignment_reset_is_reported_as_unverified() {
        let mut window = reset_window(InputDefaults::Assignment);
        window.follow(2, &input_rows(&renamed(), Some(&page())));
        assert_eq!(window.unverified_reset, Some(InputDefaults::Assignment));
        assert!(window.notes.is_empty());
        window.follow(3, &input_rows(&renamed(), Some(&page())));
        assert_eq!(window.unverified_reset, None, "until the next read");
    }

    /// After a reconnect the Web Control page can be missing: the connector and the mode are held,
    /// the name goes out. Once it was applied the held edits were gone without a word.
    #[test]
    fn applying_a_name_keeps_the_held_connector_and_mode() {
        let mut state = state();
        let mut window = InputWindow::default();
        window.follow(1, &input_rows(&state, Some(&page())));
        let connector = InputValue::Connector(ConnectorKind::Hdmi, Connector::Off);
        let mode = InputValue::InputMode(SourceInputMode::Hdmi);
        let name = InputValue::Name("Radio".to_owned());
        let edits = [connector.clone(), mode.clone(), name];
        let draft = window.draft.as_mut().unwrap();
        for value in edits {
            draft.set(AUX2, value).unwrap();
        }
        window.follow(2, &input_rows(&state, None));

        window.apply(&input_rows(&state, None));
        let sent = window.advance(&input_rows(&state, None), true, |_| false);
        assert_eq!(sent.len(), 1, "only the name: {sent:?}");
        source_mut(&mut state, AUX2).name = Some("Radio".to_owned());
        let current = input_rows(&state, None);
        while window.is_applying() {
            assert!(window.advance(&current, true, |_| false).is_empty());
        }

        let kept = [connector, mode];
        let draft = window.draft.as_ref().unwrap();
        assert_eq!(draft.changes_count(), kept.len());
        window.follow(3, &input_rows(&state, Some(&page())));
        let current = input_rows(&state, Some(&page()));
        let plan = window.draft.as_ref().unwrap().plan(&current);
        let ready: Vec<Action> = plan.actions.into_iter().map(|(_, action)| action).collect();
        let expected = kept.map(|value| Action::SetSourceValue {
            source: AUX2,
            value,
        });
        assert_eq!(ready, expected);
    }
}
