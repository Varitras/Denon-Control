//! The curves of the graphic EQ: when they are read, and how one band is set without bringing an old
//! one back. The receiver takes a curve only as a whole, and may keep others for another source,
//! speaker preset or Dirac filter (not measured).

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use denon_core::{
    ConnectionState, EQUALIZER_BAND_HERTZ, EQUALIZER_STEP_TENTHS, EQUALIZER_TENTHS, EqualizerBands,
    EqualizerPlace, EqualizerSpeakers, EqualizerTarget, QueryTarget, ReceiverHandle, SetupQuery,
    Snapshot, SoundDetailKind, SpeakerCurves, graphic_eq_refusal, offered_equalizer_targets,
    shown_equalizer_curves, takes_equalizer_curves,
};
use tokio::sync::Notify;

use crate::outcome::{CommandOutcome, RefusalReason};
use crate::session::locked;
use crate::settings::{general_block, is_offered, refusal_block};
use crate::types::BlockReason;

const FLAT: EqualizerBands = [0; EQUALIZER_BAND_HERTZ.len()];

/// Shared by all connections: a change made for the curves of one must not fit those of the next.
static LAST_READING: AtomicU64 = AtomicU64::new(0);

/// The speakers one curve is set for.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EqualizerSpeakerChoice {
    All,
    /// A left and right pair, or a speaker without a partner, by the receiver's letters: `FRO` front,
    /// `CEN` center, `SUA` surround, `SBK` surround back, `FRH` front height, `TFR` top front, `TPM` top
    /// middle, `TPR` top rear, `RHE` rear height, `SHE` surround height, `FRD`, `SUD` and `BKD` Dolby
    /// speakers at the front, side and back, `TPS` top surround, `CHE` center height.
    Pair {
        group: String,
    },
    /// By the letters of `GridCellView::label`.
    Single {
        channel: String,
    },
}

impl From<EqualizerTarget> for EqualizerSpeakerChoice {
    fn from(target: EqualizerTarget) -> Self {
        match target {
            EqualizerTarget::All => Self::All,
            EqualizerTarget::Group(group) => Self::Pair {
                group: group.token().to_owned(),
            },
            EqualizerTarget::Channel(channel) => Self::Single {
                channel: channel.token().to_owned(),
            },
        }
    }
}

/// How the curves shown came about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CurvesState {
    /// No page shows them, or there is no connection.
    NotRead,
    /// Being read; those shown are from before, if any.
    Reading,
    /// Those of now: only then a band can be set.
    Read,
    /// The receiver did not answer; `Session::read_equalizer_again` asks once more.
    Failed,
}

/// The graphic EQ's curves. Its switch is `SettingId::GraphicEq`; switched off, the curves can be set
/// all the same.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EqualizerView {
    pub state: CurvesState,
    /// Names the read the curves come from. To be handed back with every change: once the receiver
    /// may have other curves, it is another number, and a change made for the old ones is refused.
    /// The app then drops a finger's move that is under way.
    pub reading: u64,
    /// The middle of each band.
    pub band_hertz: Vec<u16>,
    /// The range of every band, in tenths of a decibel.
    pub minimum: i32,
    pub maximum: i32,
    pub step: i32,
    /// All speakers, then the pairs, then the single ones, as far as the receiver's setup has them.
    /// Empty while `state` is `NotRead`.
    pub curves: Vec<EqualizerCurveView>,
    /// Why no curve can be set now; `None` while one can.
    pub block: Option<BlockReason>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct EqualizerCurveView {
    pub speakers: EqualizerSpeakerChoice,
    /// Tenths of a decibel, one for each of `EqualizerView::band_hertz`. Of several speakers the
    /// curve of the first.
    pub bands: Vec<i32>,
    /// The speakers have different curves; a change gives all of them the one shown.
    pub differs: bool,
}

/// What the desk knows, for the view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reading {
    pub state: CurvesState,
    pub number: u64,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            state: CurvesState::NotRead,
            number: 0,
        }
    }
}

/// `None` for a model that takes no curves, and until the model is known.
pub(crate) fn equalizer(snapshot: &Snapshot, reading: Reading) -> Option<EqualizerView> {
    if !takes_equalizer_curves(snapshot.capabilities.as_ref()) {
        return None;
    }
    let state = &snapshot.state;
    let curve = |target: EqualizerTarget| {
        let told = state.speaker_curves(target)?;
        let shown = shown_equalizer_curves(state, &told);
        let first = *shown.first()?;
        Some(EqualizerCurveView {
            speakers: target.into(),
            bands: first.map(i32::from).to_vec(),
            differs: shown.iter().any(|other| *other != first),
        })
    };
    let is_shown = reading.state != CurvesState::NotRead;
    let ways = EqualizerSpeakers::ALL.into_iter().filter(|_| is_shown);
    let targets = ways.flat_map(|speakers| offered_equalizer_targets(state, speakers));
    Some(EqualizerView {
        state: reading.state,
        reading: reading.number,
        band_hertz: EQUALIZER_BAND_HERTZ.to_vec(),
        minimum: i32::from(*EQUALIZER_TENTHS.start()),
        maximum: i32::from(*EQUALIZER_TENTHS.end()),
        step: i32::from(EQUALIZER_STEP_TENTHS),
        curves: targets.filter_map(curve).collect(),
        block: block(snapshot),
    })
}

