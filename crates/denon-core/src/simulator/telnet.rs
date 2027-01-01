use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use denon_protocol::{
    ALL_ZONE_STEREO_MODE, Availability, ChannelLevel, CrossoverGroup, DeviceDetail,
    DeviceDetailKind, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, HdmiTelevisionField,
    KnownChannel, MenuMask, QueryTarget, SETTABLE_DEVICE_DETAILS, SETTABLE_ON_THE_X3800H,
    SETTABLE_SETUP_VALUES, SETTABLE_SOUND_DETAILS, SETTABLE_ZONE2_SETTINGS, SOURCE_NAME_LIMIT,
    SetupLine, SetupValueKind, SoundDetailKind, SoundMode, Source, SpeakerSetupLine, StateChange,
    Volume, Zone, Zone2Setting, parse_line,
};
use tokio::net::TcpStream;
use tokio::time::Instant;

use super::sound_mode_menu::{MenuModel, WebSoundModeSet};
use super::{Arrival, ClientId, Clients, lock, serve_lines};
use crate::telnet_io::TELNET_COMMAND_INTERVAL;

const LINE_TERMINATOR: u8 = b'\r';
const QUERY_MARK: char = '?';
const SYSTEM_POWER: &str = "PW";
const SOUND_MODE: &str = "MS";
const MAXIMUM_VOLUME: &str = "MVMAX ";
const ALL_ZONE_STEREO: &str = "MNZST";
/// Measured 2026-12-19 on both receivers: `MNZST?` answers with the sound mode and these lines
/// behind its own.
const ALL_ZONE_STEREO_BURST: &[&str] = &["PSDRC", "PSLFE", "PSBAS", "PSTRE", "PSTONE CTRL"];
const ON: &str = "ON";
const OFF: &str = "OFF";
const STANDBY: &str = "STANDBY";
const VOLUME_STEPS: [(&str, Zone, bool); 4] = [
    ("MVUP", Zone::Main, true),
    ("MVDOWN", Zone::Main, false),
    ("Z2UP", Zone::Zone2, true),
    ("Z2DOWN", Zone::Zone2, false),
];
const EQUALIZER_SPEAKERS: &str = "SSGEQSPS";
/// Measured 2026-12-24 on the X3800H: a graphic EQ set is echoed after 0.07-0.21 s and a query
/// answered as fast; a long list of curves takes up to another 0.7 s.
const EQUALIZER_ECHO: Duration = Duration::from_millis(100);
const EQUALIZER_LIST_TAIL: Duration = Duration::from_millis(700);
/// Audio Delay and Bass Sync sets are not followed by the `MVMAX` pair (measured 2026-10-25), nor
/// are Dynamic Compression and Cinema EQ (2026-12-21).
const LIMIT_REPORTING_SOUND_DETAILS: [SoundDetailKind; 8] = [
    SoundDetailKind::DialogueEnhancer,
    SoundDetailKind::LoudnessManagement,
    SoundDetailKind::SpeakerVirtualizer,
    SoundDetailKind::Imax,
    SoundDetailKind::ImaxAudio,
    SoundDetailKind::ImaxHighPass,
    SoundDetailKind::ImaxLowPass,
    SoundDetailKind::ImaxSubwooferOutput,
];

#[derive(Clone, Copy)]
struct VolumeLimitPair {
    wrong_after: Duration,
    real_after: Duration,
}

/// Measured: `MS?` answers the sound mode followed by these tone and signal lines. Other
/// bursts are not modelled yet: `SI?` (video and ALS lines), `MSSMART ?`/`HD?` (Dirac slot
/// list), and the Telnet lines the device emits when another client reads over HTTP.
const SOUND_MODE_BURST: &[&str] = &["PSDRC", "PSLFE", "PSBAS", "PSTRE", "PSTONE CTRL", "SYSDA"];
/// Measured 2026-10-23 on the X3800H: `Z2ON`, `Z2<source>` and `Z2QUICK<n>` answer after
/// 2.04-2.10 s, `Z2OFF` at once.
const ZONE2_SLOW_ECHO: Duration = Duration::from_millis(2100);
/// Measured 2026-11-15 on the X3800H: a main zone source set answered after 0.07-1.2 s
/// (`SIMPLAY` 1.07 s and 1.2 s, `SINET` up to 1.1 s); the slow end is modelled.
const MAIN_SOURCE_SLOW_ECHO: Duration = Duration::from_millis(1200);
/// Measured 2026-11-15 on the X3800H: `MSQUICK3` answered `SIMPLAY` after 1.82 s and
/// `MSQUICK3` after 1.97 s.
const MAIN_QUICK_SELECT_SLOW_ECHO: Duration = Duration::from_millis(1970);
/// Measured 2026-10-25 on the X3800H: `SPPR <n>` answers after 0.97-1.94 s.
const SPEAKER_PRESET_ECHO: Duration = Duration::from_millis(1900);
/// Measured 2026-10-23 on the X3800H: a sound mode set answers after 1.04-1.21 s.
const SOUND_MODE_SLOW_ECHO: Duration = Duration::from_millis(1100);
/// Measured 2026-10-23/24: the `OPSMLALL ?` list ends 1.55-1.7 s after the query.
const SOUND_MODE_MENU_ANSWER: Duration = Duration::from_millis(1600);
const SOUND_MODE_MENU_QUERY: &str = "OPSMLALL ?";
const LFE_PREFIX: &str = "PSLFE ";
const AUDIO_MENU_PREFIX: &str = "SSAUDSTS ";
/// Counted from 0.
const AUDIO_MENU_EQUALIZER_DIGIT: usize = 9;
const DIRAC_PREFIX: &str = "PSDIRAC ";
const DIRAC_OFF_LINE: &str = "PSDIRAC OFF";
/// Measured 2026-12-13 on the X3800H, whose filters had lost their calibration validity: a slot
/// set while another slot is active is echoed, then `PSDIRAC OFF` follows 225 ms after the set
/// and Dirac stays off.
const DIRAC_SWITCH_FALLS_OFF_AFTER: Duration = Duration::from_millis(225);
const MULTEQ_PREFIX: &str = "PSMULTEQ:";
const MULTEQ_OFF_LINE: &str = "PSMULTEQ:OFF";
const MULTEQ_ON_LINE: &str = "PSMULTEQ:AUDYSSEY";
const DYNAMIC_EQ_PREFIX: &str = "PSDYNEQ ";
const DYNAMIC_EQ_ON_LINE: &str = "PSDYNEQ ON";
const DYNAMIC_VOLUME_PREFIX: &str = "PSDYNVOL ";
const REFERENCE_LEVEL_PREFIX: &str = "PSREFLEV ";
/// Measured 2027-01-01 on the X3600H: a set of an Audyssey value is echoed after 0.05-0.13 s.
const AUDYSSEY_ECHO: Duration = Duration::from_millis(100);
const CHANNEL_LAYOUT_PREFIX: &str = "SSINFAISFOR ";
const INPUT_RESOLUTION_PREFIX: &str = "SSINFSIGRES I";
const OUTPUT_RESOLUTION_PREFIX: &str = "SSINFSIGRES O";
const INPUT_HDR_PREFIX: &str = "SSINFSIGHDR I";
const OUTPUT_HDR_PREFIX: &str = "SSINFSIGHDR O";
const DIMMER_PREFIX: &str = "DIM ";
const AUTO_STANDBY_PREFIX: &str = "STBY";
const ON_SCREEN_MENU_PREFIX: &str = "MNMEN";
const ON_SCREEN_MENU_OPEN_LINE: &str = "MNMEN ON";
const ON_SCREEN_MENU_CLOSED_LINE: &str = "MNMEN OFF";
const MENU_KEY_PREFIX: &str = "MN";
const MENU_BACK: &str = "MNRTN";
const MENU_LEFT: &str = "MNCLT";
const ZONE2_QUICK_SELECT_PREFIX: &str = "Z2QUICK";
const MAIN_QUICK_SELECT_PREFIX: &str = "MSQUICK";
const CHANNEL_LEVEL_PREFIX: &str = "CV";
const CHANNEL_LIST_END: &str = "CVEND";
const ZONE2_BASS_PREFIX: &str = "Z2PSBAS ";
const ZONE2_TREBLE_PREFIX: &str = "Z2PSTRE ";
const ZONE2_CHANNEL_LEVEL_PREFIX: &str = "Z2CV";
const SPEAKER_LEVEL_PREFIX: &str = "SSLEV";
const SPEAKER_LEVEL_MIRROR_PREFIX: &str = "SSTTL";
const SPEAKER_DISTANCE_PREFIX: &str = "SSSDE";
const CROSSOVER_PREFIX: &str = "SSCFR";
const VIDEO_SELECT_PREFIX: &str = "SV";
const VIDEO_SELECT_ON_LINE: &str = "SVON";
const VIDEO_SELECT_OFF_LINE: &str = "SVOFF";
const OPTION_MENU_PREFIX: &str = "OPSTS ";
const LIP_SYNC_PREFIX: &str = "OPALS";
const TRIGGER_PREFIX: &str = "SSTO1";
const TACTILE_PREFIX: &str = "SSTTR";
const TACTILE_SWITCH_PREFIX: &str = "SSTTR O";
const TACTILE_LEVEL_PREFIX: &str = "SSTTRLEV ";
const TACTILE_LOW_PASS_PREFIX: &str = "SSTTRLPF ";
/// Measured 2026-10-25 (from the set to `MVMAX 98`, and to the real limit): after a distance or
/// crossover set ~0.27 s and ~1.1 s; after a sound detail or `VSAUDIO` set 0.16-0.28 s and
/// 0.99-1.12 s; after `VSSCH`, `VSMONI` or `Z2HDA` 0.17-0.19 s and 1.88-1.90 s; after `OPALSSET`
/// (2026-12-19) 0.16 s and 1.82 s; after the HDMI control sets (2026-12-20) 0.20-0.33 s and
/// 1.77-1.80 s.
const SPEAKER_SETUP_LIMITS: VolumeLimitPair = VolumeLimitPair {
    wrong_after: Duration::from_millis(270),
    real_after: Duration::from_millis(1100),
};
const QUICK_LIMITS: VolumeLimitPair = VolumeLimitPair {
    wrong_after: Duration::from_millis(170),
    real_after: Duration::from_millis(1000),
};
const SLOW_LIMITS: VolumeLimitPair = VolumeLimitPair {
    wrong_after: Duration::from_millis(180),
    real_after: Duration::from_millis(1890),
};
const WRONG_LIMIT_LINE: &str = "MVMAX 98";
/// Measured 2026-10-25: a speaker setup list arrives over ~0.4 s (`SSLEV ?` 4.001 s, `SSLEV END`
/// 4.424 s); the simulator sends the first line at once and the rest after this.
const SETUP_LIST_TAIL: Duration = Duration::from_millis(400);
/// Measured 2026-12-20 on the X3800H: `MNZST ON` switched zone 2 on at once in one run, after
/// 2.1-2.5 s in others; the sound mode, zone 2's source and the echo follow 2.07-2.34 s after the
/// set. `MNZST OFF` answers at once.
const ALL_ZONE_STEREO_START_TAIL: Duration = Duration::from_millis(2190);
/// Measured 2026-12-20 on the X3800H: after `ZMOFF` the end of All Zone Stereo came with zone 2's
/// old source and the old sound mode.
const ALL_ZONE_STEREO_STANDBY_END: Duration = Duration::from_millis(830);
const ALL_ZONE_STEREO_START: &str = "MNZST ON";
const ALL_ZONE_STEREO_STOP: &str = "MNZST OFF";
const SETUP_LIST_QUERIES: [&str; 4] = ["SSLEV ?", "SSSDE ?", "SSCFR ?", "SSTTR ?"];
const SOURCE_NAME_FAMILY: &str = "SSFUN";
const SOURCE_USAGE_FAMILY: &str = "SSSOD";
const SOURCE_INPUT_MODE_FAMILY: &str = "SSIPM";
const SOURCE_LEVEL_FAMILY: &str = "SSSLV";
const SOURCE_HDCP_FAMILY: &str = "SSHDC";
const SOURCE_SIGNAL_FORMAT_FAMILY: &str = "SS48K";
const SOURCE_IN_USE: &str = "USE";
const SOURCE_DELETED: &str = "DEL";
/// `SSSLV` raw value of 0 dB.
const SOURCE_LEVEL_ZERO: i8 = 50;
const STEP_UP_SUFFIX: &str = " UP";
const STEP_DOWN_SUFFIX: &str = " DOWN";
const CHANNEL_STEP_DECIBELS: f32 = 0.5;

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
    pub(super) answering: AtomicBool,
    pub(super) hdmi_answering: AtomicBool,
    pub(super) dirac_filters_valid: AtomicBool,
}

