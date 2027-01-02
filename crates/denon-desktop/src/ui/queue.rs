//! The queue card: the HEOS queue page by page, each entry playable, movable and removable,
//! the whole queue clearable and savable. Draws the model and reports actions, never sends.

use std::sync::Arc;

use denon_core::{QueueCommand, QueueEntry, move_for_drop, move_to_end, play_next};
use eframe::egui::{
    Align, DragAndDrop, Id, Label, LayerId, Layout, Order, Popup, PopupCloseBehavior, RichText,
    Role, ScrollArea, Sense, Stroke, TextEdit, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};

use super::customise::{DROP_LINE_WIDTH, HANDLE_SIZE, paint_drag_handle};
use super::theme::{RADIUS_SMALL, Tokens};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::queue::{
    QueueRow, QueueView, keeps_order, queue_content_revision, queue_row, queue_titles, queue_view,
    shown_queue,
};
use crate::text::{Language, Text, tr};

/// Rows shown before the list scrolls; the card stays short beside the player.
const QUEUE_VISIBLE_ROWS: usize = 5;
const QUEUE_SCROLL_ID: &str = "queue-list";
const SAVE_NAME_ID: &str = "queue-save-name";
const OPENED_ON_ID: &str = "queue-opened-on";
const DROP_TARGET_ID: &str = "queue-drop-target";
const POSITION_WIDTH: f32 = 28.0;
const MARK_WIDTH: f32 = 14.0;
const MENU_BUTTON_SIZE: Vec2 = Vec2::new(22.0, 22.0);
const PLAYING_MARK: &str = "▶";
/// How much of the accent tints the playing entry's row: enough to find it, faint enough to
/// read the text on it.
const PLAYING_ROW_TINT: f32 = 0.15;
const MENU_MARK: &str = "…";

/// The entry being dragged by its handle, and the entries shown when it was picked up.
#[derive(Debug, Clone)]
struct QueueDrag {
    queue_id: i64,
    shown: Vec<QueueEntry>,
}

pub fn show(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let Some(view) = queue_view(model) else {
        return;
    };
    let pending = model.pending().is_pending(ControlId::Queue);
    let loading = model.pending().is_pending(ControlId::QueueLoad);
    ui.add_enabled_ui(!pending, |ui| {
        header(ui, model, &view, language, actions);
        if view.unread {
            read_again(ui, Text::QueueUnread, loading, language, actions);
            return;
        }
        if view.loaded == 0 {
            without_rows(ui, &view, loading, language, actions);
            return;
        }
        if view.stale {
            read_again(ui, Text::QueueStale, loading, language, actions);
        }
        list(ui, model, &view, loading, language, actions);
        if view.next_page_unread {
            read_again(ui, Text::QueuePageUnread, loading, language, actions);
        }
    });
}

/// The entries read so far may all have come without their qid; the queue is empty only when
/// HEOS counts none.
fn without_rows(
    ui: &mut Ui,
    view: &QueueView,
    loading: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    if view.count == 0 {
        // The first read after the HEOS connection opened comes by itself.
        let text = if view.can_load_more {
            Text::LibraryReading
        } else {
            Text::QueueEmpty
        };
        ui.label(tr(language, text));
        return;
    }
    let more_follows = view.can_load_more || loading;
    if !more_follows {
        read_again(ui, Text::QueueUnreadable, loading, language, actions);
        return;
    }
    ui.label(tr(language, Text::LibraryReading));
    if !loading {
        actions.push(Action::ExtendQueue);
    }
}

/// Only on request: reading again automatically could repeat a refusal every frame.
fn read_again(
    ui: &mut Ui,
    reason: Text,
    loading: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    ui.horizontal(|ui| {
        ui.label(tr(language, reason));
        let button = eframe::egui::Button::new(tr(language, Text::QueueReadAgain));
        if ui.add_enabled(!loading, button).clicked() {
            actions.push(Action::ExtendQueue);
        }
    });
}

