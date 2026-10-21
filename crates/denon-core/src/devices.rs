//! The configured receivers as one set, and HEOS discovery of receivers on the network.

use std::collections::BTreeMap;

use denon_protocol::HeosPlayer;

use crate::actor::{Receiver, ReceiverHandle};
use crate::configuration::Configuration;
use crate::error::Error;
use crate::heos_link::{HEOS_PORT, HeosLink};

/// HEOS lists speakers and soundbars too; only AV receivers are controllable here.
const RECEIVER_MODEL_PREFIX: &str = "Denon AV";

pub struct Devices {
    receivers: BTreeMap<String, ReceiverHandle>,
}

impl Devices {
    /// Starts one actor per configured device on the current tokio runtime. Devices are keyed
    /// by name, so a duplicate name is rejected rather than silently dropping a receiver.
    pub fn start(configuration: &Configuration) -> Result<Self, Error> {
        let mut names = BTreeMap::new();
        for device in &configuration.devices {
            if names.insert(device.name.as_str(), ()).is_some() {
                return Err(Error::Configuration(format!(
                    "device name {:?} is used twice",
                    device.name
                )));
            }
        }
        let receivers = configuration
            .devices
            .iter()
            .map(|device| (device.name.clone(), Receiver::spawn(device.clone())))
            .collect();
        Ok(Self { receivers })
    }

    pub fn get(&self, name: &str) -> Option<&ReceiverHandle> {
        self.receivers.get(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.receivers.keys().map(String::as_str)
    }

    /// Stops every actor and waits until each has finished.
    pub async fn shutdown(self) {
        for handle in self.receivers.into_values() {
            handle.shutdown().await;
        }
    }
}

/// Asks the HEOS device at `known_host` for the players of its network and keeps the
/// receivers among them.
pub async fn discover_via_heos(known_host: &str) -> Result<Vec<HeosPlayer>, Error> {
    discover_at(known_host, HEOS_PORT).await
}

/// `discover_via_heos` against another port, for the simulator.
#[cfg(feature = "test-support")]
pub async fn discover_via_heos_with_port(
    known_host: &str,
    heos_port: u16,
) -> Result<Vec<HeosPlayer>, Error> {
    discover_at(known_host, heos_port).await
}

async fn discover_at(known_host: &str, heos_port: u16) -> Result<Vec<HeosPlayer>, Error> {
    let mut link = HeosLink::connect(known_host, heos_port).await?;
    let players = link.players().await?;
    Ok(players
        .into_iter()
        .filter(|player| player.model.starts_with(RECEIVER_MODEL_PREFIX))
        .collect())
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    use super::*;
    use crate::configuration::DeviceConfiguration;
    use crate::simulator::{SimulatedReceiver, SimulatorProfile};

    fn device(name: &str) -> DeviceConfiguration {
        DeviceConfiguration {
            name: name.to_owned(),
            host: "127.0.0.1".to_owned(),
            web_control_url: None,
        }
    }

    #[tokio::test]
    async fn starts_one_actor_per_device() {
        let configuration = Configuration {
            devices: vec![device("Living room"), device("Bedroom")],
        };
        let devices = Devices::start(&configuration).unwrap();
        assert!(devices.get("Living room").is_some());
        assert!(devices.get("Bedroom").is_some());
        assert!(devices.get("Kitchen").is_none());
        assert_eq!(devices.names().count(), 2);
        devices.shutdown().await;
    }

    #[tokio::test]
    async fn duplicate_device_names_are_rejected() {
        let configuration = Configuration {
            devices: vec![device("Same"), device("Same")],
        };
        let result = Devices::start(&configuration);
        assert!(matches!(result, Err(Error::Configuration(_))));
    }

    #[tokio::test]
    async fn discovery_lists_players() {
        let receiver = SimulatedReceiver::start(SimulatorProfile::X3800h).await;
        let address = receiver.heos_address();
        let players = discover_via_heos_with_port(&address.ip().to_string(), address.port())
            .await
            .unwrap();
        let models: Vec<&str> = players.iter().map(|player| player.model.as_str()).collect();
        assert_eq!(models, ["Denon AVC-X3800H", "Denon AVR-X3600H"]);
    }

    #[tokio::test]
    async fn discovery_skips_non_receivers() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (reader, mut writer) = stream.into_split();
            BufReader::new(reader)
                .read_line(&mut String::new())
                .await
                .unwrap();
            let reply = r#"{"heos":{"command":"player/get_players","result":"success","message":""},"payload":[{"name":"SPEAKER","pid":7,"model":"Denon Home 150","version":"1","ip":"HOST_3"},{"name":"RECEIVER","pid":8,"model":"Denon AVR-X3600H","version":"1","ip":"HOST_2"}]}"#;
            writer
                .write_all(format!("{reply}\r\n").as_bytes())
                .await
                .unwrap();
        });
        let players = discover_via_heos_with_port(&address.ip().to_string(), address.port())
            .await
            .unwrap();
        let names: Vec<&str> = players.iter().map(|player| player.name.as_str()).collect();
        assert_eq!(names, ["RECEIVER"]);
    }
}
