//! What the search for receivers has found and what the user chose: the state behind the
//! message window's search section and the device menu's search. No window types, so every
//! transition is testable.

use std::net::IpAddr;

use denon_core::files::{DeviceChange, HostAddresses, plan_changes};
use denon_core::{Configuration, FoundReceiver};

use crate::text::Text;

const MAXIMUM_HOST_NAME_LENGTH: usize = 253;
const MAXIMUM_LABEL_LENGTH: usize = 63;

/// A receiver the user may take over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    /// With the name the configuration would give it when it is new.
    pub receiver: FoundReceiver,
    pub checked: bool,
    /// What taking it over does to the file; `None` for a receiver that is configured already.
    pub change: Option<DeviceChange>,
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
    WriteFailed,
    /// The edit of an existing `config.toml` was refused; nothing was written.
    EditFailed,
    /// `config.toml` could not be read, so there is nothing to compare the receivers with.
    ConfigurationUnreadable,
    /// `config.toml` differs from what the found receivers were compared with.
    ConfigurationChanged,
    /// `config.toml` differs from what the running app was started with, which is what the
    /// rename and remove dialogs compare it with: only a restart takes it over.
    DialogConfigurationChanged,
}

impl Notice {
    /// The sentence and the technical detail that follows it.
    pub fn message(&self) -> (Text, Option<String>) {
        match self {
            Self::InvalidAddress => (Text::NoticeInvalidAddress, None),
            Self::NotAReceiver(host) => (Text::NoticeNotAReceiver, Some(host.clone())),
            Self::ConfigurationAppeared => (Text::NoticeConfigurationAppeared, None),
            Self::WriteFailed => (Text::NoticeWriteFailed, None),
            Self::EditFailed => (Text::NoticeEditFailed, None),
            Self::ConfigurationUnreadable => (Text::NoticeConfigurationUnreadable, None),
            Self::ConfigurationChanged => (Text::NoticeConfigurationChanged, None),
            Self::DialogConfigurationChanged => (Text::NoticeDialogConfigurationChanged, None),
        }
    }
}

#[derive(Debug)]
pub struct DiscoveryState {
    /// The configuration the found receivers are compared with; `None` while there is no file
    /// and every found receiver is new.
    configuration: Option<Configuration>,
    /// What the configured host names resolved to when the search ran.
    addresses: HostAddresses,
    found: Vec<FoundReceiver>,
    /// Receivers confirmed by hand: usually ones the search does not find, so they outlive it.
    confirmed: Vec<FoundReceiver>,
    /// Receivers the user unchecked; they stay unchecked through another search, also when it
    /// finds them at another host with the same MAC address.
    unchecked: Vec<FoundReceiver>,
    phase: Phase,
    confirming: bool,
    notice: Option<Notice>,
    /// The search cannot be started because there is no configuration to compare with.
    blocked: bool,
}

impl DiscoveryState {
    /// For a window without a configuration file.
    pub fn new() -> Self {
        Self::with_configuration(None)
    }

    /// For the device menu: found receivers are compared with `configuration`.
    pub fn editing(configuration: Configuration) -> Self {
        Self::with_configuration(Some(configuration))
    }

    /// For the device menu when `config.toml` cannot be read: it shows why and searches nothing,
    /// because every receiver would look new.
    pub fn unreadable() -> Self {
        let mut state = Self::with_configuration(None);
        state.notice = Some(Notice::ConfigurationUnreadable);
        state.blocked = true;
        state
    }

    fn with_configuration(configuration: Option<Configuration>) -> Self {
        Self {
            configuration,
            addresses: HostAddresses::default(),
            found: Vec::new(),
            confirmed: Vec::new(),
            unchecked: Vec::new(),
            phase: Phase::Idle,
            confirming: false,
            notice: None,
            blocked: false,
        }
    }