fn header(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &QueueView,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let content = queue_content_revision(model);
    ui.horizontal(|ui| {
        ui.label(queue_titles(language, view.count));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(view.count > 0 && !view.stale, |ui| {
                clear_menu(ui, content, language, actions);
                save_menu(ui, content, language, actions);
            });
        });
    });
}

/// A menu belongs to the queue it was opened on: it closes once `still_holds` says the mark
/// taken then no longer describes the queue, since its choice would hit another one. The
/// choice goes out in the frame it is made, against the queue that frame showed. `take_mark`
/// runs only when the menu opens, as the mark can be a copy of the whole queue.
fn show_menu<Mark: Clone + Send + Sync + 'static>(
    popup: Popup<'_>,
    ui: &Ui,
    take_mark: impl FnOnce() -> Mark,
    still_holds: impl FnOnce(&Mark) -> bool,
    content: impl FnOnce(&mut Ui),
) {
    let popup_id = popup.get_id();
    let opened_on_id = popup_id.with(OPENED_ON_ID);
    let was_open = Popup::is_id_open(ui.ctx(), popup_id);
    let opened_on = ui.data(|data| data.get_temp::<Mark>(opened_on_id));
    let queue_changed = was_open && opened_on.is_some_and(|opened_on| !still_holds(&opened_on));
    if queue_changed {
        Popup::close_id(ui.ctx(), popup_id);
        return;
    }
    popup.show(content);
    let just_opened = !was_open && Popup::is_id_open(ui.ctx(), popup_id);
    if just_opened {
        ui.data_mut(|data| data.insert_temp(opened_on_id, take_mark()));
    }
}

/// The menus over the whole queue answer for the queue as it was when they opened: a title
/// added elsewhere meanwhile would be cleared or saved unseen. A further page read meanwhile
/// changes nothing (`queue_content_revision`).
fn show_whole_queue_menu(popup: Popup<'_>, ui: &Ui, content: u64, menu: impl FnOnce(&mut Ui)) {
    show_menu(
        popup,
        ui,
        || content,
        |opened_on| *opened_on == content,
        menu,
    );
}

/// Clearing cannot be undone, so it asks first.
fn clear_menu(ui: &mut Ui, content: u64, language: Language, actions: &mut Vec<Action>) {
    let button = ui.button(tr(language, Text::QueueClear));
    show_whole_queue_menu(Popup::menu(&button), ui, content, |ui| {
        ui.label(tr(language, Text::QueueClearConfirm));
        ui.horizontal(|ui| {
            if ui.button(tr(language, Text::QueueClear)).clicked() {
                actions.push(Action::Queue(QueueCommand::Clear));
                ui.close();
            }
            if ui.button(tr(language, Text::Cancel)).clicked() {
                ui.close();
            }
        });
    });
}

/// Typing into the name field must not close it, so only a click outside does.
fn save_menu(ui: &mut Ui, content: u64, language: Language, actions: &mut Vec<Action>) {
    let button = ui.button(tr(language, Text::QueueSave));
    let popup = Popup::menu(&button).close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    show_whole_queue_menu(popup, ui, content, |ui| {
        let id = Id::unique(SAVE_NAME_ID);
        let mut name = ui
            .data(|data| data.get_temp::<String>(id))
            .unwrap_or_default();
        ui.horizontal(|ui| {
            let label = ui.label(tr(language, Text::QueueSaveName));
            ui.add(TextEdit::singleline(&mut name))
                .labelled_by(label.id);
        });
        let trimmed = name.trim().to_owned();
        let save = ui.add_enabled(
            !trimmed.is_empty(),
            eframe::egui::Button::new(tr(language, Text::QueueSaveConfirm)),
        );
        if save.clicked() {
            actions.push(Action::Queue(QueueCommand::Save { name: trimmed }));
            name.clear();
            ui.close();
        }
        ui.data_mut(|data| data.insert_temp(id, name));
    });
}

