use std::collections::BTreeSet;

use denon_protocol::HdmiList;
use denon_protocol::{
    AudysseySetting, CROSSOVER_HERTZ, Capabilities, ChannelLevel, CoalescingKey, Command,
    ConfirmationRule, Connector, ConnectorKind, CrossoverGroup, DeviceDetail, DeviceDetailKind,
    EqualizerCurve, EqualizerTarget, HdcpSetting, HdmiOutput, HdmiSignalField, HdmiTelevisionField,
    KnownAutoStandby, KnownChannel, KnownDimmerLevel, KnownDynamicVolumeLevel, KnownMultEqMode,
    KnownSoundMode, KnownSoundModeCategory, KnownSource, MENU_NAMES, MenuKey, MenuMask,
    ProtocolError, QueryTarget, REFERENCE_LEVEL_DECIBELS, ReceiverState, SETTABLE_MULT_EQ_MODES,
    SETTABLE_SETUP_VALUES, SetupQuery, SetupValueKind, SignalFormat, SoundDetail, SoundDetailKind,
    SoundMode, Source, SourceInputMode, SourceName, SpeakerSetupKind, StateChange, TriggerEntry,
    Volume, Zone, Zone2Channel, Zone2Setting, Zone2SettingKind, encode, parse_line,
    unread_value_query,
};

const NOT_YET_KNOWN: &str = "capabilities not yet known";

