//! What the search for receivers has found and what the user chose: the state behind the
//! message window's search section. No window types, so every transition is testable.

use std::net::IpAddr;

use denon_core::FoundReceiver;

use crate::text::Text;

const MAXIMUM_HOST_NAME_LENGTH: usize = 253;
const MAXIMUM_LABEL_LENGTH: usize = 63;

/// A receiver the user may take over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub receiver: FoundReceiver,
    pub checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Searching,
    Listed(Vec<Candidate>),
    NothingFound,
}

/// Something the user must be told about; it stays until the next action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    InvalidAddress,
    NotAReceiver(String),
    /// `config.toml` exists although the search started without one; it was left alone.
    ConfigurationAppeared,
    WriteFailed(String),
}

impl Notice {
    /// The sentence and the technical detail that follows it.
    pub fn message(&self) -> (Text, Option<String>) {
        match self {
            Self::InvalidAddress => (Text::NoticeInvalidAddress, None),
            Self::NotAReceiver(host) => (Text::NoticeNotAReceiver, Some(host.clone())),
            Self::ConfigurationAppeared => (Text::NoticeConfigurationAppeared, None),
            Self::WriteFailed(reason) => (Text::NoticeWriteFailed, Some(reason.clone())),
        }
    }
}

#[derive(Debug)]
pub struct DiscoveryState {
    phase: Phase,
    confirming: bool,
    notice: Option<Notice>,
}

impl DiscoveryState {
    pub fn new() -> Self {
        Self {
            phase: Phase::Idle,
            confirming: false,
            notice: None,
        }
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn notice(&self) -> Option<&Notice> {
        self.notice.as_ref()
    }

    /// A hand-entered address is being checked.
    pub fn is_confirming(&self) -> bool {
        self.confirming
    }

    pub fn is_busy(&self) -> bool {
        self.confirming || self.phase == Phase::Searching
    }

    /// Starts a search unless one is running; returns whether the caller should start it.
    pub fn begin_search(&mut self) -> bool {
        if self.is_busy() {
            return false;
        }
        self.phase = Phase::Searching;
        self.notice = None;
        true
    }

    pub fn finish_search(&mut self, found: Vec<FoundReceiver>) {
        self.phase = if found.is_empty() {
            Phase::NothingFound
        } else {
            Phase::Listed(found.into_iter().map(checked).collect())
        };
    }

    pub fn toggle(&mut self, host: &str) {
        let Phase::Listed(candidates) = &mut self.phase else {
            return;
        };
        for candidate in candidates
            .iter_mut()
            .filter(|candidate| candidate.receiver.host == host)
        {
            candidate.checked = !candidate.checked;
        }
    }

    /// Validates a hand-entered address. Returns the host to confirm, or `None` with a notice
    /// when the text is no address, or nothing when a lookup is running already.
    pub fn begin_confirm(&mut self, text: &str) -> Option<String> {
        if self.is_busy() {
            return None;
        }
        self.notice = None;
        let Some(host) = parse_host(text) else {
            self.notice = Some(Notice::InvalidAddress);
            return None;
        };
        self.confirming = true;
        Some(host)
    }

    /// A confirmed receiver joins the list, checked; otherwise the address is named.
    pub fn finish_confirm(&mut self, host: &str, receiver: Option<FoundReceiver>) {
        self.confirming = false;
        let Some(receiver) = receiver else {
            self.notice = Some(Notice::NotAReceiver(host.to_owned()));
            return;
        };
        let mut candidates = match std::mem::replace(&mut self.phase, Phase::Idle) {
            Phase::Listed(candidates) => candidates,
            Phase::Idle | Phase::Searching | Phase::NothingFound => Vec::new(),
        };
        match candidates
            .iter_mut()
            .find(|candidate| candidate.receiver.host == receiver.host)
        {
            Some(known) => known.checked = true,
            None => candidates.push(checked(receiver)),
        }
        self.phase = Phase::Listed(candidates);
    }

    pub fn checked_receivers(&self) -> Vec<FoundReceiver> {
        let Phase::Listed(candidates) = &self.phase else {
            return Vec::new();
        };
        candidates
            .iter()
            .filter(|candidate| candidate.checked)
            .map(|candidate| candidate.receiver.clone())
            .collect()
    }

    pub fn can_apply(&self) -> bool {
        !self.is_busy() && !self.checked_receivers().is_empty()
    }

    pub fn apply_failed(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }
}

fn checked(receiver: FoundReceiver) -> Candidate {
    Candidate {
        receiver,
        checked: true,
    }
}

/// An IP literal (without brackets) or a host name made of letters, digits and inner hyphens.
fn parse_host(text: &str) -> Option<String> {
    let host = text.trim();
    if host.parse::<IpAddr>().is_ok() || is_host_name(host) {
        return Some(host.to_owned());
    }
    None
}

fn is_host_name(host: &str) -> bool {
    let sized = !host.is_empty() && host.len() <= MAXIMUM_HOST_NAME_LENGTH;
    sized && host.split('.').all(is_host_label)
}

fn is_host_label(label: &str) -> bool {
    let sized = !label.is_empty() && label.len() <= MAXIMUM_LABEL_LENGTH;
    let characters = label
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || character == '-');
    sized && characters && !label.starts_with('-') && !label.ends_with('-')
}

#[cfg(test)]
mod tests {
    use denon_core::FoundReceiver;

    use super::*;

