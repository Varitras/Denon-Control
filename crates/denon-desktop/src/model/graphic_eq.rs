#[cfg(test)]
mod tests {
    use denon_core::{
        Capabilities, Changed, ChannelCell, ChannelPresence, Command, ConnectionState,
        CrossoverGroup, DeviceDetail, Error, Event, KnownChannel, KnownMultEqMode, SetupEntry,
        SetupQuery, SetupValue, Snapshot, SoundDetail, Source, SpeakerMap, SpeakerPreset,
    };

    use super::*;
    use crate::appearance::VolumeScale;
    use crate::model::action::{Origin, Outcome, Refusal};
    use crate::model::device::Notice;
    use crate::model::history::{UndoPlan, UndoRead};
    use crate::model::pending::{PENDING_TIMEOUT_SECONDS, RequestId};

    const CLOCK: &str = "12:00:00";
    const FLAT: &str = "500:500:500:500:500:500:500:500:500";
    const FRONT: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Front);
    const SURROUND: EqualizerTarget = EqualizerTarget::Group(CrossoverGroup::Surround);
    /// The band at 1 kHz.
    const ONE_KILOHERTZ: usize = 4;
    /// Past the time the new source's values may take to arrive.
    const SOURCE_SETTLED: f64 = 3.0;

    fn list(names: &[&str]) -> SetupValue {
        let entry = |name: &&str| SetupEntry {
            name: (*name).to_owned(),
            value: FLAT.to_owned(),
        };
        SetupValue::List(names.iter().map(entry).collect())
    }

    fn single(value: &str) -> SetupValue {
        SetupValue::Single(value.to_owned())
    }

    fn speaker_map(labels: &[&'static str]) -> SpeakerMap {
        let cell = |(index, label): (usize, &&'static str)| ChannelCell {
            label,
            index: index as u8,
            row: 0,
            column: index as u8,
            presence: ChannelPresence::Inactive,
        };
        SpeakerMap {
            input_signal: Vec::new(),
            active_speakers: labels.iter().enumerate().map(cell).collect(),
            skipped_entries: 0,
        }
    }

    /// Fronts, center, surrounds and a subwoofer; each curve flat, without room correction.
    fn state() -> ReceiverState {
        let mut state = ReceiverState {
            system_power: Some(true),
            speaker_map: Some(speaker_map(&["FL", "C", "FR", "SW", "SL", "SR"])),
            ..ReceiverState::default()
        };
        state.main.source = Some(Source::from_token("BD"));
        state.main.power = Some(true);
        state.audio.dirac_active_slot = Some(None);
        state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Off));
        let on = SoundDetail::GraphicEq(true);
        state.audio.sound_details.insert(on.kind(), on);
        let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::One);
        state.device.details.insert(preset.kind(), preset);
        state.setup_values.extend([
            (SetupValueKind::EqualizerSpeakers, single("LRS")),
            (SetupValueKind::EqualizerCurveOfAll, single(FLAT)),
            (
                SetupValueKind::EqualizerCurves,
                list(&["FRO", "CEN", "SUR", "SBK"]),
            ),
            (
                SetupValueKind::EqualizerCurvesOfEach,
                list(&["FL", "FR", "CEN", "SL", "SR", "SBL"]),
            ),
        ]);
        state
    }

    fn snapshot(connection: ConnectionState, state: ReceiverState) -> Snapshot {
        Snapshot {
            connection,
            state,
            capabilities: Some(Capabilities {
                model: "AVC-X3800H".to_owned(),
                mac: None,
                zones: 2,
                has_dirac: true,
                has_audyssey: false,
                maximum_volume: None,
                supported_commands: Default::default(),
                sources: Vec::new(),
                quick_select_slots: None,
            }),
            speaker_map_expected: false,
            hdmi_read: Default::default(),
            dirac_slot_awaited: false,
        }
    }

    fn online(state: ReceiverState) -> Snapshot {
        snapshot(ConnectionState::Online, state)
    }

    fn model() -> DeviceModel {
        DeviceModel::from_snapshot("Test", online(state()))
    }

    fn mode_query() -> QueryTarget {
        QueryTarget::SetupValues(SetupQuery::EqualizerSpeakers)
    }

    /// Answers the read that is due, as the receiver does for its setting now.
    fn answer_read(model: &mut DeviceModel) {
        let read = model.take_graphic_eq_read().expect("a read is due");
        let speakers = model.state.equalizer_speakers().expect("told");
        let curves = QueryTarget::SetupValues(speakers.curves().query());
        model.answer_graphic_eq_read(read, GraphicEqRead::Read(vec![mode_query(), curves]));
    }

    /// The window over `model`, its curves read.
    fn opened(state: ReceiverState) -> (DeviceModel, GraphicEqWindow) {
        let mut model = DeviceModel::from_snapshot("Test", online(state));
        model.open_graphic_eq();
        answer_read(&mut model);
        (model, GraphicEqWindow::default())
    }

    fn report(model: &mut DeviceModel, change: impl FnOnce(&mut ReceiverState)) {
        let mut state = model.state.clone();
        change(&mut state);
        model.resync(online(state));
    }

    /// The receiver's line of one curve.
    fn tell(state: &mut ReceiverState, curve: EqualizerCurve) {
        let value = curve.tenths.map(|tenths| (500 + tenths).to_string());
        let value = value.join(":");
        let kind = curve.target.speakers().curves();
        let told = match state.setup_values.get(&kind) {
            Some(SetupValue::List(entries)) => {
                let mut entries = entries.clone();
                let entry = entries
                    .iter_mut()
                    .find(|entry| Some(entry.name.as_str()) == curve.target.name());
                entry.expect("listed").value = value;
                SetupValue::List(entries)
            }
            _ => SetupValue::Single(value),
        };
        state.setup_values.insert(kind, told);
    }

    fn curve(target: EqualizerTarget, tenths: i16) -> EqualizerCurve {
        let mut curve = EqualizerCurve {
            target,
            tenths: [0; EQUALIZER_BANDS.len()],
        };
        curve.tenths[ONE_KILOHERTZ] = tenths;
        curve
    }

    fn set(target: EqualizerTarget, tenths: i16) -> Action {
        Action::SetEqualizerCurve(curve(target, tenths))
    }

    fn submit(model: &mut DeviceModel, action: &Action, now: f64) -> Outcome {
        model.submit(action, Origin::Click, now, CLOCK, false)
    }

    fn sent(outcome: Outcome) -> (RequestId, EqualizerCurve) {
        match outcome {
            Outcome::Send(Command::SetEqualizerCurve(curve), request) => (request, curve),
            other => panic!("expected a curve, got {other:?}"),
        }
    }

    /// Sends the curve at once; the receiver echoes it.
    fn change(model: &mut DeviceModel, target: EqualizerTarget, tenths: i16, now: f64) {
        model.tick(now, false);
        let action = set(target, tenths);
        let (request, curve) = sent(submit(model, &action, now));
        model.on_result(request, Ok(()));
        report(model, |state| tell(state, curve));
    }

    fn switch_dirac(model: &mut DeviceModel, slot: Option<u8>) {
        let mut state = model.state.clone();
        state.audio.dirac_active_slot = Some(slot);
        let event = Event::Changed(Changed::DiracActiveSlot(slot));
        model.apply(&event, || online(state));
    }

    fn switch_preset(model: &mut DeviceModel, preset: SpeakerPreset) {
        let mut state = model.state.clone();
        let detail = DeviceDetail::SpeakerPreset(preset);
        state.device.details.insert(detail.kind(), detail);
        let event = Event::Changed(Changed::DeviceDetail(detail));
        model.apply(&event, || online(state));
    }

    fn disconnect(model: &mut DeviceModel) {
        let lost = ConnectionState::Disconnected;
        let state = model.state.clone();
        model.apply(&Event::Connection(lost), || snapshot(lost, state));
    }

    fn name(target: EqualizerTarget) -> String {
        target_name(target).text(Language::German)
    }

    #[test]
    fn the_speakers_of_the_layout_are_offered() {
        let offered = |mode: &str, labels: &[&'static str]| -> Vec<String> {
            let mut state = state();
            state
                .setup_values
                .insert(SetupValueKind::EqualizerSpeakers, single(mode));
            state.speaker_map = Some(speaker_map(labels));
            let (model, mut window) = opened(state);
            let targets = window.view(&model).targets;
            targets.into_iter().map(name).collect()
        };
        let layout = ["FL", "C", "FR", "SW", "SL", "SR", "FWL"];
        assert_eq!(offered("ALL", &layout), ["Alle Lautsprecher"]);
        assert_eq!(offered("LRS", &layout), ["Front", "Center", "Surround"]);
        assert_eq!(offered("EAC", &layout), ["FL", "FR", "C", "SL", "SR"]);
        // The receiver told no curve of these heights.
        assert_eq!(offered("LRS", &["FL", "FR", "TFL", "TFR"]), ["Front"]);
    }

    /// The map comes from another read, which can fail.
    #[test]
    fn without_a_speaker_map_every_curve_told_is_offered() {
        let mut state = state();
        state.speaker_map = None;
        let (model, mut window) = opened(state);
        let targets = window.view(&model).targets;
        let names: Vec<String> = targets.into_iter().map(name).collect();
        assert_eq!(names, ["Front", "Center", "Surround", "Surround Back"]);
    }

    #[test]
    fn a_speaker_chosen_is_shown_until_the_setting_no_longer_has_it() {
        let (mut model, mut window) = opened(state());
        report(&mut model, |state| tell(state, curve(SURROUND, -30)));
        assert_eq!(window.view(&model).target, Some(FRONT));
        window.choose(SURROUND);
        let view = window.view(&model);
        assert_eq!(view.target, Some(SURROUND));
        assert_eq!(view.tenths, Some(curve(SURROUND, -30).tenths));
        report(&mut model, |state| {
            let each = (SetupValueKind::EqualizerSpeakers, single("EAC"));
            state.setup_values.extend([each]);
        });
        let front_left = EqualizerTarget::Channel(KnownChannel::FrontLeft);
        assert_eq!(window.view(&model).target, Some(front_left));
    }

    #[test]
    fn a_curve_never_told_is_unknown_and_locked() {
        let mut state = state();
        state.setup_values.remove(&SetupValueKind::EqualizerCurves);
        let (model, mut window) = opened(state);
        let view = window.view(&model);
        assert_eq!((view.target, view.tenths), (None, None));
        assert!(!view.usable && !view.can_reset);
        assert_eq!(view.note, Some(Text::EqualizerNotRead));
    }

    #[test]
    fn room_correction_greys_everything_and_says_why() {
        type Change = fn(&mut ReceiverState);
        let cases: [(Change, Text); 3] = [
            (
                |state| state.audio.dirac_active_slot = Some(Some(1)),
                Text::ReasonEqualizerDirac,
            ),
            (
                |state| {
                    state.audio.mult_eq = Some(MultEqMode::Known(KnownMultEqMode::Audyssey));
                },
                Text::ReasonEqualizerMultEq,
            ),
            (
                |state| {
                    let kind = SoundDetailKind::GraphicEq;
                    let offer = Availability::NotAvailable;
                    state.audio.sound_detail_availability.insert(kind, offer);
                },
                Text::ReasonEqualizerNotOffered,
            ),
        ];
        for (change, reason) in cases {
            let mut state = state();
            change(&mut state);
            let (mut model, mut window) = opened(state);
            let view = window.view(&model);
            assert_eq!(view.note, Some(reason));
            let usable = [
                view.usable,
                view.switch_usable,
                view.speakers_usable,
                view.targets_usable,
                view.can_reset,
            ];
            assert_eq!(usable, [false; 5], "{reason:?}");
            assert_eq!(view.target, Some(FRONT), "still shown");
            let mode = Action::SetSetupValue {
                kind: SetupValueKind::EqualizerSpeakers,
                value: "EAC".to_owned(),
            };
            for action in [set(FRONT, 10), mode] {
                assert_eq!(submit(&mut model, &action, 1.0), Outcome::Refused);
                let refused = Notice::Refused(Refusal::NotNow(reason));
                assert_eq!(model.notice(), Some(&refused));
            }
        }
    }

    /// Measured on 2026-12-24: the receiver takes a curve while the EQ is off.
    #[test]
    fn with_the_eq_off_the_curve_can_be_changed() {
        let mut state = state();
        let off = SoundDetail::GraphicEq(false);
        state.audio.sound_details.insert(off.kind(), off);
        let (model, mut window) = opened(state);
        let view = window.view(&model);
        assert_eq!(view.on, Some(false));
        assert_eq!(view.note, Some(Text::EqualizerIsOff));
        assert!(view.usable && view.switch_usable);
    }

    #[test]
    fn the_sliders_wait_for_the_read() {
        let mut model = model();
        let mut window = GraphicEqWindow::default();
        model.open_graphic_eq();
        let view = window.view(&model);
        assert!(!view.usable);
        assert_eq!(view.note, Some(Text::EqualizerReading));
        let read = model.take_graphic_eq_read().expect("due");
        assert_eq!(model.take_graphic_eq_read(), None, "once");
        assert!(!window.view(&model).usable);
        for unread in [
            GraphicEqRead::Failed,
            GraphicEqRead::Read(Vec::new()),
            GraphicEqRead::Read(vec![mode_query()]),
        ] {
            model.answer_graphic_eq_read(read, unread.clone());
            let view = window.view(&model);
            assert_eq!(view.note, Some(Text::EqualizerNotRead), "{unread:?}");
            assert!(!view.usable, "{unread:?}");
        }
    }

    #[test]
    fn closing_the_window_ends_its_reads() {
        let (mut model, _) = opened(state());
        model.close_graphic_eq();
        assert!(model.graphic_eq_read().is_none());
        switch_preset(&mut model, SpeakerPreset::Two);
        assert_eq!(model.take_graphic_eq_read(), None);
        model.open_graphic_eq();
        let old = model.take_graphic_eq_read().expect("due");
        model.close_graphic_eq();
        model.open_graphic_eq();
        model.answer_graphic_eq_read(old, GraphicEqRead::Failed);
        assert_eq!(model.graphic_eq_read(), Some(&GraphicEqRead::Reading));
    }

    #[test]
    fn a_switch_at_the_receiver_reads_the_curves_again() {
        type Change = fn(&mut DeviceModel);
        let cases: [(&str, Change); 4] = [
            ("setting", |model| {
                report(model, |state| {
                    let each = (SetupValueKind::EqualizerSpeakers, single("EAC"));
                    state.setup_values.extend([each]);
                });
            }),
            ("preset", |model| switch_preset(model, SpeakerPreset::Two)),
            ("Dirac", |model| {
                switch_dirac(model, Some(1));
                switch_dirac(model, None);
            }),
            ("reconnect", |model| {
                disconnect(model);
                let state = model.state.clone();
                model.resync(online(state));
            }),
        ];
        for (case, change) in cases {
            let (mut model, mut window) = opened(state());
            assert!(window.view(&model).usable, "{case}");
            change(&mut model);
            let view = window.view(&model);
            assert!(!view.usable, "{case}");
            assert_eq!(view.note, Some(Text::EqualizerReading), "{case}");
            answer_read(&mut model);
            assert!(window.view(&model).usable, "{case}");
        }
    }

    /// The receiver tells what it keeps for the new source only after a while.
    #[test]
    fn another_source_reads_the_curves_once_it_has_settled() {
        let (mut model, mut window) = opened(state());
        model.tick(1.0, false);
        report(&mut model, |state| {
            state.main.source = Some(Source::from_token("TV"));
        });
        assert!(!window.view(&model).usable);
        assert_eq!(model.take_graphic_eq_read(), None, "not yet");
        model.tick(1.1, false);
        assert!(model.next_deadline().is_some());
        model.tick(1.1 + SOURCE_SETTLED, false);
        answer_read(&mut model);
        assert!(window.view(&model).usable);
    }

    /// The switch was seen while the first read was on its way.
    #[test]
    fn the_answer_from_before_a_switch_is_dropped() {
        let mut model = model();
        let mut window = GraphicEqWindow::default();
        model.open_graphic_eq();
        let old = model.take_graphic_eq_read().expect("due");
        switch_preset(&mut model, SpeakerPreset::Two);
        model.answer_graphic_eq_read(old, GraphicEqRead::Failed);
        assert_eq!(window.view(&model).note, Some(Text::EqualizerReading));
        answer_read(&mut model);
        assert!(window.view(&model).usable);
    }

    #[test]
    fn offline_the_window_says_so() {
        let (mut model, mut window) = opened(state());
        disconnect(&mut model);
        let view = window.view(&model);
        assert_eq!(view.note, Some(Text::Reconnecting));
        assert!(!view.usable && !view.switch_usable && !view.targets_usable);
        assert_eq!(model.take_graphic_eq_read(), None);
    }

    #[test]
    fn a_drag_is_one_change_at_its_end() {
        let (mut model, mut window) = opened(state());
        for tenths in [5, 20, 15] {
            let held = window.input(&model, ONE_KILOHERTZ, BandInput::Held(tenths));
            assert_eq!(held, None);
        }
        assert_eq!(
            window.view(&model).tenths.map(|bands| bands[ONE_KILOHERTZ]),
            Some(15)
        );
        // Another client's change does not move the slider in the hand; its other bands count.
        let mut told = curve(FRONT, -40);
        told.tenths[0] = 30;
        report(&mut model, |state| tell(state, told));
        assert_eq!(
            window.view(&model).tenths.map(|bands| bands[ONE_KILOHERTZ]),
            Some(15)
        );
        let released = window.input(&model, ONE_KILOHERTZ, BandInput::Released);
        told.tenths[ONE_KILOHERTZ] = 15;
        assert_eq!(released, Some(Action::SetEqualizerCurve(told)));
        assert_eq!(
            window.input(&model, ONE_KILOHERTZ, BandInput::Released),
            None
        );
    }

    #[test]
    fn a_drag_back_to_its_start_sends_nothing() {
        let (model, mut window) = opened(state());
        window.input(&model, ONE_KILOHERTZ, BandInput::Held(20));
        window.input(&model, ONE_KILOHERTZ, BandInput::Held(0));
        let released = window.input(&model, ONE_KILOHERTZ, BandInput::Released);
        assert_eq!(released, None);
    }

    #[test]
    fn a_lock_lets_go_of_the_slider() {
        let (mut model, mut window) = opened(state());
        window.input(&model, ONE_KILOHERTZ, BandInput::Held(20));
        switch_preset(&mut model, SpeakerPreset::Two);
        window.view(&model);
        answer_read(&mut model);
        let released = window.input(&model, ONE_KILOHERTZ, BandInput::Released);
        assert_eq!(released, None);
        assert_eq!(window.view(&model).tenths, Some(curve(FRONT, 0).tenths));
    }

    #[test]
    fn steps_stay_on_the_scale() {
        let (mut model, mut window) = opened(state());
        let mut step = |model: &DeviceModel, input| window.input(model, ONE_KILOHERTZ, input);
        assert_eq!(
            step(&model, BandInput::Steps(1)),
            Some(Action::SetEqualizerCurve(curve(FRONT, 5)))
        );
        assert_eq!(
            step(&model, BandInput::Steps(-2)),
            Some(Action::SetEqualizerCurve(curve(FRONT, -10)))
        );
        assert_eq!(step(&model, BandInput::Set(0)), None);
        report(&mut model, |state| tell(state, curve(FRONT, 55)));
        assert_eq!(
            step(&model, BandInput::Steps(3)),
            Some(Action::SetEqualizerCurve(curve(FRONT, 60)))
        );
        assert_eq!(
            step(&model, BandInput::Set(0)),
            Some(Action::SetEqualizerCurve(curve(FRONT, 0)))
        );
        report(&mut model, |state| tell(state, curve(FRONT, 60)));
        assert_eq!(step(&model, BandInput::Steps(1)), None);
    }

    #[test]
    fn all_to_zero_sets_the_shown_curve_only() {
        let (mut model, mut window) = opened(state());
        assert!(!window.view(&model).can_reset, "flat");
        assert_eq!(window.reset(&model), None);
        report(&mut model, |state| {
            tell(state, curve(SURROUND, 20));
            tell(state, curve(FRONT, 20));
        });
        assert!(window.view(&model).can_reset);
        assert_eq!(window.reset(&model), Some(set(FRONT, 0)));
    }

    /// Every step of a wheel comes faster than the receiver echoes.
    #[test]
    fn the_newest_curve_waits_for_the_echo() {
        let (mut model, mut window) = opened(state());
        let (request, _) = sent(submit(&mut model, &set(FRONT, 5), 1.0));
        for tenths in [10, 15, 20] {
            let step = window.input(&model, ONE_KILOHERTZ, BandInput::Steps(1));
            assert_eq!(step, Some(set(FRONT, tenths)), "from the one asked for");
            let outcome = submit(&mut model, &set(FRONT, tenths), 1.1);
            assert_eq!(outcome, Outcome::Deferred);
        }
        assert_eq!(window.view(&model).tenths, Some(curve(FRONT, 20).tenths));
        assert!(model.tick(1.2, false).is_empty());
        // The window's state is not needed for it.
        model.close_graphic_eq();
        model.on_result(request, Ok(()));
        assert!(model.tick(1.3, false).is_empty(), "its report is to come");
        report(&mut model, |state| tell(state, curve(FRONT, 5)));
        assert!(model.next_deadline().is_some_and(|at| at <= 1.3));
        let next = model.tick(1.4, false);
        assert_eq!(next.len(), 1);
        assert_eq!(next[0].1, Command::SetEqualizerCurve(curve(FRONT, 20)));
        assert!(model.tick(1.5, false).is_empty());
        // The echo of the first moves nothing back while the second is on its way.
        assert_eq!(window.view(&model).tenths, Some(curve(FRONT, 20).tenths));
    }

    #[test]
    fn a_curve_of_another_speaker_does_not_wait() {
        let (mut model, _) = opened(state());
        sent(submit(&mut model, &set(FRONT, 5), 1.0));
        sent(submit(&mut model, &set(SURROUND, 5), 1.0));
    }

    #[test]
    fn a_waiting_curve_is_dropped_with_its_receiver_state() {
        type Change = fn(&mut DeviceModel);
        let cases: [(&str, Change); 4] = [
            ("disconnect", |model| {
                disconnect(model);
                let state = model.state.clone();
                model.resync(online(state));
            }),
            ("source", |model| {
                report(model, |state| {
                    state.main.source = Some(Source::from_token("TV"));
                });
            }),
            ("preset", |model| switch_preset(model, SpeakerPreset::Two)),
            ("Dirac", |model| switch_dirac(model, Some(1))),
        ];
        for (case, change) in cases {
            let (mut model, _) = opened(state());
            let (request, _) = sent(submit(&mut model, &set(FRONT, 5), 1.0));
            submit(&mut model, &set(FRONT, 10), 1.1);
            change(&mut model);
            model.on_result(request, Ok(()));
            report(&mut model, |state| tell(state, curve(FRONT, 5)));
            for now in [1.2, 1.2 + SOURCE_SETTLED, 20.0] {
                assert!(model.tick(now, false).is_empty(), "{case}");
            }
            assert_eq!(
                model.equalizer_curve(FRONT),
                Some(curve(FRONT, 5)),
                "{case}"
            );
        }
    }

    /// The receiver did not take the first, so the slider goes back to what it has.
    #[test]
    fn a_curve_not_confirmed_takes_the_waiting_one_with_it() {
        let failed = |model: &mut DeviceModel, request| {
            let command = String::new();
            model.on_result(request, Err(Error::Unconfirmed { command }));
        };
        let expired = |model: &mut DeviceModel, _| {
            model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
        };
        let ends: [&dyn Fn(&mut DeviceModel, RequestId); 2] = [&failed, &expired];
        for end in ends {
            let (mut model, mut window) = opened(state());
            let (request, _) = sent(submit(&mut model, &set(FRONT, 5), 1.0));
            submit(&mut model, &set(FRONT, 10), 1.1);
            end(&mut model, request);
            assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
            assert!(model.tick(20.0, false).is_empty());
            assert_eq!(window.view(&model).tenths, Some(curve(FRONT, 0).tenths));
        }
    }

    /// Sent although the receiver has it, a curve would end as not confirmed.
    #[test]
    fn the_curve_the_receiver_has_is_not_sent() {
        let (mut model, _) = opened(state());
        assert_eq!(submit(&mut model, &set(FRONT, 0), 1.0), Outcome::Dropped);
    }

    #[test]
    fn other_models_take_no_curve() {
        let mut model = model();
        assert!(is_adjustable(&model));
        let receiver = model.capabilities.as_mut().expect("known");
        receiver.model = "AVR-X3600H".to_owned();
        assert!(!is_adjustable(&model));
        assert_eq!(submit(&mut model, &set(FRONT, 5), 1.0), Outcome::Refused);
        assert_eq!(model.notice(), Some(&Notice::Refused(Refusal::Unsupported)));
    }

    fn rows(model: &DeviceModel, language: Language) -> Vec<(String, String)> {
        let rows = model.history_rows(language, VolumeScale::Decibels, None);
        rows.into_iter()
            .map(|row| (row.label, row.values))
            .collect()
    }

    fn row(label: &str, values: &str) -> (String, String) {
        (label.to_owned(), values.to_owned())
    }

    #[test]
    fn the_history_names_the_speakers_and_the_band() {
        let mut model = model();
        change(&mut model, FRONT, 10, 1.0);
        change(&mut model, EqualizerTarget::All, -15, 5.0);
        change(
            &mut model,
            EqualizerTarget::Channel(KnownChannel::Center),
            5,
            10.0,
        );
        assert_eq!(
            rows(&model, Language::German),
            [
                row("Grafik-EQ C", "1 kHz 0,0 → +0,5 dB"),
                row("Grafik-EQ Alle Lautsprecher", "1 kHz 0,0 → -1,5 dB"),
                row("Grafik-EQ Front", "1 kHz 0,0 → +1,0 dB"),
            ]
        );
        assert_eq!(
            rows(&model, Language::English)[2],
            row("Graphic EQ Front", "1 kHz 0.0 → +1.0 dB")
        );
    }

    #[test]
    fn several_bands_are_one_changed_curve() {
        let mut model = model();
        let mut bent = curve(FRONT, 10);
        bent.tenths[0] = 30;
        report(&mut model, |state| tell(state, bent));
        change(&mut model, FRONT, 0, 1.0);
        let told = rows(&model, Language::German);
        assert_eq!(told, [row("Grafik-EQ Front", "Kurve geändert")]);
    }

    /// The steps of one gesture are taken back as one.
    #[test]
    fn steps_in_quick_succession_are_one_entry() {
        let mut model = model();
        for (tenths, now) in [(5, 1.0), (10, 1.5), (15, 2.0)] {
            change(&mut model, FRONT, tenths, now);
        }
        change(&mut model, SURROUND, 5, 2.2);
        let told = rows(&model, Language::German);
        assert_eq!(told.len(), 2);
        assert_eq!(told[1], row("Grafik-EQ Front", "1 kHz 0,0 → +1,5 dB"));
    }

    fn plan(model: &DeviceModel, entry: u64, read_done: bool) -> UndoPlan {
        model.plan_undo(Language::German, VolumeScale::Decibels, entry, read_done)
    }

    fn newest(model: &DeviceModel) -> u64 {
        model.newest_to_undo().expect("a change")
    }

    #[test]
    fn an_undo_reads_the_curves_and_sets_the_one_before() {
        for (target, kind) in [
            (EqualizerTarget::All, SetupValueKind::EqualizerCurveOfAll),
            (FRONT, SetupValueKind::EqualizerCurves),
            (
                EqualizerTarget::Channel(KnownChannel::FrontLeft),
                SetupValueKind::EqualizerCurvesOfEach,
            ),
        ] {
            let mut model = model();
            change(&mut model, target, 10, 1.0);
            let entry = newest(&model);
            assert_eq!(
                plan(&model, entry, false),
                UndoPlan::Read(UndoRead::SetupValue(kind))
            );
            let back = UndoPlan::Send(vec![set(target, 0)]);
            assert_eq!(plan(&model, entry, true), back);
            let read = model.start_setup_value_read(kind);
            model.answer_setup_value_read(read, false);
            let unread = plan(&model, entry, true);
            assert!(matches!(unread, UndoPlan::Ask { .. }), "{unread:?}");
        }
    }

    #[test]
    fn a_curve_changed_since_is_asked_about() {
        let mut model = model();
        change(&mut model, FRONT, 10, 1.0);
        report(&mut model, |state| tell(state, curve(FRONT, -20)));
        let planned = plan(&model, newest(&model), true);
        let UndoPlan::Ask { lines, .. } = planned else {
            panic!("{planned:?}");
        };
        assert_eq!(
            lines,
            [
                "Grafik-EQ Front: jetzt 0,0 / 0,0 / 0,0 / 0,0 / -2,0 / 0,0 / 0,0 / 0,0 / 0,0 dB, \
                 nach der Änderung 0,0 / 0,0 / 0,0 / 0,0 / +1,0 / 0,0 / 0,0 / 0,0 / 0,0 dB"
            ]
        );
    }

    #[test]
    fn an_undo_is_refused_where_the_curve_is_not_the_one_changed() {
        type Change = fn(&mut DeviceModel);
        let cases: [(Change, Text); 3] = [
            (
                |model| switch_dirac(model, Some(1)),
                Text::ReasonEqualizerDirac,
            ),
            (
                |model| switch_preset(model, SpeakerPreset::Two),
                Text::HistoryReasonOtherSpeakerSetup,
            ),
            (
                |model| {
                    report(model, |state| {
                        state.main.source = Some(Source::from_token("TV"));
                    });
                },
                Text::HistoryReasonOtherSource,
            ),
        ];
        for (switch, reason) in cases {
            let mut model = model();
            change(&mut model, FRONT, 10, 1.0);
            let entry = newest(&model);
            switch(&mut model);
            assert_eq!(plan(&model, entry, false), UndoPlan::Blocked(reason));
        }
    }

    /// Nothing tells whether the receiver keeps the setting per source or preset either.
    #[test]
    fn the_setting_is_taken_back_only_where_it_was_changed() {
        let mut model = model();
        let each = Action::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "EAC".to_owned(),
        };
        let Outcome::Send(_, request) = submit(&mut model, &each, 1.0) else {
            panic!("sent");
        };
        model.on_result(request, Ok(()));
        report(&mut model, |state| {
            let told = (SetupValueKind::EqualizerSpeakers, single("EAC"));
            state.setup_values.extend([told]);
        });
        let entry = newest(&model);
        assert_eq!(
            rows(&model, Language::German),
            [row("Grafik-EQ: Lautsprecher", "Links/Rechts → Einzeln")]
        );
        switch_preset(&mut model, SpeakerPreset::Two);
        assert_eq!(
            plan(&model, entry, false),
            UndoPlan::Blocked(Text::HistoryReasonOtherSpeakerSetup)
        );
    }

    #[test]
    fn an_undo_waits_for_the_curves_on_their_way() {
        let mut model = model();
        change(&mut model, FRONT, 10, 1.0);
        let entry = newest(&model);
        let (request, _) = sent(submit(&mut model, &set(FRONT, 20), 5.0));
        submit(&mut model, &set(FRONT, 30), 5.1);
        let waits = UndoPlan::Blocked(Text::HistoryUndoWaiting);
        assert_eq!(plan(&model, entry, true), waits);
        model.on_result(request, Ok(()));
        report(&mut model, |state| tell(state, curve(FRONT, 20)));
        assert_eq!(plan(&model, entry, true), waits, "one still waits");
        assert_eq!(model.newest_to_undo(), None);
    }

    /// Until the receiver reports a preset or slot switch, nothing tells where a curve lands.
    #[test]
    fn no_curve_goes_into_an_unknown_preset() {
        let (mut model, _) = opened(state());
        let preset = Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two));
        assert!(matches!(
            submit(&mut model, &preset, 1.0),
            Outcome::Send(..)
        ));
        assert_eq!(submit(&mut model, &set(FRONT, 5), 1.1), Outcome::Dropped);
        let (mut model, _) = opened(state());
        let slot = Action::Dirac(Some(1));
        assert!(matches!(submit(&mut model, &slot, 1.0), Outcome::Send(..)));
        assert_eq!(submit(&mut model, &set(FRONT, 5), 1.1), Outcome::Dropped);
    }
}
