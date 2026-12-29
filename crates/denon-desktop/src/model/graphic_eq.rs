//! The graphic EQ's window: which curve is shown, whether it can be changed now and what the
//! sliders ask for. The curves on their way to the receiver are the device model's.

use denon_core::{
    EQUALIZER_STEP_TENTHS, EQUALIZER_TENTHS, EqualizerBands, EqualizerSpeakers, EqualizerTarget,
    KnownChannel, KnownMultEqMode, MultEqMode, ReceiverState, SetupValueKind, SoundDetail,
    SoundDetailKind, SpeakerCurves, equalizer_decibels, equalizer_targets, is_settable_setup_value,
};

use super::action::{Action, ControlId, Refusal};
use super::device::DeviceModel;
use super::setup_values::is_answered;
use super::sound_details;
use super::speaker_setup::{EQUALIZER_BANDS, SetupWord, crossover_name};
use super::window_reads::WindowRead;
use crate::text::{Language, Text, band_decibels, tr};

const FLAT: EqualizerBands = [0; EQUALIZER_BANDS.len()];
const BAND_SEPARATOR: &str = " / ";
const ARROW: &str = " → ";
const LIST_SEPARATOR: &str = ", ";
const ELLIPSIS: &str = "…";
/// A question names so many differing bands; more would not be read.
const DIFFERENCES_NAMED: usize = 3;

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
    /// The speakers a curve can be set for in this setting.
    pub targets: Vec<EqualizerTarget>,
    pub targets_usable: bool,
    pub target: Option<EqualizerTarget>,
    /// The first speaker's, as the user last asked for them, else as the receiver told them.
    pub tenths: Option<EqualizerBands>,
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
        let shown = target.and_then(|target| shown_curves(model, target));
        let curve = shown.as_ref().and_then(|shown| shown.first().copied());
        let shown = shown.unwrap_or_default();
        let lock = lock(model, target, curve.is_some());
        self.held = self
            .held
            .filter(|held| lock.is_none() && Some(held.target) == target);
        let tenths = curve.map(|curve| with_held(curve, self.held));
        let on = is_on(&model.state);
        let is_reachable =
            model.unavailable_reason().is_none() && refusal_now(&model.state).is_none();
        let waits = |control| model.pending().is_pending(control);
        let is_reading = lock == Some(Text::EqualizerReading);
        let is_off = on == Some(false);
        let differ = shown.iter().any(|other| Some(*other) != curve);
        let is_flat = tenths.is_none_or(|tenths| tenths == FLAT) && !differ;
        let differ_note = match target {
            Some(EqualizerTarget::All) => Text::EqualizerAllDiffer,
            _ => Text::EqualizerPairDiffers,
        };
        GraphicEqView {
            on,
            switch_usable: is_reachable
                && on.is_some()
                && !waits(ControlId::SoundDetail(SoundDetailKind::GraphicEq)),
            speakers,
            speakers_usable: is_reachable
                && speakers.is_some()
                && !is_reading
                && !model.has_curves_on_their_way()
                && !model.undo_under_way(),
            targets,
            targets_usable: is_reachable,
            target,
            tenths,
            usable: lock.is_none(),
            can_read_again: lock == Some(Text::EqualizerNotRead),
            can_reset: lock.is_none() && !is_flat,
            note: lock
                .or_else(|| differ.then_some(differ_note))
                .or_else(|| is_off.then_some(Text::EqualizerIsOff)),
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
        let known = shown_curves(model, target)?.first().copied()?;
        let mut wanted = known;
        *wanted.get_mut(band)? = on_the_scale(tenths);
        // Compared with the curve shown: a drag back to its start leaves the others alone, too.
        if wanted == known {
            return None;
        }
        set_all(model, target, wanted)
    }

    /// Sets every band to 0 for the speakers shown.
    pub fn reset(&mut self, model: &DeviceModel) -> Option<Action> {
        let view = self.view(model);
        let target = view.target.filter(|_| view.can_reset)?;
        set_all(model, target, FLAT)
    }
}

/// The same curve for every told speaker of `target`.
fn set_all(model: &DeviceModel, target: EqualizerTarget, curve: EqualizerBands) -> Option<Action> {
    let known = model.speaker_curves(target)?;
    Some(Action::SetEqualizerCurves(known.with_all(curve)))
}

/// The curves of the speakers of `target` in the receiver's layout, front left first; those of its
/// other speakers when none is there.
fn shown_curves(model: &DeviceModel, target: EqualizerTarget) -> Option<Vec<EqualizerBands>> {
    let told = model.speaker_curves(target)?;
    let speakers = speakers_with_a_curve(&model.state);
    let curves = |is_shown: &dyn Fn(KnownChannel) -> bool| -> Vec<EqualizerBands> {
        let shown = told.curves.iter().filter(|(channel, _)| is_shown(*channel));
        shown.map(|(_, curve)| *curve).collect()
    };
    let present = curves(&|channel| speakers.contains(&channel));
    if present.is_empty() {
        return Some(curves(&|_| true));
    }
    Some(present)
}

/// The names under which the receiver tells the curves of its speakers: for a single surround back
/// speaker those of the pair.
fn speakers_with_a_curve(state: &ReceiverState) -> Vec<KnownChannel> {
    let names = |label: &str| {
        let targets = equalizer_targets(label);
        let named = targets.channel.or(targets.group);
        named.map(EqualizerTarget::channels).unwrap_or_default()
    };
    speaker_labels(state).into_iter().flat_map(names).collect()
}

