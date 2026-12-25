//! The user's order of tabs, cards, rows and chips, per receiver model: each
//! part stays in its container; a part the receiver adds later appears after its usual
//! predecessor.

use std::collections::HashSet;

use super::customisation::{Customisation, parts_inside, visible_layout};
use super::dashboard::DashboardTab;
use super::device::DeviceModel;
use super::layout::{
    CustomKey, LEFT_COLUMN, Section, SectionId, TabLayout, is_chip, own_rows, parent_card,
    spans_columns,
};
use super::player_header::HeaderStrip;

/// The container key of the tab bar in `Customisation::order`.
pub const TAB_BAR_KEY: &str = "tabs";

/// A move by menu: one place towards the start or the end of the container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Earlier,
    Later,
}

/// What a part moves within: the tab bar, a tab's columns of cards, or a card's rows, chips and
/// sub-sections.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Container {
    TabBar,
    Tab(DashboardTab),
    Section(SectionId),
}

/// The slot a dragged part is dropped into; `column` matters for cards only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub container: Container,
    pub column: usize,
    pub index: usize,
}

/// The tab on screen and the strip above it, whose parts no move works on.
#[derive(Clone, Copy, Debug)]
pub struct ShownTab {
    pub tab: DashboardTab,
    pub strip: HeaderStrip,
}

/// Only for the tests of the classic layout: a caller that forgot the strip would move parts past
/// rows nobody sees.
#[cfg(test)]
impl From<DashboardTab> for ShownTab {
    fn from(tab: DashboardTab) -> Self {
        Self {
            tab,
            strip: HeaderStrip::Absent,
        }
    }
}

/// The container of `key` as drawn on the `shown` tab (a collected card is on Home and on its own
/// tab); Home's own tab key has none, it never moves.
pub fn container_of(
    layout: &[TabLayout],
    shown: DashboardTab,
    key: &CustomKey,
) -> Option<Container> {
    if let CustomKey::Tab(tab) = key {
        return (*tab != DashboardTab::Home).then_some(Container::TabBar);
    }
    let tab = layout.iter().find(|tab| tab.tab == shown)?;
    tab.columns.iter().flatten().find_map(|card| {
        if *key == CustomKey::Section(card.id) {
            return (!spans_columns(card.id)).then_some(Container::Tab(tab.tab));
        }
        parent_section(card, key).map(Container::Section)
    })
}

/// Where `key` sits as drawn on the `shown` tab: its container, column and index there.
pub fn slot_of(
    layout: &[TabLayout],
    shown: DashboardTab,
    key: &CustomKey,
) -> Option<(Container, usize, usize)> {
    let container = container_of(layout, shown, key)?;
    members(layout, shown, container)
        .iter()
        .enumerate()
        .find_map(|(column, parts)| {
            let index = parts.iter().position(|part| part == key)?;
            Some((container, column, index))
        })
}

/// Whether a part dragged as `dragged` may be dropped beside `over`: same container and same
/// kind, as for a menu move, or a sub-section leaving its card or going back into it.
pub fn accepts(
    model: &DeviceModel,
    layout: &[TabLayout],
    shown: DashboardTab,
    dragged: &CustomKey,
    over: &CustomKey,
) -> bool {
    let from = container_of(layout, shown, dragged);
    let to = container_of(layout, shown, over);
    let same = from.is_some() && from == to && kind(model, dragged) == kind(model, over);
    same || crosses(shown, dragged, over, from, to)
}

/// A sub-section may leave its card for a slot beside another card, and a detached one may go
/// back between the sub-sections of its own card (rows are ordered apart from sub-sections, so a
/// slot between rows would not be where it lands).
fn crosses(
    shown: DashboardTab,
    dragged: &CustomKey,
    over: &CustomKey,
    from: Option<Container>,
    to: Option<Container>,
) -> bool {
    let tab = Some(Container::Tab(shown));
    let over_own_card = matches!(over, CustomKey::Section(card) if belongs_to(dragged, *card));
    let leaves = matches!(from, Some(Container::Section(card)) if belongs_to(dragged, card));
    let into_own_card = matches!(to, Some(Container::Section(card)) if belongs_to(dragged, card));
    let between_sub_sections = matches!(over, CustomKey::Section(_));
    let detaches = leaves && to == tab && !over_own_card;
    let returns = from == tab && into_own_card && between_sub_sections;
    detaches || returns
}

/// Whether a part dragged as `dragged` may be dropped into an empty column of the `shown` tab:
/// a card, or a sub-section of a card there.
pub fn accepts_column(
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    dragged: &CustomKey,
) -> bool {
    let shown = shown.into();
    let screen = Screen::of(layout, None, shown, false);
    match slot_of(layout, shown.tab, dragged) {
        Some((Container::Tab(_), column, _)) => {
            card_can_leave(layout, shown.tab, column, |card| screen.shows(card))
        }
        Some((Container::Section(card), _, _)) => belongs_to(dragged, card),
        _ => false,
    }
}

/// Whether `move_part` would change anything.
pub fn can_move(
    customisation: Option<&Customisation>,
    model: &DeviceModel,
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    key: &CustomKey,
    step: Step,
    skip_hidden: bool,
) -> bool {
    let shown = shown.into();
    if spans_on(layout, shown.tab, key) {
        return line_target(customisation, shown.tab, step).is_some();
    }
    let screen = Screen::of(layout, customisation, shown, skip_hidden);
    moved_columns(model, layout, shown.tab, key, step, &screen).is_some()
}

/// Whether `key` is a part spanning both columns on the `shown` tab (the signal line), or a row
/// inside it: such a part moves between above and below the cards, not among them.
pub fn spans_on(layout: &[TabLayout], shown: DashboardTab, key: &CustomKey) -> bool {
    let Some(tab) = layout.iter().find(|tab| tab.tab == shown) else {
        return false;
    };
    tab.columns
        .iter()
        .flatten()
        .filter(|card| spans_columns(card.id))
        .any(|card| *key == CustomKey::Section(card.id) || parent_section(card, key).is_some())
}

/// Where a step puts the signal line of `shown`: below the cards for `Later`, above for
/// `Earlier`; `None` when it stands there already.
fn line_target(
    customisation: Option<&Customisation>,
    shown: DashboardTab,
    step: Step,
) -> Option<bool> {
    let below = customisation.is_some_and(|customisation| customisation.line_below(shown));
    let wanted = step == Step::Later;
    (wanted != below).then_some(wanted)
}

/// Moves `key` just past its nearest neighbour of the same kind (row, chip, sub-section, card, tab);
/// with `skip_hidden` (outside Customise), neighbours without a place of their own on screen are
/// passed over so the move shows, as the parts of the strip above the tabs always are. `layout` is
/// the ordered layout with Home and nothing hidden. Stores the container's full order.
pub fn move_part(
    customisation: &mut Customisation,
    model: &DeviceModel,
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    key: &CustomKey,
    step: Step,
    skip_hidden: bool,
) -> bool {
    let shown = shown.into();
    if spans_on(layout, shown.tab, key) {
        return line_target(Some(customisation), shown.tab, step)
            .is_some_and(|below| customisation.set_line_below(shown.tab, below));
    }
    let screen = Screen::of(layout, Some(customisation), shown, skip_hidden);
    let Some((container, columns)) = moved_columns(model, layout, shown.tab, key, step, &screen)
    else {
        return false;
    };
    store(customisation, container, &columns)
}

