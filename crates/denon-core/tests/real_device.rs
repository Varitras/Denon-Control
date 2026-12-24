//! Checks against a physical receiver. They run only with `DENON_TEST_HOST=<address>` and
//! `--ignored`; the address never enters the repository. The checks that write (zone 2, speaker
//! setup, set values, setup menu values, upmixer selection, HEOS playback and library) also need
//! `DENON_TEST_ALLOW_WRITES=1`;
//! each returns every value it changes to the value it read at the start.

use std::time::Duration;

use denon_core::{
    AUDIO_DELAY_MILLISECONDS, Channel, ChannelLevel, CrossoverGroup, CrossoverSetting,
    DeviceDetail, DeviceDetailKind, KnownChannel, SoundDetail, SoundDetailKind, SoundModeCategory,
    SoundModeMenu, Zone2Channels, Zone2Setting, menu_sound_mode,
};
use denon_core::{
    BrowseEntryKind, Changed, Command, ConnectionState, DeviceConfiguration, Event, HeosPlayback,
    HistoryKind, LibraryItem, LibraryPage, LibrarySection, PlayState, PlaybackCommand, QueryTarget,
    QueueMode, Receiver, ReceiverHandle, Repeat, SETTABLE_SETUP_VALUES, SetupValue, SetupValueKind,
    Zone, Zone2Channel, is_settable_setup_value,
};
use tokio::sync::broadcast;

