//! The cards of the overview window: label and value rows, and tables.

use std::ops::Range;

use eframe::egui::{
    self, Align, Label, Layout, Response, RichText, Role, ScrollArea, Sense, TextStyle,
    TextWrapMode, Ui, Vec2, WidgetInfo, WidgetText, vec2,
};

use super::setup_overview::title_text;
use super::theme::{RADIUS_SMALL, Tokens};
use super::widgets::{CARD_GAP, UNKNOWN_VALUE, card, section_label};
use crate::model::dirac_heading::{ColumnHeading, column_headings};
use crate::model::overview_cards::{Block, Card, Row, Table};
use crate::text::{Language, Text, tr};

/// Two columns of cards from this width on.
const TWO_CARDS_WIDTH: f32 = 760.0;
/// A table with more value columns than this takes both card columns.
const NARROW_TABLE_COLUMNS: usize = 2;
const ROW_HEIGHT: f32 = 21.0;
const CELL_GAP: f32 = 14.0;
/// A heading longer than this breaks into lines.
const HEADING_WIDTH: f32 = 96.0;
const INDENTATION_WIDTH: f32 = 14.0;
/// Narrowest room left for a value beside its label.
const VALUE_MINIMUM_WIDTH: f32 = 60.0;
/// How far a stripe reaches past the text of its row.
const STRIPE_MARGIN: f32 = 4.0;
/// A card's margins, title and gap, in rows, for sharing the cards out.
const CARD_CHROME_ROWS: usize = 2;
/// Adding up column widths is off by less than this.
const WIDTH_TOLERANCE: f32 = 1.0;

pub(super) fn area_cards(ui: &mut Ui, language: Language, cards: &[Card]) {
    let two = ui.available_width() >= TWO_CARDS_WIDTH;
    for run in runs(cards) {
        let start = run.start;
        let run = &cards[run];
        let takes_both = matches!(run, [only] if is_wide(only));
        ui.push_id(start, |ui| {
            if !two || takes_both {
                column(ui, language, run);
                return;
            }
            let gap = ui.spacing().item_spacing.x;
            let width = (ui.available_width() - gap) / 2.0;
            ui.horizontal_top(|ui| {
                for half in in_halves(run) {
                    let size = vec2(width, 0.0);
                    ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                        ui.set_width(width);
                        column(ui, language, half);
                    });
                }
            });
        });
    }
}

fn column<'card>(ui: &mut Ui, language: Language, cards: impl IntoIterator<Item = &'card Card>) {
    for (index, shown) in cards.into_iter().enumerate() {
        let title = title_text(&shown.title, language);
        ui.push_id(index, |ui| {
            card(ui, title, |ui| blocks(ui, language, &shown.blocks));
        });
        ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
    }
}

/// A card whose table needs both columns.
fn is_wide(card: &Card) -> bool {
    fn wide(block: &Block) -> bool {
        match block {
            Block::Row(_) => false,
            Block::Table(table) => table.columns.len() > NARROW_TABLE_COLUMNS,
            Block::Group(_, inner) => inner.iter().any(wide),
        }
    }
    card.blocks.iter().any(wide)
}

/// Neighbouring cards drawn together: one wide card, or the narrow ones between two wide ones.
fn runs(cards: &[Card]) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (index, shown) in cards.iter().enumerate() {
        match runs.last_mut() {
            Some(run) if !is_wide(shown) && !is_wide(&cards[run.start]) => run.end = index + 1,
            _ => runs.push(index..index + 1),
        }
    }
    runs
}

/// The cards of a run over two columns: each goes below the shorter one, so their order still
/// reads from left to right and top to bottom.
fn in_halves(cards: &[Card]) -> [Vec<&Card>; 2] {
    let mut halves = [Vec::new(), Vec::new()];
    let mut heights = [0, 0];
    for card in cards {
        let shorter = usize::from(heights[1] < heights[0]);
        heights[shorter] += card.rows() + CARD_CHROME_ROWS;
        halves[shorter].push(card);
    }
    halves
}

fn blocks(ui: &mut Ui, language: Language, shown: &[Block]) {
    for (index, block) in shown.iter().enumerate() {
        ui.push_id(index, |ui| match block {
            Block::Row(row) => value_line(ui, row),
            Block::Table(content) => table(ui, language, content),
            Block::Group(title, inner) => {
                if index > 0 {
                    ui.add_space(ui.spacing().item_spacing.y);
                }
                group(ui, language, title, inner);
            }
        });
    }
}

