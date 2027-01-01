use std::collections::BTreeSet;

use denon_core::SimulatorProfile::{X3600h, X3800h};
use denon_core::{Availability, Capabilities, ReceiverState, SETTABLE_SOUND_DETAILS};

use super::*;
use crate::test_bench::{Bench, LIVING_ROOM, is_online};
use crate::types::{Connection, ReceiverView};

fn model(has_dirac: bool) -> Capabilities {
    Capabilities {
        model: "AVR-TEST".to_owned(),
        mac: None,
        zones: 2,
        has_dirac,
        has_audyssey: true,
        maximum_volume: None,
        supported_commands: BTreeSet::new(),
        sources: Vec::new(),
        quick_select_slots: None,
    }
}

fn snapshot_with(has_dirac: bool, change: impl FnOnce(&mut ReceiverState)) -> Snapshot {
    let mut state = ReceiverState::default();
    change(&mut state);
    Snapshot {
        connection: ConnectionState::Online,
        state,
        capabilities: Some(model(has_dirac)),
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: denon_core::HdmiRead::default(),
        dirac_slot_awaited: false,
    }
}

fn find(settings: &[SettingView], id: SettingId) -> Option<SettingView> {
    settings.iter().find(|setting| setting.id == id).cloned()
}

fn choice(options: &[SettingOption], chosen: Option<SettingOption>) -> SettingValue {
    let options = options.to_vec();
    SettingValue::Choice { options, chosen }
}

fn on(on: bool) -> SettingValue {
    SettingValue::Switch { on: Some(on) }
}

/// What to change a setting to, so that something has to be sent.
fn another(value: &SettingValue) -> SettingChange {
    match value {
        SettingValue::Switch { on } => SettingChange::Switch { on: !on.unwrap() },
        SettingValue::Choice { options, chosen } => {
            let other = options.iter().find(|option| Some(**option) != *chosen);
            SettingChange::Option {
                option: *other.unwrap(),
            }
        }
        SettingValue::Number { value, maximum, .. } => SettingChange::Number {
            value: if *value == Some(*maximum) {
                *maximum - 1
            } else {
                *maximum
            },
        },
    }
}

fn holds(value: &SettingValue, change: SettingChange) -> bool {
    match (value, change) {
        (SettingValue::Switch { on }, SettingChange::Switch { on: wanted }) => *on == Some(wanted),
        (SettingValue::Choice { chosen, .. }, SettingChange::Option { option }) => {
            *chosen == Some(option)
        }
        (SettingValue::Number { value, .. }, SettingChange::Number { value: wanted }) => {
            *value == Some(wanted)
        }
        _ => false,
    }
}

#[test]
fn every_sound_detail_the_receiver_takes_is_listed_once() {
    let sounds: Vec<SoundDetailKind> = SettingId::ALL
        .into_iter()
        .filter_map(|id| match origin(id) {
            Origin::Sound(kind) => Some(kind),
            Origin::Audyssey(_) | Origin::Device(_) | Origin::Dimmer => None,
        })
        .collect();
    assert_eq!(sounds.len(), SETTABLE_SOUND_DETAILS.len());
    for kind in SETTABLE_SOUND_DETAILS {
        assert!(sounds.contains(&kind), "{kind:?}");
    }
    let distinct: BTreeSet<String> = SettingId::ALL.map(|id| format!("{id:?}")).into();
    assert_eq!(distinct.len(), SettingId::ALL.len());
}

/// Each value to choose from is another one for the app, and is set as what it is shown as.
#[test]
fn every_value_offered_is_told_apart_and_settable() {
    for id in SettingId::ALL {
        let values = match form(id) {
            Form::Switch(values) => values.to_vec(),
            Form::Choice(values) => values,
            Form::Number { range, value, .. } => {
                let ends = [*range.start(), *range.end()];
                ends.map(|number| value(number).unwrap()).to_vec()
            }
        };
        let shown: Vec<Shown> = values.iter().map(|value| value.shown().unwrap()).collect();
        for (place, one) in shown.iter().enumerate() {
            assert!(!shown[..place].contains(one), "{id:?}: {one:?}");
        }
        assert!(shown.len() > 1, "{id:?}");
    }
}

