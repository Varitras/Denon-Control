//! Adding parts in the edit mode: every part the receiver's other tabs can show, a click puts a
//! copy on the tab being shown. A panel beside the cards, or where they need the whole width a
//! chooser that opens from the header.

use std::collections::BTreeSet;

use eframe::egui::{
    Align, Align2, Area, CollapsingHeader, Color32, Context, FontFamily, FontId, Frame, Id, Layout,
    Margin, Order, Painter, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Stroke,
    TextEdit, TextStyle, TextWrapMode, Ui, Vec2, WidgetInfo, WidgetText, pos2, vec2,
};

use super::customise::{CustomRequest, Edit};
use super::icons;
use super::theme::{FAMILY_MEDIUM, RADIUS_SMALL, RADIUS_WINDOW, Tokens, labels};
use super::widgets::{CARD_GAP, DIALOG_SCREEN_GAP, ROW_ICON_SIZE, focus_ring, text_field};
use crate::model::customisation::{copies_on, parts_inside};
use crate::model::dashboard::DashboardTab;
use crate::model::device::DeviceModel;
use crate::model::layout::{
    CustomKey, PartName, Section, TabLayout, catalogue, part_name, spans_columns,
};
use crate::model::order::section_within;
use crate::text::{Language, Text, add_to_title, tr};

/// Where the search text is kept between frames.
const SEARCH_ID: &str = "add-parts-search";
const SEARCH_MARGIN: Vec2 = Vec2::new(7.0, 4.0);
const PANEL_MARGIN: i8 = 9;
const PANEL_LIST_ID: &str = "add-parts-list";
/// Room around the search and under a card's rows before the next card.
const GROUP_GAP: f32 = 4.0;

const CHOOSER_ID: &str = "add-parts-chooser";
/// Which area the chooser shows, kept while the window is open.
const CHOOSER_AREA_ID: &str = "add-parts-chooser-area";
const CHOOSER_LIST_ID: &str = "add-parts-chooser-list";
const CHOOSER_WIDTH: f32 = 470.0;
const CHOOSER_MARGIN: i8 = 12;
const CHOOSER_LIST_HEIGHT: f32 = 420.0;
const AREA_LIST_WIDTH: f32 = 150.0;
const AREA_ENTRY_HEIGHT: f32 = 26.0;
const AREA_ENTRY_PADDING: f32 = 8.0;

const PART_ROW_HEIGHT: f32 = 25.0;
const PART_ROW_PADDING: f32 = 6.0;
/// A row of a card starts this far in; its symbol is centred in this room.
const PART_SYMBOL_ROOM: f32 = 26.0;
/// How far a row is in where the labels are words only.
const PART_INDENT: f32 = 12.0;
/// The plus or tick at the right of a row stands in the middle of this room.
const PART_MARK_ROOM: f32 = 28.0;
const PLUS_REACH: f32 = 5.0;
const PART_MARK_STROKE: f32 = 1.5;
/// The corners of the tick around the middle of its room.
const TICK: [Vec2; 3] = [
    Vec2::new(-4.0, 0.0),
    Vec2::new(-1.0, 3.5),
    Vec2::new(5.0, -3.5),
];
/// The focus ring stands outside what it marks; a scroll area would cut it at a row's edge.
const FOCUS_RING_INSET: f32 = 3.0;

/// How parts are added this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AddPlace {
    /// Not customising, or the chooser is closed.
    #[default]
    Nowhere,
    /// The panel beside the cards, this wide.
    Panel(f32),
    Chooser(ChooserPlace),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChooserPlace {
    /// The header's button it opens under.
    pub button: Rect,
    /// It opened this frame: the search gets the keyboard.
    pub opened: bool,
}

/// One part that can be added.
struct Part {
    key: CustomKey,
    /// As shown: a whole card says so.
    name: String,
    /// For a screen reader: the list, the tab and the card before the name, which tell it from
    /// the part itself and from a part of the same name on another card.
    spoken: String,
    icon: char,
    whole_card: bool,
    /// Its copy is on the shown tab already, or will be once the receiver offers it.
    present: bool,
    /// The receiver offers it now.
    available: bool,
}

