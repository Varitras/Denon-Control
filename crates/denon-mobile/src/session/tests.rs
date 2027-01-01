use denon_core::SimulatorProfile::X3800h;

use super::*;
use crate::equalizer::CurvesState;
use crate::settings::SettingId;
use crate::test_bench::{BEDROOM, Bench, LIVING_ROOM, Recorder, is_online};
use crate::types::{BlockReason, Connection, Reading, ReceiverView};

const HDR_QUERY: &str = "SSINFSIGHDR ?";

fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

#[tokio::test(start_paused = true)]
async fn the_reports_lead_from_connecting_to_every_value() {
    let bench = Bench::online(X3800h).await;
    let reports = bench.listener.reports();
    assert_eq!(reports[0].1.connection, Connection::Connecting);
    let early =
        |view: &ReceiverView| view.connection == Connection::Reading && view.main.takes_commands;
    assert!(reports.iter().any(|(_, view)| early(view)));
    let view = bench.view();
    assert_eq!(view.session, 1);
    assert_eq!(view.main.volume, Some(-25.0));
    assert_eq!(view.main.source.unwrap().name, "TV Audio");
    assert_eq!(view.signal.channels_in, Reading::value("5.1"));
    assert_eq!(view.signal.resolution.input, Reading::NoSignal);
    assert_eq!(view.televisions.len(), 1);
    assert!(view.has_dirac && view.zone2.is_some());
    assert_eq!(view.history.len(), 1);
}

/// The receiver takes its time to tell its model, and a card on the lock screen need not wait.
#[tokio::test(start_paused = true)]
async fn the_volume_and_its_scale_are_told_before_the_model() {
    let bench = Bench::new(X3800h).await;
    bench
        .receiver
        .delay_device_info(Duration::from_millis(2_500));
    bench.open(LIVING_ROOM, &bench.listener).await;
    let is_scaled = |view: &ReceiverView| view.volume_scale.is_some();
    let view = bench.listener.wait_for(is_scaled).await;
    assert_eq!((view.connection, view.model), (Connection::Reading, None));
    let has_source = |view: &ReceiverView| view.main.source.is_some();
    let view = bench.listener.wait_for(has_source).await;
    assert!(view.main.takes_commands && view.main.muted.is_some());
    assert_eq!(view.model, None);
}

/// `None` when the receiver has no Dialogue Enhancer.
fn enhancer_block(view: &ReceiverView) -> Option<Option<BlockReason>> {
    let mut settings = view.settings.iter();
    let enhancer = settings.find(|setting| setting.id == SettingId::DialogueEnhancer)?;
    Some(enhancer.block)
}

#[tokio::test(start_paused = true)]
async fn a_control_is_called_missing_only_after_the_receiver_was_asked() {
    let bench = Bench::new(X3800h).await;
    bench.receiver.set_unanswered(&["PSDEH ?"]);
    bench.open(LIVING_ROOM, &bench.listener).await;
    let first = bench.listener.wait_for(is_online).await;
    assert_eq!(enhancer_block(&first), Some(Some(BlockReason::NotReadYet)));
    let asked = |view: &ReceiverView| enhancer_block(view) != Some(Some(BlockReason::NotReadYet));
    let after = bench.listener.wait_for(asked).await;
    assert_eq!(enhancer_block(&after), None);
    assert_eq!(bench.sent("PSDEH ?"), 1);
}

/// A change made for the curves of the connection before must not fit by chance.
#[tokio::test(start_paused = true)]
async fn the_curves_of_a_new_connection_have_a_number_of_their_own() {
    let bench = Bench::online(X3800h).await;
    bench.engine.show_equalizer(true);
    let read = |view: &ReceiverView| {
        let equalizer = view.equalizer.as_ref()?;
        (equalizer.state == CurvesState::Read).then_some(equalizer.reading)
    };
    let is_read = |view: &ReceiverView| read(view).is_some();
    let before = read(&bench.listener.wait_for(is_read).await).unwrap();
    bench.engine.reconnect().await;
    bench.listener.wait_for(|view| !is_read(view)).await;
    let after = read(&bench.listener.wait_for(is_read).await).unwrap();
    assert!(after > before, "{after} after {before}");
}

