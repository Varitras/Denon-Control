//! The mirror of one receiver: what the UI shows, whether it may send, and what is awaiting a
//! confirmation. Time is passed in as plain seconds so nothing here depends on a window.

use std::collections::{BTreeMap, VecDeque};

use denon_core::{
    Capabilities, Command, Confirmation, ConnectionState, Error, Event, KnownSoundMode,
    MAXIMUM_QUIET_DECIBELS, MAXIMUM_SET_DECIBELS, ReceiverState, Snapshot, Zone,
};

use super::action::{Action, ControlId, Outcome, Refusal, to_command};
use super::throttle::VolumeThrottle;
use crate::text::Text;

/// Zone 2 exists on receivers that report at least this many zones.
const ZONES_WITH_ZONE2: u8 = 2;

/// Above the core's one second confirmation deadline plus queue pacing. A UI safety net only:
/// normally the bridge reports the result first.
pub const PENDING_TIMEOUT_SECONDS: f64 = 3.0;

/// Requests of one control that were sent and have no result yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub control: ControlId,
    /// Send times on the caller's clock, oldest first; a slider drag can have several in flight.
    sent_at: VecDeque<f64>,
}

impl Pending {
    /// When the oldest still unanswered request was sent. The timeout counts from here, so a
    /// request that was answered never keeps it running.
    pub fn since(&self) -> Option<f64> {
        self.sent_at.front().copied()
    }

    pub fn in_flight(&self) -> usize {
        self.sent_at.len()
    }
}

/// The last problem worth telling the user about.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// The receiver or the guard rejected the request.
    Refused(Refusal),
    /// The receiver did not echo the request in time.
    Unconfirmed,
    /// The connection was down or shut down.
    Unreachable,
}

#[derive(Debug, Clone)]
pub struct DeviceModel {
    pub name: String,
    pub connection: ConnectionState,
    /// Always the receiver's own report; a control shows this, never what was clicked.
    pub state: ReceiverState,
    pub capabilities: Option<Capabilities>,
    /// The connection was lost after having been online: `state` is the last known, not live.
    pub stale: bool,
    pending: BTreeMap<ControlId, Pending>,
    throttles: BTreeMap<Zone, VolumeThrottle>,
    notice: Option<Notice>,
    has_been_online: bool,
}

impl DeviceModel {
    pub fn from_snapshot(name: impl Into<String>, snapshot: Snapshot) -> Self {
        let mut model = Self {
            name: name.into(),
            connection: ConnectionState::Disconnected,
            state: ReceiverState::default(),
            capabilities: None,
            stale: false,
            pending: BTreeMap::new(),
            throttles: BTreeMap::new(),
            notice: None,
            has_been_online: false,
        };
        model.resync(snapshot);
        model
    }

    /// Replaces everything with a fresh snapshot; also the recovery after the event stream lagged.
    pub fn resync(&mut self, snapshot: Snapshot) {
        self.state = snapshot.state;
        self.capabilities = snapshot.capabilities;
        self.set_connection(snapshot.connection);
    }

    /// `snapshot` is only called for events that change the state: the core has already applied
    /// the change, so the model re-reads instead of repeating the core's rules.
    pub fn apply(&mut self, event: &Event, snapshot: impl FnOnce() -> Snapshot) {
        match event {
            Event::Changed(_) | Event::StateReset => self.resync(snapshot()),
            Event::Connection(connection) => self.set_connection(*connection),
            Event::UnrecognisedLine(_) => {}
        }
    }

    fn set_connection(&mut self, connection: ConnectionState) {
        self.connection = connection;
        match connection {
            ConnectionState::Online => {
                self.has_been_online = true;
                self.stale = false;
            }
            ConnectionState::Synchronising => {}
            ConnectionState::Disconnected
            | ConnectionState::Connecting
            | ConnectionState::Waiting { .. } => self.stale = self.has_been_online,
        }
    }

    pub fn can_control(&self) -> bool {
        self.connection == ConnectionState::Online
    }

