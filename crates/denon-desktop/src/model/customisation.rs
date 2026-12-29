//! What the user hid, collected on Home or reordered, per receiver model (two
//! receivers of one model look alike). Keys stay text, so a key from another version survives a
//! save.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::dashboard::DashboardTab;
use super::device::DeviceModel;
use super::layout::{
    CustomKey, LEFT_COLUMN, Section, SectionId, TAB_COLUMNS, TabLayout, parent_card,
};
use super::order::{detached_tab, ordered_columns, ordered_layout, section_within};
use crate::appearance::lenient;

/// What Home holds until the user changes it: the main zone and the speaker view.
pub const DEFAULT_HOME: [CustomKey; 2] = [
    CustomKey::Section(SectionId::MainZone),
    CustomKey::Section(SectionId::ActiveSpeakers),
];

/// What the user changed for one receiver model. Each part loads on its own, like the other
/// settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Customisation {
    // Left out when empty, like the other parts: written, an empty list replaces one this
    // version could not read.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "BTreeSet::is_empty"
    )]
    pub hidden: BTreeSet<String>,
    /// The parts shown on the Home tab as well (a copy, like favourites);
    /// `None` until the user changes Home, which then holds `DEFAULT_HOME`.
    /// An emptied Home is stored as an empty list, so it stays empty.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub collected: Option<BTreeSet<String>>,
    /// Container key (a section, or the tab bar) → its parts in the user's order.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub order: BTreeMap<String, Vec<String>>,
    /// Tab key → its columns of cards in the user's order.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub columns: BTreeMap<String, Vec<Vec<String>>>,
    /// Tab key → parts shown on that tab as well, copies of their origin, added in
    /// the add parts panel. Home keeps `collected`.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub added: BTreeMap<String, BTreeSet<String>>,
    /// Tab keys whose signal line stands below the cards instead of above.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "BTreeSet::is_empty"
    )]
    pub lines_below: BTreeSet<String>,
}

/// Keys of parts that were split up, with the key of what took their place: the grouped rows of
/// "Now playing" became sub-sections.
const RENAMED_KEYS: [(&str, &str); 2] = [
    ("item.now_playing_info", "section.track_details"),
    ("item.playback", "section.playback"),
];

impl Customisation {
    /// The customisation with keys of parts that were renamed replaced by their new keys.
    pub fn with_current_keys(&self) -> Self {
        let current = |key: &String| {
            RENAMED_KEYS
                .iter()
                .find(|(old, _)| old == key)
                .map_or_else(|| key.clone(), |(_, new)| (*new).to_owned())
        };
        let renamed_set = |keys: &BTreeSet<String>| keys.iter().map(current).collect();
        let renamed_list = |keys: &Vec<String>| keys.iter().map(current).collect();
        Self {
            hidden: renamed_set(&self.hidden),
            collected: self.collected.as_ref().map(renamed_set),
            order: self
                .order
                .iter()
                .map(|(container, keys)| (current(container), renamed_list(keys)))
                .collect(),
            columns: self
                .columns
                .iter()
                .map(|(tab, columns)| (tab.clone(), columns.iter().map(renamed_list).collect()))
                .collect(),
            added: self
                .added
                .iter()
                .map(|(tab, keys)| (tab.clone(), renamed_set(keys)))
                .collect(),
            lines_below: self.lines_below.clone(),
        }
    }

    /// Whether the signal line of `tab` stands below its cards.
    pub fn line_below(&self, tab: DashboardTab) -> bool {
        self.lines_below.contains(&CustomKey::Tab(tab).key())
    }

    /// Puts the signal line of `tab` below its cards or back above; whether this changed anything.
    pub fn set_line_below(&mut self, tab: DashboardTab, below: bool) -> bool {
        let key = CustomKey::Tab(tab).key();
        if below {
            self.lines_below.insert(key)
        } else {
            self.lines_below.remove(&key)
        }
    }

    /// Puts a copy of `key` on `tab`; whether this changed anything. Home and whole tabs are not
    /// targets: Home has `collect`.
    pub fn add_to_tab(&mut self, tab: DashboardTab, key: &CustomKey) -> bool {
        let targets = tab != DashboardTab::Home && can_collect(key);
        targets
            && self
                .added
                .entry(CustomKey::Tab(tab).key())
                .or_default()
                .insert(key.key())
    }

    /// Takes the copy of `key` off `tab`; whether this changed anything.
    pub fn remove_from_tab(&mut self, tab: DashboardTab, key: &CustomKey) -> bool {
        let tab_key = CustomKey::Tab(tab).key();
        let Some(keys) = self.added.get_mut(&tab_key) else {
            return false;
        };
        let removed = keys.remove(&key.key());
        if keys.is_empty() {
            self.added.remove(&tab_key);
        }
        removed
    }

    /// Whether this changed anything.
    pub fn hide(&mut self, key: &CustomKey) -> bool {
        self.hidden.insert(key.key())
    }

    /// Whether this changed anything.
    pub fn show(&mut self, key: &CustomKey) -> bool {
        self.hidden.remove(&key.key())
    }

    pub fn is_hidden(&self, key: &CustomKey) -> bool {
        self.hidden.contains(&key.key())
    }

    /// Whether this changed anything; whole tabs are not collected.
    pub fn collect(&mut self, key: &CustomKey) -> bool {
        if !can_collect(key) {
            return false;
        }
        self.changed_home().insert(key.key())
    }

    /// The keys on Home: the default ones until the user changed Home.
    pub fn home_keys(&self) -> BTreeSet<String> {
        self.collected
            .clone()
            .unwrap_or_else(|| DEFAULT_HOME.iter().map(CustomKey::key).collect())
    }

    /// Home's parts for a change: the default ones, until the user changed Home before.
    fn changed_home(&mut self) -> &mut BTreeSet<String> {
        if self.collected.is_none() {
            self.collected = Some(self.home_keys());
        }
        self.collected.get_or_insert_default()
    }

