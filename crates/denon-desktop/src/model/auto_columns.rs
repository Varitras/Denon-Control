//! Two columns when the window has room: a tab whose cards all stand in the
//! left column is shown with its cards spread over both, in their order; a single large card
//! gives its later sub-sections to the right column.

use crate::model::customisation::parts_inside;
use crate::model::layout::{LEFT_COLUMN, Section, TabLayout, spans_columns};

/// Every tab of `layout` spread over two columns where `spread_tab` does, if `spread`.
pub fn spread_if(layout: Vec<TabLayout>, spread: bool) -> Vec<TabLayout> {
    if !spread {
        return layout;
    }
    layout.into_iter().map(spread_tab).collect()
}

/// The tab with its left column cut in two where the right column is empty: the first cards
/// left and the rest right; a single card gives its later sub-sections to the right as cards of
/// their own (as if dragged out). Cards spanning both columns (the signal line) stay left and do
/// not count; a single card without sub-sections stays whole.
pub fn spread_tab(mut tab: TabLayout) -> TabLayout {
    let right = LEFT_COLUMN + 1;
    let right_is_free = tab.columns.get(right).is_some_and(Vec::is_empty);
    if !right_is_free {
        return tab;
    }
    let (mut left, cards): (Vec<Section>, Vec<Section>) =
        std::mem::take(&mut tab.columns[LEFT_COLUMN])
            .into_iter()
            .partition(|section| spans_columns(section.id));
    let (kept, moved) = match <[Section; 1]>::try_from(cards) {
        Ok([card]) => split_card(card),
        Err(mut cards) => {
            let heights: Vec<usize> = cards.iter().map(height).collect();
            let rest = cards.split_off(cut_index(&heights));
            (cards, rest)
        }
    };
    left.extend(kept);
    tab.columns[LEFT_COLUMN] = left;
    tab.columns[right] = moved;
    tab
}

/// The card with its first sub-sections, and the later ones as cards of their own; the card's
/// own rows always stay with it.
fn split_card(mut card: Section) -> (Vec<Section>, Vec<Section>) {
    let mut heights = vec![card.items.len() + 1];
    heights.extend(card.subsections.iter().map(height));
    let cut = cut_index(&heights);
    let moved = card.subsections.split_off(cut.saturating_sub(1));
    (vec![card], moved)
}

/// Where to cut parts of these `heights` so the two halves are about as tall; all of them stay
/// left when there are fewer than two.
fn cut_index(heights: &[usize]) -> usize {
    if heights.len() < 2 {
        return heights.len();
    }
    let total: usize = heights.iter().sum();
    let mut above = 0;
    let mut best = (usize::MAX, 1);
    for (cut, height) in heights.iter().enumerate().take(heights.len() - 1) {
        above += height;
        let difference = above.abs_diff(total - above);
        if difference < best.0 {
            best = (difference, cut + 1);
        }
    }
    best.1
}