    /// The configuration the found receivers are compared with.
    pub fn configuration(&self) -> Option<&Configuration> {
        self.configuration.as_ref()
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

    pub fn can_search(&self) -> bool {
        !self.blocked && !self.is_busy()
    }

    /// Starts a search unless one is running; returns whether the caller should start it.
    pub fn begin_search(&mut self) -> bool {
        if !self.can_search() {
            return false;
        }
        self.phase = Phase::Searching;
        self.notice = None;
        true
    }

    /// `addresses` are what the configured host names resolved to during the search.
    pub fn finish_search(&mut self, found: Vec<FoundReceiver>, addresses: HostAddresses) {
        self.found = found;
        for receiver in &self.confirmed {
            if !self
                .found
                .iter()
                .any(|known| same_receiver(known, receiver))
            {
                self.found.push(receiver.clone());
            }
        }
        self.addresses = addresses;
        self.phase = if self.found.is_empty() {
            Phase::NothingFound
        } else {
            Phase::Listed(self.candidates())
        };
    }

    pub fn toggle(&mut self, host: &str) {
        let Phase::Listed(candidates) = &mut self.phase else {
            return;
        };
        let has_check_box = |candidate: &&mut Candidate| {
            candidate.receiver.host == host && candidate.change.is_some()
        };
        for candidate in candidates.iter_mut().filter(has_check_box) {
            candidate.checked = !candidate.checked;
            let receiver = &candidate.receiver;
            self.unchecked
                .retain(|known| !same_receiver(known, receiver));
            if !candidate.checked {
                self.unchecked.push(receiver.clone());
            }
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
        // Confirming a receiver by hand asks for it, even if it was unchecked before.
        self.unchecked
            .retain(|known| !same_receiver(known, &receiver));
        if !self
            .confirmed
            .iter()
            .any(|known| same_receiver(known, &receiver))
        {
            self.confirmed.push(receiver.clone());
        }
        if !self
            .found
            .iter()
            .any(|known| same_receiver(known, &receiver))
        {
            self.found.push(receiver);
        }
        self.phase = Phase::Listed(self.candidates());
    }

    /// One candidate per found receiver, in the order found: checked when it brings a change,
    /// plain when the configuration has it already.
    fn candidates(&self) -> Vec<Candidate> {
        let changes = match &self.configuration {
            Some(configuration) => plan_changes(configuration, &self.found, &self.addresses),
            None => self.found.iter().cloned().map(DeviceChange::Add).collect(),
        };
        self.found
            .iter()
            .map(|receiver| {
                let change = changes
                    .iter()
                    .find(|change| change_host(change) == receiver.host);
                let receiver = match change {
                    Some(DeviceChange::Add(planned)) => planned.clone(),
                    Some(DeviceChange::UpdateHost { .. }) | None => receiver.clone(),
                };
                let unchecked = self
                    .unchecked
                    .iter()
                    .any(|known| same_receiver(known, &receiver));
                let checked = change.is_some() && !unchecked;
                Candidate {
                    receiver,
                    checked,
                    change: change.cloned(),
                }
            })
            .collect()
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

    pub fn checked_changes(&self) -> Vec<DeviceChange> {
        let Phase::Listed(candidates) = &self.phase else {
            return Vec::new();
        };
        candidates
            .iter()
            .filter(|candidate| candidate.checked)
            .filter_map(|candidate| candidate.change.clone())
            .collect()
    }

    pub fn can_apply(&self) -> bool {
        !self.is_busy() && !self.checked_changes().is_empty()
    }

    pub fn apply_failed(&mut self, notice: Notice) {
        self.notice = Some(notice);
    }
}

/// The same address, or the same MAC address: a receiver confirmed by its name and found again
/// by its address is one receiver.
fn same_receiver(first: &FoundReceiver, second: &FoundReceiver) -> bool {
    let same_mac = first.mac.is_some() && first.mac == second.mac;
    first.host == second.host || same_mac
}

/// The address the change is about, which is the address of the receiver that caused it.
fn change_host(change: &DeviceChange) -> &str {
    match change {
        DeviceChange::Add(receiver) => &receiver.host,
        DeviceChange::UpdateHost { new_host, .. } => new_host,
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
    use denon_core::files::DeviceChange;
    use denon_core::{Configuration, DeviceConfiguration, FoundReceiver, MacAddress};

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
        state.finish_search(
            hosts.iter().map(|host| receiver(host)).collect(),
            HostAddresses::default(),
        );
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
    fn an_unreadable_configuration_blocks_the_search_and_says_why() {
        let mut state = DiscoveryState::unreadable();
        assert!(!state.can_search());
        assert!(!state.begin_search());
        assert_eq!(*state.phase(), Phase::Idle);
        assert_eq!(state.notice(), Some(&Notice::ConfigurationUnreadable));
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

    /// A receiver entered by hand is usually one the search does not find, so
    /// searching again must not drop it.
    #[test]
    fn a_confirmed_receiver_stays_listed_after_another_search() {
        let mut state = listed(&[]);
        state.begin_confirm("192.0.2.10");
        state.finish_confirm("192.0.2.10", Some(receiver("192.0.2.10")));

        assert!(state.begin_search());
        state.finish_search(vec![receiver("192.0.2.11")], HostAddresses::default());

        assert_eq!(checked_hosts(&state), ["192.0.2.11", "192.0.2.10"]);
    }

    /// Confirmed by its name, found again by its address; the MAC
    /// address says it is one receiver, which must not be offered twice.
    #[test]
    fn a_receiver_confirmed_by_name_and_found_by_address_is_listed_once() {
        let mac = Some(MacAddress::parse("AA:BB:CC:DD:EE:FF").unwrap());
        let by_name = FoundReceiver {
            mac: mac.clone(),
            ..receiver("avr.example")
        };
        let by_address = FoundReceiver {
            mac,
            ..receiver("192.0.2.10")
        };
        let mut state = listed(&[]);
        state.begin_confirm("avr.example");
        state.finish_confirm("avr.example", Some(by_name));

        assert!(state.begin_search());
        state.finish_search(vec![by_address], HostAddresses::default());

        assert_eq!(candidates(&state).len(), 1);
    }

    fn with_mac(host: &str) -> FoundReceiver {
        FoundReceiver {
            mac: Some(MacAddress::parse("AA:BB:CC:DD:EE:FF").unwrap()),
            ..receiver(host)
        }
    }

    /// Unchecked by its name, found again by its address; the same
    /// receiver stays unchecked.
    #[test]
    fn an_uncheck_follows_the_receiver_to_its_address() {
        let mut state = listed(&[]);
        state.begin_confirm("avr.example");
        state.finish_confirm("avr.example", Some(with_mac("avr.example")));
        state.toggle("avr.example");

        assert!(state.begin_search());
        state.finish_search(vec![with_mac("192.0.2.10")], HostAddresses::default());

        assert_eq!(checked_hosts(&state), Vec::<String>::new());
    }

    /// Unchecked at its address, then confirmed by its name; confirming
    /// asks for the receiver.
    #[test]
    fn confirming_by_name_checks_the_receiver_unchecked_at_its_address() {
        let mut state = listed(&[]);
        state.begin_confirm("192.0.2.10");
        state.finish_confirm("192.0.2.10", Some(with_mac("192.0.2.10")));
        state.toggle("192.0.2.10");

        state.begin_confirm("avr.example");
        state.finish_confirm("avr.example", Some(with_mac("avr.example")));

        assert_eq!(checked_hosts(&state), ["192.0.2.10"]);
    }

    /// Another search kept the receivers but checked them all again.
    #[test]
    fn another_search_keeps_what_the_user_unchecked() {
        let mut state = listed(&["192.0.2.10", "192.0.2.11"]);
        state.toggle("192.0.2.10");

        assert!(state.begin_search());
        state.finish_search(
            vec![receiver("192.0.2.10"), receiver("192.0.2.11")],
            HostAddresses::default(),
        );

        assert_eq!(checked_hosts(&state), ["192.0.2.11"]);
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

    fn configured(name: &str, host: &str) -> DeviceConfiguration {
        DeviceConfiguration {
            name: name.to_owned(),
            host: host.to_owned(),
            mac: None,
            web_control_url: None,
        }
    }

    fn named_receiver(name: &str, host: &str) -> FoundReceiver {
        FoundReceiver {
            name: name.to_owned(),
            ..receiver(host)
        }
    }

    /// "Alpha" moved, "Gamma" is new and "Beta" is configured unchanged.
    fn edited() -> DiscoveryState {
        let configuration = Configuration {
            devices: vec![
                configured("Alpha", "192.0.2.10"),
                configured("Beta", "192.0.2.20"),
            ],
        };
        let mut state = DiscoveryState::editing(configuration);
        assert!(state.begin_search());
        state.finish_search(
            vec![
                named_receiver("Alpha", "192.0.2.11"),
                named_receiver("Gamma", "192.0.2.30"),
                named_receiver("Beta", "192.0.2.20"),
            ],
            HostAddresses::default(),
        );
        state
    }

    /// Found by address, configured by a name that resolves to it.
    #[test]
    fn a_receiver_configured_by_host_name_is_listed_as_configured() {
        let configuration = Configuration {
            devices: vec![configured("Den", "avr.example")],
        };
        let mut addresses = HostAddresses::default();
        addresses.insert("avr.example", vec!["192.0.2.10".parse().unwrap()]);
        let mut state = DiscoveryState::editing(configuration);
        assert!(state.begin_search());
        state.finish_search(vec![named_receiver("Den", "192.0.2.10")], addresses);
        assert_eq!(candidates(&state)[0].change, None);
        assert!(!state.can_apply());
    }

    fn candidates(state: &DiscoveryState) -> &[Candidate] {
        match state.phase() {
            Phase::Listed(candidates) => candidates,
            other => panic!("not listed: {other:?}"),
        }
    }

    #[test]
    fn edit_mode_lists_moved_new_and_configured_receivers() {
        let state = edited();

        let rows: Vec<(&str, bool, Option<&DeviceChange>)> = candidates(&state)
            .iter()
            .map(|candidate| {
                let host = candidate.receiver.host.as_str();
                (host, candidate.checked, candidate.change.as_ref())
            })
            .collect();
        assert!(matches!(
            rows[0],
            ("192.0.2.11", true, Some(DeviceChange::UpdateHost { .. }))
        ));
        assert!(matches!(
            rows[1],
            ("192.0.2.30", true, Some(DeviceChange::Add(_)))
        ));
        assert!(matches!(rows[2], ("192.0.2.20", false, None)));
    }

    #[test]
    fn only_checked_changes_are_applied() {
        let mut state = edited();
        state.toggle("192.0.2.30");

        let changes = state.checked_changes();

        assert_eq!(changes.len(), 1);
        assert!(matches!(
            &changes[0],
            DeviceChange::UpdateHost { name, new_host, .. }
                if name == "Alpha" && new_host == "192.0.2.11"
        ));
    }

    #[test]
    fn a_configured_receiver_has_no_check_box_to_toggle() {
        let mut state = edited();

        state.toggle("192.0.2.20");

        assert!(!candidates(&state)[2].checked);
    }

    #[test]
    fn only_configured_receivers_leave_nothing_to_apply() {
        let configuration = Configuration {
            devices: vec![configured("Beta", "192.0.2.20")],
        };
        let mut state = DiscoveryState::editing(configuration);
        assert!(state.begin_search());

        state.finish_search(
            vec![named_receiver("Beta", "192.0.2.20")],
            HostAddresses::default(),
        );

        assert!(!state.can_apply());
        assert!(state.checked_changes().is_empty());
    }

    #[test]
    fn a_confirmed_receiver_is_planned_against_the_configuration() {
        let mut state = edited();
        state.toggle("192.0.2.30");
        assert!(state.begin_confirm("192.0.2.40").is_some());

        state.finish_confirm("192.0.2.40", Some(named_receiver("Delta", "192.0.2.40")));

        let hosts: Vec<(&str, bool)> = candidates(&state)
            .iter()
            .map(|candidate| (candidate.receiver.host.as_str(), candidate.checked))
            .collect();
        assert_eq!(
            hosts,
            [
                ("192.0.2.11", true),
                ("192.0.2.30", false),
                ("192.0.2.20", false),
                ("192.0.2.40", true),
            ]
        );
    }

    #[test]
    fn a_failed_edit_keeps_the_list_and_shows_a_notice() {
        let mut state = edited();

        state.apply_failed(Notice::EditFailed);

        assert_eq!(state.notice(), Some(&Notice::EditFailed));
        assert_eq!(state.checked_changes().len(), 2);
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
