//! The receiver actor against the simulator, on tokio's paused clock: timers jump ahead
//! whenever the runtime would otherwise wait, so second-long deadlines cost no wall time.

use std::time::Duration;

use denon_core::{
    Confirmation, ConnectionState, DeviceConfiguration, EVENT_CHANNEL_CAPACITY, Error, Event,
    HdmiOffered, HdmiRead, OverviewArea, Receiver, ReceiverHandle, SOURCE_SETUP_LISTS,
    SimulatedReceiver, SimulatorProfile, Snapshot, Startup,
};
use denon_protocol::{
    AutoStandby, Availability, BluetoothOutput, Changed, Channel, ChannelLevel, ColourSpace,
    Command, Connector, ConnectorKind, CrossoverGroup, CrossoverSetting, DeviceDetail,
    DeviceDetailKind, DeviceServices, DimmerLevel, DistanceUnit, DynamicCompression,
    DynamicVolumeLevel, EcoMode, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, HdcpSetting,
    HdmiAudioOutput, HdmiList, HdmiOutput, HdmiState, InputDefaults, Intensity, KnownAutoStandby,
    KnownChannel, KnownDimmerLevel, KnownDynamicVolumeLevel, KnownEcoMode, KnownMultEqMode,
    KnownSoundMode, KnownSoundModeCategory, KnownSource, MenuKey, MultEqMode, QueryTarget,
    ReceiverState, SetupQuery, SetupValueKind, SoundDetail, SoundDetailKind, SoundMode,
    SoundModeCategory, SoundModeMenu, Source, SourceInputMode, SpeakerCurves, SpeakerPreset,
    SpeakerSetupKind, TriggerEntry, Volume, VolumeDisplay, Zone, Zone2AutoStandby, Zone2Channel,
    Zone2Channels, Zone2HdmiAudio, Zone2Setting, Zone2SettingKind, Zone2Settings,
};
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use tokio::task::JoinHandle;
use tokio::time::Instant;

/// The last query of the first round on a model with Dirac.
const LAST_QUERY_OF_THE_ROUND: &str = "SSPRS ?";
/// The last query sent after going online.
const LAST_ONLINE_READ: &str = "MNZST?";
/// Sent every 10 s, so it can fall between the lines a test counts.
const RESOLUTION_POLL_QUERY: &str = "SSINFSIGRES ?";
/// Longer than an answer waits before something is asked again because of it.
const QUIET: Duration = Duration::from_secs(3);
/// Simulated time; generous because synchronisation alone takes a few seconds of it.
const EVENT_DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(10);
/// Black-box mirror of the simulator's drop threshold; the tests check the wire, not the queue.
const SIMULATOR_INTERVAL: Duration = Duration::from_millis(100);
/// Black-box mirror of `COMMAND_CONFIRM_DEADLINE`, which is crate-private.
const CONFIRM_DEADLINE: Duration = Duration::from_secs(1);
/// Past the reads after going online and the source settle time.
const PICTURE_SETTLE: Duration = Duration::from_secs(5);
/// Real time for the smoke test that runs without the paused clock.
const REAL_CLOCK_DEADLINE: Duration = Duration::from_secs(30);
const LIVENESS_TOTAL: Duration = Duration::from_secs(33);
const LATENCY_GOAL: Duration = Duration::from_millis(150);
/// Black-box mirror of `POWER_ON_SETTLE`: the pause Denon's control protocol asks for after `PWON`.
const POWER_ON_PAUSE: Duration = Duration::from_secs(1);

fn volume(digits: &str) -> Volume {
    Volume::from_telnet(digits).expect("valid volume digits")
}

fn spawn(receiver: &SimulatedReceiver) -> (ReceiverHandle, broadcast::Receiver<Event>) {
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    let events = handle.subscribe();
    (handle, events)
}

/// Like `start_online`, but in the one-shot mode of the command-line tool.
fn spawn_quick(receiver: &SimulatedReceiver) -> (ReceiverHandle, broadcast::Receiver<Event>) {
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle =
        Receiver::spawn_with_ports_and_startup(device, receiver.device_ports(), Startup::Commands);
    let events = handle.subscribe();
    (handle, events)
}

async fn next_event(events: &mut broadcast::Receiver<Event>) -> Event {
    loop {
        let received = tokio::time::timeout(EVENT_DEADLINE, events.recv())
            .await
            .expect("event before the deadline");
        match received {
            Ok(event) => return event,
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => panic!("event channel closed"),
        }
    }
}

async fn wait_for(
    events: &mut broadcast::Receiver<Event>,
    wanted: impl Fn(&Event) -> bool,
) -> Event {
    loop {
        let event = next_event(events).await;
        if wanted(&event) {
            return event;
        }
    }
}

async fn wait_for_connection(events: &mut broadcast::Receiver<Event>, wanted: ConnectionState) {
    wait_for(events, |event| *event == Event::Connection(wanted)).await;
}

async fn wait_until_waiting(events: &mut broadcast::Receiver<Event>) {
    wait_for(events, |event| {
        matches!(event, Event::Connection(ConnectionState::Waiting { .. }))
    })
    .await;
}

async fn start_online(
    profile: SimulatorProfile,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(profile).await;
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    (receiver, handle, events)
}

/// `start_online` with a receiver that leaves `queries` without an answer.
async fn start_online_without(
    profile: SimulatorProfile,
    queries: &[&str],
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(profile).await;
    receiver.set_unanswered(queries);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    (receiver, handle, events)
}

/// Online and past the Telnet reads that follow going online: the first HDMI read round, whose
/// later queries depend on its answers, the detail queries, the last of which is
/// `LAST_ONLINE_READ`, and what their answers ask for again. A test can then count the lines its
/// own command sends.
async fn start_online_settled(
    profile: SimulatorProfile,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let (receiver, handle, events) = start_online(profile).await;
    let settled = async {
        while !receiver
            .sent_lines()
            .iter()
            .any(|(_, line)| line == LAST_ONLINE_READ)
        {
            tokio::time::sleep(SIMULATOR_INTERVAL).await;
        }
    };
    tokio::time::timeout(EVENT_DEADLINE, settled)
        .await
        .expect("last online read sent");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.hdmi_read.offered != HdmiOffered::Unknown
    })
    .await;
    wait_until_quiet(&receiver).await;
    (receiver, handle, events)
}

/// Until the receiver was asked nothing but the resolution for `QUIET`.
async fn wait_until_quiet(receiver: &SimulatedReceiver) {
    let deadline = Instant::now() + EVENT_DEADLINE;
    loop {
        let last_sent = receiver
            .sent_lines()
            .into_iter()
            .filter(|(_, line)| line != RESOLUTION_POLL_QUERY)
            .map(|(sent_at, _)| sent_at)
            .next_back();
        if last_sent.is_none_or(|sent_at| sent_at.elapsed() >= QUIET) {
            return;
        }
        assert!(Instant::now() < deadline, "the reads never ended");
        tokio::time::sleep(SIMULATOR_INTERVAL).await;
    }
}

/// Whether the filters are at risk is asked once per connection, and only where there is Dirac.
#[tokio::test(start_paused = true)]
async fn the_synchronisation_asks_whether_the_dirac_layout_changed() {
    for (profile, asked) in [(SimulatorProfile::X3800h, 1), (SimulatorProfile::X3600h, 0)] {
        let (receiver, _handle, _events) = start_online(profile).await;
        let sent = receiver.sent_lines();
        let asking = sent.iter().filter(|(_, line)| line == "SSPRS ?").count();
        assert_eq!(asking, asked);
    }
}

fn spawn_send(
    handle: &ReceiverHandle,
    command: Command,
) -> JoinHandle<Result<Confirmation, Error>> {
    let handle = handle.clone();
    tokio::spawn(async move { handle.send(command).await })
}

/// Polls the snapshot, so a test can wait for the actor without consuming events.
/// The sound mode alone already adds Center Spread to the availability map, so only another
/// entry shows that the AppCommand0300 read came back.
fn availability_was_read(state: &ReceiverState) -> bool {
    state
        .audio
        .sound_detail_availability
        .keys()
        .any(|kind| *kind != SoundDetailKind::CenterSpread)
}

async fn wait_for_snapshot(
    handle: &ReceiverHandle,
    wanted: impl Fn(&denon_core::Snapshot) -> bool,
) {
    let deadline = Instant::now() + EVENT_DEADLINE;
    while !wanted(&handle.snapshot()) {
        assert!(Instant::now() < deadline, "snapshot never matched");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test(start_paused = true)]
async fn synchronises_then_online() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn(&receiver);
    let mut connection_events = Vec::new();
    loop {
        if let Event::Connection(state) = next_event(&mut events).await {
            connection_events.push(state);
            if state == ConnectionState::Online {
                break;
            }
        }
    }
    assert_eq!(
        connection_events,
        [
            ConnectionState::Connecting,
            ConnectionState::Synchronising,
            ConnectionState::Online
        ]
    );
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.connection, ConnectionState::Online);
    assert_eq!(snapshot.state.main.volume, Some(volume("55")));
    assert_eq!(
        snapshot.state.main.source.as_ref().map(Source::to_string),
        Some("TV".to_owned())
    );
    assert_eq!(
        snapshot
            .state
            .audio
            .sound_mode
            .as_ref()
            .map(ToString::to_string),
        Some("MULTI CH IN".to_owned())
    );
    assert_eq!(snapshot.state.maximum_volume, Some(volume("84")));
    assert_eq!(
        snapshot.state.main.volume_display,
        Some(VolumeDisplay::Absolute)
    );
    let capabilities = snapshot
        .capabilities
        .expect("capabilities from device info");
    assert_eq!(capabilities.zones, 2);
    assert!(capabilities.has_dirac);
    let identity = snapshot.state.identity.expect("identity from device info");
    assert_eq!(identity.model, "AVC-X3800H");
    assert!(identity.mac.is_some());
    assert!(identity.firmware.contains_key("AVR"), "{identity:?}");
}

#[tokio::test(start_paused = true)]
async fn synchronisation_reads_audyssey_cinema_eq_and_loudness() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let audio = handle.snapshot().state.audio;
    assert_eq!(audio.dynamic_eq, Some(false));
    assert_eq!(
        audio.dynamic_volume,
        Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Off))
    );
    assert_eq!(audio.mult_eq, Some(MultEqMode::Known(KnownMultEqMode::Off)));
    assert_eq!(audio.reference_level, Some(0));
    assert_eq!(
        audio.sound_details.get(&SoundDetailKind::CinemaEq),
        Some(&SoundDetail::CinemaEq(false))
    );
    assert_eq!(
        audio
            .sound_details
            .get(&SoundDetailKind::LoudnessManagement),
        Some(&SoundDetail::LoudnessManagement(true))
    );
}

#[tokio::test(start_paused = true)]
async fn synchronisation_reads_device_settings_lfe_and_zone2_quick_select() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let state = handle.snapshot().state;
    assert_eq!(state.audio.lfe, Some(0));
    assert_eq!(
        state
            .audio
            .sound_details
            .get(&SoundDetailKind::DynamicCompression),
        Some(&SoundDetail::DynamicCompression(DynamicCompression::Off))
    );
    assert_eq!(state.device.eco, Some(EcoMode::Known(KnownEcoMode::Auto)));
    assert_eq!(
        state.device.dimmer,
        Some(DimmerLevel::Known(KnownDimmerLevel::Dark))
    );
    assert_eq!(
        state.device.auto_standby,
        Some(AutoStandby::Known(KnownAutoStandby::Off))
    );
    assert_eq!(state.zone2.quick_select, Some(0));
}

#[tokio::test(start_paused = true)]
async fn sound_detail_set_is_confirmed() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let set = handle
        .send(Command::SetSoundDetail(SoundDetail::BassSync(1)))
        .await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(
        handle
            .snapshot()
            .state
            .audio
            .sound_details
            .get(&SoundDetailKind::BassSync),
        Some(&SoundDetail::BassSync(1))
    );
}

/// Probe 2026-10-25: `SPPR 2` is echoed after up to 1.94 s, beyond the normal second.
#[tokio::test(start_paused = true)]
async fn speaker_preset_set_is_confirmed_after_its_late_echo() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let set = handle
        .send(Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(
            SpeakerPreset::Two,
        )))
        .await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(
        handle
            .snapshot()
            .state
            .device
            .details
            .get(&DeviceDetailKind::SpeakerPreset),
        Some(&DeviceDetail::SpeakerPreset(SpeakerPreset::Two))
    );
}

#[tokio::test(start_paused = true)]
async fn zone2_setting_set_with_zone2_off() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    assert_eq!(handle.snapshot().state.zone2.power, Some(false));
    let set = handle
        .send(Command::SetZone2Setting(Zone2Setting::Channels(
            Zone2Channels::Mono,
        )))
        .await;
    assert!(set.is_ok(), "{set:?}");
    let snapshot = handle.snapshot();
    assert_eq!(
        snapshot.state.zone2_settings.channels,
        Some(Zone2Channels::Mono)
    );
    assert_eq!(snapshot.state.zone2.power, Some(false));
}

#[tokio::test(start_paused = true)]
async fn zone2_commands_are_confirmed_after_their_slow_echo() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let power_on = handle
        .send(Command::ZonePower {
            zone: Zone::Zone2,
            on: true,
        })
        .await;
    assert!(power_on.is_ok(), "{power_on:?}");
    let source = handle
        .send(Command::SelectSource {
            zone: Zone::Zone2,
            source: Source::Known(KnownSource::Tuner),
        })
        .await;
    assert!(source.is_ok(), "{source:?}");
    let quick = handle
        .send(Command::QuickSelectRecall {
            zone: Zone::Zone2,
            slot: 1,
        })
        .await;
    assert!(quick.is_ok(), "{quick:?}");
    assert_eq!(handle.snapshot().state.zone2.quick_select, Some(1));
}

/// The device test of 2026-11-15 reported `SIMPLAY` as not confirmed although the receiver
/// echoed it 1.07 s after the command; the main zone source had the one-second deadline.
#[tokio::test(start_paused = true)]
async fn a_main_zone_source_is_confirmed_after_its_slow_echo() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let source = Source::Known(KnownSource::MediaPlayer);
    let confirmation = handle
        .send(Command::SelectSource {
            zone: Zone::Main,
            source: source.clone(),
        })
        .await;
    assert!(confirmation.is_ok(), "{confirmation:?}");
    assert_eq!(handle.snapshot().state.main.source, Some(source));
}

/// The probe of 2026-11-15 measured the main zone quick select echo at 1.97 s, above the
/// one-second deadline it had.
#[tokio::test(start_paused = true)]
async fn a_main_zone_quick_select_is_confirmed_after_its_slow_echo() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let confirmation = handle
        .send(Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: 3,
        })
        .await;
    assert!(confirmation.is_ok(), "{confirmation:?}");
    assert_eq!(handle.snapshot().state.main.quick_select, Some(3));
}

#[tokio::test(start_paused = true)]
async fn sound_mode_is_confirmed_after_its_slow_echo() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let mode = SoundMode::Known(KnownSoundMode::MultiChannelStereo);
    let confirmation = handle.send(Command::SelectSoundMode(mode.clone())).await;
    assert!(confirmation.is_ok(), "{confirmation:?}");
    assert_eq!(handle.snapshot().state.audio.sound_mode, Some(mode));
}

fn sound_mode_menu(handle: &ReceiverHandle) -> SoundModeMenu {
    handle
        .snapshot()
        .state
        .audio
        .sound_mode_menu
        .expect("sound mode menu")
}

/// Category token and name of the active menu entry.
fn active_menu_entry(handle: &ReceiverHandle) -> (String, String) {
    let menu = sound_mode_menu(handle);
    let active = menu
        .entries
        .iter()
        .find(|entry| entry.active)
        .expect("active entry");
    (active.category.to_string(), active.name.clone())
}

/// Online once the menu arrived, which the receiver lists only after ~1.6 s.
async fn start_with_menu(
    profile: SimulatorProfile,
) -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let (receiver, handle, events) = start_online(profile).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot
            .state
            .audio
            .sound_mode_menu
            .as_ref()
            .is_some_and(|menu| !menu.entries.is_empty())
    })
    .await;
    (receiver, handle, events)
}

/// The menu answer takes ~1.6 s and older models never answer: going online must not wait.
#[tokio::test(start_paused = true)]
async fn going_online_does_not_wait_for_the_sound_mode_menu() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let entries_at_online = handle
        .snapshot()
        .state
        .audio
        .sound_mode_menu
        .map_or(0, |menu| menu.entries.len());
    assert_eq!(entries_at_online, 0);
}

#[tokio::test(start_paused = true)]
async fn sound_mode_menu_is_read_after_going_online() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let menu = sound_mode_menu(&handle);
    assert_eq!(menu.entries.len(), 28);
    assert_eq!(
        menu.category,
        Some(SoundModeCategory::Known(KnownSoundModeCategory::Movie))
    );
    assert_eq!(
        active_menu_entry(&handle),
        ("MOV".to_owned(), "Multi Ch In".to_owned())
    );
}

#[tokio::test(start_paused = true)]
async fn selects_direct_menu_entry() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Mono Movie")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("MOV".to_owned(), "Mono Movie".to_owned())
    );
    assert_eq!(
        handle.snapshot().state.audio.sound_mode,
        Some(SoundMode::Known(KnownSoundMode::MonoMovie))
    );
}

fn sent_count(receiver: &SimulatedReceiver, wanted: &str) -> usize {
    receiver
        .sent_lines()
        .iter()
        .filter(|(_, line)| line == wanted)
        .count()
}

/// The Movie page without the Neural:X upmixer, which the Telnet menu still lists.
const MOVIE_PAGE_WITHOUT_NEURAL_X: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<SoundModeSettings><Genre>1</Genre><SoundMode><List><Item index="1" selected="2">Stereo</Item><Item index="2" selected="1">Multi Ch In</Item><Item index="3" selected="2">Multi In + DSurr</Item></List></SoundMode></SoundModeSettings>"#;

/// Probe 2026-10-27: Web Control sets an upmixer entry with one request.
#[tokio::test(start_paused = true)]
async fn upmixer_entry_is_selected_with_one_web_request() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + DSurr")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("MOV".to_owned(), "Multi In + DSurr".to_owned())
    );
    assert_eq!(receiver.web_sound_mode_sets(), 1);
    for stepping in ["MSRIGHT", "MSLEFT", "MSMOVIE"] {
        assert_eq!(sent_count(&receiver, stepping), 0, "{stepping}");
    }
}

#[tokio::test(start_paused = true)]
async fn entry_of_another_category_is_selected_over_web_control() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Music, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("MUS".to_owned(), "Multi In + Neural:X".to_owned())
    );
    assert_eq!(receiver.web_sound_mode_sets(), 2);
}

#[tokio::test(start_paused = true)]
async fn selection_without_web_control_steps_as_before() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(sent_count(&receiver, "MSRIGHT"), 2);
}

/// A set the receiver answers but does not act on must not hang the selection.
#[tokio::test(start_paused = true)]
async fn web_set_without_menu_change_falls_back_to_stepping() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    receiver.set_web_sound_mode_ignored(true);
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(sent_count(&receiver, "MSRIGHT"), 2);
    assert_eq!(
        active_menu_entry(&handle),
        ("MOV".to_owned(), "Multi In + Neural:X".to_owned())
    );
}

#[tokio::test(start_paused = true)]
async fn name_missing_from_the_web_list_falls_back_to_stepping() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    receiver.replace_ajax_page("control", "9", MOVIE_PAGE_WITHOUT_NEURAL_X.to_owned());
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(receiver.web_sound_mode_sets(), 0);
    assert_eq!(sent_count(&receiver, "MSRIGHT"), 2);
}

#[tokio::test(start_paused = true)]
async fn selects_stepped_entry() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    // The stepping path: without Web Control.
    receiver.set_http_available(false);
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("MOV".to_owned(), "Multi In + Neural:X".to_owned())
    );
    let steps = receiver
        .sent_lines()
        .iter()
        .filter(|(_, line)| line == "MSRIGHT")
        .count();
    assert_eq!(steps, 2);
}

#[tokio::test(start_paused = true)]
async fn selects_same_name_in_other_category() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Music, "Stereo")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("MUS".to_owned(), "Stereo".to_owned())
    );
}

/// Video Game was used last in Game, but the Game selector lands on the category's default
/// (Multi In + DSurr with this signal); the selection steps on from wherever it landed.
#[tokio::test(start_paused = true)]
async fn stepped_entry_is_reached_from_where_the_category_selector_lands() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    for (category, name) in [
        (KnownSoundModeCategory::Game, "Video Game"),
        (KnownSoundModeCategory::Movie, "Multi Ch In"),
    ] {
        let setup = handle.select_sound_mode_entry(category, name).await;
        assert!(setup.is_ok(), "{name}: {setup:?}");
    }
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Game, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("GAM".to_owned(), "Multi In + Neural:X".to_owned())
    );
}

/// `MSMULTI CH IN` recalls the multi-channel variant used last (app check 2026-10-24: in Game it
/// landed on Multi In + Virtual:X), so it cannot serve as the anchor before Multi In + DSurr.
#[tokio::test(start_paused = true)]
async fn stepped_entry_after_another_multi_input_variant_is_reached() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    for (category, name) in [
        (KnownSoundModeCategory::Music, "Multi In + Virtual:X"),
        (KnownSoundModeCategory::Game, "Video Game"),
    ] {
        let setup = handle.select_sound_mode_entry(category, name).await;
        assert!(setup.is_ok(), "{name}: {setup:?}");
    }
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Game, "Multi In + DSurr")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        active_menu_entry(&handle),
        ("GAM".to_owned(), "Multi In + DSurr".to_owned())
    );
}

/// The receiver re-sends the whole menu after every change; a query of its own would race with
/// that list and could let the selection decide on the menu from before the latest command.
#[tokio::test(start_paused = true)]
async fn selection_waits_for_the_receivers_own_list_instead_of_querying() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let menu_queries = |receiver: &SimulatedReceiver| {
        receiver
            .sent_lines()
            .iter()
            .filter(|(_, line)| line == "OPSMLALL ?")
            .count()
    };
    let before = menu_queries(&receiver);
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + Neural:X")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(menu_queries(&receiver), before);
}

#[tokio::test(start_paused = true)]
async fn selecting_the_active_entry_sends_nothing() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let before = receiver.sent_lines().len();
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi Ch In")
        .await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(receiver.sent_lines().len(), before);
}

/// The mode was changed at the remote: its line comes first, the list some 1.5 s later.
#[tokio::test(start_paused = true)]
async fn a_list_from_before_a_change_confirms_no_entry() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    receiver.inject_line("MSSTEREO");
    let stereo = SoundMode::Known(KnownSoundMode::Stereo);
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_mode == Some(stereo.clone())
    })
    .await;
    assert_eq!(active_menu_entry(&handle).1, "Multi Ch In", "still");
    let select = handle.select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi Ch In");
    let list = async {
        tokio::time::sleep(Duration::from_millis(1_500)).await;
        receiver.replace_sound_mode_menu("OPSMLALL MOV011Stereo\nOPSMLALL MOV020Multi Ch In");
    };
    let (result, ()) = tokio::join!(select, list);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(
        handle.snapshot().state.audio.sound_mode,
        Some(SoundMode::Known(KnownSoundMode::MultiChIn))
    );
}

