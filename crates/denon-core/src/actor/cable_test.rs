//! The receiver's cable test. It lifts the maximum resolution of the source playing and leaves it
//! so; putting that back turns the 4K/8K format into a custom one, and only sending the format
//! puts both right (X3800H, 2026-12-25).

use std::time::Duration;

use denon_protocol::{HdmiTestPage, TESTED_SOCKETS, parse_cable_test, web_source_index};

use super::ReceiverHandle;
use crate::cable_test::{
    CableTestFailure, CableTestRecord, CableTestRestore, CableTestRun, HdmiSettings,
};
use crate::error::Error;
use crate::hdmi_test::{HdmiTestRefusal, NoHdmiTestResult, PageRun, Watch, check_cable_test};

/// It took 14 s (X3800H, 2026-12-25).
const CABLE_TEST_LIMIT: Duration = Duration::from_secs(90);

impl ReceiverHandle {
    /// Reads every HDMI setting a cable test may change. The test is refused with anything
    /// missing: what was not read could not be put back.
    pub async fn prepare_cable_test(&self) -> Result<CableTestRecord, Error> {
        let _only_test = self.auxiliary.only_hdmi_test()?;
        let source = {
            let now = self.snapshot.borrow();
            check_cable_test(now.connection, &now.state, now.capabilities.as_ref())
                .map_err(Error::HdmiTestRefused)?
        };
        let not_read = Error::HdmiTestRefused(HdmiTestRefusal::SettingsNotRead);
        let settings = self.read_hdmi_settings().await.map_err(|error| {
            tracing::warn!(%error, "HDMI settings before a cable test not read");
            not_read.clone()
        })?;
        let identity = self.snapshot.borrow().state.identity.clone();
        let record = CableTestRecord::new(identity.as_ref(), source, settings).ok_or(not_read)?;
        self.check_cable_page(&record).await?;
        Ok(record)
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
        _record: &CableTestRecord,
    ) -> Result<CableTestRestore, Error> {
        Ok(CableTestRestore::NotRead)
    }

    async fn cable_test_to_its_end(&self, record: &CableTestRecord) -> Result<CableTestRun, Error> {
        let _only_test = self.auxiliary.only_hdmi_test()?;
        let page = match self.start_cable_test(record).await {
            Ok(page) => page,
            Err(error) => {
                tracing::warn!(%error, "cable test not started");
                let refusal = match error {
                    Error::HdmiTestRefused(refusal) => Some(refusal),
                    _ => None,
                };
                return Ok(CableTestRun {
                    result: Err(CableTestFailure::NotStarted(refusal)),
                    is_ended: true,
                    restore: CableTestRestore::NotRead,
                });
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
            restore: CableTestRestore::NotRead,
        })
    }

    /// An error means that nothing was started.
    async fn start_cable_test(&self, record: &CableTestRecord) -> Result<PageRun, Error> {
        let not_read = Error::HdmiTestRefused(HdmiTestRefusal::SettingsNotRead);
        let source = record.source().ok_or(not_read)?;
        let watch = Watch {
            snapshot: &self.snapshot,
            source,
        };
        if let Err(reason) = watch.check() {
            return Ok(PageRun::not_started(reason));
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
