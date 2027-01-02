//! The queue of the player: what can be done with each entry, and the edits.

use denon_core::{
    HeosPlayback, QueueCommand, ReceiverState, move_to_end, move_to_place, play_next,
    playing_queue_id,
};

use crate::commands::Link;
use crate::outcome::{CommandOutcome, RefusalReason};
use crate::session::Session;
use crate::types::QueueItem;

/// What can be done to the queue; `id` is a `QueueItem::id`. Needs the main zone to play the
/// streaming module.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum QueueEdit {
    Play {
        id: i64,
    },
    /// The title that plays can be removed, too; HEOS decides what plays then.
    Remove {
        id: i64,
    },
    /// Behind the title that plays, see `QueueItem::can_play_next`.
    PlayNext {
        id: i64,
    },
    /// Behind the last entry of the whole queue, also while only a part of it is read.
    MoveToEnd {
        id: i64,
    },
    /// To the place the entry `to` has now.
    Move {
        id: i64,
        to: i64,
    },
    Clear,
    /// As a playlist of the HEOS account; HEOS makes a second one when the name is taken.
    Save {
        name: String,
    },
}

#[uniffi::export]
impl Session {
    /// Changes the queue or plays an entry of it. `revision` is the `PlayingView::queue_revision`
    /// the edit was made on: on any other queue, or a stale one, this ends as `ListChanged` and
    /// nothing is sent. `AlreadySet` means that the entry is there already.
    pub async fn edit_queue(&self, revision: u64, edit: QueueEdit) -> CommandOutcome {
        self.command(move |link| async move { link.edit_queue(revision, edit).await })
            .await
    }
}

impl Link {
    pub(crate) async fn edit_queue(&self, revision: u64, edit: QueueEdit) -> CommandOutcome {
        let state = self.handle.snapshot().state;
        let Some(playback) = &state.playback else {
            return CommandOutcome::refused(RefusalReason::NotStreaming);
        };
        // The core looks again when it sends; here it is for the places counted from this queue.
        if playback.queue_stale || playback.queue_content_revision != revision {
            return CommandOutcome::refused(RefusalReason::ListChanged);
        }
        let command = match queue_command(&state, playback, edit) {
            Ok(Some(command)) => command,
            Ok(None) => return CommandOutcome::AlreadySet,
            Err(reason) => return CommandOutcome::refused(reason),
        };
        match self.handle.control_queue(command, Some(revision)).await {
            Ok(_) => CommandOutcome::Confirmed,
            Err(error) => error.into(),
        }
    }
}

/// `None` for an entry that is there already.
fn queue_command(
    state: &ReceiverState,
    playback: &HeosPlayback,
    edit: QueueEdit,
) -> Result<Option<QueueCommand>, RefusalReason> {
    let command = match edit {
        QueueEdit::Play { id } => QueueCommand::Play { queue_id: id },
        QueueEdit::Remove { id } => QueueCommand::Remove { queue_id: id },
        QueueEdit::Clear => QueueCommand::Clear,
        QueueEdit::Save { name } => QueueCommand::Save { name },
        QueueEdit::PlayNext { id } => {
            let playing = current_entry(state).ok_or(RefusalReason::ValueUnknown)?;
            return Ok(play_next(id, Some(playing)));
        }
        QueueEdit::MoveToEnd { id } => return Ok(move_to_end(id, playback.queue_count)),
        QueueEdit::Move { id, to } => {
            let is_a_place =
                usize::try_from(to).is_ok_and(|place| (1..=playback.queue_count).contains(&place));
            if !is_a_place {
                return Err(RefusalReason::OutOfRange);
            }
            return Ok(move_to_place(id, to));
        }
    };
    Ok(Some(command))
}

fn current_entry(state: &ReceiverState) -> Option<i64> {
    state.media.as_ref().and_then(playing_queue_id)
}

/// What was read of the queue, with what can be done with each entry.
pub(crate) fn queue_items(state: &ReceiverState, playback: &HeosPlayback) -> Vec<QueueItem> {
    let current = current_entry(state);
    let items = playback.queue.iter().map(|entry| QueueItem {
        id: entry.queue_id,
        title: entry.song.clone(),
        artist: entry.artist.clone(),
        album: entry.album.clone(),
        is_current: current == Some(entry.queue_id),
        can_play_next: play_next(entry.queue_id, current).is_some(),
        can_move_to_end: move_to_end(entry.queue_id, playback.queue_count).is_some(),
    });
    items.collect()
}

#[cfg(test)]
mod tests;
