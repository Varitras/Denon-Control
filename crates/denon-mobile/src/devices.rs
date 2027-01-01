//! The receivers in `config.toml`, the same file as on a computer, and the search for new ones.

use std::io::ErrorKind;
use std::sync::Arc;

use denon_core::files::{
    ConfigurationEditError, ConfigurationLoadError, DeviceChange, HostAddresses, NameProblem,
    apply_changes, backup_file, check_device_name, create_configuration, load_configuration,
    plan_addition, plan_changes, remove_device, rename_device,
};
use denon_core::{Configuration, DeviceConfiguration, FoundReceiver, MacAddress};

use crate::session::{Engine, Session, locked};

#[cfg(test)]
mod tests;

/// Why a call about the saved receivers failed. `detail` is English and for a report of the
/// problem, not for the screen.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum DeviceError {
    /// No receiver is saved under this name.
    #[error("no such receiver")]
    NoSuchDevice,
    #[error("the name is empty")]
    NameEmpty,
    /// The name has a meaning of its own in the configuration (`all`).
    #[error("the name is reserved")]
    NameReserved,
    /// Another receiver has the name; upper and lower case count as the same.
    #[error("the name is used already")]
    NameTaken,
    /// `config.toml` cannot be read as a list of receivers; `Session::reset_devices` starts anew.
    #[error("the saved receivers are damaged: {detail}")]
    Damaged { detail: String },
    /// The saved receivers changed since the search; nothing was changed, and the next search
    /// compares anew.
    #[error("the saved receivers have changed")]
    ListChanged,
    /// Reading or writing `config.toml` failed; nothing was changed.
    #[error("the saved receivers cannot be reached: {detail}")]
    Storage { detail: String },
}

impl From<NameProblem> for DeviceError {
    fn from(problem: NameProblem) -> Self {
        match problem {
            NameProblem::Empty => Self::NameEmpty,
            NameProblem::Reserved => Self::NameReserved,
            NameProblem::Taken => Self::NameTaken,
        }
    }
}

impl From<ConfigurationLoadError> for DeviceError {
    fn from(error: ConfigurationLoadError) -> Self {
        let detail = error.to_string();
        match error {
            ConfigurationLoadError::Missing { .. } => Self::NoSuchDevice,
            ConfigurationLoadError::Unreadable { .. } => Self::Storage { detail },
            ConfigurationLoadError::Invalid { .. } => Self::Damaged { detail },
        }
    }
}

impl From<ConfigurationEditError> for DeviceError {
    fn from(error: ConfigurationEditError) -> Self {
        let detail = error.to_string();
        match error {
            ConfigurationEditError::Read(_) | ConfigurationEditError::Write(_) => {
                Self::Storage { detail }
            }
            ConfigurationEditError::Parse(_) | ConfigurationEditError::Invalid(_) => {
                Self::Damaged { detail }
            }
        }
    }
}

impl From<std::io::Error> for DeviceError {
    fn from(error: std::io::Error) -> Self {
        let detail = error.to_string();
        Self::Storage { detail }
    }
}

/// A saved receiver.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Device {
    /// Unique without regard to upper and lower case; what the other calls name it by.
    pub name: String,
    /// Its address or host name.
    pub host: String,
}

impl From<&DeviceConfiguration> for Device {
    fn from(device: &DeviceConfiguration) -> Self {
        Self {
            name: device.name.clone(),
            host: device.host.clone(),
        }
    }
}

/// A receiver that answered.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FoundDevice {
    /// The name set at the receiver, else its model.
    pub name: String,
    pub model: String,
    /// Its address.
    pub host: String,
    /// `AA:BB:CC:DD:EE:FF`; `None` when it tells none.
    pub mac: Option<String>,
    pub status: FoundStatus,
}

/// How a found receiver relates to the saved ones.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum FoundStatus {
    New,
    /// Saved with this address already.
    Saved,
    /// Saved as `name` with the other address `host`; `add_device` corrects that one.
    Moved {
        name: String,
        host: String,
    },
}

impl FoundDevice {
    fn new(found: FoundReceiver, status: FoundStatus) -> Self {
        Self {
            name: found.name,
            model: found.model,
            host: found.host,
            mac: found.mac.map(|mac| mac.as_str().to_owned()),
            status,
        }
    }

    fn into_receiver(self) -> FoundReceiver {
        FoundReceiver {
            name: self.name,
            model: self.model,
            host: self.host,
            mac: self.mac.as_deref().and_then(MacAddress::parse),
        }
    }
}