struct TelnetInner {
    state: TelnetState,
    /// Until then the lines of the graphic EQ already under way are sent; the next follow them.
    equalizer_busy_until: Option<Instant>,
    sent_lines: Vec<(Instant, String)>,
    last_arrival: HashMap<ClientId, Arrival>,
    lost_commands: usize,
    /// Commands recorded but never answered; see `SimulatedReceiver::set_unanswered`.
    unanswered: Vec<String>,
    /// Commands carried out without an echo; see `SimulatedReceiver::set_silently_taken`.
    silently_taken: Vec<String>,
    /// Queries whose list arrives in two parts; see `SimulatedReceiver::set_slow_list`.
    slow_lists: HashMap<String, Duration>,
}

/// The HDMI field queries (`SSINFMO1INT ?`, `SSINFSIGCOS ?` …); `SSINFSIGRES` is the resolution.
fn is_hdmi_field_query(line: &str) -> bool {
    let signal = line.starts_with("SSINFSIG") && !line.starts_with("SSINFSIGRES");
    line.ends_with(QUERY_MARK) && (line.starts_with("SSINFMO") || signal)
}

impl TelnetSide {
    pub(super) fn new(
        fixture: &str,
        sound_mode_menu: Option<&str>,
        sound_details: Option<&str>,
        device_details: Option<&str>,
        zone2_settings: Option<&str>,
        speaker_setup: Option<&str>,
        setup_values: &str,
    ) -> Self {
        let lines_of = |fixture: Option<&str>| -> Vec<String> {
            fixture
                .map(|lines| lines.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        };
        let mut state = TelnetState::from_fixture(fixture);
        state.hold_sound_details(lines_of(sound_details));
        state.device_details = lines_of(device_details);
        state.static_lines.extend(lines_of(zone2_settings));
        state.static_lines.extend(lines_of(speaker_setup));
        state.static_lines.extend(lines_of(Some(setup_values)));
        state.sound_mode_menu = sound_mode_menu.and_then(MenuModel::from_fixture);
        Self {
            inner: Mutex::new(TelnetInner {
                state,
                equalizer_busy_until: None,
                sent_lines: Vec::new(),
                last_arrival: HashMap::new(),
                lost_commands: 0,
                unanswered: Vec::new(),
                silently_taken: Vec::new(),
                slow_lists: HashMap::new(),
            }),
            clients: Clients::default(),
            split_reads: AtomicBool::new(false),
            answering: AtomicBool::new(true),
            hdmi_answering: AtomicBool::new(true),
            dirac_filters_valid: AtomicBool::new(false),
        }
    }

    pub(super) fn send_curves_after_equalizer_speakers(&mut self) {
        let inner = self.inner.get_mut().expect("not shared yet");
        inner.state.curves_follow_equalizer_speakers = true;
    }

    /// The device loses a command that follows the previous one of the same connection too
    /// closely (another client's command does not count, measured 2026-10-24), and a lost command
    /// still counts as the previous one.
    fn handle_line(self: &Arc<Self>, client: ClientId, raw: &[u8], arrival: Arrival) {
        let line = String::from_utf8_lossy(raw).into_owned();
        let mut inner = lock(&self.inner);
        inner.sent_lines.push((arrival.at, line.clone()));
        let too_soon = inner
            .last_arrival
            .insert(client, arrival)
            .and_then(|previous| arrival.since(&previous))
            .is_some_and(|gap| gap < TELNET_COMMAND_INTERVAL);
        if too_soon {
            inner.lost_commands += 1;
            return;
        }
        if !self.answering.load(Ordering::SeqCst) || inner.unanswered.contains(&line) {
            return;
        }
        if is_hdmi_field_query(&line) && !self.hdmi_answering.load(Ordering::SeqCst) {
            return;
        }
        let filters_valid = self.dirac_filters_valid.load(Ordering::SeqCst);
        let falls_off = !filters_valid && inner.state.is_direct_dirac_switch(&line);
        let all_zone_stereo_ran = inner.state.all_zone_stereo_runs();
        let lines = inner.state.handle_command(&line);
        let ended = all_zone_stereo_ran && !inner.state.all_zone_stereo_runs();
        if lines.is_empty() || inner.silently_taken.contains(&line) {
            return;
        }
        if falls_off {
            self.follow_with_dirac_off();
        }
        if ended && line != ALL_ZONE_STEREO_STOP {
            let tail = inner.state.all_zone_stereo_standby_end_lines();
            self.send_later(tail, ALL_ZONE_STEREO_STANDBY_END);
        }
        if let Some(pair) = volume_limit_pair(&line) {
            let real_limit = inner.state.maximum_volume_line();
            self.follow_with_volume_limits(pair, real_limit);
        }
        if is_of_the_graphic_eq(&line) {
            self.send_equalizer_lines(&mut inner, lines);
            return;
        }
        if let Some(tail_after) = inner.slow_lists.get(&line) {
            self.send_slowly(lines, *tail_after);
            return;
        }
        if SETUP_LIST_QUERIES.contains(&line.as_str()) {
            self.send_slowly(lines, SETUP_LIST_TAIL);
            return;
        }
        if line == ALL_ZONE_STEREO_START {
            self.send_slowly(lines, ALL_ZONE_STEREO_START_TAIL);
            return;
        }
        let Some(delay) = echo_delay(&line) else {
            self.clients.broadcast(&encode(&lines));
            return;
        };
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            side.clients.broadcast(&encode(&lines));
        });
    }

    /// The `control` type 9 page; `None` without a menu.
    pub(super) fn web_sound_mode_page(&self) -> Option<String> {
        let inner = lock(&self.inner);
        inner
            .state
            .sound_mode_menu
            .as_ref()
            .map(MenuModel::web_page)
    }

    /// Applies a Web Control set at once and pushes its lines like the `MS` echo (measured
    /// 2026-10-27: one `MS` line ~0.9 s later); false for a set the menu does not have.
    pub(super) fn apply_web_sound_mode(self: &Arc<Self>, set: WebSoundModeSet) -> bool {
        let Some(lines) = lock(&self.inner).state.apply_web_sound_mode(set) else {
            return false;
        };
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(SOUND_MODE_SLOW_ECHO).await;
            side.clients.broadcast(&encode(&lines));
        });
        true
    }

    fn follow_with_dirac_off(self: &Arc<Self>) {
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(DIRAC_SWITCH_FALLS_OFF_AFTER).await;
            lock(&side.inner)
                .state
                .replace_static(DIRAC_PREFIX, DIRAC_OFF_LINE);
            side.clients
                .broadcast(&encode(&[DIRAC_OFF_LINE.to_owned()]));
        });
    }

    /// Behind the lines of the graphic EQ already under way, as the receiver answers in order.
    fn send_equalizer_lines(self: &Arc<Self>, inner: &mut TelnetInner, mut lines: Vec<String>) {
        let now = Instant::now();
        let free_at = inner.equalizer_busy_until.map_or(now, |busy| busy.max(now));
        let first_at = free_at + EQUALIZER_ECHO;
        let tail = lines.split_off(1);
        self.send_later(lines, first_at - now);
        let mut ends_at = first_at;
        if !tail.is_empty() {
            ends_at += EQUALIZER_LIST_TAIL;
            self.send_later(tail, ends_at - now);
        }
        inner.equalizer_busy_until = Some(ends_at);
    }

    /// The first line at once, the others `tail_after` later.
    fn send_slowly(self: &Arc<Self>, mut lines: Vec<String>, tail_after: Duration) {
        let tail = lines.split_off(1);
        self.clients.broadcast(&encode(&lines));
        self.send_later(tail, tail_after);
    }

    fn send_later(self: &Arc<Self>, lines: Vec<String>, after: Duration) {
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(after).await;
            side.clients.broadcast(&encode(&lines));
        });
    }

    fn follow_with_volume_limits(
        self: &Arc<Self>,
        pair: VolumeLimitPair,
        real_limit: Option<String>,
    ) {
        let side = Arc::clone(self);
        tokio::spawn(async move {
            tokio::time::sleep(pair.wrong_after).await;
            side.clients
                .broadcast(&encode(&[WRONG_LIMIT_LINE.to_owned()]));
            tokio::time::sleep(pair.real_after - pair.wrong_after).await;
            if let Some(line) = real_limit {
                side.clients.broadcast(&encode(&[line]));
            }
        });
    }

    pub(super) fn room_correction_active(&self) -> bool {
        lock(&self.inner).state.room_correction_active()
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

    pub(super) fn replace_sound_mode_menu(&self, list: &str) {
        let Some(menu) = MenuModel::from_fixture(list) else {
            return;
        };
        let lines = menu.announcement();
        let mut inner = lock(&self.inner);
        inner.state.sound_mode = Some(SoundMode::from_token(&menu.active_token()));
        inner.state.sound_mode_menu = Some(menu);
        self.clients.broadcast(&encode(&lines));
    }

    pub(super) fn change_in_setup_menu(&self, name: &str, value: &str) {
        lock(&self.inner)
            .state
            .replace_static(&format!("{name} "), &format!("{name} {value}"));
    }

    /// Changes the value `name` and tells every client.
    pub(super) fn tell_value(&self, name: &str, value: &str) {
        self.change_in_setup_menu(name, value);
        let line = format!("{name} {value}");
        self.clients.broadcast(&encode(&[line]));
    }

    /// Measured 2026-12-25: what a limit set on its own does to the format of `source`; the whole
    /// list is told.
    pub(super) fn make_format_custom(&self, source: &str) {
        let name = format!("{SOURCE_SIGNAL_FORMAT_FAMILY}{source}");
        self.change_in_setup_menu(&name, "CTM");
        self.change_in_setup_menu(&format!("{name}MRC"), "ON");
        let list = lock(&self.inner)
            .state
            .static_answer(SOURCE_SIGNAL_FORMAT_FAMILY);
        self.clients.broadcast(&encode(&list));
    }

    /// The Telnet name of the source the main zone plays.
    pub(super) fn main_source(&self) -> String {
        let inner = lock(&self.inner);
        let source = inner.state.main.source.as_ref();
        source.map(Source::to_string).unwrap_or_default()
    }

    /// Like `inject_line`, but no client is told.
    pub(super) fn change_unseen(&self, line: &str) {
        lock(&self.inner).state.apply_injected(line);
    }

    /// The lines of every HDMI setting held.
    pub(super) fn hdmi_settings(&self) -> Vec<String> {
        let state = &lock(&self.inner).state;
        let families = ["SYHDD", SOURCE_SIGNAL_FORMAT_FAMILY, SOURCE_HDCP_FAMILY];
        families
            .iter()
            .flat_map(|family| state.static_answer(family))
            .collect()
    }

    pub(super) fn set_channel_layout(&self, layout: &str) {
        let line = format!("{CHANNEL_LAYOUT_PREFIX}{layout}");
        lock(&self.inner)
            .state
            .replace_static(CHANNEL_LAYOUT_PREFIX, &line);
    }

    pub(super) fn set_resolution(&self, input: &str, output: &str) {
        self.set_both_sides(
            [INPUT_RESOLUTION_PREFIX, OUTPUT_RESOLUTION_PREFIX],
            [input, output],
        );
    }

    pub(super) fn set_hdr(&self, input: &str, output: &str) {
        self.set_both_sides([INPUT_HDR_PREFIX, OUTPUT_HDR_PREFIX], [input, output]);
    }

    fn set_both_sides(&self, prefixes: [&str; 2], values: [&str; 2]) {
        let state = &mut lock(&self.inner).state;
        for (prefix, value) in prefixes.into_iter().zip(values) {
            state.replace_static(prefix, &format!("{prefix}{value}"));
        }
    }

    pub(super) fn sent_lines(&self) -> Vec<(Instant, String)> {
        lock(&self.inner).sent_lines.clone()
    }

    pub(super) fn set_unanswered(&self, lines: &[&str]) {
        lock(&self.inner).unanswered = lines.iter().map(|line| (*line).to_owned()).collect();
    }

    pub(super) fn set_audyssey_calibrated(&self, calibrated: bool) {
        lock(&self.inner).state.takes_audyssey_sets = calibrated;
    }

    pub(super) fn set_silently_taken(&self, lines: &[&str]) {
        lock(&self.inner).silently_taken = lines.iter().map(|line| (*line).to_owned()).collect();
    }

    pub(super) fn set_slow_list(&self, query: &str, tail_after: Duration) {
        let slow = &mut lock(&self.inner).slow_lists;
        slow.insert(query.to_owned(), tail_after);
    }

    pub(super) fn lost_commands(&self) -> usize {
        lock(&self.inner).lost_commands
    }
}

