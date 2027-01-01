//! What other commands may do while a source request waits for a quick select recall or while All
//! Zone Stereo starts, against the simulator on tokio's paused clock.

use std::time::Duration;

use denon_core::{
    ChannelLevel, Command, Confirmation, ConnectionState, DeviceConfiguration, DeviceDetail, Error,
    Event, KnownSoundMode, KnownSource, PlaybackCommand, QuietRefusal, Receiver, ReceiverHandle,
    SetupValue, SetupValueKind, SimulatedReceiver, SimulatorProfile, SoundDetail, SoundMode,
    Source, SpeakerPreset, Startup, Volume, Zone,
};
use tokio::task::JoinHandle;

/// Past the reads that follow going online.
const ONLINE_READS: Duration = Duration::from_secs(40);
/// Long enough for a command to be on its way before the test acts.
const IN_FLIGHT: Duration = Duration::from_millis(300);
/// Well below the two seconds a recall takes, so nothing waited for it.
const AT_ONCE: Duration = Duration::from_millis(800);
const SOURCE_SETTLE: Duration = Duration::from_secs(8);
const SLOT: u8 = 3;

type Sent = JoinHandle<Result<Confirmation, Error>>;

async fn start() -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    let mut events = handle.subscribe();
    while events.recv().await != Ok(Event::Connection(ConnectionState::Online)) {}
    tokio::time::sleep(ONLINE_READS).await;
    (receiver, handle)
}

async fn send_in_background(handle: &ReceiverHandle, command: Command) -> Sent {
    let handle = handle.clone();
    let sent = tokio::spawn(async move { handle.send(command).await });
    tokio::time::sleep(IN_FLIGHT).await;
    sent
}

/// Leaves a value read before the set no time to arrive.
async fn send_soon(handle: &ReceiverHandle, command: Command) -> Sent {
    let handle = handle.clone();
    let sent = tokio::spawn(async move { handle.send(command).await });
    tokio::time::sleep(Duration::from_millis(50)).await;
    sent
}

/// A step up sent while a recall runs is refused without loud permission; the ordering tests
/// give it.
async fn send_loud_in_background(handle: &ReceiverHandle, command: Command) -> Sent {
    let handle = handle.clone();
    let sent = tokio::spawn(async move { handle.send_allowing_loud(command).await });
    tokio::time::sleep(IN_FLIGHT).await;
    sent
}

fn power(zone: Zone, on: bool) -> Command {
    Command::ZonePower { zone, on }
}

fn source(zone: Zone, source: KnownSource) -> Command {
    Command::SelectSource {
        zone,
        source: Source::Known(source),
    }
}

/// A recall runs on `zone` and a source request waits behind it.
async fn hold_source(handle: &ReceiverHandle, zone: Zone) -> Sent {
    send_in_background(handle, Command::QuickSelectRecall { zone, slot: SLOT }).await;
    send_in_background(handle, source(zone, KnownSource::Tuner)).await
}

fn position(receiver: &SimulatedReceiver, wanted: &str) -> Option<usize> {
    receiver
        .sent_lines()
        .iter()
        .position(|(_, line)| line == wanted)
}

/// The held source went out after the zone was switched off and switched zone 2 on again.
#[tokio::test(start_paused = true)]
async fn switching_a_zone_off_drops_its_held_source() {
    for (zone, off, source_line) in [
        (Zone::Main, power(Zone::Main, false), "SITUNER"),
        (Zone::Zone2, power(Zone::Zone2, false), "Z2TUNER"),
        (Zone::Zone2, Command::SystemPower { on: false }, "Z2TUNER"),
    ] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        let held = hold_source(&handle, zone).await;
        handle.send(off.clone()).await.expect("off");
        let dropped = tokio::time::timeout(AT_ONCE, held).await;
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(position(&receiver, source_line), None, "{off:?}");
        let state = handle.snapshot().state;
        let is_on = match zone {
            Zone::Main => state.main.power,
            Zone::Zone2 => state.zone2.power,
        };
        assert_eq!(is_on, Some(false), "{off:?}");
        let answer = dropped.expect("answered when dropped").expect("task");
        assert!(answer.is_err(), "{answer:?}");
    }
}

/// What belongs to the held source went out after the source itself was dropped, to the source
/// the recall had chosen.
#[tokio::test(start_paused = true)]
async fn switching_off_drops_what_waited_for_the_held_source() {
    for off in [power(Zone::Main, false), Command::SystemPower { on: false }] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        let held = hold_source(&handle, Zone::Main).await;
        let before = receiver.sent_lines().len();
        let mut waiting = vec![held];
        for command in [
            Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct)),
            Command::DiracSlot(None),
            Command::SubwooferLevel {
                index: 1,
                level: ChannelLevel::from_decibels(1.0).expect("a level"),
            },
            Command::SetSoundDetail(SoundDetail::BassSync(3)),
            Command::SetDeviceDetail(DeviceDetail::Upscaler(false)),
        ] {
            waiting.push(send_in_background(&handle, command).await);
        }
        let mute = Command::Mute {
            zone: Zone::Zone2,
            muted: true,
        };
        handle.send(mute).await.expect("independent");
        handle.send(off.clone()).await.expect("off");
        for sent in waiting {
            let answer = sent.await.expect("task");
            assert_eq!(answer, Err(Error::Superseded), "{off:?}");
        }
        tokio::time::sleep(SOURCE_SETTLE).await;
        let sent: Vec<String> = receiver.sent_lines()[before..]
            .iter()
            .map(|(_, line)| line.clone())
            .filter(|line| !line.ends_with('?'))
            .collect();
        let off_line = match off {
            Command::SystemPower { .. } => "PWSTANDBY",
            _ => "ZMOFF",
        };
        assert_eq!(sent, ["Z2MUON", off_line]);
    }
}