#[tokio::test(start_paused = true)]
async fn selection_fails_on_unconfirmed_step() {
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    // The stepping path: without Web Control.
    receiver.set_http_available(false);
    receiver.set_answering(false);
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + DSurr")
        .await;
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn selecting_an_entry_outside_the_menu_fails() {
    let (_receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    let result = handle
        .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Dolby Surround")
        .await;
    assert!(
        matches!(result, Err(Error::SoundModeEntryNotReached(_))),
        "{result:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn lfe_dimmer_auto_standby_and_channel_steps_are_confirmed() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    // It takes no channel level while a filter is on.
    handle
        .send(Command::DiracSlot(None))
        .await
        .expect("Dirac off");
    for command in [
        Command::Lfe(-3),
        Command::Dimmer(KnownDimmerLevel::Bright),
        Command::AutoStandby(KnownAutoStandby::Minutes30),
        Command::StepChannelLevel {
            channel: KnownChannel::FrontLeft,
            up: true,
        },
    ] {
        let result = handle.send(command.clone()).await;
        assert!(result.is_ok(), "{command:?}: {result:?}");
    }
    let state = handle.snapshot().state;
    assert_eq!(state.audio.lfe, Some(-3));
    assert_eq!(
        state.device.dimmer,
        Some(DimmerLevel::Known(KnownDimmerLevel::Bright))
    );
    let front_left = Channel::Known(KnownChannel::FrontLeft);
    assert_eq!(
        state.audio.channel_volumes.get(&front_left),
        Some(&ChannelLevel::from_decibels(0.5).unwrap())
    );
}

#[tokio::test(start_paused = true)]
async fn commands_are_paced() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let before = receiver.sent_lines().len();
    let sends: Vec<_> = (0..10)
        .map(|index| {
            let command = Command::Mute {
                zone: Zone::Main,
                muted: index % 2 == 0,
            };
            spawn_send(&handle, command)
        })
        .collect();
    for send in sends {
        let result = send.await.expect("send task");
        assert!(result.is_ok(), "{result:?}");
    }
    let sent: Vec<(Instant, String)> = receiver.sent_lines().split_off(before);
    let lines: Vec<&str> = sent.iter().map(|(_, line)| line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "MUON", "MUOFF", "MUON", "MUOFF", "MUON", "MUOFF", "MUON", "MUOFF", "MUON", "MUOFF"
        ]
    );
    for pair in sent.windows(2) {
        let gap = pair[1].0.duration_since(pair[0].0);
        assert!(gap >= SIMULATOR_INTERVAL, "gap {gap:?} between {pair:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn volume_drag_coalesces() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let before = receiver.sent_lines().len();
    let digits: Vec<String> = (0..50_u32)
        .map(|step| {
            let whole = 30 + step / 2;
            if step % 2 == 0 {
                whole.to_string()
            } else {
                format!("{whole}5")
            }
        })
        .collect();
    let sends: Vec<_> = digits
        .iter()
        .map(|digits| {
            let command = Command::SetVolume {
                zone: Zone::Main,
                volume: volume(digits),
            };
            spawn_send(&handle, command)
        })
        .collect();
    for send in sends {
        let result = send.await.expect("send task");
        assert!(result.is_ok(), "{result:?}");
    }
    let sent: Vec<String> = receiver
        .sent_lines()
        .split_off(before)
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    assert!(sent.len() < 10, "{sent:?}");
    assert_eq!(sent.last().map(String::as_str), Some("MV545"));
    assert_eq!(handle.snapshot().state.main.volume, Some(volume("545")));
}

#[tokio::test(start_paused = true)]
async fn next_command_waits_a_second_after_system_power_on() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_standby(true);
    let standby = Event::Changed(Changed::SystemPower { on: false });
    wait_for(&mut events, |event| *event == standby).await;
    let before = receiver.sent_lines().len();
    let power_on = spawn_send(&handle, Command::SystemPower { on: true });
    wait_for_sent(&receiver, "PWON").await;
    let mute = spawn_send(
        &handle,
        Command::Mute {
            zone: Zone::Main,
            muted: true,
        },
    );
    let power_on = power_on.await.expect("send task");
    assert!(power_on.is_ok(), "{power_on:?}");
    let mute = mute.await.expect("send task");
    assert!(mute.is_ok(), "{mute:?}");
    let sent = receiver.sent_lines().split_off(before);
    let power_on_at = sent.iter().position(|(_, line)| line == "PWON").unwrap();
    let (sent_at, _) = &sent[power_on_at];
    let (next_at, next_line) = &sent[power_on_at + 1];
    let gap = next_at.duration_since(*sent_at);
    assert!(gap >= POWER_ON_PAUSE, "{next_line} {gap:?} after PWON");
}

#[tokio::test(start_paused = true)]
async fn foreign_change_reaches_subscribers() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.inject_line("MV40");
    let expected = Event::Changed(Changed::ZoneVolume {
        zone: Zone::Main,
        volume: volume("40"),
    });
    wait_for(&mut events, |event| *event == expected).await;
}

#[tokio::test(start_paused = true)]
async fn volume_in_standby_is_unconfirmed() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_standby(true);
    let standby = Event::Changed(Changed::ZonePower {
        zone: Zone::Main,
        on: false,
    });
    wait_for(&mut events, |event| *event == standby).await;
    let started = Instant::now();
    let result = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume: volume("40"),
        })
        .await;
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
    let elapsed = started.elapsed();
    assert!(elapsed >= CONFIRM_DEADLINE, "{elapsed:?}");
    assert!(elapsed < CONFIRM_DEADLINE * 2, "{elapsed:?}");
}

#[tokio::test(start_paused = true)]
async fn lagging_subscriber_can_resync_from_snapshot() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let mut slow = handle.subscribe();
    let lines = EVENT_CHANNEL_CAPACITY + 44;
    for index in 0..lines {
        let line = if index % 2 == 0 { "MV40" } else { "MV41" };
        receiver.inject_line(line);
    }
    receiver.inject_line("MV42");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.main.volume == Some(volume("42"))
    })
    .await;
    assert!(matches!(slow.recv().await, Err(RecvError::Lagged(_))));
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.connection, ConnectionState::Online);
    assert_eq!(snapshot.state.main.volume, Some(volume("42")));
    assert!(snapshot.state.audio.sound_mode.is_some());
}

#[tokio::test(start_paused = true)]
async fn disconnect_during_sync_retries() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Synchronising).await;
    receiver.wait_for_telnet_clients(1).await;
    receiver.drop_connections();
    loop {
        let event = next_event(&mut events).await;
        assert_ne!(event, Event::Connection(ConnectionState::Online));
        if matches!(event, Event::Connection(ConnectionState::Waiting { .. })) {
            break;
        }
    }
    assert!(matches!(
        handle.snapshot().connection,
        ConnectionState::Waiting { .. }
    ));
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.state.system_power, Some(true));
    assert_eq!(snapshot.state.main.volume, Some(volume("55")));
    assert!(snapshot.state.main.source.is_some());
    assert!(snapshot.state.audio.sound_mode.is_some());
    assert!(snapshot.state.zone2.power.is_some());
}

#[tokio::test(start_paused = true)]
async fn dead_link_detected_by_liveness() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_answering(false);
    let silent_since = Instant::now();
    wait_until_waiting(&mut events).await;
    let elapsed = silent_since.elapsed();
    assert!(elapsed >= LIVENESS_TOTAL, "{elapsed:?}");
    assert!(
        elapsed < LIVENESS_TOTAL + SIMULATOR_INTERVAL * 5,
        "{elapsed:?}"
    );
    let probes = receiver
        .sent_lines()
        .into_iter()
        .filter(|(sent, line)| *sent >= silent_since && line == "PW?")
        .count();
    assert_eq!(probes, 1);
}

#[tokio::test(start_paused = true)]
async fn standby_stays_online() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_standby(true);
    let standby = Event::Changed(Changed::ZonePower {
        zone: Zone::Main,
        on: false,
    });
    wait_for(&mut events, |event| *event == standby).await;
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.connection, ConnectionState::Online);
    assert_eq!(snapshot.state.main.power, Some(false));
}

#[tokio::test(start_paused = true)]
async fn unsupported_command_never_sent() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    let before = receiver.sent_lines().len();
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(receiver.sent_lines().len(), before);
}

#[tokio::test(start_paused = true)]
async fn device_info_unavailable_keeps_online_and_refuses_gated_commands() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let zone2_on = Command::ZonePower {
        zone: Zone::Zone2,
        on: true,
    };
    let before = receiver.sent_lines().len();
    let refused = handle.send(zone2_on.clone()).await;
    assert_eq!(
        refused,
        Err(Error::Unsupported("capabilities not yet known".to_owned()))
    );
    assert_eq!(receiver.sent_lines().len(), before);

    receiver.set_http_available(true);
    let deadline = Instant::now() + EVENT_DEADLINE;
    let confirmed = loop {
        tokio::time::sleep(CONFIRM_DEADLINE).await;
        match handle.send(zone2_on.clone()).await {
            Err(Error::Unsupported(_)) => assert!(Instant::now() < deadline, "never recovered"),
            other => break other,
        }
    };
    assert!(confirmed.is_ok(), "{confirmed:?}");
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.connection, ConnectionState::Online);
    assert_eq!(snapshot.state.zone2.power, Some(true));
    assert!(snapshot.state.identity.is_some());
}

#[tokio::test(start_paused = true)]
async fn latency_goal() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    let injected = Instant::now();
    receiver.inject_line("MV41");
    let expected = Event::Changed(Changed::ZoneVolume {
        zone: Zone::Main,
        volume: volume("41"),
    });
    wait_for(&mut events, |event| *event == expected).await;
    let latency = injected.elapsed();
    assert!(latency <= LATENCY_GOAL, "{latency:?}");
}

#[tokio::test(start_paused = true)]
async fn command_for_current_value_is_confirmed_without_sending() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let before = receiver.sent_lines().len();
    let result = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume: volume("55"),
        })
        .await;
    let confirmation = result.expect("already current counts as confirmed");
    assert!(!confirmation.sent);
    assert_eq!(receiver.sent_lines().len(), before);
}

#[tokio::test(start_paused = true)]
async fn overlong_line_reconnects() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.inject_line(&"A".repeat(2048));
    wait_until_waiting(&mut events).await;
    wait_for_connection(&mut events, ConnectionState::Online).await;
}

#[tokio::test(start_paused = true)]
async fn commands_fail_fast_while_not_online() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, _events) = spawn(&receiver);
    let result = handle
        .send(Command::Mute {
            zone: Zone::Main,
            muted: true,
        })
        .await;
    assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn shutdown_disconnects_and_refuses_commands() {
    let (_receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    handle.clone().shutdown().await;
    wait_for_connection(&mut events, ConnectionState::Disconnected).await;
    let result = handle
        .send(Command::Mute {
            zone: Zone::Main,
            muted: true,
        })
        .await;
    assert_eq!(result, Err(Error::Shutdown));
}

/// Hedge for the paused clock: the same flow on real time and real loopback sockets.
#[tokio::test]
async fn synchronises_then_online_on_the_real_clock() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn(&receiver);
    tokio::time::timeout(
        REAL_CLOCK_DEADLINE,
        wait_for_connection(&mut events, ConnectionState::Online),
    )
    .await
    .expect("online on the real clock");
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.state.main.volume, Some(volume("55")));
    assert!(snapshot.state.identity.is_some());
}

async fn reconnect(receiver: &SimulatedReceiver, events: &mut broadcast::Receiver<Event>) {
    receiver.drop_connections();
    wait_until_waiting(events).await;
    wait_for_connection(events, ConnectionState::Online).await;
}

async fn wait_for_sent(receiver: &SimulatedReceiver, line: &str) {
    let deadline = Instant::now() + EVENT_DEADLINE;
    while !receiver.sent_lines().iter().any(|(_, sent)| sent == line) {
        assert!(Instant::now() < deadline, "{line} never sent");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test(start_paused = true)]
async fn values_from_the_previous_connection_are_cleared_on_reconnect() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.inject_line("CVFL 52");
    wait_for_snapshot(&handle, |snapshot| {
        !snapshot.state.audio.channel_volumes.is_empty()
    })
    .await;
    reconnect(&receiver, &mut events).await;
    let snapshot = handle.snapshot();
    assert!(
        snapshot.state.audio.channel_volumes.is_empty(),
        "{:?}",
        snapshot.state.audio.channel_volumes
    );
    assert_eq!(snapshot.state.main.volume, Some(volume("55")));
}

#[tokio::test(start_paused = true)]
async fn reconnect_publishes_state_reset_before_new_changes() {
    let (receiver, _handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.drop_connections();
    wait_until_waiting(&mut events).await;
    let mut after_reconnect = Vec::new();
    loop {
        let event = next_event(&mut events).await;
        if event == Event::Connection(ConnectionState::Online) {
            break;
        }
        if !matches!(event, Event::Connection(_)) {
            after_reconnect.push(event);
        }
    }
    assert_eq!(after_reconnect.first(), Some(&Event::StateReset));
    assert!(
        after_reconnect[1..]
            .iter()
            .any(|event| matches!(event, Event::Changed(_))),
        "{after_reconnect:?}"
    );
    assert_eq!(
        after_reconnect
            .iter()
            .filter(|event| **event == Event::StateReset)
            .count(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn reconnect_without_device_info_refuses_gated_commands() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    reconnect(&receiver, &mut events).await;
    let result = handle
        .send(Command::ZonePower {
            zone: Zone::Zone2,
            on: true,
        })
        .await;
    assert_eq!(
        result,
        Err(Error::Unsupported("capabilities not yet known".to_owned()))
    );
    assert!(handle.snapshot().state.identity.is_none());
    assert!(handle.snapshot().capabilities.is_none());
}

#[tokio::test(start_paused = true)]
async fn reported_volume_limit_applies_without_device_info() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    reconnect(&receiver, &mut events).await;
    assert!(handle.snapshot().capabilities.is_none());
    wait_for_snapshot(&handle, |snapshot| snapshot.state.maximum_volume.is_some()).await;
    let result = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume: volume(ABOVE_DEVICE_MAXIMUM),
        })
        .await;
    assert!(matches!(result, Err(Error::OutOfRange(_))), "{result:?}");
}

/// A quick select recall moves the source by itself. A source request made while it runs was
/// taken for "already current" and dropped, and the recall's source line then won.
const QUICK_SELECT_MAIN_ECHO_WAIT: Duration = Duration::from_millis(2100);
const QUICK_SELECT_ZONE2_ECHO_WAIT: Duration = Duration::from_millis(2300);
const SOURCE_ASKED_DURING_RECALL: Duration = Duration::from_millis(500);
const SOURCE_LINE_BEFORE_ECHO: Duration = Duration::from_millis(1000);
const SOURCE_SETTLE: Duration = Duration::from_secs(3);

async fn source_requested_during_quick_select(
    zone: Zone,
    requested: KnownSource,
    side_effect_line: Option<&str>,
    inject_after_echo: bool,
) -> (SimulatedReceiver, ReceiverHandle) {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    if zone == Zone::Zone2 {
        let power = Command::ZonePower { zone, on: true };
        handle.send(power).await.expect("zone 2 on");
        let source = Command::SelectSource {
            zone,
            source: Source::Known(requested),
        };
        handle.send(source).await.expect("zone 2 source");
    }
    let recall = handle.clone();
    let recalled = tokio::spawn(async move {
        recall
            .send(Command::QuickSelectRecall { zone, slot: 3 })
            .await
    });
    tokio::time::sleep(SOURCE_ASKED_DURING_RECALL).await;
    let ask = handle.clone();
    let asked = tokio::spawn(async move {
        ask.send(Command::SelectSource {
            zone,
            source: Source::Known(requested),
        })
        .await
    });
    if !inject_after_echo && let Some(line) = side_effect_line {
        tokio::time::sleep(SOURCE_LINE_BEFORE_ECHO).await;
        receiver.inject_line(line);
    }
    let echo_wait = match zone {
        Zone::Main => QUICK_SELECT_MAIN_ECHO_WAIT,
        Zone::Zone2 => QUICK_SELECT_ZONE2_ECHO_WAIT,
    };
    tokio::time::sleep(echo_wait).await;
    recalled.await.expect("recall task").expect("recall");
    if inject_after_echo && let Some(line) = side_effect_line {
        receiver.inject_line(line);
    }
    let result = asked.await.expect("ask task");
    assert!(result.is_ok(), "{result:?}");
    tokio::time::sleep(SOURCE_SETTLE).await;
    (receiver, handle)
}

#[tokio::test(start_paused = true)]
async fn source_request_during_quick_select_wins_over_a_source_line_after_the_echo() {
    let (_receiver, handle) =
        source_requested_during_quick_select(Zone::Main, KnownSource::Tv, Some("SIMPLAY"), true)
            .await;
    assert_eq!(
        handle.snapshot().state.main.source,
        Some(Source::Known(KnownSource::Tv))
    );
}

#[tokio::test(start_paused = true)]
async fn source_request_during_quick_select_wins_over_a_source_line_before_the_echo() {
    let (_receiver, handle) =
        source_requested_during_quick_select(Zone::Main, KnownSource::Tv, Some("SIMPLAY"), false)
            .await;
    assert_eq!(
        handle.snapshot().state.main.source,
        Some(Source::Known(KnownSource::Tv))
    );
}

#[tokio::test(start_paused = true)]
async fn source_request_during_quick_select_that_keeps_the_source_still_resolves() {
    let (_receiver, handle) =
        source_requested_during_quick_select(Zone::Main, KnownSource::Tv, None, true).await;
    assert_eq!(
        handle.snapshot().state.main.source,
        Some(Source::Known(KnownSource::Tv))
    );
}

#[tokio::test(start_paused = true)]
async fn zone2_source_request_during_quick_select_wins_over_a_source_line_after_the_echo() {
    let (_receiver, handle) = source_requested_during_quick_select(
        Zone::Zone2,
        KnownSource::Tuner,
        Some("Z2MPLAY"),
        true,
    )
    .await;
    assert_eq!(
        handle.snapshot().state.zone2.source,
        Some(Source::Known(KnownSource::Tuner))
    );
}

/// The source request waiting for the recall used to stay first in line, so every later
/// command and query waited behind it for up to four seconds.
#[tokio::test(start_paused = true)]
async fn a_source_request_held_behind_quick_select_lets_a_mute_pass() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let recall = handle.clone();
    let recalled = tokio::spawn(async move {
        recall
            .send(Command::QuickSelectRecall {
                zone: Zone::Main,
                slot: 3,
            })
            .await
    });
    tokio::time::sleep(SOURCE_ASKED_DURING_RECALL).await;
    let ask = handle.clone();
    let asked = tokio::spawn(async move {
        ask.send(Command::SelectSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::Tv),
        })
        .await
    });
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
    let mute = Command::Mute {
        zone: Zone::Main,
        muted: true,
    };
    let muted = tokio::time::timeout(CONFIRM_DEADLINE, handle.send(mute)).await;
    assert!(
        matches!(muted, Ok(Ok(_))),
        "mute waited behind the held source request: {muted:?}"
    );
    assert!(!asked.is_finished(), "the source request no longer waited");
    recalled.await.expect("recall task").expect("recall");
    let result = asked.await.expect("ask task");
    assert!(result.is_ok(), "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn quick_select_recall_is_sent_even_when_current() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.inject_line("MSQUICK1");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.main.quick_select == Some(1)
    })
    .await;
    let before = receiver.sent_lines().len();
    let result = handle
        .send(Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: 1,
        })
        .await;
    let sent: Vec<String> = receiver
        .sent_lines()
        .split_off(before)
        .into_iter()
        .map(|(_, line)| line)
        .filter(|line| line != RESOLUTION_POLL_QUERY)
        .collect();
    assert_eq!(sent, ["MSQUICK1"], "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn shutdown_answers_a_waiting_caller() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_answering(false);
    let waiting = spawn_send(
        &handle,
        Command::Mute {
            zone: Zone::Main,
            muted: true,
        },
    );
    wait_for_sent(&receiver, "MUON").await;
    handle.clone().shutdown().await;
    assert_eq!(waiting.await.expect("send task"), Err(Error::Shutdown));
}

#[tokio::test(start_paused = true)]
async fn disconnect_answers_awaited_and_queued_callers() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_answering(false);
    let awaited = spawn_send(
        &handle,
        Command::Mute {
            zone: Zone::Main,
            muted: true,
        },
    );
    wait_for_sent(&receiver, "MUON").await;
    let queued = spawn_send(
        &handle,
        Command::SetVolume {
            zone: Zone::Main,
            volume: volume("40"),
        },
    );
    tokio::task::yield_now().await;
    receiver.drop_connections();
    for caller in [awaited, queued] {
        let result = caller.await.expect("send task");
        assert!(matches!(result, Err(Error::Connection(_))), "{result:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn coalesced_callers_receive_the_line_actually_sent() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let set = |digits: &str| Command::SetVolume {
        zone: Zone::Main,
        volume: volume(digits),
    };
    let first = spawn_send(&handle, set("40"));
    wait_for_sent(&receiver, "MV40").await;
    let second = spawn_send(&handle, set("41"));
    let third = spawn_send(&handle, set("42"));
    let first = first.await.expect("send task").expect("first confirmed");
    let second = second.await.expect("send task").expect("second confirmed");
    let third = third.await.expect("send task").expect("third confirmed");
    assert_eq!(first.line, "MV40");
    assert_eq!(second.line, "MV42");
    assert_eq!(third.line, "MV42");
    assert!(first.sent && second.sent && third.sent);
    assert!(!receiver.sent_lines().iter().any(|(_, line)| line == "MV41"));
}

#[tokio::test(start_paused = true)]
async fn sound_mode_is_confirmed_only_by_the_new_mode() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_answering(false);
    let stereo = SoundMode::Known(KnownSoundMode::Stereo);
    let pending = spawn_send(&handle, Command::SelectSoundMode(stereo));
    wait_for_sent(&receiver, "MSSTEREO").await;
    receiver.inject_line("MSMULTI CH IN");
    tokio::time::sleep(SIMULATOR_INTERVAL * 2).await;
    assert!(!pending.is_finished(), "confirmed by the old mode");
    receiver.inject_line("MSSTEREO");
    let confirmation = pending
        .await
        .expect("send task")
        .expect("new mode confirms");
    assert_eq!(confirmation.line, "MSSTEREO");
    assert!(confirmation.sent);
}

const POWER_QUERY: &str = "PW?";
const VOLUME_QUERY: &str = "MV?";
const ZONE2_QUERY: &str = "Z2?";
/// Differs from the fixture's `OPINFASP`, so the state model reports a signal change.
const CHANGED_ACTIVE_SPEAKERS: &str = "OPINFASP 22222200000000000000000000000000";
const INFO_AREA: &str = "info";
const INFO_TYPE: &str = "2";
/// The simulator's `MVMAX` for the X3800h fixture is 84; one step above it.
const ABOVE_DEVICE_MAXIMUM: &str = "85";
/// The simulator reports `MV55` after connecting.
const REPORTED_VOLUME: &str = "55";
/// The simulator reports `Z240` after connecting.
const REPORTED_ZONE2_VOLUME: &str = "40";

