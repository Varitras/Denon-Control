//! Editing the queue of the receiver's HEOS player (HEOS CLI specification; measured on
//! 2026-12-06: qids are positions and are renumbered after every move or remove, and a moved
//! entry ends at position `dqid` in both directions).

use crate::heos::PLAYER_ID_KEY;
use crate::heos_library::escape;

pub const PLAY_QUEUE_COMMAND: &str = "player/play_queue";
pub const REMOVE_FROM_QUEUE_COMMAND: &str = "player/remove_from_queue";
pub const MOVE_QUEUE_ITEM_COMMAND: &str = "player/move_queue_item";
pub const CLEAR_QUEUE_COMMAND: &str = "player/clear_queue";
pub const SAVE_QUEUE_COMMAND: &str = "player/save_queue";

const QUEUE_ID_KEY: &str = "qid";
const SOURCE_QUEUE_ID_KEY: &str = "sqid";
const DESTINATION_QUEUE_ID_KEY: &str = "dqid";
const NAME_KEY: &str = "name";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueCommand {
    Play {
        queue_id: i64,
    },
    Remove {
        queue_id: i64,
    },
    /// The entry ends at position `to`.
    Move {
        queue_id: i64,
        to: i64,
    },
    Clear,
    /// Saving under a name that exists adds a second playlist of that name (measured).
    Save {
        name: String,
    },
}

impl QueueCommand {
    /// qids are places in the queue, so these commands address whatever entry is there now.
    pub fn names_a_position(&self) -> bool {
        matches!(
            self,
            Self::Play { .. } | Self::Remove { .. } | Self::Move { .. }
        )
    }

    /// The HEOS command after `heos://`, naming `player_id`.
    pub fn request(&self, player_id: i64) -> String {
        let player = format!("{PLAYER_ID_KEY}={player_id}");
        match self {
            Self::Play { queue_id } => {
                format!("{PLAY_QUEUE_COMMAND}?{player}&{QUEUE_ID_KEY}={queue_id}")
            }
            Self::Remove { queue_id } => {
                format!("{REMOVE_FROM_QUEUE_COMMAND}?{player}&{QUEUE_ID_KEY}={queue_id}")
            }
            Self::Move { queue_id, to } => format!(
                "{MOVE_QUEUE_ITEM_COMMAND}?{player}&{SOURCE_QUEUE_ID_KEY}={queue_id}&{DESTINATION_QUEUE_ID_KEY}={to}"
            ),
            Self::Clear => format!("{CLEAR_QUEUE_COMMAND}?{player}"),
            Self::Save { name } => {
                format!("{SAVE_QUEUE_COMMAND}?{player}&{NAME_KEY}={}", escape(name))
            }
        }
    }
}
