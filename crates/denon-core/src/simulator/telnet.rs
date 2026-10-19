use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use denon_protocol::{SoundMode, Source, StateChange, Volume, Zone, parse_line};
use tokio::net::TcpStream;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use super::{Clients, Outgoing, lock, serve_lines};
use crate::telnet_io::TELNET_COMMAND_INTERVAL;

const LINE_TERMINATOR: u8 = b'\r';
const QUERY_MARK: char = '?';
const SYSTEM_POWER: &str = "PW";
const SOUND_MODE: &str = "MS";
const MAXIMUM_VOLUME: &str = "MVMAX ";
const ON: &str = "ON";
const OFF: &str = "OFF";
const STANDBY: &str = "STANDBY";
const VOLUME_UP: &str = "MVUP";
const VOLUME_DOWN: &str = "MVDOWN";
const VOLUME_STEP_DECIBELS: f32 = 0.5;

/// Line prefixes of one zone; zone 2 uses `Z2` for power, volume and source alike.
struct ZoneTokens {
    power: &'static str,
    volume: &'static str,
    mute: &'static str,
    source: &'static str,
}

const MAIN_ZONE: ZoneTokens = ZoneTokens {
    power: "ZM",
    volume: "MV",
    mute: "MU",
    source: "SI",
};
const ZONE_2: ZoneTokens = ZoneTokens {
    power: "Z2",
    volume: "Z2",
    mute: "Z2MU",
    source: "Z2",
};

pub(super) struct TelnetSide {
    inner: Mutex<TelnetInner>,
    pub(super) clients: Clients,
    pub(super) split_reads: AtomicBool,
}

struct TelnetInner {
    state: TelnetState,
    sent_lines: Vec<(Instant, String)>,
    last_arrival: Option<Instant>,
}

impl TelnetSide {
    pub(super) fn new(fixture: &str) -> Self {
        Self {
            inner: Mutex::new(TelnetInner {
                state: TelnetState::from_fixture(fixture),
                sent_lines: Vec::new(),
                last_arrival: None,
            }),
            clients: Clients::default(),
            split_reads: AtomicBool::new(false),
        }
    }

    /// The device loses commands that follow the previous one too closely, whichever client
    /// sent them, and a lost command still counts as the previous one.
    fn handle_line(&self, sender: &UnboundedSender<Outgoing>, raw: &[u8]) {
        let line = String::from_utf8_lossy(raw).into_owned();
        let now = Instant::now();
        let mut inner = lock(&self.inner);
        inner.sent_lines.push((now, line.clone()));
        let too_soon = inner
            .last_arrival
            .is_some_and(|previous| now.duration_since(previous) < TELNET_COMMAND_INTERVAL);
        inner.last_arrival = Some(now);
        if too_soon {
            return;
        }
        let reply = inner.state.handle_command(&line);
        if !reply.requester.is_empty() {
            // The requester may have disconnected meanwhile; nobody waits for the answer then.
            let _ = sender.send(Outgoing::Bytes(encode(&reply.requester)));
        }
        if !reply.everyone.is_empty() {
            self.clients.broadcast(&encode(&reply.everyone));
        }
    }

    pub(super) fn set_standby(&self, standby: bool) {
        let mut inner = lock(&self.inner);
        let lines = inner.state.set_standby(standby);
        self.clients.broadcast(&encode(&lines));
    }

    pub(super) fn inject_line(&self, line: &str) {
        let mut inner = lock(&self.inner);
        inner.state.apply_injected(line);
        self.clients.broadcast(&encode(&[line.to_owned()]));
    }

    pub(super) fn sent_lines(&self) -> Vec<(Instant, String)> {
        lock(&self.inner).sent_lines.clone()
    }
}

pub(super) async fn serve(stream: TcpStream, side: Arc<TelnetSide>) {
    serve_lines(
        stream,
        &side.clients,
        Some(&side.split_reads),
        |_, sender, line| side.handle_line(sender, &line),
    )
    .await;
}

fn encode(lines: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in lines {
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(LINE_TERMINATOR);
    }
    bytes
}

