//! The sound mode menu as the X3800H handled it (measured 2026-10-23/24): `OPSMLALL ?` and
//! `SSSMG ?` answers, direct sets only for the basic modes, upmixer tokens ignored, `MSRIGHT` /
//! `MSLEFT` through a cycle across categories, category selectors landing on a fixed default of
//! the category, and no answer at all when nothing changes. `MSMULTI CH IN` recalls the
//! multi-channel input variant used last (Multi Ch In or Multi In + …; app check 2026-10-24).
//! Every change re-sends the whole list, `SYSMI` and, when the category changed, `SSSMG`; a
//! change that keeps the `MS` token sends no `MS` line. The cycle is modelled as the distinct
//! names in menu order; the device once skipped Mono Movie, which this model does not reproduce.

use denon_protocol::{KnownSoundModeCategory, MENU_NAMES, menu_sound_mode, web_category_number};

const MENU_PREFIX: &str = "OPSMLALL ";
const MENU_END: &str = "OPSMLALL END";
const MENU_QUERY_STEM: &str = "OPSMLALL";
const CATEGORY_PREFIX: &str = "SSSMG ";
const CATEGORY_QUERY_STEM: &str = "SSSMG";
const DISPLAY_NAME_PREFIX: &str = "SYSMI ";
const SOUND_MODE_PREFIX: &str = "MS";
const QUICK_SELECT_PREFIX: &str = "MSQUICK";
const STEP_FORWARD: &str = "RIGHT";
const STEP_BACK: &str = "LEFT";
const MULTI_CHANNEL_INPUT_TOKEN: &str = "MULTI CH IN";
const MULTI_CHANNEL_INPUT: &str = "Multi Ch In";
const MULTI_INPUT_VARIANT_PREFIX: &str = "Multi In + ";
/// `OPSMLALL MUS091Stereo`: category, two-digit number, active flag, display name.
const CATEGORY_LENGTH: usize = 3;
const NUMBER_END: usize = 5;
const ACTIVE_END: usize = 6;
const ACTIVE_FLAG: &str = "1";
/// Where each selector landed with the fixture's multi-channel PCM signal (measured 2026-10-23):
/// the default depends on the category and the input signal, never on the modes used before
/// (selectors measured 2026-10-24, DD+). A category missing here lands on its first entry.
const SELECTOR_DEFAULTS: &[(&str, &str)] = &[
    ("MOV", "Multi Ch In"),
    ("MUS", "Stereo"),
    ("GAM", "Multi In + DSurr"),
];

#[derive(Debug, Clone)]
struct Entry {
    category: String,
    name: String,
}

/// A Web Control `set_config` type 4 request (the receiver's Web Control script).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WebSoundModeSet {
    /// The 1-based position in the active category's list.
    Entry(u16),
    Category(KnownSoundModeCategory),
}

#[derive(Debug, Clone)]
pub(super) struct MenuModel {
    entries: Vec<Entry>,
    active: usize,
    multi_input_variant: String,
}

impl MenuModel {
    /// `None` when the fixture holds no list with an active entry.
    pub(super) fn from_fixture(fixture: &str) -> Option<Self> {
        let mut entries = Vec::new();
        let mut active = None;
        for value in fixture
            .lines()
            .filter_map(|line| line.strip_prefix(MENU_PREFIX))
        {
            let (Some(category), Some(flag), Some(name)) = (
                value.get(..CATEGORY_LENGTH),
                value.get(NUMBER_END..ACTIVE_END),
                value.get(ACTIVE_END..),
            ) else {
                continue;
            };
            if flag == ACTIVE_FLAG {
                active = Some(entries.len());
            }
            entries.push(Entry {
                category: category.to_owned(),
                name: name.to_owned(),
            });
        }
        let active = active?;
        Some(Self {
            entries,
            active,
            multi_input_variant: MULTI_CHANNEL_INPUT.to_owned(),
        })
    }

    /// The `MS` token of the active entry. The device reports a token for every mode; for a
    /// name the table does not know the model stands in with the upper-cased name.
    pub(super) fn active_token(&self) -> String {
        let name = &self.entries[self.active].name;
        menu_sound_mode(name)
            .map_or_else(|| name.to_uppercase(), |mode| mode.mode.token().to_owned())
    }

    pub(super) fn answer(&self, stem: &str) -> Option<Vec<String>> {
        match stem {
            MENU_QUERY_STEM => Some(self.list()),
            CATEGORY_QUERY_STEM => Some(vec![self.category_line()]),
            _ => None,
        }
    }

