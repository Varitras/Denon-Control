#[cfg(test)]
mod tests {
    use denon_core::{
        BrowseEntry, BrowseEntryKind, Channel, ChannelLevel, ConnectionState, Connector,
        ConnectorKind, CrossoverGroup, CrossoverSetting, DeviceDetail, HdcpSetting,
        KnownAutoStandby, KnownChannel, KnownDimmerLevel, KnownSoundMode, KnownSoundModeCategory,
        KnownSource, LibraryIds, LibraryItem, LibraryItemKind, MenuMode, PlaybackCommand,
        QueueCommand, QueueMode, ReceiverState, SignalFormat, SleepTimer, Snapshot, SoundDetail,
        SoundMode, SoundModeCategory, SoundModeMenu, SoundModeMenuEntry, Source, SourceInfo,
        Volume, Zone, Zone2Channel, Zone2Setting, ZoneState, menu_sound_mode,
    };

    use super::*;
    use crate::model::device::DeviceModel;
    use crate::model::hdmi::HdmiSettingKind;
    use crate::model::inputs::InputValue;

    fn model_with(state: ReceiverState) -> DeviceModel {
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
                speaker_map_expected: false,
                hdmi_read: Default::default(),
            },
        )
    }

    fn volume(decibels: f32) -> Volume {
        Volume::from_decibels(decibels).unwrap()
    }

    fn level(decibels: f32) -> ChannelLevel {
        ChannelLevel::from_decibels(decibels).unwrap()
    }

    fn zone_state(state: &mut ReceiverState, zone: Zone) -> &mut ZoneState {
        match zone {
            Zone::Main => &mut state.main,
            Zone::Zone2 => &mut state.zone2,
        }
    }

    fn menu_with(name: &str, active: bool) -> SoundModeMenu {
        SoundModeMenu {
            entries: vec![SoundModeMenuEntry {
                category: SoundModeCategory::from_token("MOV"),
                number: 1,
                active,
                name: name.to_owned(),
            }],
            category: Some(SoundModeCategory::from_token("MOV")),
        }
    }

    fn restored(state: ReceiverState, action: &Action) -> Restore {
        restore_for(&model_with(state), action)
    }

    #[test]
    fn settings_restore_to_the_value_before() {
        let mut state = ReceiverState::default();
        state.main.volume = Some(volume(-35.0));
        state.zone2.volume = Some(volume(-42.0));
        state.main.muted = Some(false);
        state.main.source = Some(Source::from_token("TV"));
        let mut info = SourceInfo::default();
        info.hdcp = Some(HdcpSetting::Auto);
        info.level = Some(0);
        state.sources.insert("BD".to_owned(), info.clone());
        state.sources.insert("AUX2".to_owned(), info);

        let set = |action: Action| Restore::Set(vec![action]);
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetVolume {
                    zone: Zone::Main,
                    decibels: -28.0
                }
            ),
            set(Action::SetVolume {
                zone: Zone::Main,
                decibels: -35.0
            })
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetVolume {
                    zone: Zone::Zone2,
                    decibels: -30.0
                }
            ),
            set(Action::SetVolume {
                zone: Zone::Zone2,
                decibels: -42.0
            })
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::Mute {
                    zone: Zone::Main,
                    muted: true
                }
            ),
            set(Action::Mute {
                zone: Zone::Main,
                muted: false
            })
        );
        assert_eq!(
            restored(state.clone(), &Action::Source("BD".to_owned())),
            set(Action::Source("TV".to_owned()))
        );
        assert_eq!(
            restored(
                state.clone(),
                &Action::SetHdcp {
                    source: KnownSource::BluRay,
                    setting: HdcpSetting::Hdcp14
                }
            ),
            set(Action::SetHdcp {
                source: KnownSource::BluRay,
                setting: HdcpSetting::Auto
            })
        );
        assert_eq!(
            restored(
                state,
                &Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Level(3)
                }
            ),
            set(Action::SetSourceValue {
                source: KnownSource::Aux2,
                value: InputValue::Level(0)
            })
        );
    }

    #[test]
    fn steps_restore_with_opposite_steps() {
        let mut state = ReceiverState::default();
        state.main.volume = Some(volume(-30.0));
        let channel_step = Action::StepChannelLevel {
            channel: KnownChannel::Center,
            up: true,
        };
        assert_eq!(
            restored(state.clone(), &channel_step),
            Restore::Steps(vec![Action::StepChannelLevel {
                channel: KnownChannel::Center,
                up: false
            }])
        );
        let volume_step = Action::StepVolume {
            zone: Zone::Main,
            up: false,
        };
        assert_eq!(
            restored(state, &volume_step),
            Restore::Set(vec![Action::SetVolume {
                zone: Zone::Main,
                decibels: -30.0
            }])
        );
    }

    #[test]
    fn sound_mode_restores_through_the_menu_when_not_directly_settable() {
        let menu_mode = KnownSoundMode::DolbyAudioDolbySurround;
        assert_eq!(
            menu_sound_mode("Dolby Surround"),
            Some(MenuMode {
                mode: menu_mode,
                direct: false
            })
        );
        let action = Action::SoundMode(KnownSoundMode::Matrix);

        let mut direct = ReceiverState::default();
        direct.audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        assert_eq!(
            restored(direct, &action),
            Restore::Set(vec![Action::SoundMode(KnownSoundMode::Stereo)])
        );

        let mut through_menu = ReceiverState::default();
        through_menu.audio.sound_mode = Some(SoundMode::Known(menu_mode));
        through_menu.audio.sound_mode_menu = Some(menu_with("Dolby Surround", true));
        let entry = Action::SoundModeEntry {
            category: KnownSoundModeCategory::Music,
            name: "Stereo".to_owned(),
        };
        let expected = Restore::Set(vec![Action::SoundModeEntry {
            category: KnownSoundModeCategory::Movie,
            name: "Dolby Surround".to_owned(),
        }]);
        assert_eq!(restored(through_menu.clone(), &action), expected);
        assert_eq!(restored(through_menu.clone(), &entry), expected);

        through_menu.audio.sound_mode_menu = None;
        assert_eq!(restored(through_menu.clone(), &action), Restore::Unknown);
        through_menu.audio.sound_mode_menu = Some(menu_with("Dolby Surround", false));
        assert_eq!(restored(through_menu, &action), Restore::Unknown);
        assert_eq!(
            restored(ReceiverState::default(), &action),
            Restore::Unknown
        );
    }

    #[test]
    fn an_unread_value_is_unknown() {
        let state = ReceiverState::default();
        let unread = [
            Action::SetVolume {
                zone: Zone::Main,
                decibels: -20.0,
            },
            Action::Mute {
                zone: Zone::Zone2,
                muted: true,
            },
            Action::Dirac(Some(1)),
            Action::SpeakerDistance {
                channel: KnownChannel::Center,
                raw: 300,
            },
            Action::SetHdcp {
                source: KnownSource::Game1,
                setting: HdcpSetting::Auto,
            },
            Action::SetSourceValue {
                source: KnownSource::Aux1,
                value: InputValue::Used(true),
            },
        ];
        for action in unread {
            assert_eq!(
                restored(state.clone(), &action),
                Restore::Unknown,
                "{action:?}"
            );
        }
        let model = model_with(state);
        assert_eq!(
            reported(&model, &group_key(&Action::Lfe(-3))),
            None::<Reported>
        );
    }

    #[test]
    fn a_running_sleep_timer_is_unknown() {
        let sleep = Action::Sleep {
            zone: Zone::Main,
            minutes: Some(30),
        };
        let mut state = ReceiverState::default();
        state.main.sleep = Some(SleepTimer::Minutes(45));
        assert_eq!(restored(state.clone(), &sleep), Restore::Unknown);
        state.main.sleep = Some(SleepTimer::Off);
        assert_eq!(
            restored(state, &sleep),
            Restore::Set(vec![Action::Sleep {
                zone: Zone::Main,
                minutes: None
            }])
        );
    }

    fn ids() -> LibraryIds {
        LibraryIds {
            source_id: 1,
            container_id: None,
            media_id: None,
            preset: None,
        }
    }

    fn library_item() -> LibraryItem {
        LibraryItem {
            name: "Station".to_owned(),
            kind: LibraryItemKind::Station,
            ids: ids(),
        }
    }

    fn browse_entry() -> BrowseEntry {
        BrowseEntry {
            name: "Track".to_owned(),
            kind: BrowseEntryKind::Track,
            ids: ids(),
            playable: true,
            container: false,
        }
    }

    #[test]
    fn actions_without_a_value_are_not_reversible() {
        let state = ReceiverState::default();
        let without_value = [
            Action::QuickSelect(2),
            Action::Zone2QuickSelect(1),
            Action::Playback(PlaybackCommand::Next),
            Action::PlayLibraryItem {
                item: library_item(),
                switch_to_net: false,
            },
            Action::PlayBrowseEntry {
                entry: browse_entry(),
                mode: QueueMode::PlayNow,
                switch_to_net: false,
            },
            Action::AddFavourite,
            Action::RemoveFavourite(library_item()),
            Action::Queue(QueueCommand::Clear),
        ];
        for action in without_value {
            assert!(records(&action), "{action:?}");
            assert!(
                matches!(restored(state.clone(), &action), Restore::NotReversible(_)),
                "{action:?}"
            );
        }
        for action in [
            Action::RefreshHdmi,
            Action::ExtendQueue,
            Action::OpenLibrary,
        ] {
            assert!(!records(&action), "{action:?}");
        }
    }

    #[test]
    fn hdcp_of_two_sources_has_two_keys() {
        let hdcp = |source| Action::SetHdcp {
            source,
            setting: HdcpSetting::Auto,
        };
        let blu_ray = group_key(&hdcp(KnownSource::BluRay));
        assert_eq!(
            blu_ray,
            GroupKey::Hdmi(HdmiSettingKind::Hdcp, KnownSource::BluRay)
        );
        assert_ne!(blu_ray, group_key(&hdcp(KnownSource::Game1)));
        assert_eq!(blu_ray, group_key(&hdcp(KnownSource::BluRay)));
        let format = Action::SetSignalFormat {
            source: KnownSource::BluRay,
            format: SignalFormat::Standard,
        };
        assert_ne!(blu_ray, group_key(&format));
    }

    #[test]
    fn a_zone_groups_by_its_control() {
        let volume_set = Action::SetVolume {
            zone: Zone::Main,
            decibels: -20.0,
        };
        let volume_step = Action::StepVolume {
            zone: Zone::Main,
            up: true,
        };
        assert_eq!(group_key(&volume_set), group_key(&volume_step));
        assert_eq!(
            group_key(&volume_set),
            GroupKey::Control(volume_set.control())
        );
    }

    fn baseline() -> ReceiverState {
        let mut state = ReceiverState {
            system_power: Some(true),
            ..Default::default()
        };
        for zone in [Zone::Main, Zone::Zone2] {
            let zone_values = zone_state(&mut state, zone);
            zone_values.power = Some(true);
            zone_values.volume = Some(volume(-35.0));
            zone_values.muted = Some(false);
            zone_values.source = Some(Source::from_token("TV"));
            zone_values.sleep = Some(SleepTimer::Off);
        }
        let audio = &mut state.audio;
        audio.sound_mode = Some(SoundMode::Known(KnownSoundMode::Stereo));
        audio.sound_mode_menu = Some(menu_with("Dolby Surround", false));
        audio.tone_control = Some(false);
        audio.bass = Some(0);
        audio.treble = Some(0);
        audio.subwoofer_mode = Some(false);
        audio.subwoofer_levels.insert(1, level(0.0));
        audio.dirac_active_slot = Some(None);
        audio.lfe = Some(0);
        audio
            .channel_volumes
            .insert(Channel::Known(KnownChannel::FrontLeft), level(0.0));
        audio.sound_details.insert(
            SoundDetail::AudioDelay(0).kind(),
            SoundDetail::AudioDelay(0),
        );
        state.zone2_settings.bass = Some(0);
        state.zone2_settings.treble = Some(0);
        state.zone2_settings.front_left = Some(0);
        state.zone2_settings.front_right = Some(0);
        state.zone2_settings.high_pass = Some(false);
        let setup = &mut state.speaker_setup;
        setup
            .levels
            .insert(Channel::Known(KnownChannel::FrontLeft), level(0.0));
        setup
            .distances
            .insert(Channel::Known(KnownChannel::FrontLeft), 300);
        setup
            .crossovers
            .insert(CrossoverGroup::Front, CrossoverSetting::Hertz(80));
        setup.tactile_transducer.level = Some(0);
        setup.tactile_transducer.low_pass = Some(80);
        state.device.dimmer = Some(denon_core::DimmerLevel::Known(KnownDimmerLevel::Bright));
        state.device.auto_standby = Some(denon_core::AutoStandby::Known(KnownAutoStandby::Off));
        state.device.details.insert(
            DeviceDetail::Upscaler(false).kind(),
            DeviceDetail::Upscaler(false),
        );
        let info = SourceInfo {
            name: Some("Source".to_owned()),
            used: Some(true),
            level: Some(0),
            hdcp: Some(HdcpSetting::Auto),
            signal_format: Some(SignalFormat::Standard),
            ..Default::default()
        };
        for source in [KnownSource::BluRay, KnownSource::Aux2] {
            state
                .sources
                .insert(source.token().to_owned(), info.clone());
        }
        state
    }

    /// What the action does to the state once the receiver took it, as the receiver echoes it.
    /// Every `Action` is named, so a new variant fails to compile here until it is decided.
    fn apply(state: &mut ReceiverState, action: &Action) {
        match action {
            Action::ZonePower { zone, on } => zone_state(state, *zone).power = Some(*on),
            Action::SystemPower { on } => state.system_power = Some(*on),
            Action::SetVolume { zone, decibels } => {
                zone_state(state, *zone).volume = Some(volume(*decibels));
            }
            Action::StepVolume { zone, up } => {
                let step = zone.volume_step_decibels();
                let values = zone_state(state, *zone);
                let current = values.volume.unwrap().decibels();
                values.volume = Some(volume(if *up { current + step } else { current - step }));
            }
            Action::Mute { zone, muted } => zone_state(state, *zone).muted = Some(*muted),
            Action::Source(token) => state.main.source = Some(Source::from_token(token)),
            Action::SoundMode(mode) => state.audio.sound_mode = Some(SoundMode::Known(*mode)),
            Action::SoundModeEntry { category, name } => {
                let category = SoundModeCategory::Known(*category);
                let menu = state.audio.sound_mode_menu.as_mut().unwrap();
                for entry in &mut menu.entries {
                    entry.active = entry.name == *name && entry.category == category;
                }
                let mode = menu_sound_mode(name).unwrap().mode;
                state.audio.sound_mode = Some(SoundMode::Known(mode));
            }
            Action::ToneControl(on) => state.audio.tone_control = Some(*on),
            Action::Bass(decibels) => state.audio.bass = Some(*decibels),
            Action::Treble(decibels) => state.audio.treble = Some(*decibels),
            Action::SubwooferLevel { index, decibels } => {
                state
                    .audio
                    .subwoofer_levels
                    .insert(*index, level(*decibels));
            }
            Action::SubwooferMode(on) => state.audio.subwoofer_mode = Some(*on),
            Action::Dirac(slot) => state.audio.dirac_active_slot = Some(*slot),
            Action::Sleep { zone, minutes } => {
                zone_state(state, *zone).sleep = Some(match minutes {
                    Some(minutes) => SleepTimer::Minutes(*minutes),
                    None => SleepTimer::Off,
                });
            }
            Action::Zone2Source(token) => state.zone2.source = Some(Source::from_token(token)),
            Action::Lfe(decibels) => state.audio.lfe = Some(*decibels),
            Action::Dimmer(dimmer) => {
                state.device.dimmer = Some(denon_core::DimmerLevel::Known(*dimmer));
            }
            Action::AutoStandby(standby) => {
                state.device.auto_standby = Some(denon_core::AutoStandby::Known(*standby));
            }
            Action::StepChannelLevel { channel, up } => {
                let key = Channel::Known(*channel);
                let step = if *up { 0.5 } else { -0.5 };
                let current = state.audio.channel_volumes[&key].decibels();
                state
                    .audio
                    .channel_volumes
                    .insert(key, level(current + step));
            }
            Action::Zone2Bass(decibels) => state.zone2_settings.bass = Some(*decibels),
            Action::Zone2Treble(decibels) => state.zone2_settings.treble = Some(*decibels),
            Action::Zone2ChannelLevel { channel, decibels } => match channel {
                Zone2Channel::FrontLeft => state.zone2_settings.front_left = Some(*decibels),
                Zone2Channel::FrontRight => state.zone2_settings.front_right = Some(*decibels),
            },
            Action::SpeakerLevel { channel, decibels } => {
                let key = Channel::Known(*channel);
                state.speaker_setup.levels.insert(key, level(*decibels));
            }
            Action::SpeakerDistance { channel, raw } => {
                let key = Channel::Known(*channel);
                state.speaker_setup.distances.insert(key, *raw);
            }
            Action::Crossover { group, hertz } => {
                let setting = CrossoverSetting::Hertz(*hertz);
                state.speaker_setup.crossovers.insert(*group, setting);
            }
            Action::TactileTransducerLevel(decibels) => {
                state.speaker_setup.tactile_transducer.level = Some(*decibels);
            }
            Action::TactileTransducerLowPass(hertz) => {
                state.speaker_setup.tactile_transducer.low_pass = Some(*hertz);
            }
            Action::SetSoundDetail(detail) => {
                state.audio.sound_details.insert(detail.kind(), *detail);
            }
            Action::SetZone2Setting(setting) => apply_zone2_setting(state, *setting),
            Action::SetDeviceDetail(detail) => {
                state.device.details.insert(detail.kind(), *detail);
            }
            Action::SetSourceValue { source, value } => {
                let info = state.sources.get_mut(source.token()).unwrap();
                match value {
                    InputValue::Name(name) => info.name = Some(name.clone()),
                    InputValue::Used(used) => info.used = Some(*used),
                    InputValue::Connector(kind, connector) => {
                        info.connectors.insert(*kind, *connector);
                    }
                    InputValue::InputMode(mode) => info.input_mode = Some(mode.clone()),
                    InputValue::Level(level) => info.level = Some(*level),
                }
            }
            Action::SetHdcp { source, setting } => {
                state.sources.get_mut(source.token()).unwrap().hdcp = Some(setting.clone());
            }
            Action::SetSignalFormat { source, format } => {
                state.sources.get_mut(source.token()).unwrap().signal_format = Some(format.clone());
            }
            Action::QuickSelect(_)
            | Action::Zone2QuickSelect(_)
            | Action::Playback(_)
            | Action::PlayLibraryItem { .. }
            | Action::PlayBrowseEntry { .. }
            | Action::AddFavourite
            | Action::RemoveFavourite(_)
            | Action::OpenLibrary
            | Action::Queue(_)
            | Action::ExtendQueue
            | Action::RefreshHdmi => {}
        }
    }

    fn apply_zone2_setting(state: &mut ReceiverState, setting: Zone2Setting) {
        let settings = &mut state.zone2_settings;
        match setting {
            Zone2Setting::Bass(decibels) => settings.bass = Some(decibels),
            Zone2Setting::Treble(decibels) => settings.treble = Some(decibels),
            Zone2Setting::ChannelLevel { channel, decibels } => match channel {
                Zone2Channel::FrontLeft => settings.front_left = Some(decibels),
                Zone2Channel::FrontRight => settings.front_right = Some(decibels),
            },
            Zone2Setting::Channels(channels) => settings.channels = Some(channels),
            Zone2Setting::HighPass(on) => settings.high_pass = Some(on),
            Zone2Setting::HdmiAudio(audio) => settings.hdmi_audio = Some(audio),
            Zone2Setting::AutoStandby(standby) => settings.auto_standby = Some(standby),
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Expected {
        Set,
        Steps,
        NotReversible,
        Unrecorded,
    }

    /// One sample per `Action` variant, each changing a value of `baseline`.
    fn samples() -> Vec<(Action, Expected)> {
        use Expected::{NotReversible, Set, Steps, Unrecorded};
        let down = Zone::Main;
        vec![
            (
                Action::ZonePower {
                    zone: Zone::Zone2,
                    on: false,
                },
                Set,
            ),
            (Action::SystemPower { on: false }, Set),
            (
                Action::SetVolume {
                    zone: down,
                    decibels: -20.0,
                },
                Set,
            ),
            (
                Action::StepVolume {
                    zone: Zone::Zone2,
                    up: true,
                },
                Set,
            ),
            (
                Action::Mute {
                    zone: down,
                    muted: true,
                },
                Set,
            ),
            (Action::Source("BD".to_owned()), Set),
            (Action::SoundMode(KnownSoundMode::Matrix), Set),
            (
                Action::SoundModeEntry {
                    category: KnownSoundModeCategory::Movie,
                    name: "Dolby Surround".to_owned(),
                },
                Set,
            ),
            (Action::ToneControl(true), Set),
            (Action::Bass(4), Set),
            (Action::Treble(-2), Set),
            (
                Action::SubwooferLevel {
                    index: 1,
                    decibels: 2.5,
                },
                Set,
            ),
            (Action::SubwooferMode(true), Set),
            (Action::Dirac(Some(2)), Set),
            (Action::QuickSelect(2), NotReversible),
            (
                Action::Sleep {
                    zone: down,
                    minutes: Some(30),
                },
                Set,
            ),
            (Action::Zone2Source("NET".to_owned()), Set),
            (Action::Zone2QuickSelect(1), NotReversible),
            (Action::Lfe(-4), Set),
            (Action::Dimmer(KnownDimmerLevel::Dark), Set),
            (Action::AutoStandby(KnownAutoStandby::Minutes30), Set),
            (
                Action::StepChannelLevel {
                    channel: KnownChannel::FrontLeft,
                    up: true,
                },
                Steps,
            ),
            (Action::Zone2Bass(3), Set),
            (Action::Zone2Treble(3), Set),
            (
                Action::Zone2ChannelLevel {
                    channel: Zone2Channel::FrontRight,
                    decibels: 2,
                },
                Set,
            ),
            (
                Action::SpeakerLevel {
                    channel: KnownChannel::FrontLeft,
                    decibels: -1.5,
                },
                Set,
            ),
            (
                Action::SpeakerDistance {
                    channel: KnownChannel::FrontLeft,
                    raw: 350,
                },
                Set,
            ),
            (
                Action::Crossover {
                    group: CrossoverGroup::Front,
                    hertz: 100,
                },
                Set,
            ),
            (Action::TactileTransducerLevel(4), Set),
            (Action::TactileTransducerLowPass(120), Set),
            (Action::SetSoundDetail(SoundDetail::AudioDelay(40)), Set),
            (Action::SetZone2Setting(Zone2Setting::HighPass(true)), Set),
            (Action::SetDeviceDetail(DeviceDetail::Upscaler(true)), Set),
            (Action::Playback(PlaybackCommand::Next), NotReversible),
            (
                Action::PlayLibraryItem {
                    item: library_item(),
                    switch_to_net: false,
                },
                NotReversible,
            ),
            (
                Action::PlayBrowseEntry {
                    entry: browse_entry(),
                    mode: QueueMode::PlayNow,
                    switch_to_net: false,
                },
                NotReversible,
            ),
            (Action::AddFavourite, NotReversible),
            (Action::RemoveFavourite(library_item()), NotReversible),
            (Action::OpenLibrary, Unrecorded),
            (Action::Queue(QueueCommand::Clear), NotReversible),
            (Action::ExtendQueue, Unrecorded),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Level(3),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Name("Turntable".to_owned()),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Used(false),
                },
                Set,
            ),
            (
                Action::SetSourceValue {
                    source: KnownSource::Aux2,
                    value: InputValue::Connector(ConnectorKind::Hdmi, Connector::Hdmi(2)),
                },
                Set,
            ),
            (
                Action::SetHdcp {
                    source: KnownSource::BluRay,
                    setting: HdcpSetting::Hdcp14,
                },
                Set,
            ),
            (
                Action::SetSignalFormat {
                    source: KnownSource::BluRay,
                    format: SignalFormat::Enhanced,
                },
                Set,
            ),
            (Action::RefreshHdmi, Unrecorded),
        ]
    }

    #[test]
    fn every_action_is_decided() {
        for (action, expected) in samples() {
            let before_state = baseline();
            let model = model_with(before_state.clone());
            assert_eq!(
                records(&action),
                expected != Expected::Unrecorded,
                "{action:?}"
            );
            let restore = restore_for(&model, &action);
            let actions = match (expected, restore) {
                (Expected::Set, Restore::Set(actions))
                | (Expected::Steps, Restore::Steps(actions)) => actions,
                (Expected::NotReversible | Expected::Unrecorded, Restore::NotReversible(_)) => {
                    continue;
                }
                (expected, restore) => panic!("{action:?}: expected {expected:?}, got {restore:?}"),
            };
            let key = group_key(&action);
            let before = reported(&model, &key).expect("a reported value before");
            let mut state = before_state;
            apply(&mut state, &action);
            let after = reported(&model_with(state.clone()), &key);
            assert_ne!(
                after,
                Some(before.clone()),
                "{action:?} must change the value"
            );
            for restore in &actions {
                apply(&mut state, restore);
            }
            assert_eq!(
                reported(&model_with(state), &key),
                Some(before),
                "{action:?} must round trip"
            );
        }
    }
}
