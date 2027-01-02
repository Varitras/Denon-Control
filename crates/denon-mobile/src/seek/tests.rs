use denon_core::SimulatorProfile::X3800h;
use denon_core::Zone;

use super::*;
use crate::outcome::RefusalReason;
use crate::test_bench::Bench;
use crate::types::{Connection, PlayingView, ReceiverView};

const LENGTH: u64 = 200_000;

fn link(bench: &Bench) -> Link {
    bench.engine.link().unwrap()
}

async fn shown(bench: &Bench, wanted: impl Fn(&PlayingView) -> bool) -> PlayingView {
    let is_wanted = |view: &ReceiverView| view.playing.as_ref().is_some_and(&wanted);
    bench.listener.wait_for(is_wanted).await.playing.unwrap()
}

/// The title stands at 50 s of 200 s and can be jumped in.
async fn playing() -> (Bench, PlayingView) {
    let bench = Bench::online(X3800h).await;
    bench.receiver.set_heos_queue(&["Song 1", "Song 2"]);
    link(&bench).select_source(Zone::Main, "NET").await;
    shown(&bench, |playing| playing.queue_complete).await;
    bench.receiver.inject_heos_progress(50_000, LENGTH);
    let playing = shown(&bench, |playing| playing.can_seek).await;
    (bench, playing)
}

#[tokio::test(start_paused = true)]
async fn a_jump_is_confirmed_and_told() {
    let (bench, playing) = playing().await;
    let outcome = link(&bench)
        .seek(playing.title_number, Duration::from_millis(120_400))
        .await;
    assert_eq!(outcome, CommandOutcome::Confirmed);
    let after = shown(&bench, |playing| playing.position_ms >= Some(120_000)).await;
    assert_eq!(after.title_number, playing.title_number);
    assert_eq!(bench.receiver.seeks(), ["0:02:00"]);
}

/// The position told is the same as before, but the phone has counted on since.
#[tokio::test(start_paused = true)]
async fn a_jump_to_the_place_told_last_is_reported() {
    let (bench, playing) = playing().await;
    tokio::time::sleep(Duration::from_secs(4)).await;
    let before = bench.listener.reports().len();
    let place = Duration::from_secs(50);
    let outcome = link(&bench).seek(playing.title_number, place).await;
    assert_eq!(outcome, CommandOutcome::Confirmed);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let reports = bench.listener.reports().split_off(before);
    let (_, view) = reports.first().expect("a report");
    let position = view.playing.as_ref().unwrap().position_ms.unwrap();
    assert!((50_000..51_000).contains(&position), "{position}");
}

#[tokio::test(start_paused = true)]
async fn a_jump_for_the_title_before_ends_without_a_word() {
    let (bench, playing) = playing().await;
    bench.receiver.set_heos_queue(&["Song 2"]);
    let next = shown(&bench, |next| next.title_number != playing.title_number).await;
    assert!(!next.can_seek, "not before its length is known");
    let outcome = link(&bench)
        .seek(playing.title_number, Duration::from_secs(120))
        .await;
    assert_eq!(outcome, CommandOutcome::Superseded);
    assert!(bench.receiver.seeks().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_refused_jump_and_a_title_without_the_offer_are_told_apart() {
    let (bench, playing) = playing().await;
    bench.receiver.set_seek_refused(true);
    let refused = link(&bench)
        .seek(playing.title_number, Duration::from_secs(120))
        .await;
    assert!(
        matches!(
            refused,
            CommandOutcome::Refused {
                reason: RefusalReason::ReportedByReceiver { .. }
            }
        ),
        "{refused:?}"
    );
    bench.receiver.set_seek_offered(false);
    bench.receiver.set_heos_queue(&["Song 2"]);
    bench.receiver.inject_heos_progress(1_000, LENGTH);
    let next = shown(&bench, |next| {
        next.title_number != playing.title_number && next.duration_ms.is_some()
    })
    .await;
    assert!(!next.can_seek);
    let outcome = link(&bench).seek(next.title_number, Duration::ZERO).await;
    let wanted = CommandOutcome::refused(RefusalReason::NotSupported);
    assert_eq!(outcome, wanted);
}

/// The last values stay on the screen, but nothing can be done with them.
#[tokio::test(start_paused = true)]
async fn without_a_connection_no_title_can_be_jumped_in() {
    let (bench, _) = playing().await;
    bench.engine.close().await;
    let is_closed = |view: &ReceiverView| view.connection == Connection::Disconnected;
    let last = bench.listener.wait_for(is_closed).await;
    let playing = last.playing.unwrap();
    assert_eq!(playing.duration_ms, Some(LENGTH));
    assert!(!playing.can_seek);
}