/// Lines for the client that asked, and lines every client receives.
#[derive(Debug, Default)]
pub(super) struct Reply {
    pub(super) requester: Vec<String>,
    pub(super) everyone: Vec<String>,
}

#[derive(Default)]
struct ZoneValues {
    on: Option<bool>,
    volume: Option<Volume>,
    muted: Option<bool>,
    source: Option<Source>,
}

impl ZoneValues {
    fn is_on(&self) -> bool {
        self.on == Some(true)
    }
}

pub(super) struct TelnetState {
    main: ZoneValues,
    zone_2: ZoneValues,
    maximum_volume: Option<Volume>,
    sound_mode: Option<SoundMode>,
    /// Lines the simulator only replays as query answers, in fixture order.
    static_lines: Vec<String>,
}

impl TelnetState {
    /// The capture starts with the answers to a full query round; later lines are events
    /// recorded afterwards (a standby, for one), so the first value per family is the snapshot.
    pub(super) fn from_fixture(fixture: &str) -> Self {
        let mut state = Self {
            main: ZoneValues::default(),
            zone_2: ZoneValues::default(),
            maximum_volume: None,
            sound_mode: None,
            static_lines: Vec::new(),
        };
        let lines: Vec<&str> = fixture.lines().filter(|line| !line.is_empty()).collect();
        for line in &lines {
            let is_new = !state.static_lines.iter().any(|known| known == line);
            if is_new && !is_core(&parse_line(line.as_bytes())) {
                state.static_lines.push((*line).to_owned());
            }
        }
        for line in lines.iter().rev() {
            state.store(parse_line(line.as_bytes()));
        }
        state
    }

    pub(super) fn handle_command(&mut self, line: &str) -> Reply {
        match line.strip_suffix(QUERY_MARK) {
            Some(stem) => Reply {
                requester: self.answer_query(stem.trim_end()),
                everyone: Vec::new(),
            },
            None => Reply {
                requester: Vec::new(),
                everyone: self.apply_command(line),
            },
        }
    }

    pub(super) fn set_standby(&mut self, standby: bool) -> Vec<String> {
        self.apply_system_power(!standby)
    }

    pub(super) fn apply_injected(&mut self, line: &str) {
        self.store(parse_line(line.as_bytes()));
    }

    fn store(&mut self, change: StateChange) {
        match change {
            StateChange::ZonePower { zone, on } => self.zone_mut(zone).on = Some(on),
            StateChange::ZoneVolume { zone, volume } => self.zone_mut(zone).volume = Some(volume),
            StateChange::ZoneMute { zone, muted } => self.zone_mut(zone).muted = Some(muted),
            StateChange::ZoneSource { zone, source } => self.zone_mut(zone).source = Some(source),
            StateChange::MaximumVolume(volume) => self.maximum_volume = Some(volume),
            StateChange::SoundMode(mode) => self.sound_mode = Some(mode),
            _ => {}
        }
    }

    fn answer_query(&self, stem: &str) -> Vec<String> {
        let lines = if stem.is_empty() {
            Vec::new()
        } else if stem == SYSTEM_POWER {
            vec![Some(self.system_power_line())]
        } else if stem == MAIN_ZONE.power {
            vec![self.power_line(Zone::Main)]
        } else if stem == MAIN_ZONE.volume {
            vec![self.volume_line(Zone::Main), self.maximum_volume_line()]
        } else if stem == MAIN_ZONE.mute {
            vec![self.mute_line(Zone::Main)]
        } else if stem == MAIN_ZONE.source {
            vec![self.source_line(Zone::Main)]
        } else if stem == SOUND_MODE {
            vec![self.sound_mode_line()]
        } else if stem == ZONE_2.power {
            vec![
                self.power_line(Zone::Zone2),
                self.source_line(Zone::Zone2),
                self.volume_line(Zone::Zone2),
            ]
        } else if stem == ZONE_2.mute {
            vec![self.mute_line(Zone::Zone2)]
        } else {
            self.static_lines
                .iter()
                .filter(|line| line.starts_with(stem))
                .cloned()
                .map(Some)
                .collect()
        };
        lines.into_iter().flatten().collect()
    }

