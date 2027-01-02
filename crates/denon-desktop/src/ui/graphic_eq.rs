//! The graphic EQ's window: which speakers a curve is for and its nine bands as vertical sliders.
//! What is shown and what an input means is decided in `model::graphic_eq`.

use denon_core::{
    EQUALIZER_STEP_TENTHS, EQUALIZER_TENTHS, EqualizerSpeakers, EqualizerTarget, SetupValueKind,
    SoundDetail, equalizer_decibels,
};
use eframe::egui::{
    Align, Align2, ComboBox, Context, Event, EventFilter, FontId, Id, Key, Label, Layout,
    Modifiers, MouseWheelUnit, Pos2, Rect, Response, RichText, Role, Sense, Stroke, Ui, Vec2,
    WidgetInfo, accesskit, pos2, remap_clamp, vec2,
};

use super::dialog_list;
use super::theme::Tokens;
use super::widgets::{
    RowLabel, SECTION_GAP, UNKNOWN_VALUE, dialog_notice, focus_ring, labelled_row, notice_line,
    pending_slot, text_width, toggle,
};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::graphic_eq::{BandInput, GraphicEqView, GraphicEqWindow, band_text, target_name};
use crate::model::setup_values::{label, token_text, value_text};
use crate::model::speaker_setup::EQUALIZER_BANDS;
use crate::text::{Language, Text, decibels, tr};

const MODAL_ID: &str = "graphic-eq";
const WINDOW_WIDTH: f32 = 560.0;
/// The window's frame and the edge of the app around it.
const WINDOW_SURROUNDINGS: f32 = 48.0;
const COMBO_WIDTH: f32 = 150.0;
/// The bands with their values above and frequencies below; less in a low window.
const BANDS_HEIGHT: f32 = 254.0;
const BANDS_MINIMUM_HEIGHT: f32 = 120.0;
const VALUE_HEIGHT: f32 = 24.0;
const FREQUENCY_HEIGHT: f32 = 24.0;
const BAND_TEXT_SIZE: f32 = 12.0;
const RAIL_WIDTH: f32 = 4.0;
const RAIL_RADIUS: f32 = 2.0;
const KNOB_RADIUS: f32 = 8.0;
const KNOB_STROKE: f32 = 1.5;
/// egui scrolls as far for one notch of a wheel.
const WHEEL_POINTS_PER_STEP: f32 = 40.0;

/// What the window reports for one frame.
pub struct GraphicEqResponse {
    pub closed: bool,
    pub read_again: bool,
    pub actions: Vec<Action>,
}

/// The setting on the Sound tab, with the button that opens the window. Only for a receiver whose
/// curves can be set; the others show the setting as a plain value.
pub fn sound_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let kind = SetupValueKind::EqualizerSpeakers;
    let value = value_text(model, language, kind);
    labelled_row(ui, RowLabel::of(language, label(kind)), |ui| {
        if ui.button(tr(language, Text::EqualizerAdjust)).clicked() {
            actions.push(Action::OpenGraphicEq);
        }
        let value = RichText::new(value.as_deref().unwrap_or(UNKNOWN_VALUE)).monospace();
        // In a narrow card the name and the button leave less than the value needs.
        ui.add(Label::new(value).truncate());
    });
}

/// Draws the window over the dashboard.
pub fn show(
    ctx: &Context,
    language: Language,
    model: &DeviceModel,
    window: &mut GraphicEqWindow,
) -> GraphicEqResponse {
    let mut actions = Vec::new();
    let mut read_again = false;
    let modal = dialog_list::show(ctx, MODAL_ID, |ui| {
        let room = ui.ctx().content_rect().width() - WINDOW_SURROUNDINGS;
        ui.set_width(room.min(WINDOW_WIDTH));
        let view = window.view(model);
        heading(ui, language, model, &view, &mut actions);
        ui.add_space(SECTION_GAP);
        choices(ui, language, &view, window, &mut actions);
        ui.add_space(SECTION_GAP);
        let input = ui
            .add_enabled_ui(view.usable, |ui| bands(ui, language, &view))
            .inner;
        if let Some((band, input)) = input {
            actions.extend(window.input(model, band, input));
        }
        match view.note {
            Some(note) if view.can_read_again => {
                read_again = note_with_button(ui, language, note);
            }
            Some(note) => notice_line(ui, tr(language, note)),
            None => {
                let faint = Tokens::get(ui.ctx()).text_faint;
                let scale = RichText::new(tr(language, Text::EqualizerScale)).color(faint);
                // A line as high as a note, so the window keeps its height when one comes.
                ui.horizontal_wrapped(|ui| ui.label(scale));
            }
        }
        dialog_notice(ui, model.notice_text(language).as_deref());
        ui.add_space(SECTION_GAP);
        ui.horizontal(|ui| {
            let reset = ui.add_enabled_ui(view.can_reset, |ui| {
                ui.button(tr(language, Text::EqualizerReset)).clicked()
            });
            if reset.inner {
                actions.extend(window.reset(model));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.button(tr(language, Text::Close)).clicked()
            })
            .inner
        })
        .inner
    });
    GraphicEqResponse {
        closed: modal.inner || modal.should_close(),
        read_again,
        actions,
    }
}

