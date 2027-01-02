//! One task per receiver owns its Telnet connection, the paced command queue, the connection
//! state machine and the state model; consumers talk to it through a `ReceiverHandle`.

mod cable_test;
mod hdmi_round;
mod overtaking;
mod patience;
mod pending;
mod setup_rereads;
mod sound_mode_selection;
mod sync;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use denon_protocol::{
    Availability, BrowseEntry, BrowseLocation, BrowsePage, BrowseRequest, Capabilities, Changed,
    Command, ConfirmationRule, ConnectorKind, DeviceDetail, DeviceDetailKind, DeviceServices,
    DiracSlot, EqualizerCurve, HdmiList, HdmiOutput, HdmiSignalField, HdmiTelevisionField,
    HeosPlayback, Identity, InputDefaults, InputSetupPage, KnownSoundModeCategory, KnownSource,
    LibraryItem, LibraryPage, LibraryRequest, LibrarySection, MAXIMUM_SET_VOLUME, MenuMask,
    MusicSource, NowPlaying, OverviewArea, OverviewPage, PlaybackCommand, QueryTarget,
    QueueCommand, QueueEntry, QueueMode, ReceiverNames, ReceiverState, ResolutionEntry,
    SearchCriterion, SetupLine, SetupQuery, SetupValue, SetupValueKind, SoundDetailKind, Source,
    SpeakerCurves, SpeakerLayout, SpeakerMap, SpeakerSetupKind, StateChange, VolumeDisplay,
    XmlElement, Zone, Zone2SettingKind, encode, encode_with_maximum_volume, headphones_plugged,
    imax_was_compared, menu_matches_sound_mode, offers_hdmi_diagnostics, parse_line,
    parse_speaker_layout, speaker_map_from_digits, starts_all_zone_stereo, tells_menu_masks,
    tells_speaker_digits, unread_value_query,
};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::time::Instant;
use tracing::Instrument;

pub use self::hdmi_round::{HdmiOffered, HdmiRead};
use self::hdmi_round::{HdmiReads, HdmiRound};
use self::overtaking::{Dropping, SwitchedOff, Waiting};
pub use self::overtaking::{waits_behind_all_zone_stereo, waits_behind_source};
use self::patience::Patience;
use self::pending::{Confirmations, Reply, Resolved, answer};
pub use self::pending::{
    HELD_SOURCE_ANSWER_DEADLINE, LONGEST_CONFIRM_DEADLINE, SWITCH_ANSWER_DEADLINE, is_asked_about,
};
use self::setup_rereads::SetupRereads;
pub use self::sound_mode_selection::selection_deadline;
use self::sound_mode_selection::{
    Next, Target, active_entry, needs_web_or_steps, next_command, step_limit, wait_for_active,
    wait_for_menu,
};
use self::sync::{
    ASKED_AHEAD_QUERIES, AskedAhead, Progress, QUICK_START_QUERIES, SYNCHRONISATION_QUERIES,
    Synchronisation, VOLUME_FIRST_QUERIES,
};
use crate::auxiliary::{
    Auxiliary, HeosSession, HeosUpdate, NOT_ONLINE, is_heos_source, is_session_end,
};
use crate::configuration::DeviceConfiguration;
use crate::connection::{
    BACKOFF_STEPS, CONNECT_DEADLINE, ConnectionMachine, ConnectionState, LIVENESS_DEADLINE,
};
use crate::error::Error;
use crate::graphic_eq::EqualizerPlace;
use crate::hdmi_test::{HdmiTest, HdmiTestRun};
use crate::heos_link::{BrowseAnswer, HEOS_PORT, require_favourite_in_place};
use crate::http::{
    DEVICE_INFO_PORT, DIRAC_PORT, UPNP_PORT, WEB_CONTROL_HTTP_PORT, WEB_CONTROL_HTTPS_PORT,
};
use crate::queue::{CommandQueue, Priority, QueueLoad, QueuedCommand};
use crate::telnet_io::{TELNET_PORT, TelnetLink, TelnetReader, TelnetWriter};
use crate::volume_guard::{QuietRefusal, check_step, check_volume, zone_volume};

/// A subscriber that falls further behind gets `Lagged` and resynchronises from `snapshot()`.
pub const EVENT_CHANNEL_CAPACITY: usize = 256;
/// Measured 2026-10-25: distance, crossover, speaker preset and most read value sets are followed
/// by `MVMAX 98` and the real limit 0.27-1.85 s later; sets close together share one pair. Measured
/// 2026-12-15 to 2026-12-20: up to 3.5 s later when All Zone Stereo starts and up to 5.31 s when
/// the main zone is switched on. No line before the 98 says what caused it, so a 98 is taken only
/// when no other limit follows within this time.
const WRONG_VOLUME_LIMIT_HOLD: Duration = Duration::from_secs(6);
/// How long after the main zone went off the receiver is asked whether All Zone Stereo ended,
/// unless it said so by then: `MNZST OFF` came 0.83 s after `ZMOFF` (X3800H, 2026-12-20).
const ALL_ZONE_STEREO_SETTLE: Duration = Duration::from_secs(1);
const SPEAKER_SETUP_AREA: &str = "speakers";
/// The Web Control distances page: unit and present speakers.
const SPEAKER_DISTANCES_KIND: u16 = 4;
/// Callers wait for room instead of piling up requests without bound.
const REQUEST_CHANNEL_CAPACITY: usize = 64;
/// Longer than the gap between the changes of a stepped menu selection (the next step's echo
/// comes 1.04-1.21 s after its send), so the read follows the last step only.
const AVAILABILITY_DEBOUNCE: Duration = Duration::from_secs(2);
/// Several lines tell one change; the menu masks were right at the first read after the echo of a
/// sound mode or Dirac set (X3800H, 2026-12-24), so this only gathers those lines. For a new signal
/// that was not measured, so they are asked for once more after `AVAILABILITY_DEBOUNCE`.
const MENU_MASK_DEBOUNCE: Duration = Duration::from_millis(300);
/// One second after the receiver found the headphones its UPnP service said so too (X3800H,
/// 2026-12-26).
const HEADPHONES_SETTLE: Duration = Duration::from_secs(2);
/// The new `OPINFASP` came 6.5 s and 7.0 s after the echo of a speaker preset switch (X3800H,
/// 2026-10-28); in two other recordings it did not come by itself.
const PRESET_SPEAKER_DIGITS_SETTLE: Duration = Duration::from_secs(10);
/// After a switch to TV the receiver still answered the old resolution 0.5 s after `SITV` and the
/// new one after 1.5 s (2026-11-14); it never sends the resolution itself.
const RESOLUTION_SETTLE: Duration = Duration::from_secs(3);
/// Between two titles of a music server the receiver answered an empty channel layout and the right
/// one 1.3 s later (X3800H, 2027-01-02).
const CHANNEL_LAYOUT_SETTLE: Duration = Duration::from_secs(2);
/// A HEOS connection that lasted this long worked; one that ends sooner each time is opened after
/// longer and longer pauses.
const HEOS_SETTLED: Duration = Duration::from_secs(60);
/// HEOS repeats its events; the same failure this soon after is told as one.
const SAME_FAILURE: Duration = Duration::from_secs(10);
/// A source or preset change reports its source and Dirac lines over up to 2 s; one read after a
/// pause in them is enough, and the list answered right even 0.1 s after a change (2026-12-17).
const DIRAC_LIST_DEBOUNCE: Duration = Duration::from_millis(500);
/// The receiver reported a new source's Dirac slot up to 1.6 s after the source (2026-12-15 to
/// 2026-12-17); asked earlier, it could still answer the old source's.
const DIRAC_SLOT_SETTLE: Duration = Duration::from_secs(2);
/// A picture change within one source sends no line and changes no channel (probe 2026-11-15:
/// none in 180 s while the player switched 4K60 and 1080p60), so the resolution is asked again.
const RESOLUTION_POLL: Duration = Duration::from_secs(10);
/// The least gap between two HDMI read rounds, so a burst of triggers (source switches, the TV
/// turned off and on) runs at most one more round.
const HDMI_REREAD: Duration = Duration::from_secs(2);
/// A model without the HDMI queries answers none; a receiver that was only busy gets another round.
const HDMI_RETRY: Duration = Duration::from_secs(10 * 60);
/// HEOS controls its streaming module, not what the receiver plays: off the HEOS source a
/// command would act unheard.
pub const NOT_ON_HEOS_SOURCE: &str = "the main zone does not play the HEOS source";
/// An artist or folder that only opens: HEOS has no play request for it.
const ENTRY_ONLY_OPENS: &str = "this entry only opens, it cannot be played";

fn page_of(answer: BrowseAnswer) -> Result<BrowsePage, Error> {
    match answer {
        BrowseAnswer::Page(page) => Ok(page),
        other => Err(unexpected(other)),
    }
}

fn unexpected(answer: BrowseAnswer) -> Error {
    Error::Malformed(format!("unexpected HEOS browse answer: {answer:?}"))
}

/// What subscribers receive. A subscriber that mirrors the state from events must drop its
/// mirror on `StateReset`: values the new connection does not report again (push-only channel
/// volumes, slots or sources the device no longer has, the identity) produce no `Changed` event
/// that would overwrite them. The snapshot holds the reset state when the event arrives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Changed(Changed),
    Connection(ConnectionState),
    UnrecognisedLine(String),
    /// Published at the start of every synchronisation, before its `Changed` events.
    StateReset,
    /// `Snapshot::speaker_map_expected` changed outside a synchronisation.
    SpeakerMapExpected(bool),
    /// An HDMI read round ended, `Snapshot::hdmi_read` is updated. Published after every round:
    /// a round that finds the same values publishes no `Changed`.
    HdmiRead,
    /// The receiver itself reported the Dirac slot after the main zone's source changed, also
    /// one equal to the slot before, which publishes no `Changed`: the new source's slot is known.
    DiracSlotReported,
    /// HEOS stopped playing on the HEOS source, with its own words for the reason if it gave one.
    /// The same reason counts once within `SAME_FAILURE`.
    PlaybackFailed {
        reason: Option<String>,
    },
}

/// A command the receiver carried out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Confirmation {
    /// The Telnet line of the command; for coalesced callers the line actually sent.
    pub line: String,
    /// From sending to the confirming line; zero when nothing was sent.
    pub latency: Duration,
    /// False when the value was already current and nothing went out; true when the line was
    /// sent and confirmed, or, for a command the receiver never answers, written.
    pub sent: bool,
}

/// The Telnet lists `read_input_setup` asks for.
pub const SOURCE_SETUP_LISTS: [QueryTarget; 8] = [
    QueryTarget::SourceNames,
    QueryTarget::SourceUsage,
    QueryTarget::SourceConnectors(ConnectorKind::Hdmi),
    QueryTarget::SourceConnectors(ConnectorKind::Digital),
    QueryTarget::SourceConnectors(ConnectorKind::Analog),
    QueryTarget::SourceInputModes,
    QueryTarget::SourceLevels,
    QueryTarget::SetupValues(SetupQuery::AnalogVideoInputs),
];

/// Read after going online. All Zone Stereo comes last, because its answer repeats the sound mode
/// and the tone values.
const ONLINE_SETUP_VALUES: [SetupQuery; 15] = [
    SetupQuery::Zone2Volume,
    SetupQuery::MainVolume,
    SetupQuery::AutoLipSync,
    SetupQuery::AutoLipSyncX3600h,
    SetupQuery::EqualizerSpeakers,
    SetupQuery::VideoSelect,
    SetupQuery::VideoSelectInputs,
    SetupQuery::HdmiControl,
    SetupQuery::OnScreenDisplay,
    SetupQuery::TriggerOutput,
    SetupQuery::TriggerAssignments,
    SetupQuery::MenuLanguage,
    SetupQuery::TimeZone,
    SetupQuery::NetworkControl,
    SetupQuery::AllZoneStereo,
];

/// Read with the speaker setup only.
const SPEAKER_SETUP_VALUES: [SetupQuery; 9] = [
    SetupQuery::LfeLowPass,
    SetupQuery::SubwooferOutput,
    SetupQuery::SubwooferOutputX3600h,
    SetupQuery::LfeDistribution,
    SetupQuery::BassExtraction,
    SetupQuery::SpeakerOutputs,
    SetupQuery::AmplifierAssignment,
    SetupQuery::DolbySpeakerDistance,
    SetupQuery::EqualizerCurves,
];

/// Whether `kind` belongs to the speaker setup read.
pub fn is_speaker_setup_value(kind: SetupValueKind) -> bool {
    SPEAKER_SETUP_VALUES.iter().any(|query| query.reads(kind))
}

/// The answer to `read_input_setup`; the values themselves are in the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputSetupRead {
    pub page: Option<InputSetupPage>,
    /// The lists the receiver answered in this read. A value of another list is the one known
    /// before the read, which may be out of date.
    pub answered: Vec<QueryTarget>,
}

/// The answer to `read_speaker_setup`; the values themselves are in the snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeakerSetupRead {
    /// `None` without the distances page: no unit and no list of present speakers.
    pub layout: Option<SpeakerLayout>,
    /// The lists the receiver answered in this read, as in `InputSetupRead`.
    pub answered: Vec<QueryTarget>,
}

/// The connection lives here, not in `ReceiverState`, because `ConnectionState` is a core type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub connection: ConnectionState,
    pub state: ReceiverState,
    /// What the receiver reported about itself in `Deviceinfo.xml` (zone count, Dirac,
    /// Audyssey), so applications can hide controls the model lacks. `None` until that read
    /// succeeded on the current connection. Its `maximum_volume` stays `None`; the live limit
    /// is `state.maximum_volume`.
    pub capabilities: Option<Capabilities>,
    /// The speaker map is still to come on this connection: from the start until its first read
    /// ends, with a map, a failure or the answer that the model has none. Lets an application
    /// keep room for the grids instead of adding them when they arrive.
    pub speaker_map_expected: bool,
    /// Values are still to be asked for on this connection: from the start until every question
    /// that follows going online was answered or ran out of time, as long as nobody wants the
    /// details (`ReceiverHandle::want_details`), and as long as the model is not known, whose own
    /// values are not asked for before. A value missing until then may still come. Ends without an
    /// event, like `dirac_slot_awaited`. Never set for `Startup::Commands`.
    pub details_expected: bool,
    /// How the HDMI read rounds of this connection went; the values are in `state.hdmi`.
    pub hdmi_read: HdmiRead,
    /// The main zone changed its source and neither the receiver nor its list has told the new
    /// source's Dirac slot since, so a speaker setup write would land in an unknown setup. Set
    /// only while the receiver can be asked for the slot; ends with its answer, a list row or
    /// the connection. Applications follow this mark: one derived again from the state after
    /// missed events would wait for a slot nobody asks for any more.
    pub dirac_slot_awaited: bool,
}

impl Snapshot {
    /// Whether power, volume, mute and source of `zone` can be set: always while online, and
    /// during the first round of queries as soon as the zone's power and volume are read. The
    /// round takes seconds, and a remote control must not.
    pub fn takes_basic_commands(&self, zone: Zone) -> bool {
        let zone_state = match zone {
            Zone::Main => &self.state.main,
            Zone::Zone2 => &self.state.zone2,
        };
        // Both are forgotten when a connection starts, so a known value belongs to this one.
        let is_read = zone_state.power.is_some() && zone_state.volume.is_some();
        match self.connection {
            ConnectionState::Online => true,
            ConnectionState::Synchronising => is_read,
            _ => false,
        }
    }
}

/// The zone a command of `Snapshot::takes_basic_commands` is for; `None` for every other command.
/// The queries are the ones asked before a set whose old value is not read yet.
fn basic_command_zone(command: &Command) -> Option<Zone> {
    match *command {
        Command::ZonePower { zone, .. }
        | Command::SetVolume { zone, .. }
        | Command::StepVolume { zone, .. }
        | Command::Mute { zone, .. }
        | Command::SelectSource { zone, .. }
        | Command::Query(QueryTarget::Mute(zone)) => Some(zone),
        Command::Query(QueryTarget::MainSource) => Some(Zone::Main),
        Command::Query(QueryTarget::Zone2) => Some(Zone::Zone2),
        _ => None,
    }
}

/// Ports other than the receiver's fixed ones exist only for the simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DevicePorts {
    pub telnet: u16,
    pub device_info: u16,
    /// First Web Control candidate, plain HTTP.
    pub web_control_http: u16,
    /// Second Web Control candidate, HTTPS with a self-signed certificate.
    pub web_control_https: u16,
    pub dirac: u16,
    pub heos: u16,
    /// The streaming module's UPnP services.
    pub upnp: u16,
}