fn capabilities(has_dirac: bool, zones: u8) -> Capabilities {
    Capabilities {
        model: "AVC-TEST".to_owned(),
        mac: None,
        zones,
        has_dirac,
        has_audyssey: !has_dirac,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

/// The one model every set was tried on.
fn dirac_model() -> Capabilities {
    Capabilities {
        model: "AVC-X3800H".to_owned(),
        ..capabilities(true, 2)
    }
}

fn audyssey_model() -> Capabilities {
    capabilities(false, 2)
}

fn volume(digits: &str) -> Volume {
    Volume::from_telnet(digits).unwrap()
}

fn level(digits: &str) -> ChannelLevel {
    ChannelLevel::from_telnet(digits).unwrap()
}

fn encoded(command: Command) -> String {
    // No model takes the sets of both room corrections.
    let model = match command {
        Command::SetAudyssey(_) => audyssey_model(),
        _ => dirac_model(),
    };
    encode(&command, Some(&model)).unwrap_or_else(|error| panic!("{command:?}: {error}"))
}

fn is_out_of_range(command: Command, capabilities: &Capabilities) -> bool {
    matches!(
        encode(&command, Some(capabilities)),
        Err(ProtocolError::OutOfRange { .. })
    )
}

fn is_unsupported(command: Command, capabilities: Option<&Capabilities>) -> bool {
    matches!(
        encode(&command, capabilities),
        Err(ProtocolError::Unsupported { .. })
    )
}

#[test]
fn encodes_zone_power_not_system_power() {
    assert_eq!(
        encoded(Command::ZonePower {
            zone: Zone::Main,
            on: true
        }),
        "ZMON"
    );
    assert_eq!(
        encoded(Command::ZonePower {
            zone: Zone::Main,
            on: false
        }),
        "ZMOFF"
    );
    assert_eq!(
        encoded(Command::ZonePower {
            zone: Zone::Zone2,
            on: true
        }),
        "Z2ON"
    );
    assert_eq!(
        encoded(Command::ZonePower {
            zone: Zone::Zone2,
            on: false
        }),
        "Z2OFF"
    );
}

#[test]
fn system_power_is_explicit() {
    assert_eq!(encoded(Command::SystemPower { on: true }), "PWON");
    assert_eq!(encoded(Command::SystemPower { on: false }), "PWSTANDBY");
}

#[test]
fn volume_encodes_half_steps() {
    let set = |zone, digits| Command::SetVolume {
        zone,
        volume: volume(digits),
    };
    assert_eq!(encoded(set(Zone::Main, "555")), "MV555");
    assert_eq!(encoded(set(Zone::Main, "05")), "MV05");
    assert_eq!(encoded(set(Zone::Main, "00")), "MV00");
    assert_eq!(encoded(set(Zone::Zone2, "40")), "Z240");
}

#[test]
fn zone2_volume_is_whole_decibels_only() {
    let half_step = Command::SetVolume {
        zone: Zone::Zone2,
        volume: volume("405"),
    };
    assert_eq!(
        encode(&half_step, Some(&dirac_model())),
        Err(ProtocolError::Unsupported {
            reason: "zone 2 accepts whole dB only".to_owned()
        })
    );
}

#[test]
fn volume_above_maximum_refused() {
    let mut limited = dirac_model();
    limited.maximum_volume = Some(volume("84"));
    let main = |digits| Command::SetVolume {
        zone: Zone::Main,
        volume: volume(digits),
    };
    assert_eq!(encode(&main("84"), Some(&limited)).unwrap(), "MV84");
    assert!(is_out_of_range(main("845"), &limited));
    assert!(is_out_of_range(main("85"), &limited));
}

#[test]
fn volume_above_sheet_range_refused_while_maximum_unknown() {
    let main = |digits| Command::SetVolume {
        zone: Zone::Main,
        volume: volume(digits),
    };
    assert_eq!(encoded(main("98")), "MV98");
    assert!(is_out_of_range(main("985"), &dirac_model()));
    assert!(matches!(
        encode(&main("99"), None),
        Err(ProtocolError::OutOfRange { .. })
    ));
    let zone2 = Command::SetVolume {
        zone: Zone::Zone2,
        volume: volume("99"),
    };
    assert!(is_out_of_range(zone2, &dirac_model()));
}

/// The refusal named the absolute scale ("85 outside 0..=84") while the user
/// entered decibels.
#[test]
fn volume_above_the_limit_is_reported_in_decibels() {
    let mut limited = dirac_model();
    limited.maximum_volume = Some(volume("84"));
    let main = Command::SetVolume {
        zone: Zone::Main,
        volume: volume("85"),
    };
    assert_eq!(
        encode(&main, Some(&limited)),
        Err(ProtocolError::OutOfRange {
            value: "5".to_owned(),
            minimum: "-80".to_owned(),
            maximum: "4".to_owned(),
        })
    );
}

#[test]
fn main_zone_maximum_does_not_limit_zone2() {
    let mut limited = dirac_model();
    limited.maximum_volume = Some(volume("40"));
    let zone2 = Command::SetVolume {
        zone: Zone::Zone2,
        volume: volume("60"),
    };
    assert_eq!(encode(&zone2, Some(&limited)).unwrap(), "Z260");
}

#[test]
fn volume_steps_and_mute() {
    let step = |zone, up| Command::StepVolume { zone, up };
    assert_eq!(encoded(step(Zone::Main, true)), "MVUP");
    assert_eq!(encoded(step(Zone::Main, false)), "MVDOWN");
    assert_eq!(encoded(step(Zone::Zone2, true)), "Z2UP");
    assert_eq!(encoded(step(Zone::Zone2, false)), "Z2DOWN");
    let mute = |zone, muted| Command::Mute { zone, muted };
    assert_eq!(encoded(mute(Zone::Main, true)), "MUON");
    assert_eq!(encoded(mute(Zone::Main, false)), "MUOFF");
    assert_eq!(encoded(mute(Zone::Zone2, true)), "Z2MUON");
    assert_eq!(encoded(mute(Zone::Zone2, false)), "Z2MUOFF");
}

#[test]
fn source_selection_uses_sheet_tokens() {
    let select = |known| Command::SelectSource {
        zone: Zone::Main,
        source: Source::Known(known),
    };
    assert_eq!(encoded(select(KnownSource::SatelliteCable)), "SISAT/CBL");
    assert_eq!(encoded(select(KnownSource::Tv)), "SITV");
    assert_eq!(encoded(select(KnownSource::Game1)), "SIGAME1");
    assert_eq!(encoded(select(KnownSource::Bluetooth)), "SIBT");
    let follow_main = select(KnownSource::FollowMainZone);
    assert!(is_unsupported(follow_main, Some(&dirac_model())));
    let unknown = Command::SelectSource {
        zone: Zone::Main,
        source: Source::Unknown("DVD".to_owned()),
    };
    assert!(is_unsupported(unknown, Some(&dirac_model())));
}

#[test]
fn zone2_source_selection() {
    let select = |known| Command::SelectSource {
        zone: Zone::Zone2,
        source: Source::Known(known),
    };
    assert_eq!(encoded(select(KnownSource::Tuner)), "Z2TUNER");
    assert_eq!(encoded(select(KnownSource::FollowMainZone)), "Z2SOURCE");
    assert_eq!(encoded(select(KnownSource::SatelliteCable)), "Z2SAT/CBL");
    // Zone 2 does not offer TV (no echo on the X3800H, 2026-10-20).
    assert!(is_unsupported(
        select(KnownSource::Tv),
        Some(&dirac_model())
    ));
    assert!(is_unsupported(
        select(KnownSource::Tuner),
        Some(&capabilities(true, 1))
    ));
}

#[test]
fn lfe_dimmer_auto_standby_and_channel_steps() {
    assert_eq!(encoded(Command::Lfe(0)), "PSLFE 00");
    assert_eq!(encoded(Command::Lfe(-10)), "PSLFE 10");
    assert!(is_out_of_range(Command::Lfe(1), &dirac_model()));
    assert!(is_out_of_range(Command::Lfe(-11), &dirac_model()));
    assert_eq!(encoded(Command::Dimmer(KnownDimmerLevel::Dark)), "DIM DAR");
    assert_eq!(
        encoded(Command::Dimmer(KnownDimmerLevel::Bright)),
        "DIM BRI"
    );
    assert_eq!(
        encoded(Command::AutoStandby(KnownAutoStandby::Minutes15)),
        "STBY15M"
    );
    assert_eq!(
        encoded(Command::AutoStandby(KnownAutoStandby::Off)),
        "STBYOFF"
    );
    let step = |channel, up| Command::StepChannelLevel { channel, up };
    assert_eq!(encoded(step(KnownChannel::FrontLeft, true)), "CVFL UP");
    assert_eq!(encoded(step(KnownChannel::Subwoofer2, false)), "CVSW2 DOWN");
}

#[test]
fn a_channel_step_is_confirmed_by_its_channel_in_the_answer_list() {
    let step = Command::StepChannelLevel {
        channel: KnownChannel::FrontLeft,
        up: true,
    };
    assert!(confirms(&step, "CVFL 505"));
    assert!(!confirms(&step, "CVFR 50"));
    assert!(!confirms(&step, "CVEND"));
}

#[test]
fn sound_mode_selection_uses_sheet_tokens() {
    let select = |known| Command::SelectSoundMode(SoundMode::Known(known));
    assert_eq!(encoded(select(KnownSoundMode::Stereo)), "MSSTEREO");
    assert_eq!(
        encoded(select(KnownSoundMode::MultiChannelStereo)),
        "MSMCH STEREO"
    );
    let injected = Command::SelectSoundMode(SoundMode::Unknown("STEREO\rPWSTANDBY".to_owned()));
    assert!(is_unsupported(injected, Some(&dirac_model())));
}

/// Only the modes whose `MS` set the receiver echoed are sent directly; every other token is
/// ignored as a set or lands on another mode (`MULTI CH IN` recalls the variant used last).
#[test]
fn sound_modes_without_an_echoed_set_are_not_encodable() {
    for &mode in KnownSoundMode::ALL {
        let command = Command::SelectSoundMode(SoundMode::Known(mode));
        let echoed = MENU_NAMES
            .iter()
            .any(|(_, listed)| listed.direct && listed.mode == mode);
        assert_eq!(
            !is_unsupported(command, Some(&dirac_model())),
            echoed,
            "{mode:?}"
        );
    }
}

#[test]
fn sound_mode_meta_tokens_are_not_encodable() {
    for token in [
        "MOVIE", "MUSIC", "GAME", "AUTO", "STANDARD", "LEFT", "RIGHT",
    ] {
        let command = Command::SelectSoundMode(SoundMode::from_token(token));
        assert!(
            is_unsupported(command, Some(&dirac_model())),
            "{token:?} echoes the resulting mode, so it cannot be confirmed"
        );
    }
}

#[test]
fn sound_mode_categories_and_steps() {
    let category = |known| encoded(Command::SelectSoundModeCategory(known));
    assert_eq!(category(KnownSoundModeCategory::Movie), "MSMOVIE");
    assert_eq!(category(KnownSoundModeCategory::Music), "MSMUSIC");
    assert_eq!(category(KnownSoundModeCategory::Game), "MSGAME");
    assert_eq!(category(KnownSoundModeCategory::Pure), "MSDIRECT");
    assert_eq!(encoded(Command::StepSoundMode { forward: true }), "MSRIGHT");
    assert_eq!(encoded(Command::StepSoundMode { forward: false }), "MSLEFT");
    assert_eq!(
        encoded(Command::Query(QueryTarget::SoundModeMenu)),
        "OPSMLALL ?"
    );
    assert_eq!(
        encoded(Command::Query(QueryTarget::SoundModeCategory)),
        "SSSMG ?"
    );
}

#[test]
fn sound_mode_steps_are_confirmed_by_the_resulting_mode() {
    let step = Command::StepSoundMode { forward: true };
    assert!(confirms(&step, "MSDOLBY AUDIO-DD+DSUR"));
    assert!(!confirms(&step, "SSSMG MUS"));
    let movie = Command::SelectSoundModeCategory(KnownSoundModeCategory::Movie);
    assert!(confirms(&movie, "MSDOLBY AUDIO-DD"));
    // A recall to a mode with the same token may change only the category (not verified).
    assert!(confirms(&movie, "SSSMG MOV"));
    assert!(!confirms(&step, "SSSMG MOV"));
    let menu = Command::Query(QueryTarget::SoundModeMenu);
    assert!(!confirms(&menu, "OPSMLALL MUS091Stereo"));
    assert!(confirms(&menu, "OPSMLALL END"));
}

/// The form of each was set and echoed on the X3600H (2027-01-01).
#[test]
fn audyssey_values_are_set_in_the_form_the_receiver_tells_them() {
    let lines: Vec<String> = audyssey_settings()
        .into_iter()
        .map(|setting| encoded(Command::SetAudyssey(setting)))
        .collect();
    assert_eq!(
        lines,
        [
            "PSDYNEQ ON",
            "PSDYNEQ OFF",
            "PSDYNVOL OFF",
            "PSDYNVOL LIT",
            "PSDYNVOL MED",
            "PSDYNVOL HEV",
            "PSMULTEQ:AUDYSSEY",
            "PSMULTEQ:BYP.LR",
            "PSMULTEQ:FLAT",
            "PSMULTEQ:OFF",
            "PSREFLEV 0",
            "PSREFLEV 5",
            "PSREFLEV 10",
            "PSREFLEV 15",
        ]
    );
}

#[test]
fn an_audyssey_value_the_receiver_does_not_offer_is_refused() {
    let mut refused = vec![AudysseySetting::MultEq(KnownMultEqMode::Manual)];
    refused.extend([1, 4, 20, u8::MAX].map(AudysseySetting::ReferenceLevel));
    for setting in refused {
        let command = Command::SetAudyssey(setting);
        assert!(
            is_unsupported(command, Some(&audyssey_model())),
            "{setting:?}"
        );
    }
}

/// The X3800H answers the queries of these values and names Audyssey among its functions, but takes
/// none of the sets (2026-10-23).
#[test]
fn audyssey_is_set_on_a_model_with_audyssey_and_without_dirac_only() {
    let both = Capabilities {
        has_audyssey: true,
        ..dirac_model()
    };
    let neither = Capabilities {
        has_audyssey: false,
        ..audyssey_model()
    };
    for model in [Some(&both), Some(&neither), None] {
        for setting in audyssey_settings() {
            assert!(
                is_unsupported(Command::SetAudyssey(setting), model),
                "{setting:?}"
            );
        }
    }
}

#[test]
fn tone_bass_and_treble() {
    assert_eq!(encoded(Command::ToneControl(true)), "PSTONE CTRL ON");
    assert_eq!(encoded(Command::ToneControl(false)), "PSTONE CTRL OFF");
    assert_eq!(encoded(Command::Bass(-6)), "PSBAS 44");
    assert_eq!(encoded(Command::Bass(0)), "PSBAS 50");
    assert_eq!(encoded(Command::Treble(6)), "PSTRE 56");
    for command in [
        Command::Bass(7),
        Command::Bass(-7),
        Command::Treble(7),
        Command::Treble(-7),
        Command::Bass(i8::MIN),
    ] {
        assert!(
            is_out_of_range(command.clone(), &dirac_model()),
            "{command:?}"
        );
    }
}

#[test]
fn subwoofer_level_and_mode() {
    let set = |index, digits| Command::SubwooferLevel {
        index,
        level: level(digits),
    };
    assert_eq!(encoded(set(1, "505")), "PSSWL 505");
    assert_eq!(encoded(set(2, "515")), "PSSWL2 515");
    assert_eq!(encoded(set(3, "62")), "PSSWL3 62");
    assert_eq!(encoded(set(4, "38")), "PSSWL4 38");
    for command in [
        set(1, "375"),
        set(1, "625"),
        set(1, "00"),
        set(0, "50"),
        set(5, "50"),
    ] {
        assert!(
            is_out_of_range(command.clone(), &dirac_model()),
            "{command:?}"
        );
    }
    assert_eq!(encoded(Command::SubwooferMode(true)), "PSSWR ON");
    assert_eq!(encoded(Command::SubwooferMode(false)), "PSSWR OFF");
}

#[test]
fn dirac_slot_selection() {
    assert_eq!(encoded(Command::DiracSlot(Some(1))), "PSDIRAC 1");
    assert_eq!(encoded(Command::DiracSlot(Some(3))), "PSDIRAC 3");
    assert_eq!(encoded(Command::DiracSlot(None)), "PSDIRAC OFF");
    assert!(is_out_of_range(Command::DiracSlot(Some(0)), &dirac_model()));
    assert!(is_out_of_range(Command::DiracSlot(Some(4)), &dirac_model()));
}

#[test]
fn dirac_refused_on_audyssey_model() {
    for command in [
        Command::DiracSlot(Some(1)),
        Command::DiracSlot(None),
        Command::Query(QueryTarget::DiracSlot),
        Command::Query(QueryTarget::DiracSlots),
        Command::Query(QueryTarget::DiracLayoutChanges),
        Command::Query(QueryTarget::DiracSlotsPerSource),
    ] {
        assert!(
            is_unsupported(command.clone(), Some(&audyssey_model())),
            "{command:?}"
        );
    }
}

#[test]
fn zone2_refused_on_single_zone_model() {
    let single_zone = capabilities(true, 1);
    for command in [
        Command::ZonePower {
            zone: Zone::Zone2,
            on: true,
        },
        Command::StepVolume {
            zone: Zone::Zone2,
            up: true,
        },
        Command::Query(QueryTarget::Zone2),
        Command::Query(QueryTarget::Mute(Zone::Zone2)),
    ] {
        assert!(
            is_unsupported(command.clone(), Some(&single_zone)),
            "{command:?}"
        );
    }
}

#[test]
fn gated_command_refused_without_capabilities() {
    for command in [
        Command::DiracSlot(Some(1)),
        Command::Query(QueryTarget::DiracSlots),
        Command::Mute {
            zone: Zone::Zone2,
            muted: true,
        },
        Command::Sleep {
            zone: Zone::Zone2,
            minutes: None,
        },
    ] {
        assert_eq!(
            encode(&command, None),
            Err(ProtocolError::Unsupported {
                reason: NOT_YET_KNOWN.to_owned()
            }),
            "{command:?}"
        );
    }
    let main_power = Command::ZonePower {
        zone: Zone::Main,
        on: true,
    };
    assert_eq!(encode(&main_power, None).unwrap(), "ZMON");
}

#[test]
fn quick_select_recall_and_sleep() {
    let recall = |zone, slot| Command::QuickSelectRecall { zone, slot };
    assert_eq!(encoded(recall(Zone::Main, 1)), "MSQUICK1");
    assert_eq!(encoded(recall(Zone::Main, 5)), "MSQUICK5");
    assert_eq!(encoded(recall(Zone::Zone2, 1)), "Z2QUICK1");
    assert!(is_out_of_range(recall(Zone::Main, 0), &dirac_model()));
    assert!(is_out_of_range(recall(Zone::Zone2, 6), &dirac_model()));
    assert!(is_unsupported(
        recall(Zone::Zone2, 1),
        Some(&capabilities(true, 1))
    ));
    let sleep = |zone, minutes| Command::Sleep { zone, minutes };
    assert_eq!(encoded(sleep(Zone::Main, Some(10))), "SLP010");
    assert_eq!(encoded(sleep(Zone::Main, Some(120))), "SLP120");
    assert_eq!(encoded(sleep(Zone::Main, None)), "SLPOFF");
    assert_eq!(encoded(sleep(Zone::Zone2, Some(1))), "Z2SLP001");
    assert_eq!(encoded(sleep(Zone::Zone2, None)), "Z2SLPOFF");
    assert!(is_out_of_range(sleep(Zone::Main, Some(0)), &dirac_model()));
    assert!(is_out_of_range(
        sleep(Zone::Main, Some(121)),
        &dirac_model()
    ));
}

#[test]
fn queries_use_measured_syntax() {
    let expectations = [
        (QueryTarget::SystemPower, "PW?"),
        (QueryTarget::MainZonePower, "ZM?"),
        (QueryTarget::MainVolume, "MV?"),
        (QueryTarget::Mute(Zone::Main), "MU?"),
        (QueryTarget::MainSource, "SI?"),
        (QueryTarget::SoundMode, "MS?"),
        (QueryTarget::Zone2, "Z2?"),
        (QueryTarget::Mute(Zone::Zone2), "Z2MU?"),
        (QueryTarget::DiracSlot, "PSDIRAC ?"),
        (QueryTarget::ToneControl, "PSTONE CTRL ?"),
        (QueryTarget::Bass, "PSBAS ?"),
        (QueryTarget::Treble, "PSTRE ?"),
        (QueryTarget::SubwooferLevels, "PSSWL ?"),
        (QueryTarget::SubwooferMode, "PSSWR ?"),
        (QueryTarget::SampleRate, "SSINFAISFSV ?"),
        (QueryTarget::ChannelLayout, "SSINFAISFOR ?"),
        (QueryTarget::InputChannels, "OPINFINS ?"),
        (QueryTarget::ActiveSpeakers, "OPINFASP ?"),
        (QueryTarget::Resolution, "SSINFSIGRES ?"),
        (QueryTarget::SourceNames, "SSFUN ?"),
        (QueryTarget::SourceUsage, "SSSOD ?"),
        (
            QueryTarget::SourceConnectors(ConnectorKind::Hdmi),
            "SSHDM ?",
        ),
        (
            QueryTarget::SourceConnectors(ConnectorKind::Digital),
            "SSDIN ?",
        ),
        (
            QueryTarget::SourceConnectors(ConnectorKind::Analog),
            "SSANA ?",
        ),
        (QueryTarget::SourceInputModes, "SSIPM ?"),
        (QueryTarget::SourceLevels, "SSSLV ?"),
        (QueryTarget::Sleep(Zone::Main), "SLP?"),
        (QueryTarget::Sleep(Zone::Zone2), "Z2SLP?"),
        (QueryTarget::QuickSelect, "MSQUICK ?"),
        (QueryTarget::Firmware, "SSINFFRM ?"),
        (QueryTarget::DiracSlots, "OPDLS ?"),
        (QueryTarget::DiracLayoutChanges, "SSPRS ?"),
        (QueryTarget::DiracSlotsPerSource, "PCDIRAC ?"),
        (QueryTarget::SoundModeMenu, "OPSMLALL ?"),
        (QueryTarget::SoundModeCategory, "SSSMG ?"),
        (QueryTarget::DynamicEq, "PSDYNEQ ?"),
        (QueryTarget::DynamicVolume, "PSDYNVOL ?"),
        (QueryTarget::MultEq, "PSMULTEQ: ?"),
        (QueryTarget::ReferenceLevel, "PSREFLEV ?"),
        (QueryTarget::Lfe, "PSLFE ?"),
        (QueryTarget::Eco, "ECO?"),
        (QueryTarget::Dimmer, "DIM ?"),
        (QueryTarget::AutoStandby, "STBY?"),
        (QueryTarget::OnScreenMenu, "MNMEN?"),
        (QueryTarget::Zone2QuickSelect, "Z2QUICK ?"),
        (
            QueryTarget::SoundDetail(SoundDetailKind::DialogueEnhancer),
            "PSDEH ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::AudioDelay),
            "PSDELAY ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::BassSync),
            "PSBSC ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::GraphicEq),
            "PSGEQ ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::HeadphoneEq),
            "PSHEQ ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::Restorer),
            "PSRSTR ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::DynamicCompression),
            "PSDRC ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::LoudnessManagement),
            "PSLOM ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::CinemaEq),
            "PSCINEMA EQ. ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::AudysseyLfc),
            "PSLFC ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::ContainmentAmount),
            "PSCNTAMT ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::CenterSpread),
            "PSCES ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::SpeakerVirtualizer),
            "PSSPV ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::NeuralX),
            "PSNEURAL ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::DialogControl),
            "PSDIC ?",
        ),
        (QueryTarget::SoundDetail(SoundDetailKind::Imax), "PSIMAX ?"),
        (
            QueryTarget::SoundDetail(SoundDetailKind::ImaxAudio),
            "PSIMAXAUD ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::ImaxHighPass),
            "PSIMAXHPF ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::ImaxLowPass),
            "PSIMAXLPF ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::ImaxSubwooferOutput),
            "PSIMAXSWO ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::EffectLevel),
            "PSEFF ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::DelayTime),
            "PSDEL ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::AuroMaticPreset),
            "PSAUROPR ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::AuroMaticStrength),
            "PSAUROST ?",
        ),
        (
            QueryTarget::SoundDetail(SoundDetailKind::AuroMaticMode),
            "PSAUROMODE ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::HdmiMonitor),
            "VSMONI ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::HdmiAudioOutput),
            "VSAUDIO ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::VideoProcessing),
            "VSVPM ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::Upscaler),
            "VSSCH ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::InputMode),
            "SD?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::BluetoothTransmitter),
            "BTTX ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::BluetoothOutput),
            "BTTX ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::BluetoothHeadphones),
            "OPTXM ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::SpeakerPreset),
            "SPPR ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::SpeakerSelection),
            "PSSP: ?",
        ),
        (
            QueryTarget::DeviceDetail(DeviceDetailKind::FrontSpeakers),
            "PSFRONT?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::Bass),
            "Z2PSBAS ?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::Treble),
            "Z2PSTRE ?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::ChannelLevels),
            "Z2CV?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::Channels),
            "Z2CS?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::HighPass),
            "Z2HPF?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::HdmiAudio),
            "Z2HDA?",
        ),
        (
            QueryTarget::Zone2Setting(Zone2SettingKind::AutoStandby),
            "Z2STBY?",
        ),
        (
            QueryTarget::SpeakerSetup(SpeakerSetupKind::Configuration),
            "SSSPC ?",
        ),
        (
            QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels),
            "SSLEV ?",
        ),
        (
            QueryTarget::SpeakerSetup(SpeakerSetupKind::Distances),
            "SSSDE ?",
        ),
        (
            QueryTarget::SpeakerSetup(SpeakerSetupKind::Crossovers),
            "SSCFR ?",
        ),
        (
            QueryTarget::SpeakerSetup(SpeakerSetupKind::TactileTransducer),
            "SSTTR ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::AllZoneStereo),
            "MNZST?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::Zone2Volume),
            "SSVCTZ2S ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::MainVolume),
            "SSVCTZMA ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::AutoLipSync), "OPALS ?"),
        (
            QueryTarget::SetupValues(SetupQuery::AutoLipSyncX3600h),
            "SSALS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::EqualizerSpeakers),
            "SSGEQSPS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::EqualizerCurves),
            "SSAEQLRS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::EqualizerCurveOfAll),
            "SSAEQALL ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach),
            "SSAEQEAC ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::VideoSelect), "SV?"),
        (
            QueryTarget::SetupValues(SetupQuery::VideoSelectInputs),
            "OPVSE ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::VideoSelectOffer),
            "OPSTS ?",
        ),
        (QueryTarget::MenuMask(MenuMask::Audio), "SSAUDSTS ?"),
        (
            QueryTarget::MenuMask(MenuMask::SurroundParameters),
            "SSSDPSTS ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::HdmiControl), "SSHOS ?"),
        (
            QueryTarget::SetupValues(SetupQuery::OnScreenDisplay),
            "SSOSD ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::TriggerOutput), "TR?"),
        (
            QueryTarget::SetupValues(SetupQuery::TriggerAssignments),
            "SSTO1 ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::MenuLanguage),
            "SSLAN ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::TimeZone), "SSTIZ ?"),
        (
            QueryTarget::SetupValues(SetupQuery::NetworkControl),
            "NSNST ?",
        ),
        (QueryTarget::SetupValues(SetupQuery::LfeLowPass), "SSLFL ?"),
        (
            QueryTarget::SetupValues(SetupQuery::SubwooferOutput),
            "SSSWO ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::SubwooferOutputX3600h),
            "SSSWM ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::LfeDistribution),
            "SSLDS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::BassExtraction),
            "SSBEL ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::SpeakerOutputs),
            "SSSCO ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::AmplifierAssignment),
            "SSPAA ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::DolbySpeakerDistance),
            "SSDSS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::AnalogVideoInputs),
            "SSVDO ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::MaximumResolution)),
            "SYHDDMAX ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::Edid)),
            "SYHDDEDI ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::Hdcp)),
            "SYHDDHCP ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::Hdr)),
            "SYHDDHDR ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::DeepColour)),
            "SYHDDDCR ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::DolbyVision)),
            "SYHDDDVN ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::DtsX)),
            "SYHDDDTS ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::DolbyAtmos)),
            "SYHDDDAT ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::TwoChannelPcm)),
            "SYHDDPCM ?",
        ),
        (
            QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::InputTests)),
            "SYIPTRES ?",
        ),
        (QueryTarget::SourceHdcp, "SSHDC ?"),
        (QueryTarget::SourceSignalFormats, "SS48K ?"),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::Interface),
            "SSINFMO1INT ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::Hdr),
            "SSINFMO1HDR ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::Resolutions),
            "SSINFMO1RES ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::Features),
            "SSINFMO1FEA ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::MaxFrl),
            "SSINFMO1MFR ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::Two, HdmiTelevisionField::Interface),
            "SSINFMO2INT ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::Two, HdmiTelevisionField::Hdr),
            "SSINFMO2HDR ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::Two, HdmiTelevisionField::Resolutions),
            "SSINFMO2RES ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::Two, HdmiTelevisionField::Features),
            "SSINFMO2FEA ?",
        ),
        (
            QueryTarget::HdmiTelevision(HdmiOutput::Two, HdmiTelevisionField::MaxFrl),
            "SSINFMO2MFR ?",
        ),
        (
            QueryTarget::HdmiSignal(HdmiSignalField::Hdr),
            "SSINFSIGHDR ?",
        ),
        (
            QueryTarget::HdmiSignal(HdmiSignalField::ColourSpace),
            "SSINFSIGCOS ?",
        ),
        (
            QueryTarget::HdmiSignal(HdmiSignalField::PixelDepth),
            "SSINFSIGPIX ?",
        ),
        (
            QueryTarget::HdmiSignal(HdmiSignalField::Colorimetry),
            "SSINFSIGECI ?",
        ),
        (
            QueryTarget::HdmiSignal(HdmiSignalField::Frl),
            "SSINFSIGFRL ?",
        ),
    ];
    let of_one_value = SetupValueKind::ALL.map(|kind| {
        let query = kind.query().query();
        (QueryTarget::SetupValue(kind), query)
    });
    let expectations = expectations.into_iter().chain(of_one_value);
    assert_eq!(expectations.clone().count(), all_query_targets().len());
    for (target, telnet) in expectations {
        assert_eq!(target.telnet(), telnet, "{target:?}");
        assert_eq!(encoded(Command::Query(target)), telnet, "{target:?}");
    }
}

/// One prototype per query target, the start of `query_samples`.
const QUERY_PROTOTYPES: &[QueryTarget] = &[
    QueryTarget::SystemPower,
    QueryTarget::MainZonePower,
    QueryTarget::MainVolume,
    QueryTarget::MainSource,
    QueryTarget::Zone2,
    QueryTarget::Mute(Zone::Main),
    QueryTarget::Sleep(Zone::Main),
    QueryTarget::SoundMode,
    QueryTarget::ToneControl,
    QueryTarget::Bass,
    QueryTarget::Treble,
    QueryTarget::SubwooferLevels,
    QueryTarget::SubwooferMode,
    QueryTarget::DiracSlot,
    QueryTarget::DiracSlots,
    QueryTarget::DiracLayoutChanges,
    QueryTarget::DiracSlotsPerSource,
    QueryTarget::SampleRate,
    QueryTarget::ChannelLayout,
    QueryTarget::InputChannels,
    QueryTarget::ActiveSpeakers,
    QueryTarget::Resolution,
    QueryTarget::SourceNames,
    QueryTarget::SourceUsage,
    QueryTarget::QuickSelect,
    QueryTarget::Firmware,
    QueryTarget::DynamicEq,
    QueryTarget::DynamicVolume,
    QueryTarget::MultEq,
    QueryTarget::ReferenceLevel,
    QueryTarget::Lfe,
    QueryTarget::Eco,
    QueryTarget::Dimmer,
    QueryTarget::AutoStandby,
    QueryTarget::OnScreenMenu,
    QueryTarget::Zone2QuickSelect,
    QueryTarget::SoundModeMenu,
    QueryTarget::SoundModeCategory,
    QueryTarget::SoundDetail(SoundDetailKind::DialogueEnhancer),
    QueryTarget::DeviceDetail(DeviceDetailKind::HdmiMonitor),
    QueryTarget::Zone2Setting(Zone2SettingKind::Bass),
    QueryTarget::SpeakerSetup(SpeakerSetupKind::Levels),
    QueryTarget::SetupValues(SetupQuery::TimeZone),
    QueryTarget::MenuMask(MenuMask::Audio),
    QueryTarget::SetupValue(SetupValueKind::TimeZone),
    QueryTarget::SourceConnectors(ConnectorKind::Hdmi),
    QueryTarget::SourceInputModes,
    QueryTarget::SourceLevels,
    QueryTarget::SourceHdcp,
    QueryTarget::SourceSignalFormats,
    QueryTarget::HdmiTelevision(HdmiOutput::One, HdmiTelevisionField::Interface),
    QueryTarget::HdmiSignal(HdmiSignalField::Hdr),
];

/// Every value of the prototype's variant. The match has no wildcard, so a new target does not
/// compile until it gets its samples here; listing it in `QUERY_PROTOTYPES` stays a manual step,
/// which `encode`'s own forbidden-fragment interlock backs up.
fn query_samples(prototype: QueryTarget) -> Vec<QueryTarget> {
    match prototype {
        QueryTarget::Mute(_) => vec![
            QueryTarget::Mute(Zone::Main),
            QueryTarget::Mute(Zone::Zone2),
        ],
        QueryTarget::DeviceDetail(_) => DeviceDetailKind::ALL
            .into_iter()
            .map(QueryTarget::DeviceDetail)
            .collect(),
        QueryTarget::SpeakerSetup(_) => SpeakerSetupKind::ALL
            .into_iter()
            .map(QueryTarget::SpeakerSetup)
            .collect(),
        QueryTarget::MenuMask(_) => MenuMask::ALL.map(QueryTarget::MenuMask).to_vec(),
        QueryTarget::SetupValues(_) => SetupQuery::ALL
            .into_iter()
            .map(QueryTarget::SetupValues)
            .collect(),
        QueryTarget::SetupValue(_) => SetupValueKind::ALL
            .into_iter()
            .map(QueryTarget::SetupValue)
            .collect(),
        QueryTarget::Zone2Setting(_) => Zone2SettingKind::ALL
            .into_iter()
            .map(QueryTarget::Zone2Setting)
            .collect(),
        QueryTarget::SoundDetail(_) => SoundDetailKind::ALL
            .into_iter()
            .map(QueryTarget::SoundDetail)
            .collect(),
        QueryTarget::SourceConnectors(_) => ConnectorKind::ALL
            .into_iter()
            .map(QueryTarget::SourceConnectors)
            .collect(),
        QueryTarget::HdmiTelevision(..) => HdmiOutput::ALL
            .into_iter()
            .flat_map(|output| {
                HdmiTelevisionField::ALL.map(|field| QueryTarget::HdmiTelevision(output, field))
            })
            .collect(),
        QueryTarget::HdmiSignal(_) => HdmiSignalField::ALL
            .into_iter()
            .map(QueryTarget::HdmiSignal)
            .collect(),
        QueryTarget::Sleep(_) => {
            vec![
                QueryTarget::Sleep(Zone::Main),
                QueryTarget::Sleep(Zone::Zone2),
            ]
        }
        QueryTarget::SystemPower
        | QueryTarget::MainZonePower
        | QueryTarget::MainVolume
        | QueryTarget::MainSource
        | QueryTarget::Zone2
        | QueryTarget::SoundMode
        | QueryTarget::ToneControl
        | QueryTarget::Bass
        | QueryTarget::Treble
        | QueryTarget::SubwooferLevels
        | QueryTarget::SubwooferMode
        | QueryTarget::DiracSlot
        | QueryTarget::DiracSlots
        | QueryTarget::DiracLayoutChanges
        | QueryTarget::DiracSlotsPerSource
        | QueryTarget::SampleRate
        | QueryTarget::ChannelLayout
        | QueryTarget::InputChannels
        | QueryTarget::ActiveSpeakers
        | QueryTarget::Resolution
        | QueryTarget::SourceNames
        | QueryTarget::SourceUsage
        | QueryTarget::SourceInputModes
        | QueryTarget::SourceLevels
        | QueryTarget::SourceHdcp
        | QueryTarget::SourceSignalFormats
        | QueryTarget::QuickSelect
        | QueryTarget::Firmware
        | QueryTarget::DynamicEq
        | QueryTarget::DynamicVolume
        | QueryTarget::MultEq
        | QueryTarget::ReferenceLevel
        | QueryTarget::Lfe
        | QueryTarget::Eco
        | QueryTarget::Dimmer
        | QueryTarget::AutoStandby
        | QueryTarget::OnScreenMenu
        | QueryTarget::Zone2QuickSelect
        | QueryTarget::SoundModeMenu
        | QueryTarget::SoundModeCategory => vec![prototype],
    }
}

fn all_query_targets() -> Vec<QueryTarget> {
    QUERY_PROTOTYPES
        .iter()
        .flat_map(|prototype| query_samples(*prototype))
        .collect()
}

const KNOWN_SOURCES: &[KnownSource] = &[
    KnownSource::Phono,
    KnownSource::Cd,
    KnownSource::BluRay,
    KnownSource::Tv,
    KnownSource::SatelliteCable,
    KnownSource::MediaPlayer,
    KnownSource::Game1,
    KnownSource::Tuner,
    KnownSource::Aux1,
    KnownSource::Aux2,
    KnownSource::Network,
    KnownSource::Bluetooth,
];

/// One prototype per set command variant, the start of `command_samples`.
fn set_command_prototypes() -> Vec<Command> {
    vec![
        Command::ZonePower {
            zone: Zone::Main,
            on: true,
        },
        Command::SystemPower { on: true },
        Command::SetVolume {
            zone: Zone::Main,
            volume: volume("40"),
        },
        Command::StepVolume {
            zone: Zone::Main,
            up: true,
        },
        Command::Mute {
            zone: Zone::Main,
            muted: true,
        },
        Command::SelectSource {
            zone: Zone::Main,
            source: Source::Known(KnownSource::Tv),
        },
        Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Stereo)),
        Command::SetAudyssey(AudysseySetting::DynamicEq(true)),
        Command::ToneControl(true),
        Command::Bass(0),
        Command::Treble(0),
        Command::SubwooferLevel {
            index: 1,
            level: level("50"),
        },
        Command::SubwooferMode(true),
        Command::DiracSlot(None),
        Command::QuickSelectRecall {
            zone: Zone::Main,
            slot: 1,
        },
        Command::Sleep {
            zone: Zone::Main,
            minutes: None,
        },
        Command::Lfe(0),
        Command::Dimmer(KnownDimmerLevel::Dark),
        Command::AutoStandby(KnownAutoStandby::Off),
        Command::SelectSoundModeCategory(KnownSoundModeCategory::Movie),
        Command::StepSoundMode { forward: true },
        Command::StepChannelLevel {
            channel: KnownChannel::FrontLeft,
            up: true,
        },
        Command::Zone2Bass(0),
        Command::Zone2Treble(0),
        Command::Zone2ChannelLevel {
            channel: Zone2Channel::FrontLeft,
            decibels: 0,
        },
        Command::SpeakerLevel {
            channel: KnownChannel::FrontLeft,
            level: level("50"),
        },
        Command::SpeakerDistance {
            channel: KnownChannel::SurroundLeft,
            raw: 40,
        },
        Command::Crossover {
            group: CrossoverGroup::Front,
            hertz: 80,
        },
        Command::TactileTransducer(true),
        Command::TactileTransducerLevel(0),
        Command::TactileTransducerLowPass(80),
        Command::SetSoundDetail(SoundDetail::BassSync(0)),
        Command::SetZone2Setting(Zone2Setting::HighPass(true)),
        Command::SetDeviceDetail(DeviceDetail::Upscaler(true)),
        Command::SetSetupValue {
            kind: SetupValueKind::VolumeScale,
            value: "REL".to_owned(),
        },
        Command::SetEqualizerCurve(EqualizerCurve {
            target: EqualizerTarget::All,
            tenths: [0; 9],
        }),
        Command::SetTriggerEntry {
            entry: TriggerEntry::MainZone,
            is_on: true,
        },
        Command::SetSourceName {
            source: aux2(),
            name: SourceName::new("CD").unwrap(),
        },
        Command::SetSourceUsage {
            source: aux2(),
            used: true,
        },
        Command::SetSourceConnector {
            source: aux2(),
            kind: ConnectorKind::Hdmi,
            connector: Connector::Off,
        },
        Command::SetSourceInputMode {
            source: aux2(),
            mode: SourceInputMode::Auto,
        },
        Command::SetSourceLevel {
            source: aux2(),
            decibels: 0,
        },
        Command::SetSourceHdcp {
            source: aux2(),
            setting: HdcpSetting::Auto,
        },
        Command::SetSourceSignalFormat {
            source: aux2(),
            format: SignalFormat::Standard,
        },
        Command::MenuKey(MenuKey::CursorUp),
        Command::OnScreenMenu { open: true },
    ]
}