/// The app knows of zone 2 only that it is on, and of the main zone not its source; the queries
/// for both sources stay unanswered.
async fn start_without_sources() -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    receiver.set_unanswered(&["SI?", "Z2?"]);
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let ports = receiver.device_ports();
    let handle = Receiver::spawn_with_ports_and_startup(device, ports, Startup::Commands);
    let mut events = handle.subscribe();
    while events.recv().await != Ok(Event::Connection(ConnectionState::Online)) {}
    receiver.inject_line("Z2ON");
    tokio::time::sleep(IN_FLIGHT).await;
    let state = handle.snapshot().state;
    assert_eq!((&state.main.source, &state.zone2.source), (&None, &None));
    assert_eq!(state.zone2.power, Some(true));
    (receiver, handle)
}

/// A source whose current value is unknown is read before the set. Switched off meanwhile, the
/// zone was switched on again by the source, for zone 2 at once: the echo of the power-off
/// answered the read.
#[tokio::test(start_paused = true)]
async fn switching_off_supersedes_a_source_still_reading_its_value() {
    for (zone, off, source_line) in [
        (Zone::Main, power(Zone::Main, false), "SITUNER"),
        (Zone::Main, Command::SystemPower { on: false }, "SITUNER"),
        (Zone::Zone2, power(Zone::Zone2, false), "Z2TUNER"),
        (Zone::Zone2, Command::SystemPower { on: false }, "Z2TUNER"),
    ] {
        let (receiver, handle) = start_without_sources().await;
        let reading = send_in_background(&handle, source(zone, KnownSource::Tuner)).await;
        handle.send(off.clone()).await.expect("off");
        let answer = reading.await.expect("task");
        assert_eq!(answer, Err(Error::Superseded), "{zone:?} {off:?}");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(position(&receiver, source_line), None, "{zone:?} {off:?}");
    }
}

/// The quick select asked for before the power-off went out after it.
#[tokio::test(start_paused = true)]
async fn switching_a_zone_off_drops_a_quick_select_queued_before() {
    for (zone, off, recall_line) in [
        (Zone::Main, power(Zone::Main, false), "MSQUICK1"),
        (Zone::Main, Command::SystemPower { on: false }, "MSQUICK1"),
        (Zone::Zone2, power(Zone::Zone2, false), "Z2QUICK1"),
    ] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        hold_source(&handle, zone).await;
        let recall = Command::QuickSelectRecall { zone, slot: 1 };
        let queued = send_in_background(&handle, recall).await;
        handle.send(off.clone()).await.expect("off");
        let answer = queued.await.expect("task");
        assert_eq!(answer, Err(Error::Superseded), "{zone:?} {off:?}");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(position(&receiver, recall_line), None, "{zone:?} {off:?}");
    }
}

/// The sound mode chosen for a source still read its value when switching off dropped that
/// source, and went out alone.
#[tokio::test(start_paused = true)]
async fn switching_off_drops_a_sound_mode_still_reading_its_value_with_its_source() {
    for source_is_known in [false, true] {
        let (receiver, handle) = start_without_sources().await;
        receiver.set_unanswered(&["SI?", "Z2?", "MS?"]);
        if source_is_known {
            receiver.inject_line("SIBD");
            tokio::time::sleep(IN_FLIGHT).await;
        }
        let recall = Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: SLOT,
        };
        let handle_of_recall = handle.clone();
        tokio::spawn(async move { handle_of_recall.send(recall).await });
        tokio::time::sleep(Duration::from_millis(50)).await;
        let held = send_soon(&handle, source(Zone::Main, KnownSource::Tuner)).await;
        let mode = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
        let reading = send_soon(&handle, mode).await;
        handle.send(power(Zone::Main, false)).await.expect("off");
        for sent in [held, reading] {
            let answer = sent.await.expect("task");
            assert_eq!(answer, Err(Error::Superseded), "{source_is_known}");
        }
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(position(&receiver, "MSDIRECT"), None, "{source_is_known}");
    }
}

/// Without a source dropped before it, the sound mode is still meant.
#[tokio::test(start_paused = true)]
async fn switching_off_keeps_a_sound_mode_still_reading_its_value_without_a_source() {
    let (receiver, handle) = start_without_sources().await;
    receiver.set_unanswered(&["SI?", "Z2?", "MS?"]);
    let earlier = send_in_background(&handle, source(Zone::Main, KnownSource::Tuner)).await;
    handle.send(power(Zone::Main, false)).await.expect("off");
    assert_eq!(earlier.await.expect("task"), Err(Error::Superseded));
    handle.send(power(Zone::Main, true)).await.expect("on");
    let mode = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
    let reading = send_soon(&handle, mode).await;
    handle.send(power(Zone::Main, false)).await.expect("off");
    assert_ne!(reading.await.expect("task"), Err(Error::Superseded));
    assert!(position(&receiver, "MSDIRECT").is_some());
}

/// Chosen after the power-off, the source is meant.
#[tokio::test(start_paused = true)]
async fn a_source_asked_for_after_switching_off_is_sent() {
    let (receiver, handle) = start_without_sources().await;
    let off = power(Zone::Zone2, false);
    handle.send(off).await.expect("off");
    let later = handle.send(source(Zone::Zone2, KnownSource::Tuner)).await;
    assert_ne!(later, Err(Error::Superseded));
    assert!(position(&receiver, "Z2TUNER").is_some());
}

/// The other zone's source is still meant.
#[tokio::test(start_paused = true)]
async fn switching_a_zone_off_keeps_the_other_zones_source_still_reading() {
    let (receiver, handle) = start_without_sources().await;
    let reading = send_in_background(&handle, source(Zone::Main, KnownSource::Tuner)).await;
    let off = power(Zone::Zone2, false);
    handle.send(off).await.expect("off");
    let answer = reading.await.expect("task");
    assert_ne!(answer, Err(Error::Superseded));
    assert!(position(&receiver, "SITUNER").is_some());
}

/// Switching one zone off leaves the source the other zone waits for.
#[tokio::test(start_paused = true)]
async fn switching_a_zone_off_keeps_the_other_zones_held_source() {
    let (receiver, handle) = start().await;
    handle.send(power(Zone::Zone2, true)).await.expect("on");
    let held = hold_source(&handle, Zone::Main).await;
    handle.send(power(Zone::Zone2, false)).await.expect("off");
    held.await.expect("task").expect("source");
    assert!(position(&receiver, "SITUNER").is_some());
}