/// The parts of one card, and the tab the card belongs to.
struct CardParts {
    tab: DashboardTab,
    parts: Vec<Part>,
}

/// The panel beside the cards: the search, then the other tabs' parts in areas that fold.
pub fn panel(ui: &mut Ui, edit: &mut Edit, model: &DeviceModel, shown: &TabLayout) {
    let language = edit.language;
    let tokens = Tokens::get(ui.ctx());
    let frame = Frame::new()
        .fill(tokens.card)
        .stroke(Stroke::new(1.0, tokens.card_border))
        .corner_radius(RADIUS_WINDOW)
        .inner_margin(Margin::same(PANEL_MARGIN));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.heading(tr(language, Text::AddParts));
        ui.add_space(GROUP_GAP);
        let (_, search) = search_field(ui, language);
        ui.add_space(GROUP_GAP);
        let cards = cards_of_other_tabs(edit, model, shown, &search);
        ScrollArea::vertical()
            .id_salt((PANEL_LIST_ID, model.name.as_str()))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if cards.is_empty() {
                    ui.weak(tr(language, Text::AddPartsNoMatch));
                }
                let searching = !search.trim().is_empty();
                for (index, area) in areas_of(&cards).into_iter().enumerate() {
                    let fold = Fold {
                        area,
                        shown: shown.tab,
                        searching,
                        first: index == 0,
                    };
                    folding_area(ui, language, fold, |ui| {
                        area_parts(ui, edit, &cards, area, shown.tab);
                    });
                }
            });
    });
}

/// An area of the panel and what decides whether it is folded.
struct Fold {
    area: DashboardTab,
    shown: DashboardTab,
    searching: bool,
    first: bool,
}

/// An area of the panel under its heading; the first one is open. A search opens every area and
/// leaves the folding as it was for when the search is cleared.
fn folding_area(ui: &mut Ui, language: Language, fold: Fold, add_parts: impl FnOnce(&mut Ui)) {
    let tokens = Tokens::get(ui.ctx());
    let title = tr(language, fold.area.title());
    let header = CollapsingHeader::new(RichText::new(title).color(tokens.text))
        .id_salt((fold.shown, fold.area, fold.searching))
        .default_open(fold.first)
        .open(fold.searching.then_some(true))
        .show_unindented(ui, add_parts)
        .header_response;
    let spoken = format!("{}: {title}", tr(language, Text::AddParts));
    header.widget_info(|| WidgetInfo::labeled(Role::DisclosureTriangle, true, &spoken));
}

/// The chooser under the header's button, over the dashboard and under every dialog and menu:
/// the areas at the left, the chosen one's parts at the right. It stays open while parts are
/// added.
pub fn chooser(
    ctx: &Context,
    edit: &mut Edit,
    model: &DeviceModel,
    shown: &TabLayout,
    place: ChooserPlace,
) {
    let language = edit.language;
    let window = ctx.content_rect().shrink(DIALOG_SCREEN_GAP);
    let width = CHOOSER_WIDTH.min(window.width());
    let left = place.button.left().min(window.right() - width);
    let left = left.max(window.left());
    let top = place.button.bottom() + DIALOG_SCREEN_GAP;
    Area::new(Id::unique(CHOOSER_ID))
        .order(Order::Middle)
        .fixed_pos(pos2(left, top))
        .show(ctx, |ui| {
            let frame = Frame::popup(ui.style()).inner_margin(Margin::same(CHOOSER_MARGIN));
            let edges = frame.total_margin().sum();
            frame.show(ui, |ui| {
                ui.set_width(width - edges.x);
                chooser_head(ui, edit, shown.tab);
                ui.add_space(GROUP_GAP);
                if place.opened {
                    forget_search(ctx);
                }
                let (field, search) = search_field(ui, language);
                if place.opened {
                    field.request_focus();
                }
                ui.add_space(GROUP_GAP);
                let cards = cards_of_other_tabs(edit, model, shown, &search);
                let room = window.bottom() - edges.y / 2.0 - ui.cursor().top();
                let size = vec2(ui.available_width(), room.min(CHOOSER_LIST_HEIGHT));
                ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Min), |ui| {
                    ui.set_min_size(size);
                    chooser_lists(ui, edit, &cards, shown.tab, size.y);
                });
            });
        });
}

