//! What the receiver's cable test needs and leaves: the HDMI settings from before it, which the
//! caller keeps until they are back, and what came of it.

use std::collections::BTreeMap;

use denon_protocol::{
    CableRate, HdmiLimits, HdmiList, Identity, KnownSource, MAXIMUM_RESOLUTION_ITEM, QueryTarget,
    ReceiverState, SignalFormat, Source, web_source_index,
};
use serde::{Deserialize, Serialize};

use crate::hdmi_test::{HdmiTestRefusal, NoHdmiTestResult};
use crate::receiver_mark::ReceiverMark;

/// The settings the test or its undoing can change, as the receiver tells them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HdmiSettings {
    pub limits: HdmiLimits,
    /// The token of the 4K/8K format, by source.
    pub formats: BTreeMap<String, String>,
    pub hdcp: BTreeMap<String, String>,
    /// The value for each source, by the machine name of the list.
    lists: BTreeMap<String, BTreeMap<String, String>>,
}

impl HdmiSettings {
    /// The Telnet lists these settings are taken from; the results of input tests are none.
    pub fn queries() -> impl Iterator<Item = QueryTarget> {
        setting_lists()
            .map(|list| QueryTarget::SetupValues(list.setup_query()))
            .chain([QueryTarget::SourceSignalFormats, QueryTarget::SourceHdcp])
    }

    /// Once every one of `queries` was answered.
    pub fn told(state: &ReceiverState, limits: HdmiLimits) -> Self {
        let of_sources = |value: fn(&denon_protocol::SourceInfo) -> Option<&str>| {
            let told = state
                .sources
                .iter()
                .filter_map(|(source, info)| Some((source.clone(), value(info)?.to_owned())));
            told.collect()
        };
        let lists = setting_lists().map(|list| {
            let entries = state.setup_values.get(&list.kind());
            let entries = entries.map(|value| value.entries()).unwrap_or_default();
            let values = entries
                .iter()
                .map(|entry| (entry.name.clone(), entry.value.clone()));
            (list.kind().slug().to_owned(), values.collect())
        });
        Self {
            limits,
            formats: of_sources(|info| info.signal_format.as_ref().map(SignalFormat::token)),
            hdcp: of_sources(|info| info.hdcp.as_ref().map(|setting| setting.token())),
            lists: lists.collect(),
        }
    }

    /// Whether every value of `before` is told again. A value only told now says nothing about
    /// the time before.
    pub fn hold(&self, before: &Self) -> bool {
        let holds = |now: &BTreeMap<String, String>, before: &BTreeMap<String, String>| {
            before
                .iter()
                .all(|(name, value)| now.get(name) == Some(value))
        };
        let hold = |now: &HdmiLimits, before: &HdmiLimits| {
            before
                .iter()
                .all(|(name, values)| now.get(name).is_some_and(|now| holds(now, values)))
        };
        hold(&self.limits, &before.limits)
            && holds(&self.formats, &before.formats)
            && holds(&self.hdcp, &before.hdcp)
            && hold(&self.lists, &before.lists)
    }

    fn is_complete_for(&self, source: KnownSource) -> bool {
        let token = source.token();
        let limits = web_source_index(source).and_then(|index| self.limits.get(index));
        limits.is_some_and(|limits| limits.contains_key(MAXIMUM_RESOLUTION_ITEM))
            && self.formats.contains_key(token)
            && self.hdcp.contains_key(token)
            && self.lists.values().all(|list| list.contains_key(token))
    }
}

fn setting_lists() -> impl Iterator<Item = HdmiList> {
    HdmiList::ALL
        .into_iter()
        .filter(|list| *list != HdmiList::InputTests)
}

/// The HDMI settings of one receiver from before its cable test. Whoever starts the test keeps it
/// where it outlives the application, and drops it only once the settings were read as right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CableTestRecord {
    receiver: ReceiverMark,
    /// The source the test runs on, by its Telnet name.
    source: String,
    pub(crate) settings: HdmiSettings,
}

impl CableTestRecord {
    /// `None` when a value of `source` is missing, or the receiver could not be recognised again.
    pub(crate) fn new(
        identity: Option<&Identity>,
        source: KnownSource,
        settings: HdmiSettings,
    ) -> Option<Self> {
        let receiver = ReceiverMark::of(identity?)?;
        settings.is_complete_for(source).then(|| Self {
            receiver,
            source: source.token().to_owned(),
            settings,
        })
    }

    pub fn belongs_to(&self, identity: &Identity) -> bool {
        self.receiver.is_of(identity)
    }

    /// The name of its receiver in a file; tells neither serial number nor address.
    pub fn key(&self) -> &str {
        self.receiver.key()
    }

    /// The source the test runs on.
    pub fn source(&self) -> Option<KnownSource> {
        match Source::from_token(&self.source) {
            Source::Known(source) => Some(source),
            Source::Unknown(_) => None,
        }
    }