fn group(ui: &mut Ui, language: Language, title: &str, inner: &[Block]) {
    if !title.is_empty() {
        section_label(ui, title);
    }
    let holds_groups = inner.iter().any(|block| matches!(block, Block::Group(..)));
    if holds_groups {
        ui.indent(title, |ui| blocks(ui, language, inner));
        return;
    }
    blocks(ui, language, inner);
}

fn value_text(tokens: &Tokens, value: Option<&String>) -> RichText {
    match value {
        Some(value) => RichText::new(value).monospace(),
        None => RichText::new(UNKNOWN_VALUE)
            .monospace()
            .color(tokens.text_faint),
    }
}

pub(super) fn width_of(ui: &Ui, text: RichText) -> f32 {
    let wrap = Some(TextWrapMode::Extend);
    let galley = WidgetText::from(text).into_galley(ui, wrap, f32::INFINITY, TextStyle::Body);
    galley.size().x
}

/// The dimmed label and its value at the right; a long one breaks instead of running over.
fn value_line(ui: &mut Ui, row: &Row) {
    let tokens = Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.add_space(row.indentation as f32 * INDENTATION_WIDTH);
        let room = (ui.available_width() - VALUE_MINIMUM_WIDTH).max(VALUE_MINIMUM_WIDTH);
        let label = RichText::new(&row.label).color(tokens.text_dim);
        if width_of(ui, label.clone()) > room {
            let size = vec2(room, ui.spacing().interact_size.y);
            ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
                ui.add(Label::new(label).wrap());
            });
        } else {
            ui.label(label);
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for value in row.values.iter().rev() {
                ui.add(Label::new(value_text(&tokens, value.as_ref())).wrap());
            }
        });
    });
}

/// A table wider than its card scrolls sideways.
fn table(ui: &mut Ui, language: Language, table: &Table) {
    let widths = column_widths(ui, language, table);
    let needed: f32 = widths.iter().sum();
    if needed <= ui.available_width() + WIDTH_TOLERANCE {
        ui.scope(|ui| table_rows(ui, language, table, &widths));
        return;
    }
    ScrollArea::horizontal()
        .id_salt("overview-table")
        .show(ui, |ui| table_rows(ui, language, table, &widths));
}

/// The heading of the first column.
fn corner(table: &Table, language: Language) -> &'static str {
    if table.per_source {
        tr(language, Text::InputsSource)
    } else {
        ""
    }
}

/// The text over each value column. A Dirac slot takes two lines of its own, so the slots of one
/// table look alike however long their names are.
fn heading_texts(table: &Table, language: Language) -> Vec<String> {
    let headings = column_headings(&table.columns).into_iter();
    headings
        .map(|heading| match heading {
            ColumnHeading::Printed(title) => title.to_owned(),
            ColumnHeading::DiracOff => tr(language, Text::DiracOff).to_owned(),
            ColumnHeading::DiracSlot {
                number,
                name,
                filter_type,
            } => {
                let slot = tr(language, Text::OverviewDiracSlot);
                format!("{slot} {number}\n{name} ({filter_type})")
            }
        })
        .collect()
}

/// Each column as wide as its longest entry, the room left over shared out.
fn column_widths(ui: &Ui, language: Language, table: &Table) -> Vec<f32> {
    let tokens = Tokens::get(ui.ctx());
    let heading = |text: &str| {
        let has_own_lines = text.contains('\n');
        if has_own_lines {
            return width_of(ui, RichText::new(text));
        }
        let words = text
            .split(' ')
            .map(|word| width_of(ui, RichText::new(word)));
        let longest_word = words.fold(0.0, f32::max);
        width_of(ui, RichText::new(text))
            .min(HEADING_WIDTH)
            .max(longest_word)
    };
    let labels = table.rows.iter().map(|row| {
        width_of(ui, RichText::new(&row.label)) + row.indentation as f32 * INDENTATION_WIDTH
    });
    let label_width = labels.fold(heading(corner(table, language)), f32::max);
    let mut widths = vec![label_width.ceil() + CELL_GAP];
    for (index, column) in heading_texts(table, language).iter().enumerate() {
        let values = table.rows.iter().map(|row| {
            let value = row.values.get(index).and_then(Option::as_ref);
            width_of(ui, value_text(&tokens, value))
        });
        widths.push(values.fold(heading(column), f32::max).ceil() + CELL_GAP);
    }
    let spare = ui.available_width() - widths.iter().sum::<f32>();
    if spare > 0.0 {
        let share = spare / widths.len() as f32;
        widths.iter_mut().for_each(|width| *width += share);
    }
    widths
}