/// The title names the shown tab, so after a change of the tab it says where parts go now.
fn chooser_head(ui: &mut Ui, edit: &mut Edit, shown: DashboardTab) {
    let language = edit.language;
    ui.horizontal(|ui| {
        ui.heading(add_to_title(language, tr(language, shown.title())));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(tr(language, Text::Close)).clicked() {
                edit.stop_adding = true;
            }
        });
    });
}

fn chooser_lists(
    ui: &mut Ui,
    edit: &mut Edit,
    cards: &[CardParts],
    shown: DashboardTab,
    height: f32,
) {
    let language = edit.language;
    let areas = areas_of(cards);
    let id = Id::unique(CHOOSER_AREA_ID);
    let picked = ui.data(|data| data.get_temp::<DashboardTab>(id));
    let current = picked
        .filter(|area| areas.contains(area))
        .or(areas.first().copied());
    let Some(current) = current else {
        ui.weak(tr(language, Text::AddPartsNoMatch));
        return;
    };
    let top_down = Layout::top_down(Align::Min);
    ui.allocate_ui_with_layout(vec2(AREA_LIST_WIDTH, height), top_down, |ui| {
        ui.set_width(AREA_LIST_WIDTH);
        for area in areas {
            let addable = addable_in(cards, area);
            if area_entry(ui, language, area, addable, area == current) {
                ui.data_mut(|data| data.insert_temp(id, area));
            }
        }
    });
    ui.add_space(CARD_GAP);
    ui.allocate_ui_with_layout(vec2(ui.available_width(), height), top_down, |ui| {
        ScrollArea::vertical()
            .id_salt((CHOOSER_LIST_ID, current))
            .max_height(height)
            .auto_shrink([false, false])
            .show(ui, |ui| area_parts(ui, edit, cards, current, shown));
    });
}

/// How many parts of `area` can still be added.
fn addable_in(cards: &[CardParts], area: DashboardTab) -> usize {
    cards
        .iter()
        .filter(|card| card.tab == area)
        .flat_map(|card| &card.parts)
        .filter(|part| !part.present)
        .count()
}

/// One area in the chooser's list with how many of its parts can still be added. Returns whether
/// it was chosen.
fn area_entry(
    ui: &mut Ui,
    language: Language,
    area: DashboardTab,
    addable: usize,
    chosen: bool,
) -> bool {
    let tokens = Tokens::get(ui.ctx());
    let title = tr(language, area.title());
    let size = vec2(ui.available_width(), AREA_ENTRY_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let unit = if addable == 1 {
        Text::AddablePart
    } else {
        Text::AddableParts
    };
    let spoken = format!("{title}, {addable} {}", tr(language, unit));
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, chosen, &spoken));
    let marked = chosen || response.hovered();
    let colour = if marked { tokens.text } else { tokens.text_dim };
    let radius = f32::from(RADIUS_SMALL);
    let painter = ui.painter();
    if marked {
        painter.rect_filled(rect, radius, tokens.hover);
    }
    let inner = rect.shrink2(vec2(AREA_ENTRY_PADDING, 0.0));
    let body = TextStyle::Body.resolve(ui.style());
    let small = TextStyle::Small.resolve(ui.style());
    painter.text(
        inner.left_center(),
        Align2::LEFT_CENTER,
        title,
        body,
        colour,
    );
    let count = inner.right_center();
    painter.text(count, Align2::RIGHT_CENTER, addable, small, colour);
    if response.has_focus() {
        focus_ring(ui, rect.shrink(FOCUS_RING_INSET), radius);
    }
    response.clicked()
}

