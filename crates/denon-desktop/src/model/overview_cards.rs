//! The receiver's overview pages as cards of rows and tables. Built from the structure of the
//! pages alone: no setting is known by name, so another model or menu language is shown the
//! same way. The values can identify the receiver and its owner, so nothing here has `Debug`.

use std::collections::BTreeSet;

use denon_core::{OverviewEntry, OverviewGroup, OverviewPage};

use crate::text::Text;

/// What the receiver prints for "none".
const NONE_MARKERS: [&str; 3] = ["", "-", "---"];
/// Groups with fewer names than this share them by chance (two zones, two presets).
const SHARED_NAMES_MINIMUM: usize = 3;

/// A card's title: the receiver's own, or one the app gives a card it put together.
#[derive(Clone, PartialEq, Eq)]
pub enum Title {
    Receiver(String),
    App(Text),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Card {
    pub title: Title,
    pub blocks: Vec<Block>,
}

#[derive(Clone, PartialEq, Eq)]
pub enum Block {
    Row(Row),
    Table(Table),
    Group(String, Vec<Block>),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    /// Steps under the row it belongs to.
    pub indentation: usize,
    /// One per table column, or the only one; `None` where the receiver prints none.
    pub values: Vec<Option<String>>,
    /// The search did not find this row but one under it, which says little without it.
    pub kept_as_parent: bool,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Table {
    /// Every row is a source; otherwise the first column has no heading.
    pub per_source: bool,
    /// Headings over several columns each, with their number; empty without them.
    pub groups: Vec<(String, usize)>,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

/// What tells a row from the others of its list: the rows it is indented under, its name and how
/// often that came there before. Two sources may share a name, a quick select prints one label
/// twice, and `Mode` under `Audio` is another setting than `Mode` under `Video`.
#[derive(Clone, PartialEq, Eq)]
struct Key {
    parents: Vec<(String, usize)>,
    name: String,
    before: usize,
}

impl Key {
    fn has_name_of(&self, other: &Key) -> bool {
        self.name == other.name && self.parents == other.parents
    }
}

/// `sources` are the names known to be sources; a table whose rows are all among them is one
/// per source.
pub fn cards<'page>(
    pages: impl Iterator<Item = &'page OverviewPage>,
    sources: &BTreeSet<String>,
) -> Vec<Card> {
    let mut groups: Vec<OverviewGroup> = pages
        .flat_map(|page| &page.groups)
        .flat_map(|area| top_groups(merged(area.clone())))
        .collect();
    let headings = column_titles(&groups);
    let mut cards: Vec<Card> = side_by_side(&mut groups, &headings).into_iter().collect();
    let is_single = |group: &OverviewGroup| {
        is_leaf(group) && group.value_headings.is_empty() && group.entries.len() == 1
    };
    let gathers = groups.iter().filter(|group| is_single(group)).count() > 1;
    let mut singles = Vec::new();
    for group in groups {
        if gathers && is_single(&group) {
            let rows = rows(&group.entries).into_iter();
            singles.extend(rows.map(|row| Block::Row(titled(row, &group.title))));
            continue;
        }
        cards.push(Card {
            title: if group.title.is_empty() {
                Title::App(Text::OverviewOther)
            } else {
                Title::Receiver(group.title.clone())
            },
            blocks: blocks(group, &headings),
        });
    }
    if !singles.is_empty() {
        cards.push(Card {
            title: Title::App(Text::OverviewOther),
            blocks: singles,
        });
    }
    for card in &mut cards {
        name_source_tables(&mut card.blocks, sources);
        if matches!(card.blocks.as_slice(), [Block::Table(table)] if table.per_source)
            && card.title == Title::App(Text::OverviewSideBySide)
        {
            card.title = Title::App(Text::OverviewPerSource);
        }
    }
    cards
}

/// The names of the sources: the ones the receiver reports, and the ones its page of the inputs
/// has beside them (a streaming input is in no list of renamed sources).
pub fn source_names(inputs: &[&OverviewPage], reported: BTreeSet<String>) -> BTreeSet<String> {
    let mut names = reported.clone();
    for area in inputs.iter().flat_map(|page| &page.groups) {
        let area = merged(area.clone());
        let headings = column_titles(std::slice::from_ref(&area));
        for list in name_lists(&area, None, &headings) {
            let rows = &list.table.rows;
            let known = rows.iter().filter(|row| reported.contains(&row.label));
            if 2 * known.count() > rows.len() {
                names.extend(rows.iter().map(|row| row.label.clone()));
            }
        }
    }
    names
}

fn name_source_tables(blocks: &mut [Block], sources: &BTreeSet<String>) {
    for block in blocks {
        match block {
            Block::Row(_) => {}
            Block::Table(table) => {
                table.per_source = table.rows.iter().all(|row| sources.contains(&row.label));
            }
            Block::Group(_, inner) => name_source_tables(inner, sources),
        }
    }
}

fn is_leaf(group: &OverviewGroup) -> bool {
    group.groups.is_empty()
}

/// The group with the groups that have no title, or only repeat its own, merged into it. One
/// with other value headings stays apart: the headings would stand over the wrong values.
fn merged(group: OverviewGroup) -> OverviewGroup {
    let only_child = group.groups.len() == 1 && group.entries.is_empty();
    let mut whole = OverviewGroup {
        groups: Vec::new(),
        ..group
    };
    for child in group.groups {
        let child = merged(child);
        let repeats = only_child && child.title == whole.title;
        let same_headings = only_child
            || child.value_headings.is_empty()
            || child.value_headings == whole.value_headings;
        let is_part = same_headings && (child.title.is_empty() || repeats);
        if !is_part {
            whole.groups.push(child);
            continue;
        }
        whole.entries.extend(child.entries);
        whole.groups.extend(child.groups);
        if !child.value_headings.is_empty() {
            whole.value_headings = child.value_headings;
        }
    }
    whole
}

/// The groups of an area that become cards; one group around all others would be one endless
/// card.
fn top_groups(mut area: OverviewGroup) -> Vec<OverviewGroup> {
    let wraps_groups = |area: &OverviewGroup| match area.groups.as_slice() {
        [only] => area.entries.is_empty() && !is_leaf(only) && !are_alike(&only.groups),
        _ => false,
    };
    while wraps_groups(&area) {
        area = area.groups.remove(0);
    }
    let mut groups = std::mem::take(&mut area.groups);
    for untitled in groups.iter_mut().filter(|group| group.title.is_empty()) {
        untitled.title.clone_from(&area.title);
    }
    if !area.entries.is_empty() {
        groups.insert(0, area);
    }
    groups
}

fn rows(entries: &[OverviewEntry]) -> Vec<Row> {
    let keys = keys_of(entries).into_iter();
    keys.zip(entries)
        .map(|(key, entry)| {
            let values = entry.values.iter().cloned().map(value).collect();
            row(key, values)
        })
        .collect()
}

fn row(key: Key, values: Vec<Option<String>>) -> Row {
    Row {
        label: key.name,
        indentation: key.parents.len(),
        values,
        kept_as_parent: false,
    }
}

fn value(text: String) -> Option<String> {
    (!NONE_MARKERS.contains(&text.as_str())).then_some(text)
}

/// The only setting of a group, told apart by the group's title.
fn titled(row: Row, title: &str) -> Row {
    if row.label == title || title.is_empty() {
        return row;
    }
    Row {
        label: format!("{title}: {}", row.label),
        ..row
    }
}

/// The keys of a list's names, each with its indentation.
fn keys<'name>(names: impl Iterator<Item = (&'name String, usize)>) -> Vec<Key> {
    let mut keys: Vec<Key> = Vec::new();
    let mut above: Vec<(usize, (String, usize))> = Vec::new();
    for (name, indentation) in names {
        while above.last().is_some_and(|(outer, _)| *outer >= indentation) {
            above.pop();
        }
        let mut key = Key {
            parents: above.iter().map(|(_, parent)| parent.clone()).collect(),
            name: name.clone(),
            before: 0,
        };
        key.before = keys.iter().filter(|known| known.has_name_of(&key)).count();
        above.push((indentation, (key.name.clone(), key.before)));
        keys.push(key);
    }
    keys
}

