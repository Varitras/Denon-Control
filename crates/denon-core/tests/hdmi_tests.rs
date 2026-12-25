//! The receiver's own HDMI tests and the lists beside them, against the simulator on tokio's
//! paused clock.

use std::time::Duration;

use denon_core::{
    Command, ConnectionState, DeviceConfiguration, Error, HdcpSetting, HdmiFault, HdmiFaultPart,
    HdmiList, HdmiOutput, HdmiTest, HdmiTestRefusal, HdmiTestResult, HdmiTestRun, KnownSource,
    LastInputTest, NoHdmiTestResult, QueryTarget, Receiver, ReceiverHandle, SetupQuery,
    SignalFormat, SimulatedReceiver, SimulatorProfile, Snapshot, Source, Zone,
};

const VIDEO: &str = "5";
const AUDIO: &str = "6";
const DEVICE_SEARCH: &str = "10";
const INPUT: &str = "11";
const TEST_PAGES: [&str; 4] = [VIDEO, AUDIO, DEVICE_SEARCH, INPUT];

const VIDEO_START: &str = "5 <value>0</value>";
const VIDEO_END: &str = "5 <value>1</value>";
const SEARCH_START: &str = "10 <DeviceDetect><Value>0</Value></DeviceDetect>";
const SEARCH_END: &str = "10 <DeviceDetect><Value>1</Value></DeviceDetect>";
const INPUT_START: &str = "11 <SourceTest index=\"5\">0</SourceTest>";
const INPUT_ENDS: [&str; 2] = [
    "11 <SourceTest index=\"5\">4</SourceTest>",
    "11 <SourceTestCancel>1</SourceTestCancel>",
];

const POLL: Duration = Duration::from_millis(20);
const DEADLINE: Duration = Duration::from_secs(120);
/// Past every read after going online.
const SETTLE: Duration = Duration::from_secs(20);
/// Between the start of the video test and its result.
const AMID_THE_TEST: Duration = Duration::from_millis(1500);

async fn wait_until(what: &str, is_so: impl Fn() -> bool) {
    let waiting = async {
        while !is_so() {
            tokio::time::sleep(POLL).await;
        }
    };
    tokio::time::timeout(DEADLINE, waiting)
        .await
        .unwrap_or_else(|_| panic!("never: {what}"));
}

async fn wait_for_snapshot(handle: &ReceiverHandle, what: &str, is_so: impl Fn(&Snapshot) -> bool) {
    wait_until(what, || is_so(&handle.snapshot())).await;
}