/// Write probe 2026-10-25: `SPPR 2` loads another speaker configuration and switches Dirac off,
/// but sends no `OPINF` line, so nothing read the active speakers again.
#[tokio::test(start_paused = true)]
async fn speaker_preset_switch_reads_the_speaker_map_again() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let before = receiver.ajax_reads(INFO_AREA, INFO_TYPE);
    receiver.inject_line("SPPR 2");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), before + 1);
}

/// The digits still told the speakers of the other preset, and the next signal put those back.
#[tokio::test(start_paused = true)]
async fn speaker_preset_switch_asks_for_the_speaker_digits_later() {
    const SPEAKERS_QUERY: &str = "OPINFASP ?";
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let asked = |receiver: &SimulatedReceiver| {
        let lines = sent(receiver);
        lines.iter().filter(|line| *line == SPEAKERS_QUERY).count()
    };
    let before = asked(&receiver);
    receiver.change_in_setup_menu("OPINFASP", "22002200000000000000000000000000");
    receiver.inject_line("SPPR 2");
    tokio::time::sleep(Duration::from_secs(11)).await;
    assert_eq!(asked(&receiver), before + 1);
    let map = handle.snapshot().state.speaker_map.expect("a map");
    assert!(map.active_speakers.iter().all(|cell| cell.label != "SW"));
}

/// The page can still show the speakers of before; the digits then have nothing new to tell.
#[tokio::test(start_paused = true)]
async fn digits_already_known_correct_a_page_read_too_early() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let right = handle.snapshot().state.speaker_map.expect("a map");
    let page = "<Audio><InputSignal><List/></InputSignal><ActiveSpeaker><List>\
                <Speaker index=\"2\">2</Speaker></List></ActiveSpeaker></Audio>";
    receiver.replace_ajax_page(INFO_AREA, INFO_TYPE, page.to_owned());
    receiver.inject_line("SPPR 2");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_ne!(handle.snapshot().state.speaker_map.as_ref(), Some(&right));
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert_eq!(handle.snapshot().state.speaker_map, Some(right));
}

/// It has no info page, and pages it does not know have hung its web server (2026-12-17).
#[tokio::test(start_paused = true)]
async fn a_preset_switch_asks_the_older_receiver_for_no_page() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    // The first report is no switch.
    receiver.inject_line("SPPR 1");
    tokio::time::sleep(Duration::from_secs(1)).await;
    receiver.inject_line("SPPR 2");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 0);
}

/// The page asked for at the preset switch would put the speakers of before back.
#[tokio::test(start_paused = true)]
async fn a_page_still_on_its_way_does_not_replace_newer_digits() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    receiver.delay_ajax_page(INFO_AREA, INFO_TYPE, Duration::from_secs(2));
    receiver.inject_line("SPPR 2");
    // Within the time limit of a page read; the read itself starts at once.
    tokio::time::sleep(Duration::from_millis(500)).await;
    receiver.inject_line(CHANGED_ACTIVE_SPEAKERS);
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(
        receiver.ajax_reads(INFO_AREA, INFO_TYPE),
        1,
        "was asked for"
    );
    let map = handle.snapshot().state.speaker_map.expect("a map");
    assert!(map.active_speakers.iter().any(|cell| cell.label == "C"));
}

#[tokio::test(start_paused = true)]
async fn quick_start_sends_only_power_and_zone_volume_queries() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    let sent: Vec<String> = receiver
        .sent_lines()
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    assert_eq!(sent, [POWER_QUERY, VOLUME_QUERY, ZONE2_QUERY]);
}

#[tokio::test(start_paused = true)]
async fn quick_start_knows_the_volume_of_both_zones() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let state = handle.snapshot().state;
    assert_eq!(state.main.volume, Some(volume(REPORTED_VOLUME)));
    assert_eq!(state.zone2.volume, Some(volume(REPORTED_ZONE2_VOLUME)));
}

#[tokio::test(start_paused = true)]
async fn quick_start_accepts_dirac_once_capabilities_known() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    // Slot 2 is the current one; the capability gate must let slot 1 through to the wire. The
    // simulated receiver then drops the switch to Off, which is the receiver's answer, not the gate's.
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(!matches!(result, Err(Error::Unsupported(_))), "{result:?}");
    wait_for_sent(&receiver, "PSDIRAC 1").await;
}

#[tokio::test(start_paused = true)]
async fn quick_start_refuses_volume_above_device_maximum() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let result = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume: volume(ABOVE_DEVICE_MAXIMUM),
        })
        .await;
    assert!(matches!(result, Err(Error::OutOfRange(_))), "{result:?}");
}

/// The receiver sends no `SSINFAISFOR` on a signal change (413 answers, 1 unsolicited line in
/// 66 captures, 2026-11-14), only `OPINFINS`; the channel layout kept its value from connecting.
#[tokio::test(start_paused = true)]
async fn a_channel_change_reads_the_channel_layout_again() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_channel_layout("3/4/.1");
    receiver.inject_line("OPINFINS 22222222111111000000");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ChannelLayout(layout)) if layout == "3/4/.1")
    })
    .await;
}

/// Between two titles of a music server the receiver told the new channels with an empty layout and
/// only a second later the right one (2027-01-02), so the empty one stayed on the screen.
#[tokio::test(start_paused = true)]
async fn the_channel_layout_is_read_again_once_a_new_title_has_settled() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_channel_layout(" / /.0");
    receiver.inject_line("OPINFINS 22222222111111000000");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ChannelLayout(layout)) if layout == " / /.0")
    })
    .await;
    receiver.set_channel_layout("2/0/.0");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ChannelLayout(layout)) if layout == "2/0/.0")
    })
    .await;
}

/// The marks of the arriving channels stay the same between two titles of network music.
#[tokio::test(start_paused = true)]
async fn a_new_sound_format_reads_the_channel_layout_again() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_channel_layout("3/4/.1");
    receiver.inject_line("SYSDA FLAC");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ChannelLayout(layout)) if layout == "3/4/.1")
    })
    .await;
}

/// The receiver sends no `SSINFSIGRES` when the picture changes; after a switch to TV it still
/// answered the old resolution 0.5 s after `SITV` and the new one after 1.5 s (2026-11-14), so the
/// resolution kept its value from connecting.
#[tokio::test(start_paused = true)]
async fn a_source_change_reads_the_resolution_once_the_picture_settles() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_resolution("4K60", "4K60");
    receiver.inject_line("SIMPLAY");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::InputResolution(resolution)) if resolution == "4K60")
    })
    .await;
}

/// Online on TV with slot 2; the receiver keeps slot 1 for Blu-ray and slot 3, which holds no
/// filter, for the game console.
async fn with_dirac_slots_per_source() -> (SimulatedReceiver, ReceiverHandle) {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for line in ["PCDIRACTVSP1 2", "PCDIRACBDSP1 1", "PCDIRACGAME1SP1 3"] {
        receiver.inject_line(line);
    }
    receiver.inject_line("PCDIRAC END");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(2)));
    (receiver, handle)
}

fn active_dirac_slot(handle: &ReceiverHandle) -> Option<Option<u8>> {
    handle.snapshot().state.audio.dirac_active_slot
}

/// Long enough for an injected line, short of the read that follows a source change.
const LINE_ARRIVAL: Duration = Duration::from_millis(50);

async fn settle() {
    tokio::time::sleep(LINE_ARRIVAL).await;
}

/// The receiver told the new source's slot up to 1.6 s after the source.
#[tokio::test(start_paused = true)]
async fn a_source_change_tells_the_dirac_slot_kept_for_the_new_source() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    receiver.inject_line("SIBD");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)));
    receiver.inject_line("SIGAME1");
    settle().await;
    let without_filter = active_dirac_slot(&handle);
    assert_eq!(without_filter, Some(Some(1)), "a slot without a filter");
    receiver.inject_line("SICD");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)), "nothing known");
    receiver.inject_line("SITV");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(2)));
}

/// The old source's slot counted as reported, so choosing it for the new source sent nothing.
#[tokio::test(start_paused = true)]
async fn the_old_sources_dirac_slot_is_sent_for_the_new_source() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    receiver.inject_line("SIBD");
    settle().await;
    let before = sent_count(&receiver, "PSDIRAC 2");
    let _choice = spawn_send(&handle, Command::DiracSlot(Some(2)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(sent_count(&receiver, "PSDIRAC 2"), before + 1);
}

/// The receiver never sends the list by itself, so it is asked for after everything that may
/// change it, once for a burst.
#[tokio::test(start_paused = true)]
async fn the_dirac_slots_per_source_are_asked_for_after_a_change() {
    const QUERY: &str = "PCDIRAC ?";
    let (receiver, _handle) = with_dirac_slots_per_source().await;
    for lines in [
        ["PSDIRAC OFF", "PSDIRAC 1"].as_slice(),
        &["SIBD"],
        &["OPDLSSL3IMP ON", "OPDLSSL3NAME NEW"],
    ] {
        let before = sent_count(&receiver, QUERY);
        for line in lines {
            receiver.inject_line(line);
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(sent_count(&receiver, QUERY), before + 1, "{lines:?}");
    }
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    receiver.inject_line("SIBD");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(sent_count(&receiver, QUERY), 0, "a model without Dirac");
}

/// A quick select may load another slot than the list last told, and its report may come before
/// the source.
#[tokio::test(start_paused = true)]
async fn a_newer_list_corrects_the_dirac_slot_told_at_the_source_change() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    for line in ["PSDIRAC OFF", "SIBD"] {
        receiver.inject_line(line);
    }
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)), "the old list");
    receiver.inject_line("PCDIRACBDSP1 OFF");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(None));
}

/// The list knew no slot for the new source, so the old source's stayed; the row that came
/// later for the new source was taken for an old list.
#[tokio::test(start_paused = true)]
async fn a_late_list_row_for_the_new_source_replaces_the_old_sources_dirac_slot() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    for line in ["SITV", "PSDIRAC 2", "SICD"] {
        receiver.inject_line(line);
    }
    settle().await;
    receiver.inject_line("PCDIRACCDSP1 1");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)));
}

/// The row for the new source named a slot without a filter, which does not count; the filter
/// loaded afterwards, and the row repeated, still left the old source's slot shown.
#[tokio::test(start_paused = true)]
async fn a_dirac_slot_row_counts_once_its_filter_loads() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    let mut events = handle.subscribe();
    for line in ["SICD", "PCDIRACCDSP1 3"] {
        receiver.inject_line(line);
    }
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(2)), "no filter yet");
    for line in ["OPDLSSL3IMP ON", "PCDIRACCDSP1 3"] {
        receiver.inject_line(line);
    }
    let applied = wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::DiracActiveSlot(Some(3)))
    });
    let applied = tokio::time::timeout(LINE_ARRIVAL, applied).await;
    assert!(applied.is_ok(), "{:?}", active_dirac_slot(&handle));
}

/// Without a list row for the new source and without a report of its own, nothing ended the wait
/// for the new source's slot, and the old source's stayed shown.
#[tokio::test(start_paused = true)]
async fn a_source_without_a_dirac_list_row_asks_for_its_slot() {
    use tokio::io::AsyncWriteExt;

    let (receiver, handle) = with_dirac_slots_per_source().await;
    // Another client takes a slot the receiver does not report, so only an answer tells it.
    receiver.set_silently_taken(&["PSDIRAC 1"]);
    let mut other_client = tokio::net::TcpStream::connect(receiver.telnet_address())
        .await
        .expect("second client");
    other_client
        .write_all(b"PSDIRAC 1\r")
        .await
        .expect("written");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(2)), "not reported");
    let asked = sent_count(&receiver, "PSDIRAC ?");
    receiver.inject_line("SICD");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.dirac_active_slot == Some(Some(1))
    })
    .await;
    assert_eq!(sent_count(&receiver, "PSDIRAC ?"), asked + 1);
}

/// The list may have been put together before the slot that the receiver reported last.
#[tokio::test(start_paused = true)]
async fn a_list_line_never_replaces_a_reported_dirac_slot() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    for line in ["PSDIRAC 1", "PCDIRACTVSP1 OFF"] {
        receiver.inject_line(line);
    }
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)), "same source");
    for line in ["SIBD", "PSDIRAC 2", "PCDIRACBDSP1 OFF"] {
        receiver.inject_line(line);
    }
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(2)), "new source");
}

/// The receiver may still report another slot for the new source, for example after a quick
/// select, so the one its list told is no reason to leave out a set.
#[tokio::test(start_paused = true)]
async fn the_dirac_slot_told_by_the_list_is_still_sent_when_chosen() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    receiver.inject_line("SIBD");
    settle().await;
    assert_eq!(active_dirac_slot(&handle), Some(Some(1)));
    let sent = sent_count(&receiver, "PSDIRAC 1");
    let asked = sent_count(&receiver, "PSDIRAC ?");
    let _choice = spawn_send(&handle, Command::DiracSlot(Some(1)));
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(sent_count(&receiver, "PSDIRAC 1"), sent + 1);
    assert_eq!(sent_count(&receiver, "PSDIRAC ?"), asked + 1);
}

/// Applications held speaker editing while the new source's slot was unknown, but derived the
/// wait themselves, also where the core asked for nothing.
#[tokio::test(start_paused = true)]
async fn the_snapshot_marks_the_dirac_slot_awaited_until_it_is_known() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    let asked = sent_count(&receiver, "PSDIRAC ?");
    receiver.inject_line("SICD");
    settle().await;
    assert!(
        handle.snapshot().dirac_slot_awaited,
        "no list row for the new source"
    );
    wait_for_snapshot(&handle, |snapshot| !snapshot.dirac_slot_awaited).await;
    assert!(
        sent_count(&receiver, "PSDIRAC ?") > asked,
        "ended by the answer"
    );
    receiver.inject_line("SIBD");
    settle().await;
    assert!(
        !handle.snapshot().dirac_slot_awaited,
        "the list row tells the slot"
    );
}

/// The list told the slot of the source in between, and that answer still counted for the one
/// after it, which the list does not know: speaker editing was open on the old filter.
#[tokio::test(start_paused = true)]
async fn a_second_source_change_without_a_list_row_waits_for_its_own_dirac_slot() {
    let (receiver, handle) = with_dirac_slots_per_source().await;
    receiver.inject_line("SIBD");
    settle().await;
    assert!(!handle.snapshot().dirac_slot_awaited, "told by the list");
    receiver.inject_line("SICD");
    settle().await;
    assert!(handle.snapshot().dirac_slot_awaited, "no list row");
    let _choice = spawn_send(&handle, Command::DiracSlot(Some(1)));
    wait_for_sent(&receiver, "PSDIRAC 1").await;
}

/// Notes what the snapshot says the moment an event reaches the subscriber, on the sending
/// side: an application on another thread can read it just as early.
struct SnapshotAtEvent {
    handle: ReceiverHandle,
    seen: std::sync::Mutex<Vec<denon_core::Snapshot>>,
}

impl std::task::Wake for SnapshotAtEvent {
    fn wake(self: std::sync::Arc<Self>) {
        let snapshot = self.handle.snapshot();
        self.seen.lock().expect("seen").push(snapshot);
    }
}

/// The source change was published before the wait for its Dirac slot was marked, so an
/// application reading the snapshot on that event left speaker editing open.
#[tokio::test(start_paused = true)]
async fn the_dirac_wait_is_marked_before_the_source_change_is_published() {
    for (source_line, token, awaited) in [("SICD", "CD", true), ("SIBD", "BD", false)] {
        let (receiver, handle) = with_dirac_slots_per_source().await;
        let at_event = std::sync::Arc::new(SnapshotAtEvent {
            handle: handle.clone(),
            seen: std::sync::Mutex::default(),
        });
        let waker = std::task::Waker::from(std::sync::Arc::clone(&at_event));
        let mut context = std::task::Context::from_waker(&waker);
        let mut events = handle.subscribe();
        let mut next = std::pin::pin!(events.recv());
        assert!(next.as_mut().poll(&mut context).is_pending());
        receiver.inject_line(source_line);
        settle().await;
        let seen = at_event.seen.lock().expect("seen");
        let first = seen.first().expect("an event");
        let source = first.state.main.source.as_ref().map(ToString::to_string);
        assert_eq!(source.as_deref(), Some(token));
        assert_eq!(first.dirac_slot_awaited, awaited, "{source_line}");
    }
}

/// Before the device info read the slot cannot be asked for, so nothing would end the wait.
#[tokio::test(start_paused = true)]
async fn a_source_change_without_device_info_marks_no_dirac_wait() {
    let (receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    reconnect(&receiver, &mut events).await;
    assert!(handle.snapshot().capabilities.is_none());
    receiver.inject_line("PSDIRAC 2");
    receiver.inject_line("SICD");
    settle().await;
    assert!(handle.snapshot().state.audio.dirac_active_slot.is_some());
    assert!(!handle.snapshot().dirac_slot_awaited);
}

/// The command startup never asks for the slot by itself, so nothing would end the wait.
#[tokio::test(start_paused = true)]
async fn a_source_change_after_the_command_startup_marks_no_dirac_wait() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_snapshot(&handle, |snapshot| snapshot.capabilities.is_some()).await;
    for (line, token) in [("SITV", "TV"), ("SICD", "CD")] {
        receiver.inject_line(line);
        let source = Some(Source::from_token(token));
        wait_for_snapshot(&handle, |snapshot| snapshot.state.main.source == source).await;
    }
    settle().await;
    assert!(!handle.snapshot().dirac_slot_awaited);
}

/// A new stream within the same source changes the input channels; the resolution may change with
/// it and is not sent either.
#[tokio::test(start_paused = true)]
async fn a_channel_change_reads_the_resolution_again() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_resolution("1080p24", "4K24");
    receiver.inject_line("OPINFINS 22222222111111000000");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::OutputResolution(resolution)) if resolution == "4K24")
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn quick_start_skips_current_volume() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let before = receiver.sent_lines().len();
    let confirmation = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume: volume(REPORTED_VOLUME),
        })
        .await
        .expect("current volume counts as confirmed");
    assert!(!confirmation.sent);
    assert_eq!(receiver.sent_lines().len(), before);
}

/// The quick start reads no mute state, and the receiver sends no echo for a value it already
/// has: `MUOFF` while unmuted was sent and ended unconfirmed, though the receiver was unmuted.
#[tokio::test(start_paused = true)]
async fn quick_start_set_of_the_current_mute_is_not_unconfirmed() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let confirmation = handle
        .send(Command::Mute {
            zone: Zone::Main,
            muted: false,
        })
        .await
        .expect("the current mute counts as confirmed");
    assert!(!confirmation.sent);
    assert!(!sent(&receiver).contains(&"MUOFF".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn quick_start_sends_a_changed_mute() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let confirmation = handle
        .send(Command::Mute {
            zone: Zone::Main,
            muted: true,
        })
        .await
        .expect("a changed mute is confirmed by its echo");
    assert!(confirmation.sent);
}

#[tokio::test(start_paused = true)]
async fn quick_start_reads_no_speaker_map() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.inject_line(CHANGED_ACTIVE_SPEAKERS);
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::ActiveSpeakers(_)))
    })
    .await;
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(receiver.ajax_reads(INFO_AREA, INFO_TYPE), 0);
}

#[tokio::test(start_paused = true)]
async fn quick_start_enqueues_nothing_on_late_device_info() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_http_available(true);
    wait_for_snapshot(&handle, |snapshot| snapshot.capabilities.is_some()).await;
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    let sent: Vec<String> = receiver
        .sent_lines()
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    // Zone 2 needs the capabilities, so its query is skipped and not caught up later.
    assert_eq!(sent, [POWER_QUERY, VOLUME_QUERY]);
}

#[tokio::test(start_paused = true)]
async fn synchronisation_reads_whether_audyssey_is_calibrated() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.audyssey_calibrated == Some(false)
    })
    .await;
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3600h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.audyssey_calibrated == Some(true)
    })
    .await;
}

fn sent(receiver: &SimulatedReceiver) -> Vec<String> {
    receiver
        .sent_lines()
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

fn is_detail_query(line: &str) -> bool {
    SoundDetailKind::ALL.iter().any(|kind| kind.query() == line)
}

#[tokio::test(start_paused = true)]
async fn sound_details_are_read_after_going_online() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
    })
    .await;
    let details = handle.snapshot().state.audio.sound_details;
    assert_eq!(
        details.get(&SoundDetailKind::AudioDelay),
        Some(&SoundDetail::AudioDelay(0))
    );
    assert_eq!(
        details.get(&SoundDetailKind::AuroMaticStrength),
        Some(&SoundDetail::AuroMaticStrength(12))
    );
}

/// They came last once and were missing for about five seconds after connecting.
#[tokio::test(start_paused = true)]
async fn signal_values_are_asked_right_after_the_sound_mode() {
    let (receiver, _handle, _events) = start_online(SimulatorProfile::X3800h).await;
    let lines = sent(&receiver);
    let place = |query: &str| {
        lines
            .iter()
            .position(|line| line == query)
            .unwrap_or_else(|| panic!("{query} not sent: {lines:?}"))
    };
    let first_zone2_query = place("Z2?");
    for query in [
        "SSINFAISFSV ?",
        "SSINFAISFOR ?",
        "OPINFINS ?",
        "OPINFASP ?",
        "SSINFSIGRES ?",
    ] {
        assert!(place(query) > place("MS?"), "{query}: {lines:?}");
        assert!(place(query) < first_zone2_query, "{query}: {lines:?}");
    }
}

/// HDR and colour depth waited behind several dozen sound and device questions.
#[tokio::test(start_paused = true)]
async fn hdmi_values_are_asked_before_sound_details() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let lines = sent(&receiver);
    let first_hdmi = lines.iter().position(|line| line == HDMI_ROUND_START);
    let first_detail = lines.iter().position(|line| is_detail_query(line));
    assert!(
        first_hdmi.is_some() && first_hdmi < first_detail,
        "{lines:?}"
    );
}

/// 22 more queries in the round would delay every connection by about 2.6 s.
#[tokio::test(start_paused = true)]
async fn sound_details_are_queried_after_the_synchronisation_round() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
    })
    .await;
    let lines = sent(&receiver);
    let last_round_query = lines
        .iter()
        .rposition(|line| line == LAST_QUERY_OF_THE_ROUND)
        .expect("round sent");
    let first_detail = lines
        .iter()
        .position(|line| is_detail_query(line))
        .expect("details sent");
    assert!(first_detail > last_round_query, "{lines:?}");
}

#[tokio::test(start_paused = true)]
async fn receiver_with_one_sound_detail_still_goes_online() {
    let others = SoundDetailKind::ALL
        .into_iter()
        .filter(|kind| *kind != SoundDetailKind::DynamicCompression);
    let others: Vec<&str> = others.map(SoundDetailKind::query).collect();
    let (receiver, handle, mut events) =
        start_online_without(SimulatorProfile::X3600h, &others).await;
    wait_for_sent(&receiver, "PSAUROMODE ?").await;
    tokio::time::sleep(EVENT_DEADLINE / 10).await;
    let details = handle.snapshot().state.audio.sound_details;
    let expected = SoundDetail::DynamicCompression(DynamicCompression::Medium);
    assert_eq!(details.into_values().collect::<Vec<_>>(), [expected]);
    assert_eq!(handle.snapshot().connection, ConnectionState::Online);
    while let Ok(event) = events.try_recv() {
        let lost = matches!(event, Event::Connection(ConnectionState::Waiting { .. }));
        assert!(!lost, "{event:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn pushed_sound_detail_after_the_round_wins() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
    })
    .await;
    receiver.inject_line("PSDEH HIGH");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot
            .state
            .audio
            .sound_details
            .get(&SoundDetailKind::DialogueEnhancer)
            == Some(&SoundDetail::DialogueEnhancer(Intensity::High))
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn quick_start_reads_no_sound_details() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(EVENT_DEADLINE / 10).await;
    assert!(!sent(&receiver).iter().any(|line| is_detail_query(line)));
}

