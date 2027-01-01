use std::time::Duration;

use denon_core::SimulatorProfile::{X3600h, X3800h};
use denon_core::{SimulatorProfile, Zone};

use super::*;
use crate::settings::{SettingChange, SettingId, SettingOption};
use crate::test_bench::Bench;
use crate::types::ReceiverView;

const ONE_KILOHERTZ: u8 = 4;
const FOUR_KILOHERTZ: u8 = 6;
const EACH_QUERY: &str = "SSAEQEAC ?";
/// Past every answer of the receiver.
const SETTLED: Duration = Duration::from_secs(5);

fn front() -> EqualizerSpeakerChoice {
    EqualizerSpeakerChoice::Pair {
        group: "FRO".to_owned(),
    }
}

fn single(channel: &str) -> EqualizerSpeakerChoice {
    EqualizerSpeakerChoice::Single {
        channel: channel.to_owned(),
    }
}

/// Room correction off and the page open, its curves read.
async fn with_page_open(profile: SimulatorProfile) -> Bench {
    let bench = Bench::online(profile).await;
    let link = bench.engine.link().unwrap();
    if bench.view().has_dirac {
        link.select_dirac_slot(None).await;
    } else {
        let option = SettingOption::Off;
        let off = SettingChange::Option { option };
        link.set_setting(SettingId::MultEq, off).await;
    }
    bench.engine.show_equalizer(true);
    // Whether the receiver offers it now is asked a moment after the room correction went off.
    let is_open = |view: &EqualizerView| is_read(view) && view.block.is_none();
    wait_for(&bench, is_open).await;
    bench
}

fn is_read(view: &EqualizerView) -> bool {
    view.state == CurvesState::Read
}

async fn wait_for(bench: &Bench, wanted: impl Fn(&EqualizerView) -> bool) -> EqualizerView {
    let is_wanted = |view: &ReceiverView| view.equalizer.as_ref().is_some_and(&wanted);
    let view = bench.listener.wait_for(is_wanted).await;
    view.equalizer.unwrap()
}

fn now(bench: &Bench) -> EqualizerView {
    bench.view().equalizer.unwrap()
}

fn curve(view: &EqualizerView, speakers: &EqualizerSpeakerChoice) -> Option<EqualizerCurveView> {
    let mut curves = view.curves.iter();
    curves.find(|curve| curve.speakers == *speakers).cloned()
}

fn bands(view: &EqualizerView, speakers: &EqualizerSpeakerChoice) -> Vec<i32> {
    curve(view, speakers).unwrap().bands
}

fn refused(reason: RefusalReason) -> CommandOutcome {
    CommandOutcome::refused(reason)
}

#[tokio::test(start_paused = true)]
async fn the_curves_are_read_only_while_a_page_shows_them() {
    let bench = Bench::online(X3800h).await;
    let closed = now(&bench);
    assert_eq!(
        (closed.state, closed.curves),
        (CurvesState::NotRead, vec![])
    );
    assert_eq!(bench.sent(EACH_QUERY), 0);
    bench.engine.show_equalizer(true);
    let open = wait_for(&bench, is_read).await;
    assert_eq!(bench.sent(EACH_QUERY), 1);
    assert_eq!((open.band_hertz.len(), open.step), (9, 5));
    assert_eq!((open.minimum, open.maximum), (-200, 60));
    assert_eq!(open.curves[0].speakers, EqualizerSpeakerChoice::All);
    assert!(curve(&open, &front()).is_some() && curve(&open, &single("FL")).is_some());
    bench.engine.show_equalizer(false);
    let closed = wait_for(&bench, |view| view.state == CurvesState::NotRead).await;
    assert_eq!(closed.curves, []);
    tokio::time::sleep(SETTLED).await;
    assert_eq!(bench.sent(EACH_QUERY), 1);
}

#[tokio::test(start_paused = true)]
async fn a_band_is_set_for_all_a_pair_and_one_speaker_on_both_models() {
    for profile in [X3800h, X3600h] {
        let bench = with_page_open(profile).await;
        let link = bench.engine.link().unwrap();
        let reading = now(&bench).reading;
        for (speakers, tenths) in [
            (EqualizerSpeakerChoice::All, 10),
            (front(), 20),
            (single("FL"), -35),
        ] {
            let set = || link.set_equalizer_band(reading, &speakers, ONE_KILOHERTZ, tenths);
            assert_eq!(set().await, CommandOutcome::Confirmed, "{speakers:?}");
            let mut expected = vec![0; 9];
            expected[usize::from(ONE_KILOHERTZ)] = tenths;
            let is_told = |view: &EqualizerView| {
                curve(view, &speakers).is_some_and(|curve| curve.bands == expected)
            };
            let view = wait_for(&bench, is_told).await;
            assert_eq!(view.reading, reading, "the curves are still those read");
            assert_eq!(set().await, CommandOutcome::AlreadySet, "{speakers:?}");
        }
        assert_eq!(bench.sent("SSGEQSPS ALL"), 0);
        let pair = curve(&now(&bench), &front()).unwrap();
        assert!(pair.differs, "front left went its own way");
    }
}