async fn online(profile: SimulatorProfile) -> (SimulatedReceiver, ReceiverHandle) {
    let receiver = SimulatedReceiver::start(profile).await;
    let device = DeviceConfiguration {
        name: "Simulated".to_owned(),
        host: receiver.telnet_address().ip().to_string(),
        mac: None,
        web_control_url: None,
    };
    let handle = Receiver::spawn_with_ports(device, receiver.device_ports());
    wait_for_snapshot(&handle, "online", |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    (receiver, handle)
}

/// `SIMPLAY` or another source line, with a 4K picture coming in.
async fn play(receiver: &SimulatedReceiver, handle: &ReceiverHandle, source: &str) {
    receiver.set_resolution("4K60", "4K60");
    receiver.inject_line(source);
    wait_for_snapshot(handle, "the picture", |snapshot| {
        snapshot.state.signal.input_resolution.as_deref() == Some("4K60")
    })
    .await;
}

async fn playing() -> (SimulatedReceiver, ReceiverHandle) {
    let (receiver, handle) = online(SimulatorProfile::X3800h).await;
    play(&receiver, &handle, "SIMPLAY").await;
    (receiver, handle)
}

type Running = tokio::task::JoinHandle<Result<HdmiTestRun, Error>>;

fn start(handle: &ReceiverHandle, test: HdmiTest) -> Running {
    let handle = handle.clone();
    tokio::spawn(async move { handle.run_hdmi_test(test).await })
}

async fn wait_for_set(receiver: &SimulatedReceiver, set: &str) {
    wait_until(set, || {
        receiver.hdmi_test_sets().iter().any(|sent| sent == set)
    })
    .await;
}

/// The video test, `meanwhile` done in its middle.
async fn video_test_with(
    receiver: &SimulatedReceiver,
    handle: &ReceiverHandle,
    meanwhile: impl FnOnce(),
) -> HdmiTestRun {
    let running = start(handle, HdmiTest::Video);
    wait_for_set(receiver, VIDEO_START).await;
    tokio::time::sleep(AMID_THE_TEST).await;
    meanwhile();
    running.await.expect("task").expect("the test was started")
}

fn assert_no_result(run: &HdmiTestRun, reason: NoHdmiTestResult) {
    assert_eq!(run.result, HdmiTestResult::None(reason));
}

#[tokio::test(start_paused = true)]
async fn the_video_and_the_audio_test_pass_and_are_ended() {
    let (receiver, handle) = playing().await;
    for (test, page) in [(HdmiTest::Video, VIDEO), (HdmiTest::Audio, AUDIO)] {
        let before = receiver.hdmi_test_sets().len();
        let run = handle.run_hdmi_test(test).await.expect("test");
        assert_eq!(run.result, HdmiTestResult::Passed, "{test:?}");
        assert_eq!(run.source, KnownSource::MediaPlayer);
        assert_eq!(run.signals, None);
        assert!(run.is_ended);
        let sets = receiver.hdmi_test_sets()[before..].to_vec();
        let expected = [0, 1].map(|value| format!("{page} <value>{value}</value>"));
        assert_eq!(sets, expected);
    }
    let unread = handle.snapshot().state.unrecognised;
    assert!(unread.is_empty(), "{unread:?}");
}

#[tokio::test(start_paused = true)]
async fn a_failed_test_tells_the_fault() {
    let (receiver, handle) = playing().await;
    let television = |output| HdmiFaultPart::Television(output);
    for (test, page, status, fault) in [
        (
            HdmiTest::Video,
            VIDEO,
            4,
            HdmiFault::Known(HdmiFaultPart::Player, 1),
        ),
        (
            HdmiTest::Video,
            VIDEO,
            17,
            HdmiFault::Known(television(HdmiOutput::One), 3),
        ),
        (HdmiTest::Video, VIDEO, 77, HdmiFault::Other(77)),
        (
            HdmiTest::Audio,
            AUDIO,
            7,
            HdmiFault::Known(HdmiFaultPart::Sound, 4),
        ),
        (HdmiTest::Input, INPUT, 1, HdmiFault::Other(1)),
        (HdmiTest::Input, INPUT, 4, HdmiFault::Other(4)),
    ] {
        receiver.set_hdmi_test_outcome(page, status);
        let run = handle.run_hdmi_test(test).await.expect("test");
        assert_eq!(run.result, HdmiTestResult::Failed(fault), "{test:?}");
        assert!(run.is_ended);
    }
}

#[tokio::test(start_paused = true)]
async fn the_input_test_finds_the_device_first_and_tells_the_signal() {
    let (receiver, handle) = playing().await;
    let run = handle.run_hdmi_test(HdmiTest::Input).await.expect("test");
    assert_eq!(run.result, HdmiTestResult::Passed);
    let signals = run.signals.expect("signals");
    assert_eq!(signals.input.resolution.as_deref(), Some("4K60"));
    assert_eq!(signals.input.hdcp, None);
    assert_eq!(signals.output.hdcp.as_deref(), Some("2.3"));
    assert_eq!(run.television_hdcp[&HdmiOutput::One], "2.3");
    assert!(run.is_ended);
    let expected = [
        SEARCH_START,
        SEARCH_END,
        INPUT_START,
        INPUT_ENDS[0],
        INPUT_ENDS[1],
    ];
    assert_eq!(receiver.hdmi_test_sets(), expected);
}

/// The simulator finds a device at the input of the media player only.
#[tokio::test(start_paused = true)]
async fn an_input_without_a_device_is_not_tested() {
    let (receiver, handle) = online(SimulatorProfile::X3800h).await;
    play(&receiver, &handle, "SIBD").await;
    let run = handle.run_hdmi_test(HdmiTest::Input).await.expect("test");
    assert_eq!(run.source, KnownSource::BluRay);
    assert_eq!(run.result, HdmiTestResult::NoDevice);
    assert_eq!(receiver.hdmi_test_sets(), [SEARCH_START, SEARCH_END]);
}

#[tokio::test(start_paused = true)]
async fn a_test_that_never_finishes_is_given_up_and_ended() {
    const STILL_RUNNING: u16 = 2;
    let (receiver, handle) = playing().await;
    for (test, page, end) in [
        (HdmiTest::Video, VIDEO, VIDEO_END),
        (HdmiTest::Audio, AUDIO, "6 <value>1</value>"),
        (HdmiTest::Input, INPUT, INPUT_ENDS[1]),
        (HdmiTest::Input, DEVICE_SEARCH, SEARCH_END),
    ] {
        receiver.set_hdmi_test_outcome(page, STILL_RUNNING);
        let run = handle.run_hdmi_test(test).await.expect("test");
        assert_no_result(&run, NoHdmiTestResult::TimedOut);
        assert!(run.is_ended, "{test:?}");
        assert_eq!(receiver.hdmi_test_sets().last().unwrap(), end);
    }
}

#[tokio::test(start_paused = true)]
async fn a_page_that_falls_silent_or_unreadable_ends_the_test() {
    let (receiver, handle) = playing().await;
    let run = video_test_with(&receiver, &handle, || {
        receiver.replace_ajax_page("advanced", VIDEO, "<html>".to_owned());
    })
    .await;
    assert_no_result(&run, NoHdmiTestResult::NotRead);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);

    let (receiver, handle) = playing().await;
    let run = video_test_with(&receiver, &handle, || receiver.silence_hdmi_test(VIDEO)).await;
    assert_no_result(&run, NoHdmiTestResult::NotRead);
    assert!(run.is_ended);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
}

