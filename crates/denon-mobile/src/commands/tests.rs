use std::time::Duration;

use denon_core::SimulatorProfile::{X3600h, X3800h};

use super::*;
use crate::test_bench::{Bench, LIVING_ROOM};
use crate::types::{BlockReason, DiracActive, PlayingState, ReceiverView, RoomCorrection};

fn link(bench: &Bench) -> Link {
    bench.engine.link().unwrap()
}

fn refused(reason: RefusalReason) -> CommandOutcome {
    CommandOutcome::refused(reason)
}

/// Long enough to read a zone anew.
const REREAD: Duration = Duration::from_secs(5);

/// The report that shows what was set.
async fn told(bench: &Bench, wanted: impl Fn(&ReceiverView) -> bool) {
    bench.listener.wait_for(wanted).await;
}

#[test]
fn values_land_on_the_nearest_step() {
    assert_eq!(on_step(-24.3, 0.5), Some(-24.5));
    assert_eq!(on_step(-24.4, 1.0), Some(-24.0));
    assert_eq!(on_step(f32::NAN, 0.5), None);
    assert_eq!(on_step(f32::INFINITY, 0.5), None);
    let zero = on_step(-0.1, 0.5).unwrap();
    assert!(zero == 0.0 && zero.is_sign_positive());
}

#[test]
fn the_two_volume_scales_fit_together() {
    assert_eq!(absolute_volume(minimum_volume()), 0.0);
    assert_eq!(absolute_volume(quiet_limit()), 80.0);
}

#[tokio::test(start_paused = true)]
async fn volume_and_mute_are_confirmed_and_told() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let set = link.set_volume(Zone::Main, -40.6).await;
    assert_eq!(set, CommandOutcome::Confirmed);
    told(&bench, |view| view.main.volume == Some(-40.5)).await;
    let again = link.set_volume(Zone::Main, -40.5).await;
    assert_eq!(again, CommandOutcome::AlreadySet);
    let step = link.step_volume(Zone::Main, true).await;
    assert_eq!(step, CommandOutcome::Confirmed);
    told(&bench, |view| view.main.volume == Some(-40.0)).await;
    let (zone, muted) = (Zone::Main, true);
    let mute = link.send(Command::Mute { zone, muted }).await;
    assert_eq!(mute, CommandOutcome::Confirmed);
    told(&bench, |view| view.main.muted == Some(true)).await;
    let nothing = link.set_volume(Zone::Main, f32::NAN).await;
    assert_eq!(nothing, refused(RefusalReason::OutOfRange));
}

#[tokio::test(start_paused = true)]
async fn the_volume_can_be_set_before_everything_is_read() {
    let bench = Bench::new(X3800h).await;
    bench.open(LIVING_ROOM, &bench.listener).await;
    let link = link(&bench);
    let too_early = link.set_volume(Zone::Main, -40.0).await;
    assert_eq!(too_early, CommandOutcome::NotConnected);
    let view = bench.listener.wait_for(|view| view.main.takes_commands);
    assert_eq!(view.await.connection, crate::Connection::Reading);
    let set = link.set_volume(Zone::Main, -40.0).await;
    assert_eq!(set, CommandOutcome::Confirmed);
    let category = link.select_category(SoundCategory::Music).await;
    assert_eq!(category, CommandOutcome::NotConnected);
}

#[tokio::test(start_paused = true)]
async fn loud_volumes_need_the_permission_until_the_connection_changes() {
    let bench = Bench::online(X3800h).await;
    let loud = |bench: &Bench| {
        let link = link(bench);
        async move { link.set_volume(Zone::Main, 2.0).await }
    };
    assert_eq!(loud(&bench).await, CommandOutcome::NeedsLoud);
    link(&bench).set_volume(Zone::Main, 0.0).await;
    let step = link(&bench).step_volume(Zone::Main, true).await;
    assert_eq!(step, CommandOutcome::NeedsLoud);
    assert_eq!(bench.sent("MVUP"), 0);
    bench.engine.is_loud_allowed.store(true, Ordering::SeqCst);
    assert_eq!(loud(&bench).await, CommandOutcome::Confirmed);
    bench.open(LIVING_ROOM, &bench.listener).await;
    let takes = |view: &ReceiverView| view.session == 2 && view.main.takes_commands;
    told(&bench, takes).await;
    link(&bench).set_volume(Zone::Main, -30.0).await;
    assert_eq!(loud(&bench).await, CommandOutcome::NeedsLoud);
}