/// All nine bands go out each time: the second change must not bring the old first band along.
#[tokio::test(start_paused = true)]
async fn two_bands_set_right_after_each_other_are_both_kept() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    let reading = now(&bench).reading;
    let speakers = front();
    let first = link.set_equalizer_band(reading, &speakers, ONE_KILOHERTZ, 10);
    let second = link.set_equalizer_band(reading, &speakers, FOUR_KILOHERTZ, -20);
    let outcomes = tokio::join!(first, second);
    let confirmed = CommandOutcome::Confirmed;
    assert_eq!(outcomes, (confirmed.clone(), confirmed));
    tokio::time::sleep(SETTLED).await;
    let expected = [0, 0, 0, 0, 10, 0, -20, 0, 0];
    assert_eq!(bands(&now(&bench), &front()), expected);
}

#[tokio::test(start_paused = true)]
async fn of_quick_changes_of_one_band_the_last_one_counts() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    let reading = now(&bench).reading;
    let speakers = front();
    let set = |tenths| link.set_equalizer_band(reading, &speakers, ONE_KILOHERTZ, tenths);
    let (first, second, last) = tokio::join!(set(5), set(10), set(15));
    assert_eq!(first, CommandOutcome::Confirmed);
    assert_eq!(second, CommandOutcome::Superseded);
    assert_eq!(last, CommandOutcome::Confirmed);
    tokio::time::sleep(SETTLED).await;
    assert_eq!(bands(&now(&bench), &front())[4], 15);
    assert_eq!(
        bench.sent("SSAEQLRSFRO 500:500:500:500:510:500:500:500:500"),
        0
    );
}

#[tokio::test(start_paused = true)]
async fn a_curve_is_flattened_also_where_only_another_speaker_differs() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    let reading = now(&bench).reading;
    let right = single("FR");
    link.set_equalizer_band(reading, &right, ONE_KILOHERTZ, 10)
        .await;
    let differs = |view: &EqualizerView| curve(view, &front()).unwrap().differs;
    let view = wait_for(&bench, differs).await;
    assert_eq!(bands(&view, &front()), [0; 9]);
    let flat = link.flatten_equalizer(reading, &front()).await;
    assert_eq!(flat, CommandOutcome::Confirmed);
    let view = wait_for(&bench, |view| !differs(view)).await;
    assert_eq!(bands(&view, &right), [0; 9]);
    let again = link.flatten_equalizer(reading, &front()).await;
    assert_eq!(again, CommandOutcome::AlreadySet);
}

/// The receiver may keep other curves for each of these, and a finger still holds a band.
#[tokio::test(start_paused = true)]
async fn after_a_switch_the_curves_are_read_again_and_old_changes_refused() {
    for line in ["SIBD", "SPPR 2"] {
        let bench = with_page_open(X3800h).await;
        let link = bench.engine.link().unwrap();
        let before = now(&bench).reading;
        let reads = bench.sent(EACH_QUERY);
        bench.receiver.inject_line(line);
        let outdated = wait_for(&bench, |view| view.reading != before).await;
        assert_eq!(outdated.state, CurvesState::Reading, "{line}");
        let late = link
            .set_equalizer_band(before, &front(), ONE_KILOHERTZ, 10)
            .await;
        assert_eq!(late, refused(RefusalReason::CurvesChanged), "{line}");
        let view = wait_for(&bench, is_read).await;
        assert!(bench.sent(EACH_QUERY) > reads, "{line}");
        let set = link
            .set_equalizer_band(view.reading, &front(), ONE_KILOHERTZ, 10)
            .await;
        assert_eq!(set, CommandOutcome::Confirmed, "{line}");
    }
}

/// The receiver takes over a second to tell the new source or preset; until then a curve could land in
/// either, and a read could tell those of either.
#[tokio::test(start_paused = true)]
async fn an_own_switch_locks_the_curves_before_the_receiver_tells_it() {
    for line in ["SIBD", "SPPR 2"] {
        let bench = with_page_open(X3800h).await;
        let link = bench.engine.link().unwrap();
        let before = now(&bench).reading;
        let reads = bench.sent(EACH_QUERY);
        let switch = async {
            if line == "SIBD" {
                return link.select_source(Zone::Main, "BD").await;
            }
            let option = SettingOption::Second;
            let second = SettingChange::Option { option };
            link.set_setting(SettingId::SpeakerPreset, second).await
        };
        let late = async {
            bench.wait_for_line(line, 1).await;
            link.set_equalizer_band(before, &front(), ONE_KILOHERTZ, 10)
                .await
        };
        let outcomes = tokio::join!(switch, late);
        let changed = refused(RefusalReason::CurvesChanged);
        assert_eq!(outcomes, (CommandOutcome::Confirmed, changed), "{line}");
        assert_eq!(bench.sent(EACH_QUERY), reads, "{line}");
        wait_for(&bench, |view| is_read(view) && view.reading != before).await;
    }
}

