//! The receiver's cable test. It lifts the maximum resolution of the source playing and leaves it
//! so; putting that back turns the 4K/8K format into a custom one, and only sending the format
//! puts both right (X3800H, 2026-12-25).

use std::collections::BTreeSet;
use std::time::Duration;

use denon_protocol::{
    Command, HDMI_SETTING_SOURCES, HdcpSetting, HdmiLimits, HdmiTestPage, KnownSource, QueryTarget,
    ReceiverState, SignalFormat, Source, TESTED_SOCKETS, offers_hdmi_diagnostics, parse_cable_test,
    web_source_index,
};
use tokio::time::Instant;

use super::{ReceiverHandle, identity_told_by};
use crate::cable_test::{
    CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, HdmiDifference, HdmiSettings,
};
use crate::connection::ConnectionState;
use crate::error::Error;
use crate::hdmi_test::{HdmiTestRefusal, NoHdmiTestResult, PageRun, Watch, check_cable_test};

/// It took 14 s (X3800H, 2026-12-25).
const CABLE_TEST_LIMIT: Duration = Duration::from_secs(90);
/// How often the settings are put back and read again before the record has to stay.
const RESTORE_ROUNDS: usize = 2;
/// How long a lost connection is waited for before the record takes over.
const CONNECTION_PATIENCE: Duration = Duration::from_secs(60);
/// A limit set on its own turned the format custom after 0.1 s (X3800H, 2026-12-25). A format sent
/// before that would be undone by it.
const CUSTOM_FORMAT_PATIENCE: Duration = Duration::from_secs(10);
const FORMAT_POLL: Duration = Duration::from_secs(1);
/// Between the last set and the look whether everything is right.
const SETTLING_TIME: Duration = Duration::from_secs(1);

impl ReceiverHandle {
    /// Reads every HDMI setting a cable test may change. The test is refused with anything
    /// missing: what was not read could not be put back.
    pub async fn prepare_cable_test(&self) -> Result<CableTestRecord, Error> {
        let _only_test = self.auxiliary.only_hdmi_test()?;
        self.check_source_to_test()?;
        let not_read = Error::HdmiTestRefused(HdmiTestRefusal::SettingsNotRead);
        let settings = self.read_hdmi_settings().await.map_err(|error| {
            tracing::warn!(%error, "HDMI settings before a cable test not read");
            not_read.clone()
        })?;
        // Again with the format just read.
        let source = self.check_source_to_test()?;
        let identity = self.snapshot.borrow().state.identity.clone();
        let record = CableTestRecord::new(identity.as_ref(), source, settings).ok_or(not_read)?;
        self.check_cable_page(&record).await?;
        Ok(record)
    }

    fn check_source_to_test(&self) -> Result<KnownSource, Error> {
        let now = self.snapshot.borrow();
        check_cable_test(now.connection, &now.state, now.capabilities.as_ref())
            .map_err(Error::HdmiTestRefused)
    }

    /// Runs the cable test on the source of `record`, which the caller has kept safe before, and
    /// puts the settings back whatever comes of the test. Goes on when its caller goes away.
    pub async fn run_cable_test(&self, record: &CableTestRecord) -> Result<CableTestRun, Error> {
        let (handle, record) = (self.clone(), record.clone());
        let test = tokio::spawn(async move { handle.cable_test_to_its_end(&record).await });
        test.await.map_err(|_| Error::Shutdown)?
    }

    /// Puts the settings of `record` back, left by a test whose own undoing failed or was cut off.
    /// Only online, and only on the receiver the record belongs to.
    pub async fn restore_after_cable_test(
        &self,
        record: &CableTestRecord,
    ) -> Result<CableTestRestore, Error> {
        let (handle, record) = (self.clone(), record.clone());
        let restore = tokio::spawn(async move {
            let _only_test = handle.auxiliary.only_hdmi_test()?;
            handle.require_receiver_of(&record)?;
            // The test itself may have been cut off, too.
            handle.auxiliary.end_test_page(HdmiTestPage::Cable).await;
            Ok(handle.put_back(&record).await)
        });
        restore.await.map_err(|_| Error::Shutdown)?
    }