fn aux2() -> Source {
    Source::from_token("AUX2")
}

const ZONES: [Zone; 2] = [Zone::Main, Zone::Zone2];
const SWITCH_STATES: [bool; 2] = [true, false];

/// Boundary samples of the prototype's variant, each encodable on a Dirac model. The match has
/// no wildcard, so a new variant does not compile until it gets its samples here; adding its
/// prototype to `set_command_prototypes` stays a manual step, which `encode`'s own
/// forbidden-fragment interlock backs up.
fn command_samples(prototype: &Command) -> Vec<Command> {
    match prototype {
        Command::ZonePower { .. } => ZONES
            .iter()
            .flat_map(|zone| SWITCH_STATES.map(|on| Command::ZonePower { zone: *zone, on }))
            .collect(),
        Command::SystemPower { .. } => SWITCH_STATES.map(|on| Command::SystemPower { on }).to_vec(),
        Command::SetVolume { .. } => {
            let mut samples: Vec<Command> = ZONES
                .iter()
                .flat_map(|zone| {
                    ["00", "40", "98"].map(|digits| Command::SetVolume {
                        zone: *zone,
                        volume: volume(digits),
                    })
                })
                .collect();
            samples.push(Command::SetVolume {
                zone: Zone::Main,
                volume: volume("555"),
            });
            samples
        }
        Command::StepVolume { .. } => ZONES
            .iter()
            .flat_map(|zone| SWITCH_STATES.map(|up| Command::StepVolume { zone: *zone, up }))
            .collect(),
        Command::Mute { .. } => ZONES
            .iter()
            .flat_map(|zone| SWITCH_STATES.map(|muted| Command::Mute { zone: *zone, muted }))
            .collect(),
        Command::SelectSource { .. } => {
            let main = KNOWN_SOURCES.iter().map(|known| Command::SelectSource {
                zone: Zone::Main,
                source: Source::Known(*known),
            });
            let zone2 = KNOWN_SOURCES
                .iter()
                .filter(|known| **known != KnownSource::Tv)
                .chain([&KnownSource::FollowMainZone])
                .map(|known| Command::SelectSource {
                    zone: Zone::Zone2,
                    source: Source::Known(*known),
                });
            main.chain(zone2).collect()
        }
        Command::SelectSoundMode(_) => MENU_NAMES
            .iter()
            .filter(|(_, listed)| listed.direct)
            .map(|(_, listed)| Command::SelectSoundMode(SoundMode::Known(listed.mode)))
            .collect(),
        Command::ToneControl(_) => SWITCH_STATES.map(Command::ToneControl).to_vec(),
        Command::Bass(_) => [-6, 0, 6].map(Command::Bass).to_vec(),
        Command::Treble(_) => [-6, 0, 6].map(Command::Treble).to_vec(),
        Command::SubwooferLevel { .. } => (1..=4)
            .flat_map(|index| {
                ["38", "505", "62"].map(|digits| Command::SubwooferLevel {
                    index,
                    level: level(digits),
                })
            })
            .collect(),
        Command::SubwooferMode(_) => SWITCH_STATES.map(Command::SubwooferMode).to_vec(),
        Command::DiracSlot(_) => [None, Some(1), Some(3)].map(Command::DiracSlot).to_vec(),
        Command::QuickSelectRecall { .. } => ZONES
            .iter()
            .flat_map(|zone| (1..=5).map(|slot| Command::QuickSelectRecall { zone: *zone, slot }))
            .collect(),
        Command::Lfe(_) => [0, -5, -10].map(Command::Lfe).to_vec(),
        Command::SpeakerLevel { .. } => ["38", "505", "62"]
            .map(|digits| Command::SpeakerLevel {
                channel: KnownChannel::FrontLeft,
                level: level(digits),
            })
            .to_vec(),
        Command::SpeakerDistance { .. } => [0, 40, 1800]
            .map(|raw| Command::SpeakerDistance {
                channel: KnownChannel::SurroundLeft,
                raw,
            })
            .to_vec(),
        Command::Crossover { .. } => CROSSOVER_HERTZ
            .map(|hertz| Command::Crossover {
                group: CrossoverGroup::Front,
                hertz,
            })
            .to_vec(),
        Command::TactileTransducer(_) => [true, false].map(Command::TactileTransducer).to_vec(),
        Command::TactileTransducerLevel(_) => {
            [-10, 0, 10].map(Command::TactileTransducerLevel).to_vec()
        }
        Command::TactileTransducerLowPass(_) => CROSSOVER_HERTZ
            .map(Command::TactileTransducerLowPass)
            .to_vec(),
        Command::Zone2Bass(_) => [-10, 0, 10].map(Command::Zone2Bass).to_vec(),
        Command::Zone2Treble(_) => [-10, 0, 10].map(Command::Zone2Treble).to_vec(),
        Command::Zone2ChannelLevel { .. } => [Zone2Channel::FrontLeft, Zone2Channel::FrontRight]
            .into_iter()
            .flat_map(|channel| {
                [-12, 0, 12].map(|decibels| Command::Zone2ChannelLevel { channel, decibels })
            })
            .collect(),
        Command::Dimmer(_) => KnownDimmerLevel::ALL
            .iter()
            .map(|level| Command::Dimmer(*level))
            .collect(),
        Command::AutoStandby(_) => KnownAutoStandby::ALL
            .iter()
            .map(|setting| Command::AutoStandby(*setting))
            .collect(),
        Command::StepChannelLevel { .. } => [KnownChannel::FrontLeft, KnownChannel::Subwoofer2]
            .iter()
            .flat_map(|channel| {
                SWITCH_STATES.map(|up| Command::StepChannelLevel {
                    channel: *channel,
                    up,
                })
            })
            .collect(),
        Command::Sleep { .. } => ZONES
            .iter()
            .flat_map(|zone| {
                [None, Some(1), Some(120)].map(|minutes| Command::Sleep {
                    zone: *zone,
                    minutes,
                })
            })
            .collect(),
        Command::SelectSoundModeCategory(_) => KnownSoundModeCategory::ALL
            .iter()
            .map(|category| Command::SelectSoundModeCategory(*category))
            .collect(),
        Command::StepSoundMode { .. } => SWITCH_STATES
            .map(|forward| Command::StepSoundMode { forward })
            .to_vec(),
        Command::SetSoundDetail(_) => [
            "PSDEH OFF",
            "PSDEH HIGH",
            "PSDELAY 000",
            "PSDELAY 500",
            "PSBSC 00",
            "PSBSC 16",
            "PSSPV ON",
            "PSIMAX OFF",
            "PSIMAXAUD MANUAL",
            "PSIMAXHPF 040",
            "PSIMAXHPF 250",
            "PSIMAXLPF 080",
            "PSIMAXLPF 250",
            "PSIMAXSWO L+M",
        ]
        .into_iter()
        .map(|line| match parse_line(line.as_bytes()) {
            StateChange::SoundDetail(detail) => Command::SetSoundDetail(detail),
            other => panic!("{line}: {other:?}"),
        })
        .collect(),
        Command::SetZone2Setting(_) => {
            ["Z2CSMONO", "Z2HPFOFF", "Z2HDA PCM", "Z2STBY8H", "Z2STBYOFF"]
                .into_iter()
                .map(|line| match parse_line(line.as_bytes()) {
                    StateChange::Zone2Setting(setting) => Command::SetZone2Setting(setting),
                    other => panic!("{line}: {other:?}"),
                })
                .collect()
        }
        Command::SetDeviceDetail(_) => [
            "VSSCHOFF",
            "VSMONI2",
            "VSAUDIO TV",
            "BTTX ON",
            "BTTX OFF",
            "SPPR 1",
            "SPPR 2",
        ]
        .into_iter()
        .map(|line| match parse_line(line.as_bytes()) {
            StateChange::DeviceDetail(detail) => Command::SetDeviceDetail(detail),
            other => panic!("{line}: {other:?}"),
        })
        .collect(),
        Command::SetSetupValue { .. } => SETTABLE_SETUP_VALUES
            .iter()
            .flat_map(|(kind, values)| {
                values.iter().map(|value| Command::SetSetupValue {
                    kind: *kind,
                    value: (*value).to_owned(),
                })
            })
            .collect(),
        Command::SetEqualizerCurve(_) => [
            EqualizerTarget::All,
            EqualizerTarget::Group(CrossoverGroup::Surround),
            EqualizerTarget::Channel(KnownChannel::Center),
        ]
        .into_iter()
        .flat_map(|target| {
            [-200, 0, 60].map(|tenths| {
                Command::SetEqualizerCurve(EqualizerCurve {
                    target,
                    tenths: [tenths; 9],
                })
            })
        })
        .collect(),
        Command::SetTriggerEntry { .. } => [
            TriggerEntry::MainZone,
            TriggerEntry::HdmiOutput(HdmiOutput::Two),
            TriggerEntry::Source(KnownSource::Phono),
        ]
        .into_iter()
        .flat_map(|entry| SWITCH_STATES.map(|is_on| Command::SetTriggerEntry { entry, is_on }))
        .collect(),
        Command::SetSourceName { .. } => ["CD", "A&B Ü", "ABCDEFGHIJKLMNOP"]
            .map(|name| Command::SetSourceName {
                source: aux2(),
                name: SourceName::new(name).unwrap(),
            })
            .to_vec(),
        Command::SetSourceUsage { .. } => SWITCH_STATES
            .map(|used| Command::SetSourceUsage {
                source: aux2(),
                used,
            })
            .to_vec(),
        Command::SetSourceConnector { .. } => [
            (ConnectorKind::Hdmi, Connector::Hdmi(1)),
            (ConnectorKind::Hdmi, Connector::Off),
            (ConnectorKind::Digital, Connector::Coaxial(2)),
            (ConnectorKind::Digital, Connector::Optical(1)),
            (ConnectorKind::Analog, Connector::Analog(5)),
        ]
        .map(|(kind, connector)| Command::SetSourceConnector {
            source: aux2(),
            kind,
            connector,
        })
        .to_vec(),
        Command::SetSourceInputMode { .. } => [
            SourceInputMode::Auto,
            SourceInputMode::Hdmi,
            SourceInputMode::Earc,
        ]
        .map(|mode| Command::SetSourceInputMode {
            source: aux2(),
            mode,
        })
        .to_vec(),
        Command::SetSourceLevel { .. } => [-12, 0, 12]
            .map(|decibels| Command::SetSourceLevel {
                source: aux2(),
                decibels,
            })
            .to_vec(),
        Command::SetSourceHdcp { .. } => [HdcpSetting::Auto, HdcpSetting::Hdcp14]
            .map(|setting| Command::SetSourceHdcp {
                source: aux2(),
                setting,
            })
            .to_vec(),
        Command::SetSourceSignalFormat { .. } => [SignalFormat::Standard, SignalFormat::Enhanced]
            .map(|format| Command::SetSourceSignalFormat {
                source: aux2(),
                format,
            })
            .to_vec(),
        Command::SetAudyssey(_) => audyssey_settings()
            .into_iter()
            .map(Command::SetAudyssey)
            .collect(),
        Command::MenuKey(_) => MenuKey::ALL.map(Command::MenuKey).to_vec(),
        Command::OnScreenMenu { .. } => SWITCH_STATES
            .map(|open| Command::OnScreenMenu { open })
            .to_vec(),
        Command::Query(_) => all_query_targets()
            .into_iter()
            .map(Command::Query)
            .collect(),
    }
}