/// Name, value at the start and the set command of one zone 2 value.
type Zone2Value = (&'static str, Option<i8>, fn(i8) -> Command);

const HOST_VARIABLE: &str = "DENON_TEST_HOST";
const WRITES_VARIABLE: &str = "DENON_TEST_ALLOW_WRITES";
const WRITES_ALLOWED: &str = "1";
/// One step up and one down from flat, each returned to flat at once.
const STEPS_FROM_FLAT: [i8; 2] = [1, -1];
const ONLINE_DEADLINE: Duration = Duration::from_secs(10);
/// The only model the write checks may change. Checked against the model the receiver reports,
/// so a wrong `DENON_TEST_HOST` cannot point the write checks at another receiver.
const WRITABLE_MODEL: &str = "AVC-X3800H";
/// The setup values are asked for after going online, one query every 0.12 s.
const SETUP_VALUES_SETTLE: Duration = Duration::from_secs(12);
/// Every Telnet query ends with it; a set command never does.
const QUERY_MARK: char = '?';
/// HEOS answers in milliseconds; the state events follow within a second (probe 2026-10-28).
const PLAYBACK_SETTLE: Duration = Duration::from_secs(3);
/// Searched in the device probe of 2026-11-15; TuneIn found 86 stations for it.
const STATION_SEARCH: &str = "Jazz";
const TUNEIN_NAME: &str = "TuneIn";
/// The session reads now playing, state, mode and queue right after the source is known.
const PLAYBACK_DEADLINE: Duration = Duration::from_secs(15);

fn host() -> Option<String> {
    let host = std::env::var(HOST_VARIABLE)
        .ok()
        .filter(|host| !host.is_empty());
    if host.is_none() {
        println!("SKIPPED: {HOST_VARIABLE} is not set");
    }
    host
}

fn writes_allowed() -> bool {
    let allowed = std::env::var(WRITES_VARIABLE).as_deref() == Ok(WRITES_ALLOWED);
    if !allowed {
        println!("SKIPPED: this check writes; set {WRITES_VARIABLE}={WRITES_ALLOWED}");
    }
    allowed
}

async fn wait_until_online(events: &mut broadcast::Receiver<Event>) {
    let online = async {
        loop {
            match events.recv().await {
                Ok(Event::Connection(ConnectionState::Online)) => return,
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("event channel closed"),
            }
        }
    };
    tokio::time::timeout(ONLINE_DEADLINE, online)
        .await
        .expect("receiver online before the deadline");
}

/// Online and confirmed as `WRITABLE_MODEL`; panics before any write otherwise.
async fn online_for_writes(handle: &ReceiverHandle, events: &mut broadcast::Receiver<Event>) {
    wait_until_online(events).await;
    let model = handle
        .snapshot()
        .state
        .identity
        .map(|identity| identity.model);
    assert_eq!(
        model.as_deref(),
        Some(WRITABLE_MODEL),
        "write checks run against the {WRITABLE_MODEL} only"
    );
}

async fn connect(host: String) -> (ReceiverHandle, broadcast::Receiver<Event>) {
    let handle = Receiver::spawn(DeviceConfiguration {
        name: "Real receiver".to_owned(),
        host,
        mac: None,
        web_control_url: None,
    });
    let events = handle.subscribe();
    (handle, events)
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn real_receiver_synchronises() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    let snapshot = handle.snapshot();
    assert!(snapshot.state.main.power.is_some());
    assert!(snapshot.state.main.volume.is_some());
    handle.shutdown().await;
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn real_receiver_tells_its_setup_values() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    tokio::time::sleep(SETUP_VALUES_SETTLE).await;
    handle.read_speaker_setup().await.expect("speaker setup");
    handle.read_input_setup().await.expect("input setup");

    let told = handle.snapshot().state.setup_values;
    for (kind, value) in &told {
        // The time zone is private; that it was told is enough.
        if *kind == SetupValueKind::TimeZone {
            println!("{}: told", kind.slug());
        } else {
            println!("{}: {value:?}", kind.slug());
        }
    }
    let silent: Vec<&str> = SetupValueKind::ALL
        .into_iter()
        .filter(|kind| !told.contains_key(kind))
        .map(SetupValueKind::slug)
        .collect();
    println!("not told: {silent:?}");
    assert!(told.contains_key(&SetupValueKind::VolumeLimit));
    assert!(told.contains_key(&SetupValueKind::LfeLowPass));
    handle.shutdown().await;
}

#[tokio::test]
#[ignore = "needs a physical receiver: set DENON_TEST_HOST and pass --ignored"]
async fn real_receiver_confirms_queries() {
    let Some(host) = host() else { return };
    let (handle, mut events) = connect(host).await;
    wait_until_online(&mut events).await;
    // Only query targets can be listed here, so no write reaches the receiver.
    let targets = [
        QueryTarget::SystemPower,
        QueryTarget::MainVolume,
        QueryTarget::MainSource,
    ];
    for target in targets {
        let confirmation = handle
            .send(Command::Query(target))
            .await
            .unwrap_or_else(|error| panic!("{target:?} failed: {error}"));
        assert!(confirmation.line.ends_with(QUERY_MARK), "{confirmation:?}");
    }
    handle.shutdown().await;
}

#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_sets_and_restores_zone2_settings() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    handle
        .read_zone2_settings()
        .await
        .expect("zone 2 settings read");
    let start = handle.snapshot().state.zone2_settings;
    let values: [Zone2Value; 4] = [
        ("bass", start.bass, Command::Zone2Bass),
        ("treble", start.treble, Command::Zone2Treble),
        ("front left", start.front_left, front_left_level),
        ("front right", start.front_right, front_right_level),
    ];
    // Checked before the first write: the check only ever returns a value to flat.
    for (name, value, _) in &values {
        assert_eq!(*value, Some(0), "zone 2 {name} must start flat");
    }
    // Every step is followed by the return to flat, also after a failure. A failed step may
    // have been applied with its echo lost, while the snapshot still shows flat and the core
    // would skip the return as already current; the settings are read again first.
    let mut failures = Vec::new();
    for (name, _, command) in values {
        for step in STEPS_FROM_FLAT {
            if let Err(error) = handle.send(command(step)).await {
                failures.push(format!("zone 2 {name} {step} dB: {error}"));
                let _ = handle.read_zone2_settings().await;
            }
            if let Err(error) = handle.send(command(0)).await {
                failures.push(format!("zone 2 {name} back to 0 dB: {error}"));
            }
        }
    }
    handle
        .read_zone2_settings()
        .await
        .expect("zone 2 settings read");
    let end = handle.snapshot().state.zone2_settings;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(end, start);
}

fn front_left_level(decibels: i8) -> Command {
    Command::Zone2ChannelLevel {
        channel: Zone2Channel::FrontLeft,
        decibels,
    }
}

fn front_right_level(decibels: i8) -> Command {
    Command::Zone2ChannelLevel {
        channel: Zone2Channel::FrontRight,
        decibels,
    }
}

