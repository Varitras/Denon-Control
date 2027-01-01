//! Creating and editing `config.toml` for receiver discovery: comments, order and formatting of
//! untouched entries stay, the old file is kept as a backup, and nothing invalid is written.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, ErrorKind, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value, value};

use crate::configuration::same_host;
use crate::{Configuration, DeviceConfiguration, Error, FoundReceiver, MacAddress};

/// One difference between the configuration and the receivers found on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceChange {
    Add(FoundReceiver),
    UpdateHost {
        name: String,
        old_host: String,
        new_host: String,
        /// Set on the entry when it has none.
        mac: Option<MacAddress>,
    },
}

#[derive(Debug)]
pub enum ConfigurationEditError {
    Read(io::Error),
    Parse(String),
    Invalid(Error),
    Write(io::Error),
}

impl fmt::Display for ConfigurationEditError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => write!(formatter, "cannot read the file: {error}"),
            Self::Parse(reason) => write!(formatter, "the file is not valid TOML: {reason}"),
            Self::Invalid(error) => write!(formatter, "the edited file would be invalid: {error}"),
            Self::Write(error) => write!(formatter, "cannot write the file: {error}"),
        }
    }
}

/// The CLI refuses a device named `all` (it addresses every device), so discovery never
/// proposes one.
const RESERVED_NAME: &str = "all";
const DEVICES_KEY: &str = "devices";
const NAME_KEY: &str = "name";
const HOST_KEY: &str = "host";
const MAC_KEY: &str = "mac";
const WEB_CONTROL_URL_KEY: &str = "web_control_url";
const BACKUP_SUFFIX: &str = ".bak";
const TEMPORARY_SUFFIX: &str = ".tmp";
/// Longer than a local name lookup takes, short against the search wait it follows.
const RESOLVE_DEADLINE: Duration = Duration::from_secs(2);

/// The addresses each configured host name resolves to. Discovery reports receivers by
/// address, so an entry configured by name is matched through these (a
/// receiver configured by name was once offered as moved or new).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostAddresses(BTreeMap<String, Vec<IpAddr>>);

impl HostAddresses {
    /// Resolves every configured host that is a name, all at once and within
    /// `RESOLVE_DEADLINE` (one after another, each unresolvable name added
    /// the resolver's own timeout to the search). A name that does not resolve in time has no
    /// addresses and is matched by its text only.
    pub async fn resolve(configuration: &Configuration) -> Self {
        let mut lookups = tokio::task::JoinSet::new();
        let names = configuration
            .devices
            .iter()
            .map(|device| device.host.to_ascii_lowercase())
            .filter(|host| host.parse::<IpAddr>().is_err());
        for name in names {
            lookups.spawn(async move {
                let resolved = match tokio::net::lookup_host((name.as_str(), 0)).await {
                    Ok(found) => found.map(|address| address.ip()).collect(),
                    Err(_) => Vec::new(),
                };
                (name, resolved)
            });
        }
        let mut addresses = BTreeMap::new();
        let collect = async {
            while let Some(Ok((name, resolved))) = lookups.join_next().await {
                addresses.insert(name, resolved);
            }
        };
        let _ = tokio::time::timeout(RESOLVE_DEADLINE, collect).await;
        Self(addresses)
    }

    pub fn insert(&mut self, name: &str, addresses: Vec<IpAddr>) {
        self.0.insert(name.to_ascii_lowercase(), addresses);
    }

    /// Whether the receiver found at `found` is the one configured as `configured`.
    pub fn same_receiver(&self, configured: &str, found: &str) -> bool {
        if same_host(configured, found) {
            return true;
        }
        let Ok(found) = found.parse::<IpAddr>() else {
            return false;
        };
        self.0
            .get(&configured.to_ascii_lowercase())
            .is_some_and(|addresses| addresses.contains(&found))
    }
}

/// Compares the configuration with the found receivers. A configured host is skipped. Otherwise
/// the receiver is recognised, in this order, by MAC address, by name, and, for hand-written
/// entries without a MAC address, by an entry named like the model or name whose host no
/// receiver has any more. A match with another host is an update, no match is an add. The
/// last rule never guesses: an entry that more than one receiver would claim is left alone.
/// A new name that is taken (or reserved) gets the model appended, and the host if that is
/// taken as well.
pub fn plan_changes(
    configuration: &Configuration,
    found: &[FoundReceiver],
    addresses: &HostAddresses,
) -> Vec<DeviceChange> {
    let mut taken = taken_names(configuration);
    let recognised: Vec<Option<&DeviceConfiguration>> = found
        .iter()
        .map(|receiver| recognise(configuration, found, receiver, addresses))
        .collect();
    let mut changes = Vec::new();
    for (receiver, device) in found.iter().zip(&recognised) {
        let configured_host = configuration
            .devices
            .iter()
            .any(|device| addresses.same_receiver(&device.host, &receiver.host));
        if configured_host {
            continue;
        }
        let claimed_twice = device.is_some_and(|device| {
            let claims = recognised
                .iter()
                .flatten()
                .filter(|other| other.name == device.name);
            claims.count() > 1
        });
        if let (Some(device), false) = (device, claimed_twice) {
            changes.push(DeviceChange::UpdateHost {
                name: device.name.clone(),
                old_host: device.host.clone(),
                new_host: receiver.host.clone(),
                mac: receiver.mac.clone(),
            });
            continue;
        }
        let addition = with_free_name(receiver, &taken);
        taken.insert(addition.name.to_ascii_lowercase());
        changes.push(DeviceChange::Add(addition));
    }
    changes
}

