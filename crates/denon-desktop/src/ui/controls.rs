//! Rows of the zone cards: power, volume, mute, source, quick select and sleep timer, the zone 2
//! tone and level steppers, and the zone 2 line at the end of the main zone card.

use denon_core::{
    KnownSource, MINIMUM_VOLUME_DECIBELS, SleepTimer, Source, Volume, Zone, ZoneState,
};
use eframe::egui::{
    Align, Button, Color32, Layout, PointerButton, Response, RichText, Role, Slider,
    SliderClamping, Ui, Vec2, WidgetInfo, vec2,
};

use super::theme::{RADIUS_SMALL, Tokens, labels};
use super::widgets::{
    ROW_ICON_SIZE, ROW_ICON_WIDTH, RowLabel, StepperLimits, UNKNOWN_VALUE, combo_row, control_room,
    focus_ring, labelled_row, limited_stepper_row, painted_icon, pending_slot, reading_row_height,
    reading_stepper, row_control_width, row_label, section_label, slider, status_chips, text_width,
    toggle_row,
};
use super::{ViewState, icons};
use crate::model::action::{Action, ControlId};
use crate::model::dashboard::connected_headphones;
use crate::model::device::{DeviceModel, SourceChoice};
use crate::model::layout::Zone2Row;
use crate::model::names::{custom_zone_name, quick_select_label};
use crate::model::zone2_settings::zone2_steppers;
use crate::text::{Language, Text, decibels, tr, volume};

/// Sleep timer choices besides "off".
const SLEEP_CHOICES_MINUTES: [u16; 4] = [30, 60, 90, 120];

/// Zone 2 at a glance: its switch, and while it plays its source and volume.
pub(crate) fn zone2_line(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    actions: &mut Vec<Action>,
) {
    if !model.zone_available(Zone::Zone2) {
        return;
    }
    let language = view.language;
    ui.separator();
    let state = &model.state.zone2;
    let pending = model
        .pending()
        .is_pending(ControlId::ZonePower(Zone::Zone2));
    let heading = zone_heading(model, view, Zone::Zone2);
    let on = state.power.unwrap_or(false);
    let label = RowLabel::dashboard(icons::for_text(Text::Zone2), &heading);
    if let Some(on) = toggle_row(ui, label, on, pending) {
        actions.push(Action::ZonePower {
            zone: Zone::Zone2,
            on,
        });
    }
    if state.power != Some(true) {
        return;
    }
    let source = zone2_source_name(model, language);
    let volume = state.volume.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| volume(language, level, view.appearance.volume_scale, Zone::Zone2),
    );
    status_chips(
        ui,
        &[
            (tr(language, Text::Source), source.as_str()),
            (tr(language, Text::Volume), volume.as_str()),
        ],
    );
}

/// The zone's name, with the receiver's own name in front when shown.
pub(crate) fn zone_heading(model: &DeviceModel, view: &ViewState, zone: Zone) -> String {
    let label = tr(view.language, zone_title(zone));
    match custom_zone_name(model, zone, view.receiver_names) {
        Some(name) => format!("{name} ({label})"),
        None => label.to_owned(),
    }
}

fn zone_title(zone: Zone) -> Text {
    match zone {
        Zone::Main => Text::MainZone,
        Zone::Zone2 => Text::Zone2,
    }
}

fn zone_state(model: &DeviceModel, zone: Zone) -> &ZoneState {
    match zone {
        Zone::Main => &model.state.main,
        Zone::Zone2 => &model.state.zone2,
    }
}

/// The zone's power switch.
pub(crate) fn power_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let power = zone_state(model, zone).power.unwrap_or(false);
    let pending = model.pending().is_pending(ControlId::ZonePower(zone));
    let label = RowLabel::with_icon(icons::POWER, tr(language, Text::Power));
    if let Some(on) = toggle_row(ui, label, power, pending) {
        actions.push(Action::ZonePower { zone, on });
    }
}