    /// `Some` for every `MS` line the menu decides (an empty answer included); `None` leaves
    /// the line to the generic sound mode handling, for tokens the name table does not know.
    pub(super) fn apply(&mut self, line: &str) -> Option<Vec<String>> {
        if line.starts_with(QUICK_SELECT_PREFIX) {
            return None;
        }
        let value = line.strip_prefix(SOUND_MODE_PREFIX)?;
        let next = match value {
            STEP_FORWARD => Some(self.step(true)),
            STEP_BACK => Some(self.step(false)),
            _ => match selector_category(value) {
                Some(category) => self.recall(category),
                None => self.set_token(value)?,
            },
        };
        Some(next.map_or_else(Vec::new, |index| self.activate(index)))
    }

    /// The `control` type 9 page: the active entry's category, `selected="1"` on the active
    /// entry and `2` on the others, as the device sends it.
    pub(super) fn web_page(&self) -> String {
        let category = &self.entries[self.active].category;
        let number = KnownSoundModeCategory::ALL
            .iter()
            .find(|known| known.token() == category)
            .map_or(0, |known| web_category_number(*known));
        let items: String = self
            .category_positions(category)
            .into_iter()
            .enumerate()
            .map(|(position, index)| {
                let selected = if index == self.active { 1 } else { 2 };
                format!(
                    r#"<Item index="{}" selected="{selected}">{}</Item>"#,
                    position + 1,
                    self.entries[index].name
                )
            })
            .collect();
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<SoundModeSettings><Genre>{number}</Genre><SoundMode><List>{items}</List></SoundMode></SoundModeSettings>"#
        )
    }

    /// The lines a Web Control set sends; `None` for a position the list does not have.
    pub(super) fn apply_web(&mut self, set: WebSoundModeSet) -> Option<Vec<String>> {
        match set {
            WebSoundModeSet::Entry(position) => self.select_web_entry(position),
            WebSoundModeSet::Category(category) => self.select_web_category(category),
        }
    }

    fn select_web_entry(&mut self, position: u16) -> Option<Vec<String>> {
        let category = self.entries[self.active].category.clone();
        let offset = usize::from(position.checked_sub(1)?);
        let index = *self.category_positions(&category).get(offset)?;
        if index == self.active {
            return Some(Vec::new());
        }
        Some(self.activate(index))
    }

    fn select_web_category(&mut self, category: KnownSoundModeCategory) -> Option<Vec<String>> {
        Some(
            self.recall(category)
                .map_or_else(Vec::new, |index| self.activate(index)),
        )
    }

    fn category_positions(&self, category: &str) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|index| self.entries[*index].category == category)
            .collect()
    }

    fn step(&self, forward: bool) -> usize {
        let mut cycle: Vec<&str> = Vec::new();
        for entry in &self.entries {
            if !cycle.contains(&entry.name.as_str()) {
                cycle.push(&entry.name);
            }
        }
        let active_name = self.entries[self.active].name.as_str();
        let position = cycle
            .iter()
            .position(|name| *name == active_name)
            .unwrap_or_default();
        let next = if forward {
            (position + 1) % cycle.len()
        } else {
            (position + cycle.len() - 1) % cycle.len()
        };
        self.entry_for(cycle[next])
    }

    /// `None` when the category's default is already active: the device answers nothing then.
    fn recall(&self, category: KnownSoundModeCategory) -> Option<usize> {
        let token = category.token();
        let default_name = SELECTOR_DEFAULTS
            .iter()
            .find(|(listed, _)| *listed == token)
            .map(|(_, name)| *name);
        let in_category = |entry: &Entry| entry.category == token;
        let default = self
            .entries
            .iter()
            .position(|entry| in_category(entry) && Some(entry.name.as_str()) == default_name)
            .or_else(|| self.entries.iter().position(in_category))?;
        (default != self.active).then_some(default)
    }

    /// `None`: a token the table does not know. `Some(None)`: ignored or already active.
    fn set_token(&self, token: &str) -> Option<Option<usize>> {
        if token == MULTI_CHANNEL_INPUT_TOKEN {
            let variant = self.entry_for(&self.multi_input_variant);
            return Some((variant != self.active).then_some(variant));
        }
        let (name, mode) = MENU_NAMES
            .iter()
            .find(|(_, mode)| mode.mode.token() == token)?;
        if !mode.direct || !self.entries.iter().any(|entry| entry.name == *name) {
            return Some(None);
        }
        let index = self.entry_for(name);
        Some((index != self.active).then_some(index))
    }

    /// The entry with `name` in the active category, else its first one.
    fn entry_for(&self, name: &str) -> usize {
        let category = &self.entries[self.active].category;
        let in_active_category = self
            .entries
            .iter()
            .position(|entry| entry.name == name && entry.category == *category);
        in_active_category
            .or_else(|| self.entries.iter().position(|entry| entry.name == name))
            .unwrap_or(self.active)
    }

    fn activate(&mut self, index: usize) -> Vec<String> {
        let category_changed = self.entries[index].category != self.entries[self.active].category;
        let previous_token = self.active_token();
        self.active = index;
        let name = &self.entries[index].name;
        if name == MULTI_CHANNEL_INPUT || name.starts_with(MULTI_INPUT_VARIANT_PREFIX) {
            self.multi_input_variant = name.clone();
        }
        let token = self.active_token();
        let mut lines = Vec::new();
        if token != previous_token {
            lines.push(format!("{SOUND_MODE_PREFIX}{token}"));
        }
        if category_changed {
            lines.push(self.category_line());
        }
        lines.extend(self.list());
        lines.push(format!("{DISPLAY_NAME_PREFIX}{}", self.entries[index].name));
        lines
    }

    /// What tells the clients of a list that came with another signal.
    pub(super) fn announcement(&self) -> Vec<String> {
        let mut lines = vec![
            format!("{SOUND_MODE_PREFIX}{}", self.active_token()),
            self.category_line(),
        ];
        lines.extend(self.list());
        lines.push(format!(
            "{DISPLAY_NAME_PREFIX}{}",
            self.entries[self.active].name
        ));
        lines
    }

    fn list(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .entries
            .iter()
            .enumerate()
            .map(|(index, entry)| {
                let flag = u8::from(index == self.active);
                format!(
                    "{MENU_PREFIX}{}{:02}{flag}{}",
                    entry.category,
                    index + 1,
                    entry.name
                )
            })
            .collect();
        lines.push(MENU_END.to_owned());
        lines
    }

    fn category_line(&self) -> String {
        format!("{CATEGORY_PREFIX}{}", self.entries[self.active].category)
    }
}