/// A preset that changes while the curves are read: their answer is about the one before.
#[tokio::test(start_paused = true)]
async fn the_answer_of_an_outdated_read_does_not_count() {
    let bench = with_page_open(X3800h).await;
    let reads = bench.sent(EACH_QUERY);
    bench.engine.tasks().unwrap().equalizer.read_again();
    bench.wait_for_line(EACH_QUERY, reads + 1).await;
    bench.receiver.inject_line("SPPR 2");
    wait_for(&bench, |view| view.state == CurvesState::Reading).await;
    wait_for(&bench, is_read).await;
    assert_eq!(bench.sent(EACH_QUERY), reads + 2);
}

#[tokio::test(start_paused = true)]
async fn with_dirac_on_the_curves_are_shown_and_locked() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    link.select_dirac_slot(Some(1)).await;
    let locked = |view: &EqualizerView| is_read(view) && view.block == Some(BlockReason::DiracOn);
    let view = wait_for(&bench, locked).await;
    assert!(!view.curves.is_empty());
    let set = link
        .set_equalizer_band(view.reading, &front(), ONE_KILOHERTZ, 10)
        .await;
    assert_eq!(set, CommandOutcome::blocked(BlockReason::DiracOn));
    let sent = bench.receiver.sent_lines();
    assert!(
        sent.iter()
            .all(|(_, line)| !line.starts_with("SSAEQLRSFRO"))
    );
}

#[tokio::test(start_paused = true)]
async fn with_mult_eq_on_the_curves_are_shown_and_locked() {
    let bench = Bench::online(X3600h).await;
    bench.engine.show_equalizer(true);
    let view = wait_for(&bench, is_read).await;
    assert_eq!(view.block, Some(BlockReason::MultEqOn));
    assert!(curve(&view, &front()).is_some());
}

#[tokio::test(start_paused = true)]
async fn a_read_without_an_answer_can_be_repeated() {
    let bench = Bench::online(X3800h).await;
    bench.receiver.set_unanswered(&[EACH_QUERY]);
    bench.engine.show_equalizer(true);
    let failed = wait_for(&bench, |view| view.state == CurvesState::Failed).await;
    assert_eq!(failed.curves, []);
    tokio::time::sleep(SETTLED).await;
    assert_eq!(bench.sent(EACH_QUERY), 1, "not repeated by itself");
    bench.receiver.set_unanswered(&[]);
    bench.engine.tasks().unwrap().equalizer.read_again();
    wait_for(&bench, is_read).await;
}

/// The page is left right after the finger.
#[tokio::test(start_paused = true)]
async fn a_change_is_carried_out_although_the_page_closes() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    let reading = now(&bench).reading;
    let speakers = front();
    let first = link.set_equalizer_band(reading, &speakers, ONE_KILOHERTZ, 10);
    let second = async {
        let second = link.set_equalizer_band(reading, &speakers, FOUR_KILOHERTZ, 10);
        bench.engine.show_equalizer(false);
        second.await
    };
    let confirmed = CommandOutcome::Confirmed;
    assert_eq!(tokio::join!(first, second), (confirmed.clone(), confirmed));
}

#[tokio::test(start_paused = true)]
async fn a_value_the_receiver_does_not_take_is_not_sent() {
    let bench = with_page_open(X3800h).await;
    let link = bench.engine.link().unwrap();
    let reading = now(&bench).reading;
    let before = bench.receiver.sent_lines().len();
    for (band, tenths) in [(9, 0), (0, 65), (0, -205), (0, 3), (0, i32::MAX), (255, 0)] {
        let outcome = link
            .set_equalizer_band(reading, &front(), band, tenths)
            .await;
        assert_eq!(
            outcome,
            refused(RefusalReason::OutOfRange),
            "{band} {tenths}"
        );
    }
    for speakers in [single("SW"), single("CEN"), single("")] {
        let outcome = link
            .set_equalizer_band(reading, &speakers, ONE_KILOHERTZ, 10)
            .await;
        assert_eq!(
            outcome,
            refused(RefusalReason::NotSupported),
            "{speakers:?}"
        );
    }
    assert_eq!(bench.sets_since(before), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn a_new_connection_reads_the_curves_again() {
    let bench = with_page_open(X3800h).await;
    let before = now(&bench).reading;
    bench.receiver.drop_connections();
    wait_for(&bench, |view| view.state == CurvesState::NotRead).await;
    let view = wait_for(&bench, is_read).await;
    assert!(view.reading > before);
}