/// Every value that can be set.
fn audyssey_settings() -> Vec<AudysseySetting> {
    let dynamic_eq = SWITCH_STATES.map(AudysseySetting::DynamicEq);
    let volumes = KnownDynamicVolumeLevel::ALL.iter().copied();
    let modes = SETTABLE_MULT_EQ_MODES.map(AudysseySetting::MultEq);
    let levels = REFERENCE_LEVEL_DECIBELS.map(AudysseySetting::ReferenceLevel);
    dynamic_eq
        .into_iter()
        .chain(volumes.map(AudysseySetting::DynamicVolume))
        .chain(modes)
        .chain(levels)
        .collect()
}

fn set_commands() -> Vec<Command> {
    set_command_prototypes()
        .iter()
        .flat_map(command_samples)
        .collect()
}

fn all_commands() -> Vec<Command> {
    let mut commands = set_commands();
    commands.extend(command_samples(&Command::Query(QueryTarget::SystemPower)));
    commands
}

#[test]
fn every_prototype_yields_its_own_variant() {
    for prototype in set_command_prototypes() {
        let samples = command_samples(&prototype);
        assert!(!samples.is_empty(), "{prototype:?}");
        for sample in samples {
            assert_eq!(
                std::mem::discriminant(&sample),
                std::mem::discriminant(&prototype),
                "{sample:?}"
            );
        }
    }
    let distinct: BTreeSet<String> = all_query_targets()
        .iter()
        .map(|target| format!("{target:?}"))
        .collect();
    assert_eq!(distinct.len(), all_query_targets().len());
}

