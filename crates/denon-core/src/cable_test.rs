//! What the receiver's cable test needs and leaves: the HDMI settings from before it, which the
//! caller keeps until they are back, and what came of it.

use std::collections::BTreeMap;

use denon_protocol::{
    CableRate, HdmiLimits, HdmiList, Identity, KnownSource, MAXIMUM_RESOLUTION_ITEM, QueryTarget,
    ReceiverState, SignalFormat, Source, UNLIMITED_RESOLUTION, hdmi_limit_list, web_source_index,
};
use serde::{Deserialize, Serialize};

use crate::hdmi_test::{HdmiTestRefusal, NoHdmiTestResult, can_restore_format};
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

    /// The settings every read tells, without the lists, which may be of an earlier one.
    pub fn without_lists(state: &ReceiverState, limits: HdmiLimits) -> Self {
        let of_sources = |value: fn(&denon_protocol::SourceInfo) -> Option<&str>| {
            let told = state
                .sources
                .iter()
                .filter_map(|(source, info)| Some((source.clone(), value(info)?.to_owned())));
            told.collect()
        };
        Self {
            limits,
            formats: of_sources(|info| info.signal_format.as_ref().map(SignalFormat::token)),
            hdcp: of_sources(|info| info.hdcp.as_ref().map(|setting| setting.token())),
            lists: BTreeMap::new(),
        }
    }

    /// Once every one of `queries` was answered.
    pub fn told(state: &ReceiverState, limits: HdmiLimits) -> Self {
        let lists = setting_lists().map(|list| {
            let entries = state.setup_values.get(&list.kind());
            let entries = entries.map(|value| value.entries()).unwrap_or_default();
            let values = entries
                .iter()
                .map(|entry| (entry.name.clone(), entry.value.clone()));
            (list.kind().slug().to_owned(), values.collect())
        });
        Self {
            lists: lists.collect(),
            ..Self::without_lists(state, limits)
        }
    }

    fn limits_of(&self, source: KnownSource) -> Option<&BTreeMap<String, String>> {
        self.limits.get(web_source_index(source)?)
    }

    fn maximum_code(&self, source: KnownSource) -> Option<&str> {
        let limits = self.limits_of(source)?;
        limits.get(MAXIMUM_RESOLUTION_ITEM).map(String::as_str)
    }

    fn listed(&self, list: HdmiList, source: KnownSource) -> Option<&str> {
        let values = self.lists.get(list.kind().slug())?;
        values.get(source.token()).map(String::as_str)
    }

    /// Whether the maximum resolution of `source` has no limit, as far as told.
    fn is_unlimited(&self, source: KnownSource) -> bool {
        let maximum = HdmiList::MaximumResolution;
        let word = self.listed(maximum, source);
        self.maximum_code(source) == Some(UNLIMITED_RESOLUTION)
            || word.is_some_and(|word| !maximum.is_limit(word))
    }

    fn is_custom(&self, source: KnownSource) -> bool {
        let format = self.formats.get(source.token());
        format.is_some_and(|token| SignalFormat::parse(token) == SignalFormat::Custom)
    }

    fn is_complete_for(&self, source: KnownSource) -> bool {
        let token = source.token();
        self.maximum_code(source).is_some()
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

    /// Whether the app can set the format of its source again; a test of another one is refused.
    pub fn is_restorable(&self) -> bool {
        let format = self.source().zip(self.format());
        format.is_some_and(|(source, format)| can_restore_format(source, &format))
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
        self.settings.maximum_code(self.source()?)
    }

    /// Whether `source` is one to put back: the one tested, and one switched to right at the start,
    /// whose limit the test lifted instead. That one has no limit now and had one before; once the
    /// limit is back, all of them are as before and only its format is a custom one. Everything
    /// else that differs is somebody's choice.
    pub(crate) fn concerns(&self, source: KnownSource, now: &HdmiSettings) -> bool {
        let before = &self.settings;
        let was_lifted = now.is_unlimited(source) && !before.is_unlimited(source);
        let has_limits_back =
            now.limits_of(source).is_some() && now.limits_of(source) == before.limits_of(source);
        let is_half_restored =
            has_limits_back && now.is_custom(source) && !before.is_custom(source);
        self.source() == Some(source) || was_lifted || is_half_restored
    }

    /// The settings to put back that are not in `now` as they were.
    pub(crate) fn differences(&self, now: &HdmiSettings) -> Vec<HdmiDifference> {
        let sources = KnownSource::ALL.iter().copied();
        let concerned = sources.filter(|source| self.concerns(*source, now));
        concerned
            .flat_map(|source| self.differences_of(source, now))
            .collect()
    }

    fn differences_of(&self, source: KnownSource, now: &HdmiSettings) -> Vec<HdmiDifference> {
        let before = &self.settings;
        let token = source.token();
        let compared = |setting, before: Option<&str>, now: Option<&str>| {
            let before = before.filter(|before| now != Some(before))?;
            Some(HdmiDifference {
                source,
                setting,
                before: before.to_owned(),
                now: now.map(str::to_owned),
            })
        };
        let value = |values: &'_ BTreeMap<String, String>| values.get(token).cloned();
        let format = compared(
            HdmiSetting::SignalFormat,
            value(&before.formats).as_deref(),
            value(&now.formats).as_deref(),
        );
        let hdcp = compared(
            HdmiSetting::Hdcp,
            value(&before.hdcp).as_deref(),
            value(&now.hdcp).as_deref(),
        );
        let lists = setting_lists().filter_map(|list| {
            let setting = HdmiSetting::List(list);
            compared(
                setting,
                before.listed(list, source),
                now.listed(list, source),
            )
        });
        let mut differences: Vec<HdmiDifference> =
            format.into_iter().chain(hdcp).chain(lists).collect();
        let codes = before.limits_of(source).into_iter().flatten();
        for (item, code) in codes {
            let told = now.limits_of(source).and_then(|limits| limits.get(item));
            let setting = hdmi_limit_list(item).map(HdmiSetting::List);
            let is_told = |known: &HdmiDifference| Some(known.setting) == setting;
            let Some(setting) = setting.filter(|_| told != Some(code)) else {
                continue;
            };
            if differences.iter().any(is_told) {
                continue;
            }
            let HdmiSetting::List(list) = setting else {
                continue;
            };
            differences.push(HdmiDifference {
                source,
                setting,
                before: before.listed(list, source).unwrap_or(code).to_owned(),
                now: None,
            });
        }
        differences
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

    fn record() -> CableTestRecord {
        let identity = Identity {
            model: "AVC-X3800H".to_owned(),
            mac: None,
            serial: Some("SERIAL".to_owned()),
            firmware: BTreeMap::new(),
        };
        let player = KnownSource::MediaPlayer;
        CableTestRecord::new(Some(&identity), player, settings()).expect("record")
    }

    #[test]
    fn a_difference_anywhere_of_the_source_tested_is_seen() {
        let record = record();
        assert!(record.differences(&settings()).is_empty());
        let changes: [fn(&mut HdmiSettings); 8] = [
            |now| set(now.limits.get_mut("5").unwrap(), "4", "1"),
            |now| set(&mut now.formats, "MPLAY", "STD"),
            |now| set(&mut now.hdcp, "MPLAY", "1P4"),
            |now| now.limits.clear(),
            |now| drop(now.formats.remove("MPLAY")),
            |now| drop(now.hdcp.remove("MPLAY")),
            |now| now.lists.clear(),
            |now| set(now.lists.get_mut("hdmi_hdr_limits").unwrap(), "MPLAY", "X"),
        ];
        for (index, change) in changes.into_iter().enumerate() {
            let mut now = settings();
            change(&mut now);
            assert!(!record.differences(&now).is_empty(), "{index}");
        }
    }

    #[test]
    fn another_source_without_a_limit_or_with_a_custom_format_before_does_not_count() {
        let mut record = record();
        let maximum = "hdmi_maximum_resolutions";
        let unlimited = values(&[("2", "1"), ("4", "2")]);
        record.settings.limits.insert("3".to_owned(), unlimited);
        set(record.settings.lists.get_mut(maximum).unwrap(), "BD", "NO");
        set(&mut record.settings.formats, "BD", "ENH");
        let mut now = record.settings.clone();
        set(&mut now.formats, "BD", "STD");
        assert!(!record.concerns(KnownSource::BluRay, &now), "no limit");

        set(&mut record.settings.formats, "BD", "CTM");
        let mut now = record.settings.clone();
        set(&mut now.hdcp, "BD", "1P4");
        assert!(!record.concerns(KnownSource::BluRay, &now), "custom");
    }

    #[test]
    fn another_source_counts_only_with_the_marks_of_the_test() {
        let mut record = record();
        let limited = values(&[("2", "6"), ("4", "2")]);
        record.settings.limits.insert("3".to_owned(), limited);
        set(&mut record.settings.formats, "BD", "ENH");
        let lists = &mut record.settings.lists;
        let maximum = lists.get_mut("hdmi_maximum_resolutions").unwrap();
        for source in ["BD", "TV"] {
            set(maximum, source, "4K18G");
        }
        type Change = fn(&mut HdmiSettings);
        let cases: [(&str, KnownSource, bool, Change); 6] = [
            ("lifted", KnownSource::BluRay, true, |now| {
                set(now.limits.get_mut("3").unwrap(), "2", "1");
            }),
            ("lifted, no page tells it", KnownSource::Tv, true, |now| {
                let maximum = now.lists.get_mut("hdmi_maximum_resolutions");
                set(maximum.unwrap(), "TV", "NO");
            }),
            ("limit back, format not", KnownSource::BluRay, true, |now| {
                set(&mut now.formats, "BD", "CTM");
            }),
            ("another format", KnownSource::BluRay, false, |now| {
                set(&mut now.formats, "BD", "STD");
            }),
            ("another limit", KnownSource::BluRay, false, |now| {
                set(&mut now.formats, "BD", "CTM");
                set(now.limits.get_mut("3").unwrap(), "2", "3");
            }),
            ("other HDCP", KnownSource::BluRay, false, |now| {
                set(&mut now.hdcp, "BD", "1P4");
            }),
        ];
        for (what, source, is_concerned, change) in cases {
            let mut now = record.settings.clone();
            change(&mut now);
            assert_eq!(record.concerns(source, &now), is_concerned, "{what}");
            let told = record.differences(&now);
            assert_eq!(!told.is_empty(), is_concerned, "{what}: {told:?}");
        }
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