/// Adds the receiver beside the configured ones, whichever of them it resembles; its name is made
/// distinct as in [`plan_changes`]. For one the user was shown as new before.
pub fn plan_addition(configuration: &Configuration, receiver: &FoundReceiver) -> DeviceChange {
    DeviceChange::Add(with_free_name(receiver, &taken_names(configuration)))
}

/// In lower case.
fn taken_names(configuration: &Configuration) -> BTreeSet<String> {
    let devices = configuration.devices.iter();
    let names = devices.map(|device| device.name.to_ascii_lowercase());
    names.chain([RESERVED_NAME.to_owned()]).collect()
}

fn with_free_name(receiver: &FoundReceiver, taken: &BTreeSet<String>) -> FoundReceiver {
    FoundReceiver {
        name: unique_name(receiver, taken),
        ..receiver.clone()
    }
}

fn recognise<'a>(
    configuration: &'a Configuration,
    found: &[FoundReceiver],
    receiver: &FoundReceiver,
    addresses: &HostAddresses,
) -> Option<&'a DeviceConfiguration> {
    let devices = &configuration.devices;
    let same_mac =
        |device: &&DeviceConfiguration| receiver.mac.is_some() && device.mac == receiver.mac;
    if let Some(device) = devices.iter().find(same_mac) {
        return Some(device);
    }
    let same_name = devices
        .iter()
        .find(|device| device.name.eq_ignore_ascii_case(&receiver.name));
    if let Some(device) = same_name {
        let different_macs = device.mac.is_some() && receiver.mac.is_some();
        return (!different_macs).then_some(device);
    }
    let named_like_receiver = |device: &&DeviceConfiguration| {
        let name = device.name.as_str();
        name.eq_ignore_ascii_case(&receiver.model) || name.eq_ignore_ascii_case(&receiver.name)
    };
    let host_is_gone = |device: &&DeviceConfiguration| {
        !found
            .iter()
            .any(|other| addresses.same_receiver(&device.host, &other.host))
    };
    let mut orphans = devices
        .iter()
        .filter(|device| device.mac.is_none())
        .filter(host_is_gone)
        .filter(named_like_receiver);
    match (orphans.next(), orphans.next()) {
        (Some(device), None) => Some(device),
        _ => None,
    }
}

fn unique_name(receiver: &FoundReceiver, taken: &BTreeSet<String>) -> String {
    let with_model = format!("{} ({})", receiver.name, receiver.model);
    let with_host = format!("{with_model} ({})", receiver.host);
    [receiver.name.clone(), with_model, with_host.clone()]
        .into_iter()
        .find(|candidate| !taken.contains(&candidate.to_ascii_lowercase()))
        .unwrap_or(with_host)
}

/// The `[[devices]]` text for a new configuration, in the entry format `create_configuration`
/// writes. Clashing names are made distinct the way `plan_changes` does for additions.
pub fn configuration_snippet(receivers: &[FoundReceiver]) -> String {
    let empty = Configuration {
        devices: Vec::new(),
    };
    let mut devices = ArrayOfTables::new();
    for change in plan_changes(&empty, receivers, &HostAddresses::default()) {
        if let DeviceChange::Add(receiver) = change {
            devices.push(device_table(&receiver));
        }
    }
    let mut document = DocumentMut::new();
    document[DEVICES_KEY] = Item::ArrayOfTables(devices);
    document.to_string()
}

/// Writes a new configuration file; refuses when the file exists already, also when it appeared
/// after the caller looked.
pub fn create_configuration(path: &Path, receivers: &[FoundReceiver]) -> io::Result<()> {
    let text = configuration_snippet(receivers);
    Configuration::from_toml(&text)
        .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error.to_string()))?;
    write_flushed(File::create_new(path)?, &text)
}

