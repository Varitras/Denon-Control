use std::path::Path;

use denon_core::files::{self, ConfigurationLoadError};
use denon_core::{Configuration, DeviceConfiguration};

use crate::CliError;
use crate::arguments::ALL_DEVICES;

pub use denon_core::files::CONFIGURATION_EXAMPLE;

#[derive(Debug, PartialEq, Eq)]
pub enum Selection {
    One(DeviceConfiguration),
    All(Vec<DeviceConfiguration>),
}

pub fn load(path: &Path) -> Result<Configuration, CliError> {
    let configuration = files::load_configuration(path).map_err(describe)?;
    let shadows_all = configuration
        .devices
        .iter()
        .any(|device| device.name.eq_ignore_ascii_case(ALL_DEVICES));
    if shadows_all {
        return Err(CliError::Configuration(format!(
            "{}: a device cannot be named {ALL_DEVICES:?}, it selects every device",
            path.display()
        )));
    }
    Ok(configuration)
}

fn describe(error: ConfigurationLoadError) -> CliError {
    let message = match error {
        ConfigurationLoadError::Missing { path } => format!(
            "configuration file {} not found; create it, for example:
{CONFIGURATION_EXAMPLE}",
            path.display()
        ),
        ConfigurationLoadError::Unreadable { path, error } => {
            format!("cannot read {}: {error}", path.display())
        }
        ConfigurationLoadError::Invalid { path, error } => {
            format!("{}: {error}", path.display())
        }
    };
    CliError::Configuration(message)
}

pub fn select(configuration: &Configuration, device: Option<&str>) -> Result<Selection, CliError> {
    let Some(requested) = device else {
        return configuration
            .devices
            .first()
            .cloned()
            .map(Selection::One)
            .ok_or_else(|| CliError::Configuration("no devices configured".to_owned()));
    };
    if requested.eq_ignore_ascii_case(ALL_DEVICES) {
        return Ok(Selection::All(configuration.devices.clone()));
    }
    configuration
        .devices
        .iter()
        .find(|candidate| candidate.name.eq_ignore_ascii_case(requested))
        .cloned()
        .map(Selection::One)
        .ok_or_else(|| {
            let names: Vec<&str> = configuration
                .devices
                .iter()
                .map(|candidate| candidate.name.as_str())
                .collect();
            CliError::Usage(format!(
                "unknown device {requested:?}; configured devices: {}",
                names.join(", ")
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn configuration() -> Configuration {
        Configuration::from_toml(CONFIGURATION_EXAMPLE).unwrap()
    }

    #[test]
    fn first_device_is_default() {
        let selection = select(&configuration(), None).unwrap();
        let Selection::One(device) = selection else {
            panic!("expected one device");
        };
        assert_eq!(device.name, "Living room");
    }

    #[test]
    fn device_name_matches_case_insensitively() {
        let selection = select(&configuration(), Some("bEDROOM")).unwrap();
        let Selection::One(device) = selection else {
            panic!("expected one device");
        };
        assert_eq!(device.host, "192.0.2.11");
    }

    #[test]
    fn unknown_device_lists_names() {
        let error = select(&configuration(), Some("Kitchen")).unwrap_err();
        let CliError::Usage(message) = error else {
            panic!("expected a usage error");
        };
        assert!(message.contains("Living room, Bedroom"), "{message}");
    }

    #[test]
    fn all_selects_every_device() {
        let selection = select(&configuration(), Some(ALL_DEVICES)).unwrap();
        let Selection::All(devices) = selection else {
            panic!("expected all devices");
        };
        assert_eq!(devices.len(), 2);
    }

    #[test]
    fn all_matches_ignoring_case() {
        let selection = select(&configuration(), Some("ALL")).unwrap();
        assert!(matches!(selection, Selection::All(_)));
    }

    #[test]
    fn device_named_all_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.toml");
        std::fs::write(
            &path,
            "[[devices]]
name = \"All\"
host = \"192.0.2.10\"
",
        )
        .unwrap();
        let error = load(&path).unwrap_err();
        let CliError::Configuration(message) = error else {
            panic!("expected a configuration error");
        };
        assert!(message.contains("cannot be named"), "{message}");
    }

    #[test]
    fn unreadable_configuration_is_not_reported_as_missing() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("config.toml");
        std::fs::create_dir(&path).unwrap();
        let error = load(&path).unwrap_err();
        let CliError::Configuration(message) = error else {
            panic!("expected a configuration error");
        };
        assert!(message.starts_with("cannot read "), "{message}");
        assert!(!message.contains("not found"), "{message}");
    }

    #[test]
    fn missing_file_names_path_and_example() {
        let path = Path::new("no-such-folder").join("config.toml");
        let error = load(&path).unwrap_err();
        let CliError::Configuration(message) = error else {
            panic!("expected a configuration error");
        };
        assert!(message.contains("no-such-folder"), "{message}");
        assert!(message.contains("[[devices]]"), "{message}");
    }
}