#[test]
fn a_setting_carries_its_value_and_what_it_takes() {
    let snapshot = snapshot_with(false, |state| {
        for detail in [
            SoundDetail::DialogueEnhancer(Intensity::Low),
            SoundDetail::AudioDelay(40),
            SoundDetail::CinemaEq(true),
            SoundDetail::ImaxLowPass(120),
        ] {
            state.audio.sound_details.insert(detail.kind(), detail);
        }
        state.audio.reference_level = Some(10);
        state.audio.dynamic_eq = Some(true);
    });
    let settings = settings(&snapshot);
    let value = |id| find(&settings, id).map(|setting| setting.value);
    use SettingOption::{High, Low, Medium, Off};
    assert_eq!(
        value(SettingId::DialogueEnhancer),
        Some(choice(&[Off, Low, Medium, High], Some(Low)))
    );
    let delay = SettingValue::Number {
        value: Some(40),
        minimum: 0,
        maximum: 500,
        step: 1,
        unit: SettingUnit::Milliseconds,
    };
    assert_eq!(value(SettingId::AudioDelay), Some(delay));
    assert_eq!(value(SettingId::CinemaEq), Some(on(true)));
    let Some(SettingValue::Choice { options, chosen }) = value(SettingId::ImaxLowPass) else {
        panic!("no choice");
    };
    assert_eq!(chosen, Some(SettingOption::Hertz { value: 120 }));
    assert_eq!(options.len(), 10);
    let levels = [0, 5, 10, 15].map(|value| SettingOption::Decibels { value });
    assert_eq!(
        value(SettingId::ReferenceLevel),
        Some(choice(&levels, Some(levels[2])))
    );
    assert!(settings.iter().all(|setting| setting.block.is_none()));
}

/// They stand there as told, and the list to choose from leaves them out.
#[test]
fn a_value_that_cannot_be_set_is_shown_all_the_same() {
    let snapshot = snapshot_with(false, |state| {
        state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Manual));
        state.audio.dynamic_volume = Some(DynamicVolumeLevel::Unknown("XYZ".to_owned()));
        for detail in [SoundDetail::EffectLevel(0), SoundDetail::ImaxHighPass(75)] {
            state.audio.sound_details.insert(detail.kind(), detail);
        }
    });
    let settings = settings(&snapshot);
    let value = |id| find(&settings, id).unwrap().value;
    let SettingValue::Choice { options, chosen } = value(SettingId::MultEq) else {
        panic!("no choice");
    };
    assert_eq!(chosen, Some(SettingOption::Manual));
    assert!(!options.contains(&SettingOption::Manual));
    let SettingValue::Choice { chosen, .. } = value(SettingId::DynamicVolume) else {
        panic!("no choice");
    };
    assert_eq!(chosen, None, "a word nobody knows");
    let SettingValue::Number {
        value: level,
        minimum,
        ..
    } = value(SettingId::EffectLevel)
    else {
        panic!("no number");
    };
    assert_eq!((level, minimum), (Some(0), 1));
    let SettingValue::Choice { chosen, .. } = value(SettingId::ImaxHighPass) else {
        panic!("no choice");
    };
    assert_eq!(chosen, Some(SettingOption::Hertz { value: 75 }));
    let manual = SettingChange::Option {
        option: SettingOption::Manual,
    };
    let refused = setting_command(&snapshot, SettingId::MultEq, manual);
    let out_of_range = CommandOutcome::refused(RefusalReason::OutOfRange);
    assert_eq!(refused, Err(out_of_range));
}

#[test]
fn a_setting_is_still_to_come_until_everything_was_asked_and_then_missing() {
    let block = |expected, connection| {
        let snapshot = Snapshot {
            details_expected: expected,
            connection,
            ..snapshot_with(false, |_| {})
        };
        let setting = find(&settings(&snapshot), SettingId::SpeakerPreset);
        setting.map(|setting| setting.block)
    };
    let online = ConnectionState::Online;
    assert_eq!(block(true, online), Some(Some(BlockReason::NotReadYet)));
    assert_eq!(block(false, online), None);
    let reading = ConnectionState::Synchronising;
    assert_eq!(block(true, reading), Some(Some(BlockReason::Offline)));
    let unknown_model = Snapshot {
        details_expected: true,
        capabilities: None,
        ..snapshot_with(false, |_| {})
    };
    assert_eq!(settings(&unknown_model).len(), SettingId::ALL.len());
}

