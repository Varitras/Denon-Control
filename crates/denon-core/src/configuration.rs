use std::collections::BTreeSet;
use std::net::IpAddr;

use serde::Deserialize;

use crate::MacAddress;
use crate::error::Error;
use crate::files::toml_problem;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Configuration {
    pub devices: Vec<DeviceConfiguration>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeviceConfiguration {
    pub name: String,
    /// Hostname or IP address without brackets, also for IPv6 (`::1`).
    pub host: String,
    /// Overrides the Web Control detection. Must name the same host as `host`: a self-signed
    /// certificate is accepted only for that name.
    pub web_control_url: Option<String>,
    /// The receiver's MAC address, `AA:BB:CC:DD:EE:FF`. Optional; written by receiver discovery
    /// so a receiver that got a new address is recognised instead of being added twice.
    #[serde(default)]
    pub mac: Option<MacAddress>,
}

/// URL host syntax; a bracketed `host` would never equal the server name TLS sees.
const IPV6_BRACKETS: [char; 2] = ['[', ']'];

impl Configuration {
    pub fn from_toml(text: &str) -> Result<Self, Error> {
        let configuration: Self = toml::from_str(text).map_err(|error| {
            Error::Configuration(toml_problem(text, error.message(), error.span()))
        })?;
        for device in &configuration.devices {
            device.validate()?;
        }
        configuration.check_names()?;
        Ok(configuration)
    }

    /// Devices are looked up by name without regard to ASCII case, so names must be unique that
    /// way, and a configuration without devices cannot control anything.
    pub(crate) fn check_names(&self) -> Result<(), Error> {
        if self.devices.is_empty() {
            return Err(Error::Configuration("no devices configured".to_owned()));
        }
        let mut seen = BTreeSet::new();
        for device in &self.devices {
            if !seen.insert(device.name.to_ascii_lowercase()) {
                return Err(Error::Configuration(format!(
                    "device name {:?} is used twice",
                    device.name
                )));
            }
        }
        Ok(())
    }
}

impl DeviceConfiguration {
    fn validate(&self) -> Result<(), Error> {
        let invalid = |reason: &str| {
            Err(Error::Configuration(format!(
                "device {:?} {reason}",
                self.name
            )))
        };
        if self.host.trim().is_empty() {
            return invalid("has an empty host");
        }
        if self.host.contains(IPV6_BRACKETS) {
            return invalid("has a bracketed host; write IPv6 addresses without brackets");
        }
        let Some(url) = &self.web_control_url else {
            return Ok(());
        };
        let Ok(parsed) = reqwest::Url::parse(url) else {
            return invalid("has an unreadable web_control_url");
        };
        let url_host = parsed.host_str().unwrap_or_default();
        if !same_host(url_host.trim_matches(IPV6_BRACKETS), &self.host) {
            return invalid("has a web_control_url for another host than `host`");
        }
        // Requests append `/ajax/...` to this base.
        let is_origin =
            parsed.path() == "/" && parsed.query().is_none() && parsed.fragment().is_none();
        if !is_origin {
            return invalid("has a web_control_url with a path, query or fragment");
        }
        Ok(())
    }
}

/// Addresses compare by value (`::1` equals `0:0::1`), names without regard to case.
pub(crate) fn same_host(first: &str, second: &str) -> bool {
    match (first.parse::<IpAddr>(), second.parse::<IpAddr>()) {
        (Ok(first), Ok(second)) => first == second,
        _ => first.eq_ignore_ascii_case(second),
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

    /// toml quotes the offending line, so a mistyped MAC address reached the log in full.
    #[test]
    fn a_mistyped_mac_stays_out_of_the_error() {
        let text = "[[devices]]\nname = \"a\"\nhost = \"h\"\nmac = \"00:05:CD:00:00:0\"\n";
        let Err(error) = Configuration::from_toml(text) else {
            panic!("a MAC with eleven digits was accepted");
        };
        let reason = error.to_string();
        assert!(!reason.contains("00:05:CD"), "{reason}");
        assert!(reason.contains("line 4"), "{reason}");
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
    fn rejects_bracketed_host() {
        let text = "[[devices]]
name = \"a\"
host = \"[::1]\"
";
        assert!(matches!(
            Configuration::from_toml(text),
            Err(Error::Configuration(_))
        ));
    }

    #[test]
    fn web_control_url_must_name_the_configured_host() {
        let other = "[[devices]]
name = \"a\"
host = \"127.0.0.1\"
web_control_url = \"https://localhost:10443\"
";
        assert!(matches!(
            Configuration::from_toml(other),
            Err(Error::Configuration(_))
        ));
        let unparsable = "[[devices]]
name = \"a\"
host = \"h\"
web_control_url = \"not a url\"
";
        assert!(matches!(
            Configuration::from_toml(unparsable),
            Err(Error::Configuration(_))
        ));
        let same = "[[devices]]
name = \"a\"
host = \"::1\"
web_control_url = \"https://[::1]:10443\"
";
        assert!(Configuration::from_toml(same).is_ok());
        let spelling = "[[devices]]
name = \"a\"
host = \"Receiver.Local\"
web_control_url = \"http://receiver.local:11080\"
";
        assert!(Configuration::from_toml(spelling).is_ok());
    }

    /// Web Control requests append `/ajax/...` to this base, so a path,
    /// query or fragment would send every read to a page that does not exist.
    #[test]
    fn web_control_url_is_an_origin_only() {
        for url in [
            "https://h:10443/index.html",
            "https://h:10443/?x=1",
            "https://h:10443/#top",
        ] {
            let text = format!(
                "[[devices]]
name = \"a\"
host = \"h\"
web_control_url = \"{url}\"
"
            );
            assert!(
                matches!(
                    Configuration::from_toml(&text),
                    Err(Error::Configuration(_))
                ),
                "{url}"
            );
        }
        for url in ["https://h:10443", "https://h:10443/"] {
            let text = format!(
                "[[devices]]
name = \"a\"
host = \"h\"
web_control_url = \"{url}\"
"
            );
            assert!(Configuration::from_toml(&text).is_ok(), "{url}");
        }
    }

    #[test]
    fn rejects_empty_host() {
        let text = "[[devices]]\nname = \"a\"\nhost = \" \"\n";
        assert!(matches!(
            Configuration::from_toml(text),
            Err(Error::Configuration(_))
        ));
    }

    #[test]
    fn duplicate_names_differing_in_case_are_refused() {
        let text = "[[devices]]
name = \"X3800H\"
host = \"a\"
[[devices]]
name = \"x3800h\"
host = \"b\"
";
        assert!(matches!(
            Configuration::from_toml(text),
            Err(Error::Configuration(_))
        ));
    }

    #[test]
    fn empty_device_list_is_refused() {
        assert!(matches!(
            Configuration::from_toml("devices = []"),
            Err(Error::Configuration(_))
        ));
    }

    /// The message of a value of the wrong type quotes the value, which can be an address.
    #[test]
    fn a_value_of_the_wrong_type_stays_out_of_the_error() {
        for (text, value) in [
            ("devices = \"192.0.2.10\"\n", "192.0.2.10"),
            ("devices = [\"192.0.2.10\"]\n", "192.0.2.10"),
            (
                "devices = [\"a \\\", expected 192.0.2.10\"]\n",
                "192.0.2.10",
            ),
            (
                "[[devices]]\nname = \"a\"\nhost = 3232235786\n",
                "3232235786",
            ),
            ("[[devices]]\nname = \"a\"\nhost = 192.02\n", "192.02"),
            (
                "[[devices]]\nname = \"a\"\nhost = \"h\"\nmac = [\"00:05:CD:00:00:01\"]\n",
                "00:05:CD",
            ),
        ] {
            let reason = Configuration::from_toml(text).unwrap_err().to_string();
            assert!(!reason.contains(value), "{reason}");
            assert!(reason.contains("line "), "{reason}");
            assert!(reason.contains("expected"), "{reason}");
        }
    }
}