/// A card's height in rows: its title and everything inside it.
fn height(card: &Section) -> usize {
    parts_inside(card).len() + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::dashboard::DashboardTab;
    use crate::model::layout::{ItemId, SectionId};

    fn card(id: SectionId, rows: usize) -> Section {
        Section {
            id,
            items: vec![ItemId::SignalLine; rows],
            subsections: Vec::new(),
        }
    }

    fn tab(columns: Vec<Vec<Section>>) -> TabLayout {
        TabLayout {
            tab: DashboardTab::Sound,
            columns,
        }
    }

    fn ids(column: &[Section]) -> Vec<SectionId> {
        column.iter().map(|section| section.id).collect()
    }

    #[test]
    fn a_left_column_is_cut_where_both_halves_are_about_as_tall() {
        let spread = spread_tab(tab(vec![
            vec![
                card(SectionId::MainZone, 6),
                card(SectionId::Signal, 1),
                card(SectionId::Sound, 4),
            ],
            Vec::new(),
        ]));
        assert_eq!(ids(&spread.columns[0]), [SectionId::MainZone]);
        assert_eq!(
            ids(&spread.columns[1]),
            [SectionId::Signal, SectionId::Sound]
        );
    }

    #[test]
    fn two_cards_go_one_to_each_column() {
        let spread = spread_tab(tab(vec![
            vec![card(SectionId::MainZone, 1), card(SectionId::Signal, 9)],
            Vec::new(),
        ]));
        assert_eq!(ids(&spread.columns[0]), [SectionId::MainZone]);
        assert_eq!(ids(&spread.columns[1]), [SectionId::Signal]);
    }

    #[test]
    fn a_right_column_the_user_filled_is_kept() {
        let placed = tab(vec![
            vec![card(SectionId::MainZone, 6), card(SectionId::Signal, 1)],
            vec![card(SectionId::Sound, 4)],
        ]);
        assert_eq!(spread_tab(placed.clone()), placed);
    }

    #[test]
    fn a_single_card_stays_alone() {
        let single = tab(vec![vec![card(SectionId::Sound, 4)], Vec::new()]);
        assert_eq!(spread_tab(single.clone()), single);
    }

    #[test]
    fn the_signal_line_stays_left_and_does_not_count() {
        let spread = spread_tab(tab(vec![
            vec![
                card(SectionId::SignalLine, 1),
                card(SectionId::MainZone, 3),
                card(SectionId::Signal, 3),
            ],
            Vec::new(),
        ]));
        assert_eq!(
            ids(&spread.columns[0]),
            [SectionId::SignalLine, SectionId::MainZone]
        );
        assert_eq!(ids(&spread.columns[1]), [SectionId::Signal]);
    }

    #[test]
    fn the_signal_line_and_one_card_stay_in_one_column() {
        let single = tab(vec![
            vec![card(SectionId::SignalLine, 1), card(SectionId::Sound, 4)],
            Vec::new(),
        ]);
        assert_eq!(spread_tab(single.clone()), single);
    }

    #[test]
    fn rows_of_sub_sections_count_towards_a_cards_height() {
        let mut tall = card(SectionId::Sound, 1);
        tall.subsections = vec![card(SectionId::SoundDetails, 8)];
        let spread = spread_tab(tab(vec![
            vec![
                tall,
                card(SectionId::MainZone, 2),
                card(SectionId::Signal, 2),
            ],
            Vec::new(),
        ]));
        assert_eq!(ids(&spread.columns[0]), [SectionId::Sound]);
    }

    fn with_subsections(id: SectionId, rows: usize, subsections: Vec<Section>) -> Section {
        Section {
            subsections,
            ..card(id, rows)
        }
    }

    #[test]
    fn a_single_card_gives_its_later_sub_sections_to_the_right() {
        let signal = with_subsections(
            SectionId::Signal,
            5,
            vec![
                card(SectionId::InputSignal, 4),
                card(SectionId::ActiveSpeakers, 4),
            ],
        );
        let spread = spread_tab(tab(vec![vec![signal], Vec::new()]));
        assert_eq!(ids(&spread.columns[0]), [SectionId::Signal]);
        assert!(spread.columns[0][0].subsections.is_empty());
        assert_eq!(
            ids(&spread.columns[1]),
            [SectionId::InputSignal, SectionId::ActiveSpeakers]
        );
    }

    #[test]
    fn a_single_card_keeps_early_sub_sections_when_they_balance() {
        let sound = with_subsections(
            SectionId::Sound,
            1,
            vec![
                card(SectionId::Audyssey, 6),
                card(SectionId::SoundDetails, 6),
            ],
        );
        let spread = spread_tab(tab(vec![vec![sound], Vec::new()]));
        assert_eq!(
            ids(&spread.columns[0][0].subsections),
            [SectionId::Audyssey]
        );
        assert_eq!(ids(&spread.columns[1]), [SectionId::SoundDetails]);
    }

    #[test]
    fn the_signal_line_stays_left_beside_a_split_card() {
        let signal = with_subsections(
            SectionId::Signal,
            2,
            vec![card(SectionId::ActiveSpeakers, 4)],
        );
        let spread = spread_tab(tab(vec![
            vec![card(SectionId::SignalLine, 1), signal],
            Vec::new(),
        ]));
        assert_eq!(
            ids(&spread.columns[0]),
            [SectionId::SignalLine, SectionId::Signal]
        );
        assert_eq!(ids(&spread.columns[1]), [SectionId::ActiveSpeakers]);
    }
}