impl Default for DevicePorts {
    fn default() -> Self {
        Self {
            telnet: TELNET_PORT,
            device_info: DEVICE_INFO_PORT,
            web_control_http: WEB_CONTROL_HTTP_PORT,
            web_control_https: WEB_CONTROL_HTTPS_PORT,
            dirac: DIRAC_PORT,
            heos: HEOS_PORT,
            upnp: UPNP_PORT,
        }
    }
}

/// How much state the actor reads after connecting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// Reads the whole state (the synchronisation round, filtered by the capabilities) and then
    /// the speaker map and the other reads after going online; for long-running applications.
    Full,
    /// Like `Full`, but what a person looks for first is asked for before the device info, which can
    /// take a second or more, has told the model; for an application that shows every value as it
    /// arrives.
    FullEarly,
    /// Reads only power and the volume of each zone and never the speaker map, so a one-shot
    /// command goes out after a few round trips instead of the full synchronisation. The
    /// snapshot stays sparse: a command whose value is unknown is sent rather than skipped. It
    /// never follows HEOS, so media and playback stay empty even on the HEOS source; playback
    /// commands use a HEOS connection of their own.
    Commands,
}

pub struct Receiver;

impl Receiver {
    /// Starts the actor on the current tokio runtime; it connects right away.
    pub fn spawn(device: DeviceConfiguration) -> ReceiverHandle {
        Self::spawn_with(device, Startup::Full)
    }

    /// Like `spawn`, with the choice of how much state to read after connecting.
    pub fn spawn_with(device: DeviceConfiguration, startup: Startup) -> ReceiverHandle {
        Self::spawn_at(device, DevicePorts::default(), startup)
    }

    #[cfg(feature = "test-support")]
    pub fn spawn_with_ports(device: DeviceConfiguration, ports: DevicePorts) -> ReceiverHandle {
        Self::spawn_at(device, ports, Startup::Full)
    }

    #[cfg(feature = "test-support")]
    pub fn spawn_with_ports_and_startup(
        device: DeviceConfiguration,
        ports: DevicePorts,
        startup: Startup,
    ) -> ReceiverHandle {
        Self::spawn_at(device, ports, startup)
    }

    fn spawn_at(
        device: DeviceConfiguration,
        ports: DevicePorts,
        startup: Startup,
    ) -> ReceiverHandle {
        let (requests, request_receiver) = mpsc::channel(REQUEST_CHANNEL_CAPACITY);
        let (events, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let (snapshot, snapshot_receiver) = watch::channel(Snapshot {
            connection: ConnectionState::Disconnected,
            state: ReceiverState::default(),
            capabilities: None,
            speaker_map_expected: startup != Startup::Commands,
            details_expected: startup != Startup::Commands,
            hdmi_read: HdmiRead::default(),
            dirac_slot_awaited: false,
        });
        let (queue_load, queue_load_receiver) = watch::channel(QueueLoad::Empty);
        let (details_wanted, details_wanted_receiver) = watch::channel(true);
        let (published_capabilities, capabilities_receiver) = watch::channel(None);
        let auxiliary = Arc::new(Auxiliary::new(
            &device,
            ports,
            queue_load_receiver,
            capabilities_receiver,
        ));
        let span = tracing::info_span!("receiver", name = %device.name);
        let actor = Actor {
            startup,
            host: device.host,
            ports,
            auxiliary: Arc::clone(&auxiliary),
            queue_load,
            published_capabilities,
            heos_session: None,
            heos_retry_at: None,
            heos_failures: 0,
            heos_started_at: None,
            told_playback_failures: Vec::new(),
            resolution_read_at: None,
            channel_layout_read_at: None,
            dirac_list_due: None,
            speaker_digits_due: None,
            dirac_slot_from_list: false,
            dirac_slot_awaited: false,
            dirac_slot_query_due: None,
            all_zone_stereo_query_due: None,
            requests: request_receiver,
            events: events.clone(),
            snapshot,
            machine: ConnectionMachine::new(),
            queue: CommandQueue::new(Instant::now()),
            queued_replies: HashMap::new(),
            confirmations: Confirmations::default(),
            synchronisation: None,
            asked_ahead: AskedAhead::default(),
            first_round_outdated: false,
            capabilities: None,
            device_info_retry_at: None,
            device_info_failures: 0,
            next_ticket: 0,
            reader: None,
            writer: None,
            connecting: None,
            device_info_read: None,
            volume_display_read: None,
            speaker_map_read: None,
            hdmi_page_read: None,
            hdmi_page_outputs: BTreeSet::new(),
            hdmi_page_answers_for: BTreeSet::new(),
            hdmi_patience: HashMap::new(),
            web_control_patience: Patience::default(),
            app_command_patience: Patience::default(),
            audyssey_read: None,
            availability_read: None,
            services_read: None,
            names_read: None,
            headphones_read: None,
            headphones_due: None,
            headphones_again_due: None,
            headphones_answered: false,
            held_volume_limit: None,
            availability_due: None,
            menu_masks_due: None,
            menu_masks_again_due: None,
            told_during_availability_read: BTreeMap::new(),
            menu_mask_tickets: BTreeSet::new(),
            speaker_map_outdated: false,
            speaker_map_unsupported: false,
            hdmi_reads: HdmiReads::default(),
            setup_rereads: SetupRereads::default(),
            details_wanted: details_wanted_receiver,
            details: Details::Withheld,
            switched_off: SwitchedOff::default(),
        };
        tokio::spawn(actor.run().instrument(span));
        ReceiverHandle {
            requests,
            asked: Arc::default(),
            events,
            snapshot: snapshot_receiver,
            details_wanted,
            auxiliary,
        }
    }
}

#[derive(Clone)]
pub struct ReceiverHandle {
    requests: mpsc::Sender<Request>,
    /// Numbers the commands in the order they are asked for; one that reads its value first
    /// reaches the actor later than one asked for after it.
    asked: Arc<AtomicU64>,
    events: broadcast::Sender<Event>,
    snapshot: watch::Receiver<Snapshot>,
    details_wanted: watch::Sender<bool>,
    auxiliary: Arc<Auxiliary>,
}

impl ReceiverHandle {
    /// Queues `command` and waits until the receiver confirmed it or its confirmation deadline
    /// passed (1 s; 3 s for source and quick select in either zone, zone 2 power-on, sound mode
    /// commands, All Zone Stereo, speaker setup lists, the speaker preset and the on-screen menu
    /// set). A menu key, which the receiver never answers, resolves once written. A source or
    /// speaker preset without an echo is asked about, and the receiver's answer decides
    /// (`SWITCH_ANSWER_DEADLINE`). Fails at once while the receiver is not online; power, volume,
    /// mute and source go out earlier, see `Snapshot::takes_basic_commands`. A set whose
    /// value the receiver has not reported yet (the command startup reads only power and volume)
    /// reads that value first: the receiver sends no echo for a value it already has, so the set
    /// could only end unconfirmed. A set the receiver does not echo (`Command::query_after`) is
    /// followed by that query.
    ///
    /// A volume change goes out only while it stays within the quiet limit, checked against the
    /// state when its turn comes (`Error::QuietLimit`); `send_allowing_loud` lifts the limit.
    #[must_use = "a command can be refused or stay unconfirmed"]
    pub async fn send(&self, command: Command) -> Result<Confirmation, Error> {
        self.send_as_permitted(command, false).await
    }

    /// `send` without the quiet limit, for a caller the user allowed loud volumes.
    #[must_use = "a command can be refused or stay unconfirmed"]
    pub async fn send_allowing_loud(&self, command: Command) -> Result<Confirmation, Error> {
        self.send_as_permitted(command, true).await
    }

    async fn send_as_permitted(&self, command: Command, loud: bool) -> Result<Confirmation, Error> {
        let asked_at = self.next_place();
        let unread = unread_value_query(&self.snapshot.borrow().state, &command);
        if let Some(query) = unread {
            self.read_before_set(query, asked_at).await?;
        }
        let Some(after) = command.query_after() else {
            return self.request(command, asked_at, loud).await;
        };
        // Queued behind the set, the query's answer carries the line that confirms the set
        // where the receiver sends no echo of its own.
        let set = self.submit(command, asked_at, loud).await?;
        let query = self.submit(Command::Query(after), asked_at, false).await?;
        let (set, _) = tokio::join!(set, query);
        set.map_err(|_| Error::Shutdown)?
    }

