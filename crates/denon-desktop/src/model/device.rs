//! The mirror of one receiver: what the UI shows, whether it may send, and what is awaiting a
//! confirmation. Time is passed in as plain seconds so nothing here depends on a window.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::RangeInclusive;
use std::time::{Duration, SystemTime};

use denon_core::{
    Capabilities, Changed, Command, ConnectionState, Connector, DeviceDetail, DeviceDetailKind,
    DiracSlot, DistanceUnit, EqualizerSpeakers, EqualizerTarget, Error, Event, HEOS_REPLY_DEADLINE,
    HdmiOffered, HdmiRead, HdmiTest, Identity, InputSetupRead, KnownSoundMode,
    KnownSoundModeCategory, KnownSource, LibrarySection, MAXIMUM_QUIET_DECIBELS,
    MAXIMUM_SET_DECIBELS, PlayState, Progress, QUICK_SELECT_SLOTS, QueryTarget, QuietRefusal,
    ReceiverState, SetupQuery, SetupValue, SetupValueKind, Snapshot, SoundMode, SoundModeCategory,
    SoundModeMenu, Source, SpeakerCurves, SpeakerPreset, SpeakerSetupRead, Volume, VolumeThrottle,
    Zone, Zone2Channel, Zone2Setting, Zone2Settings, all_zone_stereo_runs, check_cable_test,
    check_hdmi_test, graphic_eq_refusal, is_all_zone_stereo_mode, is_asked_about,
    is_directly_settable, menu_matches_sound_mode, menu_sound_mode, selection_deadline,
    significant_identifier, takes_channel_levels, waits_behind_all_zone_stereo,
    waits_behind_source,
};

use super::action::{
    Action, ControlId, Origin, Outcome, Refusal, is_selectable_source, to_command,
};
use super::cover::CoverCache;
use super::graphic_eq;
use super::hdmi::PeriodicRead;
use super::hdmi_diagnostics::HdmiDiagnostics;
use super::history::{
    Change, DecidedValues, EntryKind, History, HistoryRow, UndoPlan, is_reversible,
    is_speaker_setup, is_up_to_date, other_source, other_speaker_setup, takes_ctrl_z, undo_now,
};
use super::history_values::{
    ALL_ZONE_STEREO, GroupKey, Reported, Restore, group_key, is_of_the_graphic_eq, kept_per_source,
    moved_by, moves_others, records, reported, restore_for, sent_value, source_restore,
};
use super::inputs::{FieldKey, InputValue, field_list, moved_by_write, source_row};
use super::library::LibraryView;
use super::library_pictures::LibraryPictures;
use super::overview_cards::Card;
use super::pending::{
    HELD_SOURCE_PENDING_TIMEOUT_SECONDS, PENDING_TIMEOUT_SECONDS, PendingRequests, RequestId,
    SWITCH_PENDING_TIMEOUT_SECONDS,
};
use super::progress::{ProgressAnchor, ToldPosition};
use super::queue::queue_content_revision;
use super::remote::{RemoteAvailability, availability, sends_to_the_menu};
use super::setup_overview::{OverviewSection, SetupOverview};
use super::setup_values;
use super::sources::SourcesView;
use super::speaker_setup::is_speaker_list;
use super::window_reads::{WindowRead, WindowReads};
use crate::appearance::VolumeScale;
use crate::text::{Language, Text, tr};

/// A HEOS request on a one-shot link waits for up to three HEOS replies (the player list, now
/// playing before a skip, the command), each bounded by the core's reply deadline. A library
/// request may first wait for the source switch's answer, which `SWITCH_PENDING_TIMEOUT_SECONDS`
/// covers.
const HEOS_REPLIES_PER_REQUEST: f64 = 3.0;
const HEOS_TIMEOUT_SECONDS: f64 =
    SWITCH_PENDING_TIMEOUT_SECONDS + HEOS_REPLIES_PER_REQUEST * HEOS_REPLY_DEADLINE.as_secs_f64();
/// How often the shown HEOS position moves on while playing.
const PROGRESS_STEP_SECONDS: f64 = 1.0;
const SPEAKER_PRESET: ControlId = ControlId::DeviceDetail(DeviceDetailKind::SpeakerPreset);
/// The controls whose switch loads another speaker setup.
const SPEAKER_SETUP_SWITCHES: [ControlId; 2] = [SPEAKER_PRESET, ControlId::Dirac];
/// How long after an apply or undo ended a source's input mode its own connector write moved
/// may still arrive: the receiver reports it after the connector's echo (about 0.1 s later,
/// probe 2026-12-13). A later change of that mode is someone else's.
const OWN_WRITE_FOLLOW_UP_SECONDS: f64 = 1.0;
/// How long after the main zone's source changed the values the receiver keeps per source may
/// still be the old source's: its Dirac slot came up to 1.6 s after the source (recordings
/// 2026-12-15 and 2026-12-16).
const SOURCE_FOLLOW_UP_SECONDS: f64 = 2.5;

/// How a device is shown at a glance, derived from the connection and the whole-receiver
/// power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceStatus {
    /// Online and controllable.
    Online,
    /// Online with the whole receiver in standby; the controls stay usable.
    Standby,
    /// Opening the connection: not yet controllable.
    Connecting,
    /// Connected, reading the receiver's state: not yet controllable.
    Synchronising,
    /// Disconnected or waiting to retry.
    Offline,
}

/// One entry of a source menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceChoice {
    pub token: String,
    pub name: String,
    /// Whether choosing it can be sent; the menu shows the others greyed out.
    pub sendable: bool,
}

impl SourceChoice {
    pub fn new(token: &str, name: String) -> Self {
        Self {
            token: token.to_owned(),
            name,
            sendable: is_selectable_source(token),
        }
    }
}

/// The last problem worth telling the user about.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// The receiver or the guard rejected the request.
    Refused(Refusal),
    /// The receiver did not echo the request in time.
    Unconfirmed,
    /// The receiver did not take a source or speaker preset switch although the zone is on.
    SwitchNotTaken,
    /// The receiver did not echo a Dirac slot set although the main zone is on.
    DiracNotTaken,
    /// The connection was down or shut down.
    Unreachable,
    /// Ctrl+Z was pressed while the receiver still had to answer; ends with that wait.
    UndoWaiting,
    /// Ctrl+Z was pressed while the newest change cannot be taken back, for the reason its row in
    /// the history names; ends once it can, or with the next change.
    UndoBlocked(Text),
    /// After connecting, another receiver than before answered at the address, so the history of
    /// the one before was dropped.
    OtherReceiver,
    /// HEOS did not answer while the receiver itself is connected.
    HeosSilent,
    /// HEOS stopped playing, with its own words for the reason if it gave one.
    PlaybackStopped(Option<String>),
}

impl Notice {
    /// The message shown to the user; the raw error text goes to the log only.
    pub fn text(&self) -> Text {
        match self {
            Self::Refused(Refusal::Quiet(
                QuietRefusal::AboveQuiet | QuietRefusal::StepWouldPassQuiet { .. },
            )) => Text::NoticeAboveQuiet,
            Self::Refused(Refusal::Quiet(QuietRefusal::UnknownVolume)) => Text::NoticeUnknownVolume,
            Self::Refused(Refusal::OutOfRange) => Text::NoticeOutOfRange,
            Self::Refused(Refusal::DeviceReported) => Text::NoticeDeviceReported,
            Self::Refused(Refusal::Unsupported) => Text::NoticeUnsupported,
            Self::Refused(Refusal::SignedOut) => Text::SignInHeos,
            Self::Refused(Refusal::FavouriteMoved) => Text::NoticeFavouriteMoved,
            Self::Refused(Refusal::QueueChanged) => Text::QueueChanged,
            Self::Refused(Refusal::Zone2Off) => Text::HistoryReasonZone2Off,
            Self::Refused(Refusal::NotNow(reason)) => *reason,
            Self::Refused(Refusal::Other) => Text::NoticeFailed,
            Self::Unconfirmed => Text::ReceiverDidNotConfirm,
            Self::SwitchNotTaken => Text::ReceiverDidNotSwitch,
            Self::DiracNotTaken => Text::ReceiverDidNotTakeDirac,
            Self::Unreachable => Text::NoticeUnreachable,
            Self::UndoWaiting => Text::HistoryUndoWaiting,
            Self::UndoBlocked(reason) => *reason,
            Self::OtherReceiver => Text::NoticeOtherReceiver,
            Self::HeosSilent => Text::NoticeHeosSilent,
            Self::PlaybackStopped(_) => Text::NoticePlaybackStopped,
        }
    }
}

/// The speaker setup read that was asked for; the values arrive in the receiver state,
/// this holds what only the Web Control distances page tells.
#[derive(Debug, Clone, PartialEq)]
pub enum SpeakerSetupDetails {
    Reading,
    Read(SpeakerSetupRead),
    Failed,
}

/// The Inputs window's read; the values arrive in the receiver state.
#[derive(Debug, Clone, PartialEq)]
pub enum InputSetupDetails {
    Reading,
    Read(InputSetupRead),
    Failed,
}

/// The Dirac slot read that was asked for.
#[derive(Debug, Clone, PartialEq)]
pub enum DiracDetails {
    Reading,
    Read(Vec<DiracSlot>),
    /// The receiver's Dirac service answered without its slot list.
    Missing,
    Failed,
}

impl DiracDetails {
    pub fn from_error(error: &Error) -> Self {
        match error {
            Error::DiracSlotsMissing => Self::Missing,
            _ => Self::Failed,
        }
    }
}

/// A sent change, kept until its answer files it in the history.
#[derive(Debug, Clone)]
struct Recording {
    /// Without its after: that is read once the receiver confirmed.
    change: Change,
    origin: Origin,
    clock: String,
}

/// A filed change whose after only the receiver's report tells (a step), answered before that
/// report arrived: results and state events reach the model in either order.
#[derive(Debug, Clone)]
struct AwaitedAfter {
    entry: u64,
    key: GroupKey,
    before: Option<Reported>,
}

/// A source field an own write of an ended apply or undo may still move, by the receiver's
/// report that follows that write's echo; see `settle_own_writes`.
#[derive(Debug, Clone)]
struct AwaitedMove {
    /// The apply's or undo's entry.
    entry: u64,
    key: FieldKey,
    /// The field's value right before the own write.
    before: Option<InputValue>,
    /// Set by the first tick after the apply or undo ended: an answer may come long after the
    /// last tick.
    until: Option<f64>,
}

/// The MAC address and serial number the receiver reported, kept across connections: each
/// connection starts without them.
#[derive(Debug, Clone, Default)]
struct KnownIdentity {
    mac: Option<String>,
    serial: Option<String>,
}

impl KnownIdentity {
    /// Whether `identity` is surely another receiver: a MAC address or serial number known on
    /// both sides differs. A value not known on one side says nothing.
    fn is_other(&self, identity: &Identity) -> bool {
        let differs = |known: &Option<String>, reported: &Option<String>| {
            known
                .as_deref()
                .zip(reported.as_deref())
                .is_some_and(|(known, reported)| !same_identifier(known, reported))
        };
        differs(&self.mac, &identity.mac) || differs(&self.serial, &identity.serial)
    }

    fn learn(&mut self, identity: &Identity) {
        if identity.mac.is_some() {
            self.mac.clone_from(&identity.mac);
        }
        if identity.serial.is_some() {
            self.serial.clone_from(&identity.serial);
        }
    }
}

/// A history and the HDMI test results with the identity of the receiver they were made on, handed
/// from one model to the one that replaces it after a restart: a new model knows no identity, and
/// would take another receiver answering first for the one the history belongs to.
#[derive(Debug)]
pub struct ReceiverHistory {
    history: History,
    hdmi_diagnostics: HdmiDiagnostics,
    identity: KnownIdentity,
}

fn same_identifier(one: &str, other: &str) -> bool {
    significant_identifier(one) == significant_identifier(other)
}

/// The main zone's source changed a moment ago, whoever changed it: the values the receiver keeps
/// per source (`kept_per_source`) may still be the ones of the source before.
#[derive(Debug, Clone, Copy, Default)]
struct SourceFollowUp {
    /// Set by the first tick after the change, as events carry no time.
    until: Option<f64>,
    /// The new source's Dirac slot arrived. One equal to the old source's is not reported as a
    /// change, so this may stay unset until the end; see `dirac_slot_arrived`.
    dirac_reported: bool,
}

/// A value sent whose report is still to come. The core hands a result over on another path
/// than the event with the receiver's new value, so a confirmation can arrive a frame before
/// that report: only the report, a failure or the end of the wait for it ends the value.
#[derive(Debug, Clone, Copy)]
struct AwaitedReport<T> {
    request: RequestId,
    value: T,
    /// When the report would have come by; also the request's own timeout.
    ends_at: f64,
    confirmed: bool,
}

impl<T> AwaitedReport<T> {
    fn new(request: RequestId, value: T, ends_at: f64) -> Self {
        Self {
            request,
            value,
            ends_at,
            confirmed: false,
        }
    }

    fn given_up(&self, now: f64) -> bool {
        now >= self.ends_at
    }
}

/// A jump on its way; over once the playback counts another jump or plays another title.
#[derive(Debug, Clone, Copy)]
struct SentSeek {
    position: Duration,
    title: u64,
    jumps_before: u64,
}

/// An undo under way: its actions go out one after another, each once the previous one is
/// confirmed, as a change of steps waits for each confirmation.
#[derive(Debug, Clone)]
struct UndoRun {
    /// The entry taken back.
    entry: u64,
    /// The history batch the confirmed actions are filed in, as one undo entry.
    batch: u64,
    in_flight: Option<(RequestId, Action)>,
    left: VecDeque<Action>,
    decided: DecidedValues,
    /// The changes whose first action went out: their later steps follow the undo's own value.
    started: Vec<GroupKey>,
    /// Until when the next action waits for the receiver to move its field after an earlier
    /// write of this undo; see `waits_for_own_move`.
    move_awaited_until: Option<f64>,
}

/// The newest curve asked for while an earlier one for the same target is on its way.
#[derive(Debug, Clone)]
struct WaitingCurve {
    curves: SpeakerCurves,
    clock: String,
}

/// The read of one setup value; `answered` stays `None` while it is under way.
#[derive(Debug, Clone, Copy)]
struct SetupValueRead {
    number: u64,
    answered: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct DeviceModel {
    pub name: String,
    /// Read on demand only: per-channel data is not part of the receiver state.
    pub dirac_details: Option<DiracDetails>,
    /// Read on demand only, like the Dirac details.
    pub speaker_setup_details: Option<SpeakerSetupDetails>,
    /// Read when the Inputs window opens; see `start_input_setup_read`.
    input_setup: Option<InputSetupDetails>,
    input_setup_reads: u64,
    input_setup_answered: u64,
    setup_value_reads: u64,
    /// The last read of each setup value an undo reads, until that undo ended: the next undo can
    /// read another value while the one before is on its way.
    setup_value_read: BTreeMap<SetupValueKind, SetupValueRead>,
    /// A reconnect emptied the source lists of a read input setup; see
    /// `take_input_setup_reread`.
    input_setup_reread: bool,
    /// A reconnect emptied a speaker setup that was read; see `take_speaker_setup_reread`.
    speaker_setup_reread: bool,
    /// The number of speaker setup reads started; see `start_speaker_setup_read`.
    speaker_setup_reads: u64,
    /// The number of speaker preset and Dirac slot switches the receiver reported: each loads
    /// another speaker setup.
    speaker_setup_switches: u64,
    /// `speaker_setup_switches` when the last speaker setup read started, and whether a preset
    /// or Dirac slot switch was on its way then; see `setup_read_current`.
    speaker_read_switches: u64,
    speaker_read_during_switch: bool,
    /// The graphic EQ window's reads; nothing is read while it is closed. Whether the receiver
    /// keeps the curves per source, speaker preset or Dirac slot was not measured, so each switch
    /// of them makes the curves read before doubtful.
    curve_reads: WindowReads,
    /// The curves sent until the receiver reports them; see `speaker_curves`.
    sent_curves: BTreeMap<EqualizerTarget, AwaitedReport<SpeakerCurves>>,
    waiting_curves: BTreeMap<EqualizerTarget, WaitingCurve>,
    /// The reads of the HDMI diagnostics' window and the tests run in it.
    pub hdmi_diagnostics: HdmiDiagnostics,
    /// The overview window's reads; nothing is read while it is closed.
    pub setup_overview: SetupOverview,
    /// Read on demand only; `None` while the library window is closed.
    pub library: Option<LibraryView>,
    /// The library window's Sources tab; `None` while it is not shown.
    pub sources: Option<SourcesView>,
    /// The pending request that changes the favourites; its success re-reads a shown list.
    favourites_change: Option<RequestId>,
    /// Queue requests answered with the revision whose snapshot ends their wait.
    queue_waits: Vec<(RequestId, u64)>,
    /// The pending page load: its refusal is logged, not shown.
    queue_load: Option<RequestId>,
    /// The queue revision a page load was refused at; loading is offered again once the queue
    /// changes, so a page HEOS keeps refusing is not asked for every frame.
    queue_load_refused_at: Option<u64>,
    /// Changes whenever a HEOS playback session may have ended. Revisions are unique across
    /// sessions, but the one an ended session answered with may never be shown: until the next
    /// session starts, no queue is.
    queue_session: u64,
    /// The session each queue request was made in, until its answer arrives.
    queue_request_sessions: BTreeMap<RequestId, u64>,
    library_reread: bool,
    /// The covers of the titles shown, by URL.
    pub covers: CoverCache,
    /// The pictures beside the library entries.
    pub library_pictures: LibraryPictures,
    pub connection: ConnectionState,
    /// Always the receiver's own report; a control shows this, never what was clicked, except
    /// the volume slider, which shows `volume_intent` while a volume is on its way.
    pub state: ReceiverState,
    pub capabilities: Option<Capabilities>,
    /// The core still reads the speaker map on this connection.
    pub speaker_map_expected: bool,
    /// How the core's HDMI reads of this connection went.
    pub hdmi_read: HdmiRead,
    hdmi_periodic: PeriodicRead,
    /// One per query of the setup menu values, so a value shown later is read at once.
    setup_periodic: BTreeMap<SetupQuery, PeriodicRead>,
    pending: PendingRequests,
    throttles: BTreeMap<Zone, VolumeThrottle>,
    /// The newest absolute volume sent per zone until the receiver reports it; see
    /// `volume_intent`.
    sent_volumes: BTreeMap<Zone, AwaitedReport<f32>>,
    /// The newest request of each control that moves other values too (`moves_others`) or loads
    /// another speaker setup, with the value its report will show when the action tells it; see
    /// `may_still_move`.
    own_switches: BTreeMap<ControlId, AwaitedReport<Option<Reported>>>,
    source_follow_up: Option<SourceFollowUp>,
    /// The core's mark `Snapshot::dirac_slot_awaited`: the speaker setup a write would land in
    /// is unknown. Unlike `source_follow_up` without a time limit, as the shown values may still
    /// be the old slot's whenever the new one arrives.
    new_dirac_slot_awaited: bool,
    known_identity: KnownIdentity,
    notice: Option<Notice>,
    progress_anchor: Option<ProgressAnchor>,
    /// The position told since the last tick, and how old it was when it was taken.
    progress_told: Option<(ToldPosition, Duration)>,
    /// The jump sent until the playback tells it, which the bar shows meanwhile.
    sent_seek: Option<AwaitedReport<SentSeek>>,
    last_tick: Option<f64>,
    history: History,
    recordings: BTreeMap<RequestId, Recording>,
    /// Who asked for the volume a zone's throttle holds back, and when. Says nothing about
    /// whether it still holds one: a dropped value leaves its line here.
    deferred_volumes: BTreeMap<Zone, (Origin, String)>,
    /// The history entry of each batch token (`Origin::Batch`), opened with its first change.
    history_batches: BTreeMap<u64, u64>,
    /// Batch tokens closed while some of their changes were still unanswered.
    closing_batches: BTreeSet<u64>,
    /// Per Inputs apply or undo: the value each field one of its own writes may move
    /// (`moved_by_write`) had right before the first such write; see `remember_before_own_write`
    /// and `settle_own_writes`.
    values_before_own_write: BTreeMap<Origin, BTreeMap<FieldKey, Option<InputValue>>>,
    awaited_moves: Vec<AwaitedMove>,
    awaited_afters: Vec<AwaitedAfter>,
    undo_runs: Vec<UndoRun>,
    /// Undos held because a value changed since they were decided or a speaker preset switch is
    /// on its way; see `take_paused_undos`.
    paused_undos: Vec<u64>,
}

impl DeviceModel {
    pub fn from_snapshot(name: impl Into<String>, snapshot: Snapshot) -> Self {
        let mut model = Self {
            name: name.into(),
            dirac_details: None,
            speaker_setup_details: None,
            input_setup: None,
            input_setup_reads: 0,
            setup_value_reads: 0,
            setup_value_read: BTreeMap::new(),
            input_setup_answered: 0,
            input_setup_reread: false,
            speaker_setup_reread: false,
            speaker_setup_reads: 0,
            speaker_setup_switches: 0,
            speaker_read_switches: 0,
            speaker_read_during_switch: false,
            curve_reads: WindowReads::default(),
            sent_curves: BTreeMap::new(),
            waiting_curves: BTreeMap::new(),
            hdmi_diagnostics: HdmiDiagnostics::default(),
            setup_overview: SetupOverview::default(),
            library: None,
            sources: None,
            favourites_change: None,
            queue_waits: Vec::new(),
            queue_load: None,
            queue_load_refused_at: None,
            queue_session: 0,
            queue_request_sessions: BTreeMap::new(),
            library_reread: false,
            covers: CoverCache::default(),
            library_pictures: LibraryPictures::default(),
            connection: ConnectionState::Disconnected,
            state: ReceiverState::default(),
            capabilities: None,
            speaker_map_expected: false,
            hdmi_read: HdmiRead::default(),
            hdmi_periodic: PeriodicRead::default(),
            setup_periodic: SetupQuery::ALL
                .map(|query| (query, PeriodicRead::default()))
                .into(),
            pending: PendingRequests::default(),
            throttles: BTreeMap::new(),
            sent_volumes: BTreeMap::new(),
            own_switches: BTreeMap::new(),
            source_follow_up: None,
            new_dirac_slot_awaited: false,
            known_identity: KnownIdentity::default(),
            notice: None,
            progress_anchor: None,
            progress_told: None,
            sent_seek: None,
            last_tick: None,
            history: History::default(),
            recordings: BTreeMap::new(),
            deferred_volumes: BTreeMap::new(),
            history_batches: BTreeMap::new(),
            closing_batches: BTreeSet::new(),
            values_before_own_write: BTreeMap::new(),
            awaited_moves: Vec::new(),
            awaited_afters: Vec::new(),
            undo_runs: Vec::new(),
            paused_undos: Vec::new(),
        };
        model.resync(snapshot);
        model
    }

    /// The speaker map is still to come once the receiver answers. Not while it is dialled:
    /// against an unreachable receiver that would show and hide the note with every retry.
    pub fn awaits_speaker_map(&self) -> bool {
        let answering = matches!(
            self.connection,
            ConnectionState::Synchronising | ConnectionState::Online
        );
        self.state.speaker_map.is_none() && self.speaker_map_expected && answering
    }

    /// Replaces everything with a fresh snapshot; also the recovery after the event stream lagged.
    /// The event of a preset or Dirac slot switch may have been skipped, or still be on its way.
    pub fn resync(&mut self, snapshot: Snapshot) {
        let (preset, slot) = (self.speaker_preset(), self.dirac_slot());
        self.take_snapshot(snapshot);
        let has_other_preset = preset.is_some() && self.speaker_preset() != preset;
        let has_other_slot = slot.is_some() && self.dirac_slot() != slot;
        self.note_speaker_setup_switch(has_other_preset || has_other_slot);
    }

    fn take_snapshot(&mut self, snapshot: Snapshot) {
        let before = std::mem::replace(&mut self.state, snapshot.state);
        self.capabilities = snapshot.capabilities;
        self.speaker_map_expected = snapshot.speaker_map_expected;
        self.hdmi_read = snapshot.hdmi_read;
        self.set_connection(snapshot.connection);
        self.note_identity();
        self.note_source_change(before.main.source.as_ref());
        self.note_equalizer_speakers(before.equalizer_speakers());
        if graphic_eq_refusal(&self.state).is_some() {
            self.forget_curves();
        }
        self.follow_dirac_slot_wait(snapshot.dirac_slot_awaited);
        self.fill_awaited_afters();
        self.file_awaited_moves();
        self.end_reported_volumes();
        self.end_reported_curves();
        self.end_reported_switches();
        self.end_reported_seek();
    }

    /// `snapshot` is only called for events that change the state: the core has already applied
    /// the change, so the model re-reads instead of repeating the core's rules.
    /// `age` is how long ago the receiver told `event`. Frames take what came since the last one,
    /// and a minimised window draws none, so the position in it may be seconds old.
    pub fn note_progress_age(&mut self, event: &Event, age: Duration) {
        let Event::Changed(Changed::Playback(playback)) = event else {
            return;
        };
        let told = playback.as_ref().and_then(ToldPosition::of);
        let is_known = told.is_some() && told == self.progress_told.map(|(told, _)| told);
        if !is_known {
            self.progress_told = told.map(|told| (told, age));
        }
    }

    pub fn apply(&mut self, event: &Event, snapshot: impl FnOnce() -> Snapshot) {
        if let Event::Changed(Changed::DeviceDetail(DeviceDetail::SpeakerPreset(_))) = event {
            let preset_known = self.speaker_preset().is_some();
            self.note_speaker_setup_switch(preset_known);
            self.own_switches.remove(&SPEAKER_PRESET);
        }
        if let Event::Changed(Changed::DiracActiveSlot(_)) = event {
            let slot_known = self.dirac_slot().is_some();
            self.note_speaker_setup_switch(slot_known);
            self.own_switches.remove(&ControlId::Dirac);
            self.new_dirac_slot_awaited = false;
        }
        // Before the state is read again: that may already hold a later source change.
        if let Event::Changed(Changed::DiracActiveSlot(_)) = event
            && let Some(follow_up) = &mut self.source_follow_up
        {
            follow_up.dirac_reported = true;
        }
        if ends_connection(event) {
            self.forget_unsent();
        }
        if ends_playback_continuity(event) {
            self.progress_anchor = None;
        }
        if ends_playback_session(event) {
            self.end_queue_session();
        }
        match event {
            Event::Changed(_) | Event::StateReset => {
                self.take_snapshot(snapshot());
                self.end_queue_waits();
            }
            // A round that found the same values changes nothing else, but ends a stale mark.
            Event::HdmiRead => {
                self.take_snapshot(snapshot());
                self.hdmi_periodic.result_arrived();
            }
            Event::DiracSlotReported => self.note_dirac_slot_reported(),
            Event::Connection(connection) => self.set_connection(*connection),
            Event::SpeakerMapExpected(expected) => self.speaker_map_expected = *expected,
            Event::PlaybackFailed { reason } => {
                self.notice = Some(Notice::PlaybackStopped(reason.clone()));
            }
            Event::UnrecognisedLine(_) => {}
        }
    }

    /// The events of a batch are applied before the next tick, so a slider target from before a
    /// lost connection is dropped here, not in `tick`, or it would reach the new connection.
    fn forget_unsent(&mut self) {
        for throttle in self.throttles.values_mut() {
            throttle.discard_waiting();
        }
        // The requests of a lost connection get no report on the new one.
        self.sent_volumes.clear();
        self.sent_seek = None;
        self.forget_curves();
        self.own_switches.clear();
        self.source_follow_up = None;
        self.new_dirac_slot_awaited = false;
        self.progress_anchor = None;
    }

    fn set_connection(&mut self, connection: ConnectionState) {
        if connection != ConnectionState::Online {
            self.forget_unsent();
            // A new connection reads every value afresh, which is no move of an own write.
            self.awaited_moves.clear();
        }
        let was_offline = self.connection != ConnectionState::Online;
        let back_online = was_offline && connection == ConnectionState::Online;
        if back_online {
            // The core reads them all by itself then.
            for read in self.setup_periodic.values_mut() {
                read.result_arrived();
            }
        }
        if back_online && self.speaker_setup_details.is_some() {
            self.speaker_setup_reread = true;
        }
        if back_online {
            self.curve_reads.repeat();
            self.hdmi_diagnostics.reads.repeat();
        }
        if back_online && self.input_setup.is_some() {
            self.input_setup_reread = true;
        }
        // A notice answers a request of the lost connection; the controls are live again. The
        // note on a cleared history tells what this connection found, so it stays.
        let tells_cleared_history = self.notice == Some(Notice::OtherReceiver);
        if back_online && !tells_cleared_history {
            self.notice = None;
        }
        self.connection = connection;
    }

    /// Two receivers may swap their network addresses: then another receiver answers after
    /// connecting, and an undo would set the values of the one before on it.
    fn note_identity(&mut self) {
        let Some(identity) = self.state.identity.clone() else {
            return;
        };
        if self.known_identity.is_other(&identity) {
            self.known_identity = KnownIdentity::default();
            self.forget_history();
            self.hdmi_diagnostics.forget_results();
            self.notice = Some(Notice::OtherReceiver);
        }
        self.known_identity.learn(&identity);
    }

    fn forget_history(&mut self) {
        for run in std::mem::take(&mut self.undo_runs) {
            self.end_undo(run, false);
        }
        self.paused_undos.clear();
        self.history.clear();
    }

    /// Starts the wait for the new source's values. The first source told after connecting is no
    /// change.
    fn note_source_change(&mut self, before: Option<&Source>) {
        let now = self.state.main.source.as_ref();
        let has_changed = before.is_some() && now.is_some() && before != now;
        if has_changed && self.can_control() {
            self.source_follow_up = Some(SourceFollowUp::default());
            self.leave_the_curves();
        }
    }

    /// Another remote chose how to set the curves, and may have set some. The first setting told
    /// after connecting is no change.
    fn note_equalizer_speakers(&mut self, before: Option<EqualizerSpeakers>) {
        let now = self.state.equalizer_speakers();
        if before.is_some() && now.is_some() && before != now {
            self.curve_reads.repeat();
        }
    }

    /// The curves may be others now: what was asked for belongs to those before.
    fn leave_the_curves(&mut self) {
        self.forget_curves();
        self.curve_reads.repeat();
    }

    fn forget_curves(&mut self) {
        self.sent_curves.clear();
        self.waiting_curves.clear();
    }

    /// Only the core knows whether it can still ask for the new source's slot, so its mark is
    /// taken as it is. A wait that ends without a report of its own, by a list row naming the
    /// slot shown, still loads another speaker setup, which is read again.
    fn follow_dirac_slot_wait(&mut self, awaited: bool) {
        let ended = self.new_dirac_slot_awaited && !awaited;
        self.new_dirac_slot_awaited = awaited;
        if ended {
            self.note_speaker_setup_switch(true);
        }
    }

    /// The receiver's report of a slot equal to the one shown publishes no change; the setup read
    /// during the wait may still be the one before the source change.
    fn note_dirac_slot_reported(&mut self) {
        if let Some(follow_up) = &mut self.source_follow_up {
            follow_up.dirac_reported = true;
        }
        if self.new_dirac_slot_awaited {
            self.new_dirac_slot_awaited = false;
            self.note_speaker_setup_switch(true);
        }
    }

    /// Whether the slot shown is the one the receiver's list names for the current source.
    fn shows_kept_dirac_slot(&self) -> bool {
        let kept = self.state.kept_dirac_slot();
        kept.is_some() && kept == self.state.audio.dirac_active_slot
    }

    /// A preset or Dirac slot switch loads another speaker configuration, so a setup read before
    /// (its present speakers and unit come from the Web Control page) is read again, and no undo
    /// compares against it any more. The first report after connecting, of a value not
    /// `known_before`, is no switch.
    fn note_speaker_setup_switch(&mut self, known_before: bool) {
        if !known_before {
            return;
        }
        self.speaker_setup_switches += 1;
        self.leave_the_curves();
        if self.speaker_setup_details.is_some() {
            self.speaker_setup_reread = true;
        }
    }

    /// Whether a speaker preset or Dirac slot switch was sent and the receiver has not reported
    /// it since, or the main zone's new source may still bring its Dirac slot; speaker setup
    /// changes are held meanwhile.
    pub fn speaker_setup_switching(&self) -> bool {
        self.new_dirac_slot_awaited
            || SPEAKER_SETUP_SWITCHES
                .iter()
                .any(|control| self.own_switches.contains_key(control))
    }

    /// Whether speaker setup or graphic EQ value `key` waits for a preset or Dirac slot switch:
    /// until the receiver reports it, nothing tells which setup a read value came from or a write
    /// lands in.
    fn waits_for_speaker_setup_switch(&self, key: &GroupKey) -> bool {
        self.speaker_setup_switching() && (is_speaker_setup(key) || is_of_the_graphic_eq(key))
    }

    /// Whether an HDMI setting has to wait for a cable test, or for what it changed to be put back.
    pub fn waits_for_a_cable_test(&self, key: &GroupKey) -> bool {
        matches!(key, GroupKey::Hdmi(..)) && self.hdmi_diagnostics.moves_settings()
    }

    /// Whether the value of `key` may still move by itself: a command of this app that is on its
    /// way, or the main zone's source changed a moment ago. The one question every check of a
    /// reported value against the receiver's next one asks. Ends with the report, a failure, the
    /// wait for it (`tick`) or the connection.
    fn may_still_move(&self, key: &GroupKey) -> bool {
        self.waits_for_speaker_setup_switch(key)
            || self.follows_source_change(key)
            || moved_by(key)
                .iter()
                .any(|control| self.own_switches.contains_key(control))
    }

    /// Whether the value of `key` may still be the one of the source before the last change.
    fn follows_source_change(&self, key: &GroupKey) -> bool {
        let is_dirac = *key == GroupKey::Control(ControlId::Dirac);
        self.source_follow_up
            .is_some_and(|follow_up| !(is_dirac && self.dirac_slot_arrived(follow_up)))
            && kept_per_source(key)
    }

    /// Whether the slot shown is the new source's: reported, or the one the receiver's list names
    /// for it.
    fn dirac_slot_arrived(&self, follow_up: SourceFollowUp) -> bool {
        follow_up.dirac_reported || self.shows_kept_dirac_slot()
    }

    /// Whether a Dirac choice has to wait: each source keeps its own slot, and the source may be
    /// changing or the slot shown may still be the one of the source before.
    pub fn dirac_waits(&self) -> bool {
        self.may_still_move(&GroupKey::Control(ControlId::Dirac))
    }

    /// Whether a choice from the sound mode menu has to wait: the menu shown belongs to the source
    /// before, and the core decides on it whether anything has to be sent.
    pub fn sound_mode_menu_waits(&self) -> bool {
        self.may_still_move(&GroupKey::Control(ControlId::SoundMode))
    }

    pub fn takes_channel_levels(&self) -> bool {
        takes_channel_levels(&self.state)
    }

    pub fn all_zone_stereo_runs(&self) -> bool {
        all_zone_stereo_runs(&self.state)
    }

    /// Whether the receiver can lose its Dirac filters with the next power cut: the layout of the
    /// active speaker preset changed since they were exported. Only with a filter reported as
    /// loaded; otherwise there is nothing to lose.
    pub fn dirac_filters_at_risk(&self) -> bool {
        let audio = &self.state.audio;
        let layout_changed = self
            .speaker_preset()
            .is_some_and(|preset| audio.dirac_layout_changed.get(&preset) == Some(&true));
        let holds_filter = audio
            .dirac_slots
            .values()
            .any(|slot| slot.filter_loaded == Some(true));
        layout_changed && holds_filter
    }

    /// Starts a speaker setup read; returns its number. Its answer replaces the details.
    pub fn start_speaker_setup_read(&mut self) -> u64 {
        self.speaker_read_switches = self.speaker_setup_switches;
        self.speaker_read_during_switch = self.speaker_setup_switching();
        self.speaker_setup_reads += 1;
        self.speaker_setup_details = Some(SpeakerSetupDetails::Reading);
        self.speaker_setup_reads
    }

    /// The distances page of the last speaker setup read, which tells the unit.
    pub fn speaker_layout(&self) -> Option<&denon_core::SpeakerLayout> {
        match &self.speaker_setup_details {
            Some(SpeakerSetupDetails::Read(read)) => read.layout.as_ref(),
            None | Some(SpeakerSetupDetails::Reading | SpeakerSetupDetails::Failed) => None,
        }
    }

    /// The unit of the distances, from the last speaker setup read.
    pub fn distance_unit(&self) -> Option<DistanceUnit> {
        self.speaker_layout().map(|layout| layout.unit)
    }

    /// The active Dirac slot, `Some(None)` for off; `None` before it reported.
    pub fn dirac_slot(&self) -> Option<Option<u8>> {
        self.state.audio.dirac_active_slot
    }

    /// The source the main zone plays; `None` before it reported.
    pub fn main_source(&self) -> Option<Source> {
        self.state.main.source.clone()
    }

    /// The active speaker preset; `None` on a receiver without presets or before it reported.
    pub fn speaker_preset(&self) -> Option<SpeakerPreset> {
        match self
            .state
            .device
            .details
            .get(&DeviceDetailKind::SpeakerPreset)
        {
            Some(DeviceDetail::SpeakerPreset(preset)) => Some(*preset),
            _ => None,
        }
    }

    pub fn speaker_setup_reads(&self) -> u64 {
        self.speaker_setup_reads
    }

    /// The answer of read `read`; one of an older read or of a forgotten one is dropped.
    pub fn answer_speaker_setup_read(&mut self, read: u64, answer: SpeakerSetupDetails) {
        if read != self.speaker_setup_reads || self.speaker_setup_details.is_none() {
            return;
        }
        self.speaker_setup_details = Some(answer);
    }

    /// Whether the setup read the model holds got the receiver's answer for `list` and still
    /// tells its values (`setup_read_current`). A list left unanswered, or a failed read, leaves
    /// the value known before, which may be out of date.
    pub fn setup_list_answered(&self, list: QueryTarget) -> bool {
        if let QueryTarget::SetupValue(kind) = list {
            return !self.setup_value_unanswered(kind);
        }
        if !self.setup_read_current(list) {
            return false;
        }
        let answered: &[QueryTarget] = match (
            is_speaker_list(list),
            &self.speaker_setup_details,
            &self.input_setup,
        ) {
            (true, Some(SpeakerSetupDetails::Read(read)), _) => &read.answered,
            (false, _, Some(InputSetupDetails::Read(read))) => &read.answered,
            _ => &[],
        };
        answered.contains(&list)
    }

    /// Whether the setup read the model holds for `list` can still tell the receiver's values:
    /// a speaker setup read started before a preset or Dirac slot switch was confirmed may hold
    /// the setup before. A source setup read always can.
    pub fn setup_read_current(&self, list: QueryTarget) -> bool {
        if !is_speaker_list(list) {
            return true;
        }
        let switched_since = self.speaker_read_switches != self.speaker_setup_switches;
        !switched_since && !self.speaker_read_during_switch
    }

    /// The graphic EQ's window opened: its curves are read.
    pub fn open_graphic_eq(&mut self) {
        self.curve_reads.open();
    }

    /// The window closed: nothing is read for it any more. A curve still waiting is sent.
    pub fn close_graphic_eq(&mut self) {
        self.curve_reads.close();
    }

    /// `None` while the window is closed.
    pub fn graphic_eq_read(&self) -> Option<&WindowRead> {
        self.curve_reads.state()
    }

    /// Starts the read of the curves that is due and returns its number. It waits while the
    /// receiver changes to another source, speaker preset or Dirac slot, or it would tell the
    /// curves from before.
    pub fn take_graphic_eq_read(&mut self) -> Option<u64> {
        let starts = self.curve_reads.is_due() && self.can_control() && !self.curves_may_move();
        starts.then(|| self.curve_reads.start())
    }

    /// Whether a source, speaker preset or Dirac slot switch under way may bring other curves.
    pub fn curves_may_move(&self) -> bool {
        let speakers = ControlId::SetupValue(SetupValueKind::EqualizerSpeakers);
        self.may_still_move(&GroupKey::Control(speakers))
    }

    /// The answer of read `read`; one of an older read is dropped.
    pub fn answer_graphic_eq_read(&mut self, read: u64, answer: WindowRead) {
        self.curve_reads.answer(read, answer);
    }

    /// Starts the read of the HDMI lists that is due and returns its number.
    pub fn take_hdmi_diagnostics_read(&mut self) -> Option<u64> {
        let reads = &mut self.hdmi_diagnostics.reads;
        let starts = reads.is_due() && self.connection == ConnectionState::Online;
        starts.then(|| reads.start())
    }

    /// The curves of the speakers `target` covers: those last asked for that the receiver has not
    /// reported yet, else the ones it told.
    pub fn speaker_curves(&self, target: EqualizerTarget) -> Option<SpeakerCurves> {
        let waiting = self.waiting_curves.get(&target).map(|it| &it.curves);
        let sent = self.sent_curves.get(&target).map(|sent| &sent.value);
        waiting
            .or(sent)
            .cloned()
            .or_else(|| self.state.speaker_curves(target))
    }

    fn curve_is_on_its_way(&self, target: EqualizerTarget) -> bool {
        let control = ControlId::EqualizerCurve(target);
        self.pending.is_pending(control) || self.sent_curves.contains_key(&target)
    }

    /// Whether a value of the graphic EQ has to wait: any curve on its way may be for the same
    /// speakers, and the way to address them stays until it arrived.
    fn waits_for_a_curve(&self, key: &GroupKey) -> bool {
        is_of_the_graphic_eq(key) && self.has_curves_on_their_way()
    }

    pub fn has_curves_on_their_way(&self) -> bool {
        !self.sent_curves.is_empty() || !self.waiting_curves.is_empty()
    }

    /// Whether curves were set for some speakers of `target` together with others, as an undo does,
    /// and the receiver has not told them yet: a change would bring bands from before back.
    pub fn may_know_old_curves(&self, target: EqualizerTarget) -> bool {
        let speakers = target.channels();
        let others = self.sent_curves.keys().filter(|sent| **sent != target);
        others
            .flat_map(|sent| sent.channels())
            .any(|channel| speakers.contains(&channel))
    }

    /// Whether an undo sets curves of the graphic EQ now, one speaker after another: a change in
    /// between would be overwritten or keep bands of the curve taken back.
    pub fn brings_curves_back(&self) -> bool {
        self.undo_runs.iter().any(|run| {
            run.in_flight
                .as_ref()
                .is_some_and(|(_, action)| matches!(action, Action::SetEqualizerCurves(_)))
        })
    }

    /// Ends each confirmed curve the receiver now reports, as `end_reported_volumes`.
    fn end_reported_curves(&mut self) {
        let state = &self.state;
        self.sent_curves.retain(|target, sent| {
            let told = state.speaker_curves(*target);
            !sent.confirmed || !told.is_some_and(|told| told.holds(&sent.value))
        });
    }

    /// Keeps a curve that comes while an earlier one for its speakers is on its way, in place of
    /// one kept before: dropped, the last step of a wheel or a held key would be lost.
    fn keeps_curve_waiting(&mut self, action: &Action, clock: &str) -> bool {
        let Action::SetEqualizerCurves(curves) = action else {
            return false;
        };
        let is_taken =
            graphic_eq_refusal(&self.state).is_none() && !self.may_still_move(&group_key(action));
        if !self.can_control() || !is_taken || !self.curve_is_on_its_way(curves.target) {
            return false;
        }
        let waiting = WaitingCurve {
            curves: curves.clone(),
            clock: clock.to_owned(),
        };
        self.waiting_curves.insert(curves.target, waiting);
        true
    }

    fn sendable_curves(&self) -> impl Iterator<Item = EqualizerTarget> {
        self.waiting_curves
            .keys()
            .copied()
            .filter(|target| !self.curve_is_on_its_way(*target))
    }

    /// Submits a waiting curve whose predecessor the receiver reported; `None` when there is none.
    pub fn next_curve(&mut self, now: f64, loud: bool) -> Option<Outcome> {
        let target = self.sendable_curves().next()?;
        let WaitingCurve { curves, clock } = self.waiting_curves.remove(&target)?;
        let action = Action::SetEqualizerCurves(curves);
        Some(self.submit(&action, Origin::Click, now, &clock, loud))
    }

    /// Starts the read of one setup value; returns its number.
    pub fn start_setup_value_read(&mut self, kind: SetupValueKind) -> u64 {
        self.setup_value_reads += 1;
        let read = SetupValueRead {
            number: self.setup_value_reads,
            answered: None,
        };
        self.setup_value_read.insert(kind, read);
        self.setup_value_reads
    }

    /// The number of setup value reads started so far.
    pub fn setup_value_reads(&self) -> u64 {
        self.setup_value_reads
    }

    /// Whether the last read of `kind` ended, with or without the receiver's answer.
    pub fn setup_value_read_ended(&self, kind: SetupValueKind) -> bool {
        self.setup_value_read
            .get(&kind)
            .is_some_and(|read| read.answered.is_some())
    }

    /// The end of read `read`; that of an older read or of a forgotten one is dropped.
    pub fn answer_setup_value_read(&mut self, read: u64, answered: bool) {
        let mut reads = self.setup_value_read.values_mut();
        if let Some(value_read) = reads.find(|value_read| value_read.number == read) {
            value_read.answered = Some(answered);
        }
    }

    /// The undo that read `kind` ended.
    pub fn forget_setup_value_read(&mut self, kind: SetupValueKind) {
        self.setup_value_read.remove(&kind);
    }

    /// Whether the receiver left the last read of `kind` unanswered: the value held here may be
    /// out of date.
    fn setup_value_unanswered(&self, kind: SetupValueKind) -> bool {
        self.setup_value_read
            .get(&kind)
            .is_some_and(|read| read.answered == Some(false))
    }

    /// The state of the Inputs read.
    pub fn input_setup(&self) -> Option<&InputSetupDetails> {
        self.input_setup.as_ref()
    }

    /// Starts a read; returns its number.
    pub fn start_input_setup_read(&mut self) -> u64 {
        self.input_setup_reads += 1;
        self.input_setup = Some(InputSetupDetails::Reading);
        self.input_setup_reads
    }

    /// The number of reads started so far.
    pub fn input_setup_reads(&self) -> u64 {
        self.input_setup_reads
    }

    /// The number of the read whose answer the model holds.
    pub fn input_setup_answered(&self) -> u64 {
        self.input_setup_answered
    }

    /// The answer of read `read`; one of an older read or of a forgotten one is dropped.
    pub fn answer_input_setup_read(&mut self, read: u64, answer: InputSetupDetails) {
        if read != self.input_setup_reads || self.input_setup.is_none() {
            return;
        }
        self.input_setup = Some(answer);
        self.input_setup_answered = read;
    }

    /// The window closed: nothing is read for it any more, and an answer still on its way is
    /// dropped.
    pub fn forget_input_setup(&mut self) {
        self.input_setup = None;
        self.input_setup_reads += 1;
        self.input_setup_reread = false;
    }

    /// Nothing reads the speaker setup for a window any more: it is not read again, and an
    /// answer still on its way is dropped.
    pub fn forget_speaker_setup(&mut self) {
        self.speaker_setup_details = None;
        self.speaker_setup_reread = false;
    }

    /// Whether a reconnect emptied the source lists of an open Inputs window; answered once.
    pub fn take_input_setup_reread(&mut self) -> bool {
        std::mem::take(&mut self.input_setup_reread)
    }

    /// Whether the speaker setup must be read again: it was read before and a reconnect emptied
    /// the state or the speaker preset or Dirac slot was switched. Answered once; seen while
    /// handling events, so also with the window minimised.
    pub fn take_speaker_setup_reread(&mut self) -> bool {
        std::mem::take(&mut self.speaker_setup_reread)
    }

    /// The section of the shown library to read again after the favourites changed; answered
    /// once.
    pub fn take_library_reread(&mut self) -> Option<LibrarySection> {
        if !std::mem::take(&mut self.library_reread) {
            return None;
        }
        self.library.as_ref().map(LibraryView::section)
    }

    /// The receiver's own slot count when its device info names one, else the protocol's range.
    pub fn quick_select_slots(&self) -> RangeInclusive<u8> {
        let named = self
            .capabilities
            .as_ref()
            .and_then(|capabilities| capabilities.quick_select_slots);
        match named {
            Some(slots) => *QUICK_SELECT_SLOTS.start()..=slots,
            None => QUICK_SELECT_SLOTS,
        }
    }

    pub fn status(&self) -> DeviceStatus {
        let in_standby = self.state.system_power == Some(false);
        match self.connection {
            ConnectionState::Online if in_standby => DeviceStatus::Standby,
            ConnectionState::Online => DeviceStatus::Online,
            ConnectionState::Connecting => DeviceStatus::Connecting,
            ConnectionState::Synchronising => DeviceStatus::Synchronising,
            ConnectionState::Disconnected | ConnectionState::Waiting { .. } => {
                DeviceStatus::Offline
            }
        }
    }

    pub fn can_control(&self) -> bool {
        self.connection == ConnectionState::Online
    }

    /// Why the receiver cannot be controlled now; `None` while it can.
    pub fn unavailable_reason(&self) -> Option<Text> {
        match self.connection {
            ConnectionState::Online => None,
            ConnectionState::Connecting => Some(Text::StatusConnecting),
            ConnectionState::Synchronising => Some(Text::SynchronisationRunning),
            ConnectionState::Disconnected | ConnectionState::Waiting { .. } => {
                Some(Text::Reconnecting)
            }
        }
    }

    pub fn zone_available(&self, zone: Zone) -> bool {
        match zone {
            Zone::Main => true,
            Zone::Zone2 => self
                .capabilities
                .as_ref()
                .is_some_and(|capabilities| capabilities.has_zone2()),
        }
    }

    pub fn zone_is_on(&self, zone: Zone) -> Option<bool> {
        match zone {
            Zone::Main => self.state.main.power,
            Zone::Zone2 => self.state.zone2.power,
        }
    }

    /// Upper end of the volume slider: the quiet limit unless `loud`, and never above the
    /// receiver's own maximum (reported for the main zone only).
    pub fn volume_ceiling(&self, zone: Zone, loud: bool) -> f32 {
        let device_limit = match zone {
            Zone::Main => self.state.maximum_volume.map(|volume| volume.decibels()),
            Zone::Zone2 => None,
        };
        let limit = device_limit
            .unwrap_or(MAXIMUM_SET_DECIBELS)
            .min(MAXIMUM_SET_DECIBELS);
        if loud {
            return limit;
        }
        limit.min(MAXIMUM_QUIET_DECIBELS)
    }

    /// The volume last asked for in `zone` that the receiver has not reported yet: the value
    /// the throttle holds back, else the newest one sent until the receiver reports it, the
    /// request fails or the wait for it ends. The slider starts from it, not from the reported
    /// volume: moved back to the reported value before the report, the slider would see no
    /// change and the value in between would stay.
    pub fn volume_intent(&self, zone: Zone) -> Option<f32> {
        let waiting = self.throttles.get(&zone).and_then(VolumeThrottle::waiting);
        let sent = self.sent_volumes.get(&zone).map(|sent| sent.value);
        waiting.or(sent)
    }

    /// Ends each confirmed volume the receiver now reports. One still unanswered stays: an
    /// older value's report can equal it while it is on its way.
    fn end_reported_volumes(&mut self) {
        let main = self.state.main.volume.map(Volume::decibels);
        let zone2 = self.state.zone2.volume.map(Volume::decibels);
        self.sent_volumes.retain(|zone, sent| {
            let reported = match zone {
                Zone::Main => main,
                Zone::Zone2 => zone2,
            };
            !sent.confirmed || reported != Some(sent.value)
        });
    }

    /// Ends each confirmed switch whose value the receiver now reports, for good: a later
    /// change at the receiver does not put it back on its way.
    fn end_reported_switches(&mut self) {
        let done: Vec<ControlId> = self
            .own_switches
            .iter()
            .filter(|(control, switch)| {
                let is_reported = switch.value.is_none()
                    || reported(self, &GroupKey::Control(**control)) == switch.value;
                switch.confirmed && is_reported
            })
            .map(|(control, _)| *control)
            .collect();
        self.own_switches
            .retain(|control, _| !done.contains(control));
    }

    /// Ends what was sent for request `request_id` once its result arrived: a failure ends it,
    /// a confirmation waits for the report.
    fn answer_awaited_reports(&mut self, request_id: RequestId, confirmed: bool) {
        if !confirmed {
            self.sent_volumes
                .retain(|_, sent| sent.request != request_id);
            self.own_switches
                .retain(|_, switch| switch.request != request_id);
            self.sent_seek.take_if(|sent| sent.request == request_id);
            self.give_up_curves(|sent| sent.request == request_id);
            return;
        }
        for switch in self.own_switches.values_mut() {
            switch.confirmed |= switch.request == request_id;
        }
        for sent in self.sent_volumes.values_mut() {
            sent.confirmed |= sent.request == request_id;
        }
        for sent in self.sent_curves.values_mut() {
            sent.confirmed |= sent.request == request_id;
        }
        self.end_reported_volumes();
        self.end_reported_curves();
        self.end_reported_switches();
    }

    /// Forgets the sent curves that were `not_taken`, each with the one waiting behind it: the
    /// sliders then show what the receiver has.
    fn give_up_curves(&mut self, not_taken: impl Fn(&AwaitedReport<SpeakerCurves>) -> bool) {
        let given_up: Vec<EqualizerTarget> = self
            .sent_curves
            .iter()
            .filter(|(_, sent)| not_taken(sent))
            .map(|(target, _)| *target)
            .collect();
        for target in given_up {
            self.sent_curves.remove(&target);
            self.waiting_curves.remove(&target);
        }
    }

    /// Sources the receiver marks as used; the name is the user's rename when there is one.
    pub fn sources_in_use(&self) -> Vec<SourceChoice> {
        self.state
            .sources
            .iter()
            .filter(|(_, info)| info.used == Some(true))
            .map(|(token, _)| SourceChoice::new(token, self.source_name(token)))
            .collect()
    }

    /// The user's name for a source token where the receiver reports one, else the token.
    pub fn source_name(&self, token: &str) -> String {
        self.state
            .sources
            .get(token)
            .and_then(|info| info.name.as_deref())
            .filter(|name| !name.is_empty())
            .unwrap_or(token)
            .to_owned()
    }

    /// One section of the overview window as cards.
    pub fn overview_cards(&self, section: OverviewSection) -> Vec<Card> {
        let names = self.state.sources.keys();
        let names = names.map(|token| self.source_name(token)).collect();
        self.setup_overview.cards(section, names)
    }

    /// The sources zone 2 can play, as `sources_in_use` without TV: zone 2 does not offer the TV
    /// input (no echo on the X3800H).
    pub fn zone2_sources(&self) -> Vec<SourceChoice> {
        let mut sources = self.sources_in_use();
        sources.retain(|choice| choice.token != Source::Known(KnownSource::Tv).to_string());
        sources
    }

    /// Sources the receiver marks as not used (hidden in its menus).
    pub fn hidden_sources(&self) -> Vec<SourceChoice> {
        self.state
            .sources
            .iter()
            .filter(|(_, info)| info.used == Some(false))
            .map(|(token, _)| SourceChoice::new(token, self.source_name(token)))
            .collect()
    }

    pub fn dirac_slots(&self) -> Vec<(u8, String)> {
        self.state
            .audio
            .dirac_slots
            .keys()
            .map(|index| (*index, self.dirac_slot_name(*index)))
            .collect()
    }

    /// The name the receiver reports for a Dirac slot, its number when it has none. The history
    /// words a slot the same way.
    pub fn dirac_slot_name(&self, slot: u8) -> String {
        let name = self
            .state
            .audio
            .dirac_slots
            .get(&slot)
            .and_then(|state| state.name.as_deref())
            .filter(|name| !name.is_empty());
        name.map_or_else(|| slot.to_string(), str::to_owned)
    }

    /// Call whenever time has passed. Marks requests nobody answered as unconfirmed and returns
    /// the volumes whose throttle interval is over; the caller sends them and reports each result
    /// under the returned request id.
    pub fn tick(&mut self, now: f64, loud: bool) -> Vec<(RequestId, Command)> {
        self.hdmi_periodic.tick(now);
        for read in self.setup_periodic.values_mut() {
            read.tick(now);
        }
        self.expire_stale(now);
        self.sent_volumes.retain(|_, sent| !sent.given_up(now));
        self.sent_seek.take_if(|sent| sent.given_up(now));
        self.give_up_curves(|sent| sent.given_up(now));
        self.own_switches.retain(|_, switch| !switch.given_up(now));
        self.expire_awaited_moves(now);
        self.expire_source_follow_up(now);
        self.anchor_progress(now);
        if self.undo_notice_ended() {
            self.notice = None;
        }
        let zones: Vec<Zone> = self.throttles.keys().copied().collect();
        zones
            .into_iter()
            .filter_map(|zone| self.flush_volume(zone, now, loud))
            .collect()
    }

    /// The next time `tick` has something to do, for `request_repaint_after`; `None` when idle.
    /// While HEOS plays, the shown position moves on once a second.
    pub fn next_deadline(&self) -> Option<f64> {
        let flushes = self
            .throttles
            .values()
            .filter_map(VolumeThrottle::next_deadline);
        let progress_step = self
            .last_tick
            .filter(|_| self.progress_moves())
            .map(|tick| tick + PROGRESS_STEP_SECONDS);
        self.pending
            .next_deadline()
            .into_iter()
            .chain(flushes)
            .chain(progress_step)
            .chain(self.hdmi_periodic.next_deadline())
            .chain(
                self.setup_periodic
                    .values()
                    .filter_map(PeriodicRead::next_deadline),
            )
            .chain(self.awaited_moves.iter().map(|awaited| {
                // A wait not yet started needs a tick at once to start it.
                awaited
                    .until
                    .unwrap_or_else(|| self.last_tick.unwrap_or_default())
            }))
            .chain(self.sent_volumes.values().map(|sent| sent.ends_at))
            .chain(self.sent_seek.iter().map(|sent| sent.ends_at))
            .chain(self.sent_curves.values().map(|sent| sent.ends_at))
            .chain(
                self.sendable_curves()
                    .map(|_| self.last_tick.unwrap_or_default()),
            )
            .chain(self.own_switches.values().map(|switch| switch.ends_at))
            .chain(self.source_follow_up.map(|follow_up| {
                // Not started yet, as for an awaited move.
                follow_up
                    .until
                    .unwrap_or_else(|| self.last_tick.unwrap_or_default())
            }))
            .chain(
                self.undo_runs
                    .iter()
                    .filter_map(|run| run.move_awaited_until),
            )
            .reduce(f64::min)
    }

    /// Called for a frame that drew some part of the TV and HDMI card: true when a read is due
    /// (`HDMI_PERIODIC`), the receiver is online and its model answers the reads. The core reads
    /// once after connecting; until that round ended (`HdmiOffered::Unknown`) nothing is asked.
    pub fn wants_hdmi_refresh(&mut self, now: f64) -> bool {
        let online = self.connection == ConnectionState::Online;
        let allowed = online && self.hdmi_read.offered == HdmiOffered::Offered;
        self.hdmi_periodic.wants(now, allowed)
    }

    /// Called for a frame that drew the setup menu values `drawn`: the queries behind them whose
    /// last read is `HDMI_PERIODIC` ago, in standby too.
    pub fn due_setup_queries(
        &mut self,
        drawn: &BTreeSet<SetupValueKind>,
        now: f64,
    ) -> BTreeSet<SetupQuery> {
        let allowed = self.connection == ConnectionState::Online;
        self.setup_periodic
            .iter_mut()
            .filter(|(query, _)| drawn.iter().any(|kind| query.reads(*kind)))
            .filter_map(|(query, read)| read.wants(now, allowed).then_some(*query))
            .collect()
    }

    /// When the values shown were last read, while the last read could not renew them.
    pub fn hdmi_stale_since(&self) -> Option<SystemTime> {
        self.hdmi_read.read_at.filter(|_| self.hdmi_read.failed)
    }

    /// The TV and signal parts; a model that left the first read unanswered has none.
    pub fn shows_hdmi_blocks(&self) -> bool {
        self.hdmi_read.offered != HdmiOffered::NotOffered
    }

    /// The position to show at `now`: the reported one, advanced locally while playing.
    pub fn shown_progress(&self, now: f64) -> Option<Progress> {
        let playback = self.state.playback.as_ref()?;
        let told = ToldPosition::of(playback)?;
        let progress = told.progress;
        if let Some(sent) = &self.sent_seek {
            return Some(Progress {
                position: sent.value.position,
                duration: progress.duration,
            });
        }
        let position = self
            .progress_anchor
            .as_ref()
            .filter(|anchor| anchor.describes(&told, &playback.state))
            .map_or(progress.position, |anchor| anchor.shown(now));
        Some(Progress {
            position,
            duration: progress.duration,
        })
    }

    /// The title a jump can be made in, as `HeosPlayback::title_revision`, and how long it is.
    pub fn title_to_seek_in(&self) -> Option<(u64, Duration)> {
        let playback = self.state.playback.as_ref()?;
        let length = playback.progress?.duration?;
        let takes_jumps = playback.can_seek && self.can_control();
        takes_jumps.then_some((playback.title_revision, length))
    }

    fn submit_seek(&mut self, title: u64, position: Duration, now: f64) -> Outcome {
        let is_offered = self
            .title_to_seek_in()
            .is_some_and(|(offered, _)| offered == title);
        let Some(playback) = self.state.playback.as_ref().filter(|_| is_offered) else {
            return Outcome::Dropped;
        };
        let sent = SentSeek {
            position,
            title,
            jumps_before: playback.jump_count,
        };
        let request =
            self.pending
                .register_with_timeout(ControlId::Seek, now, HEOS_TIMEOUT_SECONDS);
        let ends_at = now + HEOS_TIMEOUT_SECONDS;
        self.sent_seek = Some(AwaitedReport::new(request, sent, ends_at));
        Outcome::Seek {
            title,
            position,
            request,
        }
    }

    /// The playback tells the jump, or that its title is gone.
    fn end_reported_seek(&mut self) {
        let playback = self.state.playback.as_ref();
        self.sent_seek.take_if(|sent| {
            playback.is_none_or(|playback| {
                playback.title_revision != sent.value.title
                    || playback.jump_count != sent.value.jumps_before
            })
        });
    }

    fn progress_moves(&self) -> bool {
        self.state.playback.as_ref().is_some_and(|playback| {
            playback.state == PlayState::Play && playback.progress.is_some()
        })
    }

    /// Progress events carry no time; the first tick after one stands in for its arrival.
    fn anchor_progress(&mut self, now: f64) {
        self.last_tick = Some(now);
        let told = self.progress_told.take();
        let reported = self.state.playback.as_ref().and_then(|playback| {
            ToldPosition::of(playback).map(|position| (position, playback.state.clone()))
        });
        let Some((position, state)) = reported else {
            self.progress_anchor = None;
            return;
        };
        let age = told
            .filter(|(told, _)| *told == position)
            .map_or(Duration::ZERO, |(_, age)| age);
        self.progress_anchor = Some(ProgressAnchor::follow(
            self.progress_anchor.as_ref(),
            position,
            age,
            state,
            now,
        ));
    }

    pub fn pending(&self) -> &PendingRequests {
        &self.pending
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// The notice's message. After a refused queue edit the title is only chosen again once the
    /// list shown is current; until then it has to be read.
    pub fn notice_text(&self, language: Language) -> Option<String> {
        let notice = self.notice()?;
        let queue_changed = *notice == Notice::Refused(Refusal::QueueChanged);
        if queue_changed && self.queue_stale() {
            return Some(tr(language, Text::QueueStale).to_owned());
        }
        let message = tr(language, notice.text());
        if let Notice::PlaybackStopped(Some(reason)) = notice {
            return Some(format!("{message}: {reason}"));
        }
        Some(message.to_owned())
    }

    /// The changes of this session.
    pub fn history(&self) -> &History {
        &self.history
    }

    /// The history, for the model that replaces this one for the same receiver after a restart.
    /// Batches still collecting are listed as they are, and what an undo under way has not set
    /// back opens its entry again: the rest leaves with this model's pending requests.
    pub fn take_history(&mut self) -> ReceiverHistory {
        for run in std::mem::take(&mut self.undo_runs) {
            self.end_undo(run, false);
        }
        let mut history = std::mem::take(&mut self.history);
        history.close_all_batches();
        ReceiverHistory {
            history,
            hdmi_diagnostics: std::mem::take(&mut self.hdmi_diagnostics).into_results(),
            identity: std::mem::take(&mut self.known_identity),
        }
    }

    /// What Ctrl+Z takes back now; nothing while a change that can be taken back is still
    /// unanswered, as the newest listed one is then an older one.
    pub fn newest_to_undo(&self) -> Option<u64> {
        if self.newest_change_unanswered() {
            return None;
        }
        self.history.newest_to_undo()
    }

    fn newest_change_unanswered(&self) -> bool {
        let is_unanswered = self.recordings.values().any(|recording| {
            let is_undo = matches!(recording.origin, Origin::Undo(_));
            !is_undo && takes_ctrl_z(&recording.change.restore)
        });
        let holds_volume = self
            .throttles
            .values()
            .any(|throttle| throttle.waiting().is_some());
        is_unanswered || holds_volume || !self.waiting_curves.is_empty()
    }

    /// Whether Ctrl+Z can do nothing yet because the receiver still has to answer.
    pub fn newest_undo_waits(&self) -> bool {
        let newest_waits = || {
            self.history
                .newest_to_undo()
                .is_some_and(|entry| self.undo_waits_for_receiver(entry))
        };
        self.can_control() && (self.newest_change_unanswered() || newest_waits())
    }

    /// Says why Ctrl+Z did nothing, until that ends (`tick`).
    pub fn note_undo(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }

    /// Whether the notice says why Ctrl+Z did nothing and that is over.
    fn undo_notice_ended(&self) -> bool {
        match self.notice {
            Some(Notice::UndoWaiting) => !self.newest_undo_waits(),
            Some(Notice::UndoBlocked(_)) => self.newest_to_undo().is_none_or(|entry| {
                // As after a read: another distance unit shows only then, and before it the plan
                // would be that read and end the note at once.
                let plan = self.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
                !matches!(plan, UndoPlan::Blocked(_))
            }),
            _ => false,
        }
    }

    /// Continues the history of the model this one replaces for the same receiver; another
    /// receiver answering at the address drops it as on a reconnect.
    pub fn continue_history(&mut self, carried: ReceiverHistory) {
        self.history = carried.history;
        self.hdmi_diagnostics = carried.hdmi_diagnostics;
        self.known_identity = carried.identity;
        self.note_identity();
    }

    /// No further change joins the batch token; its entry is listed once the changes sent so
    /// far are answered.
    pub fn close_history_batch(&mut self, token: u64) {
        self.closing_batches.insert(token);
        self.close_answered_batches();
    }

    /// Lists an action sent outside `submit` that has no value to take back.
    pub fn record_action(&mut self, at: f64, clock: &str, text: Text) {
        self.history.file_action(at, clock.to_owned(), text);
    }

    /// The history's rows, newest first; while the receiver cannot be controlled, an entry
    /// that could be taken back says so instead. `reading` is the entry whose undo waits for its
    /// read; it and an entry whose control waits for the receiver offer no second undo.
    pub fn history_rows(
        &self,
        language: Language,
        scale: VolumeScale,
        reading: Option<u64>,
    ) -> Vec<HistoryRow> {
        let mut rows = self.history.rows(language, scale, self);
        for row in rows.iter_mut().filter(|row| row.undo.is_ok()) {
            if let Some(waiting) = self.undo_waiting(row.id, reading) {
                row.undo = Err(tr(language, waiting).to_owned());
            }
        }
        if !self.can_control() {
            let offline = tr(language, Text::HistoryNotConnected);
            for row in rows.iter_mut().filter(|row| row.undo.is_ok()) {
                row.undo = Err(offline.to_owned());
            }
        }
        rows
    }

    /// What taking back the entry `entry` needs first; see `History::plan_undo`.
    pub fn plan_undo(
        &self,
        language: Language,
        scale: VolumeScale,
        entry: u64,
        read_done: bool,
    ) -> UndoPlan {
        if !self.can_control() {
            return UndoPlan::Blocked(Text::HistoryNotConnected);
        }
        let plan = self
            .history
            .plan_undo(entry, language, scale, self, read_done);
        let blocked = matches!(plan, UndoPlan::Blocked(_));
        if !blocked && self.undo_waits_for_receiver(entry) {
            return UndoPlan::Blocked(Text::HistoryUndoWaiting);
        }
        plan
    }

    /// What the undo of entry `entry` waits for, if anything; `reading` is the entry whose undo
    /// waits for its read.
    fn undo_waiting(&self, entry: u64, reading: Option<u64>) -> Option<Text> {
        if reading == Some(entry) {
            return Some(Text::HistoryUndoReading);
        }
        self.undo_waits_for_receiver(entry)
            .then_some(Text::HistoryUndoWaiting)
    }

    /// Whether a control of entry `entry` still waits for the receiver: a value of its own on the
    /// way (a dragged volume), an undo of the same control under way, or another command of this
    /// app that may move its value. Compared now, the value would look changed since, or already
    /// back, while the answer is still to come.
    fn undo_waits_for_receiver(&self, entry: u64) -> bool {
        self.history
            .reversible_changes(entry)
            .any(|change| self.control_waits(change))
    }

    fn control_waits(&self, change: &Change) -> bool {
        let control = change.action.control();
        let volume_waiting = match control {
            ControlId::Volume(zone) => self
                .throttles
                .get(&zone)
                .is_some_and(|throttle| throttle.next_deadline().is_some()),
            _ => false,
        };
        let undo_under_way = self.undo_runs.iter().any(|run| {
            run.in_flight
                .iter()
                .map(|(_, action)| action)
                .chain(&run.left)
                .any(|action| group_key(action) == change.key)
        });
        self.pending.is_pending(control)
            || volume_waiting
            || self.waits_for_a_curve(&change.key)
            || self.waits_for_a_cable_test(&change.key)
            || undo_under_way
            || self.may_still_move(&change.key)
    }

    /// The values the undo of entry `entry` is decided on; see `History::undo_decided`.
    pub fn undo_decided(&self, entry: u64) -> DecidedValues {
        self.history.undo_decided(entry, self)
    }

    /// Takes back the entry `entry` with the actions of its plan, through the same checks as a
    /// click. `decided` holds the values the plan compared; each change is compared again right
    /// before its first action goes out, and one that changed since holds the undo for a new
    /// decision (`take_paused_undos`), as does one that may still move. Submits the first action
    /// and returns its outcome; `next_undo` sends the others. The entry counts as undone once the
    /// first action is sent, and opens again for whatever a refusal, a lost answer or a hold
    /// leaves. `None` when
    /// nothing went out: without actions (every value is back already) the entry is only
    /// marked undone; a first value changed since, or about to change, holds the undo.
    pub fn start_undo(
        &mut self,
        entry: u64,
        actions: Vec<Action>,
        decided: DecidedValues,
        now: f64,
        clock: &str,
        loud: bool,
    ) -> Option<Outcome> {
        if !self.history.is_live(entry) {
            return None;
        }
        let mut left = VecDeque::from(actions);
        let Some(first) = left.pop_front() else {
            self.history.mark_undone(entry);
            return None;
        };
        let key = group_key(&first);
        let is_moving = self.may_still_move(&key) || self.waits_for_a_curve(&key);
        if is_moving || self.changed_since_decided(&decided, &key) {
            self.paused_undos.push(entry);
            return None;
        }
        let outcome = self.submit(&first, Origin::Undo(entry), now, clock, loud);
        if let Some(request_id) = outcome.request() {
            self.history.mark_undone(entry);
            let batch = self.history.begin_batch();
            self.undo_runs.push(UndoRun {
                entry,
                batch,
                in_flight: Some((request_id, first)),
                left,
                decided,
                started: vec![key],
                move_awaited_until: None,
            });
        }
        Some(outcome)
    }

    /// Whether an undo still sends or waits for its answers.
    pub fn undo_under_way(&self) -> bool {
        !self.undo_runs.is_empty()
    }

    /// The entries whose undo held because a value changed since it was decided or may still move;
    /// each is to be planned again, which asks about that value or waits for it.
    pub fn take_paused_undos(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.paused_undos)
    }

    /// Whether the undo of `entry` moved the value of `key` by its own earlier write while that
    /// value was still the one decided on: the receiver's move is the undo's doing.
    fn moved_by_own_write(&self, entry: u64, decided: &DecidedValues, key: &GroupKey) -> bool {
        let GroupKey::Control(ControlId::SourceSetup(source, field)) = key else {
            return false;
        };
        let before_write = self
            .values_before_own_write
            .get(&Origin::Undo(entry))
            .and_then(|values| values.get(&(*source, *field)));
        let Some(before_write) = before_write else {
            return false;
        };
        let before_write = before_write.clone().map(Reported::SourceValue);
        decided
            .values
            .iter()
            .any(|(decided_key, value)| decided_key == key && *value == before_write)
    }

    /// Whether the value of `key` differs from the one the undo was decided on, or now belongs
    /// to another speaker setup. A change the decision did not compare is not held.
    fn changed_since_decided(&self, decided: &DecidedValues, key: &GroupKey) -> bool {
        let Some((_, value)) = decided
            .values
            .iter()
            .find(|(decided_key, _)| decided_key == key)
        else {
            return false;
        };
        undo_now(self, key) != *value
            || other_speaker_setup(
                self,
                key,
                decided.speaker_preset,
                decided.dirac_slot,
                decided.distance_unit,
            )
            || other_source(self, key, decided.source.as_ref())
    }

    /// The next action of an undo whose previous action is confirmed; the caller sends it and
    /// reports its result under the returned id. An action that cannot go out ends its undo.
    pub fn next_undo(&mut self, now: f64, clock: &str, loud: bool) -> Option<(RequestId, Command)> {
        loop {
            let index = self.undo_runs.iter().position(|run| {
                run.in_flight.is_none()
                    && !self.waits_for_own_move(run, run.move_awaited_until, now)
            })?;
            let first_wait = Some(now + OWN_WRITE_FOLLOW_UP_SECONDS);
            let run = &self.undo_runs[index];
            let starts_waiting =
                run.move_awaited_until.is_none() && self.waits_for_own_move(run, first_wait, now);
            let run = &mut self.undo_runs[index];
            if starts_waiting {
                run.move_awaited_until = first_wait;
                continue;
            }
            run.move_awaited_until = None;
            let entry = run.entry;
            let Some(action) = run.left.pop_front() else {
                let run = self.undo_runs.remove(index);
                self.settle_own_writes(Origin::Undo(entry), run.batch);
                self.history.close_batch(run.batch);
                continue;
            };
            let key = group_key(&action);
            let starts = !run.started.contains(&key);
            let moved =
                starts && self.moved_by_own_write(entry, &self.undo_runs[index].decided, &key);
            let changed = starts
                && !moved
                && self.changed_since_decided(&self.undo_runs[index].decided, &key);
            if changed || self.may_still_move(&key) {
                let mut run = self.undo_runs.remove(index);
                run.left.push_front(action);
                self.end_undo(run, false);
                self.paused_undos.push(entry);
                continue;
            }
            self.undo_runs[index].started.push(key);
            let outcome = self.submit(&action, Origin::Undo(entry), now, clock, loud);
            if let Outcome::Send(command, request_id) = outcome {
                self.undo_runs[index].in_flight = Some((request_id, action));
                return Some((request_id, command));
            }
            if outcome == Outcome::AlreadyHeld {
                continue;
            }
            // Only sets and steps follow the first action, and both are sent as commands.
            if let Some(request_id) = outcome.request() {
                self.cancel_pending(request_id);
            }
            let mut run = self.undo_runs.remove(index);
            run.left.push_front(action);
            self.end_undo(run, false);
        }
    }

    /// Moves the undo whose action was `request_id` on: a confirmation frees the next action,
    /// anything else ends the undo.
    fn answer_undo(&mut self, request_id: RequestId, confirmed: bool) {
        let index = self.undo_runs.iter().position(|run| {
            run.in_flight
                .as_ref()
                .is_some_and(|(sent, _)| *sent == request_id)
        });
        let Some(index) = index else {
            return;
        };
        let run = &mut self.undo_runs[index];
        if confirmed && !run.left.is_empty() {
            run.in_flight = None;
            return;
        }
        let run = self.undo_runs.remove(index);
        self.end_undo(run, confirmed);
    }

    /// Lists the undo entry; an undo cut short opens the entry again for what did not go back.
    fn end_undo(&mut self, run: UndoRun, confirmed: bool) {
        let UndoRun {
            entry,
            batch,
            in_flight,
            left,
            ..
        } = run;
        self.settle_own_writes(Origin::Undo(entry), batch);
        if !confirmed {
            let unconfirmed = in_flight.map(|(_, action)| action);
            let not_taken_back: Vec<Action> = unconfirmed.into_iter().chain(left).collect();
            self.history.reopen(entry, &not_taken_back);
        }
        self.history.close_batch(batch);
    }

    /// Decides what an action does. A control that still awaits its confirmation drops further
    /// actions (each stepper step is confirmed before the next), except absolute volumes, which
    /// the zone's throttle paces: a volume that comes too soon is `Deferred` until `tick`.
    /// A change the history lists keeps its value before under the request id; `clock` is the
    /// time of day its entry shows.
    pub fn submit(
        &mut self,
        action: &Action,
        origin: Origin,
        now: f64,
        clock: &str,
        loud: bool,
    ) -> Outcome {
        if self.held_after_own_write(origin, action) {
            let recording = self.recording(None, action, origin, clock, false);
            self.file(recording);
            return Outcome::AlreadyHeld;
        }
        if origin == Origin::Click && self.keeps_curve_waiting(action, clock) {
            return Outcome::Deferred;
        }
        // Asked before the action itself counts as a command on its way.
        let value_moves = self.may_still_move(&group_key(action));
        let outcome = self.decide(action, origin, now, loud);
        if !records(action) {
            return outcome;
        }
        if let Some(request) = outcome.request() {
            self.keep(request, action, origin, clock, value_moves);
        }
        if let (Outcome::Deferred, Action::SetVolume { zone, .. }) = (&outcome, action) {
            self.deferred_volumes
                .insert(*zone, (origin, clock.to_owned()));
        }
        outcome
    }

    fn decide(&mut self, action: &Action, origin: Origin, now: f64, loud: bool) -> Outcome {
        // Nothing of it goes to the receiver, so it works offline, too.
        match action {
            Action::AskToKeepHdmiSettings => return self.submit_keep_question(),
            Action::KeepHdmiSettings => return self.submit_keep(),
            Action::DropKeepQuestion => {
                self.hdmi_diagnostics.end_keep_question();
                return Outcome::Dropped;
            }
            _ => {}
        }
        let control = action.control();
        let waiting = self.pending.is_pending(control) && !action.ignores_pending();
        let menu_unavailable =
            sends_to_the_menu(action) && availability(self) != RemoteAvailability::Available;
        // Into an unknown preset or source: the switch's report tells where a write would land.
        let key = group_key(action);
        let place_unknown = self.waits_for_speaker_setup_switch(&key)
            || self.waits_for_a_cable_test(&key)
            || (is_of_the_graphic_eq(&key) && self.may_still_move(&key))
            || (matches!(action, Action::SetSetupValue { .. }) && self.waits_for_a_curve(&key))
            || (is_of_the_graphic_eq(&key) && self.brings_curves_back())
            || matches!(action, Action::SetEqualizerCurves(curves)
                if self.may_know_old_curves(curves.target))
            || (matches!(action, Action::Dirac(_)) && self.dirac_waits())
            || (matches!(action, Action::SoundModeEntry { .. }) && self.sound_mode_menu_waits())
            || (matches!(action, Action::Zone2Source(_)) && self.zone2_source_waits())
            || (matches!(action, Action::Zone2QuickSelect(_)) && !self.takes_zone2_source());
        if !self.can_control()
            || waiting
            || menu_unavailable
            || place_unknown
            || self.is_already_set(action)
        {
            return Outcome::Dropped;
        }
        if matches!(action, Action::Zone2Source(_)) && !self.takes_zone2_source() {
            self.notice = Some(Notice::Refused(Refusal::Zone2Off));
            return Outcome::Refused;
        }
        if matches!(action, Action::SoundMode(_) | Action::SoundModeEntry { .. })
            && self.all_zone_stereo_runs()
        {
            let refusal = Refusal::NotNow(Text::ReasonAllZoneStereoRuns);
            self.notice = Some(Notice::Refused(refusal));
            return Outcome::Refused;
        }
        if matches!(action, Action::StepChannelLevel { .. }) && !self.takes_channel_levels() {
            self.notice = Some(Notice::Refused(Refusal::NotNow(Text::ReasonDiracOn)));
            return Outcome::Refused;
        }
        if let Action::SoundModeEntry { category, name } = action {
            return self.submit_menu_entry(*category, name, now);
        }
        if let Action::SetEqualizerCurves(curves) = action {
            return self.submit_curves(curves, now);
        }
        if let Action::RunHdmiTest(test) = action {
            return self.submit_hdmi_test(*test);
        }
        if *action == Action::TestHdmiCable {
            return self.submit_cable_test();
        }
        if *action == Action::PutHdmiSettingsBack {
            return self.submit_restore();
        }
        if let Some(change) = action.library_change() {
            let request =
                self.pending
                    .register_with_timeout(ControlId::Library, now, HEOS_TIMEOUT_SECONDS);
            self.note_sent(action, request, now + HEOS_TIMEOUT_SECONDS);
            if change.changes_favourites() {
                self.favourites_change = Some(request);
            }
            return Outcome::Library { change, request };
        }
        if let Action::Queue(command) = action {
            if self.queue_stale() {
                return Outcome::Dropped;
            }
            let request =
                self.pending
                    .register_with_timeout(ControlId::Queue, now, HEOS_TIMEOUT_SECONDS);
            self.queue_request_sessions
                .insert(request, self.queue_session);
            return Outcome::Queue {
                command: command.clone(),
                request,
                seen_revision: queue_content_revision(self),
            };
        }
        if *action == Action::ExtendQueue {
            let request =
                self.pending
                    .register_with_timeout(ControlId::QueueLoad, now, HEOS_TIMEOUT_SECONDS);
            self.queue_load = Some(request);
            self.queue_request_sessions
                .insert(request, self.queue_session);
            return Outcome::ExtendQueue { request };
        }
        if let Action::Seek { title, position } = *action {
            return self.submit_seek(title, position, now);
        }
        if let Action::Playback(command) = action {
            let request =
                self.pending
                    .register_with_timeout(ControlId::Playback, now, HEOS_TIMEOUT_SECONDS);
            return Outcome::Playback {
                command: *command,
                request,
            };
        }
        let command = match to_command(action, self, loud) {
            Ok(command) => command,
            Err(refusal) => {
                self.notice = Some(Notice::Refused(refusal));
                return Outcome::Refused;
            }
        };
        // An undo is one value, not a drag; held back, it would have no request for its undo to
        // wait on. A drag's value still waiting would overwrite it once due.
        let is_undo = matches!(origin, Origin::Undo(_));
        if is_undo && let Action::SetVolume { zone, .. } = action {
            self.throttles.entry(*zone).or_default().discard_waiting();
        }
        if !is_undo && self.throttle_defers(action, now) {
            return Outcome::Deferred;
        }
        let timeout = self.pending_timeout(&command);
        let request_id = self.pending.register_with_timeout(control, now, timeout);
        self.note_sent(action, request_id, now + timeout);
        Outcome::Send(command, request_id)
    }

    /// A source request made while the zone's quick select recall still runs waits in the core
    /// until the recall settled, and what belongs to that source waits behind it, so the answer
    /// may come later than any other. A volume waits only behind a recall that waits itself,
    /// which takes a source request of its zone before it; which of the two the core sent first
    /// is not known here, so both on their way count as held. What All Zone Stereo moves waits in
    /// the core while it starts or stops.
    fn pending_timeout(&self, command: &Command) -> f64 {
        let recalls = [
            (Zone::Main, ControlId::QuickSelect, ControlId::Source),
            (
                Zone::Zone2,
                ControlId::Zone2QuickSelect,
                ControlId::Zone2Source,
            ),
        ];
        let is_volume = matches!(
            command,
            Command::SetVolume { .. } | Command::StepVolume { .. }
        );
        let is_held = recalls.into_iter().any(|(zone, recall, source)| {
            let recall_holds = !is_volume || self.pending.is_pending(source);
            self.pending.is_pending(recall) && recall_holds && waits_behind_source(command, zone)
        });
        let is_behind_all_zone_stereo =
            self.pending.is_pending(ALL_ZONE_STEREO) && waits_behind_all_zone_stereo(command);
        if is_held || is_behind_all_zone_stereo {
            return HELD_SOURCE_PENDING_TIMEOUT_SECONDS;
        }
        if is_asked_about(command) {
            return SWITCH_PENDING_TIMEOUT_SECONDS;
        }
        PENDING_TIMEOUT_SECONDS
    }

    /// Whether a source may be sent to zone 2, chosen, put back by an undo or through a quick
    /// select: `Z2<source>` switches zone 2 on, so only one known to be on takes it.
    pub fn takes_zone2_source(&self) -> bool {
        self.zone_is_on(Zone::Zone2) == Some(true)
    }

    /// Whether a source choice for zone 2 has to wait: the zone may be about to go off, by its own
    /// switch, the receiver's or the stop of All Zone Stereo, and a source sent then would switch
    /// it on again. Not for a quick select: the core holds a source back behind one.
    pub fn zone2_source_waits(&self) -> bool {
        let power = ControlId::ZonePower(Zone::Zone2);
        self.own_switches.contains_key(&power) || self.may_still_move(&GroupKey::Control(power))
    }

    /// The receiver answers nothing when asked for the sound mode it already has, so such a
    /// request would only end as "not confirmed". A read value equal to the reported one is
    /// dropped too: the speaker preset dialog holds its action while the preset may change. Not
    /// while the value may still move; then the core decides.
    fn is_already_set(&self, action: &Action) -> bool {
        if self.may_still_move(&group_key(action)) {
            return false;
        }
        let audio = &self.state.audio;
        match action {
            Action::SoundMode(mode) => audio.sound_mode == Some(SoundMode::Known(*mode)),
            Action::SoundModeEntry { category, name } => {
                let reported = audio.sound_mode.as_ref();
                audio.sound_mode_menu.as_ref().is_some_and(|menu| {
                    let is_current = menu_matches_sound_mode(menu, reported);
                    is_current
                        && menu.entries.iter().any(|entry| {
                            entry.active
                                && entry.name == *name
                                && entry.category == SoundModeCategory::Known(*category)
                        })
                })
            }
            Action::SetSoundDetail(detail) => {
                audio.sound_details.get(&detail.kind()) == Some(detail)
            }
            Action::SetDeviceDetail(detail) => {
                self.state.device.details.get(&detail.kind()) == Some(detail)
            }
            Action::SetSetupValue { kind, value } => {
                let held = self.state.setup_values.get(kind);
                let is_held = held.and_then(SetupValue::single) == Some(value);
                is_held && is_up_to_date(self, &group_key(action))
            }
            Action::SetEqualizerCurves(curves) => {
                let told = self.state.speaker_curves(curves.target);
                let is_held = told.is_some_and(|told| told.holds(curves));
                is_held && is_up_to_date(self, &group_key(action))
            }
            Action::SetTriggerEntry { entry, is_on } => {
                let is_held = setup_values::trigger_entry(&self.state, *entry) == Some(*is_on);
                is_held && is_up_to_date(self, &group_key(action))
            }
            Action::SetZone2Setting(setting) => is_reported(&self.state.zone2_settings, *setting),
            _ => false,
        }
    }

    /// The window tells why a test cannot run and locks its buttons, so one asked for all the same
    /// is dropped.
    fn submit_hdmi_test(&mut self, test: HdmiTest) -> Outcome {
        let capabilities = self.capabilities.as_ref();
        let checked = check_hdmi_test(self.connection, &self.state, capabilities);
        let Ok(source) = checked else {
            return Outcome::Dropped;
        };
        if self.hdmi_diagnostics.is_running() {
            return Outcome::Dropped;
        }
        self.hdmi_diagnostics.start(test, source);
        Outcome::RunHdmiTest(test)
    }

    /// Not while an earlier cable test left settings: the ones read now would be kept as the old
    /// ones.
    fn submit_cable_test(&mut self) -> Outcome {
        let capabilities = self.capabilities.as_ref();
        let checked = check_cable_test(self.connection, &self.state, capabilities);
        let diagnostics = &mut self.hdmi_diagnostics;
        let is_free = !diagnostics.is_running() && diagnostics.left_settings().is_none();
        if checked.is_err() || !is_free {
            return Outcome::Dropped;
        }
        diagnostics.start_cable_test();
        Outcome::PrepareCableTest
    }

    fn submit_restore(&mut self) -> Outcome {
        let can_control = self.can_control();
        let diagnostics = &mut self.hdmi_diagnostics;
        let left = diagnostics.left_settings();
        let left = left.and_then(|left| left.record.clone());
        let left = left.filter(|_| can_control && !diagnostics.is_running());
        let Some(left) = left else {
            return Outcome::Dropped;
        };
        diagnostics.start_restore();
        Outcome::PutHdmiSettingsBack(Box::new(left))
    }

    /// Without a receiver to read from, the question says so at once.
    fn submit_keep_question(&mut self) -> Outcome {
        let can_control = self.can_control();
        let diagnostics = &mut self.hdmi_diagnostics;
        if diagnostics.is_running() || !diagnostics.may_keep() {
            return Outcome::Dropped;
        }
        let left = diagnostics.left_settings();
        let record = left.and_then(|left| left.record.clone());
        let Some(record) = record.filter(|_| can_control) else {
            diagnostics.ask_to_keep(None);
            return Outcome::Dropped;
        };
        diagnostics.start_comparison();
        Outcome::CompareHdmiSettings(Box::new(record))
    }

    fn submit_keep(&mut self) -> Outcome {
        let diagnostics = &mut self.hdmi_diagnostics;
        let is_asked = diagnostics.end_keep_question();
        let left = diagnostics.left_settings().cloned();
        match left.filter(|_| is_asked && !diagnostics.is_running()) {
            Some(left) => Outcome::KeepHdmiSettings(Box::new(left)),
            None => Outcome::Dropped,
        }
    }

    /// Kept pending for as many sets as the core may send, one after another.
    fn submit_curves(&mut self, curves: &SpeakerCurves, now: f64) -> Outcome {
        if let Err(refusal) = graphic_eq::check_set(self) {
            self.notice = Some(Notice::Refused(refusal));
            return Outcome::Refused;
        }
        let sets = curves.sets_from(&self.state).len().max(1);
        let timeout = PENDING_TIMEOUT_SECONDS * sets as f64;
        let control = ControlId::EqualizerCurve(curves.target);
        let request = self.pending.register_with_timeout(control, now, timeout);
        let sent = AwaitedReport::new(request, curves.clone(), now + timeout);
        self.sent_curves.insert(curves.target, sent);
        Outcome::SetEqualizerCurves {
            curves: curves.clone(),
            request,
        }
    }

    /// Kept pending as long as the core's selection may take, plus the usual safety net.
    fn submit_menu_entry(
        &mut self,
        category: KnownSoundModeCategory,
        name: &str,
        now: f64,
    ) -> Outcome {
        let menu = self.state.audio.sound_mode_menu.clone().unwrap_or_default();
        let timeout = selection_deadline(&menu).as_secs_f64() + PENDING_TIMEOUT_SECONDS;
        let request = self
            .pending
            .register_with_timeout(ControlId::SoundMode, now, timeout);
        Outcome::SelectSoundModeEntry {
            category,
            name: name.to_owned(),
            request,
        }
    }

    /// Keeps the newest absolute volume sent for `volume_intent`, and a command that moves other
    /// values or loads another speaker setup until its report; a step moves from whatever the
    /// receiver has, so after it no absolute value is the one asked for. `ends_at` is when the
    /// request is given up on.
    fn note_sent(&mut self, action: &Action, request_id: RequestId, ends_at: f64) {
        if moves_others(action) || SPEAKER_SETUP_SWITCHES.contains(&action.control()) {
            let switch = AwaitedReport::new(request_id, sent_value(action), ends_at);
            self.own_switches.insert(action.control(), switch);
        }
        match action {
            Action::SetVolume { zone, decibels } => {
                let sent = AwaitedReport::new(request_id, *decibels, ends_at);
                self.sent_volumes.insert(*zone, sent);
            }
            Action::StepVolume { zone, .. } => {
                self.sent_volumes.remove(zone);
            }
            _ => {}
        }
    }

    /// Whether the throttle holds the action back. A step or a quick select sent now makes an
    /// older waiting volume of that zone obsolete.
    fn throttle_defers(&mut self, action: &Action, now: f64) -> bool {
        match action {
            Action::SetVolume { zone, decibels } => self
                .throttles
                .entry(*zone)
                .or_default()
                .offer(now, *decibels)
                .is_none(),
            _ => {
                let overtaken = match action {
                    Action::StepVolume { zone, .. } => Some(*zone),
                    Action::QuickSelect(_) => Some(Zone::Main),
                    Action::Zone2QuickSelect(_) => Some(Zone::Zone2),
                    _ => None,
                };
                if let Some(throttle) = overtaken.and_then(|zone| self.throttles.get_mut(&zone)) {
                    throttle.discard_waiting();
                }
                false
            }
        }
    }

    fn flush_volume(&mut self, zone: Zone, now: f64, loud: bool) -> Option<(RequestId, Command)> {
        let controllable = self.can_control();
        let throttle = self.throttles.get_mut(&zone)?;
        if !controllable {
            throttle.discard_waiting();
            return None;
        }
        let decibels = throttle.due(now)?;
        let action = Action::SetVolume { zone, decibels };
        let deferred = self.deferred_volumes.remove(&zone);
        match to_command(&action, self, loud) {
            Ok(command) => {
                let timeout = self.pending_timeout(&command);
                let request_id = self
                    .pending
                    .register_with_timeout(action.control(), now, timeout);
                self.note_sent(&action, request_id, now + timeout);
                // The before is read now; the history keeps the first of a drag.
                if let Some((origin, clock)) = deferred {
                    let value_moves = self.may_still_move(&group_key(&action));
                    self.keep(request_id, &action, origin, &clock, value_moves);
                }
                Some((request_id, command))
            }
            Err(refusal) => {
                self.notice = Some(Notice::Refused(refusal));
                None
            }
        }
    }

    fn expire_stale(&mut self, now: f64) {
        let replaceable = matches!(
            self.notice,
            None | Some(
                Notice::Unconfirmed
                    | Notice::SwitchNotTaken
                    | Notice::DiracNotTaken
                    | Notice::UndoWaiting
                    | Notice::UndoBlocked(_)
            )
        );
        let given_up = self.pending.expire(now);
        if let Some(newest) = given_up.last()
            && replaceable
        {
            self.notice = Some(self.unconfirmed_notice(*newest));
        }
        let pending = &self.pending;
        self.recordings
            .retain(|request_id, _| pending.is_in_flight(*request_id));
        let expired_undos: Vec<RequestId> = self
            .undo_runs
            .iter()
            .filter_map(|run| run.in_flight.as_ref().map(|(request_id, _)| *request_id))
            .filter(|request_id| !pending.is_in_flight(*request_id))
            .collect();
        for request_id in expired_undos {
            self.answer_undo(request_id, false);
        }
        self.close_answered_batches();
    }

    fn keep(
        &mut self,
        request_id: RequestId,
        action: &Action,
        origin: Origin,
        clock: &str,
        value_moves: bool,
    ) {
        let request = Some(request_id.number());
        let recording = self.recording(request, action, origin, clock, value_moves);
        self.recordings.insert(request_id, recording);
    }

    /// The change `action` makes, with the value before it and the way back, for the history.
    /// With `value_moves` the value may still move (`may_still_move`), and a setup value the last
    /// read left out may have changed since (`is_up_to_date`): what the app holds now is then not
    /// what the change replaces, and going back to it could be a jump.
    fn recording(
        &mut self,
        request: Option<u64>,
        action: &Action,
        origin: Origin,
        clock: &str,
        value_moves: bool,
    ) -> Recording {
        if let Origin::Batch(token) = origin {
            let history = &mut self.history;
            self.history_batches
                .entry(token)
                .or_insert_with(|| history.begin_batch());
        }
        let key = group_key(action);
        let is_distance = matches!(action, Action::SpeakerDistance { .. });
        let distance_unit = self.distance_unit().filter(|_| is_distance);
        let dirac_slot = self.dirac_slot().filter(|_| is_speaker_setup(&key));
        let source = self.main_source().filter(|_| kept_per_source(&key));
        let is_unknown = value_moves || !is_up_to_date(self, &key);
        let (before, restore) = match self.value_before_own_write(origin, action) {
            Some((source, value)) => (
                value.clone().map(Reported::SourceValue),
                source_restore(source, value),
            ),
            None => match restore_for(self, action) {
                restore if is_unknown && is_reversible(&restore) => (None, Restore::Unknown),
                restore => (reported(self, &key), restore),
            },
        };
        self.remember_before_own_write(origin, action);
        let change = Change {
            key,
            action: action.clone(),
            request,
            restore,
            before,
            after: None,
            distance_unit,
            speaker_preset: self.speaker_preset(),
            dirac_slot,
            source,
        };
        Recording {
            change,
            origin,
            clock: clock.to_owned(),
        }
    }

    /// Whether the receiver already holds the source value `action` sets, after an earlier write
    /// of the same apply or undo moved that field (`moved_by_write`). A set of the value it has
    /// may get no answer and would end as not confirmed, so it is not sent; it is still listed,
    /// or an undo of the entry would leave the field to the receiver's own choice.
    fn held_after_own_write(&self, origin: Origin, action: &Action) -> bool {
        if self.value_before_own_write(origin, action).is_none() {
            return false;
        }
        sent_value(action) == undo_now(self, &group_key(action))
    }

    /// Whether the next action of `run` has to wait, at most until `until`, for the receiver to
    /// move its field: after a connector's echo the mode still reads as before and looks held,
    /// while the receiver is about to reset it.
    fn waits_for_own_move(&self, run: &UndoRun, until: Option<f64>, now: f64) -> bool {
        let Some(action) = run.left.front() else {
            return false;
        };
        let origin = Origin::Undo(run.entry);
        let not_moved_yet =
            self.value_before_own_write(origin, action)
                .is_some_and(|(_, before)| {
                    before.map(Reported::SourceValue) == undo_now(self, &group_key(action))
                });
        until.is_some_and(|until| now < until)
            && not_moved_yet
            && self.held_after_own_write(origin, action)
    }

    /// The value the source field `action` sets had before an earlier write of the same apply or
    /// undo moved it; the state then holds the receiver's move, not the value to go back to.
    fn value_before_own_write(
        &self,
        origin: Origin,
        action: &Action,
    ) -> Option<(KnownSource, Option<InputValue>)> {
        let Action::SetSourceValue { source, value } = action else {
            return None;
        };
        let before = self
            .values_before_own_write
            .get(&origin)?
            .get(&(*source, value.field()))?;
        Some((*source, before.clone()))
    }

    /// Keeps, for a write of an apply or undo that may move another field of its source, that
    /// field's value now, unless an earlier write of the same apply or undo kept it already.
    fn remember_before_own_write(&mut self, origin: Origin, action: &Action) {
        let Action::SetSourceValue { source, value } = action else {
            return;
        };
        // The field is set from here on, so a later report of it is no move of an earlier
        // write. The report may come before this write's result is filed.
        self.awaited_moves
            .retain(|awaited| awaited.key != (*source, value.field()));
        // A click is no batch: nothing of its own follows it.
        if origin == Origin::Click {
            return;
        }
        let Some(moved) = moved_by_write(value.field()) else {
            return;
        };
        // Unanswered by the last read, the value known may be out of date, and an undo would set
        // it although the receiver held another one before this write.
        if !self.setup_list_answered(field_list(moved)) {
            return;
        }
        // From this write on, a move of the field is this apply's or undo's.
        self.awaited_moves
            .retain(|awaited| awaited.key != (*source, moved));
        let now = source_row(&self.state, *source).value(moved);
        self.values_before_own_write
            .entry(origin)
            .or_default()
            .entry((*source, moved))
            .or_insert(now);
    }

    /// Files a confirmed change; the time is the last tick's, as `on_result` has none.
    fn file(&mut self, recording: Recording) {
        let Recording {
            mut change,
            origin,
            clock,
        } = recording;
        let key = change.key;
        let before = change.before.clone();
        change.after = self.after_of(&change);
        let is_action = matches!(change.restore, Restore::NotReversible(_));
        let is_blocked = matches!(change.restore, Restore::Blocked(_));
        let awaits_report = !is_action && !is_blocked && change.after.is_none();
        let kind = match origin {
            Origin::Undo(of) => EntryKind::Undo { of },
            Origin::Click | Origin::Batch(_) if is_action => EntryKind::Action,
            Origin::Click | Origin::Batch(_) => EntryKind::Change,
        };
        let batch = match origin {
            Origin::Batch(token) => self.history_batches.get(&token).copied(),
            Origin::Undo(of) => self
                .undo_runs
                .iter()
                .find(|run| run.entry == of)
                .map(|run| run.batch),
            Origin::Click => None,
        };
        let at = self.last_tick.unwrap_or_default();
        let entry = self.history.file(at, clock, kind, change, batch);
        // The newest change of a control decides its after; an older one waits no longer.
        self.awaited_afters.retain(|awaited| awaited.key != key);
        // A value set since is no longer the move of an earlier own write.
        self.awaited_moves.retain(|awaited| {
            key != GroupKey::Control(ControlId::SourceSetup(awaited.key.0, awaited.key.1))
        });
        if awaits_report {
            self.awaited_afters
                .push(AwaitedAfter { entry, key, before });
        }
    }

    /// A set's from the action; otherwise the report, once it differs from the value before:
    /// until the change's event arrives the state still shows that value.
    fn after_of(&self, change: &Change) -> Option<Reported> {
        if let Some(sent) = sent_value(&change.action) {
            return Some(sent);
        }
        reported(self, &change.key).filter(|now| Some(now) != change.before.as_ref())
    }

    /// Ends what an apply or undo kept of its own writes. A source field one of them may move
    /// (`moved_by_write`) and that the apply or undo did not set itself is the receiver's doing
    /// while it moves after that write: it is listed in `entry` without being sent, so an undo
    /// sets it back too. The receiver may report the move only after the write's echo, so the
    /// field is awaited until `OWN_WRITE_FOLLOW_UP_SECONDS` after the end.
    fn settle_own_writes(&mut self, origin: Origin, entry: u64) {
        let Some(values) = self.values_before_own_write.remove(&origin) else {
            return;
        };
        let changes = self.history.changes_of(entry);
        let set_by_entry = |key: GroupKey| changes.iter().any(|change| change.key == key);
        let mut kept_modes = Vec::new();
        for ((source, field), before) in values {
            let key = GroupKey::Control(ControlId::SourceSetup(source, field));
            let written_by_entry = changes.iter().any(|change| {
                let GroupKey::Control(ControlId::SourceSetup(written, written_field)) = change.key
                else {
                    return false;
                };
                written == source && moved_by_write(written_field) == Some(field)
            });
            if !written_by_entry || set_by_entry(key) {
                continue;
            }
            // A removed connector leaves the mode as it was, but its return resets the mode:
            // the undo needs the mode listed although nothing moved.
            let now = source_row(&self.state, source).value(field);
            if removed_a_connector(changes, source) && before.is_some() && now == before {
                kept_modes.push((source, before));
                continue;
            }
            self.awaited_moves.push(AwaitedMove {
                entry,
                key: (source, field),
                before,
                until: None,
            });
        }
        for (source, before) in kept_modes {
            let Some(value) = before else {
                continue;
            };
            let action = Action::SetSourceValue {
                source,
                value: value.clone(),
            };
            let kept = Some(Reported::SourceValue(value.clone()));
            self.history.add_moved(
                entry,
                Change {
                    key: group_key(&action),
                    restore: source_restore(source, Some(value)),
                    action,
                    request: None,
                    before: kept.clone(),
                    after: kept,
                    distance_unit: None,
                    speaker_preset: None,
                    dirac_slot: None,
                    source: None,
                },
            );
        }
        self.file_awaited_moves();
    }

    fn file_awaited_moves(&mut self) {
        for awaited in std::mem::take(&mut self.awaited_moves) {
            let (source, field) = awaited.key;
            let now = source_row(&self.state, source).value(field);
            let Some(value) = now.filter(|now| Some(now) != awaited.before.as_ref()) else {
                self.awaited_moves.push(awaited);
                continue;
            };
            let action = Action::SetSourceValue {
                source,
                value: value.clone(),
            };
            let change = Change {
                key: group_key(&action),
                action,
                request: None,
                restore: source_restore(source, awaited.before.clone()),
                before: awaited.before.map(Reported::SourceValue),
                after: Some(Reported::SourceValue(value)),
                distance_unit: None,
                speaker_preset: None,
                dirac_slot: None,
                source: None,
            };
            self.history.add_moved(awaited.entry, change);
        }
    }

    /// Starts the wait of each move awaited since the last tick, and ends the waits that ran
    /// out.
    fn expire_awaited_moves(&mut self, now: f64) {
        self.awaited_moves.retain_mut(|awaited| {
            let until = *awaited
                .until
                .get_or_insert(now + OWN_WRITE_FOLLOW_UP_SECONDS);
            now < until
        });
    }

    fn expire_source_follow_up(&mut self, now: f64) {
        let Some(follow_up) = &mut self.source_follow_up else {
            return;
        };
        let until = *follow_up
            .until
            .get_or_insert(now + SOURCE_FOLLOW_UP_SECONDS);
        if now >= until {
            self.source_follow_up = None;
        }
    }

    fn fill_awaited_afters(&mut self) {
        for awaited in std::mem::take(&mut self.awaited_afters) {
            let reported_after =
                reported(self, &awaited.key).filter(|now| Some(now) != awaited.before.as_ref());
            match reported_after {
                Some(after) => self.history.set_after(awaited.entry, &awaited.key, after),
                None => self.awaited_afters.push(awaited),
            }
        }
    }

    fn close_answered_batches(&mut self) {
        let recordings = &self.recordings;
        let answered: Vec<u64> = self
            .closing_batches
            .iter()
            .copied()
            .filter(|token| {
                !recordings
                    .values()
                    .any(|recording| recording.origin == Origin::Batch(*token))
            })
            .collect();
        for token in answered {
            self.closing_batches.remove(&token);
            let Some(entry) = self.history_batches.remove(&token) else {
                self.values_before_own_write.remove(&Origin::Batch(token));
                continue;
            };
            self.settle_own_writes(Origin::Batch(token), entry);
            self.history.close_batch(entry);
        }
    }

    /// Releases a request that was submitted but never reached the receiver.
    pub fn cancel_pending(&mut self, request_id: RequestId) {
        self.pending.cancel(request_id);
        self.recordings.remove(&request_id);
        self.answer_awaited_reports(request_id, false);
        self.answer_undo(request_id, false);
        self.close_answered_batches();
    }

    /// A request the bridge would not take: releases it and tells the user that the receiver
    /// cannot be reached.
    pub fn not_sent(&mut self, request_id: RequestId) {
        self.cancel_pending(request_id);
        self.notice = Some(Notice::Unreachable);
    }

    /// A queue request is done once the snapshot shows the revision it was answered with, in
    /// whichever order the answer and the snapshot arrive; a failed page load is only logged.
    pub fn on_queue_result(&mut self, request_id: RequestId, result: Result<u64, Error>) {
        let is_page_load = self.queue_load == Some(request_id);
        if is_page_load {
            self.queue_load = None;
        }
        let made_in = self.queue_request_sessions.remove(&request_id);
        let session_ended = made_in.is_some_and(|session| session != self.queue_session);
        match result {
            Ok(_) if session_ended => self.on_result(request_id, Ok(())),
            Ok(revision) => {
                self.queue_waits.push((request_id, revision));
                self.end_queue_waits();
            }
            Err(error) if is_page_load => {
                tracing::warn!(%error, "next queue page not read");
                self.queue_load_refused_at = Some(self.queue_revision());
                self.pending.answer(request_id);
            }
            Err(error) => self.on_result(request_id, Err(error)),
        }
    }

    /// Whether the last page load was refused and the queue has not changed since.
    pub fn queue_load_refused(&self) -> bool {
        self.queue_load_refused_at == Some(self.queue_revision())
    }

    fn queue_stale(&self) -> bool {
        self.state
            .playback
            .as_ref()
            .is_some_and(|playback| playback.queue_stale)
    }

    /// The revisions waited for may never be shown now; a request still waiting is answered,
    /// since its edit was made.
    fn end_queue_session(&mut self) {
        self.queue_session += 1;
        if let Some(request_id) = self.queue_load.take() {
            self.pending.answer(request_id);
        }
        for (request_id, _) in std::mem::take(&mut self.queue_waits) {
            self.on_result(request_id, Ok(()));
        }
    }

    /// The standby hint misleads for a Dirac slot the receiver refuses with the zone on: filters
    /// that lost their calibration validity after a speaker layout change made the receiver drop
    /// slots to Off (2026-12-13); with valid filters it keeps the slot. A switch with its zone on
    /// was asked about, so its value shown is the receiver's.
    fn unconfirmed_notice(&self, control: ControlId) -> Notice {
        let (zone, not_taken) = match control {
            ControlId::Dirac => (Zone::Main, Notice::DiracNotTaken),
            ControlId::Source | SPEAKER_PRESET => (Zone::Main, Notice::SwitchNotTaken),
            ControlId::Zone2Source => (Zone::Zone2, Notice::SwitchNotTaken),
            _ => return Notice::Unconfirmed,
        };
        if self.zone_is_on(zone) == Some(true) {
            return not_taken;
        }
        Notice::Unconfirmed
    }

    fn queue_revision(&self) -> u64 {
        self.state
            .playback
            .as_ref()
            .map_or(0, |playback| playback.queue_revision)
    }

    fn end_queue_waits(&mut self) {
        let shown = self.queue_revision();
        let (done, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue_waits)
            .into_iter()
            .partition(|(_, revision)| *revision <= shown);
        self.queue_waits = waiting;
        for (request_id, _) in done {
            self.on_result(request_id, Ok(()));
        }
    }

    /// The core sent nothing for request `request_id`: the receiver had the value already. That is
    /// no change to list, except in an apply, where the receiver may have taken the value on after
    /// an earlier write of the same apply, and its undo has to set it back.
    pub fn on_already_set(&mut self, request_id: RequestId) {
        self.recordings.retain(|recorded, recording| {
            *recorded != request_id || matches!(recording.origin, Origin::Batch(_))
        });
        self.on_result(request_id, Ok(()));
    }

    /// Answers one request. The control shows `state` again either way: the receiver's value is
    /// the only truth. A result for a request that already timed out changes nothing.
    pub fn on_result(&mut self, request_id: RequestId, result: Result<(), Error>) {
        // Also after the lock was given up: the favourites changed all the same.
        let changed_favourites = self.favourites_change == Some(request_id);
        if changed_favourites {
            self.favourites_change = None;
            self.library_reread = result.is_ok();
        }
        if matches!(result, Err(Error::FavouriteMoved(_))) {
            self.library_reread = true;
        }
        let recording = self.recordings.remove(&request_id);
        let Some(control) = self.pending.answer(request_id) else {
            self.close_answered_batches();
            return;
        };
        self.answer_awaited_reports(request_id, result.is_ok());
        if let (Ok(()), Some(recording)) = (&result, recording) {
            self.file(recording);
        }
        self.answer_undo(request_id, result.is_ok());
        self.close_answered_batches();
        self.notice = match result {
            // Dropped because the user switched the zone off: nothing went wrong.
            Ok(_) | Err(Error::Superseded) => None,
            Err(Error::Unconfirmed { .. }) => Some(self.unconfirmed_notice(control)),
            Err(Error::Connection(_) | Error::Shutdown) => Some(Notice::Unreachable),
            Err(Error::HeosConnection(reason)) => {
                tracing::warn!(reason, ?request_id, "HEOS did not answer");
                let is_connected = self.connection == ConnectionState::Online;
                Some(if is_connected {
                    Notice::HeosSilent
                } else {
                    Notice::Unreachable
                })
            }
            Err(other) => {
                tracing::warn!(error = %other, ?request_id, "request refused");
                Some(Notice::Refused(Refusal::from(&other)))
            }
        };
    }
}

/// Whether `changes` take a connector of `source` away.
fn removed_a_connector(changes: &[Change], source: KnownSource) -> bool {
    changes.iter().any(|change| {
        matches!(
            &change.action,
            Action::SetSourceValue {
                source: written,
                value: InputValue::Connector(_, Connector::Off),
            } if *written == source
        )
    })
}

type SoundModeGroup = (Text, &'static [KnownSoundMode]);

const STEREO_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::Direct,
    KnownSoundMode::PureDirect,
    KnownSoundMode::Stereo,
    KnownSoundMode::MultiChannelStereo,
    KnownSoundMode::DsdDirect,
    KnownSoundMode::DsdPureDirect,
];

const DOLBY_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::DolbyDigital,
    KnownSoundMode::DolbyAtmos,
    KnownSoundMode::DolbyAudioDolbySurround,
    KnownSoundMode::DolbyAudioDolbyDigital,
    KnownSoundMode::DolbyAudioDolbyDigitalWithDolbySurround,
    KnownSoundMode::DolbyAudioDolbyDigitalWithNeuralX,
    KnownSoundMode::DolbyAudioDolbyDigitalPlus,
    KnownSoundMode::DolbyAudioDolbyDigitalPlusWithDolbySurround,
    KnownSoundMode::DolbyAudioDolbyDigitalPlusWithNeuralX,
    KnownSoundMode::DolbyAudioTrueHd,
    KnownSoundMode::DolbyAudioTrueHdWithDolbySurround,
    KnownSoundMode::DolbyAudioTrueHdWithNeuralX,
];

const DTS_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::DtsSurround,
    KnownSoundMode::DtsExpress,
    KnownSoundMode::DtsHd,
    KnownSoundMode::DtsHdWithDolbySurround,
    KnownSoundMode::DtsHdWithNeuralX,
    KnownSoundMode::DtsHdWithVirtualX,
    KnownSoundMode::DtsWithDolbySurround,
    KnownSoundMode::DtsWithNeuralX,
    KnownSoundMode::DtsWithVirtualX,
    KnownSoundMode::DtsX,
    KnownSoundMode::DtsXWithVirtualX,
    KnownSoundMode::ImaxDts,
    KnownSoundMode::ImaxDtsWithNeuralX,
    KnownSoundMode::ImaxDtsWithVirtualX,
    KnownSoundMode::ImaxDtsX,
    KnownSoundMode::ImaxDtsXWithVirtualX,
    KnownSoundMode::NeuralX,
    KnownSoundMode::VirtualX,
];

const MULTI_CHANNEL_INPUT_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::MultiChIn,
    KnownSoundMode::MultiChIn71,
    KnownSoundMode::MultiChInWithDolbySurround,
    KnownSoundMode::MultiChInWithNeuralX,
    KnownSoundMode::MultiChInWithVirtualX,
];

const OTHER_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::RockArena,
    KnownSoundMode::JazzClub,
    KnownSoundMode::MonoMovie,
    KnownSoundMode::Matrix,
    KnownSoundMode::VideoGame,
    KnownSoundMode::Auro3d,
    KnownSoundMode::Auro2dSurround,
    KnownSoundMode::MpegH,
];

/// Every known sound mode in its picker group, exactly once; the menu view sorts the receiver's
/// entries by it.
const SOUND_MODE_GROUPS: &[SoundModeGroup] = &[
    (Text::SoundGroupStereo, STEREO_MODES),
    (Text::SoundGroupDolby, DOLBY_MODES),
    (Text::SoundGroupDts, DTS_MODES),
    (Text::SoundGroupMultiChannelInput, MULTI_CHANNEL_INPUT_MODES),
    (Text::SoundGroupOther, OTHER_MODES),
];

pub fn sound_mode_text(language: Language, mode: &SoundMode) -> String {
    if is_all_zone_stereo_mode(mode) {
        return tr(language, Text::AllZoneStereo).to_owned();
    }
    mode.to_string()
}

/// The current sound mode in the menu's words. The menu arrives about 1.5 s after the mode, and
/// the one sent while All Zone Stereo runs marks another mode: an active entry known to mean
/// another mode than the reported one does not name it.
pub fn menu_sound_mode_text(
    language: Language,
    menu: &SoundModeMenu,
    reported: Option<&SoundMode>,
) -> Option<String> {
    let names_reported = |name: &str| match reported {
        Some(SoundMode::Known(mode)) => menu_sound_mode(name).is_none_or(|it| it.mode == *mode),
        Some(other) => !is_all_zone_stereo_mode(other),
        None => true,
    };
    let active = menu.entries.iter().find(|entry| entry.active);
    active
        .filter(|entry| names_reported(&entry.name))
        .map(|entry| entry.name.clone())
        .or_else(|| reported.map(|mode| sound_mode_text(language, mode)))
}

/// One entry of the receiver's sound mode menu as the picker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuChoice {
    pub name: String,
    pub active: bool,
}

/// The entries of `category` in the receiver's order, under the picker's groups; a name the
/// table does not map goes under "Other", and empty groups are left out.
pub fn sound_mode_menu_view(
    menu: &SoundModeMenu,
    category: KnownSoundModeCategory,
) -> Vec<(Text, Vec<MenuChoice>)> {
    let wanted = SoundModeCategory::Known(category);
    let group_of = |name: &str| {
        let mode = menu_sound_mode(name)?.mode;
        SOUND_MODE_GROUPS
            .iter()
            .find(|(_, modes)| modes.contains(&mode))
            .map(|(group, _)| *group)
    };
    let mut groups: Vec<(Text, Vec<MenuChoice>)> = SOUND_MODE_GROUPS
        .iter()
        .map(|(group, _)| (*group, Vec::new()))
        .collect();
    for entry in menu.entries.iter().filter(|entry| entry.category == wanted) {
        let group = group_of(&entry.name).unwrap_or(Text::SoundGroupOther);
        if let Some((_, choices)) = groups.iter_mut().find(|(text, _)| *text == group) {
            choices.push(MenuChoice {
                name: entry.name.clone(),
                active: entry.active,
            });
        }
    }
    groups.retain(|(_, choices)| !choices.is_empty());
    groups
}

/// The picker's list without the receiver's menu: only the modes it takes as a direct set, since
/// it ignores the others or lands on another mode. Empty groups are left out.
pub fn settable_sound_mode_groups() -> Vec<(Text, Vec<KnownSoundMode>)> {
    SOUND_MODE_GROUPS
        .iter()
        .map(|(group, modes)| {
            let settable = modes
                .iter()
                .copied()
                .filter(|mode| is_directly_settable(*mode))
                .collect::<Vec<_>>();
            (*group, settable)
        })
        .filter(|(_, modes)| !modes.is_empty())
        .collect()
}

/// Whether `setting` is the value zone 2 last reported.
fn is_reported(settings: &Zone2Settings, setting: Zone2Setting) -> bool {
    match setting {
        Zone2Setting::Bass(decibels) => settings.bass == Some(decibels),
        Zone2Setting::Treble(decibels) => settings.treble == Some(decibels),
        Zone2Setting::ChannelLevel {
            channel: Zone2Channel::FrontLeft,
            decibels,
        } => settings.front_left == Some(decibels),
        Zone2Setting::ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels,
        } => settings.front_right == Some(decibels),
        Zone2Setting::Channels(channels) => settings.channels == Some(channels),
        Zone2Setting::HighPass(on) => settings.high_pass == Some(on),
        Zone2Setting::HdmiAudio(audio) => settings.hdmi_audio == Some(audio),
        Zone2Setting::AutoStandby(standby) => settings.auto_standby == Some(standby),
    }
}

/// A lost connection or a state reset: nothing queued before it may be sent after it.
fn ends_connection(event: &Event) -> bool {
    match event {
        Event::StateReset => true,
        Event::Connection(connection) => *connection != ConnectionState::Online,
        Event::Changed(_)
        | Event::UnrecognisedLine(_)
        | Event::SpeakerMapExpected(_)
        | Event::HdmiRead
        | Event::DiracSlotReported
        | Event::PlaybackFailed { .. } => false,
    }
}

fn ends_playback_session(event: &Event) -> bool {
    matches!(event, Event::Changed(Changed::Playback(None))) || ends_connection(event)
}

/// A new title or playback without a position: time counted before belongs to what played before.
fn ends_playback_continuity(event: &Event) -> bool {
    match event {
        Event::Changed(Changed::Media(_)) => true,
        Event::Changed(Changed::Playback(playback)) => playback
            .as_ref()
            .is_none_or(|playback| playback.progress.is_none()),
        _ => ends_connection(event),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use denon_core::{Availability, DynamicCompression, SoundDetail, SoundDetailKind};
    use denon_core::{
        Capabilities, Changed, ConnectionState, Error, Event, HeosPlayback, KnownSoundMode,
        KnownSoundModeCategory, MAXIMUM_SET_DECIBELS, MenuKey, PlayState, PlaybackCommand,
        QueueCommand, QuietRefusal, ReceiverState, Snapshot, SoundMode, SoundModeCategory,
        SoundModeMenu, SoundModeMenuEntry, SourceInfo, Volume, Zone,
    };
    use denon_core::{LibraryIds, LibraryItem, LibraryItemKind, LibraryPage};
    use tokio::time::Instant;

    use super::*;
    use crate::appearance::VolumeScale;
    use crate::model::action::{Action, ControlId, Origin, Outcome, Refusal};
    use crate::model::history::{Entry, EntryKind, UndoPlan, UndoRead};
    use crate::model::history_values::{Reported, Restore};
    use crate::model::inputs::InputValue;
    use crate::model::pending::{PENDING_TIMEOUT_SECONDS, RequestId};
    use crate::model::remote::{self, RemoteKey};
    use crate::text::Language;

    fn capabilities(zones: u8) -> Capabilities {
        Capabilities {
            model: "Test".to_owned(),
            mac: None,
            zones,
            has_dirac: true,
            has_audyssey: false,
            maximum_volume: None,
            supported_commands: BTreeSet::new(),
            sources: Vec::new(),
            quick_select_slots: None,
        }
    }

    /// A speaker setup read in which the receiver answered every list.
    fn speaker_read() -> SpeakerSetupDetails {
        SpeakerSetupDetails::Read(SpeakerSetupRead {
            layout: None,
            answered: denon_core::SpeakerSetupKind::ALL
                .map(QueryTarget::SpeakerSetup)
                .to_vec(),
        })
    }

    /// A source setup read in which the receiver answered every list.
    fn source_read() -> InputSetupDetails {
        InputSetupDetails::Read(InputSetupRead {
            page: None,
            answered: denon_core::SOURCE_SETUP_LISTS.to_vec(),
        })
    }

    /// The source setup read an undo starts, answered for every list.
    fn answer_source_setup_read(model: &mut DeviceModel) {
        let read = model.start_input_setup_read();
        model.answer_input_setup_read(read, source_read());
    }

    fn snapshot(connection: ConnectionState, zones: u8) -> Snapshot {
        Snapshot {
            connection,
            state: ReceiverState::default(),
            capabilities: Some(capabilities(zones)),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        }
    }

    #[test]
    fn the_receivers_quick_select_slots_are_offered() {
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        if let Some(capabilities) = snapshot.capabilities.as_mut() {
            capabilities.quick_select_slots = Some(4);
        }
        let model = DeviceModel::from_snapshot("Living room", snapshot);
        assert_eq!(model.quick_select_slots(), 1..=4);
        let unknown = online_model();
        assert_eq!(unknown.quick_select_slots(), QUICK_SELECT_SLOTS);
    }

    /// A slider target from before a lost connection must not be sent
    /// after it, even when the loss and the reconnect arrive before the next tick.
    #[test]
    fn batched_reconnect_discards_the_waiting_slider_target() {
        for zone in [Zone::Main, Zone::Zone2] {
            let mut model = online_model();
            let first = Action::SetVolume {
                zone,
                decibels: -40.0,
            };
            assert!(matches!(
                model.submit(&first, Origin::Click, 0.0, CLOCK, false),
                Outcome::Send(..)
            ));
            let waiting = Action::SetVolume {
                zone,
                decibels: -39.0,
            };
            assert_eq!(
                model.submit(&waiting, Origin::Click, 0.05, CLOCK, false),
                Outcome::Deferred
            );
            model.apply(&Event::Connection(ConnectionState::Disconnected), || {
                snapshot(ConnectionState::Disconnected, 2)
            });
            model.apply(&Event::StateReset, || snapshot(ConnectionState::Online, 2));
            model.apply(&Event::Connection(ConnectionState::Online), || {
                snapshot(ConnectionState::Online, 2)
            });
            assert!(model.tick(1.0, false).is_empty(), "{zone:?}");
        }
    }

    /// A title change is no connection boundary: a slider target waiting meanwhile is sent.
    #[test]
    fn title_change_keeps_the_waiting_slider_target() {
        let mut model = online_model();
        let first = Action::SetVolume {
            zone: Zone::Main,
            decibels: -40.0,
        };
        model.submit(&first, Origin::Click, 0.0, CLOCK, false);
        let waiting = Action::SetVolume {
            zone: Zone::Main,
            decibels: -39.0,
        };
        assert_eq!(
            model.submit(&waiting, Origin::Click, 0.05, CLOCK, false),
            Outcome::Deferred
        );
        model.apply(&Event::Changed(Changed::Media(None)), || {
            snapshot(ConnectionState::Online, 2)
        });
        assert_eq!(model.tick(1.0, false).len(), 1);
    }

    /// A title change starts a new progress history even when the new
    /// report has the old values and arrives before the next tick.
    #[test]
    fn title_change_starts_a_fresh_progress_history() {
        for boundary in [Event::Changed(Changed::Media(None)), Event::StateReset] {
            let mut model = playing_model(PlayState::Play);
            model.tick(10.0, false);
            model.tick(13.0, false);
            let state = model.state.clone();
            model.apply(&boundary, || Snapshot {
                connection: ConnectionState::Online,
                state: state.clone(),
                capabilities: Some(capabilities(2)),
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            });
            let shown = model.shown_progress(13.0).expect("progress");
            assert_eq!(
                shown.position,
                std::time::Duration::from_secs(198),
                "{boundary:?}"
            );
        }
    }

    #[test]
    fn a_forgotten_speaker_setup_is_not_read_again() {
        let mut model = online_model();
        model.speaker_setup_details = Some(speaker_read());
        model.forget_speaker_setup();
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(!model.take_speaker_setup_reread());
    }

    /// A reconnect empties the state; the model asks for a new speaker
    /// setup read once it is online again, also while the window is minimised (no `ui()` then).
    #[test]
    fn speaker_setup_reads_again_after_a_reconnect() {
        let mut model = online_model();
        assert!(!model.take_speaker_setup_reread());
        model.speaker_setup_details = Some(speaker_read());
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(!model.take_speaker_setup_reread(), "no reconnect yet");
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert!(!model.take_speaker_setup_reread(), "not online yet");
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(model.take_speaker_setup_reread());
        assert!(!model.take_speaker_setup_reread(), "asked once");
    }

    /// A reconnect empties the source lists, and only names and hiding come back on their own:
    /// an open Inputs window then showed every connector as unassigned.
    #[test]
    fn the_input_setup_is_read_again_after_a_reconnect() {
        let mut model = online_model();
        let read = model.start_input_setup_read();
        model.answer_input_setup_read(read, source_read());
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        assert!(!model.take_input_setup_reread(), "not online yet");
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(model.take_input_setup_reread());
        assert!(!model.take_input_setup_reread(), "asked once");
    }

    /// A window that closed asked for nothing more: a reconnect read its inputs again anyway,
    /// and a late answer of an older read could land in a new opening.
    #[test]
    fn a_forgotten_input_setup_is_not_read_again_and_late_answers_are_dropped() {
        let mut model = online_model();
        let read = model.start_input_setup_read();
        model.forget_input_setup();
        model.answer_input_setup_read(read, source_read());
        assert_eq!(model.input_setup(), None, "a late answer");
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(!model.take_input_setup_reread());
    }

    /// Write probe 2026-10-25: `SPPR 2` loads another speaker configuration, so the present
    /// speakers and the unit of an open setup may no longer match.
    #[test]
    fn speaker_setup_reads_again_after_a_preset_switch() {
        use denon_core::{Changed, DeviceDetail, SpeakerPreset};
        let snapshot_with = |preset: Option<SpeakerPreset>| {
            let mut snapshot = snapshot(ConnectionState::Online, 2);
            if let Some(preset) = preset {
                let detail = DeviceDetail::SpeakerPreset(preset);
                snapshot.state.device.details.insert(detail.kind(), detail);
            }
            snapshot
        };
        let switched_to =
            |preset| Event::Changed(Changed::DeviceDetail(DeviceDetail::SpeakerPreset(preset)));
        let mut model = online_model();
        model.speaker_setup_details = Some(speaker_read());
        model.apply(&switched_to(SpeakerPreset::One), || {
            snapshot_with(Some(SpeakerPreset::One))
        });
        assert!(
            !model.take_speaker_setup_reread(),
            "first report, no switch"
        );
        model.apply(&switched_to(SpeakerPreset::Two), || {
            snapshot_with(Some(SpeakerPreset::Two))
        });
        assert!(model.take_speaker_setup_reread());

        let mut never_read = online_model();
        never_read.apply(&switched_to(SpeakerPreset::One), || {
            snapshot_with(Some(SpeakerPreset::One))
        });
        never_read.apply(&switched_to(SpeakerPreset::Two), || {
            snapshot_with(Some(SpeakerPreset::Two))
        });
        assert!(!never_read.take_speaker_setup_reread());
    }

    /// "Not reachable" stayed above the controls of a receiver back online.
    #[test]
    fn a_notice_of_the_lost_connection_ends_when_the_receiver_is_back() {
        let mut model = online_model();
        let action = Action::ZonePower {
            zone: Zone::Main,
            on: true,
        };
        let Outcome::Send(_, request_id) = model.submit(&action, Origin::Click, 0.0, CLOCK, false)
        else {
            panic!("the action is sent");
        };
        model.on_result(request_id, Err(Error::Connection("down".to_owned())));
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert_eq!(model.notice(), None);
    }

    #[test]
    fn speaker_setup_never_read_is_not_read_after_a_reconnect() {
        let mut model = online_model();
        let no_snapshot = || -> Snapshot { unreachable!("connection events carry no state") };
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(!model.take_speaker_setup_reread());
    }

    /// Later than a confirmed source switch plus two HEOS replies, within the lock's three
    /// (player list, now playing before a skip, the command).
    const HEOS_STILL_ANSWERING: f64 = 12.0;

    fn favourite() -> LibraryItem {
        LibraryItem {
            name: "Morning".to_owned(),
            kind: LibraryItemKind::Station,
            ids: LibraryIds {
                source_id: 1028,
                container_id: None,
                media_id: Some("s1".to_owned()),
                preset: Some(1),
            },
            image_url: None,
        }
    }

    #[test]
    fn a_library_request_stays_locked_while_heos_may_still_answer() {
        let mut model = online_model();
        let action = Action::PlayLibraryItem {
            item: favourite(),
            switch_to_net: true,
        };
        model.submit(&action, Origin::Click, 0.0, CLOCK, false);
        model.tick(HEOS_STILL_ANSWERING, false);
        assert!(model.pending().is_pending(ControlId::Library));
    }

    #[test]
    fn a_playback_command_stays_locked_while_heos_may_still_answer() {
        let mut model = online_model();
        model.submit(
            &Action::Playback(PlaybackCommand::Next),
            Origin::Click,
            0.0,
            CLOCK,
            false,
        );
        model.tick(HEOS_STILL_ANSWERING, false);
        assert!(model.pending().is_pending(ControlId::Playback));
    }

    /// A removal confirmed after its lock was given up left the removed favourite listed.
    #[test]
    fn a_late_confirmed_removal_still_reads_the_list_again() {
        let mut model = online_model();
        model.library = Some(LibraryView::Read(
            LibrarySection::Favourites,
            LibraryPage::default(),
        ));
        let Outcome::Library { request, .. } = model.submit(
            &Action::RemoveFavourite(favourite()),
            Origin::Click,
            0.0,
            CLOCK,
            false,
        ) else {
            panic!("a library request");
        };
        model.tick(1000.0, false);
        model.on_result(request, Ok(()));
        assert_eq!(
            model.take_library_reread(),
            Some(LibrarySection::Favourites)
        );
    }

    #[test]
    fn a_signed_out_command_tells_to_sign_in() {
        let mut model = online_model();
        let Outcome::Library { request, .. } =
            model.submit(&Action::AddFavourite, Origin::Click, 0.0, CLOCK, false)
        else {
            panic!("a library request");
        };
        model.on_result(
            request,
            Err(Error::HeosSignedOut("HEOS: not logged in".to_owned())),
        );
        assert_eq!(model.notice().map(Notice::text), Some(Text::SignInHeos));
    }

    fn online_model() -> DeviceModel {
        DeviceModel::from_snapshot("Living room", snapshot(ConnectionState::Online, 2))
    }

    /// The menu of a PCM 5.1 signal (measured 2026-10-23).
    const PCM_MENU: &str =
        include_str!("../../../denon-protocol/tests/fixtures/telnet/x3800h_sound_mode_menu.txt");
    const MENU_PREFIX: &str = "OPSMLALL ";

    fn pcm_menu(active_category: &str, active_name: &str) -> SoundModeMenu {
        let entries = PCM_MENU
            .lines()
            .filter_map(|line| line.strip_prefix(MENU_PREFIX))
            .filter(|entry| *entry != "END")
            .map(|entry| SoundModeMenuEntry {
                category: SoundModeCategory::from_token(&entry[..3]),
                number: entry[3..5].parse().unwrap(),
                active: &entry[..3] == active_category && &entry[6..] == active_name,
                name: entry[6..].to_owned(),
            })
            .collect();
        SoundModeMenu {
            entries,
            category: Some(SoundModeCategory::from_token(active_category)),
        }
    }

    fn model_with_menu() -> DeviceModel {
        let mut model = online_model();
        model.state.audio.sound_mode_menu = Some(pcm_menu("MOV", "Multi Ch In"));
        model
    }

    fn names(choices: &[MenuChoice]) -> Vec<&str> {
        choices.iter().map(|choice| choice.name.as_str()).collect()
    }

    #[test]
    fn menu_entry_is_sent_as_one_selection() {
        let mut model = model_with_menu();
        let action = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Multi In + DSurr".to_owned(),
        };
        let outcome = model.submit(&action, Origin::Click, 10.0, CLOCK, false);
        let Outcome::SelectSoundModeEntry { category, name, .. } = outcome else {
            panic!("a menu selection, got {outcome:?}");
        };
        assert_eq!(
            (category, name.as_str()),
            (KnownSoundModeCategory::Movie, "Multi In + DSurr")
        );
        assert!(model.pending().is_pending(ControlId::SoundMode));
        let menu = model.state.audio.sound_mode_menu.as_ref().unwrap();
        let expected = 10.0 + denon_core::selection_deadline(menu).as_secs_f64();
        assert!(model.pending().next_deadline().unwrap() > expected);
    }

    fn playing_model(state: PlayState) -> DeviceModel {
        let mut model = online_model();
        model.state.playback = Some(HeosPlayback {
            state,
            progress: Some(denon_core::Progress {
                position: std::time::Duration::from_secs(198),
                duration: Some(std::time::Duration::from_secs(245)),
            }),
            ..HeosPlayback::default()
        });
        model
    }

    #[test]
    fn progress_repaints_each_second_while_playing() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        assert_eq!(model.next_deadline(), Some(11.0));
        let mut paused = playing_model(PlayState::Pause);
        paused.tick(10.0, false);
        assert_eq!(paused.next_deadline(), None);
    }

    /// No event comes while paused, so resuming must not count the pause.
    #[test]
    fn resume_after_pause_does_not_jump_ahead() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.state = PlayState::Pause;
        }
        model.tick(11.0, false);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.state = PlayState::Play;
        }
        model.tick(130.0, false);
        // One second played before the pause, half a second after it (the
        // pause keeps the shown position instead of falling back to the report).
        let shown = model.shown_progress(130.5).expect("progress");
        assert_eq!(shown.position, std::time::Duration::from_millis(199_500));
    }

    /// Pausing keeps the position already shown, resuming adds only the
    /// time played after it.
    #[test]
    fn pausing_between_progress_events_keeps_the_shown_position() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        model.tick(13.0, false);
        let seconds = |model: &DeviceModel, now: f64| {
            model
                .shown_progress(now)
                .expect("progress")
                .position
                .as_secs_f64()
        };
        assert_eq!(seconds(&model, 13.0), 201.0);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.state = PlayState::Pause;
        }
        model.tick(13.0, false);
        assert_eq!(seconds(&model, 13.0), 201.0);
        model.tick(60.0, false);
        assert_eq!(seconds(&model, 60.0), 201.0);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.state = PlayState::Play;
        }
        model.tick(60.0, false);
        assert_eq!(seconds(&model, 61.0), 202.0);
    }

    #[test]
    fn shown_progress_counts_from_the_first_tick_after_the_event() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        model.tick(11.0, false);
        let shown = model.shown_progress(12.5).expect("progress");
        assert_eq!(shown.position, std::time::Duration::from_millis(200_500));
        assert_eq!(shown.duration, Some(std::time::Duration::from_secs(245)));
    }

    fn tell_progress(model: &mut DeviceModel, seconds: u64, age: f64) {
        let mut told = model.state.playback.clone().unwrap_or_default();
        told.progress = Some(denon_core::Progress {
            position: std::time::Duration::from_secs(seconds),
            duration: Some(std::time::Duration::from_secs(245)),
        });
        let event = Event::Changed(Changed::Playback(Some(told.clone())));
        let mut state = model.state.clone();
        state.playback = Some(told);
        model.note_progress_age(&event, std::time::Duration::from_secs_f64(age));
        model.apply(&event, || Snapshot {
            state,
            ..snapshot(ConnectionState::Online, 1)
        });
    }

    fn shown_seconds(model: &DeviceModel, now: f64) -> f64 {
        let shown = model.shown_progress(now).expect("progress");
        shown.position.as_secs_f64()
    }

    /// A minimised window draws no frame, so what came meanwhile is taken only when it opens: the
    /// position jumped back by as much as the last report was old.
    #[test]
    fn a_report_taken_late_does_not_set_the_position_back() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        // Reports of 203 and 208 seconds came after 5 and 10 seconds, the window opens after 14.
        tell_progress(&mut model, 203, 9.0);
        tell_progress(&mut model, 208, 4.0);
        model.tick(24.0, false);
        assert_eq!(shown_seconds(&model, 24.0), 212.0);
        assert_eq!(shown_seconds(&model, 25.0), 213.0);
    }

    /// What else HEOS tells carries the same position once more, which is then older than that.
    #[test]
    fn a_change_of_the_mode_does_not_make_the_position_newer() {
        let mut model = playing_model(PlayState::Play);
        model.tick(10.0, false);
        tell_progress(&mut model, 203, 4.0);
        tell_progress(&mut model, 203, 1.0);
        model.tick(19.0, false);
        assert_eq!(shown_seconds(&model, 19.0), 207.0);
    }

    const TITLE: u64 = 7;

    fn seek(seconds: u64) -> Action {
        Action::Seek {
            title: TITLE,
            position: std::time::Duration::from_secs(seconds),
        }
    }

    fn told(title: u64, seconds: u64, jump_count: u64) -> HeosPlayback {
        HeosPlayback {
            state: PlayState::Play,
            progress: Some(denon_core::Progress {
                position: std::time::Duration::from_secs(seconds),
                duration: Some(std::time::Duration::from_secs(200)),
            }),
            can_seek: true,
            title_revision: title,
            jump_count,
            ..HeosPlayback::default()
        }
    }

    fn tell_playback(model: &mut DeviceModel, playback: HeosPlayback) {
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        snapshot.state.playback = Some(playback.clone());
        let event = Event::Changed(Changed::Playback(Some(playback)));
        model.note_progress_age(&event, std::time::Duration::ZERO);
        model.apply(&event, || snapshot);
    }

    fn seekable_model() -> DeviceModel {
        let mut model = online_model();
        tell_playback(&mut model, told(TITLE, 50, 0));
        model.tick(1.0, false);
        model
    }

    fn shown_second(model: &DeviceModel, now: f64) -> u64 {
        model
            .shown_progress(now)
            .expect("progress")
            .position
            .as_secs()
    }

    /// The result can arrive a frame before the playback that tells the jump, or after it.
    #[test]
    fn a_jump_shows_its_target_whichever_of_result_and_playback_comes_first() {
        for result_first in [true, false] {
            let mut model = seekable_model();
            let request = send_seek(&mut model, 120);
            assert_eq!(shown_second(&model, 2.0), 120);
            if result_first {
                model.on_result(request, Ok(()));
                model.tick(2.0, false);
                assert_eq!(shown_second(&model, 2.0), 120);
            }
            tell_playback(&mut model, told(TITLE, 120, 1));
            model.tick(2.0, false);
            assert_eq!(shown_second(&model, 2.0), 120);
            if !result_first {
                model.on_result(request, Ok(()));
            }
            assert_eq!(shown_second(&model, 5.0), 123, "{result_first}");
            assert!(!is_pending(&model, ControlId::Seek));
        }
    }

    fn send_seek(model: &mut DeviceModel, seconds: u64) -> RequestId {
        let outcome = model.submit(&seek(seconds), Origin::Click, 2.0, CLOCK, false);
        let Outcome::Seek { title, request, .. } = outcome else {
            panic!("a jump, got {outcome:?}");
        };
        assert_eq!(title, TITLE);
        request
    }

    /// Without the count of jumps the place told before would go on being counted from.
    #[test]
    fn a_jump_to_the_place_told_last_starts_there_again() {
        let mut model = seekable_model();
        assert_eq!(shown_second(&model, 9.0), 58);
        let request = send_seek(&mut model, 50);
        model.on_result(request, Ok(()));
        tell_playback(&mut model, told(TITLE, 50, 1));
        model.tick(9.0, false);
        assert_eq!(shown_second(&model, 10.0), 51);
    }

    #[test]
    fn a_refused_jump_shows_the_position_again_and_says_so() {
        let mut model = seekable_model();
        let request = send_seek(&mut model, 120);
        model.on_result(request, Err(Error::DeviceReported("710".to_owned())));
        assert_eq!(shown_second(&model, 3.0), 52);
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::DeviceReported))
        );
    }

    /// The title or the source changed first: nothing went wrong.
    #[test]
    fn a_jump_overtaken_by_the_next_title_says_nothing() {
        let mut model = seekable_model();
        let request = send_seek(&mut model, 120);
        tell_playback(&mut model, told(TITLE + 1, 3, 0));
        model.tick(3.0, false);
        assert_eq!(shown_second(&model, 3.0), 3);
        model.on_result(request, Err(Error::Superseded));
        assert_eq!(model.notice(), None);
    }

    #[test]
    fn a_jump_for_another_title_or_without_the_offer_is_dropped() {
        let mut next = seekable_model();
        tell_playback(&mut next, told(TITLE + 1, 3, 0));
        let mut without_offer = seekable_model();
        let mut playback = told(TITLE, 50, 0);
        playback.can_seek = false;
        tell_playback(&mut without_offer, playback);
        let mut offline = seekable_model();
        offline.connection = ConnectionState::Disconnected;
        for mut model in [next, without_offer, offline] {
            let outcome = model.submit(&seek(120), Origin::Click, 2.0, CLOCK, false);
            assert_eq!(outcome, Outcome::Dropped);
            assert!(!is_pending(&model, ControlId::Seek));
        }
    }

    /// Ctrl+Z takes back settings; the music has played on since.
    #[test]
    fn a_jump_is_not_in_the_history() {
        let mut model = seekable_model();
        let request = send_seek(&mut model, 120);
        model.on_result(request, Ok(()));
        assert!(entries(&model).is_empty());
        assert_eq!(model.newest_to_undo(), None);
    }

    #[test]
    fn playback_action_is_submitted_with_a_request_id() {
        let mut model = online_model();
        let outcome = model.submit(
            &Action::Playback(PlaybackCommand::Pause),
            Origin::Click,
            0.0,
            CLOCK,
            false,
        );
        let Outcome::Playback { command, .. } = outcome else {
            panic!("a playback command, got {outcome:?}");
        };
        assert_eq!(command, PlaybackCommand::Pause);
        assert!(model.pending().is_pending(ControlId::Playback));
    }

    fn queue_request(model: &mut DeviceModel, action: Action) -> RequestId {
        match model.submit(&action, Origin::Click, 0.0, CLOCK, false) {
            Outcome::Queue { request, .. } | Outcome::ExtendQueue { request } => request,
            other => panic!("a queue request, got {other:?}"),
        }
    }

    fn remove_first(model: &mut DeviceModel) -> RequestId {
        queue_request(model, Action::Queue(QueueCommand::Remove { queue_id: 1 }))
    }

    /// The snapshot after the session published a queue under `revision`.
    fn show_queue_revision(model: &mut DeviceModel, revision: u64) {
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        snapshot.state = model.state.clone();
        let playback = HeosPlayback {
            queue_revision: revision,
            queue_content_revision: revision,
            ..HeosPlayback::default()
        };
        snapshot.state.playback = Some(playback.clone());
        model.apply(&Event::Changed(Changed::Playback(Some(playback))), || {
            snapshot
        });
    }

    #[test]
    fn queue_controls_wait_until_the_new_queue_arrives() {
        let mut model = online_model();
        show_queue_revision(&mut model, 4);
        let request = remove_first(&mut model);
        assert!(model.pending().is_pending(ControlId::Queue));
        model.on_queue_result(request, Ok(5));
        assert!(model.pending().is_pending(ControlId::Queue));
        show_queue_revision(&mut model, 5);
        assert!(!model.pending().is_pending(ControlId::Queue));
        assert_eq!(model.notice(), None);
    }

    #[test]
    fn a_new_queue_before_the_result_ends_the_wait_at_the_result() {
        let mut model = online_model();
        let request = remove_first(&mut model);
        show_queue_revision(&mut model, 5);
        assert!(model.pending().is_pending(ControlId::Queue));
        model.on_queue_result(request, Ok(5));
        assert!(!model.pending().is_pending(ControlId::Queue));
    }

    #[test]
    fn an_unrelated_revision_does_not_end_the_wait() {
        let mut model = online_model();
        let request = remove_first(&mut model);
        model.on_queue_result(request, Ok(6));
        show_queue_revision(&mut model, 5);
        assert!(model.pending().is_pending(ControlId::Queue));
    }

    #[test]
    fn a_failed_queue_command_ends_the_wait() {
        let mut model = online_model();
        let request = remove_first(&mut model);
        model.on_queue_result(request, Err(Error::DeviceReported("refused".to_owned())));
        assert!(!model.pending().is_pending(ControlId::Queue));
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::DeviceReported))
        );
    }

    #[test]
    fn a_page_load_waits_for_its_revision() {
        let mut model = online_model();
        let request = queue_request(&mut model, Action::ExtendQueue);
        assert!(model.pending().is_pending(ControlId::QueueLoad));
        assert!(!model.pending().is_pending(ControlId::Queue));
        model.on_queue_result(request, Ok(2));
        assert!(model.pending().is_pending(ControlId::QueueLoad));
        show_queue_revision(&mut model, 2);
        assert!(!model.pending().is_pending(ControlId::QueueLoad));
    }

    /// Loading more happens on its own while scrolling; a refusal there is not the user's.
    #[test]
    fn a_failed_page_load_shows_no_notice() {
        let mut model = online_model();
        let request = queue_request(&mut model, Action::ExtendQueue);
        model.on_queue_result(request, Err(Error::DeviceReported("refused".to_owned())));
        assert!(!model.pending().is_pending(ControlId::QueueLoad));
        assert_eq!(model.notice(), None);
    }

    /// A page HEOS keeps refusing must not be asked for again every frame.
    #[test]
    fn a_refused_page_is_not_asked_for_again_until_the_queue_changes() {
        let mut model = online_model();
        show_queue_revision(&mut model, 3);
        assert!(!model.queue_load_refused());
        let request = queue_request(&mut model, Action::ExtendQueue);
        model.on_queue_result(request, Err(Error::DeviceReported("refused".to_owned())));
        assert!(model.queue_load_refused());
        show_queue_revision(&mut model, 4);
        assert!(!model.queue_load_refused());
    }

    fn end_playback_session(model: &mut DeviceModel) {
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        snapshot.state = model.state.clone();
        snapshot.state.playback = None;
        model.apply(&Event::Changed(Changed::Playback(None)), || snapshot);
    }

    /// A refusal belongs to the queue it was answered for; the next session's has a later
    /// revision.
    #[test]
    fn a_page_refused_in_an_ended_session_does_not_block_the_next_session() {
        let mut model = online_model();
        show_queue_revision(&mut model, 1);
        let request = queue_request(&mut model, Action::ExtendQueue);
        model.on_queue_result(request, Err(Error::DeviceReported("Busy".to_owned())));
        assert!(model.queue_load_refused());
        end_playback_session(&mut model);
        show_queue_revision(&mut model, 2);
        assert!(!model.queue_load_refused());
    }

    /// The revision an edit was answered with may never be shown once its session has ended.
    #[test]
    fn a_queue_wait_ends_with_its_playback_session() {
        let mut model = online_model();
        show_queue_revision(&mut model, 4);
        let request = remove_first(&mut model);
        model.on_queue_result(request, Ok(5));
        end_playback_session(&mut model);
        assert!(!model.pending().is_pending(ControlId::Queue));
    }

    /// The same for an answer that arrives only after the end, before the next session shows a
    /// queue.
    #[test]
    fn a_queue_answer_after_its_session_ended_ends_the_wait_at_once() {
        let mut model = online_model();
        show_queue_revision(&mut model, 4);
        let request = remove_first(&mut model);
        end_playback_session(&mut model);
        model.on_queue_result(request, Ok(5));
        assert!(!model.pending().is_pending(ControlId::Queue));
    }

    /// The core refuses an edit by position on a queue that changed since the one shown, so
    /// the edit names the revision drawn.
    #[test]
    fn a_queue_edit_names_the_revision_shown() {
        let mut model = online_model();
        show_queue_revision(&mut model, 4);
        let outcome = model.submit(
            &Action::Queue(QueueCommand::Remove { queue_id: 1 }),
            Origin::Click,
            0.0,
            CLOCK,
            false,
        );
        let Outcome::Queue {
            seen_revision,
            request,
            ..
        } = outcome
        else {
            panic!("a queue edit, got {outcome:?}");
        };
        assert_eq!(seen_revision, 4);
        model.on_queue_result(request, Err(Error::QueueChanged("moved".to_owned())));
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::QueueChanged))
        );
    }

    /// qids are positions: while the queue shown may be out of date, a write by position could
    /// hit another entry.
    #[test]
    fn position_writes_are_dropped_while_the_queue_is_stale() {
        let mut model = online_model();
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        let playback = HeosPlayback {
            queue_revision: 3,
            queue_stale: true,
            ..HeosPlayback::default()
        };
        snapshot.state.playback = Some(playback.clone());
        model.apply(&Event::Changed(Changed::Playback(Some(playback))), || {
            snapshot
        });
        let by_position = [
            QueueCommand::Play { queue_id: 2 },
            QueueCommand::Remove { queue_id: 2 },
            QueueCommand::Move { queue_id: 2, to: 1 },
        ];
        for command in by_position {
            let outcome = model.submit(&Action::Queue(command), Origin::Click, 0.0, CLOCK, false);
            assert!(matches!(outcome, Outcome::Dropped), "{outcome:?}");
        }
    }

    /// Clearing and saving act on the whole queue: on a stale one they would empty or keep
    /// another queue than the one shown.
    #[test]
    fn a_clear_or_save_is_dropped_while_the_queue_is_stale() {
        let mut model = online_model();
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        let playback = HeosPlayback {
            queue_revision: 3,
            queue_stale: true,
            ..HeosPlayback::default()
        };
        snapshot.state.playback = Some(playback.clone());
        model.apply(&Event::Changed(Changed::Playback(Some(playback))), || {
            snapshot
        });
        let whole_queue = [
            QueueCommand::Clear,
            QueueCommand::Save {
                name: "Party".to_owned(),
            },
        ];
        for command in whole_queue {
            let outcome = model.submit(&Action::Queue(command), Origin::Click, 0.0, CLOCK, false);
            assert!(matches!(outcome, Outcome::Dropped), "{outcome:?}");
        }
    }

    /// The queue as the user saw it is the one before further pages were read: those pages move
    /// no title, and the receiver checks a queue edit against the queue it names.
    #[test]
    fn a_queue_edit_names_the_queue_before_further_pages_were_read() {
        const READ: u64 = 3;
        const PAGE_APPENDED: u64 = 5;
        let mut model = online_model();
        let mut snapshot = snapshot(ConnectionState::Online, 2);
        let playback = HeosPlayback {
            queue_revision: PAGE_APPENDED,
            queue_content_revision: READ,
            ..HeosPlayback::default()
        };
        snapshot.state.playback = Some(playback.clone());
        model.apply(&Event::Changed(Changed::Playback(Some(playback))), || {
            snapshot
        });
        let action = Action::Queue(QueueCommand::Clear);
        let outcome = model.submit(&action, Origin::Click, 0.0, CLOCK, false);
        let Outcome::Queue { seen_revision, .. } = outcome else {
            panic!("expected a queue edit, got {outcome:?}");
        };
        assert_eq!(seen_revision, READ);
    }

    #[test]
    fn playback_is_dropped_while_pending() {
        let mut model = online_model();
        model.submit(
            &Action::Playback(PlaybackCommand::Pause),
            Origin::Click,
            0.0,
            CLOCK,
            false,
        );
        assert_eq!(
            model.submit(
                &Action::Playback(PlaybackCommand::Play),
                Origin::Click,
                0.1,
                CLOCK,
                false
            ),
            Outcome::Dropped
        );
    }

    #[test]
    fn choosing_the_active_menu_entry_is_silent() {
        let mut model = model_with_menu();
        let action = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Multi Ch In".to_owned(),
        };
        assert_eq!(
            model.submit(&action, Origin::Click, 0.0, CLOCK, false),
            Outcome::Dropped
        );
        assert!(!model.pending().is_pending(ControlId::SoundMode));
        assert_eq!(model.notice(), None);
    }

    /// The mode changed a moment ago and its menu is still to come.
    #[test]
    fn choosing_the_entry_an_older_menu_calls_active_is_sent() {
        let mut model = model_with_menu();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let action = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Multi Ch In".to_owned(),
        };
        assert!(matches!(
            model.submit(&action, Origin::Click, 0.0, CLOCK, false),
            Outcome::SelectSoundModeEntry { .. }
        ));
    }

    /// The preset dialog holds its action; when the preset changed in the
    /// meantime, confirming sent `SPPR` for the preset already active.
    #[test]
    fn choosing_the_active_read_value_is_silent() {
        use denon_core::{DeviceDetail, SoundDetail, SpeakerPreset, Zone2Channels, Zone2Setting};
        let mut model = online_model();
        let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
        model.state.device.details.insert(preset.kind(), preset);
        let delay = SoundDetail::AudioDelay(40);
        model.state.audio.sound_details.insert(delay.kind(), delay);
        model.state.zone2_settings.channels = Some(Zone2Channels::Mono);
        let language = SetupValue::Single("ENG".to_owned());
        let kind = SetupValueKind::MenuLanguage;
        model.state.setup_values.insert(kind, language);
        for action in [
            Action::SetSetupValue {
                kind,
                value: "ENG".to_owned(),
            },
            Action::SetDeviceDetail(preset),
            Action::SetSoundDetail(delay),
            Action::SetZone2Setting(Zone2Setting::Channels(Zone2Channels::Mono)),
        ] {
            assert_eq!(
                model.submit(&action, Origin::Click, 0.0, CLOCK, false),
                Outcome::Dropped,
                "{action:?}"
            );
            assert!(!model.pending().is_pending(action.control()), "{action:?}");
        }
        let other = Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::One));
        assert!(matches!(
            model.submit(&other, Origin::Click, 0.0, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn choosing_the_active_fallback_mode_is_silent() {
        let mut model = online_model();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let action = Action::SoundMode(KnownSoundMode::Stereo);
        assert_eq!(
            model.submit(&action, Origin::Click, 0.0, CLOCK, false),
            Outcome::Dropped
        );
        assert_eq!(model.notice(), None);
    }

    #[test]
    fn unreached_menu_entry_shows_a_notice() {
        let mut model = model_with_menu();
        let action = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Mono Movie".to_owned(),
        };
        let Outcome::SelectSoundModeEntry { request, .. } =
            model.submit(&action, Origin::Click, 0.0, CLOCK, false)
        else {
            panic!("a menu selection");
        };
        let failure = Error::SoundModeEntryNotReached("step limit".to_owned());
        model.on_result(request, Err(failure));
        assert_eq!(model.notice(), Some(&Notice::Refused(Refusal::Other)));
        assert!(!model.pending().is_pending(ControlId::SoundMode));
    }

    #[test]
    fn menu_view_groups_the_category_by_kind_in_receiver_order() {
        let menu = pcm_menu("MOV", "Multi Ch In");
        let view = sound_mode_menu_view(&menu, KnownSoundModeCategory::Movie);
        let groups: Vec<(Text, Vec<&str>)> = view
            .iter()
            .map(|(group, choices)| (*group, names(choices)))
            .collect();
        assert_eq!(
            groups,
            vec![
                (Text::SoundGroupStereo, vec!["Stereo", "Multi Ch Stereo"]),
                (
                    Text::SoundGroupMultiChannelInput,
                    vec!["Multi Ch In", "Multi In + DSurr"]
                ),
                (
                    Text::SoundGroupOther,
                    vec![
                        "Multi In + Neural:X",
                        "Multi In + Virtual:X",
                        "Auro-2D Surround",
                        "Mono Movie"
                    ]
                ),
            ]
        );
        let active: Vec<&str> = view
            .iter()
            .flat_map(|(_, choices)| choices)
            .filter(|choice| choice.active)
            .map(|choice| choice.name.as_str())
            .collect();
        assert_eq!(active, vec!["Multi Ch In"]);
    }

    #[test]
    fn truehd_and_dolby_digital_plus_entries_are_not_grouped_as_other() {
        let movie_menu = |names: &[&str]| SoundModeMenu {
            entries: names
                .iter()
                .enumerate()
                .map(|(index, name)| SoundModeMenuEntry {
                    category: SoundModeCategory::from_token("MOV"),
                    number: index as u8 + 1,
                    active: index == 1,
                    name: (*name).to_owned(),
                })
                .collect(),
            category: Some(SoundModeCategory::from_token("MOV")),
        };
        // Names as the X3800H lists them with a TrueHD and a DD+ signal, spaces verbatim.
        for dolby_names in [
            [
                "Dolby Audio - Dolby TrueHD",
                "Dolby Atmos/DSurr",
                "Dolby Audio - TrueHD + Neural:X",
            ],
            [
                "Dolby Audio - Dolby Digital Plus",
                "Dolby Atmos/DSurr",
                "Dolby Audio - DD +   + Neural:X",
            ],
        ] {
            let mut listed = vec!["Stereo"];
            listed.extend(dolby_names);
            let view = sound_mode_menu_view(&movie_menu(&listed), KnownSoundModeCategory::Movie);
            let dolby = view
                .iter()
                .find(|(group, _)| *group == Text::SoundGroupDolby)
                .map(|(_, choices)| names(choices));
            assert_eq!(dolby, Some(dolby_names.to_vec()));
        }
    }

    #[test]
    fn upmixers_and_multi_channel_stereo_sit_with_their_family() {
        let group_of = |mode: KnownSoundMode| {
            SOUND_MODE_GROUPS
                .iter()
                .find(|(_, modes)| modes.contains(&mode))
                .map(|(group, _)| *group)
        };
        assert_eq!(group_of(KnownSoundMode::NeuralX), Some(Text::SoundGroupDts));
        assert_eq!(
            group_of(KnownSoundMode::VirtualX),
            Some(Text::SoundGroupDts)
        );
        assert_eq!(
            group_of(KnownSoundMode::MultiChannelStereo),
            Some(Text::SoundGroupStereo)
        );
    }

    #[test]
    fn a_request_the_bridge_would_not_take_is_released_with_an_unreachable_notice() {
        let mut model = online_model();
        let action = Action::ZonePower {
            zone: Zone::Main,
            on: true,
        };
        let Outcome::Send(_, request_id) = model.submit(&action, Origin::Click, 0.0, CLOCK, false)
        else {
            panic!("the action is sent");
        };
        assert!(model.pending().is_pending(action.control()));

        model.not_sent(request_id);

        assert!(!model.pending().is_pending(action.control()));
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
    }

    #[test]
    fn status_follows_the_connection_state() {
        let waiting = ConnectionState::Waiting {
            retry_at: Instant::now(),
        };
        let expected = [
            (ConnectionState::Online, DeviceStatus::Online),
            (ConnectionState::Connecting, DeviceStatus::Connecting),
            (ConnectionState::Synchronising, DeviceStatus::Synchronising),
            (ConnectionState::Disconnected, DeviceStatus::Offline),
            (waiting, DeviceStatus::Offline),
        ];
        for (connection, status) in expected {
            let model = DeviceModel::from_snapshot("Test", snapshot(connection, 1));
            assert_eq!(model.status(), status, "{connection:?}");
        }
    }

    fn no_snapshot() -> Snapshot {
        panic!("the snapshot must not be read for this event");
    }

    fn volume(decibels: f32) -> Volume {
        Volume::from_decibels(decibels).unwrap()
    }

    #[test]
    fn state_reset_rereads_snapshot() {
        let mut model = online_model();
        let mut fresh = snapshot(ConnectionState::Synchronising, 2);
        fresh.state.main.volume = Some(volume(-30.0));
        model.apply(&Event::StateReset, || fresh);
        assert_eq!(model.state.main.volume, Some(volume(-30.0)));
        assert_eq!(model.connection, ConnectionState::Synchronising);
    }

    #[test]
    fn changed_event_rereads_snapshot() {
        let mut model = online_model();
        let mut fresh = snapshot(ConnectionState::Online, 2);
        fresh.state.main.muted = Some(true);
        let event = Event::Changed(Changed::ZoneMute {
            zone: Zone::Main,
            muted: true,
        });
        model.apply(&event, || fresh);
        assert_eq!(model.state.main.muted, Some(true));
    }

    #[test]
    fn resync_replaces_state_connection_and_capabilities() {
        let mut model = online_model();
        let mut fresh = snapshot(ConnectionState::Online, 1);
        fresh.state.system_power = Some(true);
        model.resync(fresh);
        assert_eq!(model.state.system_power, Some(true));
        assert!(!model.zone_available(Zone::Zone2));
    }

    #[test]
    fn connection_events_do_not_read_the_snapshot() {
        let mut model = online_model();
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert_eq!(model.connection, ConnectionState::Synchronising);
    }

    #[test]
    fn offline_blocks_control_until_online_again() {
        let mut model = online_model();
        let waiting = ConnectionState::Waiting {
            retry_at: Instant::now(),
        };
        model.apply(&Event::Connection(waiting), no_snapshot);
        assert!(!model.can_control());
        model.apply(&Event::Connection(ConnectionState::Connecting), no_snapshot);
        assert!(!model.can_control());
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(model.can_control());
    }

    #[test]
    fn synchronising_blocks_control() {
        let mut model = online_model();
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert!(!model.can_control());
    }

    #[test]
    fn zone2_unavailable_on_single_zone_model() {
        let single = DeviceModel::from_snapshot("Desk", snapshot(ConnectionState::Online, 1));
        assert!(single.zone_available(Zone::Main));
        assert!(!single.zone_available(Zone::Zone2));
        assert!(online_model().zone_available(Zone::Zone2));
        let unknown = DeviceModel::from_snapshot(
            "Desk",
            Snapshot {
                capabilities: None,
                ..snapshot(ConnectionState::Online, 2)
            },
        );
        assert!(!unknown.zone_available(Zone::Zone2));
    }

    #[test]
    fn zone_is_on_follows_zone_power() {
        let mut model = online_model();
        assert_eq!(model.zone_is_on(Zone::Main), None);
        model.state.main.power = Some(true);
        model.state.zone2.power = Some(false);
        assert_eq!(model.zone_is_on(Zone::Main), Some(true));
        assert_eq!(model.zone_is_on(Zone::Zone2), Some(false));
    }

    #[test]
    fn volume_ceiling_is_zero_without_loud_and_device_limit_with_it() {
        let mut model = online_model();
        model.state.maximum_volume = Some(volume(-10.0));
        assert_eq!(model.volume_ceiling(Zone::Main, false), -10.0);
        assert_eq!(model.volume_ceiling(Zone::Main, true), -10.0);
        model.state.maximum_volume = Some(volume(10.0));
        assert_eq!(model.volume_ceiling(Zone::Main, false), 0.0);
        assert_eq!(model.volume_ceiling(Zone::Main, true), 10.0);
        model.state.maximum_volume = None;
        assert_eq!(model.volume_ceiling(Zone::Main, false), 0.0);
        assert_eq!(model.volume_ceiling(Zone::Main, true), MAXIMUM_SET_DECIBELS);
    }

    #[test]
    fn the_device_limit_applies_to_the_main_zone_only() {
        let mut model = online_model();
        model.state.maximum_volume = Some(volume(-10.0));
        assert_eq!(model.volume_ceiling(Zone::Zone2, false), 0.0);
        assert_eq!(
            model.volume_ceiling(Zone::Zone2, true),
            MAXIMUM_SET_DECIBELS
        );
    }

    #[test]
    fn loud_ceiling_never_exceeds_what_the_encoder_accepts() {
        let mut model = online_model();
        model.state.maximum_volume = Some(volume(19.0));
        assert_eq!(model.volume_ceiling(Zone::Main, true), MAXIMUM_SET_DECIBELS);
        let ceiling = Action::SetVolume {
            zone: Zone::Main,
            decibels: model.volume_ceiling(Zone::Main, true),
        };
        assert!(matches!(
            model.submit(&ceiling, Origin::Click, 1.0, CLOCK, true),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn zone2_offers_the_sources_in_use_without_tv() {
        let mut model = online_model();
        let used = |name: &str| SourceInfo {
            name: Some(name.to_owned()),
            used: Some(true),
            ..SourceInfo::default()
        };
        model.state.sources.insert("BD".to_owned(), used("Player"));
        model
            .state
            .sources
            .insert("TV".to_owned(), used("TV Audio"));
        assert_eq!(
            model.zone2_sources(),
            vec![SourceChoice::new("BD", "Player".to_owned())]
        );
    }

    #[test]
    fn hidden_sources_are_the_unused_ones() {
        let mut model = online_model();
        let source = |name: &str, used| SourceInfo {
            name: Some(name.to_owned()),
            used,
            ..SourceInfo::default()
        };
        model
            .state
            .sources
            .insert("BD".to_owned(), source("Player", Some(true)));
        model
            .state
            .sources
            .insert("CD".to_owned(), source("Old", Some(false)));
        model
            .state
            .sources
            .insert("NET".to_owned(), source("Net", None));
        assert_eq!(
            model.hidden_sources(),
            vec![SourceChoice::new("CD", "Old".to_owned())]
        );
    }

    /// The X3600H names its game input `GAME`, which no select line the app sends can name: the
    /// choice was offered and then failed without a word.
    #[test]
    fn an_x3600h_game_source_is_not_offered_as_a_working_choice() {
        let mut model = online_model();
        let source = |name: &str, used| SourceInfo {
            name: Some(name.to_owned()),
            used,
            ..SourceInfo::default()
        };
        let sources = &mut model.state.sources;
        sources.insert("BD".to_owned(), source("Player", Some(true)));
        sources.insert("GAME".to_owned(), source("Game", Some(true)));
        sources.insert("DVD".to_owned(), source("DVD", Some(false)));
        let sendable = |choices: Vec<SourceChoice>| -> Vec<(String, bool)> {
            choices
                .into_iter()
                .map(|choice| (choice.token, choice.sendable))
                .collect()
        };
        let in_use = vec![("BD".to_owned(), true), ("GAME".to_owned(), false)];
        assert_eq!(sendable(model.sources_in_use()), in_use);
        assert_eq!(sendable(model.zone2_sources()), in_use);
        assert_eq!(
            sendable(model.hidden_sources()),
            vec![("DVD".to_owned(), false)]
        );
    }

    #[test]
    fn sources_show_renamed_names_in_use_only() {
        let mut model = online_model();
        let source = |name: Option<&str>, used| SourceInfo {
            name: name.map(str::to_owned),
            used,
            ..SourceInfo::default()
        };
        let sources = &mut model.state.sources;
        sources.insert("BD".to_owned(), source(Some("Player"), Some(true)));
        sources.insert("TV".to_owned(), source(None, Some(true)));
        sources.insert("CD".to_owned(), source(Some("Old"), Some(false)));
        sources.insert("NET".to_owned(), source(Some("Net"), None));
        assert_eq!(
            model.sources_in_use(),
            vec![
                SourceChoice::new("BD", "Player".to_owned()),
                SourceChoice::new("TV", "TV".to_owned()),
            ]
        );
    }

    #[test]
    fn dirac_slots_list_names_with_a_numbered_fallback() {
        let mut model = online_model();
        let slots = &mut model.state.audio.dirac_slots;
        slots.insert(
            1,
            denon_core::DiracSlotState {
                name: Some("Movies".to_owned()),
                ..Default::default()
            },
        );
        slots.insert(2, denon_core::DiracSlotState::default());
        assert_eq!(
            model.dirac_slots(),
            vec![(1, "Movies".to_owned()), (2, "2".to_owned())]
        );
    }

    #[test]
    fn every_sound_mode_is_in_exactly_one_group() {
        let grouped: Vec<KnownSoundMode> = SOUND_MODE_GROUPS
            .iter()
            .flat_map(|(_, modes)| modes.iter().copied())
            .collect();
        for mode in KnownSoundMode::ALL {
            let occurrences = grouped
                .iter()
                .filter(|candidate| *candidate == mode)
                .count();
            assert_eq!(occurrences, 1, "{mode:?}");
        }
        assert_eq!(grouped.len(), KnownSoundMode::ALL.len());
    }

    fn mute(zone: Zone) -> Action {
        Action::Mute { zone, muted: true }
    }

    fn set_main_volume(decibels: f32) -> Action {
        Action::SetVolume {
            zone: Zone::Main,
            decibels,
        }
    }

    fn send(model: &mut DeviceModel, action: &Action, now: f64) -> RequestId {
        match model.submit(action, Origin::Click, now, CLOCK, false) {
            Outcome::Send(_, request_id) => request_id,
            other => panic!("expected a send, got {other:?}"),
        }
    }

    fn is_pending(model: &DeviceModel, control: ControlId) -> bool {
        model.pending().is_pending(control)
    }

    #[test]
    fn refused_command_returns_control_to_receiver_value() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let control = ControlId::Volume(Zone::Main);
        let request_id = send(&mut model, &set_main_volume(-20.0), 1.0);
        assert!(is_pending(&model, control));
        model.on_result(request_id, Err(Error::DeviceReported("4".to_owned())));
        assert!(!is_pending(&model, control));
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::DeviceReported))
        );
        assert_eq!(model.state.main.volume, Some(volume(-30.0)));
    }

    #[test]
    fn a_missing_dirac_slot_list_is_told_apart_from_a_failed_read() {
        assert_eq!(
            DiracDetails::from_error(&Error::DiracSlotsMissing),
            DiracDetails::Missing
        );
        assert_eq!(
            DiracDetails::from_error(&Error::Malformed("x".to_owned())),
            DiracDetails::Failed
        );
    }

    #[test]
    fn errors_map_to_typed_reasons() {
        let cases = [
            (Error::OutOfRange("x".to_owned()), Refusal::OutOfRange),
            (
                Error::DeviceReported("4".to_owned()),
                Refusal::DeviceReported,
            ),
            (Error::Unsupported("x".to_owned()), Refusal::Unsupported),
            (Error::Malformed("x".to_owned()), Refusal::Other),
            (Error::Configuration("x".to_owned()), Refusal::Other),
        ];
        for (error, expected) in cases {
            let mut model = online_model();
            let request_id = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
            model.on_result(request_id, Err(error));
            assert_eq!(model.notice(), Some(&Notice::Refused(expected)));
        }
    }

    fn dirac_unconfirmed() -> Error {
        Error::Unconfirmed {
            command: "PSDIRAC 1".to_owned(),
        }
    }

    /// Measured 2026-12-13: with the subwoofer mode set to directional no Dirac slot was taken
    /// while the zone was on; the standby hint pointed the wrong way.
    #[test]
    fn unconfirmed_dirac_set_with_the_zone_on_asks_about_the_speaker_configuration() {
        let mut answered = online_model();
        answered.state.main.power = Some(true);
        let request_id = send(&mut answered, &Action::Dirac(Some(1)), 1.0);
        answered.on_result(request_id, Err(dirac_unconfirmed()));
        assert_eq!(answered.notice(), Some(&Notice::DiracNotTaken));
        let mut expired = online_model();
        expired.state.main.power = Some(true);
        send(&mut expired, &Action::Dirac(Some(1)), 1.0);
        expired.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert_eq!(expired.notice(), Some(&Notice::DiracNotTaken));
    }

    #[test]
    fn unconfirmed_dirac_set_with_the_zone_off_keeps_the_standby_hint() {
        let mut model = online_model();
        model.state.main.power = Some(false);
        let request_id = send(&mut model, &Action::Dirac(Some(1)), 1.0);
        model.on_result(request_id, Err(dirac_unconfirmed()));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn unconfirmed_and_unreachable_results_set_their_notice() {
        let mut model = online_model();
        let unconfirmed = Error::Unconfirmed {
            command: "MUON".to_owned(),
        };
        let cases = [
            (unconfirmed, Notice::Unconfirmed),
            (Error::Shutdown, Notice::Unreachable),
            (Error::Connection("down".to_owned()), Notice::Unreachable),
            (
                Error::HeosConnection("no reply".to_owned()),
                Notice::HeosSilent,
            ),
        ];
        for (error, expected) in cases {
            let request_id = send(&mut model, &mute(Zone::Main), 1.0);
            model.on_result(request_id, Err(error));
            assert_eq!(model.notice(), Some(&expected));
        }
    }

    /// Without the receiver HEOS cannot answer either, so that is the one to name.
    #[test]
    fn heos_silent_without_the_receiver_is_an_unreachable_receiver() {
        let mut model = online_model();
        let request = send(&mut model, &mute(Zone::Main), 1.0);
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        let silent = Error::HeosConnection("no reply".to_owned());
        model.on_result(request, Err(silent));
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
    }

    #[test]
    fn a_confirmation_clears_pending_and_the_notice() {
        let mut model = online_model();
        let failed = send(&mut model, &mute(Zone::Main), 1.0);
        model.on_result(failed, Err(Error::Shutdown));
        let request_id = send(&mut model, &mute(Zone::Main), 1.1);
        model.on_result(request_id, Ok(()));
        assert!(!is_pending(&model, ControlId::Mute(Zone::Main)));
        assert_eq!(model.notice(), None);
    }

    #[test]
    fn a_refused_action_sets_a_notice_and_sends_nothing() {
        let mut model = online_model();
        let outcome = model.submit(
            &Action::SetVolume {
                zone: Zone::Main,
                decibels: 5.0,
            },
            Origin::Click,
            1.0,
            CLOCK,
            false,
        );
        assert!(matches!(outcome, Outcome::Refused));
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::Quiet(QuietRefusal::AboveQuiet)))
        );
        assert!(!is_pending(&model, ControlId::Volume(Zone::Main)));
    }

    #[test]
    fn stepper_waits_for_confirmation() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        let request_id = send(&mut model, &step, 1.0);
        assert!(matches!(
            model.submit(&step, Origin::Click, 1.1, CLOCK, false),
            Outcome::Dropped
        ));
        model.on_result(request_id, Ok(()));
        assert!(matches!(
            model.submit(&step, Origin::Click, 1.2, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn set_volume_is_not_dropped_while_pending() {
        let mut model = online_model();
        let first = model.submit(&set_main_volume(-40.0), Origin::Click, 1.0, CLOCK, false);
        let second = model.submit(&set_main_volume(-39.0), Origin::Click, 1.1, CLOCK, false);
        assert!(matches!(first, Outcome::Send(..)));
        assert!(matches!(second, Outcome::Send(..)));
    }

    #[test]
    fn step_waits_for_every_slider_request_in_flight() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        let first = send(&mut model, &set_main_volume(-40.0), 1.0);
        let second = send(&mut model, &set_main_volume(-39.0), 1.1);
        model.on_result(first, Ok(()));
        assert!(matches!(
            model.submit(&step, Origin::Click, 1.2, CLOCK, false),
            Outcome::Dropped
        ));
        model.on_result(second, Ok(()));
        assert!(matches!(
            model.submit(&step, Origin::Click, 1.3, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn results_out_of_order_release_the_right_requests() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        let first = send(&mut model, &set_main_volume(-40.0), 1.0);
        let second = send(&mut model, &set_main_volume(-39.0), 1.1);
        model.on_result(second, Ok(()));
        assert_eq!(model.pending().since(control), Some(1.0));
        model.on_result(first, Ok(()));
        assert!(!is_pending(&model, control));
    }

    #[test]
    fn cancel_pending_releases_a_request_that_was_never_delivered() {
        let mut model = online_model();
        let request_id = send(&mut model, &mute(Zone::Main), 1.0);
        model.cancel_pending(request_id);
        assert!(!is_pending(&model, ControlId::Mute(Zone::Main)));
        assert_eq!(model.notice(), None);
        assert!(matches!(
            model.submit(&mute(Zone::Main), Origin::Click, 1.1, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn a_result_for_an_unknown_request_is_harmless() {
        let mut model = online_model();
        let request_id = send(&mut model, &mute(Zone::Main), 1.0);
        model.on_result(request_id, Ok(()));
        model.on_result(request_id, Err(Error::Shutdown));
        model.cancel_pending(request_id);
        assert_eq!(model.notice(), None);
        assert!(!is_pending(&model, ControlId::Mute(Zone::Main)));
    }

    #[test]
    fn pending_records_the_start_time() {
        let mut model = online_model();
        send(&mut model, &mute(Zone::Zone2), 4.5);
        assert_eq!(
            model.pending().since(ControlId::Mute(Zone::Zone2)),
            Some(4.5)
        );
    }

    #[test]
    fn the_pending_timeout_is_judged_from_the_oldest_unanswered_request() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        let first = send(&mut model, &set_main_volume(-40.0), 1.0);
        send(&mut model, &set_main_volume(-39.0), 3.5);
        model.on_result(first, Ok(()));
        assert_eq!(model.pending().since(control), Some(3.5));
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert!(is_pending(&model, control));
        assert_eq!(model.notice(), None);
        model.tick(3.5 + PENDING_TIMEOUT_SECONDS, false);
        assert!(!is_pending(&model, control));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn a_cancelled_request_does_not_move_the_oldest_send_time() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        send(&mut model, &set_main_volume(-40.0), 1.0);
        let second = send(&mut model, &set_main_volume(-39.0), 2.0);
        model.cancel_pending(second);
        assert_eq!(model.pending().since(control), Some(1.0));
    }

    #[test]
    fn stale_pending_becomes_unconfirmed() {
        let mut model = online_model();
        send(&mut model, &mute(Zone::Main), 1.0);
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS - 0.5, false);
        assert!(is_pending(&model, ControlId::Mute(Zone::Main)));
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert!(!is_pending(&model, ControlId::Mute(Zone::Main)));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
        assert!(matches!(
            model.submit(&mute(Zone::Main), Origin::Click, 5.0, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    /// The core holds a source request until the zone's quick select settled: a zone 2 recall
    /// echoed after 2.1 s, the one-second window and the source's own 2.1 s echo answered it
    /// after 5.2 s, past the plain timeout, so a carried-out switch read "did not confirm".
    #[test]
    fn a_zone2_source_request_held_behind_quick_select_outlasts_the_plain_timeout() {
        let mut model = online_model();
        model.state.zone2.power = Some(true);
        let recall_sent_at = 1.0;
        let source_asked_at = recall_sent_at + 0.3;
        let recall = send(&mut model, &Action::Zone2QuickSelect(3), recall_sent_at);
        let source = send(
            &mut model,
            &Action::Zone2Source("TUNER".to_owned()),
            source_asked_at,
        );
        model.on_result(recall, Ok(()));
        model.tick(source_asked_at + PENDING_TIMEOUT_SECONDS, false);
        assert!(is_pending(&model, ControlId::Zone2Source));
        assert_eq!(model.notice(), None);
        model.on_result(source, Ok(()));
        assert!(!is_pending(&model, ControlId::Zone2Source));
        assert_eq!(model.notice(), None);
    }

    /// The core holds a volume only behind a recall waiting in its queue, and a recall waits
    /// there only behind a source request of its zone: a volume sent during a lone recall that
    /// got no answer still showed as on its way long after the plain timeout.
    #[test]
    fn a_volume_during_a_lone_quick_select_ends_after_the_plain_timeout() {
        let mut model = online_model();
        let volume = ControlId::Volume(Zone::Main);
        send(&mut model, &Action::QuickSelect(1), 1.0);
        send(&mut model, &set_main_volume(-40.0), 1.5);
        model.tick(1.5 + PENDING_TIMEOUT_SECONDS, false);
        assert!(!is_pending(&model, volume));
    }

    /// Recall, then a source the core holds until the recall settled, then a recall queued
    /// behind that source: a volume now waits behind the second recall.
    #[test]
    fn a_volume_behind_a_queued_quick_select_outlasts_the_plain_timeout() {
        let mut model = online_model();
        let volume = ControlId::Volume(Zone::Main);
        let first_recall = send(&mut model, &Action::QuickSelect(1), 1.0);
        model.on_result(first_recall, Ok(()));
        send(&mut model, &Action::Source("TUNER".to_owned()), 1.2);
        send(&mut model, &Action::QuickSelect(2), 1.4);
        send(&mut model, &set_main_volume(-40.0), 1.5);
        model.tick(1.5 + PENDING_TIMEOUT_SECONDS, false);
        assert!(is_pending(&model, volume));
    }

    /// The second value of a drag goes out once the throttle lets it, behind the same queued
    /// recall as an immediate one; given up after the plain timeout, its late echo was shown as
    /// not confirmed and left the history.
    #[test]
    fn a_late_drag_volume_behind_a_queued_quick_select_outlasts_the_plain_timeout() {
        let mut model = online_model();
        let first_recall = send(&mut model, &Action::QuickSelect(1), 1.0);
        model.on_result(first_recall, Ok(()));
        let source = send(&mut model, &Action::Source("TUNER".to_owned()), 1.2);
        let second_recall = send(&mut model, &Action::QuickSelect(2), 1.4);
        let first_volume = send(&mut model, &set_main_volume(-40.0), 1.5);
        let dragged = model.submit(&set_main_volume(-39.0), Origin::Click, 1.52, CLOCK, false);
        assert!(matches!(dragged, Outcome::Deferred));
        let flushed_at = model.next_deadline().expect("throttle deadline");
        let due = model.tick(flushed_at, false);
        let [(late, _)] = due[..] else {
            panic!("expected the dragged volume: {due:?}");
        };
        for answered in [source, second_recall, first_volume] {
            model.on_result(answered, Ok(()));
        }
        model.tick(flushed_at + PENDING_TIMEOUT_SECONDS, false);
        assert!(model.pending().is_in_flight(late));
        assert_eq!(model.notice(), None);
        let filed_before = entries(&model).len();
        model.state.main.volume = Some(volume(-39.0));
        model.on_result(late, Ok(()));
        assert_eq!(model.notice(), None);
        assert!(entries(&model).len() > filed_before);
    }

    /// The core asks about a source without an echo, so it may take longer than the plain timeout.
    #[test]
    fn a_main_zone_source_request_without_quick_select_ends_after_the_questions_about_it() {
        let mut model = online_model();
        let source_asked_at = 1.0;
        send(
            &mut model,
            &Action::Source("TUNER".to_owned()),
            source_asked_at,
        );
        model.tick(source_asked_at + PENDING_TIMEOUT_SECONDS, false);
        assert!(is_pending(&model, ControlId::Source), "the core still asks");
        model.tick(source_asked_at + SWITCH_PENDING_TIMEOUT_SECONDS, false);
        assert!(!is_pending(&model, ControlId::Source));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn late_result_of_expired_request_does_not_release_newer_one() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        let expired = send(&mut model, &set_main_volume(-40.0), 1.0);
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        send(&mut model, &set_main_volume(-39.0), 4.5);
        model.on_result(expired, Ok(()));
        assert!(is_pending(&model, control));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn expiry_keeps_a_more_specific_notice() {
        let mut model = online_model();
        send(&mut model, &mute(Zone::Main), 1.0);
        let other = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
        model.on_result(other, Err(Error::Shutdown));
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
    }

    #[test]
    fn no_deadline_when_idle() {
        let mut model = online_model();
        assert_eq!(model.next_deadline(), None);
        let request_id = send(&mut model, &mute(Zone::Main), 1.0);
        assert_eq!(model.next_deadline(), Some(1.0 + PENDING_TIMEOUT_SECONDS));
        model.on_result(request_id, Ok(()));
        assert_eq!(model.next_deadline(), None);
    }

    #[test]
    fn a_volume_drag_is_throttled_and_ends_on_the_final_value() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        send(&mut model, &set_main_volume(-40.0), 1.0);
        let second = model.submit(&set_main_volume(-39.0), Origin::Click, 1.02, CLOCK, false);
        let third = model.submit(&set_main_volume(-38.0), Origin::Click, 1.04, CLOCK, false);
        assert!(matches!(second, Outcome::Deferred));
        assert!(matches!(third, Outcome::Deferred));
        assert_eq!(model.pending().in_flight(control), 1);
        let deadline = model.next_deadline().unwrap();
        assert!(deadline < 1.0 + PENDING_TIMEOUT_SECONDS);
        assert!(model.tick(1.05, false).is_empty());
        let due = model.tick(deadline, false);
        let expected = Command::SetVolume {
            zone: Zone::Main,
            volume: volume(-38.0),
        };
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].1, expected);
        assert_eq!(model.pending().in_flight(control), 2);
        assert!(model.tick(deadline + 1.0, false).is_empty());
    }

    #[test]
    fn each_zone_has_its_own_throttle() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), Origin::Click, 1.0, CLOCK, false);
        let zone2 = Action::SetVolume {
            zone: Zone::Zone2,
            decibels: -40.0,
        };
        assert!(matches!(
            model.submit(&zone2, Origin::Click, 1.01, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn a_deferred_volume_is_checked_again_when_it_is_due() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), Origin::Click, 1.0, CLOCK, false);
        let loud = Action::SetVolume {
            zone: Zone::Main,
            decibels: 3.0,
        };
        assert!(matches!(
            model.submit(&loud, Origin::Click, 1.01, CLOCK, true),
            Outcome::Deferred
        ));
        assert!(model.tick(1.2, false).is_empty());
        assert!(matches!(model.notice(), Some(Notice::Refused(_))));
        assert_eq!(model.next_deadline(), Some(1.0 + PENDING_TIMEOUT_SECONDS));
    }

    #[test]
    fn a_deferred_volume_is_discarded_when_the_device_cannot_be_controlled() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), Origin::Click, 1.0, CLOCK, false);
        model.submit(&set_main_volume(-39.0), Origin::Click, 1.01, CLOCK, false);
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert!(model.tick(1.2, false).is_empty());
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(model.tick(1.3, false).is_empty());
    }

    #[test]
    fn a_volume_dropped_offline_does_not_count_as_sent() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), Origin::Click, 1.0, CLOCK, false);
        model.submit(&set_main_volume(-39.0), Origin::Click, 1.01, CLOCK, false);
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        model.tick(1.1, false);
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        let outcome = model.submit(&set_main_volume(-38.0), Origin::Click, 1.15, CLOCK, false);
        assert!(matches!(outcome, Outcome::Send(..)));
    }

    #[test]
    fn a_step_makes_a_waiting_volume_obsolete() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let first = send(&mut model, &set_main_volume(-40.0), 1.0);
        model.submit(&set_main_volume(-39.0), Origin::Click, 1.01, CLOCK, false);
        model.on_result(first, Ok(()));
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert!(matches!(
            model.submit(&step, Origin::Click, 1.02, CLOCK, false),
            Outcome::Send(..)
        ));
        assert!(model.tick(1.2, false).is_empty());
    }

    /// Sent after the recall, the end of a drag replaced the volume the quick select brought.
    #[test]
    fn a_quick_select_drops_a_waiting_volume_of_its_zone() {
        for (zone, recall, drops) in [
            (Zone::Main, Action::QuickSelect(1), true),
            (Zone::Zone2, Action::Zone2QuickSelect(1), true),
            (Zone::Main, Action::Zone2QuickSelect(1), false),
            (Zone::Zone2, Action::QuickSelect(1), false),
        ] {
            let case = format!("{zone:?}, {recall:?}");
            let set = |decibels| Action::SetVolume { zone, decibels };
            let mut model = online_model();
            model.state.zone2.power = Some(true);
            zone_mut(&mut model.state, zone).volume = Some(volume(-30.0));
            let first = send(&mut model, &set(-40.0), 1.0);
            let held = model.submit(&set(-39.0), Origin::Click, 1.01, CLOCK, false);
            assert_eq!(held, Outcome::Deferred, "{case}");
            let recalled = send(&mut model, &recall, 1.02);
            let due = model.tick(1.2, false);
            assert_eq!(due.is_empty(), drops, "{case}");
            for request in [first, recalled]
                .into_iter()
                .chain(due.iter().map(|due| due.0))
            {
                model.on_result(request, Ok(()));
            }
            let listed = entries(&model).iter().any(|entry| {
                let mut changes = entry.changes.iter();
                changes.any(|change| change.after == Some(Reported::Volume(volume(-39.0))))
            });
            assert_eq!(listed, !drops, "{case}");
        }
    }

    #[test]
    fn controls_do_not_block_each_other() {
        let mut model = online_model();
        let power = Action::ZonePower {
            zone: Zone::Main,
            on: true,
        };
        assert!(matches!(
            model.submit(&mute(Zone::Main), Origin::Click, 1.0, CLOCK, false),
            Outcome::Send(..)
        ));
        assert!(matches!(
            model.submit(&power, Origin::Click, 1.0, CLOCK, false),
            Outcome::Send(..)
        ));
    }

    #[test]
    fn nothing_is_sent_while_the_device_cannot_be_controlled() {
        let mut model = online_model();
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert!(matches!(
            model.submit(&mute(Zone::Main), Origin::Click, 1.0, CLOCK, false),
            Outcome::Dropped
        ));
        assert!(!is_pending(&model, ControlId::Mute(Zone::Main)));
    }

    #[test]
    fn whole_receiver_in_standby_shows_as_standby() {
        let mut model = online_model();
        model.state.system_power = Some(false);
        assert_eq!(model.status(), DeviceStatus::Standby);
        assert!(model.can_control());
        model.state.system_power = Some(true);
        assert_eq!(model.status(), DeviceStatus::Online);
        model.state.system_power = None;
        assert_eq!(model.status(), DeviceStatus::Online);
    }

    #[test]
    fn standby_while_offline_shows_as_offline() {
        let mut model =
            DeviceModel::from_snapshot("Living room", snapshot(ConnectionState::Disconnected, 2));
        model.state.system_power = Some(false);
        assert_eq!(model.status(), DeviceStatus::Offline);
    }

    #[test]
    fn every_notice_has_its_own_translated_message() {
        use crate::text::{Language, tr};

        let expected = [
            (
                Notice::Refused(Refusal::Quiet(QuietRefusal::AboveQuiet)),
                Text::NoticeAboveQuiet,
            ),
            (
                Notice::Refused(Refusal::Quiet(QuietRefusal::StepWouldPassQuiet {
                    from_decibels: 0.0,
                })),
                Text::NoticeAboveQuiet,
            ),
            (
                Notice::Refused(Refusal::Quiet(QuietRefusal::UnknownVolume)),
                Text::NoticeUnknownVolume,
            ),
            (Notice::Refused(Refusal::OutOfRange), Text::NoticeOutOfRange),
            (
                Notice::Refused(Refusal::DeviceReported),
                Text::NoticeDeviceReported,
            ),
            (
                Notice::Refused(Refusal::Unsupported),
                Text::NoticeUnsupported,
            ),
            (Notice::Refused(Refusal::Other), Text::NoticeFailed),
            (Notice::Unconfirmed, Text::ReceiverDidNotConfirm),
            (Notice::DiracNotTaken, Text::ReceiverDidNotTakeDirac),
            (Notice::Unreachable, Text::NoticeUnreachable),
            (Notice::HeosSilent, Text::NoticeHeosSilent),
            (Notice::PlaybackStopped(None), Text::NoticePlaybackStopped),
            (Notice::UndoWaiting, Text::HistoryUndoWaiting),
            (
                Notice::UndoBlocked(Text::HistoryReasonOtherSource),
                Text::HistoryReasonOtherSource,
            ),
        ];
        for (notice, text) in expected {
            assert_eq!(notice.text(), text, "{notice:?}");
            for language in [Language::German, Language::English] {
                assert!(!tr(language, notice.text()).is_empty(), "{notice:?}");
            }
        }
    }

    /// The receiver drops a Dirac slot to Off only some of the time (probes 2026-12-13), so the
    /// note asks to try again before it points at the speaker configuration.
    #[test]
    fn dirac_not_taken_notice_asks_to_try_again() {
        let german = tr(Language::German, Text::ReceiverDidNotTakeDirac);
        let english = tr(Language::English, Text::ReceiverDidNotTakeDirac);
        assert!(german.contains("erneut versuchen"), "{german}");
        assert!(english.contains("try again"), "{english}");
    }

    /// While the receiver is still being dialled nothing is read yet; a note there would blink
    /// with every retry against an unreachable receiver.
    #[test]
    fn the_map_is_awaited_only_once_the_receiver_answers() {
        let retry_at = Instant::now();
        let cases = [
            (ConnectionState::Disconnected, false),
            (ConnectionState::Connecting, false),
            (ConnectionState::Waiting { retry_at }, false),
            (ConnectionState::Synchronising, true),
            (ConnectionState::Online, true),
        ];
        for (connection, awaited) in cases {
            let mut snapshot = snapshot(connection, 1);
            snapshot.speaker_map_expected = true;
            let model = DeviceModel::from_snapshot("Living room", snapshot);
            assert_eq!(model.awaits_speaker_map(), awaited, "{connection:?}");
        }
    }

    #[test]
    fn the_end_of_the_map_read_reaches_the_model_by_event() {
        let mut snapshot = snapshot(ConnectionState::Online, 1);
        snapshot.speaker_map_expected = true;
        let mut model = DeviceModel::from_snapshot("Living room", snapshot.clone());
        assert!(model.awaits_speaker_map());
        model.apply(&Event::SpeakerMapExpected(false), || snapshot.clone());
        assert!(!model.awaits_speaker_map());
    }

    const CLOCK: &str = "12:00:00";

    fn entries(model: &DeviceModel) -> Vec<&Entry> {
        model.history().entries().collect()
    }

    fn zone_mut(state: &mut ReceiverState, zone: Zone) -> &mut denon_core::ZoneState {
        match zone {
            Zone::Main => &mut state.main,
            Zone::Zone2 => &mut state.zone2,
        }
    }

    #[test]
    fn a_confirmed_change_files_one_entry() {
        let mut model = online_model();
        model.state.main.muted = Some(false);
        let request = send(&mut model, &mute(Zone::Main), 1.0);
        assert!(entries(&model).is_empty(), "nothing before the answer");
        model.state.main.muted = Some(true);
        model.tick(1.5, false);
        model.on_result(request, Ok(()));

        let entries = entries(&model);
        assert_eq!(entries.len(), 1);
        let entry = entries[0];
        assert_eq!(entry.kind, EntryKind::Change);
        assert_eq!(entry.clock, CLOCK);
        assert_eq!(entry.at, 1.5);
        let change = &entry.changes[0];
        assert_eq!(change.action, mute(Zone::Main));
        assert_eq!(change.before, Some(Reported::Flag(false)));
        assert_eq!(change.after, Some(Reported::Flag(true)));
        assert_eq!(
            change.restore,
            Restore::Set(vec![Action::Mute {
                zone: Zone::Main,
                muted: false
            }])
        );
    }

    #[test]
    fn a_refused_change_files_nothing() {
        let unconfirmed = Error::Unconfirmed {
            command: "MUON".to_owned(),
        };
        for error in [unconfirmed, Error::DeviceReported("4".to_owned())] {
            let mut model = online_model();
            model.state.main.muted = Some(false);
            let request = send(&mut model, &mute(Zone::Main), 1.0);
            model.on_result(request, Err(error));
            assert!(entries(&model).is_empty());
        }
    }

    #[test]
    fn a_change_dropped_as_already_set_files_nothing() {
        let mut model = online_model();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let action = Action::SoundMode(KnownSoundMode::Stereo);
        let outcome = model.submit(&action, Origin::Click, 1.0, CLOCK, false);
        assert_eq!(outcome, Outcome::Dropped);
        model.tick(2.0, false);
        assert!(entries(&model).is_empty());
    }

    #[test]
    fn an_expired_request_files_nothing() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-35.0));
        let expired = send(&mut model, &set_main_volume(-30.0), 0.0);
        model.tick(PENDING_TIMEOUT_SECONDS + 0.1, false);
        model.on_result(expired, Ok(()));
        assert!(entries(&model).is_empty());

        model.state.main.volume = Some(volume(-32.0));
        let request = send(&mut model, &set_main_volume(-25.0), 10.0);
        model.state.main.volume = Some(volume(-25.0));
        model.on_result(request, Ok(()));
        let entries = entries(&model);
        assert_eq!(entries.len(), 1);
        let change = &entries[0].changes[0];
        assert_eq!(change.before, Some(Reported::Volume(volume(-32.0))));
        assert_eq!(change.after, Some(Reported::Volume(volume(-25.0))));
    }

    #[test]
    fn a_volume_drag_is_one_entry_from_before_the_drag() {
        for zone in [Zone::Main, Zone::Zone2] {
            let mut model = online_model();
            zone_mut(&mut model.state, zone).power = Some(true);
            zone_mut(&mut model.state, zone).volume = Some(volume(-35.0));
            let drag = |decibels| Action::SetVolume { zone, decibels };
            let first = send(&mut model, &drag(-34.0), 0.0);
            let deferred = model.submit(&drag(-32.0), Origin::Click, 0.05, CLOCK, false);
            assert_eq!(deferred, Outcome::Deferred, "{zone:?}");
            let flushed = model.tick(0.1, false);
            assert_eq!(flushed.len(), 1, "{zone:?}");
            let second = flushed[0].0;
            let third = send(&mut model, &drag(-30.0), 0.3);
            for (request, decibels) in [(first, -34.0), (second, -32.0), (third, -30.0)] {
                zone_mut(&mut model.state, zone).volume = Some(volume(decibels));
                model.on_result(request, Ok(()));
            }

            let entries = entries(&model);
            assert_eq!(entries.len(), 1, "{zone:?}");
            let change = &entries[0].changes[0];
            assert_eq!(
                change.before,
                Some(Reported::Volume(volume(-35.0))),
                "{zone:?}"
            );
            assert_eq!(
                change.after,
                Some(Reported::Volume(volume(-30.0))),
                "{zone:?}"
            );
            assert_eq!(change.restore, Restore::Set(vec![drag(-35.0)]), "{zone:?}");
        }
    }

    #[test]
    fn merged_volumes_answered_newest_first_file_the_newest_value() {
        let mut model = online_model();
        model.state.main.power = Some(true);
        model.state.main.volume = Some(volume(-35.0));
        let drag = |decibels| Action::SetVolume {
            zone: Zone::Main,
            decibels,
        };
        let first = send(&mut model, &drag(-32.0), 0.0);
        let second = send(&mut model, &drag(-30.0), 0.3);
        model.state.main.volume = Some(volume(-30.0));
        model.on_result(second, Ok(()));
        model.on_result(first, Ok(()));

        let entries = entries(&model);
        assert_eq!(entries.len(), 1);
        let change = &entries[0].changes[0];
        assert_eq!(change.after, Some(Reported::Volume(volume(-30.0))));
        assert_eq!(change.action, drag(-30.0));
        assert_eq!(change.restore, Restore::Set(vec![drag(-35.0)]));
        assert_eq!(
            plan(&model, entries[0].id, false),
            UndoPlan::Send(vec![drag(-35.0)])
        );
    }

    #[test]
    fn a_source_value_changed_on_the_receiver_is_read_before_the_undo_asks() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let id = entries(&model)[0].id;
        // Known from an earlier read, then changed on the receiver without the app seeing it.
        assert!(
            model
                .state
                .sources
                .get(KnownSource::BluRay.token())
                .unwrap()
                .level
                .is_some()
        );
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Read(UndoRead::SourceSetup)
        );
        assert!(!matches!(plan(&model, id, true), UndoPlan::Read(_)));
    }

    const INPUTS_APPLIED: [KnownSource; 3] =
        [KnownSource::BluRay, KnownSource::Game1, KnownSource::Aux2];

    /// Sends one level change per source as one Inputs apply; `refused` names the answers that
    /// fail. The batch is closed once the last change is sent and before it is answered.
    fn apply_inputs(model: &mut DeviceModel, refused: [bool; 3]) {
        answer_source_setup_read(model);
        for source in INPUTS_APPLIED {
            let info = denon_core::SourceInfo {
                level: Some(0),
                ..Default::default()
            };
            model.state.sources.insert(source.token().to_owned(), info);
        }
        // The Inputs window's own token: the model opens the history entry with its first change.
        let batch = 41;
        for (index, source) in INPUTS_APPLIED.into_iter().enumerate() {
            let action = Action::SetSourceValue {
                source,
                value: InputValue::Level(3),
            };
            let now = index as f64;
            let outcome = model.submit(&action, Origin::Batch(batch), now, CLOCK, false);
            let Outcome::Send(_, request) = outcome else {
                panic!("expected a send, got {outcome:?}");
            };
            let last = index == INPUTS_APPLIED.len() - 1;
            if last {
                model.close_history_batch(batch);
            }
            assert!(entries(model).is_empty(), "filed before the last answer");
            if refused[index] {
                model.on_result(request, Err(Error::DeviceReported("4".to_owned())));
                continue;
            }
            let info = model.state.sources.get_mut(source.token()).unwrap();
            info.level = Some(3);
            model.on_result(request, Ok(()));
        }
    }

    #[test]
    fn an_inputs_apply_is_one_entry() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let filed = entries(&model);
        assert_eq!(filed.len(), 1);
        assert_eq!(filed[0].changes.len(), 3);
        assert_eq!(
            filed[0].changes[0].restore,
            Restore::Set(vec![Action::SetSourceValue {
                source: KnownSource::BluRay,
                value: InputValue::Level(0)
            }])
        );

        let mut model = online_model();
        apply_inputs(&mut model, [false, true, false]);
        let filed = entries(&model);
        assert_eq!(filed.len(), 1);
        assert_eq!(filed[0].changes.len(), 2);

        let mut model = online_model();
        apply_inputs(&mut model, [true; 3]);
        assert!(entries(&model).is_empty());
    }

    /// The bridge forwards results and state events on separate tasks, so a result can
    /// arrive before the event that carries the new value.
    #[test]
    fn a_set_answered_before_its_event_files_the_value_sent() {
        let mut model = online_model();
        model.state.main.muted = Some(false);
        let request = send(&mut model, &mute(Zone::Main), 1.0);
        model.on_result(request, Ok(()));
        let filed = entries(&model);
        assert_eq!(filed[0].changes[0].after, Some(Reported::Flag(true)));
    }

    #[test]
    fn a_step_answered_before_its_event_takes_the_value_reported_next() {
        let channel = denon_core::Channel::Known(denon_core::KnownChannel::Center);
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        model
            .state
            .audio
            .channel_volumes
            .insert(channel.clone(), level(0.0));
        let step = Action::StepChannelLevel {
            channel: denon_core::KnownChannel::Center,
            up: true,
        };
        let request = send(&mut model, &step, 1.0);
        model.on_result(request, Ok(()));
        assert_eq!(
            entries(&model)[0].changes[0].after,
            None,
            "not reported yet"
        );

        let mut unrelated = snapshot(ConnectionState::Online, 2);
        unrelated.state = model.state.clone();
        unrelated.state.main.muted = Some(true);
        model.apply(&Event::StateReset, || unrelated.clone());
        assert_eq!(
            entries(&model)[0].changes[0].after,
            None,
            "another control moved"
        );

        let mut stepped = unrelated.clone();
        stepped
            .state
            .audio
            .channel_volumes
            .insert(channel.clone(), level(0.5));
        model.apply(&Event::StateReset, || stepped.clone());
        assert_eq!(
            entries(&model)[0].changes[0].after,
            Some(Reported::Level(level(0.5)))
        );
    }

    #[test]
    fn a_step_whose_event_came_first_files_the_value_reported() {
        let channel = denon_core::Channel::Known(denon_core::KnownChannel::Center);
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        model
            .state
            .audio
            .channel_volumes
            .insert(channel.clone(), level(0.0));
        let step = Action::StepChannelLevel {
            channel: denon_core::KnownChannel::Center,
            up: false,
        };
        let request = send(&mut model, &step, 1.0);
        model
            .state
            .audio
            .channel_volumes
            .insert(channel.clone(), level(-0.5));
        model.on_result(request, Ok(()));
        assert_eq!(
            entries(&model)[0].changes[0].after,
            Some(Reported::Level(level(-0.5)))
        );
    }

    #[test]
    fn each_receiver_keeps_its_own_history() {
        let mut living_room = online_model();
        let mut studio = DeviceModel::from_snapshot("Studio", snapshot(ConnectionState::Online, 2));
        living_room.state.main.muted = Some(false);
        studio.state.main.muted = Some(false);
        let request = send(&mut living_room, &mute(Zone::Main), 1.0);
        living_room.state.main.muted = Some(true);
        living_room.on_result(request, Ok(()));
        assert_eq!(entries(&living_room).len(), 1);
        assert!(entries(&studio).is_empty());
    }

    fn first_row(model: &DeviceModel, language: Language) -> crate::model::history::HistoryRow {
        model
            .history_rows(language, VolumeScale::Decibels, None)
            .remove(0)
    }

    #[test]
    fn a_running_sleep_timer_has_its_own_reason() {
        let mut model = online_model();
        model.state.main.sleep = Some(denon_core::SleepTimer::Minutes(45));
        confirm(
            &mut model,
            &Action::Sleep {
                zone: Zone::Main,
                minutes: None,
            },
            1.0,
        );
        assert_eq!(
            first_row(&model, Language::German).undo,
            Err("Ein laufender Einschlaf-Timer lässt sich nicht zurücknehmen".to_owned())
        );
        assert_eq!(
            first_row(&model, Language::English).undo,
            Err("A running sleep timer cannot be taken back".to_owned())
        );
    }

    #[test]
    fn a_quick_select_row_names_its_slot() {
        let mut model = online_model();
        confirm(&mut model, &Action::QuickSelect(2), 1.0);
        assert_eq!(first_row(&model, Language::German).label, "Schnellwahl 2");
        assert_eq!(first_row(&model, Language::English).label, "Quick select 2");
    }

    #[test]
    fn a_zone2_quick_select_row_names_its_slot() {
        let mut model = online_model();
        model.state.zone2.power = Some(true);
        confirm(&mut model, &Action::Zone2QuickSelect(3), 1.0);
        assert_eq!(
            first_row(&model, Language::English).label,
            "Quick select 3 Zone 2"
        );
    }

    #[test]
    fn a_speaker_distance_row_shows_the_unit_of_the_setup_window() {
        let mut model = online_model();
        let channel = denon_core::KnownChannel::FrontLeft;
        model
            .state
            .speaker_setup
            .distances
            .insert(denon_core::Channel::Known(channel), 360);
        model.speaker_setup_details = Some(SpeakerSetupDetails::Read(SpeakerSetupRead {
            layout: Some(denon_core::SpeakerLayout {
                unit: denon_core::DistanceUnit::Metres,
                maximum_milliseconds: 50,
                channels: vec![channel],
            }),
            answered: vec![QueryTarget::SpeakerSetup(
                denon_core::SpeakerSetupKind::Distances,
            )],
        }));
        confirm(
            &mut model,
            &Action::SpeakerDistance { channel, raw: 390 },
            1.0,
        );
        assert_eq!(
            first_row(&model, Language::English).values,
            "3.60 m → 3.90 m"
        );
        assert_eq!(
            first_row(&model, Language::German).values,
            "3,60 m → 3,90 m"
        );
    }

    #[test]
    fn a_reset_is_listed_as_requested_not_as_done() {
        use crate::model::inputs::reset_history_text;
        let cases = [
            (
                denon_core::InputDefaults::Names,
                "Zurücksetzen der Quellnamen angefordert",
                "Source name reset requested",
            ),
            (
                denon_core::InputDefaults::Assignment,
                "Zurücksetzen der Anschlüsse angefordert",
                "Connector reset requested",
            ),
        ];
        for (defaults, german, english) in cases {
            let mut model = online_model();
            model.record_action(3.0, CLOCK, reset_history_text(defaults));
            assert_eq!(first_row(&model, Language::German).label, german);
            assert_eq!(first_row(&model, Language::English).label, english);
        }
    }

    #[test]
    fn the_not_connected_reason_starts_with_a_capital() {
        let mut model = online_model();
        model.state.main.muted = Some(false);
        confirm(&mut model, &mute(Zone::Main), 1.0);
        model.apply(&Event::Connection(ConnectionState::Disconnected), || {
            snapshot(ConnectionState::Disconnected, 1)
        });
        for language in [Language::German, Language::English] {
            let Err(reason) = first_row(&model, language).undo else {
                panic!("offline entry offers undo");
            };
            let first = reason.chars().next().unwrap();
            assert!(first.is_uppercase(), "{reason}");
        }
    }

    #[test]
    fn a_factory_reset_is_listed_not_reversible() {
        let mut model = online_model();
        model.record_action(3.0, CLOCK, Text::HistoryNamesResetRequested);
        let entries = entries(&model);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, EntryKind::Action);
        assert_eq!(model.history().newest_to_undo(), None);
        let rows = model
            .history()
            .rows(Language::German, VolumeScale::Decibels, &model);
        assert_eq!(rows[0].label, "Zurücksetzen der Quellnamen angefordert");
        assert_eq!(rows[0].time, CLOCK);
        assert_eq!(rows[0].values, "");
        assert_eq!(
            rows[0].undo,
            Err("Der vorherige Stand wird nicht gemerkt".to_owned())
        );
    }

    fn confirm(model: &mut DeviceModel, action: &Action, now: f64) -> u64 {
        let request = send(model, action, now);
        model.on_result(request, Ok(()));
        entries(model)[0].id
    }

    fn plan(model: &DeviceModel, entry: u64, read_done: bool) -> UndoPlan {
        model.plan_undo(Language::German, VolumeScale::Decibels, entry, read_done)
    }

    fn unmute() -> Action {
        Action::Mute {
            zone: Zone::Main,
            muted: false,
        }
    }

    fn muted_entry(model: &mut DeviceModel) -> u64 {
        model.state.main.muted = Some(false);
        let id = confirm(model, &mute(Zone::Main), 1.0);
        model.state.main.muted = Some(true);
        id
    }

    const RECEIVER_MAC: &str = "0005CD000001";
    const OTHER_MAC: &str = "0005CD000002";
    const RECEIVER_SERIAL: &str = "SERIAL0001";
    const OTHER_SERIAL: &str = "SERIAL0002";

    fn identified(mac: Option<&str>, serial: Option<&str>) -> Snapshot {
        let mut identified = snapshot(ConnectionState::Online, 2);
        identified.state.identity = Some(denon_core::Identity {
            model: "AVC-X3800H".to_owned(),
            mac: mac.map(str::to_owned),
            serial: serial.map(str::to_owned),
            firmware: BTreeMap::new(),
        });
        identified
    }

    /// Two receivers that swapped their network addresses: an undo would set the values of one on
    /// the other.
    #[test]
    fn another_receiver_at_the_address_drops_the_history() {
        let mut model =
            DeviceModel::from_snapshot("Living room", identified(Some(RECEIVER_MAC), None));
        muted_entry(&mut model);
        model.apply(&Event::StateReset, || snapshot(ConnectionState::Online, 2));
        model.apply(&Event::StateReset, || identified(None, None));
        assert_eq!(
            entries(&model).len(),
            1,
            "an unknown identity is no other receiver"
        );
        model.apply(&Event::StateReset, || identified(Some(OTHER_MAC), None));
        assert!(entries(&model).is_empty());
        assert_eq!(model.notice(), Some(&Notice::OtherReceiver));
        assert_eq!(model.newest_to_undo(), None);
    }

    #[test]
    fn another_serial_number_is_another_receiver_too() {
        let mut model =
            DeviceModel::from_snapshot("Living room", identified(None, Some(RECEIVER_SERIAL)));
        muted_entry(&mut model);
        model.apply(&Event::StateReset, || {
            identified(Some(OTHER_MAC), Some(OTHER_SERIAL))
        });
        assert!(entries(&model).is_empty());
    }

    #[test]
    fn the_same_receiver_after_a_reconnect_keeps_the_history() {
        let mut model =
            DeviceModel::from_snapshot("Living room", identified(Some(RECEIVER_MAC), None));
        muted_entry(&mut model);
        model.apply(&Event::StateReset, || snapshot(ConnectionState::Online, 2));
        model.apply(&Event::StateReset, || {
            identified(Some(RECEIVER_MAC), Some(RECEIVER_SERIAL))
        });
        model.apply(&Event::StateReset, || {
            identified(None, Some(RECEIVER_SERIAL))
        });
        assert_eq!(entries(&model).len(), 1);
        assert_eq!(model.notice(), None);
    }

    /// The undo question for a change on one receiver was still open when another answered at the
    /// address with the same value; confirming it sent the first receiver's undo to the second.
    #[test]
    fn an_undo_confirmed_after_another_receiver_answered_sends_nothing() {
        let mut model =
            DeviceModel::from_snapshot("Living room", identified(Some(RECEIVER_MAC), None));
        let entry = muted_entry(&mut model);
        let decided = model.undo_decided(entry);
        let mut other_receiver = identified(Some(OTHER_MAC), None);
        other_receiver.state.main.muted = Some(true);
        model.apply(&Event::StateReset, || other_receiver);

        let outcome = model.start_undo(entry, vec![unmute()], decided, 5.0, CLOCK, false);

        assert!(outcome.is_none(), "{outcome:?}");
        assert!(!model.pending().is_pending(ControlId::Mute(Zone::Main)));
    }

    /// The note why the history is empty went with the next step of the same connection.
    #[test]
    fn the_other_receiver_note_outlives_the_end_of_syncing() {
        let mut model =
            DeviceModel::from_snapshot("Living room", identified(Some(RECEIVER_MAC), None));
        muted_entry(&mut model);
        let mut syncing_other = identified(Some(OTHER_MAC), None);
        syncing_other.connection = ConnectionState::Synchronising;
        model.apply(&Event::StateReset, || syncing_other);
        model.apply(&Event::Connection(ConnectionState::Online), || {
            unreachable!("connection events carry no state")
        });
        assert_eq!(model.notice(), Some(&Notice::OtherReceiver));
    }

    fn start(model: &mut DeviceModel, entry: u64, actions: Vec<Action>) -> RequestId {
        match model.start_undo(entry, actions, DecidedValues::default(), 5.0, CLOCK, false) {
            Some(Outcome::Send(_, request)) => request,
            other => panic!("expected a send, got {other:?}"),
        }
    }

    fn inputs_set_to(level: i8, sources: &[KnownSource]) -> Vec<Action> {
        sources
            .iter()
            .map(|source| Action::SetSourceValue {
                source: *source,
                value: InputValue::Level(level),
            })
            .collect()
    }

    fn set_level(model: &mut DeviceModel, source: KnownSource, level: i8) {
        model.state.sources.get_mut(source.token()).unwrap().level = Some(level);
    }

    fn sent_action(model: &DeviceModel, request: RequestId) -> Action {
        model.recordings[&request].change.action.clone()
    }

    #[test]
    fn undo_sends_the_value_before() {
        let mut model = online_model();
        let id = muted_entry(&mut model);
        assert_eq!(plan(&model, id, false), UndoPlan::Send(vec![unmute()]));
        let request = start(&mut model, id, vec![unmute()]);
        assert_eq!(sent_action(&model, request), unmute());
        assert!(model.history().entry(id).unwrap().undone);
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Blocked(Text::HistoryReasonUndone)
        );
    }

    /// While the undo of the newer entry waits for its answer, the older entry of the same
    /// control waits too, in the plan and in its row; once answered it can be taken back.
    #[test]
    fn an_entry_whose_control_is_being_undone_waits() {
        let mut model = online_model();
        let older = muted_entry(&mut model);
        model.tick(10.0, false);
        let newer = confirm(&mut model, &unmute(), 10.0);
        model.state.main.muted = Some(false);
        let request = start(&mut model, newer, vec![mute(Zone::Main)]);
        let waiting = UndoPlan::Blocked(Text::HistoryUndoWaiting);
        assert_eq!(plan(&model, older, false), waiting);
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        let row = rows.iter().find(|row| row.id == older).unwrap();
        assert_eq!(row.undo, Err("Waiting for the receiver…".to_owned()));
        model.state.main.muted = Some(true);
        model.on_result(request, Ok(()));
        assert_eq!(plan(&model, older, false), UndoPlan::Send(vec![unmute()]));
    }

    #[test]
    fn a_value_changed_since_asks_first() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-35.0));
        let id = confirm(&mut model, &set_main_volume(-28.0), 1.0);
        model.state.main.volume = Some(volume(-20.0));
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Ask {
                lines: vec![
                    "Lautstärke Hauptzone: jetzt -20,0 dB, nach der Änderung -28,0 dB".to_owned()
                ],
                actions: vec![set_main_volume(-35.0)],
            }
        );
        let english = model.plan_undo(Language::English, VolumeScale::Decibels, id, false);
        let UndoPlan::Ask { lines, .. } = english else {
            panic!("expected a question, got {english:?}");
        };
        assert_eq!(
            lines,
            ["Volume Main zone: now -20.0 dB, after the change -28.0 dB"]
        );

        model.state.main.volume = Some(volume(-28.0));
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Send(vec![set_main_volume(-35.0)])
        );
    }

    #[test]
    fn an_unknown_source_value_reads_first() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let id = entries(&model)[0].id;
        for source in INPUTS_APPLIED {
            model.state.sources.get_mut(source.token()).unwrap().level = None;
        }
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Read(UndoRead::SourceSetup)
        );
        let asked = plan(&model, id, true);
        let UndoPlan::Ask { lines, actions } = asked else {
            panic!("expected a question, got {asked:?}");
        };
        assert_eq!(lines.len(), 3);
        assert_eq!(
            lines[0],
            format!(
                "Pegel ({}): jetzt unbekannt, nach der Änderung 3,0 dB",
                KnownSource::BluRay.token()
            )
        );
        assert_eq!(actions, inputs_set_to(0, &INPUTS_APPLIED));
    }

    #[test]
    fn an_unknown_speaker_value_reads_first() {
        let channel = denon_core::KnownChannel::Center;
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        read_speaker_setup(&mut model, speaker_read());
        let levels = &mut model.state.speaker_setup.levels;
        levels.insert(denon_core::Channel::Known(channel), level(0.0));
        let action = Action::SpeakerLevel {
            channel,
            decibels: 1.0,
        };
        let id = confirm(&mut model, &action, 1.0);
        model.state.speaker_setup.levels.clear();
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Read(UndoRead::SpeakerSetup)
        );
        assert!(matches!(plan(&model, id, true), UndoPlan::Ask { .. }));
    }

    /// A source value counts only as far as the read answered its list: the levels the model
    /// holds equal the values after the apply, yet an unanswered list of levels is asked
    /// about; once answered they go back without a question.
    #[test]
    fn a_source_value_counts_only_if_the_read_answered_its_list() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let id = entries(&model)[0].id;
        let mut answered = denon_core::SOURCE_SETUP_LISTS.to_vec();
        answered.retain(|list| *list != QueryTarget::SourceLevels);
        let read = model.start_input_setup_read();
        let partly = InputSetupRead {
            page: None,
            answered,
        };
        model.answer_input_setup_read(read, InputSetupDetails::Read(partly));
        let asked = plan(&model, id, true);
        let UndoPlan::Ask { lines, actions } = asked else {
            panic!("expected a question, got {asked:?}");
        };
        assert_eq!(lines.len(), INPUTS_APPLIED.len());
        assert!(lines.iter().all(|line| line.contains("jetzt unbekannt")));
        assert_eq!(actions, inputs_set_to(0, &INPUTS_APPLIED));

        let read = model.start_input_setup_read();
        model.answer_input_setup_read(read, InputSetupDetails::Failed);
        assert!(matches!(plan(&model, id, true), UndoPlan::Ask { .. }));

        answer_source_setup_read(&mut model);
        assert_eq!(
            plan(&model, id, true),
            UndoPlan::Send(inputs_set_to(0, &INPUTS_APPLIED))
        );
    }

    /// The same for the speaker setup: another list answered is no answer for the levels.
    #[test]
    fn a_speaker_value_counts_only_if_the_read_answered_its_list() {
        let channel = denon_core::KnownChannel::Center;
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        read_speaker_setup(&mut model, speaker_read());
        let levels = &mut model.state.speaker_setup.levels;
        levels.insert(denon_core::Channel::Known(channel), level(0.0));
        let to_one = Action::SpeakerLevel {
            channel,
            decibels: 1.0,
        };
        let request = send(&mut model, &to_one, 1.0);
        let levels = &mut model.state.speaker_setup.levels;
        levels.insert(denon_core::Channel::Known(channel), level(1.0));
        model.on_result(request, Ok(()));
        let id = entries(&model)[0].id;
        let distances = QueryTarget::SpeakerSetup(denon_core::SpeakerSetupKind::Distances);
        let read = model.start_speaker_setup_read();
        let partly = SpeakerSetupRead {
            layout: None,
            answered: vec![distances],
        };
        model.answer_speaker_setup_read(read, SpeakerSetupDetails::Read(partly));
        assert!(matches!(plan(&model, id, true), UndoPlan::Ask { .. }));

        let read = model.start_speaker_setup_read();
        model.answer_speaker_setup_read(read, speaker_read());
        let back = Action::SpeakerLevel {
            channel,
            decibels: 0.0,
        };
        assert_eq!(plan(&model, id, true), UndoPlan::Send(vec![back]));
    }

    /// A speaker setup read in which the receiver left `unanswered` out.
    fn speaker_read_without(unanswered: QueryTarget) -> SpeakerSetupDetails {
        let SpeakerSetupDetails::Read(mut read) = speaker_read() else {
            panic!("a read");
        };
        read.answered.retain(|list| *list != unanswered);
        SpeakerSetupDetails::Read(read)
    }

    fn newest_undo(model: &DeviceModel) -> Change {
        let entry = entries(model)[0];
        assert!(matches!(entry.kind, EntryKind::Undo { .. }), "{entry:?}");
        entry.changes[0].clone()
    }

    /// The level had changed outside the app, the read did not tell it, and the undo was sent all
    /// the same. Its own entry then offered to put back the value the app still remembered.
    #[test]
    fn an_undo_made_without_knowing_the_speaker_value_has_no_way_back() {
        let channel = denon_core::KnownChannel::Center;
        let to = |decibels| Action::SpeakerLevel { channel, decibels };
        let levels = QueryTarget::SpeakerSetup(denon_core::SpeakerSetupKind::Levels);
        let mut model = online_model();
        read_speaker_setup(&mut model, speaker_read());
        hold_speaker_value(&mut model, &to(0.0));
        let request = send(&mut model, &to(1.0), 1.0);
        hold_speaker_value(&mut model, &to(1.0));
        model.on_result(request, Ok(()));
        let entry = entries(&model)[0].id;

        read_speaker_setup(&mut model, speaker_read_without(levels));
        let UndoPlan::Ask { actions, .. } = plan(&model, entry, true) else {
            panic!("an unknown value is asked about");
        };
        let request = start(&mut model, entry, actions);
        hold_speaker_value(&mut model, &to(0.0));
        model.on_result(request, Ok(()));
        read_speaker_setup(&mut model, speaker_read());
        assert_eq!(newest_undo(&model).before, None);
        let undo = entries(&model)[0].id;
        assert_eq!(
            plan(&model, undo, true),
            UndoPlan::Blocked(Text::HistoryReasonUnknown)
        );
    }

    /// The same for the input fields, undone and set directly.
    #[test]
    fn an_input_value_the_read_left_out_is_no_value_to_go_back_to() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let known = entries(&model)[0];
        assert!(known.changes.iter().all(|change| change.before.is_some()));
        let entry = known.id;

        let mut answered = denon_core::SOURCE_SETUP_LISTS.to_vec();
        answered.retain(|list| *list != QueryTarget::SourceLevels);
        let read = model.start_input_setup_read();
        let partly = InputSetupRead {
            page: None,
            answered,
        };
        model.answer_input_setup_read(read, InputSetupDetails::Read(partly));
        let UndoPlan::Ask { actions, .. } = plan(&model, entry, true) else {
            panic!("an unknown value is asked about");
        };
        let mut request = Some(start(&mut model, entry, actions));
        while let Some(sent) = request {
            model.on_result(sent, Ok(()));
            request = model.next_undo(6.0, CLOCK, false).map(|(next, _)| next);
        }
        let undo = entries(&model)[0];
        assert!(matches!(undo.kind, EntryKind::Undo { .. }), "{undo:?}");
        assert_eq!(undo.changes.len(), INPUTS_APPLIED.len());
        for change in &undo.changes {
            assert_eq!(
                (&change.before, &change.restore),
                (&None, &Restore::Unknown)
            );
        }

        let direct = inputs_set_to(5, &[KnownSource::BluRay]).remove(0);
        confirm(&mut model, &direct, 20.0);
        assert_eq!(entries(&model)[0].changes[0].before, None);
    }

    /// Makes the receiver hold the source value `action` sets.
    fn hold_source_value(model: &mut DeviceModel, action: &Action) {
        let Action::SetSourceValue { source, value } = action else {
            panic!("not a source value: {action:?}");
        };
        let info = model.state.sources.get_mut(source.token()).unwrap();
        match value {
            InputValue::Name(name) => info.name = Some(name.clone()),
            InputValue::Level(level) => info.level = Some(*level),
            other => panic!("not held here: {other:?}"),
        }
    }

    /// A name and a level applied together, taken back while the read left out the levels: the
    /// undo's level has no value before it. Undoing that undo put back only the name and said
    /// nothing about the level.
    #[test]
    fn undoing_a_mixed_undo_names_the_value_it_leaves() {
        let source = KnownSource::BluRay;
        let name = |text: &str| Action::SetSourceValue {
            source,
            value: InputValue::Name(text.to_owned()),
        };
        let level = |decibels| Action::SetSourceValue {
            source,
            value: InputValue::Level(decibels),
        };
        for order in [[name("Film"), level(3)], [level(3), name("Film")]] {
            let case = format!("{order:?}");
            let mut model = online_model();
            answer_source_setup_read(&mut model);
            let info = denon_core::SourceInfo {
                name: Some("Blu-ray".to_owned()),
                level: Some(0),
                ..Default::default()
            };
            model.state.sources.insert(source.token().to_owned(), info);
            let batch = 41;
            for action in &order {
                let outcome = model.submit(action, Origin::Batch(batch), 1.0, CLOCK, false);
                let Outcome::Send(_, request) = outcome else {
                    panic!("{case}: expected a send, got {outcome:?}");
                };
                hold_source_value(&mut model, action);
                model.on_result(request, Ok(()));
            }
            model.close_history_batch(batch);
            let entry = entries(&model)[0].id;

            let mut answered = denon_core::SOURCE_SETUP_LISTS.to_vec();
            answered.retain(|list| *list != QueryTarget::SourceLevels);
            let read = model.start_input_setup_read();
            let partly = InputSetupRead {
                page: None,
                answered,
            };
            model.answer_input_setup_read(read, InputSetupDetails::Read(partly));
            let UndoPlan::Ask { actions, .. } = plan(&model, entry, true) else {
                panic!("{case}: an unknown level is asked about");
            };
            let mut request = Some(start(&mut model, entry, actions));
            while let Some(sent) = request {
                let action = sent_action(&model, sent);
                hold_source_value(&mut model, &action);
                model.on_result(sent, Ok(()));
                request = model.next_undo(6.0, CLOCK, false).map(|(next, _)| next);
            }
            let undo = entries(&model)[0];
            assert!(matches!(undo.kind, EntryKind::Undo { .. }), "{case}");

            let planned = plan(&model, undo.id, true);
            let UndoPlan::Ask { lines, actions } = planned else {
                panic!("{case}: the level left as it is is named, got {planned:?}");
            };
            assert_eq!(lines.len(), 1, "{case}: {lines:?}");
            assert!(
                lines[0].starts_with("Pegel (Blu-ray): "),
                "{case}: {lines:?}"
            );
            assert_eq!(actions, vec![name("Film")], "{case}");
        }
    }

    const OTHER_SPEAKER_SETUP: &str =
        "Another speaker preset, Dirac slot or distance unit is active now";

    /// Each kind of speaker setup change as the value before it, the value after it and another
    /// value, all of the same control.
    fn speaker_setup_changes() -> [[Action; 3]; 5] {
        use denon_core::{CrossoverGroup, KnownChannel};
        let channel = KnownChannel::Center;
        let level = |decibels| Action::SpeakerLevel { channel, decibels };
        let distance = |raw| Action::SpeakerDistance { channel, raw };
        let crossover = |hertz| Action::Crossover {
            group: CrossoverGroup::Front,
            hertz,
        };
        [
            [level(0.0), level(-1.0), level(2.5)],
            [distance(300), distance(320), distance(250)],
            [crossover(80), crossover(100), crossover(120)],
            [
                Action::TactileTransducerLevel(0),
                Action::TactileTransducerLevel(-3),
                Action::TactileTransducerLevel(2),
            ],
            [
                Action::TactileTransducerLowPass(80),
                Action::TactileTransducerLowPass(100),
                Action::TactileTransducerLowPass(120),
            ],
        ]
    }

    /// Makes the receiver hold the speaker setup value `action` sets.
    fn hold_speaker_value(model: &mut DeviceModel, action: &Action) {
        let setup = &mut model.state.speaker_setup;
        match action {
            Action::SpeakerLevel { channel, decibels } => {
                let level = denon_core::ChannelLevel::from_decibels(*decibels).unwrap();
                setup
                    .levels
                    .insert(denon_core::Channel::Known(*channel), level);
            }
            Action::SpeakerDistance { channel, raw } => {
                setup
                    .distances
                    .insert(denon_core::Channel::Known(*channel), *raw);
            }
            Action::Crossover { group, hertz } => {
                let setting = denon_core::CrossoverSetting::Hertz(*hertz);
                setup.crossovers.insert(*group, setting);
            }
            Action::TactileTransducerLevel(decibels) => {
                setup.tactile_transducer.level = Some(*decibels);
            }
            Action::TactileTransducerLowPass(hertz) => {
                setup.tactile_transducer.low_pass = Some(*hertz);
            }
            other => panic!("not a speaker setup value: {other:?}"),
        }
    }

    fn set_speaker_preset(model: &mut DeviceModel, preset: Option<denon_core::SpeakerPreset>) {
        let kind = DeviceDetailKind::SpeakerPreset;
        match preset {
            Some(preset) => {
                let detail = DeviceDetail::SpeakerPreset(preset);
                model.state.device.details.insert(kind, detail);
            }
            None => {
                model.state.device.details.remove(&kind);
            }
        }
    }

    /// A speaker setup read in which the receiver answered every list, with its distances in
    /// `unit`.
    fn speaker_read_in(unit: denon_core::DistanceUnit) -> SpeakerSetupDetails {
        let layout = denon_core::SpeakerLayout {
            unit,
            maximum_milliseconds: 50,
            channels: vec![denon_core::KnownChannel::Center],
        };
        SpeakerSetupDetails::Read(SpeakerSetupRead {
            layout: Some(layout),
            answered: denon_core::SpeakerSetupKind::ALL
                .map(QueryTarget::SpeakerSetup)
                .to_vec(),
        })
    }

    fn read_speaker_setup(model: &mut DeviceModel, answer: SpeakerSetupDetails) {
        let read = model.start_speaker_setup_read();
        model.answer_speaker_setup_read(read, answer);
    }

    /// The change of `before` to `after`, confirmed while `preset` was active and the distances
    /// were read in metres.
    fn speaker_change_on(
        model: &mut DeviceModel,
        preset: Option<denon_core::SpeakerPreset>,
        before: &Action,
        after: &Action,
    ) -> u64 {
        set_speaker_preset(model, preset);
        read_speaker_setup(model, speaker_read_in(denon_core::DistanceUnit::Metres));
        hold_speaker_value(model, before);
        let request = send(model, after, 1.0);
        hold_speaker_value(model, after);
        model.on_result(request, Ok(()));
        entries(model)[0].id
    }

    fn assert_other_speaker_setup(model: &DeviceModel, entry: u64, case: &str) {
        let planned = model.plan_undo(Language::English, VolumeScale::Decibels, entry, true);
        let UndoPlan::Blocked(reason) = planned else {
            panic!("{case}: expected a blocked undo, got {planned:?}");
        };
        assert_eq!(tr(Language::English, reason), OTHER_SPEAKER_SETUP, "{case}");
    }

    /// Probe 2026-12-13: a level changed on preset 1 and taken back after a switch to preset 2,
    /// which held the same value, went out to preset 2 without a question. Each preset holds its
    /// own calibration, so the undo of a speaker setup change made on another one is refused.
    #[test]
    fn undo_after_a_speaker_preset_switch_is_blocked() {
        use denon_core::SpeakerPreset;
        for [before, after, other] in speaker_setup_changes() {
            for now in [&after, &other] {
                let mut model = online_model();
                let entry =
                    speaker_change_on(&mut model, Some(SpeakerPreset::One), &before, &after);
                set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
                read_speaker_setup(
                    &mut model,
                    speaker_read_in(denon_core::DistanceUnit::Metres),
                );
                hold_speaker_value(&mut model, now);
                assert_other_speaker_setup(&model, entry, &format!("{after:?}, now {now:?}"));
                let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
                assert_eq!(rows[0].undo, Err(OTHER_SPEAKER_SETUP.to_owned()));
            }
        }
    }

    /// A preset that was known and is not known now may be another one.
    #[test]
    fn undo_after_the_speaker_preset_became_unknown_is_blocked() {
        let [before, after, _] = &speaker_setup_changes()[0];
        let mut model = online_model();
        let entry = speaker_change_on(
            &mut model,
            Some(denon_core::SpeakerPreset::One),
            before,
            after,
        );
        set_speaker_preset(&mut model, None);
        assert_other_speaker_setup(&model, entry, "preset unknown now");
    }

    /// The control: on the same preset, and on a receiver without presets, each kind goes back
    /// without a question.
    #[test]
    fn undo_on_the_same_speaker_preset_sends_the_value_before() {
        for preset in [Some(denon_core::SpeakerPreset::One), None] {
            for [before, after, _] in speaker_setup_changes() {
                let mut model = online_model();
                let entry = speaker_change_on(&mut model, preset, &before, &after);
                read_speaker_setup(
                    &mut model,
                    speaker_read_in(denon_core::DistanceUnit::Metres),
                );
                assert_eq!(
                    plan(&model, entry, true),
                    UndoPlan::Send(vec![before.clone()]),
                    "{preset:?}, {after:?}"
                );
            }
        }
    }

    /// A distance's raw number means another length in another unit.
    #[test]
    fn undo_of_a_distance_after_the_distance_unit_changed_is_blocked() {
        let [before, after, _] = &speaker_setup_changes()[1];
        let preset = Some(denon_core::SpeakerPreset::One);
        let mut model = online_model();
        let entry = speaker_change_on(&mut model, preset, before, after);
        read_speaker_setup(
            &mut model,
            speaker_read_in(denon_core::DistanceUnit::Feet(
                denon_core::FeetRatio::TrueFoot,
            )),
        );
        assert_other_speaker_setup(&model, entry, "feet now");

        let mut model = online_model();
        let entry = speaker_change_on(&mut model, preset, before, after);
        read_speaker_setup(&mut model, speaker_read());
        assert_other_speaker_setup(&model, entry, "unit unknown now");
    }

    /// The receiver reports the speaker setup of the active Dirac filter: a value changed with a
    /// filter and taken back after Dirac went off went into the setup without it, although a
    /// fresh read showed the value after the change.
    #[test]
    fn undo_of_a_speaker_level_after_dirac_went_off_is_blocked() {
        use denon_core::{DistanceUnit, SpeakerPreset, SpeakerSetupKind};
        for [before, after, _] in speaker_setup_changes() {
            let case = format!("{after:?}");
            let mut model = online_model();
            model.state.audio.dirac_active_slot = Some(Some(1));
            let entry = speaker_change_on(&mut model, Some(SpeakerPreset::One), &before, &after);
            let decided = model.undo_decided(entry);
            report_dirac_slot(&mut model, None);
            let levels = QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels);
            assert!(!model.setup_read_current(levels), "{case}: read before");
            read_speaker_setup(&mut model, speaker_read_in(DistanceUnit::Metres));
            hold_speaker_value(&mut model, &after);
            assert_other_speaker_setup(&model, entry, &case);
            // Switched while the question about the undo was open.
            let undo = vec![before.clone()];
            let held = model.start_undo(entry, undo, decided, 5.0, CLOCK, false);
            assert_eq!(held, None, "{case}");
            assert_eq!(model.take_paused_undos(), [entry], "{case}");
        }
    }

    /// One entry holds the values of one Dirac filter.
    #[test]
    fn speaker_changes_with_two_dirac_slots_stay_two_entries() {
        let [before, after, _] = &speaker_setup_changes()[0];
        let mut model = online_model();
        model.state.audio.dirac_active_slot = Some(Some(1));
        speaker_change_on(&mut model, None, before, after);
        report_dirac_slot(&mut model, None);
        speaker_change_on(&mut model, None, after, before);
        assert_eq!(entries(&model).len(), 2);
    }

    /// A preset switch after the undo was decided and before it goes out holds it, and planned
    /// again it is refused.
    #[test]
    fn undo_held_by_a_speaker_preset_switch_after_the_decision() {
        use denon_core::SpeakerPreset;
        let [before, after, _] = &speaker_setup_changes()[0];
        let mut model = online_model();
        let entry = speaker_change_on(&mut model, Some(SpeakerPreset::One), before, after);
        read_speaker_setup(
            &mut model,
            speaker_read_in(denon_core::DistanceUnit::Metres),
        );
        assert_eq!(
            plan(&model, entry, true),
            UndoPlan::Send(vec![before.clone()])
        );
        let decided = model.undo_decided(entry);

        set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
        read_speaker_setup(
            &mut model,
            speaker_read_in(denon_core::DistanceUnit::Metres),
        );
        let outcome = model.start_undo(entry, vec![before.clone()], decided, 5.0, CLOCK, false);
        assert_eq!(outcome, None, "held, not sent");
        assert_eq!(model.next_deadline(), None, "nothing waits for an answer");
        assert_eq!(model.take_paused_undos(), vec![entry]);
        assert_other_speaker_setup(&model, entry, "planned again");
    }

    /// The preset is known without a read: an undo it refuses reads nothing first.
    #[test]
    fn undo_refused_by_the_speaker_preset_reads_nothing_first() {
        use denon_core::SpeakerPreset;
        for [before, after, _] in speaker_setup_changes() {
            let mut model = online_model();
            let entry = speaker_change_on(&mut model, Some(SpeakerPreset::One), &before, &after);
            set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
            let planned = plan(&model, entry, false);
            assert_eq!(
                planned,
                UndoPlan::Blocked(Text::HistoryReasonOtherSpeakerSetup),
                "{after:?}"
            );
        }
    }

    /// Back on the preset of the change, an undo only has to read the values first.
    #[test]
    fn the_note_about_another_preset_ends_back_on_the_preset() {
        use denon_core::SpeakerPreset;
        let [before, after, _] = &speaker_setup_changes()[0];
        let mut model = online_model();
        speaker_change_on(&mut model, Some(SpeakerPreset::One), before, after);
        set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
        model.forget_speaker_setup();
        let note = Notice::UndoBlocked(Text::HistoryReasonOtherSpeakerSetup);
        model.note_undo(note.clone());
        model.tick(2.0, false);
        assert_eq!(model.notice(), Some(&note));
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        model.tick(3.0, false);
        assert_eq!(model.notice(), None);
    }

    /// The second level of an undo of two is held when the preset switched while the first one
    /// went out.
    #[test]
    fn undo_held_by_a_speaker_preset_switch_between_its_actions() {
        use denon_core::{KnownChannel, SpeakerPreset};
        let level = |channel, decibels| Action::SpeakerLevel { channel, decibels };
        let channels = [KnownChannel::Center, KnownChannel::FrontLeft];
        let mut model = online_model();
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        read_speaker_setup(
            &mut model,
            speaker_read_in(denon_core::DistanceUnit::Metres),
        );
        for channel in channels {
            hold_speaker_value(&mut model, &level(channel, 0.0));
            let request = model
                .submit(&level(channel, -1.0), Origin::Batch(1), 1.0, CLOCK, false)
                .request()
                .expect("sent");
            hold_speaker_value(&mut model, &level(channel, -1.0));
            model.on_result(request, Ok(()));
        }
        model.close_history_batch(1);
        let entry = entries(&model)[0].id;
        let UndoPlan::Send(actions) = plan(&model, entry, true) else {
            panic!("expected a send");
        };
        assert_eq!(actions.len(), 2);
        let decided = model.undo_decided(entry);
        let first = model
            .start_undo(entry, actions, decided, 5.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the first level went out");

        set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
        hold_speaker_value(&mut model, &level(channels[0], 0.0));
        model.on_result(first, Ok(()));
        assert!(
            model.next_undo(6.0, CLOCK, false).is_none(),
            "held, not sent"
        );
        assert_eq!(model.take_paused_undos(), vec![entry]);
    }

    /// A zone 2 change confirmed from `before` to `after` while zone 2 was on.
    fn zone2_change(model: &mut DeviceModel, before: Action, after: Action, now: f64) -> u64 {
        model.state.zone2.power = Some(true);
        match &before {
            Action::Zone2Source(token) => {
                model.state.zone2.source = Some(Source::from_token(token));
            }
            Action::Mute { muted, .. } => model.state.zone2.muted = Some(*muted),
            Action::SetVolume { decibels, .. } => {
                model.state.zone2.volume = Some(volume(*decibels));
            }
            other => panic!("not a zone 2 action: {other:?}"),
        }
        let request = send(model, &after, now);
        match &after {
            Action::Zone2Source(token) => {
                model.state.zone2.source = Some(Source::from_token(token));
            }
            Action::Mute { muted, .. } => model.state.zone2.muted = Some(*muted),
            Action::SetVolume { decibels, .. } => {
                model.state.zone2.volume = Some(volume(*decibels));
            }
            other => panic!("not a zone 2 action: {other:?}"),
        }
        model.on_result(request, Ok(()));
        entries(model).last().expect("the change is filed").id
    }

    fn zone2_source_change(model: &mut DeviceModel) -> u64 {
        zone2_change(
            model,
            Action::Zone2Source("CD".to_owned()),
            Action::Zone2Source("BD".to_owned()),
            1.0,
        )
    }

    /// `Z2<source>` switches zone 2 on, so an undo of a zone 2 source change must not go out
    /// while zone 2 is off or its power is not known.
    #[test]
    fn undo_of_a_zone2_source_change_is_blocked_while_zone2_is_off() {
        for (power, case) in [(Some(false), "off"), (None, "unknown")] {
            let mut model = online_model();
            let entry = zone2_source_change(&mut model);
            model.state.zone2.power = power;
            assert_eq!(
                plan(&model, entry, true),
                UndoPlan::Blocked(Text::HistoryReasonZone2Off),
                "{case}"
            );
            let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
            let reason = tr(Language::English, Text::HistoryReasonZone2Off);
            assert_eq!(rows[0].undo, Err(reason.to_owned()), "{case}");
        }
    }

    /// The same for a choice from the list: it would switch zone 2 on.
    #[test]
    fn what_chooses_zone2s_source_is_sent_only_while_zone2_is_known_to_be_on() {
        let choice = Action::Zone2Source("CD".to_owned());
        for (power, is_sent) in [(Some(true), true), (Some(false), false), (None, false)] {
            let mut model = online_model();
            model.state.zone2.power = power;
            let outcome = model.submit(&choice, Origin::Click, 1.0, CLOCK, false);
            assert_eq!(outcome.request().is_some(), is_sent, "{power:?}");
            let refused = (!is_sent).then_some(Text::HistoryReasonZone2Off);
            assert_eq!(model.notice().map(Notice::text), refused, "{power:?}");

            let recall = Action::Zone2QuickSelect(1);
            let outcome = model.submit(&recall, Origin::Click, 2.0, CLOCK, false);
            assert_eq!(
                outcome.request().is_some(),
                is_sent,
                "quick select, {power:?}"
            );
        }
    }

    #[test]
    fn undo_of_a_zone2_source_change_is_planned_while_zone2_is_on() {
        let mut model = online_model();
        let entry = zone2_source_change(&mut model);
        assert_eq!(
            plan(&model, entry, true),
            UndoPlan::Send(vec![Action::Zone2Source("CD".to_owned())])
        );
    }

    /// Zone 2 went off between the plan and the send: the source action is refused, not sent.
    #[test]
    fn undo_of_a_zone2_source_change_is_refused_when_zone2_went_off_after_the_plan() {
        let mut model = online_model();
        let entry = zone2_source_change(&mut model);
        let UndoPlan::Send(actions) = plan(&model, entry, true) else {
            panic!("expected a send");
        };
        let decided = model.undo_decided(entry);
        model.state.zone2.power = Some(false);
        let outcome = model.start_undo(entry, actions, decided, 5.0, CLOCK, false);
        assert_eq!(outcome, Some(Outcome::Refused));
        assert_eq!(model.next_deadline(), None, "nothing waits for an answer");
        assert_eq!(
            model.notice().map(Notice::text),
            Some(Text::HistoryReasonZone2Off)
        );
    }

    /// Volume and mute of zone 2 do not switch it on; their undo stays available while it is off.
    #[test]
    fn undo_of_zone2_volume_and_mute_stays_planned_while_zone2_is_off() {
        let mute = |muted| Action::Mute {
            zone: Zone::Zone2,
            muted,
        };
        let set_volume = |decibels| Action::SetVolume {
            zone: Zone::Zone2,
            decibels,
        };
        for (before, after) in [
            (mute(false), mute(true)),
            (set_volume(-40.0), set_volume(-30.0)),
        ] {
            let mut model = online_model();
            let entry = zone2_change(&mut model, before.clone(), after, 1.0);
            model.state.zone2.power = Some(false);
            assert_eq!(
                plan(&model, entry, true),
                UndoPlan::Send(vec![before.clone()]),
                "{before:?}"
            );
        }
    }

    /// The Dirac slot belongs to the input it was chosen on: the main zone's source is the
    /// context of a Dirac change, like the speaker preset for a speaker setup value.
    fn tv() -> Option<Source> {
        Some(Source::from_token("TV"))
    }

    fn blu_ray() -> Option<Source> {
        Some(Source::from_token("BD"))
    }

    /// A Dirac slot change from `before` to `after`, confirmed while `source` was selected.
    fn dirac_change_on(
        model: &mut DeviceModel,
        source: Option<Source>,
        before: Option<u8>,
        after: Option<u8>,
        now: f64,
    ) -> u64 {
        model.state.main.source = source;
        model.state.audio.dirac_active_slot = Some(before);
        let request = send(model, &Action::Dirac(after), now);
        model.state.audio.dirac_active_slot = Some(after);
        model.on_result(request, Ok(()));
        entries(model).last().expect("the change is filed").id
    }

    fn assert_undo_blocked(model: &DeviceModel, entry: u64, case: &str) {
        let planned = plan(model, entry, true);
        assert_eq!(
            planned,
            UndoPlan::Blocked(Text::HistoryReasonOtherSource),
            "{case}"
        );
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        let reason = tr(Language::English, Text::HistoryReasonOtherSource);
        assert_eq!(rows[0].undo, Err(reason.to_owned()), "{case}");
    }

    /// An undo recorded on one input and applied while another was selected changed the other
    /// input's slot.
    #[test]
    fn undo_of_a_dirac_slot_after_the_source_changed_is_blocked() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), None, Some(1), 1.0);
        model.state.main.source = blu_ray();
        assert_undo_blocked(&model, entry, "another source now");
    }

    /// The receiver keeps a Dirac slot per source and speaker preset: taken back after a preset
    /// switch, the slot went into the other preset's setting.
    #[test]
    fn undo_of_a_dirac_slot_after_a_speaker_preset_switch_is_blocked() {
        use denon_core::SpeakerPreset;
        let mut model = online_model();
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        let entry = dirac_change_on(&mut model, tv(), Some(1), None, 1.0);
        let decided = model.undo_decided(entry);
        set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
        assert_other_speaker_setup(&model, entry, "another preset now");
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        assert_eq!(rows[0].undo, Err(OTHER_SPEAKER_SETUP.to_owned()));
        // Switched while the question about the undo was open.
        let undo = vec![Action::Dirac(Some(1))];
        let held = model.start_undo(entry, undo, decided, 5.0, CLOCK, false);
        assert_eq!(held, None, "held, not sent");
        assert_eq!(model.take_paused_undos(), [entry]);
    }

    /// One entry holds one preset's slot, as it holds one source's.
    #[test]
    fn dirac_changes_on_two_speaker_presets_stay_two_entries() {
        use denon_core::SpeakerPreset;
        let mut model = online_model();
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        set_speaker_preset(&mut model, Some(SpeakerPreset::Two));
        dirac_change_on(&mut model, tv(), Some(1), Some(2), 1.5);
        assert_eq!(entries(&model).len(), 2);
    }

    fn name_dirac_slot(model: &mut DeviceModel, slot: u8, name: &str) {
        model.state.audio.dirac_slots.insert(
            slot,
            denon_core::DiracSlotState {
                name: Some(name.to_owned()),
                ..Default::default()
            },
        );
    }

    /// The dashboard lists a Dirac slot by the name the receiver reports, so the history says
    /// the same words for it, in the row and in the undo question.
    #[test]
    fn history_names_a_dirac_slot_like_the_dashboard() {
        let mut model = online_model();
        name_dirac_slot(&mut model, 1, "Movie");
        name_dirac_slot(&mut model, 2, "Music");
        model.state.audio.dirac_slots.insert(3, Default::default());
        let entry = dirac_change_on(&mut model, tv(), None, Some(1), 1.0);
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        assert_eq!(rows[0].values, "Dirac off \u{2192} Movie");

        model.state.audio.dirac_active_slot = Some(Some(2));
        let UndoPlan::Ask { lines, .. } = plan(&model, entry, true) else {
            panic!("a slot changed since is asked about");
        };
        assert!(
            lines[0].contains("Music") && lines[0].contains("Movie"),
            "{lines:?}"
        );

        dirac_change_on(&mut model, blu_ray(), Some(1), Some(3), 2.0);
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        let row = &rows[0];
        assert_eq!(
            row.values, "Movie \u{2192} 3",
            "an unnamed slot keeps its number"
        );
    }

    /// A source that is not known cannot be told from the one the change was made on.
    #[test]
    fn undo_of_a_dirac_slot_with_an_unknown_source_is_blocked() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), None, Some(1), 1.0);
        model.state.main.source = Some(Source::from_token("XYZ"));
        assert_undo_blocked(&model, entry, "unknown source now");
        model.state.main.source = None;
        assert_undo_blocked(&model, entry, "no source now");

        let mut model = online_model();
        let entry = dirac_change_on(&mut model, None, None, Some(1), 1.0);
        assert_undo_blocked(&model, entry, "no source when filed");
        let mut model = online_model();
        let unknown = Some(Source::from_token("XYZ"));
        let entry = dirac_change_on(&mut model, unknown, None, Some(1), 1.0);
        assert_undo_blocked(&model, entry, "unknown source when filed");
    }

    fn with_main_zone_on() -> DeviceModel {
        let mut model = online_model();
        model.state.main.power = Some(true);
        model.tick(0.0, false);
        model
    }

    #[test]
    fn shown_setup_values_are_due_thirty_seconds_after_their_own_last_read() {
        use SetupValueKind::{AutoLipSync, MenuLanguage, OnScreenVolume, ScreenSaver};
        let lip_sync = BTreeSet::from([SetupQuery::AutoLipSync, SetupQuery::AutoLipSyncX3600h]);
        let on_screen = BTreeSet::from([SetupQuery::OnScreenDisplay]);
        let language = BTreeSet::from([SetupQuery::MenuLanguage]);
        let mut model = with_main_zone_on();
        let mut due = |kinds: &[SetupValueKind], now: f64| {
            model.tick(now, false);
            model.due_setup_queries(&kinds.iter().copied().collect(), now)
        };
        assert!(due(&[AutoLipSync], 29.9).is_empty(), "read on going online");
        assert_eq!(due(&[AutoLipSync], 30.0), lip_sync);
        assert!(due(&[AutoLipSync], 31.0).is_empty());
        // Another tab: what it shows was last read on going online.
        assert_eq!(due(&[ScreenSaver, OnScreenVolume], 32.0), on_screen);
        assert!(due(&[AutoLipSync, ScreenSaver], 33.0).is_empty());
        assert_eq!(due(&[MenuLanguage], 5000.0), language);
    }

    #[test]
    fn setup_values_are_due_only_online_but_also_in_standby() {
        let drawn = BTreeSet::from([SetupValueKind::ScreenSaver]);
        let mut model = with_main_zone_on();
        for (power, now) in [(Some(false), 100.0), (None, 131.0), (Some(true), 162.0)] {
            model.state.main.power = power;
            assert_eq!(model.due_setup_queries(&drawn, now).len(), 1, "{power:?}");
        }

        let online = Snapshot {
            state: model.state.clone(),
            ..snapshot(ConnectionState::Online, 2)
        };
        let lost = Event::Connection(ConnectionState::Disconnected);
        model.apply(&lost, || unreachable!("the connection is in the event"));
        assert!(model.due_setup_queries(&drawn, 200.0).is_empty());
        model.resync(online);
        model.tick(201.0, false);
        assert!(
            model.due_setup_queries(&drawn, 201.0).is_empty(),
            "the core reads them on going online"
        );
        assert_eq!(model.due_setup_queries(&drawn, 231.0).len(), 1);
    }

    #[test]
    fn shown_setup_values_wake_the_window_for_their_next_read() {
        let drawn = BTreeSet::from([SetupValueKind::ScreenSaver]);
        let mut model = with_main_zone_on();
        assert!(model.due_setup_queries(&drawn, 1.0).is_empty());
        model.tick(2.0, false);
        assert_eq!(model.next_deadline(), Some(30.0));
        model.tick(3.0, false);
        assert_eq!(model.next_deadline(), None, "not drawn since");
    }

    /// The value changed in the receiver's own menu; only the read again tells the app.
    #[test]
    fn a_setup_value_read_again_is_no_history_entry_and_the_undo_sees_it() {
        let kind = SetupValueKind::PowerOnVolume;
        let report = |model: &mut DeviceModel, token: &str| {
            let value = SetupValue::Single(token.to_owned());
            let mut now = snapshot(ConnectionState::Online, 2);
            now.state = model.state.clone();
            now.state.setup_values.insert(kind, value.clone());
            model.apply(&Event::Changed(Changed::SetupValue(kind, value)), || now);
        };
        let mut model = with_main_zone_on();
        report(&mut model, "40");
        let change = Action::SetSetupValue {
            kind,
            value: "45".to_owned(),
        };
        let request = request_of(&mut model, &change, 1.0);
        report(&mut model, "45");
        model.on_result(request, Ok(()));
        let id = entries(&model)[0].id;
        let back = vec![Action::SetSetupValue {
            kind,
            value: "40".to_owned(),
        }];
        assert_eq!(plan(&model, id, true), UndoPlan::Send(back.clone()));

        report(&mut model, "50");
        assert_eq!(entries(&model).len(), 1);
        assert_eq!(model.notice(), None);
        let UndoPlan::Ask { lines, actions } = plan(&model, id, true) else {
            panic!("the value changed since");
        };
        assert_eq!(actions, back);
        assert!(lines[0].contains("50"), "{lines:?}");
    }

    fn setup_set(kind: SetupValueKind, value: &str) -> Action {
        let value = value.to_owned();
        Action::SetSetupValue { kind, value }
    }

    fn tell(model: &mut DeviceModel, kind: SetupValueKind, token: &str) {
        let value = SetupValue::Single(token.to_owned());
        model.state.setup_values.insert(kind, value);
    }

    /// A change of `kind` from `before` to `after`, as the receiver confirmed it.
    fn setup_change(
        model: &mut DeviceModel,
        kind: SetupValueKind,
        before: &str,
        after: &str,
    ) -> u64 {
        tell(model, kind, before);
        let request = request_of(model, &setup_set(kind, after), 1.0);
        tell(model, kind, after);
        model.on_result(request, Ok(()));
        entries(model)[0].id
    }

    /// The receiver's own menu changes a setup value without a line: an undo sent the value from
    /// before over a change nobody had seen.
    #[test]
    fn an_undo_of_a_setup_value_reads_it_first() {
        let kind = SetupValueKind::PowerOnVolume;
        let mut model = with_main_zone_on();
        let id = setup_change(&mut model, kind, "60", "45");
        let back = vec![setup_set(kind, "60")];
        let read = UndoPlan::Read(UndoRead::SetupValue(kind));
        assert_eq!(plan(&model, id, false), read);

        let number = model.start_setup_value_read(kind);
        assert!(!model.setup_value_read_ended(kind));
        model.answer_setup_value_read(number, true);
        assert_eq!(plan(&model, id, true), UndoPlan::Send(back.clone()));

        tell(&mut model, kind, "10");
        let UndoPlan::Ask { lines, actions } = plan(&model, id, true) else {
            panic!("changed at the receiver");
        };
        assert_eq!(actions, back);
        assert!(lines[0].contains("10"), "{lines:?}");

        tell(&mut model, kind, "60");
        assert_eq!(plan(&model, id, false), read, "back here, unread there");
        assert_eq!(plan(&model, id, true), UndoPlan::Send(Vec::new()));
    }

    /// The value shown here says nothing then, not even that the one from before is back.
    #[test]
    fn an_undo_of_an_unanswered_setup_value_is_asked_about_and_sent() {
        let kind = SetupValueKind::PowerOnVolume;
        for shown in ["45", "60"] {
            let mut model = with_main_zone_on();
            let id = setup_change(&mut model, kind, "60", "45");
            tell(&mut model, kind, shown);
            let number = model.start_setup_value_read(kind);
            model.answer_setup_value_read(number, false);
            let UndoPlan::Ask { lines, actions } = plan(&model, id, true) else {
                panic!("not known: {shown}");
            };
            assert!(lines[0].contains("unbekannt"), "{lines:?}");
            let decided = model.undo_decided(id);
            let outcome = model.start_undo(id, actions, decided, 5.0, CLOCK, false);
            let sent = outcome.and_then(|outcome| outcome.request());
            assert!(sent.is_some(), "{shown}");
            model.forget_setup_value_read(kind);
            assert!(model.take_paused_undos().is_empty());
        }
    }

    #[test]
    fn only_the_last_setup_value_read_counts() {
        let kind = SetupValueKind::PowerOnVolume;
        let mut model = with_main_zone_on();
        let first = model.start_setup_value_read(kind);
        let second = model.start_setup_value_read(kind);
        model.answer_setup_value_read(first, true);
        assert!(!model.setup_value_read_ended(kind));
        model.forget_setup_value_read(kind);
        model.answer_setup_value_read(second, false);
        assert!(!model.setup_value_read_ended(kind));
    }

    /// The receiver tells its start and stop by itself, and its query brings a burst of lines.
    #[test]
    fn an_undo_of_all_zone_stereo_needs_no_read() {
        let kind = SetupValueKind::AllZoneStereo;
        let mut model = with_main_zone_on();
        let id = setup_change(&mut model, kind, "ON", "OFF");
        let back = vec![setup_set(kind, "ON")];
        assert_eq!(plan(&model, id, false), UndoPlan::Send(back));
    }

    #[test]
    fn an_undo_the_receiver_would_not_take_now_says_why() {
        use SetupValueKind as Kind;
        let hdmi_control_off = |model: &mut DeviceModel| tell(model, Kind::HdmiControl, "OFF");
        let main_zone_off = |model: &mut DeviceModel| model.state.main.power = Some(false);
        let zone2_fixed = |model: &mut DeviceModel| tell(model, Kind::Zone2VolumeLevel, "40");
        type Change = fn(&mut DeviceModel);
        let cases: [(Kind, [&str; 2], Change, Text); 4] = [
            (
                Kind::Zone2VolumeLimit,
                ["070", "080"],
                zone2_fixed,
                Text::ReasonZone2VolumeFixed,
            ),
            (
                Kind::Zone2PowerOnVolume,
                ["LAS", "40"],
                zone2_fixed,
                Text::ReasonZone2VolumeFixed,
            ),
            (
                Kind::HdmiPowerOffControl,
                ["ALL", "VDO"],
                hdmi_control_off,
                Text::ReasonHdmiControlOff,
            ),
            (
                Kind::AllZoneStereo,
                ["ON", "OFF"],
                main_zone_off,
                Text::ReasonMainZoneOff,
            ),
        ];
        for (kind, [before, after], then, reason) in cases {
            let mut model = with_main_zone_on();
            tell(&mut model, Kind::HdmiControl, "ON");
            let entry = setup_change(&mut model, kind, before, after);
            let back = vec![setup_set(kind, before)];
            assert_eq!(plan(&model, entry, true), UndoPlan::Send(back.clone()));
            let decided = model.undo_decided(entry);

            then(&mut model);
            assert_eq!(plan(&model, entry, true), UndoPlan::Blocked(reason));
            let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
            let row = rows.last().expect("the change");
            assert_eq!(row.undo, Err(tr(Language::English, reason).to_owned()));
            let outcome = model.start_undo(entry, back, decided, 5.0, CLOCK, false);
            assert_eq!(outcome, Some(Outcome::Refused), "{kind:?}");
            assert_eq!(model.notice().map(Notice::text), Some(reason));
        }
    }

    /// A confirmed change of a sound detail and the undo planned for it before anything else changed.
    fn sound_detail_change(before: SoundDetail, after: SoundDetail) -> (DeviceModel, u64) {
        let mut model = with_main_zone_on();
        let change = (
            Action::SetSoundDetail(before),
            Action::SetSoundDetail(after),
        );
        let entry = per_source_change(&mut model, tv(), &change, 1.0);
        (model, entry)
    }

    #[test]
    fn an_undo_of_a_sound_detail_not_offered_now_says_why() {
        let reason = Text::ReasonNotOfferedNow;
        let changes = [
            (
                SoundDetail::DynamicCompression(DynamicCompression::Off),
                SoundDetail::DynamicCompression(DynamicCompression::Low),
            ),
            (SoundDetail::BassSync(0), SoundDetail::BassSync(3)),
        ];
        for (before, after) in changes {
            for offer in [Availability::NotAdjustable, Availability::NotAvailable] {
                let (mut model, entry) = sound_detail_change(before, after);
                let back = vec![Action::SetSoundDetail(before)];
                assert_eq!(plan(&model, entry, true), UndoPlan::Send(back.clone()));
                let decided = model.undo_decided(entry);

                let offers = &mut model.state.audio.sound_detail_availability;
                offers.insert(before.kind(), offer);
                let case = format!("{before:?} {offer:?}");
                assert_eq!(
                    plan(&model, entry, true),
                    UndoPlan::Blocked(reason),
                    "{case}"
                );
                let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
                let row = rows.last().expect("the change");
                assert_eq!(row.undo, Err(tr(Language::English, reason).to_owned()));
                let outcome = model.start_undo(entry, back.clone(), decided, 5.0, CLOCK, false);
                assert_eq!(outcome, Some(Outcome::Refused), "{case}");
                assert_eq!(model.notice().map(Notice::text), Some(reason));

                let offers = &mut model.state.audio.sound_detail_availability;
                offers.insert(before.kind(), Availability::Available);
                assert_eq!(plan(&model, entry, true), UndoPlan::Send(back), "{case}");
            }
        }
    }

    /// The receiver offers no graphic EQ with Dirac on; that it is Dirac says more.
    #[test]
    fn an_undo_of_the_graphic_eq_keeps_its_own_reason() {
        let (off, on) = (SoundDetail::GraphicEq(false), SoundDetail::GraphicEq(true));
        let (mut model, entry) = sound_detail_change(off, on);
        let audio = &mut model.state.audio;
        audio.dirac_active_slot = Some(Some(1));
        audio
            .sound_detail_availability
            .insert(SoundDetailKind::GraphicEq, Availability::NotAvailable);
        let blocked = UndoPlan::Blocked(Text::ReasonEqualizerDirac);
        assert_eq!(plan(&model, entry, true), blocked);
    }

    fn starting_all_zone_stereo(model: &mut DeviceModel) -> RequestId {
        tell(model, SetupValueKind::AllZoneStereo, "OFF");
        let start = setup_set(SetupValueKind::AllZoneStereo, "ON");
        request_of(model, &start, 2.0)
    }

    /// The start sets its own sound mode, so a mode chosen meanwhile would be judged by a menu and
    /// a mode that are no longer true.
    #[test]
    fn a_sound_mode_from_the_menu_waits_while_all_zone_stereo_starts() {
        let mut model = with_main_zone_on();
        model.state.audio.sound_mode_menu = Some(pcm_menu("MOV", "Multi Ch In"));
        let request = starting_all_zone_stereo(&mut model);
        let entry = movie_entry("Mono Movie");
        let during = model.submit(&entry, Origin::Click, 2.1, CLOCK, false);
        assert_eq!(during, Outcome::Dropped);
        assert!(model.sound_mode_menu_waits());

        model.on_result(request, Err(Error::Shutdown));
        let after = model.submit(&entry, Origin::Click, 5.0, CLOCK, false);
        assert!(after.request().is_some(), "{after:?}");
    }

    #[test]
    fn no_bluetooth_setting_is_sent_or_taken_back_while_the_transmitter_is_off() {
        use denon_core::BluetoothOutput::{BluetoothOnly, WithSpeakers};
        let reason = Text::ReasonBluetoothTransmitterOff;
        let transmitter = |on| Action::SetDeviceDetail(DeviceDetail::BluetoothTransmitter(on));
        for (before, after) in [
            (
                DeviceDetail::BluetoothOutput(WithSpeakers),
                DeviceDetail::BluetoothOutput(BluetoothOnly),
            ),
            (
                DeviceDetail::BluetoothHeadphones(true),
                DeviceDetail::BluetoothHeadphones(false),
            ),
        ] {
            let mut model = online_model();
            hold_per_source_value(&mut model, &transmitter(true));
            let change = (
                Action::SetDeviceDetail(before),
                Action::SetDeviceDetail(after),
            );
            let entry = per_source_change(&mut model, tv(), &change, 1.0);
            let undo = UndoPlan::Send(vec![change.0.clone()]);
            assert_eq!(plan(&model, entry, true), undo);

            hold_per_source_value(&mut model, &transmitter(false));
            let outcome = model.submit(&change.0, Origin::Click, 60.0, CLOCK, false);
            assert_eq!(outcome, Outcome::Refused, "{before:?}");
            assert_eq!(model.notice().map(Notice::text), Some(reason));
            assert_eq!(plan(&model, entry, true), UndoPlan::Blocked(reason));
        }
    }

    #[test]
    fn no_channel_level_is_sent_or_taken_back_while_dirac_is_on() {
        let reason = Text::ReasonDiracOn;
        let front = denon_core::KnownChannel::FrontLeft;
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let step = |up| Action::StepChannelLevel { channel: front, up };
        let mut model = online_model();
        model.state.audio.dirac_active_slot = Some(None);
        let shown = |model: &mut DeviceModel, decibels| {
            let channel = denon_core::Channel::Known(front);
            let levels = &mut model.state.audio.channel_volumes;
            levels.insert(channel, level(decibels));
        };
        shown(&mut model, 0.0);
        let request = send(&mut model, &step(true), 1.0);
        shown(&mut model, 0.5);
        model.on_result(request, Ok(()));
        let entry = entries(&model)[0].id;
        assert!(matches!(plan(&model, entry, true), UndoPlan::Send(_)));

        model.state.audio.dirac_active_slot = Some(Some(1));
        let outcome = model.submit(&step(true), Origin::Click, 60.0, CLOCK, false);
        assert_eq!(outcome, Outcome::Refused);
        assert_eq!(model.notice().map(Notice::text), Some(reason));
        assert_eq!(plan(&model, entry, true), UndoPlan::Blocked(reason));

        model.state.audio.dirac_active_slot = Some(None);
        let outcome = model.submit(&step(true), Origin::Click, 120.0, CLOCK, false);
        assert!(outcome.request().is_some(), "{outcome:?}");
    }

    /// The receiver does not take a sound mode then: it repeats `MSALL ZONE STEREO` (X3800H,
    /// 2026-12-20).
    #[test]
    fn no_sound_mode_is_sent_or_taken_back_while_all_zone_stereo_runs() {
        let reason = Text::ReasonAllZoneStereoRuns;
        let stereo = Action::SoundMode(KnownSoundMode::Stereo);
        let direct = Action::SoundMode(KnownSoundMode::Direct);
        let told: fn(&mut DeviceModel) = |model| tell(model, SetupValueKind::AllZoneStereo, "ON");
        let by_its_mode: fn(&mut DeviceModel) =
            |model| model.state.audio.sound_mode = Some(SoundMode::from_token("ALL ZONE STEREO"));
        for runs in [told, by_its_mode] {
            let mut model = with_main_zone_on();
            model.state.audio.sound_mode_menu = Some(pcm_menu("MOV", "Multi Ch In"));
            let change = (stereo.clone(), direct.clone());
            let entry = per_source_change(&mut model, tv(), &change, 1.0);
            assert!(matches!(plan(&model, entry, true), UndoPlan::Send(_)));
            runs(&mut model);
            for choice in [stereo.clone(), movie_entry("Mono Movie")] {
                let outcome = model.submit(&choice, Origin::Click, 60.0, CLOCK, false);
                assert_eq!(outcome, Outcome::Refused, "{choice:?}");
                assert_eq!(model.notice().map(Notice::text), Some(reason));
            }
            assert_eq!(plan(&model, entry, true), UndoPlan::Blocked(reason));
            let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
            let row = rows.last().expect("the change");
            assert_eq!(row.undo, Err(tr(Language::English, reason).to_owned()));
        }
    }

    #[test]
    fn an_undo_of_what_all_zone_stereo_moves_waits_while_it_starts() {
        let mut model = with_main_zone_on();
        let entry = zone2_source_change(&mut model);
        assert!(matches!(plan(&model, entry, true), UndoPlan::Send(_)));
        let request = starting_all_zone_stereo(&mut model);
        assert_waits(&model, entry, "the start is under way");
        model.on_result(request, Err(Error::Shutdown));
        assert!(matches!(plan(&model, entry, true), UndoPlan::Send(_)));
    }

    /// A source wakes the zone it is sent to, so one chosen before the power is settled undid the
    /// switching off.
    #[test]
    fn no_zone2_source_is_sent_while_zone_2_or_the_receiver_is_switched_off() {
        let choice = Action::Zone2Source("CD".to_owned());
        let zone2_off = Action::ZonePower {
            zone: Zone::Zone2,
            on: false,
        };
        for off in [zone2_off, Action::SystemPower { on: false }] {
            let mut model = with_main_zone_on();
            model.state.zone2.power = Some(true);
            model.state.system_power = Some(true);
            let request = request_of(&mut model, &off, 1.0);
            assert!(model.zone2_source_waits(), "{off:?}");
            let during = model.submit(&choice, Origin::Click, 1.1, CLOCK, false);
            assert_eq!(during.request(), None, "{off:?}");
            model.on_result(request, Err(Error::Shutdown));
            let after = model.submit(&choice, Origin::Click, 1.2, CLOCK, false);
            assert!(after.request().is_some(), "{off:?}");
        }
    }

    /// The stop switches zone 2 off, which the zone's power does not tell yet: the source would
    /// switch it on again. The receiver reported `Z2OFF` before `MNZST OFF` and after it (X3800H,
    /// 2026-12-20).
    #[test]
    fn no_zone2_source_is_sent_while_all_zone_stereo_starts_or_stops() {
        let kind = SetupValueKind::AllZoneStereo;
        let choice = Action::Zone2Source("CD".to_owned());
        for (before, after) in [("OFF", "ON"), ("ON", "OFF")] {
            for zone2_stays_on in [true, false] {
                let mut model = with_main_zone_on();
                model.state.zone2.power = Some(true);
                tell(&mut model, kind, before);
                let request = request_of(&mut model, &setup_set(kind, after), 1.0);
                let during = model.submit(&choice, Origin::Click, 1.1, CLOCK, false);
                assert_eq!(during.request(), None, "{after}");

                let mut now = snapshot(ConnectionState::Online, 2);
                now.state = model.state.clone();
                let told = SetupValue::Single(after.to_owned());
                now.state.setup_values.insert(kind, told);
                now.state.zone2.power = Some(zone2_stays_on);
                model.on_result(request, Ok(()));
                let unreported = model.submit(&choice, Origin::Click, 1.2, CLOCK, false);
                assert_eq!(unreported.request(), None, "{after}");
                model.resync(now);
                let settled = model.submit(&choice, Origin::Click, 1.3, CLOCK, false);
                assert_eq!(settled.request().is_some(), zone2_stays_on, "{after}");
            }
        }
    }

    /// What zone 2's volume is once its level is fixed was not measured, so the one known before
    /// is nothing to go back to.
    #[test]
    fn a_zone2_volume_set_while_its_level_changes_offers_no_way_back() {
        let kind = SetupValueKind::Zone2VolumeLevel;
        let mut model = with_main_zone_on();
        model.state.zone2.power = Some(true);
        let set = |decibels| Action::SetVolume {
            zone: Zone::Zone2,
            decibels,
        };
        let old = zone2_change(&mut model, set(-40.0), set(-35.0), 1.0);
        tell(&mut model, kind, "40");
        let request = request_of(&mut model, &setup_set(kind, "VAR"), 5.0);
        assert_waits(&model, old, "the level is on its way");
        let during = request_of(&mut model, &set(-30.0), 5.1);
        tell(&mut model, kind, "VAR");
        model.on_result(request, Ok(()));
        model.on_result(during, Ok(()));
        let volume = entries(&model)[0].changes[0].clone();
        assert_eq!(volume.action, set(-30.0));
        assert_eq!((volume.before, volume.restore), (None, Restore::Unknown));
    }

    /// The core sends it only after the start, so its answer comes as late.
    #[test]
    fn what_waits_for_all_zone_stereo_is_not_given_up_on_early() {
        let mut model = with_main_zone_on();
        model.state.zone2.power = Some(true);
        starting_all_zone_stereo(&mut model);
        let zone2_off = Action::ZonePower {
            zone: Zone::Zone2,
            on: false,
        };
        request_of(&mut model, &zone2_off, 2.0);
        model.tick(2.0 + PENDING_TIMEOUT_SECONDS + 0.1, false);
        let power = ControlId::ZonePower(Zone::Zone2);
        assert!(model.pending().is_pending(power));
    }

    /// For each value the receiver keeps per source, a change from one value to another.
    fn changes_kept_per_source() -> [(Action, Action); 8] {
        use denon_core::SoundDetail;
        let upscaler = |on| Action::SetDeviceDetail(DeviceDetail::Upscaler(on));
        let bass_sync = |value| Action::SetSoundDetail(SoundDetail::BassSync(value));
        let subwoofer = |decibels| Action::SubwooferLevel { index: 1, decibels };
        let setup = |kind, value: &str| Action::SetSetupValue {
            kind,
            value: value.to_owned(),
        };
        let lip_sync = |value| setup(SetupValueKind::AutoLipSync, value);
        let video_select = |value| setup(SetupValueKind::VideoSelect, value);
        [
            (
                Action::SoundMode(KnownSoundMode::Stereo),
                Action::SoundMode(KnownSoundMode::Direct),
            ),
            (movie_entry("Multi Ch In"), movie_entry("Mono Movie")),
            (Action::Dirac(Some(2)), Action::Dirac(Some(1))),
            (subwoofer(0.0), subwoofer(1.5)),
            (bass_sync(0), bass_sync(3)),
            (upscaler(false), upscaler(true)),
            (lip_sync("OFF"), lip_sync("ON")),
            (video_select("OFF"), video_select("MPLAY")),
        ]
    }

    /// Makes the receiver hold the value `action` sets on the source playing now.
    fn hold_per_source_value(model: &mut DeviceModel, action: &Action) {
        let audio = &mut model.state.audio;
        match action {
            Action::SoundMode(mode) => audio.sound_mode = Some(SoundMode::Known(*mode)),
            Action::SoundModeEntry { name, .. } => {
                let mode = menu_sound_mode(name).expect("a known entry").mode;
                audio.sound_mode = Some(SoundMode::Known(mode));
                audio.sound_mode_menu = Some(pcm_menu("MOV", name));
            }
            Action::Dirac(slot) => audio.dirac_active_slot = Some(*slot),
            Action::SubwooferLevel { index, decibels } => {
                let level = denon_core::ChannelLevel::from_decibels(*decibels).expect("a level");
                audio.subwoofer_levels.insert(*index, level);
            }
            Action::SetSoundDetail(detail) => {
                audio.sound_details.insert(detail.kind(), *detail);
            }
            Action::SetDeviceDetail(detail) => {
                model.state.device.details.insert(detail.kind(), *detail);
            }
            Action::SetSetupValue { kind, value } => {
                let value = SetupValue::Single(value.clone());
                model.state.setup_values.insert(*kind, value);
                let offer = SetupValue::Single("ON".to_owned());
                let offered = (SetupValueKind::VideoSelectOffer, offer);
                model.state.setup_values.extend([offered]);
                let receiver = model.capabilities.as_mut().expect("capabilities");
                receiver.model = "AVC-X3800H".to_owned();
            }
            other => panic!("not kept per source: {other:?}"),
        }
    }

    fn per_source_change(
        model: &mut DeviceModel,
        source: Option<Source>,
        (before, after): &(Action, Action),
        now: f64,
    ) -> u64 {
        model.state.main.source = source;
        hold_per_source_value(model, before);
        let request = request_of(model, after, now);
        hold_per_source_value(model, after);
        model.on_result(request, Ok(()));
        entries(model)[0].id
    }

    /// Undone on another source that already had the value, the change went to that source.
    #[test]
    fn undo_of_a_value_kept_per_source_stays_on_its_source() {
        for change in changes_kept_per_source() {
            let case = format!("{:?}", change.1);
            let mut model = online_model();
            let entry = per_source_change(&mut model, tv(), &change, 1.0);
            let undo = vec![change.0.clone()];
            assert_eq!(
                plan(&model, entry, true),
                UndoPlan::Send(undo.clone()),
                "{case}"
            );
            let decided = model.undo_decided(entry);
            for other in [blu_ray(), None, Some(Source::from_token("XYZ"))] {
                model.state.main.source = other;
                assert_undo_blocked(&model, entry, &case);
            }
            // Switched while the question about the undo was open.
            model.state.main.source = blu_ray();
            let held = model.start_undo(entry, undo, decided, 5.0, CLOCK, false);
            assert_eq!(held, None, "{case}");
            assert_eq!(model.take_paused_undos(), [entry], "{case}");
        }
    }

    #[test]
    fn changes_kept_per_source_do_not_join_across_sources() {
        for change in changes_kept_per_source() {
            let mut model = online_model();
            let first = per_source_change(&mut model, tv(), &change, 1.0);
            let same = per_source_change(&mut model, tv(), &change, 1.2);
            let other = per_source_change(&mut model, blu_ray(), &change, 1.4);
            assert_eq!(first, same, "{change:?}");
            assert_ne!(first, other, "{change:?}");
        }
    }

    /// The control: on the source the change was made on, the slot goes back.
    #[test]
    fn undo_of_a_dirac_slot_on_the_same_source_sends_the_slot_before() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        assert_eq!(
            plan(&model, entry, true),
            UndoPlan::Send(vec![Action::Dirac(Some(2))])
        );
    }

    /// The slot shown may come from the receiver's list for the source before the receiver
    /// reports it; the core then still sends a set of that slot. The undo counted as done without
    /// going out and left the slot to the receiver.
    #[test]
    fn a_dirac_undo_already_back_still_goes_to_the_core() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), Some(1), None, 1.0);
        report_dirac_slot(&mut model, Some(1));
        let undo = vec![Action::Dirac(Some(1))];
        assert_eq!(plan(&model, entry, true), UndoPlan::Send(undo.clone()));
        let decided = model.undo_decided(entry);
        let sent = model.start_undo(entry, undo, decided, 5.0, CLOCK, false);
        assert!(matches!(sent, Some(Outcome::Send(..))), "{sent:?}");
    }

    /// A source switch after the undo was decided and before it goes out holds it.
    #[test]
    fn dirac_undo_held_by_a_source_switch_after_the_decision() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        let decided = model.undo_decided(entry);
        model.state.main.source = blu_ray();
        let outcome = model.start_undo(
            entry,
            vec![Action::Dirac(Some(2))],
            decided,
            5.0,
            CLOCK,
            false,
        );
        assert_eq!(outcome, None, "held, not sent");
        assert_eq!(model.take_paused_undos(), vec![entry]);
    }

    /// One entry holds one source's slot: a change on another source starts its own entry.
    #[test]
    fn dirac_changes_on_two_sources_stay_two_entries() {
        let mut model = online_model();
        dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        dirac_change_on(&mut model, blu_ray(), Some(1), Some(2), 1.5);
        assert_eq!(entries(&model).len(), 2);
    }

    /// An answer of an earlier speaker setup read is no answer to the read started since.
    #[test]
    fn an_older_speaker_setup_answer_is_dropped() {
        let mut model = online_model();
        let older = model.start_speaker_setup_read();
        model.start_speaker_setup_read();
        model.answer_speaker_setup_read(older, speaker_read());
        assert_eq!(
            model.speaker_setup_details,
            Some(SpeakerSetupDetails::Reading)
        );
    }

    /// `SetZone2Setting` names both zone 2 channel levels with one kind, so their value is never
    /// reported under it. The dashboard sends `Zone2ChannelLevel` instead; a channel level sent
    /// as a setting is refused, and a change filed under that kind is asked about, not guessed.
    #[test]
    fn a_zone2_channel_level_set_as_a_setting_asks_with_its_value_unknown() {
        let mut model = online_model();
        model.state.zone2_settings.front_left = Some(0);
        let level = |decibels| {
            Action::SetZone2Setting(Zone2Setting::ChannelLevel {
                channel: Zone2Channel::FrontLeft,
                decibels,
            })
        };
        let outcome = model.submit(&level(3), Origin::Click, 1.0, CLOCK, false);
        assert_eq!(outcome, Outcome::Refused);
        assert!(entries(&model).is_empty());

        let change = Change {
            key: group_key(&level(3)),
            action: level(3),
            request: Some(0),
            restore: restore_for(&model, &level(3)),
            before: reported(&model, &group_key(&level(3))),
            after: sent_value(&level(3)),
            distance_unit: None,
            speaker_preset: None,
            dirac_slot: None,
            source: None,
        };
        assert_eq!(change.restore, Restore::Set(vec![level(0)]));
        let id = model
            .history
            .file(1.0, CLOCK.to_owned(), EntryKind::Change, change, None);
        model.state.zone2_settings.front_left = Some(3);
        let asked = plan(&model, id, true);
        let UndoPlan::Ask { lines, actions } = asked else {
            panic!("expected a question, got {asked:?}");
        };
        assert!(
            lines[0].ends_with(": jetzt unbekannt, nach der Änderung unbekannt"),
            "{lines:?}"
        );
        assert_eq!(actions, vec![level(0)]);
    }

    /// The value changed while the undo's question was open: nothing goes out, the undo waits
    /// for a new decision.
    #[test]
    fn a_value_changed_after_the_decision_holds_the_undo() {
        let mut model = online_model();
        let id = muted_entry(&mut model);
        let decided = model.undo_decided(id);
        model.state.main.muted = Some(false);
        let outcome = model.start_undo(id, vec![unmute()], decided, 5.0, CLOCK, false);
        assert_eq!(outcome, None);
        assert_eq!(model.take_paused_undos(), vec![id]);
        assert_eq!(model.take_paused_undos(), Vec::<u64>::new());
        assert!(!model.history().entry(id).unwrap().undone);
        let decided_again = model.undo_decided(id);
        let outcome = model.start_undo(id, vec![unmute()], decided_again, 6.0, CLOCK, false);
        assert!(outcome.is_some(), "decided on the value now: it goes on");
    }

    fn aux2_connector(connector: denon_core::Connector) -> Action {
        Action::SetSourceValue {
            source: denon_core::KnownSource::Aux2,
            value: InputValue::Connector(denon_core::ConnectorKind::Hdmi, connector),
        }
    }

    fn aux2_mode(mode: denon_core::SourceInputMode) -> Action {
        Action::SetSourceValue {
            source: denon_core::KnownSource::Aux2,
            value: InputValue::InputMode(mode),
        }
    }

    /// The receiver reports AUX2's HDMI connector and input mode.
    fn report_aux2(
        model: &mut DeviceModel,
        connector: denon_core::Connector,
        mode: denon_core::SourceInputMode,
    ) {
        let info = model.state.sources.entry("AUX2".to_owned()).or_default();
        info.connectors
            .insert(denon_core::ConnectorKind::Hdmi, connector);
        info.input_mode = Some(mode);
    }

    /// The mode the receiver gives a source whose HDMI connector it lost (probe 2026-12-11).
    fn analog_mode() -> denon_core::SourceInputMode {
        denon_core::SourceInputMode::Other("ANA".to_owned())
    }

    /// Applies AUX2's HDMI connector off and its input mode HDMI from connector 6 and the
    /// automatic mode, the receiver moving the mode to analog after the connector; returns the
    /// apply's entry.
    fn connector_and_mode_apply(model: &mut DeviceModel) -> u64 {
        use denon_core::{Connector, SourceInputMode};
        report_aux2(model, Connector::Hdmi(6), SourceInputMode::Auto);
        answer_source_setup_read(model);
        let batch = 41;
        let request = model
            .submit(
                &aux2_connector(Connector::Off),
                Origin::Batch(batch),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        report_aux2(model, Connector::Off, analog_mode());
        model.on_result(request, Ok(()));
        let request = model
            .submit(
                &aux2_mode(SourceInputMode::Hdmi),
                Origin::Batch(batch),
                1.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the mode goes out");
        model.close_history_batch(batch);
        report_aux2(model, Connector::Off, SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        entries(model)[0].id
    }

    /// Takes back the entry `entry` of `connector_and_mode_apply`; restoring the connector gives
    /// the source its automatic mode again (probe 2026-12-11). Returns the undo's actions.
    fn undo_connector_and_mode_apply(model: &mut DeviceModel, entry: u64) -> Vec<Action> {
        use denon_core::{Connector, SourceInputMode};
        answer_source_setup_read(model);
        let UndoPlan::Send(actions) = plan(model, entry, true) else {
            panic!("nothing changed since the apply");
        };
        let decided = model.undo_decided(entry);
        let request = model
            .start_undo(entry, actions.clone(), decided, 5.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the connector goes back");
        report_aux2(model, Connector::Hdmi(6), SourceInputMode::Auto);
        model.on_result(request, Ok(()));
        let _ = model.next_undo(6.0, CLOCK, false);
        actions
    }

    /// Setting a connector of a source makes the receiver move that source's input mode by
    /// itself (probe 2026-12-11). The undo of an apply of both stopped at the mode as changed
    /// since, although only its own connector had moved it.
    #[test]
    fn the_undo_of_a_connector_and_mode_apply_runs_through_without_a_question() {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        let id = connector_and_mode_apply(&mut model);
        let actions = undo_connector_and_mode_apply(&mut model, id);
        assert_eq!(model.take_paused_undos(), Vec::<u64>::new(), "no question");
        assert_eq!(
            actions,
            [
                aux2_connector(Connector::Hdmi(6)),
                aux2_mode(SourceInputMode::Auto)
            ],
            "the mode goes back to its value before the apply, not the one the connector gave"
        );
        assert!(!model.undo_under_way());
        assert!(model.history().entry(id).expect("kept").undone);
    }

    /// The undo above sends no mode, as restoring the connector already gave it back. Its entry
    /// listed only the connector, so undoing that undo set the connector alone and the receiver
    /// chose the mode itself (analog) instead of the HDMI mode the user had applied.
    #[test]
    fn the_undo_of_the_undo_of_a_connector_and_mode_apply_puts_the_chosen_mode_back() {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        let id = connector_and_mode_apply(&mut model);
        undo_connector_and_mode_apply(&mut model, id);
        let undo = entries(&model)[0];
        assert_eq!(undo.kind, EntryKind::Undo { of: id });
        let mode = undo
            .changes
            .iter()
            .find(|change| change.action == aux2_mode(SourceInputMode::Auto))
            .expect("the undo lists the mode it gave back");
        assert_eq!(
            (&mode.before, &mode.after),
            (
                &Some(Reported::SourceValue(InputValue::InputMode(
                    SourceInputMode::Hdmi
                ))),
                &Some(Reported::SourceValue(InputValue::InputMode(
                    SourceInputMode::Auto
                )))
            )
        );
        let undo = undo.id;

        let UndoPlan::Send(actions) = plan(&model, undo, true) else {
            panic!("nothing changed since the undo");
        };
        assert_eq!(
            actions,
            [
                aux2_connector(Connector::Off),
                aux2_mode(SourceInputMode::Hdmi)
            ]
        );
        let decided = model.undo_decided(undo);
        let request = model
            .start_undo(undo, actions, decided, 7.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the connector goes off again");
        report_aux2(&mut model, Connector::Off, analog_mode());
        model.on_result(request, Ok(()));
        let (request, _) = model
            .next_undo(8.0, CLOCK, false)
            .expect("the mode HDMI goes out: the receiver chose analog");
        assert_eq!(model.take_paused_undos(), Vec::<u64>::new(), "no question");
        report_aux2(&mut model, Connector::Off, SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        assert!(!model.undo_under_way());
    }

    /// After the apply's own connector the receiver may already hold the mode the user chose;
    /// that mode was neither sent nor listed, so the apply's undo set the connector alone and
    /// the mode the user had before (HDMI) was lost.
    #[test]
    fn the_apply_lists_an_input_mode_the_receiver_took_on_by_itself() {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        report_aux2(&mut model, Connector::Hdmi(6), SourceInputMode::Hdmi);
        // The Inputs window applies what its read brought.
        answer_source_setup_read(&mut model);
        let batch = 42;
        let request = model
            .submit(
                &aux2_connector(Connector::Off),
                Origin::Batch(batch),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        report_aux2(&mut model, Connector::Off, analog_mode());
        model.on_result(request, Ok(()));
        let outcome = model.submit(
            &aux2_mode(analog_mode()),
            Origin::Batch(batch),
            1.0,
            CLOCK,
            false,
        );
        assert_eq!(
            outcome.request(),
            None,
            "the receiver has the mode already: a set of it may get no answer"
        );
        model.close_history_batch(batch);
        let id = entries(&model)[0].id;

        assert_eq!(
            plan(&model, id, true),
            UndoPlan::Send(vec![
                aux2_connector(Connector::Hdmi(6)),
                aux2_mode(SourceInputMode::Hdmi)
            ])
        );
    }

    fn aux2_analog(connector: denon_core::Connector) -> Action {
        Action::SetSourceValue {
            source: denon_core::KnownSource::Aux2,
            value: InputValue::Connector(denon_core::ConnectorKind::Analog, connector),
        }
    }

    /// The receiver reports AUX2's analog connector and input mode.
    fn report_aux2_analog(
        model: &mut DeviceModel,
        connector: denon_core::Connector,
        mode: denon_core::SourceInputMode,
    ) {
        let info = model.state.sources.entry("AUX2".to_owned()).or_default();
        info.connectors
            .insert(denon_core::ConnectorKind::Analog, connector);
        info.input_mode = Some(mode);
    }

    /// The receiver reports a source's input mode in an event of its own, as it does after a
    /// connector's echo (probe 2026-12-13).
    fn receiver_reports_mode(
        model: &mut DeviceModel,
        source: denon_core::KnownSource,
        mode: denon_core::SourceInputMode,
    ) {
        let mut state = model.state.clone();
        state
            .sources
            .entry(source.token().to_owned())
            .or_default()
            .input_mode = Some(mode);
        model.resync(Snapshot {
            connection: ConnectionState::Online,
            state,
            capabilities: model.capabilities.clone(),
            speaker_map_expected: false,
            details_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        });
    }

    /// Applies AUX2's analog connector 4 alone, from the read connector `Off` and input mode
    /// `mode`; the batch is closed once the connector's echo arrived. Returns the entry.
    fn analog_connector_apply(model: &mut DeviceModel, mode: denon_core::SourceInputMode) -> u64 {
        use denon_core::Connector;
        report_aux2_analog(model, Connector::Off, mode.clone());
        answer_source_setup_read(model);
        let batch = 43;
        let request = model
            .submit(
                &aux2_analog(Connector::Analog(4)),
                Origin::Batch(batch),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        report_aux2_analog(model, Connector::Analog(4), mode);
        model.on_result(request, Ok(()));
        model.close_history_batch(batch);
        let _ = model.tick(0.1, false);
        entries(model)[0].id
    }

    /// Putting a connector back on a source makes the receiver reset a mode set by hand to
    /// automatic, after the connector's echo (probe 2026-12-13). The apply of the connector alone
    /// listed only the connector, so its undo left the source on automatic.
    #[test]
    fn a_connector_only_apply_lists_the_mode_the_receiver_reset_and_its_undo_restores_both() {
        use denon_core::{Connector, KnownSource, SourceInputMode};
        let mut model = online_model();
        let id = analog_connector_apply(&mut model, SourceInputMode::Hdmi);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);

        let entry = model.history().entry(id).expect("listed");
        let mode = entry
            .changes
            .iter()
            .find(|change| change.key == group_key(&aux2_mode(SourceInputMode::Auto)))
            .expect("the apply lists the mode the receiver reset");
        assert_eq!(
            (&mode.before, &mode.after),
            (
                &Some(Reported::SourceValue(InputValue::InputMode(
                    SourceInputMode::Hdmi
                ))),
                &Some(Reported::SourceValue(InputValue::InputMode(
                    SourceInputMode::Auto
                )))
            )
        );
        let UndoPlan::Send(actions) = plan(&model, id, true) else {
            panic!("nothing changed since the apply");
        };
        assert_eq!(
            actions,
            [
                aux2_analog(Connector::Off),
                aux2_mode(SourceInputMode::Hdmi)
            ],
            "the connector goes back first, then the mode set by hand"
        );
        let decided = model.undo_decided(id);
        let request = model
            .start_undo(id, actions, decided, 5.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the connector goes off again");
        report_aux2_analog(&mut model, Connector::Off, SourceInputMode::Auto);
        model.on_result(request, Ok(()));
        let (request, _) = model
            .next_undo(6.0, CLOCK, false)
            .expect("the mode set by hand goes out");
        assert_eq!(model.take_paused_undos(), Vec::<u64>::new(), "no question");
        report_aux2_analog(&mut model, Connector::Off, SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        assert!(!model.undo_under_way());
        assert!(model.history().entry(id).expect("kept").undone);
    }

    /// Applies AUX2's analog connector `Off` alone, from the read connector 4 and input mode
    /// `mode` that the receiver keeps when a connector goes (probe 2026-12-13); the batch is
    /// closed once the echo arrived. Returns the entry.
    fn analog_connector_removal(model: &mut DeviceModel, mode: denon_core::SourceInputMode) -> u64 {
        use denon_core::Connector;
        report_aux2_analog(model, Connector::Analog(4), mode.clone());
        answer_source_setup_read(model);
        let batch = 44;
        let request = model
            .submit(
                &aux2_analog(Connector::Off),
                Origin::Batch(batch),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        report_aux2_analog(model, Connector::Off, mode);
        model.on_result(request, Ok(()));
        model.close_history_batch(batch);
        let _ = model.tick(0.1, false);
        let _ = model.tick(5.0, false);
        entries(model)[0].id
    }

    /// Removing a connector keeps a mode set by hand, but putting the connector back resets it to
    /// automatic (probe 2026-12-13). The removal listed no mode, so its undo restored the
    /// connector and left the source on automatic.
    #[test]
    fn undo_of_a_connector_removal_puts_the_mode_set_by_hand_back() {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        let id = analog_connector_removal(&mut model, SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);

        let UndoPlan::Send(actions) = plan(&model, id, true) else {
            panic!("nothing changed since the removal");
        };
        assert_eq!(
            actions,
            [
                aux2_analog(Connector::Analog(4)),
                aux2_mode(SourceInputMode::Hdmi)
            ],
            "the connector goes back first, then the mode it had before"
        );
        let decided = model.undo_decided(id);
        let request = model
            .start_undo(id, actions, decided, 6.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the connector goes back");
        report_aux2_analog(&mut model, Connector::Analog(4), SourceInputMode::Auto);
        model.on_result(request, Ok(()));
        let (request, command) = model
            .next_undo(7.0, CLOCK, false)
            .expect("the mode set by hand goes out");
        assert!(format!("{command:?}").contains("Hdmi"), "{command:?}");
        assert_eq!(model.take_paused_undos(), Vec::<u64>::new(), "no question");
        report_aux2_analog(&mut model, Connector::Analog(4), SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        assert!(!model.undo_under_way());
        assert!(model.history().entry(id).expect("kept").undone);
    }

    /// The undo of an analog connector's removal, with the connector just confirmed and the mode
    /// set by hand still reported.
    fn undo_with_the_connector_confirmed() -> (DeviceModel, u64) {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        let id = analog_connector_removal(&mut model, SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);
        let UndoPlan::Send(actions) = plan(&model, id, true) else {
            panic!("nothing changed since the removal");
        };
        let decided = model.undo_decided(id);
        let request = model
            .start_undo(id, actions, decided, 6.0, CLOCK, false)
            .and_then(|outcome| outcome.request())
            .expect("the connector goes back");
        report_aux2_analog(&mut model, Connector::Analog(4), SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        (model, id)
    }

    /// The receiver resets the mode to automatic only after the connector's echo (17-147 ms,
    /// probes 2026-12-13 and 2026-12-15). Until then the old mode looked as if it still held, the
    /// undo skipped it and the source stayed on automatic.
    #[test]
    fn undo_of_a_connector_removal_waits_for_the_late_mode_reset() {
        use denon_core::{KnownSource, SourceInputMode};
        let (mut model, id) = undo_with_the_connector_confirmed();

        assert!(model.next_undo(6.1, CLOCK, false).is_none());
        assert!(model.undo_under_way(), "the mode is still to come");
        assert!(
            model.next_deadline().is_some_and(|due| due <= 7.2),
            "a frame comes even when the receiver reports nothing"
        );
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);

        let (request, command) = model
            .next_undo(6.2, CLOCK, false)
            .expect("the mode set by hand goes out");
        assert!(format!("{command:?}").contains("Hdmi"), "{command:?}");
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Hdmi);
        model.on_result(request, Ok(()));
        assert!(model.next_undo(6.3, CLOCK, false).is_none());
        assert!(!model.undo_under_way());
        assert!(model.history().entry(id).expect("kept").undone);
    }

    /// A receiver that leaves the mode alone does not hold the undo up for good.
    #[test]
    fn undo_of_a_connector_removal_ends_without_a_mode_reset() {
        let (mut model, id) = undo_with_the_connector_confirmed();
        assert!(model.next_undo(6.1, CLOCK, false).is_none());
        assert!(model.next_undo(7.2, CLOCK, false).is_none(), "already held");
        assert!(!model.undo_under_way());
        assert!(model.history().entry(id).expect("kept").undone);
    }

    /// The mode kept for the undo did not move, yet the row counted it as a second change and
    /// listed it as "HDMI → HDMI".
    #[test]
    fn a_connector_removal_row_does_not_list_the_mode_it_kept() {
        let mut model = online_model();
        analog_connector_removal(&mut model, denon_core::SourceInputMode::Hdmi);
        let row = first_row(&model, Language::English);
        assert!(row.details.is_empty(), "{:?}", row.details);
        assert_eq!(row.label, "Analogue (AUX2)");
        assert_eq!(row.values, "Analogue 4 → None");
        assert!(row.undo.is_ok(), "{row:?}");
    }

    /// A removal after which the receiver moved the mode lists that move once, as before.
    #[test]
    fn a_connector_removal_that_moved_the_mode_lists_the_mode_once() {
        use denon_core::{Connector, KnownSource, SourceInputMode};
        let mut model = online_model();
        report_aux2_analog(&mut model, Connector::Analog(4), SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);
        let request = model
            .submit(
                &aux2_analog(Connector::Off),
                Origin::Batch(45),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        model.on_result(request, Ok(()));
        model.close_history_batch(45);
        report_aux2_analog(&mut model, Connector::Off, SourceInputMode::Auto);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);
        let _ = model.tick(0.1, false);
        let _ = model.tick(5.0, false);
        let id = entries(&model)[0].id;
        let modes = model
            .history()
            .entry(id)
            .expect("listed")
            .changes
            .iter()
            .filter(|change| change.key == group_key(&aux2_mode(SourceInputMode::Auto)))
            .count();
        assert_eq!(modes, 1);
    }

    /// Only a move that follows the own connector write of the same source is the apply's: a
    /// mode change of another source, and one after the receiver's follow-up, are someone
    /// else's.
    #[test]
    fn an_outside_mode_change_is_not_listed_with_a_connector_apply() {
        use denon_core::{KnownSource, SourceInputMode};
        let mut model = online_model();
        model
            .state
            .sources
            .entry("AUX1".to_owned())
            .or_default()
            .input_mode = Some(SourceInputMode::Auto);
        let id = analog_connector_apply(&mut model, SourceInputMode::Hdmi);
        receiver_reports_mode(&mut model, KnownSource::Aux1, SourceInputMode::Hdmi);
        let _ = model.tick(5.0, false);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);

        let keys: Vec<GroupKey> = model
            .history()
            .entry(id)
            .expect("listed")
            .changes
            .iter()
            .map(|change| change.key)
            .collect();
        assert_eq!(
            keys,
            [group_key(&aux2_analog(denon_core::Connector::Off))],
            "only the connector"
        );
    }

    type EndOfWait = Box<dyn FnOnce(&mut DeviceModel)>;

    fn change_keys(model: &DeviceModel, id: u64) -> Vec<GroupKey> {
        let entry = model.history().entry(id).expect("listed");
        entry.changes.iter().map(|change| change.key).collect()
    }

    /// A connector-only apply, then an event that moves AUX2's mode to automatic after `end` ran:
    /// the receiver kept the mode at first, so the move is not the apply's if `end` ended the wait.
    fn mode_moved_after(end: impl FnOnce(&mut DeviceModel)) -> Vec<GroupKey> {
        use denon_core::{KnownSource, SourceInputMode};
        let mut model = online_model();
        let id = analog_connector_apply(&mut model, SourceInputMode::Hdmi);
        end(&mut model);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);
        change_keys(&model, id)
    }

    /// Every way the wait for a mode the receiver moves ends before the move arrives. The first
    /// four guard behaviour that was right already; the last (the event comes before the result
    /// of the own write) is the case that attributed the own write to the earlier entry.
    #[test]
    fn a_wait_for_a_moved_mode_ends_with_each_path_that_ends_it() {
        use denon_core::{Connector, SourceInputMode};
        let connector_only = [group_key(&aux2_analog(Connector::Off))];
        let own_mode_write = |model: &mut DeviceModel, answered: bool| {
            let request = model
                .submit(
                    &aux2_mode(SourceInputMode::Auto),
                    Origin::Batch(44),
                    0.2,
                    CLOCK,
                    false,
                )
                .request()
                .expect("the mode goes out");
            if answered {
                model.on_result(request, Ok(()));
            }
        };
        let cases: [(&str, EndOfWait); 5] = [
            (
                "the wait ran out",
                Box::new(|model| {
                    let _ = model.tick(5.0, false);
                }),
            ),
            (
                "the connection was lost",
                Box::new(|model| {
                    model.apply(
                        &Event::Connection(ConnectionState::Disconnected),
                        no_snapshot,
                    );
                    model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
                }),
            ),
            (
                "an own connector write of the source followed",
                Box::new(|model| {
                    let _ = model.submit(
                        &aux2_analog(Connector::Off),
                        Origin::Batch(44),
                        0.2,
                        CLOCK,
                        false,
                    );
                }),
            ),
            (
                "an own write of the mode was filed",
                Box::new(move |model| own_mode_write(model, true)),
            ),
            (
                "an own write of the mode was sent and not yet answered",
                Box::new(move |model| own_mode_write(model, false)),
            ),
        ];
        for (name, end) in cases {
            assert_eq!(mode_moved_after(end), connector_only, "{name}");
        }
    }

    /// The receiver's move can arrive before the connector's result; it is listed from the
    /// moment the apply is over, without a further event.
    #[test]
    fn a_mode_moved_before_the_connector_result_is_listed_once_the_apply_is_over() {
        use denon_core::{Connector, KnownSource, SourceInputMode};
        let mut model = online_model();
        report_aux2_analog(&mut model, Connector::Off, SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);
        let request = model
            .submit(
                &aux2_analog(Connector::Analog(4)),
                Origin::Batch(43),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        report_aux2_analog(&mut model, Connector::Analog(4), SourceInputMode::Hdmi);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);
        model.on_result(request, Ok(()));
        model.close_history_batch(43);
        let _ = model.tick(0.1, false);

        let id = entries(&model)[0].id;
        assert_eq!(
            change_keys(&model, id),
            [
                group_key(&aux2_analog(Connector::Analog(4))),
                group_key(&aux2_mode(SourceInputMode::Auto))
            ]
        );
    }

    /// Without a confirmed connector the apply set nothing the receiver could move a mode for.
    #[test]
    fn a_mode_moved_after_an_unconfirmed_connector_is_not_listed() {
        use denon_core::{Connector, KnownSource, SourceInputMode};
        let mut model = online_model();
        report_aux2_analog(&mut model, Connector::Off, SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);
        let request = model
            .submit(
                &aux2_analog(Connector::Analog(4)),
                Origin::Batch(43),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        model.on_result(request, Err(Error::Connection("down".to_owned())));
        model.close_history_batch(43);
        let _ = model.tick(0.1, false);
        receiver_reports_mode(&mut model, KnownSource::Aux2, SourceInputMode::Auto);

        assert!(entries(&model).is_empty());
    }

    /// A change listed without being sent carried request number 0, which is also the number of
    /// the first request a model sends.
    #[test]
    fn a_change_listed_without_sending_is_not_taken_for_request_zero() {
        use denon_core::{Connector, SourceInputMode};
        let mut model = online_model();
        report_aux2(&mut model, Connector::Hdmi(6), SourceInputMode::Hdmi);
        answer_source_setup_read(&mut model);
        let batch = 44;
        let request = model
            .submit(
                &aux2_connector(Connector::Off),
                Origin::Batch(batch),
                0.0,
                CLOCK,
                false,
            )
            .request()
            .expect("the connector goes out");
        assert_eq!(request.number(), 0, "the model's first request");
        report_aux2(&mut model, Connector::Off, analog_mode());
        model.on_result(request, Ok(()));
        let outcome = model.submit(
            &aux2_mode(analog_mode()),
            Origin::Batch(batch),
            1.0,
            CLOCK,
            false,
        );
        assert_eq!(outcome, Outcome::AlreadyHeld);
        model.close_history_batch(batch);

        let changes = &entries(&model)[0].changes;
        assert_eq!(changes.len(), 2);
        assert_ne!(
            changes[0].request, changes[1].request,
            "the sent connector and the mode listed without sending"
        );
    }

    #[test]
    fn an_offline_receiver_cannot_undo() {
        let mut model = online_model();
        let id = muted_entry(&mut model);
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        assert_eq!(
            plan(&model, id, false),
            UndoPlan::Blocked(Text::HistoryNotConnected)
        );
        let outcome = model.start_undo(
            id,
            vec![unmute()],
            DecidedValues::default(),
            5.0,
            CLOCK,
            false,
        );
        assert_eq!(outcome, Some(Outcome::Dropped));
        assert!(!model.history().entry(id).unwrap().undone);
    }

    #[test]
    fn an_offline_receiver_lists_its_entries_as_not_connected() {
        let mut model = online_model();
        muted_entry(&mut model);
        let undo = |model: &DeviceModel| {
            model.history_rows(Language::German, VolumeScale::Decibels, None)[0]
                .undo
                .clone()
        };
        assert_eq!(undo(&model), Ok(()));
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        assert_eq!(undo(&model), Err("Nicht verbunden".to_owned()));
    }

    #[test]
    fn undo_is_possible_again_after_reconnect() {
        let mut model = online_model();
        let id = muted_entry(&mut model);
        model.apply(
            &Event::Connection(ConnectionState::Disconnected),
            no_snapshot,
        );
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert_eq!(plan(&model, id, false), UndoPlan::Send(vec![unmute()]));
        start(&mut model, id, vec![unmute()]);
    }

    #[test]
    fn an_undo_that_is_not_sent_leaves_the_entry_open() {
        // The value before (+5 dB) is above the quiet limit, which only "Allow loud" lifts.
        let mut model = online_model();
        model.state.main.volume = Some(volume(5.0));
        let id = confirm(&mut model, &set_main_volume(-10.0), 1.0);
        model.state.main.volume = Some(volume(-10.0));
        let loud = vec![set_main_volume(5.0)];
        assert_eq!(plan(&model, id, false), UndoPlan::Send(loud.clone()));
        let outcome = model.start_undo(id, loud, DecidedValues::default(), 5.0, CLOCK, false);
        assert_eq!(outcome, Some(Outcome::Refused));
        assert!(matches!(
            model.notice(),
            Some(Notice::Refused(Refusal::Quiet(_)))
        ));
        assert_eq!(model.history().newest_to_undo(), Some(id));

        let mut model = online_model();
        let id = muted_entry(&mut model);
        send(&mut model, &unmute(), 4.0);
        let outcome = model.start_undo(
            id,
            vec![unmute()],
            DecidedValues::default(),
            5.0,
            CLOCK,
            false,
        );
        assert_eq!(outcome, Some(Outcome::Dropped));
        assert_eq!(model.history().newest_to_undo(), Some(id));
        assert_eq!(entries(&model).len(), 1);
    }

    #[test]
    fn an_undo_volume_is_not_held_back_by_the_throttle() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-35.0));
        let id = confirm(&mut model, &set_main_volume(-30.0), 1.0);
        model.state.main.volume = Some(volume(-30.0));
        let outcome = model.start_undo(
            id,
            vec![set_main_volume(-35.0)],
            DecidedValues::default(),
            1.01,
            CLOCK,
            false,
        );
        assert!(matches!(outcome, Some(Outcome::Send(..))), "{outcome:?}");
    }

    #[test]
    fn a_refused_undo_reopens_the_entry() {
        let mut model = online_model();
        let id = muted_entry(&mut model);
        let request = start(&mut model, id, vec![unmute()]);
        model.on_result(request, Err(Error::DeviceReported("4".to_owned())));
        assert!(!model.history().entry(id).unwrap().undone);
        assert_eq!(model.history().newest_to_undo(), Some(id));
        assert_eq!(entries(&model).len(), 1, "no undo entry");

        let mut model = online_model();
        let id = muted_entry(&mut model);
        start(&mut model, id, vec![unmute()]);
        model.tick(5.0 + PENDING_TIMEOUT_SECONDS + 0.1, false);
        assert_eq!(model.history().newest_to_undo(), Some(id));

        let mut model = online_model();
        apply_inputs(&mut model, [false, true, false]);
        let [first, _, last] = INPUTS_APPLIED;
        let id = entries(&model)[0].id;
        let request = start(&mut model, id, inputs_set_to(0, &[first, last]));
        set_level(&mut model, first, 0);
        model.on_result(request, Ok(()));
        let (request, _) = model
            .next_undo(6.0, CLOCK, false)
            .expect("the second change");
        model.on_result(request, Err(Error::DeviceReported("4".to_owned())));

        let reopened = model.history().entry(id).unwrap();
        assert!(!reopened.undone);
        assert_eq!(reopened.changes.len(), 1);
        assert_eq!(
            reopened.changes[0].restore,
            Restore::Set(inputs_set_to(0, &[last]))
        );
        let filed = entries(&model);
        assert_eq!(filed.len(), 2);
        assert_eq!(filed[0].kind, EntryKind::Undo { of: id });
        assert_eq!(filed[0].changes.len(), 1);
        assert_eq!(model.next_undo(7.0, CLOCK, false), None);
    }

    #[test]
    fn undoing_steps_sends_opposite_steps() {
        let channel = denon_core::KnownChannel::Center;
        let key = denon_core::Channel::Known(channel);
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        model
            .state
            .audio
            .channel_volumes
            .insert(key.clone(), level(0.0));
        let up = Action::StepChannelLevel { channel, up: true };
        let down = Action::StepChannelLevel { channel, up: false };
        for (index, decibels) in [0.5, 1.0, 1.5].into_iter().enumerate() {
            let request = send(&mut model, &up, index as f64 * 0.5);
            let volumes = &mut model.state.audio.channel_volumes;
            volumes.insert(key.clone(), level(decibels));
            model.on_result(request, Ok(()));
        }
        let id = entries(&model)[0].id;
        let steps = vec![down.clone(), down.clone(), down.clone()];
        assert_eq!(plan(&model, id, false), UndoPlan::Send(steps.clone()));

        let mut request = start(&mut model, id, steps);
        let mut sent = vec![sent_action(&model, request)];
        for decibels in [1.0, 0.5, 0.0] {
            assert_eq!(
                model.next_undo(6.0, CLOCK, false),
                None,
                "one step at a time"
            );
            let volumes = &mut model.state.audio.channel_volumes;
            volumes.insert(key.clone(), level(decibels));
            model.on_result(request, Ok(()));
            let Some((next, _)) = model.next_undo(6.0, CLOCK, false) else {
                break;
            };
            sent.push(sent_action(&model, next));
            request = next;
        }
        assert_eq!(sent, vec![down.clone(), down.clone(), down]);

        let filed = entries(&model);
        assert_eq!(filed[0].kind, EntryKind::Undo { of: id });
        assert_eq!(filed[0].changes.len(), 1);
        let change = &filed[0].changes[0];
        assert_eq!(
            change.restore,
            Restore::Steps(vec![up.clone(), up.clone(), up])
        );
        assert_eq!(change.before, Some(Reported::Level(level(1.5))));
        assert_eq!(change.after, Some(Reported::Level(level(0.0))));
    }

    /// The level moved on by hand after three steps up, so "undo anyway" took three steps down
    /// from the new level and landed on a level the channel never had.
    #[test]
    fn undoing_steps_after_a_hand_change_goes_back_to_the_level_before() {
        let channel = denon_core::KnownChannel::Center;
        let level = |decibels| denon_core::ChannelLevel::from_decibels(decibels).unwrap();
        let mut model = online_model();
        let set_level = |model: &mut DeviceModel, decibels| {
            let volumes = &mut model.state.audio.channel_volumes;
            volumes.insert(denon_core::Channel::Known(channel), level(decibels));
        };
        set_level(&mut model, 0.0);
        let up = Action::StepChannelLevel { channel, up: true };
        for (index, decibels) in [0.5, 1.0, 1.5].into_iter().enumerate() {
            let request = send(&mut model, &up, index as f64 * 0.5);
            set_level(&mut model, decibels);
            model.on_result(request, Ok(()));
        }
        let id = entries(&model)[0].id;
        set_level(&mut model, 2.0);
        let down = Action::StepChannelLevel { channel, up: false };
        let UndoPlan::Ask { actions, .. } = plan(&model, id, false) else {
            panic!("a changed level is asked about");
        };
        assert_eq!(actions, vec![down; 4], "from 2.0 dB back to 0.0 dB");
    }

    /// Runs the undo of a confirmed three-source apply to its end; returns the apply's entry.
    fn undo_inputs(model: &mut DeviceModel) -> u64 {
        apply_inputs(model, [false; 3]);
        let id = entries(model)[0].id;
        let restore = inputs_set_to(0, &INPUTS_APPLIED);
        assert_eq!(
            plan(model, id, false),
            UndoPlan::Read(UndoRead::SourceSetup)
        );
        answer_source_setup_read(model);
        assert_eq!(plan(model, id, true), UndoPlan::Send(restore.clone()));
        let mut request = start(model, id, restore.clone());
        let mut sent = vec![sent_action(model, request)];
        for source in INPUTS_APPLIED {
            assert_eq!(
                model.next_undo(6.0, CLOCK, false),
                None,
                "waits for the answer"
            );
            set_level(model, source, 0);
            model.on_result(request, Ok(()));
            let Some((next, _)) = model.next_undo(6.0, CLOCK, false) else {
                break;
            };
            sent.push(sent_action(model, next));
            request = next;
        }
        assert_eq!(sent, restore);
        id
    }

    #[test]
    fn an_inputs_undo_sends_one_change_after_another() {
        let mut model = online_model();
        undo_inputs(&mut model);
        assert_eq!(model.next_undo(7.0, CLOCK, false), None);
    }

    #[test]
    fn a_confirmed_undo_files_an_undo_entry() {
        let mut model = online_model();
        let id = undo_inputs(&mut model);
        let filed = entries(&model);
        assert_eq!(filed.len(), 2);
        assert_eq!(filed[0].kind, EntryKind::Undo { of: id });
        assert_eq!(filed[0].changes.len(), 3);
        assert!(filed[1].undone);
        assert_eq!(model.history().newest_to_undo(), None);

        let undo = filed[0].id;
        assert_eq!(
            plan(&model, undo, true),
            UndoPlan::Send(inputs_set_to(3, &INPUTS_APPLIED))
        );
    }

    /// A value set back by hand is not set again: the receiver would not answer a set of the
    /// mode it has, so the undo would never go out and Ctrl+Z would stop at this entry.
    #[test]
    fn an_undo_already_done_by_hand_does_not_stick() {
        let mut model = online_model();
        model.state.main.source = tv();
        let earlier = muted_entry(&mut model);
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let id = confirm(
            &mut model,
            &Action::SoundMode(KnownSoundMode::MonoMovie),
            10.0,
        );
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        assert_eq!(plan(&model, id, false), UndoPlan::Send(Vec::new()));
        assert_eq!(
            model.start_undo(id, Vec::new(), DecidedValues::default(), 15.0, CLOCK, false),
            None
        );
        assert!(model.history().entry(id).unwrap().undone);
        assert!(model.pending().next_deadline().is_none(), "nothing sent");
        assert_eq!(entries(&model).len(), 2, "no undo entry");
        assert_eq!(model.history().newest_to_undo(), Some(earlier));

        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let id = entries(&model)[0].id;
        let [first, second, third] = INPUTS_APPLIED;
        set_level(&mut model, second, 0);
        answer_source_setup_read(&mut model);
        assert_eq!(
            plan(&model, id, true),
            UndoPlan::Send(inputs_set_to(0, &[first, third]))
        );
    }

    #[test]
    fn an_undo_volume_ends_a_waiting_drag() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-35.0));
        let id = confirm(&mut model, &set_main_volume(-30.0), 1.0);
        model.state.main.volume = Some(volume(-30.0));
        let deferred = model.submit(&set_main_volume(-29.0), Origin::Click, 1.05, CLOCK, false);
        assert_eq!(deferred, Outcome::Deferred);
        let outcome = model.start_undo(
            id,
            vec![set_main_volume(-35.0)],
            DecidedValues::default(),
            1.06,
            CLOCK,
            false,
        );
        assert!(matches!(outcome, Some(Outcome::Send(..))), "{outcome:?}");
        assert!(
            model.tick(1.5, false).is_empty(),
            "the drag's value stays back"
        );
    }

    fn remote_model() -> DeviceModel {
        let mut model = online_model();
        model.state.main.power = Some(true);
        model.state.main.muted = Some(false);
        model
    }

    #[test]
    fn menu_keys_are_not_listed_in_the_history() {
        let mut model = remote_model();
        let menu_actions = [
            Action::MenuKey(MenuKey::Enter),
            Action::OnScreenMenu { open: true },
        ];
        for action in &menu_actions {
            let request = send(&mut model, action, 1.0);
            model.on_result(request, Ok(()));
        }
        model.tick(2.0, false);
        assert!(entries(&model).is_empty());

        let mute = remote::action(RemoteKey::Mute, &model);
        let request = send(&mut model, &mute, 3.0);
        model.state.main.muted = Some(true);
        model.tick(3.5, false);
        model.on_result(request, Ok(()));
        assert_eq!(entries(&model).len(), 1);
    }

    #[test]
    fn a_held_menu_key_is_dropped_while_its_press_is_pending() {
        let mut model = remote_model();
        let up = Action::MenuKey(MenuKey::CursorUp);
        let first = send(&mut model, &up, 1.0);
        assert_eq!(
            model.submit(&up, Origin::Click, 1.1, CLOCK, false),
            Outcome::Dropped
        );
        send(&mut model, &Action::MenuKey(MenuKey::CursorDown), 1.2);
        model.on_result(first, Ok(()));
        send(&mut model, &up, 1.3);
    }

    #[test]
    fn a_menu_key_while_the_receiver_is_off_is_dropped() {
        let mut model = remote_model();
        model.state.main.power = Some(false);
        let actions = [
            Action::MenuKey(MenuKey::Enter),
            Action::OnScreenMenu { open: true },
        ];
        for action in &actions {
            assert_eq!(
                model.submit(action, Origin::Click, 1.0, CLOCK, false),
                Outcome::Dropped,
                "{action:?}"
            );
            assert!(!is_pending(&model, action.control()), "{action:?}");
        }
    }

    fn zone_off(zone: Zone) -> Action {
        Action::ZonePower { zone, on: false }
    }

    fn switch_to_net() -> Action {
        Action::PlayLibraryItem {
            item: favourite(),
            switch_to_net: true,
        }
    }

    fn request_of(model: &mut DeviceModel, action: &Action, now: f64) -> RequestId {
        model
            .submit(action, Origin::Click, now, CLOCK, false)
            .request()
            .unwrap_or_else(|| panic!("{action:?} was not sent"))
    }

    fn report_source(model: &mut DeviceModel, source: Option<Source>) {
        let mut now = snapshot(ConnectionState::Online, 2);
        now.state = model.state.clone();
        now.state.main.source = source;
        model.resync(now);
    }

    fn assert_waits(model: &DeviceModel, entry: u64, case: &str) {
        assert_eq!(
            plan(model, entry, true),
            UndoPlan::Blocked(Text::HistoryUndoWaiting),
            "{case}"
        );
    }

    /// The source reported now is not the one the undo would reach once the app's own command
    /// arrived: the slot before went to the other source.
    #[test]
    fn dirac_undo_waits_for_an_own_command_that_may_switch_the_source() {
        for action in [
            Action::Source("BD".to_owned()),
            Action::QuickSelect(1),
            zone_off(Zone::Main),
            Action::SystemPower { on: false },
            switch_to_net(),
        ] {
            let mut model = online_model();
            let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
            let decided = model.undo_decided(entry);
            let request = request_of(&mut model, &action, 3.0);
            assert_waits(&model, entry, &format!("{action:?}"));
            let undo = vec![Action::Dirac(Some(2))];
            let outcome = model.start_undo(entry, undo, decided, 3.1, CLOCK, false);
            assert_eq!(outcome, None, "held, not sent, during {action:?}");
            model.on_result(request, Err(Error::Shutdown));
            assert_eq!(
                plan(&model, entry, true),
                UndoPlan::Send(vec![Action::Dirac(Some(2))]),
                "{action:?} ended without a switch"
            );
        }
    }

    /// Zone 2 was still reported on while the app switched it off; its old source then switched
    /// it on again.
    #[test]
    fn zone2_source_undo_waits_for_an_own_command_for_zone2() {
        for action in [
            zone_off(Zone::Zone2),
            Action::Zone2QuickSelect(1),
            Action::SystemPower { on: false },
        ] {
            let mut model = online_model();
            let entry = zone2_source_change(&mut model);
            request_of(&mut model, &action, 3.0);
            assert_waits(&model, entry, &format!("{action:?}"));
        }
    }

    /// A result can arrive a frame before the report of the value it confirms.
    #[test]
    fn a_confirmed_source_switch_counts_as_under_way_until_it_is_reported() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        let request = send(&mut model, &Action::Source("BD".to_owned()), 3.0);
        model.on_result(request, Ok(()));
        assert_waits(&model, entry, "not reported yet");
        report_source(&mut model, blu_ray());
        assert_eq!(
            plan(&model, entry, true),
            UndoPlan::Blocked(Text::HistoryReasonOtherSource)
        );
    }

    /// Nothing waits for ever: a lost answer and a lost connection both end the wait.
    #[test]
    fn the_wait_for_an_own_source_switch_ends() {
        type End = (&'static str, fn(&mut DeviceModel));
        let ends: [End; 2] = [
            ("no answer", |model| {
                let deadline = model.next_deadline().expect("a tick is due");
                model.tick(deadline, false);
            }),
            ("disconnected", |model| {
                for connection in [ConnectionState::Disconnected, ConnectionState::Online] {
                    model.apply(&Event::Connection(connection), || unreachable!());
                }
            }),
        ];
        for (case, end) in ends {
            let mut model = online_model();
            let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
            let request = send(&mut model, &Action::Source("BD".to_owned()), 3.0);
            model.on_result(request, Ok(()));
            assert_waits(&model, entry, case);
            end(&mut model);
            let planned = plan(&model, entry, true);
            assert!(matches!(planned, UndoPlan::Send(_)), "{case}: {planned:?}");
        }
    }

    /// Each source keeps its own slot: chosen during the switch, the slot was filed under the
    /// source before it, and an undo there would have set the wrong one.
    #[test]
    fn a_dirac_choice_waits_for_an_own_source_switch() {
        let mut model = online_model();
        model.state.main.source = tv();
        model.state.audio.dirac_active_slot = Some(Some(1));
        let source = send(&mut model, &Action::Source("BD".to_owned()), 3.0);
        let choice = Action::Dirac(Some(2));
        let early = model.submit(&choice, Origin::Click, 3.5, CLOCK, false);
        assert_eq!(early, Outcome::Dropped);
        model.state.main.source = blu_ray();
        model.on_result(source, Ok(()));
        let dirac = send(&mut model, &choice, 4.0);
        model.on_result(dirac, Ok(()));
        assert_eq!(entries(&model)[0].changes[0].source, blu_ray());
    }

    /// A receiver online on TV with slot 2, whose source then changes to Blu-ray: by this app's
    /// own command or by the remote control. The core has no slot for it yet and asks.
    fn source_changed(own_command: bool) -> DeviceModel {
        let mut model = online_model();
        model.state.main.source = tv();
        model.state.audio.dirac_active_slot = Some(Some(2));
        model.tick(1.0, false);
        if own_command {
            let request = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
            model.on_result(request, Ok(()));
        }
        let mut now = snapshot(ConnectionState::Online, 2);
        now.state = model.state.clone();
        now.state.main.source = blu_ray();
        now.dirac_slot_awaited = true;
        model.resync(now);
        model.tick(2.0, false);
        model
    }

    fn report_dirac_slot(model: &mut DeviceModel, slot: Option<u8>) {
        let mut now = snapshot(ConnectionState::Online, 2);
        now.state = model.state.clone();
        now.state.audio.dirac_active_slot = Some(slot);
        model.apply(&Event::Changed(Changed::DiracActiveSlot(slot)), || now);
    }

    /// The receiver told the new source's slot up to 1.6 s after the source itself; a choice made
    /// in between was listed with the old source's slot as the value before.
    #[test]
    fn the_old_dirac_slot_does_not_count_for_the_new_source() {
        let choice = Action::Dirac(Some(3));
        for own_command in [true, false] {
            let mut model = source_changed(own_command);
            assert!(model.dirac_waits(), "own command: {own_command}");
            let early = model.submit(&choice, Origin::Click, 3.55, CLOCK, false);
            assert_eq!(early, Outcome::Dropped, "own command: {own_command}");
            report_dirac_slot(&mut model, Some(1));
            assert!(!model.dirac_waits(), "own command: {own_command}");
            let request = send(&mut model, &choice, 3.6);
            model.on_result(request, Ok(()));
            assert_eq!(
                entries(&model)[0].changes[0].before,
                Some(Reported::Dirac(Some(1)))
            );
        }
    }

    /// Both sources may hold the same slot, which the receiver then does not report as a change.
    #[test]
    fn the_wait_for_the_new_sources_dirac_slot_ends_by_itself() {
        let mut model = source_changed(false);
        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline - 0.1, false);
        assert!(model.dirac_waits());
        model.tick(deadline, false);
        assert!(!model.dirac_waits());
        assert_eq!(model.next_deadline(), None);
    }

    /// The core tells the new source's slot from the receiver's list at once. One equal to the old
    /// source's is not reported as a change, yet nothing is left to wait for.
    #[test]
    fn a_dirac_slot_known_for_the_new_source_needs_no_wait() {
        let mut model = online_model();
        let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
        model.state.device.details.insert(preset.kind(), preset);
        model.state.main.source = tv();
        let audio = &mut model.state.audio;
        audio.dirac_active_slot = Some(Some(2));
        audio.dirac_slots.entry(2).or_default().filter_loaded = Some(true);
        let blu_ray_slot = (SpeakerPreset::One, "BD".to_owned());
        audio.dirac_slots_per_source.insert(blu_ray_slot, Some(2));
        model.tick(1.0, false);
        let switch = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
        assert!(model.dirac_waits(), "the source is still on its way");
        report_source(&mut model, blu_ray());
        model.on_result(switch, Ok(()));
        model.tick(2.0, false);
        assert!(!model.dirac_waits());
        assert!(model.sound_mode_menu_waits(), "no list tells its mode");
        confirm(&mut model, &Action::Dirac(Some(1)), 2.1);
        assert_eq!(
            entries(&model)[0].changes[0].before,
            Some(Reported::Dirac(Some(2)))
        );
        model.state.audio.dirac_active_slot = Some(Some(1));
        assert!(model.dirac_waits(), "the slot shown is not the kept one");
    }

    /// The source report reaches the model between two ticks; the window may have been idle for
    /// long, so the wait starts with the next tick and that tick has to come.
    #[test]
    fn a_source_report_after_a_long_idle_time_still_starts_the_whole_wait() {
        let mut model = online_model();
        model.state.main.source = tv();
        model.tick(1.0, false);
        report_source(&mut model, blu_ray());
        assert!(model.next_deadline().is_some_and(|due| due <= 100.0));
        model.tick(100.0, false);
        assert!(model.dirac_waits());
    }

    #[test]
    fn a_lost_connection_ends_the_wait_for_the_new_sources_values() {
        let mut model = source_changed(false);
        assert!(model.dirac_waits());
        for connection in [ConnectionState::Disconnected, ConnectionState::Online] {
            model.apply(&Event::Connection(connection), || unreachable!());
        }
        assert!(!model.dirac_waits());
    }

    /// The first source told after connecting is no change of it, and zone 2 keeps no slot.
    #[test]
    fn only_a_changed_main_source_starts_the_wait() {
        let mut model = online_model();
        report_source(&mut model, tv());
        assert!(!model.dirac_waits(), "first report");
        report_source(&mut model, tv());
        assert!(!model.dirac_waits(), "same source");
        let mut zone2 = snapshot(ConnectionState::Online, 2);
        zone2.state = model.state.clone();
        zone2.state.zone2.source = blu_ray();
        model.resync(zone2);
        assert!(!model.dirac_waits(), "zone 2");
    }

    /// The receiver keeps the sound mode, Bass Sync and the upscaler per source as well. The new
    /// Dirac slot says nothing about them.
    #[test]
    fn a_value_kept_per_source_is_unknown_right_after_a_source_change() {
        let mut model = source_changed(false);
        let stereo = Some(SoundMode::Known(KnownSoundMode::Stereo));
        model.state.audio.sound_mode = stereo.clone();
        report_dirac_slot(&mut model, Some(1));
        let mode = Action::SoundMode(KnownSoundMode::Direct);
        confirm(&mut model, &mode, 2.1);
        assert_eq!(entries(&model)[0].changes[0].before, None);
        let bass_sync = Action::SetSoundDetail(denon_core::SoundDetail::BassSync(3));
        let before = denon_core::SoundDetail::BassSync(0);
        model
            .state
            .audio
            .sound_details
            .insert(before.kind(), before);
        confirm(&mut model, &bass_sync, 2.2);
        assert_eq!(entries(&model)[0].changes[0].before, None);
        model.tick(5.0, false);
        model.state.audio.sound_mode = stereo.clone();
        confirm(&mut model, &mode, 5.1);
        assert_eq!(
            entries(&model)[0].changes[0].before,
            stereo.map(Reported::SoundMode)
        );
    }

    /// Switched on once more right after a change: the source itself is the reported one.
    #[test]
    fn the_source_itself_is_known_once_it_is_reported() {
        let mut model = source_changed(false);
        confirm(&mut model, &Action::Source("TV".to_owned()), 2.1);
        assert_eq!(
            entries(&model)[0].changes[0].before,
            blu_ray().map(Reported::Source)
        );
    }

    /// Ctrl+Z during the wait says so instead of setting a slot compared with the old one.
    #[test]
    fn a_dirac_undo_waits_for_the_new_sources_slot() {
        let mut model = online_model();
        let entry = dirac_change_on(&mut model, tv(), Some(2), Some(1), 1.0);
        report_source(&mut model, blu_ray());
        report_source(&mut model, tv());
        model.tick(2.0, false);
        assert_waits(&model, entry, "back on the source a moment ago");
        assert!(model.newest_undo_waits());
        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline, false);
        let planned = plan(&model, entry, true);
        assert!(matches!(planned, UndoPlan::Send(_)), "{planned:?}");
    }

    fn movie_entry(name: &str) -> Action {
        Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: name.to_owned(),
        }
    }

    /// The menu still named the old source's active entry: chosen then, nothing was sent, and the
    /// new source kept its own mode.
    #[test]
    fn a_menu_entry_waits_for_an_own_command_that_may_switch_the_source() {
        for action in [
            Action::Source("BD".to_owned()),
            Action::QuickSelect(1),
            zone_off(Zone::Main),
            Action::SystemPower { on: false },
            switch_to_net(),
        ] {
            let mut model = model_with_menu();
            let request = request_of(&mut model, &action, 3.0);
            for name in ["Multi Ch In", "Mono Movie"] {
                let early = model.submit(&movie_entry(name), Origin::Click, 3.1, CLOCK, false);
                assert_eq!(early, Outcome::Dropped, "{name} during {action:?}");
            }
            model.on_result(request, Err(Error::Shutdown));
            let after = movie_entry("Mono Movie");
            let after = model.submit(&after, Origin::Click, 3.2, CLOCK, false);
            assert!(after.request().is_some(), "{action:?} ended: {after:?}");
        }
    }

    /// The new source's menu may come after the source as well.
    #[test]
    fn a_menu_entry_waits_right_after_the_source_changed() {
        let mut model = source_changed(false);
        model.state.audio.sound_mode_menu = Some(pcm_menu("MOV", "Multi Ch In"));
        let choice = movie_entry("Multi Ch In");
        let early = model.submit(&choice, Origin::Click, 2.1, CLOCK, false);
        assert_eq!(early, Outcome::Dropped);
        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline, false);
        let choice = movie_entry("Mono Movie");
        let later = model.submit(&choice, Origin::Click, deadline, CLOCK, false);
        assert!(later.request().is_some(), "{later:?}");
    }

    /// An undo through the menu is held like a click, but not lost: it goes out after the wait.
    #[test]
    fn an_undo_through_the_menu_waits_for_a_source_switch() {
        let mut model = model_with_menu();
        model.state.main.source = tv();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::MultiChIn));
        let entry = confirm(&mut model, &Action::SoundMode(KnownSoundMode::Stereo), 1.0);
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        model.state.audio.sound_mode_menu = Some(pcm_menu("MOV", "Stereo"));
        let undo = vec![movie_entry("Multi Ch In")];
        assert_eq!(plan(&model, entry, true), UndoPlan::Send(undo.clone()));
        let decided = model.undo_decided(entry);

        let request = send(&mut model, &Action::QuickSelect(1), 3.0);
        assert_waits(&model, entry, "the recall may switch the source");
        let held = model.start_undo(entry, undo.clone(), decided.clone(), 3.1, CLOCK, false);
        assert_eq!(held, None);
        assert_eq!(model.take_paused_undos(), [entry]);
        model.on_result(request, Ok(()));
        report_source(&mut model, blu_ray());
        report_source(&mut model, tv());
        model.tick(3.5, false);
        assert_waits(&model, entry, "back on the source a moment ago");
        let held = model.start_undo(entry, undo.clone(), decided.clone(), 3.6, CLOCK, false);
        assert_eq!(held, None);
        assert_eq!(model.take_paused_undos(), [entry]);

        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline, false);
        assert_eq!(plan(&model, entry, true), UndoPlan::Send(undo.clone()));
        let sent = model.start_undo(entry, undo, decided, deadline, CLOCK, false);
        assert!(
            matches!(sent, Some(Outcome::SelectSoundModeEntry { .. })),
            "{sent:?}"
        );
    }

    #[test]
    fn dirac_filters_are_at_risk_after_a_layout_change_of_the_active_preset() {
        use SpeakerPreset::{One, Two};
        let cases = [
            (Some(One), Some(One), Some(true), true),
            (Some(One), Some(Two), Some(true), false),
            (Some(One), None, Some(true), false),
            (Some(One), Some(One), Some(false), false),
            (Some(One), Some(One), None, false),
            (None, Some(One), Some(true), false),
        ];
        for (changed, active, loaded, at_risk) in cases {
            let case = format!("changed {changed:?}, active {active:?}, loaded {loaded:?}");
            let mut model = online_model();
            set_speaker_preset(&mut model, active);
            let audio = &mut model.state.audio;
            for preset in SpeakerPreset::ALL {
                let is_changed = changed == Some(preset);
                audio.dirac_layout_changed.insert(preset, is_changed);
            }
            let slots = [(1, Some(false)), (2, loaded)];
            audio.dirac_slots = slots
                .map(|(index, filter_loaded)| {
                    let slot = denon_core::DiracSlotState {
                        filter_loaded,
                        ..Default::default()
                    };
                    (index, slot)
                })
                .into();
            assert_eq!(model.dirac_filters_at_risk(), at_risk, "{case}");
        }
    }

    /// Pressed right after a click, Ctrl+Z took back an older, unrelated change.
    #[test]
    fn ctrl_z_waits_while_a_change_is_unanswered() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-20.0));
        let older = confirm(&mut model, &set_main_volume(-45.0), 1.0);
        model.state.main.volume = Some(volume(-45.0));
        model.state.main.source = tv();
        let recall = send(&mut model, &Action::QuickSelect(1), 5.0);
        assert_eq!(model.newest_to_undo(), Some(older), "a recall has no undo");
        model.on_result(recall, Ok(()));
        let request = send(&mut model, &Action::Source("BD".to_owned()), 10.0);
        assert_eq!(model.newest_to_undo(), None);
        model.on_result(request, Ok(()));
        let newest = entries(&model)[0].id;
        assert_ne!(newest, older);
        assert_eq!(model.newest_to_undo(), Some(newest));
    }

    #[test]
    fn ctrl_z_waits_for_a_volume_held_back_by_the_throttle() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-20.0));
        let first = send(&mut model, &set_main_volume(-45.0), 1.0);
        let held = model.submit(&set_main_volume(-44.0), Origin::Click, 1.01, CLOCK, false);
        assert_eq!(held, Outcome::Deferred);
        model.on_result(first, Ok(()));
        assert_eq!(model.newest_to_undo(), None);
    }

    /// The value held back was dropped with the connection; Ctrl+Z did nothing from then on.
    #[test]
    fn ctrl_z_works_again_after_a_held_volume_was_dropped() {
        type Drop = (&'static str, fn(&mut DeviceModel));
        let drops: [Drop; 2] = [
            ("connection lost", |model| {
                for connection in [ConnectionState::Disconnected, ConnectionState::Online] {
                    model.apply(&Event::Connection(connection), || unreachable!());
                }
            }),
            ("undo of the volume", |model| {
                let entry = entries(model)[0].id;
                let undo = vec![set_main_volume(-20.0)];
                let decided = DecidedValues::default();
                let outcome = model.start_undo(entry, undo, decided, 1.02, CLOCK, true);
                let request = outcome.and_then(|outcome| outcome.request()).unwrap();
                model.on_result(request, Err(Error::DeviceReported("4".to_owned())));
            }),
        ];
        for (case, drop_held) in drops {
            let mut model = online_model();
            model.state.main.volume = Some(volume(-20.0));
            let first = send(&mut model, &set_main_volume(-45.0), 1.0);
            let held = model.submit(&set_main_volume(-44.0), Origin::Click, 1.01, CLOCK, false);
            assert_eq!(held, Outcome::Deferred);
            model.on_result(first, Ok(()));
            drop_held(&mut model);
            model.tick(20.0, false);
            let newest = entries(&model)[0].id;
            assert_eq!(model.newest_to_undo(), Some(newest), "{case}");
        }
    }

    /// The volume shown when the change was sent was the one before the recall; its undo set
    /// that much louder value although the recall had brought a quieter one.
    #[test]
    fn a_change_during_an_own_recall_does_not_go_back_to_the_value_before_it() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-20.0));
        let recall = send(&mut model, &Action::QuickSelect(1), 1.0);
        let request = send(&mut model, &set_main_volume(-45.0), 1.5);
        model.state.main.volume = Some(volume(-50.0));
        model.on_result(recall, Ok(()));
        model.state.main.volume = Some(volume(-45.0));
        model.on_result(request, Ok(()));
        let entry = entries(&model)[0];
        assert_eq!(entry.changes[0].before, None);
        assert_eq!(
            plan(&model, entry.id, true),
            UndoPlan::Blocked(Text::HistoryReasonUnknown)
        );
    }

    /// Passed over, the newest change left Ctrl+Z to the one before it: after a change of the
    /// source and then of the upscaler it switched the source back.
    #[test]
    fn ctrl_z_stops_at_a_change_without_a_known_value_before() {
        let mut model = online_model();
        model.state.main.muted = Some(false);
        let older = confirm(&mut model, &mute(Zone::Main), 0.5);
        model.state.main.volume = Some(volume(-20.0));
        let recall = send(&mut model, &Action::QuickSelect(1), 1.0);
        let request = send(&mut model, &set_main_volume(-45.0), 1.5);
        assert_eq!(model.newest_to_undo(), None, "still unanswered");
        assert!(model.newest_undo_waits());
        model.on_result(recall, Ok(()));
        model.state.main.volume = Some(volume(-45.0));
        model.on_result(request, Ok(()));
        let newest = entries(&model)[0].id;
        assert_ne!(newest, older);
        assert_eq!(model.newest_to_undo(), Some(newest));
        assert_eq!(
            plan(&model, newest, false),
            UndoPlan::Blocked(Text::HistoryReasonUnknown)
        );
    }

    #[test]
    fn a_mode_chosen_during_an_own_source_switch_has_no_known_mode_before() {
        let mut model = online_model();
        model.state.main.source = tv();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let source = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
        let mode = send(&mut model, &Action::SoundMode(KnownSoundMode::Direct), 1.5);
        model.state.main.source = blu_ray();
        model.on_result(source, Ok(()));
        let source_change = &entries(&model)[0].changes[0];
        assert!(source_change.before.is_some(), "the switch knows its own");
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Direct));
        model.on_result(mode, Ok(()));
        assert_eq!(entries(&model)[0].changes[0].before, None);
    }

    /// Grouped with the change just before the recall, the undo went back to the value from
    /// before both.
    #[test]
    fn a_change_during_an_own_recall_does_not_join_the_one_before_it() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-20.0));
        let earlier = confirm(&mut model, &set_main_volume(-30.0), 1.0);
        model.state.main.volume = Some(volume(-30.0));
        send(&mut model, &Action::QuickSelect(1), 1.2);
        let during = confirm(&mut model, &set_main_volume(-45.0), 1.5);
        assert_ne!(during, earlier);
    }

    /// The source changed again at the receiver shortly after the app's own switch was done;
    /// the old switch then counted as on its way once more.
    #[test]
    fn a_reported_switch_stays_done_when_the_source_changes_again() {
        for report_first in [true, false] {
            let mut model = online_model();
            model.state.main.source = tv();
            let request = send(&mut model, &Action::Source("BD".to_owned()), 1.0);
            if report_first {
                report_source(&mut model, blu_ray());
            }
            model.on_result(request, Ok(()));
            if !report_first {
                report_source(&mut model, blu_ray());
            }
            let source = GroupKey::Control(ControlId::Source);
            assert!(!model.may_still_move(&source));
            report_source(&mut model, tv());
            assert!(
                !model.may_still_move(&source),
                "report first: {report_first}"
            );
        }
    }

    /// The mode the old source plays in says nothing about the one after the switch.
    #[test]
    fn the_current_sound_mode_is_sent_again_during_an_own_source_switch() {
        let mut model = online_model();
        model.state.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        let stereo = Action::SoundMode(KnownSoundMode::Stereo);
        let before = model.submit(&stereo, Origin::Click, 1.0, CLOCK, false);
        assert_eq!(before, Outcome::Dropped);
        send(&mut model, &Action::Source("BD".to_owned()), 2.0);
        send(&mut model, &stereo, 2.1);
    }

    /// The core holds these behind the source request; given up on too early they read as not
    /// confirmed.
    #[test]
    fn commands_held_behind_a_source_request_keep_their_longer_wait() {
        for action in [
            Action::Source("BD".to_owned()),
            Action::SoundMode(KnownSoundMode::Stereo),
            Action::ZonePower {
                zone: Zone::Main,
                on: true,
            },
        ] {
            let mut model = online_model();
            send(&mut model, &Action::QuickSelect(1), 1.0);
            send(&mut model, &action, 1.1);
            model.tick(1.1 + PENDING_TIMEOUT_SECONDS, false);
            assert!(is_pending(&model, action.control()), "{action:?}");
        }
    }

    /// Switched off while it still waited, the source request needs no complaint.
    #[test]
    fn a_source_request_dropped_by_switching_off_shows_no_notice() {
        let mut model = online_model();
        model.state.zone2.power = Some(true);
        let request = send(&mut model, &Action::Zone2Source("BD".to_owned()), 1.0);
        model.on_result(request, Err(Error::Superseded));
        assert_eq!(model.notice(), None);
        assert!(entries(&model).is_empty());
    }

    fn preset_switch() -> Action {
        Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two))
    }

    /// The core asks again after an unconfirmed switch; given up on before its answer, a speaker
    /// value could go into the other preset.
    #[test]
    fn speaker_setup_stays_held_while_the_core_asks_which_preset_is_active() {
        let mut model = online_model();
        model.state.main.power = Some(true);
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        let request = send(&mut model, &preset_switch(), 1.0);
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert!(model.speaker_setup_switching(), "the core still asks");
        let unconfirmed = Error::Unconfirmed {
            command: "SPPR 2".to_owned(),
        };
        model.on_result(request, Err(unconfirmed));
        assert!(!model.speaker_setup_switching(), "the preset is known");
    }

    #[test]
    fn a_preset_switch_never_answered_ends_by_itself() {
        let mut model = online_model();
        set_speaker_preset(&mut model, Some(SpeakerPreset::One));
        let request = send(&mut model, &preset_switch(), 1.0);
        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline, false);
        assert!(!model.speaker_setup_switching(), "no result");

        let request_again = send(&mut model, &preset_switch(), 20.0);
        assert_ne!(request, request_again);
        let lost = Event::Connection(ConnectionState::Disconnected);
        model.apply(&lost, || unreachable!("connection events carry no state"));
        assert!(!model.speaker_setup_switching(), "connection lost");
    }

    /// A Dirac slot loads another speaker setup like a preset: a speaker value written while
    /// the app's own slot switch was on its way could land in either slot's setup.
    #[test]
    fn a_speaker_setup_write_waits_for_an_own_dirac_slot_switch() {
        for [_, after, _] in speaker_setup_changes() {
            let mut model = online_model();
            model.state.audio.dirac_active_slot = Some(Some(1));
            send(&mut model, &Action::Dirac(Some(2)), 1.0);
            let outcome = model.submit(&after, Origin::Click, 1.5, CLOCK, false);
            assert!(
                matches!(outcome, Outcome::Dropped),
                "{after:?}: {outcome:?}"
            );
        }
    }

    /// Without a list row for the new source the slot shown stayed the old source's after the
    /// source window, and a level built from the shown value went to the new source's filter.
    #[test]
    fn a_speaker_level_waits_for_the_new_sources_dirac_slot() {
        for [_, after, _] in speaker_setup_changes() {
            for own_command in [true, false] {
                let case = format!("{after:?}, own command: {own_command}");
                let mut model = source_changed(own_command);
                read_speaker_setup(&mut model, speaker_read());
                let window_over = 2.0 + SOURCE_FOLLOW_UP_SECONDS;
                model.tick(window_over, false);
                let early = model.submit(&after, Origin::Click, window_over, CLOCK, false);
                assert_eq!(early, Outcome::Dropped, "{case}");
                report_dirac_slot(&mut model, Some(1));
                assert!(model.take_speaker_setup_reread(), "{case}");
                let later = model.submit(&after, Origin::Click, window_over + 0.1, CLOCK, false);
                assert!(matches!(later, Outcome::Send(..)), "{case}: {later:?}");
            }
        }
    }

    /// The new connection reads the slot anew, so the wait must not outlive the lost one.
    #[test]
    fn a_lost_connection_ends_the_wait_for_the_new_sources_dirac_slot() {
        let level = Action::SpeakerLevel {
            channel: denon_core::KnownChannel::Center,
            decibels: -1.0,
        };
        let mut model = source_changed(false);
        assert!(model.speaker_setup_switching());
        let lost = Event::Connection(ConnectionState::Disconnected);
        model.apply(&lost, || unreachable!("connection events carry no state"));
        assert!(!model.speaker_setup_switching());
        model.apply(&Event::Connection(ConnectionState::Online), || {
            unreachable!("connection events carry no state")
        });
        let sent = model.submit(&level, Origin::Click, 3.0, CLOCK, false);
        assert!(matches!(sent, Outcome::Send(..)), "{sent:?}");
    }

    /// The receiver answered the core's question with the slot shown, which publishes no change;
    /// speaker editing stayed locked until the next connection.
    #[test]
    fn a_reported_unchanged_dirac_slot_frees_speaker_editing() {
        let mut model = source_changed(false);
        read_speaker_setup(&mut model, speaker_read());
        assert!(model.speaker_setup_switching());
        model.apply(&Event::DiracSlotReported, no_snapshot);
        assert!(!model.speaker_setup_switching());
        assert!(!model.dirac_waits());
        assert!(model.take_speaker_setup_reread());
    }

    /// Before the device info read the core can ask neither for the slot nor for the list, so a
    /// wait taken from the reported slot alone held speaker editing until the next connection.
    #[test]
    fn a_source_change_before_the_device_info_locks_no_speaker_editing() {
        let mut unknown_model = snapshot(ConnectionState::Online, 2);
        unknown_model.capabilities = None;
        unknown_model.state.main.source = tv();
        unknown_model.state.audio.dirac_active_slot = Some(Some(2));
        let mut model = DeviceModel::from_snapshot("Living room", unknown_model.clone());
        model.tick(1.0, false);
        unknown_model.state.main.source = blu_ray();
        model.resync(unknown_model);
        assert!(!model.speaker_setup_switching());
    }

    /// After missed events the snapshot showed the new source, yet the core had its slot already
    /// and asked for nothing more: a wait derived again held speaker editing until reconnecting.
    #[test]
    fn a_resync_after_missed_events_takes_no_dirac_wait_the_core_ended() {
        let mut model = online_model();
        model.state.main.source = tv();
        model.state.audio.dirac_active_slot = Some(Some(2));
        model.tick(1.0, false);
        report_source(&mut model, blu_ray());
        assert!(!model.speaker_setup_switching());
    }

    /// A list row naming the slot shown ends the core's wait without any report; the new
    /// source's setup is still another one than the setup read before.
    #[test]
    fn a_dirac_wait_ended_by_the_list_reads_the_speaker_setup_again() {
        let mut model = source_changed(false);
        read_speaker_setup(&mut model, speaker_read());
        let mut now = snapshot(ConnectionState::Online, 2);
        now.state = model.state.clone();
        model.resync(now);
        assert!(!model.speaker_setup_switching());
        assert!(model.take_speaker_setup_reread());
    }

    /// A speaker setup read started while the app's own Dirac slot switch was on its way may
    /// hold the slot before.
    #[test]
    fn a_speaker_setup_read_during_an_own_dirac_slot_switch_is_not_current() {
        use denon_core::SpeakerSetupKind;
        let mut model = online_model();
        model.state.audio.dirac_active_slot = Some(Some(1));
        send(&mut model, &Action::Dirac(Some(2)), 1.0);
        read_speaker_setup(&mut model, speaker_read());
        let levels = QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels);
        assert!(!model.setup_read_current(levels));
    }

    /// The crossover details are read with the speaker setup: looked up in the Inputs read they
    /// were never answered, and a preset switch left them current.
    #[test]
    fn the_setup_values_of_the_speakers_belong_to_the_speaker_setup_read() {
        use denon_core::SetupQuery;
        let low_pass = QueryTarget::SetupValues(SetupQuery::LfeLowPass);
        let analog_video = QueryTarget::SetupValues(SetupQuery::AnalogVideoInputs);
        let mut model = online_model();
        model.state.audio.dirac_active_slot = Some(Some(1));
        read_speaker_setup(
            &mut model,
            SpeakerSetupDetails::Read(SpeakerSetupRead {
                layout: None,
                answered: vec![low_pass],
            }),
        );
        answer_source_setup_read(&mut model);
        assert!(model.setup_list_answered(low_pass));
        assert!(model.setup_list_answered(analog_video));
        report_dirac_slot(&mut model, Some(2));
        assert!(!model.setup_read_current(low_pass));
        assert!(model.setup_read_current(analog_video));
    }

    /// With the zone on, a switch not confirmed has nothing to do with standby.
    #[test]
    fn an_unconfirmed_switch_with_the_zone_on_does_not_name_standby() {
        let standby = Text::ReceiverDidNotConfirm;
        for (action, zone) in [
            (preset_switch(), Zone::Main),
            (Action::Source("BD".to_owned()), Zone::Main),
            (Action::Zone2Source("BD".to_owned()), Zone::Zone2),
        ] {
            for (on, names_standby) in [(true, false), (false, true)] {
                let mut model = online_model();
                // Zone 2 takes a source only while it is on; it goes off before the answer.
                model.state.zone2.power = Some(true);
                let request = send(&mut model, &action, 1.0);
                zone_mut(&mut model.state, zone).power = Some(on);
                let unconfirmed = Error::Unconfirmed {
                    command: String::new(),
                };
                model.on_result(request, Err(unconfirmed));
                let text = model.notice().map(Notice::text);
                assert!(text.is_some());
                assert_eq!(text == Some(standby), names_standby, "{action:?}, on: {on}");
            }
        }
    }

    /// The old model's pending requests end with it, so the rest of its undo never goes out.
    #[test]
    fn a_restart_during_an_undo_opens_the_rest_again() {
        let mut model = online_model();
        apply_inputs(&mut model, [false; 3]);
        let entry = entries(&model)[0].id;
        answer_source_setup_read(&mut model);
        let request = start(&mut model, entry, inputs_set_to(0, &INPUTS_APPLIED));
        set_level(&mut model, INPUTS_APPLIED[0], 0);
        model.on_result(request, Ok(()));
        let carried = model.take_history();
        let entry = carried.history.entry(entry).expect("the apply");
        assert!(!entry.undone, "two of three values never went back");
        assert_eq!(entry.changes.len(), 2);
    }

    /// The connector went back, the mode it resets did not: the row read "0 changes" and still
    /// offered an undo.
    #[test]
    fn a_row_with_only_the_kept_mode_left_names_it() {
        let (mut model, entry) = undo_with_the_connector_confirmed();
        let automatic = denon_core::SourceInputMode::Auto;
        receiver_reports_mode(&mut model, KnownSource::Aux2, automatic);
        let (request, _) = model.next_undo(6.0, CLOCK, false).expect("the mode");
        model.on_result(request, Err(Error::Shutdown));
        let rows = model.history_rows(Language::English, VolumeScale::Decibels, None);
        let row = rows.iter().find(|row| row.id == entry).expect("the row");
        let mode = tr(Language::English, Text::InputMode);
        assert!(row.label.starts_with(mode), "{row:?}");
        assert_eq!(row.undo, Ok(()));
    }

    /// The slider kept a value the receiver had long replaced until something else drew a frame.
    #[test]
    fn a_confirmed_volume_without_its_report_schedules_its_end() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-40.0));
        let request = send(&mut model, &set_main_volume(-30.0), 1.0);
        model.on_result(request, Ok(()));
        assert_eq!(model.volume_intent(Zone::Main), Some(-30.0));
        let deadline = model.next_deadline().expect("a tick is due");
        model.tick(deadline, false);
        assert_eq!(model.volume_intent(Zone::Main), None);
        assert_eq!(model.next_deadline(), None);
    }

    /// The last read left the modes unanswered, so the mode known may be out of date: taken for
    /// the one before the connector write, the undo would set a mode nobody chose.
    #[test]
    fn a_mode_the_last_read_did_not_answer_is_no_value_to_go_back_to() {
        use denon_core::{Connector, SourceInputMode};
        for (before, after) in [
            (Connector::Off, Connector::Analog(4)),
            (Connector::Analog(4), Connector::Off),
        ] {
            for reported in [None, Some(SourceInputMode::Auto)] {
                let mut model = online_model();
                report_aux2_analog(&mut model, before, SourceInputMode::Hdmi);
                let read = model.start_input_setup_read();
                let mut answered = denon_core::SOURCE_SETUP_LISTS.to_vec();
                answered.retain(|list| *list != QueryTarget::SourceInputModes);
                let without_modes = InputSetupRead {
                    page: None,
                    answered,
                };
                model.answer_input_setup_read(read, InputSetupDetails::Read(without_modes));
                let batch = 47;
                let request = model
                    .submit(&aux2_analog(after), Origin::Batch(batch), 0.0, CLOCK, false)
                    .request()
                    .expect("the connector goes out");
                report_aux2_analog(&mut model, after, SourceInputMode::Hdmi);
                model.on_result(request, Ok(()));
                model.close_history_batch(batch);
                model.tick(0.1, false);
                if let Some(mode) = reported.clone() {
                    receiver_reports_mode(&mut model, KnownSource::Aux2, mode);
                }
                let entry = entries(&model)[0].id;
                let connector = group_key(&aux2_analog(after));
                assert_eq!(
                    change_keys(&model, entry),
                    [connector],
                    "{after:?}, {reported:?}"
                );
            }
        }
    }
}