fn keys_of(entries: &[OverviewEntry]) -> Vec<Key> {
    let names = entries.iter();
    keys(names.map(|entry| (&entry.label, entry.indentation)))
}

fn entry_keys(group: &OverviewGroup) -> Vec<Key> {
    keys_of(&group.entries)
}

/// Whether a name that comes several times means the same thing in both lists. The receiver
/// prints nothing else to tell two sources of one name apart, so only lists that have it equally
/// often and in the same order between the names they share are put together.
fn repeats_alike(one: &[Key], other: &[Key]) -> bool {
    let has_name = |list: &[Key], key: &Key| list.iter().any(|known| known.has_name_of(key));
    let repeated: Vec<&Key> = one
        .iter()
        .chain(other)
        .filter(|key| key.before > 0 && has_name(one, key) && has_name(other, key))
        .collect();
    if repeated.is_empty() {
        return true;
    }
    let in_both = |key: &&&Key| one.contains(key) && other.contains(key);
    let same_number = repeated.iter().all(|key| in_both(&key));
    let shared_of_one = one.iter().filter(|key| in_both(&key));
    let shared_of_other = other.iter().filter(|key| in_both(&key));
    same_number && shared_of_one.eq(shared_of_other)
}

/// The table's row names; its order is kept.
fn row_keys(table: &Table) -> Vec<Key> {
    keys(table.rows.iter().map(|row| (&row.label, row.indentation)))
}

/// A list with a row per name, and the title of the group it was found in; `None` for a list
/// that would be a card of its own.
struct NameList {
    parent: Option<String>,
    table: Table,
}

/// Takes the lists that name the same things (each a value per source, say) out of `groups` into
/// one table with a row per name.
fn side_by_side(groups: &mut Vec<OverviewGroup>, headings: &BTreeSet<String>) -> Option<Card> {
    let lists: Vec<NameList> = groups
        .iter()
        .flat_map(|group| name_lists(group, None, headings))
        .collect();
    let mut candidates: Vec<Vec<Key>> = lists.iter().map(|list| row_keys(&list.table)).collect();
    candidates.sort_by_key(|names| std::cmp::Reverse(names.len()));
    let (names, table) = candidates
        .into_iter()
        .find_map(|names| table_of_names(&lists, &names).map(|table| (names, table)))?;
    for group in groups.iter_mut() {
        remove_name_lists(group, &names, headings);
    }
    groups.retain(|group| !is_empty(group));
    Some(Card {
        title: Title::App(Text::OverviewSideBySide),
        blocks: vec![Block::Table(table)],
    })
}

/// The table of every list whose rows are among `names`. `None` for a single list, for the
/// lists of one group only (they are compared there), and when two columns would have the same
/// heading.
fn table_of_names(lists: &[NameList], names: &[Key]) -> Option<Table> {
    let shared: Vec<&NameList> = lists
        .iter()
        .filter(|list| names_rows_of(names, &list.table))
        .collect();
    let [first, rest @ ..] = shared.as_slice() else {
        return None;
    };
    let is_one_group =
        first.parent.is_some() && rest.iter().all(|list| list.parent == first.parent);
    if rest.is_empty() || is_one_group {
        return None;
    }
    let tables = || shared.iter().map(|list| &list.table);
    let columns: Vec<String> = tables().flat_map(|table| table.columns.clone()).collect();
    if columns.iter().collect::<BTreeSet<_>>().len() < columns.len() {
        return None;
    }
    let rows = names
        .iter()
        .map(|key| {
            let values = tables().flat_map(|table| values_at(table, key)).collect();
            row(key.clone(), values)
        })
        .collect();
    Some(Table {
        per_source: false,
        groups: Vec::new(),
        columns,
        rows,
    })
}

fn is_empty(group: &OverviewGroup) -> bool {
    group.entries.is_empty() && group.groups.is_empty()
}

fn names_rows_of(names: &[Key], list: &Table) -> bool {
    let rows = row_keys(list);
    rows.iter().all(|key| names.contains(key)) && repeats_alike(names, &rows)
}

fn values_at(list: &Table, key: &Key) -> Vec<Option<String>> {
    let position = row_keys(list).iter().position(|known| known == key);
    position.map_or_else(
        || vec![None; list.columns.len()],
        |position| list.rows[position].values.clone(),
    )
}

/// Whether the list gives one of its names to another one: after two sources swapped names, the
/// row `Game` is the source that is called `Game` no longer.
fn renames_rows(list: &Table) -> bool {
    let is_row = |name: &String| list.rows.iter().any(|row| row.label == *name);
    let mut values = list
        .rows
        .iter()
        .flat_map(|row| row.values.iter().flatten().map(|value| (&row.label, value)));
    values.any(|(label, value)| value != label && is_row(value))
}