/// Each source keeps its own sound mode and Dirac slot, so sent before the held source they
/// landed on the source the recall chose.
#[tokio::test(start_paused = true)]
async fn sound_mode_and_dirac_wait_behind_a_held_source() {
    let (receiver, handle) = start().await;
    let held = hold_source(&handle, Zone::Main).await;
    let mode = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
    let mode = send_in_background(&handle, mode).await;
    let dirac = send_in_background(&handle, Command::DiracSlot(None)).await;
    for sent in [held, mode, dirac] {
        sent.await.expect("task").expect("confirmed");
    }
    let source_at = position(&receiver, "SITUNER").expect("source sent");
    for line in ["MSDIRECT", "PSDIRAC OFF"] {
        let at = position(&receiver, line);
        assert!(at.is_some_and(|at| at > source_at), "{line}: {at:?}");
    }
}

/// Zone 2 was reported off while its source, which switches it on, was on its way: switching
/// it off was taken for done already.
#[tokio::test(start_paused = true)]
async fn switching_zone2_off_is_sent_while_its_source_switches_it_on() {
    let (receiver, handle) = start().await;
    let switch = send_in_background(&handle, source(Zone::Zone2, KnownSource::Tuner)).await;
    handle.send(power(Zone::Zone2, false)).await.expect("off");
    assert!(position(&receiver, "Z2OFF").is_some());
    switch.await.expect("task").expect("source");
}

/// The mode the old source plays in says nothing about the one after the switch.
#[tokio::test(start_paused = true)]
async fn the_current_sound_mode_is_sent_again_during_a_source_switch() {
    let (receiver, handle) = start().await;
    let direct = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
    handle.send(direct.clone()).await.expect("direct");
    let switch = send_in_background(&handle, source(Zone::Main, KnownSource::Tuner)).await;
    let mode = handle.send(direct).await;
    assert!(mode.is_ok(), "{mode:?}");
    let lines = receiver.sent_lines();
    let sets = lines.iter().filter(|(_, line)| line == "MSDIRECT");
    assert_eq!(sets.count(), 2);
    switch.await.expect("task").expect("source");
}

#[tokio::test(start_paused = true)]
async fn heos_does_not_wait_for_a_held_source() {
    let (_receiver, handle) = start().await;
    handle.send(power(Zone::Zone2, true)).await.expect("on");
    let network = source(Zone::Main, KnownSource::Network);
    handle.send(network).await.expect("network");
    tokio::time::sleep(SOURCE_SETTLE).await;
    let held = hold_source(&handle, Zone::Zone2).await;
    let pause = handle.control_playback(PlaybackCommand::Pause);
    let paused = tokio::time::timeout(AT_ONCE, pause).await;
    assert_eq!(paused, Ok(Ok(())), "waited for the held source");
    held.await.expect("task").expect("source");
}

fn volume(zone: Zone) -> Command {
    Command::SetVolume {
        zone,
        volume: Volume::from_decibels(-35.0).expect("volume"),
    }
}

/// A recall waiting behind the held source sets the volume of its zone too: sent before it, the
/// volume asked for later was overwritten. Mute and the other zone's volume stay free.
#[tokio::test(start_paused = true)]
async fn a_volume_waits_behind_a_held_quick_select() {
    for (step, line) in [
        (volume(Zone::Main), "MV45"),
        (
            Command::StepVolume {
                zone: Zone::Main,
                up: true,
            },
            "MVUP",
        ),
    ] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        let held = hold_source(&handle, Zone::Main).await;
        let recall = Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: 2,
        };
        let recall = send_in_background(&handle, recall).await;
        let mut sent = vec![held, recall];
        sent.push(send_loud_in_background(&handle, step.clone()).await);
        let mute = Command::Mute {
            zone: Zone::Main,
            muted: true,
        };
        sent.push(send_in_background(&handle, mute).await);
        sent.push(send_in_background(&handle, volume(Zone::Zone2)).await);
        for answer in sent {
            answer.await.expect("task").expect("confirmed");
        }
        let recall_at = position(&receiver, "MSQUICK2").expect("recall sent");
        let at = position(&receiver, line);
        assert!(at.is_some_and(|at| at > recall_at), "{step:?}: {at:?}");
        for free in ["MUON", "Z245"] {
            let at = position(&receiver, free);
            assert!(at.is_some_and(|at| at < recall_at), "{free}: {at:?}");
        }
    }
}

/// A zone 2 source switches zone 2 on and may bring its power-on volume.
#[tokio::test(start_paused = true)]
async fn a_zone2_volume_waits_behind_a_held_zone2_source() {
    let (receiver, handle) = start().await;
    handle.send(power(Zone::Zone2, true)).await.expect("on");
    let held = hold_source(&handle, Zone::Zone2).await;
    let set = send_in_background(&handle, volume(Zone::Zone2)).await;
    let mute = Command::Mute {
        zone: Zone::Zone2,
        muted: true,
    };
    let mute = send_in_background(&handle, mute).await;
    for answer in [held, set, mute] {
        answer.await.expect("task").expect("confirmed");
    }
    let source_at = position(&receiver, "Z2TUNER").expect("source sent");
    let at = position(&receiver, "Z245");
    assert!(at.is_some_and(|at| at > source_at), "{at:?}");
    let mute_at = position(&receiver, "Z2MUON");
    assert!(mute_at.is_some_and(|at| at < source_at), "{mute_at:?}");
}

fn step(zone: Zone, up: bool) -> Command {
    Command::StepVolume { zone, up }
}

/// The receiver reports `line` as if turned at the receiver; returns once the snapshot holds it.
async fn report_volume(
    receiver: &SimulatedReceiver,
    handle: &ReceiverHandle,
    line: &str,
    zone: Zone,
    decibels: f32,
) {
    let mut events = handle.subscribe();
    receiver.inject_line(line);
    let reported = Volume::from_decibels(decibels).expect("volume");
    loop {
        let state = handle.snapshot().state;
        let volume = match zone {
            Zone::Main => state.main.volume,
            Zone::Zone2 => state.zone2.volume,
        };
        if volume == Some(reported) {
            return;
        }
        events.recv().await.expect("events");
    }
}