const AVAILABILITY_COMMAND: &str = "GetDialogEnhancer";
const DIALOGUE_ENHANCER_AVAILABLE: &str = "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<name>GetDialogEnhancer</name>\n<list>\n<param name=\"mode\" control=\"2\">0</param>\n</list>\n</cmd>\n</rx>\n";

fn availability(handle: &ReceiverHandle, kind: SoundDetailKind) -> Option<Availability> {
    handle
        .snapshot()
        .state
        .audio
        .sound_detail_availability
        .get(&kind)
        .copied()
}

#[tokio::test(start_paused = true)]
async fn sound_detail_availability_is_read_after_going_online() {
    let (_receiver, handle, mut events) = start_online(SimulatorProfile::X3800h).await;
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::SoundDetailAvailability(_)))
    })
    .await;
    assert_eq!(
        availability(&handle, SoundDetailKind::DialogueEnhancer),
        Some(Availability::NotAvailable)
    );
    assert_eq!(
        availability(&handle, SoundDetailKind::AudioDelay),
        Some(Availability::Available)
    );
}

#[tokio::test(start_paused = true)]
async fn sound_detail_availability_is_read_again_after_a_sound_mode_change() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    receiver.change_in_setup_menu("SSAUDSTS", AUDIO_MASK_WITHOUT_DIRAC);
    receiver.inject_line("MSSTEREO");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot
            .state
            .audio
            .sound_detail_availability
            .get(&SoundDetailKind::DialogueEnhancer)
            == Some(&Availability::Available)
    })
    .await;
}

/// Compression and Loudness Management are offered with Dolby but not with PCM, and the sound mode
/// can stay the same when the signal changes.
#[tokio::test(start_paused = true)]
async fn sound_detail_availability_is_read_again_after_a_signal_change() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
            && availability_was_read(&snapshot.state)
    })
    .await;
    receiver.change_in_setup_menu("SSAUDSTS", AUDIO_MASK_WITHOUT_DIRAC);
    receiver.inject_line("SYSDA Dolby Audio - TrueHD");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot
            .state
            .audio
            .sound_detail_availability
            .get(&SoundDetailKind::DialogueEnhancer)
            == Some(&Availability::Available)
    })
    .await;
}

/// Plugging headphones in pushes a signal line, no line names them (X3800H, 2026-12-26).
#[tokio::test(start_paused = true)]
async fn the_headphone_eq_is_taken_only_with_headphones() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    let kind = SoundDetailKind::HeadphoneEq;
    let on = Command::SetSoundDetail(SoundDetail::HeadphoneEq(true));
    assert_eq!(
        availability(&handle, kind),
        Some(Availability::NotAdjustable)
    );
    assert!(handle.send(on.clone()).await.is_err());

    receiver.change_in_setup_menu("SSAUDSTS", "0111202012100000");
    receiver.inject_line("SYSDA Unknown");
    wait_for_snapshot(&handle, |snapshot| {
        let offers = &snapshot.state.audio.sound_detail_availability;
        offers.get(&kind) == Some(&Availability::Available)
    })
    .await;
    handle.send(on).await.expect("taken");
    let audio = handle.snapshot().state.audio;
    let told = audio.sound_details.get(&kind);
    assert_eq!(told, Some(&SoundDetail::HeadphoneEq(true)));
}

/// The speakers in use change with the headphones; the format line stays without a signal.
#[tokio::test(start_paused = true)]
async fn the_active_speakers_alone_tell_plugged_and_unplugged_headphones() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    for (digits, speakers, offer) in [
        (
            "0111202012100000",
            "22011100000000000000000000000000",
            Availability::Available,
        ),
        (
            "0212202011200000",
            "22021100000000000000000000000000",
            Availability::NotAdjustable,
        ),
    ] {
        receiver.change_in_setup_menu("SSAUDSTS", digits);
        receiver.inject_line(&format!("OPINFASP {speakers}"));
        tokio::time::sleep(Duration::from_secs(5)).await;
        let told = availability(&handle, SoundDetailKind::HeadphoneEq);
        assert_eq!(told, Some(offer), "{digits}");
    }
}

/// In the audio menu's digits; the last ones were never recorded: headphones in a mode without EQ.
#[tokio::test(start_paused = true)]
async fn plugged_headphones_are_told_whether_their_eq_applies_or_not() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    let plugged = || handle.snapshot().state.audio.headphones_plugged;
    assert_eq!(plugged(), Some(false));
    for (digits, wanted) in [
        ("0111202012100000", true),
        ("0212202011200000", false),
        ("0111202011100000", true),
    ] {
        receiver.inject_line(&format!("SSAUDSTS {digits}"));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(plugged(), Some(wanted), "{digits}");
    }
}

/// Its digits look like those of plugged headphones without Bass Sync, and were never recorded with
/// any.
#[tokio::test(start_paused = true)]
async fn the_x3600h_tells_nothing_about_plugged_headphones() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3600h).await;
    receiver.inject_line("SSAUDSTS 1101222021000000");
    tokio::time::sleep(Duration::from_secs(5)).await;
    let audio = handle.snapshot().state.audio;
    assert_eq!(audio.headphones_plugged, None);
}

/// The receiver answers `OPTXM CON` and keeps telling it although the headphones are switched off;
/// only its UPnP service says that it still looks for them (X3800H, 2026-12-26).
#[tokio::test(start_paused = true)]
async fn headphones_that_are_off_are_told_as_searched() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_bluetooth_status(Some("CONNECTING"));
    let device = || handle.snapshot().state.device;
    let connect = |connected| {
        let detail = DeviceDetail::BluetoothHeadphones(connected);
        handle.send(Command::SetDeviceDetail(detail))
    };
    let transmitter = Command::SetDeviceDetail(DeviceDetail::BluetoothTransmitter(true));
    handle.send(transmitter).await.expect("taken");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(receiver.bluetooth_status_reads(), 0);

    connect(true).await.expect("echoed");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    // Switched on, they connect; the receiver repeats the line it told before.
    receiver.set_bluetooth_status(Some("CONNECTED"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| !told.state.device.headphones_searched).await;
    let kind = DeviceDetailKind::BluetoothHeadphones;
    let connected = Some(DeviceDetail::BluetoothHeadphones(true));
    assert_eq!(device().details.get(&kind).copied(), connected);

    receiver.set_bluetooth_status(Some("CONNECTING"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    receiver.inject_line("OPTXM DIS");
    wait_for_snapshot(&handle, |told| !told.state.device.headphones_searched).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!device().headphones_searched);
}

/// The line can come just before the service knows.
#[tokio::test(start_paused = true)]
async fn headphones_found_right_after_the_line_do_not_stay_searched() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_bluetooth_status(Some("CONNECTING"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    receiver.set_bluetooth_status(Some("CONNECTED"));
    wait_for_snapshot(&handle, |told| !told.state.device.headphones_searched).await;
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(receiver.bluetooth_status_reads(), 2);
}

/// Without that service the receiver's line is all there is.
#[tokio::test(start_paused = true)]
async fn headphones_count_as_connected_where_the_service_does_not_answer() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_bluetooth_status(None);
    receiver.inject_line("OPTXM CON");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(receiver.bluetooth_status_reads() > 0);
    assert!(!handle.snapshot().state.device.headphones_searched);
}

/// Told as searched, then found while the service falls silent: the repeated line then counts, or the
/// headphones could no longer be disconnected.
#[tokio::test(start_paused = true)]
async fn headphones_told_again_without_the_service_are_no_longer_searched() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let is_searched = || handle.snapshot().state.device.headphones_searched;
    receiver.set_bluetooth_status(Some("CONNECTING"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    receiver.set_bluetooth_status(None);
    receiver.inject_line("OPTXM CON");
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!is_searched());

    // An answer to the first of the two questions still counts when only the second fails.
    receiver.set_bluetooth_status(Some("CONNECTING"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    receiver.set_bluetooth_status(None);
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(is_searched());
}

/// A client that follows the events, as `denon watch` prints them, is told of the end, too.
#[tokio::test(start_paused = true)]
async fn a_search_ended_by_a_disconnection_is_an_event() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let mut searched_events = move || {
        let mut told = Vec::new();
        while let Ok(event) = events.try_recv() {
            if let Event::Changed(Changed::HeadphonesSearched(searched)) = event {
                told.push(searched);
            }
        }
        told
    };
    searched_events();
    receiver.set_bluetooth_status(Some("CONNECTING"));
    receiver.inject_line("OPTXM CON");
    wait_for_snapshot(&handle, |told| told.state.device.headphones_searched).await;
    for _ in 0..2 {
        receiver.inject_line("OPTXM DIS");
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    assert_eq!(searched_events(), [true, false]);
}

/// The web has no word on the headphone EQ.
#[tokio::test(start_paused = true)]
async fn a_web_read_keeps_what_telnet_told_about_the_headphone_eq() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let web_reads = receiver.app_command_reads(AVAILABILITY_COMMAND);
    receiver.set_unanswered(&MASK_QUERIES);
    receiver.inject_line("SYSDA DTS-HD");
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(receiver.app_command_reads(AVAILABILITY_COMMAND) > web_reads);
    let told = availability(&handle, SoundDetailKind::HeadphoneEq);
    assert_eq!(told, Some(Availability::NotAdjustable));
}

#[tokio::test(start_paused = true)]
async fn surround_parameters_are_set_and_confirmed() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for detail in [
        SoundDetail::DynamicCompression(DynamicCompression::High),
        SoundDetail::LoudnessManagement(false),
        SoundDetail::CinemaEq(true),
    ] {
        handle
            .send(Command::SetSoundDetail(detail))
            .await
            .unwrap_or_else(|error| panic!("{detail:?}: {error}"));
        let audio = handle.snapshot().state.audio;
        assert_eq!(audio.sound_details.get(&detail.kind()), Some(&detail));
    }
}

/// Which surround parameters apply with Dolby TrueHD, and the audio menu with Dirac off (X3800H,
/// recorded 2026-12-21 and 2026-12-24).
const SURROUND_MASK_WITH_TRUEHD: &str = "22022000000000000000000000002000";
const AUDIO_MASK_WITHOUT_DIRAC: &str = "0222102012200000";
const MASK_QUERIES: [&str; 2] = ["SSAUDSTS ?", "SSSDPSTS ?"];
/// Well below the two seconds the web read waited after a change.
const SOON: Duration = Duration::from_millis(900);

fn mask_queries_sent(receiver: &SimulatedReceiver) -> usize {
    let is_mask_query = |line: &String| MASK_QUERIES.contains(&line.as_str());
    sent(receiver)
        .iter()
        .filter(|line| is_mask_query(line))
        .count()
}

/// Telnet is the main source; the web is only asked when it does not answer.
#[tokio::test(start_paused = true)]
async fn a_new_signal_is_followed_over_telnet_without_the_web() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let web_reads = receiver.app_command_reads(AVAILABILITY_COMMAND);
    receiver.change_in_setup_menu("SSSDPSTS", SURROUND_MASK_WITH_TRUEHD);
    receiver.change_in_setup_menu("SSAUDSTS", AUDIO_MASK_WITHOUT_DIRAC);
    receiver.inject_line("SYSDA Dolby Audio - TrueHD");
    tokio::time::sleep(SOON).await;
    for kind in [
        SoundDetailKind::DynamicCompression,
        SoundDetailKind::LoudnessManagement,
        SoundDetailKind::CinemaEq,
        SoundDetailKind::DialogueEnhancer,
        SoundDetailKind::GraphicEq,
        SoundDetailKind::BassSync,
    ] {
        let expected = Some(Availability::Available);
        assert_eq!(availability(&handle, kind), expected, "{kind:?}");
    }
    let restorer = availability(&handle, SoundDetailKind::Restorer);
    assert_eq!(restorer, Some(Availability::NotAdjustable));
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), web_reads);
}

/// The receiver sometimes sends the digits on its own.
#[tokio::test(start_paused = true)]
async fn a_pushed_mask_counts_at_once() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    receiver.inject_line(&format!("SSSDPSTS {SURROUND_MASK_WITH_TRUEHD}"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(
        availability(&handle, SoundDetailKind::DynamicCompression),
        Some(Availability::Available)
    );
}

/// No answer within the second, or a digit nobody has seen: the web tells it.
#[tokio::test(start_paused = true)]
async fn the_web_is_read_when_telnet_does_not_tell() {
    for unreadable in [false, true] {
        let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
        wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        let asked = mask_queries_sent(&receiver);
        let body = DIALOGUE_ENHANCER_AVAILABLE.to_owned();
        receiver.replace_app_command(AVAILABILITY_COMMAND, body);
        if unreadable {
            receiver.change_in_setup_menu("SSSDPSTS", "00200000000000000000000000000000");
        } else {
            receiver.set_unanswered(&MASK_QUERIES);
        }
        receiver.inject_line("SYSDA Dolby Audio - TrueHD");
        wait_for_snapshot(&handle, |snapshot| {
            let availability = &snapshot.state.audio.sound_detail_availability;
            availability.get(&SoundDetailKind::DialogueEnhancer) == Some(&Availability::Available)
        })
        .await;
        assert!(
            mask_queries_sent(&receiver) > asked,
            "asked over Telnet first"
        );
    }
}

/// The IMAX settings behind a manual IMAX sound were never recorded, so the digits cannot tell.
#[tokio::test(start_paused = true)]
async fn the_web_is_read_with_manual_imax_sound() {
    const DTS_HD: &str = "20002000000000000000000200000000";
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let web_reads = receiver.app_command_reads(AVAILABILITY_COMMAND);
    receiver.change_in_setup_menu("SSSDPSTS", DTS_HD);
    receiver.inject_line("SYSDA DTS-HD");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), web_reads);
    receiver.inject_line("PSIMAXAUD MANUAL");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert!(receiver.app_command_reads(AVAILABILITY_COMMAND) > web_reads);
}

/// The digits followed a sound mode at once; for a new signal that was not measured.
#[tokio::test(start_paused = true)]
async fn digits_that_follow_late_are_still_taken() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    receiver.inject_line("SYSDA Dolby Audio - TrueHD");
    tokio::time::sleep(Duration::from_secs(1)).await;
    receiver.change_in_setup_menu("SSSDPSTS", SURROUND_MASK_WITH_TRUEHD);
    tokio::time::sleep(Duration::from_secs(3)).await;
    let compression = availability(&handle, SoundDetailKind::DynamicCompression);
    assert_eq!(compression, Some(Availability::Available));
}

/// A web answer under way tells the state before a change the digits already told.
#[tokio::test(start_paused = true)]
async fn an_older_web_answer_does_not_replace_newer_digits() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    receiver.delay_app_command_0300(Duration::from_secs(2));
    receiver.set_unanswered(&MASK_QUERIES);
    let web_reads = receiver.app_command_reads(AVAILABILITY_COMMAND);
    receiver.inject_line("SYSDA DTS-HD");
    tokio::time::sleep(Duration::from_secs(2)).await;
    receiver.inject_line(&format!("SSSDPSTS {SURROUND_MASK_WITH_TRUEHD}"));
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(receiver.app_command_reads(AVAILABILITY_COMMAND) > web_reads);
    let compression = availability(&handle, SoundDetailKind::DynamicCompression);
    assert_eq!(compression, Some(Availability::Available));
}

/// One of the two lines missing is enough.
#[tokio::test(start_paused = true)]
async fn the_web_is_read_once_when_one_mask_is_missing() {
    for missing in MASK_QUERIES {
        let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
        wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
        tokio::time::sleep(Duration::from_secs(5)).await;
        receiver.set_unanswered(&[missing]);
        let web_reads = receiver.app_command_reads(AVAILABILITY_COMMAND);
        receiver.inject_line("SYSDA DTS-HD");
        tokio::time::sleep(Duration::from_secs(20)).await;
        let read = receiver.app_command_reads(AVAILABILITY_COMMAND) - web_reads;
        assert_eq!(read, 1, "{missing}");
    }
}

/// Online with a model whose digits were never compared with the web.
async fn start_other_model() -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let other_model = receiver.device_info().replace("AVC-X3800H", "AVR-X4800H");
    receiver.replace_device_info(other_model);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    (receiver, handle, events)
}

/// The digits were compared with the web on the X3800H and X3600H only.
#[tokio::test(start_paused = true)]
async fn another_model_is_read_over_the_web() {
    let (receiver, handle, _events) = start_other_model().await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), 1);
    assert_eq!(mask_queries_sent(&receiver), 0);
}

/// Center Spread availability follows the sound mode at once; that change is
/// published too, not only stored, or `watch` never reports it.
#[tokio::test(start_paused = true)]
async fn center_spread_availability_from_the_sound_mode_is_published() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    receiver.inject_line("MSDOLBY AUDIO-DSUR");
    let event = wait_for(&mut events, |event| {
        matches!(
            event,
            Event::Changed(Changed::SoundDetailAvailability(availability))
                if availability.get(&SoundDetailKind::CenterSpread)
                    == Some(&Availability::Available)
        )
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(500), event)
            .await
            .is_ok(),
        "no availability event before the debounced 0300 read"
    );
}

/// Which IMAX values apply may depend on the IMAX mode, so a changed
/// sound detail reads the availability again.
#[tokio::test(start_paused = true)]
async fn sound_detail_availability_is_read_again_after_a_sound_detail_change() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
            && availability_was_read(&snapshot.state)
    })
    .await;
    receiver.change_in_setup_menu("SSAUDSTS", AUDIO_MASK_WITHOUT_DIRAC);
    receiver.inject_line("PSIMAX OFF");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot
            .state
            .audio
            .sound_detail_availability
            .get(&SoundDetailKind::DialogueEnhancer)
            == Some(&Availability::Available)
    })
    .await;
}

/// The detail reads after going online report every detail; they must not cost further
/// availability reads.
#[tokio::test(start_paused = true)]
async fn first_sound_detail_reports_read_availability_once() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.audio.sound_details.len() == SoundDetailKind::ALL.len()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), 0);
    // Two rounds while the HDMI values are read and one after the details, each for both masks.
    assert!(mask_queries_sent(&receiver) <= 3 * MASK_QUERIES.len());
}

/// On a model read over the web.
#[tokio::test(start_paused = true)]
async fn stepping_through_sound_modes_reads_availability_once() {
    let (receiver, handle, _events) = start_other_model().await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    let before = receiver.app_command_reads(AVAILABILITY_COMMAND);
    for mode in ["MSSTEREO", "MSDIRECT", "MSMCH STEREO"] {
        receiver.inject_line(mode);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), before + 1);
}

#[tokio::test(start_paused = true)]
async fn failed_availability_read_leaves_it_unknown() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    // Center Spread follows the sound mode, not AppCommand0300.
    let availability = handle.snapshot().state.audio.sound_detail_availability;
    let from_app_command: Vec<_> = availability
        .keys()
        .filter(|kind| **kind != SoundDetailKind::CenterSpread)
        .collect();
    assert!(from_app_command.is_empty(), "{availability:?}");
    assert_eq!(handle.snapshot().connection, ConnectionState::Online);
}

/// A menu selection sends its next step only after the previous echo and list, so its changes
/// come up to ~1.2 s apart (echo 1.04-1.21 s after a send); one read must follow the last step.
#[tokio::test(start_paused = true)]
async fn a_stepped_menu_selection_reads_availability_once() {
    let (receiver, handle, _events) = start_other_model().await;
    wait_for_snapshot(&handle, |snapshot| availability_was_read(&snapshot.state)).await;
    let before = receiver.app_command_reads(AVAILABILITY_COMMAND);
    for mode in ["MSSTEREO", "MSDIRECT", "MSMCH STEREO"] {
        receiver.inject_line(mode);
        tokio::time::sleep(Duration::from_millis(1210)).await;
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!(receiver.app_command_reads(AVAILABILITY_COMMAND), before + 1);
}

fn is_device_query(line: &str) -> bool {
    DeviceDetailKind::ALL
        .iter()
        .any(|kind| kind.query() == Some(line))
}

#[tokio::test(start_paused = true)]
async fn device_details_are_read_after_going_online() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.device.details.len() == DeviceDetailKind::ALL.len()
    })
    .await;
    let details = handle.snapshot().state.device.details;
    assert_eq!(
        details.get(&DeviceDetailKind::HdmiAudioOutput),
        Some(&DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier))
    );
    assert_eq!(
        details.get(&DeviceDetailKind::BluetoothOutput),
        Some(&DeviceDetail::BluetoothOutput(
            BluetoothOutput::WithSpeakers
        ))
    );
}

/// `BTTX ?` answers transmitter and output; the round must not ask twice.
#[tokio::test(start_paused = true)]
async fn bluetooth_query_is_sent_once() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let count = sent(&receiver)
        .iter()
        .filter(|line| line.as_str() == "BTTX ?")
        .count();
    assert_eq!(count, 1);
}

#[tokio::test(start_paused = true)]
async fn device_details_are_queried_after_the_synchronisation_round() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let lines = sent(&receiver);
    let last_round_query = lines
        .iter()
        .rposition(|line| line == LAST_QUERY_OF_THE_ROUND)
        .expect("round sent");
    let first_device_query = lines
        .iter()
        .position(|line| is_device_query(line))
        .expect("device details sent");
    assert!(first_device_query > last_round_query, "{lines:?}");
}

#[tokio::test(start_paused = true)]
async fn device_services_are_read_once_after_going_online() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.device.services.airplay.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let services = handle.snapshot().state.device.services;
    assert_eq!(services.airplay, Some(false));
    assert_eq!(services.menu_lock, Some(false));
    assert_eq!(receiver.app_command_reads("GetAirPlay"), 1);
}

#[tokio::test(start_paused = true)]
async fn failed_device_services_read_leaves_them_unknown() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(
        handle.snapshot().state.device.services,
        DeviceServices::default()
    );
    assert_eq!(handle.snapshot().connection, ConnectionState::Online);
}

#[tokio::test(start_paused = true)]
async fn receiver_without_device_details_still_goes_online() {
    let queries = DeviceDetailKind::ALL.map(DeviceDetailKind::answering_query);
    let (receiver, handle, _events) =
        start_online_without(SimulatorProfile::X3600h, &queries).await;
    wait_for_sent(&receiver, "PSFRONT?").await;
    tokio::time::sleep(EVENT_DEADLINE / 10).await;
    assert!(handle.snapshot().state.device.details.is_empty());
    assert_eq!(handle.snapshot().connection, ConnectionState::Online);
}

fn setup_value(snapshot: &Snapshot, kind: SetupValueKind) -> Option<&str> {
    snapshot.state.setup_values.get(&kind)?.single()
}