/// The group itself as a list with a row per name, when it is one whose names mean the same as
/// in other lists.
fn name_list(group: &OverviewGroup, headings: &BTreeSet<String>) -> Option<Table> {
    listed(group, headings).filter(|list| !renames_rows(list))
}

fn listed(group: &OverviewGroup, headings: &BTreeSet<String>) -> Option<Table> {
    if has_row_per_group(&group.groups, headings) {
        return Some(row_per_group(&group.groups));
    }
    let has_one_value_each = group.entries.iter().all(|entry| entry.values.len() == 1);
    let has_only_a_title = !group.title.is_empty() && group.value_headings.is_empty();
    let is_list = is_leaf(group)
        && has_only_a_title
        && has_one_value_each
        && group.entries.len() >= SHARED_NAMES_MINIMUM;
    is_list.then(|| Table {
        per_source: false,
        groups: Vec::new(),
        columns: vec![group.title.clone()],
        rows: rows(&group.entries),
    })
}

fn name_lists(
    group: &OverviewGroup,
    parent: Option<&str>,
    headings: &BTreeSet<String>,
) -> Vec<NameList> {
    if let Some(table) = name_list(group, headings) {
        let parent = parent.map(str::to_owned);
        return vec![NameList { parent, table }];
    }
    let children = group.groups.iter();
    children
        .flat_map(|child| name_lists(child, Some(&group.title), headings))
        .collect()
}

/// Empties the lists `side_by_side` took: the ones whose rows are among `names`.
fn remove_name_lists(group: &mut OverviewGroup, names: &[Key], headings: &BTreeSet<String>) {
    if let Some(list) = name_list(group, headings) {
        if !names_rows_of(names, &list) {
            return;
        }
        if is_leaf(group) {
            group.entries.clear();
        } else {
            group.groups.clear();
        }
        return;
    }
    for child in &mut group.groups {
        remove_name_lists(child, names, headings);
    }
    group.groups.retain(|child| !is_empty(child));
}

fn blocks(group: OverviewGroup, headings: &BTreeSet<String>) -> Vec<Block> {
    let repeats_title = |child: &OverviewGroup| has_only_entry(child, &group.title);
    let only_names_groups =
        !is_leaf(&group) && group.entries.is_empty() && group.groups.iter().all(repeats_title);
    if only_names_groups {
        let rows = group.groups.into_iter().flat_map(|child| {
            let title = child.title;
            rows(&child.entries).into_iter().map(move |row| Row {
                label: title.clone(),
                ..row
            })
        });
        return rows.map(Block::Row).collect();
    }
    let mut blocks = entry_blocks(&group);
    if has_row_per_group(&group.groups, headings) {
        blocks.push(Block::Table(row_per_group(&group.groups)));
        return blocks;
    }
    if are_alike(&group.groups) {
        blocks.push(Block::Table(column_per_group(&group.groups)));
        return blocks;
    }
    for child in group.groups {
        if has_only_entry(&child, &child.title) {
            blocks.extend(entry_blocks(&child));
            continue;
        }
        blocks.push(Block::Group(
            child.title.clone(),
            self::blocks(child, headings),
        ));
    }
    blocks
}

/// The settings of the group itself: rows, or a table where their values have headings.
fn entry_blocks(group: &OverviewGroup) -> Vec<Block> {
    let rows = rows(&group.entries);
    if group.value_headings.is_empty() || rows.is_empty() {
        return rows.into_iter().map(Block::Row).collect();
    }
    vec![Block::Table(Table {
        per_source: false,
        groups: Vec::new(),
        columns: headings(group),
        rows,
    })]
}

/// Whether the group holds a single setting called `label` and no heading for its values.
fn has_only_entry(group: &OverviewGroup, label: &str) -> bool {
    is_leaf(group)
        && group.value_headings.is_empty()
        && matches!(group.entries.as_slice(), [only] if only.label == label)
}

/// Groups side by side that hold mostly the same settings: presets, quick selects, sources.
fn are_alike(groups: &[OverviewGroup]) -> bool {
    let [first, rest @ ..] = groups else {
        return false;
    };
    let labels = entry_keys(first);
    let mostly_shared = |group: &OverviewGroup| {
        let own = entry_keys(group);
        let shared = own.iter().filter(|key| labels.contains(key)).count();
        shared > 0 && 2 * shared >= own.len().min(labels.len())
    };
    let keys: Vec<Vec<Key>> = groups.iter().map(entry_keys).collect();
    let mut pairs = keys
        .iter()
        .enumerate()
        .flat_map(|(index, one)| keys[index + 1..].iter().map(move |other| (one, other)));
    let can_head_a_column = |group: &OverviewGroup| is_leaf(group) && !group.title.is_empty();
    !rest.is_empty()
        && groups.iter().all(can_head_a_column)
        && rest.iter().all(mostly_shared)
        && pairs.all(|(one, other)| repeats_alike(one, other))
}

/// The settings more than one group has, in the order they first come.
fn shared_settings(groups: &[OverviewGroup]) -> Vec<Key> {
    let has = |group: &OverviewGroup, key: &Key| entry_keys(group).contains(key);
    let mut shared: Vec<Key> = Vec::new();
    for key in groups.iter().flat_map(entry_keys) {
        let groups_with_it = groups.iter().filter(|group| has(group, &key)).count();
        if groups_with_it > 1 && !shared.contains(&key) {
            shared.push(key);
        }
    }
    shared
}

/// The titles that head the columns of some table, as decided by each list of groups alone.
fn column_titles(groups: &[OverviewGroup]) -> BTreeSet<String> {
    let mut titles: BTreeSet<String> = groups
        .iter()
        .flat_map(|group| column_titles(&group.groups))
        .collect();
    if are_alike(groups) && !has_few_settings_each(groups) {
        titles.extend(groups.iter().map(|group| group.title.clone()));
    }
    titles
}

/// Whether the groups become rows. Not when the same ones head the columns of another table:
/// with few speakers a preset has more Dirac filters than crossovers, but not than distances.
fn has_row_per_group(groups: &[OverviewGroup], headings: &BTreeSet<String>) -> bool {
    let head_columns = groups.iter().all(|group| headings.contains(&group.title));
    !head_columns && has_few_settings_each(groups)
}