    /// A read the receiver leaves unanswered or the model does not offer leaves the value
    /// unknown; the set then goes out and its own checks decide.
    async fn read_before_set(&self, query: QueryTarget, asked_at: u64) -> Result<(), Error> {
        match self.request(Command::Query(query), asked_at, false).await {
            Ok(_) | Err(Error::Unconfirmed { .. } | Error::Unsupported(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn next_place(&self) -> u64 {
        self.asked.fetch_add(1, Ordering::Relaxed)
    }

    async fn request(
        &self,
        command: Command,
        asked_at: u64,
        loud: bool,
    ) -> Result<Confirmation, Error> {
        let answer = self.submit(command, asked_at, loud).await?;
        answer.await.map_err(|_| Error::Shutdown)?
    }

    /// Queues `command` and hands back where its answer arrives.
    async fn submit(
        &self,
        command: Command,
        asked_at: u64,
        loud: bool,
    ) -> Result<oneshot::Receiver<Result<Confirmation, Error>>, Error> {
        let (reply, answer) = oneshot::channel();
        self.requests
            .send(Request::Command {
                command,
                asked_at,
                loud,
                reply,
            })
            .await
            .map_err(|_| Error::Shutdown)?;
        Ok(answer)
    }

    /// Makes the entry `name` of `category` in the receiver's sound mode menu active: a direct
    /// set for the basic modes, otherwise one Web Control request (confirmed when the Telnet
    /// menu names the entry active). When that fails, the category selector and single steps,
    /// each confirmed and followed by a fresh menu before the next decision. Waits for the menu
    /// first when the one there is older than the sound mode. Sends nothing when the entry is
    /// already active. Fails early when the receiver comes back to a mode it had
    /// before (its own step order did not lead to the entry). One selection at a time per
    /// receiver: two at once would take each other's answers as confirmation.
    pub async fn select_sound_mode_entry(
        &self,
        category: KnownSoundModeCategory,
        name: &str,
    ) -> Result<(), Error> {
        let target = Target {
            category,
            name: name.to_owned(),
        };
        let menu_now = || {
            self.snapshot()
                .state
                .audio
                .sound_mode_menu
                .unwrap_or_default()
        };
        self.await_menu_of_sound_mode().await?;
        if needs_web_or_steps(&menu_now(), &target) {
            match self.select_over_web_control(&target).await {
                Ok(true) => return Ok(()),
                Ok(false) => {
                    tracing::debug!("Web Control sound mode set not confirmed; stepping instead");
                }
                Err(error) => {
                    tracing::debug!(%error, "Web Control sound mode set failed; stepping instead");
                }
            }
        }
        let limit = step_limit(&menu_now());
        let mut visited = Vec::new();
        loop {
            let menu = menu_now();
            match next_command(&menu, &target, &visited, limit) {
                Next::Done => return Ok(()),
                Next::Fail(failure) => {
                    return Err(Error::SoundModeEntryNotReached(failure.to_string()));
                }
                Next::Send(command) => {
                    visited.extend(active_entry(&menu));
                    let mut events = self.subscribe();
                    self.send(command).await?;
                    if !wait_for_menu(&mut events, visited.last()).await {
                        self.send(Command::Query(QueryTarget::SoundModeMenu))
                            .await?;
                    }
                }
            }
        }
    }

    async fn await_menu_of_sound_mode(&self) -> Result<(), Error> {
        let mut events = self.subscribe();
        let audio = self.snapshot().state.audio;
        let menu = audio.sound_mode_menu.unwrap_or_default();
        if menu_matches_sound_mode(&menu, audio.sound_mode.as_ref()) {
            return Ok(());
        }
        if !wait_for_menu(&mut events, active_entry(&menu).as_ref()).await {
            self.read_sound_mode_menu().await?;
        }
        Ok(())
    }

    /// True once the Telnet menu names the target active after the Web Control request.
    async fn select_over_web_control(&self, target: &Target) -> Result<bool, Error> {
        let mut events = self.subscribe();
        let is_online = || self.snapshot().connection == ConnectionState::Online;
        self.auxiliary
            .select_web_sound_mode(target.category, &target.name, is_online)
            .await?;
        Ok(wait_for_active(&mut events, target).await)
    }

    /// Reads the sound mode menu into the snapshot now and waits for it; after going online it
    /// is read in the background. A receiver that answers nothing, as models without the menu
    /// do, is no error: the snapshot then has no menu entries.
    pub async fn read_sound_mode_menu(&self) -> Result<(), Error> {
        match self.send(Command::Query(QueryTarget::SoundModeMenu)).await {
            Ok(_) | Err(Error::Unconfirmed { .. }) => Ok(()),
            Err(other) => Err(other),
        }
    }

    /// Queries every sound detail; a detail the model does not answer is no error.
    pub async fn read_sound_details(&self) -> Result<(), Error> {
        self.query_all(SoundDetailKind::ALL.map(QueryTarget::SoundDetail))
            .await?;
        Ok(())
    }

    /// Sends every query at once and waits for all of them: awaited one by one, a model without
    /// answers cost one confirmation deadline per query (about 24 s for 22 sound details). A query
    /// the model does not answer is no error, and one it cannot take (zone 2 on a one-zone
    /// model) is not sent, as in the round after going online. Returns the queries the receiver
    /// answered.
    async fn query_all(
        &self,
        targets: impl IntoIterator<Item = QueryTarget>,
    ) -> Result<Vec<QueryTarget>, Error> {
        let capabilities = self.snapshot().capabilities;
        let mut queries = tokio::task::JoinSet::new();
        for target in targets {
            let command = Command::Query(target);
            if encode(&command, capabilities.as_ref()).is_err() {
                continue;
            }
            let handle = self.clone();
            queries.spawn(async move { (target, handle.send(command).await) });
        }
        let mut answered = Vec::new();
        while let Some(joined) = queries.join_next().await {
            let (target, result) = joined.map_err(|error| Error::Connection(error.to_string()))?;
            match result {
                Ok(_) => answered.push(target),
                Err(Error::Unconfirmed { .. }) => {}
                Err(other) => return Err(other),
            }
        }
        Ok(answered)
    }

    /// Changes from now on; see `Event::StateReset` for mirroring the state from events.
    pub fn subscribe(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.borrow().clone()
    }

    /// One Web Control `/ajax` setup page (`area`, `type=kind`) with its raw codes. The Web
    /// Control address is detected on the first read. Auxiliary reads of one receiver run one
    /// at a time and only while no Telnet command is ready to be sent. A page the model does not
    /// offer is `Error::Unsupported`.
    pub async fn read_setup(&self, area: &str, kind: u16) -> Result<XmlElement, Error> {
        self.auxiliary.read_setup(area, kind).await
    }

    /// What the receiver prints about one area on its own overview of every setup value, in its
    /// menu language. Read like `read_setup`; a page the model does not offer is
    /// `Error::Unsupported`. The page can hold network addresses and the HEOS account.
    pub async fn read_overview(&self, area: OverviewArea) -> Result<OverviewPage, Error> {
        self.auxiliary.read_overview(area).await
    }

    /// Queries every device detail and the setup values read after going online; one the model
    /// does not answer is no error. The Bluetooth output has no query of its own: `BTTX ?`
    /// answers it too.
    pub async fn read_device_details(&self) -> Result<(), Error> {
        let kinds = DeviceDetailKind::ALL
            .into_iter()
            .filter(|kind| kind.query().is_some());
        let setup_values = ONLINE_SETUP_VALUES.map(QueryTarget::SetupValues);
        self.query_all(kinds.map(QueryTarget::DeviceDetail).chain(setup_values))
            .await?;
        Ok(())
    }

    /// Queries every zone 2 setting; a setting the model does not answer is no error, and a
    /// one-zone model is not asked.
    pub async fn read_zone2_settings(&self) -> Result<(), Error> {
        self.query_all(Zone2SettingKind::ALL.map(QueryTarget::Zone2Setting))
            .await?;
        Ok(())
    }

    /// Queries the speaker setup and reads the Web Control distances page for the unit and the
    /// present speakers; no layout when that page cannot be read (unreachable, older model),
    /// the Telnet values arrive either way.
    pub async fn read_speaker_setup(&self) -> Result<SpeakerSetupRead, Error> {
        let lists = SpeakerSetupKind::ALL.map(QueryTarget::SpeakerSetup);
        let setup_values = SPEAKER_SETUP_VALUES.map(QueryTarget::SetupValues);
        let answered = self
            .query_all(lists.into_iter().chain(setup_values))
            .await?;
        let layout = match self
            .read_setup(SPEAKER_SETUP_AREA, SPEAKER_DISTANCES_KIND)
            .await
        {
            Ok(page) => parse_speaker_layout(&page),
            Err(error) => {
                tracing::debug!(%error, "speaker distances page not read");
                None
            }
        };
        Ok(SpeakerSetupRead { layout, answered })
    }

    /// Asks which speakers a curve of the graphic EQ is set for and then for the curve of each:
    /// what the receiver tells for a pair or all may be one speaker's only. Returns the queries it
    /// answered; the curves of an unanswered list are the ones known before.
    pub async fn read_graphic_eq(&self) -> Result<Vec<QueryTarget>, Error> {
        let speakers = QueryTarget::SetupValues(SetupQuery::EqualizerSpeakers);
        let mut answered = self.query_all([speakers]).await?;
        if answered.is_empty() {
            return Ok(answered);
        }
        let curves = QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach);
        answered.extend(self.query_all([curves]).await?);
        Ok(answered)
    }

    /// Brings every speaker of `wanted` to its curve, one set after another, each sent once the one
    /// before is confirmed. Returns whether anything had to be sent. The first set that fails ends
    /// it, and so does a switch of what the curves belong to: the others would land elsewhere.
    pub async fn set_equalizer_curves(&self, wanted: &SpeakerCurves) -> Result<bool, Error> {
        let before = self.snapshot().state;
        let place = EqualizerPlace::of(&before);
        let mut was_sent = false;
        for set in wanted.sets_from(&before) {
            if EqualizerPlace::of(&self.snapshot.borrow().state) != place {
                let command = set.telnet();
                return Err(Error::Unconfirmed { command });
            }
            let set = self.send(Command::SetEqualizerCurve(set)).await?;
            was_sent |= set.sent;
        }
        Ok(was_sent)
    }

    /// Reads the limits, HDCP and 4K/8K formats of the HDMI inputs and their last tests into the
    /// snapshot; for the window of the HDMI diagnostics. Returns the queries the receiver
    /// answered; a model without these lists is asked for none of them.
    pub async fn read_hdmi_diagnostics(&self) -> Result<Vec<QueryTarget>, Error> {
        if !offers_hdmi_diagnostics(self.snapshot.borrow().capabilities.as_ref()) {
            return Ok(Vec::new());
        }
        let lists = HdmiList::ALL.map(|list| QueryTarget::SetupValues(list.setup_query()));
        let of_the_card = [QueryTarget::SourceSignalFormats, QueryTarget::SourceHdcp];
        self.query_all(lists.into_iter().chain(of_the_card)).await
    }

    /// Runs one of the receiver's own HDMI tests on the source playing and waits for its result;
    /// picture and sound can drop out meanwhile. Refused (`Error::HdmiTestRefused`) as
    /// `check_hdmi_test` tells and while another test runs. A test once started is always ended
    /// at the receiver, also when its caller goes away.
    pub async fn run_hdmi_test(&self, test: HdmiTest) -> Result<HdmiTestRun, Error> {
        let auxiliary = Arc::clone(&self.auxiliary);
        let snapshot = self.snapshot.clone();
        let test = tokio::spawn(async move { auxiliary.run_hdmi_test(test, &snapshot).await });
        test.await.map_err(|_| Error::Shutdown)?
    }

    /// The source setup: every Telnet source list, then the Web Control Inputs pages for what
    /// Telnet does not tell. A page that cannot be read (older model, unreachable) leaves
    /// `page` empty; the Telnet values arrive either way.
    pub async fn read_input_setup(&self) -> Result<InputSetupRead, Error> {
        let answered = self.query_all(SOURCE_SETUP_LISTS).await?;
        let page = match self.auxiliary.read_input_pages().await {
            Ok(page) => Some(page),
            Err(error) => {
                tracing::debug!(%error, "inputs pages not read");
                None
            }
        };
        Ok(InputSetupRead { page, answered })
    }

    /// Sends the receiver's own reset of the source assignment or names (Web Control), then
    /// reads the lists it changes again.
    pub async fn set_input_defaults(&self, defaults: InputDefaults) -> Result<(), Error> {
        // It goes out over HTTP, which can still answer while Telnet is gone; the reset is a
        // write like any other and needs the receiver online.
        let is_online = || self.snapshot().connection == ConnectionState::Online;
        if !is_online() {
            return Err(Error::Connection(NOT_ONLINE.to_owned()));
        }
        self.auxiliary
            .set_input_defaults(defaults, is_online)
            .await?;
        let lists = match defaults {
            InputDefaults::Names => vec![QueryTarget::SourceNames],
            InputDefaults::Assignment => vec![
                QueryTarget::SourceConnectors(ConnectorKind::Hdmi),
                QueryTarget::SourceConnectors(ConnectorKind::Digital),
                QueryTarget::SourceConnectors(ConnectorKind::Analog),
                QueryTarget::SourceInputModes,
            ],
        };
        self.query_all(lists).await?;
        Ok(())
    }

    /// AirPlay, Spotify Connect and the locks, read now (after going online they are read in
    /// the background once per connection).
    pub async fn read_device_services(&self) -> Result<DeviceServices, Error> {
        self.auxiliary.read_device_services().await
    }

    /// Zone and quick select names, read now over AppCommand; the snapshot keeps its own copy.
    pub async fn read_receiver_names(&self) -> Result<ReceiverNames, Error> {
        self.auxiliary.read_receiver_names().await
    }

    /// Whether each sound detail applies in the current mode, read now. After going online it
    /// is read in the background once the detail queries of `ask_for_details` have
    /// left the queue. A kind missing from the map is unknown.
    pub async fn read_sound_detail_availability(
        &self,
    ) -> Result<BTreeMap<SoundDetailKind, Availability>, Error> {
        self.auxiliary.read_sound_detail_availability().await
    }

    /// `Error::Unsupported` on models without Dirac Live and while the capabilities are not
    /// yet known.
    pub async fn read_dirac_slots(&self) -> Result<Vec<DiracSlot>, Error> {
        self.auxiliary.read_dirac_slots().await
    }

    /// The answers to the named AppCommand `Get…` commands, one element per command. Any
    /// other name is `Error::Unsupported` and nothing is sent.
    pub async fn read_app_command(&self, commands: &[&str]) -> Result<Vec<XmlElement>, Error> {
        self.auxiliary.read_app_command(commands).await
    }

    /// HEOS now playing; `None` while the main zone plays no HEOS source, because HEOS
    /// describes its streaming module, not what the receiver plays.
    pub async fn read_now_playing(&self) -> Result<Option<NowPlaying>, Error> {
        let snapshot = self.snapshot();
        if !is_heos_source(snapshot.state.main.source.as_ref()) {
            return Ok(None);
        }
        // The actor's session keeps the snapshot current; a second connection adds nothing.
        if self.auxiliary.following_media() {
            return Ok(snapshot.state.media);
        }
        self.auxiliary.read_now_playing().await
    }

    /// Plays, pauses, stops, skips or sets the play mode of the HEOS source; confirmed by the
    /// HEOS reply. Refused while the main zone plays another source, because HEOS controls its
    /// streaming module, not what the receiver plays; the command startup has not read the
    /// source, so it is read first.
    pub async fn control_playback(&self, command: PlaybackCommand) -> Result<(), Error> {
        self.require_heos_source().await?;
        self.unless_source_left(self.auxiliary.control_playback(command).await)
    }

    /// Jumps to `position` in the title `HeosPlayback::title_revision` names, at most to its end
    /// and in whole seconds; the playback then shows the target until HEOS tells the new place.
    /// Refused off the HEOS source like `control_playback`, and with `Error::Unsupported` where
    /// `HeosPlayback::can_seek` is not set. `Error::Superseded` when that title or the HEOS source
    /// is gone.
    pub async fn seek(&self, position: Duration, title_revision: u64) -> Result<(), Error> {
        self.require_heos_source().await?;
        self.unless_source_left(self.auxiliary.seek(position, title_revision).await)
    }

    /// Another source chosen under a request for the HEOS source is no failure of HEOS.
    fn unless_source_left<T>(&self, result: Result<T, Error>) -> Result<T, Error> {
        // Unknown again after a lost connection, which is an error to tell.
        let left_heos = || {
            let source = self.snapshot().state.main.source;
            source.is_some_and(|source| !is_heos_source(Some(&source)))
        };
        match result {
            Err(error) if is_session_end(&error) && left_heos() => Err(Error::Superseded),
            result => result,
        }
    }

    /// Plays, removes or moves a queue entry, clears the queue or saves it as a playlist;
    /// refused off the HEOS source like `control_playback`. Answers with the queue revision
    /// the snapshot reaches once it shows the edit, or shows the queue stale when HEOS refused
    /// the read after it (0 when no session follows the queue). With `seen_revision`, an edit
    /// is refused with `Error::QueueChanged` unless a session follows the queue and
    /// its `queue_content_revision` is still that one and it is not stale; `None` checks nothing.
    pub async fn control_queue(
        &self,
        command: QueueCommand,
        seen_revision: Option<u64>,
    ) -> Result<u64, Error> {
        self.require_heos_source().await?;
        self.unless_source_left(self.auxiliary.control_queue(command, seen_revision).await)
    }

    /// Reads the next page of the queue into the snapshot, or a stale queue again from its
    /// start; answers with the revision that shows it. Only while a session follows the HEOS
    /// source.
    pub async fn extend_queue(&self) -> Result<u64, Error> {
        self.auxiliary.extend_queue().await
    }

    /// Every entry of the HEOS queue; works on any source, like `read_library`.
    pub async fn read_queue(&self) -> Result<Vec<QueueEntry>, Error> {
        self.auxiliary.read_queue().await
    }

    /// One page of a library section, read when asked: HEOS sends no event when it changes.
    /// Works on any source.
    pub async fn read_library(&self, section: LibrarySection) -> Result<LibraryPage, Error> {
        self.auxiliary.read_library(section).await
    }

    /// Starts a favourite, history entry or playlist; refused off the HEOS source like
    /// `control_playback`, and with `Error::FavouriteMoved` when the favourite's place holds
    /// another one now.
    pub async fn play_library_item(&self, item: &LibraryItem) -> Result<(), Error> {
        self.require_heos_source().await?;
        let request = LibraryRequest::Play(item.clone());
        self.auxiliary.send_library(request).await
    }

    /// Switches the main zone to the HEOS source and plays `item` once the receiver confirmed
    /// the switch; an unconfirmed switch plays nothing, and neither does a favourite whose place
    /// holds another one now, which is checked before switching too.
    pub async fn select_source_and_play(&self, item: &LibraryItem) -> Result<(), Error> {
        if let Some(place) = item.ids.preset {
            let favourites = self.read_library(LibrarySection::Favourites).await?;
            require_favourite_in_place(&favourites, item, place)?;
        }
        let switch = Command::SelectSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::Network),
        };
        self.send(switch).await?;
        self.play_library_item(item).await
    }

    /// Saves the station playing now as a favourite; HEOS knows only what it plays itself.
    pub async fn add_favourite(&self) -> Result<(), Error> {
        self.require_heos_source().await?;
        self.auxiliary
            .send_library(LibraryRequest::AddFavourite)
            .await
    }

    /// HEOS removes a favourite by its media id; one without it is refused before sending.
    pub async fn remove_favourite(&self, item: &LibraryItem) -> Result<(), Error> {
        if item.ids.media_id.is_none() {
            return Err(Error::Unsupported(
                "this favourite has no media id to remove it by".to_owned(),
            ));
        }
        let request = LibraryRequest::RemoveFavourite(item.clone());
        self.auxiliary.send_library(request).await
    }

    pub async fn music_sources(&self) -> Result<Vec<MusicSource>, Error> {
        match self
            .auxiliary
            .browse_request(BrowseRequest::Sources)
            .await?
        {
            BrowseAnswer::Sources(sources) => Ok(sources),
            other => Err(unexpected(other)),
        }
    }

    /// One page of a level, from `start` on (0, then what is shown for "Load more").
    pub async fn browse(
        &self,
        location: &BrowseLocation,
        start: usize,
    ) -> Result<BrowsePage, Error> {
        let request = BrowseRequest::Browse {
            location: location.clone(),
            start,
        };
        page_of(self.auxiliary.browse_request(request).await?)
    }

    pub async fn search_criteria(&self, source_id: i64) -> Result<Vec<SearchCriterion>, Error> {
        let request = BrowseRequest::SearchCriteria { source_id };
        match self.auxiliary.browse_request(request).await? {
            BrowseAnswer::Criteria(criteria) => Ok(criteria),
            other => Err(unexpected(other)),
        }
    }

    pub async fn search(
        &self,
        source_id: i64,
        criterion_id: i64,
        text: &str,
        start: usize,
    ) -> Result<BrowsePage, Error> {
        let request = BrowseRequest::Search {
            source_id,
            criterion_id,
            text: text.to_owned(),
            start,
        };
        page_of(self.auxiliary.browse_request(request).await?)
    }

    /// Plays or queues an entry; refused off the HEOS source like `control_playback`.
    pub async fn play_entry(&self, entry: &BrowseEntry, mode: QueueMode) -> Result<(), Error> {
        require_playable(entry)?;
        self.require_heos_source().await?;
        let request = BrowseRequest::Play {
            entry: entry.clone(),
            mode,
        };
        self.auxiliary.browse_request(request).await.map(drop)
    }

    /// Switches the main zone to the HEOS source and plays `entry` once the switch is confirmed.
    pub async fn select_source_and_play_entry(
        &self,
        entry: &BrowseEntry,
        mode: QueueMode,
    ) -> Result<(), Error> {
        require_playable(entry)?;
        let switch = Command::SelectSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::Network),
        };
        self.send(switch).await?;
        self.play_entry(entry, mode).await
    }

    async fn require_heos_source(&self) -> Result<(), Error> {
        if self.plays_heos_source().await? {
            return Ok(());
        }
        Err(Error::Unsupported(NOT_ON_HEOS_SOURCE.to_owned()))
    }

    /// Whether the main zone plays the HEOS source; the command startup has not read the
    /// source, so it is read first.
    pub async fn plays_heos_source(&self) -> Result<bool, Error> {
        if self.snapshot().state.main.source.is_none() {
            self.send(Command::Query(QueryTarget::MainSource)).await?;
        }
        Ok(is_heos_source(self.snapshot().state.main.source.as_ref()))
    }

    /// The info screen's input signal and active speakers, read now over Web Control; the
    /// snapshot keeps its own copy current without this call.
    pub async fn read_speaker_map(&self) -> Result<SpeakerMap, Error> {
        self.auxiliary.read_speaker_map().await
    }

    /// Whether anybody looks at the details: what is read after going online apart from the
    /// speaker map, the HDMI values and the resolution. Wanted unless told otherwise. Holds for
    /// every later connection, too. Without it they are left out when a connection goes online, and
    /// read as soon as they are wanted, once per connection. What is being read already is read to
    /// its end.
    pub fn want_details(&self, wanted: bool) {
        self.details_wanted.send_replace(wanted);
    }

    /// Reads the TVs on the HDMI outputs and the HDMI signal again. Ignored unless online, in
    /// `Startup::Commands` and when the model left the first read of this connection
    /// unanswered. Nothing is queued while the main zone is off; the round runs when it
    /// switches on. A request while a read runs adds one more read after it.
    pub async fn refresh_hdmi_information(&self) -> Result<(), Error> {
        self.requests
            .send(Request::RefreshHdmi)
            .await
            .map_err(|_| Error::Shutdown)
    }

    /// Asks for setup menu values again, behind every command of a user; a change arrives as an
    /// event, and a query left unanswered keeps its values. Only queries with a line of their
    /// answer seen on this connection are sent, also one the receiver sent unasked, and never the
    /// one for All Zone Stereo. Sent in standby too; ignored while not online and in
    /// `Startup::Commands`. A request while a round runs is sent after it.
    pub async fn refresh_setup_values(&self, queries: BTreeSet<SetupQuery>) -> Result<(), Error> {
        self.requests
            .send(Request::RefreshSetupValues(queries))
            .await
            .map_err(|_| Error::Shutdown)
    }

    /// Stops the actor of every clone of this handle; waiting callers get `Error::Shutdown`. Waits
    /// for a running HDMI test, which ends without the connection.
    pub async fn shutdown(self) {
        let (done, finished) = oneshot::channel();
        if self.requests.send(Request::Shutdown(done)).await.is_err() {
            return;
        }
        // An actor that is already gone has nothing left to finish.
        let _ = finished.await;
        self.auxiliary.hdmi_test_over().await;
    }
}

