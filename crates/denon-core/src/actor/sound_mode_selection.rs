#[cfg(test)]
mod tests {
    use denon_protocol::{
        Command, KnownSoundMode, KnownSoundModeCategory, SoundMode, SoundModeCategory,
        SoundModeMenu, SoundModeMenuEntry,
    };

    use super::*;

    /// The menu of a PCM 5.1 signal (measured 2026-10-23), Multi Ch In active in Movie.
    const PCM_MENU: &str =
        include_str!("../../../denon-protocol/tests/fixtures/telnet/x3800h_sound_mode_menu.txt");
    const MENU_PREFIX: &str = "OPSMLALL ";

    fn menu_with_active(active_category: &str, active_name: &str) -> SoundModeMenu {
        let entries = PCM_MENU
            .lines()
            .filter_map(|line| line.strip_prefix(MENU_PREFIX))
            .filter(|entry| *entry != "END")
            .map(|entry| SoundModeMenuEntry {
                category: SoundModeCategory::from_token(&entry[..3]),
                number: entry[3..5].parse().unwrap(),
                active: &entry[..3] == active_category && &entry[6..] == active_name,
                name: entry[6..].to_owned(),
            })
            .collect();
        SoundModeMenu {
            entries,
            category: Some(SoundModeCategory::from_token(active_category)),
        }
    }

    fn target(category: KnownSoundModeCategory, name: &str) -> Target {
        Target {
            category,
            name: name.to_owned(),
        }
    }

    fn next(menu: &SoundModeMenu, target: &Target) -> Next {
        next_command(menu, target, 0, step_limit(menu))
    }

    fn sends(command: Command) -> Next {
        Next::Send(command)
    }

    #[test]
    fn active_target_sends_nothing() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Movie, "Multi Ch In");
        assert_eq!(next(&menu, &wanted), Next::Done);
    }

    #[test]
    fn direct_mode_in_current_category_sets_it() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Movie, "Mono Movie");
        let mode = SoundMode::Known(KnownSoundMode::MonoMovie);
        assert_eq!(next(&menu, &wanted), sends(Command::SelectSoundMode(mode)));
    }

    #[test]
    fn direct_mode_of_one_category_is_set_directly() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Music, "Rock Arena");
        let mode = SoundMode::Known(KnownSoundMode::RockArena);
        assert_eq!(next(&menu, &wanted), sends(Command::SelectSoundMode(mode)));
    }

    #[test]
    fn same_name_other_category_uses_selector_first() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Music, "Stereo");
        let selector = Command::SelectSoundModeCategory(KnownSoundModeCategory::Music);
        assert_eq!(next(&menu, &wanted), sends(selector));
    }

    #[test]
    fn stepped_target_forward() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + DSurr");
        assert_eq!(
            next(&menu, &wanted),
            sends(Command::StepSoundMode { forward: true })
        );
    }

    #[test]
    fn stepped_target_backward() {
        let menu = menu_with_active("MOV", "Auro-2D Surround");
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + DSurr");
        assert_eq!(
            next(&menu, &wanted),
            sends(Command::StepSoundMode { forward: false })
        );
    }

    #[test]
    fn unmapped_name_is_stepped() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + Neural:X");
        assert_eq!(
            next(&menu, &wanted),
            sends(Command::StepSoundMode { forward: true })
        );
    }

    #[test]
    fn stepped_target_in_other_category_selects_it_first() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Game, "Multi In + DSurr");
        let selector = Command::SelectSoundModeCategory(KnownSoundModeCategory::Game);
        assert_eq!(next(&menu, &wanted), sends(selector));
    }

    #[test]
    fn selection_stops_when_target_leaves_list() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        let wanted = target(KnownSoundModeCategory::Movie, "Dolby Surround");
        assert_eq!(
            next(&menu, &wanted),
            Next::Fail(SelectionFailure::NotInList)
        );
    }

    #[test]
    fn selection_fails_without_an_active_entry() {
        let mut menu = menu_with_active("MOV", "Multi Ch In");
        menu.entries
            .iter_mut()
            .for_each(|entry| entry.active = false);
        let wanted = target(KnownSoundModeCategory::Movie, "Stereo");
        assert_eq!(
            next(&menu, &wanted),
            Next::Fail(SelectionFailure::NoActiveEntry)
        );
    }

    #[test]
    fn selection_never_exceeds_distinct_names() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        // 14 distinct names in the PCM 5.1 menu, plus the margin of two.
        assert_eq!(step_limit(&menu), 16);
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + DSurr");
        assert_eq!(
            next_command(&menu, &wanted, 16, step_limit(&menu)),
            Next::Fail(SelectionFailure::TooManySteps)
        );
    }
}