/// Many groups with few settings each (a group per source) read better with a row per group. A
/// column's heading has no place for the setting it belongs to, so there must be none.
fn has_few_settings_each(groups: &[OverviewGroup]) -> bool {
    let has_one_value_each = |group: &OverviewGroup| {
        group.value_headings.is_empty() && group.entries.iter().all(|entry| entry.values.len() == 1)
    };
    let stands_alone = |key: Key| key.parents.is_empty();
    groups.len() >= SHARED_NAMES_MINIMUM
        && are_alike(groups)
        && groups.iter().flat_map(entry_keys).all(stands_alone)
        && groups.iter().all(has_one_value_each)
        && groups.len() > shared_settings(groups).len()
}

fn value_of(group: &OverviewGroup, key: &Key) -> Option<String> {
    let position = entry_keys(group).iter().position(|known| known == key)?;
    value(group.entries[position].values.first()?.clone())
}

/// A row per group and a column per setting. The one setting only a single group has (the
/// television's own connector) goes with its name into that group's free cell instead of a
/// column that is empty for every other group.
fn row_per_group(groups: &[OverviewGroup]) -> Table {
    let shared = shared_settings(groups);
    let own_settings = |group: &OverviewGroup| -> Vec<Key> {
        let keys = entry_keys(group).into_iter();
        keys.filter(|key| !shared.contains(key)).collect()
    };
    let fits_free_cell = |group: &OverviewGroup| {
        let keys = entry_keys(group);
        own_settings(group).len() == 1 && shared.iter().any(|key| !keys.contains(key))
    };
    let mut columns = shared.clone();
    for group in groups.iter().filter(|group| !fits_free_cell(group)) {
        columns.extend(own_settings(group));
    }
    let rows = groups
        .iter()
        .map(|group| {
            let keys = entry_keys(group);
            let mut own = own_settings(group)
                .first()
                .filter(|_| fits_free_cell(group))
                .map(|key| match value_of(group, key) {
                    Some(value) => format!("{}: {value}", key.name),
                    None => key.name.clone(),
                });
            let cell = |key: &Key| {
                if keys.contains(key) {
                    return value_of(group, key);
                }
                own.take()
            };
            Row {
                label: group.title.clone(),
                indentation: 0,
                values: columns.iter().map(cell).collect(),
                kept_as_parent: false,
            }
        })
        .collect();
    Table {
        per_source: false,
        groups: Vec::new(),
        columns: columns.into_iter().map(|key| key.name).collect(),
        rows,
    }
}

/// The number of values the entries of `group` have at most.
fn width(group: &OverviewGroup) -> usize {
    let values = group.entries.iter().map(|entry| entry.values.len());
    values.fold(group.value_headings.len().max(1), usize::max)
}

/// A heading per value of the entries of `group`, empty where the receiver prints none.
fn headings(group: &OverviewGroup) -> Vec<String> {
    let mut headings = group.value_headings.clone();
    headings.resize(width(group), String::new());
    headings
}

/// The settings of all groups. One that an earlier group lacks comes after the setting before it
/// and everything under that one, so each stays under the setting it belongs to.
fn all_settings(groups: &[OverviewGroup]) -> Vec<Key> {
    let mut settings: Vec<Key> = Vec::new();
    for group in groups {
        let mut next = 0;
        for key in entry_keys(group) {
            if let Some(known) = settings.iter().position(|known| *known == key) {
                next = known + 1;
                continue;
            }
            let is_deeper = |known: &&Key| known.parents.len() > key.parents.len();
            next += settings[next..].iter().take_while(is_deeper).count();
            settings.insert(next, key);
            next += 1;
        }
    }
    settings
}

/// A column per group, or several with headings of their own, and a row per setting.
fn column_per_group(groups: &[OverviewGroup]) -> Table {
    let cells = |group: &OverviewGroup, key: &Key| {
        let position = entry_keys(group).iter().position(|known| known == key);
        let printed = position.map(|position| group.entries[position].values.clone());
        let printed = printed.unwrap_or_default().into_iter();
        let mut values: Vec<Option<String>> = printed.map(value).collect();
        values.resize(width(group), None);
        values
    };
    let rows = all_settings(groups)
        .into_iter()
        .map(|key| {
            let values = groups.iter().flat_map(|group| cells(group, &key)).collect();
            row(key, values)
        })
        .collect();
    let titles = groups.iter().map(|group| group.title.clone());
    if groups.iter().all(|group| width(group) == 1) {
        return Table {
            per_source: false,
            groups: Vec::new(),
            columns: titles.collect(),
            rows,
        };
    }
    Table {
        per_source: false,
        groups: titles.zip(groups.iter().map(width)).collect(),
        columns: groups.iter().flat_map(headings).collect(),
        rows,
    }
}

impl Table {
    /// What stands over the values of the column at `index`, the outer heading first.
    pub fn headings_over(&self, index: usize) -> Vec<&str> {
        let mut end = 0;
        let group = self.groups.iter().find(|(_, width)| {
            end += width;
            index < end
        });
        let group = group.map(|(heading, _)| heading);
        let headings = group.into_iter().chain(self.columns.get(index));
        headings
            .map(String::as_str)
            .filter(|heading| !heading.is_empty())
            .collect()
    }
}

impl Card {
    /// The card with only what matches `query` (lower case); all of it when its `title` does.
    pub fn filtered(&self, query: &str, title: &str) -> Option<Card> {
        if query.is_empty() || matches(title, query) {
            return Some(self.clone());
        }
        let blocks = filtered_blocks(&self.blocks, query);
        (!blocks.is_empty()).then(|| Card {
            title: self.title.clone(),
            blocks,
        })
    }

    pub fn rows(&self) -> usize {
        self.count(|_| true)
    }

    /// The number of settings on the card without the ones the search only kept as parents.
    pub fn found(&self) -> usize {
        self.count(|row| !row.kept_as_parent)
    }

    fn count(&self, counted: fn(&Row) -> bool) -> usize {
        self.blocks.iter().map(|block| block.count(counted)).sum()
    }
}

impl Block {
    fn count(&self, counted: fn(&Row) -> bool) -> usize {
        match self {
            Self::Row(row) => usize::from(counted(row)),
            Self::Table(table) => table.rows.iter().filter(|row| counted(row)).count(),
            Self::Group(_, blocks) => blocks.iter().map(|block| block.count(counted)).sum(),
        }
    }
}