pub(crate) fn mute_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let muted = zone_state(model, zone).muted.unwrap_or(false);
    let pending = model.pending().is_pending(ControlId::Mute(zone));
    let label = RowLabel::with_icon(icons::MUTE, tr(language, Text::Mute));
    if let Some(muted) = toggle_row(ui, label, muted, pending) {
        actions.push(Action::Mute { zone, muted });
    }
}

/// How a button that switches something on or off looks.
struct SwitchFace {
    icon: char,
    /// Drawn where symbols are off.
    word: &'static str,
    colour: Option<Color32>,
    fill: Option<Color32>,
}

/// A small square button for something that is `on` or off: the symbol, or the word where symbols
/// are off. `name` is what a screen reader says and the tooltip.
fn switch_button(ui: &mut Ui, face: &SwitchFace, name: &str, on: bool, enabled: bool) -> Response {
    let shows_symbol = labels(ui.ctx()).shows_symbols();
    let text = if shows_symbol {
        RichText::new(face.icon).size(ROW_ICON_SIZE)
    } else {
        RichText::new(face.word)
    };
    let text = match face.colour {
        Some(colour) => text.color(colour),
        None => text,
    };
    let side = ui.spacing().interact_size.y;
    let response = ui
        .scope(|ui| {
            if shows_symbol {
                ui.spacing_mut().button_padding = Vec2::ZERO;
            }
            let button = Button::new(text).min_size(Vec2::splat(side));
            let button = match face.fill {
                Some(fill) => button.fill(fill),
                None => button,
            };
            ui.add_enabled(enabled, button)
        })
        .inner;
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
    // A fill covers the theme's own focus look.
    if response.has_focus() {
        focus_ring(ui, response.rect, f32::from(RADIUS_SMALL));
    }
    response.on_hover_text(name)
}

/// Mutes or unmutes `zone`; muted, the whole button takes the warning colour.
pub(super) fn mute_button(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    name: &str,
    actions: &mut Vec<Action>,
) -> Response {
    let tokens = Tokens::get(ui.ctx());
    let muted = zone_state(model, zone).muted.unwrap_or(false);
    let pending = model.pending().is_pending(ControlId::Mute(zone));
    let enabled = ui.is_enabled() && !pending;
    let face = SwitchFace {
        icon: if muted { icons::MUTE } else { icons::VOLUME },
        word: tr(language, Text::Mute),
        colour: muted.then(|| tokens.warning_text()),
        fill: muted.then_some(tokens.warning),
    };
    let response = switch_button(ui, &face, name, muted, enabled);
    if response.clicked() {
        actions.push(Action::Mute {
            zone,
            muted: !muted,
        });
    }
    response
}

/// Switches `zone` on or off, for a place without room for [`power_row`].
pub(super) fn power_button(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    name: &str,
    actions: &mut Vec<Action>,
) {
    let tokens = Tokens::get(ui.ctx());
    let on = zone_state(model, zone).power.unwrap_or(false);
    let pending = model.pending().is_pending(ControlId::ZonePower(zone));
    let enabled = ui.is_enabled() && !pending;
    let colour = if on { tokens.success } else { tokens.text_dim };
    let face = SwitchFace {
        icon: icons::POWER,
        word: tr(language, Text::Power),
        colour: Some(colour),
        fill: None,
    };
    if switch_button(ui, &face, name, on, enabled).clicked() {
        actions.push(Action::ZonePower { zone, on: !on });
    }
}