/// The button first: the note takes the width left beside it.
fn note_with_button(ui: &mut Ui, language: Language, note: Text) -> bool {
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let again = ui.button(tr(language, Text::InputsReadAgain));
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                notice_line(ui, tr(language, note));
            });
            again.clicked()
        })
        .inner
    })
    .inner
}

fn heading(
    ui: &mut Ui,
    language: Language,
    model: &DeviceModel,
    view: &GraphicEqView,
    actions: &mut Vec<Action>,
) {
    let title = tr(language, Text::GraphicEq);
    ui.horizontal(|ui| {
        ui.strong(title);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let on = view.on.unwrap_or(false);
            if let Some(on) = toggle(ui, title, on, view.switch_usable) {
                actions.push(Action::SetSoundDetail(SoundDetail::GraphicEq(on)));
            }
            let kind = SoundDetail::GraphicEq(on).kind();
            pending_slot(ui, model.pending().is_pending(ControlId::SoundDetail(kind)));
        });
    });
}

fn choices(
    ui: &mut Ui,
    language: Language,
    view: &GraphicEqView,
    window: &mut GraphicEqWindow,
    actions: &mut Vec<Action>,
) {
    let kind = SetupValueKind::EqualizerSpeakers;
    let mode_name = |speakers: EqualizerSpeakers| token_text(language, kind, speakers.token());
    let speaker_name = |target| target_name(target).text(language);
    let applies_to = tr(language, Text::EqualizerAppliesTo);
    let target_label = match view.speakers {
        Some(EqualizerSpeakers::LeftRight) => Some(tr(language, Text::EqualizerGroup)),
        Some(EqualizerSpeakers::Each) => Some(tr(language, Text::EqualizerSpeaker)),
        Some(EqualizerSpeakers::All) | None => None,
    };
    let labels = [Some(applies_to), target_label];
    let words: f32 = labels
        .into_iter()
        .flatten()
        .map(|label| text_width(ui, RichText::new(label)))
        .sum();
    // A label and a drop-down twice, with a gap between each two and a double one in the middle.
    let gaps = 4.0 * ui.spacing().item_spacing.x;
    let width = ((ui.available_width() - words - gaps) / 2.0).min(COMBO_WIDTH);
    ui.horizontal(|ui| {
        let mode = Choice {
            label: applies_to,
            width,
            usable: view.speakers_usable,
        };
        let modes = EqualizerSpeakers::ALL;
        if let Some(speakers) = mode.show(ui, &modes, view.speakers, mode_name) {
            actions.push(Action::SetSetupValue {
                kind,
                value: speakers.token().to_owned(),
            });
        }
        let Some(label) = target_label else {
            return;
        };
        ui.add_space(ui.spacing().item_spacing.x);
        let target = Choice {
            label,
            width,
            usable: view.targets_usable,
        };
        let chosen: Option<EqualizerTarget> =
            target.show(ui, &view.targets, view.target, speaker_name);
        if let Some(target) = chosen {
            window.choose(target);
        }
    });
}

/// A drop-down right behind its label.
struct Choice<'a> {
    label: &'a str,
    width: f32,
    usable: bool,
}