#[tokio::test(start_paused = true)]
async fn a_drag_is_paced_and_ends_on_its_last_value() {
    let bench = Bench::online(X3800h).await;
    let before = bench.receiver.sent_lines().len();
    let mut drags = Vec::new();
    for step in 1_u8..=40 {
        let link = link(&bench);
        let decibels = -60.0 + f32::from(step) * 0.5;
        drags.push(tokio::spawn(async move {
            link.drag_volume(Zone::Main, decibels).await
        }));
        tokio::time::sleep(std::time::Duration::from_millis(16)).await;
    }
    let mut outcomes = Vec::new();
    for drag in drags {
        outcomes.push(drag.await.unwrap());
    }
    assert_eq!(outcomes.last(), Some(&CommandOutcome::Confirmed));
    assert!(outcomes.contains(&CommandOutcome::Superseded));
    told(&bench, |view| view.main.volume == Some(-40.0)).await;
    let lines = bench.receiver.sent_lines();
    let volumes = lines[before..]
        .iter()
        .filter(|(_, line)| line.starts_with("MV"));
    let count = volumes.count();
    assert!(count <= 8, "{count} volumes in 640 ms");
    assert_eq!(bench.receiver.lost_commands(), 0);
}

#[tokio::test(start_paused = true)]
async fn a_drag_past_the_limit_keeps_the_value_before_it() {
    let bench = Bench::online(X3800h).await;
    let drag = |decibels| {
        let link = link(&bench);
        tokio::spawn(async move { link.drag_volume(Zone::Main, decibels).await })
    };
    let first = drag(-2.0);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    let last_quiet = drag(-0.5);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    assert_eq!(drag(0.5).await.unwrap(), CommandOutcome::NeedsLoud);
    first.await.unwrap();
    assert_eq!(last_quiet.await.unwrap(), CommandOutcome::Confirmed);
    told(&bench, |view| view.main.volume == Some(-0.5)).await;
}

#[tokio::test(start_paused = true)]
async fn switching_off_drops_the_volume_that_still_waits() {
    let bench = Bench::online(X3800h).await;
    let drag = |decibels| {
        let link = link(&bench);
        tokio::spawn(async move { link.drag_volume(Zone::Main, decibels).await })
    };
    let first = drag(-41.0);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    let waiting = drag(-42.0);
    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    let off = link(&bench).set_power(Zone::Main, false).await;
    assert_eq!(off, CommandOutcome::Confirmed);
    first.await.unwrap();
    assert_eq!(waiting.await.unwrap(), CommandOutcome::Superseded);
    told(&bench, |view| view.main.power == Some(false)).await;
}

#[tokio::test(start_paused = true)]
async fn a_source_goes_only_where_it_is_taken() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let select = link.select_source(Zone::Main, "BD").await;
    assert_eq!(select, CommandOutcome::Confirmed);
    let is_disc = |view: &ReceiverView| {
        let source = view.main.source.as_ref();
        source.is_some_and(|source| source.kind == crate::SourceKind::Disc)
    };
    told(&bench, is_disc).await;
    let unsupported = refused(RefusalReason::NotSupported);
    assert_eq!(link.select_source(Zone::Main, "GAME").await, unsupported);
    assert_eq!(link.select_source(Zone::Main, "SOURCE").await, unsupported);
    assert_eq!(link.select_source(Zone::Zone2, "TV").await, unsupported);
}