/// Read only when the Speaker setup, Inputs or Graphic EQ window asks for them.
const READ_ON_DEMAND: [SetupValueKind; 11] = [
    SetupValueKind::EqualizerCurves,
    SetupValueKind::LfeLowPass,
    SetupValueKind::SubwooferOutput,
    SetupValueKind::LfeDistribution,
    SetupValueKind::BassExtraction,
    SetupValueKind::SpeakerOutputs,
    SetupValueKind::AmplifierAssignment,
    SetupValueKind::DolbySpeakerDistance,
    SetupValueKind::AnalogVideoInputs,
    SetupValueKind::EqualizerCurveOfAll,
    SetupValueKind::EqualizerCurvesOfEach,
];

/// The HDMI lists are read for the window of the HDMI diagnostics.
fn is_read_on_demand(kind: SetupValueKind) -> bool {
    READ_ON_DEMAND.contains(&kind) || matches!(kind, SetupValueKind::HdmiList(_))
}

#[tokio::test(start_paused = true)]
async fn setup_values_are_read_after_going_online() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    // The X3800H sends the curves along with the equaliser's speakers.
    let comes_along = |kind: &SetupValueKind| *kind == SetupValueKind::EqualizerCurves;
    let expected: Vec<SetupValueKind> = SetupValueKind::ALL
        .into_iter()
        .filter(|kind| !is_read_on_demand(*kind) || comes_along(kind))
        .collect();
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.setup_values.len() >= expected.len()
    })
    .await;
    let snapshot = handle.snapshot();
    let read: Vec<SetupValueKind> = snapshot.state.setup_values.keys().copied().collect();
    assert_eq!(read, expected);
    assert_eq!(
        setup_value(&snapshot, SetupValueKind::VideoSelect),
        Some("OFF")
    );
    let trigger = &snapshot.state.setup_values[&SetupValueKind::TriggerAssignments];
    assert_eq!(trigger.entries().len(), 7);
}

#[tokio::test(start_paused = true)]
async fn pass_through_arc_and_the_trigger_output_are_set_and_put_back() {
    use SetupValueKind as Kind;
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for (kind, other) in [
        // In the order measured: the source while pass-through is on.
        (Kind::HdmiPassThrough, vec!["ON"]),
        (Kind::HdmiPassThroughSource, vec!["HD2", "LAS"]),
        (Kind::HdmiPassThrough, vec!["OFF"]),
        (Kind::HdmiArc, vec!["OFF", "ON"]),
        (Kind::TriggerOutput, vec!["OFF", "ON"]),
    ] {
        for value in other {
            let set = Command::SetSetupValue {
                kind,
                value: value.to_owned(),
            };
            handle.send(set).await.expect(value);
            assert_eq!(setup_value(&handle.snapshot(), kind), Some(value));
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_trigger_entry_is_set_and_leaves_the_others_alone() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let kind = SetupValueKind::TriggerAssignments;
    let told = || {
        let entries = handle.snapshot().state.setup_values[&kind]
            .entries()
            .to_vec();
        entries
            .into_iter()
            .map(|entry| (entry.name, entry.value))
            .collect::<Vec<_>>()
    };
    let before = told();
    let entry = TriggerEntry::Source(KnownSource::BluRay);
    let set = |is_on| Command::SetTriggerEntry { entry, is_on };
    handle.send(set(false)).await.expect("confirmed");
    assert!(sent(&receiver).contains(&"SSTO1BD OFF".to_owned()));
    let mut expected = before.clone();
    let changed = expected.iter_mut().find(|(name, _)| name == "BD");
    changed.expect("listed").1 = "OFF".to_owned();
    assert_eq!(told(), expected);
    handle.send(set(true)).await.expect("confirmed");
    assert_eq!(told(), before);
}

/// The option menu's digits with the source NET and with TV (X3800H, 2026-12-24).
const OPTION_MENU_WITH_NET: &str = "0000000000000022020002222020";
const OPTION_MENU_WITH_TV: &str = "0000000000000022020002220020";

fn video_select(value: &str) -> Command {
    Command::SetSetupValue {
        kind: SetupValueKind::VideoSelect,
        value: value.to_owned(),
    }
}

#[tokio::test(start_paused = true)]
async fn video_select_shows_a_source_and_goes_off_again() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.change_in_setup_menu("OPSTS", OPTION_MENU_WITH_NET);
    for value in ["MPLAY", "BD", "OFF", "BD", "OFF"] {
        handle.send(video_select(value)).await.expect(value);
        wait_for_snapshot(&handle, |snapshot| {
            setup_value(snapshot, SetupValueKind::VideoSelect) == Some(value)
        })
        .await;
    }
    let snapshot = handle.snapshot();
    let stored = setup_value(&snapshot, SetupValueKind::VideoSelectSource);
    assert_eq!(stored, Some("BD"));
}

#[tokio::test(start_paused = true)]
async fn video_select_the_receiver_ignores_is_reported_and_changes_nothing() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.change_in_setup_menu("OPSTS", OPTION_MENU_WITH_TV);
    let snapshot = handle.snapshot();
    let stored = setup_value(&snapshot, SetupValueKind::VideoSelectSource);
    assert_eq!(stored, Some("SAT/CBL"), "named after the set, too");
    for value in ["MPLAY", "SAT/CBL"] {
        assert!(handle.send(video_select(value)).await.is_err(), "{value}");
        let snapshot = handle.snapshot();
        let shown = setup_value(&snapshot, SetupValueKind::VideoSelect);
        assert_eq!(shown, Some("OFF"), "{value}");
    }
}

/// The receiver does not tell by itself that another source offers Video Select.
#[tokio::test(start_paused = true)]
async fn whether_video_select_is_offered_is_asked_again_after_a_source_change() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    for (source, digits, offered) in [
        ("SINET", OPTION_MENU_WITH_NET, "ON"),
        ("SITV", OPTION_MENU_WITH_TV, "OFF"),
    ] {
        receiver.change_in_setup_menu("OPSTS", digits);
        receiver.inject_line(source);
        tokio::time::sleep(SOON).await;
        let snapshot = handle.snapshot();
        let told = setup_value(&snapshot, SetupValueKind::VideoSelectOffer);
        assert_eq!(told, Some(offered), "{source}");
    }
}

/// The X3600H leaves some queries unanswered and has spellings of its own for others.
#[tokio::test(start_paused = true)]
async fn the_older_receiver_tells_its_setup_values_too() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    handle.read_speaker_setup().await.expect("read");
    let snapshot = handle.snapshot();
    for (kind, expected) in [
        (SetupValueKind::AllZoneStereo, Some("OFF")),
        (SetupValueKind::AutoLipSync, Some("OFF")),
        (SetupValueKind::SubwooferOutput, Some("LFE")),
        (SetupValueKind::PowerOnVolume, Some("47")),
        (SetupValueKind::ScreenSaver, None),
        (SetupValueKind::VideoSelectSource, None),
    ] {
        assert_eq!(setup_value(&snapshot, kind), expected, "{kind:?}");
    }
    assert_eq!(snapshot.connection, ConnectionState::Online);
}

#[tokio::test(start_paused = true)]
async fn each_setup_query_is_sent_at_most_once_after_going_online() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let lines = sent(&receiver);
    // Asked again a while after every change of the sound, which the first reads are.
    let asked_with_the_sound = |query: &SetupQuery| *query == SetupQuery::VideoSelectOffer;
    for query in SetupQuery::ALL {
        if asked_with_the_sound(&query) {
            continue;
        }
        let count = lines.iter().filter(|line| *line == query.query()).count();
        let kinds = SetupValueKind::ALL.into_iter();
        let on_demand = kinds
            .filter(|kind| query.reads(*kind))
            .any(is_read_on_demand);
        assert_eq!(count, usize::from(!on_demand), "{query:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_speaker_and_input_reads_ask_for_their_setup_values() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let speakers = handle.read_speaker_setup().await.expect("read").answered;
    let inputs = handle.read_input_setup().await.expect("read").answered;
    let of_the_graphic_eq = [
        SetupValueKind::EqualizerCurveOfAll,
        SetupValueKind::EqualizerCurvesOfEach,
    ];
    for kind in READ_ON_DEMAND {
        if of_the_graphic_eq.contains(&kind) {
            continue;
        }
        let read = if kind == SetupValueKind::AnalogVideoInputs {
            &inputs
        } else {
            &speakers
        };
        let answered = read
            .iter()
            .any(|target| matches!(target, QueryTarget::SetupValues(query) if query.reads(kind)));
        assert!(answered, "{kind:?}");
    }
    let held = handle.snapshot().state.setup_values;
    assert_eq!(
        held.len() + of_the_graphic_eq.len() + HdmiList::ALL.len(),
        SetupValueKind::ALL.len()
    );
}

const FRONT: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Front);
const FRONT_LEFT: EqualizerTarget = EqualizerTarget::Channel(KnownChannel::FrontLeft);

/// The curves are sent for up to 0.9 s, at most three times in these tests.
const PAST_THE_CURVES: Duration = Duration::from_secs(4);

/// 1 kHz raised by `tenths`, the rest flat as in the simulator's fixture.
fn curve(target: EqualizerTarget, tenths: i16) -> EqualizerCurve {
    EqualizerCurve {
        target,
        tenths: [0, 0, 0, 0, tenths, 0, 0, 0, 0],
    }
}

fn equalizer_query(query: SetupQuery) -> QueryTarget {
    QueryTarget::SetupValues(query)
}

#[tokio::test(start_paused = true)]
async fn every_kind_of_equalizer_curve_is_set_and_kept() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for (target, tenths) in [
        (EqualizerTarget::All, 10),
        (FRONT, 15),
        (EqualizerTarget::Group(CrossoverGroup::Surround), 20),
        (FRONT_LEFT, 25),
        (EqualizerTarget::Channel(KnownChannel::Center), 30),
    ] {
        let wanted = curve(target, tenths);
        let set = Command::SetEqualizerCurve(wanted);
        let first = handle.send(set.clone()).await.expect("confirmed");
        assert!(first.sent, "{target:?}");
        assert_eq!(sent(&receiver).last(), Some(&first.line), "{target:?}");
        let held = handle.snapshot().state.speaker_curves(target);
        let held = held.and_then(|told| told.common());
        assert_eq!(held, Some(wanted.tenths));
        let again = handle.send(set).await.expect("already set");
        assert!(!again.sent, "{target:?}");
    }
}

/// Staged without an end line, the curve of a list never read counted as already set.
#[tokio::test(start_paused = true)]
async fn an_equalizer_curve_never_read_is_not_taken_for_already_set() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_snapshot(&handle, |snapshot| snapshot.capabilities.is_some()).await;
    let raised = Command::SetEqualizerCurve(curve(FRONT_LEFT, 10));
    receiver.set_unanswered(&["SSAEQEAC ?"]);
    let set = handle.send(raised.clone()).await.expect("confirmed");
    assert!(set.sent);
    assert_eq!(sent(&receiver)[sent(&receiver).len() - 2], "SSAEQEAC ?");
    let held = handle
        .snapshot()
        .state
        .equalizer_curve(KnownChannel::FrontLeft);
    assert_eq!(held, None, "a single line is no list");
    // The receiver has it now and says nothing, which is no proof here.
    let unproven = handle.send(raised.clone()).await;
    assert!(
        matches!(unproven, Err(Error::Unconfirmed { .. })),
        "{unproven:?}"
    );
    receiver.set_unanswered(&[]);
    let proven = handle.send(raised).await.expect("read");
    assert!(!proven.sent);
    let held = handle
        .snapshot()
        .state
        .equalizer_curve(KnownChannel::FrontLeft);
    assert_eq!(held, Some(curve(FRONT_LEFT, 10).tenths));
}

/// The new setting is followed by all its curves, twice with the query after it, and the
/// receiver answers in order: the echo of the curve came later than a second.
#[tokio::test(start_paused = true)]
async fn an_equalizer_curve_is_set_right_after_its_speakers() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let each = setup_set(SetupValueKind::EqualizerSpeakers, "EAC");
    let speakers = spawn_send(&handle, each);
    tokio::time::sleep(POLL_INTERVAL).await;
    let set = handle
        .send(Command::SetEqualizerCurve(curve(FRONT_LEFT, 10)))
        .await;
    assert!(set.is_ok_and(|set| set.sent));
    speakers.await.expect("task").expect("confirmed");
    tokio::time::sleep(PAST_THE_CURVES).await;
    let state = handle.snapshot().state;
    assert_eq!(state.equalizer_speakers(), Some(EqualizerSpeakers::Each));
    assert_eq!(
        state.equalizer_curve(KnownChannel::FrontLeft),
        Some(curve(FRONT_LEFT, 10).tenths)
    );
}

/// The receiver tells only the switch itself (X3800H, 2026-12-24).
#[tokio::test(start_paused = true)]
async fn switching_the_graphic_eq_on_delays_no_curve() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle.send(Command::DiracSlot(None)).await.expect("off");
    handle
        .send(Command::SetSoundDetail(SoundDetail::GraphicEq(true)))
        .await
        .expect("on");
    let set = handle
        .send(Command::SetEqualizerCurve(curve(FRONT, 10)))
        .await
        .expect("confirmed");
    assert!(set.latency < CONFIRM_DEADLINE, "{set:?}");
    let held = handle
        .snapshot()
        .state
        .equalizer_curve(KnownChannel::FrontLeft);
    assert_eq!(held, Some(curve(FRONT, 10).tenths));
}

#[tokio::test(start_paused = true)]
async fn the_graphic_eq_read_always_asks_for_the_single_speakers() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for speakers in EqualizerSpeakers::ALL {
        let mode = setup_set(SetupValueKind::EqualizerSpeakers, speakers.token());
        handle.send(mode).await.expect("confirmed");
        let answered = handle.read_graphic_eq().await.expect("read");
        let expected = [
            SetupQuery::EqualizerSpeakers,
            SetupQuery::EqualizerCurvesOfEach,
        ];
        assert_eq!(answered, expected.map(equalizer_query), "{speakers:?}");
        let state = handle.snapshot().state;
        assert_eq!(state.equalizer_speakers(), Some(speakers));
        let all = state.speaker_curves(EqualizerTarget::All).expect("told");
        assert_eq!(all.curves.len(), 27, "{speakers:?}");
    }
}

/// Online, with the curve of every speaker read.
async fn with_curves_read() -> (
    SimulatedReceiver,
    ReceiverHandle,
    broadcast::Receiver<Event>,
) {
    let online = start_online_settled(SimulatorProfile::X3800h).await;
    online.1.read_graphic_eq().await.expect("read");
    tokio::time::sleep(PAST_THE_CURVES).await;
    online
}

async fn set_curve(handle: &ReceiverHandle, target: EqualizerTarget, tenths: i16) -> Confirmation {
    let set = Command::SetEqualizerCurve(curve(target, tenths));
    handle.send(set).await.expect("confirmed")
}

/// The told curves of the speakers in `channels` by their value at 1 kHz.
fn told_curves(handle: &ReceiverHandle, channels: &[KnownChannel]) -> Vec<Option<i16>> {
    let told = handle.snapshot().state;
    let all = told.speaker_curves(EqualizerTarget::All).expect("told");
    let of = |channel: &KnownChannel| all.curves.iter().find(|(told, _)| told == channel);
    channels
        .iter()
        .map(|channel| of(channel).map(|(_, bands)| bands[4]))
        .collect()
}

const FIRST_FOUR: [KnownChannel; 4] = [
    KnownChannel::FrontLeft,
    KnownChannel::FrontRight,
    KnownChannel::Center,
    KnownChannel::SurroundLeft,
];
const EACH_QUERY: &str = "SSAEQEAC ?";

/// The receiver echoes only the line of the set.
#[tokio::test(start_paused = true)]
async fn an_equalizer_set_reaches_its_speakers_with_its_confirmation() {
    let (receiver, handle, _events) = with_curves_read().await;
    let reads = sent_count(&receiver, EACH_QUERY);
    for (target, tenths, expected) in [
        (FRONT, 10, [10, 10, 0, 0]),
        (FRONT_LEFT, 20, [20, 10, 0, 0]),
        (EqualizerTarget::All, 30, [30, 30, 30, 30]),
    ] {
        set_curve(&handle, target, tenths).await;
        let told = told_curves(&handle, &FIRST_FOUR);
        assert_eq!(told, expected.map(Some), "{target:?}");
    }
    tokio::time::sleep(PAST_THE_CURVES).await;
    assert_eq!(sent_count(&receiver, EACH_QUERY), reads, "nothing to ask");
}

/// With only the center raised the line for all still tells flat, as front left is.
#[tokio::test(start_paused = true)]
async fn an_equalizer_set_for_all_goes_out_although_its_line_tells_it() {
    let (_receiver, handle, _events) = with_curves_read().await;
    handle
        .send(Command::Query(equalizer_query(
            SetupQuery::EqualizerCurveOfAll,
        )))
        .await
        .expect("told");
    set_curve(&handle, EqualizerTarget::Channel(KnownChannel::Center), 10).await;
    assert!(set_curve(&handle, EqualizerTarget::All, 0).await.sent);
    assert_eq!(told_curves(&handle, &FIRST_FOUR), [Some(0); 4]);
    let again = set_curve(&handle, EqualizerTarget::All, 0).await;
    assert!(!again.sent, "every speaker has it");
}

/// The curves may be another source's then; the list of single speakers would not confirm the set.
#[tokio::test(start_paused = true)]
async fn an_equalizer_set_already_told_is_asked_about_by_its_own_line() {
    for (target, query) in [(EqualizerTarget::All, "SSAEQALL ?"), (FRONT, "SSAEQLRS ?")] {
        let (receiver, handle, _events) = with_curves_read().await;
        let source = Command::SelectSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::BluRay),
        };
        handle.send(source).await.expect("switched");
        let [before, reads] = [query, EACH_QUERY].map(|query| sent_count(&receiver, query));
        assert!(set_curve(&handle, target, 0).await.sent);
        tokio::time::sleep(SIMULATOR_INTERVAL * 2).await;
        assert_eq!(sent_count(&receiver, query), before + 1, "{target:?}");
        assert_eq!(sent_count(&receiver, EACH_QUERY), reads, "{target:?}");
    }
}

/// A line for all or a pair does not say which speakers have the curve, so another remote's set
/// is followed by one read of them.
#[tokio::test(start_paused = true)]
async fn another_remotes_equalizer_set_is_read_once() {
    use tokio::io::AsyncWriteExt;
    let (receiver, handle, _events) = with_curves_read().await;
    let mut other = tokio::net::TcpStream::connect(receiver.telnet_address())
        .await
        .expect("connected");
    let raised = "500:500:500:500:510:500:500:500:500";
    let lowered = "500:500:500:500:490:500:500:500:500";
    let mut reads = sent_count(&receiver, EACH_QUERY);
    for (set, expected, more) in [
        (format!("SSAEQALLALL {raised}"), [10, 10, 10, 10], 1),
        (format!("SSAEQALLALL {raised}"), [10, 10, 10, 10], 0),
        (format!("SSAEQLRSFRO {lowered}"), [-10, -10, 10, 10], 1),
        // One speaker's line tells its curve itself.
        (format!("SSAEQEACFL {raised}"), [10, -10, 10, 10], 0),
    ] {
        let line = format!("{set}\r");
        other.write_all(line.as_bytes()).await.expect("sent");
        tokio::time::sleep(PAST_THE_CURVES).await;
        let told = told_curves(&handle, &FIRST_FOUR);
        assert_eq!(told, expected.map(Some), "{set}");
        reads += more;
        assert_eq!(sent_count(&receiver, EACH_QUERY), reads, "{set}");
    }
}

/// The receiver takes such a set for every speaker although the line told that curve before.
#[tokio::test(start_paused = true)]
async fn another_remotes_equalizer_set_is_read_when_its_line_told_it_before() {
    use tokio::io::AsyncWriteExt;
    let flat = "500:500:500:500:500:500:500:500:500";
    let cases = [
        (
            SetupQuery::EqualizerCurveOfAll,
            EqualizerTarget::Channel(KnownChannel::Center),
            format!("SSAEQALLALL {flat}"),
            [0, 0, 0, 0],
        ),
        (
            SetupQuery::EqualizerCurves,
            EqualizerTarget::All,
            format!("SSAEQLRSFRO {flat}"),
            [0, 0, 30, 30],
        ),
    ];
    for (query, raised, set, expected) in cases {
        let (receiver, handle, _events) = with_curves_read().await;
        let query = Command::Query(equalizer_query(query));
        handle.send(query).await.expect("told");
        set_curve(&handle, raised, 30).await;
        let mut other = tokio::net::TcpStream::connect(receiver.telnet_address())
            .await
            .expect("connected");
        let line = format!("{set}\r");
        other.write_all(line.as_bytes()).await.expect("sent");
        tokio::time::sleep(PAST_THE_CURVES).await;
        let told = told_curves(&handle, &FIRST_FOUR);
        assert_eq!(told, expected.map(Some), "{set}");
    }
}

/// The query still to be sent brings the curves after the other remote's set.
#[tokio::test(start_paused = true)]
async fn a_queued_read_of_the_equalizer_curves_is_not_doubled() {
    let (receiver, handle, _events) = with_curves_read().await;
    let reads = sent_count(&receiver, EACH_QUERY);
    let each = equalizer_query(SetupQuery::EqualizerCurvesOfEach);
    let queries = [
        QueryTarget::Bass,
        QueryTarget::Treble,
        QueryTarget::Lfe,
        each,
    ];
    let asked = queries.map(|query| spawn_send(&handle, Command::Query(query)));
    tokio::time::sleep(POLL_INTERVAL).await;
    assert_eq!(sent_count(&receiver, EACH_QUERY), reads, "still queued");
    receiver.inject_line("SSAEQALLALL 500:500:500:500:510:500:500:500:500");
    for query in asked {
        query.await.expect("task").expect("answered");
    }
    tokio::time::sleep(PAST_THE_CURVES).await;
    assert_eq!(sent_count(&receiver, EACH_QUERY), reads + 1);
}

/// The wanted curves of the first speakers by their value at 1 kHz, the others flat.
fn wanted_curves(target: EqualizerTarget, first: &[(KnownChannel, i16)]) -> SpeakerCurves {
    let of = |channel| {
        let wanted = first.iter().find(|(wanted, _)| *wanted == channel);
        let tenths = wanted.map_or(0, |(_, tenths)| *tenths);
        (channel, curve(target, tenths).tenths)
    };
    SpeakerCurves {
        target,
        curves: target.channels().into_iter().map(of).collect(),
    }
}

