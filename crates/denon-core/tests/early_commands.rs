//! Volume, mute, power and source before the first round of queries has ended, against the
//! simulator on tokio's paused clock.

use std::time::Duration;

use denon_core::{
    Command, Confirmation, ConnectionState, DeviceConfiguration, Error, Event, KnownSource,
    QuietRefusal, Receiver, ReceiverHandle, SimulatedReceiver, SimulatorProfile, Snapshot, Source,
    Startup, Volume, Zone,
};
use tokio::time::Instant;

const DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(5);
/// How often a slider hands on a new value while it is dragged.
const DRAG_INTERVAL: Duration = Duration::from_millis(100);
/// The connection is given up when the first round alone takes longer than ten seconds.
const LONGEST_FIRST_ROUND: Duration = Duration::from_secs(8);
/// The picture settles three seconds after a source change; the regular read comes after ten.
const PICTURE_SETTLE: Duration = Duration::from_secs(5);

fn device(receiver: &SimulatedReceiver) -> DeviceConfiguration {
    DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    }
}

async fn connect() -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    (receiver, handle)
}

async fn wait_for(handle: &ReceiverHandle, wanted: impl Fn(&Snapshot) -> bool) {
    let deadline = Instant::now() + DEADLINE;
    while !wanted(&handle.snapshot()) {
        assert!(Instant::now() < deadline, "snapshot never matched");
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The main zone is read, the round still runs.
async fn connect_until_main_zone_is_read() -> (SimulatedReceiver, ReceiverHandle) {
    let (receiver, handle) = connect().await;
    wait_for(&handle, |snapshot| {
        snapshot.takes_basic_commands(Zone::Main)
    })
    .await;
    assert_eq!(handle.snapshot().connection, ConnectionState::Synchronising);
    (receiver, handle)
}

fn volume(decibels: f32) -> Command {
    Command::SetVolume {
        zone: Zone::Main,
        volume: Volume::from_decibels(decibels).expect("valid volume"),
    }
}

fn is_not_online(result: &Result<Confirmation, Error>) -> bool {
    matches!(result, Err(Error::Connection(_)))
}

#[tokio::test(start_paused = true)]
async fn volume_is_set_before_the_first_round_ends() {
    let (_receiver, handle) = connect_until_main_zone_is_read().await;
    let result = handle.send(volume(-40.5)).await;
    assert!(result.is_ok(), "{result:?}");
    let snapshot = handle.snapshot();
    assert_eq!(snapshot.connection, ConnectionState::Synchronising);
    let told = snapshot.state.main.volume.map(Volume::decibels);
    assert_eq!(told, Some(-40.5));
}

#[tokio::test(start_paused = true)]
async fn mute_and_source_are_set_before_the_first_round_ends() {
    let (_receiver, handle) = connect_until_main_zone_is_read().await;
    let muted = Command::Mute {
        zone: Zone::Main,
        muted: true,
    };
    let source = Source::Known(KnownSource::Tuner);
    let select = Command::SelectSource {
        zone: Zone::Main,
        source: source.clone(),
    };
    let (muted, selected) = tokio::join!(handle.send(muted), handle.send(select));
    assert!(muted.is_ok(), "{muted:?}");
    assert!(selected.is_ok(), "{selected:?}");
    wait_for(&handle, |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    let main = handle.snapshot().state.main;
    assert_eq!(main.muted, Some(true));
    assert_eq!(main.source, Some(source));
}

#[tokio::test(start_paused = true)]
async fn other_commands_still_wait_for_the_first_round() {
    let (_receiver, handle) = connect_until_main_zone_is_read().await;
    let sleep = Command::Sleep {
        zone: Zone::Main,
        minutes: None,
    };
    let result = handle.send(sleep).await;
    assert!(is_not_online(&result), "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn a_zone_not_read_yet_refuses_early_commands() {
    let (_receiver, handle) = connect_until_main_zone_is_read().await;
    assert!(!handle.snapshot().takes_basic_commands(Zone::Zone2));
    let result = handle
        .send(Command::Mute {
            zone: Zone::Zone2,
            muted: true,
        })
        .await;
    assert!(is_not_online(&result), "{result:?}");
}

/// Commands go out before queries, so a drag once would have kept the round from ending and the
/// connection would have been given up.
#[tokio::test(start_paused = true)]
async fn dragging_the_volume_does_not_starve_the_first_round() {
    let (receiver, handle) = connect().await;
    let started = Instant::now();
    wait_for(&handle, |snapshot| {
        snapshot.takes_basic_commands(Zone::Main)
    })
    .await;
    let mut events = handle.subscribe();
    let mut step = 0_u8;
    while handle.snapshot().connection == ConnectionState::Synchronising {
        let sender = handle.clone();
        let decibels = -60.0 + f32::from(step % 40) * 0.5;
        tokio::spawn(async move { sender.send(volume(decibels)).await });
        step += 1;
        tokio::time::sleep(DRAG_INTERVAL).await;
    }
    assert_eq!(handle.snapshot().connection, ConnectionState::Online);
    let took = started.elapsed();
    assert!(took < LONGEST_FIRST_ROUND, "{took:?}");
    assert_eq!(receiver.lost_commands(), 0);
    while let Ok(event) = events.try_recv() {
        let lost = matches!(event, Event::Connection(ConnectionState::Waiting { .. }));
        assert!(!lost, "{event:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_early_command_is_answered_when_the_connection_drops() {
    let (receiver, handle) = connect_until_main_zone_is_read().await;
    receiver.set_answering(false);
    let sender = handle.clone();
    let sent = tokio::spawn(async move { sender.send(volume(-41.0)).await });
    tokio::time::sleep(POLL_INTERVAL).await;
    receiver.drop_connections();
    let result = tokio::time::timeout(DEADLINE, sent)
        .await
        .expect("answered")
        .expect("no panic");
    assert!(result.is_err(), "{result:?}");
}

#[tokio::test(start_paused = true)]
async fn the_quiet_limit_holds_before_the_first_round_ends() {
    let (receiver, handle) = connect_until_main_zone_is_read().await;
    let result = handle.send(volume(3.0)).await;
    assert_eq!(
        result,
        Err(Error::QuietLimit(QuietRefusal::AboveQuiet)),
        "{result:?}"
    );
    let raised = receiver.sent_lines().iter().any(|(_, line)| line == "MV83");
    assert!(!raised);
}

async fn wait_until_online(handle: &ReceiverHandle) {
    wait_for(handle, |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
}

/// The round had asked for the signal already, and the receiver tells neither value by itself.
#[tokio::test(start_paused = true)]
async fn a_source_set_during_the_first_round_rereads_layout_and_resolution() {
    let (receiver, handle) = connect_until_main_zone_is_read().await;
    wait_for(&handle, |snapshot| {
        let signal = &snapshot.state.signal;
        signal.channel_layout.is_some() && signal.output_resolution.is_some()
    })
    .await;
    assert_eq!(handle.snapshot().connection, ConnectionState::Synchronising);
    let select = Command::SelectSource {
        zone: Zone::Main,
        source: Source::Known(KnownSource::BluRay),
    };
    handle.send(select).await.expect("source set");
    receiver.set_channel_layout("2/0/.0");
    receiver.set_resolution("4K24", "4K24");
    wait_until_online(&handle).await;
    tokio::time::sleep(PICTURE_SETTLE).await;
    let signal = handle.snapshot().state.signal;
    assert_eq!(signal.channel_layout.as_deref(), Some("2/0/.0"));
    assert_eq!(signal.output_resolution.as_deref(), Some("4K24"));
}

/// Standby may close the on-screen menu without a line, and switching on brings a new picture.
#[tokio::test(start_paused = true)]
async fn switching_on_during_the_first_round_rereads_the_menu() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_standby(true);
    let handle = Receiver::spawn_with_ports(device(&receiver), receiver.device_ports());
    wait_for(&handle, |snapshot| {
        snapshot.state.on_screen_menu.is_some()
            && snapshot.takes_basic_commands(Zone::Main)
            && snapshot.connection == ConnectionState::Synchronising
    })
    .await;
    let asked = |receiver: &SimulatedReceiver| {
        let lines = receiver.sent_lines();
        lines.iter().filter(|(_, line)| line == "MNMEN?").count()
    };
    let before = asked(&receiver);
    let on = Command::ZonePower {
        zone: Zone::Main,
        on: true,
    };
    handle.send(on).await.expect("switched on");
    wait_until_online(&handle).await;
    tokio::time::sleep(PICTURE_SETTLE).await;
    assert_eq!(asked(&receiver), before + 1);
}

#[tokio::test(start_paused = true)]
async fn zone_2_is_switched_on_before_the_first_round_ends() {
    let (_receiver, handle) = connect().await;
    wait_for(&handle, |snapshot| {
        snapshot.takes_basic_commands(Zone::Zone2)
    })
    .await;
    assert_eq!(handle.snapshot().connection, ConnectionState::Synchronising);
    let on = Command::ZonePower {
        zone: Zone::Zone2,
        on: true,
    };
    let result = handle.send(on).await;
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(handle.snapshot().state.zone2.power, Some(true));
}

#[tokio::test(start_paused = true)]
async fn a_volume_step_goes_out_before_the_first_round_ends() {
    let (_receiver, handle) = connect_until_main_zone_is_read().await;
    let before = handle.snapshot().state.main.volume.map(Volume::decibels);
    let up = Command::StepVolume {
        zone: Zone::Main,
        up: true,
    };
    let result = handle.send(up).await;
    assert!(result.is_ok(), "{result:?}");
    let after = handle.snapshot().state.main.volume.map(Volume::decibels);
    assert_eq!(after, before.map(|decibels| decibels + 0.5));
}

/// A source asked for and then switched off again must not wake the zone later.
#[tokio::test(start_paused = true)]
async fn switching_off_drops_an_early_source_that_still_waits() {
    let (receiver, handle) = connect_until_main_zone_is_read().await;
    let select = handle.send(Command::SelectSource {
        zone: Zone::Main,
        source: Source::Known(KnownSource::Tuner),
    });
    let off = handle.send(Command::ZonePower {
        zone: Zone::Main,
        on: false,
    });
    let (selected, switched_off) = tokio::join!(select, off);
    assert_eq!(selected, Err(Error::Superseded));
    assert!(switched_off.is_ok(), "{switched_off:?}");
    let lines = receiver.sent_lines();
    assert!(!lines.iter().any(|(_, line)| line == "SITUNER"));
}

/// Values of the connection before say nothing about this one.
#[tokio::test(start_paused = true)]
async fn a_new_connection_reads_the_zone_before_it_takes_commands() {
    let (receiver, handle) = connect().await;
    wait_until_online(&handle).await;
    receiver.drop_connections();
    wait_for(&handle, |snapshot| {
        snapshot.connection == ConnectionState::Synchronising
    })
    .await;
    assert!(!handle.snapshot().takes_basic_commands(Zone::Main));
}

/// The device info comes over HTTP and can take a second or more; nothing about the volume needs it.
#[tokio::test(start_paused = true)]
async fn the_volume_is_asked_before_the_device_info_is_read() {
    let (receiver, handle) = connect().await;
    wait_until_online(&handle).await;
    let lines: Vec<String> = receiver
        .sent_lines()
        .into_iter()
        .map(|(_, line)| line)
        .collect();
    let first_of_the_round = lines.iter().position(|line| line == "SSINFFRM ?");
    for query in ["ZM?", "MV?"] {
        let asked = lines.iter().position(|line| line == query);
        assert!(asked.is_some() && asked < first_of_the_round, "{lines:?}");
    }
}

/// How long a real receiver can take to tell its model.
const SLOW_DEVICE_INFO: Duration = Duration::from_millis(2_500);
/// Needs no model, in the order a person looks for it.
const ASKED_AHEAD: [&str; 5] = ["ZM?", "MV?", "MU?", "SI?", "MS?"];

async fn connect_with_slow_device_info(
    startup: Startup,
    profile: SimulatorProfile,
) -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(profile).await;
    receiver.delay_device_info(SLOW_DEVICE_INFO);
    let ports = receiver.device_ports();
    let handle = Receiver::spawn_with_ports_and_startup(device(&receiver), ports, startup);
    (receiver, handle)
}

fn lines(receiver: &SimulatedReceiver) -> Vec<String> {
    let sent = receiver.sent_lines().into_iter();
    sent.map(|(_, line)| line).collect()
}

#[tokio::test(start_paused = true)]
async fn the_early_startup_tells_source_mute_and_sound_mode_before_the_model_is_known() {
    for profile in [SimulatorProfile::X3800h, SimulatorProfile::X3600h] {
        let (receiver, handle) = connect_with_slow_device_info(Startup::FullEarly, profile).await;
        wait_for(&handle, |snapshot| {
            let state = &snapshot.state;
            let main = &state.main;
            let is_heard = main.power.is_some() && main.volume.is_some() && main.muted.is_some();
            is_heard && main.source.is_some() && state.audio.sound_mode.is_some()
        })
        .await;
        assert!(handle.snapshot().capabilities.is_none());
        assert_eq!(lines(&receiver), ASKED_AHEAD);
    }
}

#[tokio::test(start_paused = true)]
async fn the_volume_display_is_told_before_the_model_is_known() {
    let (_receiver, handle) =
        connect_with_slow_device_info(Startup::FullEarly, SimulatorProfile::X3800h).await;
    wait_for(&handle, |snapshot| {
        snapshot.state.main.volume_display.is_some()
    })
    .await;
    assert!(handle.snapshot().capabilities.is_none());
}

#[tokio::test(start_paused = true)]
async fn what_was_asked_ahead_is_not_asked_again_in_the_first_round() {
    let (receiver, handle) =
        connect_with_slow_device_info(Startup::FullEarly, SimulatorProfile::X3800h).await;
    wait_for(&handle, |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    let asked = lines(&receiver);
    for query in ASKED_AHEAD {
        let count = asked.iter().filter(|line| *line == query).count();
        assert_eq!(count, 1, "{query}");
    }
}

/// The round waits for the answer, or it would end without it.
#[tokio::test(start_paused = true)]
async fn the_first_round_asks_again_for_what_stayed_unanswered_ahead() {
    let (receiver, handle) =
        connect_with_slow_device_info(Startup::FullEarly, SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SI?"]);
    wait_for(&handle, |snapshot| {
        snapshot.state.audio.sound_mode.is_some()
    })
    .await;
    // Past the deadline of the unanswered question, before the round begins.
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    receiver.set_unanswered(&[]);
    assert!(handle.snapshot().capabilities.is_none());
    wait_for(&handle, |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    assert!(handle.snapshot().state.main.source.is_some());
}

/// The desktop program and the command line wait for the model, as ever.
#[tokio::test(start_paused = true)]
async fn the_full_startup_asks_for_power_and_volume_only_before_the_model_is_known() {
    let (receiver, handle) =
        connect_with_slow_device_info(Startup::Full, SimulatorProfile::X3800h).await;
    tokio::time::sleep(SLOW_DEVICE_INFO / 2).await;
    assert_eq!(lines(&receiver), ["ZM?", "MV?"]);
    wait_for(&handle, |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    let round = ["SSINFFRM ?", "PW?", "ZM?", "MV?", "MU?", "SI?", "MS?"];
    assert_eq!(lines(&receiver)[2..9], round);
}
