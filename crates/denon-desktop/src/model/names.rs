//! Which receiver names the dashboard shows: the user's own ones, while the setting is on.
//! Factory names give way to the app's labels, which exist in both languages.

use denon_core::Zone;

use super::device::DeviceModel;

/// What a quick select button shows besides its number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickSelectLabel<'a> {
    /// Replaces the number on the button.
    pub custom_name: Option<&'a str>,
    /// Shown on hover: the user's name and the source, or the source alone.
    pub details: Option<String>,
}

pub fn custom_zone_name(model: &DeviceModel, zone: Zone, enabled: bool) -> Option<&str> {
    if !enabled {
        return None;
    }
    model.state.device.names.custom_zone(zone)
}

/// AppCommand names the main zone's slots only; zone 2's keep their numbers.
pub fn quick_select_label(
    model: &DeviceModel,
    zone: Zone,
    slot: u8,
    enabled: bool,
) -> QuickSelectLabel<'_> {
    let names = &model.state.device.names;
    let applies = enabled && zone == Zone::Main;
    let known = names.quick_selects.get(&slot).filter(|_| applies);
    let custom_name = known.and_then(|_| names.custom_quick_select(slot));
    let source = known.and_then(|quick_select| quick_select.source.as_deref());
    let details = match (custom_name, source) {
        (Some(name), Some(source)) => Some(format!("{name} – {source}")),
        (Some(name), None) => Some(name.to_owned()),
        (None, source) => source.map(str::to_owned),
    };
    QuickSelectLabel {
        custom_name,
        details,
    }
}
