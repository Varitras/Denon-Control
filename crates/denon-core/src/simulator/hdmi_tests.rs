//! The HDMI test pages of the X3800H as recorded on 2026-12-25: their courses, times and the
//! Telnet lines beside them.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use super::cable_test::CABLE_TYPE;
use super::{fixture, lock};

const VIDEO_TYPE: &str = "5";
const AUDIO_TYPE: &str = "6";
const DEVICE_SEARCH_TYPE: &str = "10";
const INPUT_TYPE: &str = "11";

const VIDEO_PAGE: &str = fixture!("http/ajax_advanced_5_x3800h.xml");
const AUDIO_PAGE: &str = fixture!("http/ajax_advanced_6_x3800h.xml");
const FOUND_DEVICES_PAGE: &str = fixture!("http/ajax_advanced_10_x3800h.xml");
const DEVICE_SEARCH_PAGE: &str = "<DeviceDetect><Status>1</Status></DeviceDetect>";
const INPUT_PAGE: &str = fixture!("http/ajax_advanced_11_x3800h.xml");
const INPUT_RUNNING_PAGE: &str = fixture!("http/ajax_advanced_11_running_x3800h.xml");
/// What the page tells before a start was not recorded.
const INPUT_IDLE_PAGE: &str = "<SourceTest></SourceTest>";

const SIGNAL_TEST_TIME: Duration = Duration::from_millis(2900);
const DEVICE_SEARCH_TIME: Duration = Duration::from_millis(900);
const INPUT_TEST_TIME: Duration = Duration::from_secs(11);
const CABLE_TEST_TIME: Duration = Duration::from_secs(14);

pub(super) const IDLE: u16 = 1;
const RUNNING: u16 = 2;
const PASSED: u16 = 3;

#[derive(Debug, Clone, Copy)]
enum Course {
    /// Runs until then.
    Until(Instant),
    /// Shows this status until it is ended.
    Shows(u16),
}

#[derive(Default)]
pub(super) struct HdmiTests {
    courses: Mutex<HashMap<String, Course>>,
    /// The status a test of this page ends with, if not `PASSED`.
    outcomes: Mutex<HashMap<String, u16>>,
    /// The sets received, as `type data`, in order.
    sets: Mutex<Vec<String>>,
    /// Pages that stop answering while their test runs.
    silent: Mutex<Vec<String>>,
    loses_start_answers: AtomicBool,
    fails_start_answers: AtomicBool,
    ignores_sets: AtomicBool,
    refuses_ends: AtomicBool,
    /// How long the cable test takes, if not `CABLE_TEST_TIME`.
    cable_test_time: Mutex<Option<Duration>>,
}

/// What came of a set.
pub(super) enum Taken {
    Started,
    Ended,
    /// The receiver answers with an error.
    Refused,
}

impl HdmiTests {
    pub(super) fn set(&self, page: &str, data: &str) -> Taken {
        self.note(page, data);
        let is_start = matches!(
            data,
            "<value>0</value>" | "<DeviceDetect><Value>0</Value></DeviceDetect>"
        ) || (data.starts_with("<SourceTest ") && data.ends_with(">0</SourceTest>"));
        let is_taken = !self.ignores_sets();
        if is_start && !is_taken {
            return Taken::Started;
        }
        if is_start {
            let ends_at = Instant::now() + self.time_of(page);
            lock(&self.courses).insert(page.to_owned(), Course::Until(ends_at));
            return Taken::Started;
        }
        if self.refuses_ends.load(Ordering::SeqCst) {
            return Taken::Refused;
        }
        if is_taken {
            lock(&self.courses).remove(page);
        }
        Taken::Ended
    }

    /// Keeps a set of another page of the same area.
    pub(super) fn note(&self, page: &str, data: &str) {
        lock(&self.sets).push(format!("{page} {data}"));
    }

    pub(super) fn ignores_sets(&self) -> bool {
        self.ignores_sets.load(Ordering::SeqCst)
    }

