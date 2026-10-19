use serde::Deserialize;

use crate::error::Error;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub devices: Vec<DeviceConfiguration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceConfiguration {
    pub name: String,
    pub host: String,
    pub web_control_url: Option<String>,
}

impl Configuration {
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let configuration: Self =
            toml::from_str(text).map_err(|error| Error::Configuration(error.to_string()))?;
        if let Some(device) = configuration
            .devices
            .iter()
            .find(|device| device.host.trim().is_empty())
        {
            return Err(Error::Configuration(format!(
                "device {:?} has an empty host",
                device.name
            )));
        }
        Ok(configuration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_two_devices() {
        let text = r#"
[[devices]]
name = "Living room"
host = "receiver-a.local"

[[devices]]
name = "Bedroom"
host = "receiver-b.local"
web_control_url = "http://receiver-b.local:11080"
"#;
        let configuration = Configuration::from_toml(text).unwrap();
        assert_eq!(configuration.devices.len(), 2);
        assert_eq!(configuration.devices[0].web_control_url, None);
        assert_eq!(
            configuration.devices[1].web_control_url.as_deref(),
            Some("http://receiver-b.local:11080")
        );
    }

    #[test]
    fn rejects_unknown_key() {
        let text = "[[devices]]\nname = \"a\"\nhost = \"h\"\nport = 23\n";
        assert!(matches!(
            Configuration::from_toml(text),
            Err(Error::Configuration(_))
        ));
    }

    #[test]
    fn rejects_empty_host() {
        let text = "[[devices]]\nname = \"a\"\nhost = \" \"\n";
        assert!(matches!(
            Configuration::from_toml(text),
            Err(Error::Configuration(_))
        ));
    }
}