/// `Z2<source>` would switch the zone on.
#[tokio::test(start_paused = true)]
async fn zone_2_takes_a_source_only_while_it_is_on() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    if bench.view().zone2.unwrap().power == Some(true) {
        link.set_power(Zone::Zone2, false).await;
        told(&bench, |view| {
            view.zone2.as_ref().unwrap().power == Some(false)
        })
        .await;
    }
    let zone2_off = refused(RefusalReason::Zone2Off);
    assert_eq!(link.select_source(Zone::Zone2, "CD").await, zone2_off);
    assert_eq!(link.quick_select(Zone::Zone2, 1).await, zone2_off);
    for minutes in [Some(30), None] {
        assert_eq!(link.set_sleep(Zone::Zone2, minutes).await, zone2_off);
    }
    let on = link.set_power(Zone::Zone2, true).await;
    assert_eq!(on, CommandOutcome::Confirmed);
    let select = link.select_source(Zone::Zone2, "CD").await;
    assert_eq!(select, CommandOutcome::Confirmed);
}

#[tokio::test(start_paused = true)]
async fn zone_2_confirms_a_volume_step() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    link.set_power(Zone::Zone2, true).await;
    // Switched on, the zone may take another volume, so it is read anew first.
    tokio::time::sleep(REREAD).await;
    let volume = |view: &ReceiverView| view.zone2.as_ref().unwrap().volume;
    let before = volume(&bench.view()).unwrap();
    let step = link.step_volume(Zone::Zone2, true).await;
    assert_eq!(step, CommandOutcome::Confirmed);
    told(&bench, |view| volume(view) == Some(before + 1.0)).await;
}

#[tokio::test(start_paused = true)]
async fn the_sleep_timer_is_set_and_ended() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let sleep = |minutes| {
        let zone = Zone::Main;
        link.send(Command::Sleep { zone, minutes })
    };
    let set = bench.answering("SLP030", "SLP030", sleep(Some(30))).await;
    assert_eq!(set, CommandOutcome::Confirmed);
    let runs = crate::SleepView::Minutes { minutes: 30 };
    told(&bench, |view| view.main.sleep == runs).await;
    let ended = bench.answering("SLPOFF", "SLPOFF", sleep(None)).await;
    assert_eq!(ended, CommandOutcome::Confirmed);
    told(&bench, |view| view.main.sleep == crate::SleepView::Off).await;
    let too_long = refused(RefusalReason::OutOfRange);
    assert_eq!(sleep(Some(500)).await, too_long);
}

#[tokio::test(start_paused = true)]
async fn sound_modes_are_chosen_from_the_receivers_menu() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let movie = Some(SoundCategory::Movie);
    let select = link.select_mode(movie, "Stereo").await;
    assert_eq!(select, CommandOutcome::Confirmed);
    let is_stereo = |view: &ReceiverView| {
        let mut menu = view.sound.menu.iter();
        menu.any(|it| it.active && it.name == "Stereo")
    };
    told(&bench, is_stereo).await;
    let active = bench.view().sound.menu.into_iter().find(|it| it.active);
    let active = active.unwrap();
    let again = link.select_mode(active.category, &active.name).await;
    assert_eq!(again, CommandOutcome::AlreadySet);
    let unknown = link.select_mode(movie, "Concert").await;
    assert_eq!(unknown, refused(RefusalReason::SoundModeNotReached));
    let category = link.select_category(SoundCategory::Game).await;
    assert_eq!(category, CommandOutcome::Confirmed);
    let is_game = |view: &ReceiverView| view.sound.category == Some(SoundCategory::Game);
    told(&bench, is_game).await;
}

#[tokio::test(start_paused = true)]
async fn a_menu_older_than_the_mode_confirms_nothing() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let before = bench.view().sound;
    let active = before.menu.into_iter().find(|it| it.active).unwrap();
    bench.receiver.inject_line("MSSTEREO");
    told(&bench, |view| view.sound.mode.as_deref() == Some("STEREO")).await;
    let lines = bench.receiver.sent_lines().len();
    bench.receiver.set_answering(false);
    let category = link.select_category(before.category.unwrap()).await;
    assert_eq!(category, CommandOutcome::NotConfirmed);
    let mode = link.select_mode(active.category, &active.name).await;
    assert_ne!(mode, CommandOutcome::AlreadySet);
    assert!(!bench.sets_since(lines).is_empty());
}