/// Whether `key` can go to the other column on the `shown` tab: a card (not the signal line)
/// whose leaving keeps the left column filled, or a direct sub-section of a card. With
/// `skip_hidden`, hidden cards do not count as filling the left column.
pub fn can_change_column(
    customisation: Option<&Customisation>,
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    key: &CustomKey,
    skip_hidden: bool,
) -> bool {
    let shown = shown.into();
    let screen = Screen::of(layout, customisation, shown, skip_hidden);
    match slot_of(layout, shown.tab, key) {
        Some((Container::Tab(_), column, _)) => {
            card_can_leave(layout, shown.tab, column, |card| screen.shows(card))
        }
        Some((Container::Section(parent), _, _)) => belongs_to(key, parent),
        _ => false,
    }
}

/// The left column is where a tab starts; an empty one beside a filled right one makes no sense.
/// Only cards that `counts` keep it filled (outside Customise, hidden ones do not).
fn card_can_leave(
    layout: &[TabLayout],
    shown: DashboardTab,
    column: usize,
    counts: impl Fn(&CustomKey) -> bool,
) -> bool {
    let columns = members(layout, shown, Container::Tab(shown));
    let filling = columns[LEFT_COLUMN]
        .iter()
        .filter(|card| counts(card))
        .count();
    let leaves_left_empty = column == LEFT_COLUMN && filling <= 1;
    columns.len() > 1 && !leaves_left_empty
}

fn belongs_to(key: &CustomKey, card: SectionId) -> bool {
    matches!(key, CustomKey::Section(id) if parent_card(*id) == Some(card))
}

fn other_column(column: usize) -> usize {
    if column == LEFT_COLUMN {
        LEFT_COLUMN + 1
    } else {
        LEFT_COLUMN
    }
}

/// Sends a card or a detached sub-section to the end of the other column; a sub-section inside
/// its card leaves it for the end of the column beside its card.
pub fn to_other_column(
    customisation: &mut Customisation,
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    key: &CustomKey,
    skip_hidden: bool,
) -> bool {
    let shown = shown.into();
    if !can_change_column(Some(customisation), layout, shown, key, skip_hidden) {
        return false;
    }
    let tab = Container::Tab(shown.tab);
    let mut columns = members(layout, shown.tab, tab);
    let from = match slot_of(layout, shown.tab, key) {
        Some((Container::Tab(_), column, index)) => {
            columns[column].remove(index);
            Some(column)
        }
        Some((Container::Section(card), _, _)) => {
            let card = CustomKey::Section(card);
            columns.iter().position(|column| column.contains(&card))
        }
        _ => None,
    };
    let Some(from) = from else {
        return false;
    };
    columns[other_column(from)].push(key.clone());
    store(customisation, tab, &columns)
}

/// Whether `key` is a sub-section the user took out of its card on the `shown` tab; one standing
/// apart only because two columns spread the tab is not.
pub fn is_detached(
    customisation: Option<&Customisation>,
    layout: &[TabLayout],
    shown: DashboardTab,
    key: &CustomKey,
) -> bool {
    let is_subsection = matches!(key, CustomKey::Section(id) if parent_card(*id).is_some());
    let stored = customisation
        .and_then(|customisation| customisation.columns.get(&CustomKey::Tab(shown).key()))
        .is_some_and(|columns| columns.iter().flatten().any(|stored| *stored == key.key()));
    is_subsection && stored && container_of(layout, shown, key) == Some(Container::Tab(shown))
}

/// Puts a detached sub-section back into its card, at its usual place there.
pub fn back_into_card(
    customisation: &mut Customisation,
    shown: DashboardTab,
    key: &CustomKey,
) -> bool {
    let Some(columns) = customisation.columns.get_mut(&CustomKey::Tab(shown).key()) else {
        return false;
    };
    let text = key.key();
    let before: usize = columns.iter().map(Vec::len).sum();
    for column in columns.iter_mut() {
        column.retain(|stored| *stored != text);
    }
    columns.iter().map(Vec::len).sum::<usize>() != before
}

/// A sub-section dropped between cards leaves its card; a detached one dropped into its own card
/// goes back there at the slot. Every other drop across containers is refused.
fn place_across(
    customisation: &mut Customisation,
    layout: &[TabLayout],
    shown: DashboardTab,
    key: &CustomKey,
    from: Container,
    target: &Placement,
) -> bool {
    let detaches = matches!(from, Container::Section(card) if belongs_to(key, card))
        && target.container == Container::Tab(shown);
    if detaches {
        let mut columns = members(layout, shown, target.container);
        let last = columns.len().saturating_sub(1);
        let column = &mut columns[target.column.min(last)];
        column.insert(target.index.min(column.len()), key.clone());
        return store(customisation, target.container, &columns);
    }
    let Container::Section(card) = target.container else {
        return false;
    };
    let returns = from == Container::Tab(shown) && belongs_to(key, card);
    if !returns {
        return false;
    }
    let mut parts = members(layout, shown, target.container)
        .into_iter()
        .next()
        .unwrap_or_default();
    parts.insert(target.index.min(parts.len()), key.clone());
    let reordered = store(customisation, target.container, &[parts]);
    back_into_card(customisation, shown, key) || reordered
}

/// Puts `key` into the slot `target` of its own container, counted as drawn before the move;
/// across containers only a sub-section leaving its card or going back into it is taken.
pub fn place_part(
    customisation: &mut Customisation,
    layout: &[TabLayout],
    shown: impl Into<ShownTab>,
    key: &CustomKey,
    target: &Placement,
) -> bool {
    let shown = shown.into();
    let Some(container) = container_of(layout, shown.tab, key) else {
        return false;
    };
    if container != target.container {
        return place_across(customisation, layout, shown.tab, key, container, target);
    }
    let Some((_, from_column, from_index)) = slot_of(layout, shown.tab, key) else {
        return false;
    };
    let screen = Screen::of(layout, Some(customisation), shown, false);
    let before = members(layout, shown.tab, container);
    let mut columns = before.clone();
    columns[from_column].remove(from_index);
    let last = columns.len().saturating_sub(1);
    let to_column = target.column.min(last);
    // A tab starts in its left column; an empty right one gets a drop area in the edit mode.
    let empties_left = from_column == LEFT_COLUMN && screen.is_empty(&columns[LEFT_COLUMN]);
    if to_column != from_column && empties_left {
        return false;
    }
    // Taking the part out shifts the later slots of its own column by one.
    let shifted = to_column == from_column && from_index < target.index;
    let index = target.index - usize::from(shifted);
    let Some(column) = columns.get_mut(to_column) else {
        return false;
    };
    column.insert(index.min(column.len()), key.clone());
    // A drop on its own place, also past parts of the strip alone, changes nothing on screen and
    // must not store another order.
    let on_screen = |columns: &[Vec<CustomKey>]| -> Vec<Vec<CustomKey>> {
        let shown_in = |column: &Vec<CustomKey>| {
            let parts = column.iter().filter(|part| screen.shows(part));
            parts.cloned().collect()
        };
        columns.iter().map(shown_in).collect()
    };
    if on_screen(&columns) == on_screen(&before) {
        return false;
    }
    store(customisation, container, &columns)
}

/// The kinds that pass each other in a move: a row never swaps with a chip, so the chips of a
/// card stay one group.
#[derive(PartialEq, Eq)]
enum Kind {
    Row,
    Chip,
    Section,
    Tab,
}