/// One step from the start of a level, a distance, a crossover and the tactile level, each
/// returned to its start, also after a failed step.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_sets_and_restores_speaker_setup() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    handle
        .read_speaker_setup()
        .await
        .expect("speaker setup read");
    let start = handle.snapshot().state.speaker_setup;
    let level = *start
        .levels
        .get(&Channel::Known(KnownChannel::FrontLeft))
        .expect("front left level");
    let distance = *start
        .distances
        .get(&Channel::Known(KnownChannel::SurroundLeft))
        .expect("surround left distance");
    // Full Band was never set in a probe, so the check needs a front crossover in hertz.
    let Some(CrossoverSetting::Hertz(crossover)) = start.crossovers.get(&CrossoverGroup::Front)
    else {
        panic!("front crossover in hertz: {:?}", start.crossovers);
    };
    let crossover = *crossover;
    let tactile = start.tactile_transducer.level.expect("tactile level");
    let stepped_level = ChannelLevel::from_decibels(level.decibels() + 0.5).expect("level step");
    let stepped_crossover = if crossover == 90 { 80 } else { 90 };
    let pairs = [
        (
            Command::SpeakerLevel {
                channel: KnownChannel::FrontLeft,
                level: stepped_level,
            },
            Command::SpeakerLevel {
                channel: KnownChannel::FrontLeft,
                level,
            },
        ),
        (
            Command::SpeakerDistance {
                channel: KnownChannel::SurroundLeft,
                raw: distance + 1,
            },
            Command::SpeakerDistance {
                channel: KnownChannel::SurroundLeft,
                raw: distance,
            },
        ),
        (
            Command::Crossover {
                group: CrossoverGroup::Front,
                hertz: stepped_crossover,
            },
            Command::Crossover {
                group: CrossoverGroup::Front,
                hertz: crossover,
            },
        ),
        (
            Command::TactileTransducerLevel(tactile + 1),
            Command::TactileTransducerLevel(tactile),
        ),
    ];
    let mut failures = Vec::new();
    for (step, restore) in pairs {
        if let Err(error) = handle.send(step.clone()).await {
            failures.push(format!("{step:?}: {error}"));
            // As in the zone 2 check: the restore must not be skipped as already current.
            let _ = handle.read_speaker_setup().await;
        }
        if let Err(error) = handle.send(restore.clone()).await {
            failures.push(format!("{restore:?}: {error}"));
        }
    }
    handle
        .read_speaker_setup()
        .await
        .expect("speaker setup read");
    let end = handle.snapshot().state.speaker_setup;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(end, start);
}

/// Audio Delay one millisecond, zone 2 channels and the upscaler switched, each returned to its
/// start, also after a failed step; the speaker preset is left out.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_sets_and_restores_read_values() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    read_values(&handle).await;
    let start = handle.snapshot().state;
    let delay = match start.audio.sound_details.get(&SoundDetailKind::AudioDelay) {
        Some(SoundDetail::AudioDelay(milliseconds)) => *milliseconds,
        other => panic!("audio delay: {other:?}"),
    };
    let channels = start.zone2_settings.channels.expect("zone 2 channels");
    let upscaler = match start.device.details.get(&DeviceDetailKind::Upscaler) {
        Some(DeviceDetail::Upscaler(on)) => *on,
        other => panic!("upscaler: {other:?}"),
    };
    let stepped_delay = if delay < *AUDIO_DELAY_MILLISECONDS.end() {
        delay + 1
    } else {
        delay - 1
    };
    let other_channels = match channels {
        Zone2Channels::Stereo => Zone2Channels::Mono,
        Zone2Channels::Mono => Zone2Channels::Stereo,
    };
    let pairs = [
        (
            Command::SetSoundDetail(SoundDetail::AudioDelay(stepped_delay)),
            Command::SetSoundDetail(SoundDetail::AudioDelay(delay)),
        ),
        (
            Command::SetZone2Setting(Zone2Setting::Channels(other_channels)),
            Command::SetZone2Setting(Zone2Setting::Channels(channels)),
        ),
        (
            Command::SetDeviceDetail(DeviceDetail::Upscaler(!upscaler)),
            Command::SetDeviceDetail(DeviceDetail::Upscaler(upscaler)),
        ),
    ];
    let mut failures = Vec::new();
    for (step, restore) in pairs {
        if let Err(error) = handle.send(step.clone()).await {
            failures.push(format!("{step:?}: {error}"));
            // As in the zone 2 check: the restore must not be skipped as already current.
            read_values(&handle).await;
        }
        if let Err(error) = handle.send(restore.clone()).await {
            failures.push(format!("{restore:?}: {error}"));
        }
    }
    read_values(&handle).await;
    let end = handle.snapshot().state;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(
        end.audio.sound_details.get(&SoundDetailKind::AudioDelay),
        Some(&SoundDetail::AudioDelay(delay))
    );
    assert_eq!(end.zone2_settings.channels, Some(channels));
    assert_eq!(
        end.device.details.get(&DeviceDetailKind::Upscaler),
        Some(&DeviceDetail::Upscaler(upscaler))
    );
}