    /// Takes `key` off Home with every part inside it, so no row of a removed card stays behind.
    pub fn remove_from_home(&mut self, layout: &[TabLayout], key: &CustomKey) -> bool {
        let mut removed = self.uncollect(key);
        let CustomKey::Section(id) = key else {
            return removed;
        };
        let sections = layout.iter().flat_map(|tab| tab.columns.iter().flatten());
        for section in sections.filter_map(|section| section_within(section, *id)) {
            for inner in parts_inside(section) {
                removed |= self.uncollect(&inner);
            }
        }
        removed
    }

    /// Takes the copy of `key` off `tab` with every part inside it, as `remove_from_home` does.
    pub fn remove_copy(
        &mut self,
        layout: &[TabLayout],
        tab: DashboardTab,
        key: &CustomKey,
    ) -> bool {
        let mut removed = self.remove_from_tab(tab, key);
        let CustomKey::Section(id) = key else {
            return removed;
        };
        let sections = layout.iter().flat_map(|tab| tab.columns.iter().flatten());
        for section in sections.filter_map(|section| section_within(section, *id)) {
            for inner in parts_inside(section) {
                removed |= self.remove_from_tab(tab, &inner);
            }
        }
        removed
    }

    /// Whether this changed anything.
    pub fn uncollect(&mut self, key: &CustomKey) -> bool {
        self.changed_home().remove(&key.key())
    }

    pub fn is_collected(&self, key: &CustomKey) -> bool {
        let key = key.key();
        match &self.collected {
            Some(collected) => collected.contains(&key),
            None => DEFAULT_HOME.iter().any(|default| default.key() == key),
        }
    }

    /// Nothing hidden, collected, reordered, copied or moved: the normal view.
    pub fn is_empty(&self) -> bool {
        self.hidden.is_empty()
            && self.collected.is_none()
            && self.order.is_empty()
            && self.columns.is_empty()
            && self.added.is_empty()
            && self.lines_below.is_empty()
    }

    fn keeps_tab(&self, tab: &TabLayout) -> bool {
        !self.is_hidden(&CustomKey::Tab(tab.tab))
    }

    fn visible_section(&self, section: &Section) -> Option<Section> {
        if self.is_hidden(&CustomKey::Section(section.id)) {
            return None;
        }
        let items = section
            .items
            .iter()
            .filter(|item| !self.is_hidden(&CustomKey::Item((*item).clone())))
            .cloned()
            .collect::<Vec<_>>();
        let subsections = section
            .subsections
            .iter()
            .filter_map(|subsection| self.visible_section(subsection))
            .collect::<Vec<_>>();
        let has_content = !items.is_empty() || !subsections.is_empty();
        has_content.then_some(Section {
            id: section.id,
            items,
            subsections,
        })
    }

    /// `section` with only its collected parts; a collected section comes whole.
    fn collected_section(&self, section: &Section) -> Option<Section> {
        picked_section(section, &|key| self.is_collected(key))
    }

    fn visible_tab(&self, tab: &TabLayout) -> TabLayout {
        TabLayout {
            tab: tab.tab,
            columns: tab
                .columns
                .iter()
                .map(|column| {
                    column
                        .iter()
                        .filter_map(|section| self.visible_section(section))
                        .collect()
                })
                .collect(),
        }
    }
}

/// The receiver's model as the key of its customisation.
pub fn model_key(model: &str) -> String {
    model.trim().to_owned()
}

/// The model the receiver reported (device info first, then its capabilities), as the key of
/// its customisation; `None` until it did.
pub fn reported_model(model: &DeviceModel) -> Option<String> {
    let identity = model
        .state
        .identity
        .as_ref()
        .map(|identity| &identity.model);
    let capabilities = model
        .capabilities
        .as_ref()
        .map(|capabilities| &capabilities.model);
    let name = identity.or(capabilities)?;
    let key = model_key(name);
    (!key.is_empty()).then_some(key)
}

/// The keys copied onto `tab`.
pub fn copies_on(customisation: Option<&Customisation>, tab: DashboardTab) -> BTreeSet<String> {
    customisation
        .and_then(|customisation| customisation.added.get(&CustomKey::Tab(tab).key()))
        .cloned()
        .unwrap_or_default()
}

/// The copied part that brings `key` onto `tab`: its card where that is copied whole and only the
/// columns or the user took the sub-section out, else `key` itself.
pub fn copied_as(
    customisation: Option<&Customisation>,
    tab: DashboardTab,
    key: &CustomKey,
) -> CustomKey {
    let CustomKey::Section(id) = key else {
        return key.clone();
    };
    let copies = copies_on(customisation, tab);
    parent_card(*id)
        .map(CustomKey::Section)
        .filter(|card| copies.contains(&card.key()))
        .unwrap_or_else(|| key.clone())
}

/// The picked parts of `section` under its title: the whole section when it is picked itself,
/// else its picked rows and sub-sections; `None` when nothing in it is picked.
fn picked_section(section: &Section, picked: &dyn Fn(&CustomKey) -> bool) -> Option<Section> {
    if picked(&CustomKey::Section(section.id)) {
        return Some(section.clone());
    }
    let items = section
        .items
        .iter()
        .filter(|item| picked(&CustomKey::Item((*item).clone())))
        .cloned()
        .collect::<Vec<_>>();
    let subsections = section
        .subsections
        .iter()
        .filter_map(|subsection| picked_section(subsection, picked))
        .collect::<Vec<_>>();
    let has_content = !items.is_empty() || !subsections.is_empty();
    has_content.then_some(Section {
        id: section.id,
        items,
        subsections,
    })
}

