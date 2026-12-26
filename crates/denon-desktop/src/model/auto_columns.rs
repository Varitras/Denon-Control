//! More columns when the window has room: a tab whose cards all stand in the
//! left column is shown with its cards spread over both, in their order; a single large card
//! gives its later sub-sections to the right column. A wide window shows the tab in three
//! columns, for the eye only: the arrangement and Customise know two.

use crate::model::customisation::parts_inside;
use crate::model::layout::{
    ItemId, LEFT_COLUMN, Section, SectionId, TabLayout, own_rows, spans_columns,
};

/// Below this width a tab's columns are stacked, and the player header puts the volume under the
/// title.
pub const STACK_BELOW_WIDTH: f32 = 900.0;
/// A wide window shows a tab in this many columns.
pub const WIDE_COLUMNS: usize = 3;

/// When three columns look better than two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnLimits {
    /// With a column shorter than this part of the tallest, three columns look emptier than two.
    shortest_divisor: usize,
}

impl ColumnLimits {
    /// Cards with frames.
    pub const CLASSIC: Self = Self {
        shortest_divisor: 3,
    };
    /// Cards without frames: a short column shows no empty space, and without the player's rows
    /// most columns are short beside the queue.
    pub const PLAYER_HEADER: Self = Self {
        shortest_divisor: 5,
    };
}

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

/// The tab with the cards of its columns over [`WIDE_COLUMNS`], in reading order: the left column
/// first, then the right one. Unchanged where that leaves a column empty or much shorter than
/// the others. Cards spanning the columns (the signal line) go to the left column and do not
/// count.
pub fn widen_tab(tab: TabLayout, limits: ColumnLimits) -> TabLayout {
    let (mut spanning, cards): (Vec<Section>, Vec<Section>) = tab
        .columns
        .iter()
        .flatten()
        .cloned()
        .partition(|section| spans_columns(section.id));
    let Some(mut columns) = three_columns(cards, limits) else {
        return tab;
    };
    spanning.append(&mut columns[LEFT_COLUMN]);
    columns[LEFT_COLUMN] = spanning;
    TabLayout {
        tab: tab.tab,
        columns: columns.into(),
    }
}

fn three_columns(
    cards: Vec<Section>,
    limits: ColumnLimits,
) -> Option<[Vec<Section>; WIDE_COLUMNS]> {
    let mut left = in_pieces(cards);
    let heights: Vec<usize> = left.iter().map(drawn_height).collect();
    let (first, second) = two_cuts(&heights)?;
    let column_heights = thirds(&heights, first, second);
    let tallest = column_heights.into_iter().max()?;
    let shortest = column_heights.into_iter().min()?;
    if shortest * limits.shortest_divisor < tallest {
        return None;
    }
    let right = left.split_off(second);
    let middle = left.split_off(first);
    Some([left, middle, right])
}

/// The cards, the tallest of them split while there are too few for the columns.
fn in_pieces(mut cards: Vec<Section>) -> Vec<Section> {
    while cards.len() < WIDE_COLUMNS {
        let tallest = (0..cards.len())
            .filter(|&index| can_split(&cards[index]))
            .max_by_key(|&index| drawn_height(&cards[index]));
        let Some(index) = tallest else {
            break;
        };
        let (kept, moved) = split_card(cards.remove(index));
        cards.splice(index..index, kept.into_iter().chain(moved));
    }
    cards
}

/// Whether [`split_card`] leaves something in the card and takes something out. The player stays
/// whole: it has a second part only while something plays.
fn can_split(card: &Section) -> bool {
    if card.id == SectionId::NowPlaying {
        return false;
    }
    let own_rows = usize::from(!card.items.is_empty());
    !card.subsections.is_empty() && own_rows + card.subsections.len() > 1
}

/// Where to cut parts of these `heights` so the three columns are about as tall, as
/// [`cut_index`] does for two; `None` when there are fewer than three parts.
fn two_cuts(heights: &[usize]) -> Option<(usize, usize)> {
    let count = heights.len();
    (1..count)
        .flat_map(|first| (first + 1..count).map(move |second| (first, second)))
        // The sum is the same for every cut, so the smallest sum of squares is the most even.
        .min_by_key(|&(first, second)| {
            thirds(heights, first, second)
                .iter()
                .map(|height| height * height)
                .sum::<usize>()
        })
}