fn block(snapshot: &Snapshot) -> Option<BlockReason> {
    let refusal = || graphic_eq_refusal(&snapshot.state).map(refusal_block);
    let is_undecided = is_offered(snapshot, SoundDetailKind::GraphicEq).is_none();
    let undecided = is_undecided.then_some(BlockReason::NotReadYet);
    general_block(snapshot).or_else(refusal).or(undecided)
}

/// The speakers named by the app, if the receiver told a curve of them.
fn target_of(snapshot: &Snapshot, speakers: &EqualizerSpeakerChoice) -> Option<EqualizerTarget> {
    let offered = EqualizerSpeakers::ALL
        .into_iter()
        .flat_map(|way| offered_equalizer_targets(&snapshot.state, way));
    offered
        .into_iter()
        .find(|target| EqualizerSpeakerChoice::from(*target) == *speakers)
}

/// A change of one curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CurveChange {
    /// `index` counts from 0, as `EqualizerView::band_hertz` does.
    Band {
        index: usize,
        tenths: i16,
    },
    Flatten,
}

impl CurveChange {
    /// `None` outside the range or between two steps.
    pub fn band(index: u8, tenths: i32) -> Option<Self> {
        let tenths = i16::try_from(tenths).ok()?;
        let index = usize::from(index);
        let is_taken = index < EQUALIZER_BAND_HERTZ.len()
            && EQUALIZER_TENTHS.contains(&tenths)
            && tenths % EQUALIZER_STEP_TENTHS == 0;
        is_taken.then_some(Self::Band { index, tenths })
    }

    /// The curves with this change, or `None` when it is there already. A band that stays as it is
    /// leaves speakers with other curves alone.
    fn applied(self, snapshot: &Snapshot, told: &SpeakerCurves) -> Option<SpeakerCurves> {
        let shown = shown_equalizer_curves(&snapshot.state, told);
        let first = *shown.first()?;
        let (wanted, is_there) = match self {
            Self::Band { index, tenths } => {
                let mut wanted = first;
                wanted[index] = tenths;
                (wanted, wanted == first)
            }
            Self::Flatten => (FLAT, shown.iter().all(|curve| *curve == FLAT)),
        };
        (!is_there).then(|| told.with_all(wanted))
    }

    fn overtakes(self, earlier: Self) -> bool {
        match (self, earlier) {
            (Self::Flatten, _) => true,
            (Self::Band { index, .. }, Self::Band { index: before, .. }) => index == before,
            (Self::Band { .. }, Self::Flatten) => false,
        }
    }
}

/// A change that waits for its turn.
struct Waiting {
    target: EqualizerTarget,
    change: CurveChange,
}

#[derive(Default)]
struct Curves {
    is_open: bool,
    reading: Reading,
    /// A read has to start as soon as the receiver can tell the curves of now.
    is_due: bool,
    /// What the curves belong to.
    place: Option<(EqualizerPlace, Option<bool>)>,
    /// Own switches of the source and the like that are still under way.
    switches: usize,
    waiting: BTreeMap<u64, Waiting>,
    last_ticket: u64,
}

impl Curves {
    fn outdate(&mut self) {
        self.reading.number = LAST_READING.fetch_add(1, Ordering::SeqCst) + 1;
        self.reading.state = CurvesState::Reading;
        self.is_due = true;
    }
}

/// Reads the curves of one connection while a page shows them, and sets them one after the other.
#[derive(Default)]
pub(crate) struct EqualizerDesk {
    curves: Mutex<Curves>,
    /// Told after every change of `reading` that no snapshot tells.
    pub changed: Notify,
    /// Held while a curve is set: the next one starts from what the receiver confirmed.
    turn: tokio::sync::Mutex<()>,
}

/// An own switch under way, after which the receiver may have other curves.
pub(crate) struct Switching<'a>(&'a EqualizerDesk);

impl Drop for Switching<'_> {
    fn drop(&mut self) {
        locked(&self.0.curves).switches -= 1;
        self.0.changed.notify_one();
    }
}

impl EqualizerDesk {
    /// Follows what the app shows and the receiver tells. The number of the read that starts now.
    pub fn follow(&self, snapshot: &Snapshot, is_open: bool) -> Option<u64> {
        let mut curves = locked(&self.curves);
        let is_online = snapshot.connection == ConnectionState::Online;
        let state = &snapshot.state;
        // Switched off, the receiver may leave the questions unanswered.
        let place = Some((EqualizerPlace::of(state), state.main.power));
        let has_moved = curves.place != place;
        let is_reopened = is_open && !curves.is_open;
        curves.is_open = is_open;
        curves.place = place;
        if !is_online && curves.reading.state != CurvesState::NotRead {
            curves.outdate();
            curves.reading.state = CurvesState::NotRead;
        }
        if has_moved || is_reopened {
            curves.outdate();
        }
        let is_settled = is_online && curves.switches == 0 && !snapshot.dirac_slot_awaited;
        let can_read = takes_equalizer_curves(snapshot.capabilities.as_ref());
        let starts = curves.is_due && is_open && is_settled && can_read;
        if !starts {
            return None;
        }
        curves.is_due = false;
        curves.reading.state = CurvesState::Reading;
        Some(curves.reading.number)
    }