/// `tab` with the copies the user added to it, built from `origins` like Home's cards and
/// placed by the tab's stored columns. Added after hiding, so hiding a part at its origin does
/// not take its copies away; a part whose origin is this tab is shown there already.
fn with_copies(tab: TabLayout, origins: &[TabLayout], customisation: &Customisation) -> TabLayout {
    let added = copies_on(Some(customisation), tab.tab);
    let picked = |key: &CustomKey| added.contains(&key.key());
    let copies: Vec<Section> = origins
        .iter()
        .filter(|origin| origin.tab != tab.tab)
        .flat_map(|origin| origin.columns.iter().flatten())
        .filter_map(|section| picked_section(section, &picked))
        .collect();
    if copies.is_empty() {
        return tab;
    }
    let mut columns = tab.columns;
    if columns.is_empty() {
        columns.push(Vec::new());
    }
    columns[LEFT_COLUMN].extend(copies);
    let with_cards = TabLayout {
        tab: tab.tab,
        columns,
    };
    // A copy's sub-sections can stand on their own on this tab like the tab's own.
    detached_tab(with_cards, stored_columns(customisation, tab.tab))
}

/// `layout` without what `customisation` hides; empty sections and tabs go too. When nothing
/// is left (the receiver's data emptied the only kept tab), the first tab stays, still without
/// the parts hidden on it.
pub fn visible_layout(
    layout: Vec<TabLayout>,
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let origins = layout.clone();
    visible_layout_from(layout, &origins, customisation)
}

/// `visible_layout` with the copies built from `origins`: the ordered layout before detaching,
/// so a copied card is whole, as on Home.
fn visible_layout_from(
    layout: Vec<TabLayout>,
    origins: &[TabLayout],
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let Some(customisation) = customisation else {
        return layout;
    };
    let visible = strictly_visible(&layout, origins, customisation);
    if !visible.is_empty() {
        return visible;
    }
    let Some(first) = layout.first() else {
        return layout;
    };
    let filtered = with_copies(customisation.visible_tab(first), origins, customisation);
    if has_content(&filtered) {
        return vec![filtered];
    }
    layout.into_iter().take(1).collect()
}

fn strictly_visible(
    layout: &[TabLayout],
    origins: &[TabLayout],
    customisation: &Customisation,
) -> Vec<TabLayout> {
    layout
        .iter()
        .filter(|tab| customisation.keeps_tab(tab))
        .map(|tab| with_copies(customisation.visible_tab(tab), origins, customisation))
        .filter(has_content)
        .collect()
}

fn has_content(tab: &TabLayout) -> bool {
    tab.columns.iter().any(|column| !column.is_empty())
}

/// Rows, chips and sections go on Home; a whole tab does not.
pub fn can_collect(key: &CustomKey) -> bool {
    !matches!(key, CustomKey::Tab(_))
}

/// Every item and sub-section inside `section`, at any depth.
pub fn parts_inside(section: &Section) -> Vec<CustomKey> {
    let items = section.items.iter().cloned().map(CustomKey::Item);
    let subsections = section.subsections.iter().flat_map(|subsection| {
        std::iter::once(CustomKey::Section(subsection.id)).chain(parts_inside(subsection))
    });
    items.chain(subsections).collect()
}

/// The Home tab: every collected part under its origin card, cards in tab order, in the left
/// column unless stored elsewhere; built from the full layout, so a part hidden at its origin
/// still shows here.
pub fn home_tab(layout: &[TabLayout], customisation: Option<&Customisation>) -> Option<TabLayout> {
    let untouched = Customisation::default();
    let customisation = customisation.unwrap_or(&untouched);
    let collected: Vec<Section> = layout
        .iter()
        .flat_map(|tab| tab.columns.iter().flatten())
        .filter_map(|section| customisation.collected_section(section))
        .collect();
    if collected.is_empty() {
        return None;
    }
    let mut columns = vec![Vec::new(); TAB_COLUMNS];
    columns[LEFT_COLUMN] = collected;
    Some(TabLayout {
        tab: DashboardTab::Home,
        columns: ordered_columns(columns, stored_columns(customisation, DashboardTab::Home)),
    })
}

/// The tabs to draw in the user's order: Home first, then the receiver tabs (all of them while
/// editing).
pub fn shown_layout(
    full: Vec<TabLayout>,
    customisation: Option<&Customisation>,
    editing: bool,
) -> Vec<TabLayout> {
    let full = ordered_layout(full, customisation);
    let origins = full.clone();
    let home = home_tab(&full, customisation);
    let untouched = Customisation::default();
    let detach = |tab: TabLayout| {
        let stored = stored_columns(customisation.unwrap_or(&untouched), tab.tab);
        detached_tab(tab, stored)
    };
    let full: Vec<TabLayout> = full.into_iter().map(detach).collect();
    let home = home.map(detach);
    let receiver_tabs = if editing {
        let customisation = customisation.unwrap_or(&untouched);
        full.into_iter()
            .map(|tab| with_copies(tab, &origins, customisation))
            .collect()
    } else {
        visible_layout_from(full, &origins, customisation)
    };
    home.into_iter().chain(receiver_tabs).collect()
}

/// The tab's stored columns of card keys (detached sub-sections included).
fn stored_columns(customisation: &Customisation, tab: DashboardTab) -> &[Vec<String>] {
    customisation
        .columns
        .get(&CustomKey::Tab(tab).key())
        .map_or(&[][..], Vec::as_slice)
}

/// Whether the user emptied the Home tab; one the receiver's data emptied is not taken off.
pub fn hides_home(customisation: Option<&Customisation>) -> bool {
    customisation.is_some_and(|customisation| {
        customisation
            .collected
            .as_ref()
            .is_some_and(BTreeSet::is_empty)
    })
}

/// Whether the user's hiding took `tab` off the screen: the tab itself, or everything on it.
/// A tab the receiver's data left empty is not taken off by the user.
pub fn hides_tab(customisation: Option<&Customisation>, tab: &TabLayout) -> bool {
    let Some(customisation) = customisation else {
        return false;
    };
    if !customisation.keeps_tab(tab) {
        return true;
    }
    // Copies keep a tab on screen although its own parts are hidden.
    let holds_copies = !copies_on(Some(customisation), tab.tab).is_empty();
    !holds_copies && has_content(tab) && !has_content(&customisation.visible_tab(tab))
}