/// One zone 2 tone or level stepper; outside the zone's enabled block: the receiver sets these
/// while zone 2 is off (measured on a receiver).
pub(crate) fn zone2_stepper_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    row: Zone2Row,
    actions: &mut Vec<Action>,
) {
    let Some(stepper) = zone2_steppers(&model.state.zone2_settings)
        .into_iter()
        .find(|stepper| stepper.target.row() == row)
    else {
        return;
    };
    let Some(level) = stepper.decibels else {
        return;
    };
    let value_text = decibels(language, f32::from(level));
    let can_step = StepperLimits {
        down: stepper.can_step_down,
        up: stepper.can_step_up,
    };
    let pending = model.pending().is_pending(stepper.target.control());
    let label = RowLabel::of(language, stepper.label);
    let step = ui
        .push_id(("zone2-setting", label.text), |ui| {
            limited_stepper_row(ui, label, &value_text, pending, can_step)
        })
        .inner;
    let requested = step.up || step.down;
    if !requested {
        return;
    }
    if let Some(action) = stepper.step(step.up) {
        actions.push(action);
    }
}

/// A zone's volume as it is read out on screen.
pub(super) struct VolumeReading {
    pub text: String,
    /// While the zone is muted the reading only looks quiet: the volume can still be changed.
    pub colour: Color32,
    /// A step is on its way: the step buttons wait for it, the slider does not.
    pub step_pending: bool,
}

pub(super) fn volume_reading(
    ui: &Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
) -> VolumeReading {
    let tokens = Tokens::get(ui.ctx());
    let state = zone_state(model, zone);
    let is_muted = state.muted == Some(true);
    VolumeReading {
        text: state.volume.map_or_else(
            || UNKNOWN_VALUE.to_owned(),
            |level| volume(view.language, level, view.appearance.volume_scale, zone),
        ),
        colour: if is_muted {
            tokens.text_faint
        } else {
            tokens.text
        },
        step_pending: model.pending().is_pending(ControlId::Volume(zone)),
    }
}

/// Room for the widest reading of a zone, in points: beside a slider the digits change its place
/// otherwise.
pub(super) fn volume_reading_room(ui: &Ui, view: &ViewState, zone: Zone) -> f32 {
    let readings = [MINIMUM_VOLUME_DECIBELS, 0.0].map(|decibels| {
        let level = Volume::from_decibels(decibels).ok();
        level.map_or_else(String::new, |level| {
            volume(view.language, level, view.appearance.volume_scale, zone)
        })
    });
    let digits = '0'..='9';
    let widths = readings.iter().flat_map(|reading| {
        digits.clone().map(|digit| {
            let same_digits = reading.replace(|c: char| c.is_ascii_digit(), &digit.to_string());
            text_width(ui, RichText::new(same_digits))
        })
    });
    widths.fold(0.0, f32::max)
}

/// A symbol for the plugged headphones and one for those over Bluetooth, each while connected.
pub(super) fn headphone_symbols(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let mut connected = connected_headphones(model);
    if ui.layout().prefer_right_to_left() {
        connected.reverse();
    }
    let colour = Tokens::get(ui.ctx()).accent_foreground();
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let symbol = |name| Some((icons::for_text(name)?, name));
        for (icon, headphones) in connected.into_iter().filter_map(symbol) {
            let name = tr(language, headphones);
            let response = painted_icon(ui, icon, colour);
            response.widget_info(|| WidgetInfo::labeled(Role::Image, true, name));
            response.on_hover_text(name);
        }
    });
}

/// The room [`headphone_symbols`] takes with the gap beside it, kept free while there are none: a
/// slider beside them would otherwise move under a held pointer.
pub(super) fn headphone_symbols_room(ui: &Ui) -> f32 {
    2.0 * ROW_ICON_WIDTH + ui.spacing().item_spacing.x
}

