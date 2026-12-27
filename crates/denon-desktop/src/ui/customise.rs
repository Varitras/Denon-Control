//! Hiding parts of the dashboard and collecting them on Home: a context menu on every tab,
//! section, row and chip, and the edit mode's checkboxes.

use std::collections::BTreeSet;

use eframe::egui::{
    Align, Button, Checkbox, CornerRadius, DragAndDrop, Frame, Id, LayerId, Layout, Order, Popup,
    Rect, Response, Role, Sense, SetOpenCommand, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo,
};

use super::add_parts::AddPlace;
use super::theme::Tokens;
use super::widgets::check_box;
use crate::model::customisation::{
    Customisation, can_collect, can_hide, can_remove_copy, copied_as,
};
use crate::model::dashboard::DashboardTab;
use crate::model::device::DeviceModel;
use crate::model::layout::{
    CustomKey, ItemId, PartName, SectionId, TabLayout, parent_card, part_name,
};
use crate::model::order::{
    Container, Placement, ShownTab, Step, accepts, accepts_column, can_change_column, can_move,
    container_of, is_detached, slot_of, spans_on,
};
use crate::model::player_header::HeaderStrip;
use crate::model::wide_moves::WideTab;
use crate::text::{Language, Text, tr};

/// Hidden parts in edit mode are drawn this faint.
pub const HIDDEN_OPACITY: f32 = 0.4;

/// What the user asked for while the dashboard was drawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CustomRequest {
    Hide(CustomKey),
    Show(CustomKey),
    Collect(CustomKey),
    Uncollect(CustomKey),
    /// A menu move of `key` as drawn on the `shown` tab; `skip_hidden` passes over hidden
    /// neighbours outside the edit mode, so every click shows.
    Move {
        key: CustomKey,
        step: Step,
        shown: DashboardTab,
        skip_hidden: bool,
    },
    /// A drop of `key`, dragged on the `shown` tab, into `target`.
    Place {
        key: CustomKey,
        shown: DashboardTab,
        target: Placement,
    },
    /// "To the other column" on `key` as drawn on the `shown` tab.
    ToOtherColumn {
        key: CustomKey,
        shown: DashboardTab,
        skip_hidden: bool,
    },
    /// "Back into the card" on a detached sub-section of the `shown` tab.
    BackIntoCard {
        key: CustomKey,
        shown: DashboardTab,
    },
    /// A click in the add parts panel: a copy of `key` on `tab`.
    AddToTab {
        key: CustomKey,
        tab: DashboardTab,
    },
    /// "Remove from tab" on a copy shown on `tab`.
    RemoveFromTab {
        key: CustomKey,
        tab: DashboardTab,
    },
    StartEditing,
}

/// The customisation of the shown receiver and the requests of this frame.
pub struct Edit<'a> {
    /// `None` while nothing is hidden or collected for the shown model, or its model is unknown;
    /// see `available`.
    pub customisation: Option<&'a Customisation>,
    /// The receiver has reported its model, so its parts can be hidden and collected.
    pub available: bool,
    pub editing: bool,
    pub language: Language,
    pub requests: Vec<CustomRequest>,
    /// The shown receiver's full layout, so a hide that would leave nothing is refused.
    pub layout: Vec<TabLayout>,
    /// A right click opens only the innermost part's menu: parts draw their children first.
    menu_claimed: bool,
    /// The hidden part being drawn in edit mode: its children are faint already, and their menus
    /// bring it back unless they are hidden themselves.
    faint_part: Option<CustomKey>,
    /// The Home tab is being drawn: its parts are copies, so they have no checkbox and no Hide.
    pub on_home: bool,
    /// The outermost collected part being drawn: removing it is what takes a row off Home.
    collected_part: Option<CustomKey>,
    /// The shown receiver: chips and rows move past their own kind only.
    pub model: Option<&'a DeviceModel>,
    /// The tab drawn now; a collected card moves in Home's order or in its own tab's.
    pub shown: DashboardTab,
    /// The strip above the tabs: its parts are on none of them.
    pub strip: HeaderStrip,
    /// The ordered layout with Home and nothing hidden, which moves work on.
    pub move_layout: Vec<TabLayout>,
    /// Whether one-column tabs are spread over two this frame (the setting and room for it), so
    /// moves work on the columns the user sees.
    pub spread: bool,
    /// How parts are added while customising.
    pub adding: AddPlace,
    /// Close was clicked in the chooser.
    pub stop_adding: bool,
    /// The lower edge of the tab row, set while drawing.
    pub below_tabs: f32,
    /// The shown tab is drawn in three columns: only moves that show there are offered.
    pub three_columns: bool,
    /// Parts drawn although they do not apply right now (the setting to show them greyed out).
    pub unavailable: Vec<ItemId>,
    /// The slot a dragged part hovers in this frame.
    drop_target: Option<Placement>,
    /// The cards on the shown tab that are copies from another tab.
    pub copy_cards: BTreeSet<String>,
    /// The outermost copy being drawn: like Home's parts it has no checkbox and no Hide, since
    /// hiding is per key and would take the origin away too.
    copy_part: Option<CustomKey>,
}