fn kind(model: &DeviceModel, key: &CustomKey) -> Kind {
    match key {
        CustomKey::Tab(_) => Kind::Tab,
        CustomKey::Section(_) => Kind::Section,
        CustomKey::Item(item) if is_chip(model, item) => Kind::Chip,
        CustomKey::Item(_) => Kind::Row,
    }
}

/// The container of `key` and its columns after the move, or `None` when there is nowhere to go.
fn moved_columns(
    model: &DeviceModel,
    layout: &[TabLayout],
    shown: DashboardTab,
    key: &CustomKey,
    step: Step,
    screen: &Screen,
) -> Option<(Container, Vec<Vec<CustomKey>>)> {
    if !screen.shows(key) {
        return None;
    }
    let container = container_of(layout, shown, key)?;
    let mut columns = members(layout, shown, container);
    let (column_index, index) = columns.iter().enumerate().find_map(|(column, parts)| {
        let index = parts.iter().position(|part| part == key)?;
        Some((column, index))
    })?;
    let own_kind = kind(model, key);
    let passes = |part: &CustomKey| kind(model, part) == own_kind && screen.shows(part);
    let column = &columns[column_index];
    let neighbour = match step {
        Step::Earlier => (0..index).rev().find(|&other| passes(&column[other])),
        Step::Later => (index + 1..column.len()).find(|&other| passes(&column[other])),
    };
    let Some(neighbour) = neighbour else {
        let stays = |part: &&CustomKey| *part != key && screen.shows(part);
        if columns[column_index].iter().find(stays).is_none() {
            return None;
        }
        return into_next_column(container, columns, column_index, index, step, screen);
    };
    // Taken out and put beside the neighbour: parts of other kinds and hidden parts keep their
    // places, and the chips of a card end up together.
    let part = columns[column_index].remove(index);
    columns[column_index].insert(neighbour, part);
    Some((container, columns))
}

/// At a column's edge a card continues into the neighbouring column (stacked on a narrow window
/// they read as one); the caller makes sure its own column keeps a card on screen.
fn into_next_column(
    container: Container,
    mut columns: Vec<Vec<CustomKey>>,
    column_index: usize,
    index: usize,
    step: Step,
    screen: &Screen,
) -> Option<(Container, Vec<Vec<CustomKey>>)> {
    let target = match step {
        Step::Earlier => column_index.checked_sub(1)?,
        Step::Later => column_index + 1,
    };
    // An empty column is not drawn outside the edit mode; "To the other column" fills it.
    let is_drawn = |column: &Vec<CustomKey>| !screen.is_empty(column);
    if !columns.get(target).is_some_and(is_drawn) {
        return None;
    }
    let part = columns[column_index].remove(index);
    match step {
        Step::Earlier => columns[target].push(part),
        Step::Later => columns[target].insert(0, part),
    }
    Some((container, columns))
}

/// The parts of `container` as drawn on the `shown` tab, by column.
fn members(layout: &[TabLayout], shown: DashboardTab, container: Container) -> Vec<Vec<CustomKey>> {
    match container {
        Container::TabBar => vec![
            layout
                .iter()
                .filter(|tab| tab.tab != DashboardTab::Home)
                .map(|tab| CustomKey::Tab(tab.tab))
                .collect(),
        ],
        Container::Tab(tab) => layout
            .iter()
            .find(|candidate| candidate.tab == tab)
            .map(|tab| {
                tab.columns
                    .iter()
                    .map(|column| {
                        column
                            .iter()
                            .filter(|card| !spans_columns(card.id))
                            .map(|card| CustomKey::Section(card.id))
                            .collect()
                    })
                    .collect()
            })
            .unwrap_or_default(),
        Container::Section(id) => layout
            .iter()
            .filter(|tab| tab.tab == shown)
            .flat_map(|tab| tab.columns.iter().flatten())
            .find_map(|card| section_within(card, id))
            .map(|section| {
                let items = section.items.iter().cloned().map(CustomKey::Item);
                let subsections = section
                    .subsections
                    .iter()
                    .map(|subsection| CustomKey::Section(subsection.id));
                vec![items.chain(subsections).collect()]
            })
            .unwrap_or_default(),
    }
}

/// Stores `columns` as the container's order; stored parts the receiver does not show now keep
/// their place for when they return. Returns whether anything changed.
fn store(
    customisation: &mut Customisation,
    container: Container,
    columns: &[Vec<CustomKey>],
) -> bool {
    let texts: Vec<Vec<String>> = columns
        .iter()
        .map(|column| column.iter().map(CustomKey::key).collect())
        .collect();
    match container {
        Container::TabBar => store_list(customisation, TAB_BAR_KEY.to_owned(), &texts[0]),
        Container::Section(id) => {
            store_list(customisation, CustomKey::Section(id).key(), &texts[0])
        }
        Container::Tab(tab) => {
            let tab_key = CustomKey::Tab(tab).key();
            let before = customisation
                .columns
                .get(&tab_key)
                .cloned()
                .unwrap_or_default();
            let merged: Vec<Vec<String>> = texts
                .iter()
                .enumerate()
                .map(|(index, column)| {
                    let stale = before.get(index).map_or(&[][..], Vec::as_slice);
                    with_stale(column, stale, &texts)
                })
                .collect();
            if before == merged {
                return false;
            }
            customisation.columns.insert(tab_key, merged);
            true
        }
    }
}

fn store_list(customisation: &mut Customisation, container: String, present: &[String]) -> bool {
    let before = customisation
        .order
        .get(&container)
        .cloned()
        .unwrap_or_default();
    let merged = with_stale(present, &before, std::slice::from_ref(&present.to_vec()));
    if before == merged {
        return false;
    }
    customisation.order.insert(container, merged);
    true
}

/// `present` with every key of `before` that is not shown anywhere in `shown` put back after its
/// stored predecessor.
fn with_stale(present: &[String], before: &[String], shown: &[Vec<String>]) -> Vec<String> {
    let is_shown = |key: &String| shown.iter().flatten().any(|other| other == key);
    let mut merged = present.to_vec();
    for (index, key) in before.iter().enumerate() {
        if is_shown(key) || merged.contains(key) {
            continue;
        }
        let after = before[..index]
            .iter()
            .rev()
            .find_map(|predecessor| merged.iter().position(|placed| placed == predecessor))
            .map_or(0, |position| position + 1);
        merged.insert(after, key.clone());
    }
    merged
}

/// Which parts a move on the shown tab can pass.
struct Screen {
    /// With a place of their own on screen; everything in the tabs where hidden parts count too.
    shown: HashSet<String>,
    /// In the tabs, hidden or not: the others stand in the strip above them.
    in_tabs: HashSet<String>,
}

impl Screen {
    fn of(
        layout: &[TabLayout],
        customisation: Option<&Customisation>,
        shown: ShownTab,
        skip_hidden: bool,
    ) -> Self {
        let in_tabs = keys_in_tabs(layout, shown);
        let shown = if skip_hidden {
            visible_keys(layout, customisation, shown)
        } else {
            in_tabs.clone()
        };
        Self { shown, in_tabs }
    }

    fn shows(&self, part: &CustomKey) -> bool {
        self.shown.contains(&part.key())
    }

    /// Whether `column` holds nothing but parts of the strip.
    fn is_empty(&self, column: &[CustomKey]) -> bool {
        !column.iter().any(|part| self.in_tabs.contains(&part.key()))
    }
}

