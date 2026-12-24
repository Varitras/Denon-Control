//! Applications depend on denon-core only. This file uses nothing but `denon_core`
//! paths, so a protocol type missing from the re-exports fails to compile here.

use std::time::Duration;

use denon_core::{
    AudioState, Capabilities, Changed, Channel, ChannelCell, ChannelLevel, ChannelPresence,
    Command, Configuration, ConnectionState, DeviceConfiguration, DeviceIdentifier, Devices,
    DiracChannel, DiracSlot, DiracSlotState, DynamicCompression, DynamicVolumeLevel, Error, Event,
    HeosPlayer, Identity, KnownChannel, KnownDynamicVolumeLevel, KnownMultEqMode, KnownSoundMode,
    KnownSource, MenuKey, MultEqMode, NowPlaying, ProtocolError, QueryTarget, Receiver,
    ReceiverState, SignalState, SimulatedReceiver, SimulatorProfile, SleepTimer, Snapshot,
    SoundDetail, SoundMode, Source, SourceInfo, SpeakerMap, Startup, Volume, VolumeDisplay,
    XmlElement, Zone, Zone2AutoStandby, Zone2Channel, Zone2Channels, Zone2HdmiAudio, Zone2Settings,
    ZoneState, discover_via_heos, discover_via_heos_with_port,
};
use denon_core::{
    CrossoverGroup, CrossoverSetting, DistanceUnit, SpeakerLayout, SpeakerSetup, TactileTransducer,
};
use denon_core::{
    EqualizerBands, EqualizerCurve, EqualizerSpeakers, EqualizerTarget, SpeakerCurves,
    equalizer_targets,
};

const DEADLINE: Duration = Duration::from_secs(30);

/// Names every type an application meets when it reads a snapshot.
fn read_everything(snapshot: &Snapshot) {
    let capabilities: Option<&Capabilities> = snapshot.capabilities.as_ref();
    let _: Option<u8> = capabilities.map(|capabilities| capabilities.zones);
    let state: &ReceiverState = &snapshot.state;
    let _: Option<&Identity> = state.identity.as_ref();
    let main: &ZoneState = &state.main;
    let _: Option<Volume> = main.volume;
    let _: Option<VolumeDisplay> = main.volume_display;
    let _: Option<&Source> = main.source.as_ref();
    let _: Option<&SleepTimer> = main.sleep.as_ref();
    let audio: &AudioState = &state.audio;
    let _: Option<&SoundMode> = audio.sound_mode.as_ref();
    let _: Option<&DynamicVolumeLevel> = audio.dynamic_volume.as_ref();
    let _: Option<&MultEqMode> = audio.mult_eq.as_ref();
    let _: Option<&SoundDetail> = audio.sound_details.values().next();
    let _: Option<&DiracSlotState> = audio.dirac_slots.values().next();
    let _: Option<(&Channel, &ChannelLevel)> = audio.channel_volumes.iter().next();
    let signal: &SignalState = &state.signal;
    let _: Option<&String> = signal.sample_rate.as_ref();
    let _: Option<&SourceInfo> = state.sources.values().next();
    let _: Option<&NowPlaying> = state.media.as_ref();
    let speaker_setup: &SpeakerSetup = &state.speaker_setup;
    let _: Option<&CrossoverSetting> = speaker_setup.crossovers.get(&CrossoverGroup::Front);
    let _: TactileTransducer = speaker_setup.tactile_transducer;
    let _ = |layout: SpeakerLayout| layout.unit == DistanceUnit::Metres;
    let _: Option<EqualizerSpeakers> = state.equalizer_speakers();
    let tenths: Option<EqualizerBands> = state.equalizer_curve(KnownChannel::FrontLeft);
    let target = EqualizerTarget::All;
    let curve = tenths.map(|tenths| EqualizerCurve { target, tenths });
    let _: Option<Command> = curve.map(Command::SetEqualizerCurve);
    let told: Option<SpeakerCurves> = state.speaker_curves(EqualizerTarget::All);
    let _: Option<Option<EqualizerBands>> = told.map(|told| told.common());
    let _: Option<EqualizerTarget> = equalizer_targets("FL").group;
    let zone2_settings: &Zone2Settings = &state.zone2_settings;
    let _: Option<Zone2Channels> = zone2_settings.channels;
    let _: Option<Zone2HdmiAudio> = zone2_settings.hdmi_audio;
    let _: Option<Zone2AutoStandby> = zone2_settings.auto_standby;
    let _ = Command::Zone2ChannelLevel {
        channel: Zone2Channel::FrontLeft,
        decibels: 0,
    };
    let _: Option<bool> = state.on_screen_menu;
    let _ = Command::MenuKey(MenuKey::Enter);
    let map: Option<&SpeakerMap> = state.speaker_map.as_ref();
    let _: Option<&ChannelCell> = map.and_then(|map| map.input_signal.first());
}