/// The values tried per setting; a setting not named here gets one offered value it does not have.
/// These cover both ends of the offered volumes and zone 2's second mute level, and limit the main
/// zone no lower than the volume the test starts at.
const SETUP_VALUES_TRIED: [(SetupValueKind, &[&str]); 5] = [
    (SetupValueKind::PowerOnVolume, &["01", "47", "60"]),
    (SetupValueKind::Zone2PowerOnVolume, &["60"]),
    (SetupValueKind::Zone2MuteLevel, &["060"]),
    (SetupValueKind::VolumeLimit, &["80", "OFF"]),
    (SetupValueKind::Zone2VolumeLevel, &["40", "VAR"]),
];
/// All Zone Stereo switches zone 2 on, HDMI control lets the TV switch and change its source, and
/// the others were set only while HDMI control was on.
const SETUP_VALUES_LEFT_OUT: [SetupValueKind; 5] = [
    SetupValueKind::AllZoneStereo,
    SetupValueKind::HdmiControl,
    SetupValueKind::TvAudioSwitching,
    SetupValueKind::HdmiPowerOffControl,
    SetupValueKind::HdmiPowerSaving,
];
/// On the 0-98 scale; the lowest main zone limit the test sets.
const VOLUME_BELOW_LIMITS: f32 = 80.0;

const RESTORE_ATTEMPTS: usize = 3;
/// Longer than the pauses between the connection attempts.
const RECONNECT_DEADLINE: Duration = Duration::from_secs(60);
const ONLINE_POLL: Duration = Duration::from_millis(200);
/// `Z2?` answers power, source and volume within 0.13 s.
const ZONE2_ANSWER: Duration = Duration::from_secs(1);

/// The settable values of the receiver's setup menu but for `SETUP_VALUES_LEFT_OUT`, each returned
/// to its start, also after a failed step. The limit and zone 2's level could move a volume, so the
/// test asks for a main volume below the limit and for zone 2 off. Switching a zone on meanwhile
/// would change its volume.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_sets_and_restores_setup_values() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    handle.read_device_details().await.expect("setup values");
    let start = handle.snapshot();
    let receiver = start.capabilities.as_ref();
    let main_volume = start.state.main.volume.expect("main volume");
    assert!(
        main_volume.absolute() < VOLUME_BELOW_LIMITS,
        "turn the main zone down below {VOLUME_BELOW_LIMITS}"
    );
    assert_eq!(start.state.zone2.power, Some(false), "switch zone 2 off");
    // Read and checked before the first write: a value that cannot be set cannot be restored.
    let plan: Vec<(SetupValueKind, String, Vec<&str>)> = SETTABLE_SETUP_VALUES
        .iter()
        .filter(|(kind, _)| !SETUP_VALUES_LEFT_OUT.contains(kind))
        .map(|(kind, offered)| {
            let told = start.state.setup_values.get(kind);
            let before = told
                .and_then(SetupValue::single)
                .unwrap_or_else(|| panic!("{kind:?} was not told"));
            assert!(
                is_settable_setup_value(*kind, before, receiver),
                "{kind:?} {before} could not be restored"
            );
            let tried = SETUP_VALUES_TRIED
                .iter()
                .find(|(named, _)| named == kind)
                .map_or_else(
                    || {
                        let other = offered.iter().find(|value| **value != before);
                        other.copied().into_iter().collect()
                    },
                    |(_, values)| values.to_vec(),
                );
            (*kind, before.to_owned(), tried)
        })
        .collect();
    let set = |kind, value: &str| Command::SetSetupValue {
        kind,
        value: value.to_owned(),
    };
    let zone2_volume = start.state.zone2.volume;
    // For putting a value back by hand should the test not manage to.
    println!("start zone 2 volume: {zone2_volume:?}");
    for (kind, before, _) in &plan {
        println!("start {}: {before}", kind.slug());
    }
    let mut failures = Vec::new();
    for (kind, before, tried) in &plan {
        for value in tried {
            match handle.send(set(*kind, value)).await {
                Ok(confirmed) => println!("{}: {}", kind.slug(), confirmed.line),
                Err(error) => {
                    failures.push(format!("{kind:?} {value}: {error}"));
                    // As in the zone 2 check: the restore must not be skipped as already current.
                    if let Err(error) = handle.read_device_details().await {
                        failures.push(format!("read after {kind:?} {value}: {error}"));
                    }
                }
            }
        }
        if let Err(error) = handle.send(set(*kind, before)).await {
            failures.push(format!("{kind:?} back to {before}: {error}"));
            break;
        }
    }
    let differing = || -> Vec<(SetupValueKind, String)> {
        let state = handle.snapshot().state;
        plan.iter()
            .filter(|(kind, before, _)| {
                let now = state.setup_values.get(kind).and_then(SetupValue::single);
                now != Some(before.as_str())
            })
            .map(|(kind, before, _)| (*kind, before.clone()))
            .collect()
    };
    let mut last_read = read_once_online(&handle).await;
    for _ in 0..RESTORE_ATTEMPTS {
        let changed = differing();
        if last_read.is_ok() && changed.is_empty() {
            break;
        }
        for (kind, before) in changed {
            if let Err(error) = handle.send(set(kind, &before)).await {
                failures.push(format!("{kind:?} again to {before}: {error}"));
            }
        }
        last_read = read_once_online(&handle).await;
    }
    let left = differing();
    let zone2_read = handle.send(Command::Query(QueryTarget::Zone2)).await;
    // The first line of the answer confirms the query; the volume follows behind it.
    tokio::time::sleep(ZONE2_ANSWER).await;
    let end = handle.snapshot().state;
    handle.shutdown().await;
    assert!(left.is_empty(), "not restored: {left:?}; {failures:?}");
    assert!(last_read.is_ok(), "{last_read:?}; {failures:?}");
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(end.maximum_volume, start.state.maximum_volume);
    assert!(zone2_read.is_ok(), "{zone2_read:?}");
    assert_eq!(end.zone2.volume, zone2_volume, "zone 2's volume moved");
}