impl Choice<'_> {
    /// Returns what was picked, never the current one.
    fn show<T: Copy + PartialEq>(
        &self,
        ui: &mut Ui,
        choices: &[T],
        current: Option<T>,
        name: impl Fn(T) -> String,
    ) -> Option<T> {
        let label = ui.label(self.label);
        let selected = current.map_or_else(|| UNKNOWN_VALUE.to_owned(), &name);
        ui.add_enabled_ui(self.usable, |ui| {
            let combo = ComboBox::from_id_salt(self.label)
                .width(self.width)
                .truncate()
                .height(ui.ctx().content_rect().height())
                .selected_text(selected)
                .show_ui(ui, |ui| {
                    let mut picked = None;
                    for choice in choices {
                        let is_current = current == Some(*choice);
                        let clicked = ui.selectable_label(is_current, name(*choice)).clicked();
                        if clicked && !is_current {
                            picked = Some(*choice);
                        }
                    }
                    picked
                });
            combo.response.labelled_by(label.id);
            combo.inner.flatten()
        })
        .inner
    }
}

/// The sliders in one row over the zero line; returns the one that was used, and how.
fn bands(ui: &mut Ui, language: Language, view: &GraphicEqView) -> Option<(usize, BandInput)> {
    let height = dialog_list::room(ui, MODAL_ID, BANDS_MINIMUM_HEIGHT, BANDS_HEIGHT);
    let size = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    dialog_list::drew(ui, MODAL_ID, height);
    let rails = Rect::from_min_max(
        area.min + vec2(0.0, VALUE_HEIGHT + KNOB_RADIUS),
        area.max - vec2(0.0, FREQUENCY_HEIGHT + KNOB_RADIUS),
    );
    let zero_line = Stroke::new(1.0, Tokens::get(ui.ctx()).field_border);
    ui.painter()
        .hline(area.x_range(), height_of(rails, 0), zero_line);
    let column = area.width() / EQUALIZER_BANDS.len() as f32;
    let mut used = None;
    for (index, name) in EQUALIZER_BANDS.iter().enumerate() {
        let center = area.left() + column * (index as f32 + 0.5);
        let slider = BandSlider {
            name,
            rail: Rect::from_center_size(
                pos2(center, rails.center().y),
                vec2(RAIL_WIDTH, rails.height()),
            ),
            column,
            tenths: view.tenths.map(|tenths| tenths[index]),
        };
        if let Some(input) = slider.show(ui, language) {
            used = Some((index, input));
        }
    }
    used
}

/// Where `tenths` stands on a rail as high as `rails`.
fn height_of(rails: Rect, tenths: i16) -> f32 {
    let scale = f32::from(*EQUALIZER_TENTHS.start())..=f32::from(*EQUALIZER_TENTHS.end());
    remap_clamp(f32::from(tenths), scale, rails.bottom()..=rails.top())
}

/// The step nearest to `height`.
fn tenths_at(rails: Rect, height: f32) -> i16 {
    let scale = f32::from(*EQUALIZER_TENTHS.start())..=f32::from(*EQUALIZER_TENTHS.end());
    let tenths = remap_clamp(height, rails.bottom()..=rails.top(), scale);
    nearest_step(tenths)
}

fn nearest_step(tenths: f32) -> i16 {
    let step = f32::from(EQUALIZER_STEP_TENTHS);
    (tenths / step).round() as i16 * EQUALIZER_STEP_TENTHS
}

struct BandSlider<'a> {
    name: &'a str,
    rail: Rect,
    /// The width the slider takes the pointer on.
    column: f32,
    /// `None` while the receiver has not told the curve.
    tenths: Option<i16>,
}