#[tokio::test(start_paused = true)]
async fn reports_come_at_most_every_50_ms() {
    let bench = Bench::online(X3800h).await;
    for step in 10..60 {
        bench.receiver.inject_line(&format!("MV{step}"));
        tokio::time::sleep(Duration::from_millis(7)).await;
    }
    tokio::time::sleep(seconds(1)).await;
    assert_eq!(
        bench.view().main.volume,
        Some(-21.0),
        "the last one is told"
    );
    let reports = bench.listener.reports();
    for pair in reports.windows(2) {
        let gap = pair[1].0 - pair[0].0;
        assert!(gap >= Duration::from_millis(50), "{gap:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_new_is_no_report() {
    let bench = Bench::online(X3800h).await;
    let before = bench.listener.reports().len();
    tokio::time::sleep(seconds(20)).await;
    assert_eq!(bench.listener.reports().len(), before);
}

#[tokio::test(start_paused = true)]
async fn the_receiver_before_is_not_reported_after_a_switch() {
    let bench = Bench::online(X3800h).await;
    let second = Arc::new(Recorder::default());
    let number = bench.open(BEDROOM, &second).await;
    assert_eq!(number, 2);
    let before = bench.listener.reports().len();
    bench.receiver.inject_line("MV30");
    let view = second.wait_for(is_online).await;
    assert_eq!((view.session, view.main.volume), (2, Some(-50.0)));
    assert_eq!(bench.listener.reports().len(), before);
}

#[tokio::test(start_paused = true)]
async fn a_task_for_the_receiver_before_ends_without_a_connection() {
    let bench = Bench::online(X3800h).await;
    let tasks = bench.engine.tasks().unwrap();
    bench.open(BEDROOM, &bench.listener).await;
    let command = denon_core::Command::Mute {
        zone: denon_core::Zone::Main,
        muted: true,
    };
    let outcome = crate::CommandOutcome::from(tasks.handle.send(command).await);
    assert_eq!(outcome, crate::CommandOutcome::NotConnected);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_receiver_leaves_the_open_one_alone() {
    let bench = Bench::online(X3800h).await;
    let listener: Arc<Recorder> = Arc::default();
    let result = bench.engine.open("Kitchen", listener).await;
    assert_eq!(result, Err(DeviceError::NoSuchDevice));
    bench.receiver.inject_line("MV30");
    let is_told = |view: &ReceiverView| view.main.volume == Some(-50.0);
    bench.listener.wait_for(is_told).await;
}

#[tokio::test(start_paused = true)]
async fn closing_ends_with_one_last_report() {
    let bench = Bench::online(X3800h).await;
    bench.engine.close().await;
    let is_closed = |view: &ReceiverView| view.connection == Connection::Disconnected;
    let last = bench.listener.wait_for(is_closed).await;
    assert_eq!(last.main.volume, Some(-25.0));
    assert!(!last.main.takes_commands);
    let before = bench.listener.reports().len();
    bench.receiver.inject_line("MV30");
    tokio::time::sleep(seconds(5)).await;
    assert_eq!(bench.listener.reports().len(), before);
    assert!(bench.engine.tasks().is_none());
}

/// The last state stays on the screen until the receiver answers over the new network.
#[tokio::test(start_paused = true)]
async fn a_network_change_connects_anew_and_keeps_the_values_meanwhile() {
    let bench = Bench::online(X3800h).await;
    let before = bench.listener.reports().len();
    bench.engine.reconnect().await;
    let reads = |view: &ReceiverView| view.connection == Connection::Reading;
    bench.listener.wait_for(reads).await;
    let reports = bench.listener.reports();
    let connecting: Vec<&ReceiverView> = reports[before..]
        .iter()
        .map(|(_, view)| view)
        .filter(|view| view.connection == Connection::Connecting)
        .collect();
    assert!(!connecting.is_empty());
    for view in connecting {
        assert_eq!(view.main.volume, Some(-25.0));
        assert!(!view.main.takes_commands);
    }
    let view = bench.listener.wait_for(is_online).await;
    assert_eq!((view.session, view.history.len()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_receiver_that_does_not_answer_is_waited_for() {
    let bench = Bench::online(X3800h).await;
    bench.receiver.set_answering(false);
    bench.receiver.drop_connections();
    let waits = |view: &ReceiverView| matches!(view.connection, Connection::Waiting { .. });
    let view = bench.listener.wait_for(waits).await;
    let Connection::Waiting { milliseconds } = view.connection else {
        panic!("{:?}", view.connection);
    };
    assert!((1..=1_000).contains(&milliseconds), "{milliseconds}");
    assert_eq!(view.main.volume, Some(-25.0));
    bench.receiver.set_answering(true);
    bench.listener.wait_for(is_online).await;
}

const DIALOGUE_ENHANCER_QUERY: &str = "PSDEH ?";

/// Nothing a card shows is missing, and nothing else is called missing.
#[tokio::test(start_paused = true)]
async fn details_are_left_out_while_the_app_is_not_on_the_screen() {
    let bench = Bench::new(X3800h).await;
    bench.engine.show_details(false);
    bench.open(LIVING_ROOM, &bench.listener).await;
    bench.listener.wait_for(is_online).await;
    tokio::time::sleep(seconds(20)).await;
    assert_eq!(bench.sent(DIALOGUE_ENHANCER_QUERY), 0);
    let view = bench.view();
    assert!(!view.everything_read);
    assert!(view.signal.channels_out.is_value() && !view.history.is_empty());
    assert_eq!(enhancer_block(&view), Some(Some(BlockReason::NotReadYet)));
    bench.engine.show_details(true);
    let view = bench.listener.wait_for(|view| view.everything_read).await;
    assert_ne!(enhancer_block(&view), Some(Some(BlockReason::NotReadYet)));
    assert_eq!(bench.sent(DIALOGUE_ENHANCER_QUERY), 1);
}

#[tokio::test(start_paused = true)]
async fn the_wish_for_details_outlives_a_network_change_and_another_receiver() {
    let bench = Bench::online(X3800h).await;
    assert!(bench.view().everything_read);
    assert_eq!(bench.sent(DIALOGUE_ENHANCER_QUERY), 1);
    bench.engine.show_details(false);
    let connects = |view: &ReceiverView| view.connection == Connection::Reading;
    bench.engine.reconnect().await;
    bench.listener.wait_for(connects).await;
    bench.listener.wait_for(is_online).await;
    bench.open(BEDROOM, &bench.listener).await;
    bench.listener.wait_for(connects).await;
    bench.listener.wait_for(is_online).await;
    tokio::time::sleep(seconds(20)).await;
    assert_eq!(bench.sent(DIALOGUE_ENHANCER_QUERY), 1);
    bench.engine.show_details(true);
    bench.engine.reconnect().await;
    bench.listener.wait_for(connects).await;
    bench.listener.wait_for(|view| view.everything_read).await;
    assert_eq!(bench.sent(DIALOGUE_ENHANCER_QUERY), 2);
}

#[tokio::test(start_paused = true)]
async fn hdmi_values_are_read_again_only_while_they_are_shown() {
    let bench = Bench::online(X3800h).await;
    let before = bench.sent(HDR_QUERY);
    tokio::time::sleep(seconds(100)).await;
    assert_eq!(bench.sent(HDR_QUERY), before);
    bench.engine.shows_hdmi.send_replace(true);
    tokio::time::sleep(seconds(5)).await;
    assert_eq!(
        bench.sent(HDR_QUERY),
        before + 1,
        "too old when they appear"
    );
    tokio::time::sleep(seconds(65)).await;
    assert_eq!(bench.sent(HDR_QUERY), before + 3);
    bench.engine.shows_hdmi.send_replace(false);
    tokio::time::sleep(seconds(100)).await;
    assert_eq!(bench.sent(HDR_QUERY), before + 3);
}

#[tokio::test(start_paused = true)]
async fn a_source_change_is_one_entry_of_the_history() {
    let bench = Bench::online(X3800h).await;
    bench.receiver.set_resolution("4K60", "4K60");
    bench.receiver.inject_line("SIBD");
    bench.receiver.inject_line("SSINFAISFSV 96K");
    tokio::time::sleep(seconds(12)).await;
    let history = bench.view().history;
    assert_eq!(history.len(), 2, "{history:#?}");
    assert_eq!(history[0].sample_rate, Reading::value("96 kHz"));
    assert_eq!(history[0].resolution, Reading::value("4K60"));
}

#[tokio::test(start_paused = true)]
async fn going_back_to_a_receiver_still_shows_its_history() {
    let bench = Bench::online(X3800h).await;
    bench.open(BEDROOM, &bench.listener).await;
    bench.listener.wait_for(is_online).await;
    bench.open(LIVING_ROOM, &bench.listener).await;
    let connects = |view: &ReceiverView| view.session == 3;
    let view = bench.listener.wait_for(connects).await;
    assert_eq!(view.history.len(), 1);
}

/// Fails on its first call and is slow on every other.
#[derive(Default)]
struct Troublesome {
    calls: AtomicU64,
    recorder: Recorder,
}

impl ReceiverListener for Troublesome {
    fn changed(&self, view: ReceiverView) {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        assert!(call != 0, "thrown in the app");
        // Blocks its thread, which only the real clock can do.
        std::thread::sleep(Duration::from_millis(20));
        self.recorder.changed(view);
    }
}

#[tokio::test(start_paused = true)]
async fn a_listener_that_throws_or_dawdles_does_not_stop_the_receiver() {
    let bench = Bench::new(X3800h).await;
    let listener = Arc::new(Troublesome::default());
    let engine = &bench.engine;
    engine.open(LIVING_ROOM, listener.clone()).await.unwrap();
    listener.recorder.wait_for(is_online).await;
    assert_eq!(bench.receiver.lost_commands(), 0);
}