/// Reads the setup values, after a reconnect if the connection was lost.
async fn read_once_online(handle: &ReceiverHandle) -> Result<(), String> {
    let online = async {
        while handle.snapshot().connection != ConnectionState::Online {
            tokio::time::sleep(ONLINE_POLL).await;
        }
    };
    tokio::time::timeout(RECONNECT_DEADLINE, online)
        .await
        .map_err(|_| "not online again".to_owned())?;
    handle
        .read_device_details()
        .await
        .map_err(|error| error.to_string())
}

async fn read_values(handle: &ReceiverHandle) {
    handle
        .read_sound_details()
        .await
        .expect("sound details read");
    handle
        .read_zone2_settings()
        .await
        .expect("zone 2 settings read");
    handle
        .read_device_details()
        .await
        .expect("device details read");
}

/// Entries `MS` cannot set over Web Control: an upmixer of the active category, then one of
/// another category (the category switch first), then the start entry again.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_selects_an_upmixer_over_web_control() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    handle.read_sound_mode_menu().await.expect("menu read");
    let menu = handle
        .snapshot()
        .state
        .audio
        .sound_mode_menu
        .expect("sound mode menu");
    let start = active_entry(&menu).expect("an active entry");
    let upmixer_in = |in_category: &dyn Fn(&SoundModeCategory) -> bool| {
        menu.entries
            .iter()
            .find(|entry| {
                let is_basic = menu_sound_mode(&entry.name).is_some_and(|mode| mode.direct);
                in_category(&entry.category) && !entry.active && !is_basic
            })
            .map(|entry| (entry.category.clone(), entry.name.clone()))
    };
    let same_category = upmixer_in(&|category| *category == start.0).expect("an upmixer here");
    let other_category =
        upmixer_in(&|category| *category != start.0).expect("an upmixer in another category");
    let mut reached = Vec::new();
    for (category, name) in [same_category.clone(), other_category.clone(), start.clone()] {
        let SoundModeCategory::Known(known) = category else {
            panic!("unknown category {category:?}");
        };
        let result = handle.select_sound_mode_entry(known, &name).await;
        let active = handle
            .snapshot()
            .state
            .audio
            .sound_mode_menu
            .and_then(|menu| active_entry(&menu));
        reached.push((result.is_ok(), active));
    }
    handle.shutdown().await;
    assert_eq!(
        reached,
        [
            (true, Some(same_category)),
            (true, Some(other_category)),
            (true, Some(start))
        ]
    );
}