impl BandSlider<'_> {
    fn show(&self, ui: &mut Ui, language: Language) -> Option<BandInput> {
        let size = vec2(self.column, self.rail.height() + 2.0 * KNOB_RADIUS);
        let area = Rect::from_center_size(self.rail.center(), size);
        let id = ui.make_persistent_id(("band", self.name));
        let response = ui.interact(area, id, Sense::click_and_drag());
        self.describe(ui, language, &response);
        self.draw(ui, language, &response);
        if !ui.is_enabled() {
            return None;
        }
        let tenths = self.tenths?;
        self.pointer_input(ui, &response, tenths)
            .or_else(|| key_input(ui, &response))
            .or_else(|| wheel_input(ui, &response))
            .or_else(|| screen_reader_input(ui, &response))
    }

    fn describe(&self, ui: &Ui, language: Language, response: &Response) {
        let value = self.tenths.map(equalizer_decibels);
        let spoken = value.map_or_else(
            || UNKNOWN_VALUE.to_owned(),
            |value| signed_decibels(language, value),
        );
        let enabled = ui.is_enabled();
        response.widget_info(|| {
            let mut info = WidgetInfo::new(Role::Slider);
            info.enabled = enabled;
            info.label = Some(self.name.to_owned());
            info.value = value.map(f64::from);
            info.current_text_value = Some(spoken.clone());
            info
        });
        let [minimum, maximum, step] = [
            *EQUALIZER_TENTHS.start(),
            *EQUALIZER_TENTHS.end(),
            EQUALIZER_STEP_TENTHS,
        ]
        .map(|tenths| f64::from(equalizer_decibels(tenths)));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_orientation(accesskit::Orientation::Vertical);
            node.set_min_numeric_value(minimum);
            node.set_max_numeric_value(maximum);
            node.set_numeric_value_step(step);
            if enabled {
                node.add_action(accesskit::Action::SetValue);
                node.add_action(accesskit::Action::Increment);
                node.add_action(accesskit::Action::Decrement);
            }
        });
    }

    fn draw(&self, ui: &Ui, language: Language, response: &Response) {
        let tokens = Tokens::get(ui.ctx());
        let painter = ui.painter();
        let center = self.rail.center().x;
        let font = FontId::proportional(BAND_TEXT_SIZE);
        let place = |height: f32| pos2(center, height);
        let value_at = place(self.rail.top() - KNOB_RADIUS - VALUE_HEIGHT / 2.0);
        let value = self.tenths.map_or_else(
            || UNKNOWN_VALUE.to_owned(),
            |tenths| band_text(language, tenths),
        );
        let is_flat = self.tenths.is_none_or(|tenths| tenths == 0);
        let colour = if is_flat {
            tokens.text_faint
        } else {
            tokens.text
        };
        painter.text(value_at, Align2::CENTER_CENTER, value, font.clone(), colour);
        let frequency_at = place(self.rail.bottom() + KNOB_RADIUS + FREQUENCY_HEIGHT / 2.0);
        let frequency = short_frequency(self.name);
        painter.text(
            frequency_at,
            Align2::CENTER_CENTER,
            frequency,
            font,
            tokens.text_dim,
        );
        let Some(tenths) = self.tenths else {
            painter.rect_filled(self.rail, RAIL_RADIUS, tokens.field);
            return;
        };
        let knob = place(height_of(self.rail, tenths));
        // Nothing is drawn under the knob: greyed, it lets through what is behind it.
        let part =
            |from: f32, to: f32| Rect::from_x_y_ranges(self.rail.x_range(), from..=to.max(from));
        let (above, below) = (knob.y - KNOB_RADIUS, knob.y + KNOB_RADIUS);
        let zero = height_of(self.rail, 0);
        for rail in [
            part(self.rail.top(), above),
            part(below, self.rail.bottom()),
        ] {
            painter.rect_filled(rail, RAIL_RADIUS, tokens.field);
        }
        for bar in [part(below, zero), part(zero, above)] {
            painter.rect_filled(bar, 0.0, tokens.accent);
        }
        let is_touched = ui.is_enabled() && (response.hovered() || response.dragged());
        let fill = if is_touched {
            tokens.hover
        } else {
            tokens.card
        };
        painter.circle(
            knob,
            KNOB_RADIUS,
            fill,
            Stroke::new(KNOB_STROKE, tokens.text),
        );
        if response.has_focus() {
            let around = Rect::from_center_size(knob, Vec2::splat(2.0 * KNOB_RADIUS));
            focus_ring(ui, around, KNOB_RADIUS);
        }
    }

    /// The knob is dragged by where it was taken, and comes to a pointer pressed beside it.
    fn pointer_input(&self, ui: &Ui, response: &Response, tenths: i16) -> Option<BandInput> {
        let grip = response.id.with("grip");
        if response.is_pointer_button_down_on() || response.clicked() {
            response.request_focus();
        }
        if response.drag_stopped() {
            return Some(BandInput::Released);
        }
        let pointer = response.interact_pointer_pos()?;
        let knob = height_of(self.rail, tenths);
        if response.clicked() {
            return click_input(ui, response, pointer.y - knob);
        }
        if response.drag_started() {
            let pressed = ui.input(|input| input.pointer.press_origin());
            let taken_at = pressed.map_or(0.0, |pressed: Pos2| pressed.y - knob);
            let offset = if taken_at.abs() <= KNOB_RADIUS {
                taken_at
            } else {
                0.0
            };
            ui.data_mut(|data| data.insert_temp(grip, offset));
        }
        if !response.dragged() {
            return None;
        }
        let offset: f32 = ui.data(|data| data.get_temp(grip)).unwrap_or_default();
        let dragged_to = tenths_at(self.rail, pointer.y - offset);
        if response.drag_started() {
            return Some(BandInput::Grabbed(dragged_to));
        }
        Some(BandInput::Held(dragged_to))
    }
}

