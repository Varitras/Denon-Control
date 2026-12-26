//! Menu moves while the shown tab is drawn in three columns. The arrangement knows two, so a
//! change at their border can read the same on screen; here only changes that show count. Each
//! function returns the changed customisation, or `None` where the menu must not offer the entry.

use super::auto_columns::{spread_if, spread_tab, widen_tab};
use super::customisation::{Customisation, shown_layout};
use super::device::DeviceModel;
use super::layout::{CustomKey, Section, TabLayout, own_rows, spans_columns};
use super::order::{ShownTab, Step, back_into_card, move_part, to_other_column};

/// What the moves work on: the receiver's own layout, the user's changes to it, and the tab on
/// screen.
#[derive(Clone, Copy)]
pub struct WideTab<'a> {
    pub layout: &'a [TabLayout],
    pub customisation: Option<&'a Customisation>,
    pub shown: ShownTab,
}

impl WideTab<'_> {
    /// `key` one step up or down, on into the next stored column until the move shows.
    pub fn moved(&self, model: &DeviceModel, key: &CustomKey, step: Step) -> Option<Customisation> {
        let before = self.reading_order(self.customisation);
        let mut after = self.customisation.cloned().unwrap_or_default();
        loop {
            let layout = self.stored_columns(&after);
            if !move_part(&mut after, model, &layout, self.shown, key, step, true) {
                return None;
            }
            if self.reading_order(Some(&after)) != before {
                return Some(after);
            }
        }
    }

    pub fn in_other_column(&self, key: &CustomKey) -> Option<Customisation> {
        let mut after = self.customisation.cloned().unwrap_or_default();
        let layout = self.stored_columns(&after);
        let changed = to_other_column(&mut after, &layout, self.shown, key, true);
        let shows = self.reading_order(Some(&after)) != self.reading_order(self.customisation);
        (changed && shows).then_some(after)
    }

    /// Going back shows as another place in the reading order, or as a part of its card; the third
    /// column can take the part out of the card again at once.
    pub fn back_in_card(&self, key: &CustomKey) -> Option<Customisation> {
        let mut after = self.customisation.cloned().unwrap_or_default();
        let changed = back_into_card(&mut after, self.shown.tab, key);
        let shows = self.reading_order(Some(&after)) != self.reading_order(self.customisation)
            || !self.stands_as_card(&after, key);
        (changed && shows).then_some(after)
    }

    /// The two columns moves are stored in, with everything hidden in its place.
    fn stored_columns(&self, customisation: &Customisation) -> Vec<TabLayout> {
        let ordered = shown_layout(self.layout.to_vec(), Some(customisation), true);
        spread_if(ordered, true)
    }

    fn stands_as_card(&self, customisation: &Customisation, key: &CustomKey) -> bool {
        let strip = self.shown.strip;
        let spread = shown_layout(self.layout.to_vec(), Some(customisation), false)
            .into_iter()
            .filter(|tab| tab.tab == self.shown.tab)
            .map(spread_tab)
            .collect();
        strip
            .without_parts(spread)
            .into_iter()
            .flat_map(|tab| widen_tab(tab, strip.column_limits()).columns)
            .flatten()
            .any(|card| CustomKey::Section(card.id) == *key)
    }

    /// The tabs, then the parts of the shown one as read on screen, column by column.
    fn reading_order(&self, customisation: Option<&Customisation>) -> Vec<CustomKey> {
        let tabs = shown_layout(self.layout.to_vec(), customisation, false);
        let tabs = self.shown.strip.without_parts(tabs);
        let mut order: Vec<CustomKey> = tabs.iter().map(|tab| CustomKey::Tab(tab.tab)).collect();
        let cards = tabs
            .iter()
            .filter(|tab| tab.tab == self.shown.tab)
            .flat_map(|tab| tab.columns.iter().flatten());
        let (mut first, mut last): (Vec<&Section>, Vec<&Section>) =
            cards.partition(|card| spans_columns(card.id));
        let line_below =
            customisation.is_some_and(|customisation| customisation.line_below(self.shown.tab));
        if line_below {
            std::mem::swap(&mut first, &mut last);
        }
        for card in first.into_iter().chain(last) {
            read_parts(card, &mut order);
        }
        order
    }
}

fn read_parts(section: &Section, order: &mut Vec<CustomKey>) {
    order.push(CustomKey::Section(section.id));
    order.extend(own_rows(&section.items).cloned().map(CustomKey::Item));
    for subsection in &section.subsections {
        read_parts(subsection, order);
    }
}