#[uniffi::export]
impl Session {
    /// The saved receivers in the order they were added; empty when there are none yet. Fails with
    /// `DeviceError::Damaged` for a file that cannot be read as such a list.
    pub async fn devices(&self) -> Result<Vec<Device>, DeviceError> {
        self.on_files(|engine| {
            let configuration = engine.configuration()?;
            Ok(configuration.devices.iter().map(Device::from).collect())
        })
        .await
    }

    /// Looks for receivers in the home network, for 2 seconds and up to some more until each has
    /// answered. Empty when none did or there is no network. On Android 17 the app needs the
    /// permission for the local network first, or nothing is ever found.
    pub async fn search(&self) -> Vec<FoundDevice> {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move {
            let found = engine.network.search().await;
            engine.related_to_saved(found).await
        })
        .await
    }

    /// Asks the receiver at `host`, an address or host name; `None` when none answers there within
    /// some seconds.
    pub async fn check_address(&self, host: String) -> Option<FoundDevice> {
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move {
            let found = engine.network.confirm(host.trim()).await?;
            engine.related_to_saved(vec![found]).await.pop()
        })
        .await
    }

    /// Saves a receiver `search` or `check_address` returned, and returns it as saved: the name is
    /// extended when another receiver has it. One shown as new never changes a saved one, and one
    /// shown as moved corrects only the address of the one named there. `DeviceError::ListChanged`
    /// when the saved receivers do not fit what was shown any more.
    pub async fn add_device(&self, found: FoundDevice) -> Result<Device, DeviceError> {
        let engine = Arc::clone(&self.engine);
        let addresses = self.on_runtime(async move { engine.saved_addresses().await });
        let addresses = addresses.await;
        self.on_files(move |engine| engine.add(found, &addresses))
            .await
    }

    /// Renames a saved receiver. An open connection to it goes on.
    pub async fn rename_device(&self, name: String, new_name: String) -> Result<(), DeviceError> {
        self.on_files(move |engine| engine.rename(&name, &new_name))
            .await
    }

    /// Removes a saved receiver, and ends the connection when it is the open one. `config.toml` of
    /// the last one is kept as a copy with another name, and the app begins without any.
    pub async fn remove_device(&self, name: String) -> Result<(), DeviceError> {
        let removed = name.clone();
        self.on_files(move |engine| engine.remove(&removed)).await?;
        let engine = Arc::clone(&self.engine);
        self.on_runtime(async move {
            if engine.is_open(&name) {
                engine.close().await;
            }
        })
        .await;
        Ok(())
    }

    /// Puts a damaged `config.toml` aside as a copy with another name; the app begins without
    /// receivers.
    pub async fn reset_devices(&self) -> Result<(), DeviceError> {
        self.on_files(Engine::put_configuration_aside).await
    }
}

impl Session {
    /// File work, one after another and beside the receiver's own work.
    async fn on_files<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Engine) -> Result<T, DeviceError> + Send + 'static,
    ) -> Result<T, DeviceError> {
        let engine = Arc::clone(&self.engine);
        let work = async move {
            let done = tokio::task::spawn_blocking(move || {
                let _turn = locked(&engine.files_turn);
                work(&engine)
            });
            done.await
        };
        match self.on_runtime(work).await {
            Ok(result) => result,
            Err(error) => std::panic::resume_unwind(error.into_panic()),
        }
    }
}

impl Engine {
    /// Without a file there are no receivers yet, which is no error.
    fn configuration(&self) -> Result<Configuration, DeviceError> {
        match load_configuration(&self.configuration_path()) {
            Err(ConfigurationLoadError::Missing { .. }) => Ok(Configuration {
                devices: Vec::new(),
            }),
            other => Ok(other?),
        }
    }

    /// Damaged or unreadable counts as none here: a search still shows what it found.
    fn known_configuration(&self) -> Configuration {
        self.configuration().unwrap_or(Configuration {
            devices: Vec::new(),
        })
    }

    async fn saved_addresses(&self) -> HostAddresses {
        HostAddresses::resolve(&self.known_configuration()).await
    }