    pub(super) fn status(&self, page: &str) -> Option<u16> {
        let course = lock(&self.courses).get(page).copied()?;
        let status = match course {
            Course::Shows(status) => status,
            Course::Until(ends_at) if Instant::now() < ends_at => RUNNING,
            Course::Until(_) => lock(&self.outcomes).get(page).copied().unwrap_or(PASSED),
        };
        Some(status)
    }

    /// `None` for a page that is no test.
    pub(super) fn page(&self, page: &str) -> Option<String> {
        let status = self.status(page);
        let shown = status.unwrap_or(IDLE);
        let body = match page {
            VIDEO_TYPE => VIDEO_PAGE.replace("<Status>1<", &format!("<Status>{shown}<")),
            AUDIO_TYPE => AUDIO_PAGE.replace("<Status>1<", &format!("<Status>{shown}<")),
            DEVICE_SEARCH_TYPE if shown == PASSED => FOUND_DEVICES_PAGE.to_owned(),
            DEVICE_SEARCH_TYPE => {
                DEVICE_SEARCH_PAGE.replace("<Status>1<", &format!("<Status>{shown}<"))
            }
            INPUT_TYPE => match status {
                None => INPUT_IDLE_PAGE.to_owned(),
                Some(PASSED) => INPUT_PAGE.to_owned(),
                Some(status) => INPUT_RUNNING_PAGE.replace(">2<", &format!(">{status}<")),
            },
            _ => return None,
        };
        Some(body)
    }

    pub(super) fn is_silent(&self, page: &str) -> bool {
        lock(&self.silent).iter().any(|silent| silent == page) && self.status(page).is_some()
    }

    pub(super) fn loses_start_answers(&self) -> bool {
        self.loses_start_answers.load(Ordering::SeqCst)
    }

    pub(super) fn sets(&self) -> Vec<String> {
        lock(&self.sets).clone()
    }

    pub(super) fn set_outcome(&self, page: &str, status: u16) {
        lock(&self.outcomes).insert(page.to_owned(), status);
    }

    pub(super) fn show(&self, page: &str, status: Option<u16>) {
        let mut courses = lock(&self.courses);
        match status {
            Some(status) => courses.insert(page.to_owned(), Course::Shows(status)),
            None => courses.remove(page),
        };
    }

    pub(super) fn silence(&self, page: &str) {
        lock(&self.silent).push(page.to_owned());
    }

    pub(super) fn lose_start_answers(&self) {
        self.loses_start_answers.store(true, Ordering::SeqCst);
    }

    pub(super) fn fails_start_answers(&self) -> bool {
        self.fails_start_answers.load(Ordering::SeqCst)
    }

    pub(super) fn fail_start_answers(&self) {
        self.fails_start_answers.store(true, Ordering::SeqCst);
    }

    pub(super) fn ignore_sets(&self) {
        self.ignores_sets.store(true, Ordering::SeqCst);
    }

    pub(super) fn set_cable_test_time(&self, time: Duration) {
        *lock(&self.cable_test_time) = Some(time);
    }

    fn time_of(&self, page: &str) -> Duration {
        match page {
            DEVICE_SEARCH_TYPE => DEVICE_SEARCH_TIME,
            INPUT_TYPE => INPUT_TEST_TIME,
            CABLE_TYPE => lock(&self.cable_test_time).unwrap_or(CABLE_TEST_TIME),
            _ => SIGNAL_TEST_TIME,
        }
    }

    pub(super) fn refuse_ends(&self) {
        self.refuses_ends.store(true, Ordering::SeqCst);
    }
}

/// The line the receiver sends over Telnet at a step of the video, the audio and the cable test.
pub(super) fn telnet_line(page: &str, taken: &Taken) -> Option<String> {
    let family = match page {
        VIDEO_TYPE => "SYHDDVDT",
        AUDIO_TYPE => "SYHDDADT",
        CABLE_TYPE => "SYHDDCBT",
        _ => return None,
    };
    let word = match taken {
        Taken::Started => "WAT",
        Taken::Ended => "NOR",
        Taken::Refused => return None,
    };
    Some(format!("{family} {word}"))
}