/// The volume with its steps and its slider. Returns the mute button, drawn if `with_mute`.
pub(crate) fn volume_rows(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    with_mute: bool,
    actions: &mut Vec<Action>,
) -> Option<Response> {
    let language = view.language;
    let reading = volume_reading(ui, model, view, zone);
    let mute_pending = with_mute && model.pending().is_pending(ControlId::Mute(zone));
    let enabled = ui.is_enabled() && !reading.step_pending;
    // A row starts as tall as a button and centres on that height, so the reading's height is
    // given up front; otherwise label and buttons sit above the reading's middle.
    let row = vec2(ui.available_width(), reading_row_height(ui));
    let (label, step, mute_response) = ui
        .allocate_ui_with_layout(row, Layout::left_to_right(Align::Center), |ui| {
            let label = row_label(
                ui,
                RowLabel::with_icon(icons::VOLUME, tr(language, Text::Volume)),
            );
            let (step, mute_response) = ui
                .with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let name = tr(language, Text::Mute);
                    let mute_response =
                        with_mute.then(|| mute_button(ui, model, language, zone, name, actions));
                    let step = reading_stepper(ui, &reading.text, reading.colour, enabled);
                    pending_slot(ui, reading.step_pending || mute_pending);
                    if zone == Zone::Main {
                        headphone_symbols(ui, model, language);
                    }
                    (step, mute_response)
                })
                .inner;
            (label, step, mute_response)
        })
        .inner;
    if step.down {
        actions.push(Action::StepVolume { zone, up: false });
    }
    if step.up {
        actions.push(Action::StepVolume { zone, up: true });
    }
    volume_slider(ui, model, view, zone, "", actions).labelled_by(label.id);
    mute_response
}

/// The slider is never disabled while a volume is pending: the model paces a drag itself. `name`
/// is empty where a label names it.
pub(super) fn volume_slider(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    name: &str,
    actions: &mut Vec<Action>,
) -> Response {
    let language = view.language;
    let muted = zone_state(model, zone).muted == Some(true);
    let current = zone_state(model, zone).volume.map(Volume::decibels);
    let ceiling = model.volume_ceiling(zone, view.loud);
    let mut value = model
        .volume_intent(zone)
        .or(current)
        .unwrap_or(MINIMUM_VOLUME_DECIBELS);
    // `Edits` reports a receiver volume above the ceiling as it is; `Always` would report the
    // ceiling instead of the receiver's real value.
    let volume_slider = Slider::new(&mut value, MINIMUM_VOLUME_DECIBELS..=ceiling)
        .step_by(f64::from(zone.volume_step_decibels()))
        .clamping(SliderClamping::Edits)
        .show_value(false);
    let response = ui
        .scope(|ui| {
            if muted {
                let quiet = Tokens::get(ui.ctx()).muted_fill();
                ui.visuals_mut().selection.bg_fill = quiet;
            }
            ui.spacing_mut().slider_width = ui.available_width();
            ui.add_enabled_ui(current.is_some(), |ui| slider(ui, volume_slider))
                .inner
        })
        .inner;
    // The slider runs in decibels; a screen reader hears the value as the screen writes it.
    // While a volume is on its way the slider holds that one, so its text names it too.
    let holds_another = current.is_some() && Some(value) != current;
    let slider_text = match Volume::from_decibels(value) {
        Ok(level) if holds_another => volume(language, level, view.appearance.volume_scale, zone),
        _ => volume_reading(ui, model, view, zone).text,
    };
    let slider_text = if muted {
        format!("{slider_text}, {}", tr(language, Text::Muted))
    } else {
        slider_text
    };
    response.widget_info(|| {
        let mut info = WidgetInfo::slider(current.is_some(), f64::from(value), name);
        info.current_text_value = Some(slider_text.clone());
        info
    });
    // egui's slider follows any mouse button; only the left one, the keyboard and a screen reader
    // move it (a right click opens the part's menu, other buttons did set the volume).
    let other_button = ui.input(|input| {
        let pointer = &input.pointer;
        let pointer_used = pointer.any_down() || pointer.any_released();
        let primary = pointer.button_down(PointerButton::Primary)
            || pointer.button_released(PointerButton::Primary);
        pointer_used && !primary
    });
    if response.changed() && !other_button {
        actions.push(Action::SetVolume {
            zone,
            decibels: value,
        });
    }
    response
}

