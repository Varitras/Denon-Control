use denon_core::SimulatorProfile::X3800h;
use denon_core::{MediaKind, NowPlaying, QueueEntry, Zone};

use super::*;
use crate::test_bench::Bench;
use crate::types::{PlayingView, ReceiverView};

const PAGE: usize = 50;
const NONE: [i64; 0] = [];

fn entry(queue_id: i64) -> QueueEntry {
    QueueEntry {
        queue_id,
        song: None,
        artist: None,
        album: None,
    }
}

/// The first three of `count` titles are read while the entry `queue_id` plays.
fn items(queue_id: Option<i64>, kind: MediaKind, count: usize) -> Vec<QueueItem> {
    let state = ReceiverState {
        media: Some(NowPlaying {
            queue_id,
            kind: Some(kind),
            ..NowPlaying::default()
        }),
        ..ReceiverState::default()
    };
    let playback = HeosPlayback {
        queue: (1..=3).map(entry).collect(),
        queue_count: count,
        ..HeosPlayback::default()
    };
    queue_items(&state, &playback)
}

fn which(items: &[QueueItem], is: impl Fn(&QueueItem) -> bool) -> Vec<i64> {
    let those = items.iter().filter(|item| is(item));
    those.map(|item| item.id).collect()
}

#[test]
fn a_station_marks_no_entry_and_none_can_follow_it() {
    let items = items(Some(1), MediaKind::Station, 3);
    assert_eq!(which(&items, |item| item.is_current), NONE);
    assert_eq!(which(&items, |item| item.can_play_next), NONE);
    assert_eq!(which(&items, |item| item.can_move_to_end), [1, 2]);
}

#[test]
fn all_but_the_playing_and_the_next_entry_can_play_next() {
    let first_plays = items(Some(1), MediaKind::Track, 3);
    assert_eq!(which(&first_plays, |item| item.is_current), [1]);
    assert_eq!(which(&first_plays, |item| item.can_play_next), [3]);
    let last_plays = items(Some(3), MediaKind::Track, 3);
    assert_eq!(which(&last_plays, |item| item.can_play_next), [1, 2]);
}

#[test]
fn an_entry_can_follow_one_that_is_not_read_yet() {
    let items = items(Some(60), MediaKind::Track, 80);
    assert_eq!(which(&items, |item| item.is_current), NONE);
    assert_eq!(which(&items, |item| item.can_play_next), [1, 2, 3]);
    assert_eq!(which(&items, |item| item.can_move_to_end), [1, 2, 3]);
}

fn link(bench: &Bench) -> Link {
    bench.engine.link().unwrap()
}

/// Plays the first of `count` titles, `Song 1` and so on.
async fn playing(count: usize) -> Bench {
    let bench = Bench::online(X3800h).await;
    let songs: Vec<String> = (1..=count).map(|number| format!("Song {number}")).collect();
    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
    bench.receiver.set_heos_queue(&songs);
    link(&bench).select_source(Zone::Main, "NET").await;
    shown(&bench, |playing| {
        playing.queue.len() == count.min(PAGE) && playing.queue.iter().any(|item| item.is_current)
    })
    .await;
    bench
}

async fn shown(bench: &Bench, wanted: impl Fn(&PlayingView) -> bool) -> PlayingView {
    let is_wanted = |view: &ReceiverView| view.playing.as_ref().is_some_and(&wanted);
    bench.listener.wait_for(is_wanted).await.playing.unwrap()
}

fn revision(bench: &Bench) -> u64 {
    bench.view().playing.unwrap().queue_revision
}

/// Gives the edit on the queue shown and waits until another is.
async fn edited(bench: &Bench, edit: QueueEdit) -> Vec<String> {
    let before = revision(bench);
    let outcome = link(bench).edit_queue(before, edit.clone()).await;
    assert_eq!(outcome, CommandOutcome::Confirmed, "{edit:?}");
    shown(bench, |playing| playing.queue_revision != before).await;
    bench.receiver.heos_queue()
}

fn place(queue: &[String], song: &str) -> usize {
    queue.iter().position(|title| title == song).unwrap() + 1
}

