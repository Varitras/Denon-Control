//! The receiver's overview pages as cards of rows and tables. Built from the structure of the
//! pages alone: no setting is known by name, so another model or menu language is shown the
//! same way. The values can identify the receiver and its owner, so nothing here has `Debug`.

use denon_core::OverviewPage;

use crate::text::Text;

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
}

#[derive(Clone, PartialEq, Eq)]
pub struct Table {
    /// The rows are sources; otherwise the first column has no heading.
    pub per_source: bool,
    /// Headings over several columns each, with their number; empty without them.
    pub groups: Vec<(String, usize)>,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
}

pub fn cards<'page>(_pages: impl Iterator<Item = &'page OverviewPage>) -> Vec<Card> {
    Vec::new()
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

    /// The number of settings on the card.
    pub fn rows(&self) -> usize {
        self.blocks.iter().map(Block::rows).sum()
    }
}

impl Block {
    fn rows(&self) -> usize {
        match self {
            Self::Row(_) => 1,
            Self::Table(table) => table.rows.len(),
            Self::Group(_, blocks) => blocks.iter().map(Self::rows).sum(),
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

fn filtered_blocks(blocks: &[Block], query: &str) -> Vec<Block> {
    blocks
        .iter()
        .filter_map(|block| filtered_block(block, query))
        .collect()
}

fn filtered_block(block: &Block, query: &str) -> Option<Block> {
    match block {
        Block::Row(row) => row_matches(row, query).then(|| block.clone()),
        Block::Table(table) => filtered_table(table, query).map(Block::Table),
        Block::Group(title, _) if matches(title, query) => Some(block.clone()),
        Block::Group(title, inner) => {
            let inner = filtered_blocks(inner, query);
            (!inner.is_empty()).then(|| Block::Group(title.clone(), inner))
        }
    }
}

/// The rows that match; every row when a heading does.
fn filtered_table(table: &Table, query: &str) -> Option<Table> {
    let groups = table.groups.iter().map(|(heading, _)| heading);
    let mut headings = groups.chain(&table.columns);
    if headings.any(|heading| matches(heading, query)) {
        return Some(table.clone());
    }
    let matching = table.rows.iter().filter(|row| row_matches(row, query));
    let rows: Vec<Row> = matching.cloned().collect();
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
    use denon_core::{OverviewEntry, OverviewGroup};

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

    fn cards_of(groups: Vec<OverviewGroup>) -> Vec<Card> {
        let page = OverviewPage {
            groups: vec![parent("Area", groups)],
        };
        cards(std::iter::once(&page))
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