/// What the device info tells of who the receiver is.
fn identity_told_by(capabilities: &Capabilities) -> Identity {
    let mac = capabilities.mac.as_ref();
    Identity {
        model: capabilities.model.clone(),
        mac: mac.map(|mac| mac.as_str().to_owned()),
        serial: None,
        firmware: BTreeMap::new(),
    }
}

enum Request {
    Command {
        command: Command,
        /// The command's place in the order the callers asked in.
        asked_at: u64,
        /// The caller allowed volumes above the quiet limit.
        loud: bool,
        reply: Reply,
    },
    RefreshHdmi,
    RefreshSetupValues(BTreeSet<SetupQuery>),
    Shutdown(oneshot::Sender<()>),
}

type Connecting = Pin<Box<dyn Future<Output = Result<(TelnetReader, TelnetWriter), Error>> + Send>>;
type DeviceInfoRead = Pin<Box<dyn Future<Output = Result<Capabilities, Error>> + Send>>;
type VolumeDisplayRead = Pin<Box<dyn Future<Output = Result<VolumeDisplay, Error>> + Send>>;
type SpeakerMapRead = Pin<Box<dyn Future<Output = Result<SpeakerMap, Error>> + Send>>;
/// The web services the actor reads from by itself.
#[derive(Debug, Clone, Copy)]
enum HttpService {
    WebControl,
    AppCommand,
}

type ResolutionLists = BTreeMap<HdmiOutput, Vec<ResolutionEntry>>;
type HdmiPageRead = Pin<Box<dyn Future<Output = Result<ResolutionLists, Error>> + Send>>;
type AudysseyRead = Pin<Box<dyn Future<Output = Result<bool, Error>> + Send>>;
type ServicesRead = Pin<Box<dyn Future<Output = Result<DeviceServices, Error>> + Send>>;
type NamesRead = Pin<Box<dyn Future<Output = Result<ReceiverNames, Error>> + Send>>;
type HeadphonesRead = Pin<Box<dyn Future<Output = Result<bool, Error>> + Send>>;
type AvailabilityRead =
    Pin<Box<dyn Future<Output = Result<BTreeMap<SoundDetailKind, Availability>, Error>> + Send>>;

enum SynchronisationPhase {
    ReadingDeviceInfo,
    Querying(Synchronisation),
}

/// How far the reads that `ReceiverHandle::want_details` is about came on this connection.
enum Details {
    /// Not asked for: the receiver is not online yet, or nobody wants them.
    Withheld,
    /// Asked for; the questions over Telnet without an answer yet.
    Asked { outstanding: BTreeSet<u64> },
    /// Every question was answered or ran out of time.
    Read,
}

struct Actor {
    startup: Startup,
    host: String,
    ports: DevicePorts,
    auxiliary: Arc<Auxiliary>,
    /// What auxiliary reads and HEOS requests wait for, see `Auxiliary::take_turn`.
    queue_load: watch::Sender<QueueLoad>,
    /// The copy of `capabilities` that auxiliary reads check.
    published_capabilities: watch::Sender<Option<Capabilities>>,
    heos_session: Option<HeosSession>,
    /// Set after a HEOS session failed while the main zone still plays a HEOS source.
    heos_retry_at: Option<Instant>,
    heos_failures: usize,
    heos_started_at: Option<Instant>,
    /// What `Event::PlaybackFailed` told lately, and when.
    told_playback_failures: Vec<(Option<String>, Instant)>,
    /// Set by a main zone source switch, once the picture has had time to settle.
    resolution_read_at: Option<Instant>,
    /// Set by a change of the sound that arrives, once it has had time to settle.
    channel_layout_read_at: Option<Instant>,
    /// When the Dirac slots per source are asked for again.
    dirac_list_due: Option<Instant>,
    speaker_digits_due: Option<Instant>,
    /// The active Dirac slot was told by the list at a source change; the receiver has not
    /// reported one since and may still report another.
    dirac_slot_from_list: bool,
    /// The main zone changed its source and the receiver has not reported the new source's
    /// Dirac slot since; until then a list row for the new source tells it.
    dirac_slot_awaited: bool,
    /// When the receiver is asked for the new source's slot that neither it nor its list told.
    dirac_slot_query_due: Option<Instant>,
    /// When the receiver is asked whether All Zone Stereo still runs.
    all_zone_stereo_query_due: Option<Instant>,
    requests: mpsc::Receiver<Request>,
    events: broadcast::Sender<Event>,
    /// The single copy of the state: the actor mutates it in place, handles clone it.
    snapshot: watch::Sender<Snapshot>,
    machine: ConnectionMachine,
    queue: CommandQueue,
    /// Callers per queued ticket; a coalesced ticket's callers move to its replacement.
    queued_replies: HashMap<u64, Vec<Reply>>,
    confirmations: Confirmations,
    synchronisation: Option<SynchronisationPhase>,
    asked_ahead: AskedAhead,
    /// The source changed or the main zone went on during the first round, which may have asked
    /// before for values the receiver never tells by itself.
    first_round_outdated: bool,
    /// Unknown until `Deviceinfo.xml` was read; capability-gated commands are refused until then.
    capabilities: Option<Capabilities>,
    device_info_retry_at: Option<Instant>,
    device_info_failures: usize,
    next_ticket: u64,
    reader: Option<TelnetReader>,
    writer: Option<TelnetWriter>,
    connecting: Option<Connecting>,
    device_info_read: Option<DeviceInfoRead>,
    /// Asked for together with the device info, which takes longer.
    volume_display_read: Option<VolumeDisplayRead>,
    speaker_map_read: Option<SpeakerMapRead>,
    hdmi_page_read: Option<HdmiPageRead>,
    /// The outputs whose TV the information page was asked for; a read without an answer does
    /// not count.
    hdmi_page_outputs: BTreeSet<HdmiOutput>,
    /// The outputs the page read under way answers for: those with a TV when it started and not
    /// unplugged since. A TV plugged in meanwhile is not the one the page describes.
    hdmi_page_answers_for: BTreeSet<HdmiOutput>,
    /// Per HDMI field query; a field without any answer is left out of the rounds for a while.
    hdmi_patience: HashMap<&'static str, Patience>,
    /// For the reads the actor starts by itself; a person's read is always sent.
    web_control_patience: Patience,
    app_command_patience: Patience,
    /// Read once per connection after synchronisation; Audyssey calibration rarely changes.
    audyssey_read: Option<AudysseyRead>,
    availability_read: Option<AvailabilityRead>,
    /// Read once per connection after going online; these settings rarely change.
    services_read: Option<ServicesRead>,
    /// Read once per connection after going online; zone and quick select names rarely change.
    names_read: Option<NamesRead>,
    /// Whether the headphones told as connected are; read after every such line.
    headphones_read: Option<HeadphonesRead>,
    headphones_due: Option<Instant>,
    /// Once more, since the line can come before the service knows.
    headphones_again_due: Option<Instant>,
    /// Whether the service answered since the line that asked for it.
    headphones_answered: bool,
    /// A `MVMAX 98` and when it is taken, see `WRONG_VOLUME_LIMIT_HOLD`.
    held_volume_limit: Option<(StateChange, Instant)>,
    /// When the next sound detail availability read starts; pushed back by every trigger, so
    /// stepping through modes reads once after the last step.
    availability_due: Option<Instant>,
    /// When the menu masks are asked for over Telnet, on a model that tells them; pushed back
    /// like `availability_due`, which then only follows a missing or unreadable answer.
    menu_masks_due: Option<Instant>,
    /// The second time after a change; dropped once the web is asked instead.
    menu_masks_again_due: Option<Instant>,
    /// What the masks told while `availability_read` ran: newer than its answer.
    told_during_availability_read: BTreeMap<SoundDetailKind, Availability>,
    /// The mask queries under way.
    menu_mask_tickets: BTreeSet<u64>,
    /// The signal changed while `speaker_map_read` ran, so its page may predate the change.
    speaker_map_outdated: bool,
    /// The model does not offer the info page; reset with each connection.
    speaker_map_unsupported: bool,
    hdmi_reads: HdmiReads,
    setup_rereads: SetupRereads,
    details_wanted: watch::Receiver<bool>,
    details: Details,
    switched_off: SwitchedOff,
}

impl Actor {
    async fn run(mut self) {
        self.start_connecting(Instant::now());
        loop {
            self.note_details_read();
            let wake_at = self.next_wake_at(Instant::now());
            tokio::select! {
                request = self.requests.recv() => {
                    match request {
                        Some(Request::Command { command, asked_at, loud, reply }) => {
                            self.submit(command, asked_at, loud, reply);
                        }
                        Some(Request::RefreshHdmi) => self.request_hdmi_round(Instant::now()),
                        Some(Request::RefreshSetupValues(queries)) => {
                            self.setup_rereads.request(queries);
                            self.reread_setup_values();
                        }
                        Some(Request::Shutdown(done)) => {
                            self.stop();
                            // The caller may have stopped waiting; the actor ends either way.
                            let _ = done.send(());
                            return;
                        }
                        None => {
                            self.stop();
                            return;
                        }
                    }
                }
                Ok(()) = self.details_wanted.changed() => {
                    self.read_withheld_details(Instant::now());
                }
                connected = completion(&mut self.connecting) => {
                    self.connecting = None;
                    self.on_connected(connected);
                }
                device_info = completion(&mut self.device_info_read) => {
                    self.device_info_read = None;
                    self.on_device_info(device_info);
                }
                volume_display = completion(&mut self.volume_display_read) => {
                    self.volume_display_read = None;
                    self.on_volume_display(volume_display);
                }
                speaker_map = completion(&mut self.speaker_map_read) => {
                    self.speaker_map_read = None;
                    self.on_speaker_map(speaker_map);
                }
                resolutions = completion(&mut self.hdmi_page_read) => {
                    self.hdmi_page_read = None;
                    self.on_hdmi_page(resolutions);
                }
                audyssey = completion(&mut self.audyssey_read) => {
                    self.audyssey_read = None;
                    self.on_audyssey(audyssey);
                }
                services = completion(&mut self.services_read) => {
                    self.services_read = None;
                    self.on_device_services(services);
                }
                names = completion(&mut self.names_read) => {
                    self.names_read = None;
                    self.on_receiver_names(names);
                }
                searched = completion(&mut self.headphones_read) => {
                    self.headphones_read = None;
                    self.on_headphones_searched(searched);
                }
                availability = completion(&mut self.availability_read) => {
                    self.availability_read = None;
                    self.on_sound_detail_availability(availability);
                }
                update = next_heos_update(&mut self.heos_session) => self.on_heos_update(update),
                line = next_line(&mut self.reader) => self.on_line(line),
                () = sleep_until(wake_at) => self.on_timer().await,
            }
        }
    }