/// Waits until the text is on the disk: after a power failure or an empty phone battery a file that
/// was only handed to the system can be there without its content.
fn write_flushed(mut file: File, text: &str) -> io::Result<()> {
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// Applies the changes to the existing file and returns the configuration that was written. The
/// result must pass `Configuration::from_toml`, otherwise nothing is written; the old text is
/// kept as a backup next to the file. An update is refused when the entry no longer has the
/// host the change was planned against.
pub fn apply_changes(
    path: &Path,
    changes: &[DeviceChange],
) -> Result<Configuration, ConfigurationEditError> {
    edit_devices(path, |devices| {
        for change in changes {
            match change {
                DeviceChange::Add(receiver) => devices.push(device_table(receiver)),
                DeviceChange::UpdateHost {
                    name,
                    old_host,
                    new_host,
                    mac,
                } => update_host(devices, name, old_host, new_host, mac.as_ref())?,
            }
        }
        Ok(())
    })
}

/// The one way a file is edited: parse with comments, let `edit` change the device list, check
/// the result, keep a backup, write.
fn edit_devices(
    path: &Path,
    edit: impl FnOnce(&mut ArrayOfTables) -> Result<(), ConfigurationEditError>,
) -> Result<Configuration, ConfigurationEditError> {
    let text = fs::read_to_string(path).map_err(ConfigurationEditError::Read)?;
    let mut document: DocumentMut = text.parse().map_err(|error: toml_edit::TomlError| {
        ConfigurationEditError::Parse(super::toml_problem(&text, error.message(), error.span()))
    })?;
    let devices = document
        .get_mut(DEVICES_KEY)
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| invalid("no [[devices]] list"))?;
    edit(devices)?;
    let edited = document.to_string();
    let configuration =
        Configuration::from_toml(&edited).map_err(ConfigurationEditError::Invalid)?;
    write_with_backup(path, &edited).map_err(ConfigurationEditError::Write)?;
    Ok(configuration)
}

/// Why a device name cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    /// The CLI addresses every device with `all`.
    Reserved,
    Taken,
}

impl fmt::Display for NameProblem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let reason = match self {
            Self::Empty => "is empty",
            Self::Reserved => "is reserved",
            Self::Taken => "is used already",
        };
        formatter.write_str(reason)
    }
}

/// Checks a new name for the device `current` against the names in use. Names compare without
/// regard to ASCII case; the device may keep its own name in another spelling.
pub fn check_device_name(
    names: &[String],
    current: &str,
    new_name: &str,
) -> Result<(), NameProblem> {
    let new_name = new_name.trim();
    if new_name.is_empty() {
        return Err(NameProblem::Empty);
    }
    if new_name.eq_ignore_ascii_case(RESERVED_NAME) {
        return Err(NameProblem::Reserved);
    }
    let taken = names
        .iter()
        .filter(|name| !name.eq_ignore_ascii_case(current))
        .any(|name| name.eq_ignore_ascii_case(new_name));
    if taken {
        return Err(NameProblem::Taken);
    }
    Ok(())
}

/// Renames a device in the file; the file is kept safe as in [`apply_changes`]. The device is
/// found by its current name, so a file that no longer has it is refused.
pub fn rename_device(
    path: &Path,
    name: &str,
    new_name: &str,
) -> Result<Configuration, ConfigurationEditError> {
    let new_name = new_name.trim();
    edit_devices(path, |devices| {
        let names: Vec<String> = devices.iter().filter_map(table_name).collect();
        check_device_name(&names, name, new_name)
            .map_err(|problem| invalid(&format!("the new name {new_name:?} {problem}")))?;
        let position = device_position(devices, name)?;
        let current = devices
            .get_mut(position)
            .and_then(|table| table.get_mut(NAME_KEY))
            .and_then(Item::as_value_mut)
            .ok_or_else(|| invalid(&format!("device {name:?} has no name")))?;
        let decor = current.decor().clone();
        *current = Value::from(new_name);
        *current.decor_mut() = decor;
        Ok(())
    })
}

/// Removes a device from the file; the file is kept safe as in [`apply_changes`]. The last
/// device cannot go: a configuration needs one.
pub fn remove_device(path: &Path, name: &str) -> Result<Configuration, ConfigurationEditError> {
    edit_devices(path, |devices| {
        let position = device_position(devices, name)?;
        devices.remove(position);
        Ok(())
    })
}

/// Moves the file aside as a backup that is never overwritten, and returns where it went.
pub fn backup_file(path: &Path) -> io::Result<PathBuf> {
    let backup = free_backup_path(path)?;
    fs::rename(path, &backup)?;
    Ok(backup)
}

fn table_name(table: &Table) -> Option<String> {
    table
        .get(NAME_KEY)
        .and_then(Item::as_str)
        .map(str::to_owned)
}

fn device_position(devices: &ArrayOfTables, name: &str) -> Result<usize, ConfigurationEditError> {
    devices
        .iter()
        .position(|table| table_name(table).is_some_and(|found| found.eq_ignore_ascii_case(name)))
        .ok_or_else(|| invalid(&format!("no device named {name:?}")))
}
fn invalid(reason: &str) -> ConfigurationEditError {
    ConfigurationEditError::Invalid(Error::Configuration(reason.to_owned()))
}

fn device_table(receiver: &FoundReceiver) -> Table {
    let mut table = Table::new();
    table.insert(NAME_KEY, value(&receiver.name));
    table.insert(HOST_KEY, value(&receiver.host));
    if let Some(mac) = &receiver.mac {
        table.insert(MAC_KEY, value(mac.as_str()));
    }
    table.decor_mut().set_prefix("\n");
    table
}

