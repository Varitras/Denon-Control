//! Selecting one entry of the receiver's sound mode menu. Only the basic modes marked `direct`
//! in `MENU_NAMES` take a direct `MS` set. Web Control sets every entry directly (probe
//! 2026-10-27), so it is tried first; the fallback is stepping (`MSRIGHT`/`MSLEFT`), and the
//! steps follow the receiver's own cycle across categories (probe 2026-10-24). So each decision
//! is made again from the fresh menu after the previous command was confirmed, steps go forward
//! from a direct entry inside the category, and a state seen before ends the selection: a step
//! back can leave the category, and its selector then lands on the category's default again.

use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

use denon_protocol::{
    Changed, Command, KnownSoundMode, KnownSoundModeCategory, SoundMode, SoundModeCategory,
    SoundModeMenu, SoundModeMenuEntry, menu_sound_mode,
};

use tokio::sync::broadcast;

use super::Event;
use super::pending::SOUND_MODE_CONFIRM_DEADLINE;

/// Room above one step per distinct name: a category selector and one wandering step.
const STEP_MARGIN: usize = 2;
/// Each command is confirmed, then the list the receiver re-sends is awaited, and asked for once
/// if it does not come.
const WAITS_PER_COMMAND: u32 = 3;
/// The re-sent list ended up to ~1.4 s after the confirming echo (probes 2026-10-23/24).
const MENU_AFTER_CHANGE_DEADLINE: Duration = SOUND_MODE_CONFIRM_DEADLINE;
/// A Web Control selection changes the mode at most twice (the category's default, then the
/// entry), each followed by its list.
const WEB_SELECTION_CHANGES: u32 = 2;
pub(super) const WEB_SELECTION_DEADLINE: Duration =
    MENU_AFTER_CHANGE_DEADLINE.saturating_mul(WEB_SELECTION_CHANGES);

/// Category and name of a menu entry, the state a selection passes through.
pub(super) type EntryKey = (SoundModeCategory, String);

pub(super) fn active_entry(menu: &SoundModeMenu) -> Option<EntryKey> {
    let active = menu.entries.iter().find(|entry| entry.active)?;
    Some((active.category.clone(), active.name.clone()))
}

/// The entry to make active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Target {
    pub category: KnownSoundModeCategory,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Next {
    Done,
    Send(Command),
    Fail(SelectionFailure),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SelectionFailure {
    NotInList,
    NoActiveEntry,
    TooManySteps,
    NoProgress,
}

impl fmt::Display for SelectionFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NotInList => "the entry is not in the receiver's sound mode menu",
            Self::NoActiveEntry => "the sound mode menu names no active entry",
            Self::TooManySteps => "the entry was not reached within the step limit",
            Self::NoProgress => "the receiver came back to a sound mode it had before",
        })
    }
}