pub(crate) fn source_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let sources = model.sources_in_use();
    let hidden = model.hidden_sources();
    let current = model.state.main.source.as_ref().map(ToString::to_string);
    let current_name = current.as_deref().map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |token| model.source_name(token),
    );
    let pending = model.pending().is_pending(ControlId::Source);
    let shown = with_source_icon(ui, current.as_deref(), &current_name);
    let label = RowLabel::with_icon(icons::SOURCE, tr(language, Text::Source));
    let chosen = combo_row(ui, label, "source", shown, pending, |ui| {
        let mut chosen = source_choices(ui, language, &sources, current.as_deref());
        if !hidden.is_empty() {
            section_label(ui, tr(language, Text::HiddenSources));
        }
        if let Some(token) = source_choices(ui, language, &hidden, current.as_deref()) {
            chosen = Some(token);
        }
        chosen
    });
    if let Some(token) = chosen {
        actions.push(Action::Source(token));
    }
}

/// The shown source after the symbol of its kind; the symbol is part of the value text only,
/// the choices in the list keep plain names.
fn with_source_icon(ui: &Ui, token: Option<&str>, name: &str) -> String {
    let token = token.filter(|_| labels(ui.ctx()).shows_symbols());
    match token {
        Some(token) => format!("{}  {name}", icons::source(token)),
        None => name.to_owned(),
    }
}

/// One line per source, its symbol painted before the name; the picked token, if any. A source
/// that cannot be sent is greyed out with the reason on hover.
fn source_choices(
    ui: &mut Ui,
    language: Language,
    sources: &[SourceChoice],
    current: Option<&str>,
) -> Option<String> {
    let tokens = Tokens::get(ui.ctx());
    let symbols = labels(ui.ctx()).shows_symbols();
    let mut chosen = None;
    for choice in sources {
        ui.horizontal(|ui| {
            if symbols {
                painted_icon(ui, icons::source(&choice.token), tokens.text_dim);
            }
            let selected = current == Some(choice.token.as_str());
            // Justified again inside the row, so the choice spans the list as without a symbol.
            let justified = Layout::top_down_justified(Align::Min);
            let clicked = ui
                .with_layout(justified, |ui| {
                    let label = Button::selectable(selected, &choice.name);
                    ui.add_enabled(choice.sendable, label)
                        .on_disabled_hover_text(tr(language, Text::SourceNotSelectable))
                        .clicked()
                })
                .inner;
            if clicked {
                chosen = Some(choice.token.clone());
            }
        });
    }
    chosen
}

/// The zone 2 source as shown: "follow main zone" translated, otherwise the source name.
fn zone2_source_name(model: &DeviceModel, language: Language) -> String {
    let follow_main = Source::Known(KnownSource::FollowMainZone).to_string();
    match model.state.zone2.source.as_ref().map(ToString::to_string) {
        None => UNKNOWN_VALUE.to_owned(),
        Some(token) if token == follow_main => tr(language, Text::FollowMainZone).to_owned(),
        Some(token) => model.source_name(&token),
    }
}

/// Disabled by the card unless zone 2 takes a source (`takes_zone2_source`).
pub(crate) fn zone2_source_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let follow_main = Source::Known(KnownSource::FollowMainZone).to_string();
    let follow_main_name = tr(language, Text::FollowMainZone).to_owned();
    let mut choices = vec![SourceChoice::new(&follow_main, follow_main_name)];
    choices.extend(model.zone2_sources());
    let current = model.state.zone2.source.as_ref().map(ToString::to_string);
    let current_name = zone2_source_name(model, language);
    let waits = model.zone2_source_waits();
    let pending = waits || model.pending().is_pending(ControlId::Zone2Source);
    let shown = with_source_icon(ui, current.as_deref(), &current_name);
    let label = RowLabel::with_icon(icons::SOURCE, tr(language, Text::Source));
    let row = ui.scope(|ui| {
        combo_row(ui, label, "zone2-source", shown, pending, |ui| {
            source_choices(ui, language, &choices, current.as_deref())
        })
    });
    if waits {
        let hint = tr(language, Text::HistoryUndoWaiting);
        row.response.on_hover_text(hint);
    }
    if let Some(token) = row.inner {
        actions.push(Action::Zone2Source(token));
    }
}