    pub fn zone_available(&self, zone: Zone) -> bool {
        match zone {
            Zone::Main => true,
            Zone::Zone2 => self
                .capabilities
                .as_ref()
                .is_some_and(|capabilities| capabilities.zones >= ZONES_WITH_ZONE2),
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

    /// Sources the receiver marks as used, as (token, display name); the name is the user's
    /// rename when there is one.
    pub fn sources_in_use(&self) -> Vec<(String, String)> {
        self.state
            .sources
            .iter()
            .filter(|(_, info)| info.used == Some(true))
            .map(|(token, info)| {
                let name = info.name.as_deref().filter(|name| !name.is_empty());
                (token.clone(), name.unwrap_or(token).to_owned())
            })
            .collect()
    }

    pub fn dirac_slots(&self) -> Vec<(u8, String)> {
        self.state
            .audio
            .dirac_slots
            .iter()
            .map(|(index, slot)| {
                let name = slot.name.as_deref().filter(|name| !name.is_empty());
                (
                    *index,
                    name.map_or_else(|| index.to_string(), str::to_owned),
                )
            })
            .collect()
    }

    /// Call whenever time has passed. Marks requests nobody answered as unconfirmed and returns
    /// the volumes whose throttle interval is over; the caller sends them and reports each
    /// result under the returned control.
    pub fn tick(&mut self, now: f64, loud: bool) -> Vec<(ControlId, Command)> {
        self.expire_stale(now);
        let zones: Vec<Zone> = self.throttles.keys().copied().collect();
        zones
            .into_iter()
            .filter_map(|zone| self.flush_volume(zone, now, loud))
            .collect()
    }

    /// The next time `tick` has something to do, for `request_repaint_after`; `None` when idle.
    pub fn next_deadline(&self) -> Option<f64> {
        let timeouts = self
            .pending
            .values()
            .filter_map(Pending::since)
            .map(|since| since + PENDING_TIMEOUT_SECONDS);
        let flushes = self
            .throttles
            .values()
            .filter_map(VolumeThrottle::next_deadline);
        timeouts.chain(flushes).reduce(f64::min)
    }

    pub fn pending(&self, control: ControlId) -> Option<&Pending> {
        self.pending.get(&control)
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// Decides what an action does. A control that still awaits its confirmation drops further
    /// actions (each stepper step is confirmed before the next), except absolute volumes, which
    /// the zone's throttle paces: a volume that comes too soon is `Deferred` until `tick`.
    pub fn submit(&mut self, action: &Action, now: f64, loud: bool) -> Outcome {
        let control = action.control();
        let waiting = self.pending.contains_key(&control) && !action.ignores_pending();
        if !self.can_control() || waiting {
            return Outcome::Dropped;
        }
        let command = match to_command(action, self, loud) {
            Ok(command) => command,
            Err(refusal) => {
                self.notice = Some(Notice::Refused(refusal));
                return Outcome::Refused;
            }
        };
        if self.throttle_defers(action, now) {
            return Outcome::Deferred;
        }
        self.register_sent(control, now);
        Outcome::Send(command)
    }

    /// Whether the throttle holds the action back. A step sent now makes an older waiting
    /// volume of that zone obsolete.
    fn throttle_defers(&mut self, action: &Action, now: f64) -> bool {
        match action {
            Action::SetVolume { zone, decibels } => self
                .throttles
                .entry(*zone)
                .or_default()
                .offer(now, *decibels)
                .is_none(),
            Action::StepVolume { zone, .. } => {
                self.throttles.entry(*zone).or_default().discard_waiting();
                false
            }
            _ => false,
        }
    }

    fn register_sent(&mut self, control: ControlId, now: f64) {
        self.pending
            .entry(control)
            .or_insert_with(|| Pending {
                control,
                sent_at: VecDeque::new(),
            })
            .sent_at
            .push_back(now);
    }

    fn flush_volume(&mut self, zone: Zone, now: f64, loud: bool) -> Option<(ControlId, Command)> {
        let decibels = self.throttles.get_mut(&zone)?.due(now)?;
        if !self.can_control() {
            return None;
        }
        let action = Action::SetVolume { zone, decibels };
        match to_command(&action, self, loud) {
            Ok(command) => {
                let control = action.control();
                self.register_sent(control, now);
                Some((control, command))
            }
            Err(refusal) => {
                self.notice = Some(Notice::Refused(refusal));
                None
            }
        }
    }

    fn expire_stale(&mut self, now: f64) {
        let before = self.pending.len();
        self.pending.retain(|_, pending| {
            let expires_at = pending.since().map(|since| since + PENDING_TIMEOUT_SECONDS);
            expires_at.is_none_or(|expires_at| now < expires_at)
        });
        if self.pending.len() < before {
            self.notice = Some(Notice::Unconfirmed);
        }
    }

    /// Releases the newest request, one that was submitted but never reached the receiver.
    pub fn cancel_pending(&mut self, control: ControlId) {
        self.release(control, VecDeque::pop_back);
    }

    fn release(&mut self, control: ControlId, take: fn(&mut VecDeque<f64>) -> Option<f64>) {
        let Some(pending) = self.pending.get_mut(&control) else {
            return;
        };
        take(&mut pending.sent_at);
        if pending.sent_at.is_empty() {
            self.pending.remove(&control);
        }
    }

    /// Answers the oldest request of a control; results arrive in send order. The control shows
    /// `state` again either way: the receiver's value is the only truth.
    pub fn on_result(&mut self, control: ControlId, result: Result<Confirmation, Error>) {
        self.release(control, VecDeque::pop_front);
        self.notice = match result {
            Ok(_) => None,
            Err(Error::Unconfirmed { .. }) => Some(Notice::Unconfirmed),
            Err(Error::Connection(_) | Error::Shutdown) => Some(Notice::Unreachable),
            Err(other) => {
                tracing::warn!(error = %other, ?control, "request refused");
                Some(Notice::Refused(Refusal::from(&other)))
            }
        };
    }
}

type SoundModeGroup = (Text, &'static [KnownSoundMode]);

const STEREO_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::Direct,
    KnownSoundMode::PureDirect,
    KnownSoundMode::Stereo,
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
];

const MULTI_CHANNEL_INPUT_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::MultiChIn,
    KnownSoundMode::MultiChIn71,
    KnownSoundMode::MultiChInWithDolbySurround,
    KnownSoundMode::MultiChInWithNeuralX,
    KnownSoundMode::MultiChInWithVirtualX,
];

const OTHER_MODES: &[KnownSoundMode] = &[
    KnownSoundMode::MultiChannelStereo,
    KnownSoundMode::RockArena,
    KnownSoundMode::JazzClub,
    KnownSoundMode::MonoMovie,
    KnownSoundMode::Matrix,
    KnownSoundMode::VideoGame,
    KnownSoundMode::Auro3d,
    KnownSoundMode::Auro2dSurround,
    KnownSoundMode::MpegH,
    KnownSoundMode::NeuralX,
    KnownSoundMode::VirtualX,
];

const SOUND_MODE_GROUPS: &[SoundModeGroup] = &[
    (Text::SoundGroupStereo, STEREO_MODES),
    (Text::SoundGroupDolby, DOLBY_MODES),
    (Text::SoundGroupDts, DTS_MODES),
    (Text::SoundGroupMultiChannelInput, MULTI_CHANNEL_INPUT_MODES),
    (Text::SoundGroupOther, OTHER_MODES),
];

/// The sound modes the dashboard offers, grouped for the picker. Every known mode is in exactly
/// one group.
pub fn sound_mode_groups() -> &'static [(Text, &'static [KnownSoundMode])] {
    SOUND_MODE_GROUPS
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::time::Duration;

    use denon_core::{
        Capabilities, Changed, ConnectionState, Error, Event, KnownSoundMode, MAXIMUM_SET_DECIBELS,
        QuietRefusal, ReceiverState, Snapshot, SourceInfo, Volume, Zone,
    };
    use tokio::time::Instant;

    use super::*;
    use crate::model::action::{Action, ControlId, Outcome, Refusal};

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
        }
    }

    fn snapshot(connection: ConnectionState, zones: u8) -> Snapshot {
        Snapshot {
            connection,
            state: ReceiverState::default(),
            capabilities: Some(capabilities(zones)),
        }
    }

    fn online_model() -> DeviceModel {
        DeviceModel::from_snapshot("Living room", snapshot(ConnectionState::Online, 2))
    }

    fn no_snapshot() -> Snapshot {
        panic!("the snapshot must not be read for this event");
    }

    fn volume(decibels: f32) -> Volume {
        Volume::from_decibels(decibels).unwrap()
    }

    fn confirmation() -> denon_core::Confirmation {
        denon_core::Confirmation {
            line: "MV50".to_owned(),
            latency: Duration::ZERO,
            sent: true,
        }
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
    fn offline_marks_stale_and_online_clears() {
        let mut model = online_model();
        assert!(!model.stale);
        let waiting = ConnectionState::Waiting {
            retry_at: Instant::now(),
        };
        model.apply(&Event::Connection(waiting), no_snapshot);
        assert!(model.stale);
        assert!(!model.can_control());
        model.apply(&Event::Connection(ConnectionState::Connecting), no_snapshot);
        assert!(model.stale);
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(!model.stale);
        assert!(model.can_control());
    }

    #[test]
    fn connecting_before_the_first_online_is_not_stale() {
        let mut model =
            DeviceModel::from_snapshot("Living room", snapshot(ConnectionState::Disconnected, 2));
        model.apply(&Event::Connection(ConnectionState::Connecting), no_snapshot);
        assert!(!model.stale);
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
            model.submit(&ceiling, 1.0, true),
            Outcome::Send(_)
        ));
    }

    #[test]
    fn sources_show_renamed_names_in_use_only() {
        let mut model = online_model();
        let source = |name: Option<&str>, used| SourceInfo {
            name: name.map(str::to_owned),
            used,
        };
        let sources = &mut model.state.sources;
        sources.insert("BD".to_owned(), source(Some("Player"), Some(true)));
        sources.insert("TV".to_owned(), source(None, Some(true)));
        sources.insert("CD".to_owned(), source(Some("Old"), Some(false)));
        sources.insert("NET".to_owned(), source(Some("Net"), None));
        assert_eq!(
            model.sources_in_use(),
            vec![
                ("BD".to_owned(), "Player".to_owned()),
                ("TV".to_owned(), "TV".to_owned()),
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
        let grouped: Vec<KnownSoundMode> = sound_mode_groups()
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

    #[test]
    fn refused_command_returns_control_to_receiver_value() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let outcome = model.submit(
            &Action::SetVolume {
                zone: Zone::Main,
                decibels: -20.0,
            },
            1.0,
            false,
        );
        assert!(matches!(outcome, Outcome::Send(_)));
        assert!(model.pending(ControlId::Volume(Zone::Main)).is_some());
        model.on_result(
            ControlId::Volume(Zone::Main),
            Err(Error::DeviceReported("4".to_owned())),
        );
        assert!(model.pending(ControlId::Volume(Zone::Main)).is_none());
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::DeviceReported))
        );
        assert_eq!(model.state.main.volume, Some(volume(-30.0)));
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
            model.on_result(ControlId::Source, Err(error));
            assert_eq!(model.notice(), Some(&Notice::Refused(expected)));
        }
    }

    #[test]
    fn unconfirmed_and_unreachable_results_set_their_notice() {
        let mut model = online_model();
        let control = ControlId::Mute(Zone::Main);
        let unconfirmed = Error::Unconfirmed {
            command: "MUON".to_owned(),
        };
        model.on_result(control, Err(unconfirmed));
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
        model.on_result(control, Err(Error::Shutdown));
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
        model.on_result(control, Err(Error::Connection("down".to_owned())));
        assert_eq!(model.notice(), Some(&Notice::Unreachable));
    }

    #[test]
    fn a_confirmation_clears_pending_and_the_notice() {
        let mut model = online_model();
        model.on_result(ControlId::Mute(Zone::Main), Err(Error::Shutdown));
        model.submit(
            &Action::Mute {
                zone: Zone::Main,
                muted: true,
            },
            1.0,
            false,
        );
        model.on_result(ControlId::Mute(Zone::Main), Ok(confirmation()));
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_none());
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
            1.0,
            false,
        );
        assert!(matches!(outcome, Outcome::Refused));
        assert_eq!(
            model.notice(),
            Some(&Notice::Refused(Refusal::Quiet(QuietRefusal::AboveQuiet)))
        );
        assert!(model.pending(ControlId::Volume(Zone::Main)).is_none());
    }

    #[test]
    fn stepper_waits_for_confirmation() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert!(matches!(model.submit(&step, 1.0, false), Outcome::Send(_)));
        assert!(matches!(model.submit(&step, 1.1, false), Outcome::Dropped));
        model.on_result(ControlId::Volume(Zone::Main), Ok(confirmation()));
        assert!(matches!(model.submit(&step, 1.2, false), Outcome::Send(_)));
    }

    #[test]
    fn set_volume_is_not_dropped_while_pending() {
        let mut model = online_model();
        let set = |decibels| Action::SetVolume {
            zone: Zone::Main,
            decibels,
        };
        let first = model.submit(&set(-40.0), 1.0, false);
        let second = model.submit(&set(-39.0), 1.1, false);
        assert!(matches!(first, Outcome::Send(_)));
        assert!(matches!(second, Outcome::Send(_)));
    }

    #[test]
    fn step_waits_for_every_slider_request_in_flight() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let set = |decibels| Action::SetVolume {
            zone: Zone::Main,
            decibels,
        };
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        model.submit(&set(-40.0), 1.0, false);
        model.submit(&set(-39.0), 1.1, false);
        model.on_result(ControlId::Volume(Zone::Main), Ok(confirmation()));
        assert!(matches!(model.submit(&step, 1.2, false), Outcome::Dropped));
        model.on_result(ControlId::Volume(Zone::Main), Ok(confirmation()));
        assert!(matches!(model.submit(&step, 1.3, false), Outcome::Send(_)));
    }

    #[test]
    fn cancel_pending_releases_a_request_that_was_never_delivered() {
        let mut model = online_model();
        let mute = Action::Mute {
            zone: Zone::Main,
            muted: true,
        };
        model.submit(&mute, 1.0, false);
        model.cancel_pending(ControlId::Mute(Zone::Main));
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_none());
        assert_eq!(model.notice(), None);
        assert!(matches!(model.submit(&mute, 1.1, false), Outcome::Send(_)));
    }

    #[test]
    fn a_result_without_a_request_is_harmless() {
        let mut model = online_model();
        model.on_result(ControlId::Mute(Zone::Main), Ok(confirmation()));
        model.cancel_pending(ControlId::Mute(Zone::Main));
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_none());
    }

    #[test]
    fn pending_records_the_start_time() {
        let mut model = online_model();
        model.submit(
            &Action::Mute {
                zone: Zone::Zone2,
                muted: true,
            },
            4.5,
            false,
        );
        let pending = model.pending(ControlId::Mute(Zone::Zone2)).unwrap();
        assert_eq!(pending.since(), Some(4.5));
        assert_eq!(pending.control, ControlId::Mute(Zone::Zone2));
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

    #[test]
    fn the_pending_timeout_is_judged_from_the_oldest_unanswered_request() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        model.submit(&set_main_volume(-40.0), 1.0, false);
        model.submit(&set_main_volume(-39.0), 3.5, false);
        model.on_result(control, Ok(confirmation()));
        assert_eq!(model.pending(control).unwrap().since(), Some(3.5));
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert!(model.pending(control).is_some());
        assert_eq!(model.notice(), None);
        model.tick(3.5 + PENDING_TIMEOUT_SECONDS, false);
        assert!(model.pending(control).is_none());
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn a_cancelled_request_does_not_move_the_oldest_send_time() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        model.submit(&set_main_volume(-40.0), 1.0, false);
        model.submit(&set_main_volume(-39.0), 2.0, false);
        model.cancel_pending(control);
        assert_eq!(model.pending(control).unwrap().since(), Some(1.0));
    }

    #[test]
    fn stale_pending_becomes_unconfirmed() {
        let mut model = online_model();
        model.submit(&mute(Zone::Main), 1.0, false);
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS - 0.5, false);
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_some());
        model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_none());
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
        assert!(matches!(
            model.submit(&mute(Zone::Main), 5.0, false),
            Outcome::Send(_)
        ));
    }

    #[test]
    fn no_deadline_when_idle() {
        let mut model = online_model();
        assert_eq!(model.next_deadline(), None);
        model.submit(&mute(Zone::Main), 1.0, false);
        assert_eq!(model.next_deadline(), Some(1.0 + PENDING_TIMEOUT_SECONDS));
        model.on_result(ControlId::Mute(Zone::Main), Ok(confirmation()));
        assert_eq!(model.next_deadline(), None);
    }

    #[test]
    fn a_volume_drag_is_throttled_and_ends_on_the_final_value() {
        let mut model = online_model();
        let control = ControlId::Volume(Zone::Main);
        let first = model.submit(&set_main_volume(-40.0), 1.0, false);
        assert!(matches!(first, Outcome::Send(_)));
        let second = model.submit(&set_main_volume(-39.0), 1.02, false);
        let third = model.submit(&set_main_volume(-38.0), 1.04, false);
        assert!(matches!(second, Outcome::Deferred));
        assert!(matches!(third, Outcome::Deferred));
        assert_eq!(model.pending(control).unwrap().in_flight(), 1);
        let deadline = model.next_deadline().unwrap();
        assert!(deadline < 1.0 + PENDING_TIMEOUT_SECONDS);
        assert!(model.tick(1.05, false).is_empty());
        let due = model.tick(deadline, false);
        let expected = Command::SetVolume {
            zone: Zone::Main,
            volume: volume(-38.0),
        };
        assert_eq!(due, vec![(control, expected)]);
        assert_eq!(model.pending(control).unwrap().in_flight(), 2);
        assert!(model.tick(deadline + 1.0, false).is_empty());
    }

    #[test]
    fn each_zone_has_its_own_throttle() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), 1.0, false);
        let zone2 = Action::SetVolume {
            zone: Zone::Zone2,
            decibels: -40.0,
        };
        assert!(matches!(
            model.submit(&zone2, 1.01, false),
            Outcome::Send(_)
        ));
    }

    #[test]
    fn a_deferred_volume_is_checked_again_when_it_is_due() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), 1.0, false);
        let loud = Action::SetVolume {
            zone: Zone::Main,
            decibels: 3.0,
        };
        assert!(matches!(model.submit(&loud, 1.01, true), Outcome::Deferred));
        assert!(model.tick(1.2, false).is_empty());
        assert!(matches!(model.notice(), Some(Notice::Refused(_))));
        assert_eq!(model.next_deadline(), Some(1.0 + PENDING_TIMEOUT_SECONDS));
    }

    #[test]
    fn a_deferred_volume_is_discarded_when_the_device_cannot_be_controlled() {
        let mut model = online_model();
        model.submit(&set_main_volume(-40.0), 1.0, false);
        model.submit(&set_main_volume(-39.0), 1.01, false);
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        assert!(model.tick(1.2, false).is_empty());
        model.apply(&Event::Connection(ConnectionState::Online), no_snapshot);
        assert!(model.tick(1.3, false).is_empty());
    }

    #[test]
    fn a_step_makes_a_waiting_volume_obsolete() {
        let mut model = online_model();
        model.state.main.volume = Some(volume(-30.0));
        let control = ControlId::Volume(Zone::Main);
        model.submit(&set_main_volume(-40.0), 1.0, false);
        model.submit(&set_main_volume(-39.0), 1.01, false);
        model.on_result(control, Ok(confirmation()));
        let step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert!(matches!(model.submit(&step, 1.02, false), Outcome::Send(_)));
        assert!(model.tick(1.2, false).is_empty());
    }

    #[test]
    fn controls_do_not_block_each_other() {
        let mut model = online_model();
        let mute = Action::Mute {
            zone: Zone::Main,
            muted: true,
        };
        let power = Action::ZonePower {
            zone: Zone::Main,
            on: true,
        };
        assert!(matches!(model.submit(&mute, 1.0, false), Outcome::Send(_)));
        assert!(matches!(model.submit(&power, 1.0, false), Outcome::Send(_)));
    }

    #[test]
    fn nothing_is_sent_while_the_device_cannot_be_controlled() {
        let mut model = online_model();
        model.apply(
            &Event::Connection(ConnectionState::Synchronising),
            no_snapshot,
        );
        let mute = Action::Mute {
            zone: Zone::Main,
            muted: true,
        };
        assert!(matches!(model.submit(&mute, 1.0, false), Outcome::Dropped));
        assert!(model.pending(ControlId::Mute(Zone::Main)).is_none());
    }
}
