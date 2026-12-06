//! AirPlay, Spotify Connect and the setup and menu locks: the vendor app reads them over
//! AppCommand0300 only, and the protocol sheet has no Telnet query for them.

use crate::appcommand::app_command_0300_commands_request;
use crate::xml_tree::XmlElement;

const COMMAND_ELEMENT: &str = "cmd";
const NAME_ELEMENT: &str = "name";
const LIST_ELEMENT: &str = "list";
const PARAMETER_NAME: &str = "name";
const AIRPLAY: (&str, &str) = ("GetAirPlay", "airplay");
const SPOTIFY: (&str, &str) = ("GetSpotify", "spotify");
const SETUP_LOCK: (&str, &str) = ("GetSetupLock", "lock");
const MENU_LOCK: (&str, &str) = ("GetMenuLock", "lock");
/// AirPlay and Spotify read `0` while both were switched off (measured 2026-10-24).
const OFF: &str = "0";
const ON: &str = "1";

/// `None` while unknown: not read yet, a failed read, or a value other than 0 or 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DeviceServices {
    pub airplay: Option<bool>,
    pub spotify: Option<bool>,
    pub setup_lock: Option<bool>,
    pub menu_lock: Option<bool>,
}

/// One body with the four commands, within the receiver's five-command limit.
pub fn device_services_request() -> String {
    let commands: Vec<(&str, &[&str])> = [AIRPLAY, SPOTIFY, SETUP_LOCK, MENU_LOCK]
        .iter()
        .map(|(command, parameter)| (*command, std::slice::from_ref(parameter)))
        .collect();
    app_command_0300_commands_request(&commands)
}

/// The children of `<rx>` (see `parse_app_command_response`).
pub fn parse_device_services(commands: &[XmlElement]) -> DeviceServices {
    let value = |(command, parameter): (&str, &str)| -> Option<bool> {
        let list = commands
            .iter()
            .filter(|element| element.name == COMMAND_ELEMENT)
            .find(|element| element.child_text(NAME_ELEMENT).map(str::trim) == Some(command))?
            .child(LIST_ELEMENT)?;
        let text = list
            .children
            .iter()
            .find(|element| {
                element.attributes.get(PARAMETER_NAME).map(String::as_str) == Some(parameter)
            })?
            .text
            .as_deref()?;
        match text.trim() {
            OFF => Some(false),
            ON => Some(true),
            _ => None,
        }
    };
    DeviceServices {
        airplay: value(AIRPLAY),
        spotify: value(SPOTIFY),
        setup_lock: value(SETUP_LOCK),
        menu_lock: value(MENU_LOCK),
    }
}
