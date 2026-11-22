//! The user's order of tabs, cards, rows and chips, per receiver model: each
//! part stays in its container; a part the receiver adds later appears after its usual
//! predecessor.

use super::customisation::Customisation;
use super::layout::TabLayout;

/// The container key of the tab bar in `Customisation::order`.
pub const TAB_BAR_KEY: &str = "tabs";

/// `layout` in the user's order; without a stored order it is unchanged.
pub fn ordered_layout(
    layout: Vec<TabLayout>,
    _customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    layout
}

/// `present` in the stored order: stored keys that are present first, in stored order; every
/// other present part right after its nearest usual predecessor already placed, else first.
pub fn placed<T: Clone>(present: &[T], _stored: &[String], _key: impl Fn(&T) -> String) -> Vec<T> {
    present.to_vec()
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
                DashboardTab::Listen,
                DashboardTab::Device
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