/// Every key on the `shown` tab and every tab, hidden ones included, without the strip's parts.
fn keys_in_tabs(layout: &[TabLayout], shown: ShownTab) -> HashSet<String> {
    let mut keys = HashSet::new();
    for tab in shown.strip.without_parts(layout.to_vec()) {
        keys.insert(CustomKey::Tab(tab.tab).key());
        if tab.tab != shown.tab {
            continue;
        }
        for card in tab.columns.iter().flatten() {
            keys.insert(section_key(card));
            keys.extend(parts_inside(card).iter().map(CustomKey::key));
        }
    }
    keys
}

/// The keys with a place of their own on the `shown` tab outside Customise, and every visible
/// tab. Keys are global and copies show parts hidden at their origin, so only the shown tab
/// tells what a move there passes over; Home shows whatever is hidden elsewhere.
fn visible_keys(
    layout: &[TabLayout],
    customisation: Option<&Customisation>,
    shown: ShownTab,
) -> HashSet<String> {
    let (home, receiver_tabs): (Vec<TabLayout>, Vec<TabLayout>) = layout
        .iter()
        .cloned()
        .partition(|tab| tab.tab == DashboardTab::Home);
    let mut keys = HashSet::new();
    let visible = visible_layout(receiver_tabs, customisation);
    let tabs = home.into_iter().chain(visible).collect();
    for tab in shown.strip.without_parts(tabs) {
        keys.insert(CustomKey::Tab(tab.tab).key());
        if tab.tab != shown.tab {
            continue;
        }
        for card in tab.columns.iter().flatten() {
            insert_drawn(card, &mut keys);
        }
    }
    keys
}

fn insert_drawn(section: &Section, keys: &mut HashSet<String>) {
    keys.insert(section_key(section));
    keys.extend(own_rows(&section.items).map(|item| CustomKey::Item(item.clone()).key()));
    for subsection in &section.subsections {
        insert_drawn(subsection, keys);
    }
}

/// The section holding `key` as an item or a sub-section, inside `section`.
fn parent_section(section: &Section, key: &CustomKey) -> Option<SectionId> {
    let holds = match key {
        CustomKey::Item(item) => section.items.contains(item),
        CustomKey::Section(id) => section
            .subsections
            .iter()
            .any(|subsection| subsection.id == *id),
        CustomKey::Tab(_) => false,
    };
    if holds {
        return Some(section.id);
    }
    section
        .subsections
        .iter()
        .find_map(|subsection| parent_section(subsection, key))
}

/// `section` or the sub-section `id` inside it.
pub fn section_within(section: &Section, id: SectionId) -> Option<&Section> {
    if section.id == id {
        return Some(section);
    }
    section
        .subsections
        .iter()
        .find_map(|subsection| section_within(subsection, id))
}

/// `layout` in the user's order; without a stored order it is unchanged.
pub fn ordered_layout(
    layout: Vec<TabLayout>,
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let Some(customisation) = customisation else {
        return layout;
    };
    let tabs: Vec<TabLayout> = layout
        .into_iter()
        .map(|tab| ordered_tab(tab, customisation))
        .collect();
    placed(&tabs, stored(customisation, TAB_BAR_KEY), |tab| {
        CustomKey::Tab(tab.tab).key()
    })
}

fn stored<'a>(customisation: &'a Customisation, container: &str) -> &'a [String] {
    customisation
        .order
        .get(container)
        .map_or(&[], Vec::as_slice)
}

fn section_key(section: &Section) -> String {
    CustomKey::Section(section.id).key()
}

fn ordered_tab(tab: TabLayout, customisation: &Customisation) -> TabLayout {
    let columns = tab
        .columns
        .into_iter()
        .map(|column| {
            column
                .into_iter()
                .map(|section| ordered_section(section, customisation))
                .collect()
        })
        .collect();
    let stored_columns = customisation
        .columns
        .get(&CustomKey::Tab(tab.tab).key())
        .map_or(&[][..], Vec::as_slice);
    TabLayout {
        tab: tab.tab,
        columns: ordered_columns(columns, stored_columns),
    }
}

/// Every sub-section named in `stored` leaves its card and stands as a card of its own, placed
/// by `stored` like the other cards; a card left with nothing to show is dropped. Run per tab
/// after Home is built, so detaching on one tab leaves the others as they are.
pub fn detached_tab(tab: TabLayout, stored: &[Vec<String>]) -> TabLayout {
    let wanted: HashSet<&str> = stored.iter().flatten().map(String::as_str).collect();
    if wanted.is_empty() {
        return tab;
    }
    let columns = tab
        .columns
        .into_iter()
        .map(|column| {
            column
                .into_iter()
                .flat_map(|mut card| {
                    let (detached, kept): (Vec<Section>, Vec<Section>) = card
                        .subsections
                        .into_iter()
                        .partition(|subsection| wanted.contains(section_key(subsection).as_str()));
                    card.subsections = kept;
                    std::iter::once(card)
                        .filter(Section::has_content)
                        .chain(detached)
                })
                .collect()
        })
        .collect();
    TabLayout {
        tab: tab.tab,
        columns: ordered_columns(columns, stored),
    }
}

/// A stored card goes to its stored column (a stale index to the last one); every other card
/// stays in its usual column.
pub fn ordered_columns(columns: Vec<Vec<Section>>, stored: &[Vec<String>]) -> Vec<Vec<Section>> {
    if stored.is_empty() || columns.is_empty() {
        return columns;
    }
    let last = columns.len() - 1;
    let stored_column = |key: &str| {
        stored
            .iter()
            .position(|column| column.iter().any(|stored_key| stored_key == key))
            .map(|index| index.min(last))
    };
    let stored_in = |index: usize| -> Vec<String> {
        if index < last {
            return stored.get(index).cloned().unwrap_or_default();
        }
        stored.iter().skip(last).flatten().cloned().collect()
    };
    let usual: Vec<(usize, Section)> = columns
        .into_iter()
        .enumerate()
        .flat_map(|(index, column)| column.into_iter().map(move |card| (index, card)))
        .collect();
    (0..=last)
        .map(|index| {
            let present: Vec<Section> = usual
                .iter()
                .filter(|(usual_index, card)| {
                    stored_column(&section_key(card)).unwrap_or(*usual_index) == index
                })
                .map(|(_, card)| card.clone())
                .collect();
            placed(&present, &stored_in(index), section_key)
        })
        .collect()
}

fn ordered_section(section: Section, customisation: &Customisation) -> Section {
    let order = stored(customisation, &section_key(&section));
    let items = placed(&section.items, order, |item| {
        CustomKey::Item(item.clone()).key()
    });
    let subsections: Vec<Section> = section
        .subsections
        .into_iter()
        .map(|subsection| ordered_section(subsection, customisation))
        .collect();
    Section {
        id: section.id,
        items,
        subsections: placed(&subsections, order, section_key),
    }
}

