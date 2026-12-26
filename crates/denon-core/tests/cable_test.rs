//! The receiver's cable test against the simulator on tokio's paused clock: whatever happens, the
//! HDMI settings are as before, or the record of them stays and puts them back later.

mod hdmi;

use std::time::Duration;

use denon_core::{
    CableRate, CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, ConnectionState,
    Error, HdmiDifference, HdmiList, HdmiSetting, HdmiTest, HdmiTestRefusal, KnownSource,
    NoHdmiTestResult, ReceiverHandle, SignalFormat, SimulatedReceiver, SimulatorProfile,
};
use hdmi::{SETTLE, connect, online, wait_for_set, wait_for_snapshot, wait_until};

const CABLE: &str = "7";
const START: &str = "7 <value>0</value>";
const END: &str = "7 <value>1</value>";
/// The maximum resolution of the media player as before the test.
const LIMIT_BACK: &str = "8 <Source index=\"5\"><Item index=\"2\">6</Item></Source>";
const ENHANCED: &str = "SS48KMPLAY ENH";
/// The test takes 14 s.
const AMID_THE_TEST: Duration = Duration::from_secs(5);

/// The application on a receiver whose media player plays without sending a picture.
struct Lab {
    receiver: SimulatedReceiver,
    handle: ReceiverHandle,
    before: Vec<String>,
}

type Change = fn(&SimulatedReceiver);
type Running = tokio::task::JoinHandle<Result<CableTestRun, Error>>;

impl Lab {
    async fn new() -> Self {
        Self::with_format("ENH", "4K18G").await
    }

    async fn with_format(format: &str, maximum: &str) -> Self {
        let (receiver, handle) = online(SimulatorProfile::X3800h).await;
        receiver.set_hdmi_format("MPLAY", format, maximum);
        if format == "CTM" {
            receiver.change_in_setup_menu("SS48KMPLAYMRC", "ON");
        }
        receiver.set_resolution("---", "---");
        receiver.inject_line("SIMPLAY");
        wait_for_snapshot(&handle, "the media player", |snapshot| {
            snapshot
                .state
                .main
                .source
                .as_ref()
                .is_some_and(|source| source.to_string() == "MPLAY")
        })
        .await;
        let before = receiver.hdmi_settings();
        Self {
            receiver,
            handle,
            before,
        }
    }

    async fn record(&self) -> CableTestRecord {
        self.handle.prepare_cable_test().await.expect("record")
    }

    fn start(&self, record: &CableTestRecord) -> Running {
        let (handle, record) = (self.handle.clone(), record.clone());
        tokio::spawn(async move { handle.run_cable_test(&record).await })
    }

    /// The whole test, `meanwhile` done in its middle.
    async fn test_with(&self, meanwhile: impl FnOnce(&SimulatedReceiver)) -> CableTestRun {
        let running = self.start(&self.record().await);
        wait_for_set(&self.receiver, START).await;
        tokio::time::sleep(AMID_THE_TEST).await;
        meanwhile(&self.receiver);
        running.await.expect("task").expect("run")
    }

    async fn test(&self) -> CableTestRun {
        self.test_with(|_| {}).await
    }

    /// Every limit, format and HDCP setting is as before, also once late lines have come.
    async fn assert_all_as_before(&self) {
        tokio::time::sleep(SETTLE).await;
        assert_eq!(self.receiver.hdmi_settings(), self.before);
        self.assert_only_old_limits_written();
    }

    fn assert_only_old_limits_written(&self) {
        let sets = self.receiver.hdmi_test_sets();
        for set in sets.iter().filter(|set| set.starts_with("8 ")) {
            let words = set.replace(['"', '<', '>', '/', '='], " ");
            let words: Vec<&str> = words.split_whitespace().collect();
            let [
                _,
                "Source",
                "index",
                source,
                "Item",
                "index",
                item,
                code,
                ..,
            ] = words[..]
            else {
                panic!("unexpected {set}");
            };
            let written = format!("{source} {item} {code}");
            assert!(self.before.contains(&written), "{set}");
        }
    }

    fn differs(&self) -> bool {
        self.receiver.hdmi_settings() != self.before
    }
}

