//! What the user hid, per receiver model (two receivers of one model look
//! alike). Keys stay text, so a key from another version survives a save.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::dashboard::DashboardTab;
use super::layout::{CustomKey, Section, TabLayout};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Customisation {
    #[serde(default)]
    pub hidden: BTreeSet<String>,
}

impl Customisation {
    pub fn hide(&mut self, key: &CustomKey) {
        let _ = key;
    }

    pub fn show(&mut self, key: &CustomKey) {
        let _ = key;
    }

    pub fn is_hidden(&self, key: &CustomKey) -> bool {
        let _ = key;
        false
    }
}

/// The receiver's model as the key of its customisation.
pub fn model_key(model: &str) -> String {
    model.to_owned()
}

/// `layout` without what `customisation` hides; empty sections and tabs go too, but one tab
/// always stays.
pub fn visible_layout(
    layout: Vec<TabLayout>,
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let _ = customisation;
    layout
}

/// The last visible tab cannot be hidden.
pub fn can_hide_tab(
    layout: &[TabLayout],
    customisation: Option<&Customisation>,
    tab: DashboardTab,
) -> bool {
    let _ = (layout, customisation, tab);
    true
}

#[allow(dead_code)]
fn section_ids(sections: &[Section]) -> usize {
    sections.len()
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
                    .chain(section.subsections.iter().flat_map(|sub| sub.items.iter()))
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
        assert!(!can_hide_tab(
            &layout(),
            Some(&customisation),
            DashboardTab::Listen
        ));
        assert!(can_hide_tab(&layout(), None, DashboardTab::Listen));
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

    #[test]
    fn the_model_key_ignores_surrounding_spaces() {
        assert_eq!(model_key(" AVC-X3800H "), "AVC-X3800H");
    }
}