#[tokio::test(start_paused = true)]
async fn dirac_slots_are_switched_and_block_the_speaker_levels() {
    let bench = Bench::online(X3800h).await;
    bench.receiver.set_dirac_filters_valid(true);
    // The setup of the recording has no center speaker.
    let link = link(&bench);
    let step = link.step_channel_level("C", true).await;
    assert_eq!(step, refused(RefusalReason::NotSupported));
    let with_center = "OPINFASP 22222200000000000000000000000000";
    bench.receiver.inject_line(with_center);
    told(&bench, |view| {
        view.signal.channels_out == crate::Reading::value("5.1")
    })
    .await;
    let on = refused(RefusalReason::Blocked {
        block: BlockReason::DiracOn,
    });
    assert_eq!(link.step_channel_level("C", true).await, on);
    let off = link.select_dirac_slot(None).await;
    assert_eq!(off, CommandOutcome::Confirmed);
    let is_off = |view: &ReceiverView| {
        let off = DiracActive::Off;
        matches!(&view.sound.room, RoomCorrection::Dirac { active, .. } if *active == off)
    };
    told(&bench, is_off).await;
    let step = link.step_channel_level("C", true);
    let step = bench.answering("CVC UP", "CVC 505", step).await;
    assert_eq!(step, CommandOutcome::Confirmed);
    told(&bench, |view| {
        let center = view.sound.channels.iter().find(|row| row.channel == "C");
        center.is_some_and(|row| row.level.value == Some(0.5))
    })
    .await;
}

#[tokio::test(start_paused = true)]
async fn levels_are_set_when_nothing_blocks_them() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    let blocked = refused(RefusalReason::Blocked {
        block: BlockReason::ToneControlOff,
    });
    assert_eq!(link.set_level(LevelControl::Bass, 2.0).await, blocked);
    let tone = link.send(Command::ToneControl(true));
    let tone = bench
        .answering("PSTONE CTRL ON", "PSTONE CTRL ON", tone)
        .await;
    assert_eq!(tone, CommandOutcome::Confirmed);
    told(&bench, |view| view.sound.bass.block.is_none()).await;
    let bass = link.set_level(LevelControl::Bass, 5.6);
    let bass = bench.answering("PSBAS 56", "PSBAS 56", bass).await;
    assert_eq!(bass, CommandOutcome::Confirmed);
    told(&bench, |view| view.sound.bass.value == Some(6.0)).await;
    let too_far = link.set_level(LevelControl::Bass, 6.5).await;
    assert_eq!(too_far, refused(RefusalReason::OutOfRange));
    let second = LevelControl::Subwoofer { number: 2 };
    let step = link.set_level(second, 0.5);
    let step = bench.answering("PSSWL2 505", "PSSWL2 505", step).await;
    assert_eq!(step, CommandOutcome::Confirmed);
    told(&bench, |view| view.sound.subwoofers[1].value == Some(0.5)).await;
    let third = LevelControl::Subwoofer { number: 3 };
    let missing = link.set_level(third, 0.5).await;
    assert_eq!(missing, refused(RefusalReason::NotSupported));
}

#[tokio::test(start_paused = true)]
async fn the_older_model_shows_audyssey_and_offers_no_dirac() {
    let bench = Bench::online(X3600h).await;
    let view = bench.view();
    let is_audyssey = matches!(view.sound.room, RoomCorrection::Audyssey { .. });
    assert!(is_audyssey && !view.has_dirac, "{:?}", view.sound.room);
    assert!(!view.sound.menu.is_empty(), "the modes it takes by name");
    let slot = link(&bench).select_dirac_slot(Some(1)).await;
    assert_eq!(slot, refused(RefusalReason::NotSupported));
}