#[test]
fn no_encoding_resets_stores_or_touches_the_tuner_page() {
    for command in all_commands() {
        let line = encoded(command.clone());
        assert!(!line.contains("CVZRL"), "{command:?} -> {line:?}");
        assert!(!line.contains("MEMORY"), "{command:?} -> {line:?}");
        assert!(
            !line.starts_with("formiPhoneApp"),
            "{command:?} -> {line:?}"
        );
        assert!(!line.contains(['\r', '\n']), "{command:?} -> {line:?}");
    }
}

#[test]
fn every_set_command_is_confirmed_by_its_own_echo() {
    for command in set_commands() {
        // Steps and category selectors echo the resulting mode, which the command cannot name;
        // a menu key is answered by nothing at all.
        let is_step = matches!(
            command,
            Command::StepVolume { .. }
                | Command::StepChannelLevel { .. }
                | Command::StepSoundMode { .. }
                | Command::SelectSoundModeCategory(_)
                | Command::MenuKey(_)
        );
        if is_step {
            continue;
        }
        let echo = parse_line(encoded(command.clone()).as_bytes());
        assert!(
            command.confirmation().is_confirmed_by(&echo),
            "{command:?} not confirmed by {echo:?}"
        );
    }
}

/// The receiver sends no echo for a value it already has, so every value set reads an unknown
/// value first: the query must be the one whose answer carries that value, and once the state
/// holds it nothing more is read.
#[test]
fn every_value_set_reads_an_unknown_value_first() {
    for command in set_commands() {
        // Their own line tells one speaker's curve only; each speaker's is read instead.
        let sets_several_speakers = matches!(&command, Command::SetEqualizerCurve(curve)
            if !matches!(curve.target, EqualizerTarget::Channel(_)));
        if sets_several_speakers {
            continue;
        }
        let echo = parse_line(encoded(command.clone()).as_bytes());
        let Some(query) = unread_value_query(&ReceiverState::default(), &command) else {
            let has_no_value = matches!(
                command,
                Command::StepVolume { .. }
                    | Command::StepChannelLevel { .. }
                    | Command::StepSoundMode { .. }
                    | Command::SelectSoundModeCategory(_)
                    | Command::QuickSelectRecall { .. }
                    | Command::Sleep { .. }
                    | Command::MenuKey(_)
                    | Command::OnScreenMenu { .. }
            );
            assert!(
                has_no_value,
                "{command:?} reads nothing while its value is unknown"
            );
            continue;
        };
        assert!(
            reads(query, &echo),
            "{command:?}: {query:?} does not read {echo:?}"
        );
        let mut state = ReceiverState::default();
        state.apply(echo);
        if let QueryTarget::SetupValues(list) = query {
            state.apply(StateChange::SetupListEnd(list));
        }
        assert_eq!(unread_value_query(&state, &command), None, "{command:?}");
    }
}