/// How often `line` went out over Telnet.
fn sent(receiver: &SimulatedReceiver, line: &str) -> usize {
    let lines = receiver.sent_lines();
    lines.iter().filter(|(_, sent)| sent == line).count()
}

fn is_no_result(run: &CableTestRun, reason: NoHdmiTestResult) {
    assert_eq!(run.result, Err(CableTestFailure::NoResult(reason)));
}

#[tokio::test(start_paused = true)]
async fn a_cable_test_tells_the_rates_and_puts_limit_and_format_back() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    assert_eq!(record.source(), Some(KnownSource::MediaPlayer));
    assert_eq!(record.format(), Some(SignalFormat::Enhanced));
    assert_eq!(record.maximum(), Some("4K18G"));
    assert!(lab.receiver.hdmi_test_sets().is_empty(), "only read");
    let run = lab.test().await;
    let rates = run.result.expect("rates");
    let passed: Vec<bool> = CableRate::ALL.iter().map(|rate| rates[rate]).collect();
    assert_eq!(passed, [false, false, false, true, true, true, true, true]);
    assert!(run.is_ended);
    assert_eq!(run.restore, CableTestRestore::Done);
    assert_eq!(lab.receiver.hdmi_test_sets(), [START, END, LIMIT_BACK]);
    assert_eq!(sent(&lab.receiver, ENHANCED), 1);
    lab.assert_all_as_before().await;
    let unread = lab.handle.snapshot().state.unrecognised;
    assert!(unread.is_empty(), "{unread:?}");
}