fn active_entry(menu: &SoundModeMenu) -> Option<(SoundModeCategory, String)> {
    menu.entries
        .iter()
        .find(|entry| entry.active)
        .map(|entry| (entry.category.clone(), entry.name.clone()))
}

/// While the main zone plays a HEOS source: pause and play, repeat one step and back, shuffle
/// and back, ending as it started. Skips when no HEOS source plays.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_controls_heos_playback() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    let Some(start) = wait_for_playback(&mut events).await else {
        handle.shutdown().await;
        println!("SKIPPED: the main zone plays no HEOS source");
        return;
    };
    if start.state != PlayState::Play {
        handle.shutdown().await;
        println!("SKIPPED: the HEOS source is not playing");
        return;
    }
    let mode = start.mode.expect("play mode");
    let other_repeat = match mode.repeat {
        Repeat::Off => Repeat::All,
        Repeat::All | Repeat::One => Repeat::Off,
    };
    let steps = [
        PlaybackCommand::Pause,
        PlaybackCommand::Play,
        PlaybackCommand::SetRepeat(other_repeat),
        PlaybackCommand::SetRepeat(mode.repeat),
        PlaybackCommand::SetShuffle(!mode.shuffle),
        PlaybackCommand::SetShuffle(mode.shuffle),
    ];
    let mut failures = Vec::new();
    for command in steps {
        if let Err(error) = handle.control_playback(command).await {
            failures.push(format!("{command:?}: {error}"));
        }
        tokio::time::sleep(PLAYBACK_SETTLE).await;
    }
    let end = handle.snapshot().state.playback;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    let end = end.expect("playback");
    assert_eq!(end.mode, Some(mode));
    assert_eq!(end.state, PlayState::Play);
}

/// The station HEOS reports once it plays; `None` if that does not happen before the deadline.
/// Stopping while the stream still started let HEOS switch the main zone back to NET about 4 s
/// after the source was restored (measured 2026-11-15).
async fn wait_for_station(events: &mut broadcast::Receiver<Event>) -> Option<String> {
    let first = async {
        let (mut station, mut playing) = (None, false);
        loop {
            match events.recv().await {
                Ok(Event::Changed(Changed::Media(Some(media)))) if media.station.is_some() => {
                    station = media.station;
                }
                Ok(Event::Changed(Changed::Playback(Some(playback)))) => {
                    playing = playback.state == PlayState::Play;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("event channel closed"),
            }
            if playing && station.is_some() {
                return station;
            }
        }
    };
    tokio::time::timeout(PLAYBACK_DEADLINE, first)
        .await
        .ok()
        .flatten()
}

/// The session publishes playback once it has read the play mode.
async fn wait_for_playback(events: &mut broadcast::Receiver<Event>) -> Option<HeosPlayback> {
    let first = async {
        loop {
            match events.recv().await {
                Ok(Event::Changed(Changed::Playback(Some(playback))))
                    if playback.mode.is_some() =>
                {
                    return playback;
                }
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => panic!("event channel closed"),
            }
        }
    };
    tokio::time::timeout(PLAYBACK_DEADLINE, first).await.ok()
}

fn names(page: &LibraryPage) -> Vec<String> {
    page.items.iter().map(|item| item.name.clone()).collect()
}

/// HEOS can list one station under several names, so a station is found by its media id, never
/// by its name.
fn is_listed(page: &LibraryPage, station: &LibraryItem) -> bool {
    page.items
        .iter()
        .any(|item| item.ids.media_id == station.ids.media_id)
}

async fn save_station(
    handle: &ReceiverHandle,
    station: &LibraryItem,
) -> Result<LibraryPage, denon_core::Error> {
    handle.play_library_item(station).await?;
    tokio::time::sleep(PLAYBACK_SETTLE).await;
    handle.add_favourite().await?;
    handle.read_library(LibrarySection::Favourites).await
}

/// Removes a favourite with the station's media id, whatever happened before.
async fn remove_station(
    handle: &ReceiverHandle,
    station: &LibraryItem,
) -> Result<LibraryPage, denon_core::Error> {
    let favourites = handle.read_library(LibrarySection::Favourites).await?;
    let saved = favourites
        .items
        .into_iter()
        .find(|item| item.ids.media_id == station.ids.media_id);
    if let Some(saved) = saved {
        handle.remove_favourite(&saved).await?;
    }
    handle.read_library(LibrarySection::Favourites).await
}

/// Plays favourite 1 after switching to NET; then saves a history station that is not a
/// favourite and removes it again: saving favourite 1
/// itself and removing it would delete a real favourite. Ends with the favourites and the main
/// zone's source as they started.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_plays_and_saves_a_favourite() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    let start_source = handle.snapshot().state.main.source.expect("main source");
    let start = handle
        .read_library(LibrarySection::Favourites)
        .await
        .expect("favourites");
    let Some(first) = start.items.first().cloned() else {
        handle.shutdown().await;
        println!("SKIPPED: the HEOS account has no favourites");
        return;
    };
    let mut failures = Vec::new();
    if let Err(error) = handle.select_source_and_play(&first).await {
        failures.push(format!("play favourite 1: {error}"));
    }
    tokio::time::sleep(PLAYBACK_SETTLE).await;
    let history = handle
        .read_library(LibrarySection::History(HistoryKind::Stations))
        .await
        .expect("history");
    let not_saved = history
        .items
        .into_iter()
        .find(|item| !is_listed(&start, item));
    let mut checked = None;
    if let Some(station) = not_saved {
        let added = save_station(&handle, &station).await;
        let removed = remove_station(&handle, &station).await;
        match (added, removed) {
            (Ok(added), Ok(removed)) => checked = Some((station, added, removed)),
            (added, removed) => failures.push(format!(
                "save and remove: {:?} / {:?}",
                added.err(),
                removed.err()
            )),
        }
    } else {
        println!("SKIPPED part: every history station already is a favourite");
    }
    let restore = Command::SelectSource {
        zone: Zone::Main,
        source: start_source.clone(),
    };
    if let Err(error) = handle.send(restore).await {
        failures.push(format!("restore source: {error}"));
    }
    let end_source = handle.snapshot().state.main.source;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    assert_eq!(end_source, Some(start_source));
    if let Some((station, added, removed)) = checked {
        assert!(is_listed(&added, &station), "{:?}", names(&added));
        assert_eq!(names(&removed), names(&start));
    }
}