/// A recall restores the slot's stored volume, which the simulator leaves out, so the test
/// reports it. A step up approved against the volume before the recall could pass 0 dB.
#[tokio::test(start_paused = true)]
async fn a_step_up_after_a_quick_select_recall_does_not_pass_zero_without_loud() {
    for (zone, before, before_decibels, recalled, up_line) in [
        (Zone::Main, "MV60", -20.0, "MV80", "MVUP"),
        (Zone::Zone2, "Z279", -1.0, "Z280", "Z2UP"),
    ] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        report_volume(&receiver, &handle, before, zone, before_decibels).await;
        let recall = Command::QuickSelectRecall { zone, slot: 2 };
        let recall = send_in_background(&handle, recall).await;
        let stepped = send_in_background(&handle, step(zone, true)).await;
        recall.await.expect("task").expect("recalled");
        report_volume(&receiver, &handle, recalled, zone, 0.0).await;
        let answer = stepped.await.expect("task");
        let unknown = Err(Error::QuietLimit(QuietRefusal::UnknownVolume));
        assert_eq!(answer, unknown, "{zone:?}");
        assert_eq!(position(&receiver, up_line), None, "{zone:?}");
    }
}

/// The volume the receiver reports when the step is due decides, not the one it was asked at.
#[tokio::test(start_paused = true)]
async fn a_volume_above_zero_is_refused_at_send_time_without_loud() {
    for (zone, at_zero, up_line, down_line) in [
        (Zone::Main, "MV80", "MVUP", "MVDOWN"),
        (Zone::Zone2, "Z280", "Z2UP", "Z2DOWN"),
    ] {
        let (receiver, handle) = start().await;
        handle.send(power(Zone::Zone2, true)).await.expect("on");
        report_volume(&receiver, &handle, at_zero, zone, 0.0).await;
        let up = handle.send(step(zone, true)).await;
        let from_zero = QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 };
        assert_eq!(up, Err(Error::QuietLimit(from_zero)), "{zone:?}");
        assert_eq!(position(&receiver, up_line), None, "{zone:?}");
        // The simulator leaves zone 2 steps unanswered; that the line went out is what counts.
        let down = handle.send(step(zone, false)).await;
        assert!(
            !matches!(down, Err(Error::QuietLimit(_))),
            "{zone:?}: {down:?}"
        );
        assert!(position(&receiver, down_line).is_some(), "{zone:?}");
    }
    let (receiver, handle) = start().await;
    let loud = Command::SetVolume {
        zone: Zone::Main,
        volume: Volume::from_decibels(1.0).expect("volume"),
    };
    let set = handle.send(loud).await;
    assert_eq!(set, Err(Error::QuietLimit(QuietRefusal::AboveQuiet)));
    assert_eq!(position(&receiver, "MV81"), None);
}

/// Loud permission lets a step up pass 0 dB and go out while a recall runs.
#[tokio::test(start_paused = true)]
async fn a_step_up_with_loud_passes_zero_during_a_recall() {
    let (receiver, handle) = start().await;
    report_volume(&receiver, &handle, "MV80", Zone::Main, 0.0).await;
    let recall = Command::QuickSelectRecall {
        zone: Zone::Main,
        slot: 2,
    };
    let recall = send_in_background(&handle, recall).await;
    let stepped = send_loud_in_background(&handle, step(Zone::Main, true)).await;
    recall.await.expect("task").expect("recalled");
    stepped.await.expect("task").expect("stepped");
    assert!(position(&receiver, "MVUP").is_some());
    let quiet_step = handle.send(step(Zone::Main, true)).await;
    assert_eq!(
        quiet_step,
        Err(Error::QuietLimit(QuietRefusal::StepWouldPassQuiet {
            from_decibels: 0.5
        }))
    );
}

/// Past the second in which a recall's other values usually follow its echo, and short of the
/// three seconds its volume counts as unknown.
const LATE_VOLUME: Duration = Duration::from_millis(1500);
/// Past those three seconds.
const NO_VOLUME_FOLLOWS: Duration = Duration::from_millis(3100);
const UNKNOWN_VOLUME: Error = Error::QuietLimit(QuietRefusal::UnknownVolume);

