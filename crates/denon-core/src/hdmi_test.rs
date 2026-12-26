//! The receiver's own HDMI tests: what is needed to start one, what came of it, and the one
//! routine that starts, follows and ends each of them over Web Control.

use std::collections::BTreeMap;
use std::time::Duration;

use denon_protocol::{
    CableTestPage, Capabilities, HDMI_SETTING_SOURCES, HDMI_TESTS_AREA, HdmiFault, HdmiLimits,
    HdmiOutput, HdmiTestCourse, HdmiTestPage, KnownSource, NO_RESOLUTION, ReceiverState,
    SignalFormat, Source, TestedSignals, course_before_start, hdmi_limit_query, hdmi_limits_query,
    offers_hdmi_diagnostics, parse_cable_test, parse_found_devices, parse_hdmi_limits,
    parse_hdmi_test_status, parse_tested_signals, web_source_index,
};
use tokio::sync::{MutexGuard, watch};

use crate::actor::Snapshot;
use crate::auxiliary::{AJAX_PREFIX, AJAX_SET_SUFFIX, AJAX_SUFFIX, Auxiliary};
use crate::connection::ConnectionState;
use crate::error::Error;

/// The web page asks for the status about as often.
const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// Both took about 3 s (X3800H, 2026-12-25).
const SIGNAL_TEST_LIMIT: Duration = Duration::from_secs(30);
/// The search took under 1 s and the test of one input 11 s (X3800H, 2026-12-25).
const DEVICE_SEARCH_LIMIT: Duration = Duration::from_secs(30);
const INPUT_TEST_LIMIT: Duration = Duration::from_secs(60);
/// Without its end the receiver keeps the result, and the next test finds it there.
const END_ATTEMPTS: usize = 3;

/// A test of the source the main zone plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HdmiTest {
    /// The picture from the player to the TV.
    Video,
    /// The sound from the player to the receiver.
    Audio,
    /// The player's input, with the signal that comes in and goes out.
    Input,
}

/// Why no test can be started now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestRefusal {
    Offline,
    /// The tests were never tried on this model.
    OtherModel,
    MainZoneOff,
    /// The main zone plays a source without HDMI settings.
    NoHdmiSource,
    NoPicture,
    AlreadyRunning,
    /// The receiver tests cables between other sockets than HDMI 6 and MONITOR 1.
    OtherSockets,
    /// A setting the cable test may change is not known, so it could not be put back.
    SettingsNotRead,
    /// The cable test changes the 4K/8K format of this source, and the app cannot set the one it
    /// has now again.
    FormatNotRestorable(KnownSource),
}

/// Why a test that was started has no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoHdmiTestResult {
    TimedOut,
    /// The receiver did not answer, or not in a form known.
    NotRead,
    /// The main zone went off or plays another source.
    SourceChanged,
    Disconnected,
    /// The web page or another device ended the test.
    EndedElsewhere,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiTestResult {
    Passed,
    Failed(HdmiFault),
    /// The receiver finds no device at the input to test.
    NoDevice,
    None(NoHdmiTestResult),
}

/// A test that ran.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdmiTestRun {
    pub source: KnownSource,
    pub result: HdmiTestResult,
    /// What an input test measured.
    pub signals: Option<TestedSignals>,
    /// The HDCP version of each TV that told one; `None` when the test did not ask for it, as only
    /// an input test does.
    pub television_hdcp: Option<BTreeMap<HdmiOutput, String>>,
    /// Whether the receiver took the end of the test.
    pub is_ended: bool,
}

/// The source a test started now would run on, or why none can start. Asked by the application to
/// lock its buttons and by the core before it sends anything.
pub fn check_hdmi_test(
    connection: ConnectionState,
    state: &ReceiverState,
    capabilities: Option<&Capabilities>,
) -> Result<KnownSource, HdmiTestRefusal> {
    check_receiver(connection, state, capabilities)?;
    let source = known_source(state)
        .filter(|source| HDMI_SETTING_SOURCES.contains(source))
        .ok_or(HdmiTestRefusal::NoHdmiSource)?;
    let resolution = state.signal.input_resolution.as_deref();
    if resolution.is_none_or(|resolution| resolution == NO_RESOLUTION) {
        return Err(HdmiTestRefusal::NoPicture);
    }
    Ok(source)
}