fn thirds(heights: &[usize], first: usize, second: usize) -> [usize; WIDE_COLUMNS] {
    [
        &heights[..first],
        &heights[first..second],
        &heights[second..],
    ]
    .map(|column| column.iter().sum())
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

/// A card's height as drawn outside Customise, in rows, its title included. Closer than
/// [`height`]: three columns side by side show a wrong guess more than two.
fn drawn_height(card: &Section) -> usize {
    if let Some(height) = player_height(card.id) {
        return height;
    }
    let rows: usize = own_rows(&card.items).map(drawn_rows).sum();
    let subsections: usize = card.subsections.iter().map(drawn_height).sum();
    1 + rows + subsections
}

/// The player's cards count as with a song on, whatever they show now: a control must not change
/// its column because the next title is a station.
fn player_height(id: SectionId) -> Option<usize> {
    match id {
        SectionId::NowPlaying => Some(10),
        SectionId::TrackDetails => Some(6),
        SectionId::Playback => Some(5),
        _ => None,
    }
}

/// How many rows a part takes, measured on the drawn cards.
fn drawn_rows(item: &ItemId) -> usize {
    match item {
        ItemId::Queue => 9,
        ItemId::HdmiTelevision => 10,
        ItemId::InputSignalGrid | ItemId::ActiveSpeakersGrid => 5,
        ItemId::Volume(_) => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::dashboard::DashboardTab;

    fn widen_tab(tab: TabLayout) -> TabLayout {
        super::widen_tab(tab, ColumnLimits::CLASSIC)
    }

    /// Without the player's rows Listen is a few rows beside the queue.
    #[test]
    fn the_header_layout_opens_a_shorter_third_column() {
        let listen = tab(vec![
            vec![
                card(SectionId::MainZone, 5),
                card(SectionId::ListenSound, 2),
            ],
            vec![with_queue(card(SectionId::Queue, 0))],
        ]);
        assert_eq!(widen_tab(listen.clone()), listen);
        let wide = super::widen_tab(listen, ColumnLimits::PLAYER_HEADER);
        assert_eq!(wide.columns.len(), WIDE_COLUMNS);
    }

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

    #[test]
    fn three_columns_take_the_cards_in_reading_order() {
        let wide = widen_tab(tab(vec![
            vec![
                card(SectionId::SignalLine, 1),
                card(SectionId::MainZone, 8),
                card(SectionId::ListenSound, 2),
            ],
            vec![
                card(SectionId::NowPlaying, 9),
                with_queue(card(SectionId::Queue, 0)),
            ],
        ]));
        assert_eq!(
            ids(&wide.columns[0]),
            [
                SectionId::SignalLine,
                SectionId::MainZone,
                SectionId::ListenSound
            ]
        );
        assert_eq!(ids(&wide.columns[1]), [SectionId::NowPlaying]);
        assert_eq!(ids(&wide.columns[2]), [SectionId::Queue]);
    }

    fn with_queue(mut card: Section) -> Section {
        card.items.push(ItemId::Queue);
        card
    }

    #[test]
    fn a_tall_card_gives_sub_sections_to_a_third_column() {
        let signal = with_subsections(
            SectionId::Signal,
            9,
            vec![
                card(SectionId::InputSignal, 4),
                card(SectionId::ActiveSpeakers, 4),
            ],
        );
        let wide = widen_tab(tab(vec![vec![signal], vec![card(SectionId::Hdmi, 12)]]));
        assert_eq!(ids(&wide.columns[0]), [SectionId::Signal]);
        assert_eq!(
            ids(&wide.columns[1]),
            [SectionId::InputSignal, SectionId::ActiveSpeakers]
        );
        assert_eq!(ids(&wide.columns[2]), [SectionId::Hdmi]);
    }

    #[test]
    fn mute_in_the_volume_row_adds_no_height() {
        let zone = denon_core::Zone::Main;
        let mut card = card(SectionId::MainZone, 0);
        card.items = vec![ItemId::Volume(zone)];
        let volume_alone = drawn_height(&card);
        card.items.push(ItemId::Mute(zone));
        assert_eq!(drawn_height(&card), volume_alone);
        card.items = vec![ItemId::Power(zone), ItemId::Mute(zone)];
        assert_eq!(drawn_height(&card), volume_alone, "two rows");
    }

    #[test]
    fn two_cards_without_sub_sections_keep_two_columns() {
        let two = tab(vec![
            vec![card(SectionId::MainZone, 6)],
            vec![card(SectionId::Sound, 6)],
        ]);
        assert_eq!(widen_tab(two.clone()), two);
    }

    /// Three columns need the shortest to be at least a third as tall as the tallest.
    #[test]
    fn a_short_third_column_is_not_opened() {
        let with_last = |rows: usize| {
            tab(vec![
                vec![card(SectionId::MainZone, 11), card(SectionId::Sound, 11)],
                vec![card(SectionId::Signal, rows)],
            ])
        };
        assert_eq!(widen_tab(with_last(2)), with_last(2));
        assert_eq!(widen_tab(with_last(3)).columns.len(), WIDE_COLUMNS);
    }

    /// A card that is only its sub-sections is not left behind empty.
    #[test]
    fn a_card_of_one_sub_section_is_not_split() {
        let signal = with_subsections(
            SectionId::Signal,
            0,
            vec![card(SectionId::ActiveSpeakers, 4)],
        );
        let two = tab(vec![vec![signal], vec![card(SectionId::MainZone, 4)]]);
        assert_eq!(widen_tab(two.clone()), two);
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