    async fn related_to_saved(&self, found: Vec<FoundReceiver>) -> Vec<FoundDevice> {
        let configuration = self.known_configuration();
        let addresses = HostAddresses::resolve(&configuration).await;
        let changes = plan_changes(&configuration, &found, &addresses);
        let status_of = |host: &str| {
            let change = changes.iter().find(|change| match change {
                DeviceChange::Add(receiver) => receiver.host == host,
                DeviceChange::UpdateHost { new_host, .. } => new_host == host,
            });
            match change {
                None => FoundStatus::Saved,
                Some(DeviceChange::Add(_)) => FoundStatus::New,
                Some(DeviceChange::UpdateHost { name, old_host, .. }) => FoundStatus::Moved {
                    name: name.clone(),
                    host: old_host.clone(),
                },
            }
        };
        found
            .into_iter()
            .map(|found| {
                let status = status_of(&found.host);
                FoundDevice::new(found, status)
            })
            .collect()
    }

    fn add(&self, found: FoundDevice, addresses: &HostAddresses) -> Result<Device, DeviceError> {
        let path = self.configuration_path();
        let before = self.configuration()?;
        let status = found.status.clone();
        let receiver = found.into_receiver();
        let is_there =
            |device: &&DeviceConfiguration| addresses.same_receiver(&device.host, &receiver.host);
        if let Some(device) = before.devices.iter().find(is_there) {
            let is_other =
                matches!(&status, FoundStatus::Moved { name, .. } if *name != device.name);
            return if is_other {
                Err(DeviceError::ListChanged)
            } else {
                Ok(device.into())
            };
        }
        let change = change_as_shown(&before, &receiver, &status)?;
        let after = match &change {
            DeviceChange::Add(receiver) if before.devices.is_empty() => {
                create_configuration(&path, std::slice::from_ref(receiver))?;
                load_configuration(&path)?
            }
            _ => apply_changes(&path, std::slice::from_ref(&change))?,
        };
        let (DeviceChange::Add(FoundReceiver { name, .. }) | DeviceChange::UpdateHost { name, .. }) =
            change;
        let saved = after.devices.iter().find(|device| device.name == name);
        saved.map(Device::from).ok_or(DeviceError::NoSuchDevice)
    }

    fn rename(&self, name: &str, new_name: &str) -> Result<(), DeviceError> {
        let configuration = self.configuration()?;
        let names: Vec<String> = configuration
            .devices
            .into_iter()
            .map(|device| device.name)
            .collect();
        let current = names.iter().find(|known| known.eq_ignore_ascii_case(name));
        let current = current.ok_or(DeviceError::NoSuchDevice)?;
        check_device_name(&names, current, new_name)?;
        rename_device(&self.configuration_path(), current, new_name)?;
        self.move_name(current, new_name.trim());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), DeviceError> {
        let devices = self.configuration()?.devices;
        let is_named = |device: &&DeviceConfiguration| device.name.eq_ignore_ascii_case(name);
        let device = devices.iter().find(is_named);
        let device = device.ok_or(DeviceError::NoSuchDevice)?;
        // A configuration without receivers is not valid, so the last one takes the file with it.
        if devices.len() == 1 {
            self.put_configuration_aside()?;
        } else {
            remove_device(&self.configuration_path(), &device.name)?;
        }
        locked(&self.histories).remove(&device.name);
        Ok(())
    }

    fn put_configuration_aside(&self) -> Result<(), DeviceError> {
        match backup_file(&self.configuration_path()) {
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            other => {
                other?;
                Ok(())
            }
        }
    }
}

/// What the user agreed to when `receiver` was shown as `status`, unless the saved receivers
/// have changed since in a way that would make it another change.
fn change_as_shown(
    saved: &Configuration,
    receiver: &FoundReceiver,
    status: &FoundStatus,
) -> Result<DeviceChange, DeviceError> {
    let has_its_mac =
        |device: &DeviceConfiguration| device.mac.is_some() && device.mac == receiver.mac;
    match status {
        FoundStatus::New if !saved.devices.iter().any(has_its_mac) => {
            Ok(plan_addition(saved, receiver))
        }
        FoundStatus::New | FoundStatus::Saved => Err(DeviceError::ListChanged),
        FoundStatus::Moved { name, host } => {
            let mut devices = saved.devices.iter();
            let device = devices.find(|device| device.name == *name && device.host == *host);
            let device = device.ok_or(DeviceError::ListChanged)?;
            let is_another = device.mac.is_some() && receiver.mac.is_some() && !has_its_mac(device);
            if is_another {
                return Err(DeviceError::ListChanged);
            }
            Ok(DeviceChange::UpdateHost {
                name: name.clone(),
                old_host: host.clone(),
                new_host: receiver.host.clone(),
                mac: receiver.mac.clone(),
            })
        }
    }
}