pub(super) async fn serve(stream: TcpStream, side: Arc<TelnetSide>, real_clock: bool) {
    serve_lines(
        stream,
        &side.clients,
        Some(&side.split_reads),
        real_clock,
        |client, _, line, arrival| TelnetSide::handle_line(&side, client, &line, arrival),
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
    /// The limit while the one of the setup menu is off.
    unlimited_volume: Option<Volume>,
    sound_mode: Option<SoundMode>,
    /// The sound mode and zone 2's source before All Zone Stereo, which its stop brings back.
    before_all_zone_stereo: Option<(Option<SoundMode>, Option<Source>)>,
    sound_mode_menu: Option<MenuModel>,
    /// Closed unless the fixture says otherwise; the X3600H capture has no `MNMEN` line.
    on_screen_menu: bool,
    sound_details: Vec<String>,
    device_details: Vec<String>,
    /// Lines the simulator only replays as query answers, in fixture order.
    static_lines: Vec<String>,
    curves_follow_equalizer_speakers: bool,
    takes_audyssey_sets: bool,
}

impl TelnetState {
    /// The capture starts with the answers to a full query round; later lines are events
    /// recorded afterwards (a standby, for one), so the first value per family is the snapshot.
    /// Static families keep only their first contiguous run of lines: a list such as
    /// `OPSMLALL …`/`SSTTR … END` stays whole, while a later `SYSMI Stereo` event cannot make a
    /// query answer two conflicting values.
    pub(super) fn from_fixture(fixture: &str) -> Self {
        let mut state = Self {
            main: ZoneValues::default(),
            zone_2: ZoneValues::default(),
            maximum_volume: None,
            unlimited_volume: None,
            sound_mode: None,
            before_all_zone_stereo: None,
            sound_mode_menu: None,
            on_screen_menu: false,
            sound_details: Vec::new(),
            device_details: Vec::new(),
            static_lines: Vec::new(),
            curves_follow_equalizer_speakers: false,
            takes_audyssey_sets: false,
        };
        let lines: Vec<&str> = fixture.lines().filter(|line| !line.is_empty()).collect();
        let mut seen_families: HashSet<&str> = HashSet::new();
        // The family that opened the current run of lines, and whether that run is its first.
        let mut current_run: Option<(&str, bool)> = None;
        for line in &lines {
            let family = family_token(line);
            let run = match current_run {
                Some((run_family, is_first)) if family.starts_with(run_family) => {
                    (run_family, is_first)
                }
                _ => (family, seen_families.insert(family)),
            };
            current_run = Some(run);
            let (_, is_first_run) = run;
            let is_new = !state.static_lines.iter().any(|known| known == line);
            let change = parse_line(line.as_bytes());
            if matches!(change, StateChange::SoundDetail(_)) {
                if is_first_run {
                    state.hold_sound_details(vec![(*line).to_owned()]);
                }
            } else if is_first_run && is_new && !is_core(&change) {
                state.static_lines.push((*line).to_owned());
            }
        }
        for line in lines.iter().rev() {
            state.store(parse_line(line.as_bytes()));
        }
        state.unlimited_volume = state.maximum_volume;
        state
    }

    /// Every resulting line goes to all clients: the device broadcasts query answers too
    /// (measured: a second client received the `PWON` answer to another client's `PW?`).
    pub(super) fn handle_command(&mut self, line: &str) -> Vec<String> {
        match line.strip_suffix(QUERY_MARK) {
            Some(stem) => self.answer_query(stem.trim_end()),
            None => self.apply_command(line),
        }
    }

    pub(super) fn set_standby(&mut self, standby: bool) -> Vec<String> {
        self.apply_system_power(!standby)
    }

    /// A TV plugged in or out is what the receiver answers from then on.
    pub(super) fn apply_injected(&mut self, line: &str) {
        let change = parse_line(line.as_bytes());
        if let StateChange::HdmiInterface { output, .. } = change {
            let query = QueryTarget::HdmiTelevision(output, HdmiTelevisionField::Interface);
            self.replace_static(query.telnet().trim_end_matches(QUERY_MARK), line);
        }
        self.store(change);
    }

    fn store(&mut self, change: StateChange) {
        match change {
            StateChange::ZonePower { zone, on } => self.zone_mut(zone).on = Some(on),
            StateChange::ZoneVolume { zone, volume } => self.zone_mut(zone).volume = Some(volume),
            StateChange::ZoneMute { zone, muted } => self.zone_mut(zone).muted = Some(muted),
            StateChange::ZoneSource { zone, source } => self.zone_mut(zone).source = Some(source),
            StateChange::MaximumVolume(volume) => self.maximum_volume = Some(volume),
            StateChange::SoundMode(mode) => self.sound_mode = Some(mode),
            StateChange::OnScreenMenu(open) => self.on_screen_menu = open,
            _ => {}
        }
    }

    fn answer_query(&self, stem: &str) -> Vec<String> {
        let menu_answer = self
            .sound_mode_menu
            .as_ref()
            .and_then(|menu| menu.answer(stem));
        if let Some(lines) = menu_answer {
            return lines;
        }
        if let Some(kind) = SoundDetailKind::ALL
            .into_iter()
            .find(|kind| kind.query().strip_suffix(QUERY_MARK).map(str::trim_end) == Some(stem))
        {
            return self.sound_detail_answer(kind);
        }
        let device_query = DeviceDetailKind::ALL.into_iter().any(|kind| {
            kind.answering_query()
                .strip_suffix(QUERY_MARK)
                .map(str::trim_end)
                == Some(stem)
        });
        if device_query {
            return self.device_detail_answer(stem);
        }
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
            let burst = SOUND_MODE_BURST
                .iter()
                .flat_map(|family| self.burst_answer(family))
                .map(Some);
            std::iter::once(self.sound_mode_line())
                .chain(burst)
                .collect()
        } else if stem == ALL_ZONE_STEREO {
            let burst = ALL_ZONE_STEREO_BURST
                .iter()
                .flat_map(|family| self.burst_answer(family));
            self.static_answer(stem)
                .into_iter()
                .chain(self.sound_mode_line())
                .chain(burst)
                .map(Some)
                .collect()
        } else if stem == EQUALIZER_SPEAKERS && self.curves_follow_equalizer_speakers {
            self.equalizer_answer().into_iter().map(Some).collect()
        } else if stem == ZONE_2.power {
            vec![
                self.power_line(Zone::Zone2),
                self.source_line(Zone::Zone2),
                self.volume_line(Zone::Zone2),
            ]
        } else if stem == ZONE_2.mute {
            vec![self.mute_line(Zone::Zone2)]
        } else if stem == ON_SCREEN_MENU_PREFIX {
            vec![Some(menu_line(self.on_screen_menu).to_owned())]
        } else {
            self.static_answer(stem).into_iter().map(Some).collect()
        };
        lines.into_iter().flatten().collect()
    }

    /// Measured 2026-12-19 and 2026-12-24 on the X3800H only: the setting is followed by the curves
    /// it uses.
    fn equalizer_answer(&self) -> Vec<String> {
        let mut lines = self.static_answer(EQUALIZER_SPEAKERS);
        let told = lines.first().map(|line| parse_line(line.as_bytes()));
        if let Some(StateChange::SetupValue(setting)) = told
            && let Some(speakers) = EqualizerSpeakers::from_token(&setting.value)
        {
            let query = speakers.curves().query().query();
            let stem = query.trim_end_matches(QUERY_MARK).trim_end();
            lines.extend(self.static_answer(stem));
        }
        lines
    }

    /// Measured 2026-12-26: answered with the whole list. Never tried on the X3600H.
    fn apply_trigger_entry(&mut self, line: &str) -> Option<Vec<String>> {
        let (name, _) = line.rsplit_once(' ')?;
        let prefix = format!("{name} ");
        let is_known = !self.static_answer(&prefix).is_empty();
        if !self.curves_follow_equalizer_speakers || !is_known {
            return None;
        }
        self.replace_static(&prefix, line);
        Some(self.static_answer(TRIGGER_PREFIX))
    }

    /// Measured 2026-12-24: a curve is echoed, the setting also sends the list it names. On the X3600H
    /// (2027-01-01) the curve of the front pair was echoed; the setting was never tried there.
    fn apply_equalizer(&mut self, setup: &SetupLine, line: &str) -> Option<Vec<String>> {
        let (name, _) = line.rsplit_once(' ')?;
        let prefix = format!("{name} ");
        let is_known = !self.static_answer(&prefix).is_empty();
        if !is_known {
            return None;
        }
        if setup.kind == SetupValueKind::EqualizerSpeakers {
            if !self.curves_follow_equalizer_speakers {
                return None;
            }
            self.replace_static(&prefix, line);
            return Some(self.equalizer_answer());
        }
        self.store_curve(EqualizerCurve::from_line(setup)?);
        Some(vec![line.to_owned()])
    }

    /// The receiver keeps one curve per speaker; a pair and all only address several of them, and
    /// are told as the curve of their first speaker. Measured 2026-12-24 for all and the front
    /// pair, assumed for the other pairs.
    fn store_curve(&mut self, set: EqualizerCurve) {
        for channel in set.target.channels() {
            self.replace_curve(EqualizerCurve {
                target: EqualizerTarget::Channel(channel),
                ..set
            });
        }
        let pairs = CrossoverGroup::ALL.map(EqualizerTarget::Group);
        for target in pairs.into_iter().chain([EqualizerTarget::All]) {
            let first = target.channels().first().copied();
            if let Some(curve) = first.and_then(|channel| self.curve_of(channel)) {
                self.replace_curve(EqualizerCurve { target, ..curve });
            }
        }
    }

    fn curve_of(&self, channel: KnownChannel) -> Option<EqualizerCurve> {
        let target = EqualizerTarget::Channel(channel);
        let curves = self.static_lines.iter().filter_map(|line| told_curve(line));
        curves.into_iter().find(|curve| curve.target == target)
    }

    fn replace_curve(&mut self, curve: EqualizerCurve) {
        let same_target =
            |line: &&mut String| told_curve(line).is_some_and(|known| known.target == curve.target);
        if let Some(line) = self.static_lines.iter_mut().find(same_target) {
            *line = curve.telnet();
        }
    }

    /// Exact prefixes: the stem `PSDEL` must not answer with `PSDELAY 000` as well.
    fn sound_detail_answer(&self, kind: SoundDetailKind) -> Vec<String> {
        self.sound_details
            .iter()
            .filter(|line| line.starts_with(kind.prefix()))
            .cloned()
            .collect()
    }

    /// Probe 2026-11-15: Graphic EQ was taken with Dirac and MultEQ off and ignored with a
    /// Dirac slot active. That MultEQ on blocks it too is from the manual, not measured.
    /// Probe 2026-12-26: Headphone EQ was taken with headphones plugged in, which the audio menu
    /// tells; an attempt without them (2026-10-25) was ignored.
    fn is_offered(&self, kind: SoundDetailKind) -> bool {
        match kind {
            SoundDetailKind::GraphicEq => !self.room_correction_active(),
            SoundDetailKind::HeadphoneEq => {
                let audio_menu = self.static_answer(AUDIO_MENU_PREFIX);
                let digits = audio_menu
                    .iter()
                    .find_map(|line| line.strip_prefix(AUDIO_MENU_PREFIX));
                digits
                    .and_then(|digits| MenuMask::Audio.availability(digits))
                    .is_some_and(|told| told.get(&kind) == Some(&Availability::Available))
            }
            _ => true,
        }
    }

    /// Dirac on a Dirac model, MultEQ (Audyssey) on the others; a model without the line has
    /// none of that kind.
    pub(super) fn room_correction_active(&self) -> bool {
        let is_off = |prefix: &str, off: &str| {
            self.static_answer(prefix)
                .iter()
                .all(|line| line.trim_end() == off)
        };
        !(is_off(DIRAC_PREFIX, DIRAC_OFF_LINE) && is_off(MULTEQ_PREFIX, MULTEQ_OFF_LINE))
    }

    /// A slot set while another slot is active; a receiver whose filters lost their calibration
    /// validity does not stay on the new slot.
    fn is_direct_dirac_switch(&self, line: &str) -> bool {
        let StateChange::DiracActiveSlot(Some(requested)) = parse_line(line.as_bytes()) else {
            return false;
        };
        self.static_lines
            .iter()
            .filter(|held| held.starts_with(DIRAC_PREFIX))
            .any(|held| {
                matches!(
                    parse_line(held.as_bytes()),
                    StateChange::DiracActiveSlot(Some(active)) if active != requested
                )
            })
    }

    /// One line per kind: the recorded session and the detail probe both list some of them.
    fn hold_sound_details(&mut self, lines: Vec<String>) {
        for line in lines {
            let change = parse_line(line.as_bytes());
            replace_same_kind(&mut self.sound_details, &change, &line);
        }
    }

    /// The lines of a burst are held as read values or as replayed lines.
    fn burst_answer(&self, prefix: &str) -> Vec<String> {
        let mut lines = self.static_answer(prefix);
        let details = self.sound_details.iter();
        lines.extend(details.filter(|line| line.starts_with(prefix)).cloned());
        lines
    }

    fn static_answer(&self, prefix: &str) -> Vec<String> {
        self.static_lines
            .iter()
            .filter(|line| line.starts_with(prefix))
            .cloned()
            .collect()
    }

    fn apply_command(&mut self, line: &str) -> Vec<String> {
        if let Some((zone, up)) = volume_step(line) {
            return self.step_volume(zone, up);
        }
        if let Some(lines) = self.step_channel_level(line) {
            return lines;
        }
        if let Some(lines) = self.apply_menu_key(line) {
            return lines;
        }
        let sets_sound_mode =
            line.starts_with(SOUND_MODE) && !line.starts_with(MAIN_QUICK_SELECT_PREFIX);
        if sets_sound_mode && self.all_zone_stereo_runs() {
            return self.sound_mode_line().into_iter().collect();
        }
        if let Some(lines) = self.apply_menu_command(line) {
            return lines;
        }
        let change = parse_line(line.as_bytes());
        let switches_main_off = matches!(
            change,
            StateChange::SystemPower { on: false }
                | StateChange::ZonePower {
                    zone: Zone::Main,
                    on: false
                }
        );
        if switches_main_off && self.all_zone_stereo_runs() {
            return self.end_all_zone_stereo_with_the_main_zone(line);
        }
        if let Some(lines) = self.apply_setting(&change, line) {
            return lines;
        }
        if let StateChange::SystemPower { on } = change {
            return self.apply_system_power(on);
        }
        if let StateChange::ZonePower { zone, on } = change {
            return self.apply_zone_power(zone, on);
        }
        let Some(zone) = target_zone(&change) else {
            return Vec::new();
        };
        if let StateChange::ZoneSource { source, .. } = &change
            && zone == Zone::Zone2
            && !self.zone(zone).is_on()
        {
            return self.wake_zone2_with(source.clone());
        }
        if !self.zone(zone).is_on() {
            return Vec::new();
        }
        match change {
            StateChange::ZoneVolume { volume, .. } => self.apply_volume(zone, volume),
            // Measured 2026-11-14: a set of the value the receiver already has gets no echo
            // (`MU`, `SI`, `ZM`, `PSTONE CTRL`, `PSBAS`).
            StateChange::ZoneMute { muted, .. } if self.zone(zone).muted == Some(muted) => {
                Vec::new()
            }
            StateChange::ZoneSource { ref source, .. }
                if self.zone(zone).source.as_ref() == Some(source) =>
            {
                Vec::new()
            }
            StateChange::SoundMode(ref mode) if self.sound_mode.as_ref() == Some(mode) => {
                Vec::new()
            }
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

    /// A Web Control sound mode set; like an `MS` set it needs the main zone on. That All Zone
    /// Stereo keeps it out like an `MS` set is assumed.
    fn apply_web_sound_mode(&mut self, set: WebSoundModeSet) -> Option<Vec<String>> {
        if self.all_zone_stereo_runs() {
            return Some(self.sound_mode_line().into_iter().collect());
        }
        let main_is_on = self.zone(Zone::Main).is_on();
        let menu = self.sound_mode_menu.as_mut()?;
        let mut trial = menu.clone();
        let lines = trial.apply_web(set)?;
        if !main_is_on {
            return Some(Vec::new());
        }
        *menu = trial;
        self.sound_mode = Some(SoundMode::from_token(&menu.active_token()));
        Some(lines)
    }

    /// The on-screen menu. The simulator has no menu tree, so an open menu counts as the top
    /// level: back and left close it. Measured 2026-12-13: a set of the state the menu already
    /// has gets no echo, and the other keys get no answer.
    fn apply_menu_key(&mut self, line: &str) -> Option<Vec<String>> {
        if let StateChange::OnScreenMenu(open) = parse_line(line.as_bytes()) {
            let changed = self.on_screen_menu != open;
            self.on_screen_menu = open;
            return Some(
                changed
                    .then(|| menu_line(open).to_owned())
                    .into_iter()
                    .collect(),
            );
        }
        if !line.starts_with(MENU_KEY_PREFIX) || line.starts_with(ALL_ZONE_STEREO) {
            return None;
        }
        let closes = line == MENU_BACK || line == MENU_LEFT;
        if closes && self.on_screen_menu {
            self.on_screen_menu = false;
            return Some(vec![ON_SCREEN_MENU_CLOSED_LINE.to_owned()]);
        }
        Some(Vec::new())
    }

    /// Sound mode lines the menu model decides; the main zone must be on, like for any mode.
    fn apply_menu_command(&mut self, line: &str) -> Option<Vec<String>> {
        let main_is_on = self.zone(Zone::Main).is_on();
        let menu = self.sound_mode_menu.as_mut()?;
        let mut trial = menu.clone();
        let lines = trial.apply(line)?;
        if !main_is_on {
            return Some(Vec::new());
        }
        *menu = trial;
        self.sound_mode = Some(SoundMode::from_token(&menu.active_token()));
        Some(lines)
    }

    /// Settings the simulator answers by replacing its replayed line; `None` for other lines.
    /// A set of the value it already holds is answered with nothing, like a main zone set.
    fn apply_setting(&mut self, change: &StateChange, line: &str) -> Option<Vec<String>> {
        // The replayed lines keep the device details of the start, whatever was set since.
        let is_device_detail = matches!(change, StateChange::DeviceDetail(_));
        let held = if is_device_detail && !self.device_details.is_empty() {
            vec![&self.device_details]
        } else {
            vec![&self.static_lines, &self.sound_details]
        };
        let already_held = held.into_iter().flatten().any(|held| held == line);
        // The stored source of Video Select also switches it on. A curve for all or a pair was
        // echoed and taken although its line told that value already (2026-12-24).
        let is_value_set = !matches!(
            change,
            StateChange::SpeakerSetup(_)
                | StateChange::QuickSelect { .. }
                | StateChange::SetupValue(SetupLine {
                    kind: SetupValueKind::VideoSelectSource
                        | SetupValueKind::EqualizerCurveOfAll
                        | SetupValueKind::EqualizerCurves,
                    ..
                })
        );
        if already_held && is_value_set {
            return Some(Vec::new());
        }
        if let StateChange::Zone2Setting(setting) = change {
            return self.apply_zone2_setting(*setting, line);
        }
        if let StateChange::SpeakerSetup(setup) = change {
            return self.apply_speaker_setup(setup, line);
        }
        if let StateChange::SoundDetail(detail) = change {
            let is_settable =
                SETTABLE_SOUND_DETAILS.contains(&detail.kind()) && self.is_offered(detail.kind());
            return is_settable.then(|| {
                replace_same_kind(&mut self.sound_details, change, line);
                vec![line.to_owned()]
            });
        }
        if let StateChange::DeviceDetail(detail) = change {
            return self.apply_device_detail(*detail, change, line);
        }
        if let StateChange::SetupValue(setup) = change {
            return self.apply_setup_value(setup, line);
        }
        if let Some(lines) = self.apply_audyssey(change, line) {
            return Some(lines);
        }
        if let Some(lines) = self.apply_source_setup(change) {
            return Some(lines);
        }
        let prefix = match change {
            StateChange::Lfe(_) => LFE_PREFIX,
            StateChange::DiracActiveSlot(_) => DIRAC_PREFIX,
            StateChange::Dimmer(_) => DIMMER_PREFIX,
            StateChange::AutoStandby(_) => AUTO_STANDBY_PREFIX,
            StateChange::QuickSelect {
                zone: Zone::Zone2, ..
            } if self.zone(Zone::Zone2).is_on() => ZONE2_QUICK_SELECT_PREFIX,
            StateChange::QuickSelect {
                zone: Zone::Zone2, ..
            } => return Some(Vec::new()),
            // The slot's source, volume and sound mode that follow (2026-11-15) are left out.
            StateChange::QuickSelect {
                zone: Zone::Main, ..
            } => MAIN_QUICK_SELECT_PREFIX,
            _ => return None,
        };
        self.replace_static(prefix, line);
        if prefix == DIRAC_PREFIX {
            self.follow_room_correction();
        }
        Some(vec![line.to_owned()])
    }

    /// Measured 2026-12-24 on the X3800H: the audio menu offers the graphic EQ with room correction off
    /// and greys it with it on.
    fn follow_room_correction(&mut self) {
        let digit = if self.room_correction_active() {
            "1"
        } else {
            "2"
        };
        let place = AUDIO_MENU_PREFIX.len() + AUDIO_MENU_EQUALIZER_DIGIT;
        let menus = self.static_lines.iter_mut();
        for menu in menus.filter(|line| line.starts_with(AUDIO_MENU_PREFIX)) {
            if menu.len() > place {
                menu.replace_range(place..=place, digit);
            }
        }
    }

    /// Measured 2027-01-01 on the X3600H: with a calibration every value is echoed, the reference level
    /// only while Dynamic EQ is on. Dynamic EQ switches MultEQ on first, in the mode it had before;
    /// only the reference mode was seen to come back. Without a calibration nothing is taken (X3800H,
    /// 2026-10-23).
    fn apply_audyssey(&mut self, change: &StateChange, line: &str) -> Option<Vec<String>> {
        let prefix = match change {
            StateChange::DynamicEq(_) => DYNAMIC_EQ_PREFIX,
            StateChange::DynamicVolume(_) => DYNAMIC_VOLUME_PREFIX,
            StateChange::MultEq(_) => MULTEQ_PREFIX,
            StateChange::ReferenceLevel(_) => REFERENCE_LEVEL_PREFIX,
            _ => return None,
        };
        let holds = |held: &str| self.static_lines.iter().any(|known| known == held);
        let needs_dynamic_eq = prefix == REFERENCE_LEVEL_PREFIX;
        let is_ignored = needs_dynamic_eq && !holds(DYNAMIC_EQ_ON_LINE);
        if !self.takes_audyssey_sets || is_ignored {
            return Some(Vec::new());
        }
        let wakes_mult_eq = line == DYNAMIC_EQ_ON_LINE && holds(MULTEQ_OFF_LINE);
        self.replace_static(prefix, line);
        if !wakes_mult_eq {
            return Some(vec![line.to_owned()]);
        }
        self.replace_static(MULTEQ_PREFIX, MULTEQ_ON_LINE);
        Some(vec![MULTEQ_ON_LINE.to_owned(), line.to_owned()])
    }

    /// Measured 2026-10-25: zone 2 tone and levels are set with zone 2 off too, and a level set
    /// echoes both channels. The choice settings are replaced like the other read values.
    fn apply_zone2_setting(&mut self, setting: Zone2Setting, line: &str) -> Option<Vec<String>> {
        let prefix = match setting {
            Zone2Setting::Bass(_) => ZONE2_BASS_PREFIX.to_owned(),
            Zone2Setting::Treble(_) => ZONE2_TREBLE_PREFIX.to_owned(),
            Zone2Setting::ChannelLevel { channel, .. } => {
                format!("{ZONE2_CHANNEL_LEVEL_PREFIX}{} ", channel.token())
            }
            _ if SETTABLE_ZONE2_SETTINGS.contains(&setting.kind()) => {
                replace_same_kind(
                    &mut self.static_lines,
                    &StateChange::Zone2Setting(setting),
                    line,
                );
                return Some(vec![line.to_owned()]);
            }
            _ => return None,
        };
        self.replace_static(&prefix, line);
        if let Zone2Setting::ChannelLevel { .. } = setting {
            return Some(self.static_answer(ZONE2_CHANNEL_LEVEL_PREFIX));
        }
        Some(vec![line.to_owned()])
    }

    /// Measured 2026-12-19/20: a setup menu set is echoed, a lip sync set with its whole block. A
    /// receiver that tells the value in another spelling is not known to take the set.
    fn apply_setup_value(&mut self, setup: &SetupLine, line: &str) -> Option<Vec<String>> {
        if matches!(
            setup.kind,
            SetupValueKind::VideoSelect | SetupValueKind::VideoSelectSource
        ) {
            return self.apply_video_select(line);
        }
        if setup.kind.is_of_the_graphic_eq() {
            return self.apply_equalizer(setup, line);
        }
        if setup.kind == SetupValueKind::TriggerAssignments {
            return self.apply_trigger_entry(line);
        }
        let (name, _) = line.rsplit_once(' ')?;
        let prefix = format!("{name} ");
        let on_this_model = if self.curves_follow_equalizer_speakers {
            SETTABLE_ON_THE_X3800H
        } else {
            &[]
        };
        let (_, offered) = SETTABLE_SETUP_VALUES
            .iter()
            .chain(on_this_model)
            .find(|(settable, _)| *settable == setup.kind)?;
        let is_limit = setup.kind == SetupValueKind::VolumeLimit;
        let is_refused = is_limit && !offered.contains(&setup.value.as_str());
        if is_refused || self.static_answer(&prefix).is_empty() {
            return None;
        }
        self.replace_static(&prefix, line);
        Some(match setup.kind {
            SetupValueKind::AutoLipSync => self.static_answer(LIP_SYNC_PREFIX),
            SetupValueKind::VolumeLimit => {
                let limit = Volume::from_telnet(&setup.value).ok();
                self.maximum_volume = limit.or(self.unlimited_volume);
                let maximum = self.maximum_volume_line();
                maximum.into_iter().chain([line.to_owned()]).collect()
            }
            SetupValueKind::AllZoneStereo if line == ALL_ZONE_STEREO_STOP => {
                self.stop_all_zone_stereo()
            }
            SetupValueKind::AllZoneStereo => self.start_all_zone_stereo(),
            _ => vec![line.to_owned()],
        })
    }

    /// Measured 2026-12-24: a source switches it on, also the stored one, and so does `SVON`; off
    /// keeps the source. A new source is told before the switch, too. With a main source that does not
    /// offer it nothing happens and no line comes.
    fn apply_video_select(&mut self, line: &str) -> Option<Vec<String>> {
        let offered =
            StateChange::SetupValue(SetupLine::single(SetupValueKind::VideoSelectOffer, "ON"));
        let menu = self.static_answer(OPTION_MENU_PREFIX);
        if !menu
            .iter()
            .any(|known| parse_line(known.as_bytes()) == offered)
        {
            return None;
        }
        let is_switch = |line: &str| [VIDEO_SELECT_ON_LINE, VIDEO_SELECT_OFF_LINE].contains(&line);
        let before = self.static_answer(VIDEO_SELECT_PREFIX);
        let source = before.iter().find(|known| !is_switch(known))?.clone();
        let source = if is_switch(line) {
            source
        } else {
            line.to_owned()
        };
        let switch = match line {
            VIDEO_SELECT_OFF_LINE => VIDEO_SELECT_OFF_LINE,
            _ => VIDEO_SELECT_ON_LINE,
        };
        for known in &mut self.static_lines {
            if is_switch(known) {
                *known = switch.to_owned();
            } else if known.starts_with(VIDEO_SELECT_PREFIX) {
                known.clone_from(&source);
            }
        }
        let switch = switch.to_owned();
        let was_switched = !before.contains(&switch);
        let is_new_source = !before.contains(&source);
        Some(match (is_new_source, was_switched) {
            (true, true) => vec![source.clone(), switch, source],
            (true, false) => vec![source],
            (false, true) => vec![switch, source],
            (false, false) => Vec::new(),
        })
    }

    fn start_all_zone_stereo(&mut self) -> Vec<String> {
        self.zone_2.on = Some(true);
        let main_source = self.main.source.clone();
        let zone2_source = std::mem::replace(&mut self.zone_2.source, main_source);
        let mode = SoundMode::from_token(ALL_ZONE_STEREO_MODE);
        let sound_mode = self.sound_mode.replace(mode);
        self.before_all_zone_stereo = Some((sound_mode, zone2_source));
        self.all_zone_stereo_lines(ALL_ZONE_STEREO_START)
    }

    /// Measured with zone 2 off before the start only. A zone 2 switched off meanwhile is not
    /// named again.
    fn stop_all_zone_stereo(&mut self) -> Vec<String> {
        let zone2_was_off = !self.zone_2.is_on();
        self.restore_before_all_zone_stereo();
        let mut lines = self.all_zone_stereo_lines(ALL_ZONE_STEREO_STOP);
        if zone2_was_off {
            lines.remove(0);
        }
        lines
    }

    fn restore_before_all_zone_stereo(&mut self) {
        self.zone_2.on = Some(false);
        if let Some((sound_mode, zone2_source)) = self.before_all_zone_stereo.take() {
            self.sound_mode = sound_mode;
            self.zone_2.source = zone2_source;
        }
    }

    fn all_zone_stereo_runs(&self) -> bool {
        self.before_all_zone_stereo.is_some()
    }

    /// Measured 2026-12-20: `ZMOFF` puts the whole receiver into standby then. The lines of
    /// `all_zone_stereo_standby_end_lines` follow.
    fn end_all_zone_stereo_with_the_main_zone(&mut self, line: &str) -> Vec<String> {
        self.restore_before_all_zone_stereo();
        self.replace_static(&format!("{ALL_ZONE_STEREO} "), ALL_ZONE_STEREO_STOP);
        let mut lines = self.apply_system_power(false);
        // The line of the command comes first.
        lines.sort_by_key(|answer| answer != line);
        lines
    }

    fn all_zone_stereo_standby_end_lines(&self) -> Vec<String> {
        [
            self.source_line(Zone::Zone2),
            Some(ALL_ZONE_STEREO_STOP.to_owned()),
            self.sound_mode_line(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn all_zone_stereo_lines(&self, echo: &str) -> Vec<String> {
        [
            self.power_line(Zone::Zone2),
            self.sound_mode_line(),
            self.source_line(Zone::Zone2),
            Some(echo.to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Measured 2026-12-11: a source list set is answered with the whole list (the HDCP and
    /// 4K/8K format sets too, 2026-12-12); a level set only when the source plays. A used
    /// connector is taken by both sources, and a name is cut to 16 characters and padded to them.
    fn apply_source_setup(&mut self, change: &StateChange) -> Option<Vec<String>> {
        let (family, source, value) = match change {
            StateChange::SourceName { source, name } => {
                let cut: String = name.chars().take(SOURCE_NAME_LIMIT).collect();
                (
                    SOURCE_NAME_FAMILY,
                    source,
                    format!("{cut:<SOURCE_NAME_LIMIT$}"),
                )
            }
            StateChange::SourceUsage { source, used } => {
                let usage = if *used { SOURCE_IN_USE } else { SOURCE_DELETED };
                (SOURCE_USAGE_FAMILY, source, usage.to_owned())
            }
            StateChange::SourceConnector {
                source,
                kind,
                connector,
            } => (kind.prefix(), source, connector.token()),
            StateChange::SourceInputMode { source, mode } => {
                (SOURCE_INPUT_MODE_FAMILY, source, mode.to_string())
            }
            StateChange::SourceLevel { source, decibels } => (
                SOURCE_LEVEL_FAMILY,
                source,
                (SOURCE_LEVEL_ZERO + decibels).to_string(),
            ),
            StateChange::SourceHdcp { source, setting } => {
                (SOURCE_HDCP_FAMILY, source, setting.to_string())
            }
            StateChange::SourceSignalFormat { source, format } => {
                (SOURCE_SIGNAL_FORMAT_FAMILY, source, format.to_string())
            }
            _ => return None,
        };
        if family == SOURCE_SIGNAL_FORMAT_FAMILY {
            // Told with a custom format as `ON` (2026-12-25).
            let extra = format!("{family}{source}MRC ");
            self.replace_static(&extra, &format!("{extra}OFF"));
        }
        self.replace_static(
            &format!("{family}{source} "),
            &format!("{family}{source} {value}"),
        );
        let is_level = family == SOURCE_LEVEL_FAMILY;
        let plays = self.zone(Zone::Main).source.as_ref() == Some(source);
        if is_level && !plays {
            return Some(Vec::new());
        }
        Some(self.static_answer(family))
    }

    /// Measured 2026-10-25: each settable detail is echoed. A preset switch also re-sends that
    /// preset's speaker setup, which the simulator, holding one preset, leaves out.
    fn apply_device_detail(
        &mut self,
        detail: DeviceDetail,
        change: &StateChange,
        line: &str,
    ) -> Option<Vec<String>> {
        if !SETTABLE_DEVICE_DETAILS.contains(&detail.kind()) {
            return None;
        }
        match detail {
            DeviceDetail::BluetoothTransmitter(on) => {
                replace_same_kind(&mut self.device_details, change, line);
                let state = if on { "OPTXM DIS" } else { "OPTXM AVL" };
                replace_same_kind(
                    &mut self.device_details,
                    &parse_line(state.as_bytes()),
                    state,
                );
                Some(self.bluetooth_block())
            }
            DeviceDetail::BluetoothOutput(_) | DeviceDetail::BluetoothHeadphones(_) => {
                // AppCommand0300 marks both as not adjustable while the transmitter is off.
                if !self.device_details.iter().any(|held| held == "BTTX ON") {
                    return None;
                }
                replace_same_kind(&mut self.device_details, change, line);
                Some(self.bluetooth_block())
            }
            _ => {
                replace_same_kind(&mut self.device_details, change, line);
                Some(vec![line.to_owned()])
            }
        }
    }

    /// Measured 2026-12-26: every Bluetooth set is answered with the whole block.
    fn bluetooth_block(&self) -> Vec<String> {
        let mut block = self.device_detail_answer("BTTX");
        block.extend(self.device_detail_answer("OPTXM"));
        block
    }

    fn device_detail_answer(&self, stem: &str) -> Vec<String> {
        let held = self
            .device_details
            .iter()
            .filter(|line| line.starts_with(stem));
        let mut answer: Vec<String> = held.cloned().collect();
        if stem == "OPTXM" && !answer.is_empty() {
            if answer[0] != "OPTXM AVL" {
                answer.insert(0, "OPTXM ACT".to_owned());
            }
            answer.push("OPTXM END".to_owned());
        }
        answer
    }

    /// Measured 2026-10-25: each set is echoed; a level set also mirrors itself as `SSTTL`, a
    /// tactile transducer set answers the whole block. The receiver takes these sets while a
    /// Dirac filter locks its setup menu.
    fn apply_speaker_setup(&mut self, setup: &SpeakerSetupLine, line: &str) -> Option<Vec<String>> {
        match setup {
            SpeakerSetupLine::Level { channel, level } => {
                let mirror = format!(
                    "{SPEAKER_LEVEL_MIRROR_PREFIX}{channel} {}",
                    level.to_telnet()
                );
                self.replace_static(&format!("{SPEAKER_LEVEL_PREFIX}{channel} "), line);
                self.replace_static(&format!("{SPEAKER_LEVEL_MIRROR_PREFIX}{channel} "), &mirror);
                Some(vec![line.to_owned(), mirror])
            }
            SpeakerSetupLine::Distance { channel, .. } => {
                self.replace_static(&format!("{SPEAKER_DISTANCE_PREFIX}{channel} "), line);
                Some(vec![line.to_owned()])
            }
            SpeakerSetupLine::Crossover { group, .. } => {
                self.replace_static(&format!("{CROSSOVER_PREFIX}{} ", group.token()), line);
                Some(vec![line.to_owned()])
            }
            SpeakerSetupLine::TactileTransducerOn(_) => {
                self.replace_static(TACTILE_SWITCH_PREFIX, line);
                Some(self.static_answer(TACTILE_PREFIX))
            }
            SpeakerSetupLine::TactileTransducerLevel(_) => {
                self.replace_static(TACTILE_LEVEL_PREFIX, line);
                Some(self.static_answer(TACTILE_PREFIX))
            }
            SpeakerSetupLine::TactileTransducerLowPass(_) => {
                self.replace_static(TACTILE_LOW_PASS_PREFIX, line);
                Some(self.static_answer(TACTILE_PREFIX))
            }
            SpeakerSetupLine::Configuration { .. } | SpeakerSetupLine::SurroundBackCount(_) => None,
        }
    }

    /// Measured: a step answers with the whole channel level list, and with a Dirac filter on with
    /// nothing (X3800H, 2026-12-24).
    fn step_channel_level(&mut self, line: &str) -> Option<Vec<String>> {
        let body = line.strip_prefix(CHANNEL_LEVEL_PREFIX)?;
        let (channel, step) = if let Some(channel) = body.strip_suffix(STEP_UP_SUFFIX) {
            (channel, CHANNEL_STEP_DECIBELS)
        } else {
            (body.strip_suffix(STEP_DOWN_SUFFIX)?, -CHANNEL_STEP_DECIBELS)
        };
        let dirac = self.static_answer(DIRAC_PREFIX);
        if dirac.iter().any(|line| line != DIRAC_OFF_LINE) {
            return Some(Vec::new());
        }
        let prefix = format!("{CHANNEL_LEVEL_PREFIX}{channel} ");
        let current = self.static_answer(&prefix).into_iter().next()?;
        let level = ChannelLevel::from_telnet(&current[prefix.len()..]).ok()?;
        let stepped = ChannelLevel::from_decibels(level.decibels() + step).unwrap_or(level);
        self.replace_static(&prefix, &format!("{prefix}{}", stepped.to_telnet()));
        let mut list = self.static_answer(CHANNEL_LEVEL_PREFIX);
        list.retain(|entry| entry != CHANNEL_LIST_END);
        list.push(CHANNEL_LIST_END.to_owned());
        Some(list)
    }

    fn replace_static(&mut self, prefix: &str, line: &str) {
        match self
            .static_lines
            .iter_mut()
            .find(|known| known.starts_with(prefix))
        {
            Some(known) => *known = line.to_owned(),
            None => self.static_lines.push(line.to_owned()),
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
        if self.zone(zone).on == Some(on) {
            return Vec::new();
        }
        let system_was_on = self.system_on();
        self.zone_mut(zone).on = Some(on);
        let mut lines = Vec::new();
        // Assumed, not measured: the device reports the derived system power when a zone
        // command flips it, as it reports `PW` lines on every other power change.
        if self.system_on() != system_was_on {
            lines.push(self.system_power_line());
        }
        lines.extend(self.power_line(zone));
        lines
    }

    /// Probe 2026-10-23: a source set switches zone 2 on. That the power line comes first is
    /// assumed.
    fn wake_zone2_with(&mut self, source: Source) -> Vec<String> {
        self.zone_2.source = Some(source);
        let mut lines = self.apply_zone_power(Zone::Zone2, true);
        lines.extend(self.source_line(Zone::Zone2));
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

    fn step_volume(&mut self, zone: Zone, up: bool) -> Vec<String> {
        let Some(current) = self.zone(zone).volume else {
            return Vec::new();
        };
        if !self.zone(zone).is_on() {
            return Vec::new();
        }
        let step = zone.volume_step_decibels() * if up { 1.0 } else { -1.0 };
        let stepped = Volume::from_decibels(current.decibels() + step).unwrap_or(current);
        self.apply_volume(zone, stepped)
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

/// Replaces the line holding the same kind of read value as `change`, or adds `line`.
fn replace_same_kind(lines: &mut Vec<String>, change: &StateChange, line: &str) {
    let same_kind = |known: &String| match (parse_line(known.as_bytes()), change) {
        (StateChange::SoundDetail(old), StateChange::SoundDetail(new)) => old.kind() == new.kind(),
        (StateChange::Zone2Setting(old), StateChange::Zone2Setting(new)) => {
            old.kind() == new.kind()
        }
        (StateChange::DeviceDetail(old), StateChange::DeviceDetail(new)) => {
            old.kind() == new.kind()
        }
        _ => false,
    };
    match lines.iter_mut().find(|known| same_kind(known)) {
        Some(known) => *known = line.to_owned(),
        None => lines.push(line.to_owned()),
    }
}

/// A set of the graphic EQ's curves or speakers, or a query of them; not its switch `PSGEQ`.
fn is_of_the_graphic_eq(line: &str) -> bool {
    let is_query = SetupValueKind::ALL
        .into_iter()
        .filter(|kind| kind.is_of_the_graphic_eq())
        .any(|kind| kind.query().query() == line);
    let is_set = matches!(
        parse_line(line.as_bytes()),
        StateChange::SetupValue(set) if set.kind.is_of_the_graphic_eq()
    );
    is_query || is_set
}

fn told_curve(line: &str) -> Option<EqualizerCurve> {
    match parse_line(line.as_bytes()) {
        StateChange::SetupValue(told) => EqualizerCurve::from_line(&told),
        _ => None,
    }
}

/// The zone whose volume `line` moves by a step, and whether that is up.
fn volume_step(line: &str) -> Option<(Zone, bool)> {
    let known = VOLUME_STEPS.iter().find(|(step, ..)| *step == line);
    known.map(|(_, zone, up)| (*zone, *up))
}

/// How late the device echoes a set; `None` for an answer at once.
fn echo_delay(line: &str) -> Option<Duration> {
    if line == SOUND_MODE_MENU_QUERY {
        return Some(SOUND_MODE_MENU_ANSWER);
    }
    // `Z2?` and `Z2UP` parse like zone 2 source lines but are answered at once.
    if line.ends_with(QUERY_MARK) || volume_step(line).is_some() {
        return None;
    }
    match parse_line(line.as_bytes()) {
        StateChange::ZonePower {
            zone: Zone::Zone2,
            on: true,
        }
        | StateChange::ZoneSource {
            zone: Zone::Zone2, ..
        }
        | StateChange::QuickSelect {
            zone: Zone::Zone2, ..
        } => Some(ZONE2_SLOW_ECHO),
        StateChange::ZoneSource {
            zone: Zone::Main, ..
        } => Some(MAIN_SOURCE_SLOW_ECHO),
        StateChange::QuickSelect {
            zone: Zone::Main, ..
        } => Some(MAIN_QUICK_SELECT_SLOW_ECHO),
        StateChange::SoundMode(_) => Some(SOUND_MODE_SLOW_ECHO),
        StateChange::DeviceDetail(DeviceDetail::SpeakerPreset(_)) => Some(SPEAKER_PRESET_ECHO),
        StateChange::DynamicEq(_)
        | StateChange::DynamicVolume(_)
        | StateChange::MultEq(_)
        | StateChange::ReferenceLevel(_) => Some(AUDYSSEY_ECHO),
        _ => None,
    }
}

/// When the receiver follows an echoed set with `MVMAX 98` and its real limit. A preset switch
/// does too, inside the speaker setup burst the simulator leaves out.
fn volume_limit_pair(line: &str) -> Option<VolumeLimitPair> {
    match parse_line(line.as_bytes()) {
        StateChange::SpeakerSetup(
            SpeakerSetupLine::Distance { .. } | SpeakerSetupLine::Crossover { .. },
        ) => Some(SPEAKER_SETUP_LIMITS),
        StateChange::SoundDetail(detail) => LIMIT_REPORTING_SOUND_DETAILS
            .contains(&detail.kind())
            .then_some(QUICK_LIMITS),
        StateChange::DeviceDetail(DeviceDetail::HdmiAudioOutput(_)) => Some(QUICK_LIMITS),
        StateChange::DeviceDetail(DeviceDetail::Upscaler(_) | DeviceDetail::HdmiMonitor(_))
        | StateChange::Zone2Setting(Zone2Setting::HdmiAudio(_))
        | StateChange::SetupValue(SetupLine {
            kind:
                SetupValueKind::AutoLipSync
                | SetupValueKind::HdmiControl
                | SetupValueKind::TvAudioSwitching
                | SetupValueKind::HdmiPowerOffControl
                | SetupValueKind::HdmiPowerSaving
                | SetupValueKind::HdmiArc
                | SetupValueKind::HdmiPassThrough
                | SetupValueKind::HdmiPassThroughSource,
            ..
        }) => Some(SLOW_LIMITS),
        _ => None,
    }
}

/// First word of a line, the family a static query answers by prefix.
fn family_token(line: &str) -> &str {
    line.split(' ').next().unwrap_or(line)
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
            | StateChange::OnScreenMenu(_)
    )
}

fn menu_line(open: bool) -> &'static str {
    if open {
        ON_SCREEN_MENU_OPEN_LINE
    } else {
        ON_SCREEN_MENU_CLOSED_LINE
    }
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
    /// Above the 100 ms rule with room, like the core's 120 ms pacing.
    const PACED_GAP: Duration = Duration::from_millis(150);

    async fn connect(address: SocketAddr) -> (TelnetReader, TelnetWriter) {
        TelnetLink::connect(&address.ip().to_string(), address.port(), TEST_DEADLINE)
            .await
            .expect("connect to simulator")
    }

    /// As in a session, the first command follows the accepted connection by a paced gap.
    async fn served(receiver: &SimulatedReceiver, connections: usize) {
        receiver.wait_for_telnet_clients(connections).await;
        tokio::time::sleep(PACED_GAP).await;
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

    fn answer(state: &mut TelnetState, line: &str) -> Vec<String> {
        state.handle_command(line)
    }

    /// Probe 2026-10-23.
    #[test]
    fn a_zone2_source_switches_zone2_on() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "Z2TUNER"), ["Z2ON", "Z2TUNER"]);
        assert_eq!(answer(&mut state, "Z2?"), ["Z2ON", "Z2TUNER", "Z240"]);
    }

    #[test]
    fn fixture_snapshot_is_the_first_value_of_each_family() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "PW?"), ["PWON"]);
        assert_eq!(answer(&mut state, "ZM?"), ["ZMON"]);
        assert_eq!(answer(&mut state, "MV?"), ["MV55", "MVMAX 84"]);
        assert_eq!(answer(&mut state, "MU?"), ["MUOFF"]);
        assert_eq!(answer(&mut state, "SI?"), ["SITV"]);
        assert_eq!(answer(&mut state, "MS?")[0], "MSMULTI CH IN");
        assert_eq!(answer(&mut state, "Z2?"), ["Z2OFF", "Z2SOURCE", "Z240"]);
        assert_eq!(answer(&mut state, "Z2MU?"), ["Z2MUOFF"]);
    }

    #[test]
    fn other_queries_answer_matching_fixture_lines() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "PSBAS ?"), ["PSBAS 50"]);
        assert_eq!(
            answer(&mut state, "SSINFFRM ?").last().map(String::as_str),
            Some("SSINFFRM END")
        );
        assert!(answer(&mut state, "XYZ?").is_empty());
        assert!(answer(&mut state, "?").is_empty());
    }

    #[test]
    fn x3600h_profile_has_its_own_snapshot() {
        let mut state = state(SimulatorProfile::X3600h);
        assert_eq!(answer(&mut state, "MV?"), ["MV47", "MVMAX 80"]);
        assert_eq!(answer(&mut state, "Z2?"), ["Z2ON", "Z2SOURCE", "Z262"]);
        assert_eq!(answer(&mut state, "MU?"), ["MUON"]);
    }

    #[test]
    fn the_menu_set_echoes_a_change_and_answers_its_query() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "MNMEN?"), ["MNMEN OFF"]);
        assert_eq!(answer(&mut state, "MNMEN ON"), ["MNMEN ON"]);
        assert_eq!(answer(&mut state, "MNMEN ON"), Vec::<String>::new());
        assert_eq!(answer(&mut state, "MNMEN?"), ["MNMEN ON"]);
    }

    #[test]
    fn back_and_left_close_an_open_menu() {
        let mut state = state(SimulatorProfile::X3800h);
        answer(&mut state, "MNMEN ON");
        assert_eq!(answer(&mut state, "MNCUP"), Vec::<String>::new());
        assert_eq!(answer(&mut state, "MNRTN"), ["MNMEN OFF"]);
        assert_eq!(answer(&mut state, "MNRTN"), Vec::<String>::new());
        answer(&mut state, "MNMEN ON");
        assert_eq!(answer(&mut state, "MNCLT"), ["MNMEN OFF"]);
    }

    #[test]
    fn other_menu_keys_get_no_answer() {
        let mut state = state(SimulatorProfile::X3800h);
        answer(&mut state, "MNMEN ON");
        for key in ["MNCDN", "MNCRT", "MNENT", "MNOPT", "MNINF", "MNCHL"] {
            assert_eq!(answer(&mut state, key), Vec::<String>::new(), "{key}");
        }
        assert_eq!(answer(&mut state, "MNMEN?"), ["MNMEN ON"]);
    }

    #[test]
    fn the_x3600h_profile_answers_the_menu_query() {
        let mut state = state(SimulatorProfile::X3600h);
        assert_eq!(answer(&mut state, "MNMEN?"), ["MNMEN OFF"]);
    }

    /// Measured 2026-12-11: a source list set is answered with the whole list, and a connector
    /// another source uses is taken by both.
    #[test]
    fn source_list_sets_echo_the_whole_list() {
        let mut state = state(SimulatorProfile::X3800h);
        let answer_lines = answer(&mut state, "SSHDMAUX2 HD1");
        for line in ["SSHDMAUX2 HD1", "SSHDMSAT/CBL HD1", "SSHDM END"] {
            assert!(
                answer_lines.iter().any(|known| known == line),
                "{line}: {answer_lines:?}"
            );
        }
        assert!(answer(&mut state, "SSHDM ?").contains(&"SSHDMAUX2 HD1".to_owned()));
    }

    /// Measured 2026-12-11: a level set is echoed only for the playing source.
    #[test]
    fn level_set_is_silent_unless_the_source_plays() {
        let mut state = state(SimulatorProfile::X3800h);
        assert!(answer(&mut state, "SSSLVAUX2 51").is_empty());
        assert!(answer(&mut state, "SSSLV ?").contains(&"SSSLVAUX2 51".to_owned()));
        assert!(answer(&mut state, "SSSLVTV 51").contains(&"SSSLVTV 51".to_owned()));
    }

    /// Measured 2026-12-11: a longer name is cut to 16 characters without a note.
    #[test]
    fn a_long_name_is_cut_to_sixteen_characters() {
        let mut state = state(SimulatorProfile::X3800h);
        let lines = answer(&mut state, "SSFUNAUX2 ABCDEFGHIJKLMNOPQRS");
        assert!(
            lines.contains(&"SSFUNAUX2 ABCDEFGHIJKLMNOP".to_owned()),
            "{lines:?}"
        );
    }

    /// Measured 2026-10-25: speaker setup sets are echoed; a tactile transducer set answers the
    /// whole block.
    #[test]
    fn speaker_setup_sets_are_echoed() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "SSCFRFRO 090"), ["SSCFRFRO 090"]);
        assert_eq!(
            answer(&mut state, "SSTTRLEV 51"),
            ["SSTTR OFF", "SSTTRLEV 51", "SSTTRLPF 080", "SSTTR END"]
        );
        assert_eq!(answer(&mut state, "SSLEVFL 50")[0], "SSLEVFL 50");
    }

    /// Measured 2026-12-24 on the X3800H.
    #[test]
    fn a_tactile_transducer_switch_answers_the_whole_block() {
        let mut state = state(SimulatorProfile::X3800h);
        let block = |on| [on, "SSTTRLEV 50", "SSTTRLPF 080", "SSTTR END"];
        assert_eq!(answer(&mut state, "SSTTR ON"), block("SSTTR ON"));
        assert_eq!(answer(&mut state, "SSTTR OFF"), block("SSTTR OFF"));
    }

    fn state_with_details(profile: SimulatorProfile) -> TelnetState {
        let fixtures = profile.fixtures();
        let lines = |fixture: Option<&str>| -> Vec<String> {
            fixture
                .map(|lines| lines.lines().map(str::to_owned).collect())
                .unwrap_or_default()
        };
        let mut state = TelnetState::from_fixture(fixtures.telnet);
        state.hold_sound_details(lines(fixtures.sound_details));
        state.device_details = lines(fixtures.device_details);
        state.static_lines.extend(lines(fixtures.zone2_settings));
        state
    }

    /// Measured 2026-10-25: a set of a settable read value is echoed and read back, the others get
    /// no echo. The Bluetooth lines were measured 2026-12-26.
    #[test]
    fn read_value_sets_are_echoed() {
        let mut state = state_with_details(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "PSDELAY 001"), ["PSDELAY 001"]);
        assert_eq!(answer(&mut state, "PSDELAY ?"), ["PSDELAY 001"]);
        assert_eq!(answer(&mut state, "VSAUDIO TV"), ["VSAUDIO TV"]);
        assert_eq!(answer(&mut state, "VSAUDIO ?"), ["VSAUDIO TV"]);
        assert_eq!(answer(&mut state, "Z2CSMONO"), ["Z2CSMONO"]);
        assert_eq!(answer(&mut state, "Z2CS?"), ["Z2CSMONO"]);
        assert!(answer(&mut state, "OPTXM CON").is_empty());
        assert!(answer(&mut state, "BTTX BT").is_empty());
        let block = |output, headphones| ["BTTX ON", output, "OPTXM ACT", headphones, "OPTXM END"];
        let on = answer(&mut state, "BTTX ON");
        assert_eq!(on, block("BTTX SP", "OPTXM DIS"));
        assert_eq!(answer(&mut state, "BTTX ?"), ["BTTX ON", "BTTX SP"]);
        let connected = answer(&mut state, "OPTXM CON");
        assert_eq!(connected, block("BTTX SP", "OPTXM CON"));
        let headphones_only = answer(&mut state, "BTTX BT");
        assert_eq!(headphones_only, block("BTTX BT", "OPTXM CON"));
        assert_eq!(
            answer(&mut state, "BTTX OFF"),
            ["BTTX OFF", "BTTX BT", "OPTXM AVL", "OPTXM END"]
        );
        assert!(answer(&mut state, "PSGEQ ON").is_empty());
        assert!(answer(&mut state, "VSVPMGAME").is_empty());
        assert_eq!(answer(&mut state, "VSVPM ?"), ["VSVPMAUTO"]);
    }

    /// Measured 2026-12-19 on the X3800H: a setup menu set is echoed and read back, and a lip
    /// sync set is followed by its block. Other settings, and the other receiver's spelling, were
    /// never tried.
    #[test]
    fn setup_value_sets_are_echoed() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "SSLAN ENG"), ["SSLAN ENG"]);
        assert_eq!(answer(&mut state, "SSLAN ?"), ["SSLAN ENG"]);
        assert!(answer(&mut state, "SSLAN ENG").is_empty());
        let block = ["OPALSSET OFF", "OPALSDSP ON", "OPALSVAL 000"];
        assert_eq!(answer(&mut state, "OPALSSET OFF"), block);
        assert!(answer(&mut state, "SSVCTZMALIM 080").is_empty());
        assert_eq!(
            answer(&mut state, "SSVCTZMA ?"),
            [
                "SSVCTZMADIS ABS",
                "SSVCTZMAMLV MUT",
                "SSVCTZMALIM OFF",
                "SSVCTZMAPON LAS"
            ]
        );
        let mut older = TelnetState::from_fixture("SSALSSET OFF");
        assert!(answer(&mut older, "OPALSSET ON").is_empty());
        assert!(volume_limit_pair("OPALSSET OFF").is_some());
        assert!(volume_limit_pair("SSLAN ENG").is_none());
    }

    /// Measured 2026-12-24 on the X3800H.
    #[test]
    fn equalizer_sets_are_echoed_and_the_speakers_bring_their_curves() {
        const FLAT: &str = "500:500:500:500:500:500:500:500:500";
        const RAISED: &str = "500:500:500:500:510:500:500:500:500";
        let mut state = state(SimulatorProfile::X3800h);
        let setup_values = SimulatorProfile::X3800h.fixtures().setup_values;
        let setup_values = setup_values.lines().map(str::to_owned);
        state.static_lines.extend(setup_values);
        state.curves_follow_equalizer_speakers = true;
        for (query, name, others) in [
            ("SSAEQALL ?", "SSAEQALLALL", 0),
            ("SSAEQLRS ?", "SSAEQLRSFRO", 15),
            ("SSAEQEAC ?", "SSAEQEACFL", 27),
        ] {
            let set = format!("{name} {RAISED}");
            assert_eq!(answer(&mut state, &set), [set.as_str()]);
            let told = answer(&mut state, query);
            assert_eq!(told[0], set);
            assert_eq!(told.len(), 1 + others, "{query}");
            assert_eq!(answer(&mut state, &format!("{name} {FLAT}")).len(), 1);
        }
        let all = ["SSGEQSPS ALL".to_owned(), format!("SSAEQALLALL {FLAT}")];
        assert_eq!(answer(&mut state, "SSGEQSPS ALL"), all);
        assert_eq!(answer(&mut state, "SSGEQSPS ?"), all);
        let each = answer(&mut state, "SSGEQSPS EAC");
        assert_eq!(each.last().map(String::as_str), Some("SSAEQEACEND"));
        state.curves_follow_equalizer_speakers = false;
        assert!(answer(&mut state, "SSGEQSPS LRS").is_empty());
    }

    /// Measured 2026-12-24 on the X3800H.
    #[test]
    fn a_curve_for_all_or_a_pair_reaches_each_of_its_speakers() {
        const RAISED: &str = "500:500:500:500:510:500:500:500:500";
        const LOWERED: &str = "500:500:500:500:490:500:500:500:500";
        let mut state = state(SimulatorProfile::X3800h);
        let setup_values = SimulatorProfile::X3800h.fixtures().setup_values;
        let setup_values = setup_values.lines().map(str::to_owned);
        state.static_lines.extend(setup_values);
        state.curves_follow_equalizer_speakers = true;
        let raised = |state: &mut TelnetState| -> Vec<String> {
            let lines = answer(state, "SSAEQEAC ?").into_iter();
            let raised = lines.filter(|line| line.ends_with(RAISED));
            raised
                .map(|line| line[8..].replace(&format!(" {RAISED}"), ""))
                .collect()
        };
        answer(&mut state, &format!("SSAEQLRSFRO {RAISED}"));
        assert_eq!(raised(&mut state), ["FL", "FR"]);
        assert_eq!(
            answer(&mut state, "SSAEQALL ?"),
            [format!("SSAEQALLALL {RAISED}")],
            "front left's"
        );
        answer(&mut state, &format!("SSAEQEACFL {LOWERED}"));
        assert_eq!(raised(&mut state), ["FR"]);
        let pairs = answer(&mut state, "SSAEQLRS ?");
        assert_eq!(pairs[0], format!("SSAEQLRSFRO {LOWERED}"), "front left's");
        answer(&mut state, &format!("SSAEQALLALL {RAISED}"));
        assert_eq!(raised(&mut state).len(), 27);
        let pairs = answer(&mut state, "SSAEQLRS ?");
        assert!(pairs[..15].iter().all(|line| line.ends_with(RAISED)));

        // Taken and echoed although its own line tells that value already.
        answer(&mut state, &format!("SSAEQALLALL {LOWERED}"));
        for (one, set) in [("CEN", "SSAEQALLALL"), ("FR", "SSAEQLRSFRO")] {
            answer(&mut state, &format!("SSAEQEAC{one} {RAISED}"));
            assert_eq!(raised(&mut state), [one]);
            let set = format!("{set} {LOWERED}");
            assert_eq!(answer(&mut state, &set), [set.as_str()]);
            assert_eq!(raised(&mut state), Vec::<String>::new());
        }
    }

    /// Measured 2026-12-20 on the X3800H.
    #[test]
    fn the_volume_limit_moves_the_maximum_volume() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(
            answer(&mut state, "SSVCTZMALIM 70"),
            ["MVMAX 70", "SSVCTZMALIM 70"]
        );
        assert_eq!(answer(&mut state, "MV?").last().unwrap(), "MVMAX 70");
        assert_eq!(
            answer(&mut state, "SSVCTZMALIM OFF"),
            ["MVMAX 84", "SSVCTZMALIM OFF"]
        );
        // Measured 2026-12-26, as is that the trigger output sends none.
        for line in [
            "SSHOSCON ON",
            "SSHOSPAS ON",
            "SSHOSCONSTS HD2",
            "SSHOSCONARC OFF",
        ] {
            assert!(volume_limit_pair(line).is_some(), "{line}");
        }
        assert!(volume_limit_pair("TR1 OFF").is_none());
    }

    /// Measured 2026-12-20 on the X3800H, with zone 2 off before.
    #[test]
    fn all_zone_stereo_takes_zone2_and_the_sound_mode_and_gives_them_back() {
        let mut state = state(SimulatorProfile::X3800h);
        let before = [answer(&mut state, "Z2?"), answer(&mut state, "MS?")];
        assert_eq!(
            answer(&mut state, "MNZST ON"),
            ["Z2ON", "MSALL ZONE STEREO", "Z2TV", "MNZST ON"]
        );
        assert!(answer(&mut state, "MNZST ON").is_empty());
        assert_eq!(answer(&mut state, "MSSTEREO"), ["MSALL ZONE STEREO"]);
        assert_eq!(answer(&mut state, "MNZST OFF").len(), 4);
        assert_eq!(
            [answer(&mut state, "Z2?"), answer(&mut state, "MS?")],
            before
        );
    }

    /// Measured 2026-12-20 on the X3800H.
    #[test]
    fn all_zone_stereo_outlasts_zone2_but_not_the_main_zone() {
        for (off, lines, told) in [
            ("Z2OFF", vec!["Z2OFF"], "MNZST ON"),
            ("ZMOFF", vec!["ZMOFF", "PWSTANDBY", "Z2OFF"], "MNZST OFF"),
            (
                "PWSTANDBY",
                vec!["PWSTANDBY", "ZMOFF", "Z2OFF"],
                "MNZST OFF",
            ),
        ] {
            let mut state = state(SimulatorProfile::X3800h);
            let before = answer(&mut state, "MS?");
            answer(&mut state, "MNZST ON");
            assert_eq!(answer(&mut state, off), lines);
            assert_eq!(answer(&mut state, "MNZST?")[0], told, "{off}");
            let stop = answer(&mut state, "MNZST OFF");
            assert_eq!(stop.contains(&"MNZST OFF".to_owned()), off == "Z2OFF");
            assert!(!stop.contains(&"Z2OFF".to_owned()), "already off");
            assert_eq!(answer(&mut state, "MS?"), before, "{off}");
            assert_eq!(answer(&mut state, "Z2?")[1], "Z2SOURCE", "{off}");
        }
    }

    /// Measured 2026-10-25: a level set echoes both channels, also with zone 2 off.
    #[test]
    fn zone2_level_set_echoes_both_channels() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "Z2CVFL 51"), ["Z2CVFL 51", "Z2CVFR 50"]);
        assert_eq!(answer(&mut state, "Z2CV?"), ["Z2CVFL 51", "Z2CVFR 50"]);
        assert_eq!(answer(&mut state, "Z2PSBAS 52"), ["Z2PSBAS 52"]);
        assert_eq!(answer(&mut state, "Z2PSBAS ?"), ["Z2PSBAS 52"]);
    }

    #[test]
    fn set_commands_change_state_and_echo_to_everyone() {
        let mut state = state(SimulatorProfile::X3800h);
        let reply = answer(&mut state, "MV50");
        assert_eq!(reply, ["MV50"]);
        assert_eq!(answer(&mut state, "MVUP"), ["MV505"]);
        assert_eq!(answer(&mut state, "MVDOWN"), ["MV50"]);
        assert_eq!(answer(&mut state, "MUON"), ["MUON"]);
        assert_eq!(answer(&mut state, "SIBD"), ["SIBD"]);
        assert_eq!(answer(&mut state, "MSSTEREO"), ["MSSTEREO"]);
        assert_eq!(answer(&mut state, "MV?"), ["MV50", "MVMAX 84"]);
    }

    #[test]
    fn volume_is_clamped_to_the_maximum() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "MV90"), ["MV84"]);
        assert_eq!(answer(&mut state, "MVUP"), ["MV84"]);
        assert_eq!(answer(&mut state, "MV00"), ["MV00"]);
        assert_eq!(answer(&mut state, "MVDOWN"), ["MV00"]);
    }

    #[test]
    fn unknown_set_commands_are_ignored() {
        let mut state = state(SimulatorProfile::X3800h);
        let reply = answer(&mut state, "FOOBAR");
        assert!(reply.is_empty());
        let reply = answer(&mut state, "MVMAX 80");
        assert!(reply.is_empty());
    }

    #[test]
    fn zone_two_follows_its_own_power() {
        let mut state = state(SimulatorProfile::X3800h);
        assert!(answer(&mut state, "Z250").is_empty(), "zone 2 starts off");
        assert_eq!(answer(&mut state, "Z2ON"), ["Z2ON"]);
        assert_eq!(answer(&mut state, "Z250"), ["Z250"]);
        assert_eq!(answer(&mut state, "Z2OFF"), ["Z2OFF"]);
    }

    #[test]
    fn zone_two_takes_volume_steps_while_it_is_on() {
        let mut state = state(SimulatorProfile::X3800h);
        assert!(answer(&mut state, "Z2UP").is_empty(), "zone 2 starts off");
        answer(&mut state, "Z2ON");
        assert_eq!(answer(&mut state, "Z250"), ["Z250"]);
        assert_eq!(answer(&mut state, "Z2UP"), ["Z251"]);
        assert_eq!(answer(&mut state, "Z2DOWN"), ["Z250"]);
        assert_eq!(answer(&mut state, "MV?"), ["MV55", "MVMAX 84"]);
    }

    #[test]
    fn system_power_switches_every_zone() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(
            answer(&mut state, "PWSTANDBY"),
            ["PWSTANDBY", "ZMOFF", "Z2OFF"]
        );
        assert_eq!(answer(&mut state, "PWON"), ["PWON", "ZMON", "Z2ON"]);
    }

    #[test]
    fn zone_power_reports_changed_system_power() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "ZMOFF"), ["PWSTANDBY", "ZMOFF"]);
        assert_eq!(answer(&mut state, "ZMON"), ["PWON", "ZMON"]);
    }

    #[test]
    fn a_set_of_the_held_value_gets_no_echo() {
        let mut state = state(SimulatorProfile::X3800h);
        for query in ["ZM?", "MU?", "SI?", "MS?", "PSLFE ?"] {
            let held = answer(&mut state, query)[0].clone();
            assert_eq!(answer(&mut state, &held), Vec::<String>::new(), "{held}");
        }
    }

    #[test]
    fn main_zone_commands_are_ignored_while_it_is_off() {
        let mut state = state(SimulatorProfile::X3800h);
        state.set_standby(true);
        for command in ["MV50", "MVUP", "MUON", "SIBD", "MSSTEREO"] {
            let reply = answer(&mut state, command);
            assert!(reply.is_empty(), "{command} accepted in standby");
        }
        assert_eq!(answer(&mut state, "PW?"), ["PWSTANDBY"]);
        assert_eq!(answer(&mut state, "MV?"), ["MV55", "MVMAX 84"]);
    }

    #[test]
    fn injected_lines_update_state() {
        let mut state = state(SimulatorProfile::X3800h);
        state.apply_injected("MV40");
        assert_eq!(answer(&mut state, "MV?"), ["MV40", "MVMAX 84"]);
    }

    #[test]
    fn static_queries_answer_only_the_first_run_of_a_family() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(answer(&mut state, "SYSMI ?"), ["SYSMI Multi Ch In"]);
        assert_eq!(answer(&mut state, "SSSMG ?"), ["SSSMG MOV"]);
        assert_eq!(
            answer(&mut state, "OPINFINS ?"),
            ["OPINFINS 22222211111111000000"]
        );
        assert_eq!(
            answer(&mut state, "SSINFSIGRES ?"),
            ["SSINFSIGRES I---", "SSINFSIGRES O1080p50"]
        );
        assert_eq!(
            answer(&mut state, "SSTTR ?").last().map(String::as_str),
            Some("SSTTR END")
        );
        let modes = answer(&mut state, "OPSMLALL ?");
        assert_eq!(modes.last().map(String::as_str), Some("OPSMLALL END"));
        assert!(
            !modes.iter().any(|mode| mode.contains("Multi Ch In")),
            "{modes:?}"
        );
    }

    #[test]
    fn sound_mode_query_answers_the_measured_burst() {
        let mut state = state(SimulatorProfile::X3800h);
        assert_eq!(
            answer(&mut state, "MS?"),
            [
                "MSMULTI CH IN",
                "PSDRC OFF",
                "PSLFE 00",
                "PSBAS 50",
                "PSTRE 50",
                "PSTONE CTRL OFF",
                "SYSDA PCM"
            ]
        );
    }

    /// Lines until the connection stays silent for `SILENCE`.
    async fn lines_until_silent(reader: &mut TelnetReader) -> Vec<String> {
        let mut lines = Vec::new();
        while let Ok(result) = tokio::time::timeout(SILENCE, reader.next_line()).await {
            lines.push(String::from_utf8(result.expect("line")).expect("ascii line"));
        }
        lines
    }

    #[tokio::test(start_paused = true)]
    async fn simulator_drops_fast_commands() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        served(&receiver, 1).await;
        writer.send("MV50").await.expect("send");
        tokio::time::sleep(FAST_GAP).await;
        writer.send("MV51").await.expect("send");
        let echoes = lines_until_silent(&mut reader).await;
        let sent: Vec<String> = receiver
            .sent_lines()
            .into_iter()
            .map(|(_, line)| line)
            .collect();
        assert_eq!(sent, ["MV50", "MV51"]);
        // Absolute on the paused clock, where gaps are exact: an expectation recomputed from the
        // simulator's own arrivals would hold even if it judged nothing.
        assert_eq!(receiver.lost_commands(), 1);
        assert_eq!(echoes, ["MV50"]);
    }

    /// The connection task used to stamp a command only once it had finished writing
    /// an answer, so commands sent 150 ms apart during a long answer looked simultaneous and the
    /// second one was dropped (the core's sends were all at least 120 ms apart).
    #[tokio::test(start_paused = true)]
    async fn commands_are_stamped_on_arrival_while_an_answer_is_written() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_split_reads(true);
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        writer.send("OPSMLALL ?").await.expect("send");
        // The list goes out after `SOUND_MODE_MENU_ANSWER`; split, it takes about a second.
        tokio::time::sleep(SOUND_MODE_MENU_ANSWER + PACED_GAP).await;
        for line in ["PW?", "ZM?"] {
            writer.send(line).await.expect("send");
            tokio::time::sleep(PACED_GAP).await;
        }
        lines_until_silent(&mut reader).await;
        assert_eq!(receiver.sent_lines().len(), 3);
        assert_eq!(receiver.lost_commands(), 0);
    }

    #[tokio::test(start_paused = true)]
    async fn a_direct_dirac_slot_switch_falls_off_and_a_switch_from_off_stays() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        served(&receiver, 1).await;
        writer.send("PSDIRAC 1").await.expect("send");
        assert_eq!(
            lines_until_silent(&mut reader).await,
            ["PSDIRAC 1", "PSDIRAC OFF"]
        );
        paced_send(&mut writer, "PSDIRAC 1").await;
        assert_eq!(lines_until_silent(&mut reader).await, ["PSDIRAC 1"]);
        paced_send(&mut writer, "PSDIRAC ?").await;
        assert_eq!(line(&mut reader).await, "PSDIRAC 1");
    }

    /// On the real clock a busy test machine delays the simulator's reads by
    /// tens of milliseconds, so it cannot tell a 30 ms gap from a 120 ms one. The 100 ms rule
    /// is judged with the paused clock only, where the gaps are exact.
    #[tokio::test]
    async fn real_clock_does_not_judge_the_interval() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        served(&receiver, 1).await;
        writer.send("MV50").await.expect("send");
        tokio::time::sleep(FAST_GAP).await;
        writer.send("MV51").await.expect("send");
        let echoes = lines_until_silent(&mut reader).await;
        assert_eq!(receiver.lost_commands(), 0);
        assert_eq!(echoes, ["MV50", "MV51"]);
    }

    /// Probe 2026-10-24 (X3800H): a query 30 ms after another client's query was answered every
    /// time; the 100 ms rule holds per connection only.
    #[tokio::test(start_paused = true)]
    async fn another_clients_command_does_not_drop_the_next_one() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut first) = connect(receiver.telnet_address()).await;
        let (_second_reader, mut second) = connect(receiver.telnet_address()).await;
        served(&receiver, 2).await;
        first.send("MV50").await.expect("send");
        tokio::time::sleep(FAST_GAP).await;
        second.send("MV51").await.expect("send");
        let echoes = lines_until_silent(&mut reader).await;
        assert_eq!(receiver.lost_commands(), 0);
        assert_eq!(echoes, ["MV50", "MV51"]);
    }

    #[tokio::test(start_paused = true)]
    async fn dropped_commands_restart_the_interval() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut reader, mut writer) = connect(receiver.telnet_address()).await;
        served(&receiver, 1).await;
        writer.send("MV50").await.expect("send");
        for volume in ["MV51", "MV52", "MV53"] {
            tokio::time::sleep(TELNET_COMMAND_INTERVAL * 6 / 10).await;
            writer.send(volume).await.expect("send");
        }
        let echoes = lines_until_silent(&mut reader).await;
        assert_eq!(receiver.sent_lines().len(), 4);
        // Each drop restarts the interval, so every later command is still too soon.
        assert_eq!(receiver.lost_commands(), 3);
        assert_eq!(echoes, ["MV50"]);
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
        assert_eq!(line(&mut second_reader).await, "MUON");
    }

    #[tokio::test]
    async fn query_answers_reach_every_client() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let (mut first_reader, mut first_writer) = connect(receiver.telnet_address()).await;
        let (mut second_reader, mut second_writer) = connect(receiver.telnet_address()).await;
        receiver.wait_for_telnet_clients(2).await;
        first_writer.send("PW?").await.expect("send");
        paced_send(&mut second_writer, "PW?").await;
        assert_eq!(
            lines_until_silent(&mut second_reader).await,
            ["PWON", "PWON"]
        );
        assert_eq!(
            lines_until_silent(&mut first_reader).await,
            ["PWON", "PWON"]
        );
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