/// Whether taking the copy of `key` off `tab` leaves something to show.
pub fn can_remove_copy(
    layout: &[TabLayout],
    customisation: Option<&Customisation>,
    tab: DashboardTab,
    key: &CustomKey,
) -> bool {
    let mut after = customisation.cloned().unwrap_or_default();
    if !after.remove_copy(layout, tab, key) {
        return true;
    }
    leaves_something(layout, &after)
}

/// Whether hiding `key` leaves something to show; a hidden part can always be shown again.
pub fn can_hide(
    layout: &[TabLayout],
    customisation: Option<&Customisation>,
    key: &CustomKey,
) -> bool {
    let mut after = customisation.cloned().unwrap_or_default();
    if !after.hide(key) {
        return true;
    }
    leaves_something(layout, &after)
}

/// Whether `after` still shows anything; detached sub-sections and copies count as they stand
/// on the screen.
fn leaves_something(layout: &[TabLayout], after: &Customisation) -> bool {
    let detached: Vec<TabLayout> = layout
        .iter()
        .cloned()
        .map(|tab| {
            let stored = stored_columns(after, tab.tab);
            detached_tab(tab, stored)
        })
        .collect();
    !strictly_visible(&detached, layout, after).is_empty()
}

#[cfg(test)]
mod tests {
    use denon_core::Zone;

    use super::*;
    use crate::model::dashboard::shown_tab;
    use crate::model::layout::{ItemId, SectionId};

    fn section(id: SectionId, items: Vec<ItemId>, subsections: Vec<Section>) -> Section {
        Section {
            id,
            items,
            subsections,
        }
    }

    fn layout() -> Vec<TabLayout> {
        vec![
            TabLayout {
                tab: DashboardTab::Listen,
                columns: vec![vec![section(
                    SectionId::MainZone,
                    vec![ItemId::Power(Zone::Main), ItemId::Volume(Zone::Main)],
                    Vec::new(),
                )]],
            },
            TabLayout {
                tab: DashboardTab::Sound,
                columns: vec![vec![section(
                    SectionId::Sound,
                    vec![ItemId::SoundMode],
                    vec![section(
                        SectionId::SoundDetails,
                        vec![ItemId::Lfe],
                        Vec::new(),
                    )],
                )]],
            },
        ]
    }

    /// The fixture with the right column every receiver tab has.
    fn two_column_layout() -> Vec<TabLayout> {
        layout()
            .into_iter()
            .map(|mut tab| {
                tab.columns.push(Vec::new());
                tab
            })
            .collect()
    }

    fn tab_in(layout: &[TabLayout], tab: DashboardTab) -> TabLayout {
        layout
            .iter()
            .find(|candidate| candidate.tab == tab)
            .cloned()
            .expect("tab present")
    }

    fn column_ids(tab: &TabLayout) -> Vec<Vec<SectionId>> {
        tab.columns
            .iter()
            .map(|column| column.iter().map(|card| card.id).collect())
            .collect()
    }

    fn detaching(key: SectionId) -> Customisation {
        Customisation {
            columns: BTreeMap::from([(
                CustomKey::Tab(DashboardTab::Sound).key(),
                vec![Vec::new(), vec![CustomKey::Section(key).key()]],
            )]),
            ..Customisation::default()
        }
    }

    fn hiding(keys: &[CustomKey]) -> Customisation {
        let mut customisation = Customisation::default();
        for key in keys {
            customisation.hide(key);
        }
        customisation
    }

