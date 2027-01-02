//! How far the title is: a bar with the times below. Where the receiver offers it, the bar takes a
//! click, a drag, the arrow keys and a screen reader, and asks for the jump once the place is
//! chosen; otherwise it is there to look at.

use std::time::Duration;

use denon_core::Progress;
use eframe::egui::{
    Align, CornerRadius, EventFilter, Id, Key, Layout, Modifiers, Rect, Response, RichText, Role,
    Sense, TextStyle, Ui, Vec2, WidgetInfo, accesskit, pos2, vec2,
};

use super::theme::Tokens;
use super::widgets::focus_ring;
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, tr};

const BAR_HEIGHT: f32 = 4.0;
const KNOB_RADIUS: f32 = 5.0;
/// Above and below the thin bar the pointer still takes it.
const GRAB_MARGIN: f32 = 6.0;
const KEY_STEP: Duration = Duration::from_secs(10);

/// The card and the player header can show the same title at once.
#[derive(Clone, Copy, Debug, Hash)]
pub(super) enum BarPlace {
    Card,
    Header,
}

/// The place chosen for a jump that is not sent yet.
#[derive(Clone, Copy, Debug)]
struct Chosen {
    /// It is meant for this title only.
    title: u64,
    position: Duration,
    /// The pointer still holds the knob.
    is_held: bool,
    /// The frame it was last shown in: a bar that was away meanwhile forgets it.
    frame: u64,
}

/// How tall [`show`] is with its times below.
pub(super) fn height(ui: &Ui) -> f32 {
    BAR_HEIGHT + ui.spacing().item_spacing.y + ui.text_style_height(&TextStyle::Small)
}