fn matches(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query)
}

fn row_matches(row: &Row, query: &str) -> bool {
    let mut values = row.values.iter().flatten();
    matches(&row.label, query) || values.any(|value| matches(value, query))
}

/// Filters a list of rows from its last to its first: after a match, the rows it is indented
/// under come next.
#[derive(Default)]
struct RowFilter {
    /// The indentation of the row kept last; a row further out is its parent.
    kept: usize,
}

impl RowFilter {
    fn keep(&mut self, row: &Row, query: &str) -> Option<Row> {
        let is_match = row_matches(row, query);
        let is_parent = row.indentation < self.kept;
        if !is_match && !is_parent {
            return None;
        }
        self.kept = row.indentation;
        Some(Row {
            kept_as_parent: !is_match,
            ..row.clone()
        })
    }
}

fn filtered_blocks(blocks: &[Block], query: &str) -> Vec<Block> {
    let mut rows = RowFilter::default();
    let last_first = blocks.iter().rev();
    let mut shown: Vec<Block> = last_first
        .filter_map(|block| match block {
            Block::Row(row) => rows.keep(row, query).map(Block::Row),
            Block::Table(table) => filtered_table(table, query).map(Block::Table),
            Block::Group(title, _) if matches(title, query) => Some(block.clone()),
            Block::Group(title, inner) => {
                let inner = filtered_blocks(inner, query);
                (!inner.is_empty()).then(|| Block::Group(title.clone(), inner))
            }
        })
        .collect();
    shown.reverse();
    shown
}

/// The rows that match; every row when a heading does.
fn filtered_table(table: &Table, query: &str) -> Option<Table> {
    let groups = table.groups.iter().map(|(heading, _)| heading);
    let mut headings = groups.chain(&table.columns);
    if headings.any(|heading| matches(heading, query)) {
        return Some(table.clone());
    }
    let mut filter = RowFilter::default();
    let last_first = table.rows.iter().rev();
    let mut rows: Vec<Row> = last_first
        .filter_map(|row| filter.keep(row, query))
        .collect();
    rows.reverse();
    (!rows.is_empty()).then(|| Table {
        rows,
        ..table.clone()
    })
}