    /// The 4K/8K format its source had.
    pub fn format(&self) -> Option<SignalFormat> {
        let token = self.settings.formats.get(&self.source)?;
        Some(SignalFormat::parse(token))
    }

    /// The maximum resolution its source had, in the receiver's word.
    pub fn maximum(&self) -> Option<&str> {
        let list = HdmiList::MaximumResolution.kind().slug();
        let value = self.settings.lists.get(list)?.get(&self.source)?;
        Some(value)
    }

    /// The code of that maximum resolution on the web page.
    pub(crate) fn maximum_code(&self) -> Option<&str> {
        let limits = self
            .settings
            .limits
            .get(web_source_index(self.source()?)?)?;
        limits.get(MAXIMUM_RESOLUTION_ITEM).map(String::as_str)
    }
}

/// Why a cable test has no result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CableTestFailure {
    /// Nothing was sent; the reason where one is known.
    NotStarted(Option<HdmiTestRefusal>),
    NoResult(NoHdmiTestResult),
}

/// Whether the HDMI settings are as before the test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CableTestRestore {
    /// Every value was read as it was.
    Done,
    /// Some value still differs.
    Different,
    /// The receiver could not be asked, or did not answer.
    NotRead,
    /// The test was never started, so it left nothing behind.
    NothingSent,
}

/// A setting that is not as before the test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HdmiDifference {
    pub source: KnownSource,
    pub setting: HdmiSetting,
    /// In the receiver's word.
    pub before: String,
    /// `None` where only the web page tells the difference, in codes.
    pub now: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HdmiSetting {
    SignalFormat,
    Hdcp,
    List(HdmiList),
}

/// A cable test and the undoing of what it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CableTestRun {
    /// Whether each rate passed.
    pub result: Result<BTreeMap<CableRate, bool>, CableTestFailure>,
    /// Whether the receiver took the end of the test.
    pub is_ended: bool,
    pub restore: CableTestRestore,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(entries: &[(&str, &str)]) -> BTreeMap<String, String> {
        let owned = |(name, value): &(&str, &str)| ((*name).to_owned(), (*value).to_owned());
        entries.iter().map(owned).collect()
    }

    fn set(values: &mut BTreeMap<String, String>, name: &str, value: &str) {
        values.insert(name.to_owned(), value.to_owned());
    }

    fn settings() -> HdmiSettings {
        let lists = setting_lists().map(|list| {
            let entries = values(&[("MPLAY", "NO"), ("BD", "NO")]);
            (list.kind().slug().to_owned(), entries)
        });
        HdmiSettings {
            limits: BTreeMap::from([("5".to_owned(), values(&[("2", "6"), ("4", "2")]))]),
            formats: values(&[("MPLAY", "ENH"), ("BD", "CTM")]),
            hdcp: values(&[("MPLAY", "AUT"), ("BD", "2P3")]),
            lists: lists.collect(),
        }
    }

    #[test]
    fn a_difference_anywhere_is_seen() {
        let before = settings();
        assert!(settings().hold(&before));
        let changes: [fn(&mut HdmiSettings); 7] = [
            |now| set(now.limits.get_mut("5").unwrap(), "4", "1"),
            |now| set(&mut now.formats, "BD", "ENH"),
            |now| set(&mut now.hdcp, "BD", "AUT"),
            |now| now.limits.clear(),
            |now| drop(now.formats.remove("BD")),
            |now| drop(now.hdcp.remove("BD")),
            |now| now.lists.clear(),
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let mut now = settings();
            change(&mut now);
            assert!(!now.hold(&before), "{index}");
        }
        let mut now = settings();
        set(&mut now.formats, "CD", "STD");
        assert!(now.hold(&before), "a source told only now");
    }

    #[test]
    fn a_record_needs_every_value_of_its_source_and_a_known_receiver() {
        let identity = Identity {
            model: "AVC-X3800H".to_owned(),
            mac: None,
            serial: Some("SERIAL".to_owned()),
            firmware: BTreeMap::new(),
        };
        let player = KnownSource::MediaPlayer;
        let record = CableTestRecord::new(Some(&identity), player, settings()).expect("record");
        assert_eq!(record.maximum_code(), Some("6"));
        assert_eq!(record.maximum(), Some("NO"));
        assert_eq!(CableTestRecord::new(None, player, settings()), None);
        let nameless = Identity {
            serial: None,
            ..identity.clone()
        };
        assert_eq!(
            CableTestRecord::new(Some(&nameless), player, settings()),
            None
        );
        let losses: [fn(&mut HdmiSettings); 4] = [
            |settings| settings.limits.clear(),
            |settings| drop(settings.formats.remove("MPLAY")),
            |settings| drop(settings.hdcp.remove("MPLAY")),
            |settings| {
                let list = settings.lists.values_mut().next();
                list.unwrap().remove("MPLAY");
            },
        ];
        for lose in losses {
            let mut settings = settings();
            lose(&mut settings);
            assert_eq!(
                CableTestRecord::new(Some(&identity), player, settings),
                None
            );
        }
    }
}