/// Size of the drag handle beside a part's checkbox in the edit mode.
pub(crate) const HANDLE_SIZE: Vec2 = Vec2::new(12.0, 18.0);
const HANDLE_DOT_RADIUS: f32 = 1.5;
const HANDLE_DOT_GAP: f32 = 5.0;
pub(crate) const DROP_LINE_WIDTH: f32 = 2.0;
/// An empty column's drop area while customising: about a short card high.
const DROP_AREA_HEIGHT: f32 = 80.0;
const DROP_AREA_STROKE: f32 = 1.0;
const DROP_AREA_RADIUS: u8 = 6;
/// Where the slot hovered in the last frame is kept: on the frame of the release the pointer
/// may already be gone.
const DROP_TARGET_ID: &str = "customise-drop-target";

/// A part being dragged in the edit mode.
#[derive(Clone, Debug)]
struct DragPart {
    key: CustomKey,
}

/// The move entries a part's menu offers.
struct Moves {
    offered: bool,
    earlier: bool,
    later: bool,
    /// Chips and tabs sit side by side: "left" and "right" instead of "up" and "down".
    sideways: bool,
}

impl Moves {
    const NONE: Self = Self {
        offered: false,
        earlier: false,
        later: false,
        sideways: false,
    };
}

impl<'a> Edit<'a> {
    pub fn new(
        customisation: Option<&'a Customisation>,
        available: bool,
        editing: bool,
        language: Language,
    ) -> Self {
        Self {
            customisation,
            available,
            editing,
            language,
            requests: Vec::new(),
            layout: Vec::new(),
            menu_claimed: false,
            faint_part: None,
            on_home: false,
            collected_part: None,
            model: None,
            shown: DashboardTab::default(),
            strip: HeaderStrip::default(),
            move_layout: Vec::new(),
            unavailable: Vec::new(),
            spread: false,
            adding: AddPlace::default(),
            stop_adding: false,
            below_tabs: 0.0,
            three_columns: false,
            drop_target: None,
            copy_cards: BTreeSet::new(),
            copy_part: None,
        }
    }

    /// A hidden part is drawn faint in edit mode only, and only once: inside a faint part its
    /// children are faint already.
    pub fn fades(&self, key: &CustomKey) -> bool {
        self.edits_parts() && self.is_hidden(key) && self.faint_part.is_none()
    }

    /// Parts get checkboxes: in edit mode, except on Home, whose parts are copies.
    pub fn edits_parts(&self) -> bool {
        self.editing && !self.on_home
    }

    pub fn can_hide(&self, key: &CustomKey) -> bool {
        can_hide(&self.layout, self.customisation, key)
    }

    /// The collected part that brings `key` onto Home: `key` itself, or for a detached
    /// sub-section the card it belongs to, which Home shows with the sub-section inside.
    fn collected_as(&self, key: &CustomKey) -> Option<CustomKey> {
        if self.is_collected(key) {
            return Some(key.clone());
        }
        let CustomKey::Section(id) = key else {
            return None;
        };
        let card = CustomKey::Section(parent_card(*id)?);
        self.is_collected(&card).then_some(card)
    }

    fn is_collected(&self, key: &CustomKey) -> bool {
        let untouched = Customisation::default();
        self.customisation.unwrap_or(&untouched).is_collected(key)
    }

    /// Starts dragging `key` when `response` begins a drag (edit mode only).
    pub fn start_drag(&self, ui: &Ui, response: &Response, key: &CustomKey) {
        if !response.drag_started() {
            return;
        }
        if container_of(&self.move_layout, self.shown, key).is_none() {
            return;
        }
        let part = DragPart { key: key.clone() };
        DragAndDrop::set_payload(ui.ctx(), part);
    }