/// Searches TuneIn, plays the first station found and restores the main zone's source.
#[tokio::test]
#[ignore = "writes to a physical receiver: set DENON_TEST_HOST, DENON_TEST_ALLOW_WRITES and pass --ignored"]
async fn real_receiver_plays_a_station_found_by_search() {
    let Some(host) = host() else { return };
    if !writes_allowed() {
        return;
    }
    let (handle, mut events) = connect(host).await;
    online_for_writes(&handle, &mut events).await;
    let start_source = handle.snapshot().state.main.source.expect("main source");
    let sources = handle.music_sources().await.expect("music sources");
    let tunein = sources
        .iter()
        .find(|source| source.name == TUNEIN_NAME)
        .expect("TuneIn");
    let criteria = handle.search_criteria(tunein.id).await.expect("criteria");
    let criterion = criteria.first().expect("a search criterion");
    let hits = handle
        .search(tunein.id, criterion.id, STATION_SEARCH, 0)
        .await
        .expect("search");
    let station = hits
        .entries
        .iter()
        .find(|entry| entry.kind == BrowseEntryKind::Station)
        .cloned()
        .expect("a station among the hits");
    let mut failures = Vec::new();
    if let Err(error) = handle
        .select_source_and_play_entry(&station, QueueMode::PlayNow)
        .await
    {
        failures.push(format!("play {}: {error}", station.name));
    }
    let playing = wait_for_station(&mut events).await;
    // Restoring the source while the station still played left the main zone on NET
    // (2026-11-15); the probe that stopped first kept the restored source.
    if let Err(error) = handle.control_playback(PlaybackCommand::Stop).await {
        failures.push(format!("stop: {error}"));
    }
    let restore = Command::SelectSource {
        zone: Zone::Main,
        source: start_source.clone(),
    };
    if let Err(error) = handle.send(restore).await {
        failures.push(format!("restore source: {error}"));
    }
    tokio::time::sleep(PLAYBACK_SETTLE).await;
    let end_source = handle.snapshot().state.main.source;
    handle.shutdown().await;
    assert!(failures.is_empty(), "{failures:?}");
    println!("played {} -> now playing {playing:?}", station.name);
    assert!(
        playing.is_some(),
        "no station playing after {}",
        station.name
    );
    assert_eq!(end_source, Some(start_source));
}