#[tokio::test(start_paused = true)]
async fn the_player_answers_only_on_its_own_source() {
    let bench = Bench::online(X3800h).await;
    let play = |bench: &Bench, task: PlaybackTask| {
        let handle = link(bench).handle;
        async move {
            match handle.control_playback(task.into()).await {
                Ok(()) => CommandOutcome::Confirmed,
                Err(error) => error.into(),
            }
        }
    };
    let elsewhere = play(&bench, PlaybackTask::Pause).await;
    assert_eq!(elsewhere, refused(RefusalReason::NotStreaming));
    let songs: Vec<String> = (1..=70).map(|number| format!("Song {number}")).collect();
    let songs: Vec<&str> = songs.iter().map(String::as_str).collect();
    bench.receiver.set_heos_queue(&songs);
    link(&bench).select_source(Zone::Main, "NET").await;
    let is_listed = |view: &ReceiverView| {
        let playing = view.playing.as_ref();
        playing.is_some_and(|playing| playing.queue.len() == 50 && !playing.queue_complete)
    };
    told(&bench, is_listed).await;
    let more = link(&bench).load_more_queue().await;
    assert_eq!(more, CommandOutcome::Confirmed);
    let is_whole = |view: &ReceiverView| {
        let playing = view.playing.as_ref();
        playing.is_some_and(|playing| playing.queue.len() == 70 && playing.queue_complete)
    };
    told(&bench, is_whole).await;
    let nothing_left = link(&bench).load_more_queue().await;
    assert_eq!(nothing_left, CommandOutcome::AlreadySet);
    let paused = play(&bench, PlaybackTask::Pause).await;
    assert_eq!(paused, CommandOutcome::Confirmed);
    let is_paused = |view: &ReceiverView| {
        let playing = view.playing.as_ref();
        playing.is_some_and(|playing| playing.state == PlayingState::Paused)
    };
    told(&bench, is_paused).await;
}

#[tokio::test(start_paused = true)]
async fn every_key_of_the_remote_control_sends_its_own_line() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    for (key, line) in [
        (RemoteKey::Up, "MNCUP"),
        (RemoteKey::Down, "MNCDN"),
        (RemoteKey::Left, "MNCLT"),
        (RemoteKey::Right, "MNCRT"),
        (RemoteKey::Enter, "MNENT"),
        (RemoteKey::Back, "MNRTN"),
        (RemoteKey::Options, "MNOPT"),
        (RemoteKey::Info, "MNINF"),
        (RemoteKey::ChannelLevel, "MNCHL"),
    ] {
        let outcome = link.press_key(Command::MenuKey(key.into())).await;
        assert_eq!(outcome, CommandOutcome::Confirmed, "{key:?}");
        bench.wait_for_line(line, 1).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_setup_menu_is_opened_and_closed() {
    let bench = Bench::online(X3800h).await;
    let link = link(&bench);
    for open in [true, false] {
        let outcome = link.press_key(Command::OnScreenMenu { open }).await;
        assert_eq!(outcome, CommandOutcome::Confirmed);
        told(&bench, |view| view.menu_open == Some(open)).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_remote_control_needs_the_main_zone_on_and_a_connection() {
    let bench = Bench::new(X3800h).await;
    bench.open(LIVING_ROOM, &bench.listener).await;
    let link = link(&bench);
    let (key, menu) = (
        Command::MenuKey(MenuKey::Enter),
        Command::OnScreenMenu { open: true },
    );
    for command in [&key, &menu] {
        let too_early = link.press_key(command.clone()).await;
        assert_eq!(too_early, CommandOutcome::NotConnected);
    }
    bench.listener.wait_for(crate::test_bench::is_online).await;
    link.set_power(Zone::Main, false).await;
    told(&bench, |view| view.main.power == Some(false)).await;
    for command in [&key, &menu] {
        let in_standby = link.press_key(command.clone()).await;
        assert_eq!(in_standby, refused(RefusalReason::MainZoneOff));
    }
    assert_eq!((bench.sent("MNENT"), bench.sent("MNMEN ON")), (0, 0));
}