/// A list query is confirmed by its end line, but its lines carry the values.
fn reads(query: QueryTarget, line: &StateChange) -> bool {
    let in_list = matches!(
        (query, line),
        (QueryTarget::SpeakerSetup(kind), StateChange::SpeakerSetup(listed)) if listed.kind() == kind
    ) || matches!(
        (query, line),
        (QueryTarget::SetupValues(query), StateChange::SetupValue(listed)) if query.reads(listed.kind)
    ) || matches!(
        (query, line),
        (QueryTarget::SourceHdcp, StateChange::SourceHdcp { .. })
            | (
                QueryTarget::SourceSignalFormats,
                StateChange::SourceSignalFormat { .. }
            )
    );
    in_list || Command::Query(query).confirmation().is_confirmed_by(line)
}

fn confirms(command: &Command, line: &str) -> bool {
    command
        .confirmation()
        .is_confirmed_by(&parse_line(line.as_bytes()))
}

#[test]
fn confirmation_rule_matches_echo() {
    let set_volume = Command::SetVolume {
        zone: Zone::Main,
        volume: volume("555"),
    };
    assert!(confirms(&set_volume, "MV555"));
    assert!(!confirms(&set_volume, "MV55"));
    assert!(!confirms(&set_volume, "Z2555"));

    let step = Command::StepVolume {
        zone: Zone::Zone2,
        up: true,
    };
    assert!(confirms(&step, "Z241"));
    assert!(!confirms(&step, "MV41"));
    assert!(!confirms(&step, "Z2ON"));

    let stereo = Command::SelectSoundMode(SoundMode::Known(KnownSoundMode::Stereo));
    assert!(
        !confirms(&stereo, "MSMULTI CH IN"),
        "old mode is echoed first"
    );
    assert!(confirms(&stereo, "MSSTEREO"));

    let subwoofer = Command::SubwooferLevel {
        index: 2,
        level: level("515"),
    };
    assert!(!confirms(&subwoofer, "SSLEVSW2 515"));
    assert!(!confirms(&subwoofer, "PSSWL 515"));
    assert!(confirms(&subwoofer, "PSSWL2 515"));

    let game = Command::SelectSource {
        zone: Zone::Main,
        source: Source::Known(KnownSource::Game1),
    };
    assert!(confirms(&game, "SIGAME1"));
    assert!(!confirms(&game, "Z2GAME1"));
}