/// A zone with a volume reported well below 0 dB and how the tests name it on the wire.
struct QuietZone {
    zone: Zone,
    up_line: &'static str,
    /// Volume lines with the level they report.
    before: (&'static str, f32),
    lower: (&'static str, f32),
    zero: &'static str,
}

const QUIET_ZONES: [QuietZone; 2] = [
    QuietZone {
        zone: Zone::Main,
        up_line: "MVUP",
        before: ("MV60", -20.0),
        lower: ("MV50", -30.0),
        zero: "MV80",
    },
    QuietZone {
        zone: Zone::Zone2,
        up_line: "Z2UP",
        before: ("Z260", -20.0),
        lower: ("Z250", -30.0),
        zero: "Z280",
    },
];

/// Online with zone 2 on and the volume of `quiet` reported.
async fn start_quiet(quiet: &QuietZone) -> (SimulatedReceiver, ReceiverHandle) {
    let (receiver, handle) = start().await;
    handle.send(power(Zone::Zone2, true)).await.expect("on");
    let (line, decibels) = quiet.before;
    report_volume(&receiver, &handle, line, quiet.zone, decibels).await;
    (receiver, handle)
}

async fn recall(handle: &ReceiverHandle, zone: Zone) {
    let recall = Command::QuickSelectRecall { zone, slot: 2 };
    handle.send(recall).await.expect("recalled");
}

/// The recall's volume line came late or got lost: a second after the echo the volume from
/// before the recall counted again, and a step up from it could pass 0 dB.
#[tokio::test(start_paused = true)]
async fn a_step_up_is_refused_until_the_recalled_volume_is_reported() {
    for quiet in &QUIET_ZONES {
        let zone = quiet.zone;
        let (receiver, handle) = start_quiet(quiet).await;
        recall(&handle, zone).await;
        tokio::time::sleep(LATE_VOLUME).await;
        let answer = handle.send(step(zone, true)).await;
        assert_eq!(answer, Err(UNKNOWN_VOLUME), "{zone:?}");
        assert_eq!(position(&receiver, quiet.up_line), None, "{zone:?}");
    }
}

/// Any report ends the uncertainty, also one that repeats the level known before.
#[tokio::test(start_paused = true)]
async fn a_volume_reported_after_a_recall_decides_about_a_step_up() {
    for quiet in &QUIET_ZONES {
        let zone = quiet.zone;
        for (line, _) in [quiet.before, quiet.lower] {
            let (receiver, handle) = start_quiet(quiet).await;
            recall(&handle, zone).await;
            receiver.inject_line(line);
            tokio::time::sleep(IN_FLIGHT).await;
            let answer = handle.send(step(zone, true)).await;
            assert!(!matches!(answer, Err(Error::QuietLimit(_))), "{answer:?}");
            assert!(position(&receiver, quiet.up_line).is_some(), "{line}");
        }
        let (receiver, handle) = start_quiet(quiet).await;
        recall(&handle, zone).await;
        report_volume(&receiver, &handle, quiet.zero, zone, 0.0).await;
        let answer = handle.send(step(zone, true)).await;
        let from_zero = QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 };
        assert_eq!(answer, Err(Error::QuietLimit(from_zero)), "{zone:?}");
    }
}

/// The receiver may report the recalled volume before the echo, as it does the source.
#[tokio::test(start_paused = true)]
async fn a_volume_reported_while_the_recall_runs_counts_after_its_echo() {
    for quiet in &QUIET_ZONES {
        let zone = quiet.zone;
        let (receiver, handle) = start_quiet(quiet).await;
        let command = Command::QuickSelectRecall { zone, slot: 2 };
        let recall = send_in_background(&handle, command).await;
        let (line, decibels) = quiet.lower;
        report_volume(&receiver, &handle, line, zone, decibels).await;
        recall.await.expect("task").expect("recalled");
        let answer = handle.send(step(zone, true)).await;
        assert!(!matches!(answer, Err(Error::QuietLimit(_))), "{answer:?}");
        assert!(position(&receiver, quiet.up_line).is_some(), "{zone:?}");
    }
}

/// The echo of a step sent during the recall tells the level before the recall.
#[tokio::test(start_paused = true)]
async fn the_echo_of_an_own_step_does_not_tell_the_recalled_volume() {
    let quiet = &QUIET_ZONES[0];
    let (receiver, handle) = start_quiet(quiet).await;
    let command = Command::QuickSelectRecall {
        zone: Zone::Main,
        slot: 2,
    };
    let recall = send_in_background(&handle, command).await;
    handle.send(step(Zone::Main, false)).await.expect("down");
    recall.await.expect("task").expect("recalled");
    tokio::time::sleep(LATE_VOLUME).await;
    let answer = handle.send(step(Zone::Main, true)).await;
    assert_eq!(answer, Err(UNKNOWN_VOLUME));
    assert_eq!(position(&receiver, quiet.up_line), None);
}

/// Set to the level known before the recall, the volume was taken for set already.
#[tokio::test(start_paused = true)]
async fn a_volume_set_before_the_recalled_one_is_reported_is_sent() {
    for (quiet, line) in QUIET_ZONES.iter().zip(["MV60", "Z260"]) {
        let zone = quiet.zone;
        let (receiver, handle) = start_quiet(quiet).await;
        recall(&handle, zone).await;
        tokio::time::sleep(LATE_VOLUME).await;
        let volume = Volume::from_decibels(quiet.before.1).expect("volume");
        let set = handle.send(Command::SetVolume { zone, volume }).await;
        assert!(set.is_ok_and(|set| set.sent), "{zone:?}");
        assert!(position(&receiver, line).is_some(), "{zone:?}");
    }
}

/// Loud permission, a step down and the other zone do not wait for the recalled volume.
#[tokio::test(start_paused = true)]
async fn only_an_unpermitted_step_up_waits_for_the_recalled_volume() {
    for (quiet, other) in [(0, 1), (1, 0)] {
        let (zone, other) = (QUIET_ZONES[quiet].zone, &QUIET_ZONES[other]);
        let (receiver, handle) = start_quiet(other).await;
        recall(&handle, zone).await;
        let loud = handle.send_allowing_loud(step(zone, true)).await;
        let down = handle.send(step(zone, false)).await;
        for answer in [loud, down] {
            assert!(!matches!(answer, Err(Error::QuietLimit(_))), "{answer:?}");
        }
        assert!(position(&receiver, QUIET_ZONES[quiet].up_line).is_some());
        let (receiver, handle) = start_quiet(other).await;
        recall(&handle, zone).await;
        let elsewhere = handle.send(step(other.zone, true)).await;
        assert!(
            !matches!(elsewhere, Err(Error::QuietLimit(_))),
            "{elsewhere:?}"
        );
        assert!(position(&receiver, other.up_line).is_some());
    }
}

/// A recall that keeps the volume sends no volume line, so the wait for one ends by itself.
#[tokio::test(start_paused = true)]
async fn a_recall_without_a_volume_report_frees_the_step_up_again() {
    for quiet in &QUIET_ZONES {
        let (receiver, handle) = start_quiet(quiet).await;
        recall(&handle, quiet.zone).await;
        tokio::time::sleep(NO_VOLUME_FOLLOWS).await;
        let answer = handle.send(step(quiet.zone, true)).await;
        assert!(!matches!(answer, Err(Error::QuietLimit(_))), "{answer:?}");
        assert!(position(&receiver, quiet.up_line).is_some());
    }
}

/// A zone switched on may take a power-on volume, which is reported after the echo: until then
/// a step up started from the level before the zone was switched off.
#[tokio::test(start_paused = true)]
async fn a_step_up_is_refused_until_the_power_on_volume_is_reported() {
    let system = |on| Command::SystemPower { on };
    let [main, zone_2] = &QUIET_ZONES;
    for (off, on, quiet) in [
        (power(Zone::Main, false), power(Zone::Main, true), main),
        (power(Zone::Zone2, false), power(Zone::Zone2, true), zone_2),
        (
            power(Zone::Zone2, false),
            source(Zone::Zone2, KnownSource::Tuner),
            zone_2,
        ),
        (system(false), system(true), main),
        (system(false), system(true), zone_2),
        (power(Zone::Zone2, false), all_zone_stereo(true), zone_2),
    ] {
        let zone = quiet.zone;
        let (receiver, handle) = start_quiet(quiet).await;
        handle.send(off).await.expect("off");
        handle.send(on.clone()).await.expect("on");
        let early = handle.send(step(zone, true)).await;
        assert_eq!(early, Err(UNKNOWN_VOLUME), "{on:?}");
        tokio::time::sleep(AT_ONCE).await;
        let late = handle.send(step(zone, true)).await;
        assert_eq!(late, Err(UNKNOWN_VOLUME), "{on:?}");
        assert_eq!(position(&receiver, quiet.up_line), None, "{on:?}");
        report_volume(&receiver, &handle, quiet.zero, zone, 0.0).await;
        let known = handle.send(step(zone, true)).await;
        let from_zero = QuietRefusal::StepWouldPassQuiet { from_decibels: 0.0 };
        assert_eq!(known, Err(Error::QuietLimit(from_zero)), "{on:?}");
        let down = handle.send(step(zone, false)).await;
        assert!(!matches!(down, Err(Error::QuietLimit(_))), "{down:?}");
    }
}

/// With loud permission the step goes out, and a main zone source leaves the volume alone.
#[tokio::test(start_paused = true)]
async fn a_step_up_after_switching_on_goes_out_where_the_volume_is_settled_or_loud() {
    let [main, zone_2] = &QUIET_ZONES;
    let (receiver, handle) = start_quiet(zone_2).await;
    handle.send(power(Zone::Zone2, false)).await.expect("off");
    handle.send(power(Zone::Zone2, true)).await.expect("on");
    let loud = handle.send_allowing_loud(step(Zone::Zone2, true)).await;
    assert!(!matches!(loud, Err(Error::QuietLimit(_))), "{loud:?}");
    assert!(position(&receiver, zone_2.up_line).is_some());

    let (receiver, handle) = start_quiet(main).await;
    let tuner = source(Zone::Main, KnownSource::Tuner);
    handle.send(tuner).await.expect("source");
    handle.send(step(Zone::Main, true)).await.expect("step");
    assert!(position(&receiver, main.up_line).is_some());
}

fn all_zone_stereo(on: bool) -> Command {
    Command::SetSetupValue {
        kind: SetupValueKind::AllZoneStereo,
        value: if on { "ON" } else { "OFF" }.to_owned(),
    }
}

const START_LINE: &str = "MNZST ON";
/// The receiver echoes the start 2.2 s after the set.
const START_ECHO: Duration = Duration::from_millis(2100);

/// How often the receiver was asked for All Zone Stereo, which it answers with a burst of sound
/// lines.
fn all_zone_stereo_questions(receiver: &SimulatedReceiver) -> usize {
    let lines = receiver.sent_lines();
    lines.iter().filter(|(_, line)| line == "MNZST?").count()
}

fn shows_all_zone_stereo(handle: &ReceiverHandle) -> bool {
    let state = handle.snapshot().state;
    let told = state.setup_values.get(&SetupValueKind::AllZoneStereo);
    told.and_then(SetupValue::single) == Some("ON")
}

#[tokio::test(start_paused = true)]
async fn all_zone_stereo_waits_for_its_late_echo_and_asks_nothing() {
    let (receiver, handle) = start().await;
    let asked = all_zone_stereo_questions(&receiver);
    handle.send(all_zone_stereo(true)).await.expect("started");
    let state = handle.snapshot().state;
    assert_eq!(state.zone2.power, Some(true));
    assert_eq!(state.zone2.source, state.main.source);
    tokio::time::sleep(SOURCE_SETTLE).await;
    handle.send(all_zone_stereo(false)).await.expect("stopped");
    tokio::time::sleep(SOURCE_SETTLE).await;
    assert_eq!(all_zone_stereo_questions(&receiver), asked);
}

/// The value known before would stay, and picking the true one would be dropped as already set.
#[tokio::test(start_paused = true)]
async fn a_lost_echo_of_all_zone_stereo_is_followed_by_one_question() {
    for on in [true, false] {
        let (receiver, handle) = start().await;
        if !on {
            handle.send(all_zone_stereo(true)).await.expect("started");
        }
        let asked = all_zone_stereo_questions(&receiver);
        receiver.set_silently_taken(&[START_LINE, "MNZST OFF"]);
        let answer = handle.send(all_zone_stereo(on)).await;
        assert!(
            matches!(answer, Err(Error::Unconfirmed { .. })),
            "{answer:?}"
        );
        assert_eq!(all_zone_stereo_questions(&receiver), asked, "not before");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(shows_all_zone_stereo(&handle), on);
        assert_eq!(all_zone_stereo_questions(&receiver), asked + 1, "{on}");
    }
}

/// Measured 2026-12-20 on the X3800H: `MNZST OFF` came 0.83 s after `ZMOFF`.
#[tokio::test(start_paused = true)]
async fn all_zone_stereo_ended_by_switching_off_is_told_and_not_asked_about() {
    for off in [power(Zone::Main, false), Command::SystemPower { on: false }] {
        let (receiver, handle) = start().await;
        let mode_before = handle.snapshot().state.audio.sound_mode;
        handle.send(all_zone_stereo(true)).await.expect("started");
        let asked = all_zone_stereo_questions(&receiver);
        handle.send(off.clone()).await.expect("off");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert!(!shows_all_zone_stereo(&handle), "{off:?}");
        assert_eq!(handle.snapshot().state.audio.sound_mode, mode_before);
        assert_eq!(all_zone_stereo_questions(&receiver), asked, "{off:?}");
    }
}

/// No line names the end: the setting would show "on" and keep the sound mode locked.
#[tokio::test(start_paused = true)]
async fn all_zone_stereo_ended_without_a_line_is_asked_about_once() {
    for off in ["ZMOFF", "PWSTANDBY"] {
        let (receiver, handle) = start().await;
        handle.send(all_zone_stereo(true)).await.expect("started");
        let asked = all_zone_stereo_questions(&receiver);
        receiver.change_in_setup_menu("MNZST", "OFF");
        receiver.inject_line(off);
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert!(!shows_all_zone_stereo(&handle), "{off}");
        assert_eq!(all_zone_stereo_questions(&receiver), asked + 1, "{off}");
    }
}

/// The echo of the start comes after the main zone went off and ended it, and nothing corrects it.
#[tokio::test(start_paused = true)]
async fn a_start_echoed_after_the_main_zone_went_off_is_asked_about_once() {
    let (receiver, handle) = start().await;
    let mode_before = handle.snapshot().state.audio.sound_mode;
    let asked = all_zone_stereo_questions(&receiver);
    let started = send_in_background(&handle, all_zone_stereo(true)).await;
    handle.send(power(Zone::Main, false)).await.expect("off");
    let started = started.await.expect("task");
    assert!(started.is_ok(), "{started:?}");
    tokio::time::sleep(SOURCE_SETTLE).await;
    assert!(!shows_all_zone_stereo(&handle));
    assert_eq!(handle.snapshot().state.audio.sound_mode, mode_before);
    assert_eq!(all_zone_stereo_questions(&receiver), asked + 1);
}

#[tokio::test(start_paused = true)]
async fn a_lost_echo_is_asked_about_once_also_when_the_main_zone_goes_off_meanwhile() {
    for (on, line) in [(true, START_LINE), (false, "MNZST OFF")] {
        let (receiver, handle) = start().await;
        if !on {
            handle.send(all_zone_stereo(true)).await.expect("started");
        }
        let asked = all_zone_stereo_questions(&receiver);
        receiver.set_unanswered(&[line]);
        let sent = send_in_background(&handle, all_zone_stereo(on)).await;
        receiver.change_in_setup_menu("MNZST", "OFF");
        receiver.inject_line("ZMOFF");
        let answer = sent.await.expect("task");
        assert!(answer.is_err(), "{answer:?}");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert!(!shows_all_zone_stereo(&handle), "{line}");
        assert_eq!(all_zone_stereo_questions(&receiver), asked + 1, "{line}");
    }
}

/// Measured 2026-12-20 on the X3800H: neither ends it, so the value known stays right.
#[tokio::test(start_paused = true)]
async fn all_zone_stereo_goes_on_without_zone_2_and_can_be_stopped() {
    let (receiver, handle) = start().await;
    let mode_before = handle.snapshot().state.audio.sound_mode;
    handle.send(all_zone_stereo(true)).await.expect("started");
    let asked = all_zone_stereo_questions(&receiver);
    handle.send(power(Zone::Zone2, false)).await.expect("off");
    let direct = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
    let mode = handle.send(direct).await;
    assert!(matches!(mode, Err(Error::Unconfirmed { .. })), "{mode:?}");
    tokio::time::sleep(SOURCE_SETTLE).await;
    assert!(shows_all_zone_stereo(&handle));
    assert_eq!(all_zone_stereo_questions(&receiver), asked);

    let stop = handle.send(all_zone_stereo(false)).await;
    assert!(stop.is_ok_and(|stop| stop.sent));
    tokio::time::sleep(SOURCE_SETTLE).await;
    assert!(!shows_all_zone_stereo(&handle));
    assert_eq!(handle.snapshot().state.audio.sound_mode, mode_before);
}

/// Any sound mode line confirms a step, and the answer to the question repeats the mode from
/// before it.
#[tokio::test(start_paused = true)]
async fn the_question_about_all_zone_stereo_confirms_no_pending_sound_mode_step() {
    let (receiver, handle) = start().await;
    handle.send(all_zone_stereo(true)).await.expect("started");
    let asked = all_zone_stereo_questions(&receiver);
    receiver.set_unanswered(&["MSRIGHT"]);
    receiver.inject_line("ZMOFF");
    tokio::time::sleep(IN_FLIGHT).await;
    let step = handle.send(Command::StepSoundMode { forward: true }).await;
    assert!(matches!(step, Err(Error::Unconfirmed { .. })), "{step:?}");
    tokio::time::sleep(SOURCE_SETTLE).await;
    assert_eq!(all_zone_stereo_questions(&receiver), asked + 1);
}

/// Sent before the start is through, these would be overwritten by it or undone.
#[tokio::test(start_paused = true)]
async fn what_the_start_of_all_zone_stereo_moves_waits_for_its_echo() {
    let direct = || Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Direct));
    for (command, line) in [
        (source(Zone::Zone2, KnownSource::Tuner), "Z2TUNER"),
        (power(Zone::Zone2, false), "Z2OFF"),
        (Command::SystemPower { on: false }, "PWSTANDBY"),
        (
            Command::QuickSelectRecall {
                zone: Zone::Zone2,
                slot: SLOT,
            },
            "Z2QUICK3",
        ),
        (direct(), "MSDIRECT"),
        (all_zone_stereo(false), "MNZST OFF"),
    ] {
        let (receiver, handle) = start().await;
        handle.send(direct()).await.expect("mode");
        let first = receiver.sent_lines().len();
        let started = send_in_background(&handle, all_zone_stereo(true)).await;
        let later = send_in_background(&handle, command.clone()).await;
        started.await.expect("task").expect("started");
        let answer = later.await.expect("task");
        if line == "MSDIRECT" {
            assert!(
                matches!(answer, Err(Error::Unconfirmed { .. })),
                "not taken"
            );
        } else {
            assert!(answer.is_ok_and(|answer| answer.sent), "{command:?}");
        }
        let lines = &receiver.sent_lines()[first..];
        let sent_at = |wanted: &str| {
            let sent = lines.iter().find(|(_, line)| line == wanted);
            sent.unwrap_or_else(|| panic!("{wanted} not sent")).0
        };
        let waited = sent_at(line) - sent_at(START_LINE);
        assert!(waited >= START_ECHO, "{line} after {waited:?}");
    }
}