/// `check_hdmi_test` for the cable test, which needs no picture, but a source whose 4K/8K format can
/// be put back after it.
pub fn check_cable_test(
    connection: ConnectionState,
    state: &ReceiverState,
    capabilities: Option<&Capabilities>,
) -> Result<KnownSource, HdmiTestRefusal> {
    check_receiver(connection, state, capabilities)?;
    let source = known_source(state).ok_or(HdmiTestRefusal::NoHdmiSource)?;
    let info = state.sources.get(source.token());
    match info.and_then(|info| info.signal_format.as_ref()) {
        Some(format) if !can_restore_format(source, format) => {
            Err(HdmiTestRefusal::FormatNotRestorable(source))
        }
        _ if !HDMI_SETTING_SOURCES.contains(&source) => Err(HdmiTestRefusal::NoHdmiSource),
        _ => Ok(source),
    }
}

/// Whether the app can bring `format` of `source` back: by a set, or for a custom one by the limits
/// it stands for. The receiver takes sets for `HDMI_SETTING_SOURCES` only.
pub(crate) fn can_restore_format(source: KnownSource, format: &SignalFormat) -> bool {
    let is_restorable = format.is_settable() || *format == SignalFormat::Custom;
    is_restorable && HDMI_SETTING_SOURCES.contains(&source)
}

fn known_source(state: &ReceiverState) -> Option<KnownSource> {
    match state.main.source {
        Some(Source::Known(source)) => Some(source),
        _ => None,
    }
}

fn check_receiver(
    connection: ConnectionState,
    state: &ReceiverState,
    capabilities: Option<&Capabilities>,
) -> Result<(), HdmiTestRefusal> {
    if connection != ConnectionState::Online {
        return Err(HdmiTestRefusal::Offline);
    }
    if !offers_hdmi_diagnostics(capabilities) {
        return Err(HdmiTestRefusal::OtherModel);
    }
    if state.main.power != Some(true) {
        return Err(HdmiTestRefusal::MainZoneOff);
    }
    Ok(())
}

/// How one page ended: with a status that is a result, or without.
pub(crate) struct PageRun {
    pub result: Result<PageResult, NoHdmiTestResult>,
    /// Whether the start went out, which the receiver may have carried out without an answer.
    pub was_started: bool,
    pub is_ended: bool,
}

impl PageRun {
    pub fn not_started(reason: NoHdmiTestResult) -> Self {
        Self {
            result: Err(reason),
            was_started: false,
            is_ended: true,
        }
    }
}

pub(crate) struct PageResult {
    pub is_passed: bool,
    status: u16,
    pub body: String,
}

/// Tells whether the test still runs on what it was started for.
pub(crate) struct Watch<'a> {
    pub snapshot: &'a watch::Receiver<Snapshot>,
    pub source: KnownSource,
}

impl Watch<'_> {
    pub fn check(&self) -> Result<(), NoHdmiTestResult> {
        let snapshot = self.snapshot.borrow();
        if snapshot.connection != ConnectionState::Online {
            return Err(NoHdmiTestResult::Disconnected);
        }
        let main = &snapshot.state.main;
        let is_same = main.source == Some(Source::Known(self.source));
        if main.power != Some(true) || !is_same {
            return Err(NoHdmiTestResult::SourceChanged);
        }
        Ok(())
    }
}

impl Auxiliary {
    /// Runs `test` on the source playing. From the start on, every way out goes through the end of
    /// the test; the caller must not drop this in between.
    pub(crate) async fn run_hdmi_test(
        &self,
        test: HdmiTest,
        snapshot: &watch::Receiver<Snapshot>,
    ) -> Result<HdmiTestRun, Error> {
        let _only_test = self.only_hdmi_test()?;
        let source = {
            let now = snapshot.borrow();
            check_hdmi_test(now.connection, &now.state, now.capabilities.as_ref())
                .map_err(Error::HdmiTestRefused)?
        };
        let watch = Watch { snapshot, source };
        match test {
            HdmiTest::Video => self.run_signal_test(HdmiTestPage::Video, &watch).await,
            HdmiTest::Audio => self.run_signal_test(HdmiTestPage::Audio, &watch).await,
            HdmiTest::Input => self.run_input_test(&watch).await,
        }
    }