    /// What a cable test left different from `record`; sends queries only.
    pub async fn differences_after_cable_test(
        &self,
        record: &CableTestRecord,
    ) -> Result<Vec<HdmiDifference>, Error> {
        let _only_test = self.auxiliary.only_hdmi_test()?;
        self.require_receiver_of(record)?;
        let now = self.read_hdmi_settings().await?;
        self.require_receiver_of(record)?;
        Ok(record.differences(&now))
    }

    fn require_receiver_of(&self, record: &CableTestRecord) -> Result<(), Error> {
        if self.snapshot.borrow().connection != ConnectionState::Online {
            return Err(Error::HdmiTestRefused(HdmiTestRefusal::Offline));
        }
        if self.is_receiver_of(record) != Some(true) {
            let reason = "the HDMI settings kept are those of another receiver";
            return Err(Error::Unsupported(reason.to_owned()));
        }
        Ok(())
    }

    async fn cable_test_to_its_end(&self, record: &CableTestRecord) -> Result<CableTestRun, Error> {
        let _only_test = self.auxiliary.only_hdmi_test()?;
        let page = match self.start_cable_test(record).await {
            Ok(page) if page.was_started => page,
            Ok(page) => {
                let reason = page.result.err().unwrap_or(NoHdmiTestResult::NotRead);
                return Ok(not_started(CableTestFailure::NoResult(reason)));
            }
            Err(error) => {
                tracing::warn!(%error, "cable test not started");
                let refusal = match error {
                    Error::HdmiTestRefused(refusal) => Some(refusal),
                    _ => None,
                };
                return Ok(not_started(CableTestFailure::NotStarted(refusal)));
            }
        };
        let rates = page.result.and_then(|page| {
            let rates = parse_cable_test(&page.body).map(|page| page.rates);
            let rates = rates.unwrap_or_default();
            let is_told = page.is_passed && !rates.is_empty();
            is_told.then_some(rates).ok_or(NoHdmiTestResult::NotRead)
        });
        Ok(CableTestRun {
            result: rates.map_err(CableTestFailure::NoResult),
            is_ended: page.is_ended,
            restore: self.put_back(record).await,
        })
    }

    /// An error means that nothing was started.
    async fn start_cable_test(&self, record: &CableTestRecord) -> Result<PageRun, Error> {
        let not_read = Error::HdmiTestRefused(HdmiTestRefusal::SettingsNotRead);
        let source = record.source().ok_or(not_read.clone())?;
        let watch = Watch {
            snapshot: &self.snapshot,
            source,
        };
        if let Err(reason) = watch.check() {
            return Ok(PageRun::not_started(reason));
        }
        if self.is_receiver_of(record) != Some(true) {
            return Err(not_read);
        }
        self.check_cable_page(record).await?;
        let page = HdmiTestPage::Cable;
        self.auxiliary
            .run_test_page(page, CABLE_TEST_LIMIT, &watch)
            .await
    }

    /// Whether the receiver would test the cable the guide describes, on the source of `record`
    /// and with the maximum resolution kept there.
    async fn check_cable_page(&self, record: &CableTestRecord) -> Result<(), Error> {
        let page = self.auxiliary.read_cable_test().await?;
        if page.sockets != TESTED_SOCKETS {
            return Err(Error::HdmiTestRefused(HdmiTestRefusal::OtherSockets));
        }
        let index = record.source().and_then(web_source_index);
        let is_recorded = index == Some(page.source.as_str())
            && record.maximum_code() == Some(page.maximum.as_str());
        if !is_recorded {
            return Err(Error::HdmiTestRefused(HdmiTestRefusal::SettingsNotRead));
        }
        Ok(())
    }

    /// Brings back what `record` tells to put back, writing only what differs from it.
    async fn put_back(&self, record: &CableTestRecord) -> CableTestRestore {
        let mut turning_custom = BTreeSet::new();
        // At once, before anything over Telnet: the web may answer while that connection is gone.
        self.put_limits_back(record, &mut turning_custom).await;
        let mut outcome = CableTestRestore::NotRead;
        for _ in 0..RESTORE_ROUNDS {
            if !self.wait_for_receiver_of(record).await {
                return CableTestRestore::NotRead;
            }
            outcome = self.put_back_once(record, &mut turning_custom).await;
            if outcome == CableTestRestore::Done {
                break;
            }
        }
        outcome
    }