/// The receiver carried the start out, only its answer went missing.
#[tokio::test(start_paused = true)]
async fn a_start_without_an_answer_is_followed_and_ended() {
    let (receiver, handle) = playing().await;
    receiver.lose_hdmi_test_start_answers();
    let run = handle.run_hdmi_test(HdmiTest::Video).await.expect("test");
    assert!(run.is_ended);
    // Its 3 s ran out while the answer was waited for, so only the result is seen.
    assert_eq!(run.result, HdmiTestResult::Passed);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
}

#[tokio::test(start_paused = true)]
async fn another_source_or_the_main_zone_off_ends_the_test() {
    for line in ["SIBD", "ZMOFF"] {
        let (receiver, handle) = playing().await;
        let run = video_test_with(&receiver, &handle, || receiver.inject_line(line)).await;
        assert_no_result(&run, NoHdmiTestResult::SourceChanged);
        assert!(run.is_ended);
        assert_eq!(
            receiver.hdmi_test_sets(),
            [VIDEO_START, VIDEO_END],
            "{line}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_lost_connection_ends_the_test_over_the_web() {
    let (receiver, handle) = playing().await;
    let run = video_test_with(&receiver, &handle, || receiver.drop_connections()).await;
    assert_no_result(&run, NoHdmiTestResult::Disconnected);
    assert!(run.is_ended);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
}

#[tokio::test(start_paused = true)]
async fn a_test_another_device_ends_has_no_result() {
    let (receiver, handle) = playing().await;
    let run = video_test_with(&receiver, &handle, || {
        receiver.show_hdmi_test_status(VIDEO, None);
    })
    .await;
    assert_no_result(&run, NoHdmiTestResult::EndedElsewhere);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
}

#[tokio::test(start_paused = true)]
async fn a_test_another_device_runs_is_left_alone() {
    const RUNNING: u16 = 2;
    let (receiver, handle) = playing().await;
    receiver.show_hdmi_test_status(VIDEO, Some(RUNNING));
    let refused = handle.run_hdmi_test(HdmiTest::Video).await;
    let expected = Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning);
    assert_eq!(refused, Err(expected));
    assert!(receiver.hdmi_test_sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_old_result_is_acknowledged_before_the_test() {
    let (receiver, handle) = playing().await;
    for old in [3, 9] {
        let before = receiver.hdmi_test_sets().len();
        receiver.show_hdmi_test_status(VIDEO, Some(old));
        receiver.set_hdmi_test_outcome(VIDEO, 5);
        let run = handle.run_hdmi_test(HdmiTest::Video).await.expect("test");
        let fault = HdmiFault::Known(HdmiFaultPart::Player, 2);
        assert_eq!(run.result, HdmiTestResult::Failed(fault), "after {old}");
        let sets = receiver.hdmi_test_sets()[before..].to_vec();
        assert_eq!(sets, [VIDEO_END, VIDEO_START, VIDEO_END]);
    }
}

/// A receiver that takes neither start nor end would pass every test with the result it shows.
#[tokio::test(start_paused = true)]
async fn a_result_from_before_is_never_taken_for_this_test() {
    const OLD_PASS: u16 = 3;
    let (receiver, handle) = playing().await;
    receiver.ignore_hdmi_test_sets();
    receiver.show_hdmi_test_status(VIDEO, Some(OLD_PASS));
    let run = handle.run_hdmi_test(HdmiTest::Video).await.expect("test");
    assert_no_result(&run, NoHdmiTestResult::TimedOut);
}

#[tokio::test(start_paused = true)]
async fn a_test_whose_end_the_receiver_refuses_says_so() {
    let (receiver, handle) = playing().await;
    receiver.refuse_hdmi_test_ends();
    let run = handle.run_hdmi_test(HdmiTest::Video).await.expect("test");
    assert_eq!(run.result, HdmiTestResult::Passed);
    assert!(!run.is_ended);
    let expected = [VIDEO_START, VIDEO_END, VIDEO_END, VIDEO_END];
    assert_eq!(receiver.hdmi_test_sets(), expected, "tried again");
}

#[tokio::test(start_paused = true)]
async fn one_test_at_a_time() {
    let (receiver, handle) = playing().await;
    let first = start(&handle, HdmiTest::Video);
    wait_for_set(&receiver, VIDEO_START).await;
    let expected = Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning);
    for test in [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input] {
        let second = handle.run_hdmi_test(test).await;
        assert_eq!(second, Err(expected.clone()), "{test:?}");
    }
    let first = first.await.expect("task").expect("test");
    assert_eq!(first.result, HdmiTestResult::Passed);
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
}

#[tokio::test(start_paused = true)]
async fn a_test_is_ended_when_its_caller_goes_away_or_the_app_closes() {
    let (receiver, handle) = playing().await;
    let caller = start(&handle, HdmiTest::Video);
    wait_for_set(&receiver, VIDEO_START).await;
    caller.abort();
    wait_for_set(&receiver, VIDEO_END).await;

    let (receiver, handle) = playing().await;
    let caller = start(&handle, HdmiTest::Video);
    wait_for_set(&receiver, VIDEO_START).await;
    handle.shutdown().await;
    assert_eq!(receiver.hdmi_test_sets(), [VIDEO_START, VIDEO_END]);
    let run = caller.await.expect("task").expect("started");
    assert_no_result(&run, NoHdmiTestResult::Disconnected);
}

/// A source asked for behind a quick select waits in the core until the recall settled; a test
/// asked for after it must not start before that source.
#[tokio::test(start_paused = true)]
async fn a_test_waits_for_the_source_asked_for_before_it() {
    let (receiver, handle) = playing().await;
    let recall = Command::QuickSelectRecall {
        zone: Zone::Main,
        slot: 1,
    };
    let source = Command::SelectSource {
        zone: Zone::Main,
        source: Source::Known(KnownSource::BluRay),
    };
    for command in [recall, source] {
        let handle = handle.clone();
        tokio::spawn(async move { handle.send(command).await });
        tokio::time::sleep(POLL).await;
    }
    let was_sent = || {
        let lines = receiver.sent_lines();
        lines.iter().any(|(_, line)| line == "SIBD")
    };
    assert!(!was_sent(), "held behind the recall");
    let running = start(&handle, HdmiTest::Video);
    wait_for_set(&receiver, VIDEO_START).await;
    assert!(was_sent());
    let run = running.await.expect("task").expect("test");
    assert_no_result(&run, NoHdmiTestResult::SourceChanged);
}

#[tokio::test(start_paused = true)]
async fn other_web_reads_go_on_during_a_test() {
    const FAR_LESS_THAN_A_TEST: Duration = Duration::from_secs(2);
    let (receiver, handle) = playing().await;
    let running = start(&handle, HdmiTest::Input);
    wait_for_set(&receiver, INPUT_START).await;
    let read = handle.read_setup("globals", 4);
    let read = tokio::time::timeout(FAR_LESS_THAN_A_TEST, read).await;
    assert!(read.expect("between two polls").is_ok());
    assert!(!running.is_finished());
    running.await.expect("task").expect("test");
}

#[tokio::test(start_paused = true)]
async fn a_test_that_cannot_work_is_refused_and_sends_nothing() {
    let (receiver, handle) = online(SimulatorProfile::X3800h).await;
    let refusal = async |expected: HdmiTestRefusal| {
        for test in [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input] {
            let refused = handle.run_hdmi_test(test).await;
            assert_eq!(refused, Err(Error::HdmiTestRefused(expected)), "{test:?}");
        }
    };
    receiver.inject_line("SINET");
    wait_for_snapshot(&handle, "NET", |snapshot| {
        snapshot
            .state
            .main
            .source
            .as_ref()
            .is_some_and(|source| source.to_string() == "NET")
    })
    .await;
    refusal(HdmiTestRefusal::NoHdmiSource).await;
    receiver.set_resolution("---", "1080p50");
    receiver.inject_line("SIMPLAY");
    tokio::time::sleep(SETTLE).await;
    refusal(HdmiTestRefusal::NoPicture).await;
    play(&receiver, &handle, "SIMPLAY").await;
    receiver.inject_line("ZMOFF");
    wait_for_snapshot(&handle, "off", |snapshot| {
        snapshot.state.main.power == Some(false)
    })
    .await;
    refusal(HdmiTestRefusal::MainZoneOff).await;
    receiver.set_answering(false);
    receiver.drop_connections();
    wait_for_snapshot(&handle, "offline", |snapshot| {
        snapshot.connection != ConnectionState::Online
    })
    .await;
    refusal(HdmiTestRefusal::Offline).await;
    assert!(receiver.hdmi_test_sets().is_empty());
    for page in TEST_PAGES {
        assert_eq!(receiver.ajax_arrivals("advanced", page), 0, "{page}");
    }
}

fn sent_diagnostics_queries(receiver: &SimulatedReceiver) -> Vec<String> {
    let lines = receiver.sent_lines().into_iter().map(|(_, line)| line);
    lines
        .filter(|line| line.starts_with("SYHDD") || line.starts_with("SYIPT"))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn the_lists_are_read_on_demand_only() {
    let (receiver, handle) = online(SimulatorProfile::X3800h).await;
    assert!(sent_diagnostics_queries(&receiver).is_empty());
    for page in TEST_PAGES {
        assert_eq!(receiver.ajax_arrivals("advanced", page), 0, "{page}");
    }
    receiver.set_unanswered(&["SYHDDHDR ?"]);
    let answered = handle.read_hdmi_diagnostics().await.expect("read");
    let hdr = QueryTarget::SetupValues(SetupQuery::HdmiList(HdmiList::Hdr));
    assert!(!answered.contains(&hdr));
    // The other nine and the two lists of the card.
    assert_eq!(answered.len(), 11);
    let state = handle.snapshot().state;
    let source = KnownSource::MediaPlayer;
    let maximum = state.hdmi_list_value(HdmiList::MaximumResolution, source);
    assert_eq!(maximum, Some("4K18G"));
    assert_eq!(state.hdmi_list_value(HdmiList::Hdr, source), None);
    assert!(matches!(
        state.last_input_test(source),
        Some(LastInputTest::Passed(_))
    ));
}

/// The first line of a list was taken for its end, so the last sources still had their old values.
#[tokio::test(start_paused = true)]
async fn the_lists_of_the_card_are_read_to_their_end() {
    const REST_OF_THE_LIST: Duration = Duration::from_secs(2);
    let (receiver, handle) = online(SimulatorProfile::X3800h).await;
    receiver.change_in_setup_menu("SS48KCD", "STD");
    receiver.change_in_setup_menu("SSHDCAUX2", "1P4");
    for (target, query) in [
        (QueryTarget::SourceSignalFormats, "SS48K ?"),
        (QueryTarget::SourceHdcp, "SSHDC ?"),
    ] {
        receiver.set_slow_list(query, REST_OF_THE_LIST);
        let read = handle.send(Command::Query(target)).await;
        assert!(read.is_ok(), "{read:?}");
    }
    let sources = handle.snapshot().state.sources;
    assert_eq!(sources["CD"].signal_format, Some(SignalFormat::Standard));
    assert_eq!(sources["AUX2"].hdcp, Some(HdcpSetting::Hdcp14));
}

/// Its web server hung on pages it does not know.
#[tokio::test(start_paused = true)]
async fn the_older_receiver_is_asked_for_nothing() {
    let (receiver, handle) = online(SimulatorProfile::X3600h).await;
    let before = receiver.sent_lines().len();
    assert_eq!(handle.read_hdmi_diagnostics().await, Ok(Vec::new()));
    for test in [HdmiTest::Video, HdmiTest::Audio, HdmiTest::Input] {
        let refused = handle.run_hdmi_test(test).await;
        let expected = Error::HdmiTestRefused(HdmiTestRefusal::OtherModel);
        assert_eq!(refused, Err(expected));
    }
    assert_eq!(receiver.sent_lines().len(), before);
    assert!(sent_diagnostics_queries(&receiver).is_empty());
    for page in TEST_PAGES {
        assert_eq!(receiver.ajax_arrivals("advanced", page), 0, "{page}");
    }
}
