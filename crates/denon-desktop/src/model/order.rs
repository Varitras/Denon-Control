//! The user's order of tabs, cards, rows and chips, per receiver model: each
//! part stays in its container; a part the receiver adds later appears after its usual
//! predecessor.

use super::customisation::Customisation;
use super::layout::{CustomKey, Section, TabLayout};

/// The container key of the tab bar in `Customisation::order`.
pub const TAB_BAR_KEY: &str = "tabs";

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
                    vec![section(SectionId::NowPlaying, vec![ItemId::NowPlayingInfo])],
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
}
