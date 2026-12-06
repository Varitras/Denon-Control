#[cfg(test)]
mod tests {
    use denon_core::{
        ConnectionState, HeosPlayback, MediaKind, NowPlaying, QueueCommand, QueueEntry,
        ReceiverState, Snapshot,
    };

    use super::*;
    use crate::text::Language;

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

    fn entry(
        queue_id: i64,
        song: Option<&str>,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> QueueEntry {
        QueueEntry {
            queue_id,
            song: song.map(str::to_owned),
            artist: artist.map(str::to_owned),
            album: album.map(str::to_owned),
        }
    }

    fn model(queue: Vec<QueueEntry>, media: Option<NowPlaying>) -> DeviceModel {
        let mut state = ReceiverState::default();
        state.media = media;
        state.playback = Some(HeosPlayback {
            queue_count: queue.len(),
            queue_complete: true,
            queue,
            ..HeosPlayback::default()
        });
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
            },
        )
    }

    fn track(queue_id: i64, kind: MediaKind) -> NowPlaying {
        NowPlaying {
            queue_id: Some(queue_id),
            kind: Some(kind),
            ..NowPlaying::default()
        }
    }

    #[test]
    fn rows_show_title_and_details() {
        let model = model(
            vec![
                entry(1, Some("Song"), Some("Artist"), Some("Album")),
                entry(2, Some("Song"), Some("Artist"), None),
                entry(3, None, None, None),
            ],
            Some(track(2, MediaKind::Track)),
        );
        let row = |index| queue_row(&model, index, Language::English).expect("row");
        assert_eq!(row(0).title, "Song");
        assert_eq!(row(0).details.as_deref(), Some("Artist · Album"));
        assert_eq!(row(1).details.as_deref(), Some("Artist"));
        assert_eq!(row(2).title, "Unknown title");
        assert_eq!(row(2).details, None);
        assert!(!row(0).playing && row(1).playing);
        assert!(queue_row(&model, 3, Language::English).is_none());
        let view = queue_view(&model).expect("view");
        assert_eq!((view.loaded, view.count, view.playing), (3, 3, Some(2)));
        assert!(!view.can_load_more);
    }

    /// A station reports qid 1 (fixture `heos_now_playing.json`) without playing the queue.
    #[test]
    fn a_station_marks_no_queue_entry() {
        let model = model(
            vec![entry(1, Some("Song"), None, None)],
            Some(track(1, MediaKind::Station)),
        );
        assert_eq!(queue_view(&model).expect("view").playing, None);
        assert!(
            !queue_row(&model, 0, Language::English)
                .expect("row")
                .playing
        );
    }

    #[test]
    fn no_queue_view_without_a_heos_player() {
        let mut model = model(Vec::new(), None);
        model.state.playback = None;
        assert!(queue_view(&model).is_none());
    }

    #[test]
    fn the_title_count_reads_naturally() {
        assert_eq!(queue_titles(Language::English, 1), "1 title");
        assert_eq!(queue_titles(Language::English, 12), "12 titles");
        assert_eq!(queue_titles(Language::German, 1), "1 Titel");
    }
}