    async fn put_back_once(
        &self,
        record: &CableTestRecord,
        turning_custom: &mut BTreeSet<Source>,
    ) -> CableTestRestore {
        self.put_limits_back(record, turning_custom).await;
        self.wait_for_custom_formats(turning_custom).await;
        self.send_formats_and_hdcp(record).await;
        tokio::time::sleep(SETTLING_TIME).await;
        self.compare(record).await
    }

    async fn compare(&self, record: &CableTestRecord) -> CableTestRestore {
        let settings = self.read_hdmi_settings().await;
        // Another one may hold the same settings and says nothing about this one.
        if self.is_receiver_of(record) != Some(true) {
            return CableTestRestore::NotRead;
        }
        match settings {
            Ok(now) if record.differences(&now).is_empty() => CableTestRestore::Done,
            Ok(_) => CableTestRestore::Different,
            Err(error) => {
                tracing::warn!(%error, "HDMI settings after a cable test not read");
                CableTestRestore::NotRead
            }
        }
    }

    /// Whether the receiver of `record` answers at its address now. Asked over the web, as Telnet
    /// may not have noticed yet that the address went to another one.
    async fn answers_as_receiver_of(&self, record: &CableTestRecord) -> bool {
        let told = match self.auxiliary.read_capabilities().await {
            Ok(told) if told.mac.is_some() => told,
            _ => return self.is_receiver_of(record) == Some(true),
        };
        record.belongs_to(&identity_told_by(&told))
    }

    /// Writes the old code of every limit that differs, to no other receiver. Adds the sources whose format that turns
    /// custom to `turning_custom`, also without an answer: the set may have been carried out.
    async fn put_limits_back(
        &self,
        record: &CableTestRecord,
        turning_custom: &mut BTreeSet<Source>,
    ) {
        let now = match self.auxiliary.read_hdmi_limits().await {
            Ok(now) => now,
            Err(error) => return tracing::warn!(%error, "HDMI limits not read"),
        };
        if !self.answers_as_receiver_of(record).await {
            return tracing::warn!("HDMI limits not put back: not surely the same receiver");
        }
        let now = HdmiSettings::without_lists(&ReceiverState::default(), now);
        let sources = HDMI_SETTING_SOURCES.into_iter();
        for source in sources.filter(|source| record.concerns(*source, &now)) {
            let index = web_source_index(source).unwrap_or_default();
            let before = record.settings.limits.get(index).into_iter().flatten();
            for (limit, code) in before {
                let told = now.limits.get(index).and_then(|now| now.get(limit));
                if told.is_none_or(|told| told == code) {
                    continue;
                }
                turning_custom.insert(Source::Known(source));
                let set = self.auxiliary.set_hdmi_limit(index, limit, code).await;
                if let Err(error) = set {
                    tracing::warn!(%error, ?source, limit, "HDMI limit not put back");
                }
            }
        }
    }

    /// Empties `sources` once each has a custom format, or none came for long enough.
    async fn wait_for_custom_formats(&self, sources: &mut BTreeSet<Source>) {
        let given_up_at = Instant::now() + CUSTOM_FORMAT_PATIENCE;
        while !sources.is_empty() && Instant::now() < given_up_at {
            let query = Command::Query(QueryTarget::SourceSignalFormats);
            if let Err(error) = self.send(query).await {
                tracing::debug!(%error, "4K/8K formats not read");
            }
            let state = self.snapshot.borrow().state.clone();
            sources.retain(|source| {
                let info = state.sources.get(&source.to_string());
                info.is_none_or(|info| info.signal_format != Some(SignalFormat::Custom))
            });
            if !sources.is_empty() {
                tokio::time::sleep(FORMAT_POLL).await;
            }
        }
        sources.clear();
    }

    /// Whether that worked, the comparison tells. The formats last: a custom one ends only with its
    /// own set.
    async fn send_formats_and_hdcp(&self, record: &CableTestRecord) {
        // Without the page only the source tested is known to be concerned.
        let limits = self.auxiliary.read_hdmi_limits().await.unwrap_or_default();
        let hdcp = |state: &ReceiverState| hdcp_sets(record, state, &limits);
        self.send_after(record, QueryTarget::SourceHdcp, hdcp).await;
        let formats = |state: &ReceiverState| format_sets(record, state, &limits);
        self.send_after(record, QueryTarget::SourceSignalFormats, formats)
            .await;
    }