fn cell(ui: &mut Ui, width: f32, height: f32, text: RichText) -> Response {
    aligned_cell(ui, vec2(width, height), Align::Center, text)
}

fn aligned_cell(ui: &mut Ui, size: Vec2, align: Align, text: RichText) -> Response {
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let inner = rect.with_max_x(rect.right() - CELL_GAP);
    let layout = Layout::left_to_right(align);
    let builder = egui::UiBuilder::new().max_rect(inner).layout(layout);
    ui.new_child(builder).add(Label::new(text).wrap())
}

/// A value with its row and column for a screen reader, which reads one cell at a time.
fn spoken_cell(table: &Table, row: &Row, index: usize) -> String {
    let value = row.values.get(index).and_then(Option::as_deref);
    let names = std::iter::once(row.label.as_str()).chain(table.headings_over(index));
    let names: Vec<&str> = names.collect();
    format!("{}: {}", names.join(", "), value.unwrap_or(UNKNOWN_VALUE))
}

/// The height the longest heading takes once broken into lines.
fn heading_height(ui: &Ui, headings: &[String], widths: &[f32]) -> f32 {
    let heights = headings.iter().zip(&widths[1..]).map(|(column, width)| {
        let text = WidgetText::from(RichText::new(column));
        let wrap = Some(TextWrapMode::Wrap);
        let galley = text.into_galley(ui, wrap, width - CELL_GAP, TextStyle::Body);
        galley.size().y
    });
    heights.fold(ROW_HEIGHT, f32::max)
}

fn headings(ui: &mut Ui, language: Language, table: &Table, widths: &[f32]) {
    let tokens = Tokens::get(ui.ctx());
    if !table.groups.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(widths[0]);
            let mut next = 1;
            for (title, count) in &table.groups {
                let width = widths[next..next + count].iter().sum();
                let title = RichText::new(title).color(tokens.text_dim);
                cell(ui, width, ROW_HEIGHT, title);
                next += count;
            }
        });
    }
    let columns = heading_texts(table, language);
    let height = heading_height(ui, &columns, widths);
    ui.horizontal(|ui| {
        let columns = columns.iter().map(String::as_str);
        let texts = std::iter::once(corner(table, language)).chain(columns);
        for (text, width) in texts.zip(widths) {
            let text = RichText::new(text).color(tokens.text_faint);
            aligned_cell(ui, vec2(*width, height), Align::Min, text);
        }
    });
}

fn table_rows(ui: &mut Ui, language: Language, table: &Table, widths: &[f32]) {
    let tokens = Tokens::get(ui.ctx());
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ui.spacing_mut().interact_size.y = ROW_HEIGHT;
    headings(ui, language, table, widths);
    for (index, row) in table.rows.iter().enumerate() {
        if index % 2 == 0 {
            let size = vec2(widths.iter().sum(), ROW_HEIGHT);
            let line = egui::Rect::from_min_size(ui.cursor().min, size);
            let stripe = line.expand2(vec2(STRIPE_MARGIN, 0.0));
            ui.painter()
                .rect_filled(stripe, f32::from(RADIUS_SMALL), tokens.field);
        }
        ui.horizontal(|ui| {
            let indentation = row.indentation as f32 * INDENTATION_WIDTH;
            ui.add_space(indentation);
            let label = RichText::new(&row.label).color(tokens.text_dim);
            cell(ui, widths[0] - indentation, ROW_HEIGHT, label);
            for (index, (value, width)) in row.values.iter().zip(&widths[1..]).enumerate() {
                let text = value_text(&tokens, value.as_ref());
                cell(ui, *width, ROW_HEIGHT, text).widget_info(|| {
                    WidgetInfo::labeled(Role::Label, true, spoken_cell(table, row, index))
                });
            }
        });
    }
}