#[test]
fn a_model_with_dirac_or_without_audyssey_lists_no_audyssey_value() {
    let tell = |state: &mut ReceiverState| {
        state.audio.dynamic_eq = Some(false);
        state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Off));
        state.audio.reference_level = Some(0);
        let off = DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Off);
        state.audio.dynamic_volume = Some(off);
    };
    assert_eq!(settings(&snapshot_with(false, tell)).len(), 4);
    assert_eq!(settings(&snapshot_with(true, tell)), []);
    let mut neither = snapshot_with(false, tell);
    neither.capabilities.as_mut().unwrap().has_audyssey = false;
    assert_eq!(settings(&neither), []);
}

#[test]
fn each_setting_says_why_it_cannot_be_changed() {
    let sound = |detail: SoundDetail, offer: Option<Availability>| {
        move |state: &mut ReceiverState| {
            let audio = &mut state.audio;
            audio.sound_details.insert(detail.kind(), detail);
            let offer = offer.map(|offer| (detail.kind(), offer));
            audio.sound_detail_availability.extend(offer);
        }
    };
    let block = |has_dirac, id, change: &dyn Fn(&mut ReceiverState)| {
        let snapshot = snapshot_with(has_dirac, |state| change(state));
        find(&settings(&snapshot), id).unwrap().block
    };
    let greyed = Some(Availability::NotAdjustable);
    let cinema = sound(SoundDetail::CinemaEq(true), greyed);
    assert_eq!(
        block(false, SettingId::CinemaEq, &cinema),
        Some(BlockReason::NotForThisSignal)
    );
    let headphones = sound(SoundDetail::HeadphoneEq(false), greyed);
    assert_eq!(
        block(false, SettingId::HeadphoneEq, &headphones),
        Some(BlockReason::HeadphonesMissing)
    );
    let switch = sound(SoundDetail::GraphicEq(false), None);
    let with_dirac = |state: &mut ReceiverState| {
        switch(state);
        state.audio.dirac_active_slot = Some(Some(1));
    };
    assert_eq!(
        block(true, SettingId::GraphicEq, &with_dirac),
        Some(BlockReason::DiracOn)
    );
    let with_mult_eq = |state: &mut ReceiverState| {
        switch(state);
        state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Flat));
    };
    assert_eq!(
        block(false, SettingId::GraphicEq, &with_mult_eq),
        Some(BlockReason::MultEqOn)
    );
    let reference = |state: &mut ReceiverState| {
        state.audio.reference_level = Some(0);
        state.audio.dynamic_eq = Some(false);
    };
    assert_eq!(
        block(false, SettingId::ReferenceLevel, &reference),
        Some(BlockReason::DynamicEqOff)
    );
    let uncalibrated = |state: &mut ReceiverState| {
        reference(state);
        state.audio.audyssey_calibrated = Some(false);
    };
    for id in [SettingId::ReferenceLevel, SettingId::DynamicEq] {
        let reason = block(false, id, &uncalibrated);
        assert_eq!(reason, Some(BlockReason::NotCalibrated), "{id:?}");
    }
    let bluetooth = |state: &mut ReceiverState| {
        for detail in [
            DeviceDetail::BluetoothTransmitter(false),
            DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers),
        ] {
            state.device.details.insert(detail.kind(), detail);
        }
    };
    let transmitter_off = Some(BlockReason::BluetoothTransmitterOff);
    let output = SettingId::BluetoothOutput;
    assert_eq!(block(false, output, &bluetooth), transmitter_off);
    let transmitter = SettingId::BluetoothTransmitter;
    assert_eq!(block(false, transmitter, &bluetooth), None);
    let standby = |state: &mut ReceiverState| {
        uncalibrated(state);
        bluetooth(state);
        state.main.power = Some(false);
    };
    for id in [SettingId::DynamicEq, transmitter, output] {
        let reason = block(false, id, &standby);
        assert_eq!(reason, Some(BlockReason::MainZoneOff), "{id:?}");
    }
}