/// The search field, with an example inside it and its name for a screen reader; also returns
/// the text it holds.
fn search_field(ui: &mut Ui, language: Language) -> (Response, String) {
    let id = Id::unique(SEARCH_ID);
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let field = TextEdit::singleline(&mut text)
        .hint_text(tr(language, Text::AddPartsHint))
        .desired_width(f32::INFINITY)
        .margin(SEARCH_MARGIN);
    let response = text_field(ui, field);
    let name = tr(language, Text::Search);
    response.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, name));
    ui.data_mut(|data| data.insert_temp(id, text.clone()));
    (response, text)
}

/// The list starts with every part each time it is opened.
pub fn forget_search(ctx: &Context) {
    ctx.data_mut(|data| data.remove_temp::<String>(Id::unique(SEARCH_ID)));
}

/// The tabs `cards` belong to, in their order.
fn areas_of(cards: &[CardParts]) -> Vec<DashboardTab> {
    let mut areas: Vec<DashboardTab> = cards.iter().map(|card| card.tab).collect();
    areas.dedup();
    areas
}

/// Every part that matches `search`, card by card. What the shown tab has by itself is left out:
/// there is nothing to add.
fn cards_of_other_tabs(
    edit: &Edit,
    model: &DeviceModel,
    shown: &TabLayout,
    search: &str,
) -> Vec<CardParts> {
    // What the strip above the tabs shows cannot be added: it would not appear.
    let offered = edit.strip.without_parts(edit.layout.clone());
    let keys = KeysNow {
        on_tab: keys_of(std::slice::from_ref(shown)),
        stored: stored_for(edit, shown.tab),
        offered: keys_of(&offered),
    };
    let mut cards = Vec::new();
    for tab in edit.strip.without_parts(catalogue(model)) {
        if tab.tab == shown.tab {
            continue;
        }
        let listed = tab.columns.iter().flatten();
        for card in listed.filter(|card| !spans_columns(card.id)) {
            let parts = parts_of(edit, tab.tab, card, search, &offered, &keys);
            if !parts.is_empty() {
                cards.push(CardParts {
                    tab: tab.tab,
                    parts,
                });
            }
        }
    }
    cards
}

/// The keys an entry's state is read from.
struct KeysNow {
    /// Drawn on the shown tab.
    on_tab: BTreeSet<String>,
    /// Copied onto the shown tab, whether the receiver offers them now or not.
    stored: BTreeSet<String>,
    /// Offered by the receiver on any tab.
    offered: BTreeSet<String>,
}

fn stored_for(edit: &Edit, shown: DashboardTab) -> BTreeSet<String> {
    match shown {
        DashboardTab::Home => edit.customisation.cloned().unwrap_or_default().home_keys(),
        tab => copies_on(edit.customisation, tab),
    }
}

fn parts_of(
    edit: &Edit,
    tab: DashboardTab,
    card: &Section,
    search: &str,
    offered: &[TabLayout],
    keys: &KeysNow,
) -> Vec<Part> {
    let language = edit.language;
    let tab_title = tr(language, tab.title());
    let card_name = edit.name(&CustomKey::Section(card.id));
    let group = format!("{tab_title} › {card_name}");
    let offered_card = offered_card(offered, card);
    let mut parts = Vec::new();
    for key in keys_in(card) {
        let plain = edit.name(&key);
        if !matches(search, &group, &plain) {
            continue;
        }
        let whole_card = matches!(key, CustomKey::Section(_));
        let name = if whole_card {
            format!("{plain} ({})", tr(language, Text::WholeCard))
        } else {
            plain
        };
        let available = keys.offered.contains(&key.key());
        let present =
            is_present(&key, offered_card, &keys.on_tab) || is_stored(&key, card, &keys.stored);
        parts.push(Part {
            spoken: format!("{}: {group} › {name}", tr(language, Text::AddParts)),
            icon: symbol_of(&key),
            present,
            available,
            whole_card,
            name,
            key,
        });
    }
    parts
}