    pub fn reading(&self, snapshot: &Snapshot) -> Reading {
        let curves = locked(&self.curves);
        let is_shown = curves.is_open && snapshot.connection == ConnectionState::Online;
        let state = if is_shown {
            curves.reading.state
        } else {
            CurvesState::NotRead
        };
        Reading {
            state,
            ..curves.reading
        }
    }

    /// Ends the read `number`, unless a later one took its place.
    pub async fn read(&self, handle: &ReceiverHandle, number: u64) {
        let each = QueryTarget::SetupValues(SetupQuery::EqualizerCurvesOfEach);
        let is_read = match handle.read_graphic_eq().await {
            Ok(answered) => answered.contains(&each),
            Err(error) => {
                tracing::debug!(%error, "curves of the graphic EQ not read");
                false
            }
        };
        let mut curves = locked(&self.curves);
        if curves.reading.number == number && !curves.is_due {
            curves.reading.state = if is_read {
                CurvesState::Read
            } else {
                CurvesState::Failed
            };
            self.changed.notify_one();
        }
    }

    pub fn read_again(&self) {
        locked(&self.curves).outdate();
        self.changed.notify_one();
    }

    /// Until the result is dropped, the curves known count as those of before.
    pub fn switching(&self) -> Switching<'_> {
        let mut curves = locked(&self.curves);
        curves.switches += 1;
        curves.outdate();
        self.changed.notify_one();
        Switching(self)
    }

    /// Why a change made for the curves of `reading` cannot be carried out now. Closing the page
    /// does not stop one.
    fn refusal(&self, snapshot: &Snapshot, reading: u64) -> Option<CommandOutcome> {
        if let Some(block) = block(snapshot) {
            return Some(CommandOutcome::blocked(block));
        }
        let now = locked(&self.curves).reading;
        if now.number != reading {
            return Some(CommandOutcome::refused(RefusalReason::CurvesChanged));
        }
        let is_read = now.state == CurvesState::Read;
        (!is_read).then(|| CommandOutcome::refused(RefusalReason::ValueUnknown))
    }

    /// Sends nine bands with `change` in them. They are those the receiver has confirmed when the
    /// turn comes, so that two quick changes do not take each other back.
    pub async fn change(
        &self,
        handle: &ReceiverHandle,
        reading: u64,
        speakers: &EqualizerSpeakerChoice,
        change: CurveChange,
    ) -> CommandOutcome {
        let snapshot = handle.snapshot();
        if !takes_equalizer_curves(snapshot.capabilities.as_ref()) {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        }
        if let Some(refusal) = self.refusal(&snapshot, reading) {
            return refusal;
        }
        let Some(target) = target_of(&snapshot, speakers) else {
            return CommandOutcome::refused(RefusalReason::NotSupported);
        };
        let ticket = self.wait_with(target, change);
        let _turn = self.turn.lock().await;
        if !self.take_turn(ticket) {
            return CommandOutcome::Superseded;
        }
        let snapshot = handle.snapshot();
        if let Some(refusal) = self.refusal(&snapshot, reading) {
            return refusal;
        }
        let Some(told) = snapshot.state.speaker_curves(target) else {
            return CommandOutcome::refused(RefusalReason::ValueUnknown);
        };
        let Some(wanted) = change.applied(&snapshot, &told) else {
            return CommandOutcome::AlreadySet;
        };
        match handle.set_equalizer_curves(&wanted).await {
            Ok(true) => CommandOutcome::Confirmed,
            Ok(false) => CommandOutcome::AlreadySet,
            Err(error) => {
                // The receiver may have taken it all the same.
                self.read_again();
                error.into()
            }
        }
    }

    fn wait_with(&self, target: EqualizerTarget, change: CurveChange) -> u64 {
        let mut curves = locked(&self.curves);
        curves.last_ticket += 1;
        let ticket = curves.last_ticket;
        curves.waiting.insert(ticket, Waiting { target, change });
        ticket
    }

    /// Whether the change is still meant: a later one for the same speakers may bring the same band.
    fn take_turn(&self, ticket: u64) -> bool {
        let mut curves = locked(&self.curves);
        let Some(mine) = curves.waiting.remove(&ticket) else {
            return false;
        };
        let mut later = curves.waiting.range(ticket..);
        !later.any(|(_, other)| other.target == mine.target && other.change.overtakes(mine.change))
    }
}

#[cfg(test)]
mod tests;