    /// Reads `list` and sends what `sets` makes of it; nothing without the list, and nothing to another
    /// receiver: the address may have gone to one since the restore began.
    async fn send_after(
        &self,
        record: &CableTestRecord,
        list: QueryTarget,
        sets: impl FnOnce(&ReceiverState) -> Vec<Command>,
    ) {
        if let Err(error) = self.send(Command::Query(list)).await {
            return tracing::warn!(%error, "HDMI settings not read");
        }
        let sets = sets(&self.snapshot.borrow().state);
        for command in sets {
            if self.is_receiver_of(record) != Some(true) {
                return tracing::warn!("HDMI settings not put back: not surely the same receiver");
            }
            if let Err(error) = self.send(command).await {
                tracing::warn!(%error, "HDMI setting not put back");
            }
        }
    }

    /// Whether the receiver `record` belongs to is online again; false after a while, when another
    /// one answers and when the application closes.
    async fn wait_for_receiver_of(&self, record: &CableTestRecord) -> bool {
        let mut snapshots = self.snapshot.clone();
        let is_ready = async {
            loop {
                snapshots.borrow_and_update();
                match self.is_receiver_of(record) {
                    Some(is_same) => return is_same,
                    None if snapshots.changed().await.is_err() => return false,
                    None => {}
                }
            }
        };
        tokio::time::timeout(CONNECTION_PATIENCE, is_ready)
            .await
            .unwrap_or(false)
    }

    /// `None` until a receiver is online and has told who it is.
    fn is_receiver_of(&self, record: &CableTestRecord) -> Option<bool> {
        let now = self.snapshot.borrow();
        let is_ready = now.connection == ConnectionState::Online
            && offers_hdmi_diagnostics(now.capabilities.as_ref());
        let identity = now.state.identity.as_ref().filter(|_| is_ready)?;
        Some(record.belongs_to(identity))
    }

    async fn read_hdmi_settings(&self) -> Result<HdmiSettings, Error> {
        let limits = self.auxiliary.read_hdmi_limits().await?;
        let answered = self.read_hdmi_diagnostics().await?;
        let missing = HdmiSettings::queries().find(|query| !answered.contains(query));
        if let Some(missing) = missing {
            let command = missing.telnet().to_owned();
            return Err(Error::Unconfirmed { command });
        }
        Ok(HdmiSettings::told(&self.snapshot.borrow().state, limits))
    }
}

fn not_started(reason: CableTestFailure) -> CableTestRun {
    CableTestRun {
        result: Err(reason),
        is_ended: true,
        restore: CableTestRestore::NothingSent,
    }
}

/// The sets that bring HDCP to `record`, without those the receiver does not take: another value,
/// or a source outside `HDMI_SETTING_SOURCES` (TV Audio, CD).
fn hdcp_sets(record: &CableTestRecord, state: &ReceiverState, limits: &HdmiLimits) -> Vec<Command> {
    let now = HdmiSettings::without_lists(state, limits.clone());
    let sources = HDMI_SETTING_SOURCES.into_iter();
    let concerned = sources.filter(|source| record.concerns(*source, &now));
    let sets = concerned.filter_map(|source| {
        let setting = HdcpSetting::parse(record.settings.hdcp.get(source.token())?);
        let told = now.hdcp.get(source.token())?;
        let is_due = setting.is_settable() && told != setting.token();
        is_due.then_some(Command::SetSourceHdcp {
            source: Source::Known(source),
            setting,
        })
    });
    sets.collect()
}

/// `hdcp_sets` for the 4K/8K formats; a custom one comes with its limits instead.
fn format_sets(
    record: &CableTestRecord,
    state: &ReceiverState,
    limits: &HdmiLimits,
) -> Vec<Command> {
    let now = HdmiSettings::without_lists(state, limits.clone());
    let sources = HDMI_SETTING_SOURCES.into_iter();
    let concerned = sources.filter(|source| record.concerns(*source, &now));
    let sets = concerned.filter_map(|source| {
        let format = SignalFormat::parse(record.settings.formats.get(source.token())?);
        let told = now.formats.get(source.token())?;
        let is_due = format.is_settable() && told != format.token();
        is_due.then_some(Command::SetSourceSignalFormat {
            source: Source::Known(source),
            format,
        })
    });
    sets.collect()
}