/// The symbol the part's row has on the dashboard.
fn symbol_of(key: &CustomKey) -> char {
    let symbol = match part_name(key) {
        PartName::Text(text) | PartName::Numbered(text, _) => icons::for_text(text),
        PartName::Token(_) => Some(icons::SPEAKER),
    };
    symbol.unwrap_or(icons::GENERIC)
}

/// Case-insensitive part of the entry's name or of its group "tab › card".
fn matches(search: &str, group: &str, name: &str) -> bool {
    let wanted = search.trim().to_lowercase();
    wanted.is_empty()
        || name.to_lowercase().contains(&wanted)
        || group.to_lowercase().contains(&wanted)
}

/// The card, then its rows, then each sub-section the same way.
fn keys_in(section: &Section) -> Vec<CustomKey> {
    let mut keys = vec![CustomKey::Section(section.id)];
    keys.extend(section.items.iter().cloned().map(CustomKey::Item));
    keys.extend(section.subsections.iter().flat_map(keys_in));
    keys
}

/// A row is present when it is drawn on the tab; a card or sub-section when it is drawn with
/// everything inside it, so a card shown with one copied row can still be added whole.
/// Completeness is measured against what the receiver offers now, not the whole catalogue.
fn is_present(key: &CustomKey, card: Option<&Section>, on_tab: &BTreeSet<String>) -> bool {
    if !on_tab.contains(&key.key()) {
        return false;
    }
    let CustomKey::Section(id) = key else {
        return true;
    };
    let Some(section) = card.and_then(|card| section_within(card, *id)) else {
        return true;
    };
    parts_inside(section)
        .iter()
        .all(|inner| on_tab.contains(&inner.key()))
}

/// Whether the part was copied, by itself or with a card or sub-section it belongs to. The tab
/// alone does not tell: a copy is not drawn while the receiver does not offer it, nor a card
/// whose sub-sections were all moved out of it.
fn is_stored(key: &CustomKey, card: &Section, stored: &BTreeSet<String>) -> bool {
    let copied_around = || {
        sections_in(card)
            .filter(|section| stored.contains(&CustomKey::Section(section.id).key()))
            .any(|section| parts_inside(section).contains(key))
    };
    stored.contains(&key.key()) || copied_around()
}

fn sections_in(card: &Section) -> impl Iterator<Item = &Section> {
    keys_in(card).into_iter().filter_map(move |key| match key {
        CustomKey::Section(id) => section_within(card, id),
        _ => None,
    })
}

/// The rows of `area`; a click asks for the part on the `shown` tab.
fn area_parts(
    ui: &mut Ui,
    edit: &mut Edit,
    cards: &[CardParts],
    area: DashboardTab,
    shown: DashboardTab,
) {
    for card in cards.iter().filter(|card| card.tab == area) {
        for part in &card.parts {
            if !part_row(ui, edit.language, part) {
                continue;
            }
            let key = part.key.clone();
            edit.requests.push(match shown {
                DashboardTab::Home => CustomRequest::Collect(key),
                tab => CustomRequest::AddToTab { key, tab },
            });
        }
        ui.add_space(GROUP_GAP);
    }
}

/// A row as wide as the list and a button as a whole, with a plus at the right, or a tick once
/// the part was added. Returns whether it was clicked.
fn part_row(ui: &mut Ui, language: Language, part: &Part) -> bool {
    let can_add = !part.present;
    let sense = if can_add {
        Sense::click()
    } else {
        Sense::hover()
    };
    let size = vec2(ui.available_width(), PART_ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, can_add, &part.spoken));
    let present = part.present.then(|| tr(language, Text::Present));
    let not_offered = (!part.available).then(|| tr(language, Text::NotAvailableNow));
    let state: Vec<&str> = present.into_iter().chain(not_offered).collect();
    if !state.is_empty() {
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_description(state.join(". "));
        });
    }
    let cut = paint_part(ui, part, rect, can_add && response.hovered());
    if response.has_focus() {
        focus_ring(ui, rect.shrink(FOCUS_RING_INSET), f32::from(RADIUS_SMALL));
    }
    let clicked = response.clicked();
    let whole_name = cut.then_some(part.name.as_str());
    let hints: Vec<&str> = whole_name.into_iter().chain(not_offered).collect();
    if !hints.is_empty() {
        response.on_hover_text(hints.join("\n"));
    }
    clicked
}