/// Cards as text for tests: the types have no `Debug`.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Block, Card, Row, Title};

    /// `# title`, `## group`, `[heading | heading]`, and `label = value | value` with two spaces
    /// per step of indentation; `·` for no value.
    pub(crate) fn lines(cards: &[Card]) -> Vec<String> {
        let mut lines = Vec::new();
        for card in cards {
            lines.push(match &card.title {
                Title::Receiver(title) => format!("# {title}"),
                Title::App(text) => format!("# {text:?}"),
            });
            add(&card.blocks, &mut lines);
        }
        lines
    }

    fn add(blocks: &[Block], lines: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Row(row) => lines.push(line(row)),
                Block::Group(title, inner) => {
                    lines.push(format!("## {title}"));
                    add(inner, lines);
                }
                Block::Table(table) => {
                    let groups = table.groups.iter();
                    let groups: Vec<String> = groups
                        .map(|(title, width)| format!("{title} x{width}"))
                        .collect();
                    if !groups.is_empty() {
                        lines.push(format!("[{}]", groups.join(" | ")));
                    }
                    lines.push(format!("[{}]", table.columns.join(" | ")));
                    lines.extend(table.rows.iter().map(line));
                }
            }
        }
    }

    fn line(row: &Row) -> String {
        let shown = row
            .values
            .iter()
            .map(|value| value.as_deref().unwrap_or("·"));
        let values: Vec<&str> = shown.collect();
        format!(
            "{}{} = {}",
            "  ".repeat(row.indentation),
            row.label,
            values.join(" | ")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testing::lines;
    use super::*;

    fn entry(label: &str, values: &[&str]) -> OverviewEntry {
        OverviewEntry {
            label: label.to_owned(),
            indentation: 0,
            values: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    fn leaf(title: &str, entries: &[(&str, &str)]) -> OverviewGroup {
        OverviewGroup {
            title: title.to_owned(),
            value_headings: Vec::new(),
            entries: entries
                .iter()
                .map(|(label, value)| entry(label, &[value]))
                .collect(),
            groups: Vec::new(),
        }
    }

    fn parent(title: &str, groups: Vec<OverviewGroup>) -> OverviewGroup {
        OverviewGroup {
            title: title.to_owned(),
            value_headings: Vec::new(),
            entries: Vec::new(),
            groups,
        }
    }

    fn page_of(groups: Vec<OverviewGroup>) -> OverviewPage {
        OverviewPage {
            groups: vec![parent("Area", groups)],
        }
    }

    fn sources() -> BTreeSet<String> {
        ["Cable", "Disc", "Game", "Player", "TV Audio", "Tuner"]
            .map(str::to_owned)
            .into()
    }

    fn cards_of(groups: Vec<OverviewGroup>) -> Vec<Card> {
        cards(std::iter::once(&page_of(groups)), &sources())
    }

    fn shown(groups: Vec<OverviewGroup>) -> Vec<String> {
        lines(&cards_of(groups))
    }

    #[test]
    fn groups_with_the_same_settings_become_a_column_each() {
        let distances = parent(
            "Distances",
            vec![
                leaf("Preset 1", &[("Front", "3.6 m"), ("Subwoofer", "2.0 m")]),
                leaf("Preset 2", &[("Front", "3.5 m")]),
            ],
        );
        let levels = parent(
            "Levels",
            vec![
                leaf("Preset 1", &[("Front", "0.0 dB")]),
                leaf("Preset 2", &[("Front", "+3.0 dB"), ("Centre", "0.0 dB")]),
            ],
        );
        assert_eq!(
            shown(vec![distances, levels]),
            [
                "# Distances",
                "[Preset 1 | Preset 2]",
                "Front = 3.6 m | 3.5 m",
                "Subwoofer = 2.0 m | ·",
                "# Levels",
                "[Preset 1 | Preset 2]",
                "Front = 0.0 dB | +3.0 dB",
                "Centre = · | 0.0 dB",
            ]
        );
    }

    /// The speaker layout: an untitled group with one value per setting, then one with two.
    #[test]
    fn settings_with_two_values_get_two_columns_per_group() {
        let preset = |title: &str, centre: &str| OverviewGroup {
            value_headings: vec!["Speaker".to_owned(), "Connection".to_owned()],
            ..parent(
                title,
                vec![
                    leaf("", &[("Amplifier", "Pre-amplifier")]),
                    OverviewGroup {
                        entries: vec![
                            entry("Front", &["Yes", "Pre-Out"]),
                            entry("Centre", &[centre, "---"]),
                        ],
                        ..leaf("", &[])
                    },
                ],
            )
        };
        let layout = parent(
            "Layout",
            vec![preset("Preset 1", "No"), preset("Preset 2", "Yes")],
        );
        assert_eq!(
            shown(vec![layout, leaf("Other", &[("A", "1"), ("B", "2")])]),
            [
                "# Layout",
                "[Preset 1 x2 | Preset 2 x2]",
                "[Speaker | Connection | Speaker | Connection]",
                "Amplifier = Pre-amplifier | · | Pre-amplifier | ·",
                "Front = Yes | Pre-Out | Yes | Pre-Out",
                "Centre = No | · | Yes | ·",
                "# Other",
                "A = 1",
                "B = 2",
            ]
        );
    }

    fn assignment() -> OverviewGroup {
        parent(
            "Assignment",
            vec![
                leaf("Cable", &[("HDMI", "1"), ("DIGITAL", "COAX1")]),
                leaf("Game", &[("HDMI", "4"), ("DIGITAL", "-")]),
                leaf("TV Audio", &[("TV Audio", "x"), ("DIGITAL", "-")]),
            ],
        )
    }

    #[test]
    fn lists_that_name_the_same_sources_become_one_table() {
        let level = leaf(
            "Level",
            &[
                ("Cable", "0 dB"),
                ("Game", "+1 dB"),
                ("TV Audio", "0 dB"),
                ("Tuner", "-2 dB"),
            ],
        );
        let renamed = leaf(
            "Names",
            &[
                ("Cable", "Cable"),
                ("Console", "Game"),
                ("TV Audio", "TV Audio"),
            ],
        );
        assert_eq!(
            shown(vec![assignment(), renamed, parent("Output", vec![level])]),
            [
                "# OverviewPerSource",
                "[HDMI | DIGITAL | Level]",
                "Cable = 1 | COAX1 | 0 dB",
                "Game = 4 | · | +1 dB",
                "TV Audio = TV Audio: x | · | 0 dB",
                "Tuner = · | · | -2 dB",
                "# Names",
                "Cable = Cable",
                "Console = Game",
                "TV Audio = TV Audio",
            ]
        );
    }

    /// The receiver lets two sources have the same name.
    #[test]
    fn two_sources_of_the_same_name_keep_their_own_values() {
        let list = |title, first, second| {
            leaf(
                title,
                &[("Player", first), ("Game", "0"), ("Player", second)],
            )
        };
        assert_eq!(
            shown(vec![list("Level", "1", "2"), list("Sync", "3", "4")]),
            [
                "# OverviewPerSource",
                "[Level | Sync]",
                "Player = 1 | 3",
                "Game = 0 | 0",
                "Player = 2 | 4",
            ]
        );
    }

    const THREE_SETTINGS: [(&str, &str); 3] = [("Front", "1"), ("Centre", "2"), ("Surround", "3")];

    /// Two sources called `Player`, of which one list has only one: nothing tells which.
    #[test]
    fn a_name_that_comes_more_often_in_one_list_keeps_the_lists_apart() {
        let both = leaf(
            "Level",
            &[
                ("Player", "1"),
                ("Game", "2"),
                ("Player", "3"),
                ("Tuner", "4"),
            ],
        );
        let one = leaf("Format", &[("Game", "5"), ("Player", "6"), ("Tuner", "7")]);
        assert_eq!(
            shown(vec![both, one]),
            [
                "# Level",
                "Player = 1",
                "Game = 2",
                "Player = 3",
                "Tuner = 4",
                "# Format",
                "Game = 5",
                "Player = 6",
                "Tuner = 7",
            ]
        );
    }

    /// Both lists have two players, but not the same two: the order tells.
    #[test]
    fn a_repeated_name_in_another_order_keeps_the_lists_apart() {
        let list = |title, names: [&str; 4]| leaf(title, &names.map(|name| (name, "1")));
        let shown = shown(vec![
            list("Level", ["Player", "Game", "Player", "Tuner"]),
            list("Format", ["Game", "Player", "Tuner", "Player"]),
        ]);
        assert_eq!(shown[0], "# Level");
        assert_eq!(shown[5], "# Format");
    }

    #[test]
    fn a_setting_that_comes_more_often_in_one_quick_select_keeps_them_apart() {
        let first = leaf("1", &[("Source", "a"), ("Volume", "On"), ("Source", "b")]);
        let second = leaf("2", &[("Volume", "Off"), ("Source", "c")]);
        let slots = parent("Quick Select", vec![first, second]);
        assert_eq!(
            shown(vec![slots, leaf("Other", &[("A", "1"), ("B", "2")])])[..8],
            [
                "# Quick Select",
                "## 1",
                "Source = a",
                "Volume = On",
                "Source = b",
                "## 2",
                "Volume = Off",
                "Source = c",
            ]
        );
    }

    /// Two sources got each other's name: the list of the names still has the old ones, so its
    /// rows are other sources than the same names elsewhere.
    #[test]
    fn a_list_of_swapped_names_is_not_combined_with_the_others() {
        let names = leaf(
            "Names",
            &[("Game", "Disc"), ("Disc", "Game"), ("Tuner", "Tuner")],
        );
        let list = |title| leaf(title, &[("Game", "1"), ("Disc", "2"), ("Tuner", "3")]);
        assert_eq!(
            shown(vec![names, list("Level"), list("Sync")])[1..],
            [
                "[Level | Sync]",
                "Game = 1 | 1",
                "Disc = 2 | 2",
                "Tuner = 3 | 3",
                "# Names",
                "Game = Disc",
                "Disc = Game",
                "Tuner = Tuner",
            ]
        );
    }

    /// Whether the first column of each table is headed as a list of sources.
    fn headed_as_sources(cards: &[Card]) -> Vec<bool> {
        let tables = cards
            .iter()
            .flat_map(|card| &card.blocks)
            .filter_map(|block| match block {
                Block::Table(table) => Some(table.per_source),
                Block::Row(_) | Block::Group(..) => None,
            });
        tables.collect()
    }

    #[test]
    fn lists_of_other_things_are_not_called_sources() {
        let cards = cards_of(vec![
            leaf("Distances", &THREE_SETTINGS),
            leaf("Levels", &THREE_SETTINGS),
        ]);
        assert_eq!(
            lines(&cards)[..3],
            [
                "# OverviewSideBySide",
                "[Distances | Levels]",
                "Front = 1 | 1"
            ]
        );
        assert_eq!(headed_as_sources(&cards), [false]);
    }

    /// The trigger output lists the zones together with the sources.
    #[test]
    fn a_list_with_one_other_thing_is_not_called_sources() {
        let list = |title| leaf(title, &[("Zone 2", "On"), ("Game", "On"), ("Tuner", "Off")]);
        let cards = cards_of(vec![list("Trigger 1"), list("Trigger 2")]);
        assert_eq!(headed_as_sources(&cards), [false]);
        let sources = |title| leaf(title, &[("Disc", "On"), ("Game", "On"), ("Tuner", "Off")]);
        let cards = cards_of(vec![sources("Trigger 1"), sources("Trigger 2")]);
        assert_eq!(headed_as_sources(&cards), [true]);
    }

    /// The receiver reports no name for its streaming input; the page of the inputs has it in
    /// the lists of the others. A list of settings on that page adds none.
    #[test]
    fn the_page_of_the_inputs_completes_the_names_of_the_sources() {
        let level = leaf("Level", &[("Game", "1"), ("Tuner", "2"), ("Streams", "3")]);
        let settings = leaf("Options", &[("Mode", "1"), ("Game", "2"), ("Format", "3")]);
        let page = page_of(vec![level, settings]);
        let reported: BTreeSet<String> = ["Game", "Tuner"].map(str::to_owned).into();
        let expected: BTreeSet<String> = ["Game", "Streams", "Tuner"].map(str::to_owned).into();
        assert_eq!(source_names(&[&page], reported), expected);
    }

    #[test]
    fn a_row_per_group_is_not_called_a_source() {
        let zone = |title: &str| leaf(title, &[("Bass", "0 dB"), ("Treble", "0 dB")]);
        let zones = parent(
            "Tone",
            vec![zone("Main zone"), zone("Zone 2"), zone("Zone 3")],
        );
        let cards = cards_of(vec![zones, leaf("Other", &[("A", "1"), ("B", "2")])]);
        assert_eq!(lines(&cards)[1], "[Bass | Treble]");
        assert_eq!(headed_as_sources(&cards), [false]);
    }

    /// With one preset each, the lists' titles tell nothing apart.
    #[test]
    fn lists_of_the_same_title_stay_in_their_groups() {
        let settings = [("Front", "1"), ("Centre", "2"), ("Surround", "3")];
        let preset = || vec![leaf("Preset 1", &settings)];
        assert_eq!(
            shown(vec![
                parent("Distances", preset()),
                parent("Levels", preset())
            ]),
            [
                "# Distances",
                "## Preset 1",
                "Front = 1",
                "Centre = 2",
                "Surround = 3",
                "# Levels",
                "## Preset 1",
                "Front = 1",
                "Centre = 2",
                "Surround = 3",
            ]
        );
    }

    #[test]
    fn a_group_with_several_settings_of_its_own_loses_none() {
        let mut groups = assignment();
        groups.groups[2] = leaf(
            "TV Audio",
            &[("TV Audio", "x"), ("ARC", "On"), ("DIGITAL", "-")],
        );
        assert_eq!(
            shown(vec![groups, leaf("Other", &[("A", "1"), ("B", "2")])]),
            [
                "# Assignment",
                "[HDMI | DIGITAL | TV Audio | ARC]",
                "Cable = 1 | COAX1 | · | ·",
                "Game = 4 | · | · | ·",
                "TV Audio = · | · | x | On",
                "# Other",
                "A = 1",
                "B = 2",
            ]
        );
    }

    #[test]
    fn a_label_printed_twice_in_a_quick_select_keeps_both_rows() {
        let slot = |title: &str, first: &str, second: &str| {
            leaf(
                title,
                &[("Source", first), ("Volume", "On"), ("Source", second)],
            )
        };
        let slots = parent(
            "Quick Select",
            vec![slot("1", "a", "b"), slot("2", "c", "d")],
        );
        assert_eq!(
            shown(vec![slots, leaf("Other", &[("A", "1"), ("B", "2")])])[..5],
            [
                "# Quick Select",
                "[1 | 2]",
                "Source = a | c",
                "Volume = On | On",
                "Source = b | d",
            ]
        );
    }

    #[test]
    fn unlike_groups_stay_plain_rows_under_their_titles() {
        let mut eco = leaf("Mode", &[("Mode", "Auto"), ("At power on", "Last")]);
        eco.entries[1].indentation = 4;
        let eco = parent(
            "ECO",
            vec![eco, leaf("Standby", &[("Main", "Off"), ("Zone 2", "2 h")])],
        );
        assert_eq!(
            shown(vec![
                eco,
                leaf("Volume", &[("Display", "0 - 98"), ("Limit", "?? 7")])
            ]),
            [
                "# ECO",
                "## Mode",
                "Mode = Auto",
                "  At power on = Last",
                "## Standby",
                "Main = Off",
                "Zone 2 = 2 h",
                "# Volume",
                "Display = 0 - 98",
                "Limit = ?? 7",
            ]
        );
    }

    #[test]
    fn groups_with_a_single_setting_share_a_card() {
        assert_eq!(
            shown(vec![
                leaf("Language", &[("Language", "English")]),
                leaf("Names", &[("Main", "MAIN"), ("Zone 2", "ZONE2")]),
                leaf("Display", &[("Brightness", "Dark")]),
            ]),
            [
                "# Names",
                "Main = MAIN",
                "Zone 2 = ZONE2",
                "# OverviewOther",
                "Language = English",
                "Display: Brightness = Dark",
            ]
        );
    }

    fn filtered(cards: &[Card], query: &str) -> Vec<String> {
        let found: Vec<Card> = cards
            .iter()
            .filter_map(|card| {
                let Title::Receiver(title) = &card.title else {
                    panic!("only the receiver's titles here");
                };
                card.filtered(query, title)
            })
            .collect();
        lines(&found)
    }

    /// `leaf` with the settings whose label starts with spaces under the one before.
    fn indented(title: &str, entries: &[(&str, &str)]) -> OverviewGroup {
        let mut group = leaf(title, entries);
        for entry in &mut group.entries {
            let label = entry.label.trim_start().to_owned();
            entry.indentation = entry.label.len() - label.len();
            entry.label = label;
        }
        group
    }

    fn other() -> OverviewGroup {
        leaf("Other", &[("A", "1"), ("B", "2")])
    }

    #[test]
    fn a_setting_only_one_preset_has_stays_under_its_parent() {
        let presets = parent(
            "HDMI",
            vec![
                indented(
                    "Preset 1",
                    &[("Control", "On"), ("    Standby", "Off"), ("Scaler", "On")],
                ),
                indented(
                    "Preset 2",
                    &[("Control", "On"), ("    ARC", "On"), ("Scaler", "Off")],
                ),
            ],
        );
        assert_eq!(
            shown(vec![presets, other()])[..6],
            [
                "# HDMI",
                "[Preset 1 | Preset 2]",
                "Control = On | On",
                "  ARC = · | On",
                "  Standby = Off | ·",
                "Scaler = On | Off",
            ]
        );
    }

    #[test]
    fn a_setting_under_another_parent_is_another_setting() {
        let presets = parent(
            "HDMI",
            vec![
                indented(
                    "Preset 1",
                    &[("Audio", "On"), ("    Mode", "1"), ("Video", "On")],
                ),
                indented(
                    "Preset 2",
                    &[("Audio", "On"), ("Video", "On"), ("    Mode", "2")],
                ),
            ],
        );
        assert_eq!(
            shown(vec![presets, other()])[1..6],
            [
                "[Preset 1 | Preset 2]",
                "Audio = On | On",
                "  Mode = 1 | ·",
                "Video = On | On",
                "  Mode = · | 2",
            ]
        );
    }

    /// A column heading has no place for the setting it belongs to.
    #[test]
    fn groups_with_indented_settings_get_no_row_each() {
        let zone = |title| indented(title, &[("Standby", "On"), ("    Time", "2 h")]);
        let zones = parent("Zones", vec![zone("Main"), zone("Zone 2"), zone("Zone 3")]);
        assert_eq!(
            shown(vec![zones, other()])[1..4],
            [
                "[Main | Zone 2 | Zone 3]",
                "Standby = On | On | On",
                "  Time = 2 h | 2 h | 2 h",
            ]
        );
    }

    #[test]
    fn lists_side_by_side_keep_the_indentation() {
        let list = |title| {
            indented(
                title,
                &[("Front", "1"), ("    Left", "2"), ("    Right", "3")],
            )
        };
        assert_eq!(
            shown(vec![list("Level"), list("Distance")])[1..],
            [
                "[Level | Distance]",
                "Front = 1 | 1",
                "  Left = 2 | 2",
                "  Right = 3 | 3",
            ]
        );
    }

    #[test]
    fn a_setting_shown_without_its_parent_is_not_indented() {
        assert_eq!(
            shown(vec![
                leaf("Language", &[("Language", "English")]),
                indented("Display", &[("    Brightness", "Dark")]),
            ]),
            [
                "# OverviewOther",
                "Language = English",
                "Display: Brightness = Dark",
            ]
        );
    }

    #[test]
    fn a_found_setting_is_shown_with_the_ones_it_belongs_to() {
        let cards = cards_of(vec![indented(
            "HDMI",
            &[
                ("Scaler", "On"),
                ("Control", "Off"),
                ("    ARC", "On"),
                ("    Standby", "On"),
                ("        Delay", "5 s"),
            ],
        )]);
        let standby = [
            "# HDMI",
            "Control = Off",
            "  Standby = On",
            "    Delay = 5 s",
        ];
        assert_eq!(filtered(&cards, "5 s"), standby);
        let found = cards[0].filtered("5 s", "HDMI").expect("the card");
        assert_eq!((found.rows(), found.found()), (3, 1));
        assert_eq!(filtered(&cards, "scaler"), ["# HDMI", "Scaler = On"]);
    }

    #[test]
    fn untitled_groups_with_headings_of_their_own_keep_them() {
        let untitled = |headings: [&str; 2], label: &str| OverviewGroup {
            value_headings: headings.map(str::to_owned).to_vec(),
            entries: vec![entry(label, &["1", "2"])],
            ..leaf("", &[])
        };
        let layout = parent(
            "Layout",
            vec![
                leaf("", &[("Amplifier", "Off")]),
                untitled(["Size", "Connection"], "Front"),
                untitled(["Level", "Distance"], "Centre"),
            ],
        );
        assert_eq!(
            shown(vec![layout, other()])[..8],
            [
                "# Layout",
                "Amplifier = Off",
                "## ",
                "[Size | Connection]",
                "Front = 1 | 2",
                "## ",
                "[Level | Distance]",
                "Centre = 1 | 2",
            ]
        );
    }

    #[test]
    fn a_card_without_a_title_from_the_receiver_gets_one() {
        let page = OverviewPage {
            groups: vec![leaf("", &[("A", "1"), ("B", "2")])],
        };
        let cards = cards(std::iter::once(&page), &sources());
        assert_eq!(lines(&cards), ["# OverviewOther", "A = 1", "B = 2"]);
    }

    #[test]
    fn a_search_keeps_the_rows_whose_label_or_value_matches() {
        let cards = cards_of(vec![
            leaf("Volume", &[("Limit", "Off"), ("Display", "0 - 98")]),
            parent(
                "Distances",
                vec![
                    leaf("Preset 1", &[("Front", "3.6 m"), ("Centre", "2.0 m")]),
                    leaf("Preset 2", &[("Front", "3.5 m"), ("Centre", "2.0 m")]),
                ],
            ),
        ]);
        assert_eq!(filtered(&cards, "limit"), ["# Volume", "Limit = Off"]);
        assert_eq!(
            filtered(&cards, "3.5"),
            [
                "# Distances",
                "[Preset 1 | Preset 2]",
                "Front = 3.6 m | 3.5 m"
            ]
        );
        assert_eq!(filtered(&cards, "distances").len(), 4, "the whole card");
        assert!(filtered(&cards, "nowhere").is_empty());
        assert_eq!(cards.iter().map(Card::rows).sum::<usize>(), 4);
    }
}