/// `url` with its host replaced by `host`; scheme and port stay.
fn retarget_url(url: &str, host: &str) -> Result<String, ConfigurationEditError> {
    let mut parsed =
        reqwest::Url::parse(url).map_err(|_| invalid("has an unreadable web_control_url"))?;
    let url_host = if host.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{host}]")
    } else {
        host.to_owned()
    };
    parsed
        .set_host(Some(&url_host))
        .map_err(|_| invalid("the new host cannot be put into web_control_url"))?;
    Ok(parsed.into())
}

fn update_host(
    devices: &mut ArrayOfTables,
    name: &str,
    old_host: &str,
    new_host: &str,
    mac: Option<&MacAddress>,
) -> Result<(), ConfigurationEditError> {
    let table = devices
        .iter_mut()
        .find(|table| {
            let device_name = table.get(NAME_KEY).and_then(Item::as_str);
            device_name.is_some_and(|device_name| device_name.eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| invalid(&format!("no device named {name:?} to update")))?;
    let old = table
        .get_mut(HOST_KEY)
        .and_then(Item::as_value_mut)
        .ok_or_else(|| invalid(&format!("device {name:?} has no host")))?;
    let current = old.as_str().unwrap_or_default();
    if !same_host(current, old_host) {
        return Err(invalid(&format!(
            "device {name:?} is no longer at the address it was found at"
        )));
    }
    let decor = old.decor().clone();
    *old = Value::from(new_host);
    *old.decor_mut() = decor;
    if let (Some(mac), false) = (mac, table.contains_key(MAC_KEY)) {
        table.insert(MAC_KEY, value(mac.as_str()));
    }
    // The override must name the same host as `host`, so it moves with it.
    let url = table
        .get_mut(WEB_CONTROL_URL_KEY)
        .and_then(Item::as_value_mut);
    if let Some(url) = url {
        let retargeted = retarget_url(url.as_str().unwrap_or_default(), new_host)?;
        let decor = url.decor().clone();
        *url = Value::from(retargeted);
        *url.decor_mut() = decor;
    }
    Ok(())
}

/// Earlier backups are never overwritten or deleted: each apply keeps the text it replaced as
/// `<file>.<unix seconds>.bak`, with `-1`, `-2` … when that name exists.
fn write_with_backup(path: &Path, text: &str) -> io::Result<()> {
    let backup = free_backup_path(path)?;
    fs::copy(path, backup)?;
    let temporary = sibling(path, TEMPORARY_SUFFIX);
    let written = File::create(&temporary)
        .and_then(|file| write_flushed(file, text))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    written
}

fn free_backup_path(path: &Path) -> io::Result<PathBuf> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    let first = sibling(path, &format!(".{seconds}{BACKUP_SUFFIX}"));
    let numbered =
        (1..).map(|number| sibling(path, &format!(".{seconds}-{number}{BACKUP_SUFFIX}")));
    Ok(std::iter::once(first)
        .chain(numbered)
        .find(|candidate| !candidate.exists())
        .expect("an endless iterator has a free name"))
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = OsString::from(path.as_os_str());
    name.push(suffix);
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::files::{CONFIGURATION_FILE, load_configuration};

    fn found(name: &str, model: &str, host: &str) -> FoundReceiver {
        FoundReceiver {
            name: name.to_owned(),
            model: model.to_owned(),
            host: host.to_owned(),
            mac: None,
        }
    }

    fn plan(configuration: &Configuration, found: &[FoundReceiver]) -> Vec<DeviceChange> {
        plan_changes(configuration, found, &HostAddresses::default())
    }

    const NAMED_HOST: &str = "avr.example";
    const NAMED_HOST_ADDRESS: &str = "192.0.2.10";

    fn named_host_addresses() -> HostAddresses {
        let mut addresses = HostAddresses::default();
        addresses.insert(NAMED_HOST, vec![NAMED_HOST_ADDRESS.parse().unwrap()]);
        addresses
    }

    #[tokio::test]
    async fn configured_names_resolve_and_addresses_are_left_alone() {
        let current = configuration(
            "[[devices]]
name = \"Den\"
host = \"LocalHost\"

[[devices]]
name = \"Hall\"
host = \"192.0.2.10\"
",
        );
        let addresses = HostAddresses::resolve(&current).await;
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        assert!(addresses.same_receiver("localhost", "127.0.0.1"));
        assert_eq!(addresses.0.len(), 1);
        assert!(addresses.0["localhost"].contains(&loopback));
    }

    /// The search finds a receiver by address; configured by a name that
    /// resolves to it, the receiver is configured, whether it matches by name or not.
    #[test]
    fn receiver_configured_by_host_name_counts_as_configured() {
        let current = configuration(&format!(
            "[[devices]]
name = \"Den\"
host = \"{NAMED_HOST}\"
"
        ));
        for name in ["Den", "Other"] {
            let found = [found(name, "X3800H", NAMED_HOST_ADDRESS)];
            assert_eq!(
                plan_changes(&current, &found, &named_host_addresses()),
                Vec::new(),
                "{name}"
            );
        }
    }

    /// The receiver configured by name is still there, so an entry named like the model is no
    /// orphan that another receiver could take over.
    #[test]
    fn receiver_configured_by_host_name_is_not_gone() {
        let current = configuration(&format!(
            "[[devices]]
name = \"X3800H\"
host = \"{NAMED_HOST}\"
"
        ));
        let found = [
            found("Den", "X3800H", NAMED_HOST_ADDRESS),
            found("Kitchen", "X3800H", "192.0.2.11"),
        ];
        let changes = plan_changes(&current, &found, &named_host_addresses());
        assert_eq!(changes, vec![DeviceChange::Add(found[1].clone())]);
    }

    fn mac_address(text: &str) -> MacAddress {
        MacAddress::parse(text).unwrap()
    }

    fn found_with_mac(name: &str, model: &str, host: &str, mac: &str) -> FoundReceiver {
        FoundReceiver {
            mac: Some(mac_address(mac)),
            ..found(name, model, host)
        }
    }

    #[test]
    fn snippet_gives_clashing_names_distinct_entries_and_parses() {
        let receivers = [
            found_with_mac("Denon", "AVR-X3600H", "192.0.2.10", "AA:BB:CC:DD:EE:01"),
            found("Denon", "AVR-X3600H", "192.0.2.11"),
        ];
        let text = configuration_snippet(&receivers);
        let parsed = Configuration::from_toml(&text).unwrap();
        assert_eq!(parsed.devices.len(), 2);
        assert_eq!(
            parsed.devices[0].mac,
            Some(mac_address("AA:BB:CC:DD:EE:01"))
        );
        assert_ne!(parsed.devices[0].name, parsed.devices[1].name);
    }

    /// Texts of all backups in the folder, shortest first (every apply here makes the file longer).
    fn backups(folder: &Path) -> Vec<String> {
        let mut texts: Vec<String> = fs::read_dir(folder)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "bak"))
            .map(|path| fs::read_to_string(path).unwrap())
            .collect();
        texts.sort_by_key(String::len);
        texts
    }

    fn configuration(text: &str) -> Configuration {
        Configuration::from_toml(text).unwrap()
    }

    const COMMENTED: &str = "# my receivers\n\n[[devices]]\nname = \"Zebra\"  # first\nhost = \"192.0.2.10\"\n\n# second one\n[[devices]]\nname = \"Apple\"\nhost = \"192.0.2.11\"\n";

    #[test]
    fn plan_changes_cases() {
        let current = configuration(COMMENTED);
        let changes = plan(
            &current,
            &[
                found("Zebra", "X3800H", "192.0.2.10"),
                found("apple", "X3800H", "192.0.2.52"),
                found("Kitchen", "X1800H", "192.0.2.53"),
                found("Kitchen", "S760H", "192.0.2.54"),
                found("All", "S660H", "192.0.2.55"),
            ],
        );
        assert_eq!(
            changes,
            vec![
                DeviceChange::UpdateHost {
                    name: "Apple".to_owned(),
                    old_host: "192.0.2.11".to_owned(),
                    new_host: "192.0.2.52".to_owned(),
                    mac: None,
                },
                DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53")),
                DeviceChange::Add(found("Kitchen (S760H)", "S760H", "192.0.2.54")),
                DeviceChange::Add(found("All (S660H)", "S660H", "192.0.2.55")),
            ]
        );
    }

    #[test]
    fn plan_changes_keeps_added_names_unique() {
        let current = configuration(COMMENTED);
        let changes = plan(
            &current,
            &[
                found("Den", "X1800H", "192.0.2.60"),
                found("Den", "X1800H", "192.0.2.61"),
            ],
        );
        let names: Vec<&str> = changes
            .iter()
            .map(|change| match change {
                DeviceChange::Add(receiver) => receiver.name.as_str(),
                DeviceChange::UpdateHost { name, .. } => name.as_str(),
            })
            .collect();
        assert_eq!(names, ["Den", "Den (X1800H)"]);
    }

    #[test]
    fn create_refuses_existing_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, "mine").unwrap();
        let error = create_configuration(&path, &[found("A", "M", "192.0.2.1")]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&path).unwrap(), "mine");
    }

    #[test]
    fn created_file_loads() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        let receivers = [
            found("Living \"room\"", "X3800H", "192.0.2.10"),
            found("Bedroom", "S760H", "192.0.2.11"),
        ];
        create_configuration(&path, &receivers).unwrap();
        let loaded = load_configuration(&path).unwrap();
        assert_eq!(loaded.devices.len(), 2);
        assert_eq!(loaded.devices[0].name, "Living \"room\"");
        assert_eq!(loaded.devices[1].host, "192.0.2.11");
    }

    #[test]
    fn adding_keeps_comments_and_order_and_writes_backup() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let change = DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53"));

        apply_changes(&path, &[change]).unwrap();

        let expected =
            format!("{COMMENTED}\n[[devices]]\nname = \"Kitchen\"\nhost = \"192.0.2.53\"\n");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
        assert_eq!(backups(folder.path()), [COMMENTED]);
        assert!(!folder.path().join("config.toml.tmp").exists());
    }

    #[test]
    fn apply_returns_the_configuration_it_wrote() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let change = DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53"));

        let written = apply_changes(&path, &[change]).unwrap();

        assert_eq!(written, load_configuration(&path).unwrap());
        assert_eq!(written.devices.len(), 3);
    }

    /// These errors are logged; the receiver's address stays out of them.
    #[test]
    fn a_refused_move_names_no_host() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(
            &path,
            "[[devices]]\nname = \"Living room\"\nhost = \"192.0.2.10\"\nweb_control_url = \"https://192.0.2.10:10443\"\n",
        )
        .unwrap();
        for (old_host, new_host) in [("192.0.2.11", "192.0.2.52"), ("192.0.2.10", "bad host")] {
            let change = DeviceChange::UpdateHost {
                name: "Living room".to_owned(),
                old_host: old_host.to_owned(),
                new_host: new_host.to_owned(),
                mac: None,
            };
            let reason = apply_changes(&path, &[change]).unwrap_err().to_string();
            for host in ["192.0.2", "bad host"] {
                assert!(!reason.contains(host), "{reason}");
            }
        }
    }

    /// The Web Control override names the same host and moves with it.
    #[test]
    fn moved_receiver_with_web_control_url_is_updated() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(
            &path,
            "[[devices]]\nname = \"Living room\"\nhost = \"192.0.2.10\"\nweb_control_url = \"https://192.0.2.10:10443\"\n",
        )
        .unwrap();
        let change = DeviceChange::UpdateHost {
            name: "Living room".to_owned(),
            old_host: "192.0.2.10".to_owned(),
            new_host: "192.0.2.52".to_owned(),
            mac: None,
        };

        let written = apply_changes(&path, &[change]).unwrap();

        let device = &written.devices[0];
        assert_eq!(device.host, "192.0.2.52");
        assert_eq!(
            device.web_control_url.as_deref(),
            Some("https://192.0.2.52:10443/")
        );
    }

    #[test]
    fn moved_receiver_with_ipv6_web_control_url_is_updated() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(
            &path,
            "[[devices]]\nname = \"Living room\"\nhost = \"2001:db8::10\"\nweb_control_url = \"http://[2001:db8::10]:11080\"\n",
        )
        .unwrap();
        let change = DeviceChange::UpdateHost {
            name: "Living room".to_owned(),
            old_host: "2001:db8::10".to_owned(),
            new_host: "2001:db8::52".to_owned(),
            mac: None,
        };

        let written = apply_changes(&path, &[change]).unwrap();

        assert_eq!(
            written.devices[0].web_control_url.as_deref(),
            Some("http://[2001:db8::52]:11080/")
        );
    }

    #[test]
    fn updating_host_keeps_comments() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        let text = COMMENTED.replace("host = \"192.0.2.10\"", "host = \"192.0.2.10\" # wired");
        fs::write(&path, &text).unwrap();
        let change = DeviceChange::UpdateHost {
            name: "zebra".to_owned(),
            old_host: "192.0.2.10".to_owned(),
            new_host: "192.0.2.99".to_owned(),
            mac: None,
        };

        apply_changes(&path, &[change]).unwrap();

        let expected = text.replace("\"192.0.2.10\"", "\"192.0.2.99\"");
        assert_eq!(fs::read_to_string(&path).unwrap(), expected);
    }

    #[test]
    fn invalid_result_is_not_written() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let duplicate = DeviceChange::Add(found("zebra", "X1800H", "192.0.2.53"));

        let error = apply_changes(&path, &[duplicate]).unwrap_err();

        assert!(
            matches!(error, ConfigurationEditError::Invalid(_)),
            "{error:?}"
        );
        assert!(error.to_string().contains("zebra"), "{error}");
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
        assert!(backups(folder.path()).is_empty());
    }

    #[test]
    fn unparsable_file_is_not_touched() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, "[[devices]\nbroken").unwrap();
        let change = DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53"));
        let error = apply_changes(&path, &[change]).unwrap_err();
        assert!(
            matches!(error, ConfigurationEditError::Parse(_)),
            "{error:?}"
        );
    }

    /// toml_edit quotes the offending line, so a MAC on it reached the log in full.
    #[test]
    fn an_unparsable_file_is_reported_without_its_text() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(
            &path,
            "[[devices]]\nname = \"a\"\nmac = \"00:05:CD:00:00:01\nhost = \"h\"\n",
        )
        .unwrap();
        let change = DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53"));
        let reason = apply_changes(&path, &[change]).unwrap_err().to_string();
        assert!(!reason.contains("00:05:CD"), "{reason}");
        assert!(reason.contains("line 3"), "{reason}");
    }

    #[test]
    fn missing_file_is_a_read_error() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        let change = DeviceChange::Add(found("Kitchen", "X1800H", "192.0.2.53"));
        let error = apply_changes(&path, &[change]).unwrap_err();
        assert!(
            matches!(error, ConfigurationEditError::Read(_)),
            "{error:?}"
        );
    }

    #[test]
    fn update_of_unknown_name_is_invalid() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let change = DeviceChange::UpdateHost {
            name: "Nobody".to_owned(),
            old_host: "192.0.2.1".to_owned(),
            new_host: "192.0.2.2".to_owned(),
            mac: None,
        };
        let error = apply_changes(&path, &[change]).unwrap_err();
        assert!(
            matches!(error, ConfigurationEditError::Invalid(_)),
            "{error:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
    }

    #[test]
    fn update_of_a_host_changed_meanwhile_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let stale = update("zebra", "192.0.2.77", "192.0.2.99", None);

        let error = apply_changes(&path, &[stale]).unwrap_err();

        assert!(
            matches!(error, ConfigurationEditError::Invalid(_)),
            "{error:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
        assert!(backups(folder.path()).is_empty());
    }

    const MAC: &str = "02:00:00:00:00:01";
    const OTHER_MAC: &str = "02:00:00:00:00:02";

    fn update(name: &str, old_host: &str, new_host: &str, mac: Option<&str>) -> DeviceChange {
        DeviceChange::UpdateHost {
            name: name.to_owned(),
            old_host: old_host.to_owned(),
            new_host: new_host.to_owned(),
            mac: mac.map(mac_address),
        }
    }

    #[test]
    fn moved_receiver_with_mac_is_updated_not_added() {
        let current = configuration(&format!(
            "[[devices]]
name = \"Living room\"
host = \"192.0.2.10\"
mac = \"{MAC}\"
"
        ));
        let changes = plan(
            &current,
            &[found_with_mac(
                "PLAYER_NAME_1",
                "AVC-X3800H",
                "192.0.2.50",
                MAC,
            )],
        );
        let expected = update("Living room", "192.0.2.10", "192.0.2.50", Some(MAC));
        assert_eq!(changes, [expected]);
    }

    #[test]
    fn configured_host_is_skipped_even_with_other_name_and_mac() {
        let current = configuration(&format!(
            "[[devices]]
name = \"Living room\"
host = \"192.0.2.10\"
mac = \"{OTHER_MAC}\"
"
        ));
        let changes = plan(
            &current,
            &[found_with_mac(
                "PLAYER_NAME_1",
                "AVC-X3800H",
                "192.0.2.10",
                MAC,
            )],
        );
        assert_eq!(changes, []);
    }

    #[test]
    fn moved_hand_written_entry_matched_by_model() {
        let current = configuration(
            "[[devices]]
name = \"avc-x3800h\"
host = \"192.0.2.10\"
",
        );
        let changes = plan(
            &current,
            &[found("PLAYER_NAME_1", "AVC-X3800H", "192.0.2.50")],
        );
        assert_eq!(
            changes,
            [update("avc-x3800h", "192.0.2.10", "192.0.2.50", None)]
        );
    }

    #[test]
    fn ambiguous_orphans_stay_add() {
        let current = configuration(
            "[[devices]]
name = \"AVC-X3800H\"
host = \"192.0.2.10\"
",
        );
        let changes = plan(
            &current,
            &[
                found("PLAYER_1", "AVC-X3800H", "192.0.2.50"),
                found("PLAYER_2", "AVC-X3800H", "192.0.2.51"),
            ],
        );
        assert_eq!(
            changes,
            [
                DeviceChange::Add(found("PLAYER_1", "AVC-X3800H", "192.0.2.50")),
                DeviceChange::Add(found("PLAYER_2", "AVC-X3800H", "192.0.2.51")),
            ]
        );
    }

    #[test]
    fn hand_written_mac_spelling_still_matches() {
        let current = configuration(
            "[[devices]]
name = \"Living room\"
host = \"192.0.2.10\"
mac = \"02-00-00-00-00-01\"
",
        );
        let changes = plan(
            &current,
            &[found_with_mac(
                "PLAYER_NAME_1",
                "AVC-X3800H",
                "192.0.2.50",
                MAC,
            )],
        );
        let expected = update("Living room", "192.0.2.10", "192.0.2.50", Some(MAC));
        assert_eq!(changes, [expected]);
    }

    #[test]
    fn unreadable_mac_in_configuration_is_invalid() {
        let text = "[[devices]]
name = \"A\"
host = \"192.0.2.10\"
mac = \"nope\"
";
        assert!(Configuration::from_toml(text).is_err());
    }

    #[test]
    fn debug_output_hides_the_mac() {
        let receiver = found_with_mac("A", "M", "192.0.2.1", MAC);
        let change = update("A", "192.0.2.1", "192.0.2.2", Some(MAC));
        let current = configuration(&format!(
            "[[devices]]
name = \"A\"
host = \"192.0.2.1\"
mac = \"{MAC}\"
"
        ));
        for output in [
            format!("{receiver:?}"),
            format!("{change:?}"),
            format!("{current:?}"),
        ] {
            assert!(!output.contains(MAC), "{output}");
            assert!(!output.contains("02:00"), "{output}");
        }
    }

    #[test]
    fn same_name_with_other_mac_is_a_different_receiver() {
        let current = configuration(&format!(
            "[[devices]]
name = \"Den\"
host = \"192.0.2.10\"
mac = \"{OTHER_MAC}\"
"
        ));
        let changes = plan(
            &current,
            &[found_with_mac("Den", "S760H", "192.0.2.50", MAC)],
        );
        assert_eq!(
            changes,
            [DeviceChange::Add(found_with_mac(
                "Den (S760H)",
                "S760H",
                "192.0.2.50",
                MAC
            ))]
        );
    }

    #[test]
    fn mac_written_for_new_entries() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        create_configuration(&path, &[found_with_mac("A", "M", "192.0.2.1", MAC)]).unwrap();
        let created = load_configuration(&path).unwrap();
        assert_eq!(
            created.devices[0].mac.as_ref().map(MacAddress::as_str),
            Some(MAC)
        );

        let change = DeviceChange::Add(found_with_mac("B", "M", "192.0.2.2", OTHER_MAC));
        apply_changes(&path, &[change]).unwrap();
        let edited = load_configuration(&path).unwrap();
        assert_eq!(
            edited.devices[1].mac.as_ref().map(MacAddress::as_str),
            Some(OTHER_MAC)
        );
    }

    #[test]
    fn update_adds_mac_to_entry_without_one() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        let change = DeviceChange::UpdateHost {
            name: "Apple".to_owned(),
            old_host: "192.0.2.11".to_owned(),
            new_host: "192.0.2.52".to_owned(),
            mac: Some(mac_address(MAC)),
        };
        apply_changes(&path, &[change]).unwrap();
        let edited = load_configuration(&path).unwrap();
        assert_eq!(
            edited.devices[1].mac.as_ref().map(MacAddress::as_str),
            Some(MAC)
        );
        assert_eq!(edited.devices[1].host, "192.0.2.52");
    }

    #[test]
    fn two_applies_keep_two_backups() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();
        apply_changes(&path, &[DeviceChange::Add(found("K", "M", "192.0.2.53"))]).unwrap();
        let after_first = fs::read_to_string(&path).unwrap();
        apply_changes(&path, &[DeviceChange::Add(found("L", "M", "192.0.2.54"))]).unwrap();

        assert_eq!(backups(folder.path()), [COMMENTED, after_first.as_str()]);
    }

    #[test]
    fn rename_keeps_comments_and_writes_backup() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();

        let written = rename_device(&path, "zebra", "  Den ").unwrap();

        assert_eq!(written.devices[0].name, "Den");
        let text = fs::read_to_string(&path).unwrap();
        assert_eq!(text, COMMENTED.replace("\"Zebra\"", "\"Den\""));
        assert_eq!(backups(folder.path()), [COMMENTED]);
    }

    #[test]
    fn rename_to_a_taken_reserved_or_empty_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();

        for name in ["apple", "ALL", "  "] {
            let error = rename_device(&path, "Zebra", name).unwrap_err();
            assert!(
                matches!(error, ConfigurationEditError::Invalid(_)),
                "{name}: {error:?}"
            );
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
        assert!(backups(folder.path()).is_empty());
    }

    #[test]
    fn rename_of_an_unknown_device_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();

        let error = rename_device(&path, "Nobody", "Den").unwrap_err();

        assert!(matches!(error, ConfigurationEditError::Invalid(_)));
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
    }

    #[test]
    fn a_device_may_change_the_case_of_its_own_name() {
        let names = ["Zebra".to_owned(), "Apple".to_owned()];
        assert_eq!(check_device_name(&names, "Zebra", "zebra"), Ok(()));
        assert_eq!(
            check_device_name(&names, "Zebra", "APPLE"),
            Err(NameProblem::Taken)
        );
        assert_eq!(
            check_device_name(&names, "Zebra", "All"),
            Err(NameProblem::Reserved)
        );
        assert_eq!(
            check_device_name(&names, "Zebra", " "),
            Err(NameProblem::Empty)
        );
    }

    #[test]
    fn remove_keeps_the_other_entries_and_writes_backup() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, COMMENTED).unwrap();

        let written = remove_device(&path, "APPLE").unwrap();

        assert_eq!(written.devices.len(), 1);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# my receivers\n\n[[devices]]\nname = \"Zebra\"  # first"));
        assert!(!text.contains("Apple"));
        assert_eq!(backups(folder.path()), [COMMENTED]);
    }

    #[test]
    fn the_last_device_cannot_be_removed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        let single = "[[devices]]\nname = \"Only\"\nhost = \"192.0.2.10\"\n";
        fs::write(&path, single).unwrap();

        let error = remove_device(&path, "Only").unwrap_err();

        assert!(matches!(error, ConfigurationEditError::Invalid(_)));
        assert_eq!(fs::read_to_string(&path).unwrap(), single);
        assert!(backups(folder.path()).is_empty());
    }

    #[test]
    fn backup_moves_the_file_aside_without_overwriting_older_backups() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(CONFIGURATION_FILE);
        fs::write(&path, "first").unwrap();
        backup_file(&path).unwrap();
        fs::write(&path, "second").unwrap();
        backup_file(&path).unwrap();

        assert!(!path.exists());
        assert_eq!(backups(folder.path()), ["first", "second"]);
    }
}