/// The receiver tells last of all whether it takes a setting now.
#[test]
fn a_setting_is_not_free_before_the_receiver_has_told_what_it_depends_on() {
    let tell = |state: &mut ReceiverState| {
        let details = [
            SoundDetail::CinemaEq(true),
            SoundDetail::HeadphoneEq(false),
            SoundDetail::GraphicEq(false),
        ];
        let details = details.map(|detail| (detail.kind(), detail));
        state.audio.sound_details.extend(details);
        state.audio.dynamic_eq = Some(true);
        let output = DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers);
        state.device.details.insert(output.kind(), output);
    };
    let answer = |state: &mut ReceiverState| {
        let offers = &mut state.audio.sound_detail_availability;
        offers.insert(SoundDetailKind::CinemaEq, Availability::Available);
        offers.insert(SoundDetailKind::HeadphoneEq, Availability::Available);
        offers.insert(SoundDetailKind::GraphicEq, Availability::Available);
        state.audio.audyssey_calibrated = Some(true);
        let transmitter = DeviceDetail::BluetoothTransmitter(true);
        state.device.details.insert(transmitter.kind(), transmitter);
    };
    let reading = Snapshot {
        details_expected: true,
        ..snapshot_with(false, tell)
    };
    let mut answered = reading.clone();
    answer(&mut answered.state);
    let unanswered = snapshot_with(false, tell);
    for id in [
        SettingId::CinemaEq,
        SettingId::HeadphoneEq,
        SettingId::GraphicEq,
        SettingId::DynamicEq,
        SettingId::BluetoothOutput,
    ] {
        let block = |snapshot| find(&settings(snapshot), id).unwrap().block;
        assert_eq!(block(&reading), Some(BlockReason::NotReadYet), "{id:?}");
        assert_eq!(block(&answered), None, "{id:?}");
        assert_eq!(
            block(&unanswered),
            None,
            "{id:?}: nothing said, nothing known"
        );
    }
}

#[test]
fn a_setting_tells_whether_the_receiver_offers_it_apart_from_other_reasons() {
    let offered = |offer: Option<Availability>, details_expected| {
        let mut snapshot = snapshot_with(false, |state| {
            let detail = SoundDetail::CinemaEq(true);
            state.audio.sound_details.insert(detail.kind(), detail);
            let offer = offer.map(|offer| (detail.kind(), offer));
            state.audio.sound_detail_availability.extend(offer);
        });
        snapshot.details_expected = details_expected;
        let setting = find(&settings(&snapshot), SettingId::CinemaEq);
        setting.unwrap().is_offered
    };
    assert_eq!(offered(None, true), None);
    assert_eq!(offered(None, false), Some(true));
    for expected in [true, false] {
        assert_eq!(offered(Some(Availability::Available), expected), Some(true));
        let greyed = Some(Availability::NotAdjustable);
        assert_eq!(offered(greyed, expected), Some(false));
    }
}

#[tokio::test(start_paused = true)]
async fn while_reading_no_setting_is_free_and_then_refused() {
    for profile in [X3800h, X3600h] {
        let bench = Bench::new(profile).await;
        bench.receiver.set_audyssey_calibrated(false);
        bench.open(LIVING_ROOM, &bench.listener).await;
        bench.listener.wait_for(|view| view.everything_read).await;
        let mut free = Vec::new();
        for (_, view) in bench.listener.reports() {
            for setting in view.settings {
                match setting.block {
                    None => free.push(setting.id),
                    Some(block) => assert!(
                        !free.contains(&setting.id),
                        "{profile:?}: {:?} was free, then {block:?}",
                        setting.id
                    ),
                }
            }
        }
        assert!(!free.is_empty());
    }
}

/// The settings that wait for something are opened up first, as a person would do it.
async fn every_setting_is_set_on(bench: Bench, ignored: &[SettingId]) -> Vec<SettingId> {
    let link = bench.engine.link().unwrap();
    for (id, change) in [
        (SettingId::MultEq, SettingOption::Flat),
        (SettingId::DynamicVolume, SettingOption::Light),
    ]
    .map(|(id, option)| (id, SettingChange::Option { option }))
    .into_iter()
    .chain([
        (SettingId::DynamicEq, SettingChange::Switch { on: true }),
        (
            SettingId::BluetoothTransmitter,
            SettingChange::Switch { on: true },
        ),
    ]) {
        link.set_setting(id, change).await;
    }
    let mut listed: Vec<SettingId> = bench.view().settings.iter().map(|it| it.id).collect();
    // Two wait for another one that is switched off later, and with IMAX changed the receiver's
    // menus no longer tell what it offers.
    listed.sort_by_key(|id| match id {
        SettingId::ReferenceLevel | SettingId::BluetoothOutput => 0,
        SettingId::Imax => 2,
        _ => 1,
    });
    let mut set = Vec::new();
    for id in listed {
        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
        let setting = find(&bench.view().settings, id).unwrap();
        if let Some(block) = setting.block {
            let before = bench.receiver.sent_lines().len();
            let refused = link.set_setting(id, another(&setting.value)).await;
            assert_eq!(refused, CommandOutcome::blocked(block), "{id:?}");
            assert_eq!(bench.sets_since(before), [""; 0], "{id:?}");
            continue;
        }
        let change = another(&setting.value);
        let outcome = link.set_setting(id, change).await;
        if ignored.contains(&id) {
            assert_eq!(outcome, CommandOutcome::NotConfirmed, "{id:?}");
            continue;
        }
        assert_eq!(outcome, CommandOutcome::Confirmed, "{id:?} {change:?}");
        let is_told = |view: &ReceiverView| {
            find(&view.settings, id).is_some_and(|setting| holds(&setting.value, change))
        };
        bench.listener.wait_for(is_told).await;
        let again = link.set_setting(id, change).await;
        assert_eq!(again, CommandOutcome::AlreadySet, "{id:?}");
        set.push(id);
    }
    set
}

