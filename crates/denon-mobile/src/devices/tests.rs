use denon_core::SimulatorProfile::X3800h;

use super::*;
use crate::test_bench::Bench;

const MODEL: &str = "AVC-X3800H";
/// Named like its model and without a MAC address, as older versions saved it.
const OLD_ENTRY: &str = "[[devices]]\nname = \"AVC-X3800H\"\nhost = \"192.0.2.10\"\n";
const OLD_HOST: &str = "192.0.2.10";

fn mac_ending_in(number: u8) -> String {
    format!("02:00:00:00:00:{number:02}")
}

/// The one whose addresses end in `number`.
fn receiver(name: &str, number: u8) -> FoundReceiver {
    FoundReceiver {
        name: name.to_owned(),
        model: MODEL.to_owned(),
        host: format!("192.0.2.{number}"),
        mac: MacAddress::parse(&mac_ending_in(number)),
    }
}

struct Files(Bench);

impl Files {
    async fn with(configuration: &str) -> Self {
        let files = Self(Bench::new(X3800h).await);
        files.write(configuration);
        files
    }

    fn write(&self, configuration: &str) {
        std::fs::write(self.0.engine.configuration_path(), configuration).unwrap();
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.0.engine.configuration_path()).unwrap()
    }

    async fn search(&self, found: &[FoundReceiver]) -> Vec<FoundDevice> {
        self.0.engine.related_to_saved(found.to_vec()).await
    }

    async fn add(&self, found: &FoundDevice) -> Result<Device, DeviceError> {
        let addresses = self.0.engine.saved_addresses().await;
        self.0.engine.add(found.clone(), &addresses)
    }

    /// Each with its address.
    fn saved(&self) -> Vec<(String, String)> {
        let devices = self.0.engine.configuration().unwrap().devices;
        let pair = |device: DeviceConfiguration| (device.name, device.host);
        devices.into_iter().map(pair).collect()
    }
}

fn saved_as(name: &str, host: &str) -> (String, String) {
    (name.to_owned(), host.to_owned())
}

#[tokio::test(start_paused = true)]
async fn what_the_search_shows_as_new_is_added_beside_the_saved_one() {
    let two_strangers = [receiver("Kitchen", 50), receiver("Attic", 51)];
    let old_one_answers = [receiver("Living room", 10), receiver("Kitchen", 50)];
    for found in [two_strangers, old_one_answers] {
        let files = Files::with(OLD_ENTRY).await;
        let shown = files.search(&found).await;
        let is_new = |found: &&FoundDevice| found.status == FoundStatus::New;
        let kitchen = shown.iter().find(is_new).unwrap();
        let added = files.add(kitchen).await.unwrap();
        assert_eq!(
            (added.name.as_str(), &added.host),
            ("Kitchen", &kitchen.host)
        );
        let old = saved_as(MODEL, OLD_HOST);
        assert_eq!(files.saved(), [old, saved_as("Kitchen", "192.0.2.50")]);
        assert_eq!(files.add(kitchen).await.unwrap(), added, "not saved twice");
        assert_eq!(files.saved().len(), 2);
    }
}

#[tokio::test(start_paused = true)]
async fn two_new_ones_of_the_same_name_are_both_added() {
    let files = Files::with(OLD_ENTRY).await;
    for found in files
        .search(&[receiver(MODEL, 50), receiver(MODEL, 51)])
        .await
    {
        files.add(&found).await.unwrap();
    }
    let hosts: Vec<String> = files.saved().into_iter().map(|(_, host)| host).collect();
    assert_eq!(hosts, [OLD_HOST, "192.0.2.50", "192.0.2.51"]);
}

#[tokio::test(start_paused = true)]
async fn what_the_search_shows_as_moved_changes_that_entry_only() {
    let bedroom = "[[devices]]\nname = \"Bedroom\"\nhost = \"192.0.2.11\"\n";
    let files = Files::with(&format!("{OLD_ENTRY}{bedroom}")).await;
    let moved = files.search(&[receiver("Kitchen", 50)]).await.remove(0);
    let corrected = files.add(&moved).await.unwrap();
    assert_eq!(
        (corrected.name.as_str(), corrected.host.as_str()),
        (MODEL, "192.0.2.50")
    );
    let expected = [
        saved_as(MODEL, "192.0.2.50"),
        saved_as("Bedroom", "192.0.2.11"),
    ];
    assert_eq!(files.saved(), expected);
    assert_eq!(files.add(&moved).await.unwrap(), corrected, "tapped twice");
}

#[tokio::test(start_paused = true)]
async fn nothing_is_changed_when_the_list_is_another_by_now() {
    let entry = |name: &str, host: &str, mac: &str| {
        format!("[[devices]]\nname = \"{name}\"\nhost = \"{host}\"\nmac = \"{mac}\"\n")
    };
    let kitchen_mac = &mac_ending_in(50);
    let other_mac = &mac_ending_in(77);
    let files = Files::with(OLD_ENTRY).await;
    let moved = files.search(&[receiver("Kitchen", 50)]).await.remove(0);
    assert!(matches!(moved.status, FoundStatus::Moved { .. }));
    let new = FoundDevice {
        status: FoundStatus::New,
        ..moved.clone()
    };
    let saved = FoundDevice {
        status: FoundStatus::Saved,
        ..moved.clone()
    };
    let cases = [
        ("renamed", &moved, entry("Cellar", OLD_HOST, kitchen_mac)),
        ("elsewhere", &moved, entry(MODEL, "192.0.2.12", kitchen_mac)),
        ("another one", &moved, entry(MODEL, OLD_HOST, other_mac)),
        (
            "address taken",
            &moved,
            entry("Cellar", "192.0.2.50", kitchen_mac),
        ),
        (
            "known elsewhere",
            &new,
            entry("Cellar", "192.0.2.12", kitchen_mac),
        ),
        ("removed", &saved, entry("Cellar", "192.0.2.12", other_mac)),
    ];
    for (case, found, now) in cases {
        files.write(&now);
        assert_eq!(
            files.add(found).await,
            Err(DeviceError::ListChanged),
            "{case}"
        );
        assert_eq!(files.text(), now, "{case}");
    }
}
