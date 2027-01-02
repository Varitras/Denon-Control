//! Where an entry of the HEOS queue goes. qids are the places in the queue, counted from 1
//! (measured 2026-12-06), so targets come from qids, never from the row a list happens to show.

use denon_protocol::{MediaKind, NowPlaying, QueueCommand};

/// The qid of the entry playing now. A station reports one too (fixture `heos_now_playing.json`)
/// while no queue entry plays.
pub fn playing_queue_id(media: &NowPlaying) -> Option<i64> {
    if media.kind == Some(MediaKind::Station) {
        return None;
    }
    media.queue_id
}

/// Dropping entry `queue_id` in front of the entry `before` (the last qid + 1 for the end).
pub fn move_for_drop(queue_id: i64, before: i64) -> Option<QueueCommand> {
    let gap = before - 1;
    let to = if queue_id <= gap { gap } else { gap + 1 };
    move_to_place(queue_id, to)
}

/// Behind the entry playing now.
pub fn play_next(queue_id: i64, playing: Option<i64>) -> Option<QueueCommand> {
    let playing = playing?;
    let to = if queue_id > playing {
        playing + 1
    } else {
        playing
    };
    move_to_place(queue_id, to)
}

pub fn move_to_end(queue_id: i64, count: usize) -> Option<QueueCommand> {
    move_to_place(queue_id, i64::try_from(count).ok()?)
}

/// The moved entry ends at position `to`; staying in place is no command.
pub fn move_to_place(queue_id: i64, to: i64) -> Option<QueueCommand> {
    (to != queue_id).then_some(QueueCommand::Move { queue_id, to })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(queue_id: i64, to: i64) -> Option<QueueCommand> {
        Some(QueueCommand::Move { queue_id, to })
    }

    #[test]
    fn dropping_an_entry_where_it_is_moves_nothing() {
        assert_eq!(move_for_drop(3, 3), None);
        assert_eq!(move_for_drop(3, 4), None);
    }

    /// Measured 2026-12-06: the moved entry ends at position `dqid`, up and down.
    #[test]
    fn dropping_moves_to_the_measured_position() {
        assert_eq!(move_for_drop(1, 4), moved(1, 3));
        assert_eq!(move_for_drop(4, 1), moved(4, 1));
        assert_eq!(move_for_drop(2, 5), moved(2, 4));
    }

    #[test]
    fn play_next_lands_behind_the_playing_entry() {
        assert_eq!(play_next(5, Some(2)), moved(5, 3));
        assert_eq!(play_next(1, Some(3)), moved(1, 3));
        assert_eq!(play_next(3, Some(2)), None);
        assert_eq!(play_next(2, Some(2)), None);
        assert_eq!(play_next(4, None), None);
    }

    #[test]
    fn move_to_end_targets_the_count() {
        assert_eq!(move_to_end(2, 5), moved(2, 5));
        assert_eq!(move_to_end(5, 5), None);
    }

    #[test]
    fn a_station_plays_no_queue_entry() {
        let playing = |kind| {
            playing_queue_id(&NowPlaying {
                queue_id: Some(1),
                kind: Some(kind),
                ..NowPlaying::default()
            })
        };
        assert_eq!(playing(MediaKind::Station), None);
        assert_eq!(playing(MediaKind::Track), Some(1));
    }
}
