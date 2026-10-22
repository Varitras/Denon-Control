//! Creating and editing `config.toml` for receiver discovery: comments, order and formatting of
//! untouched entries stay, the old file is kept as a backup, and nothing invalid is written.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value, value};

use crate::configuration::same_host;
use crate::{Configuration, Error, FoundReceiver};

/// One difference between the configuration and the receivers found on the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceChange {
    Add(FoundReceiver),
    UpdateHost {
        name: String,
        old_host: String,
        new_host: String,
    },
}

#[derive(Debug)]
pub enum ConfigurationEditError {
    Read(io::Error),
    Parse(String),
    Invalid(Error),
    Write(io::Error),
}

/// The CLI refuses a device named `all` (it addresses every device), so discovery never
/// proposes one.
const RESERVED_NAME: &str = "all";
const DEVICES_KEY: &str = "devices";
const NAME_KEY: &str = "name";
const HOST_KEY: &str = "host";
const BACKUP_SUFFIX: &str = ".bak";
const TEMPORARY_SUFFIX: &str = ".tmp";

/// Compares the configuration with the found receivers: a configured host is skipped, a
/// configured name on another host is an update, anything else is added. A new name that is
/// taken (or reserved) gets the model appended, and the host if that is taken as well.
pub fn plan_changes(configuration: &Configuration, found: &[FoundReceiver]) -> Vec<DeviceChange> {
    let mut taken: BTreeSet<String> = configuration
        .devices
        .iter()
        .map(|device| device.name.to_ascii_lowercase())
        .collect();
    taken.insert(RESERVED_NAME.to_owned());
    let mut changes = Vec::new();
    for receiver in found {
        let configured_host = configuration
            .devices
            .iter()
            .any(|device| same_host(&device.host, &receiver.host));
        if configured_host {
            continue;
        }
        let same_name = configuration
            .devices
            .iter()
            .find(|device| device.name.eq_ignore_ascii_case(&receiver.name));
        if let Some(device) = same_name {
            changes.push(DeviceChange::UpdateHost {
                name: device.name.clone(),
                old_host: device.host.clone(),
                new_host: receiver.host.clone(),
            });
            continue;
        }
        let name = unique_name(receiver, &taken);
        taken.insert(name.to_ascii_lowercase());
        changes.push(DeviceChange::Add(FoundReceiver {
            name,
            ..receiver.clone()
        }));
    }
    changes
}

fn unique_name(receiver: &FoundReceiver, taken: &BTreeSet<String>) -> String {
    let with_model = format!("{} ({})", receiver.name, receiver.model);
    let with_host = format!("{with_model} ({})", receiver.host);
    [receiver.name.clone(), with_model, with_host.clone()]
        .into_iter()
        .find(|candidate| !taken.contains(&candidate.to_ascii_lowercase()))
        .unwrap_or(with_host)
}

/// Writes a new configuration file; refuses when the file exists already, also when it appeared
/// after the caller looked.
pub fn create_configuration(path: &Path, receivers: &[FoundReceiver]) -> io::Result<()> {
    let mut document = DocumentMut::new();
    let mut devices = ArrayOfTables::new();
    for receiver in receivers {
        devices.push(device_table(receiver));
    }
    document[DEVICES_KEY] = Item::ArrayOfTables(devices);
    let text = document.to_string();
    Configuration::from_toml(&text)
        .map_err(|error| io::Error::new(ErrorKind::InvalidInput, error.to_string()))?;
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(text.as_bytes())
}

/// Applies the changes to the existing file. The result must pass `Configuration::from_toml`,
/// otherwise nothing is written; the old file is kept as `<file>.bak`.
pub fn apply_changes(path: &Path, changes: &[DeviceChange]) -> Result<(), ConfigurationEditError> {
    let text = fs::read_to_string(path).map_err(ConfigurationEditError::Read)?;
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| ConfigurationEditError::Parse(error.to_string()))?;
    let devices = document
        .get_mut(DEVICES_KEY)
        .and_then(Item::as_array_of_tables_mut)
        .ok_or_else(|| invalid("no [[devices]] list"))?;
    for change in changes {
        match change {
            DeviceChange::Add(receiver) => devices.push(device_table(receiver)),
            DeviceChange::UpdateHost { name, new_host, .. } => {
                update_host(devices, name, new_host)?
            }
        }
    }
    let edited = document.to_string();
    Configuration::from_toml(&edited).map_err(ConfigurationEditError::Invalid)?;
    write_with_backup(path, &edited).map_err(ConfigurationEditError::Write)
}

fn invalid(reason: &str) -> ConfigurationEditError {
    ConfigurationEditError::Invalid(Error::Configuration(reason.to_owned()))
}

fn device_table(receiver: &FoundReceiver) -> Table {
    let mut table = Table::new();
    table.insert(NAME_KEY, value(&receiver.name));
    table.insert(HOST_KEY, value(&receiver.host));
    table.decor_mut().set_prefix(
        "
",
    );
    table
}

fn update_host(
    devices: &mut ArrayOfTables,
    name: &str,
    new_host: &str,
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
    let decor = old.decor().clone();
    *old = Value::from(new_host);
    *old.decor_mut() = decor;
    Ok(())
}

fn write_with_backup(path: &Path, text: &str) -> io::Result<()> {
    fs::copy(path, sibling(path, BACKUP_SUFFIX))?;
    let temporary = sibling(path, TEMPORARY_SUFFIX);
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)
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
        }
    }

    fn configuration(text: &str) -> Configuration {
        Configuration::from_toml(text).unwrap()
    }

    const COMMENTED: &str = "# my receivers\n\n[[devices]]\nname = \"Zebra\"  # first\nhost = \"192.0.2.10\"\n\n# second one\n[[devices]]\nname = \"Apple\"\nhost = \"192.0.2.11\"\n";

    #[test]
    fn plan_changes_cases() {
        let current = configuration(COMMENTED);
        let changes = plan_changes(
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
        let changes = plan_changes(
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
        let backup = folder.path().join("config.toml.bak");
        assert_eq!(fs::read_to_string(backup).unwrap(), COMMENTED);
        assert!(!folder.path().join("config.toml.tmp").exists());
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
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
        assert!(!folder.path().join("config.toml.bak").exists());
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
        };
        let error = apply_changes(&path, &[change]).unwrap_err();
        assert!(
            matches!(error, ConfigurationEditError::Invalid(_)),
            "{error:?}"
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), COMMENTED);
    }
}