    /// The earliest due instant, possibly past; the loop does not spin on it because `on_timer`
    /// consumes every item that is due.
    fn next_wake_at(&self, now: Instant) -> Option<Instant> {
        let queue = self
            .writer
            .as_ref()
            .and(self.queue.next_ready_at())
            .map(|ready_at| ready_at.max(now));
        [
            queue,
            self.confirmations.next_deadline(),
            self.machine.next_check_at(),
            self.device_info_retry_at,
            self.heos_retry_at,
            self.resolution_read_at,
            self.channel_layout_read_at,
            self.web_control_patience.paused_until(),
            self.app_command_patience.paused_until(),
            self.dirac_list_due,
            self.speaker_digits_due,
            self.menu_masks_due,
            self.menu_masks_again_due,
            self.dirac_slot_query_due,
            self.all_zone_stereo_query_due,
            self.hdmi_wait_until(),
            self.held_volume_limit
                .as_ref()
                .map(|(_, taken_at)| *taken_at),
            // A due read waits for the running one; its completion wakes the loop anyway.
            self.availability_due
                .filter(|_| self.availability_read.is_none()),
            self.headphones_due
                .filter(|_| self.headphones_read.is_none()),
            self.headphones_again_due
                .filter(|_| self.headphones_read.is_none()),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn start_connecting(&mut self, now: Instant) {
        self.machine.on_connect_started(now);
        self.publish_connection();
        let host = self.host.clone();
        let port = self.ports.telnet;
        self.connecting = Some(Box::pin(async move {
            TelnetLink::connect(&host, port, CONNECT_DEADLINE).await
        }));
    }

    fn on_connected(&mut self, connected: Result<(TelnetReader, TelnetWriter), Error>) {
        let (reader, writer) = match connected {
            Ok(link) => link,
            Err(error) => return self.fail(Instant::now(), error),
        };
        if !self.machine.on_connected() {
            return;
        }
        self.reader = Some(reader);
        self.writer = Some(writer);
        self.forget_previous_connection();
        self.publish_connection();
        self.synchronisation = Some(SynchronisationPhase::ReadingDeviceInfo);
        self.start_device_info_read();
        self.ask_ahead_of_the_device_info();
    }

    /// Push-only values (channel volumes) would otherwise stay stale forever, old capabilities
    /// would bypass fail-closed gating, and a different device on the same host would merge
    /// into the old identity. Last-known values stay visible while `Waiting`, marked by the
    /// connection state; the diagnostics buffer is history, not state, and is kept.
    fn forget_previous_connection(&mut self) {
        self.speaker_map_unsupported = false;
        self.first_round_outdated = false;
        self.asked_ahead = AskedAhead::default();
        self.hdmi_reads = HdmiReads::default();
        self.setup_rereads = SetupRereads::default();
        self.details = Details::Withheld;
        let reads_everything = self.startup != Startup::Commands;
        self.set_capabilities(None);
        self.clear_heos();
        self.device_info_failures = 0;
        self.snapshot.send_modify(|snapshot| {
            let unrecognised = std::mem::take(&mut snapshot.state.unrecognised);
            snapshot.state = ReceiverState {
                unrecognised,
                ..ReceiverState::default()
            };
            snapshot.speaker_map_expected = reads_everything;
            snapshot.details_expected = reads_everything;
            snapshot.hdmi_read = HdmiRead::default();
        });
        self.publish(Event::StateReset);
    }

    /// The device info can take a second or more over HTTP. In `Startup::Full` the round asks again
    /// and counts on its own answers.
    fn ask_ahead_of_the_device_info(&mut self) {
        match self.startup {
            Startup::Commands => {}
            Startup::Full => {
                for target in VOLUME_FIRST_QUERIES {
                    self.read_unpushed(target);
                }
            }
            Startup::FullEarly => {
                for target in ASKED_AHEAD_QUERIES {
                    let command = Command::Query(target);
                    let ticket = self.enqueue(command, Priority::Internal, Vec::new());
                    self.asked_ahead.track(ticket, target);
                }
            }
        }
    }

    fn start_device_info_read(&mut self) {
        let auxiliary = Arc::clone(&self.auxiliary);
        self.device_info_read = Some(Box::pin(async move { auxiliary.read_capabilities().await }));
        let auxiliary = Arc::clone(&self.auxiliary);
        self.volume_display_read = Some(Box::pin(
            async move { auxiliary.read_volume_display().await },
        ));
    }

    /// Identity and volume display publish no event: no `Changed` variant carries them and
    /// subscribers read them from the snapshot.
    fn on_volume_display(&mut self, volume_display: Result<VolumeDisplay, Error>) {
        if let Ok(display) = volume_display {
            self.snapshot
                .send_modify(|snapshot| snapshot.state.main.volume_display = Some(display));
        }
        self.start_first_round_when_ready();
    }

    /// The round begins after both reads over HTTP.
    fn start_first_round_when_ready(&mut self) {
        let is_waiting = matches!(
            self.synchronisation,
            Some(SynchronisationPhase::ReadingDeviceInfo)
        );
        let has_read = self.device_info_read.is_none() && self.volume_display_read.is_none();
        if is_waiting && has_read {
            self.start_synchronisation_queries();
        }
    }

    fn on_device_info(&mut self, device_info: Result<Capabilities, Error>) {
        let now = Instant::now();
        let learned = match device_info {
            Ok(capabilities) => {
                self.establish_identity(&capabilities);
                self.set_capabilities(Some(capabilities));
                self.device_info_failures = 0;
                true
            }
            Err(error) => {
                tracing::warn!(%error, "device info unavailable");
                false
            }
        };
        let reading_for_synchronisation = matches!(
            self.synchronisation,
            Some(SynchronisationPhase::ReadingDeviceInfo)
        );
        if reading_for_synchronisation {
            return self.start_first_round_when_ready();
        }
        if learned {
            // Queries for gated families were skipped while capabilities were unknown, and the
            // reads over HTTP failed while it was down.
            self.web_control_patience = Patience::default();
            self.app_command_patience = Patience::default();
            let first = self.next_ticket;
            self.enqueue_queries();
            self.read_after_online(now);
            self.await_details_since(first);
            return;
        }
        self.schedule_device_info_retry(now);
    }

    fn set_capabilities(&mut self, capabilities: Option<Capabilities>) {
        self.published_capabilities
            .send_replace(capabilities.clone());
        self.snapshot
            .send_modify(|snapshot| snapshot.capabilities.clone_from(&capabilities));
        self.capabilities = capabilities;
        self.publish_dirac_slot_wait();
    }

    /// Identity must exist before the firmware lines arrive, or the state model drops them.
    fn establish_identity(&mut self, capabilities: &Capabilities) {
        self.snapshot.send_modify(|snapshot| {
            let told = identity_told_by(capabilities);
            let identity = snapshot.state.identity.get_or_insert_with(|| told.clone());
            identity.model = told.model;
            if told.mac.is_some() {
                identity.mac = told.mac;
            }
        });
    }

    fn schedule_device_info_retry(&mut self, now: Instant) {
        self.device_info_retry_at = Some(now + next_backoff(&mut self.device_info_failures));
    }

    fn start_synchronisation_queries(&mut self) {
        let mut round = Synchronisation::default();
        let targets: &[QueryTarget] = match self.startup {
            Startup::Full | Startup::FullEarly => &SYNCHRONISATION_QUERIES,
            Startup::Commands => &QUICK_START_QUERIES,
        };
        for &target in targets {
            let command = Command::Query(target);
            let is_answered = self.asked_ahead.is_answered(target);
            if is_answered || self.encode_for_device(&command).is_err() {
                continue;
            }
            let ticket = self
                .asked_ahead
                .ticket(target)
                .unwrap_or_else(|| self.enqueue(command, Priority::Internal, Vec::new()));
            round.track(ticket, target);
        }
        self.synchronisation = Some(SynchronisationPhase::Querying(round));
        self.machine.on_first_round_started(Instant::now());
    }

    fn enqueue_queries(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        for target in SYNCHRONISATION_QUERIES {
            let command = Command::Query(target);
            if self.encode_for_device(&command).is_ok() {
                self.enqueue(command, Priority::Internal, Vec::new());
            }
        }
    }

    fn on_line(&mut self, line: Result<Vec<u8>, Error>) {
        let now = Instant::now();
        let bytes = match line {
            Ok(bytes) => bytes,
            Err(error) => return self.fail(now, error),
        };
        self.machine.on_line_received(now);
        let change = parse_line(&bytes);
        let unrecognised = match &change {
            StateChange::Unrecognised(line) => Some(line.clone()),
            _ => None,
        };
        let tells_setup_value = matches!(
            change,
            StateChange::SetupValue(_) | StateChange::SetupListEnd(_)
        );
        if tells_setup_value && let Some(query) = SetupQuery::answered_by(&bytes) {
            self.setup_rereads.note_answer(query);
        }
        let is_held = is_wrong_volume_limit(&change);
        let is_other_limit = !is_held && matches!(change, StateChange::MaximumVolume(_));
        if is_held {
            self.held_volume_limit = Some((change.clone(), now + WRONG_VOLUME_LIMIT_HOLD));
        }
        if is_other_limit {
            self.held_volume_limit = None;
        }
        if !is_held {
            self.apply(change.clone());
            self.take_kept_dirac_slot(&change);
            self.follow_equalizer_curve(&change);
        }
        // An answer equal to the digits known is no change, but corrects a page read too early.
        if matches!(change, StateChange::ActiveSpeakers(_)) {
            self.take_told_speaker_map();
        }
        if let StateChange::MenuMask { mask, digits } = &change {
            self.on_menu_mask(*mask, digits, now);
        }
        // Also when it is told again: that is how the receiver says that it found them.
        if change == StateChange::DeviceDetail(DeviceDetail::BluetoothHeadphones(true)) {
            self.headphones_due = Some(now);
            self.headphones_again_due = Some(now + HEADPHONES_SETTLE);
            self.headphones_answered = false;
        }
        if let Some(line) = unrecognised {
            self.publish(Event::UnrecognisedLine(line));
        }
        for resolved in self.confirmations.on_change(&change, now) {
            self.on_resolved(resolved, now);
        }
        if let Some(shown) = self.told_video_select(&change) {
            for resolved in self.confirmations.on_change(&shown, now) {
                self.on_resolved(resolved, now);
            }
        }
    }

    /// The line of a curve for all or a pair does not say which speakers have it. After an own set
    /// all of them do, and the result of the set comes after this; after another remote's set they
    /// are asked for once, by a query that brings no such line. A line told before counts too: the
    /// receiver takes a set for all although front left has that curve already (X3800H,
    /// 2026-12-24).
    fn follow_equalizer_curve(&mut self, change: &StateChange) {
        let StateChange::SetupValue(line) = change else {
            return;
        };
        let Some(curve) = EqualizerCurve::from_line(line) else {
            return;
        };
        if self.confirmations.sets_equalizer_curve(change) {
            return self.update_state(|state| state.take_equalizer_curve(&curve));
        }
        let told = self.snapshot.borrow().state.speaker_curves(curve.target);
        let is_every_speakers = told.is_none_or(|told| told.common() == Some(curve.tenths));
        let each = SetupQuery::EqualizerCurvesOfEach;
        let query = Command::Query(QueryTarget::SetupValues(each));
        if !is_every_speakers && !self.queue.contains(&query) {
            self.setup_rereads.request([each]);
            self.reread_setup_values();
        }
    }

    /// The source Video Select shows after `change`. A set is confirmed by this only: the receiver
    /// also names the stored source while Video Select stays off.
    fn told_video_select(&self, change: &StateChange) -> Option<StateChange> {
        let kind = SetupValueKind::VideoSelect;
        let StateChange::SetupValue(line) = change else {
            return None;
        };
        if ![kind, SetupValueKind::VideoSelectSource].contains(&line.kind) {
            return None;
        }
        let snapshot = self.snapshot.borrow();
        let shown = snapshot.state.setup_values.get(&kind)?.single()?;
        Some(StateChange::SetupValue(SetupLine::single(kind, shown)))
    }

    /// A slot equal to the old source's is not always reported, and the list may have no row for
    /// the new source; then the receiver's answer is the report. A receiver that leaves the query
    /// unanswered keeps the wait until the next connection.
    fn ask_for_unknown_dirac_slot(&mut self) {
        let kept = self.snapshot.borrow().state.kept_dirac_slot();
        let query = Command::Query(QueryTarget::DiracSlot);
        let unknown = self.dirac_slot_awaited && kept.is_none();
        if unknown && self.encode_for_device(&query).is_ok() {
            self.read_unpushed(QueryTarget::DiracSlot);
        }
    }

    /// The receiver reports a new source's Dirac slot up to 1.6 s after the source, but its list
    /// tells it before. Until that report the list's slot for the current source is shown
    /// whenever it differs: the slot told at the source change, or the old source's when the
    /// list knew none, was then an old one, and a row naming a slot without a filter counts once
    /// the filter loads. After the report none does, as the list may be older than the report.
    fn take_kept_dirac_slot(&mut self, change: &StateChange) {
        if matches!(change, StateChange::DiracActiveSlot(_)) {
            let was_awaited = self.dirac_slot_awaited;
            self.dirac_slot_from_list = false;
            self.dirac_slot_awaited = false;
            self.dirac_slot_query_due = None;
            self.publish_dirac_slot_wait();
            if was_awaited {
                self.publish(Event::DiracSlotReported);
            }
            return;
        }
        if !self.dirac_slot_awaited {
            return;
        }
        let (kept, active) = {
            let snapshot = self.snapshot.borrow();
            let state = &snapshot.state;
            (state.kept_dirac_slot(), state.audio.dirac_active_slot)
        };
        let Some(slot) = kept else {
            return;
        };
        self.dirac_slot_from_list = true;
        self.publish_dirac_slot_wait();
        if active != Some(slot) {
            self.apply(StateChange::DiracActiveSlot(slot));
        }
    }

    /// The slot shown belongs to the source before; the list may know the new one's.
    fn await_dirac_slot(&mut self, now: Instant) {
        let kept = self.snapshot.borrow().state.kept_dirac_slot();
        self.dirac_slot_from_list = kept.is_some();
        self.dirac_slot_awaited = true;
        self.dirac_slot_query_due = Some(now + DIRAC_SLOT_SETTLE);
        self.publish_dirac_slot_wait();
    }

    /// Before the events that begin or end the wait go out, so a subscriber reading the snapshot
    /// on them sees it begun or ended.
    fn publish_dirac_slot_wait(&mut self) {
        let model_answers = self
            .encode_for_device(&Command::Query(QueryTarget::DiracSlot))
            .is_ok();
        let can_ask = self.startup != Startup::Commands && model_answers;
        let awaited = self.dirac_slot_awaited && !self.dirac_slot_from_list && can_ask;
        self.snapshot.send_if_modified(|snapshot| {
            let changed = snapshot.dirac_slot_awaited != awaited;
            snapshot.dirac_slot_awaited = awaited;
            changed
        });
    }

    /// The state is updated before the event goes out, so a subscriber that reads the
    /// snapshot on an event already sees the new value. Returns whether a stored value changed.
    fn apply(&mut self, change: StateChange) -> bool {
        let mut changed = None;
        let mut derived_availability = None;
        let mut search_ended = false;
        let mut preset_switched = false;
        let mut source_was_known = false;
        let mut main_zone_was_off = false;
        self.snapshot.send_if_modified(|snapshot| {
            if let StateChange::DeviceDetail(DeviceDetail::SpeakerPreset(_)) = change {
                let details = &snapshot.state.device.details;
                preset_switched = details.contains_key(&DeviceDetailKind::SpeakerPreset);
            }
            source_was_known = snapshot.state.main.source.is_some();
            main_zone_was_off = snapshot.state.main.power == Some(false);
            let availability_before = snapshot.state.audio.sound_detail_availability.clone();
            let was_searched = snapshot.state.device.headphones_searched;
            changed = snapshot.state.apply(change);
            search_ended = was_searched && !snapshot.state.device.headphones_searched;
            // The sound mode decides Center Spread on its own; that change is published like
            // one the availability read finds.
            let availability = &snapshot.state.audio.sound_detail_availability;
            if *availability != availability_before {
                derived_availability = Some(availability.clone());
            }
            changed.is_some()
        });
        let Some(changed) = changed else {
            return false;
        };
        let main_source_changed = matches!(
            changed,
            Changed::ZoneSource {
                zone: Zone::Main,
                ..
            }
        );
        if let Changed::HdmiTelevision(output, television) = &changed
            && television.connected == Some(false)
        {
            self.hdmi_page_outputs.remove(output);
            self.hdmi_page_answers_for.remove(output);
            self.forget_television_fields(*output);
        }
        let input_channels_changed = matches!(changed, Changed::InputChannels(_));
        let arriving_sound_changed = input_channels_changed
            || matches!(changed, Changed::InputFormat(_) | Changed::SampleRate(_));
        let main_zone_switched_on = matches!(
            changed,
            Changed::ZonePower {
                zone: Zone::Main,
                on: true
            }
        );
        let hdmi_may_change = main_zone_switched_on
            || matches!(
                changed,
                Changed::InputResolution(_) | Changed::OutputResolution(_)
            );
        let signal_channels_changed = matches!(
            changed,
            Changed::ActiveSpeakers(_) | Changed::InputChannels(_)
        );
        // Whether a sound detail applies depends on the mode, the signal, the room correction and
        // plugged headphones, which show in the speakers in use, and may depend on other details
        // (unmeasured). The detail reads after connecting fall into the debounce of the first
        // availability read.
        let availability_may_change = matches!(
            changed,
            Changed::SoundMode(_)
                | Changed::SoundModeMenu(_)
                | Changed::DiracActiveSlot(_)
                | Changed::MultEq(_)
                | Changed::InputFormat(_)
                | Changed::ActiveSpeakers(_)
                | Changed::SoundDetail(_)
        );
        // Video Select is offered by source, which only the option menu's digits tell.
        let video_select_may_change =
            main_source_changed && tells_menu_masks(self.capabilities.as_ref());
        // The slot loaded for each source may have changed with any of these, which the receiver
        // does not tell.
        let dirac_list_may_change = main_source_changed
            || matches!(
                changed,
                Changed::DiracActiveSlot(_)
                    | Changed::DiracSlotName { .. }
                    | Changed::DiracSlotFilterLoaded { .. }
                    | Changed::DiracSlotFilterType { .. }
            );
        if self.may_have_ended_all_zone_stereo(&changed) {
            let due = Instant::now() + ALL_ZONE_STEREO_SETTLE;
            self.all_zone_stereo_query_due.get_or_insert(due);
        }
        if is_all_zone_stereo_told(&changed) && !self.all_zone_stereo_is_known_to_run() {
            self.all_zone_stereo_query_due = None;
        }
        // The first report after connecting is no switch.
        if main_source_changed && source_was_known {
            self.await_dirac_slot(Instant::now());
        }
        self.publish(Event::Changed(changed));
        if let Some(availability) = derived_availability {
            self.publish(Event::Changed(Changed::SoundDetailAvailability(
                availability,
            )));
        }
        if search_ended {
            self.publish(Event::Changed(Changed::HeadphonesSearched(false)));
        }
        if main_source_changed {
            self.follow_heos_source();
        }
        let online = self.machine.state() == ConnectionState::Online;
        let outdates_first_round = (main_source_changed && source_was_known)
            || (main_zone_switched_on && main_zone_was_off);
        if outdates_first_round && !online {
            self.first_round_outdated = true;
        }
        // During synchronisation the read that follows it covers the change.
        if signal_channels_changed && online {
            self.refresh_speaker_map();
        }
        // It loads another speaker configuration; the first report after connecting is no switch.
        if preset_switched && online {
            // The older Web Control has no such page, and unknown pages have hung its server.
            if self.auxiliary.offers_setup_overview() != Some(false) {
                self.read_speaker_map_over_the_web();
            }
            self.speaker_digits_due = Some(Instant::now() + PRESET_SPEAKER_DIGITS_SETTLE);
        }
        if input_channels_changed && online {
            self.read_unpushed(QueryTarget::ChannelLayout);
            self.read_unpushed(QueryTarget::Resolution);
        }
        if arriving_sound_changed && online {
            self.channel_layout_read_at = Some(Instant::now() + CHANNEL_LAYOUT_SETTLE);
        }
        if main_source_changed && online {
            self.resolution_read_at = Some(Instant::now() + RESOLUTION_SETTLE);
        }
        if dirac_list_may_change && online {
            self.schedule_dirac_list_read(Instant::now());
        }
        if (availability_may_change || video_select_may_change) && online {
            self.schedule_availability_read(Instant::now());
        }
        if hdmi_may_change && online {
            self.request_hdmi_round(Instant::now());
        }
        // Standby may close the on-screen menu without a line.
        if main_zone_switched_on && online {
            self.read_unpushed(QueryTarget::OnScreenMenu);
        }
        true
    }

    /// Measured 2026-12-20 on the X3800H: the main zone going off ends All Zone Stereo; zone 2 going
    /// off and a sound mode set do not. A start told while the main zone is off already is the late
    /// echo of one that this ended.
    fn may_have_ended_all_zone_stereo(&self, changed: &Changed) -> bool {
        let main_zone_went_off = matches!(
            changed,
            Changed::SystemPower { on: false }
                | Changed::ZonePower {
                    zone: Zone::Main,
                    on: false
                }
        );
        let main_zone_is_off = self.snapshot.borrow().state.main.power == Some(false);
        let told_too_late = main_zone_is_off && is_all_zone_stereo_told(changed);
        (main_zone_went_off || told_too_late) && self.all_zone_stereo_is_known_to_run()
    }

    fn all_zone_stereo_is_known_to_run(&self) -> bool {
        let state = &self.snapshot.borrow().state;
        let told = state.setup_values.get(&SetupValueKind::AllZoneStereo);
        told.and_then(SetupValue::single)
            .is_some_and(|value| starts_all_zone_stereo(SetupValueKind::AllZoneStereo, value))
    }

    /// The answer brings a burst of sound lines, and any sound mode line confirms a step, so the
    /// question waits for a sound mode command under way.
    fn ask_for_all_zone_stereo(&mut self, now: Instant) {
        if self.confirmations.all_zone_stereo_runs() {
            return;
        }
        if self.confirmations.sound_mode_command_runs() {
            self.all_zone_stereo_query_due = Some(now + ALL_ZONE_STEREO_SETTLE);
            return;
        }
        self.read_unpushed(QueryTarget::SetupValues(SetupQuery::AllZoneStereo));
    }

    /// From the Telnet digits, which come with every change; from the info page on a model whose
    /// digits were never compared or while they are missing or unreadable.
    fn refresh_speaker_map(&mut self) {
        if self.startup != Startup::Commands && !self.take_told_speaker_map() {
            self.read_speaker_map_over_the_web();
        }
    }

    /// Whether the digits told a map.
    fn take_told_speaker_map(&mut self) -> bool {
        let is_online = self.machine.state() == ConnectionState::Online;
        let Some(map) = self.told_speaker_map().filter(|_| is_online) else {
            return false;
        };
        // A page still on its way may be older.
        self.cancel_speaker_map_read();
        self.set_speaker_map_expected(false);
        self.set_speaker_map(map);
        true
    }

    fn told_speaker_map(&self) -> Option<SpeakerMap> {
        if !tells_speaker_digits(self.capabilities.as_ref()) {
            return None;
        }
        let snapshot = self.snapshot.borrow();
        let signal = &snapshot.state.signal;
        let input = signal.input_channels.as_deref()?;
        speaker_map_from_digits(input, signal.active_speakers.as_deref()?)
    }

    /// One read at a time: a change during a read queues exactly one more.
    fn read_speaker_map_over_the_web(&mut self) {
        if self.startup == Startup::Commands || self.speaker_map_unsupported {
            return;
        }
        if self.speaker_map_read.is_some() {
            self.speaker_map_outdated = true;
            return;
        }
        if !self.web_control_patience.may_try(Instant::now()) {
            self.set_speaker_map_expected(false);
            return;
        }
        let auxiliary = Arc::clone(&self.auxiliary);
        self.speaker_map_read = Some(Box::pin(async move { auxiliary.read_speaker_map().await }));
    }

    /// A failed read keeps the map the snapshot already has.
    fn on_speaker_map(&mut self, result: Result<SpeakerMap, Error>) {
        self.note_background_read(HttpService::WebControl, &result);
        // Before the map itself, so the snapshot its change event leads to is already final.
        self.set_speaker_map_expected(false);
        match result {
            Ok(map) => self.set_speaker_map(map),
            Err(Error::Unsupported(reason)) => {
                tracing::debug!(%reason, "speaker map not offered by this model");
                self.speaker_map_unsupported = true;
                self.speaker_map_outdated = false;
            }
            Err(error) => tracing::warn!(%error, "speaker map unavailable"),
        }
        if std::mem::take(&mut self.speaker_map_outdated) {
            self.refresh_speaker_map();
        }
    }

    fn set_speaker_map_expected(&mut self, expected: bool) {
        let changed = self.snapshot.send_if_modified(|snapshot| {
            let changed = snapshot.speaker_map_expected != expected;
            snapshot.speaker_map_expected = expected;
            changed
        });
        if changed {
            self.publish(Event::SpeakerMapExpected(expected));
        }
    }

    fn set_speaker_map(&mut self, map: SpeakerMap) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_speaker_map(map);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    /// `RESOLUTION_POLL` explains the delay.
    fn schedule_resolution_poll(&mut self, now: Instant) {
        if self.startup == Startup::Commands {
            return;
        }
        self.resolution_read_at = Some(now + RESOLUTION_POLL);
    }

    /// For values the receiver reports only when asked (measured 2026-11-14): the channel layout
    /// (practically never sent unsolicited) and the resolution (no line within 10 s of a source
    /// switch). It sends `OPINFINS` on every audio change; asked after that line it answers
    /// the new layout, asked before it the old one.
    fn read_unpushed(&mut self, target: QueryTarget) {
        if self.startup == Startup::Commands {
            return;
        }
        self.enqueue(Command::Query(target), Priority::Internal, Vec::new());
    }

    /// After going online: the list takes ~1.6 s and models without it never answer, so the
    /// round must not wait for it. Later lists arrive unsolicited with every change.
    fn read_sound_mode_menu(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        let command = Command::Query(QueryTarget::SoundModeMenu);
        if self.encode_for_device(&command).is_ok() {
            self.enqueue(command, Priority::Internal, Vec::new());
        }
    }

    /// The sound detail, device detail, zone 2 setting and setup value queries, after going
    /// online rather than in the round: several dozen more queries at the send spacing would
    /// delay every connection by seconds, and pushed lines keep most values current anyway.
    fn ask_for_details(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        for kind in SoundDetailKind::ALL {
            let command = Command::Query(QueryTarget::SoundDetail(kind));
            if self.encode_for_device(&command).is_ok() {
                self.enqueue(command, Priority::Internal, Vec::new());
            }
        }
        // The Bluetooth output has no query of its own: `BTTX ?` answers it too.
        for kind in DeviceDetailKind::ALL
            .iter()
            .filter(|kind| kind.query().is_some())
        {
            let command = Command::Query(QueryTarget::DeviceDetail(*kind));
            if self.encode_for_device(&command).is_ok() {
                self.enqueue(command, Priority::Internal, Vec::new());
            }
        }
        for kind in Zone2SettingKind::ALL {
            let command = Command::Query(QueryTarget::Zone2Setting(kind));
            if self.encode_for_device(&command).is_ok() {
                self.enqueue(command, Priority::Internal, Vec::new());
            }
        }
        for target in [QueryTarget::SourceHdcp, QueryTarget::SourceSignalFormats] {
            self.enqueue(Command::Query(target), Priority::Internal, Vec::new());
        }
        for query in ONLINE_SETUP_VALUES {
            let command = Command::Query(QueryTarget::SetupValues(query));
            if self.encode_for_device(&command).is_ok() {
                self.enqueue(command, Priority::Internal, Vec::new());
            }
        }
    }

    fn hdmi_wait_until(&self) -> Option<Instant> {
        match self.hdmi_reads {
            HdmiReads::Waiting { until } | HdmiReads::NotOffered { until } => Some(until),
            _ => None,
        }
    }

    /// Starts a round, or queues one behind the running round or the gap after the last. Not
    /// while the main zone is off: a round left unanswered in standby would mark the model as
    /// lacking these reads until the next try ten minutes later.
    fn request_hdmi_round(&mut self, now: Instant) {
        let main_zone_on = self.snapshot.borrow().state.main.power == Some(true);
        if !(self.may_reread() && main_zone_on) {
            return;
        }
        match &mut self.hdmi_reads {
            HdmiReads::Running { queued, .. } => *queued = true,
            HdmiReads::Waiting { .. } | HdmiReads::NotOffered { .. } => {}
            HdmiReads::Idle { ended } => match ended.map(|ended| ended + HDMI_REREAD) {
                Some(until) if now < until => self.hdmi_reads = HdmiReads::Waiting { until },
                _ => self.start_hdmi_round(),
            },
        }
    }

    fn may_reread(&self) -> bool {
        self.startup != Startup::Commands && self.machine.state() == ConnectionState::Online
    }

    /// A round that may not start now is dropped: whoever still looks at the values asks again.
    fn reread_setup_values(&mut self) {
        let queries = self.setup_rereads.take_round();
        if !self.may_reread() {
            return;
        }
        for query in queries {
            let command = Command::Query(QueryTarget::SetupValues(query));
            let ticket = self.enqueue(command, Priority::Internal, Vec::new());
            self.setup_rereads.track(ticket);
        }
    }

    /// The TV fields of an output follow its interface answer, see `on_hdmi_resolved`.
    fn start_hdmi_round(&mut self) {
        let mut round = HdmiRound::default();
        let interfaces = HdmiOutput::ALL
            .map(|output| QueryTarget::HdmiTelevision(output, HdmiTelevisionField::Interface));
        let signal = HdmiSignalField::ALL.map(QueryTarget::HdmiSignal);
        let signal = signal
            .into_iter()
            .filter(|target| self.may_ask_hdmi(*target));
        let targets: Vec<QueryTarget> = interfaces.into_iter().chain(signal).collect();
        for target in targets {
            let ticket = self.enqueue(Command::Query(target), Priority::Internal, Vec::new());
            round.track(ticket, target);
        }
        self.hdmi_reads = HdmiReads::Running {
            round,
            queued: false,
        };
    }

    fn on_hdmi_resolved(&mut self, ticket: u64, confirmed: bool, now: Instant) {
        let HdmiReads::Running { round, .. } = &mut self.hdmi_reads else {
            return;
        };
        let Some(target) = round.on_resolved(ticket) else {
            return;
        };
        let patience = self.hdmi_patience.entry(target.telnet()).or_default();
        round.note(
            confirmed,
            patience.has_answered() || !patience.has_given_up(),
        );
        if confirmed {
            patience.answered();
        } else {
            patience.missed(now);
        }
        if let QueryTarget::HdmiTelevision(output, HdmiTelevisionField::Interface) = target {
            let connected = self
                .snapshot
                .borrow()
                .state
                .hdmi
                .televisions
                .get(&output)
                .and_then(|television| television.connected);
            if confirmed && connected != Some(false) {
                self.read_television_fields(output);
            }
        }
        if let QueryTarget::HdmiTelevision(output, HdmiTelevisionField::Resolutions) = target
            && !confirmed
        {
            self.read_hdmi_page(output);
        }
        self.finish_hdmi_round_if_done(now);
    }

    /// The X3600H leaves the resolutions out over Telnet but lists them on its information page
    /// (2026-12-17). That took it 5 s, so it is read once per TV instead of with every round;
    /// one read lists every TV connected then.
    fn read_hdmi_page(&mut self, output: HdmiOutput) {
        let already_asked = self.hdmi_page_outputs.contains(&output);
        if already_asked || !self.web_control_patience.may_try(Instant::now()) {
            return;
        }
        let televisions = self.snapshot.borrow().state.hdmi.televisions.clone();
        let connected = televisions
            .into_iter()
            .filter(|(_, television)| television.connected == Some(true))
            .map(|(connected, _)| connected);
        self.hdmi_page_answers_for = connected.chain([output]).collect();
        self.hdmi_page_outputs
            .extend(self.hdmi_page_answers_for.iter().copied());
        let auxiliary = Arc::clone(&self.auxiliary);
        self.hdmi_page_read = Some(Box::pin(
            async move { auxiliary.read_hdmi_resolutions().await },
        ));
    }

    /// An output the page lists nothing for shows no resolutions: a list from an earlier page
    /// would describe the TV as it was then.
    fn on_hdmi_page(&mut self, lists: Result<ResolutionLists, Error>) {
        self.note_background_read(HttpService::WebControl, &lists);
        let answers_for = std::mem::take(&mut self.hdmi_page_answers_for);
        let mut lists = match lists {
            Ok(lists) => lists,
            Err(error) => {
                tracing::debug!(%error, "HDMI resolutions unavailable");
                // Only a read that got no answer is worth another one in the next round.
                if matches!(error, Error::Connection(_)) {
                    self.hdmi_page_outputs.clear();
                }
                return;
            }
        };
        for output in answers_for {
            let entries = lists.remove(&output).unwrap_or_default();
            self.set_hdmi_resolutions(output, entries);
        }
    }

    fn set_hdmi_resolutions(&mut self, output: HdmiOutput, entries: Vec<ResolutionEntry>) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_hdmi_resolutions(output, entries);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    fn read_television_fields(&mut self, output: HdmiOutput) {
        let fields = HdmiTelevisionField::ALL
            .into_iter()
            .filter(|field| *field != HdmiTelevisionField::Interface);
        for field in fields {
            let target = QueryTarget::HdmiTelevision(output, field);
            if !self.may_ask_hdmi(target) {
                if field == HdmiTelevisionField::Resolutions {
                    self.read_hdmi_page(output);
                }
                continue;
            }
            let ticket = self.enqueue(Command::Query(target), Priority::Internal, Vec::new());
            if let HdmiReads::Running { round, .. } = &mut self.hdmi_reads {
                round.track(ticket, target);
            }
        }
    }

    /// A field that answered once is always asked: left out, its old value would stand under a new
    /// reading time.
    fn may_ask_hdmi(&self, target: QueryTarget) -> bool {
        self.hdmi_patience
            .get(target.telnet())
            .is_none_or(|patience| patience.has_answered() || patience.may_try(Instant::now()))
    }

    /// Another TV may take what the last one left unanswered.
    fn forget_television_fields(&mut self, output: HdmiOutput) {
        for field in HdmiTelevisionField::ALL {
            let target = QueryTarget::HdmiTelevision(output, field);
            self.hdmi_patience.remove(target.telnet());
        }
    }

    /// Takes how a read of the actor's own went: only a missing answer counts as a miss. A
    /// receiver in standby may leave out much it answers otherwise.
    fn note_background_read<T>(&mut self, service: HttpService, result: &Result<T, Error>) {
        let main_zone_on = self.snapshot.borrow().state.main.power == Some(true);
        let offers_overview = match service {
            HttpService::WebControl => self.auxiliary.offers_setup_overview(),
            HttpService::AppCommand => None,
        };
        if let Some(offered) = offers_overview {
            self.set_setup_overview_offered(offered);
        }
        let patience = match service {
            HttpService::WebControl => &mut self.web_control_patience,
            HttpService::AppCommand => &mut self.app_command_patience,
        };
        let had_given_up = patience.has_given_up();
        if matches!(result, Err(Error::Connection(_))) {
            if main_zone_on || had_given_up {
                patience.missed(Instant::now());
            }
            return;
        }
        patience.answered();
        if !had_given_up {
            return;
        }
        tracing::info!(?service, "answers again");
        match service {
            HttpService::WebControl => self.refresh_speaker_map(),
            HttpService::AppCommand if matches!(self.details, Details::Withheld) => {}
            HttpService::AppCommand => {
                self.read_device_services();
                self.schedule_availability_read(Instant::now());
            }
        }
    }

    fn set_setup_overview_offered(&mut self, offered: bool) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_setup_overview_offered(offered);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    /// One read per service once its pause is over; its answer brings the others back.
    fn retry_paused_services(&mut self, now: Instant) {
        if self.web_control_patience.take_retry(now) {
            self.read_audyssey();
        }
        if self.app_command_patience.take_retry(now) {
            self.read_receiver_names();
        }
    }

    fn finish_hdmi_round_if_done(&mut self, now: Instant) {
        let done = matches!(&self.hdmi_reads, HdmiReads::Running { round, .. } if round.is_done());
        if !done {
            return;
        }
        let HdmiReads::Running { round, queued } = std::mem::take(&mut self.hdmi_reads) else {
            return;
        };
        let read = round.outcome(&self.snapshot.borrow().hdmi_read);
        self.hdmi_reads = match (read.offered, queued) {
            (HdmiOffered::NotOffered, _) => HdmiReads::NotOffered {
                until: now + HDMI_RETRY,
            },
            (_, true) => HdmiReads::Waiting {
                until: now + HDMI_REREAD,
            },
            (_, false) => HdmiReads::Idle { ended: Some(now) },
        };
        self.snapshot
            .send_modify(|snapshot| snapshot.hdmi_read = read);
        self.publish(Event::HdmiRead);
    }

    fn read_audyssey(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        let auxiliary = Arc::clone(&self.auxiliary);
        self.audyssey_read = Some(Box::pin(async move {
            auxiliary.read_audyssey_calibrated().await
        }));
    }

    fn read_device_services(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        let auxiliary = Arc::clone(&self.auxiliary);
        self.services_read = Some(Box::pin(
            async move { auxiliary.read_device_services().await },
        ));
    }

    /// A failed read leaves the services unknown.
    fn on_device_services(&mut self, result: Result<DeviceServices, Error>) {
        self.note_background_read(HttpService::AppCommand, &result);
        let services = match result {
            Ok(services) => services,
            Err(error) => {
                tracing::debug!(%error, "device services unavailable");
                return;
            }
        };
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_device_services(services);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    fn read_due_headphones(&mut self, now: Instant) {
        if self.headphones_read.is_some() {
            return;
        }
        let first = self.headphones_due.take_if(|due| now >= *due);
        let again = self.headphones_again_due.take_if(|due| now >= *due);
        if first.or(again).is_none() || self.startup == Startup::Commands {
            return;
        }
        let auxiliary = Arc::clone(&self.auxiliary);
        self.headphones_read = Some(Box::pin(async move {
            auxiliary.read_headphones_searched().await
        }));
    }

    /// Without an answer to either question the receiver's own line is all there is, also after an
    /// earlier line was told as a search.
    fn on_headphones_searched(&mut self, result: Result<bool, Error>) {
        match result {
            Ok(searched) => {
                self.headphones_answered = true;
                self.update_state(|state| state.set_headphones_searched(searched));
            }
            Err(error) => {
                tracing::debug!(%error, "Bluetooth status unavailable");
                let is_last = self.headphones_again_due.is_none();
                if is_last && !self.headphones_answered {
                    self.update_state(|state| state.set_headphones_searched(false));
                }
            }
        }
    }

    fn read_receiver_names(&mut self) {
        if self.startup == Startup::Commands {
            return;
        }
        let auxiliary = Arc::clone(&self.auxiliary);
        self.names_read = Some(Box::pin(
            async move { auxiliary.read_receiver_names().await },
        ));
    }

    /// A failed read leaves the names unknown; the app then shows its own labels.
    fn on_receiver_names(&mut self, result: Result<ReceiverNames, Error>) {
        self.note_background_read(HttpService::AppCommand, &result);
        let names = match result {
            Ok(names) => names,
            Err(error) => {
                tracing::debug!(%error, "receiver names unavailable");
                return;
            }
        };
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_receiver_names(names);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    /// Not while the details are withheld: reading them begins with this.
    fn schedule_availability_read(&mut self, now: Instant) {
        if self.startup == Startup::Commands || matches!(self.details, Details::Withheld) {
            return;
        }
        if tells_menu_masks(self.capabilities.as_ref()) {
            self.menu_masks_due = Some(now + MENU_MASK_DEBOUNCE);
            self.menu_masks_again_due = Some(now + AVAILABILITY_DEBOUNCE);
            return;
        }
        self.availability_due = Some(now + AVAILABILITY_DEBOUNCE);
    }

    fn ask_for_menu_masks(&mut self) {
        // No ticket: the web has no answer in its place.
        let offer = Command::Query(QueryTarget::SetupValues(SetupQuery::VideoSelectOffer));
        self.enqueue(offer, Priority::Internal, Vec::new());
        self.menu_mask_tickets = MenuMask::ALL
            .map(|mask| {
                let query = Command::Query(QueryTarget::MenuMask(mask));
                self.enqueue(query, Priority::Internal, Vec::new())
            })
            .into();
    }

    /// Over the web once for a round of mask queries, however many of them stay unanswered.
    fn on_menu_mask_resolved(&mut self, ticket: u64, confirmed: bool, now: Instant) {
        let was_asked = self.menu_mask_tickets.remove(&ticket);
        if was_asked && !confirmed {
            self.menu_mask_tickets.clear();
            self.read_availability_over_the_web(now);
        }
    }

    fn read_availability_over_the_web(&mut self, due: Instant) {
        self.menu_masks_again_due = None;
        self.availability_due = Some(due);
    }

    /// The receiver also sends the masks on its own, but not after every change.
    fn on_menu_mask(&mut self, mask: MenuMask, digits: &str, now: Instant) {
        if !tells_menu_masks(self.capabilities.as_ref()) {
            return;
        }
        if let Some(plugged) = headphones_plugged(mask, digits) {
            self.update_state(|state| state.set_headphones_plugged(plugged));
        }
        let offers_imax = |told: &BTreeMap<SoundDetailKind, Availability>| {
            told.get(&SoundDetailKind::Imax) == Some(&Availability::Available)
        };
        let imax_compared = imax_was_compared(&self.snapshot.borrow().state.audio.sound_details);
        let told = mask
            .availability(digits)
            .filter(|told| imax_compared || !offers_imax(told));
        let Some(told) = told else {
            tracing::debug!(
                ?mask,
                digits,
                "menu mask not understood, asking over the web"
            );
            if self.startup != Startup::Commands && !matches!(self.details, Details::Withheld) {
                self.read_availability_over_the_web(now + MENU_MASK_DEBOUNCE);
            }
            return;
        };
        if self.availability_read.is_some() {
            self.told_during_availability_read.extend(told.clone());
        }
        self.update_state(|state| state.merge_sound_detail_availability(told));
    }

    fn update_state(&mut self, update: impl FnOnce(&mut ReceiverState) -> Option<Changed>) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = update(&mut snapshot.state);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    fn schedule_dirac_list_read(&mut self, now: Instant) {
        let query = Command::Query(QueryTarget::DiracSlotsPerSource);
        let is_withheld = matches!(self.details, Details::Withheld);
        if self.startup == Startup::Commands
            || is_withheld
            || self.encode_for_device(&query).is_err()
        {
            return;
        }
        self.dirac_list_due = Some(now + DIRAC_LIST_DEBOUNCE);
    }

    /// A read still running keeps the due time, so a trigger during it gets its own read.
    fn start_availability_read(&mut self) {
        if self.availability_read.is_some() {
            return;
        }
        self.availability_due = None;
        if !self.app_command_patience.may_try(Instant::now()) {
            return;
        }
        self.told_during_availability_read.clear();
        let auxiliary = Arc::clone(&self.auxiliary);
        self.availability_read = Some(Box::pin(async move {
            auxiliary.read_sound_detail_availability().await
        }));
    }

    /// A failed read keeps what is known; on a new connection that is nothing.
    fn on_sound_detail_availability(
        &mut self,
        result: Result<BTreeMap<SoundDetailKind, Availability>, Error>,
    ) {
        self.note_background_read(HttpService::AppCommand, &result);
        let mut availability = match result {
            Ok(availability) => availability,
            Err(error) => {
                tracing::debug!(%error, "sound detail availability unavailable");
                return;
            }
        };
        // Only the audio menu's digits tell it.
        let headphone_eq = SoundDetailKind::HeadphoneEq;
        let known = self
            .snapshot
            .borrow()
            .state
            .audio
            .sound_detail_availability
            .get(&headphone_eq)
            .copied();
        availability.extend(known.map(|offer| (headphone_eq, offer)));
        availability.append(&mut self.told_during_availability_read);
        self.update_state(|state| state.set_sound_detail_availability(availability));
    }

    /// A model without the page (or a failed read) leaves the flag unknown.
    fn on_audyssey(&mut self, result: Result<bool, Error>) {
        self.note_background_read(HttpService::WebControl, &result);
        let calibrated = match result {
            Ok(calibrated) => calibrated,
            Err(error) => {
                tracing::debug!(%error, "Audyssey calibration state unavailable");
                return;
            }
        };
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_audyssey_calibrated(calibrated);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    /// A read started on a previous connection could describe another signal or device.
    fn cancel_speaker_map_read(&mut self) {
        self.speaker_map_read = None;
        self.speaker_map_outdated = false;
    }

    /// HEOS describes its streaming module, so its media is only the receiver's while the main
    /// zone plays a HEOS source; the HEOS connection with its change events lives that long.
    fn follow_heos_source(&mut self) {
        // One-shot: the playback gate reads the source, and a session would only open a second
        // HEOS connection the command then closes.
        if self.startup == Startup::Commands {
            return;
        }
        if !self.heos_source_active() {
            self.clear_heos();
            self.set_playback(None);
            return self.set_media(None);
        }
        let idle = self.heos_session.is_none() && self.heos_retry_at.is_none();
        if idle {
            self.start_heos_session();
        }
    }

    fn heos_source_active(&self) -> bool {
        is_heos_source(self.snapshot.borrow().state.main.source.as_ref())
    }

    fn start_heos_session(&mut self) {
        self.heos_session = Some(HeosSession::start(Arc::clone(&self.auxiliary)));
        self.heos_started_at = Some(Instant::now());
    }

    /// Without publishing: callers either publish `Media(None)` or reset the whole state.
    fn clear_heos(&mut self) {
        self.heos_session = None;
        self.heos_retry_at = None;
        self.heos_failures = 0;
        self.auxiliary.set_following_media(false);
    }

    /// `None` from the session means it ended (HEOS failed); it is re-armed with backoff while the
    /// HEOS source stays active.
    fn on_heos_update(&mut self, update: Option<HeosUpdate>) {
        let Some(update) = update else {
            return self.on_heos_session_ended(Instant::now());
        };
        self.auxiliary.set_following_media(true);
        match update {
            HeosUpdate::Media(media) => self.set_media(media),
            HeosUpdate::Playback(playback) => self.set_playback(Some(playback)),
            HeosUpdate::PlaybackFailed(reason) => self.tell_playback_failure(reason),
        }
    }

    fn tell_playback_failure(&mut self, reason: Option<String>) {
        let now = Instant::now();
        let told = &mut self.told_playback_failures;
        told.retain(|(_, at)| now.saturating_duration_since(*at) < SAME_FAILURE);
        if told.iter().any(|(before, _)| *before == reason) {
            return;
        }
        told.push((reason.clone(), now));
        tracing::warn!(
            reason = reason.as_deref().unwrap_or("not told"),
            "HEOS stopped the playback"
        );
        self.publish(Event::PlaybackFailed { reason });
    }

    /// The title stays until the next session tells its own; only when that one fails without a
    /// word is it unknown. A title gone and back with every attempt blinked.
    fn on_heos_session_ended(&mut self, now: Instant) {
        self.heos_session = None;
        let has_told = self.auxiliary.following_media();
        self.auxiliary.set_following_media(false);
        let lasted = self
            .heos_started_at
            .map(|started| now.saturating_duration_since(started));
        if lasted.is_some_and(|lasted| lasted >= HEOS_SETTLED) {
            self.heos_failures = 0;
        }
        if has_told && self.heos_source_active() {
            let kept = self.snapshot.borrow().state.playback.clone();
            self.set_playback(kept.map(unfollowed));
        } else {
            self.set_playback(None);
            self.set_media(None);
        }
        if self.heos_source_active() {
            self.heos_retry_at = Some(now + next_backoff(&mut self.heos_failures));
        }
    }

    fn set_media(&mut self, media: Option<NowPlaying>) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_media(media);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    fn set_playback(&mut self, playback: Option<HeosPlayback>) {
        let mut changed = None;
        self.snapshot.send_if_modified(|snapshot| {
            changed = snapshot.state.set_playback(playback);
            changed.is_some()
        });
        if let Some(changed) = changed {
            self.publish(Event::Changed(changed));
        }
    }

    fn submit(&mut self, command: Command, asked_at: u64, loud: bool, reply: Reply) {
        if !self.takes_now(&command) {
            let error = Error::Connection(NOT_ONLINE.to_owned());
            return answer(vec![reply], &Err(error));
        }
        if let Err(error) = self.encode_for_device(&command) {
            return answer(vec![reply], &Err(error));
        }
        if self.switched_off.supersedes(&command, asked_at) {
            self.switched_off.note_dropped(&command, asked_at);
            return answer(vec![reply], &Err(Error::Superseded));
        }
        self.switched_off.note(&command, asked_at);
        self.drop_pointless(&command);
        self.enqueue_as_permitted(command, Priority::Application, vec![reply], asked_at, loud);
    }

    fn takes_now(&self, command: &Command) -> bool {
        if self.machine.state() == ConnectionState::Online {
            return true;
        }
        basic_command_zone(command)
            .is_some_and(|zone| self.snapshot.borrow().takes_basic_commands(zone))
    }

    /// The source requests and quick selects of a zone about to be switched off and what waited
    /// for them; their callers are answered.
    fn drop_pointless(&mut self, later: &Command) {
        let mut dropping = Dropping::by(later);
        let dropped = self.queue.drop_commands(|earlier| dropping.drops(earlier));
        for item in dropped {
            self.switched_off.note_dropped(&item.command, item.asked_at);
            let replies = self.queued_replies.remove(&item.ticket).unwrap_or_default();
            answer(replies, &Err(Error::Superseded));
        }
    }

    fn enqueue(&mut self, command: Command, priority: Priority, replies: Vec<Reply>) -> u64 {
        self.enqueue_as_permitted(command, priority, replies, 0, false)
    }

    fn enqueue_as_permitted(
        &mut self,
        command: Command,
        priority: Priority,
        mut replies: Vec<Reply>,
        asked_at: u64,
        loud: bool,
    ) -> u64 {
        let ticket = self.next_ticket;
        self.next_ticket += 1;
        let item = QueuedCommand {
            command,
            ticket,
            asked_at,
            loud,
        };
        if let Some(replaced) = self.queue.push(item, priority) {
            // The replaced caller gets the result of the command that is actually sent.
            let earlier = self.queued_replies.remove(&replaced.ticket);
            replies.extend(earlier.into_iter().flatten());
        }
        self.queued_replies.insert(ticket, replies);
        self.publish_queue_load(Instant::now());
        ticket
    }

    fn publish_queue_load(&self, now: Instant) {
        let mut waiting = Waiting::new(&self.confirmations, now);
        let load = self.queue.load(|command| waiting.waits(command));
        self.queue_load.send_if_modified(|published| {
            let changed = *published != load;
            *published = load;
            changed
        });
    }

    /// `MVMAX` follows the input signal, so the volume limit comes from the live state rather
    /// than from the capabilities read at connect, and applies while those are unknown.
    fn encode_for_device(&self, command: &Command) -> Result<String, Error> {
        let maximum_volume = self.snapshot.borrow().state.maximum_volume;
        Ok(encode_with_maximum_volume(
            command,
            self.capabilities.as_ref(),
            maximum_volume,
        )?)
    }

    async fn on_timer(&mut self) {
        let now = Instant::now();
        if let ConnectionState::Waiting { retry_at } = self.machine.state()
            && now >= retry_at
        {
            return self.start_connecting(now);
        }
        if self.machine.connect_deadline_passed(now) {
            let error = Error::Connection(format!(
                "connecting or the first round of queries took longer than {CONNECT_DEADLINE:?}"
            ));
            return self.fail(now, error);
        }
        if self.machine.liveness_failed(now) {
            let error = Error::Connection("no answer to the liveness probe".to_owned());
            return self.fail(now, error);
        }
        if self.machine.liveness_due(now) {
            let probe = Command::Query(QueryTarget::SystemPower);
            self.enqueue(probe, Priority::Internal, Vec::new());
            self.machine.on_liveness_probe_sent(now);
        }
        // Ahead of the background reads: a caller waits for the answer.
        for query in self.confirmations.ask_again(now) {
            self.enqueue(Command::Query(query), Priority::Application, Vec::new());
        }
        let all_zone_stereo_ran = self.confirmations.all_zone_stereo_runs();
        for resolved in self.confirmations.expire(now) {
            self.on_resolved(resolved, now);
        }
        if all_zone_stereo_ran && !self.confirmations.all_zone_stereo_runs() {
            self.all_zone_stereo_query_due = Some(now);
        }
        if self
            .device_info_retry_at
            .is_some_and(|retry_at| now >= retry_at)
        {
            // Exempt from waiting for an empty queue: the read is plain HTTP on 8080, not
            // `/ajax`, and gated commands stay refused until it succeeds.
            self.device_info_retry_at = None;
            self.start_device_info_read();
        }
        self.retry_paused_services(now);
        if self.availability_due.is_some_and(|due| now >= due) {
            self.start_availability_read();
        }
        self.read_due_headphones(now);
        let first = self.menu_masks_due.take_if(|due| now >= *due);
        let again = self.menu_masks_again_due.take_if(|due| now >= *due);
        if first.or(again).is_some() {
            self.ask_for_menu_masks();
        }
        if self.speaker_digits_due.take_if(|due| now >= *due).is_some() {
            self.read_unpushed(QueryTarget::InputChannels);
            self.read_unpushed(QueryTarget::ActiveSpeakers);
        }
        if self.dirac_list_due.take_if(|due| now >= *due).is_some() {
            self.read_unpushed(QueryTarget::DiracSlotsPerSource);
        }
        if self
            .dirac_slot_query_due
            .take_if(|due| now >= *due)
            .is_some()
        {
            self.ask_for_unknown_dirac_slot();
        }
        if self
            .all_zone_stereo_query_due
            .take_if(|due| now >= *due)
            .is_some()
        {
            self.ask_for_all_zone_stereo(now);
        }
        let held_is_due = self
            .held_volume_limit
            .as_ref()
            .is_some_and(|(_, taken_at)| now >= *taken_at);
        if let Some((limit, _)) = self.held_volume_limit.take_if(|_| held_is_due) {
            self.apply(limit);
        }
        if self.hdmi_wait_until().is_some_and(|until| now >= until) {
            self.hdmi_reads = HdmiReads::Idle { ended: None };
            self.request_hdmi_round(now);
        }
        if self.heos_retry_at.is_some_and(|retry_at| now >= retry_at) {
            self.heos_retry_at = None;
            self.follow_heos_source();
        }
        if self
            .channel_layout_read_at
            .take_if(|read_at| now >= *read_at)
            .is_some()
        {
            self.read_unpushed(QueryTarget::ChannelLayout);
        }
        if self
            .resolution_read_at
            .take_if(|read_at| now >= *read_at)
            .is_some()
        {
            // In standby the receiver has no picture to report.
            let main_zone_on = self.snapshot.borrow().state.main.power == Some(true);
            if main_zone_on {
                self.read_unpushed(QueryTarget::Resolution);
            }
            self.schedule_resolution_poll(now);
        }
        self.send_ready(now).await;
        // After the send: a recall on its way is what holds a source request back.
        self.publish_queue_load(now);
    }

    async fn send_ready(&mut self, now: Instant) {
        if self.writer.is_none() {
            return;
        }
        let mut waiting = Waiting::new(&self.confirmations, now);
        let first_round_runs = self.synchronisation.is_some();
        let popped = self
            .queue
            .pop_ready(now, first_round_runs, |command| waiting.waits(command));
        let Some(item) = popped else {
            return;
        };
        let replies = self.queued_replies.remove(&item.ticket).unwrap_or_default();
        if let Err(refusal) = self.check_quiet(&item, now) {
            answer(replies, &Err(Error::QuietLimit(refusal)));
            return self.on_resolved(resolved(item.ticket, false), now);
        }
        let line = match self.encode_for_device(&item.command) {
            Ok(line) => line,
            Err(error) => {
                answer(replies, &Err(error));
                return self.on_resolved(resolved(item.ticket, false), now);
            }
        };
        let rule = item.command.confirmation();
        let is_reported = self.is_reported(&item.command, &rule);
        let may_still_move = matches!(&rule, ConfirmationRule::Exact(expected)
            if self.confirmations.may_move_besides(expected, now)
                || self.is_dirac_slot_unreported(expected));
        if is_reported && !may_still_move {
            let confirmation = Confirmation {
                line,
                latency: Duration::ZERO,
                sent: false,
            };
            answer(replies, &Ok(confirmation));
            return self.on_resolved(resolved(item.ticket, true), now);
        }
        let command = item.command.clone();
        self.confirmations
            .expect(item.ticket, line.clone(), command, now, replies);
        let Some(writer) = self.writer.as_mut() else {
            return;
        };
        // A peer that stops reading fills the socket buffer; the write must not stall the actor.
        let sent = tokio::time::timeout(LIVENESS_DEADLINE, writer.send(&line)).await;
        let result = sent.unwrap_or_else(|_| {
            Err(Error::Connection(format!(
                "telnet write took longer than {LIVENESS_DEADLINE:?}"
            )))
        });
        if let Err(error) = result {
            return self.fail(now, error);
        }
        if let Some(resolved) = self.confirmations.written(item.ticket) {
            self.on_resolved(resolved, now);
        }
        if item.command == (Command::SystemPower { on: true }) {
            self.queue.hold_after_power_on(now);
        }
        if is_reported {
            self.ask_after_set(&item.command);
        }
    }

    /// The last check before a volume change goes out, against the state it would start from
    /// now: callers check when asking, but a recall or the remote may have moved the volume
    /// while the command waited. While a recall or a switched-on zone may still bring another
    /// volume, a step up has no known start.
    fn check_quiet(&self, item: &QueuedCommand, now: Instant) -> Result<(), QuietRefusal> {
        if let Command::SetVolume { volume, .. } = item.command {
            check_volume(volume.decibels(), item.loud)?;
        }
        let state = &self.snapshot.borrow().state;
        check_step(&item.command, item.loud, state)?;
        let Command::StepVolume { zone, up: true } = item.command else {
            return Ok(());
        };
        let moving = zone_volume(state, zone).is_some_and(|volume| {
            let change = StateChange::ZoneVolume { zone, volume };
            self.confirmations.may_move_besides(&change, now)
        });
        if moving && !item.loud {
            return Err(QuietRefusal::UnknownVolume);
        }
        Ok(())
    }

    /// The slot shown then comes from the list or still from an earlier source.
    fn is_dirac_slot_unreported(&self, expected: &StateChange) -> bool {
        self.dirac_slot_awaited && matches!(expected, StateChange::DiracActiveSlot(_))
    }

    /// Follows a set of the value already reported, sent because that value may still move, with
    /// the value's query: when it did not move, the receiver sends no echo and only the query's
    /// answer confirms the set.
    fn ask_after_set(&mut self, command: &Command) {
        let nothing_known = ReceiverState::default();
        let query = match command {
            // The curves of the single speakers would not carry the line of a pair or all.
            Command::SetEqualizerCurve(curve) => {
                let told = curve.target.speakers().curves();
                Some(QueryTarget::SetupValues(told.query()))
            }
            _ => unread_value_query(&nothing_known, command),
        };
        if let Some(query) = query {
            self.enqueue(Command::Query(query), Priority::Internal, Vec::new());
        }
    }

    /// The receiver sends no echo for a value it already has, so sending would only end in
    /// `Unconfirmed`. Resolving without a send is preferred over a confirming query: the
    /// broadcast bus keeps the state current, so the query could only repeat what it holds,
    /// at the cost of a paced slot. Not while a sent command of the same kind still waits,
    /// because the receiver may yet move away from the value. Quick select recall and the
    /// sleep timer are actions, not value setters: recalling the current slot reapplies its
    /// settings and setting the timer restarts it, so they are always sent. So is a set followed
    /// by its query (`Command::query_after`): the receiver does not tell every change of those values
    /// (the on-screen menu closes by timeout, its own menu changes a setup value), so the one held
    /// may be stale. A value never read is not reported either: a line of a list not yet complete
    /// changes no value and would pass for one already held.
    fn is_reported(&self, command: &Command, rule: &ConfirmationRule) -> bool {
        let is_action = matches!(
            command,
            Command::QuickSelectRecall { .. } | Command::Sleep { .. }
        );
        if is_action || command.query_after().is_some() {
            return false;
        }
        let ConfirmationRule::Exact(expected) = rule else {
            return false;
        };
        if self.confirmations.may_change(expected) {
            return false;
        }
        // `apply` reports whether a value would change; a scratch copy reuses that comparison.
        let mut scratch = self.snapshot.borrow().state.clone();
        if unread_value_query(&scratch, command).is_some() {
            return false;
        }
        // The line for all or a pair may tell the value while some of their speakers differ.
        if let Command::SetEqualizerCurve(curve) = command {
            let told = scratch.speaker_curves(curve.target);
            return told.is_some_and(|told| told.common() == Some(curve.tenths));
        }
        scratch.apply(expected.clone()).is_none()
    }

    fn on_resolved(&mut self, resolved: Resolved, now: Instant) {
        self.on_hdmi_resolved(resolved.ticket, resolved.confirmed, now);
        self.on_menu_mask_resolved(resolved.ticket, resolved.confirmed, now);
        self.asked_ahead
            .on_resolved(resolved.ticket, resolved.confirmed);
        if let Details::Asked { outstanding } = &mut self.details {
            outstanding.remove(&resolved.ticket);
        }
        if self.setup_rereads.ends_round(resolved.ticket) {
            self.reread_setup_values();
        }
        let Some(SynchronisationPhase::Querying(round)) = &mut self.synchronisation else {
            return;
        };
        match round.on_resolved(resolved.ticket, resolved.confirmed) {
            Progress::Running => {}
            Progress::Complete => self.complete_synchronisation(now),
            Progress::Failed => {
                let error = Error::Connection("receiver left the power query unanswered".into());
                self.fail(now, error);
            }
        }
    }

    fn complete_synchronisation(&mut self, now: Instant) {
        self.synchronisation = None;
        if !self.machine.on_synchronised(now) {
            return;
        }
        self.publish_connection();
        let first = self.next_ticket;
        // Ahead of the several dozen reads that follow.
        let is_outdated = std::mem::take(&mut self.first_round_outdated);
        if is_outdated {
            self.read_unpushed(QueryTarget::ChannelLayout);
            self.read_unpushed(QueryTarget::Resolution);
            self.read_unpushed(QueryTarget::OnScreenMenu);
        }
        self.read_after_online(now);
        self.await_details_since(first);
        // Again, in case the source changed so late that the picture had not settled.
        if is_outdated {
            self.resolution_read_at = Some(now + RESOLUTION_SETTLE);
        }
        if self.capabilities.is_none() {
            self.schedule_device_info_retry(now);
        }
    }

    /// Everything read once the receiver is online; run again when device info recovers, since
    /// the HTTP reads among them fail without retry while HTTP is down.
    fn read_after_online(&mut self, now: Instant) {
        let is_wanted = *self.details_wanted.borrow_and_update();
        self.refresh_speaker_map();
        if is_wanted {
            self.begin_details();
        } else {
            self.details = Details::Withheld;
        }
        // Ahead of the rest: HDR and colour depth are looked at, most of the details seldom.
        self.request_hdmi_round(now);
        if is_wanted {
            self.read_details(now);
        }
        self.schedule_resolution_poll(now);
    }

    fn begin_details(&mut self) {
        self.details = Details::Asked {
            outstanding: BTreeSet::new(),
        };
        self.read_sound_mode_menu();
    }

    fn read_details(&mut self, now: Instant) {
        self.read_audyssey();
        self.ask_for_details();
        self.schedule_availability_read(now);
        self.read_device_services();
        self.read_receiver_names();
        self.schedule_dirac_list_read(now);
    }

    /// Before the receiver is online nothing is withheld yet: going online decides.
    fn read_withheld_details(&mut self, now: Instant) {
        let is_wanted = *self.details_wanted.borrow_and_update();
        let is_withheld = matches!(self.details, Details::Withheld);
        if !(is_wanted && is_withheld && self.may_reread()) {
            return;
        }
        let first = self.next_ticket;
        self.begin_details();
        self.read_details(now);
        self.await_details_since(first);
    }

    /// Every question queued from the ticket `first` on belongs to the reads after going online.
    fn await_details_since(&mut self, first: u64) {
        if let Details::Asked { outstanding } = &mut self.details {
            outstanding.extend(first..self.next_ticket);
        }
        self.publish_details_expected();
    }

    /// Later reads of the same values, after a change of the source for example, expect nothing new.
    fn note_details_read(&mut self) {
        let Details::Asked { outstanding } = &self.details else {
            return;
        };
        let is_online = self.machine.state() == ConnectionState::Online;
        if is_online && outstanding.is_empty() && !self.still_reads_details() {
            self.details = Details::Read;
            self.publish_details_expected();
        }
    }

    /// Whether a read runs or is due whose questions are not among the outstanding ones.
    fn still_reads_details(&self) -> bool {
        let reads_over_http = self.audyssey_read.is_some()
            || self.services_read.is_some()
            || self.names_read.is_some()
            || self.hdmi_page_read.is_some();
        let reads_availability = self.availability_read.is_some()
            || self.availability_due.is_some()
            || self.menu_masks_due.is_some()
            || self.menu_masks_again_due.is_some()
            || !self.menu_mask_tickets.is_empty();
        let reads_hdmi = matches!(self.hdmi_reads, HdmiReads::Running { .. });
        reads_over_http || reads_availability || reads_hdmi
    }

    fn publish_details_expected(&self) {
        let may_come = self.capabilities.is_none() || !matches!(self.details, Details::Read);
        let expected = may_come && self.startup != Startup::Commands;
        self.snapshot.send_if_modified(|snapshot| {
            let changed = snapshot.details_expected != expected;
            snapshot.details_expected = expected;
            changed
        });
    }

    /// Every error of the link — I/O, end of stream, an over-long line, a missed deadline —
    /// ends the connection and schedules the next attempt.
    fn fail(&mut self, now: Instant, error: Error) {
        tracing::warn!(%error, "receiver connection lost");
        self.reader = None;
        self.writer = None;
        self.connecting = None;
        self.device_info_read = None;
        self.volume_display_read = None;
        self.cancel_speaker_map_read();
        self.hdmi_page_read = None;
        self.hdmi_page_outputs.clear();
        self.hdmi_page_answers_for.clear();
        self.hdmi_patience.clear();
        self.web_control_patience = Patience::default();
        self.app_command_patience = Patience::default();
        self.audyssey_read = None;
        self.availability_read = None;
        self.availability_due = None;
        self.menu_masks_due = None;
        self.menu_masks_again_due = None;
        self.menu_mask_tickets.clear();
        self.told_during_availability_read.clear();
        self.services_read = None;
        self.names_read = None;
        self.headphones_read = None;
        self.headphones_due = None;
        self.headphones_again_due = None;
        self.held_volume_limit = None;
        self.resolution_read_at = None;
        self.channel_layout_read_at = None;
        self.dirac_list_due = None;
        self.speaker_digits_due = None;
        self.dirac_slot_from_list = false;
        self.dirac_slot_awaited = false;
        self.dirac_slot_query_due = None;
        self.all_zone_stereo_query_due = None;
        self.publish_dirac_slot_wait();
        self.hdmi_reads = HdmiReads::default();
        self.synchronisation = None;
        self.device_info_retry_at = None;
        self.device_info_failures = 0;
        let lost = match error {
            Error::Connection(_) => error,
            other => Error::Connection(other.to_string()),
        };
        // The connection is published before the queue frees its waiters: a write waiting for
        // the queue checks the connection the moment it goes on.
        self.machine.on_failure(now);
        self.publish_connection();
        self.answer_waiting(&lost, now);
    }

    fn stop(&mut self) {
        let now = Instant::now();
        self.reader = None;
        self.writer = None;
        self.clear_heos();
        self.machine.on_shutdown();
        self.publish_connection();
        self.answer_waiting(&Error::Shutdown, now);
    }

    fn answer_waiting(&mut self, error: &Error, now: Instant) {
        self.confirmations.fail_all(error);
        for (_, replies) in self.queued_replies.drain() {
            answer(replies, &Err(error.clone()));
        }
        self.queue = CommandQueue::new(now);
        self.publish_queue_load(now);
    }

    fn publish_connection(&mut self) {
        let state = self.machine.state();
        self.snapshot
            .send_modify(|snapshot| snapshot.connection = state);
        self.publish(Event::Connection(state));
    }

    fn publish(&self, event: Event) {
        // Having no subscriber is normal; the snapshot still holds everything.
        let _ = self.events.send(event);
    }
}

/// What is still shown of `playback` while no session follows it: nothing can be done with it.
fn unfollowed(playback: HeosPlayback) -> HeosPlayback {
    HeosPlayback {
        can_seek: false,
        queue_stale: true,
        ..playback
    }
}

/// The next delay of `BACKOFF_STEPS` after `failures` failures in a row, counting this one.
fn next_backoff(failures: &mut usize) -> Duration {
    let step = (*failures).min(BACKOFF_STEPS.len() - 1);
    *failures += 1;
    BACKOFF_STEPS[step]
}

fn resolved(ticket: u64, confirmed: bool) -> Resolved {
    Resolved { ticket, confirmed }
}

pub(crate) async fn completion<Output>(
    slot: &mut Option<Pin<Box<dyn Future<Output = Output> + Send + '_>>>,
) -> Output {
    match slot {
        Some(future) => future.await,
        None => std::future::pending().await,
    }
}

async fn next_heos_update(session: &mut Option<HeosSession>) -> Option<HeosUpdate> {
    match session {
        Some(session) => session.updates.recv().await,
        None => std::future::pending().await,
    }
}

async fn next_line(reader: &mut Option<TelnetReader>) -> Result<Vec<u8>, Error> {
    match reader {
        Some(reader) => reader.next_line().await,
        None => std::future::pending().await,
    }
}

pub(crate) async fn sleep_until(wake_at: Option<Instant>) {
    match wake_at {
        Some(wake_at) => tokio::time::sleep_until(wake_at).await,
        None => std::future::pending().await,
    }
}

fn is_all_zone_stereo_told(changed: &Changed) -> bool {
    matches!(
        changed,
        Changed::SetupValue(SetupValueKind::AllZoneStereo, _)
    )
}

/// The receiver's top volume, which it reports as the limit after many sets (every probe of
/// 2026-10-25 showed 98).
fn is_wrong_volume_limit(change: &StateChange) -> bool {
    matches!(
        change,
        StateChange::MaximumVolume(limit) if limit.absolute() == MAXIMUM_SET_VOLUME
    )
}

/// Checked before the first request: the switch to NET would change the source for nothing.
fn require_playable(entry: &BrowseEntry) -> Result<(), Error> {
    if entry.playable {
        return Ok(());
    }
    Err(Error::Unsupported(ENTRY_ONLY_OPENS.to_owned()))
}
