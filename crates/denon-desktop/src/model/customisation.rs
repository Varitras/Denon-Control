//! What the user hid, per receiver model (two receivers of one model look
//! alike). Keys stay text, so a key from another version survives a save.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::device::DeviceModel;
use super::layout::{CustomKey, Section, TabLayout};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Customisation {
    #[serde(default)]
    pub hidden: BTreeSet<String>,
}

impl Customisation {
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

/// `layout` without what `customisation` hides; empty sections and tabs go too. When nothing
/// is left (the receiver's data emptied the only kept tab), the first tab stays, still without
/// the parts hidden on it.
pub fn visible_layout(
    layout: Vec<TabLayout>,
    customisation: Option<&Customisation>,
) -> Vec<TabLayout> {
    let Some(customisation) = customisation else {
        return layout;
    };
    let visible = strictly_visible(&layout, customisation);
    if !visible.is_empty() {
        return visible;
    }
    let Some(first) = layout.first() else {
        return layout;
    };
    let filtered = customisation.visible_tab(first);
    if has_content(&filtered) {
        return vec![filtered];
    }
    layout.into_iter().take(1).collect()
}

fn strictly_visible(layout: &[TabLayout], customisation: &Customisation) -> Vec<TabLayout> {
    layout
        .iter()
        .filter(|tab| customisation.keeps_tab(tab))
        .map(|tab| customisation.visible_tab(tab))
        .filter(has_content)
        .collect()
}

fn has_content(tab: &TabLayout) -> bool {
    tab.columns.iter().any(|column| !column.is_empty())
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
    has_content(tab) && !has_content(&customisation.visible_tab(tab))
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
    !strictly_visible(layout, &after).is_empty()
}

#[cfg(test)]
mod tests {
    use denon_core::Zone;

    use super::*;
    use crate::model::dashboard::{DashboardTab, shown_tab};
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
}