#[tokio::test(start_paused = true)]
async fn a_cable_no_rate_passes_with_is_a_result_too() {
    let lab = Lab::new().await;
    lab.receiver.fail_cable_rates();
    let run = lab.test().await;
    let rates = run.result.expect("rates");
    assert_eq!(rates.len(), CableRate::ALL.len());
    assert!(rates.values().all(|is_passed| !is_passed));
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_standard_and_a_custom_format_come_back_too() {
    let lab = Lab::with_format("STD", "1080P").await;
    assert_eq!(lab.test().await.restore, CableTestRestore::Done);
    assert_eq!(sent(&lab.receiver, "SS48KMPLAY STD"), 1);
    lab.assert_all_as_before().await;

    // The limit alone brings a custom one back; it cannot be sent.
    let lab = Lab::with_format("CTM", "1080P").await;
    assert_eq!(lab.test().await.restore, CableTestRestore::Done);
    let formats = lab.receiver.sent_lines();
    assert!(!formats.iter().any(|(_, line)| line == "SS48KMPLAY CTM"));
    lab.assert_all_as_before().await;
}

/// Sent before the receiver had made the format custom, the old one would be taken for held.
#[tokio::test(start_paused = true)]
async fn a_format_that_turns_custom_late_is_put_back() {
    for late in [1, 4, 8].map(Duration::from_secs) {
        let lab = Lab::new().await;
        lab.receiver.delay_custom_format(late);
        assert_eq!(lab.test().await.restore, CableTestRestore::Done);
        lab.assert_all_as_before().await;
    }
}

#[tokio::test(start_paused = true)]
async fn lists_sent_slowly_are_waited_for() {
    let lab = Lab::new().await;
    for query in ["SS48K ?", "SSHDC ?", "SYHDDMAX ?"] {
        let rest = Duration::from_secs(2);
        lab.receiver.set_slow_list(query, rest);
    }
    assert_eq!(lab.test().await.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn another_source_before_the_start_starts_nothing() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    lab.receiver.inject_line("SIBD");
    tokio::time::sleep(SETTLE).await;
    let run = lab.start(&record).await.expect("task").expect("run");
    is_no_result(&run, NoHdmiTestResult::SourceChanged);
    assert_eq!(run.restore, CableTestRestore::NothingSent);
    assert!(lab.receiver.hdmi_test_sets().is_empty());

    // The application has not been told yet, the page knows.
    let lab = Lab::new().await;
    let record = lab.record().await;
    lab.receiver.change_unseen("SIBD");
    let run = lab.start(&record).await.expect("task").expect("run");
    let refused = CableTestFailure::NotStarted(Some(HdmiTestRefusal::SettingsNotRead));
    assert_eq!(run.result, Err(refused));
    assert!(lab.receiver.hdmi_test_sets().is_empty());
    lab.assert_all_as_before().await;
}

/// The set was carried out all the same, and the format turns custom long after it.
#[tokio::test(start_paused = true)]
async fn a_limit_put_back_without_an_answer_is_waited_for_too() {
    let lab = Lab::new().await;
    lab.receiver.lose_hdmi_limit_answers();
    lab.receiver.delay_custom_format(Duration::from_secs(8));
    assert_eq!(lab.test().await.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn an_hdcp_setting_that_does_not_come_back_is_not_called_right() {
    let lab = Lab::new().await;
    lab.receiver.set_unanswered(&["SSHDCMPLAY AUT"]);
    let changes = |receiver: &SimulatedReceiver| receiver.change_in_setup_menu("SSHDCMPLAY", "1P4");
    let run = lab.test_with(changes).await;
    assert_eq!(run.restore, CableTestRestore::Different);
}

/// The last thing looked at before the start is what the main zone plays, and that it is on.
#[tokio::test(start_paused = true)]
async fn a_change_during_the_last_look_at_the_page_starts_nothing() {
    const PAGE_READS_BEFORE_THE_START: usize = 3;
    for line in ["SIBD", "ZMOFF"] {
        let lab = Lab::new().await;
        let slow = Duration::from_millis(500);
        lab.receiver.delay_ajax_page("advanced", CABLE, slow);
        let running = lab.start(&lab.record().await);
        wait_until("the last look at the page", || {
            lab.receiver.ajax_arrivals("advanced", CABLE) == PAGE_READS_BEFORE_THE_START
        })
        .await;
        lab.receiver.inject_line(line);
        let run = running.await.expect("task").expect("run");
        is_no_result(&run, NoHdmiTestResult::SourceChanged);
        assert_eq!(run.restore, CableTestRestore::NothingSent);
        assert!(lab.receiver.hdmi_test_sets().is_empty(), "{line}");
    }
}

/// Its record is no reason to claim that something is left to put back.
#[tokio::test(start_paused = true)]
async fn a_connection_lost_before_the_start_leaves_nothing_behind() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    lose(&lab.receiver);
    wait_for_snapshot(&lab.handle, "offline", |snapshot| {
        snapshot.connection != ConnectionState::Online
    })
    .await;
    let run = lab.start(&record).await.expect("task").expect("run");
    is_no_result(&run, NoHdmiTestResult::Disconnected);
    assert_eq!(run.restore, CableTestRestore::NothingSent);
    assert!(lab.receiver.hdmi_test_sets().is_empty());
}

/// The receiver then lifts the limit of a source the record does not name as the tested one.
#[tokio::test(start_paused = true)]
async fn a_source_switched_right_at_the_start_gets_its_limit_back() {
    const PAGE_READS_BEFORE_THE_START: usize = 3;
    let lab = Lab::new().await;
    let slow = Duration::from_millis(500);
    lab.receiver.delay_ajax_page("advanced", CABLE, slow);
    let running = lab.start(&lab.record().await);
    wait_until("the last look at the page", || {
        lab.receiver.ajax_arrivals("advanced", CABLE) == PAGE_READS_BEFORE_THE_START
    })
    .await;
    lab.receiver.change_unseen("SIBD");
    wait_for_set(&lab.receiver, START).await;
    let lifted = "SYHDDMAXBD NO".to_owned();
    assert!(lab.receiver.hdmi_settings().contains(&lifted));
    let run = running.await.expect("task").expect("run");
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn another_source_or_standby_during_the_test_ends_it_and_puts_back() {
    let changes: [Change; 3] = [
        |receiver| receiver.inject_line("SIBD"),
        |receiver| receiver.inject_line("ZMOFF"),
        |receiver| receiver.set_standby(true),
    ];
    for change in changes {
        let lab = Lab::new().await;
        let run = lab.test_with(change).await;
        is_no_result(&run, NoHdmiTestResult::SourceChanged);
        assert!(run.is_ended);
        assert_eq!(run.restore, CableTestRestore::Done);
        lab.assert_all_as_before().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_source_without_a_limit_gets_none_written() {
    for format in ["ENH", "CTM"] {
        let lab = Lab::with_format(format, "NO").await;
        assert_eq!(lab.test().await.restore, CableTestRestore::Done);
        assert_eq!(lab.receiver.hdmi_test_sets(), [START, END]);
        assert_eq!(sent(&lab.receiver, ENHANCED), 0);
        lab.assert_all_as_before().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_start_without_an_answer_is_followed_and_undone() {
    let lab = Lab::new().await;
    lab.receiver.lose_hdmi_test_start_answers();
    let run = lab.test().await;
    assert!(run.result.is_ok(), "{run:?}");
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_start_answered_with_an_error_is_undone_too() {
    let lab = Lab::new().await;
    lab.receiver.fail_hdmi_test_start_answers();
    let run = lab.test().await;
    is_no_result(&run, NoHdmiTestResult::NotRead);
    assert_eq!(run.restore, CableTestRestore::Done);
    assert_eq!(lab.receiver.hdmi_test_sets(), [START, END, LIMIT_BACK]);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_silent_or_unreadable_page_ends_the_test_and_puts_back() {
    let lab = Lab::new().await;
    let run = lab
        .test_with(|receiver| receiver.silence_hdmi_test(CABLE))
        .await;
    is_no_result(&run, NoHdmiTestResult::NotRead);
    assert_eq!(run.restore, CableTestRestore::Done);
    assert_eq!(lab.receiver.hdmi_test_sets()[..2], [START, END]);
    lab.assert_all_as_before().await;

    let lab = Lab::new().await;
    let garbage = |receiver: &SimulatedReceiver| {
        receiver.replace_ajax_page("advanced", CABLE, "<html>".to_owned());
    };
    let run = lab.test_with(garbage).await;
    is_no_result(&run, NoHdmiTestResult::NotRead);
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_test_that_never_finishes_or_whose_end_is_refused_is_undone() {
    const STILL_RUNNING: u16 = 2;
    let lab = Lab::new().await;
    lab.receiver.set_hdmi_test_outcome(CABLE, STILL_RUNNING);
    let run = lab.test().await;
    is_no_result(&run, NoHdmiTestResult::TimedOut);
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;

    let lab = Lab::new().await;
    lab.receiver.refuse_hdmi_test_ends();
    let run = lab.test().await;
    assert!(run.result.is_ok() && !run.is_ended);
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_test_another_client_acknowledges_is_undone() {
    let lab = Lab::new().await;
    let run = lab
        .test_with(|receiver| receiver.show_hdmi_test_status(CABLE, None))
        .await;
    is_no_result(&run, NoHdmiTestResult::EndedElsewhere);
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

fn lose(receiver: &SimulatedReceiver) {
    receiver.set_answering(false);
    receiver.drop_connections();
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_comes_back_within_a_minute_puts_back() {
    let lab = Lab::new().await;
    let running = lab.start(&lab.record().await);
    wait_for_set(&lab.receiver, START).await;
    tokio::time::sleep(AMID_THE_TEST).await;
    lose(&lab.receiver);
    // The web still answers: the end and the limit do not wait for Telnet.
    wait_for_set(&lab.receiver, LIMIT_BACK).await;
    assert!(lab.handle.snapshot().connection != ConnectionState::Online);
    tokio::time::sleep(Duration::from_secs(20)).await;
    assert!(!running.is_finished());
    lab.receiver.set_answering(true);
    let run = running.await.expect("task").expect("run");
    is_no_result(&run, NoHdmiTestResult::Disconnected);
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

/// The address went to another receiver during the test, one with a limit of its own. The web is
/// written to before Telnet is back, so the web has to tell first who answers there.
#[tokio::test(start_paused = true)]
async fn another_receiver_at_the_address_keeps_its_limit() {
    let lab = Lab::new().await;
    let own_info = lab.receiver.device_info().to_owned();
    let running = lab.start(&lab.record().await);
    wait_for_set(&lab.receiver, START).await;
    tokio::time::sleep(AMID_THE_TEST).await;
    lose(&lab.receiver);
    let other_info = own_info.replace("MAC_REDACTED", "OTHER");
    lab.receiver.replace_device_info(other_info);
    let run = running.await.expect("task").expect("run");
    assert_eq!(run.restore, CableTestRestore::NotRead);
    let sets = lab.receiver.hdmi_test_sets();
    let limits: Vec<_> = sets.iter().filter(|set| set.starts_with("8 ")).collect();
    assert!(limits.is_empty(), "{limits:?}");
}

/// The same while the restore waits for the format its limit brings: that wait can last longer than
/// a reconnection, and what follows it goes out over Telnet.
#[tokio::test(start_paused = true)]
async fn another_receiver_during_the_restore_keeps_its_formats() {
    let lab = Lab::new().await;
    lab.receiver.delay_custom_format(Duration::from_secs(60));
    let own_info = lab.receiver.device_info().to_owned();
    let running = lab.start(&lab.record().await);
    wait_for_set(&lab.receiver, LIMIT_BACK).await;
    lose(&lab.receiver);
    let other_info = own_info.replace("MAC_REDACTED", "OTHER");
    lab.receiver.replace_device_info(other_info);
    // Settings of its own.
    lab.receiver.set_hdmi_format("MPLAY", "STD", "1080P");
    lab.receiver.change_in_setup_menu("SSHDCMPLAY", "1P4");
    let before = lab.receiver.sent_lines().len();
    lab.receiver.set_answering(true);
    let run = running.await.expect("task").expect("run");
    assert_eq!(run.restore, CableTestRestore::NotRead);
    let sent = lab.receiver.sent_lines().split_off(before);
    let is_hdmi_set = |line: &String| {
        !line.ends_with('?') && (line.starts_with("SS48K") || line.starts_with("SSHDC"))
    };
    let sets: Vec<String> = sent
        .into_iter()
        .map(|(_, line)| line)
        .filter(is_hdmi_set)
        .collect();
    assert!(sets.is_empty(), "{sets:?}");
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_stays_away_leaves_the_record_for_later() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    let running = lab.start(&record);
    wait_for_set(&lab.receiver, START).await;
    lose(&lab.receiver);
    let run = running.await.expect("task").expect("run");
    assert_eq!(run.restore, CableTestRestore::NotRead);
    assert!(lab.differs());
    let refused = lab.handle.restore_after_cable_test(&record).await;
    let offline = Error::HdmiTestRefused(HdmiTestRefusal::Offline);
    assert_eq!(refused, Err(offline));

    lab.receiver.set_answering(true);
    wait_for_snapshot(&lab.handle, "online again", |snapshot| {
        snapshot.connection == ConnectionState::Online
    })
    .await;
    tokio::time::sleep(SETTLE).await;
    assert!(lab.differs(), "nothing is sent without being asked for");
    let restored = lab.handle.restore_after_cable_test(&record).await;
    assert_eq!(restored, Ok(CableTestRestore::Done));
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_restore_that_fails_once_is_tried_again() {
    for refusals in [1, 2] {
        let lab = Lab::new().await;
        lab.receiver.refuse_hdmi_limits(refusals);
        assert_eq!(lab.test().await.restore, CableTestRestore::Done);
        lab.assert_all_as_before().await;
    }

    let lab = Lab::new().await;
    lab.receiver.set_unanswered(&[ENHANCED]);
    let running = lab.start(&lab.record().await);
    wait_until("the format sent", || sent(&lab.receiver, ENHANCED) == 1).await;
    lab.receiver.set_unanswered(&[]);
    let run = running.await.expect("task").expect("run");
    assert_eq!(run.restore, CableTestRestore::Done);
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_restore_that_keeps_failing_says_so_and_can_be_asked_for_again() {
    let refuse_limits = |receiver: &SimulatedReceiver| receiver.refuse_hdmi_limits(usize::MAX);
    let lose_formats = |receiver: &SimulatedReceiver| receiver.set_unanswered(&[ENHANCED]);
    for fails in [refuse_limits as Change, lose_formats] {
        let lab = Lab::new().await;
        fails(&lab.receiver);
        let record = lab.record().await;
        let run = lab.start(&record).await.expect("task").expect("run");
        assert!(run.result.is_ok(), "the result is told all the same");
        assert_eq!(run.restore, CableTestRestore::Different);
        assert!(lab.differs());
        lab.assert_only_old_limits_written();
        let again = lab.handle.restore_after_cable_test(&record).await;
        assert_eq!(again, Ok(CableTestRestore::Different));

        lab.receiver.refuse_hdmi_limits(0);
        lab.receiver.set_unanswered(&[]);
        let again = lab.handle.restore_after_cable_test(&record).await;
        assert_eq!(again, Ok(CableTestRestore::Done));
        lab.assert_all_as_before().await;
    }
}

/// The one tested may have moved in any way; what somebody chose for the others is theirs.
#[tokio::test(start_paused = true)]
async fn only_the_source_tested_is_put_back() {
    let theirs = |receiver: &SimulatedReceiver| {
        receiver.set_hdmi_format("GAME1", "STD", "1080P");
        receiver.set_hdmi_format("AUX2", "CTM", "1080P");
        receiver.change_in_setup_menu("SSHDCAUX1", "1P4");
    };
    let lab = Lab::new().await;
    let record = lab.record().await;
    let run = lab
        .test_with(|receiver| {
            theirs(receiver);
            receiver.change_in_setup_menu("SSHDCMPLAY", "1P4");
        })
        .await;
    assert_eq!(run.restore, CableTestRestore::Done);
    let expected = Lab::new().await;
    theirs(&expected.receiver);
    assert_eq!(
        lab.receiver.hdmi_settings(),
        expected.receiver.hdmi_settings()
    );

    // Later, by the button, too.
    lab.receiver.set_hdmi_format("MPLAY", "CTM", "NO");
    let restored = lab.handle.restore_after_cable_test(&record).await;
    assert_eq!(restored, Ok(CableTestRestore::Done));
    assert_eq!(
        lab.receiver.hdmi_settings(),
        expected.receiver.hdmi_settings()
    );
}

/// The limit of a source lifted by mistake came back, and the application was gone before its
/// format did.
#[tokio::test(start_paused = true)]
async fn a_half_restored_other_source_is_finished_later() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    lab.receiver.set_hdmi_format("BD", "CTM", "4K18G");
    lab.receiver.change_in_setup_menu("SS48KBDMRC", "ON");
    let restored = lab.handle.restore_after_cable_test(&record).await;
    assert_eq!(restored, Ok(CableTestRestore::Done));
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn the_differences_are_told_without_sending_anything() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    let none = lab.handle.differences_after_cable_test(&record).await;
    assert_eq!(none, Ok(Vec::new()));
    lab.receiver.set_hdmi_format("MPLAY", "CTM", "NO");
    lab.receiver.set_hdmi_format("GAME1", "STD", "1080P");
    let sets = |receiver: &SimulatedReceiver| {
        let lines = receiver.sent_lines().into_iter().map(|(_, line)| line);
        lines.filter(|line| !line.contains('?')).count()
    };
    let before = sets(&lab.receiver);
    let told = lab.handle.differences_after_cable_test(&record).await;
    let difference = |setting, before: &str, now: &str| HdmiDifference {
        source: KnownSource::MediaPlayer,
        setting,
        before: before.to_owned(),
        now: Some(now.to_owned()),
    };
    let maximum = HdmiSetting::List(HdmiList::MaximumResolution);
    let expected = vec![
        difference(HdmiSetting::SignalFormat, "ENH", "CTM"),
        difference(maximum, "4K18G", "NO"),
    ];
    assert_eq!(told, Ok(expected));
    assert_eq!(sets(&lab.receiver), before);
    assert!(lab.receiver.hdmi_test_sets().is_empty());
}

/// One silent list must not keep the others from coming back.
#[tokio::test(start_paused = true)]
async fn limit_and_format_come_back_although_the_hdcp_list_stays_silent() {
    let lab = Lab::new().await;
    let run = lab
        .test_with(|receiver| receiver.set_unanswered(&["SSHDC ?"]))
        .await;
    assert_eq!(run.restore, CableTestRestore::NotRead, "not all was seen");
    lab.assert_all_as_before().await;
}

#[tokio::test(start_paused = true)]
async fn a_setting_that_cannot_be_put_back_is_not_called_right() {
    for name in ["SYHDDHDRMPLAY", "SYHDDEDIMPLAY"] {
        let lab = Lab::new().await;
        let changes = |receiver: &SimulatedReceiver| receiver.change_in_setup_menu(name, "NEW");
        let run = lab.test_with(changes).await;
        assert_eq!(run.restore, CableTestRestore::Different, "{name}");
    }
}

/// What the application kept on disk, read again by the next one.
fn kept(record: &CableTestRecord) -> CableTestRecord {
    let written = serde_json::to_string(record).expect("written");
    for private in ["MAC_REDACTED", "SERIAL_REDACTED"] {
        assert!(!written.contains(private), "{written}");
    }
    serde_json::from_str(&written).expect("read")
}

/// The application closes orderly, or is gone without another word to the receiver.
#[tokio::test(start_paused = true)]
async fn a_record_puts_back_what_a_closed_or_killed_application_left() {
    for is_killed in [false, true] {
        let lab = Lab::new().await;
        let record = kept(&lab.record().await);
        let running = lab.start(&record);
        wait_for_set(&lab.receiver, START).await;
        tokio::time::sleep(AMID_THE_TEST).await;
        lab.receiver.set_http_available(!is_killed);
        lab.handle.clone().shutdown().await;
        assert!(running.is_finished() || is_killed);
        let run = running.await.expect("task").expect("run");
        assert_ne!(run.restore, CableTestRestore::Done);
        lab.receiver.set_http_available(true);

        let next = connect(&lab.receiver).await;
        let sets = lab.receiver.hdmi_test_sets();
        assert!(lab.differs());
        assert_eq!(sent(&lab.receiver, ENHANCED), 0, "nothing without a click");
        let identity = next.snapshot().state.identity.expect("identity");
        assert!(record.belongs_to(&identity));
        let restored = next.restore_after_cable_test(&record).await;
        assert_eq!(restored, Ok(CableTestRestore::Done), "killed: {is_killed}");
        assert_eq!(lab.receiver.hdmi_test_sets()[sets.len()], END);
        lab.assert_all_as_before().await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_record_of_another_receiver_is_not_used() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    let other = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
    let info = other.device_info().replace("MAC_REDACTED", "OTHER");
    other.replace_device_info(info);
    let handle = connect(&other).await;
    let identity = handle.snapshot().state.identity.expect("identity");
    assert!(!record.belongs_to(&identity));
    other.set_hdmi_format("MPLAY", "STD", "1080P");
    let before = other.hdmi_settings();
    let refused = handle.restore_after_cable_test(&record).await;
    assert!(matches!(refused, Err(Error::Unsupported(_))), "{refused:?}");
    assert!(other.hdmi_test_sets().is_empty());
    assert_eq!(other.hdmi_settings(), before);
}

/// Two receivers swapped their addresses after the settings were read. The settings of the other
/// one may look the same and say nothing about the first.
#[tokio::test(start_paused = true)]
async fn a_test_for_another_receiver_is_not_started() {
    let lab = Lab::new().await;
    let other = Lab::new().await;
    let info = other
        .receiver
        .device_info()
        .replace("MAC_REDACTED", "OTHER");
    other.receiver.replace_device_info(info);
    other.receiver.drop_connections();
    tokio::time::sleep(SETTLE).await;
    let record = lab.record().await;
    let run = other.start(&record).await.expect("task").expect("run");
    let refused = CableTestFailure::NotStarted(Some(HdmiTestRefusal::SettingsNotRead));
    assert_eq!(run.result, Err(refused));
    assert_eq!(run.restore, CableTestRestore::NothingSent);
    assert!(other.receiver.hdmi_test_sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_test_whose_settings_cannot_all_be_read_is_not_started() {
    let damage: [(&str, Change, HdmiTestRefusal); 5] = [
        (
            "a list left out",
            |receiver| receiver.set_unanswered(&["SYHDDHDR ?"]),
            HdmiTestRefusal::SettingsNotRead,
        ),
        (
            "the formats left out",
            |receiver| receiver.set_unanswered(&["SS48K ?"]),
            HdmiTestRefusal::SettingsNotRead,
        ),
        (
            "no page of the limits",
            |receiver| receiver.replace_ajax_page("advanced", "8", "<html>".to_owned()),
            HdmiTestRefusal::SettingsNotRead,
        ),
        (
            "another maximum on the page of the test",
            |receiver| {
                let page = "<HDMIDiagCableTest group=\"2\"><Status>1</Status><Source>5</Source><MaxResolution>3</MaxResolution></HDMIDiagCableTest>";
                receiver.replace_ajax_page("advanced", CABLE, page.to_owned());
            },
            HdmiTestRefusal::SettingsNotRead,
        ),
        (
            "other sockets",
            |receiver| {
                let page = "<HDMIDiagCableTest group=\"3\"><Status>1</Status><Source>5</Source><MaxResolution>6</MaxResolution></HDMIDiagCableTest>";
                receiver.replace_ajax_page("advanced", CABLE, page.to_owned());
            },
            HdmiTestRefusal::OtherSockets,
        ),
    ];
    for (what, damages, refusal) in damage {
        let lab = Lab::new().await;
        damages(&lab.receiver);
        let refused = lab.handle.prepare_cable_test().await;
        assert_eq!(refused, Err(Error::HdmiTestRefused(refusal)), "{what}");
        assert!(lab.receiver.hdmi_test_sets().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn a_test_another_client_runs_is_left_alone() {
    const RUNNING: u16 = 2;
    let lab = Lab::new().await;
    lab.receiver.show_hdmi_test_status(CABLE, Some(RUNNING));
    let record = lab.record().await;
    let run = lab.start(&record).await.expect("task").expect("run");
    let refused = CableTestFailure::NotStarted(Some(HdmiTestRefusal::AlreadyRunning));
    assert_eq!(run.result, Err(refused));
    assert_eq!(run.restore, CableTestRestore::NothingSent);
    assert!(lab.receiver.hdmi_test_sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_cable_test_is_refused_where_it_cannot_work() {
    let lab = Lab::new().await;
    for (line, refusal) in [
        ("SINET", HdmiTestRefusal::NoHdmiSource),
        ("ZMOFF", HdmiTestRefusal::MainZoneOff),
    ] {
        lab.receiver.inject_line(line);
        tokio::time::sleep(SETTLE).await;
        let refused = lab.handle.prepare_cable_test().await;
        assert_eq!(refused, Err(Error::HdmiTestRefused(refusal)));
    }
    let (older, handle) = online(SimulatorProfile::X3600h).await;
    let refused = handle.prepare_cable_test().await;
    let expected = Error::HdmiTestRefused(HdmiTestRefusal::OtherModel);
    assert_eq!(refused, Err(expected));
    for page in [CABLE, "8"] {
        assert_eq!(older.ajax_arrivals("advanced", page), 0, "{page}");
    }
}

/// `8KE` stands for any format the app was never seen to set. TV Audio and CD take no set at all.
#[tokio::test(start_paused = true)]
async fn a_format_that_could_not_be_put_back_refuses_the_test() {
    let lab = Lab::with_format("8KE", "NO").await;
    let refused = lab.handle.prepare_cable_test().await;
    let player = HdmiTestRefusal::FormatNotRestorable(KnownSource::MediaPlayer);
    assert_eq!(refused, Err(Error::HdmiTestRefused(player)));
    for (line, source) in [("SITV", KnownSource::Tv), ("SICD", KnownSource::Cd)] {
        let lab = Lab::new().await;
        lab.receiver.inject_line(line);
        tokio::time::sleep(SETTLE).await;
        let refused = lab.handle.prepare_cable_test().await;
        let expected = HdmiTestRefusal::FormatNotRestorable(source);
        assert_eq!(refused, Err(Error::HdmiTestRefused(expected)));
        assert!(lab.receiver.hdmi_test_sets().is_empty());
    }
    assert!(lab.receiver.hdmi_test_sets().is_empty());
}

#[tokio::test(start_paused = true)]
async fn nothing_else_starts_during_a_cable_test_and_it_outlives_its_caller() {
    let lab = Lab::new().await;
    let record = lab.record().await;
    let caller = lab.start(&record);
    wait_for_set(&lab.receiver, START).await;
    let busy = Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning);
    lab.receiver.set_resolution("4K60", "4K60");
    let video = lab.handle.run_hdmi_test(HdmiTest::Video).await;
    assert_eq!(video.map(|_| ()), Err(busy.clone()));
    let restore = lab.handle.restore_after_cable_test(&record).await;
    assert_eq!(restore, Err(busy.clone()));
    let another = lab.handle.prepare_cable_test().await;
    assert_eq!(another, Err(busy));
    caller.abort();
    wait_until("the format sent", || sent(&lab.receiver, ENHANCED) == 1).await;
    lab.assert_all_as_before().await;
}