#[tokio::test(start_paused = true)]
async fn different_equalizer_curves_are_set_in_one_call() {
    let (receiver, handle, _events) = with_curves_read().await;
    let mixed = [(KnownChannel::FrontLeft, 20), (KnownChannel::Center, -30)];
    let wanted = wanted_curves(EqualizerTarget::All, &mixed);
    set_curve(&handle, EqualizerTarget::All, 10).await;
    let before = sent(&receiver).len();
    assert_eq!(handle.set_equalizer_curves(&wanted).await, Ok(true));
    let sets: Vec<String> = sent(&receiver)
        .split_off(before)
        .into_iter()
        .filter(|line| line.starts_with("SSAEQ"))
        .collect();
    assert_eq!(
        sets,
        [
            "SSAEQALLALL 500:500:500:500:500:500:500:500:500",
            "SSAEQEACFL 500:500:500:500:520:500:500:500:500",
            "SSAEQEACCEN 500:500:500:500:470:500:500:500:500",
        ]
    );
    let expected = [20, 0, -30, 0].map(Some);
    assert_eq!(told_curves(&handle, &FIRST_FOUR), expected);
    handle.read_graphic_eq().await.expect("read");
    assert_eq!(
        told_curves(&handle, &FIRST_FOUR),
        expected,
        "the receiver's"
    );
    assert_eq!(handle.set_equalizer_curves(&wanted).await, Ok(false));
}

#[tokio::test(start_paused = true)]
async fn the_first_equalizer_set_without_an_answer_ends_the_call() {
    let (receiver, handle, _events) = with_curves_read().await;
    let mixed = [(KnownChannel::FrontLeft, 20), (KnownChannel::Center, -30)];
    let wanted = wanted_curves(EqualizerTarget::All, &mixed);
    let front_left = "SSAEQEACFL 500:500:500:500:520:500:500:500:500";
    receiver.set_unanswered(&[front_left]);
    let cut_short = handle.set_equalizer_curves(&wanted).await;
    let expected = Error::Unconfirmed {
        command: front_left.to_owned(),
    };
    assert_eq!(cut_short, Err(expected));
    assert_eq!(told_curves(&handle, &FIRST_FOUR), [Some(0); 4]);
    let lines = sent(&receiver);
    let last_sent = lines
        .iter()
        .rfind(|line| line.as_str() != RESOLUTION_POLL_QUERY);
    assert_eq!(last_sent.map(String::as_str), Some(front_left));
    receiver.set_unanswered(&[]);
    assert_eq!(handle.set_equalizer_curves(&wanted).await, Ok(true));
}

/// The receiver may keep the curves per source: the rest would land in another source's.
#[tokio::test(start_paused = true)]
async fn a_source_switch_ends_the_equalizer_sets_still_to_come() {
    let (receiver, handle, _events) = with_curves_read().await;
    let mixed = [(KnownChannel::FrontLeft, 20), (KnownChannel::Center, -30)];
    let wanted = wanted_curves(EqualizerTarget::All, &mixed);
    let call = {
        let handle = handle.clone();
        tokio::spawn(async move { handle.set_equalizer_curves(&wanted).await })
    };
    while !sent(&receiver)
        .iter()
        .any(|line| line.starts_with("SSAEQEACFL"))
    {
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    receiver.inject_line("SIBD");
    let ended = call.await.expect("task");
    assert!(matches!(ended, Err(Error::Unconfirmed { .. })), "{ended:?}");
    let reached_the_center = sent(&receiver)
        .iter()
        .any(|line| line.starts_with("SSAEQEACCEN"));
    assert!(!reached_the_center);
}

/// What was known before the read is not passed off as read.
#[tokio::test(start_paused = true)]
async fn the_graphic_eq_read_tells_what_was_left_unanswered() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSGEQSPS ?"]);
    assert_eq!(handle.read_graphic_eq().await.expect("read"), []);
}

/// The X3600H lists the curves in the same form, and the front pair was set there (2027-01-01).
#[tokio::test(start_paused = true)]
async fn the_older_receiver_takes_equalizer_curves() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    let expected = [
        SetupQuery::EqualizerSpeakers,
        SetupQuery::EqualizerCurvesOfEach,
    ];
    let answered = handle.read_graphic_eq().await.expect("read");
    assert_eq!(answered, expected.map(equalizer_query));
    for (target, tenths) in [(EqualizerTarget::All, 10), (FRONT, 15), (FRONT_LEFT, 20)] {
        let wanted = curve(target, tenths);
        let set = handle.send(Command::SetEqualizerCurve(wanted)).await;
        assert!(set.is_ok_and(|set| set.sent), "{target:?}");
        let held = handle.snapshot().state.speaker_curves(target);
        let held = held.and_then(|told| told.common());
        assert_eq!(held, Some(wanted.tenths), "{target:?}");
    }
}

/// Which speakers a curve is for was set on the X3800H only.
#[tokio::test(start_paused = true)]
async fn the_older_receiver_is_not_told_which_speakers_a_curve_is_for() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    let before = sent(&receiver).len();
    let speakers = setup_set(SetupValueKind::EqualizerSpeakers, "ALL");
    let refused = handle.send(speakers).await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    let sets: Vec<String> = sent(&receiver)
        .split_off(before)
        .into_iter()
        .filter(|line| line.starts_with("SS") && !line.ends_with('?'))
        .collect();
    assert_eq!(sets, Vec::<String>::new());
}

/// The one-shot mode of the command-line tool reads nothing by itself.
#[tokio::test(start_paused = true)]
async fn the_device_detail_read_covers_the_setup_values() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    handle.read_device_details().await.expect("read");
    let snapshot = handle.snapshot();
    assert_eq!(
        setup_value(&snapshot, SetupValueKind::TimeZone),
        Some("Europe/Example")
    );
    assert_eq!(
        setup_value(&snapshot, SetupValueKind::AllZoneStereo),
        Some("OFF")
    );
}

/// `MNZST?` is answered with the current sound lines behind it; they hold the value before a
/// change of the user that is still on its way.
#[tokio::test(start_paused = true)]
async fn the_sound_lines_after_all_zone_stereo_confirm_no_pending_set() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["PSBAS 53", "PSLFE 05", "MSDIRECT"]);
    let pending = [
        Command::Bass(3),
        Command::Lfe(-5),
        Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct)),
    ]
    .map(|command| spawn_send(&handle, command));
    receiver.inject_line("PSBAS 51");
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Bass(1))
    })
    .await;
    handle
        .send(Command::Query(QueryTarget::SetupValues(
            SetupQuery::AllZoneStereo,
        )))
        .await
        .expect("answered");
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::Bass(0))
    })
    .await;
    for set in pending {
        let result = set.await.expect("task");
        assert!(
            matches!(result, Err(Error::Unconfirmed { .. })),
            "{result:?}"
        );
    }
}

/// Past the longest wait for an answer.
const REREAD_QUIET: Duration = Duration::from_secs(10);

async fn refresh_setup_values(
    handle: &ReceiverHandle,
    queries: impl IntoIterator<Item = SetupQuery>,
) {
    let queries = queries.into_iter().collect();
    handle.refresh_setup_values(queries).await.expect("running");
}

#[tokio::test(start_paused = true)]
async fn a_change_in_the_receivers_menu_shows_once_the_value_is_read_again() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let screen_saver =
        || setup_value(&handle.snapshot(), SetupValueKind::ScreenSaver).map(str::to_owned);
    let before = screen_saver().expect("told after going online");
    let changed = if before == "ON" { "OFF" } else { "ON" };
    receiver.change_in_setup_menu("SSOSDSCR", changed);
    tokio::time::sleep(REREAD_QUIET).await;
    assert_eq!(screen_saver().as_deref(), Some(before.as_str()), "not told");

    let sent_before = receiver.sent_lines().len();
    refresh_setup_values(&handle, [SetupQuery::OnScreenDisplay]).await;
    tokio::time::sleep(REREAD_QUIET).await;
    assert_eq!(screen_saver().as_deref(), Some(changed));
    let asked: Vec<String> = lines_sent_since(&receiver, sent_before)
        .into_iter()
        .filter(|line| SetupQuery::ALL.iter().any(|query| query.query() == line))
        .collect();
    assert_eq!(asked, [SetupQuery::OnScreenDisplay.query()]);
}

/// The X3600H answers its own spelling of the lip sync query only, and the receiver tells All
/// Zone Stereo by itself.
#[tokio::test(start_paused = true)]
async fn only_queries_the_receiver_answered_are_asked_again() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let sent_before = receiver.sent_lines().len();
    let asked = [
        SetupQuery::AutoLipSync,
        SetupQuery::AutoLipSyncX3600h,
        SetupQuery::AllZoneStereo,
    ];
    refresh_setup_values(&handle, asked).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let sent: Vec<String> = lines_sent_since(&receiver, sent_before)
        .into_iter()
        .filter(|line| asked.iter().any(|query| query.query() == line))
        .collect();
    assert_eq!(sent, [SetupQuery::AutoLipSyncX3600h.query()]);
}

#[tokio::test(start_paused = true)]
async fn what_the_last_connection_answered_does_not_count_for_the_next() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let query = SetupQuery::MenuLanguage;
    receiver.set_unanswered(&[query.query()]);
    receiver.drop_connections();
    wait_until_waiting(&mut events).await;
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let still_answered = SetupQuery::TimeZone;
    let count = |query: SetupQuery| sent_count(&receiver, query.query());
    let before = [count(query), count(still_answered)];
    refresh_setup_values(&handle, [query, still_answered]).await;
    tokio::time::sleep(REREAD_QUIET).await;
    assert_eq!(
        [count(query), count(still_answered)],
        [before[0], before[1] + 1]
    );
}

#[tokio::test(start_paused = true)]
async fn an_unanswered_setup_reread_keeps_the_value_and_overlaps_no_other() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let query = SetupQuery::OnScreenDisplay;
    let before = handle.snapshot().state.setup_values;
    let baseline = sent_count(&receiver, query.query());
    receiver.set_unanswered(&[query.query()]);
    refresh_setup_values(&handle, [query]).await;
    tokio::time::sleep(CONFIRM_DEADLINE / 2).await;
    for _ in 0..10 {
        refresh_setup_values(&handle, [query]).await;
    }
    tokio::time::sleep(CONFIRM_DEADLINE / 2).await;
    assert_eq!(sent_count(&receiver, query.query()), baseline + 1);
    tokio::time::sleep(REREAD_QUIET).await;
    assert_eq!(sent_count(&receiver, query.query()), baseline + 2);
    assert_eq!(handle.snapshot().state.setup_values, before);
}

/// The receiver answered every query of these values in standby (X3800H, 2026-12-20).
#[tokio::test(start_paused = true)]
async fn setup_values_are_read_again_in_standby_too() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let query = SetupQuery::MainVolume;
    let before = sent_count(&receiver, query.query());
    let standby = Command::SystemPower { on: false };
    handle.send(standby).await.expect("switched");
    refresh_setup_values(&handle, [query]).await;
    tokio::time::sleep(REREAD_QUIET).await;
    assert_eq!(sent_count(&receiver, query.query()), before + 1);
}

#[tokio::test(start_paused = true)]
async fn a_user_command_goes_before_the_setup_values_read_again() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(REREAD_QUIET).await;
    let sent_before = receiver.sent_lines().len();
    let queries = [
        SetupQuery::MainVolume,
        SetupQuery::HdmiControl,
        SetupQuery::OnScreenDisplay,
        SetupQuery::TimeZone,
    ];
    refresh_setup_values(&handle, queries).await;
    let mute = Command::Mute {
        zone: Zone::Main,
        muted: true,
    };
    handle.send(mute).await.expect("confirmed");
    tokio::time::sleep(REREAD_QUIET).await;
    let lines = lines_sent_since(&receiver, sent_before);
    let place = |wanted: &str| lines.iter().position(|line| line == wanted).expect(wanted);
    assert!(place("MUON") < place(queries[1].query()), "{lines:?}");
}

fn is_zone2_setting_query(line: &str) -> bool {
    Zone2SettingKind::ALL
        .iter()
        .any(|kind| kind.query() == line)
}

#[tokio::test(start_paused = true)]
async fn zone2_settings_are_read_after_going_online() {
    let (_receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.zone2_settings.auto_standby.is_some()
    })
    .await;
    let settings = handle.snapshot().state.zone2_settings;
    assert_eq!(
        settings,
        Zone2Settings {
            bass: Some(0),
            treble: Some(0),
            front_left: Some(0),
            front_right: Some(0),
            channels: Some(Zone2Channels::Stereo),
            high_pass: Some(false),
            hdmi_audio: Some(Zone2HdmiAudio::Through),
            auto_standby: Some(Zone2AutoStandby::TwoHours),
        }
    );
}

/// `Z2CV?` answers both levels; the round must not ask per channel.
#[tokio::test(start_paused = true)]
async fn zone2_level_query_is_sent_once() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let count = sent(&receiver)
        .iter()
        .filter(|line| line.as_str() == "Z2CV?")
        .count();
    assert_eq!(count, 1);
}

#[tokio::test(start_paused = true)]
async fn zone2_settings_are_queried_after_the_synchronisation_round() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let lines = sent(&receiver);
    let last_round_query = lines
        .iter()
        .rposition(|line| line == LAST_QUERY_OF_THE_ROUND)
        .expect("round sent");
    let first_zone2_query = lines
        .iter()
        .position(|line| is_zone2_setting_query(line))
        .expect("zone 2 settings sent");
    assert!(first_zone2_query > last_round_query, "{lines:?}");
}

#[tokio::test(start_paused = true)]
async fn receiver_without_zone2_setting_answers_stays_online() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3600h).await;
    tokio::time::sleep(CONFIRM_DEADLINE * 2).await;
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.state.zone2_settings, Zone2Settings::default());
    assert_eq!(snapshot.connection, ConnectionState::Online);
    // Every buffered event: a drop and quick reconnect would end `Online` again.
    while let Ok(event) = events.try_recv() {
        assert!(!matches!(event, Event::Connection(_)), "{event:?}");
    }
}

/// Measured 2026-10-25: zone 2 tone and levels are set and echoed while zone 2 is off.
#[tokio::test(start_paused = true)]
async fn zone2_bass_set_is_confirmed_with_zone2_off() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    assert_eq!(handle.snapshot().state.zone2.power, Some(false));
    handle.send(Command::Zone2Bass(2)).await.expect("confirmed");
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.state.zone2_settings.bass, Some(2));
    assert_eq!(snapshot.state.zone2.power, Some(false));
    handle
        .send(Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontRight,
            decibels: -3,
        })
        .await
        .expect("confirmed");
    let settings = handle.snapshot().state.zone2_settings;
    assert_eq!(settings.front_right, Some(-3));
    assert_eq!(settings.front_left, Some(0));
}

/// On a one-zone model every zone 2 query is unsupported; reading the zone 2
/// settings must stay no error, or `read snapshot` fails as a whole.
#[tokio::test(start_paused = true)]
async fn reading_zone2_settings_on_a_single_zone_model_is_no_error() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let one_zone = receiver.device_info().replace(
        "<DeviceZones>2</DeviceZones>",
        "<DeviceZones>1</DeviceZones>",
    );
    receiver.replace_device_info(one_zone);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    assert_eq!(
        handle
            .snapshot()
            .capabilities
            .map(|capabilities| capabilities.zones),
        Some(1)
    );
    handle.read_zone2_settings().await.expect("no error");
    assert!(
        !sent(&receiver)
            .iter()
            .any(|line| is_zone2_setting_query(line)),
        "{:?}",
        sent(&receiver)
    );
}

#[tokio::test(start_paused = true)]
async fn a_single_zone_model_is_not_asked_for_zone_2_setup_values() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let one_zone = receiver.device_info().replace(
        "<DeviceZones>2</DeviceZones>",
        "<DeviceZones>1</DeviceZones>",
    );
    receiver.replace_device_info(one_zone);
    let (handle, _events) = spawn(&receiver);
    wait_for_snapshot(&handle, |snapshot| {
        setup_value(snapshot, SetupValueKind::NetworkControl).is_some()
    })
    .await;
    handle.read_device_details().await.expect("no error");
    let lines = sent(&receiver);
    for query in [SetupQuery::AllZoneStereo, SetupQuery::Zone2Volume] {
        assert!(!lines.iter().any(|line| line == query.query()), "{query:?}");
    }
}

/// Channels in the probe's `SSSDE ?` answer.
const DISTANCE_CHANNELS: usize = 32;

#[tokio::test(start_paused = true)]
async fn speaker_setup_is_read_on_demand() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let layout = handle
        .read_speaker_setup()
        .await
        .expect("read")
        .layout
        .expect("layout");
    assert_eq!(layout.unit, DistanceUnit::Milliseconds);
    assert_eq!(
        layout.channels,
        [
            KnownChannel::FrontLeft,
            KnownChannel::FrontRight,
            KnownChannel::Subwoofer,
            KnownChannel::Subwoofer2,
            KnownChannel::SurroundLeft,
            KnownChannel::SurroundRight,
        ]
    );
    // `SSSDE ?` lists no front wide channels, `SSLEV ?` lists every channel.
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.speaker_setup.distances.len() == DISTANCE_CHANNELS
    })
    .await;
    let setup = handle.snapshot().state.speaker_setup;
    assert_eq!(setup.levels.len(), KnownChannel::ALL.len());
    assert_eq!(
        setup.crossovers.get(&CrossoverGroup::Front),
        Some(&CrossoverSetting::Hertz(80))
    );
    assert_eq!(setup.tactile_transducer.level, Some(0));
    assert_eq!(
        setup
            .distances
            .get(&Channel::Known(KnownChannel::SurroundLeft)),
        Some(&40)
    );
}

/// About 100 lines that are rarely needed: they are read when asked for, not on every connect.
#[tokio::test(start_paused = true)]
async fn speaker_setup_is_not_read_after_going_online() {
    let (receiver, _handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert!(!sent(&receiver).iter().any(|line| line == "SSSDE ?"));
}

#[tokio::test(start_paused = true)]
async fn speaker_setup_without_web_control_has_no_layout() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let read = handle.read_speaker_setup().await.expect("read");
    assert_eq!(read.layout, None);
    wait_for_snapshot(&handle, |snapshot| {
        !snapshot.state.speaker_setup.distances.is_empty()
    })
    .await;
}

/// Longer than a lone `MVMAX 98` is held back.
const PAST_THE_LIMIT_HOLD: Duration = Duration::from_secs(7);

fn saw_volume_limit(events: &mut broadcast::Receiver<Event>, limit: Volume) -> bool {
    let mut seen = false;
    while let Ok(event) = events.try_recv() {
        seen |= event == Event::Changed(Changed::MaximumVolume(limit));
    }
    seen
}

/// Measured 2026-10-25: a crossover set is followed by `MVMAX 98`, then the real limit.
#[tokio::test(start_paused = true)]
async fn crossover_set_does_not_lift_the_volume_limit() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    handle
        .send(Command::Crossover {
            group: CrossoverGroup::Front,
            hertz: 90,
        })
        .await
        .expect("confirmed");
    tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
    assert_eq!(handle.snapshot().state.maximum_volume, before);
}

/// The hold follows the line, so another client's crossover change is covered too.
#[tokio::test(start_paused = true)]
async fn pushed_crossover_line_holds_the_volume_limit() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    receiver.inject_line("SSCFRFRO 090");
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
    receiver.inject_line("MVMAX 98");
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
    assert_eq!(handle.snapshot().state.maximum_volume, before);
}

/// An upscaler set is followed by `MVMAX 98` and the real limit 1.7 s
/// later; only distance and crossover lines held the 98 back.
#[tokio::test(start_paused = true)]
async fn read_value_set_does_not_lift_the_volume_limit() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    handle
        .send(Command::SetDeviceDetail(DeviceDetail::Upscaler(true)))
        .await
        .expect("confirmed");
    tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
    assert_eq!(handle.snapshot().state.maximum_volume, before);
}

fn setup_set(kind: SetupValueKind, value: &str) -> Command {
    Command::SetSetupValue {
        kind,
        value: value.to_owned(),
    }
}

#[tokio::test(start_paused = true)]
async fn a_setup_value_set_is_confirmed_by_its_echo() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let kind = SetupValueKind::OnScreenVolume;
    handle
        .send(setup_set(kind, "TOP"))
        .await
        .expect("confirmed");
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("TOP"));
}

/// The receiver takes some sets without an echo and without the new value.
#[tokio::test(start_paused = true)]
async fn a_setup_value_set_without_echo_keeps_the_old_value() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSLAN ENG"]);
    let kind = SetupValueKind::MenuLanguage;
    let set = handle.send(setup_set(kind, "ENG")).await;
    assert!(matches!(set, Err(Error::Unconfirmed { .. })), "{set:?}");
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("DEU"));
}

/// Changes a value as the receiver's own menu does: no client is told.
async fn change_at_the_receiver(receiver: &SimulatedReceiver, line: &str) {
    use tokio::io::AsyncWriteExt;
    receiver.set_silently_taken(&[line]);
    let mut other_client = tokio::net::TcpStream::connect(receiver.telnet_address())
        .await
        .expect("connect");
    other_client
        .write_all(format!("{line}\r").as_bytes())
        .await
        .expect("send");
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
}

/// The receiver sends no echo for a value it already has, and the app did not know it has it.
#[tokio::test(start_paused = true)]
async fn a_setup_value_changed_at_the_receiver_is_confirmed_when_it_is_set() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let kind = SetupValueKind::MenuLanguage;
    change_at_the_receiver(&receiver, "SSLAN ENG").await;
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("DEU"), "stale");
    let set = handle.send(setup_set(kind, "ENG")).await;
    assert!(set.is_ok(), "{set:?}");
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("ENG"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_setup_value_set_ends_with_the_receivers_own_value() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let kind = SetupValueKind::OnScreenVolume;
    change_at_the_receiver(&receiver, "SSOSDVOL TOP").await;
    receiver.set_unanswered(&["SSOSDVOL OFF"]);
    let set = handle.send(setup_set(kind, "OFF")).await;
    assert!(matches!(set, Err(Error::Unconfirmed { .. })), "{set:?}");
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("TOP"));
}

/// The value held may be out of date: the receiver's menu changes it without a line. Taken for
/// already set, the receiver kept its other value.
#[tokio::test(start_paused = true)]
async fn a_setup_value_held_here_but_changed_at_the_receiver_is_sent() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let kind = SetupValueKind::MenuLanguage;
    change_at_the_receiver(&receiver, "SSLAN ENG").await;
    assert_eq!(setup_value(&handle.snapshot(), kind), Some("DEU"), "stale");
    let set = handle.send(setup_set(kind, "DEU")).await;
    assert!(set.is_ok_and(|set| set.sent));
    let sent = sent(&receiver);
    assert!(sent.ends_with(&["SSLAN DEU".to_owned(), "SSLAN ?".to_owned()]));
}

/// Like a setup value, a source's level is echoed for the playing source only.
#[tokio::test(start_paused = true)]
async fn a_set_followed_by_its_query_is_confirmed_when_the_receiver_has_the_value() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle.read_input_setup().await.expect("read");
    let level = Command::SetSourceLevel {
        source: Source::from_token("AUX2"),
        decibels: 0,
    };
    for set in [setup_set(SetupValueKind::MenuLanguage, "DEU"), level] {
        let confirmation = handle.send(set).await;
        assert!(confirmation.is_ok_and(|confirmation| confirmation.sent));
    }
}

/// All Zone Stereo has no query behind its set, and the receiver tells it by itself.
#[tokio::test(start_paused = true)]
async fn all_zone_stereo_already_reported_is_not_sent() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let set = handle.send(setup_set(SetupValueKind::AllZoneStereo, "OFF"));
    assert!(!set.await.expect("already current").sent);
}