/// What the start does not touch does not wait.
#[tokio::test(start_paused = true)]
async fn the_main_volume_does_not_wait_for_all_zone_stereo() {
    let (_receiver, handle) = start().await;
    let started = send_in_background(&handle, all_zone_stereo(true)).await;
    let set = tokio::time::timeout(AT_ONCE, handle.send(volume(Zone::Main))).await;
    assert!(matches!(set, Ok(Ok(_))), "{set:?}");
    started.await.expect("task").expect("started");
}

/// Zone 2 plays the main zone's source, so the start belongs to the source asked for before it.
#[tokio::test(start_paused = true)]
async fn all_zone_stereo_keeps_its_place_behind_a_held_source() {
    let (receiver, handle) = start().await;
    let held = hold_source(&handle, Zone::Main).await;
    let started = send_in_background(&handle, all_zone_stereo(true)).await;
    let mute = Command::Mute {
        zone: Zone::Zone2,
        muted: true,
    };
    let muted = send_in_background(&handle, mute).await;
    let zone2 = send_in_background(&handle, source(Zone::Zone2, KnownSource::Cd)).await;
    for sent in [held, started, zone2] {
        sent.await.expect("task").expect("confirmed");
    }
    assert!(muted.await.expect("task").is_ok(), "zone 2 was on by then");
    let order = ["SITUNER", START_LINE, "Z2CD"].map(|line| position(&receiver, line));
    assert!(order.is_sorted() && order[0].is_some(), "{order:?}");
}

