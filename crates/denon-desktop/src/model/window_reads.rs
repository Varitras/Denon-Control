//! The reads of what a window shows, asked for only while it is open.

use denon_core::QueryTarget;

/// The last read for an open window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowRead {
    Reading,
    /// The queries the receiver answered.
    Read(Vec<QueryTarget>),
    Failed,
}

/// The reads of one window.
#[derive(Debug, Clone, Default)]
pub struct WindowReads {
    /// `None` while the window is closed.
    state: Option<WindowRead>,
    is_due: bool,
    number: u64,
}

impl WindowReads {
    pub fn state(&self) -> Option<&WindowRead> {
        self.state.as_ref()
    }

    pub fn is_due(&self) -> bool {
        self.is_due
    }

    pub fn open(&mut self) {
        self.state = Some(WindowRead::Reading);
        self.is_due = true;
        self.number += 1;
    }

    pub fn close(&mut self) {
        self.state = None;
        self.is_due = false;
        self.number += 1;
    }

    /// An open window reads again; an answer still on its way tells the values from before.
    pub fn repeat(&mut self) {
        if self.state.is_some() {
            self.open();
        }
    }

    /// The number of the read that starts now.
    pub fn start(&mut self) -> u64 {
        self.is_due = false;
        self.number
    }

    /// The answer of an older read is dropped.
    pub fn answer(&mut self, number: u64, answer: WindowRead) {
        if number == self.number && self.state.is_some() {
            self.state = Some(answer);
        }
    }
}