/// A double click on the knob sets 0, every click on the rail is a step, however quick. A step can
/// bring the knob under the pointer and 0 can take it away, so where the first of several quick
/// clicks was decides.
fn click_input(ui: &Ui, response: &Response, below_knob: f32) -> Option<BandInput> {
    let first = response.id.with("first-click-on-knob");
    let is_on_knob = below_knob.abs() <= KNOB_RADIUS;
    let is_first = !response.double_clicked() && !response.triple_clicked();
    if is_first {
        ui.data_mut(|data| data.insert_temp(first, is_on_knob));
    }
    let began_on_knob = ui.data(|data| data.get_temp(first)).unwrap_or(false);
    if is_on_knob && began_on_knob && response.double_clicked() {
        return Some(BandInput::Set(0));
    }
    let is_past_zero = began_on_knob && response.triple_clicked();
    if is_on_knob || is_past_zero {
        return None;
    }
    let upwards = below_knob < 0.0;
    steps(if upwards { 1 } else { -1 })
}

/// Up and down belong to the slider that has the focus; left and right move on to its neighbour.
fn key_input(ui: &Ui, response: &Response) -> Option<BandInput> {
    if !response.has_focus() {
        return None;
    }
    let filter = EventFilter {
        vertical_arrows: true,
        ..EventFilter::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
    let presses =
        |key: Key| ui.input_mut(|input| input.count_and_consume_key(Modifiers::NONE, key)) as i16;
    steps(presses(Key::ArrowUp) - presses(Key::ArrowDown))
}

/// One step per notch; what a touchpad scrolls adds up until it makes a step.
fn wheel_input(ui: &Ui, response: &Response) -> Option<BandInput> {
    if !response.hovered() {
        return None;
    }
    let turned: f32 = ui.input(|input| {
        let points = input.events.iter().map(|event| match event {
            // With Ctrl the wheel zooms.
            Event::MouseWheel {
                unit,
                delta,
                modifiers,
                ..
            } if !modifiers.command => match unit {
                MouseWheelUnit::Point => delta.y,
                MouseWheelUnit::Line | MouseWheelUnit::Page => delta.y * WHEEL_POINTS_PER_STEP,
            },
            _ => 0.0,
        });
        points.sum()
    });
    if turned == 0.0 {
        return None;
    }
    let rest: Id = response.id.with("wheel");
    let before: f32 = ui.data(|data| data.get_temp(rest)).unwrap_or_default();
    let total = before + turned;
    let whole = (total / WHEEL_POINTS_PER_STEP).trunc();
    ui.data_mut(|data| data.insert_temp(rest, total - whole * WHEEL_POINTS_PER_STEP));
    steps(whole as i16)
}

fn screen_reader_input(ui: &Ui, response: &Response) -> Option<BandInput> {
    use accesskit::{Action, ActionData};
    let asked =
        |action| ui.input(|input| input.num_accesskit_action_requests(response.id, action)) as i16;
    let value = ui.input(|input| {
        let requests = input.accesskit_action_requests(response.id, Action::SetValue);
        let values = requests.filter_map(|request| match request.data {
            Some(ActionData::NumericValue(value)) => Some(value),
            _ => None,
        });
        values.last()
    });
    if let Some(value) = value {
        let tenths = value as f32 / equalizer_decibels(1);
        return Some(BandInput::Set(nearest_step(tenths)));
    }
    steps(asked(Action::Increment) - asked(Action::Decrement))
}

fn steps(steps: i16) -> Option<BandInput> {
    (steps != 0).then_some(BandInput::Steps(steps))
}

fn signed_decibels(language: Language, value: f32) -> String {
    let sign = if value > 0.0 { "+" } else { "" };
    format!("{sign}{}", decibels(language, value))
}

/// "1 kHz" as "1k": the unit stands below the sliders.
fn short_frequency(name: &str) -> String {
    name.replace(" kHz", "k").replace(" Hz", "")
}
