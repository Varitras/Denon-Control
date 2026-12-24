//! The graphic EQ's window: which curve is shown, whether it can be changed now and what the
//! sliders ask for. The curves on their way to the receiver are the device model's.

use denon_core::{
    Availability, EQUALIZER_BAND_HERTZ, EQUALIZER_STEP_TENTHS, EQUALIZER_TENTHS, EqualizerCurve,
    EqualizerSpeakers, EqualizerTarget, KnownChannel, KnownMultEqMode, MultEqMode, QueryTarget,
    ReceiverState, SetupValueKind, SoundDetail, SoundDetailKind, equalizer_decibels,
    equalizer_targets, is_settable_setup_value,
};

use super::action::{Action, ControlId};
use super::device::DeviceModel;
use super::setup_values::is_answered;
use super::speaker_setup::{EQUALIZER_BANDS, SetupWord, crossover_name};
use crate::text::{Language, Text, band_decibels, tr};

const BAND_COUNT: usize = EQUALIZER_BAND_HERTZ.len();
const FLAT: [i16; BAND_COUNT] = [0; BAND_COUNT];
const BAND_SEPARATOR: &str = " / ";
const ARROW: &str = " → ";

/// The read of the receiver's setting and its curves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GraphicEqRead {
    Reading,
    /// The queries the receiver answered.
    Read(Vec<QueryTarget>),
    Failed,
}

/// The reads for the open window. Whether the receiver keeps the curves per source, speaker preset
/// or Dirac slot was not measured, so each switch of them makes the curves read before doubtful.
#[derive(Debug, Clone, Default)]
pub struct CurveReads {
    /// `None` while the window is closed.
    state: Option<GraphicEqRead>,
    is_due: bool,
    number: u64,
}

impl CurveReads {
    pub fn state(&self) -> Option<&GraphicEqRead> {
        self.state.as_ref()
    }

    pub fn is_due(&self) -> bool {
        self.is_due
    }

    pub fn open(&mut self) {
        self.state = Some(GraphicEqRead::Reading);
        self.is_due = true;
        self.number += 1;
    }

    pub fn close(&mut self) {
        self.state = None;
        self.is_due = false;
        self.number += 1;
    }

    /// An open window reads again; an answer still on its way tells the curves from before.
    pub fn repeat(&mut self) {
        if self.state.is_some() {
            self.open();
        }
    }

    /// The number of the read that starts now.
    pub fn start(&mut self) -> u64 {
        self.is_due = false;
        self.number
    }

    /// The answer of an older read is dropped.
    pub fn answer(&mut self, number: u64, answer: GraphicEqRead) {
        if number == self.number && self.state.is_some() {
            self.state = Some(answer);
        }
    }
}

/// What the pointer or the keyboard does to one slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandInput {
    /// A drag begins, at this value.
    Grabbed(i16),
    /// Dragged on to this value and not let go yet.
    Held(i16),
    Released,
    /// By so many steps, up when positive.
    Steps(i16),
    Set(i16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeldBand {
    target: EqualizerTarget,
    band: usize,
    tenths: i16,
}

/// What the window remembers while it is open.
#[derive(Debug, Clone, Default)]
pub struct GraphicEqWindow {
    chosen: Option<EqualizerTarget>,
    held: Option<HeldBand>,
}

/// What the window shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicEqView {
    pub on: Option<bool>,
    pub switch_usable: bool,
    pub speakers: Option<EqualizerSpeakers>,
    pub speakers_usable: bool,
    /// The speakers with a curve of their own in this setting.
    pub targets: Vec<EqualizerTarget>,
    pub targets_usable: bool,
    pub target: Option<EqualizerTarget>,
    /// As the user last asked for them, else as the receiver told them.
    pub tenths: Option<[i16; BAND_COUNT]>,
    /// Whether the sliders move.
    pub usable: bool,
    pub can_reset: bool,
    /// Whether another read may bring the curve the last one did not.
    pub can_read_again: bool,
    /// Why the sliders do not move, or what the user should know about them.
    pub note: Option<Text>,
}