/// Switching the main zone off drops the source the start would have played in zone 2; a stop is
/// still meant.
#[tokio::test(start_paused = true)]
async fn switching_off_drops_a_start_held_behind_a_source_but_no_stop() {
    for (on, line) in [(true, START_LINE), (false, "MNZST OFF")] {
        let (receiver, handle) = start().await;
        if !on {
            handle.send(all_zone_stereo(true)).await.expect("started");
        }
        hold_source(&handle, Zone::Main).await;
        send_in_background(&handle, all_zone_stereo(on)).await;
        handle.send(power(Zone::Main, false)).await.expect("off");
        tokio::time::sleep(SOURCE_SETTLE).await;
        assert_eq!(position(&receiver, line).is_some(), !on, "{line}");
    }
}

/// What zone 2's volume is once its level is fixed was not measured.
#[tokio::test(start_paused = true)]
async fn a_step_up_is_refused_after_the_level_of_zone_2_was_set() {
    let quiet = &QUIET_ZONES[1];
    let (_receiver, handle) = start_quiet(quiet).await;
    let level = Command::SetSetupValue {
        kind: SetupValueKind::Zone2VolumeLevel,
        value: "40".to_owned(),
    };
    handle.send(level).await.expect("set");
    let early = handle.send(step(Zone::Zone2, true)).await;
    assert_eq!(early, Err(UNKNOWN_VOLUME));
    tokio::time::sleep(NO_VOLUME_FOLLOWS).await;
    let later = handle.send(step(Zone::Zone2, true)).await;
    assert!(!matches!(later, Err(Error::QuietLimit(_))), "{later:?}");
}

