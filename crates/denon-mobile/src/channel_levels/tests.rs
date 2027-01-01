use denon_core::SimulatorProfile::{X3600h, X3800h};
use denon_core::{ChannelCell, ChannelLevel, ReceiverState, SpeakerMap};

use super::*;
use crate::outcome::{CommandOutcome, RefusalReason};
use crate::test_bench::Bench;
use crate::types::ReceiverView;

fn snapshot_with(change: impl FnOnce(&mut ReceiverState)) -> Snapshot {
    let mut state = ReceiverState::default();
    change(&mut state);
    Snapshot {
        connection: denon_core::ConnectionState::Online,
        state,
        capabilities: None,
        speaker_map_expected: false,
        details_expected: false,
        hdmi_read: denon_core::HdmiRead::default(),
        dirac_slot_awaited: false,
    }
}

fn tell(state: &mut ReceiverState, channel: KnownChannel, decibels: f32) {
    let level = ChannelLevel::from_decibels(decibels).unwrap();
    state
        .audio
        .channel_volumes
        .insert(Channel::Known(channel), level);
}

fn map(playing: &[&'static str], idle: &[&'static str]) -> SpeakerMap {
    let cell = |presence| {
        move |label: &&'static str| ChannelCell {
            label,
            index: 0,
            row: 0,
            column: 0,
            presence,
        }
    };
    let playing = playing.iter().map(cell(ChannelPresence::Active));
    let idle = idle.iter().map(cell(ChannelPresence::Inactive));
    SpeakerMap {
        input_signal: Vec::new(),
        active_speakers: playing.chain(idle).collect(),
        skipped_entries: 0,
    }
}

fn rows(snapshot: &Snapshot) -> Vec<(String, Option<f32>)> {
    let levels = channel_levels(snapshot).into_iter();
    levels.map(|row| (row.channel, row.level.value)).collect()
}

fn row(channel: &str, value: Option<f32>) -> (String, Option<f32>) {
    (channel.to_owned(), value)
}

/// The receiver tells the levels only after a step, and without a row there is no step.
#[test]
fn speakers_that_play_are_listed_before_their_level_is_told() {
    let snapshot = snapshot_with(|state| {
        state.speaker_map = Some(map(&["TFL", "SW", "FL", "C", "FR"], &["SL", "SR"]));
        tell(state, KnownChannel::Center, 1.5);
        tell(state, KnownChannel::Subwoofer, 2.0);
    });
    let expected = [
        row("FL", None),
        row("FR", None),
        row("C", Some(1.5)),
        row("TFL", None),
    ];
    assert_eq!(rows(&snapshot), expected);
    for row in channel_levels(&snapshot) {
        assert!(row.level.steps_only && row.level.block.is_none());
    }
}

/// The core keeps the level of a speaker that played in the mode before.
#[test]
fn a_speaker_that_stopped_playing_is_not_listed() {
    let snapshot = snapshot_with(|state| {
        state.speaker_map = Some(map(&["FL", "FR"], &["C"]));
        for channel in [KnownChannel::FrontLeft, KnownChannel::Center] {
            tell(state, channel, 0.0);
        }
    });
    assert_eq!(rows(&snapshot), [row("FL", Some(0.0)), row("FR", None)]);
}

#[test]
fn without_the_grid_the_told_levels_and_the_center_are_listed() {
    let snapshot = snapshot_with(|state| {
        for channel in [KnownChannel::FrontLeft, KnownChannel::Subwoofer2] {
            tell(state, channel, -1.0);
        }
    });
    assert_eq!(rows(&snapshot), [row("FL", Some(-1.0)), row("C", None)]);
}

#[test]
fn levels_stand_still_with_dirac_in_standby_and_offline() {
    let block = |connection, power, slot| {
        let mut snapshot = snapshot_with(|state| {
            state.main.power = Some(power);
            state.audio.dirac_active_slot = Some(slot);
        });
        snapshot.connection = connection;
        channel_levels(&snapshot)[0].level.block
    };
    use denon_core::ConnectionState::{Connecting, Online};
    assert_eq!(block(Online, true, None), None);
    assert_eq!(block(Online, true, Some(1)), Some(BlockReason::DiracOn));
    let off = Some(BlockReason::MainZoneOff);
    assert_eq!(block(Online, false, Some(1)), off);
    assert_eq!(block(Connecting, false, None), Some(BlockReason::Offline));
}

fn level(view: &ReceiverView, channel: &str) -> Option<f32> {
    let mut rows = view.sound.channels.iter();
    rows.find(|row| row.channel == channel)?.level.value
}

#[tokio::test(start_paused = true)]
async fn a_channel_level_is_stepped_by_half_a_decibel() {
    for profile in [X3800h, X3600h] {
        let bench = Bench::online(profile).await;
        let link = bench.engine.link().unwrap();
        if bench.view().has_dirac {
            link.select_dirac_slot(None).await;
        }
        let listed = |view: &ReceiverView| {
            let rows = &view.sound.channels;
            rows.iter()
                .any(|row| row.channel == "FL" && row.level.block.is_none())
        };
        bench.listener.wait_for(listed).await;
        for (up, expected) in [(true, 0.5), (true, 1.0), (false, 0.5)] {
            let step = link.step_channel_level("FL", up).await;
            assert_eq!(step, CommandOutcome::Confirmed, "{profile:?}");
            let is_told = |view: &ReceiverView| level(view, "FL") == Some(expected);
            bench.listener.wait_for(is_told).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_step_that_cannot_be_taken_is_not_sent() {
    let bench = Bench::online(X3800h).await;
    let link = bench.engine.link().unwrap();
    let before = bench.receiver.sent_lines().len();
    let with_dirac = link.step_channel_level("FL", true).await;
    assert_eq!(with_dirac, CommandOutcome::blocked(BlockReason::DiracOn));
    for unknown in ["SW", "XX", ""] {
        let refused = link.step_channel_level(unknown, true).await;
        let unsupported = CommandOutcome::refused(RefusalReason::NotSupported);
        assert_eq!(refused, unsupported, "{unknown}");
    }
    assert_eq!(bench.sets_since(before), [""; 0]);
}