/// Waits for the menu the receiver re-sends after a change; false when none came in time or
/// events were lost, so the caller asks for it once. A menu whose active entry is still the one
/// from before the command belongs to another change (source switch, remote) and is skipped.
pub(super) async fn wait_for_menu(
    events: &mut broadcast::Receiver<Event>,
    before: Option<&EntryKey>,
) -> bool {
    let is_answer = |menu: &SoundModeMenu| active_entry(menu).as_ref() != before;
    let next_menu = async {
        loop {
            match events.recv().await {
                Ok(Event::Changed(Changed::SoundModeMenu(menu))) if is_answer(&menu) => {
                    return true;
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    };
    tokio::time::timeout(MENU_AFTER_CHANGE_DEADLINE, next_menu)
        .await
        .unwrap_or(false)
}

/// The most commands one selection may send, fixed from the menu at its start.
pub(super) fn step_limit(menu: &SoundModeMenu) -> usize {
    let names: BTreeSet<&str> = menu
        .entries
        .iter()
        .map(|entry| entry.name.as_str())
        .collect();
    names.len() + STEP_MARGIN
}

/// How long a selection from `menu` may take at most: the wait for a menu that is not older than
/// the sound mode, or one query for it, then every allowed command, the wait for the
/// re-sent list and the one query, each at its full deadline. Front ends keep a selection
/// pending that long.
pub fn selection_deadline(menu: &SoundModeMenu) -> Duration {
    let commands = u32::try_from(step_limit(menu)).unwrap_or(u32::MAX);
    MENU_AFTER_CHANGE_DEADLINE
        + SOUND_MODE_CONFIRM_DEADLINE
        + WEB_SELECTION_DEADLINE
        + SOUND_MODE_CONFIRM_DEADLINE * commands.saturating_mul(WAITS_PER_COMMAND)
}

/// Whether the entry needs more than a direct `MS` set: those go over Web Control first.
pub(super) fn needs_web_or_steps(menu: &SoundModeMenu, target: &Target) -> bool {
    let direct_target = menu_sound_mode(&target.name)
        .filter(|mode| mode.direct)
        .map(|mode| SoundMode::Known(mode.mode));
    match next_command(menu, target, &[], step_limit(menu)) {
        Next::Send(Command::SelectSoundMode(mode)) => Some(mode) != direct_target,
        Next::Send(_) => true,
        Next::Done | Next::Fail(_) => false,
    }
}

/// True once a re-sent menu names the target as active, within `WEB_SELECTION_DEADLINE`; menus
/// in between (the category's default after a category set) are passed over.
pub(super) async fn wait_for_active(
    events: &mut broadcast::Receiver<Event>,
    target: &Target,
) -> bool {
    let wanted_category = SoundModeCategory::Known(target.category);
    let names_target = |menu: &SoundModeMenu| {
        menu.entries.iter().any(|entry| {
            entry.active && entry.category == wanted_category && entry.name == target.name
        })
    };
    let target_active = async {
        loop {
            match events.recv().await {
                Ok(Event::Changed(Changed::SoundModeMenu(menu))) if names_target(&menu) => {
                    return true;
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    };
    tokio::time::timeout(WEB_SELECTION_DEADLINE, target_active)
        .await
        .unwrap_or(false)
}

/// `visited`: the active entry before each command sent so far.
pub(super) fn next_command(
    menu: &SoundModeMenu,
    target: &Target,
    visited: &[EntryKey],
    limit: usize,
) -> Next {
    let wanted_category = SoundModeCategory::Known(target.category);
    let in_category = |entry: &&SoundModeMenuEntry| entry.category == wanted_category;
    let category_entries: Vec<&SoundModeMenuEntry> =
        menu.entries.iter().filter(in_category).collect();
    let Some(wanted) = category_entries
        .iter()
        .find(|entry| entry.name == target.name)
    else {
        return Next::Fail(SelectionFailure::NotInList);
    };
    let Some(active) = menu.entries.iter().find(|entry| entry.active) else {
        return Next::Fail(SelectionFailure::NoActiveEntry);
    };
    if active.category == wanted_category && active.name == target.name {
        return Next::Done;
    }
    let active_key = (active.category.clone(), active.name.clone());
    if visited.contains(&active_key) {
        return Next::Fail(SelectionFailure::NoProgress);
    }
    if visited.len() >= limit {
        return Next::Fail(SelectionFailure::TooManySteps);
    }
    let is_in_active_category = active.category == wanted_category;
    let direct_mode = menu_sound_mode(&target.name).filter(|mode| mode.direct);
    let categories_with_name = menu
        .entries
        .iter()
        .filter(|entry| entry.name == target.name)
        .count();
    let needs_category_first =
        !is_in_active_category && (direct_mode.is_none() || categories_with_name > 1);
    if needs_category_first {
        return Next::Send(Command::SelectSoundModeCategory(target.category));
    }
    if let Some(mode) = direct_mode {
        return Next::Send(Command::SelectSoundMode(SoundMode::Known(mode.mode)));
    }
    if active.number < wanted.number {
        return Next::Send(Command::StepSoundMode { forward: true });
    }
    match nearest_direct_before(&category_entries, wanted.number) {
        Some(anchor) => Next::Send(Command::SelectSoundMode(SoundMode::Known(anchor))),
        None => Next::Send(Command::StepSoundMode { forward: false }),
    }
}

/// The direct mode closest before `number` in the category: from there forward steps stay in it.
fn nearest_direct_before(
    category_entries: &[&SoundModeMenuEntry],
    number: u8,
) -> Option<KnownSoundMode> {
    category_entries
        .iter()
        .rev()
        .filter(|entry| entry.number < number)
        .find_map(|entry| menu_sound_mode(&entry.name).filter(|mode| mode.direct))
        .map(|mode| mode.mode)
}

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
        next_command(menu, target, &[], step_limit(menu))
    }

    fn key(category: &str, name: &str) -> EntryKey {
        (SoundModeCategory::from_token(category), name.to_owned())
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
    fn stepped_target_before_the_active_entry_sets_the_nearest_direct_entry_first() {
        let menu = menu_with_active("GAM", "Video Game");
        let wanted = target(KnownSoundModeCategory::Game, "Multi In + Neural:X");
        let anchor = SoundMode::Known(KnownSoundMode::Stereo);
        assert_eq!(
            next(&menu, &wanted),
            sends(Command::SelectSoundMode(anchor))
        );
    }

    #[test]
    fn stepped_target_without_a_direct_entry_before_it_steps_back() {
        let mut menu = menu_with_active("MOV", "Auro-2D Surround");
        menu.entries.retain(|entry| entry.name != "Stereo");
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + DSurr");
        assert_eq!(
            next(&menu, &wanted),
            sends(Command::StepSoundMode { forward: false })
        );
    }

    async fn wait_after(menus: Vec<SoundModeMenu>, before: &EntryKey) -> bool {
        let (sender, mut events) = tokio::sync::broadcast::channel(8);
        for menu in menus {
            sender
                .send(crate::Event::Changed(
                    denon_protocol::Changed::SoundModeMenu(menu),
                ))
                .unwrap();
        }
        wait_for_menu(&mut events, Some(before)).await
    }

    /// A list from another change (source switch, remote) that still shows the entry from before
    /// the command is not the command's answer.
    #[tokio::test(start_paused = true)]
    async fn a_menu_with_the_old_active_entry_is_not_taken_as_the_answer() {
        let before = key("MOV", "Multi Ch In");
        let stale = menu_with_active("MOV", "Multi Ch In");
        assert!(!wait_after(vec![stale.clone()], &before).await);
        let fresh = menu_with_active("MOV", "Multi In + DSurr");
        assert!(wait_after(vec![stale, fresh], &before).await);
    }

    #[test]
    fn the_same_name_seen_in_another_category_does_not_end_the_selection() {
        let menu = menu_with_active("MOV", "Stereo");
        let wanted = target(KnownSoundModeCategory::Music, "Stereo");
        let visited = [key("MUS", "Rock Arena"), key("GAM", "Stereo")];
        let selector = Command::SelectSoundModeCategory(KnownSoundModeCategory::Music);
        assert_eq!(
            next_command(&menu, &wanted, &visited, step_limit(&menu)),
            sends(selector)
        );
    }

    #[test]
    fn a_state_seen_before_ends_the_selection() {
        let menu = menu_with_active("GAM", "Video Game");
        let wanted = target(KnownSoundModeCategory::Game, "Multi In + Neural:X");
        let visited = [key("GAM", "Video Game"), key("MUS", "Matrix")];
        assert_eq!(
            next_command(&menu, &wanted, &visited, step_limit(&menu)),
            Next::Fail(SelectionFailure::NoProgress)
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
    fn selection_deadline_covers_every_command_and_its_list() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        // The menu that is still to come and one query for it, the Web Control attempt (two
        // changes), then 16 commands, each with its confirmation, the re-sent list and one
        // query, 3 s apiece.
        assert_eq!(
            selection_deadline(&menu),
            std::time::Duration::from_secs((2 + 2 + 16 * 3) * 3)
        );
    }

    #[test]
    fn selection_never_exceeds_distinct_names() {
        let menu = menu_with_active("MOV", "Multi Ch In");
        // 14 distinct names in the PCM 5.1 menu, plus the margin of two.
        assert_eq!(step_limit(&menu), 16);
        let wanted = target(KnownSoundModeCategory::Movie, "Multi In + DSurr");
        let visited: Vec<EntryKey> = (0..16)
            .map(|index| key("MUS", &index.to_string()))
            .collect();
        assert_eq!(
            next_command(&menu, &wanted, &visited, step_limit(&menu)),
            Next::Fail(SelectionFailure::TooManySteps)
        );
    }
}