/// The menus of the receiver, with everything but IMAX's own details and the headphone EQ offered.
const AUDIO_MENU: &str = "0222202011200000";
const SURROUND_MENU: &str = "22020000000002220000000200000000";

#[tokio::test(start_paused = true)]
async fn the_model_with_dirac_takes_its_settings() {
    let bench = Bench::online(X3800h).await;
    for (menu, digits) in [("SSAUDSTS", AUDIO_MENU), ("SSSDPSTS", SURROUND_MENU)] {
        bench.receiver.change_in_setup_menu(menu, digits);
    }
    bench.engine.link().unwrap().select_dirac_slot(None).await;
    let set = every_setting_is_set_on(bench, &[]).await;
    let expected = [
        SettingId::BluetoothOutput,
        SettingId::DialogueEnhancer,
        SettingId::DynamicCompression,
        SettingId::CinemaEq,
        SettingId::LoudnessManagement,
        SettingId::AudioDelay,
        SettingId::BassSync,
        SettingId::SpeakerVirtualizer,
        SettingId::EffectLevel,
        SettingId::DelayTime,
        SettingId::Restorer,
        SettingId::GraphicEq,
        SettingId::SpeakerPreset,
        SettingId::Dimmer,
        SettingId::HdmiMonitor,
        SettingId::BluetoothTransmitter,
        SettingId::Imax,
    ];
    assert_eq!(set, expected);
}

#[tokio::test(start_paused = true)]
async fn the_model_with_audyssey_takes_its_settings() {
    let bench = Bench::online(X3600h).await;
    // This model does not tell that it offers the headphone EQ only with headphones.
    let set = every_setting_is_set_on(bench, &[SettingId::HeadphoneEq]).await;
    let expected = [
        SettingId::ReferenceLevel,
        SettingId::BluetoothOutput,
        SettingId::CinemaEq,
        SettingId::AudioDelay,
        SettingId::SpeakerVirtualizer,
        SettingId::CenterSpread,
        SettingId::MultEq,
        SettingId::DynamicEq,
        SettingId::DynamicVolume,
        SettingId::Dimmer,
        SettingId::HdmiMonitor,
        SettingId::BluetoothTransmitter,
    ];
    assert_eq!(set, expected);
}

#[tokio::test(start_paused = true)]
async fn the_graphic_eq_is_switched_once_mult_eq_is_off() {
    let bench = Bench::online(X3600h).await;
    let link = bench.engine.link().unwrap();
    let on = SettingChange::Switch { on: true };
    let refused = link.set_setting(SettingId::GraphicEq, on).await;
    assert_eq!(refused, CommandOutcome::blocked(BlockReason::MultEqOn));
    let off = SettingChange::Option {
        option: SettingOption::Off,
    };
    link.set_setting(SettingId::MultEq, off).await;
    let is_free = |view: &ReceiverView| {
        find(&view.settings, SettingId::GraphicEq).is_some_and(|it| it.block.is_none())
    };
    bench.listener.wait_for(is_free).await;
    let set = link.set_setting(SettingId::GraphicEq, on).await;
    assert_eq!(set, CommandOutcome::Confirmed);
}