/// `present` in the stored order: stored keys that are present first, in stored order; every
/// other present part right after its nearest usual predecessor already placed, else first.
pub fn placed<T: Clone>(present: &[T], stored: &[String], key: impl Fn(&T) -> String) -> Vec<T> {
    let keys: Vec<String> = present.iter().map(key).collect();
    let mut placed_indices: Vec<usize> = Vec::new();
    for stored_key in stored {
        let found = keys
            .iter()
            .position(|present_key| present_key == stored_key);
        if let Some(index) = found.filter(|index| !placed_indices.contains(index)) {
            placed_indices.push(index);
        }
    }
    for index in 0..present.len() {
        if placed_indices.contains(&index) {
            continue;
        }
        let after_predecessor = (0..index)
            .rev()
            .find_map(|predecessor| {
                placed_indices
                    .iter()
                    .position(|&placed| placed == predecessor)
            })
            .map_or(0, |position| position + 1);
        placed_indices.insert(after_predecessor, index);
    }
    placed_indices
        .into_iter()
        .map(|index| present[index].clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use denon_core::Zone;

    use super::*;
    use crate::model::dashboard::DashboardTab;
    use crate::model::layout::{CustomKey, ItemId, Section, SectionId};

    fn section(id: SectionId, items: Vec<ItemId>) -> Section {
        Section {
            id,
            items,
            subsections: Vec::new(),
        }
    }

    fn layout() -> Vec<TabLayout> {
        vec![
            TabLayout {
                tab: DashboardTab::Listen,
                columns: vec![
                    vec![
                        section(SectionId::MainZone, vec![ItemId::Volume(Zone::Main)]),
                        section(SectionId::ListenSound, vec![ItemId::ListenSoundMode]),
                    ],
                    vec![section(SectionId::NowPlaying, vec![ItemId::Library])],
                ],
            },
            TabLayout {
                tab: DashboardTab::Sound,
                columns: vec![vec![section(
                    SectionId::Sound,
                    vec![ItemId::SoundMode, ItemId::ToneControl, ItemId::Lfe],
                )]],
            },
            TabLayout {
                tab: DashboardTab::Device,
                columns: vec![vec![section(SectionId::Device, vec![ItemId::EcoChip])]],
            },
        ]
    }

    fn keys(items: &[&ItemId]) -> Vec<String> {
        items
            .iter()
            .map(|item| CustomKey::Item((*item).clone()).key())
            .collect()
    }

    fn ordering(order: &[(&str, Vec<String>)]) -> Customisation {
        Customisation {
            order: order
                .iter()
                .map(|(container, keys)| ((*container).to_owned(), keys.clone()))
                .collect(),
            ..Customisation::default()
        }
    }

    fn with_columns(tab: &str, columns: Vec<Vec<&str>>) -> Customisation {
        let columns = columns
            .into_iter()
            .map(|column| column.into_iter().map(str::to_owned).collect())
            .collect();
        Customisation {
            columns: BTreeMap::from([(tab.to_owned(), columns)]),
            ..Customisation::default()
        }
    }

    fn tabs(layout: &[TabLayout]) -> Vec<DashboardTab> {
        layout.iter().map(|tab| tab.tab).collect()
    }

    fn cards(tab: &TabLayout) -> Vec<Vec<SectionId>> {
        tab.columns
            .iter()
            .map(|column| column.iter().map(|card| card.id).collect())
            .collect()
    }

    fn letters(present: &[&str], stored: &[&str]) -> Vec<String> {
        let present: Vec<String> = present.iter().map(|text| (*text).to_owned()).collect();
        let stored: Vec<String> = stored.iter().map(|text| (*text).to_owned()).collect();
        placed(&present, &stored, Clone::clone)
    }

    #[test]
    fn no_stored_order_keeps_the_layout() {
        assert_eq!(ordered_layout(layout(), None), layout());
        let empty = Customisation::default();
        assert_eq!(ordered_layout(layout(), Some(&empty)), layout());
    }

    #[test]
    fn a_stored_row_order_sorts_a_card() {
        let customisation =
            ordering(&[("section.sound", keys(&[&ItemId::Lfe, &ItemId::SoundMode]))]);
        let ordered = ordered_layout(layout(), Some(&customisation));
        assert_eq!(
            ordered[1].columns[0][0].items,
            [ItemId::Lfe, ItemId::SoundMode, ItemId::ToneControl]
        );
    }

    #[test]
    fn a_stored_tab_order_sorts_the_tabs() {
        let customisation = ordering(&[(
            TAB_BAR_KEY,
            vec!["tab.sound".to_owned(), "tab.listen".to_owned()],
        )]);
        let ordered = ordered_layout(layout(), Some(&customisation));
        assert_eq!(
            tabs(&ordered),
            [
                DashboardTab::Sound,
                DashboardTab::Device,
                DashboardTab::Listen
            ]
        );
    }

    /// The sound details change with the sound mode: a new one follows its usual predecessor.
    #[test]
    fn a_new_row_lands_after_its_usual_predecessor() {
        assert_eq!(letters(&["a", "b", "c"], &["b", "a"]), ["b", "c", "a"]);
        assert_eq!(letters(&["a", "x", "b"], &["b", "a"]), ["b", "a", "x"]);
        assert_eq!(letters(&["x", "a", "b"], &["b", "a"]), ["x", "b", "a"]);
    }

    #[test]
    fn a_missing_row_keeps_its_place_when_it_returns() {
        assert_eq!(letters(&["a", "b"], &["c", "a", "b"]), ["a", "b"]);
        assert_eq!(letters(&["a", "b", "c"], &["c", "a", "b"]), ["c", "a", "b"]);
    }

    #[test]
    fn a_card_stored_in_the_other_column_is_drawn_there() {
        let customisation = with_columns(
            "tab.listen",
            vec![
                vec!["section.main_zone"],
                vec!["section.listen_sound", "section.now_playing"],
            ],
        );
        let ordered = ordered_layout(layout(), Some(&customisation));
        assert_eq!(
            cards(&ordered[0]),
            [
                vec![SectionId::MainZone],
                vec![SectionId::ListenSound, SectionId::NowPlaying]
            ]
        );
    }

    #[test]
    fn a_stale_column_index_goes_to_the_last_column() {
        let customisation = with_columns(
            "tab.listen",
            vec![
                vec!["section.main_zone"],
                vec![],
                vec!["section.listen_sound"],
            ],
        );
        let ordered = ordered_layout(layout(), Some(&customisation));
        assert_eq!(
            cards(&ordered[0]),
            [
                vec![SectionId::MainZone],
                vec![SectionId::ListenSound, SectionId::NowPlaying]
            ]
        );
    }

    #[test]
    fn a_stored_zone2_tab_does_not_disturb_the_others() {
        let customisation = ordering(&[(
            TAB_BAR_KEY,
            vec![
                "tab.device".to_owned(),
                "tab.zone2".to_owned(),
                "tab.listen".to_owned(),
            ],
        )]);
        let ordered = ordered_layout(layout(), Some(&customisation));
        assert_eq!(
            tabs(&ordered),
            [
                DashboardTab::Device,
                DashboardTab::Listen,
                DashboardTab::Sound
            ]
        );
    }

    fn test_model() -> DeviceModel {
        use denon_core::{ConnectionState, ReceiverState, Snapshot};
        DeviceModel::from_snapshot(
            "Test",
            Snapshot {
                connection: ConnectionState::Online,
                state: ReceiverState::default(),
                capabilities: None,
                speaker_map_expected: false,
                hdmi_read: Default::default(),
                dirac_slot_awaited: false,
            },
        )
    }

    fn chip() -> ItemId {
        ItemId::SignalChip(crate::model::layout::SignalValue::InputFormat)
    }

    /// Rows and chips mixed in one card: Sound mode, Eco, Tone control, Input format.
    fn mixed() -> Vec<TabLayout> {
        let mut layout = layout();
        layout[1].columns[0][0].items = vec![
            ItemId::SoundMode,
            ItemId::EcoChip,
            ItemId::ToneControl,
            chip(),
        ];
        layout
    }

    fn moved(
        customisation: &mut Customisation,
        layout: &[TabLayout],
        shown: DashboardTab,
        key: &CustomKey,
        step: Step,
        skip_hidden: bool,
    ) -> bool {
        move_part(
            customisation,
            &test_model(),
            layout,
            shown,
            key,
            step,
            skip_hidden,
        )
    }

    fn sound_items(customisation: &Customisation) -> Vec<ItemId> {
        ordered_layout(mixed(), Some(customisation))[1].columns[0][0]
            .items
            .clone()
    }

    #[test]
    fn a_row_moves_past_the_chips_to_the_previous_row() {
        let mut customisation = Customisation::default();
        let key = CustomKey::Item(ItemId::ToneControl);
        assert!(moved(
            &mut customisation,
            &mixed(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            false
        ));
        assert_eq!(
            sound_items(&customisation),
            [
                ItemId::ToneControl,
                ItemId::SoundMode,
                ItemId::EcoChip,
                chip()
            ]
        );
    }

    #[test]
    fn a_chip_moves_past_the_previous_chip() {
        let mut customisation = Customisation::default();
        let key = CustomKey::Item(chip());
        assert!(moved(
            &mut customisation,
            &mixed(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            false
        ));
        assert_eq!(
            sound_items(&customisation),
            [
                ItemId::SoundMode,
                chip(),
                ItemId::EcoChip,
                ItemId::ToneControl
            ]
        );
    }

    #[test]
    fn moving_the_first_row_earlier_changes_nothing() {
        let mut customisation = Customisation::default();
        let key = CustomKey::Item(ItemId::SoundMode);
        let model = test_model();
        assert!(!can_move(
            None,
            &model,
            &mixed(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            false
        ));
        assert!(!moved(
            &mut customisation,
            &mixed(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            false
        ));
        assert!(customisation.order.is_empty());
        assert!(can_move(
            None,
            &model,
            &mixed(),
            DashboardTab::Sound,
            &key,
            Step::Later,
            false
        ));
    }

    #[test]
    fn a_menu_move_skips_a_hidden_neighbour() {
        let mut customisation = Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::ToneControl));
        let key = CustomKey::Item(ItemId::Lfe);
        assert!(moved(
            &mut customisation,
            &layout(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            true
        ));
        assert_eq!(
            ordered_layout(layout(), Some(&customisation))[1].columns[0][0].items,
            [ItemId::Lfe, ItemId::SoundMode, ItemId::ToneControl]
        );
    }

    #[test]
    fn in_edit_mode_a_hidden_neighbour_counts() {
        let mut customisation = Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::ToneControl));
        let key = CustomKey::Item(ItemId::Lfe);
        assert!(moved(
            &mut customisation,
            &layout(),
            DashboardTab::Sound,
            &key,
            Step::Earlier,
            false
        ));
        assert_eq!(
            ordered_layout(layout(), Some(&customisation))[1].columns[0][0].items,
            [ItemId::SoundMode, ItemId::Lfe, ItemId::ToneControl]
        );
    }

    #[test]
    fn a_card_moves_within_its_column() {
        let mut customisation = Customisation::default();
        let key = CustomKey::Section(SectionId::ListenSound);
        assert!(moved(
            &mut customisation,
            &layout(),
            DashboardTab::Listen,
            &key,
            Step::Earlier,
            false
        ));
        assert_eq!(
            cards(&ordered_layout(layout(), Some(&customisation))[0]),
            [
                vec![SectionId::ListenSound, SectionId::MainZone],
                vec![SectionId::NowPlaying]
            ]
        );
        assert!(!moved(
            &mut customisation,
            &layout(),
            DashboardTab::Listen,
            &CustomKey::Section(SectionId::NowPlaying),
            Step::Earlier,
            false
        ));
    }

    #[test]
    fn a_card_on_home_moves_in_the_home_order() {
        let mut customisation = Customisation::default();
        customisation.collect(&CustomKey::Section(SectionId::MainZone));
        customisation.collect(&CustomKey::Section(SectionId::Sound));
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let key = CustomKey::Section(SectionId::Sound);
        assert!(moved(
            &mut customisation,
            &shown,
            DashboardTab::Home,
            &key,
            Step::Earlier,
            false
        ));
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        assert_eq!(
            cards(&shown[0]),
            [vec![SectionId::Sound, SectionId::MainZone], Vec::new()]
        );
        assert_eq!(
            cards(&shown[1])[0],
            [SectionId::MainZone, SectionId::ListenSound]
        );
    }

    #[test]
    fn the_tab_bar_never_moves_home() {
        let mut customisation = Customisation::default();
        customisation.collect(&CustomKey::Section(SectionId::Sound));
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let home = CustomKey::Tab(DashboardTab::Home);
        assert_eq!(container_of(&shown, DashboardTab::Home, &home), None);
        let listen = CustomKey::Tab(DashboardTab::Listen);
        assert!(!moved(
            &mut customisation,
            &shown,
            DashboardTab::Listen,
            &listen,
            Step::Earlier,
            false
        ));
        assert!(moved(
            &mut customisation,
            &shown,
            DashboardTab::Listen,
            &listen,
            Step::Later,
            false
        ));
        assert_eq!(
            tabs(&crate::model::customisation::shown_layout(
                layout(),
                Some(&customisation),
                true
            )),
            [
                DashboardTab::Home,
                DashboardTab::Sound,
                DashboardTab::Listen,
                DashboardTab::Device
            ]
        );
    }

    #[test]
    fn placing_into_another_container_is_refused() {
        let mut customisation = Customisation::default();
        let target = Placement {
            container: Container::Section(SectionId::MainZone),
            column: 0,
            index: 0,
        };
        let key = CustomKey::Item(ItemId::Lfe);
        assert!(!place_part(
            &mut customisation,
            &layout(),
            DashboardTab::Sound,
            &key,
            &target
        ));
        assert!(customisation.is_empty());
    }

    #[test]
    fn placing_a_row_reorders_its_card() {
        let mut customisation = Customisation::default();
        let target = Placement {
            container: Container::Section(SectionId::Sound),
            column: 0,
            index: 0,
        };
        let key = CustomKey::Item(ItemId::Lfe);
        assert!(place_part(
            &mut customisation,
            &layout(),
            DashboardTab::Sound,
            &key,
            &target
        ));
        assert_eq!(
            ordered_layout(layout(), Some(&customisation))[1].columns[0][0].items,
            [ItemId::Lfe, ItemId::SoundMode, ItemId::ToneControl]
        );
    }

    #[test]
    fn placing_a_listen_card_into_the_other_column_stores_it_there() {
        let mut customisation = Customisation::default();
        let target = Placement {
            container: Container::Tab(DashboardTab::Listen),
            column: 1,
            index: 1,
        };
        let key = CustomKey::Section(SectionId::MainZone);
        assert!(place_part(
            &mut customisation,
            &layout(),
            DashboardTab::Listen,
            &key,
            &target
        ));
        assert_eq!(
            cards(&ordered_layout(layout(), Some(&customisation))[0]),
            [
                vec![SectionId::ListenSound],
                vec![SectionId::NowPlaying, SectionId::MainZone]
            ]
        );
    }

    fn with_signal_line() -> Vec<TabLayout> {
        let mut layout = layout();
        layout[0].columns[0].insert(0, section(SectionId::SignalLine, vec![chip()]));
        layout
    }

    /// The signal line spans both Listen columns: it is in no column and no card passes it.
    #[test]
    fn the_signal_line_is_not_passed() {
        let layout = with_signal_line();
        let model = test_model();
        let main_zone = CustomKey::Section(SectionId::MainZone);
        let signal_line = CustomKey::Section(SectionId::SignalLine);
        assert_eq!(
            container_of(&layout, DashboardTab::Listen, &signal_line),
            None
        );
        assert!(!can_move(
            None,
            &model,
            &layout,
            DashboardTab::Listen,
            &main_zone,
            Step::Earlier,
            false
        ));
    }

    /// The signal line goes below the cards and back, across the whole width.
    #[test]
    fn the_signal_line_moves_below_the_cards_and_back() {
        let layout = with_signal_line();
        let model = test_model();
        let line = CustomKey::Section(SectionId::SignalLine);
        let mut customisation = Customisation::default();
        let can = |customisation: &Customisation, step| {
            can_move(
                Some(customisation),
                &model,
                &layout,
                DashboardTab::Listen,
                &line,
                step,
                false,
            )
        };
        assert!(can(&customisation, Step::Later));
        assert!(!can(&customisation, Step::Earlier));
        assert!(move_part(
            &mut customisation,
            &model,
            &layout,
            DashboardTab::Listen,
            &line,
            Step::Later,
            false
        ));
        assert!(customisation.line_below(DashboardTab::Listen));
        assert!(can(&customisation, Step::Earlier));
        assert!(!can(&customisation, Step::Later));
        assert!(move_part(
            &mut customisation,
            &model,
            &layout,
            DashboardTab::Listen,
            &line,
            Step::Earlier,
            false
        ));
        assert!(customisation.is_empty());
    }

    #[test]
    fn a_menu_move_skips_a_card_emptied_by_hiding() {
        let mut customisation = Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::ListenSoundMode));
        let model = test_model();
        let main_zone = CustomKey::Section(SectionId::MainZone);
        assert!(!can_move(
            Some(&customisation),
            &model,
            &layout(),
            DashboardTab::Listen,
            &main_zone,
            Step::Later,
            true
        ));
    }

    #[test]
    fn a_menu_move_skips_a_tab_emptied_by_hiding() {
        let mut customisation = Customisation::default();
        customisation.hide(&CustomKey::Item(ItemId::EcoChip));
        let model = test_model();
        let sound = CustomKey::Tab(DashboardTab::Sound);
        assert!(!can_move(
            Some(&customisation),
            &model,
            &layout(),
            DashboardTab::Sound,
            &sound,
            Step::Later,
            true
        ));
    }

    /// The edit mode shows a drop area in an empty right column, so it can be emptied.
    #[test]
    fn a_drop_may_empty_the_right_column() {
        let mut customisation = Customisation::default();
        let target = Placement {
            container: Container::Tab(DashboardTab::Listen),
            column: 0,
            index: 2,
        };
        let key = CustomKey::Section(SectionId::NowPlaying);
        assert!(place_part(
            &mut customisation,
            &layout(),
            DashboardTab::Listen,
            &key,
            &target
        ));
    }

    /// A tab starts in its left column: an empty left one beside a filled right one is refused.
    #[test]
    fn a_drop_that_empties_the_left_column_is_refused() {
        let mut customisation = Customisation::default();
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let target = Placement {
            container: Container::Tab(DashboardTab::Sound),
            column: 1,
            index: 0,
        };
        let key = CustomKey::Section(SectionId::Sound);
        assert!(!place_part(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &key,
            &target
        ));
        assert!(customisation.is_empty());
    }

    #[test]
    fn a_row_is_not_dropped_among_chips() {
        let model = test_model();
        let row = CustomKey::Item(ItemId::ToneControl);
        assert!(!accepts(
            &model,
            &mixed(),
            DashboardTab::Sound,
            &row,
            &CustomKey::Item(chip())
        ));
        assert!(accepts(
            &model,
            &mixed(),
            DashboardTab::Sound,
            &row,
            &CustomKey::Item(ItemId::SoundMode)
        ));
        let other_card = CustomKey::Item(ItemId::Volume(Zone::Main));
        assert!(!accepts(
            &model,
            &mixed(),
            DashboardTab::Sound,
            &row,
            &other_card
        ));
    }

    #[test]
    fn dropping_a_part_on_its_own_place_stores_nothing() {
        let mut customisation = Customisation::default();
        let target = Placement {
            container: Container::Section(SectionId::Sound),
            column: 0,
            index: 1,
        };
        let key = CustomKey::Item(ItemId::ToneControl);
        assert!(!place_part(
            &mut customisation,
            &layout(),
            DashboardTab::Sound,
            &key,
            &target
        ));
        assert!(customisation.is_empty());
    }

    /// Stacked Listen columns read as one: a move at a column's edge continues in the next one.
    #[test]
    fn a_card_moves_into_the_next_column_at_the_edge() {
        let mut customisation = Customisation::default();
        let key = CustomKey::Section(SectionId::ListenSound);
        assert!(moved(
            &mut customisation,
            &layout(),
            DashboardTab::Listen,
            &key,
            Step::Later,
            false
        ));
        assert_eq!(
            cards(&ordered_layout(layout(), Some(&customisation))[0]),
            [
                vec![SectionId::MainZone],
                vec![SectionId::ListenSound, SectionId::NowPlaying]
            ]
        );
        let model = test_model();
        let now_playing = CustomKey::Section(SectionId::NowPlaying);
        assert!(!can_move(
            None,
            &model,
            &layout(),
            DashboardTab::Listen,
            &now_playing,
            Step::Earlier,
            false
        ));
    }

    fn split_layout() -> Vec<TabLayout> {
        let sound = Section {
            id: SectionId::Sound,
            items: vec![ItemId::SoundMode, ItemId::ToneControl],
            subsections: vec![
                section(SectionId::Audyssey, vec![ItemId::Bass]),
                section(SectionId::SoundDetails, vec![ItemId::Lfe]),
            ],
        };
        vec![TabLayout {
            tab: DashboardTab::Sound,
            columns: vec![
                vec![sound, section(SectionId::Device, vec![ItemId::EcoChip])],
                Vec::new(),
            ],
        }]
    }

    fn shown_split(customisation: &Customisation) -> Vec<TabLayout> {
        crate::model::customisation::shown_layout(split_layout(), Some(customisation), true)
    }

    fn subsection_ids(layout: &[TabLayout]) -> Vec<SectionId> {
        layout[0].columns[0]
            .iter()
            .find(|card| card.id == SectionId::Sound)
            .map(|card| card.subsections.iter().map(|sub| sub.id).collect())
            .unwrap_or_default()
    }

    const DETAILS: CustomKey = CustomKey::Section(SectionId::SoundDetails);

    fn detached_details() -> Customisation {
        let mut customisation = Customisation::default();
        let shown = shown_split(&customisation);
        assert!(to_other_column(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            false
        ));
        customisation
    }

    /// "To the other column" works for cards and sub-sections.
    #[test]
    fn a_card_moves_to_the_other_column() {
        let mut customisation = Customisation::default();
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let key = CustomKey::Section(SectionId::ListenSound);
        assert!(can_change_column(
            None,
            &shown,
            DashboardTab::Listen,
            &key,
            false
        ));
        assert!(to_other_column(
            &mut customisation,
            &shown,
            DashboardTab::Listen,
            &key,
            false
        ));
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let listen = shown
            .iter()
            .find(|tab| tab.tab == DashboardTab::Listen)
            .expect("Listen");
        assert_eq!(
            cards(listen),
            [
                vec![SectionId::MainZone],
                vec![SectionId::NowPlaying, SectionId::ListenSound]
            ]
        );
    }

    #[test]
    fn a_sub_section_moves_out_to_the_other_column() {
        let customisation = detached_details();
        let shown = shown_split(&customisation);
        assert_eq!(
            cards(&shown[0]),
            [
                vec![SectionId::Sound, SectionId::Device],
                vec![SectionId::SoundDetails]
            ]
        );
        assert_eq!(subsection_ids(&shown), [SectionId::Audyssey]);
        assert!(is_detached(
            Some(&customisation),
            &shown,
            DashboardTab::Sound,
            &DETAILS
        ));
    }

    #[test]
    fn a_detached_sub_section_goes_back_into_its_card() {
        let mut customisation = detached_details();
        assert!(back_into_card(
            &mut customisation,
            DashboardTab::Sound,
            &DETAILS
        ));
        let shown = shown_split(&customisation);
        assert_eq!(
            subsection_ids(&shown),
            [SectionId::Audyssey, SectionId::SoundDetails]
        );
        assert!(!is_detached(
            Some(&customisation),
            &shown,
            DashboardTab::Sound,
            &DETAILS
        ));
    }

    #[test]
    fn dropping_a_sub_section_between_cards_detaches_it() {
        let mut customisation = Customisation::default();
        let shown = shown_split(&customisation);
        let target = Placement {
            container: Container::Tab(DashboardTab::Sound),
            column: 1,
            index: 0,
        };
        assert!(place_part(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &target
        ));
        assert_eq!(
            cards(&shown_split(&customisation)[0])[1],
            [SectionId::SoundDetails]
        );
    }

    #[test]
    fn dropping_it_into_its_card_brings_it_back() {
        let mut customisation = detached_details();
        let shown = shown_split(&customisation);
        // The card's parts as drawn: Sound mode, Tone control, Audyssey; index 2 is before Audyssey.
        let target = Placement {
            container: Container::Section(SectionId::Sound),
            column: 0,
            index: 2,
        };
        assert!(place_part(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &target
        ));
        let shown = shown_split(&customisation);
        assert_eq!(
            subsection_ids(&shown),
            [SectionId::SoundDetails, SectionId::Audyssey]
        );
        assert!(!is_detached(
            Some(&customisation),
            &shown,
            DashboardTab::Sound,
            &DETAILS
        ));
    }

    #[test]
    fn dropping_it_into_another_card_is_refused() {
        let mut customisation = detached_details();
        let shown = shown_split(&customisation);
        let target = Placement {
            container: Container::Section(SectionId::Device),
            column: 0,
            index: 0,
        };
        let before = customisation.clone();
        assert!(!place_part(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &target
        ));
        assert_eq!(customisation, before);
    }

    #[test]
    fn the_signal_line_cannot_change_column() {
        let mut listen = layout();
        listen[0].columns[0].insert(0, section(SectionId::SignalLine, vec![ItemId::SignalLine]));
        let key = CustomKey::Section(SectionId::SignalLine);
        assert!(!can_change_column(
            None,
            &listen,
            DashboardTab::Listen,
            &key,
            false
        ));
    }

    #[test]
    fn moving_the_parent_keeps_the_detached_card_in_place() {
        let mut customisation = detached_details();
        let shown = shown_split(&customisation);
        let sound = CustomKey::Section(SectionId::Sound);
        assert!(to_other_column(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &sound,
            false
        ));
        assert_eq!(
            cards(&shown_split(&customisation)[0]),
            [
                vec![SectionId::Device],
                vec![SectionId::SoundDetails, SectionId::Sound]
            ]
        );
    }

    #[test]
    fn the_only_card_on_the_left_stays() {
        let customisation = Customisation::default();
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let sound = CustomKey::Section(SectionId::Sound);
        assert!(!can_change_column(
            None,
            &shown,
            DashboardTab::Sound,
            &sound,
            false
        ));
    }

    #[test]
    fn moving_the_last_card_down_does_not_open_the_right_column() {
        let customisation = Customisation::default();
        let shown = shown_split(&customisation);
        let device = CustomKey::Section(SectionId::Device);
        assert!(!can_move(
            Some(&customisation),
            &test_model(),
            &shown,
            DashboardTab::Sound,
            &device,
            Step::Later,
            false
        ));
    }

    /// The drop area lights up only where the drop is taken.
    #[test]
    fn the_only_left_card_is_not_offered_the_empty_column() {
        let customisation = Customisation::default();
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let sound = CustomKey::Section(SectionId::Sound);
        assert!(!accepts_column(&shown, DashboardTab::Sound, &sound));
        let shown = shown_split(&customisation);
        assert!(accepts_column(&shown, DashboardTab::Sound, &DETAILS));
    }

    /// Outside Customise a hidden card does not keep the left column filled.
    #[test]
    fn a_hidden_neighbour_does_not_keep_the_left_column_filled() {
        let mut customisation = Customisation::default();
        customisation.hide(&CustomKey::Section(SectionId::Device));
        let shown = shown_split(&customisation);
        let sound = CustomKey::Section(SectionId::Sound);
        assert!(!can_change_column(
            Some(&customisation),
            &shown,
            DashboardTab::Sound,
            &sound,
            true
        ));
        assert!(can_change_column(
            Some(&customisation),
            &shown,
            DashboardTab::Sound,
            &sound,
            false
        ));
    }

    /// Over its own card a sub-section stays where it is; it leaves for another card's slot.
    #[test]
    fn a_sub_section_over_its_own_card_is_not_taken_out() {
        let shown = shown_split(&Customisation::default());
        let model = test_model();
        let sound = CustomKey::Section(SectionId::Sound);
        let device = CustomKey::Section(SectionId::Device);
        assert!(!accepts(
            &model,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &sound
        ));
        assert!(accepts(
            &model,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &device
        ));
    }

    /// Back into its card only between sub-sections, where it will be placed.
    #[test]
    fn a_detached_sub_section_returns_only_between_sub_sections() {
        let shown = shown_split(&detached_details());
        let model = test_model();
        let row = CustomKey::Item(ItemId::SoundMode);
        let audyssey = CustomKey::Section(SectionId::Audyssey);
        assert!(!accepts(
            &model,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &row
        ));
        assert!(accepts(
            &model,
            &shown,
            DashboardTab::Sound,
            &DETAILS,
            &audyssey
        ));
    }

    /// A row hidden on its own tab stays hidden there although another tab shows a copy.
    #[test]
    fn a_move_skips_a_row_hidden_here_but_copied_elsewhere() {
        let mut customisation = Customisation::default();
        let tone = CustomKey::Item(ItemId::ToneControl);
        customisation.hide(&tone);
        customisation.add_to_tab(DashboardTab::Listen, &tone);
        let shown = crate::model::customisation::shown_layout(layout(), Some(&customisation), true);
        let sound_mode = CustomKey::Item(ItemId::SoundMode);
        assert!(moved(
            &mut customisation,
            &shown,
            DashboardTab::Sound,
            &sound_mode,
            Step::Later,
            true
        ));
        let visible =
            crate::model::customisation::shown_layout(layout(), Some(&customisation), false);
        let sound = visible
            .iter()
            .find(|tab| tab.tab == DashboardTab::Sound)
            .expect("Sound");
        assert_eq!(sound.columns[0][0].items, [ItemId::Lfe, ItemId::SoundMode]);
    }
}
