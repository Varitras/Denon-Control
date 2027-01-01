//! The level of each speaker that plays, in the order front, surround, height.

use denon_core::{Channel, ChannelPresence, KnownChannel, Snapshot, takes_channel_levels};

use crate::settings::general_block;
use crate::types::{BlockReason, LevelView};
use crate::view::speaker_level;

/// The level of one speaker besides the subwoofers; moved with `Session::step_channel_level`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ChannelLevelView {
    /// The receiver's letters, as in `GridCellView::label`.
    pub channel: String,
    /// Takes steps of `LevelView::step` only, also while its `value` is `None`: most receivers tell it only after one.
    pub level: LevelView,
}

const SUBWOOFERS: [KnownChannel; 4] = [
    KnownChannel::Subwoofer,
    KnownChannel::Subwoofer2,
    KnownChannel::Subwoofer3,
    KnownChannel::Subwoofer4,
];

/// The speakers playing now: a level told in another sound mode may belong to one that does not.
/// Without the grid those with a told level, and the center.
fn playing_channels(snapshot: &Snapshot) -> Vec<KnownChannel> {
    let state = &snapshot.state;
    let plays = |channel: &KnownChannel| match &state.speaker_map {
        Some(map) => map
            .active_speakers
            .iter()
            .any(|cell| cell.label == channel.token() && cell.presence == ChannelPresence::Active),
        None => {
            let levels = &state.audio.channel_volumes;
            *channel == KnownChannel::Center || levels.contains_key(&Channel::Known(*channel))
        }
    };
    let channels = KnownChannel::ALL.iter().copied();
    channels
        .filter(|channel| !SUBWOOFERS.contains(channel) && plays(channel))
        .collect()
}

pub(crate) fn channel_levels(snapshot: &Snapshot) -> Vec<ChannelLevelView> {
    let state = &snapshot.state;
    let dirac = (!takes_channel_levels(state)).then_some(BlockReason::DiracOn);
    let block = general_block(snapshot).or(dirac);
    let view = |channel: KnownChannel| {
        let told = state.audio.channel_volumes.get(&Channel::Known(channel));
        ChannelLevelView {
            channel: channel.token().to_owned(),
            level: speaker_level(told.map(|level| level.decibels()), block),
        }
    };
    playing_channels(snapshot).into_iter().map(view).collect()
}

/// The speaker listed as `name`.
pub(crate) fn listed_channel(snapshot: &Snapshot, name: &str) -> Option<KnownChannel> {
    let mut channels = playing_channels(snapshot).into_iter();
    channels.find(|channel| channel.token() == name)
}

#[cfg(test)]
mod tests;