/// Measured 2026-12-19: a lip sync set is followed by its block, `MVMAX 98` and the real limit.
#[tokio::test(start_paused = true)]
async fn lip_sync_set_does_not_lift_the_volume_limit() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    handle
        .send(setup_set(SetupValueKind::AutoLipSync, "OFF"))
        .await
        .expect("confirmed");
    tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
    assert_eq!(handle.snapshot().state.maximum_volume, before);
}

/// Measured 2026-12-20: the HDMI control sets are followed by `MVMAX 98` and the real limit, too.
#[tokio::test(start_paused = true)]
async fn hdmi_control_set_does_not_lift_the_volume_limit() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    for kind in [SetupValueKind::HdmiControl, SetupValueKind::HdmiPowerSaving] {
        handle.send(setup_set(kind, "ON")).await.expect("confirmed");
    }
    tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
    assert_eq!(handle.snapshot().state.maximum_volume, before);
}

#[tokio::test(start_paused = true)]
async fn the_main_volume_limit_moves_the_maximum_volume() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let limit = setup_set(SetupValueKind::VolumeLimit, "70");
    handle.send(limit).await.expect("confirmed");
    assert_eq!(handle.snapshot().state.maximum_volume, Some(volume("70")));
}

/// Another client's set gives no line the core could key on; `MVMAX 98` followed by a real limit
/// must still not show.
#[tokio::test(start_paused = true)]
async fn pushed_wrong_volume_limit_without_setup_line_is_held() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.inject_line("MVMAX 98");
    tokio::time::sleep(Duration::from_millis(1700)).await;
    receiver.inject_line("MVMAX 70");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.maximum_volume == Some(volume("70"))
    })
    .await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
}

/// Measured 2026-12-15 to 2026-12-20 on the X3800H: the real limit came up to 3.5 s after the 98
/// when All Zone Stereo started and up to 5.31 s after it when the main zone was switched on. The
/// volume sent meanwhile passed the real limit.
#[tokio::test(start_paused = true)]
async fn a_real_volume_limit_seconds_after_the_wrong_one_still_bounds_a_set() {
    for gap in [3500, 5310].map(Duration::from_millis) {
        let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
        receiver.inject_line("MVMAX 70");
        wait_for_snapshot(&handle, |snapshot| {
            snapshot.state.maximum_volume == Some(volume("70"))
        })
        .await;
        receiver.inject_line("MVMAX 98");
        tokio::time::sleep(gap).await;
        let above = Command::SetVolume {
            zone: Zone::Main,
            volume: volume("75"),
        };
        let set = handle.send(above).await;
        assert!(matches!(set, Err(Error::OutOfRange(_))), "{gap:?}: {set:?}");
        receiver.inject_line("MVMAX 70");
        tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
        assert!(!saw_volume_limit(&mut events, volume("98")), "{gap:?}");
        assert_eq!(handle.snapshot().state.maximum_volume, Some(volume("70")));
    }
}

/// A receiver whose limit really is 98 reports it alone; it is taken once nothing follows.
#[tokio::test(start_paused = true)]
async fn volume_limit_of_98_alone_is_taken_after_the_hold() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let before = handle.snapshot().state.maximum_volume;
    receiver.inject_line("MVMAX 98");
    tokio::time::sleep(Duration::from_millis(5310)).await;
    assert_eq!(handle.snapshot().state.maximum_volume, before, "held");
    tokio::time::sleep(PAST_THE_LIMIT_HOLD).await;
    assert_eq!(handle.snapshot().state.maximum_volume, Some(volume("98")));
}

#[tokio::test(start_paused = true)]
async fn volume_limit_change_without_setup_line_applies() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.inject_line("MVMAX 70");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.maximum_volume == Some(volume("70"))
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn distance_set_is_confirmed() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle
        .send(Command::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 41,
        })
        .await
        .expect("confirmed");
    let distances = handle.snapshot().state.speaker_setup.distances;
    assert_eq!(
        distances.get(&Channel::Known(KnownChannel::SurroundLeft)),
        Some(&41)
    );
}

#[tokio::test(start_paused = true)]
async fn reading_the_input_setup_queries_every_list_and_the_pages() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let read = handle.read_input_setup().await.expect("read");
    assert_eq!(
        read.answered.len(),
        SOURCE_SETUP_LISTS.len(),
        "every list answered"
    );
    let page = read.page.expect("the X3800H has the Web Control pages");
    assert_eq!(page.sources.len(), 10);
    let aux2 = &handle.snapshot().state.sources["AUX2"];
    assert_eq!(
        aux2.connectors.get(&ConnectorKind::Hdmi),
        Some(&Connector::Hdmi(6))
    );
    assert_eq!(aux2.level, Some(0));
    assert_eq!(aux2.input_mode, Some(SourceInputMode::Auto));
}

/// Without the pages (older model, Web Control unreachable) the Telnet values still count.
#[tokio::test(start_paused = true)]
async fn without_the_pages_the_input_setup_is_read_from_telnet_alone() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3600h).await;
    let read = handle.read_input_setup().await.expect("read");
    assert_eq!(read.page, None);
}

/// A list the receiver leaves unanswered is not reported as read: its values are the ones known
/// before.
#[tokio::test(start_paused = true)]
async fn an_unanswered_list_is_not_reported_as_read() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSSLV ?", "SSLEV ?"]);
    let inputs = handle.read_input_setup().await.expect("read");
    assert!(inputs.answered.contains(&QueryTarget::SourceNames));
    assert!(!inputs.answered.contains(&QueryTarget::SourceLevels));
    let speakers = handle.read_speaker_setup().await.expect("read");
    let distances = QueryTarget::SpeakerSetup(SpeakerSetupKind::Distances);
    let levels = QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels);
    assert!(speakers.answered.contains(&distances));
    assert!(!speakers.answered.contains(&levels));
}

#[tokio::test(start_paused = true)]
async fn input_defaults_go_out_as_the_receivers_own_request() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle
        .set_input_defaults(InputDefaults::Names)
        .await
        .expect("sent");
    assert_eq!(
        receiver.input_set_requests(),
        ["type=3&data=%3CSetDefaults%3E%3C%2FSetDefaults%3E"]
    );
}

/// A reset confirmed after Telnet dropped went out over HTTP although the receiver was shown
/// unreachable.
#[tokio::test(start_paused = true)]
async fn input_defaults_are_not_sent_while_the_receiver_is_not_online() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.drop_connections();
    wait_for(
        &mut events,
        |event| matches!(event, Event::Connection(state) if *state != ConnectionState::Online),
    )
    .await;
    assert!(
        handle
            .set_input_defaults(InputDefaults::Names)
            .await
            .is_err()
    );
    assert!(receiver.input_set_requests().is_empty());
}

/// A reset waiting behind Telnet reads went out over HTTP once Telnet dropped: the dropped
/// queue freed its turn while the receiver was no longer online.
#[tokio::test(start_paused = true)]
async fn a_queued_reset_is_not_sent_after_the_connection_dropped() {
    const ADMITTED_WAIT: Duration = Duration::from_millis(110);
    const QUEUE_STEP: Duration = Duration::from_millis(1);
    for defaults in [InputDefaults::Names, InputDefaults::Assignment] {
        let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
        receiver.set_answering(false);
        let sent_before = receiver.sent_lines().len();
        let reader = handle.clone();
        let reads = tokio::spawn(async move { reader.read_input_setup().await });
        while receiver.sent_lines().len() == sent_before {
            tokio::time::sleep(QUEUE_STEP).await;
        }
        let resetter = handle.clone();
        let reset = tokio::spawn(async move { resetter.set_input_defaults(defaults).await });
        tokio::time::sleep(ADMITTED_WAIT).await;
        assert!(!reset.is_finished(), "{defaults:?} waits behind the reads");
        assert!(receiver.input_set_requests().is_empty());
        receiver.drop_connections();
        let outcome = reset.await.expect("reset task");
        assert!(outcome.is_err(), "{defaults:?}: {outcome:?}");
        assert!(
            receiver.input_set_requests().is_empty(),
            "{defaults:?}: {:?}",
            receiver.input_set_requests()
        );
        let _ = reads.await;
    }
}

/// The receiver echoes a level set only for the playing source (2026-12-11), so a level set
/// for another source ended unconfirmed although the receiver took it.
#[tokio::test(start_paused = true)]
async fn a_level_set_for_a_source_not_playing_is_confirmed() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let aux2 = Source::from_token("AUX2");
    handle
        .send(Command::SetSourceLevel {
            source: aux2,
            decibels: 3,
        })
        .await
        .expect("confirmed");
    assert_eq!(handle.snapshot().state.sources["AUX2"].level, Some(3));
}

/// Each list query was confirmed by its first line, so a read could return
/// while ~0.4 s of the list were still on the way and the CLI printed `unknown`.
#[tokio::test(start_paused = true)]
async fn speaker_setup_read_returns_with_every_list_complete() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle.read_speaker_setup().await.expect("read");
    let setup = handle.snapshot().state.speaker_setup;
    assert_eq!(setup.levels.len(), KnownChannel::ALL.len());
    assert_eq!(setup.distances.len(), DISTANCE_CHANNELS);
    assert_eq!(setup.crossovers.len(), CrossoverGroup::ALL.len());
    assert_eq!(setup.tactile_transducer.low_pass, Some(80));
}

/// The hold also dropped the real limit that follows `MVMAX 98`.
#[tokio::test(start_paused = true)]
async fn volume_limit_after_the_wrong_one_is_taken() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.inject_line("SSCFRFRO 090");
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
    receiver.inject_line("MVMAX 98");
    tokio::time::sleep(SIMULATOR_INTERVAL).await;
    receiver.inject_line("MVMAX 70");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.maximum_volume == Some(volume("70"))
    })
    .await;
}

/// Device check 2026-10-25: sets 0.1 s apart produced one `MVMAX 98` and one real limit; the next
/// setup line re-armed the window and the real limit was skipped too.
#[tokio::test(start_paused = true)]
async fn quick_setup_changes_keep_the_real_volume_limit() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    for line in [
        "SSSDESL 0041",
        "SSCFRFRO 090",
        "MVMAX 98",
        "SSCFRFRO 080",
        "MVMAX 70",
    ] {
        receiver.inject_line(line);
        tokio::time::sleep(SIMULATOR_INTERVAL).await;
    }
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.maximum_volume == Some(volume("70"))
    })
    .await;
    assert!(!saw_volume_limit(&mut events, volume("98")));
}

/// Detail queries gated by capabilities are read once Deviceinfo recovers.
#[tokio::test(start_paused = true)]
async fn recovered_device_info_reads_the_zone2_settings() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.set_http_available(true);
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.zone2_settings.channels.is_some()
    })
    .await;
}

/// Every read made after going online that needs HTTP is made
/// again once HTTP is back, not only the zone 2 settings.
#[tokio::test(start_paused = true)]
async fn recovered_http_repeats_every_read_after_going_online() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_http_available(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    // The reads must have failed first, or recovery proves nothing.
    let refused_first = async {
        loop {
            let refused = receiver.http_refused_paths();
            let app_commands = refused
                .iter()
                .filter(|path| path.contains("AppCommand0300"))
                .count();
            // Speaker map and Audyssey fail at Web Control detection already; services and
            // availability each send one AppCommand0300 request.
            let web_control = refused
                .iter()
                .filter(|path| path.starts_with("/ajax/"))
                .count();
            if web_control >= 2 && app_commands >= 2 {
                return;
            }
            tokio::time::sleep(CONFIRM_DEADLINE).await;
        }
    };
    tokio::time::timeout(EVENT_DEADLINE, refused_first)
        .await
        .expect("the HTTP reads after going online were tried and refused");
    receiver.set_http_available(true);
    wait_for_snapshot(&handle, |snapshot| {
        let state = &snapshot.state;
        state.zone2_settings.channels.is_some()
            && state.speaker_map.is_some()
            && state.audio.audyssey_calibrated.is_some()
            && state.device.services.airplay.is_some()
            && availability_was_read(state)
    })
    .await;
}

/// Probe 2026-11-15: the receiver takes Graphic EQ only without room correction. With a Dirac
/// slot active it ignores the set and AppCommand0300 offers `eqenable` with control 0; with
/// Dirac off it echoes the set and offers it with control 2.
#[tokio::test(start_paused = true)]
async fn graphic_eq_is_taken_only_without_room_correction() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let on = Command::SetSoundDetail(SoundDetail::GraphicEq(true));
    let ignored = handle.send(on.clone()).await;
    assert!(
        matches!(ignored, Err(Error::Unconfirmed { .. })),
        "{ignored:?}"
    );
    let with_dirac = handle
        .read_sound_detail_availability()
        .await
        .expect("availability");
    assert_eq!(
        with_dirac.get(&SoundDetailKind::GraphicEq),
        Some(&Availability::NotAvailable)
    );
    handle
        .send(Command::DiracSlot(None))
        .await
        .expect("Dirac off");
    let taken = handle.send(on).await;
    assert!(taken.is_ok(), "{taken:?}");
    let without_dirac = handle
        .read_sound_detail_availability()
        .await
        .expect("availability");
    assert_eq!(
        without_dirac.get(&SoundDetailKind::GraphicEq),
        Some(&Availability::Available)
    );
}

/// The Dirac lines sent since `from`, in order.
fn dirac_lines_sent(receiver: &SimulatedReceiver, from: usize) -> Vec<String> {
    receiver.sent_lines()[from..]
        .iter()
        .map(|(_, line)| line.clone())
        .filter(|line| line.starts_with("PSDIRAC"))
        .collect()
}

/// Probes 2026-12-13 on the X3800H, whose filters had lost their calibration validity: a slot
/// set while another is active is echoed and then dropped to Off, and from Off the receiver takes
/// a slot only some of the time, whatever the pause. Switching via Off gains nothing, so a slot
/// is one command.
#[tokio::test(start_paused = true)]
async fn direct_dirac_slot_switch_is_sent_as_one_command() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    assert_eq!(
        handle.snapshot().state.audio.dirac_active_slot,
        Some(Some(2))
    );
    let before = receiver.sent_lines().len();
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(dirac_lines_sent(&receiver, before), ["PSDIRAC 1"]);
}

/// The drop to Off of 2026-12-13 came from filters that had lost their calibration validity;
/// with filters exported anew the receiver switched straight from one slot to the other.
#[tokio::test(start_paused = true)]
async fn a_direct_dirac_slot_switch_with_valid_filters_is_taken() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_dirac_filters_valid(true);
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(result.is_ok(), "{result:?}");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(
        handle.snapshot().state.audio.dirac_active_slot,
        Some(Some(1))
    );
}

/// Probe 2026-12-13 on the X3800H: the receiver echoes the requested slot and drops to Off a
/// moment later. The echo alone is not the receiver taking the slot.
#[tokio::test(start_paused = true)]
async fn a_dirac_slot_echoed_and_then_dropped_to_off_is_unconfirmed() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(handle.snapshot().state.audio.dirac_active_slot, Some(None));
}

/// A receiver was once seen sending `PSDIRAC OFF` 650 ms after the echo, later than the
/// simulator's 225 ms.
#[tokio::test(start_paused = true)]
async fn a_dirac_slot_dropped_to_off_650_milliseconds_after_its_echo_is_unconfirmed() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle
        .send(Command::DiracSlot(None))
        .await
        .expect("Dirac off");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    let late_drop = async {
        tokio::time::sleep(Duration::from_millis(650)).await;
        receiver.inject_line("PSDIRAC OFF");
    };
    let (result, ()) = tokio::join!(handle.send(Command::DiracSlot(Some(1))), late_drop);
    assert!(
        matches!(result, Err(Error::Unconfirmed { .. })),
        "{result:?}"
    );
}

/// A later Off is a change of its own, not a refusal of a slot that was taken.
#[tokio::test(start_paused = true)]
async fn dirac_off_long_after_a_taken_slot_leaves_that_slot_confirmed() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    handle
        .send(Command::DiracSlot(None))
        .await
        .expect("Dirac off");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    let result = handle.send(Command::DiracSlot(Some(1))).await;
    assert!(result.is_ok(), "{result:?}");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    receiver.inject_line("PSDIRAC OFF");
    tokio::time::sleep(CONFIRM_DEADLINE).await;
    assert_eq!(handle.snapshot().state.audio.dirac_active_slot, Some(None));
}

#[tokio::test(start_paused = true)]
async fn dirac_off_and_a_slot_from_off_are_single_commands() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    for (slot, line) in [(None, "PSDIRAC OFF"), (Some(1), "PSDIRAC 1")] {
        let before = receiver.sent_lines().len();
        let result = handle.send(Command::DiracSlot(slot)).await;
        assert!(result.is_ok(), "{result:?}");
        tokio::time::sleep(CONFIRM_DEADLINE).await;
        assert_eq!(handle.snapshot().state.audio.dirac_active_slot, Some(slot));
        assert_eq!(dirac_lines_sent(&receiver, before), [line]);
    }
}

#[tokio::test(start_paused = true)]
async fn receiver_names_are_read_once_after_going_online() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.device.names.main_zone.is_some()
    })
    .await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    let names = handle.snapshot().state.device.names;
    assert_eq!(names.zone(Zone::Main), Some("MAIN ZONE"));
    assert_eq!(names.quick_selects[&2].source.as_deref(), Some("Blu-ray"));
    assert_eq!(receiver.app_command_reads("GetZoneName"), 1);
}

#[tokio::test(start_paused = true)]
async fn a_renamed_zone_reaches_the_snapshot() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.replace_app_command(
        "GetZoneName",
        "<?xml version=\"1.0\" encoding=\"utf-8\" ?>\n<rx>\n<cmd>\n<zone1>Living room </zone1>\n<zone2>Kitchen   </zone2>\n</cmd>\n</rx>\n".to_owned(),
    );
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.device.names.main_zone.is_some()
    })
    .await;
    let names = handle.snapshot().state.device.names;
    assert_eq!(names.custom_zone(Zone::Main), Some("Living room"));
    assert_eq!(names.custom_zone(Zone::Zone2), Some("Kitchen"));
}

#[tokio::test(start_paused = true)]
async fn quick_start_reads_no_receiver_names() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(Duration::from_secs(10)).await;
    assert_eq!(receiver.app_command_reads("GetZoneName"), 0);
    drop(handle);
}

/// A picture change within one source sends nothing and changes no channel (probe 2026-11-15:
/// 4K60 to 1080p60 on the player, no line in 180 s): only asking again finds it.
#[tokio::test(start_paused = true)]
async fn a_picture_change_alone_is_found_by_asking_again() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(PICTURE_SETTLE).await;
    receiver.set_resolution("1080p60", "1080p60");
    wait_for(&mut events, |event| {
        matches!(event, Event::Changed(Changed::InputResolution(resolution)) if resolution == "1080p60")
    })
    .await;
}

fn resolution_queries(receiver: &SimulatedReceiver) -> usize {
    receiver
        .sent_lines()
        .iter()
        .filter(|(_, line)| line == RESOLUTION_POLL_QUERY)
        .count()
}

#[tokio::test(start_paused = true)]
async fn the_resolution_is_not_asked_while_the_main_zone_is_off() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.inject_line("ZMOFF");
    tokio::time::sleep(PICTURE_SETTLE).await;
    let before = resolution_queries(&receiver);
    tokio::time::sleep(PICTURE_SETTLE * 6).await;
    assert_eq!(resolution_queries(&receiver), before);
}

#[tokio::test(start_paused = true)]
async fn quick_start_never_asks_for_the_resolution() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (_handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    tokio::time::sleep(PICTURE_SETTLE * 6).await;
    assert_eq!(resolution_queries(&receiver), 0);
}

/// Black-box mirror of `HDMI_REREAD`: the least gap between two HDMI read rounds.
const HDMI_ROUND_GAP: Duration = Duration::from_secs(2);
/// The first query of every HDMI read round.
const HDMI_ROUND_START: &str = "SSINFMO1INT ?";
/// Long enough for a round whose queries all go unanswered.
const HDMI_QUIET: Duration = Duration::from_secs(20);

/// A field query of the HDMI read round; `SSINFSIGRES ?` is the resolution poll, not the round.
fn is_hdmi_field_query(line: &str) -> bool {
    let signal = line.starts_with("SSINFSIG") && !line.starts_with("SSINFSIGRES");
    line.starts_with("SSINFMO") || signal
}

fn hdmi_field_queries(receiver: &SimulatedReceiver) -> Vec<(Instant, String)> {
    receiver
        .sent_lines()
        .into_iter()
        .filter(|(_, line)| is_hdmi_field_query(line))
        .collect()
}

/// The first `HdmiRead` in `events`; subscribe right before the trigger, or an earlier round's
/// event still in the channel answers.
async fn wait_for_hdmi_read(events: &mut broadcast::Receiver<Event>) {
    wait_for(events, |event| *event == Event::HdmiRead).await;
}

#[tokio::test(start_paused = true)]
async fn hdmi_a_round_runs_after_going_online() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let snapshot = handle.snapshot();
    let hdmi = &snapshot.state.hdmi;
    let one = &hdmi.televisions[&HdmiOutput::One];
    assert_eq!(one.connected, Some(true));
    assert_eq!(one.resolutions.len(), 6);
    assert_eq!(hdmi.televisions[&HdmiOutput::Two].connected, Some(false));
    assert_eq!(hdmi.signal.colour_space.output, Some(ColourSpace::Rgb));
    assert_eq!(snapshot.hdmi_read.offered, HdmiOffered::Offered);
    assert!(!snapshot.hdmi_read.failed);
    assert!(snapshot.hdmi_read.read_at.is_some());
    for line in ["SSHDC ?", "SS48K ?"] {
        assert_eq!(sent_count(&receiver, line), 1, "{line}");
    }
    for line in [
        "SSINFMO2HDR ?",
        "SSINFMO2RES ?",
        "SSINFMO2FEA ?",
        "SSINFMO2MFR ?",
        "SSINFMO ?",
        "SSINFSIG ?",
    ] {
        assert_eq!(sent_count(&receiver, line), 0, "{line}");
    }
    assert_eq!(sent_count(&receiver, "SSINFMO1RES ?"), 1);
}

#[tokio::test(start_paused = true)]
async fn hdmi_a_resolution_change_runs_again() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let mut events = handle.subscribe();
    let before = sent_count(&receiver, "SSINFSIGHDR ?");
    receiver.set_resolution("---", "2160p60");
    receiver.inject_line("SSINFSIGRES O2160p60");
    wait_for_hdmi_read(&mut events).await;
    assert_eq!(sent_count(&receiver, "SSINFSIGHDR ?"), before + 1);

    receiver.inject_line("SSINFSIGRES O2160p60");
    receiver.inject_line("SIBD");
    tokio::time::sleep(PICTURE_SETTLE + HDMI_ROUND_GAP).await;
    assert_eq!(sent_count(&receiver, "SSINFSIGHDR ?"), before + 1);
}