#[tokio::test(start_paused = true)]
async fn a_change_that_does_not_fit_is_not_sent() {
    let bench = Bench::online(X3600h).await;
    let link = bench.engine.link().unwrap();
    let before = bench.receiver.sent_lines().len();
    let unsupported = CommandOutcome::refused(RefusalReason::NotSupported);
    let out_of_range = CommandOutcome::refused(RefusalReason::OutOfRange);
    let number = |value| SettingChange::Number { value };
    let option = |option| SettingChange::Option { option };
    let switch = SettingChange::Switch { on: true };
    for (id, change, expected) in [
        (SettingId::AudioDelay, number(-1), &out_of_range),
        (SettingId::AudioDelay, number(501), &out_of_range),
        (SettingId::AudioDelay, number(i32::MAX), &out_of_range),
        (SettingId::AudioDelay, switch, &unsupported),
        (SettingId::DynamicEq, number(1), &unsupported),
        (SettingId::Dimmer, switch, &unsupported),
        (
            SettingId::Dimmer,
            option(SettingOption::High),
            &out_of_range,
        ),
        (
            SettingId::MultEq,
            option(SettingOption::Manual),
            &out_of_range,
        ),
        (
            SettingId::SpeakerPreset,
            option(SettingOption::First),
            &unsupported,
        ),
    ] {
        let outcome = link.set_setting(id, change).await;
        assert_eq!(outcome, *expected, "{id:?} {change:?}");
    }
    assert_eq!(bench.sets_since(before), [""; 0]);
}

/// Measured on the X3600H (2027-01-01).
#[tokio::test(start_paused = true)]
async fn dynamic_eq_opens_the_reference_level_and_switches_mult_eq_on() {
    let bench = Bench::online(X3600h).await;
    let link = bench.engine.link().unwrap();
    let ten = SettingChange::Option {
        option: SettingOption::Decibels { value: 10 },
    };
    let refused = link.set_setting(SettingId::ReferenceLevel, ten).await;
    assert_eq!(refused, CommandOutcome::blocked(BlockReason::DynamicEqOff));
    let off = SettingChange::Option {
        option: SettingOption::Off,
    };
    let confirmed = CommandOutcome::Confirmed;
    assert_eq!(link.set_setting(SettingId::MultEq, off).await, confirmed);
    let on = SettingChange::Switch { on: true };
    assert_eq!(link.set_setting(SettingId::DynamicEq, on).await, confirmed);
    let level = link.set_setting(SettingId::ReferenceLevel, ten).await;
    assert_eq!(level, confirmed);
    let is_on = |view: &ReceiverView| {
        let mode = find(&view.settings, SettingId::MultEq).unwrap().value;
        matches!(mode, SettingValue::Choice { chosen, .. } if chosen == Some(SettingOption::Audyssey))
    };
    bench.listener.wait_for(is_on).await;
}

/// The short reading for a card asks for none of the details.
#[tokio::test(start_paused = true)]
async fn settings_nobody_looks_at_are_still_to_come() {
    let bench = Bench::new(X3800h).await;
    bench.engine.show_details(false);
    bench.open(LIVING_ROOM, &bench.listener).await;
    bench.listener.wait_for(is_online).await;
    tokio::time::sleep(std::time::Duration::from_secs(20)).await;
    let block = |view: &ReceiverView, id| find(&view.settings, id).map(|setting| setting.block);
    let unread = Some(Some(BlockReason::NotReadYet));
    let preset = SettingId::SpeakerPreset;
    assert_eq!(block(&bench.view(), preset), unread);
    assert_eq!(bench.sent("SPPR ?"), 0);
    bench.engine.show_details(true);
    let is_read = |view: &ReceiverView| block(view, preset) == Some(None);
    bench.listener.wait_for(is_read).await;
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_locks_every_setting() {
    let bench = Bench::online(X3600h).await;
    bench.receiver.set_answering(false);
    bench.receiver.drop_connections();
    let is_away = |view: &ReceiverView| !matches!(view.connection, Connection::Online);
    let view = bench.listener.wait_for(is_away).await;
    assert!(!view.settings.is_empty());
    for setting in &view.settings {
        assert_eq!(setting.block, Some(BlockReason::Offline), "{setting:?}");
    }
    let link = bench.engine.link().unwrap();
    let switch = SettingChange::Switch { on: true };
    let refused = link.set_setting(SettingId::DynamicEq, switch).await;
    assert_eq!(refused, CommandOutcome::NotConnected);
}