pub(crate) fn quick_select_row(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let language = view.language;
    let control = match zone {
        Zone::Main => ControlId::QuickSelect,
        Zone::Zone2 => ControlId::Zone2QuickSelect,
    };
    let pending = model.pending().is_pending(control);
    let current = zone_state(model, zone).quick_select;
    let enabled = ui.is_enabled() && !pending;
    let label = RowLabel::with_icon(icons::QUICK_SELECT, tr(language, Text::QuickSelect));
    let slots = model.quick_select_slots();
    let row_width = ui.available_width();
    labelled_row(ui, label, |ui| {
        // The slots share out a drop-down's width, so they line up with the rows above and below.
        let count = slots.clone().count().max(1) as f32;
        let gaps = ui.spacing().item_spacing.x * (count - 1.0);
        let room = control_room(ui);
        let slot_width = (row_control_width(row_width).min(room) - gaps) / count;
        let text_of = |slot| {
            quick_select_label(model, zone, slot, view.receiver_names)
                .custom_name
                .map_or_else(|| slot.to_string(), str::to_owned)
        };
        let padding = 2.0 * ui.spacing().button_padding.x;
        let wanted: f32 = slots
            .clone()
            .map(|slot| (text_width(ui, text_of(slot).into()) + padding).max(slot_width))
            .sum();
        // Names too long for the row are cut evenly instead of running into the label.
        let cut_width = (wanted + gaps > room).then_some((room - gaps) / count);
        // The row lays out right to left, so the last slot goes first.
        for slot in slots.rev() {
            let label = quick_select_label(model, zone, slot, view.receiver_names);
            // Framed also when not chosen: unframed digits read as plain text.
            let button = Button::new(text_of(slot)).selected(current == Some(slot));
            let mut response = ui
                .add_enabled_ui(enabled, |ui| match cut_width {
                    Some(width) => {
                        let size = vec2(width, ui.spacing().interact_size.y);
                        ui.add_sized(size, button.truncate())
                    }
                    None => ui.add(button.min_size(vec2(slot_width, 0.0))),
                })
                .inner;
            if let Some(details) = &label.details {
                response = response.on_hover_text(details);
            }
            if response.clicked() {
                let action = match zone {
                    Zone::Main => Action::QuickSelect(slot),
                    Zone::Zone2 => Action::Zone2QuickSelect(slot),
                };
                actions.push(action);
            }
        }
        pending_slot(ui, pending);
    });
}

fn sleep_text(language: Language, sleep: Option<SleepTimer>) -> String {
    match sleep {
        None => UNKNOWN_VALUE.to_owned(),
        Some(SleepTimer::Off) => tr(language, Text::SleepOff).to_owned(),
        Some(SleepTimer::Minutes(minutes)) => minutes_text(language, minutes),
    }
}

fn minutes_text(language: Language, minutes: u16) -> String {
    format!("{minutes} {}", tr(language, Text::Minutes))
}

pub(crate) fn sleep_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let current = zone_state(model, zone).sleep;
    let pending = model.pending().is_pending(ControlId::Sleep(zone));
    let chosen = combo_row(
        ui,
        RowLabel::with_icon(icons::SLEEP, tr(language, Text::SleepTimer)),
        "sleep",
        sleep_text(language, current),
        pending,
        |ui| {
            let off = ui.selectable_label(
                current == Some(SleepTimer::Off),
                tr(language, Text::SleepOff),
            );
            let mut chosen = off.clicked().then_some(None);
            for minutes in SLEEP_CHOICES_MINUTES {
                let selected = current == Some(SleepTimer::Minutes(minutes));
                let choice = ui.selectable_label(selected, minutes_text(language, minutes));
                if choice.clicked() {
                    chosen = Some(Some(minutes));
                }
            }
            chosen
        },
    );
    if let Some(minutes) = chosen {
        actions.push(Action::Sleep { zone, minutes });
    }
}