/// A bar the width of the card with the elapsed time below on the left and the remaining time on
/// the right; without a duration (a station) only the elapsed time.
pub(super) fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    place: BarPlace,
    progress: &Progress,
    actions: &mut Vec<Action>,
) {
    let tokens = Tokens::get(ui.ctx());
    let time = |text: String| RichText::new(text).small().color(tokens.text_dim);
    if progress.remaining_text().is_none() {
        ui.label(time(progress.elapsed_text()));
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    let offered = model.title_to_seek_in().filter(|_| ui.is_enabled());
    let shown = match offered {
        Some((title, length)) => {
            let bar = SeekBar {
                id: Id::unique(("position", model.name.as_str(), place)),
                rect,
                title,
                length,
                frame: ui.ctx().cumulative_frame_nr(),
            };
            let is_free = !model.pending().is_pending(ControlId::Seek);
            bar.show(ui, language, progress, is_free, actions)
        }
        None => {
            paint(ui, rect, progress);
            *progress
        }
    };
    ui.horizontal(|ui| {
        ui.label(time(shown.elapsed_text()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(time(shown.remaining_text().unwrap_or_default()));
        });
    });
}

fn paint(ui: &Ui, rect: Rect, progress: &Progress) {
    let tokens = Tokens::get(ui.ctx());
    let rounding = CornerRadius::same((BAR_HEIGHT / 2.0) as u8);
    ui.painter().rect_filled(rect, rounding, tokens.rail());
    let size = vec2(rect.width() * played_share(progress), rect.height());
    let played = Rect::from_min_size(rect.min, size);
    ui.painter().rect_filled(played, rounding, tokens.accent);
}

/// How much of the title has played, from 0 to 1.
fn played_share(progress: &Progress) -> f32 {
    let Some(duration) = progress.duration.filter(|duration| !duration.is_zero()) else {
        return 0.0;
    };
    (progress.position.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
}

struct SeekBar {
    id: Id,
    rect: Rect,
    title: u64,
    length: Duration,
    frame: u64,
}

impl SeekBar {
    /// Returns what the bar shows: the chosen place, or `progress`.
    fn show(
        &self,
        ui: &Ui,
        language: Language,
        progress: &Progress,
        is_free: bool,
        actions: &mut Vec<Action>,
    ) -> Progress {
        let area = self.rect.expand2(vec2(0.0, GRAB_MARGIN));
        let response = ui.interact(area, self.id, Sense::click_and_drag());
        let chosen_id = self.id.with("chosen");
        let before = ui
            .data(|data| data.get_temp::<Chosen>(chosen_id))
            .filter(|chosen| chosen.title == self.title)
            .filter(|chosen| self.frame.saturating_sub(chosen.frame) <= 1)
            .map(|chosen| Chosen {
                frame: self.frame,
                ..chosen
            });
        let from = before.map_or(progress.position, |chosen| chosen.position);
        let chosen = self
            .by_pointer(ui, &response, before)
            .or_else(|| self.by_keys(ui, &response, from))
            .or_else(|| self.by_screen_reader(ui, &response, from))
            .or(before);
        // The receiver takes one jump after the other; what is chosen meanwhile becomes the next.
        let to_send = chosen.filter(|chosen| !chosen.is_held && is_free);
        actions.extend(to_send.map(|chosen| Action::Seek {
            title: chosen.title,
            position: chosen.position,
        }));
        ui.data_mut(|data| match chosen.filter(|_| to_send.is_none()) {
            Some(chosen) => {
                data.insert_temp(chosen_id, chosen);
            }
            None => data.remove::<Chosen>(chosen_id),
        });
        let shown = Progress {
            position: chosen.map_or(progress.position, |chosen| chosen.position),
            duration: progress.duration,
        };
        self.describe(ui, language, &response, &shown);
        self.draw(ui, &response, &shown);
        shown
    }

    fn chosen(&self, position: Duration, is_held: bool) -> Chosen {
        Chosen {
            title: self.title,
            position: position.min(self.length),
            is_held,
            frame: self.frame,
        }
    }

    /// Only a press on the bar itself begins: one made while another title played is not taken
    /// over by this one.
    fn by_pointer(&self, ui: &Ui, response: &Response, before: Option<Chosen>) -> Option<Chosen> {
        let (is_pressed, is_down, at) = ui.input(|input| {
            let pointer = &input.pointer;
            (
                pointer.primary_pressed(),
                pointer.primary_down(),
                pointer.latest_pos(),
            )
        });
        let begins = is_pressed && response.contains_pointer();
        let holds = before.is_some_and(|chosen| chosen.is_held);
        if !begins && !holds {
            return None;
        }
        let position = at.map(|at| self.position_at(at.x));
        let position = position.or(before.map(|chosen| chosen.position))?;
        Some(self.chosen(position, is_down))
    }

    fn position_at(&self, x: f32) -> Duration {
        let share = (x - self.rect.left()) / self.rect.width().max(1.0);
        self.length.mul_f32(share.clamp(0.0, 1.0))
    }

    /// Left and right belong to the bar while it has the focus.
    fn by_keys(&self, ui: &Ui, response: &Response, from: Duration) -> Option<Chosen> {
        if !response.has_focus() {
            return None;
        }
        let filter = EventFilter {
            horizontal_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
        let presses = |key: Key| {
            ui.input_mut(|input| input.count_and_consume_key(Modifiers::NONE, key)) as u32
        };
        self.stepped(from, presses(Key::ArrowRight), presses(Key::ArrowLeft))
    }

    fn by_screen_reader(&self, ui: &Ui, response: &Response, from: Duration) -> Option<Chosen> {
        use accesskit::{Action, ActionData};
        let value = ui.input(|input| {
            let requests = input.accesskit_action_requests(response.id, Action::SetValue);
            let values = requests.filter_map(|request| match request.data {
                Some(ActionData::NumericValue(value)) => Some(value),
                _ => None,
            });
            values.last()
        });
        if let Some(seconds) = value {
            let seconds = seconds.clamp(0.0, self.length.as_secs_f64());
            return Some(self.chosen(Duration::from_secs_f64(seconds), false));
        }
        let asked = |action| {
            ui.input(|input| input.num_accesskit_action_requests(response.id, action)) as u32
        };
        self.stepped(from, asked(Action::Increment), asked(Action::Decrement))
    }

    fn stepped(&self, from: Duration, forwards: u32, backwards: u32) -> Option<Chosen> {
        if forwards == backwards {
            return None;
        }
        let position = (from + KEY_STEP * forwards).saturating_sub(KEY_STEP * backwards);
        Some(self.chosen(position, false))
    }

    fn describe(&self, ui: &Ui, language: Language, response: &Response, shown: &Progress) {
        response.widget_info(|| {
            let mut info = WidgetInfo::new(Role::Slider);
            info.enabled = true;
            info.label = Some(tr(language, Text::Position).to_owned());
            info.value = Some(shown.position.as_secs() as f64);
            info.current_text_value = Some(shown.clock_text());
            info
        });
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_orientation(accesskit::Orientation::Horizontal);
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(self.length.as_secs() as f64);
            node.set_numeric_value_step(KEY_STEP.as_secs() as f64);
            node.add_action(accesskit::Action::SetValue);
            node.add_action(accesskit::Action::Increment);
            node.add_action(accesskit::Action::Decrement);
        });
    }

    fn draw(&self, ui: &Ui, response: &Response, shown: &Progress) {
        paint(ui, self.rect, shown);
        let tokens = Tokens::get(ui.ctx());
        let x = self.rect.left() + self.rect.width() * played_share(shown);
        let knob = pos2(x, self.rect.center().y);
        let colour = if response.hovered() || response.dragged() {
            tokens.accent_hover
        } else {
            tokens.accent
        };
        ui.painter().circle_filled(knob, KNOB_RADIUS, colour);
        if response.has_focus() {
            let around = Rect::from_center_size(knob, Vec2::splat(2.0 * KNOB_RADIUS));
            focus_ring(ui, around, KNOB_RADIUS);
        }
    }
}