fn quick_select(zone: Zone, slot: u8) -> Command {
    Command::QuickSelectRecall { zone, slot }
}

/// Switching quickly back and forth showed "not confirmed" for the source already left again.
#[tokio::test(start_paused = true)]
async fn a_switch_overtaken_by_the_next_one_is_not_reported_as_unconfirmed() {
    let game = || source(Zone::Main, KnownSource::Game1);
    let cases = [
        (game(), source(Zone::Main, KnownSource::Tv), "SIGAME1"),
        (game(), quick_select(Zone::Main, SLOT), "SIGAME1"),
        (
            quick_select(Zone::Main, 1),
            quick_select(Zone::Main, SLOT),
            "MSQUICK1",
        ),
        (
            Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two)),
            Command::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::One)),
            "SPPR 2",
        ),
    ];
    for (first, second, left_out) in cases {
        let (receiver, handle) = start().await;
        receiver.set_unanswered(&[left_out]);
        let overtaken = send_in_background(&handle, first).await;
        let last = send_in_background(&handle, second).await;
        assert_eq!(
            overtaken.await.unwrap(),
            Err(Error::Superseded),
            "{left_out}"
        );
        assert!(last.await.unwrap().is_ok(), "{left_out}");
    }
}

#[tokio::test(start_paused = true)]
async fn switching_back_before_the_receiver_reacts_is_no_failure() {
    let (receiver, handle) = start().await;
    let before = handle.snapshot().state.main.source.expect("source known");
    let line = format!("SI{before}");
    let back = Command::SelectSource {
        zone: Zone::Main,
        source: before,
    };
    receiver.set_unanswered(&["SIGAME1", &line]);
    let there = send_in_background(&handle, source(Zone::Main, KnownSource::Game1)).await;
    let back = send_in_background(&handle, back).await;
    assert_eq!(there.await.unwrap(), Err(Error::Superseded));
    assert!(back.await.unwrap().is_ok());
}

/// Only the switch the user ended on may be reported, and it must be.
#[tokio::test(start_paused = true)]
async fn the_last_switch_is_still_reported_when_the_receiver_does_not_take_it() {
    let (receiver, handle) = start().await;
    receiver.set_unanswered(&["SITV"]);
    let first = send_in_background(&handle, source(Zone::Main, KnownSource::Game1)).await;
    let last = send_in_background(&handle, source(Zone::Main, KnownSource::Tv)).await;
    assert!(first.await.unwrap().is_ok());
    let outcome = last.await.unwrap();
    assert!(
        matches!(outcome, Err(Error::Unconfirmed { .. })),
        "{outcome:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_switch_of_the_other_zone_overtakes_nothing() {
    let (receiver, handle) = start().await;
    receiver.set_unanswered(&["SIGAME1"]);
    let main = send_in_background(&handle, source(Zone::Main, KnownSource::Game1)).await;
    send_in_background(&handle, source(Zone::Zone2, KnownSource::Tuner)).await;
    let outcome = main.await.unwrap();
    assert!(
        matches!(outcome, Err(Error::Unconfirmed { .. })),
        "{outcome:?}"
    );
}