#[test]
fn queries_are_confirmed_by_any_line_of_their_family() {
    let cases: [(QueryTarget, &[&str], &[&str]); 10] = [
        (
            QueryTarget::Zone2,
            &["Z2ON", "Z240", "Z2SOURCE"],
            &["Z2MUOFF", "ZMON", "MV40"],
        ),
        (
            QueryTarget::MainVolume,
            &["MV40", "MV555"],
            &["MVMAX 84", "Z240"],
        ),
        (
            QueryTarget::Resolution,
            &["SSINFSIGRES O1080p50", "SSINFSIGRES I---"],
            &["SSINFAISFSV 48K"],
        ),
        (
            QueryTarget::DiracSlots,
            &["OPDLSSL1NAME SLOT_A", "OPDLSSL1TYP ART", "OPDLSSL3IMP OFF"],
            &["PSDIRAC 1"],
        ),
        (
            QueryTarget::DiracSlot,
            &["PSDIRAC 1", "PSDIRAC OFF"],
            &["OPDLSSL1TYP ART"],
        ),
        (
            QueryTarget::DiracLayoutChanges,
            &["SSPRSPR1 USE", "SSPRSPR1 NON"],
            &["OPDLSSL1TYP ART", "SPPR 1"],
        ),
        (
            QueryTarget::DiracSlotsPerSource,
            &["PCDIRACTVSP1 1", "PCDIRACSAT/CBLSP2 OFF"],
            &["PSDIRAC 1", "PCDIRAC END"],
        ),
        (
            QueryTarget::SubwooferLevels,
            &["PSSWL 50", "PSSWL2 51"],
            &["CVSW 50"],
        ),
        (QueryTarget::SoundMode, &["MSSTEREO"], &["MSQUICK1"]),
        (
            QueryTarget::Sleep(Zone::Zone2),
            &["Z2SLPOFF", "Z2SLP010"],
            &["SLPOFF"],
        ),
    ];
    for (target, confirming, other) in cases {
        let query = Command::Query(target);
        for line in confirming {
            assert!(confirms(&query, line), "{target:?} by {line:?}");
        }
        for line in other {
            assert!(!confirms(&query, line), "{target:?} by {line:?}");
        }
    }
}