/// `DIRECT` is both the pure category's button and the Direct mode; the model treats it as the
/// mode, which is what the device echoed.
fn selector_category(value: &str) -> Option<KnownSoundModeCategory> {
    match value {
        "MOVIE" => Some(KnownSoundModeCategory::Movie),
        "MUSIC" => Some(KnownSoundModeCategory::Music),
        "GAME" => Some(KnownSoundModeCategory::Game),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::fixture;
    use super::*;

    fn model() -> MenuModel {
        MenuModel::from_fixture(fixture!("telnet/x3800h_sound_mode_menu.txt")).unwrap()
    }

    fn active(model: &MenuModel) -> (&str, &str) {
        let entry = &model.entries[model.active];
        (&entry.category, &entry.name)
    }

    /// Web Control `control` type 9 shows the active entry's category (measured 2026-10-27).
    #[test]
    fn web_page_lists_the_active_category() {
        let list = denon_protocol::parse_web_sound_mode_list(&model().web_page()).unwrap();
        assert_eq!(list.category, KnownSoundModeCategory::Movie);
        assert_eq!(list.entries.len(), 8);
        let active: Vec<&str> = list
            .entries
            .iter()
            .filter(|entry| entry.active)
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(active, ["Multi Ch In"]);
    }

    /// Probe 2026-10-27: an entry set reaches an upmixer at once, like the app's request.
    #[test]
    fn web_entry_set_activates_the_entry() {
        let mut model = model();
        let answer = model.select_web_entry(3).unwrap();
        assert_eq!(active(&model), ("MOV", "Multi In + DSurr"));
        assert_eq!(answer.first().map(String::as_str), Some("MSM CH IN+DSUR"));
    }

    /// Probe 2026-10-27: a category set selects that category's default, like `MSMUSIC`.
    #[test]
    fn web_category_set_recalls_the_default() {
        let mut model = model();
        model.select_web_category(KnownSoundModeCategory::Music);
        assert_eq!(active(&model), ("MUS", "Stereo"));
    }

    #[test]
    fn selector_lands_on_the_category_default_not_the_mode_used_last() {
        let mut model = model();
        model.apply("MSJAZZ CLUB");
        model.apply("MSMOVIE");
        model.apply("MSMUSIC");
        assert_eq!(active(&model), ("MUS", "Stereo"));
    }

    #[test]
    fn selector_for_the_active_category_switches_to_its_default() {
        let mut model = model();
        model.apply("MSMCH STEREO");
        let answer = model.apply("MSMOVIE").unwrap();
        assert_eq!(active(&model), ("MOV", "Multi Ch In"));
        assert!(answer.contains(&"MSMULTI CH IN".to_owned()), "{answer:?}");
    }

    #[test]
    fn selector_to_a_default_with_the_same_token_answers_without_a_mode_line() {
        let mut model = model();
        model.apply("MSSTEREO");
        let answer = model.apply("MSMUSIC").unwrap();
        assert_eq!(active(&model), ("MUS", "Stereo"));
        assert_eq!(answer.first().map(String::as_str), Some("SSSMG MUS"));
        assert!(!answer.iter().any(|line| line == "MSSTEREO"), "{answer:?}");
    }
}