/// The speakers of the receiver's layout; every one the program knows without it.
fn speaker_labels(state: &ReceiverState) -> Vec<&'static str> {
    match &state.speaker_map {
        Some(map) => map.active_speakers.iter().map(|cell| cell.label).collect(),
        None => KnownChannel::ALL
            .iter()
            .map(|channel| channel.token())
            .collect(),
    }
}

fn with_held(mut tenths: EqualizerBands, held: Option<HeldBand>) -> EqualizerBands {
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

/// What a curve can be set for among the speakers of the receiver's layout, as far as it told a
/// curve of them.
fn offered(state: &ReceiverState, speakers: EqualizerSpeakers) -> Vec<EqualizerTarget> {
    let target_of = |label: &str| match speakers {
        EqualizerSpeakers::All => Some(EqualizerTarget::All),
        EqualizerSpeakers::LeftRight => equalizer_targets(label).group,
        EqualizerSpeakers::Each => equalizer_targets(label).channel,
    };
    let mut targets: Vec<EqualizerTarget> = speaker_labels(state)
        .into_iter()
        .filter_map(target_of)
        .filter(|target| state.speaker_curves(*target).is_some())
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

/// Why the sliders do not move now.
fn lock(model: &DeviceModel, target: Option<EqualizerTarget>, is_told: bool) -> Option<Text> {
    let refusal = model
        .unavailable_reason()
        .or_else(|| refusal_now(&model.state));
    if refusal.is_some() {
        return refusal;
    }
    if model.brings_curves_back() || target.is_some_and(|it| model.may_know_old_curves(it)) {
        return Some(Text::HistoryUndoWaiting);
    }
    let mode_waits = model
        .pending()
        .is_pending(ControlId::SetupValue(SetupValueKind::EqualizerSpeakers));
    let answered = match model.graphic_eq_read() {
        None | Some(WindowRead::Reading) => return Some(Text::EqualizerReading),
        // A change sent now would be dropped until the receiver reports its switch.
        Some(_) if mode_waits || model.curves_may_move() => return Some(Text::EqualizerReading),
        Some(WindowRead::Failed) => return Some(Text::EqualizerNotRead),
        Some(WindowRead::Read(answered)) => answered,
    };
    let is_read = is_answered(answered, SetupValueKind::EqualizerCurvesOfEach);
    (!is_read || !is_told).then_some(Text::EqualizerNotRead)
}

/// Why the receiver would not take a change of the graphic EQ now. With Dirac on it ignored
/// switching the EQ on (X3800H, 2026-10-25 and 2026-11-15). The others are inferred: with the main
/// zone off it ignored sets of other settings (2026-12-23), and with MultEQ on it says itself that
/// the graphic EQ is not available.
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
    sound_details::not_offered_reason(audio, SoundDetailKind::GraphicEq)
}

/// Whether this receiver takes the graphic EQ's speakers and curves.
pub fn is_adjustable(model: &DeviceModel) -> bool {
    is_settable_setup_value(
        SetupValueKind::EqualizerSpeakers,
        EqualizerSpeakers::All.token(),
        model.capabilities.as_ref(),
    )
}

/// Whether the receiver takes a curve now.
pub fn check_set(model: &DeviceModel) -> Result<(), Refusal> {
    if !is_adjustable(model) {
        return Err(Refusal::Unsupported);
    }
    refusal_now(&model.state).map_or(Ok(()), |reason| Err(Refusal::NotNow(reason)))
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

/// Every band from the lowest, or that the speakers have different curves.
pub fn curves_text(language: Language, curves: &SpeakerCurves) -> String {
    let Some(curve) = curves.common() else {
        return tr(language, Text::EqualizerCurvesDiffer).to_owned();
    };
    let bands = curve.map(|tenths| band_text(language, tenths));
    format!("{} dB", bands.join(BAND_SEPARATOR))
}

/// The values of `curves` in the bands that differ in `other`, with their speakers; `None` when no
/// band both tell differs.
pub fn differing_text(
    language: Language,
    curves: &SpeakerCurves,
    other: &SpeakerCurves,
) -> Option<String> {
    let of_speaker = |(channel, curve): &(KnownChannel, EqualizerBands)| {
        let compared = other.curves.iter().find(|(it, _)| it == channel);
        let bands = compared.into_iter().flat_map(|(_, compared)| {
            let differs = |band: &usize| curve[*band] != compared[*band];
            (0..EQUALIZER_BANDS.len()).filter(differs)
        });
        let named = bands.map(|band| {
            let value = band_text(language, curve[band]);
            format!("{} {} {value} dB", channel.token(), EQUALIZER_BANDS[band])
        });
        named.collect::<Vec<_>>()
    };
    let mut differing: Vec<String> = curves.curves.iter().flat_map(of_speaker).collect();
    if differing.is_empty() {
        return None;
    }
    if differing.len() > DIFFERENCES_NAMED {
        differing.truncate(DIFFERENCES_NAMED);
        differing.push(ELLIPSIS.to_owned());
    }
    Some(differing.join(LIST_SEPARATOR))
}

/// What changed between the curves of the same speakers: the band if it was a single one for all.
pub fn change_text(language: Language, before: &SpeakerCurves, after: &SpeakerCurves) -> String {
    let several = tr(language, Text::EqualizerCurveChanged);
    let (Some(before), Some(after)) = (before.common(), after.common()) else {
        return several.to_owned();
    };
    let mut changed = (0..EQUALIZER_BANDS.len()).filter(|band| before[*band] != after[*band]);
    let (Some(band), None) = (changed.next(), changed.next()) else {
        return several.to_owned();
    };
    let [from, to] = [before, after].map(|curve| band_text(language, curve[band]));
    format!("{} {from}{ARROW}{to} dB", EQUALIZER_BANDS[band])
}

#[cfg(test)]
mod tests {
    use denon_core::{
        Availability, Capabilities, Changed, ChannelCell, ChannelPresence, ConnectionState,
        CrossoverGroup, DeviceDetail, EqualizerCurve, Error, Event, KnownChannel, KnownMultEqMode,
        QueryTarget, SetupEntry, SetupQuery, SetupValue, Snapshot, SoundDetail, Source, SpeakerMap,
        SpeakerPreset,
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

    /// Fronts, center, surrounds and a subwoofer; each curve flat, without room correction. The
    /// receiver also told the curve of a surround back speaker that is not there.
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
            details_expected: false,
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

    /// Answers the read that is due.
    fn answer_read(model: &mut DeviceModel) {
        let read = model.take_graphic_eq_read().expect("a read is due");
        let curves = QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach);
        model.answer_graphic_eq_read(read, WindowRead::Read(vec![mode_query(), curves]));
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

    /// The receiver took this curve.
    fn tell(state: &mut ReceiverState, curve: EqualizerCurve) {
        state.take_equalizer_curve(&curve);
    }

    /// The receiver took each speaker's curve.
    fn tell_each(state: &mut ReceiverState, curves: &SpeakerCurves) {
        for (channel, tenths) in &curves.curves {
            let target = EqualizerTarget::Channel(*channel);
            let tenths = *tenths;
            tell(state, EqualizerCurve { target, tenths });
        }
    }

    fn curve(target: EqualizerTarget, tenths: i16) -> EqualizerCurve {
        let mut curve = EqualizerCurve {
            target,
            tenths: [0; EQUALIZER_BANDS.len()],
        };
        curve.tenths[ONE_KILOHERTZ] = tenths;
        curve
    }

    /// One curve for every speaker of `target` that `state` tells.
    fn curves(target: EqualizerTarget, tenths: i16) -> SpeakerCurves {
        let told = state().speaker_curves(target).expect("told");
        told.with_all(curve(target, tenths).tenths)
    }

    /// Flat but for the speakers in `raised`, by their value at 1 kHz.
    fn mixed(target: EqualizerTarget, raised: &[(KnownChannel, i16)]) -> SpeakerCurves {
        let mut mixed = curves(target, 0);
        for (channel, told) in &mut mixed.curves {
            if let Some((_, tenths)) = raised.iter().find(|(raised, _)| raised == channel) {
                told[ONE_KILOHERTZ] = *tenths;
            }
        }
        mixed
    }

    fn set(target: EqualizerTarget, tenths: i16) -> Action {
        Action::SetEqualizerCurves(curves(target, tenths))
    }

    fn submit(model: &mut DeviceModel, action: &Action, now: f64) -> Outcome {
        model.submit(action, Origin::Click, now, CLOCK, false)
    }

    fn sent(outcome: Outcome) -> (RequestId, SpeakerCurves) {
        match outcome {
            Outcome::SetEqualizerCurves { curves, request } => (request, curves),
            other => panic!("expected curves, got {other:?}"),
        }
    }

    /// Sends the curve at once; the receiver echoes it.
    fn change(model: &mut DeviceModel, target: EqualizerTarget, tenths: i16, now: f64) {
        model.tick(now, false);
        let action = set(target, tenths);
        let (request, curves) = sent(submit(model, &action, now));
        report(model, |state| tell_each(state, &curves));
        model.on_result(request, Ok(()));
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
        let each = SetupValueKind::EqualizerCurvesOfEach;
        state.setup_values.remove(&each);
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
                Text::ReasonNotOfferedNow,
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
            WindowRead::Failed,
            WindowRead::Read(Vec::new()),
            WindowRead::Read(vec![mode_query()]),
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
        model.answer_graphic_eq_read(old, WindowRead::Failed);
        assert_eq!(model.graphic_eq_read(), Some(&WindowRead::Reading));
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

    /// After skipped events only the state tells that the receiver switched.
    #[test]
    fn a_switch_whose_event_was_missed_reads_the_curves_again() {
        type Change = fn(&mut ReceiverState);
        let cases: [(&str, Change); 2] = [
            ("preset", |state| {
                let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
                state.device.details.insert(preset.kind(), preset);
            }),
            ("Dirac", |state| state.audio.dirac_active_slot = Some(None)),
        ];
        for (case, change) in cases {
            let mut before = state();
            if case == "Dirac" {
                before.audio.dirac_active_slot = Some(Some(1));
            }
            let (mut model, mut window) = opened(before);
            assert_eq!(model.take_graphic_eq_read(), None, "{case}");
            report(&mut model, |_| {});
            assert_eq!(
                model.take_graphic_eq_read(),
                None,
                "{case}: nothing switched"
            );
            report(&mut model, change);
            let view = window.view(&model);
            assert_eq!(view.note, Some(Text::EqualizerReading), "{case}");
            answer_read(&mut model);
            assert!(window.view(&model).usable, "{case}");
        }
    }

    /// A change would be dropped until the receiver reports the switch.
    #[test]
    fn the_sliders_wait_for_a_switch_on_its_way() {
        let preset = DeviceDetail::SpeakerPreset(SpeakerPreset::Two);
        let switches = [
            Action::Source("TV".to_owned()),
            Action::SetDeviceDetail(preset),
        ];
        for switch in switches {
            let (mut model, mut window) = opened(state());
            let outcome = submit(&mut model, &switch, 1.0);
            assert!(outcome.request().is_some(), "{switch:?}: {outcome:?}");
            let view = window.view(&model);
            assert!(!view.usable, "{switch:?}");
            assert_eq!(view.note, Some(Text::EqualizerReading), "{switch:?}");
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
        model.answer_graphic_eq_read(old, WindowRead::Failed);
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
        let expected = curves(FRONT, 0).with_all(told.tenths);
        assert_eq!(released, Some(Action::SetEqualizerCurves(expected)));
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
        assert_eq!(step(&model, BandInput::Steps(1)), Some(set(FRONT, 5)));
        assert_eq!(step(&model, BandInput::Steps(-2)), Some(set(FRONT, -10)));
        assert_eq!(step(&model, BandInput::Set(0)), None);
        report(&mut model, |state| tell(state, curve(FRONT, 55)));
        assert_eq!(step(&model, BandInput::Steps(3)), Some(set(FRONT, 60)));
        assert_eq!(step(&model, BandInput::Set(0)), Some(set(FRONT, 0)));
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
        assert_eq!(model.next_curve(1.2, false), None);
        // The window's state is not needed for it.
        model.close_graphic_eq();
        model.on_result(request, Ok(()));
        assert_eq!(model.next_curve(1.3, false), None, "its report is to come");
        model.tick(1.3, false);
        report(&mut model, |state| tell(state, curve(FRONT, 5)));
        assert!(model.next_deadline().is_some_and(|at| at <= 1.3));
        let (_, next) = sent(model.next_curve(1.4, false).expect("sent"));
        assert_eq!(next, curves(FRONT, 20));
        assert_eq!(model.next_curve(1.5, false), None);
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
                model.tick(now, false);
                assert_eq!(model.next_curve(now, false), None, "{case}");
            }
            assert_eq!(
                model.speaker_curves(FRONT),
                Some(curves(FRONT, 5)),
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
            assert_eq!(model.next_curve(20.0, false), None);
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
                row("Grafik-EQ C", "1 kHz -1,5 → +0,5 dB"),
                row("Grafik-EQ Alle Lautsprecher", "Kurve geändert"),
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

    const EACH: SetupValueKind = SetupValueKind::EqualizerCurvesOfEach;
    const FRONT_LEFT: EqualizerTarget = EqualizerTarget::Channel(KnownChannel::FrontLeft);

    /// The line for a pair or all may tell one speaker's curve only.
    #[test]
    fn an_undo_reads_each_speakers_curve_and_sets_the_one_before() {
        for target in [EqualizerTarget::All, FRONT, FRONT_LEFT] {
            let mut model = model();
            change(&mut model, target, 10, 1.0);
            let entry = newest(&model);
            let read = UndoPlan::Read(UndoRead::SetupValue(EACH));
            assert_eq!(plan(&model, entry, false), read);
            let back = UndoPlan::Send(vec![set(target, 0)]);
            assert_eq!(plan(&model, entry, true), back);
            let read = model.start_setup_value_read(EACH);
            model.answer_setup_value_read(read, false);
            let unread = plan(&model, entry, true);
            assert!(matches!(unread, UndoPlan::Ask { .. }), "{unread:?}");
        }
    }

    /// Takes back the newest change: the way back is one request.
    fn start_undo(model: &mut DeviceModel, entry: u64, now: f64) -> (RequestId, SpeakerCurves) {
        let UndoPlan::Send(actions) = plan(model, entry, true) else {
            panic!("{:?}", plan(model, entry, true));
        };
        assert_eq!(actions.len(), 1);
        let decided = model.undo_decided(entry);
        let outcome = model.start_undo(entry, actions, decided, now, CLOCK, false);
        sent(outcome.expect("sent"))
    }

    fn with_curves(told: &SpeakerCurves) -> DeviceModel {
        let mut model = model();
        report(&mut model, |state| tell_each(state, told));
        model
    }

    #[test]
    fn an_undo_brings_each_speakers_own_curve_back_and_can_be_undone() {
        use KnownChannel::{Center, FrontLeft, FrontRight};
        let cases = [
            (
                EqualizerTarget::All,
                [(FrontLeft, 10), (Center, -30)],
                "Grafik-EQ Alle Lautsprecher",
            ),
            (FRONT, [(FrontLeft, 10), (FrontRight, 5)], "Grafik-EQ Front"),
        ];
        for (target, raised, label) in cases {
            let before = mixed(target, &raised);
            let mut model = with_curves(&before);
            change(&mut model, target, 20, 1.0);
            let entry = newest(&model);
            let (request, sent) = start_undo(&mut model, entry, 5.0);
            assert_eq!(sent, before);
            report(&mut model, |state| tell_each(state, &sent));
            model.on_result(request, Ok(()));
            assert_eq!(model.speaker_curves(target), Some(before.clone()));
            let undone = format!("Rückgängig: {label}");
            assert_eq!(
                rows(&model, Language::German),
                [row(&undone, "Kurve geändert"), row(label, "Kurve geändert")]
            );

            let undo = model.history().entries().next().expect("listed").id;
            let (request, sent) = start_undo(&mut model, undo, 10.0);
            assert_eq!(sent, curves(target, 20));
            report(&mut model, |state| tell_each(state, &sent));
            model.on_result(request, Ok(()));
            assert_eq!(model.speaker_curves(target), Some(curves(target, 20)));
        }
    }

    /// Front left's curve alone made the change; the others look the same before and after.
    #[test]
    fn all_to_zero_with_one_speaker_raised_can_be_undone() {
        for (mode, target) in [("ALL", EqualizerTarget::All), ("LRS", FRONT)] {
            let before = mixed(target, &[(KnownChannel::FrontLeft, 10)]);
            let mut state = state();
            tell_each(&mut state, &before);
            let mode = (SetupValueKind::EqualizerSpeakers, single(mode));
            state.setup_values.extend([mode]);
            let (mut model, mut window) = opened(state);
            let reset = window.reset(&model).expect("not flat");
            assert_eq!(reset, set(target, 0));
            let (request, flat) = sent(submit(&mut model, &reset, 1.0));
            report(&mut model, |state| tell_each(state, &flat));
            model.on_result(request, Ok(()));
            let entry = newest(&model);
            let (_, sent) = start_undo(&mut model, entry, 5.0);
            assert_eq!(sent, before, "{target:?}");
        }
    }

    /// The core hands the result and the changed curves over on two ways.
    #[test]
    fn a_result_before_its_report_changes_neither_view_nor_undo() {
        let before = mixed(FRONT, &[(KnownChannel::FrontLeft, 10)]);
        let mut model = with_curves(&before);
        let (request, raised) = sent(submit(&mut model, &set(FRONT, 20), 1.0));
        model.on_result(request, Ok(()));
        assert_eq!(model.speaker_curves(FRONT), Some(raised.clone()));
        let entry = model.history().newest_to_undo().expect("listed");
        let waits = UndoPlan::Blocked(Text::HistoryUndoWaiting);
        assert_eq!(plan(&model, entry, true), waits);
        report(&mut model, |state| tell_each(state, &raised));

        let (request, _) = start_undo(&mut model, entry, 5.0);
        model.on_result(request, Ok(()));
        assert_eq!(model.speaker_curves(FRONT), Some(before.clone()));
        let undo = model.history().entries().next().expect("listed").id;
        assert_eq!(plan(&model, undo, true), waits);
        // Dropped as already set, the curve before the undo would be lost.
        let again = submit(&mut model, &set(FRONT, 20), 5.1);
        assert_eq!(again, Outcome::Deferred);
        report(&mut model, |state| tell_each(state, &before));
        let (request, sent) = sent(model.next_curve(5.2, false).expect("sent"));
        assert_eq!(sent, raised);
        report(&mut model, |state| tell_each(state, &raised));
        model.on_result(request, Ok(()));
        assert_eq!(model.speaker_curves(FRONT), Some(raised));
    }

    #[test]
    fn an_undo_cut_short_keeps_its_complete_way_back() {
        type End = fn(&mut DeviceModel, RequestId);
        let ends: [(&str, End); 3] = [
            ("refused", |model, request| {
                let command = String::new();
                model.on_result(request, Err(Error::Unconfirmed { command }));
            }),
            ("unanswered", |model, _| {
                model.tick(1000.0, false);
            }),
            ("disconnected", |model, request| {
                disconnect(model);
                let lost = Error::Connection(String::new());
                model.on_result(request, Err(lost));
                let state = model.state.clone();
                model.resync(online(state));
            }),
        ];
        let target = EqualizerTarget::All;
        let raised = [(KnownChannel::FrontLeft, 10), (KnownChannel::Center, -30)];
        let before = mixed(target, &raised);
        for (case, end) in ends {
            let mut model = with_curves(&before);
            change(&mut model, target, 20, 1.0);
            let entry = newest(&model);
            let (request, _) = start_undo(&mut model, entry, 5.0);
            // Only the set for all arrived.
            report(&mut model, |state| tell(state, curve(target, 0)));
            end(&mut model, request);
            assert_eq!(rows(&model, Language::German).len(), 1, "{case}");
            assert_eq!(newest(&model), entry, "{case}");
            let UndoPlan::Ask { actions, lines } = plan(&model, entry, true) else {
                panic!("{case}: {:?}", plan(&model, entry, true));
            };
            assert_eq!(actions, [Action::SetEqualizerCurves(before.clone())]);
            assert_eq!(lines.len(), 1, "{case}");
            let decided = model.undo_decided(entry);
            let outcome = model.start_undo(entry, actions, decided, 2000.0, CLOCK, false);
            assert_eq!(sent(outcome.expect("sent")).1, before, "{case}");
        }
    }

    /// The core sends them one after another, each with a deadline of its own.
    #[test]
    fn an_undo_of_several_sets_may_take_longer() {
        let target = EqualizerTarget::All;
        let raised = [(KnownChannel::FrontLeft, 10), (KnownChannel::Center, -30)];
        let mut model = with_curves(&mixed(target, &raised));
        change(&mut model, target, 20, 1.0);
        let entry = newest(&model);
        start_undo(&mut model, entry, 5.0);
        const SETS: f64 = 3.0;
        model.tick(5.0 + SETS * PENDING_TIMEOUT_SECONDS - 0.1, false);
        assert_eq!(model.notice(), None);
        model.tick(5.0 + SETS * PENDING_TIMEOUT_SECONDS, false);
        assert_eq!(model.notice(), Some(&Notice::Unconfirmed));
    }

    #[test]
    fn an_older_change_of_the_same_speakers_is_asked_about() {
        let mut model = model();
        change(&mut model, FRONT, 10, 1.0);
        let older = newest(&model);
        change(&mut model, EqualizerTarget::All, -20, 5.0);
        let planned = plan(&model, older, true);
        let UndoPlan::Ask { lines, actions } = planned else {
            panic!("{planned:?}");
        };
        assert_eq!(actions, [set(FRONT, 0)]);
        assert!(lines[0].starts_with("Grafik-EQ Front: jetzt"), "{lines:?}");
        // One of the pair alone is enough, and the words say that they differ.
        report(&mut model, |state| {
            tell(state, curve(FRONT, 10));
            tell(state, curve(FRONT_LEFT, 0));
        });
        let planned = plan(&model, older, true);
        let UndoPlan::Ask { lines, .. } = planned else {
            panic!("{planned:?}");
        };
        let differ = "Grafik-EQ Front: jetzt verschiedene Kurven, nach der Änderung";
        assert!(lines[0].starts_with(differ), "{lines:?}");
    }

    /// Both sides read "different curves", and nobody could tell what would be overwritten.
    #[test]
    fn a_question_about_mixed_curves_names_what_differs() {
        use KnownChannel::{FrontLeft, FrontRight};
        let before = mixed(FRONT, &[(FrontLeft, 10), (FrontRight, 5)]);
        let mut model = with_curves(&before);
        change(&mut model, FRONT, 20, 1.0);
        let entry = newest(&model);
        let (request, back) = start_undo(&mut model, entry, 5.0);
        report(&mut model, |state| tell_each(state, &back));
        model.on_result(request, Ok(()));
        let restored = model.history().entries().next().expect("listed").id;
        report(&mut model, |state| tell(state, curve(FRONT_LEFT, 15)));
        for (language, expected) in [
            (
                Language::German,
                "Grafik-EQ Front: jetzt FL 1 kHz +1,5 dB, nach der Änderung FL 1 kHz +1,0 dB",
            ),
            (
                Language::English,
                "Graphic EQ Front: now FL 1 kHz +1.5 dB, after the change FL 1 kHz +1.0 dB",
            ),
        ] {
            let planned = model.plan_undo(language, VolumeScale::Decibels, restored, true);
            let UndoPlan::Ask { lines, .. } = planned else {
                panic!("{planned:?}");
            };
            assert_eq!(lines, [expected]);
        }
    }

    /// Without one speaker the lists differ, but no band that both tell does.
    #[test]
    fn a_question_without_a_differing_band_keeps_its_words() {
        let raised = [(KnownChannel::FrontLeft, 10), (KnownChannel::FrontRight, 5)];
        let all = mixed(EqualizerTarget::All, &raised);
        let mut fewer = all.clone();
        fewer.curves.pop();
        assert_eq!(differing_text(Language::German, &fewer, &all), None);
        assert_eq!(differing_text(Language::German, &all, &fewer), None);
    }

    /// Two lines of each read arrive without their beginning, not always the same ones.
    #[test]
    fn a_speaker_first_told_later_does_not_count_as_a_change() {
        let mut model = model();
        change(&mut model, EqualizerTarget::All, 10, 1.0);
        let entry = newest(&model);
        let each = |names: &[&str]| (EACH, list(names));
        report(&mut model, |state| {
            state
                .setup_values
                .extend([each(&["FL", "FR", "CEN", "SL", "SR", "SBL", "FHL"])]);
            tell_each(state, &curves(EqualizerTarget::All, 10));
        });
        let back = UndoPlan::Send(vec![set(EqualizerTarget::All, 0)]);
        assert_eq!(plan(&model, entry, true), back);
        // Without its curve now nothing tells whether it changed.
        report(&mut model, |state| {
            state.setup_values.extend([each(&["FL", "FR", "CEN"])]);
            tell(state, curve(EqualizerTarget::All, 10));
        });
        let planned = plan(&model, entry, true);
        assert!(matches!(planned, UndoPlan::Ask { .. }), "{planned:?}");
    }

    #[test]
    fn different_curves_are_noted_and_a_change_is_for_all() {
        use KnownChannel::{FrontLeft, FrontRight};
        let shown = |mode: &str, told: &SpeakerCurves| {
            let mut state = state();
            tell_each(&mut state, told);
            let mode = (SetupValueKind::EqualizerSpeakers, single(mode));
            state.setup_values.extend([mode]);
            let (model, mut window) = opened(state);
            let view = window.view(&model);
            (model, window, view)
        };
        let all = EqualizerTarget::All;
        for (mode, target, note) in [
            ("ALL", all, Text::EqualizerAllDiffer),
            ("LRS", FRONT, Text::EqualizerPairDiffers),
        ] {
            let left_raised = mixed(target, &[(FrontLeft, 10)]);
            let (model, mut window, view) = shown(mode, &left_raised);
            assert_eq!(view.note, Some(note));
            assert_eq!(view.tenths, Some(curve(target, 10).tenths), "front left's");
            let step = window.input(&model, ONE_KILOHERTZ, BandInput::Steps(1));
            assert_eq!(step, Some(set(target, 15)));
            // Back at its start, a drag must not bring the others to the curve shown.
            window.input(&model, ONE_KILOHERTZ, BandInput::Grabbed(20));
            window.input(&model, ONE_KILOHERTZ, BandInput::Held(10));
            let released = window.input(&model, ONE_KILOHERTZ, BandInput::Released);
            assert_eq!(released, None);

            let right_raised = mixed(target, &[(FrontRight, 10)]);
            let (model, mut window, view) = shown(mode, &right_raised);
            assert_eq!(view.tenths, Some([0; EQUALIZER_BANDS.len()]));
            assert_eq!(view.note, Some(note));
            assert!(view.can_reset, "flat for the one shown only");
            assert_eq!(window.reset(&model), Some(set(target, 0)));
        }
        let single_speaker = mixed(FRONT_LEFT, &[(FrontLeft, 10)]);
        assert_eq!(shown("EAC", &single_speaker).2.note, None);
    }

    #[test]
    fn a_lock_is_told_before_different_curves_and_those_before_the_eq_off() {
        let raised = mixed(FRONT, &[(KnownChannel::FrontLeft, 10)]);
        let mut state = state();
        tell_each(&mut state, &raised);
        let off = SoundDetail::GraphicEq(false);
        state.audio.sound_details.insert(off.kind(), off);
        let (mut model, mut window) = opened(state);
        let differ = Some(Text::EqualizerPairDiffers);
        assert_eq!(window.view(&model).note, differ);
        switch_dirac(&mut model, Some(1));
        let note = window.view(&model).note;
        assert_eq!(note, Some(Text::ReasonEqualizerDirac));
    }

    /// The receiver lists speakers it does not have, too.
    #[test]
    fn a_speaker_not_in_the_layout_is_set_but_not_shown() {
        let mut state = state();
        tell(
            &mut state,
            curve(EqualizerTarget::Channel(KnownChannel::SurroundBackLeft), 10),
        );
        let all = (SetupValueKind::EqualizerSpeakers, single("ALL"));
        state.setup_values.extend([all]);
        let (model, mut window) = opened(state);
        let view = window.view(&model);
        assert_eq!(view.note, None);
        assert!(!view.can_reset);
        let step = window.input(&model, ONE_KILOHERTZ, BandInput::Steps(1));
        assert_eq!(step, Some(set(EqualizerTarget::All, 5)));
    }

    /// Its curve has the names of a pair's.
    #[test]
    fn a_single_surround_back_speaker_shows_its_pairs_curves() {
        let back = EqualizerTarget::Group(CrossoverGroup::SurroundBack);
        let mut state = state();
        state.speaker_map = Some(speaker_map(&["SB"]));
        state
            .setup_values
            .extend([(EACH, list(&["FL", "SBL", "SBR"]))]);
        let left_back = EqualizerTarget::Channel(KnownChannel::SurroundBackLeft);
        tell(&mut state, curve(left_back, 10));
        let (mut model, mut window) = opened(state);
        let view = window.view(&model);
        assert_eq!(view.targets, [back]);
        assert_eq!(view.tenths, Some(curve(back, 10).tenths));
        assert_eq!(view.note, Some(Text::EqualizerPairDiffers));
        assert!(view.can_reset);
        let Some(Action::SetEqualizerCurves(reset)) = window.reset(&model) else {
            panic!("a reset");
        };
        let channels: Vec<KnownChannel> = reset.curves.iter().map(|(one, _)| *one).collect();
        assert_eq!(
            channels,
            [
                KnownChannel::SurroundBackLeft,
                KnownChannel::SurroundBackRight
            ]
        );
        report(&mut model, |state| tell(state, curve(left_back, 0)));
        assert!(!window.view(&model).can_reset);
    }

    /// Beside other speakers its curve was taken for one of speakers that are not there.
    #[test]
    fn a_single_surround_back_speaker_counts_among_all_speakers() {
        let back = |channel| EqualizerTarget::Channel(channel);
        let mut state = state();
        state.speaker_map = Some(speaker_map(&["FL", "FR", "SB"]));
        let each = (EACH, list(&["FL", "FR", "SBL", "SBR", "SHL"]));
        let all = (SetupValueKind::EqualizerSpeakers, single("ALL"));
        state.setup_values.extend([each, all]);
        for channel in [
            KnownChannel::SurroundBackLeft,
            KnownChannel::SurroundBackRight,
        ] {
            let mut state = state.clone();
            tell(&mut state, curve(back(channel), 10));
            let (model, mut window) = opened(state);
            let view = window.view(&model);
            assert_eq!(view.note, Some(Text::EqualizerAllDiffer), "{channel:?}");
            assert!(view.can_reset);
        }
        tell(
            &mut state,
            curve(back(KnownChannel::SurroundHeightLeft), 10),
        );
        let (model, mut window) = opened(state);
        assert_eq!(window.view(&model).note, None, "not in the layout");
    }

    /// Sent for other speakers then, a curve on its way could overtake or undo a newer one.
    #[test]
    fn the_way_to_set_curves_stays_while_one_is_on_its_way() {
        let each = Action::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "EAC".to_owned(),
        };
        let mut model = model();
        let Outcome::Send(_, request) = submit(&mut model, &each, 1.0) else {
            panic!("sent");
        };
        model.on_result(request, Ok(()));
        report(&mut model, |state| {
            let told = (SetupValueKind::EqualizerSpeakers, single("EAC"));
            state.setup_values.extend([told]);
        });
        let entry = newest(&model);
        model.open_graphic_eq();
        answer_read(&mut model);
        let mut window = GraphicEqWindow::default();
        assert!(window.view(&model).speakers_usable);
        let (request, _) = sent(submit(&mut model, &set(FRONT, 5), 5.0));
        assert!(
            !window.view(&model).speakers_usable,
            "a choice would be lost"
        );
        let pairs = Action::SetSetupValue {
            kind: SetupValueKind::EqualizerSpeakers,
            value: "LRS".to_owned(),
        };
        assert_eq!(submit(&mut model, &pairs, 5.1), Outcome::Dropped);
        let waits = UndoPlan::Blocked(Text::HistoryUndoWaiting);
        assert_eq!(plan(&model, entry, true), waits);
        report(&mut model, |state| tell(state, curve(FRONT, 5)));
        model.on_result(request, Ok(()));
        assert!(window.view(&model).speakers_usable);
        assert!(matches!(submit(&mut model, &pairs, 5.2), Outcome::Send(..)));
    }

    /// The new source may bring curves of its own.
    #[test]
    fn no_curve_goes_out_behind_a_source_on_its_way() {
        let (mut model, _) = opened(state());
        let source = Action::Source("TV".to_owned());
        let outcome = submit(&mut model, &source, 1.0);
        assert!(matches!(outcome, Outcome::Send(..)), "{outcome:?}");
        assert_eq!(submit(&mut model, &set(FRONT, 5), 1.1), Outcome::Dropped);
    }

    #[test]
    fn another_receiver_keeps_its_own_curves() {
        let mut one = model();
        let mut other = with_curves(&mixed(FRONT, &[(KnownChannel::FrontLeft, 10)]));
        change(&mut one, FRONT, 20, 1.0);
        change(&mut other, EqualizerTarget::All, -20, 1.0);
        let entry = newest(&other);
        let (_, sent) = start_undo(&mut other, entry, 5.0);
        let raised = [(KnownChannel::FrontLeft, 10)];
        assert_eq!(sent, mixed(EqualizerTarget::All, &raised));
        assert_eq!(one.speaker_curves(FRONT), Some(curves(FRONT, 20)));
        assert!(matches!(
            submit(&mut one, &set(SURROUND, 5), 5.1),
            Outcome::SetEqualizerCurves { .. }
        ));
        let back = UndoPlan::Send(vec![set(FRONT, 0)]);
        let front = one.history().newest_to_undo().expect("listed");
        assert_eq!(
            plan(&other, entry, true),
            UndoPlan::Blocked(Text::HistoryReasonUndone)
        );
        report(&mut one, |state| tell(state, curve(SURROUND, 5)));
        let answered = PENDING_TIMEOUT_SECONDS + 5.1;
        one.tick(answered, false);
        assert_eq!(plan(&one, front, true), back);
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
            let request = submit(&mut model, &action, 1.0).request().expect("sent");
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

    /// The undo sets one speaker after another, so a change in between would be overwritten or
    /// spread the curve that is just taken back.
    #[test]
    fn no_curve_goes_out_while_an_undo_brings_curves_back() {
        let raised = [(KnownChannel::FrontLeft, 10), (KnownChannel::Center, -30)];
        let mut model = with_curves(&mixed(EqualizerTarget::All, &raised));
        change(&mut model, EqualizerTarget::All, 20, 1.0);
        report(&mut model, |state| {
            let each = (SetupValueKind::EqualizerSpeakers, single("EAC"));
            state.setup_values.extend([each]);
        });
        model.open_graphic_eq();
        answer_read(&mut model);
        let mut window = GraphicEqWindow::default();
        assert!(window.view(&model).usable);
        let entry = newest(&model);
        let (request, back) = start_undo(&mut model, entry, 5.0);
        let view = window.view(&model);
        assert!(!view.usable);
        assert_eq!(view.note, Some(Text::HistoryUndoWaiting));
        let front_left = EqualizerTarget::Channel(KnownChannel::FrontLeft);
        let outcome = submit(&mut model, &set(front_left, 60), 5.1);
        assert_eq!(outcome, Outcome::Dropped);
        model.on_result(request, Ok(()));
        // The answer can arrive before the curves: what is known of this speaker is still old.
        assert!(!window.view(&model).usable);
        let outcome = submit(&mut model, &set(front_left, 60), 5.2);
        assert_eq!(outcome, Outcome::Dropped);
        report(&mut model, |state| tell_each(state, &back));
        assert!(window.view(&model).usable);
    }

    /// The undo was planned before the change, whose report has not arrived yet.
    #[test]
    fn an_undo_does_not_start_behind_a_curve_on_its_way() {
        let mut model = model();
        change(&mut model, FRONT, 10, 1.0);
        let entry = newest(&model);
        let UndoPlan::Send(actions) = plan(&model, entry, true) else {
            panic!("{:?}", plan(&model, entry, true));
        };
        let decided = model.undo_decided(entry);
        let (request, _) = sent(submit(&mut model, &set(FRONT, 20), 5.0));
        model.on_result(request, Ok(()));
        let started = model.start_undo(entry, actions, decided, 5.1, CLOCK, false);
        assert_eq!(started, None);
        assert_eq!(model.take_paused_undos(), [entry]);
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
