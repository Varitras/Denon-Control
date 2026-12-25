//! The cable test of the X3800H and the limits of its HDMI inputs as recorded on 2026-12-25: the
//! test lifts the maximum resolution of the source playing, and a limit set on its own turns the
//! 4K/8K format of its source into a custom one.

use std::sync::Mutex;
use std::time::Duration;

use denon_protocol::{
    HDMI_SETTING_SOURCES, HdmiLimits, MAXIMUM_RESOLUTION_ITEM, Source, parse_hdmi_limits,
    web_source_index,
};

use super::{fixture, lock};

pub(super) const CABLE_TYPE: &str = "7";
pub(super) const LIMITS_TYPE: &str = "8";
const CABLE_PAGE: &str = fixture!("http/ajax_advanced_7_x3800h.xml");
const FINISHED_CABLE_PAGE: &str = fixture!("http/ajax_advanced_7_finished_x3800h.xml");
const LIMITS_PAGE: &str = fixture!("http/ajax_advanced_8_x3800h.xml");
const FINISHED: u16 = 3;
const RECORDED_SOURCE: &str = "<Source>5<";
const RECORDED_PASSED: &str = ">1</Ct";

/// The code and the Telnet word of each maximum resolution seen.
const MAXIMUM_WORDS: [(&str, &str); 3] = [(UNLIMITED, "NO"), ("3", "1080P"), ("6", "4K18G")];
const UNLIMITED: &str = "1";
/// The web index and the Telnet name of the one entry of the limits that is no input.
const AUDIO: (&str, &str) = ("22", "AUD");

pub(super) struct CableTest {
    limits: Mutex<HdmiLimits>,
    /// Sets of a limit still to be answered with an error.
    refusals: Mutex<usize>,
    /// How long after a set of a limit the format of its source changes.
    format_delay: Mutex<Duration>,
    fails_every_rate: Mutex<bool>,
    /// Sets of a limit are carried out, but never answered.
    loses_answers: Mutex<bool>,
}

impl Default for CableTest {
    fn default() -> Self {
        let limits = parse_hdmi_limits(LIMITS_PAGE).expect("recorded page");
        Self {
            limits: Mutex::new(limits),
            refusals: Mutex::default(),
            format_delay: Mutex::default(),
            fails_every_rate: Mutex::default(),
            loses_answers: Mutex::default(),
        }
    }
}

impl CableTest {
    /// The page of the cable test with `status`, while `playing` plays.
    pub(super) fn cable_page(&self, status: u16, playing: &str) -> String {
        let mut page = CABLE_PAGE.replace("<Status>1<", &format!("<Status>{status}<"));
        if status == FINISHED {
            page = FINISHED_CABLE_PAGE.to_owned();
            if *lock(&self.fails_every_rate) {
                page = page.replace(RECORDED_PASSED, ">2</Ct");
            }
        }
        let index = index_of(playing).unwrap_or_default();
        let maximum = self.maximum(index).unwrap_or_default();
        let recorded = page
            .split("<MaxResolution>")
            .nth(1)
            .and_then(|rest| rest.split('<').next())
            .expect("recorded maximum")
            .to_owned();
        page.replace(RECORDED_SOURCE, &format!("<Source>{index}<"))
            .replace(
                &format!("<MaxResolution>{recorded}<"),
                &format!("<MaxResolution>{maximum}<"),
            )
    }

    pub(super) fn limits_page(&self) -> String {
        let limits = lock(&self.limits);
        let sources = limits.iter().map(|(index, items)| {
            let items = items
                .iter()
                .map(|(item, code)| format!("<Item index=\"{item}\" display=\"3\">{code}</Item>"));
            let items: String = items.collect();
            format!("<Source index=\"{index}\" display=\"3\"><List>{items}</List></Source>")
        });
        let sources: String = sources.collect();
        format!("<HDMIDiagLimitMode mode=\"edid_all\">{sources}</HDMIDiagLimitMode>")
    }

    /// The code of every limit, as `source limit code`.
    pub(super) fn codes(&self) -> Vec<String> {
        let limits = lock(&self.limits);
        let codes = limits.iter().flat_map(|(source, items)| {
            let code = move |(item, code): (&String, &String)| format!("{source} {item} {code}");
            items.iter().map(code)
        });
        codes.collect()
    }

    fn maximum(&self, index: &str) -> Option<String> {
        let limits = lock(&self.limits);
        limits.get(index)?.get(MAXIMUM_RESOLUTION_ITEM).cloned()
    }

    /// Lifts the maximum resolution of the source `playing`; whether it has one.
    pub(super) fn lift(&self, playing: &str) -> bool {
        let Some(index) = index_of(playing) else {
            return false;
        };
        self.store(index, MAXIMUM_RESOLUTION_ITEM, UNLIMITED)
    }

    /// Carries out a set of one limit; the Telnet name of its source, or `None` for a set the
    /// receiver answers with an error.
    pub(super) fn set(&self, data: &str) -> Option<String> {
        let refusals = &mut *lock(&self.refusals);
        if *refusals > 0 {
            *refusals -= 1;
            return None;
        }
        let (index, rest) = data
            .strip_prefix("<Source index=\"")?
            .split_once("\"><Item index=\"")?;
        let (item, rest) = rest.split_once("\">")?;
        let code = rest.strip_suffix("</Item></Source>")?;
        self.store(index, item, code).then(|| token_of(index))?
    }

    fn store(&self, index: &str, item: &str, code: &str) -> bool {
        let mut limits = lock(&self.limits);
        let stored = limits.get_mut(index).and_then(|items| items.get_mut(item));
        let Some(stored) = stored else {
            return false;
        };
        code.clone_into(stored);
        true
    }

    /// The Telnet word of the maximum resolution of `source`.
    pub(super) fn maximum_word(&self, source: &str) -> Option<&'static str> {
        let code = self.maximum(index_of(source)?)?;
        let known = MAXIMUM_WORDS.iter().find(|(known, _)| *known == code);
        known.map(|(_, word)| *word)
    }

    pub(super) fn set_maximum(&self, source: &str, word: &str) {
        let known = MAXIMUM_WORDS.iter().find(|(_, known)| *known == word);
        let (code, _) = known.expect("a maximum resolution seen on the receiver");
        let index = index_of(source).expect("a source with limits");
        self.store(index, MAXIMUM_RESOLUTION_ITEM, code);
    }

    pub(super) fn refuse_sets(&self, count: usize) {
        *lock(&self.refusals) = count;
    }

    pub(super) fn delay_formats(&self, delay: Duration) {
        *lock(&self.format_delay) = delay;
    }

    pub(super) fn format_delay(&self) -> Duration {
        *lock(&self.format_delay)
    }

    pub(super) fn lose_answers(&self) {
        *lock(&self.loses_answers) = true;
    }

    pub(super) fn loses_answers(&self) -> bool {
        *lock(&self.loses_answers)
    }

    pub(super) fn fail_every_rate(&self) {
        *lock(&self.fails_every_rate) = true;
    }
}

fn index_of(token: &str) -> Option<&'static str> {
    if token == AUDIO.1 {
        return Some(AUDIO.0);
    }
    match Source::from_token(token) {
        Source::Known(source) => web_source_index(source),
        Source::Unknown(_) => None,
    }
}

fn token_of(index: &str) -> Option<String> {
    if index == AUDIO.0 {
        return Some(AUDIO.1.to_owned());
    }
    let mut sources = HDMI_SETTING_SOURCES.iter();
    let source = sources.find(|source| web_source_index(**source) == Some(index))?;
    Some(source.token().to_owned())
}