/// Only the rows in view are built; reaching the last loaded row asks for the next page.
fn list(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &QueueView,
    loading: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let row_height = ui.text_style_height(&TextStyle::Body) * 2.0 + ui.spacing().item_spacing.y;
    let rows = QUEUE_VISIBLE_ROWS as f32;
    let list_height = row_height * rows + ui.spacing().item_spacing.y * (rows - 1.0);
    let mut drop_before = None;
    ScrollArea::vertical()
        .id_salt(QUEUE_SCROLL_ID)
        .max_height(list_height)
        .auto_shrink([false, true])
        .show_rows(ui, row_height, view.loaded, |ui, rows| {
            for index in rows.clone() {
                let Some(row) = queue_row(model, index, language) else {
                    continue;
                };
                let before = entry_row(ui, model, &row, view, row_height, language, actions);
                drop_before = drop_before.or(before);
            }
            let reached_end = rows.end >= view.loaded;
            if reached_end && view.can_load_more && !loading {
                actions.push(Action::ExtendQueue);
            }
        });
    finish_drop(ui, model, drop_before, actions);
}

/// One entry: handle, position, playing mark, title over details, and its menu. Returns where
/// a dragged entry would land when the pointer is over this row.
fn entry_row(
    ui: &mut Ui,
    model: &DeviceModel,
    row: &QueueRow,
    view: &QueueView,
    row_height: f32,
    language: Language,
    actions: &mut Vec<Action>,
) -> Option<i64> {
    let tokens = Tokens::get(ui.ctx());
    let size = vec2(ui.available_width(), row_height);
    if row.playing {
        let rect = eframe::egui::Rect::from_min_size(ui.cursor().min, size);
        let tint = tokens.accent.gamma_multiply(PLAYING_ROW_TINT);
        ui.painter().rect_filled(rect, RADIUS_SMALL, tint);
    }
    let writable = !view.stale;
    let response = ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.add_enabled_ui(writable, |ui| drag_handle(ui, row, model, language));
        let position = RichText::new(row.queue_id.to_string()).color(tokens.text_dim);
        ui.add_sized([POSITION_WIDTH, row_height], Label::new(position));
        let mark = if row.playing { PLAYING_MARK } else { "" };
        let mark = RichText::new(mark).color(tokens.accent_foreground());
        ui.add_sized([MARK_WIDTH, row_height], Label::new(mark));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_enabled_ui(writable, |ui| {
                entry_menu(ui, model, row, view, language, actions)
            });
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let title = RichText::new(&row.title);
                let title = if row.playing { title.strong() } else { title };
                let title = Label::new(title).truncate().selectable(false);
                let title = ui.add(title.sense(Sense::click()));
                if title.double_clicked() && writable {
                    let queue_id = row.queue_id;
                    actions.push(Action::Queue(QueueCommand::Play { queue_id }));
                }
                if let Some(details) = &row.details {
                    let details = RichText::new(details).color(tokens.text_dim).small();
                    ui.add(Label::new(details).truncate());
                }
            });
        });
    });
    drop_slot(ui, row, response.response.rect)
}

/// Drag only; the entry menu's moves serve the keyboard.
fn drag_handle(ui: &mut Ui, row: &QueueRow, model: &DeviceModel, language: Language) {
    let (rect, response) = ui.allocate_exact_size(HANDLE_SIZE, Sense::DRAG);
    let label = format!("{}: {}", tr(language, Text::DragHandle), row.title);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
    paint_drag_handle(ui, rect);
    if response.drag_started() {
        let drag = QueueDrag {
            queue_id: row.queue_id,
            shown: shown_queue(model).to_vec(),
        };
        DragAndDrop::set_payload(ui.ctx(), drag);
    }
}