    fn receiver(host: &str) -> FoundReceiver {
        FoundReceiver {
            name: format!("Player {host}"),
            model: "AVR-X".to_owned(),
            host: host.to_owned(),
            mac: None,
        }
    }

    fn listed(hosts: &[&str]) -> DiscoveryState {
        let mut state = DiscoveryState::new();
        assert!(state.begin_search());
        state.finish_search(hosts.iter().map(|host| receiver(host)).collect());
        state
    }

    fn checked_hosts(state: &DiscoveryState) -> Vec<String> {
        state
            .checked_receivers()
            .into_iter()
            .map(|receiver| receiver.host)
            .collect()
    }

    #[test]
    fn found_receivers_start_checked() {
        let state = listed(&["192.0.2.10", "192.0.2.11"]);

        assert_eq!(checked_hosts(&state), ["192.0.2.10", "192.0.2.11"]);
        assert!(state.can_apply());
    }

    #[test]
    fn empty_search_result_is_nothing_found() {
        let state = listed(&[]);

        assert!(matches!(state.phase(), Phase::NothingFound));
        assert!(!state.can_apply());
    }

    #[test]
    fn toggle_flips_only_the_named_receiver() {
        let mut state = listed(&["192.0.2.10", "192.0.2.11"]);

        state.toggle("192.0.2.10");

        assert_eq!(checked_hosts(&state), ["192.0.2.11"]);
    }

    #[test]
    fn nothing_checked_cannot_apply() {
        let mut state = listed(&["192.0.2.10"]);

        state.toggle("192.0.2.10");

        assert!(!state.can_apply());
    }

    #[test]
    fn a_second_search_is_refused_while_one_runs() {
        let mut state = DiscoveryState::new();
        assert!(state.begin_search());

        assert!(!state.begin_search());
        assert!(!state.can_apply());
    }

    #[test]
    fn a_new_search_clears_the_previous_notice() {
        let mut state = listed(&[]);
        assert_eq!(state.begin_confirm("not an address!"), None);
        assert!(state.notice().is_some());

        assert!(state.begin_search());

        assert!(state.notice().is_none());
    }

    #[test]
    fn malformed_manual_addresses_are_not_confirmed() {
        let malformed = [
            "",
            "   ",
            "[::1]",
            "[192.0.2.10]",
            "http://192.0.2.10",
            "192.0.2.10:8080",
            "two words",
            "-leading.example",
            "trailing-.example",
            "double..dot",
            "under_score.example",
        ];
        for text in malformed {
            let mut state = listed(&[]);

            assert_eq!(state.begin_confirm(text), None, "{text:?}");
            assert!(
                matches!(state.notice(), Some(Notice::InvalidAddress)),
                "{text:?}"
            );
            assert!(!state.is_confirming(), "{text:?}");
        }
    }

    #[test]
    fn ip_literals_and_host_names_are_confirmed_trimmed() {
        let accepted = [
            ("192.0.2.10", "192.0.2.10"),
            ("  192.0.2.10 ", "192.0.2.10"),
            ("2001:db8::1", "2001:db8::1"),
            ("receiver", "receiver"),
            ("Receiver.local", "Receiver.local"),
            ("av-receiver.example.org", "av-receiver.example.org"),
        ];
        for (text, host) in accepted {
            let mut state = listed(&[]);

            assert_eq!(state.begin_confirm(text).as_deref(), Some(host), "{text:?}");
            assert!(state.is_confirming(), "{text:?}");
        }
    }

    #[test]
    fn confirming_blocks_search_and_apply() {
        let mut state = listed(&[]);
        assert!(state.begin_confirm("192.0.2.10").is_some());

        assert!(!state.begin_search());
        assert!(!state.can_apply());
    }

    #[test]
    fn a_confirmed_receiver_joins_the_list_checked() {
        let mut state = listed(&[]);
        state.begin_confirm("192.0.2.10");

        state.finish_confirm("192.0.2.10", Some(receiver("192.0.2.10")));

        assert!(!state.is_confirming());
        assert_eq!(checked_hosts(&state), ["192.0.2.10"]);
        assert!(state.can_apply());
    }

    #[test]
    fn a_confirmed_receiver_already_listed_is_not_doubled() {
        let mut state = listed(&["192.0.2.10", "192.0.2.11"]);
        state.toggle("192.0.2.10");
        state.begin_confirm("192.0.2.10");

        state.finish_confirm("192.0.2.10", Some(receiver("192.0.2.10")));

        assert_eq!(checked_hosts(&state), ["192.0.2.10", "192.0.2.11"]);
    }

    #[test]
    fn an_address_that_is_no_receiver_keeps_the_phase_and_names_the_address() {
        let mut state = listed(&[]);
        state.begin_confirm("192.0.2.10");

        state.finish_confirm("192.0.2.10", None);

        assert!(matches!(state.phase(), Phase::NothingFound));
        assert!(matches!(state.notice(), Some(Notice::NotAReceiver(host)) if host == "192.0.2.10"));
        assert!(!state.is_confirming());
    }

    #[test]
    fn a_failed_apply_keeps_the_list_and_shows_the_reason() {
        let mut state = listed(&["192.0.2.10"]);

        state.apply_failed(Notice::ConfigurationAppeared);

        assert!(matches!(
            state.notice(),
            Some(Notice::ConfigurationAppeared)
        ));
        assert_eq!(checked_hosts(&state), ["192.0.2.10"]);
    }
}