    /// The handle that drags a row, card or sub-section; controls inside the part stay as they
    /// are.
    fn drag_handle(&self, ui: &mut Ui, key: &CustomKey) {
        if container_of(&self.move_layout, self.shown, key).is_none() {
            return;
        }
        // Drag only, not focusable: the menu's moves serve the keyboard.
        let (rect, response) = ui.allocate_exact_size(HANDLE_SIZE, Sense::DRAG);
        let label = format!(
            "{}: {}",
            tr(self.language, Text::DragHandle),
            self.name(key)
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
        paint_drag_handle(ui, rect);
        self.start_drag(ui, &response, key);
    }

    /// While a part of the same container is dragged over `rect` (the part `key`), marks where
    /// it would land: before or after `key`, left or right when `sideways`. Not where a window
    /// covers the part or it is scrolled out of sight.
    pub fn drop_slot(&mut self, ui: &Ui, key: &CustomKey, rect: Rect, sideways: bool) {
        let Some(dragged) = DragAndDrop::payload::<DragPart>(ui.ctx()) else {
            return;
        };
        // Parts are drawn before the card around them, so the innermost slot that takes the part
        // wins; a sub-section dragged within its card is reordered there, not detached.
        if self.drop_target.is_some() {
            return;
        }
        let Some(pointer) = ui
            .ctx()
            .pointer_latest_pos()
            .filter(|_| ui.rect_contains_pointer(rect))
        else {
            return;
        };
        let Some(model) = self.model else {
            return;
        };
        if !accepts(model, &self.move_layout, self.shown, &dragged.key, key) {
            return;
        }
        let Some((container, column, index)) = slot_of(&self.move_layout, self.shown, key) else {
            return;
        };
        let after = if sideways {
            pointer.x > rect.center().x
        } else {
            pointer.y > rect.center().y
        };
        let stroke = Stroke::new(DROP_LINE_WIDTH, Tokens::get(ui.ctx()).accent_foreground());
        let painter = ui
            .ctx()
            .layer_painter(LayerId::new(Order::Foreground, Id::unique(DROP_TARGET_ID)));
        match (sideways, after) {
            (true, false) => painter.vline(rect.left(), rect.y_range(), stroke),
            (true, true) => painter.vline(rect.right(), rect.y_range(), stroke),
            (false, false) => painter.hline(rect.x_range(), rect.top(), stroke),
            (false, true) => painter.hline(rect.x_range(), rect.bottom(), stroke),
        };
        self.drop_target = Some(Placement {
            container,
            column,
            index: index + usize::from(after),
        });
    }

    /// Ends a drag: on release the part goes to the slot hovered last.
    pub fn finish_drop(&mut self, ui: &Ui) {
        let Some(dragged) = DragAndDrop::payload::<DragPart>(ui.ctx()) else {
            return;
        };
        let id = Id::unique(DROP_TARGET_ID);
        if ui.ctx().pointer_latest_pos().is_some() {
            ui.data_mut(|data| data.insert_temp(id, self.drop_target));
        }
        if !ui.input(|input| input.pointer.any_released()) {
            return;
        }
        let target = ui
            .data_mut(|data| data.remove_temp::<Option<Placement>>(id))
            .flatten();
        DragAndDrop::clear_payload(ui.ctx());
        if let Some(target) = target {
            self.requests.push(CustomRequest::Place {
                key: dragged.key.clone(),
                shown: self.shown,
                target,
            });
        }
    }

    /// The drop area of an empty `column` while customising: a card or sub-section dragged onto
    /// it lands there.
    pub fn column_drop_area(&mut self, ui: &mut Ui, column: usize) {
        let idle = Stroke::new(DROP_AREA_STROKE, ui.visuals().weak_text_color());
        let response = Frame::new()
            .stroke(idle)
            .corner_radius(CornerRadius::same(DROP_AREA_RADIUS))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(DROP_AREA_HEIGHT);
                ui.centered_and_justified(|ui| ui.weak(tr(self.language, Text::DropHere)));
            })
            .response;
        let Some(dragged) = DragAndDrop::payload::<DragPart>(ui.ctx()) else {
            return;
        };
        let hovered = ui.rect_contains_pointer(response.rect);
        let takes = accepts_column(&self.move_layout, self.shown_tab(), &dragged.key);
        if !hovered || !takes || self.drop_target.is_some() {
            return;
        }
        let stroke = Stroke::new(DROP_LINE_WIDTH, Tokens::get(ui.ctx()).accent_foreground());
        ui.ctx()
            .layer_painter(LayerId::new(Order::Foreground, Id::unique(DROP_TARGET_ID)))
            .rect_stroke(
                response.rect,
                CornerRadius::same(DROP_AREA_RADIUS),
                stroke,
                StrokeKind::Inside,
            );
        self.drop_target = Some(Placement {
            container: Container::Tab(self.shown),
            column,
            index: 0,
        });
    }

    /// Customise draws every part, so there a menu move counts every neighbour.
    fn skips_hidden(&self) -> bool {
        !self.editing
    }

    fn shown_tab(&self) -> ShownTab {
        ShownTab {
            tab: self.shown,
            strip: self.strip,
        }
    }

    fn wide_tab(&self) -> Option<WideTab<'_>> {
        self.three_columns.then_some(WideTab {
            layout: &self.layout,
            customisation: self.customisation,
            shown: self.shown_tab(),
        })
    }

    fn moves(&self, key: &CustomKey) -> Moves {
        let Some(model) = self.model else {
            return Moves::NONE;
        };
        let skip_hidden = self.skips_hidden();
        let can = |step| {
            if let Some(wide) = self.wide_tab() {
                return wide.moved(model, key, step).is_some();
            }
            can_move(
                self.customisation,
                model,
                &self.move_layout,
                self.shown_tab(),
                key,
                step,
                skip_hidden,
            )
        };
        let spans = spans_on(&self.move_layout, self.shown, key);
        let container = container_of(&self.move_layout, self.shown, key);
        if container.is_none() && !spans {
            return Moves::NONE;
        }
        Moves {
            offered: true,
            earlier: can(Step::Earlier),
            later: can(Step::Later),
            sideways: container == Some(Container::TabBar),
        }
    }

    fn push_move(&mut self, key: &CustomKey, step: Step) {
        self.requests.push(CustomRequest::Move {
            key: key.clone(),
            step,
            shown: self.shown,
            skip_hidden: self.skips_hidden(),
        });
    }

    /// Listen's sound card and the Sound card are both called "Sound"; wherever both can stand on
    /// one tab (Home, a tab holding a copy of one of them) Listen's names its tab.
    pub fn names_listen_tab(&self) -> bool {
        let sound_copied = self
            .copy_cards
            .contains(&CustomKey::Section(SectionId::Sound).key());
        self.on_home || self.shown != DashboardTab::Listen || sound_copied
    }

    fn offers_other_column(&self, key: &CustomKey) -> bool {
        if let Some(wide) = self.wide_tab() {
            return wide.in_other_column(key).is_some();
        }
        can_change_column(
            self.customisation,
            &self.move_layout,
            self.shown_tab(),
            key,
            self.skips_hidden(),
        )
    }

    fn offers_back_into_card(&self, key: &CustomKey) -> bool {
        let shows = self
            .wide_tab()
            .is_none_or(|wide| wide.back_in_card(key).is_some());
        shows && is_detached(self.customisation, &self.move_layout, self.shown, key)
    }

    /// "To the other column" for cards and sub-sections, "Back into the card" for a detached one.
    fn column_entries(&mut self, ui: &mut Ui, key: &CustomKey) {
        let shown = self.shown;
        let skip_hidden = self.skips_hidden();
        if self.offers_other_column(key)
            && ui.button(tr(self.language, Text::ToOtherColumn)).clicked()
        {
            let key = key.clone();
            self.requests.push(CustomRequest::ToOtherColumn {
                key,
                shown,
                skip_hidden,
            });
        }
        if self.offers_back_into_card(key)
            && ui.button(tr(self.language, Text::BackIntoCard)).clicked()
        {
            let key = key.clone();
            self.requests
                .push(CustomRequest::BackIntoCard { key, shown });
        }
    }

    /// Hiding is offered on the receiver tabs only; Home goes once it is emptied.
    fn offers_hide(&self, key: &CustomKey) -> bool {
        !self.on_home
            && self.copy_part.is_none()
            && *key != CustomKey::Tab(DashboardTab::Home)
            && !self.is_greyed(key)
    }

    /// A greyed-out part is not in the arrangement: hidden, it could not be shown again until it
    /// applies.
    fn is_greyed(&self, key: &CustomKey) -> bool {
        matches!(key, CustomKey::Item(item) if self.unavailable.contains(item))
    }

    pub fn is_hidden(&self, key: &CustomKey) -> bool {
        // A copy shows whatever its origin hides.
        if self.copy_part.is_some() {
            return false;
        }
        self.customisation
            .is_some_and(|customisation| customisation.is_hidden(key))
    }

    pub fn toggle(&mut self, key: &CustomKey, show: bool) {
        let request = if show {
            CustomRequest::Show(key.clone())
        } else {
            CustomRequest::Hide(key.clone())
        };
        self.requests.push(request);
    }

    /// The part's name as the user reads it.
    pub fn name(&self, key: &CustomKey) -> String {
        match part_name(key) {
            PartName::Text(text) => tr(self.language, text).to_owned(),
            PartName::Numbered(text, number) => format!("{} {number}", tr(self.language, text)),
            PartName::Token(token) => token,
        }
    }

    /// The accessible name of a part's "show" checkbox; the level keeps a tab, its card and a
    /// row of the same name apart.
    pub fn show_label(&self, key: &CustomKey) -> String {
        let show = match key {
            CustomKey::Tab(_) => Text::ShowTab,
            CustomKey::Section(_) => Text::ShowSection,
            CustomKey::Item(_) => Text::ShowInDashboard,
        };
        format!("{}: {}", tr(self.language, show), self.name(key))
    }

    /// The context menu of one part, opened by a right click anywhere inside it (on its buttons
    /// and labels too): hide or show it again, add it to Home or remove it, or enter the edit
    /// mode.
    pub fn context_menu(&mut self, response: &Response, key: &CustomKey, can_hide: bool) {
        if !self.available {
            return;
        }
        let opens = !self.menu_claimed && response.container_secondary_clicked();
        if opens {
            self.menu_claimed = true;
        }
        let command = opens.then_some(SetOpenCommand::Bool(true));
        // Inside a hidden part, showing that part again is what the user wants, not a second hide.
        let enclosing = self.faint_part.clone().filter(|_| !self.is_hidden(key));
        let (key, can_hide) = match &enclosing {
            Some(part) => (part, false),
            None => (key, can_hide),
        };
        // On Home a part shows whatever its origin hides.
        let hidden = !self.on_home && self.is_hidden(key);
        let name = self.name(key);
        let offers_hide = self.offers_hide(key);
        let collects = can_collect(key);
        // A card around `key` set by `part`; status boxes are drawn without `part`.
        let collected = self
            .collected_part
            .clone()
            .or_else(|| self.is_collected(key).then(|| key.clone()));
        Popup::menu(response)
            .open_memory(command)
            .at_pointer_fixed()
            .show(|ui| {
                ui.label(name);
                ui.separator();
                if hidden {
                    if ui.button(tr(self.language, Text::ShowAgain)).clicked() {
                        self.toggle(key, true);
                    }
                    return;
                }
                if offers_hide {
                    let hide = Button::new(tr(self.language, Text::Hide));
                    if ui.add_enabled(can_hide, hide).clicked() {
                        self.toggle(key, false);
                    }
                }
                if let Some(copy) = self.copy_part.clone() {
                    let removable =
                        can_remove_copy(&self.layout, self.customisation, self.shown, &copy);
                    let remove = Button::new(tr(self.language, Text::RemoveFromTab));
                    if ui.add_enabled(removable, remove).clicked() {
                        let tab = self.shown;
                        self.requests
                            .push(CustomRequest::RemoveFromTab { key: copy, tab });
                    }
                } else if let Some(part) = &collected {
                    if ui.button(tr(self.language, Text::RemoveFromHome)).clicked() {
                        self.requests.push(CustomRequest::Uncollect(part.clone()));
                    }
                } else if collects && ui.button(tr(self.language, Text::AddToHome)).clicked() {
                    self.requests.push(CustomRequest::Collect(key.clone()));
                }
                let moves = self.moves(key);
                if moves.offered {
                    let (earlier, later) = if moves.sideways {
                        (Text::MoveLeft, Text::MoveRight)
                    } else {
                        (Text::MoveUp, Text::MoveDown)
                    };
                    let earlier = Button::new(tr(self.language, earlier));
                    if ui.add_enabled(moves.earlier, earlier).clicked() {
                        self.push_move(key, Step::Earlier);
                    }
                    let later = Button::new(tr(self.language, later));
                    if ui.add_enabled(moves.later, later).clicked() {
                        self.push_move(key, Step::Later);
                    }
                }
                self.column_entries(ui, key);
                if self.editing {
                    return;
                }
                if ui.button(tr(self.language, Text::CustomiseMenu)).clicked() {
                    self.requests.push(CustomRequest::StartEditing);
                }
            });
    }

    /// The context menu of the part `key`, drawn as a button inside the row of the part `row`.
    pub fn button_menu(&mut self, response: &Response, key: &CustomKey, row: &CustomKey) {
        let enclosing = self.collected_part.clone();
        // Collected on its own, the row is not what brought the button's part onto Home.
        if enclosing.as_ref() == Some(row) {
            self.collected_part = self.collected_as(key);
        }
        self.context_menu(response, key, self.can_hide(key));
        self.collected_part = enclosing;
    }

    /// The edit mode's checkbox for `key`: ticked while the part is shown.
    pub fn show_checkbox(&mut self, ui: &mut Ui, key: &CustomKey, can_hide: bool) {
        let hidden = self.is_hidden(key);
        let mut shown = !hidden;
        let enabled = can_hide || hidden;
        let label = self.show_label(key);
        let checkbox = ui
            .add_enabled_ui(enabled, |ui| {
                check_box(ui, Checkbox::without_text(&mut shown))
            })
            .inner;
        checkbox.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, shown, &label));
        if checkbox.changed() {
            self.toggle(key, shown);
        }
    }

    /// Draws one part with its context menu and, in edit mode, its checkbox unless `checkbox` is
    /// false (the only part of its section); hidden parts appear only in edit mode, faint.
    pub fn part(
        &mut self,
        ui: &mut Ui,
        key: &CustomKey,
        checkbox: bool,
        add_contents: impl FnOnce(&mut Ui, &mut Self),
    ) {
        let can_hide = self.can_hide(key);
        let enclosing = self.collected_part.clone();
        if enclosing.is_none() {
            self.collected_part = self.collected_as(key);
        }
        let enclosing_copy = self.copy_part.clone();
        if enclosing_copy.is_none() && self.copy_cards.contains(&key.key()) {
            self.copy_part = Some(copied_as(self.customisation, self.shown, key));
        }
        self.draw_part(ui, key, checkbox, can_hide, add_contents);
        self.collected_part = enclosing;
        self.copy_part = enclosing_copy;
    }

    fn draw_part(
        &mut self,
        ui: &mut Ui,
        key: &CustomKey,
        checkbox: bool,
        can_hide: bool,
        add_contents: impl FnOnce(&mut Ui, &mut Self),
    ) {
        if self.editing && (self.on_home || self.copy_part.is_some()) {
            // Home's parts and copies on other tabs: no checkbox, but they can be dragged.
            let row = ui.horizontal_top(|ui| {
                self.drag_handle(ui, key);
                part_scope(ui, |ui| add_contents(ui, self))
            });
            self.drop_slot(ui, key, drop_area(ui, row.response.rect), false);
            self.context_menu(&row.inner, key, can_hide);
            return;
        }
        if !self.edits_parts() {
            let response = part_scope(ui, |ui| add_contents(ui, self));
            self.context_menu(&response, key, can_hide);
            return;
        }
        let fades = self.fades(key);
        let row = ui.horizontal_top(|ui| {
            self.drag_handle(ui, key);
            if checkbox {
                self.show_checkbox(ui, key, can_hide);
            }
            part_scope(ui, |ui| {
                if fades {
                    ui.multiply_opacity(HIDDEN_OPACITY);
                    self.faint_part = Some(key.clone());
                }
                add_contents(ui, self);
                if fades {
                    self.faint_part = None;
                }
            })
        });
        // The whole row, handle and checkbox included: a drag straight down the handle column
        // must find its slots.
        self.drop_slot(ui, key, drop_area(ui, row.response.rect), false);
        self.context_menu(&row.inner, key, can_hide);
    }
}

/// A row's drop area reaches half the gap to its neighbours, so no pointer position between two
/// rows is without a slot.
fn drop_area(ui: &Ui, row: Rect) -> Rect {
    row.expand2(Vec2::new(0.0, ui.spacing().item_spacing.y / 2.0))
}

/// A top-down area around one part; it takes no clicks and no keyboard focus itself, so its
/// controls and selectable labels behave as before.
fn part_scope(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) -> Response {
    let builder = UiBuilder::new().layout(Layout::top_down(Align::Min));
    ui.scope_builder(builder, add_contents).response
}

/// The six dots of a drag handle in `rect`.
pub(crate) fn paint_drag_handle(ui: &Ui, rect: Rect) {
    let colour = ui.visuals().weak_text_color();
    for row in [-1.0, 0.0, 1.0] {
        for column in [-0.5, 0.5] {
            let dot = rect.center() + Vec2::new(column, row) * HANDLE_DOT_GAP;
            ui.painter().circle_filled(dot, HANDLE_DOT_RADIUS, colour);
        }
    }
}