fn entry_menu(
    ui: &mut Ui,
    model: &DeviceModel,
    row: &QueueRow,
    view: &QueueView,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let (rect, response) = ui.allocate_exact_size(MENU_BUTTON_SIZE, Sense::click());
    let label = format!("{}: {}", tr(language, Text::QueueEntryActions), row.title);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), &label));
    let visuals = ui.style().interact(&response);
    // Only under the pointer: a resting fill in the card colour stood out on the playing row.
    let active = response.hovered() || response.is_pointer_button_down_on();
    if active {
        ui.painter()
            .rect_filled(rect, visuals.corner_radius, visuals.bg_fill);
    }
    ui.painter().text(
        rect.center(),
        eframe::egui::Align2::CENTER_CENTER,
        MENU_MARK,
        TextStyle::Body.resolve(ui.style()),
        visuals.text_color(),
    );
    let queue_id = row.queue_id;
    let shown = shown_queue(model);
    let copy_shown = || Arc::<[QueueEntry]>::from(shown);
    let keeps_places = |opened_on: &Arc<[QueueEntry]>| keeps_order(opened_on, shown);
    show_menu(Popup::menu(&response), ui, copy_shown, keeps_places, |ui| {
        let mut choice = |ui: &mut Ui, text: Text, command: Option<QueueCommand>| {
            let button = eframe::egui::Button::new(tr(language, text));
            if ui.add_enabled(command.is_some(), button).clicked()
                && let Some(command) = command
            {
                actions.push(Action::Queue(command));
            }
        };
        choice(ui, Text::QueuePlay, Some(QueueCommand::Play { queue_id }));
        choice(ui, Text::PlayNext, play_next(queue_id, view.playing));
        choice(ui, Text::QueueMoveToEnd, move_to_end(queue_id, view.count));
        choice(
            ui,
            Text::QueueRemove,
            Some(QueueCommand::Remove { queue_id }),
        );
    });
}

/// While an entry is dragged over `rect`, marks and returns where it would land: in front of
/// this entry in its upper half, behind it in the lower.
fn drop_slot(ui: &Ui, row: &QueueRow, rect: eframe::egui::Rect) -> Option<i64> {
    DragAndDrop::payload::<QueueDrag>(ui.ctx())?;
    let pointer = ui
        .ctx()
        .pointer_latest_pos()
        .filter(|_| ui.rect_contains_pointer(rect))?;
    let after = pointer.y > rect.center().y;
    let stroke = Stroke::new(DROP_LINE_WIDTH, Tokens::get(ui.ctx()).accent_foreground());
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Foreground, Id::unique(DROP_TARGET_ID)));
    let y = if after { rect.bottom() } else { rect.top() };
    painter.hline(rect.x_range(), y, stroke);
    Some(row.queue_id + i64::from(after))
}

/// On release the dragged entry moves in front of the entry hovered last; released away from
/// the rows, or after the queue's order changed under the drag, it stays where it is.
fn finish_drop(ui: &Ui, model: &DeviceModel, hovered: Option<i64>, actions: &mut Vec<Action>) {
    let Some(dragged) = DragAndDrop::payload::<QueueDrag>(ui.ctx()) else {
        return;
    };
    let id = Id::unique(DROP_TARGET_ID);
    let pointer_known = ui.ctx().pointer_latest_pos().is_some();
    if let Some(before) = hovered {
        ui.data_mut(|data| data.insert_temp(id, before));
    } else if pointer_known {
        ui.data_mut(|data| data.remove_temp::<i64>(id));
    }
    if !ui.input(|input| input.pointer.any_released()) {
        return;
    }
    let before = ui.data_mut(|data| data.remove_temp::<i64>(id));
    DragAndDrop::clear_payload(ui.ctx());
    if !keeps_order(&dragged.shown, shown_queue(model)) {
        return;
    }
    if let Some(command) = before.and_then(|before| move_for_drop(dragged.queue_id, before)) {
        actions.push(Action::Queue(command));
    }
}
