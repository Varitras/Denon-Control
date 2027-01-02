//! The queue card's view of the HEOS queue.

use denon_core::QueueEntry;

use super::device::DeviceModel;
use crate::text::{Language, Text, tr};

const DETAIL_SEPARATOR: &str = " · ";
const SINGLE: usize = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueRow {
    pub queue_id: i64,
    pub title: String,
    /// "artist · album", the parts HEOS named.
    pub details: Option<String>,
    pub playing: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueView {
    /// Entries read so far; rows are built only for those drawn.
    pub loaded: usize,
    pub count: usize,
    /// The qid of the entry playing now.
    pub playing: Option<i64>,
    pub can_load_more: bool,
    /// HEOS refused the last read: the rows are an older order, so no write to the queue.
    pub stale: bool,
    /// Nothing could be read, so the queue is unknown rather than empty.
    pub unread: bool,
    /// HEOS refused the page after the rows shown.
    pub next_page_unread: bool,
}

/// `None` while HEOS reports no player of the receiver.
pub fn queue_view(model: &DeviceModel) -> Option<QueueView> {
    let playback = model.state.playback.as_ref()?;
    let stale = playback.queue_stale;
    let nothing_read = playback.queue.is_empty();
    let page_refused = model.queue_load_refused();
    let refused = stale || page_refused;
    let complete = playback.queue_complete;
    Some(QueueView {
        loaded: playback.queue.len(),
        count: playback.queue_count,
        playing: playing_queue_id(model),
        can_load_more: !complete && !refused,
        stale,
        unread: nothing_read && refused,
        next_page_unread: !nothing_read && !complete && !stale && page_refused,
    })
}

pub fn queue_row(model: &DeviceModel, index: usize, language: Language) -> Option<QueueRow> {
    let entry = model.state.playback.as_ref()?.queue.get(index)?;
    let title = entry
        .song
        .clone()
        .unwrap_or_else(|| tr(language, Text::UnknownTitle).to_owned());
    let details: Vec<&str> = [entry.artist.as_deref(), entry.album.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    Some(QueueRow {
        queue_id: entry.queue_id,
        title,
        details: (!details.is_empty()).then(|| details.join(DETAIL_SEPARATOR)),
        playing: playing_queue_id(model) == Some(entry.queue_id),
    })
}

/// The entries read so far; empty while HEOS reports no player of the receiver.
pub fn shown_queue(model: &DeviceModel) -> &[QueueEntry] {
    model
        .state
        .playback
        .as_ref()
        .map_or(&[], |playback| playback.queue.as_slice())
}

/// The queue as last read without only a further page appended; a menu over the whole queue
/// answers for this one (see `HeosPlayback::queue_content_revision`).
pub fn queue_content_revision(model: &DeviceModel) -> u64 {
    model
        .state
        .playback
        .as_ref()
        .map_or(0, |playback| playback.queue_content_revision)
}

/// Whether every qid of `before` still names the same entry in `after`: a read that only
/// appended entries keeps them, any other change may have moved them.
pub fn keeps_order(before: &[QueueEntry], after: &[QueueEntry]) -> bool {
    after.starts_with(before)
}

fn playing_queue_id(model: &DeviceModel) -> Option<i64> {
    denon_core::playing_queue_id(model.state.media.as_ref()?)
}

/// "1 title", "12 titles".
pub fn queue_titles(language: Language, count: usize) -> String {
    let noun = if count == SINGLE {
        Text::QueueTitle
    } else {
        Text::QueueTitles
    };
    format!("{count} {}", tr(language, noun))
}

#[cfg(test)]
mod tests {
    use denon_core::{
        ConnectionState, HeosPlayback, MediaKind, NowPlaying, QueueEntry, ReceiverState, Snapshot,
    };

    use super::*;
    use crate::text::Language;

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
        let state = ReceiverState {
            media,
            playback: Some(HeosPlayback {
                queue_count: queue.len(),
                queue_complete: true,
                queue,
                ..HeosPlayback::default()
            }),
            ..ReceiverState::default()
        };
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: None,
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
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
    fn a_refused_page_offers_no_more_loading() {
        let mut model = model(vec![entry(1, Some("Song"), None, None)], None);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.queue_count = 80;
            playback.queue_complete = false;
        }
        assert!(queue_view(&model).expect("view").can_load_more);
        let action = crate::model::action::Action::ExtendQueue;
        let origin = crate::model::action::Origin::Click;
        let crate::model::action::Outcome::ExtendQueue { request } =
            model.submit(&action, origin, 0.0, "12:00:00", false)
        else {
            panic!("a page load");
        };
        model.on_queue_result(
            request,
            Err(denon_core::Error::DeviceReported("no".to_owned())),
        );
        assert!(!queue_view(&model).expect("view").can_load_more);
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

    /// Every row of the first page came without its qid and was left out.
    #[test]
    fn a_queue_without_usable_rows_so_far_is_unread_once_the_next_page_is_refused() {
        let mut model = model(Vec::new(), None);
        if let Some(playback) = model.state.playback.as_mut() {
            playback.queue_count = 80;
            playback.queue_complete = false;
        }
        let view = queue_view(&model).expect("view");
        assert_eq!((view.can_load_more, view.unread), (true, false));
        let action = crate::model::action::Action::ExtendQueue;
        let origin = crate::model::action::Origin::Click;
        let crate::model::action::Outcome::ExtendQueue { request } =
            model.submit(&action, origin, 0.0, "12:00:00", false)
        else {
            panic!("a page load");
        };
        let refused = denon_core::Error::DeviceReported("no".to_owned());
        model.on_queue_result(request, Err(refused));
        let view = queue_view(&model).expect("view");
        assert_eq!((view.can_load_more, view.unread), (false, true));
    }
}
