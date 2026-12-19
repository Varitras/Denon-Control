//! Text for the values of the receiver's setup menu, shared by `read snapshot` and `watch`.

use denon_core::{SetupValue, SetupValueKind, setup_volume};

/// Switches as `on`/`off` and volumes as plain numbers; every other token as the receiver sent
/// it, because not every meaning is known. A list reads `FRO PRE, CEN S+P`.
pub fn setup_value_text(kind: SetupValueKind, value: &SetupValue) -> String {
    match value {
        SetupValue::Single(token) => token_text(kind, token),
        SetupValue::List(entries) => {
            let listed: Vec<String> = entries
                .iter()
                .map(|entry| format!("{} {}", entry.name, token_text(kind, &entry.value)))
                .collect();
            listed.join(", ")
        }
    }
}

fn token_text(kind: SetupValueKind, token: &str) -> String {
    let is_volume = matches!(
        kind,
        SetupValueKind::Zone2VolumeLevel
            | SetupValueKind::Zone2VolumeLimit
            | SetupValueKind::Zone2PowerOnVolume
            | SetupValueKind::VolumeLimit
            | SetupValueKind::PowerOnVolume
    );
    if is_volume && let Some(volume) = setup_volume(token) {
        return volume.to_string();
    }
    match token {
        "ON" => "on".to_owned(),
        "OFF" => "off".to_owned(),
        _ => token.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use denon_core::SetupEntry;

    use super::*;

    #[test]
    fn single_values_read_as_switch_number_or_token() {
        for (kind, token, expected) in [
            (SetupValueKind::HdmiArc, "ON", "on"),
            (SetupValueKind::VolumeLimit, "OFF", "off"),
            (SetupValueKind::VolumeLimit, "070", "70"),
            (SetupValueKind::PowerOnVolume, "47", "47"),
            (SetupValueKind::PowerOnVolume, "LAS", "LAS"),
            (SetupValueKind::MuteLevel, "040", "040"),
            (SetupValueKind::LfeLowPass, "080", "080"),
        ] {
            let value = SetupValue::Single(token.to_owned());
            assert_eq!(setup_value_text(kind, &value), expected, "{kind:?} {token}");
        }
    }

    #[test]
    fn a_list_names_every_entry() {
        let entries = [("ZMA", "ON"), ("MO1", "OFF")].map(|(name, value)| SetupEntry {
            name: name.to_owned(),
            value: value.to_owned(),
        });
        let text = setup_value_text(
            SetupValueKind::TriggerAssignments,
            &SetupValue::List(entries.to_vec()),
        );
        assert_eq!(text, "ZMA on, MO1 off");
    }
}