    fn apply_command(&mut self, line: &str) -> Vec<String> {
        if line == VOLUME_UP || line == VOLUME_DOWN {
            return self.step_volume(line == VOLUME_UP);
        }
        let change = parse_line(line.as_bytes());
        if let StateChange::SystemPower { on } = change {
            return self.apply_system_power(on);
        }
        if let StateChange::ZonePower { zone, on } = change {
            return self.apply_zone_power(zone, on);
        }
        let Some(zone) = target_zone(&change) else {
            return Vec::new();
        };
        if !self.zone(zone).is_on() {
            return Vec::new();
        }
        match change {
            StateChange::ZoneVolume { volume, .. } => self.apply_volume(zone, volume),
            StateChange::ZoneMute { muted, .. } => {
                self.zone_mut(zone).muted = Some(muted);
                self.mute_line(zone).into_iter().collect()
            }
            StateChange::ZoneSource { source, .. } => {
                self.zone_mut(zone).source = Some(source);
                self.source_line(zone).into_iter().collect()
            }
            StateChange::SoundMode(mode) => {
                self.sound_mode = Some(mode);
                self.sound_mode_line().into_iter().collect()
            }
            _ => Vec::new(),
        }
    }

    /// Measured: `PWON` also woke zone 2, so system power switches every zone.
    fn apply_system_power(&mut self, on: bool) -> Vec<String> {
        self.main.on = Some(on);
        self.zone_2.on = Some(on);
        [
            Some(self.system_power_line()),
            self.power_line(Zone::Main),
            self.power_line(Zone::Zone2),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn apply_zone_power(&mut self, zone: Zone, on: bool) -> Vec<String> {
        let system_was_on = self.system_on();
        self.zone_mut(zone).on = Some(on);
        let mut lines = Vec::new();
        if self.system_on() != system_was_on {
            lines.push(self.system_power_line());
        }
        lines.extend(self.power_line(zone));
        lines
    }

    /// The caller has checked that the zone is on.
    fn apply_volume(&mut self, zone: Zone, volume: Volume) -> Vec<String> {
        let limited = match (zone, self.maximum_volume) {
            (Zone::Main, Some(maximum)) => volume.min(maximum),
            _ => volume,
        };
        self.zone_mut(zone).volume = Some(limited);
        self.volume_line(zone).into_iter().collect()
    }

    fn step_volume(&mut self, up: bool) -> Vec<String> {
        let Some(current) = self.main.volume else {
            return Vec::new();
        };
        if !self.main.is_on() {
            return Vec::new();
        }
        let step = if up {
            VOLUME_STEP_DECIBELS
        } else {
            -VOLUME_STEP_DECIBELS
        };
        let stepped = Volume::from_decibels(current.decibels() + step).unwrap_or(current);
        self.apply_volume(Zone::Main, stepped)
    }

    fn system_on(&self) -> bool {
        self.main.is_on() || self.zone_2.is_on()
    }

    fn zone(&self, zone: Zone) -> &ZoneValues {
        match zone {
            Zone::Main => &self.main,
            Zone::Zone2 => &self.zone_2,
        }
    }

    fn zone_mut(&mut self, zone: Zone) -> &mut ZoneValues {
        match zone {
            Zone::Main => &mut self.main,
            Zone::Zone2 => &mut self.zone_2,
        }
    }

    fn system_power_line(&self) -> String {
        let value = if self.system_on() { ON } else { STANDBY };
        format!("{SYSTEM_POWER}{value}")
    }

    fn power_line(&self, zone: Zone) -> Option<String> {
        let on = self.zone(zone).on?;
        Some(format!("{}{}", tokens(zone).power, on_off(on)))
    }

    fn volume_line(&self, zone: Zone) -> Option<String> {
        let volume = self.zone(zone).volume?;
        Some(format!("{}{}", tokens(zone).volume, volume.to_telnet()))
    }

    fn maximum_volume_line(&self) -> Option<String> {
        let maximum = self.maximum_volume?;
        Some(format!("{MAXIMUM_VOLUME}{}", maximum.to_telnet()))
    }

    fn mute_line(&self, zone: Zone) -> Option<String> {
        let muted = self.zone(zone).muted?;
        Some(format!("{}{}", tokens(zone).mute, on_off(muted)))
    }

    fn source_line(&self, zone: Zone) -> Option<String> {
        let source = self.zone(zone).source.as_ref()?;
        Some(format!("{}{source}", tokens(zone).source))
    }

    fn sound_mode_line(&self) -> Option<String> {
        let mode = self.sound_mode.as_ref()?;
        Some(format!("{SOUND_MODE}{mode}"))
    }
}

fn on_off(on: bool) -> &'static str {
    if on { ON } else { OFF }
}

fn tokens(zone: Zone) -> &'static ZoneTokens {
    match zone {
        Zone::Main => &MAIN_ZONE,
        Zone::Zone2 => &ZONE_2,
    }
}