    fn items_of(layout: &[TabLayout], tab: DashboardTab) -> Vec<ItemId> {
        layout
            .iter()
            .filter(|candidate| candidate.tab == tab)
            .flat_map(|candidate| candidate.columns.iter().flatten())
            .flat_map(|section| {
                section
                    .items
                    .iter()
                    .chain(
                        section
                            .subsections
                            .iter()
                            .flat_map(|subsection| subsection.items.iter()),
                    )
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn tabs(layout: &[TabLayout]) -> Vec<DashboardTab> {
        layout.iter().map(|tab| tab.tab).collect()
    }

    #[test]
    fn a_hidden_item_is_left_out() {
        let customisation = hiding(&[CustomKey::Item(ItemId::Volume(Zone::Main))]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(
            items_of(&visible, DashboardTab::Listen),
            [ItemId::Power(Zone::Main)]
        );
    }

    #[test]
    fn a_hidden_section_is_left_out() {
        let customisation = hiding(&[CustomKey::Section(SectionId::SoundDetails)]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(items_of(&visible, DashboardTab::Sound), [ItemId::SoundMode]);
    }

    #[test]
    fn a_hidden_tab_is_left_out() {
        let customisation = hiding(&[CustomKey::Tab(DashboardTab::Sound)]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(tabs(&visible), [DashboardTab::Listen]);
    }

    #[test]
    fn a_section_without_items_disappears_and_then_its_tab() {
        let customisation = hiding(&[
            CustomKey::Item(ItemId::SoundMode),
            CustomKey::Item(ItemId::Lfe),
        ]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(tabs(&visible), [DashboardTab::Listen]);
    }

    #[test]
    fn the_last_tab_cannot_be_hidden() {
        let customisation = hiding(&[CustomKey::Tab(DashboardTab::Sound)]);
        assert!(!can_hide(
            &layout(),
            Some(&customisation),
            &CustomKey::Tab(DashboardTab::Listen)
        ));
        assert!(can_hide(
            &layout(),
            None,
            &CustomKey::Tab(DashboardTab::Listen)
        ));
        let everything = hiding(&[
            CustomKey::Tab(DashboardTab::Sound),
            CustomKey::Tab(DashboardTab::Listen),
        ]);
        assert_eq!(
            tabs(&visible_layout(layout(), Some(&everything))),
            [DashboardTab::Listen],
            "one tab always stays"
        );
    }

    /// Hiding the last part of the last visible tab would leave nothing to show.
    #[test]
    fn the_last_visible_part_cannot_be_hidden() {
        let mut customisation = hiding(&[CustomKey::Tab(DashboardTab::Sound)]);
        let volume = CustomKey::Item(ItemId::Volume(Zone::Main));
        let power = CustomKey::Item(ItemId::Power(Zone::Main));
        assert!(can_hide(&layout(), Some(&customisation), &volume));
        customisation.hide(&volume);
        assert!(!can_hide(&layout(), Some(&customisation), &power));
        assert!(!can_hide(
            &layout(),
            Some(&customisation),
            &CustomKey::Section(SectionId::MainZone)
        ));
        assert!(!can_hide(
            &layout(),
            Some(&customisation),
            &CustomKey::Tab(DashboardTab::Listen)
        ));
    }

    /// When the receiver's data empties the only kept tab, the first tab comes back without the
    /// parts the user hid on it.
    #[test]
    fn the_fallback_tab_keeps_its_hidden_parts_hidden() {
        let customisation = hiding(&[
            CustomKey::Tab(DashboardTab::Listen),
            CustomKey::Tab(DashboardTab::Sound),
            CustomKey::Item(ItemId::Volume(Zone::Main)),
        ]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(
            items_of(&visible, DashboardTab::Listen),
            [ItemId::Power(Zone::Main)]
        );
    }

    #[test]
    fn hiding_or_showing_twice_reports_no_change() {
        let key = CustomKey::Item(ItemId::Lfe);
        let mut customisation = Customisation::default();
        assert!(customisation.hide(&key));
        assert!(!customisation.hide(&key));
        assert!(customisation.show(&key));
        assert!(!customisation.show(&key));
    }

    #[test]
    fn a_hidden_shown_tab_falls_back_to_the_first_visible() {
        let customisation = hiding(&[CustomKey::Tab(DashboardTab::Listen)]);
        let visible = visible_layout(layout(), Some(&customisation));
        assert_eq!(
            shown_tab(DashboardTab::Listen, &visible),
            DashboardTab::Sound
        );
    }

    /// The sound details change with the sound mode; a hidden section stays hidden when they
    /// come back with other items.
    #[test]
    fn a_hidden_section_stays_hidden_when_its_items_change() {
        let customisation = hiding(&[CustomKey::Section(SectionId::SoundDetails)]);
        let mut changed = layout();
        changed[1].columns[0][0].subsections[0].items = vec![ItemId::Bass, ItemId::Treble];
        let visible = visible_layout(changed, Some(&customisation));
        assert_eq!(items_of(&visible, DashboardTab::Sound), [ItemId::SoundMode]);
    }

    #[test]
    fn showing_again_undoes_hiding() {
        let key = CustomKey::Item(ItemId::Lfe);
        let mut customisation = hiding(std::slice::from_ref(&key));
        assert!(customisation.is_hidden(&key));
        customisation.show(&key);
        assert!(!customisation.is_hidden(&key));
    }

    /// The device info's model comes first; an empty model is no model.
    #[test]
    fn the_reported_model_prefers_the_device_info() {
        use denon_core::{Capabilities, ConnectionState, Identity, ReceiverState, Snapshot};
        let state = ReceiverState {
            identity: Some(Identity {
                model: "AVC-X3800H".to_owned(),
                mac: None,
                serial: None,
                firmware: Default::default(),
            }),
            ..ReceiverState::default()
        };
        let capabilities = Capabilities {
            model: "AVR-X3600H".to_owned(),
            mac: None,
            zones: 2,
            has_dirac: false,
            has_audyssey: true,
            maximum_volume: None,
            supported_commands: Default::default(),
            sources: Vec::new(),
            quick_select_slots: None,
        };
        let model = DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state,
                capabilities: Some(capabilities),
                speaker_map_expected: false,
                details_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        );
        assert_eq!(reported_model(&model).as_deref(), Some("AVC-X3800H"));
        let mut blank = model;
        if let Some(identity) = blank.state.identity.as_mut() {
            identity.model = "  ".to_owned();
        }
        assert_eq!(reported_model(&blank), None);
    }

    #[test]
    fn the_model_key_ignores_surrounding_spaces() {
        assert_eq!(model_key(" AVC-X3800H "), "AVC-X3800H");
    }

    /// Home emptied first, then `keys` collected: these tests look at collecting alone.
    fn collecting(keys: &[CustomKey]) -> Customisation {
        let mut customisation = Customisation {
            collected: Some(BTreeSet::new()),
            ..Customisation::default()
        };
        for key in keys {
            customisation.collect(key);
        }
        customisation
    }

    fn home(customisation: &Customisation) -> TabLayout {
        home_tab(&layout(), Some(customisation)).expect("a Home tab")
    }

    #[test]
    fn an_emptied_home_means_no_home_tab() {
        assert_eq!(home_tab(&layout(), Some(&collecting(&[]))), None);
    }

    #[test]
    fn a_collected_row_shows_under_its_origin_card_alone() {
        let home = home(&collecting(&[CustomKey::Item(ItemId::Volume(Zone::Main))]));
        assert_eq!(home.tab, DashboardTab::Home);
        assert_eq!(
            home.columns,
            [
                vec![section(
                    SectionId::MainZone,
                    vec![ItemId::Volume(Zone::Main)],
                    Vec::new()
                )],
                Vec::new()
            ]
        );
    }

    #[test]
    fn a_collected_card_brings_all_its_rows() {
        let home = home(&collecting(&[CustomKey::Section(SectionId::Sound)]));
        assert_eq!(
            home.columns,
            [vec![layout()[1].columns[0][0].clone()], Vec::new()]
        );
    }

    /// The sound details change with the sound mode; a collected card follows them.
    #[test]
    fn a_collected_card_keeps_a_row_the_receiver_adds_later() {
        let customisation = collecting(&[CustomKey::Section(SectionId::SoundDetails)]);
        let mut changed = layout();
        changed[1].columns[0][0].subsections[0].items = vec![ItemId::Lfe, ItemId::Bass];
        let home = home_tab(&changed, Some(&customisation)).expect("a Home tab");
        assert_eq!(
            items_of(&[home], DashboardTab::Home),
            [ItemId::Lfe, ItemId::Bass]
        );
    }

    #[test]
    fn a_row_in_a_subsection_keeps_its_parent_card() {
        let home = home(&collecting(&[CustomKey::Item(ItemId::Lfe)]));
        assert_eq!(
            home.columns,
            [
                vec![section(
                    SectionId::Sound,
                    Vec::new(),
                    vec![section(
                        SectionId::SoundDetails,
                        vec![ItemId::Lfe],
                        Vec::new()
                    )]
                )],
                Vec::new()
            ]
        );
    }

    #[test]
    fn home_cards_follow_tab_order_not_collect_order() {
        let home = home(&collecting(&[
            CustomKey::Item(ItemId::SoundMode),
            CustomKey::Item(ItemId::Power(Zone::Main)),
        ]));
        let cards: Vec<SectionId> = home.columns.iter().flatten().map(|card| card.id).collect();
        assert_eq!(cards, [SectionId::MainZone, SectionId::Sound]);
    }

    #[test]
    fn a_part_hidden_at_its_origin_still_shows_on_home() {
        let key = CustomKey::Item(ItemId::Lfe);
        let mut customisation = collecting(std::slice::from_ref(&key));
        customisation.hide(&key);
        assert_eq!(
            items_of(&[home(&customisation)], DashboardTab::Home),
            [ItemId::Lfe]
        );
    }

    #[test]
    fn a_tab_cannot_be_collected() {
        let mut customisation = Customisation::default();
        assert!(!customisation.collect(&CustomKey::Tab(DashboardTab::Sound)));
        assert_eq!(customisation.collected, None);
    }

    #[test]
    fn a_stale_collected_key_shows_nothing() {
        let customisation = Customisation {
            collected: Some(BTreeSet::from(["item.future_item".to_owned()])),
            ..Customisation::default()
        };
        assert_eq!(home_tab(&layout(), Some(&customisation)), None);
    }

    #[test]
    fn home_does_not_count_for_hiding() {
        let last = CustomKey::Item(ItemId::Lfe);
        let mut customisation = hiding(&[
            CustomKey::Tab(DashboardTab::Listen),
            CustomKey::Item(ItemId::SoundMode),
        ]);
        customisation.collect(&last);
        assert!(home_tab(&layout(), Some(&customisation)).is_some());
        assert!(!can_hide(&layout(), Some(&customisation), &last));
    }

    #[test]
    fn removing_a_card_takes_its_rows_off_home() {
        let mut customisation = collecting(&[
            CustomKey::Item(ItemId::Lfe),
            CustomKey::Section(SectionId::Sound),
        ]);
        assert!(customisation.remove_from_home(&layout(), &CustomKey::Section(SectionId::Sound)));
        assert_eq!(home_tab(&layout(), Some(&customisation)), None);
    }

    #[test]
    fn home_cards_follow_the_home_order() {
        let customisation = Customisation {
            columns: BTreeMap::from([(
                "tab.home".to_owned(),
                vec![vec![
                    "section.sound".to_owned(),
                    "section.main_zone".to_owned(),
                ]],
            )]),
            ..collecting(&[
                CustomKey::Item(ItemId::Power(Zone::Main)),
                CustomKey::Item(ItemId::SoundMode),
            ])
        };
        let home = home(&customisation);
        let cards: Vec<SectionId> = home.columns.iter().flatten().map(|card| card.id).collect();
        assert_eq!(cards, [SectionId::Sound, SectionId::MainZone]);
    }

    /// One row order per card: a card reordered on its tab looks the same on Home.
    #[test]
    fn rows_on_home_follow_the_origin_card_order() {
        let customisation = Customisation {
            order: BTreeMap::from([(
                "section.main_zone".to_owned(),
                vec!["item.volume.main".to_owned(), "item.power.main".to_owned()],
            )]),
            ..collecting(&[CustomKey::Section(SectionId::MainZone)])
        };
        let shown = shown_layout(layout(), Some(&customisation), false);
        assert_eq!(
            shown[0].columns[0][0].items,
            [ItemId::Volume(Zone::Main), ItemId::Power(Zone::Main)]
        );
    }

    /// Home is set up with the main zone and the speaker view until changed.
    #[test]
    fn home_holds_the_default_parts_until_changed() {
        let home = home_tab(&layout(), None).expect("a default Home");
        let cards: Vec<SectionId> = home.columns.iter().flatten().map(|card| card.id).collect();
        assert_eq!(cards, [SectionId::MainZone]);
        let untouched = Customisation::default();
        assert!(untouched.is_collected(&CustomKey::Section(SectionId::ActiveSpeakers)));
        assert!(untouched.is_empty());
    }

    #[test]
    fn an_emptied_home_stays_empty() {
        let mut customisation = Customisation::default();
        assert!(customisation.uncollect(&CustomKey::Section(SectionId::MainZone)));
        assert!(customisation.uncollect(&CustomKey::Section(SectionId::ActiveSpeakers)));
        assert_eq!(home_tab(&layout(), Some(&customisation)), None);
        assert!(!customisation.is_empty());
        assert!(hides_home(Some(&customisation)));
        assert!(!hides_home(None));
    }

    #[test]
    fn collecting_keeps_the_default_parts() {
        let mut customisation = Customisation::default();
        customisation.collect(&CustomKey::Item(ItemId::Lfe));
        assert!(customisation.is_collected(&CustomKey::Section(SectionId::MainZone)));
        assert!(customisation.is_collected(&CustomKey::Item(ItemId::Lfe)));
    }

    #[test]
    fn shown_layout_puts_home_first() {
        let customisation = collecting(&[CustomKey::Item(ItemId::Lfe)]);
        let shown = shown_layout(layout(), Some(&customisation), false);
        assert_eq!(shown[0].tab, DashboardTab::Home);
        assert_eq!(shown[1..], visible_layout(layout(), Some(&customisation)));
    }

    #[test]
    fn shown_layout_while_editing_keeps_hidden_tabs() {
        let mut customisation = hiding(&[CustomKey::Tab(DashboardTab::Listen)]);
        customisation.collect(&CustomKey::Item(ItemId::Lfe));
        let shown = shown_layout(layout(), Some(&customisation), true);
        assert_eq!(
            tabs(&shown),
            [
                DashboardTab::Home,
                DashboardTab::Listen,
                DashboardTab::Sound
            ]
        );
    }

    /// Sections side by side on every tab.
    #[test]
    fn a_home_card_stored_in_the_right_column_is_drawn_there() {
        let customisation = Customisation {
            columns: BTreeMap::from([(
                CustomKey::Tab(DashboardTab::Home).key(),
                vec![
                    vec![CustomKey::Section(SectionId::MainZone).key()],
                    vec![CustomKey::Section(SectionId::Sound).key()],
                ],
            )]),
            ..collecting(&[
                CustomKey::Item(ItemId::Power(Zone::Main)),
                CustomKey::Item(ItemId::SoundMode),
            ])
        };
        assert_eq!(
            column_ids(&home(&customisation)),
            [vec![SectionId::MainZone], vec![SectionId::Sound]]
        );
    }

    #[test]
    fn a_stored_sub_section_is_detached() {
        let customisation = detaching(SectionId::SoundDetails);
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        let sound = tab_in(&shown, DashboardTab::Sound);
        assert_eq!(
            column_ids(&sound),
            [vec![SectionId::Sound], vec![SectionId::SoundDetails]]
        );
        assert!(sound.columns[0][0].subsections.is_empty());
    }

    #[test]
    fn a_detached_sub_section_without_content_leaves_no_card() {
        let customisation = detaching(SectionId::Audyssey);
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        assert_eq!(
            column_ids(&tab_in(&shown, DashboardTab::Sound)),
            [vec![SectionId::Sound], Vec::new()]
        );
    }

    #[test]
    fn hiding_the_parent_keeps_a_detached_sub_section() {
        let mut customisation = detaching(SectionId::SoundDetails);
        customisation.hide(&CustomKey::Section(SectionId::Sound));
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        assert_eq!(items_of(&shown, DashboardTab::Sound), [ItemId::Lfe]);
    }

    #[test]
    fn detaching_on_sound_leaves_home_untouched() {
        let customisation = Customisation {
            columns: detaching(SectionId::SoundDetails).columns,
            ..collecting(&[CustomKey::Section(SectionId::Sound)])
        };
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        let home = tab_in(&shown, DashboardTab::Home);
        assert_eq!(column_ids(&home), [vec![SectionId::Sound], Vec::new()]);
        assert_eq!(home.columns[0][0].subsections.len(), 1);
    }

    #[test]
    fn an_old_state_file_keeps_todays_layout() {
        let shown = shown_layout(two_column_layout(), Some(&Customisation::default()), false);
        let sound = tab_in(&shown, DashboardTab::Sound);
        assert_eq!(column_ids(&sound), [vec![SectionId::Sound], Vec::new()]);
        assert_eq!(sound.columns[0][0].subsections.len(), 1);
    }

    /// The check for "nothing left to show" sees detached sub-sections as the screen does.
    #[test]
    fn a_detached_sub_section_lets_its_card_be_hidden() {
        let mut customisation = detaching(SectionId::SoundDetails);
        customisation.hide(&CustomKey::Section(SectionId::MainZone));
        let sound = CustomKey::Section(SectionId::Sound);
        assert!(can_hide(&two_column_layout(), Some(&customisation), &sound));
    }

    /// A click in the add parts panel puts a copy on the shown tab.
    fn adding(tab: DashboardTab, keys: &[CustomKey]) -> Customisation {
        let mut customisation = Customisation::default();
        for key in keys {
            customisation.add_to_tab(tab, key);
        }
        customisation
    }

    fn listen_cards(customisation: &Customisation, layout: Vec<TabLayout>) -> Vec<Section> {
        let shown = shown_layout(layout, Some(customisation), false);
        tab_in(&shown, DashboardTab::Listen)
            .columns
            .into_iter()
            .flatten()
            .collect()
    }

    #[test]
    fn an_added_row_shows_under_its_origin_card() {
        let customisation = adding(DashboardTab::Listen, &[CustomKey::Item(ItemId::Lfe)]);
        let cards = listen_cards(&customisation, two_column_layout());
        assert_eq!(
            cards[1],
            section(
                SectionId::Sound,
                Vec::new(),
                vec![section(
                    SectionId::SoundDetails,
                    vec![ItemId::Lfe],
                    Vec::new()
                )]
            )
        );
    }

    #[test]
    fn an_added_card_shows_whole() {
        let customisation = adding(
            DashboardTab::Listen,
            &[CustomKey::Section(SectionId::Sound)],
        );
        let cards = listen_cards(&customisation, two_column_layout());
        assert_eq!(cards[1], layout()[1].columns[0][0]);
    }

    #[test]
    fn an_added_part_not_offered_adds_nothing() {
        let customisation = adding(DashboardTab::Listen, &[CustomKey::Item(ItemId::Bass)]);
        assert_eq!(listen_cards(&customisation, two_column_layout()).len(), 1);
    }

    #[test]
    fn it_appears_once_offered() {
        let customisation = adding(DashboardTab::Listen, &[CustomKey::Item(ItemId::Bass)]);
        let mut offered = two_column_layout();
        offered[1].columns[0][0].items.push(ItemId::Bass);
        let cards = listen_cards(&customisation, offered);
        assert_eq!(cards[1].items, [ItemId::Bass]);
    }

    #[test]
    fn a_part_added_to_its_own_tab_is_ignored() {
        let customisation = adding(DashboardTab::Sound, &[CustomKey::Item(ItemId::Lfe)]);
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        assert_eq!(
            column_ids(&tab_in(&shown, DashboardTab::Sound)),
            [vec![SectionId::Sound], Vec::new()]
        );
    }

    #[test]
    fn adding_twice_stores_once() {
        let mut customisation = Customisation::default();
        let lfe = CustomKey::Item(ItemId::Lfe);
        assert!(customisation.add_to_tab(DashboardTab::Listen, &lfe));
        assert!(!customisation.add_to_tab(DashboardTab::Listen, &lfe));
        assert_eq!(customisation.added["tab.listen"].len(), 1);
    }

    #[test]
    fn home_is_not_a_target() {
        let mut customisation = Customisation::default();
        assert!(!customisation.add_to_tab(DashboardTab::Home, &CustomKey::Item(ItemId::Lfe)));
        assert!(
            !customisation.add_to_tab(DashboardTab::Listen, &CustomKey::Tab(DashboardTab::Sound))
        );
        assert!(customisation.added.is_empty());
    }

    #[test]
    fn a_copy_shows_although_its_origin_is_hidden() {
        let mut customisation = adding(
            DashboardTab::Listen,
            &[CustomKey::Section(SectionId::Sound)],
        );
        customisation.hide(&CustomKey::Section(SectionId::Sound));
        let cards = listen_cards(&customisation, two_column_layout());
        assert_eq!(
            cards.iter().map(|card| card.id).collect::<Vec<_>>(),
            [SectionId::MainZone, SectionId::Sound]
        );
    }

    #[test]
    fn copies_count_when_hiding() {
        let mut customisation = adding(
            DashboardTab::Listen,
            &[CustomKey::Section(SectionId::Sound)],
        );
        customisation.hide(&CustomKey::Section(SectionId::Sound));
        let main_zone = CustomKey::Section(SectionId::MainZone);
        assert!(can_hide(
            &two_column_layout(),
            Some(&customisation),
            &main_zone
        ));
    }

    #[test]
    fn copies_on_lists_the_added_keys() {
        let customisation = adding(DashboardTab::Listen, &[CustomKey::Item(ItemId::Lfe)]);
        assert_eq!(
            copies_on(Some(&customisation), DashboardTab::Listen),
            BTreeSet::from(["item.lfe".to_owned()])
        );
        assert!(copies_on(Some(&customisation), DashboardTab::Sound).is_empty());
    }

    #[test]
    fn removing_the_last_copy_drops_the_tab_entry() {
        let lfe = CustomKey::Item(ItemId::Lfe);
        let mut customisation = adding(DashboardTab::Listen, std::slice::from_ref(&lfe));
        assert!(customisation.remove_from_tab(DashboardTab::Listen, &lfe));
        assert!(customisation.added.is_empty());
        assert!(customisation.is_empty());
    }

    #[test]
    fn an_old_state_file_has_no_copies() {
        let customisation: Customisation =
            toml::from_str("hidden = [\"item.lfe\"]").expect("old state file");
        assert!(customisation.added.is_empty());
    }

    /// A copied card is the whole card, as on Home, also when its origin detached a part.
    #[test]
    fn a_copied_card_is_whole_although_detached_at_its_origin() {
        let mut customisation = detaching(SectionId::SoundDetails);
        customisation.add_to_tab(DashboardTab::Listen, &CustomKey::Section(SectionId::Sound));
        let cards = listen_cards(&customisation, two_column_layout());
        assert_eq!(cards[1], layout()[1].columns[0][0]);
    }

    /// Detaching works on a copy's sub-sections like on the tab's own.
    #[test]
    fn a_sub_section_of_a_copy_can_stand_on_its_own() {
        let mut customisation = Customisation {
            columns: BTreeMap::from([(
                CustomKey::Tab(DashboardTab::Listen).key(),
                vec![
                    vec![
                        CustomKey::Section(SectionId::MainZone).key(),
                        CustomKey::Section(SectionId::Sound).key(),
                    ],
                    vec![CustomKey::Section(SectionId::SoundDetails).key()],
                ],
            )]),
            ..Customisation::default()
        };
        customisation.add_to_tab(DashboardTab::Listen, &CustomKey::Section(SectionId::Sound));
        let shown = shown_layout(two_column_layout(), Some(&customisation), false);
        let listen = tab_in(&shown, DashboardTab::Listen);
        assert_eq!(
            column_ids(&listen),
            [
                vec![SectionId::MainZone, SectionId::Sound],
                vec![SectionId::SoundDetails]
            ]
        );
    }

    /// Taking off the only part left to show is refused, as hiding it would be.
    #[test]
    fn the_last_copy_left_cannot_be_removed() {
        let sound = CustomKey::Section(SectionId::Sound);
        let mut customisation = adding(DashboardTab::Listen, std::slice::from_ref(&sound));
        customisation.hide(&sound);
        customisation.hide(&CustomKey::Section(SectionId::MainZone));
        assert!(!can_remove_copy(
            &two_column_layout(),
            Some(&customisation),
            DashboardTab::Listen,
            &sound
        ));
        customisation.show(&CustomKey::Section(SectionId::MainZone));
        assert!(can_remove_copy(
            &two_column_layout(),
            Some(&customisation),
            DashboardTab::Listen,
            &sound
        ));
    }

    /// A tab whose own parts are hidden but that holds a copy is still on screen.
    #[test]
    fn a_tab_holding_a_copy_is_not_taken_off() {
        let sound = CustomKey::Section(SectionId::Sound);
        let mut customisation = adding(DashboardTab::Listen, std::slice::from_ref(&sound));
        customisation.hide(&CustomKey::Section(SectionId::MainZone));
        let listen = tab_in(&two_column_layout(), DashboardTab::Listen);
        assert!(!hides_tab(Some(&customisation), &listen));
    }

    /// The grouped "Now playing" parts became sub-sections: what was stored
    /// under their old keys keeps working.
    #[test]
    fn the_old_now_playing_keys_are_taken_over() {
        let mut customisation = Customisation::default();
        customisation.hidden.insert("item.playback".to_owned());
        customisation.order.insert(
            "section.now_playing".to_owned(),
            vec![
                "item.library".to_owned(),
                "item.now_playing_info".to_owned(),
            ],
        );
        let renamed = customisation.with_current_keys();
        assert!(renamed.hidden.contains("section.playback"));
        assert!(!renamed.hidden.contains("item.playback"));
        assert_eq!(
            renamed.order["section.now_playing"],
            ["item.library", "section.track_details"]
        );
    }
}
