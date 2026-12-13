//! The on-screen menu remote: which action each of its keys asks for, and whether its keys may
//! send anything to the receiver right now.

#[cfg(test)]
mod tests {
    use denon_core::{ConnectionState, MenuKey, ReceiverState, Snapshot, Zone};
    use tokio::time::Instant;

    use super::*;
    use crate::model::action::Action;
    use crate::model::device::DeviceModel;

    fn model(connection: ConnectionState, main_power: Option<bool>) -> DeviceModel {
        let mut state = ReceiverState::default();
        state.main.power = main_power;
        DeviceModel::from_snapshot(
            "Living room",
            Snapshot {
                connection,
                state,
                capabilities: None,
                speaker_map_expected: false,
                hdmi_read: Default::default(),
            },
        )
    }

    fn available_model() -> DeviceModel {
        model(ConnectionState::Online, Some(true))
    }

    #[test]
    fn setup_opens_a_closed_or_unknown_menu_and_closes_an_open_one() {
        for (shown, open) in [(None, true), (Some(false), true), (Some(true), false)] {
            let mut model = available_model();
            model.state.on_screen_menu = shown;
            assert_eq!(
                action(RemoteKey::Setup, &model),
                Action::OnScreenMenu { open },
                "{shown:?}"
            );
        }
    }

    #[test]
    fn menu_keys_map_to_their_menu_commands() {
        let cases = [
            (RemoteKey::ChannelLevel, MenuKey::ChannelLevel),
            (RemoteKey::Info, MenuKey::Info),
            (RemoteKey::Up, MenuKey::CursorUp),
            (RemoteKey::Down, MenuKey::CursorDown),
            (RemoteKey::Left, MenuKey::CursorLeft),
            (RemoteKey::Right, MenuKey::CursorRight),
            (RemoteKey::Enter, MenuKey::Enter),
            (RemoteKey::Back, MenuKey::Back),
            (RemoteKey::Options, MenuKey::Options),
        ];
        let model = available_model();
        for (key, menu_key) in cases {
            let action = action(key, &model);
            assert_eq!(action, Action::MenuKey(menu_key), "{key:?}");
            assert!(sends_to_the_menu(&action), "{key:?}");
        }
        let mut covered: Vec<MenuKey> = cases.iter().map(|(_, menu_key)| *menu_key).collect();
        covered.sort();
        let mut all = MenuKey::ALL.to_vec();
        all.sort();
        assert_eq!(covered, all);
        assert!(sends_to_the_menu(&Action::OnScreenMenu { open: true }));
    }

    #[test]
    fn volume_and_mute_keys_reuse_the_main_zone_actions() {
        let mut model = available_model();
        assert_eq!(
            action(RemoteKey::VolumeDown, &model),
            Action::StepVolume {
                zone: Zone::Main,
                up: false
            }
        );
        assert_eq!(
            action(RemoteKey::VolumeUp, &model),
            Action::StepVolume {
                zone: Zone::Main,
                up: true
            }
        );
        assert_eq!(
            action(RemoteKey::Mute, &model),
            Action::Mute {
                zone: Zone::Main,
                muted: true
            }
        );
        model.state.main.muted = Some(true);
        let unmute = action(RemoteKey::Mute, &model);
        assert_eq!(
            unmute,
            Action::Mute {
                zone: Zone::Main,
                muted: false
            }
        );
        assert!(!sends_to_the_menu(&unmute));
    }

    #[test]
    fn the_remote_is_available_only_online_with_the_main_zone_on() {
        let retry_at = Instant::now();
        let cases = [
            (
                ConnectionState::Waiting { retry_at },
                Some(true),
                RemoteAvailability::NotConnected,
            ),
            (
                ConnectionState::Synchronising,
                Some(true),
                RemoteAvailability::NotConnected,
            ),
            (
                ConnectionState::Online,
                Some(false),
                RemoteAvailability::ReceiverOff,
            ),
            (
                ConnectionState::Online,
                None,
                RemoteAvailability::ReceiverOff,
            ),
            (
                ConnectionState::Online,
                Some(true),
                RemoteAvailability::Available,
            ),
        ];
        for (connection, main_power, expected) in cases {
            let model = model(connection, main_power);
            assert_eq!(
                availability(&model),
                expected,
                "{connection:?} {main_power:?}"
            );
        }
    }

    #[test]
    fn the_menu_is_not_shown_open_while_offline() {
        let retry_at = Instant::now();
        let mut offline = model(ConnectionState::Waiting { retry_at }, Some(true));
        offline.state.on_screen_menu = Some(true);
        assert!(!menu_shown_open(&offline));
        let mut off = model(ConnectionState::Online, Some(false));
        off.state.on_screen_menu = Some(true);
        assert!(!menu_shown_open(&off));
        let mut online = available_model();
        online.state.on_screen_menu = Some(true);
        assert!(menu_shown_open(&online));
    }
}