impl GraphicEqWindow {
    pub fn view(&mut self, model: &DeviceModel) -> GraphicEqView {
        let speakers = model.state.equalizer_speakers();
        let targets = speakers.map_or_else(Vec::new, |speakers| offered(&model.state, speakers));
        let chosen = self.chosen.filter(|chosen| targets.contains(chosen));
        let target = chosen.or_else(|| targets.first().copied());
        let curve = target.and_then(|target| model.equalizer_curve(target));
        let lock = lock(model, curve.is_some());
        self.held = self
            .held
            .filter(|held| lock.is_none() && Some(held.target) == target);
        let tenths = curve.map(|curve| with_held(curve.tenths, self.held));
        let on = is_on(&model.state);
        let is_reachable =
            model.unavailable_reason().is_none() && refusal_now(&model.state).is_none();
        let waits = |control| model.pending().is_pending(control);
        let is_reading = lock == Some(Text::EqualizerReading);
        let is_off = on == Some(false);
        GraphicEqView {
            on,
            switch_usable: is_reachable
                && on.is_some()
                && !waits(ControlId::SoundDetail(SoundDetailKind::GraphicEq)),
            speakers,
            speakers_usable: is_reachable && speakers.is_some() && !is_reading,
            targets,
            targets_usable: is_reachable,
            target,
            tenths,
            usable: lock.is_none(),
            can_read_again: lock == Some(Text::EqualizerNotRead),
            can_reset: lock.is_none() && tenths.is_some_and(|tenths| tenths != FLAT),
            note: lock.or_else(|| is_off.then_some(Text::EqualizerIsOff)),
        }
    }

    pub fn choose(&mut self, target: EqualizerTarget) {
        self.chosen = Some(target);
    }

    /// What `input` on the slider of `band` asks the receiver for, if anything.
    pub fn input(&mut self, model: &DeviceModel, band: usize, input: BandInput) -> Option<Action> {
        let view = self.view(model);
        let target = view.target.filter(|_| view.usable)?;
        let current = *view.tenths?.get(band)?;
        let tenths = match input {
            BandInput::Grabbed(tenths) => {
                self.held = Some(HeldBand {
                    target,
                    band,
                    tenths: on_the_scale(tenths),
                });
                return None;
            }
            // A drag a lock ended goes on under the pointer, now over another curve.
            BandInput::Held(tenths) => {
                self.held.as_mut()?.tenths = on_the_scale(tenths);
                return None;
            }
            BandInput::Released => self.held.take()?.tenths,
            BandInput::Steps(steps) => current.saturating_add(steps * EQUALIZER_STEP_TENTHS),
            BandInput::Set(tenths) => tenths,
        };
        let known = model.equalizer_curve(target)?;
        let mut wanted = known;
        *wanted.tenths.get_mut(band)? = on_the_scale(tenths);
        (wanted != known).then_some(Action::SetEqualizerCurve(wanted))
    }

    /// Sets every band of the shown curve to 0.
    pub fn reset(&mut self, model: &DeviceModel) -> Option<Action> {
        let view = self.view(model);
        let target = view.target.filter(|_| view.can_reset)?;
        Some(Action::SetEqualizerCurve(EqualizerCurve {
            target,
            tenths: FLAT,
        }))
    }
}

fn with_held(mut tenths: [i16; BAND_COUNT], held: Option<HeldBand>) -> [i16; BAND_COUNT] {
    if let Some(held) = held {
        tenths[held.band] = held.tenths;
    }
    tenths
}

fn on_the_scale(tenths: i16) -> i16 {
    tenths.clamp(*EQUALIZER_TENTHS.start(), *EQUALIZER_TENTHS.end())
}

fn is_on(state: &ReceiverState) -> Option<bool> {
    match state.audio.sound_details.get(&SoundDetailKind::GraphicEq) {
        Some(SoundDetail::GraphicEq(on)) => Some(*on),
        _ => None,
    }
}