#[tokio::test(start_paused = true)]
async fn an_entry_goes_where_it_is_told() {
    let bench = playing(5).await;
    let next = edited(&bench, QueueEdit::PlayNext { id: 4 }).await;
    assert_eq!(next, ["Song 1", "Song 4", "Song 2", "Song 3", "Song 5"]);
    let moved = edited(&bench, QueueEdit::Move { id: 5, to: 3 }).await;
    assert_eq!(moved, ["Song 1", "Song 4", "Song 5", "Song 2", "Song 3"]);
    let last = edited(&bench, QueueEdit::MoveToEnd { id: 2 }).await;
    assert_eq!(last, ["Song 1", "Song 5", "Song 2", "Song 3", "Song 4"]);
    let fewer = edited(&bench, QueueEdit::Remove { id: 2 }).await;
    assert_eq!(fewer, ["Song 1", "Song 2", "Song 3", "Song 4"]);
    assert!(edited(&bench, QueueEdit::Clear).await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_end_is_that_of_the_whole_queue_while_a_part_is_read() {
    let bench = playing(70).await;
    let queue = edited(&bench, QueueEdit::MoveToEnd { id: 2 }).await;
    assert_eq!(place(&queue, "Song 2"), 70);
}

#[tokio::test(start_paused = true)]
async fn an_entry_that_is_there_already_is_not_sent() {
    let bench = playing(3).await;
    let before = bench.receiver.heos_queue_requests().len();
    for edit in [
        QueueEdit::PlayNext { id: 2 },
        QueueEdit::MoveToEnd { id: 3 },
        QueueEdit::Move { id: 2, to: 2 },
    ] {
        let outcome = link(&bench)
            .edit_queue(revision(&bench), edit.clone())
            .await;
        assert_eq!(outcome, CommandOutcome::AlreadySet, "{edit:?}");
    }
    let nowhere = QueueEdit::Move { id: 2, to: 4 };
    let outcome = link(&bench).edit_queue(revision(&bench), nowhere).await;
    assert_eq!(outcome, CommandOutcome::refused(RefusalReason::OutOfRange));
    assert_eq!(bench.receiver.heos_queue_requests().len(), before);
}

#[tokio::test(start_paused = true)]
async fn an_edit_of_another_queue_is_refused() {
    let bench = playing(4).await;
    let old = revision(&bench);
    edited(&bench, QueueEdit::Remove { id: 4 }).await;
    let changed = CommandOutcome::refused(RefusalReason::ListChanged);
    for edit in [
        QueueEdit::Play { id: 2 },
        QueueEdit::PlayNext { id: 3 },
        // Nothing to do on the new queue, but it was not the one looked at.
        QueueEdit::MoveToEnd { id: 3 },
        QueueEdit::Clear,
    ] {
        let outcome = link(&bench).edit_queue(old, edit.clone()).await;
        assert_eq!(outcome, changed, "{edit:?}");
    }
    assert_eq!(bench.receiver.heos_queue().len(), 3);
}

#[tokio::test(start_paused = true)]
async fn playing_and_saving_leave_the_queue_as_it_is() {
    let bench = playing(3).await;
    let before = revision(&bench);
    let play = QueueEdit::Play { id: 3 };
    let outcome = link(&bench).edit_queue(before, play).await;
    assert_eq!(outcome, CommandOutcome::Confirmed);
    shown(&bench, |playing| playing.queue[2].is_current).await;
    let name = "Evening".to_owned();
    let outcome = link(&bench)
        .edit_queue(before, QueueEdit::Save { name })
        .await;
    assert_eq!(outcome, CommandOutcome::Confirmed);
    assert_eq!(revision(&bench), before);
    let requests = bench.receiver.heos_queue_requests();
    assert!(
        requests.iter().any(|sent| sent.contains("name=Evening")),
        "{requests:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn what_heos_refuses_is_told() {
    let bench = playing(3).await;
    bench
        .receiver
        .fail_heos_command("player/remove_from_queue", "Processing error");
    let outcome = link(&bench)
        .edit_queue(revision(&bench), QueueEdit::Remove { id: 2 })
        .await;
    let is_reported = matches!(
        outcome,
        CommandOutcome::Refused {
            reason: RefusalReason::ReportedByReceiver { .. }
        }
    );
    assert!(is_reported, "{outcome:?}");
}