#[tokio::test(start_paused = true)]
async fn hdmi_a_burst_of_triggers_runs_at_most_two_rounds() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(HDMI_ROUND_GAP).await;
    let before = sent_count(&receiver, HDMI_ROUND_START);
    let baseline = hdmi_field_queries(&receiver).len();
    handle.refresh_hdmi_information().await.unwrap();
    while sent_count(&receiver, HDMI_ROUND_START) == before {
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    for _ in 0..10 {
        handle.refresh_hdmi_information().await.unwrap();
    }
    tokio::time::sleep(HDMI_QUIET).await;
    assert_eq!(sent_count(&receiver, HDMI_ROUND_START), before + 2);

    let queries = &hdmi_field_queries(&receiver)[baseline..];
    let second_start = queries
        .iter()
        .rposition(|(_, line)| line == HDMI_ROUND_START)
        .unwrap();
    let gap = queries[second_start].0 - queries[second_start - 1].0;
    assert!(gap >= HDMI_ROUND_GAP, "{gap:?}");
}

#[tokio::test(start_paused = true)]
async fn hdmi_an_unanswered_round_keeps_the_values() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(HDMI_ROUND_GAP).await;
    let mut events = handle.subscribe();
    let before = handle.snapshot();
    receiver.set_hdmi_answering(false);
    handle.refresh_hdmi_information().await.unwrap();
    wait_for_hdmi_read(&mut events).await;
    let failed = handle.snapshot();
    assert_eq!(failed.state.hdmi, before.state.hdmi);
    assert!(failed.hdmi_read.failed);
    assert_eq!(failed.hdmi_read.read_at, before.hdmi_read.read_at);
    assert_eq!(failed.hdmi_read.offered, HdmiOffered::Offered);

    receiver.set_hdmi_answering(true);
    tokio::time::sleep(HDMI_ROUND_GAP).await;
    handle.refresh_hdmi_information().await.unwrap();
    wait_for_hdmi_read(&mut events).await;
    let answered = handle.snapshot();
    assert!(!answered.hdmi_read.failed);
    assert!(answered.hdmi_read.read_at > before.hdmi_read.read_at);
    assert_eq!(answered.state.hdmi, before.state.hdmi);
}

#[tokio::test(start_paused = true)]
async fn hdmi_a_model_without_the_queries_is_not_offered() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3600h).await;
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.hdmi_read.offered, HdmiOffered::NotOffered);
    assert!(!snapshot.hdmi_read.failed);
    let asked = hdmi_field_queries(&receiver).len();
    assert!(asked > 0);

    receiver.set_resolution("---", "2160p60");
    receiver.inject_line("SSINFSIGRES O2160p60");
    handle.refresh_hdmi_information().await.unwrap();
    tokio::time::sleep(HDMI_QUIET).await;
    assert_eq!(hdmi_field_queries(&receiver).len(), asked);

    receiver.drop_connections();
    wait_until_waiting(&mut events).await;
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_hdmi_read(&mut events).await;
    assert!(hdmi_field_queries(&receiver).len() > asked);
    assert_eq!(handle.snapshot().hdmi_read.offered, HdmiOffered::NotOffered);
}

#[tokio::test(start_paused = true)]
async fn hdmi_values_are_cleared_on_reconnect() {
    let (receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.set_hdmi_answering(false);
    receiver.drop_connections();
    wait_until_waiting(&mut events).await;
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_hdmi_read(&mut events).await;
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.state.hdmi, HdmiState::default());
    assert_eq!(
        snapshot.hdmi_read,
        HdmiRead {
            offered: HdmiOffered::NotOffered,
            failed: false,
            read_at: None,
        }
    );
}

#[tokio::test(start_paused = true)]
async fn hdmi_commands_startup_runs_no_round() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let (handle, mut events) = spawn_quick(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    handle.refresh_hdmi_information().await.unwrap();
    tokio::time::sleep(HDMI_QUIET).await;
    assert!(hdmi_field_queries(&receiver).is_empty());
}

#[tokio::test(start_paused = true)]
async fn hdmi_sets_are_confirmed_by_the_list() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let confirmation = handle
        .send(Command::SetSourceHdcp {
            source: Source::from_token("AUX2"),
            setting: HdcpSetting::Hdcp14,
        })
        .await
        .unwrap();
    assert!(confirmation.sent);
    assert_eq!(
        handle.snapshot().state.sources["AUX2"].hdcp,
        Some(HdcpSetting::Hdcp14)
    );
}

/// A round sent in standby could go unanswered and hide the TV for the whole connection; the
/// rounds wait for the main zone, as the resolution poll does.
#[tokio::test(start_paused = true)]
async fn hdmi_rounds_wait_for_the_main_zone() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_standby(true);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    handle.refresh_hdmi_information().await.unwrap();
    tokio::time::sleep(HDMI_QUIET).await;
    assert!(hdmi_field_queries(&receiver).is_empty());
    assert_eq!(handle.snapshot().hdmi_read.offered, HdmiOffered::Unknown);

    receiver.set_standby(false);
    wait_for_hdmi_read(&mut events).await;
    assert_eq!(handle.snapshot().hdmi_read.offered, HdmiOffered::Offered);
    assert_eq!(sent_count(&receiver, HDMI_ROUND_START), 1);
}

/// A Web Control sound mode set waiting behind Telnet reads went out over HTTP once Telnet
/// dropped, as a queued reset did.
#[tokio::test(start_paused = true)]
async fn a_queued_web_sound_mode_set_is_not_sent_after_the_connection_dropped() {
    const ADMITTED_WAIT: Duration = Duration::from_millis(110);
    const QUEUE_STEP: Duration = Duration::from_millis(1);
    let (receiver, handle, _events) = start_with_menu(SimulatorProfile::X3800h).await;
    receiver.set_answering(false);
    let sent_before = receiver.sent_lines().len();
    let reader = handle.clone();
    let reads = tokio::spawn(async move { reader.read_input_setup().await });
    while receiver.sent_lines().len() == sent_before {
        tokio::time::sleep(QUEUE_STEP).await;
    }
    let selector = handle.clone();
    let selection = tokio::spawn(async move {
        selector
            .select_sound_mode_entry(KnownSoundModeCategory::Movie, "Multi In + DSurr")
            .await
    });
    tokio::time::sleep(ADMITTED_WAIT).await;
    assert!(!selection.is_finished(), "waits behind the reads");
    assert_eq!(receiver.web_sound_mode_sets(), 0);
    receiver.drop_connections();
    let _ = selection.await.expect("selection task");
    assert_eq!(receiver.web_sound_mode_sets(), 0);
    let _ = reads.await;
}

fn lines_sent_since(receiver: &SimulatedReceiver, before: usize) -> Vec<String> {
    receiver
        .sent_lines()
        .split_off(before)
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// The receiver answers a menu key with nothing; waiting for a line would hold every press
/// for the whole deadline and then report it as not carried out.
#[tokio::test(start_paused = true)]
async fn menu_keys_resolve_once_written() {
    let (_receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let started = Instant::now();
    let confirmation = handle
        .send(Command::MenuKey(MenuKey::CursorDown))
        .await
        .expect("menu key");
    assert!(confirmation.sent);
    assert_eq!(confirmation.line, "MNCDN");
    assert!(
        started.elapsed() < CONFIRM_DEADLINE,
        "{:?}",
        started.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn the_on_screen_menu_is_read_while_synchronising() {
    let (receiver, handle, _events) = start_online(SimulatorProfile::X3800h).await;
    assert!(
        receiver
            .sent_lines()
            .iter()
            .any(|(_, line)| line == "MNMEN?")
    );
    assert_eq!(handle.snapshot().state.on_screen_menu, Some(false));
}

/// The menu also closes by timeout and from the physical remote, so the app's state may be
/// stale: the set always goes out, and its query settles where the receiver really is.
#[tokio::test(start_paused = true)]
async fn a_setup_menu_set_is_sent_even_when_current() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    assert_eq!(handle.snapshot().state.on_screen_menu, Some(false));
    let before = receiver.sent_lines().len();
    let result = handle.send(Command::OnScreenMenu { open: false }).await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(lines_sent_since(&receiver, before), ["MNMEN OFF", "MNMEN?"]);
}

/// Standby may close the menu without a line.
#[tokio::test(start_paused = true)]
async fn the_on_screen_menu_is_read_when_the_main_zone_switches_on() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    let main_zone = |on| Command::ZonePower {
        zone: Zone::Main,
        on,
    };
    handle.send(main_zone(false)).await.expect("main zone off");
    let before = receiver.sent_lines().len();
    handle.send(main_zone(true)).await.expect("main zone on");
    let deadline = Instant::now() + EVENT_DEADLINE;
    while !lines_sent_since(&receiver, before).contains(&"MNMEN?".to_owned()) {
        assert!(Instant::now() < deadline, "MNMEN? never sent after ZMON");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_on_screen_menu_follows_the_receivers_lines() {
    let (_receiver, handle, mut events) = start_online_settled(SimulatorProfile::X3800h).await;
    let confirmation = handle
        .send(Command::OnScreenMenu { open: true })
        .await
        .expect("menu opens");
    assert!(confirmation.sent);
    wait_for(&mut events, |event| {
        *event == Event::Changed(Changed::OnScreenMenu(true))
    })
    .await;
    handle
        .send(Command::MenuKey(MenuKey::Back))
        .await
        .expect("back key");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.on_screen_menu == Some(false)
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn a_menu_opened_on_the_physical_remote_is_followed() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    receiver.inject_line("MNMEN ON");
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.state.on_screen_menu == Some(true)
    })
    .await;
    let before = receiver.sent_lines().len();
    handle
        .send(Command::Query(QueryTarget::OnScreenMenu))
        .await
        .expect("menu query");
    let deadline = Instant::now() + EVENT_DEADLINE;
    while !lines_sent_since(&receiver, before).contains(&"MNMEN?".to_owned()) {
        assert!(Instant::now() < deadline, "MNMEN? never sent");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    assert_eq!(handle.snapshot().state.on_screen_menu, Some(true));
}

fn television_families(handle: &ReceiverHandle) -> Vec<String> {
    let televisions = handle.snapshot().state.hdmi.televisions;
    let television = televisions.get(&HdmiOutput::One);
    let resolutions = television.map(|television| television.resolutions.clone());
    let resolutions = resolutions.unwrap_or_default().into_iter();
    resolutions.map(|resolution| resolution.family).collect()
}

/// Runs HDMI rounds until the information page was read `reads` times. With the paused clock a
/// request can meet its time limit before the simulator took it; the next round then repeats it.
async fn wait_for_information_page(
    receiver: &SimulatedReceiver,
    handle: &ReceiverHandle,
    reads: usize,
) {
    let (area, kind) = INFORMATION_PAGE;
    for _ in 0..20 {
        if receiver.ajax_reads(area, kind) >= reads {
            break;
        }
        handle.refresh_hdmi_information().await.unwrap();
        tokio::time::sleep(PAGE_WAIT).await;
    }
    tokio::time::sleep(PAGE_WAIT).await;
}

const INFORMATION_PAGE: (&str, &str) = ("general", "12");
/// Past a whole HDMI round with unanswered queries and the page read after it.
const PAGE_WAIT: Duration = Duration::from_secs(60);

/// The X3600H tells the TV and its HDR formats over Telnet but not the resolutions, so the card
/// had no table (2026-12-17). Its page takes 5 s, hence one read per TV.
#[tokio::test(start_paused = true)]
async fn hdmi_resolutions_missing_over_telnet_come_from_the_information_page() {
    let (area, kind) = INFORMATION_PAGE;
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSINFMO1RES ?"]);
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    receiver.replace_ajax_page(area, kind, page.to_owned());
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_information_page(&receiver, &handle, 1).await;
    assert_eq!(
        television_families(&handle),
        ["1080i", "720p", "1080p", "4K"]
    );
    handle.refresh_hdmi_information().await.unwrap();
    tokio::time::sleep(PAGE_WAIT).await;
    assert_eq!(receiver.ajax_reads(area, kind), 1, "the same TV");

    receiver.inject_line("SSINFMO1INT NON");
    receiver.inject_line("SSINFMO1INT HDM");
    wait_for_information_page(&receiver, &handle, 2).await;
    assert_eq!(receiver.ajax_reads(area, kind), 2, "a TV connected again");
}

/// A list begun over Telnet and never ended cut the page's list down to the entries after the
/// one both named.
#[tokio::test(start_paused = true)]
async fn hdmi_a_partial_telnet_list_does_not_cut_the_page_list() {
    let (area, kind) = INFORMATION_PAGE;
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSINFMO1RES ?"]);
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    receiver.replace_ajax_page(area, kind, page.to_owned());
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    receiver.inject_line("SSINFMO1RES 4K24/25/30/50/60");
    wait_for_information_page(&receiver, &handle, 1).await;
    assert_eq!(
        television_families(&handle),
        ["1080i", "720p", "1080p", "4K"]
    );
}

/// The page took the X3600H 5 s, longer than other pages may take; a read that failed all the same
/// is repeated with the next round.
#[tokio::test(start_paused = true)]
async fn hdmi_resolutions_survive_a_slow_and_a_failed_information_page() {
    let (area, kind) = INFORMATION_PAGE;
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    for (delay, reads) in [(6, 1), (40, 2)] {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        receiver.set_unanswered(&["SSINFMO1RES ?"]);
        receiver.replace_ajax_page(area, kind, page.to_owned());
        receiver.delay_ajax_page(area, kind, Duration::from_secs(delay));
        let (handle, mut events) = spawn(&receiver);
        wait_for_connection(&mut events, ConnectionState::Online).await;
        tokio::time::sleep(PAGE_WAIT).await;
        receiver.delay_ajax_page(area, kind, Duration::ZERO);
        handle.refresh_hdmi_information().await.unwrap();
        tokio::time::sleep(PAGE_WAIT).await;
        assert_eq!(television_families(&handle).len(), 4, "{delay} s");
        assert_eq!(receiver.ajax_reads(area, kind), reads, "{delay} s");
    }
}

/// The X3600H page with a second TV on output 2.
fn information_page_with_two_televisions() -> String {
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    let without =
        "<HDMIMonitor2><Interface>---</Interface><HDR>---</HDR><Resolutions/></HDMIMonitor2>";
    let second = "<HDMIMonitor2><Interface>HDMI</Interface><HDR>---</HDR><Resolutions>\
        <Value>720p:50/60Hz</Value><Value>1080p:50/60Hz</Value></Resolutions></HDMIMonitor2>";
    assert!(page.contains(without));
    page.replace(without, second)
}

/// The page was read once for the first TV; a TV plugged into the second output later never got
/// its resolutions.
#[tokio::test(start_paused = true)]
async fn hdmi_a_second_tv_gets_its_resolutions_from_the_page() {
    let (area, kind) = INFORMATION_PAGE;
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSINFMO1RES ?", "SSINFMO2RES ?"]);
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    receiver.replace_ajax_page(area, kind, page.to_owned());
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_information_page(&receiver, &handle, 1).await;
    assert_eq!(television_families(&handle).len(), 4);

    receiver.replace_ajax_page(area, kind, information_page_with_two_televisions());
    receiver.inject_line("SSINFMO2INT HDM");
    wait_for_information_page(&receiver, &handle, 2).await;
    assert_eq!(receiver.ajax_reads(area, kind), 2, "read for the second TV");
    let televisions = handle.snapshot().state.hdmi.televisions;
    let second = televisions.get(&HdmiOutput::Two).expect("second TV");
    let families: Vec<&str> = second
        .resolutions
        .iter()
        .map(|resolution| resolution.family.as_str())
        .collect();
    assert_eq!(families, ["720p", "1080p"]);
}

/// The page asked for one TV arrived after it was unplugged and another took its output: the
/// second TV showed the first one's resolutions.
#[tokio::test(start_paused = true)]
async fn hdmi_a_late_page_for_an_unplugged_tv_does_not_describe_the_next() {
    const PAGE_DELAY: Duration = Duration::from_secs(10);
    let (area, kind) = INFORMATION_PAGE;
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSINFMO1RES ?"]);
    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    receiver.replace_ajax_page(area, kind, page.to_owned());
    receiver.delay_ajax_page(area, kind, PAGE_DELAY);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    let deadline = Instant::now() + PAGE_WAIT;
    while receiver.ajax_arrivals(area, kind) == 0 {
        assert!(Instant::now() < deadline, "the page was never asked for");
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    receiver.inject_line("SSINFMO1INT NON");
    receiver.inject_line("SSINFMO1INT HDM");
    wait_for_snapshot(&handle, |snapshot| {
        let television = snapshot.state.hdmi.televisions.get(&HdmiOutput::One);
        television.is_some_and(|television| television.connected == Some(true))
    })
    .await;
    while receiver.ajax_reads(area, kind) == 0 {
        assert!(Instant::now() < deadline, "the page never answered");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    tokio::time::sleep(POLL_INTERVAL).await;

    assert_eq!(
        receiver.ajax_arrivals(area, kind),
        1,
        "no read for the next TV yet"
    );
    assert!(
        television_families(&handle).is_empty(),
        "{:?}",
        television_families(&handle)
    );
}

/// A later page listed nothing for the second TV; it kept the list an earlier page had given.
#[tokio::test(start_paused = true)]
async fn hdmi_a_page_without_a_list_for_a_connected_tv_empties_it() {
    let (area, kind) = INFORMATION_PAGE;
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SSINFMO1RES ?", "SSINFMO2RES ?"]);
    receiver.inject_line("SSINFMO2INT HDM");
    receiver.replace_ajax_page(area, kind, information_page_with_two_televisions());
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_information_page(&receiver, &handle, 1).await;
    let second_resolutions = |handle: &ReceiverHandle| {
        let televisions = handle.snapshot().state.hdmi.televisions;
        let second = televisions.get(&HdmiOutput::Two).cloned();
        second.map(|television| television.resolutions.len())
    };
    assert_eq!(second_resolutions(&handle), Some(2));

    let page = include_str!("../../denon-protocol/tests/fixtures/http/ajax_general_12_x3600h.xml");
    receiver.replace_ajax_page(area, kind, page.to_owned());
    receiver.inject_line("SSINFMO1INT NON");
    receiver.inject_line("SSINFMO1INT HDM");
    wait_for_information_page(&receiver, &handle, 2).await;

    assert_eq!(receiver.ajax_reads(area, kind), 2);
    assert_eq!(second_resolutions(&handle), Some(0));
}

#[tokio::test(start_paused = true)]
async fn hdmi_a_model_that_lists_the_resolutions_needs_no_page() {
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(PAGE_WAIT).await;
    assert!(!television_families(&handle).is_empty());
    let (area, kind) = INFORMATION_PAGE;
    assert_eq!(receiver.ajax_reads(area, kind), 0);
}

/// Every field asked again and again would keep each round incomplete on a model that lacks one
/// (X3600H), so it is left out for a while and then tried once more.
#[tokio::test(start_paused = true)]
async fn hdmi_a_field_never_answered_is_left_out_and_tried_again_later() {
    const SILENT: &str = "SSINFMO1FEA ?";
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&[SILENT]);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    for _ in 0..6 {
        handle.refresh_hdmi_information().await.unwrap();
        tokio::time::sleep(HDMI_ROUND_GAP + Duration::from_secs(8)).await;
    }
    assert_eq!(sent_count(&receiver, SILENT), 3);
    let read = handle.snapshot().hdmi_read;
    assert!(!read.failed && read.read_at.is_some(), "{read:?}");

    receiver.set_unanswered(&[]);
    tokio::time::sleep(Duration::from_secs(6 * 60)).await;
    handle.refresh_hdmi_information().await.unwrap();
    tokio::time::sleep(HDMI_ROUND_GAP + Duration::from_secs(8)).await;
    assert_eq!(sent_count(&receiver, SILENT), 4);
    let televisions = handle.snapshot().state.hdmi.televisions;
    assert!(!televisions[&HdmiOutput::One].features.is_empty());
}

/// Left out, such a field would keep its old value under a new reading time.
#[tokio::test(start_paused = true)]
async fn hdmi_a_field_that_answered_before_is_always_asked() {
    const FIELD: &str = "SSINFMO1FEA ?";
    let (receiver, handle, _events) = start_online_settled(SimulatorProfile::X3800h).await;
    tokio::time::sleep(Duration::from_secs(20)).await;
    receiver.set_unanswered(&[FIELD]);
    let before = sent_count(&receiver, FIELD);
    for _ in 0..5 {
        handle.refresh_hdmi_information().await.unwrap();
        tokio::time::sleep(HDMI_ROUND_GAP + Duration::from_secs(8)).await;
    }
    assert!(sent_count(&receiver, FIELD) >= before + 5);
    assert!(handle.snapshot().hdmi_read.failed);
}

/// The receiver may have been busy or its television off when the first round got no answer.
#[tokio::test(start_paused = true)]
async fn hdmi_queries_without_any_answer_are_tried_again_later() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_hdmi_answering(false);
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    wait_for_snapshot(&handle, |snapshot| {
        snapshot.hdmi_read.offered == HdmiOffered::NotOffered
    })
    .await;
    receiver.set_hdmi_answering(true);
    tokio::time::sleep(Duration::from_secs(11 * 60)).await;
    assert_eq!(handle.snapshot().hdmi_read.offered, HdmiOffered::Offered);
}

/// The web server of an X3600H stopped answering while everything else went on (2026-12-17).
#[tokio::test(start_paused = true)]
async fn a_hung_web_server_is_left_alone_and_tried_again_later() {
    const HANGS: Duration = Duration::from_secs(60);
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    // Digits that cannot be read, so the speaker map needs the web.
    receiver.change_in_setup_menu("OPINFASP", "12021100000000000000000000000003");
    for (area, kind) in [("info", "2"), ("audio", "9")] {
        receiver.delay_ajax_page(area, kind, HANGS);
    }
    let (handle, mut events) = spawn(&receiver);
    wait_for_connection(&mut events, ConnectionState::Online).await;
    for count in 0..10 {
        let digit = count % 2 + 1;
        receiver.inject_line(&format!("OPINFASP {digit}2021100000000000000000000000003"));
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
    assert!(receiver.ajax_reads("info", "2") <= 3);
    assert_eq!(handle.snapshot().state.speaker_map, None);

    for (area, kind) in [("info", "2"), ("audio", "9")] {
        receiver.delay_ajax_page(area, kind, Duration::ZERO);
    }
    receiver.inject_line("OPINFASP 22021100000000000000000000000003");
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(
        handle.snapshot().state.speaker_map,
        None,
        "still left alone"
    );
    assert!(handle.read_speaker_map().await.is_ok(), "asked by a person");
    for _ in 0..180 {
        if handle.snapshot().state.speaker_map.is_some() {
            return;
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
    panic!("not read again by itself");
}

/// The older Web Control (X3600H, HTTPS on 10443) has none of the print pages, and asking it for
/// pages it does not know hung its web server (2026-12-17).
#[tokio::test(start_paused = true)]
async fn only_the_newer_web_control_offers_all_settings() {
    for (profile, offered) in [
        (SimulatorProfile::X3800h, true),
        (SimulatorProfile::X3600h, false),
    ] {
        let (receiver, handle, _events) = start_online_settled(profile).await;
        let offered_now = handle.snapshot().state.device.offers_setup_overview;
        assert_eq!(offered_now, Some(offered), "{profile:?}");
        let (area, kind) = OverviewArea::Audio.page();
        let read = handle.read_overview(OverviewArea::Audio).await;
        assert_eq!(read.is_ok(), offered, "{profile:?}");
        assert_eq!(
            receiver.ajax_reads(area, &kind.to_string()),
            usize::from(offered)
        );
    }
}