/// Returns whether the name had to be cut.
fn paint_part(ui: &Ui, part: &Part, rect: Rect, hovered: bool) -> bool {
    let tokens = Tokens::get(ui.ctx());
    let painter = ui.painter();
    if hovered {
        painter.rect_filled(rect, f32::from(RADIUS_SMALL), tokens.hover);
    }
    let left = rect.left() + PART_ROW_PADDING;
    let middle = rect.center().y;
    let shows_symbol = !part.whole_card && labels(ui.ctx()).shows_symbols();
    if shows_symbol {
        let place = pos2(left + PART_SYMBOL_ROOM / 2.0, middle);
        let font = FontId::proportional(ROW_ICON_SIZE);
        let colour = tokens.text_faint;
        painter.text(place, Align2::CENTER_CENTER, part.icon, font, colour);
    }
    let indent = match (part.whole_card, shows_symbol) {
        (true, _) => 0.0,
        (false, true) => PART_SYMBOL_ROOM,
        (false, false) => PART_INDENT,
    };
    let faint = part.present || !part.available;
    let colour = match (faint, part.whole_card) {
        (true, _) => tokens.text_faint,
        (false, true) => tokens.text,
        (false, false) => tokens.text_dim,
    };
    let mut name = RichText::new(&part.name);
    if part.whole_card {
        name = name.family(FontFamily::Name(FAMILY_MEDIUM.into()));
    }
    let room = rect.right() - PART_MARK_ROOM - left - indent;
    let cut = Some(TextWrapMode::Truncate);
    let galley = WidgetText::from(name).into_galley(ui, cut, room, TextStyle::Body);
    let was_cut = galley.elided;
    let place = pos2(left + indent, middle - galley.size().y / 2.0);
    painter.galley(place, galley, colour);
    let mark = pos2(rect.right() - PART_MARK_ROOM / 2.0, middle);
    match (part.present, hovered) {
        (true, _) => paint_tick(painter, mark, tokens.success),
        (false, true) => paint_plus(painter, mark, tokens.text),
        (false, false) => paint_plus(painter, mark, tokens.text_dim),
    }
    was_cut
}

fn paint_tick(painter: &Painter, middle: Pos2, colour: Color32) {
    let corners = TICK.map(|corner| middle + corner);
    painter.line(corners.to_vec(), Stroke::new(PART_MARK_STROKE, colour));
}

fn paint_plus(painter: &Painter, middle: Pos2, colour: Color32) {
    let stroke = Stroke::new(PART_MARK_STROKE, colour);
    let across = middle.x - PLUS_REACH..=middle.x + PLUS_REACH;
    let down = middle.y - PLUS_REACH..=middle.y + PLUS_REACH;
    painter.hline(across, middle.y, stroke);
    painter.vline(middle.x, down, stroke);
}

/// The card as the receiver offers it now, if it offers it at all.
fn offered_card<'a>(offered: &'a [TabLayout], card: &Section) -> Option<&'a Section> {
    offered
        .iter()
        .flat_map(|tab| tab.columns.iter().flatten())
        .find(|candidate| candidate.id == card.id)
}

fn keys_of(layout: &[TabLayout]) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    for section in layout.iter().flat_map(|tab| tab.columns.iter().flatten()) {
        keys.insert(CustomKey::Section(section.id).key());
        keys.extend(parts_inside(section).iter().map(CustomKey::key));
    }
    keys
}