fn describe(changed: &Changed) -> &'static str {
    match changed {
        Changed::MacAddress(identifier) | Changed::SerialNumber(identifier) => {
            let _: &DeviceIdentifier = identifier;
            "identifier"
        }
        Changed::ZoneSource {
            source: Source::Known(KnownSource::Network),
            ..
        } => "HEOS source",
        Changed::SoundMode(SoundMode::Known(KnownSoundMode::Stereo)) => "stereo",
        Changed::DynamicVolume(DynamicVolumeLevel::Known(level)) => {
            let _: &KnownDynamicVolumeLevel = level;
            "dynamic volume"
        }
        Changed::MultEq(MultEqMode::Known(mode)) => {
            let _: &KnownMultEqMode = mode;
            "MultEQ"
        }
        Changed::SoundDetail(SoundDetail::DynamicCompression(level)) => {
            let _: &DynamicCompression = level;
            "compression"
        }
        Changed::ChannelVolume {
            channel: Channel::Known(KnownChannel::Center),
            ..
        } => "centre",
        Changed::SpeakerMap(map)
            if map
                .active_speakers
                .iter()
                .any(|cell| cell.presence == ChannelPresence::Active) =>
        {
            "speakers"
        }
        _ => "other",
    }
}

#[tokio::test]
async fn an_application_needs_only_denon_core() {
    let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let device_host = receiver.telnet_address().ip().to_string();
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: device_host.clone(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    let _: Startup = Startup::Full;
    let mut events = handle.subscribe();
    let online = async {
        while let Ok(event) = events.recv().await {
            if let Event::Changed(changed) = &event {
                describe(changed);
            }
            if event == Event::Connection(ConnectionState::Online) {
                return;
            }
        }
    };
    tokio::time::timeout(DEADLINE, online)
        .await
        .expect("online");
    read_everything(&handle.snapshot());

    let volume = Volume::from_telnet("50").expect("volume digits");
    let confirmation = handle
        .send(Command::SetVolume {
            zone: Zone::Main,
            volume,
        })
        .await
        .expect("volume set");
    assert_eq!(confirmation.line, "MV50");
    let _ = handle.send(Command::Query(QueryTarget::MainVolume)).await;

    let setup: XmlElement = handle.read_setup("globals", 12).await.expect("setup");
    assert!(!setup.children.is_empty());
    let slots: Vec<DiracSlot> = handle.read_dirac_slots().await.expect("Dirac slots");
    let _: Option<&DiracChannel> = slots.first().and_then(|slot| slot.gains_delays.first());
    let _: Vec<XmlElement> = handle
        .read_app_command(&["GetAllZoneVolume"])
        .await
        .expect("AppCommand");
    let _: Option<NowPlaying> = handle.read_now_playing().await.expect("now playing");
    let _: SpeakerMap = handle.read_speaker_map().await.expect("speaker map");

    let error = Error::from(ProtocolError::Malformed {
        reason: "example".to_owned(),
    });
    assert_eq!(error, Error::Malformed("example".to_owned()));
    handle.shutdown().await;

    let players: Vec<HeosPlayer> =
        discover_via_heos_with_port(&device_host, receiver.heos_address().port())
            .await
            .expect("discovery");
    assert_eq!(players.len(), 2);
    // Applications discover on the receiver's fixed HEOS port.
    let _discover = discover_via_heos;
    let _fetch_cover = denon_core::fetch_cover;
    let configuration = Configuration {
        devices: vec![DeviceConfiguration {
            name: "Listed".to_owned(),
            host: device_host,
            mac: None,
            web_control_url: None,
        }],
    };
    let devices = Devices::start(&configuration).expect("devices");
    assert!(devices.get("Listed").is_some());
    devices.shutdown().await;
}