/// The zone a volume, mute, source or sound mode command acts on; `None` for anything else.
fn target_zone(change: &StateChange) -> Option<Zone> {
    match change {
        StateChange::ZoneVolume { zone, .. }
        | StateChange::ZoneMute { zone, .. }
        | StateChange::ZoneSource { zone, .. } => Some(*zone),
        StateChange::SoundMode(_) => Some(Zone::Main),
        _ => None,
    }
}

/// Values the simulator keeps as state and renders itself instead of replaying fixture lines.
fn is_core(change: &StateChange) -> bool {
    matches!(
        change,
        StateChange::SystemPower { .. }
            | StateChange::ZonePower { .. }
            | StateChange::ZoneVolume { .. }
            | StateChange::ZoneMute { .. }
            | StateChange::ZoneSource { .. }
            | StateChange::MaximumVolume(_)
            | StateChange::SoundMode(_)
    )
}

#[cfg(test)]
mod tests {
    use std::net::SocketAddr;
    use std::time::Duration;

    use super::*;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};
    use crate::telnet_io::{TELNET_COMMAND_INTERVAL, TelnetLink, TelnetReader, TelnetWriter};

    const TEST_DEADLINE: Duration = Duration::from_secs(2);
    const SILENCE: Duration = Duration::from_millis(300);
    const FAST_GAP: Duration = Duration::from_millis(20);

    async fn connect(address: SocketAddr) -> (TelnetReader, TelnetWriter) {
        TelnetLink::connect(&address.ip().to_string(), address.port(), TEST_DEADLINE)
            .await
            .expect("connect to simulator")
    }

    async fn line(reader: &mut TelnetReader) -> String {
        let bytes = tokio::time::timeout(TEST_DEADLINE, reader.next_line())
            .await
            .expect("line before deadline")
            .expect("line");
        String::from_utf8(bytes).expect("ascii line")
    }

    async fn assert_silent(reader: &mut TelnetReader) {
        let result = tokio::time::timeout(SILENCE, reader.next_line()).await;
        assert!(result.is_err(), "unexpected line {result:?}");
    }

    /// Commands closer together than the device accepts are dropped, so tests pace like a client.
    async fn paced_send(writer: &mut TelnetWriter, line: &str) {
        tokio::time::sleep(TELNET_COMMAND_INTERVAL + FAST_GAP).await;
        writer.send(line).await.expect("send");
    }

    fn state(profile: SimulatorProfile) -> TelnetState {
        TelnetState::from_fixture(profile.fixtures().telnet)
    }

    fn answer(state: &mut TelnetState, line: &str) -> Reply {
        state.handle_command(line)
    }

    #[test]
    fn fixture_snapshot_is_the_first_value_of_each_family() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "PW?").requester, ["PWON"]);
        assert_eq!(answer(&mut state, "ZM?").requester, ["ZMON"]);
        assert_eq!(answer(&mut state, "MV?").requester, ["MV55", "MVMAX 84"]);
        assert_eq!(answer(&mut state, "MU?").requester, ["MUOFF"]);
        assert_eq!(answer(&mut state, "SI?").requester, ["SITV"]);
        assert_eq!(answer(&mut state, "MS?").requester, ["MSMULTI CH IN"]);
        assert_eq!(
            answer(&mut state, "Z2?").requester,
            ["Z2OFF", "Z2SOURCE", "Z240"]
        );
        assert_eq!(answer(&mut state, "Z2MU?").requester, ["Z2MUOFF"]);
    }

    #[test]
    fn other_queries_answer_matching_fixture_lines() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "PSBAS ?").requester, ["PSBAS 50"]);
        assert_eq!(
            answer(&mut state, "SSINFFRM ?")
                .requester
                .last()
                .map(String::as_str),
            Some("SSINFFRM END")
        );
        assert!(answer(&mut state, "XYZ?").requester.is_empty());
        assert!(answer(&mut state, "?").requester.is_empty());
    }

    #[test]
    fn x3600h_profile_has_its_own_snapshot() {
        let mut state = state(SimulatorProfile::X3600h);
        assert_eq!(answer(&mut state, "MV?").requester, ["MV47", "MVMAX 80"]);
        assert_eq!(
            answer(&mut state, "Z2?").requester,
            ["Z2ON", "Z2SOURCE", "Z262"]
        );
        assert_eq!(answer(&mut state, "MU?").requester, ["MUON"]);
    }

    #[test]
    fn set_commands_change_state_and_echo_to_everyone() {
        let mut state = state(SimulatorProfile::X3800h);
        let reply = answer(&mut state, "MV50");
        assert!(reply.requester.is_empty());
        assert_eq!(reply.everyone, ["MV50"]);
        assert_eq!(answer(&mut state, "MVUP").everyone, ["MV505"]);
        assert_eq!(answer(&mut state, "MVDOWN").everyone, ["MV50"]);
        assert_eq!(answer(&mut state, "MUON").everyone, ["MUON"]);
        assert_eq!(answer(&mut state, "SIBD").everyone, ["SIBD"]);
        assert_eq!(answer(&mut state, "MSSTEREO").everyone, ["MSSTEREO"]);
        assert_eq!(answer(&mut state, "MV?").requester, ["MV50", "MVMAX 84"]);
    }

    #[test]
    fn volume_is_clamped_to_the_maximum() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "MV90").everyone, ["MV84"]);
        assert_eq!(answer(&mut state, "MVUP").everyone, ["MV84"]);
        assert_eq!(answer(&mut state, "MV00").everyone, ["MV00"]);
        assert_eq!(answer(&mut state, "MVDOWN").everyone, ["MV00"]);
    }

    #[test]
    fn unknown_set_commands_are_ignored() {
        let mut state = state(SimulatorProfile::X3800h);
        let reply = answer(&mut state, "FOOBAR");
        assert!(reply.requester.is_empty() && reply.everyone.is_empty());
        let reply = answer(&mut state, "MVMAX 80");
        assert!(reply.everyone.is_empty());
    }

    #[test]
    fn zone_two_follows_its_own_power() {
        let mut state = state(SimulatorProfile::X3800h);
        assert!(
            answer(&mut state, "Z250").everyone.is_empty(),
            "zone 2 starts off"
        );
        assert_eq!(answer(&mut state, "Z2ON").everyone, ["Z2ON"]);
        assert_eq!(answer(&mut state, "Z250").everyone, ["Z250"]);
        assert_eq!(answer(&mut state, "Z2OFF").everyone, ["Z2OFF"]);
    }

    #[test]
    fn system_power_switches_every_zone() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(
            answer(&mut state, "PWSTANDBY").everyone,
            ["PWSTANDBY", "ZMOFF", "Z2OFF"]
        );
        assert_eq!(
            answer(&mut state, "PWON").everyone,
            ["PWON", "ZMON", "Z2ON"]
        );
    }

    #[test]
    fn zone_power_reports_changed_system_power() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "ZMOFF").everyone, ["PWSTANDBY", "ZMOFF"]);
        assert_eq!(answer(&mut state, "ZMON").everyone, ["PWON", "ZMON"]);
        assert_eq!(answer(&mut state, "ZMON").everyone, ["ZMON"]);
    }

    #[test]
    fn main_zone_commands_are_ignored_while_it_is_off() {
        let mut state = state(SimulatorProfile::X3800h);
        state.set_standby(true);
        for command in ["MV50", "MVUP", "MUON", "SIBD", "MSSTEREO"] {
            let reply = answer(&mut state, command);
            assert!(reply.everyone.is_empty(), "{command} accepted in standby");
        }
        assert_eq!(answer(&mut state, "PW?").requester, ["PWSTANDBY"]);
        assert_eq!(answer(&mut state, "MV?").requester, ["MV55", "MVMAX 84"]);
    }

    #[test]
    fn injected_lines_update_state() {
        let mut state = state(SimulatorProfile::X3800h);
        state.apply_injected("MV40");
        assert_eq!(answer(&mut state, "MV?").requester, ["MV40", "MVMAX 84"]);
    }

    #[tokio::test]
    async fn simulator_drops_fast_commands() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        writer.send("MV50").await.expect("send");
        tokio::time::sleep(FAST_GAP).await;
        writer.send("MV51").await.expect("send");
        assert_eq!(line(&mut reader).await, "MV50");
        assert_silent(&mut reader).await;
        paced_send(&mut writer, "MV?").await;
        assert_eq!(line(&mut reader).await, "MV50");
        let sent: Vec<String> = receiver
            .sent_lines()
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        assert_eq!(sent, ["MV50", "MV51", "MV?"]);
    }

    #[tokio::test]
    async fn dropped_commands_restart_the_interval() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        writer.send("MV50").await.expect("send");
        for volume in ["MV51", "MV52", "MV53"] {
            tokio::time::sleep(TELNET_COMMAND_INTERVAL * 6 / 10).await;
            writer.send(volume).await.expect("send");
        }
        assert_eq!(line(&mut reader).await, "MV50");
        assert_silent(&mut reader).await;
    }

    #[tokio::test]
    async fn simulator_broadcasts_to_all_clients() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut first_reader, mut first_writer) = connect(receiver.telnet_address()).await;
        let (mut second_reader, _second_writer) = connect(receiver.telnet_address()).await;
        receiver.wait_for_telnet_clients(2).await;
        first_writer.send("MUON").await.expect("send");
        assert_eq!(line(&mut first_reader).await, "MUON");
        assert_eq!(line(&mut second_reader).await, "MUON");
        paced_send(&mut first_writer, "MU?").await;
        assert_eq!(line(&mut first_reader).await, "MUON");
        assert_silent(&mut second_reader).await;
    }

    #[tokio::test]
    async fn standby_is_broadcast_and_blocks_volume() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        receiver.wait_for_telnet_clients(1).await;
        receiver.set_standby(true);
        for expected in ["PWSTANDBY", "ZMOFF", "Z2OFF"] {
            assert_eq!(line(&mut reader).await, expected);
        }
        writer.send("MV50").await.expect("send");
        assert_silent(&mut reader).await;
        paced_send(&mut writer, "PW?").await;
        assert_eq!(line(&mut reader).await, "PWSTANDBY");
        receiver.set_standby(false);
        for expected in ["PWON", "ZMON", "Z2ON"] {
            assert_eq!(line(&mut reader).await, expected);
        }
    }

    #[tokio::test]
    async fn dropped_connections_end_and_new_ones_are_accepted() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, _writer) = connect(receiver.telnet_address()).await;
        receiver.wait_for_telnet_clients(1).await;
        receiver.drop_connections();
        let result = tokio::time::timeout(TEST_DEADLINE, reader.next_line())
            .await
            .expect("result before deadline");
        assert!(result.is_err());
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        paced_send(&mut writer, "PW?").await;
        assert_eq!(line(&mut reader).await, "PWON");
    }

    #[tokio::test]
    async fn no_heartbeat_is_sent() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, _writer) = connect(receiver.telnet_address()).await;
        assert_silent(&mut reader).await;
    }
}