    /// Held by the one test that may run at a time.
    pub(crate) fn only_hdmi_test(&self) -> Result<MutexGuard<'_, ()>, Error> {
        let already_running = Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning);
        self.hdmi_test.try_lock().map_err(|_| already_running)
    }

    /// Resolves once no HDMI test runs any more.
    pub(crate) async fn hdmi_test_over(&self) {
        drop(self.hdmi_test.lock().await);
    }

    async fn run_signal_test(
        &self,
        page: HdmiTestPage,
        watch: &Watch<'_>,
    ) -> Result<HdmiTestRun, Error> {
        let run = self.run_test_page(page, SIGNAL_TEST_LIMIT, watch).await?;
        Ok(HdmiTestRun {
            source: watch.source,
            result: test_result(page, &run.result),
            signals: None,
            television_hdcp: None,
            is_ended: run.is_ended,
        })
    }

    async fn run_input_test(&self, watch: &Watch<'_>) -> Result<HdmiTestRun, Error> {
        let index = web_source_index(watch.source)
            .ok_or(Error::HdmiTestRefused(HdmiTestRefusal::NoHdmiSource))?;
        let search = self
            .run_test_page(HdmiTestPage::DeviceSearch, DEVICE_SEARCH_LIMIT, watch)
            .await?;
        let mut run = HdmiTestRun {
            source: watch.source,
            result: HdmiTestResult::NoDevice,
            signals: None,
            television_hdcp: None,
            is_ended: search.is_ended,
        };
        let found = match search.result {
            Ok(page) if page.is_passed => parse_found_devices(&page.body),
            Ok(_) => {
                run.result = HdmiTestResult::None(NoHdmiTestResult::NotRead);
                return Ok(run);
            }
            Err(reason) => {
                run.result = HdmiTestResult::None(reason);
                return Ok(run);
            }
        };
        let Ok(found) = found else {
            run.result = HdmiTestResult::None(NoHdmiTestResult::NotRead);
            return Ok(run);
        };
        run.television_hdcp = Some(found.television_hdcp);
        if !found.inputs.contains(index) {
            return Ok(run);
        }
        let page = HdmiTestPage::Input(index);
        let test = match self.run_test_page(page, INPUT_TEST_LIMIT, watch).await {
            Ok(test) => test,
            // What the search found is new and stays.
            Err(error) => {
                tracing::warn!(%error, "HDMI input test not started after the search");
                run.result = HdmiTestResult::None(NoHdmiTestResult::NotRead);
                return Ok(run);
            }
        };
        run.result = test_result(page, &test.result);
        run.is_ended &= test.is_ended;
        if let Ok(page) = &test.result {
            run.signals = parse_tested_signals(&page.body).ok();
        }
        Ok(run)
    }

    /// Starts `page`, follows it to its result for at most `limit` and ends it. An error means
    /// that nothing was started.
    pub(crate) async fn run_test_page(
        &self,
        page: HdmiTestPage,
        limit: Duration,
        watch: &Watch<'_>,
    ) -> Result<PageRun, Error> {
        let before = self.status_before_start(page).await?;
        let started = {
            let _turn = self.take_turn_after_all().await?;
            if let Err(reason) = watch.check() {
                return Ok(PageRun::not_started(reason));
            }
            let url = self.test_url(AJAX_SET_SUFFIX, &page.start_query()).await?;
            self.http()?.get(&url).await
        };
        let result = match started {
            // Without an answer the start may have been taken all the same; the page tells.
            Ok(_) | Err(Error::Connection(_)) => {
                let following = self.follow_test_page(page, before, watch);
                tokio::time::timeout(limit, following)
                    .await
                    .unwrap_or(Err(NoHdmiTestResult::TimedOut))
            }
            Err(error) => {
                tracing::warn!(%error, ?page, "HDMI test not started");
                Err(NoHdmiTestResult::NotRead)
            }
        };
        let is_ended = self.end_test_page(page).await;
        Ok(PageRun {
            result,
            was_started: true,
            is_ended,
        })
    }

    /// Refuses while the page runs a test. A result nobody acknowledged is acknowledged; the
    /// status it leaves is handed back, as the page may go on showing it.
    async fn status_before_start(&self, page: HdmiTestPage) -> Result<Option<u16>, Error> {
        let mut status = self.read_test_status(page).await?;
        let is_old_result = matches!(
            status.map(course_before_start),
            Some(HdmiTestCourse::Passed | HdmiTestCourse::Failed)
        );
        if is_old_result {
            self.end_test_page(page).await;
            status = self.read_test_status(page).await?;
        }
        if status.map(course_before_start) == Some(HdmiTestCourse::Running) {
            return Err(Error::HdmiTestRefused(HdmiTestRefusal::AlreadyRunning));
        }
        // The page of an input was never seen before a start; the others tell their status then.
        let may_lack_it = matches!(page, HdmiTestPage::Input(_));
        if status.is_none() && !may_lack_it {
            return Err(Error::Malformed(
                "HDMI test page without a status".to_owned(),
            ));
        }
        Ok(status)
    }

    /// Until the page was seen running, its status from `before` the start says nothing yet.
    async fn follow_test_page(
        &self,
        page: HdmiTestPage,
        before: Option<u16>,
        watch: &Watch<'_>,
    ) -> Result<PageResult, NoHdmiTestResult> {
        let mut has_run = false;
        loop {
            tokio::time::sleep(POLL_INTERVAL).await;
            let body = self.read_test_page(page).await;
            // Asked after the page: what it told while the source changed could be about either.
            watch.check()?;
            let status = body.and_then(|body| Ok((parse_hdmi_test_status(&body)?, body)));
            let Ok((Some(status), body)) = status else {
                return Err(NoHdmiTestResult::NotRead);
            };
            let course = page.course(status);
            if course == HdmiTestCourse::Running {
                has_run = true;
                continue;
            }
            let is_from_before = course == HdmiTestCourse::Idle || Some(status) == before;
            if !has_run && is_from_before {
                continue;
            }
            if course == HdmiTestCourse::Idle {
                return Err(NoHdmiTestResult::EndedElsewhere);
            }
            return Ok(PageResult {
                is_passed: course == HdmiTestCourse::Passed,
                status,
                body,
            });
        }
    }

    /// Whether the receiver took every step of the end.
    pub(crate) async fn end_test_page(&self, page: HdmiTestPage) -> bool {
        let mut is_ended = true;
        for query in page.end_queries() {
            is_ended &= self.send_end(&query).await;
        }
        if !is_ended {
            tracing::warn!(?page, "HDMI test not ended");
        }
        is_ended
    }

    async fn send_end(&self, query: &str) -> bool {
        for attempt in 1..=END_ATTEMPTS {
            let sent = async {
                let _turn = self.take_turn_for_an_end().await;
                let url = self.test_url(AJAX_SET_SUFFIX, query).await?;
                self.http()?.get(&url).await
            };
            match sent.await {
                Ok(_) => return true,
                Err(error) => tracing::debug!(%error, attempt, "end of an HDMI test not taken"),
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        false
    }

    /// The end goes out also after the actor stopped, whose queue then holds nothing.
    async fn take_turn_for_an_end(&self) -> MutexGuard<'_, ()> {
        match self.take_turn().await {
            Ok(turn) => turn,
            Err(_) => self.turn.lock().await,
        }
    }

    async fn read_test_status(&self, page: HdmiTestPage) -> Result<Option<u16>, Error> {
        let body = self.read_test_page(page).await?;
        Ok(parse_hdmi_test_status(&body)?)
    }

    async fn read_test_page(&self, page: HdmiTestPage) -> Result<String, Error> {
        let _turn = self.take_turn().await?;
        let url = self.test_url(AJAX_SUFFIX, &page.read_query()).await?;
        self.http()?.get(&url).await
    }

    pub(crate) async fn read_cable_test(&self) -> Result<CableTestPage, Error> {
        let body = self.read_test_page(HdmiTestPage::Cable).await?;
        Ok(parse_cable_test(&body)?)
    }

    /// Also after the actor stopped, as a part of the end of a cable test.
    pub(crate) async fn read_hdmi_limits(&self) -> Result<HdmiLimits, Error> {
        let _turn = self.take_turn_for_an_end().await;
        let url = self.test_url(AJAX_SUFFIX, &hdmi_limits_query()).await?;
        Ok(parse_hdmi_limits(&self.http()?.get(&url).await?)?)
    }

    /// Sets one limit of one source back; belongs to the end of a test like its last step.
    pub(crate) async fn set_hdmi_limit(
        &self,
        source: &str,
        limit: &str,
        code: &str,
    ) -> Result<(), Error> {
        let _turn = self.take_turn_for_an_end().await;
        let query = hdmi_limit_query(source, limit, code);
        let url = self.test_url(AJAX_SET_SUFFIX, &query).await?;
        self.http()?.get(&url).await.map(|_| ())
    }

    async fn test_url(&self, suffix: &str, query: &str) -> Result<String, Error> {
        let base = self.web_control_base().await?;
        Ok(format!(
            "{base}{AJAX_PREFIX}{HDMI_TESTS_AREA}{suffix}?{query}"
        ))
    }
}

fn test_result(
    page: HdmiTestPage,
    result: &Result<PageResult, NoHdmiTestResult>,
) -> HdmiTestResult {
    match result {
        Ok(result) if result.is_passed => HdmiTestResult::Passed,
        Ok(result) => HdmiTestResult::Failed(page.fault(result.status)),
        Err(reason) => HdmiTestResult::None(*reason),
    }
}