/// The speakers of the receiver's layout that have a curve it told; without the layout every curve
/// told.
fn offered(state: &ReceiverState, speakers: EqualizerSpeakers) -> Vec<EqualizerTarget> {
    let labels: Vec<&str> = match &state.speaker_map {
        Some(map) => map.active_speakers.iter().map(|cell| cell.label).collect(),
        None => KnownChannel::ALL
            .iter()
            .map(|channel| channel.token())
            .collect(),
    };
    let target_of = |label: &str| match speakers {
        EqualizerSpeakers::All => Some(EqualizerTarget::All),
        EqualizerSpeakers::LeftRight => equalizer_targets(label).group,
        EqualizerSpeakers::Each => equalizer_targets(label).channel,
    };
    let mut targets: Vec<EqualizerTarget> = labels
        .into_iter()
        .filter_map(target_of)
        .filter(|target| state.equalizer_curve(*target).is_some())
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

/// Why the sliders do not move now.
fn lock(model: &DeviceModel, is_told: bool) -> Option<Text> {
    let refusal = model
        .unavailable_reason()
        .or_else(|| refusal_now(&model.state));
    if refusal.is_some() {
        return refusal;
    }
    let mode_waits = model
        .pending()
        .is_pending(ControlId::SetupValue(SetupValueKind::EqualizerSpeakers));
    let answered = match model.graphic_eq_read() {
        None | Some(GraphicEqRead::Reading) => return Some(Text::EqualizerReading),
        Some(_) if mode_waits => return Some(Text::EqualizerReading),
        Some(GraphicEqRead::Failed) => return Some(Text::EqualizerNotRead),
        Some(GraphicEqRead::Read(answered)) => answered,
    };
    let speakers = model.state.equalizer_speakers();
    let is_read = speakers.is_some_and(|speakers| is_answered(answered, speakers.curves()));
    (!is_read || !is_told).then_some(Text::EqualizerNotRead)
}

/// Why the receiver would not take a change of the graphic EQ now. It ignores one without an echo
/// while the main zone is off, and ignored switching the EQ on with Dirac or MultEQ on (X3800H,
/// 2026-12-24).
pub fn refusal_now(state: &ReceiverState) -> Option<Text> {
    if state.main.power == Some(false) {
        return Some(Text::ReasonMainZoneOff);
    }
    let audio = &state.audio;
    if matches!(audio.dirac_active_slot, Some(Some(_))) {
        return Some(Text::ReasonEqualizerDirac);
    }
    let mult_eq_off = MultEqMode::Known(KnownMultEqMode::Off);
    if audio
        .mult_eq
        .as_ref()
        .is_some_and(|mode| *mode != mult_eq_off)
    {
        return Some(Text::ReasonEqualizerMultEq);
    }
    let offer = audio
        .sound_detail_availability
        .get(&SoundDetailKind::GraphicEq);
    let is_offered = offer.is_none_or(|offer| *offer == Availability::Available);
    (!is_offered).then_some(Text::ReasonEqualizerNotOffered)
}

/// Whether this receiver takes the graphic EQ's speakers and curves.
pub fn is_adjustable(model: &DeviceModel) -> bool {
    is_settable_setup_value(
        SetupValueKind::EqualizerSpeakers,
        EqualizerSpeakers::All.token(),
        model.capabilities.as_ref(),
    )
}

/// The speakers a curve is for, as the rest of the app names them.
pub fn target_name(target: EqualizerTarget) -> SetupWord {
    match target {
        EqualizerTarget::All => SetupWord::Known(Text::AllSpeakers),
        EqualizerTarget::Group(group) => crossover_name(group),
        EqualizerTarget::Channel(channel) => SetupWord::Raw(channel.token().to_owned()),
    }
}

/// The value of one band, without its unit.
pub fn band_text(language: Language, tenths: i16) -> String {
    band_decibels(language, equalizer_decibels(tenths))
}

/// Every band of a curve, from the lowest.
pub fn curve_text(language: Language, curve: &EqualizerCurve) -> String {
    let bands = curve.tenths.map(|tenths| band_text(language, tenths));
    format!("{} dB", bands.join(BAND_SEPARATOR))
}

/// What changed between two curves: the band if it was a single one.
pub fn change_text(language: Language, before: &EqualizerCurve, after: &EqualizerCurve) -> String {
    let mut changed = (0..BAND_COUNT).filter(|band| before.tenths[*band] != after.tenths[*band]);
    let (Some(band), None) = (changed.next(), changed.next()) else {
        return tr(language, Text::EqualizerCurveChanged).to_owned();
    };
    let [from, to] = [before, after].map(|curve| band_text(language, curve.tenths[band]));
    format!("{} {from}{ARROW}{to} dB", EQUALIZER_BANDS[band])
}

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
    fn what_the_receiver_ignores_is_greyed_with_the_reason() {
        type Change = fn(&mut ReceiverState);
        let cases: [(Change, Text); 4] = [
            (
                |state| state.main.power = Some(false),
                Text::ReasonMainZoneOff,
            ),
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
            let switch = Action::SetSoundDetail(SoundDetail::GraphicEq(false));
            for action in [set(FRONT, 10), mode, switch] {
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
            assert!(!view.usable && view.can_read_again, "{unread:?}");
        }
        model.open_graphic_eq();
        assert!(!window.view(&model).can_read_again, "on its way");
        answer_read(&mut model);
        let view = window.view(&model);
        assert!(view.usable && !view.can_read_again);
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
        for input in [
            BandInput::Grabbed(5),
            BandInput::Held(20),
            BandInput::Held(15),
        ] {
            let held = window.input(&model, ONE_KILOHERTZ, input);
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
        window.input(&model, ONE_KILOHERTZ, BandInput::Grabbed(20));
        window.input(&model, ONE_KILOHERTZ, BandInput::Held(0));
        let released = window.input(&model, ONE_KILOHERTZ, BandInput::Released);
        assert_eq!(released, None);
    }

    #[test]
    fn a_lock_lets_go_of_the_slider() {
        let (mut model, mut window) = opened(state());
        window.input(&model, ONE_KILOHERTZ, BandInput::Grabbed(20));
        switch_preset(&mut model, SpeakerPreset::Two);
        window.view(&model);
        answer_read(&mut model);
        // The pointer is still down and moves on.
        window.input(&model, ONE_KILOHERTZ, BandInput::Held(25));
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
        let cases: [(&str, Change); 5] = [
            ("disconnect", |model| {
                disconnect(model);
                let state = model.state.clone();
                model.resync(online(state));
            }),
            ("main zone off and on", |model| {
                for power in [false, true] {
                    report(model, |state| state.main.power = Some(power));
                }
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
        type End = fn(&mut DeviceModel, RequestId);
        let ends: [End; 2] = [
            |model, request| {
                let command = String::new();
                model.on_result(request, Err(Error::Unconfirmed { command }));
            },
            |model, _| {
                model.tick(1.0 + PENDING_TIMEOUT_SECONDS, false);
            },
        ];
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

    #[test]
    fn no_undo_goes_out_while_the_main_zone_is_off() {
        let mode = Action::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "EAC".to_owned(),
        };
        let switch = Action::SetSoundDetail(SoundDetail::GraphicEq(false));
        for action in [set(FRONT, 10), mode, switch] {
            let mut model = model();
            let Outcome::Send(_, request) = submit(&mut model, &action, 1.0) else {
                panic!("not sent: {action:?}");
            };
            model.on_result(request, Ok(()));
            let entry = newest(&model);
            report(&mut model, |state| state.main.power = Some(false));
            let refused = UndoPlan::Blocked(Text::ReasonMainZoneOff);
            assert_eq!(plan(&model, entry, false), refused, "{action:?}");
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