#[test]
fn every_query_is_confirmed_by_a_line_it_asks_for() {
    let answers = [
        "PWON",
        "ZMON",
        "MV40",
        "SITV",
        "Z2ON",
        "MUOFF",
        "Z2MUOFF",
        "SLPOFF",
        "Z2SLPOFF",
        "MSSTEREO",
        "PSTONE CTRL OFF",
        "PSBAS 50",
        "PSTRE 50",
        "PSSWL 50",
        "PSSWR ON",
        "PSDIRAC 1",
        "OPDLSSL1TYP ART",
        "SSPRSPR1 USE",
        "PCDIRACTVSP1 1",
        "SSINFAISFSV 48K",
        "SSINFAISFOR 3/2/.1",
        "SSINFSIGRES O1080p50",
        "SSFUNTV TV Audio",
        "SSSODTV USE",
        "MSQUICK0",
        "SSINFFRMAVR 1.0",
        "PSDYNEQ OFF",
        "PSDYNVOL LIT",
        "PSMULTEQ:OFF",
        "PSREFLEV 0",
        "PSCINEMA EQ.OFF",
        "PSLOM ON",
        "PSLFE 00",
        "PSDRC OFF",
        "ECOAUTO",
        "DIM DAR",
        "STBYOFF",
        "MNMEN OFF",
        "Z2QUICK0",
        "OPSMLALL END",
        "SSSMG MUS",
        "PSDEH OFF",
        "PSDELAY 000",
        "PSBSC 00",
        "PSGEQ OFF",
        "PSHEQ OFF",
        "PSRSTR OFF",
        "PSLFC OFF",
        "PSCNTAMT 04",
        "PSCES OFF",
        "PSSPV ON",
        "PSNEURAL ON",
        "PSDIC 00",
        "PSIMAX AUTO",
        "PSIMAXAUD AUTO",
        "PSIMAXHPF 080",
        "PSIMAXLPF 120",
        "PSIMAXSWO LFE",
        "PSEFF 00",
        "PSDEL 000",
        "PSAUROPR MED",
        "PSAUROST 12",
        "PSAUROMODE EXP",
        "VSMONIAUTO",
        "VSAUDIO AMP",
        "VSVPMAUTO",
        "VSSCHOFF",
        "SDEARC",
        "BTTX OFF",
        "BTTX SP",
        "SPPR 1",
        "PSSP:HF",
        "PSFRONT SPA",
        "Z2PSBAS 50",
        "Z2PSTRE 50",
        "Z2CVFL 50",
        "Z2CSST",
        "Z2HPFOFF",
        "Z2HDA THR",
        "Z2STBY2H",
        "SSSPCFRO YES",
        "SSLEV END",
        "SSSDE END",
        "SSCFR END",
        "SSTTR END",
        "SSHDMAUX2 HD6",
        "SSDINCD OP2",
        "SSANAAUX2 AN4",
        "SSIPMTV EARC",
        "SSSLVAUX2 50",
        "SSHDCAUX2 AUT",
        "SS48KAUX2 ENH",
        "SSINFMO1INT HDM",
        "SSINFMO1HDR HDR10",
        "SSINFMO1RES END",
        "SSINFMO1FEA eARC",
        "SSINFMO1MFR 40Gbps",
        "SSINFMO2INT NON",
        "SSINFMO2HDR ---",
        "SSINFMO2RES END",
        "SSINFMO2FEA ---",
        "SSINFMO2MFR ---",
        "SSINFSIGHDR O---",
        "SSINFSIGCOS 03",
        "SSINFSIGPIX 01",
        "SSINFSIGECI 00",
        "SSINFSIGFRL O---",
        "MNZST OFF",
        "SSVCTZ2SLEV VAR",
        "SSVCTZMADIS ABS",
        "OPALSSET ON",
        "SSALSSET ON",
        "SSGEQSPS LRS",
        "SSAEQLRSEND",
        "SSAEQEACEND",
        "SSAEQALLALL 500:500:500:500:500:500:500:500:500",
        "SVOFF",
        "SVMPLAY",
        "SSHOS END",
        "SSOSDVOL BOT",
        "TR1 ON",
        "SSTO1 END",
        "SSLAN DEU",
        "SSTIZ Europe/Example",
        "NSNST ON",
        "SSLFL 120",
        "SSSWO LFE",
        "SSSWM LFE",
        "SSLDS END",
        "SSBEL END",
        "SSSCO END",
        "SSPAAMOD PRE",
        "SSDSS END",
        "SSVDO END",
    ];
    let setup_answers = [
        include_str!("fixtures/telnet/x3800h.txt"),
        include_str!("fixtures/telnet/x3800h_setup_values.txt"),
        include_str!("fixtures/telnet/x3800h_hdmi_diagnostics.txt"),
    ];
    for target in all_query_targets() {
        let query = Command::Query(target);
        let mut lines = answers
            .iter()
            .copied()
            .chain(setup_answers.iter().flat_map(|answer| answer.lines()));
        let answered = lines.any(|line| confirms(&query, line));
        assert!(answered, "no answer confirms {target:?}");
    }
    let unrelated = parse_line(b"SSINFAISSIG 02");
    assert!(matches!(unrelated, StateChange::Ignored { .. }));
    for target in all_query_targets() {
        assert!(
            !Command::Query(target)
                .confirmation()
                .is_confirmed_by(&unrelated)
        );
    }
}

#[test]
fn volume_commands_coalesce_per_zone() {
    let main = CoalescingKey::Volume(Zone::Main);
    let set = Command::SetVolume {
        zone: Zone::Main,
        volume: volume("40"),
    };
    let zone2 = Command::SetVolume {
        zone: Zone::Zone2,
        volume: volume("40"),
    };
    assert_eq!(set.coalescing_key(), Some(main));
    assert_eq!(
        zone2.coalescing_key(),
        Some(CoalescingKey::Volume(Zone::Zone2))
    );
    let mute = Command::Mute {
        zone: Zone::Main,
        muted: true,
    };
    assert_eq!(mute.coalescing_key(), None);
}

#[test]
fn volume_steps_never_coalesce() {
    for zone in [Zone::Main, Zone::Zone2] {
        for up in [true, false] {
            assert_eq!(Command::StepVolume { zone, up }.coalescing_key(), None);
        }
    }
    assert_eq!(
        Command::Query(QueryTarget::MainVolume).coalescing_key(),
        None
    );
}

#[test]
fn menu_keys_and_the_setup_menu_use_measured_lines() {
    let tokens = [
        (MenuKey::CursorUp, "MNCUP"),
        (MenuKey::CursorDown, "MNCDN"),
        (MenuKey::CursorLeft, "MNCLT"),
        (MenuKey::CursorRight, "MNCRT"),
        (MenuKey::Enter, "MNENT"),
        (MenuKey::Back, "MNRTN"),
        (MenuKey::Options, "MNOPT"),
        (MenuKey::Info, "MNINF"),
        (MenuKey::ChannelLevel, "MNCHL"),
    ];
    assert_eq!(tokens.map(|(key, _)| key), MenuKey::ALL);
    let setup = [
        (Command::OnScreenMenu { open: true }, "MNMEN ON"),
        (Command::OnScreenMenu { open: false }, "MNMEN OFF"),
        (Command::Query(QueryTarget::OnScreenMenu), "MNMEN?"),
    ];
    let keys = tokens.map(|(key, line)| (Command::MenuKey(key), line));
    for (command, line) in keys.into_iter().chain(setup) {
        assert_eq!(encoded(command.clone()), line, "{command:?}");
        assert_eq!(encode(&command, None).as_deref(), Ok(line), "{command:?}");
    }
}

#[test]
fn menu_keys_are_answered_by_no_line() {
    for key in MenuKey::ALL {
        let command = Command::MenuKey(key);
        assert_eq!(
            command.confirmation(),
            ConfirmationRule::Unanswered,
            "{key:?}"
        );
        for line in ["MNMEN OFF", "MNMEN ON", "MV50"] {
            assert!(!confirms(&command, line), "{key:?} by {line:?}");
        }
    }
}

/// An unanswered rule on a value set would report every set as carried out.
#[test]
fn only_menu_keys_go_unanswered() {
    for command in all_commands() {
        let is_unanswered = command.confirmation() == ConfirmationRule::Unanswered;
        let is_menu_key = matches!(command, Command::MenuKey(_));
        assert_eq!(is_unanswered, is_menu_key, "{command:?}");
    }
}

#[test]
fn a_setup_menu_set_is_followed_by_its_query() {
    let open = Command::OnScreenMenu { open: true };
    assert_eq!(open.query_after(), Some(QueryTarget::OnScreenMenu));
    assert_eq!(
        Command::OnScreenMenu { open: false }.query_after(),
        Some(QueryTarget::OnScreenMenu)
    );
    assert!(confirms(&open, "MNMEN ON"));
    assert!(!confirms(&open, "MNMEN OFF"));
}
