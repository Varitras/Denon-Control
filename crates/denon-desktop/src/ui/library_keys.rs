//! The keyboard in the library window, which lies over the dashboard: egui looks for the next
//! widget of an arrow key in all windows and finds the buttons hidden below this one.

use eframe::egui::{Context, EventFilter, Id, Key, LayerId, Rangef, Rect, Ui};

use crate::model::sources::SourcesView;

const ARRIVED_ID: &str = "library-arrived-at";
const CONTINUE_ID: &str = "library-continue-at";
/// What lies beside the way weighs more than what lies further along it.
const SIDEWAYS_WEIGHT: f32 = 2.0;
/// From a row's bin on to the next bin, not to the wide row around it, which begins nearer.
const CENTRE_WEIGHT: f32 = 0.1;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Down,
    Left,
    Right,
}

const ARROWS: [(Key, Direction); 4] = [
    (Key::ArrowUp, Direction::Up),
    (Key::ArrowDown, Direction::Down),
    (Key::ArrowLeft, Direction::Left),
    (Key::ArrowRight, Direction::Right),
];

/// Moves the focus of a widget in `window` to its nearest neighbour there; without one it stays.
/// A text field keeps its arrow keys.
pub(super) fn keep_arrows_inside(ctx: &Context, window: LayerId) {
    let Some(focused) = ctx.memory(|memory| memory.focused()) else {
        return;
    };
    if ctx.text_edit_focused() {
        return;
    }
    let widgets: Vec<(Id, Rect)> = ctx.viewport(|viewport| {
        let widgets = viewport.this_pass.widgets.get_layer(window);
        widgets
            .filter(|widget| widget.enabled && widget.sense.is_focusable())
            .map(|widget| (widget.id, widget.rect))
            .collect()
    });
    let Some((_, from)) = widgets.iter().find(|(id, _)| *id == focused) else {
        return;
    };
    let arrows = EventFilter {
        horizontal_arrows: true,
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ctx.memory_mut(|memory| memory.set_focus_lock_filter(focused, arrows));
    let pressed = ARROWS
        .iter()
        .find(|(key, _)| ctx.input(|input| input.key_pressed(*key)));
    let Some((_, direction)) = pressed else {
        return;
    };
    let next = widgets
        .iter()
        .filter(|(id, _)| *id != focused)
        .filter_map(|(id, to)| Some((id, distance(*from, *to, *direction)?)))
        .min_by(|(_, one), (_, other)| one.total_cmp(other));
    if let Some((next, _)) = next {
        ctx.memory_mut(|memory| memory.request_focus(*next));
        ctx.data_mut(|data| data.insert_temp(Id::unique(ARRIVED_ID), *next));
    }
}

/// How far `to` lies from `from` in `direction`; `None` when it lies elsewhere.
fn distance(from: Rect, to: Rect, direction: Direction) -> Option<f32> {
    let is_vertical = matches!(direction, Direction::Up | Direction::Down);
    let (along, across) = if is_vertical {
        (
            (from.y_range(), to.y_range()),
            (from.x_range(), to.x_range()),
        )
    } else {
        (
            (from.x_range(), to.x_range()),
            (from.y_range(), to.y_range()),
        )
    };
    let ahead = along.1.center() - along.0.center();
    let is_ahead = match direction {
        Direction::Up | Direction::Left => ahead < -1.0,
        Direction::Down | Direction::Right => ahead > 1.0,
    };
    let sideways = gap(across.0, across.1);
    // To the side only what stands in the same line.
    if !is_ahead || (!is_vertical && sideways > 0.0) {
        return None;
    }
    let off_centre = (across.1.center() - across.0.center()).abs();
    Some(gap(along.0, along.1) + SIDEWAYS_WEIGHT * sideways + CENTRE_WEIGHT * off_centre)
}

fn gap(one: Rangef, other: Rangef) -> f32 {
    (one.min - other.max).max(other.min - one.max).max(0.0)
}

/// Whether the arrow keys have just brought the focus to `widget`, which then has to be scrolled
/// to: egui reports a focus given at the end of a frame to nobody.
pub(super) fn arrived_at(ui: &Ui, widget: Id) -> bool {
    let id = Id::unique(ARRIVED_ID);
    let has_arrived = ui.data(|data| data.get_temp::<Id>(id)) == Some(widget);
    if has_arrived {
        ui.data_mut(|data| data.remove::<Id>(id));
    }
    has_arrived
}

/// Tells a list of the Sources tab from the one before it.
pub(super) fn list_shown(view: &SourcesView) -> Id {
    Id::unique((view.path(), view.count()))
}

/// The list to come after `shown` goes on at the entry `index` when a key asked for it: what
/// had the focus goes with the old list, and Tab would begin at the app's first button.
pub(super) fn list_asked_for(ctx: &Context, shown: Option<Id>, index: usize) {
    let by_key = ctx.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
    let id = Id::unique(CONTINUE_ID);
    ctx.data_mut(|data| {
        data.remove::<(Id, usize)>(id);
        if let Some(shown) = shown.filter(|_| by_key) {
            data.insert_temp(id, (shown, index));
        }
    });
}

/// Whether the entry `index` of `list` takes the focus, as the list asked for is now there;
/// true once.
pub(super) fn goes_on_at(ui: &Ui, list: Id, index: usize) -> bool {
    let id = Id::unique(CONTINUE_ID);
    let asked: Option<(Id, usize)> = ui.data(|data| data.get_temp(id));
    if !asked.is_some_and(|(before, place)| before != list && place == index) {
        return false;
    }
    ui.data_mut(|data| data.remove::<(Id, usize)>(id));
    ui.memory(|memory| memory.focused()).is_none()
}
