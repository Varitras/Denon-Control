//! The HEOS playback rows inside "Now playing": transport buttons (with repeat and shuffle) and the
//! position bar, each a part of its own. Draws the model and reports actions, never sends.

use denon_core::{
    HeosPlayback, MediaKind, NowPlaying, PlayState, PlaybackCommand, Progress, Repeat,
    is_heos_source,
};
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Response, RichText, Role, Sense,
    StrokeKind, TextStyle, Ui, Vec2, WidgetInfo, vec2,
};

use super::player_icons::{PlayerIcon, paint_icon};
use super::theme::Tokens;
use super::widgets::focus_ring;
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::steps;
use crate::text::{Language, Text, tr};

/// One row of the playback group, each a part of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackPart {
    Buttons,
    Position,
}

/// Draws one row of the playback group.
pub fn show_part(
    ui: &mut Ui,
    model: &DeviceModel,
    media: &NowPlaying,
    language: Language,
    part: PlaybackPart,
    actions: &mut Vec<Action>,
) {
    let Some(playback) = &model.state.playback else {
        return;
    };
    let pending = model.pending().is_pending(ControlId::Playback);
    let on_station = is_station(Some(media));
    match part {
        PlaybackPart::Buttons => {
            ui.add_enabled_ui(!pending, |ui| {
                transport_row(ui, playback, on_station, language, actions);
                if on_station {
                    let tokens = Tokens::get(ui.ctx());
                    let note =
                        RichText::new(tr(language, Text::NotForStation)).color(tokens.text_dim);
                    ui.label(note);
                }
            });
        }
        PlaybackPart::Position => {
            let now = ui.input(|input| input.time);
            if let Some(progress) = model.shown_progress(now) {
                progress_bar(ui, &progress);
            }
        }
    }
}

pub(super) fn is_station(media: Option<&NowPlaying>) -> bool {
    media.is_some_and(|media| media.kind == Some(MediaKind::Station))
}

/// "Library…" also off the HEOS source; "Save as favourite" only while a station plays on it,
/// because HEOS saves only the station it plays. No star glyph: the app's fonts have none.
pub(super) fn library_buttons(
    ui: &mut Ui,
    model: &DeviceModel,
    media: Option<&NowPlaying>,
    language: Language,
    actions: &mut Vec<Action>,
) -> Vec<Response> {
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    let savable = on_heos && is_station(media);
    let pending = model.pending().is_pending(ControlId::Library);
    let library = ui.button(tr(language, Text::Library));
    if library.clicked() {
        actions.push(Action::OpenLibrary);
    }
    if !savable {
        return vec![library];
    }
    let save = eframe::egui::Button::new(tr(language, Text::SaveFavourite));
    let save = ui.add_enabled(!pending, save);
    if save.clicked() {
        actions.push(Action::AddFavourite);
    }
    vec![library, save]
}

/// The row is shared out by these weights, also while HEOS has not reported shuffle and repeat
/// yet, so the four transport buttons do not jump when those two arrive.
const TRANSPORT_WEIGHT: f32 = 1.0;
const PRIMARY_WEIGHT: f32 = 1.6;
const MODE_WEIGHT: f32 = 0.7;
const BUTTON_COUNT: usize = 6;
const ROW_WEIGHT: f32 = 3.0 * TRANSPORT_WEIGHT + PRIMARY_WEIGHT + 2.0 * MODE_WEIGHT;
const BUTTON_HEIGHT: f32 = 32.0;
const ICON_SIDE: f32 = 14.0;
/// Marks repeat one, small below and right of the repeat symbol.
const REPEAT_ONE_MARK: &str = "1";
const REPEAT_ONE_SIZE: f32 = 9.0;
const BAR_HEIGHT: f32 = 4.0;
/// The player header's round buttons.
pub(super) const ROUND_PLAY_SIDE: f32 = 34.0;
const ROUND_BUTTON_SIDE: f32 = 30.0;
const ROUND_BUTTON_GAP: f32 = 2.0;

/// Which buttons the player header has room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeaderButtons {
    All,
    OnlyPlay,
}

/// The buttons of the player header, with the names, commands and locks of the row's.
pub(super) fn header_buttons(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    wanted: HeaderButtons,
    actions: &mut Vec<Action>,
) {
    let Some(playback) = &model.state.playback else {
        return;
    };
    let pending = model.pending().is_pending(ControlId::Playback);
    let on_station = is_station(model.state.media.as_ref());
    ui.spacing_mut().item_spacing.x = ROUND_BUTTON_GAP;
    for button in player_buttons(playback, on_station, language) {
        let is_play = button.kind == ButtonKind::Primary;
        if wanted == HeaderButtons::OnlyPlay && !is_play {
            continue;
        }
        let side = if is_play {
            ROUND_PLAY_SIDE
        } else {
            ROUND_BUTTON_SIDE
        };
        let clicked = ui
            .add_enabled_ui(button.enabled && !pending, |ui| {
                icon_button(ui, &button, Vec2::splat(side), paint_round_button)
            })
            .inner
            .clicked();
        if clicked {
            actions.push(Action::Playback(button.command));
        }
    }
}

/// How a button of the row is weighted and drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ButtonKind {
    Transport,
    /// Play or pause, the one pressed most: wider and filled with the accent.
    Primary,
    /// Shuffle and repeat are settings: narrower and without a frame until hovered.
    Mode,
}

impl ButtonKind {
    fn weight(self) -> f32 {
        match self {
            Self::Transport => TRANSPORT_WEIGHT,
            Self::Primary => PRIMARY_WEIGHT,
            Self::Mode => MODE_WEIGHT,
        }
    }
}

/// One painted button of the transport row; one that is `on` is drawn in the accent.
struct PlayerButton {
    kind: ButtonKind,
    icon: PlayerIcon,
    name: String,
    command: PlaybackCommand,
    enabled: bool,
    on: bool,
    badge: Option<&'static str>,
}

fn transport_row(
    ui: &mut Ui,
    playback: &HeosPlayback,
    on_station: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let buttons = player_buttons(playback, on_station, language);
    let gaps = ui.spacing().item_spacing.x * (BUTTON_COUNT - 1) as f32;
    let width_per_weight = (ui.available_width() - gaps) / ROW_WEIGHT;
    ui.horizontal(|ui| {
        for button in buttons {
            let width = width_per_weight * button.kind.weight();
            let clicked = ui
                .add_enabled_ui(button.enabled, |ui| {
                    icon_button(ui, &button, vec2(width, BUTTON_HEIGHT), paint_button)
                })
                .inner
                .clicked();
            if clicked {
                actions.push(Action::Playback(button.command));
            }
        }
    });
}

fn player_buttons(
    playback: &HeosPlayback,
    on_station: bool,
    language: Language,
) -> Vec<PlayerButton> {
    let playing = playback.state == PlayState::Play;
    let (toggle_icon, toggle_text, toggle_command) = if playing {
        (PlayerIcon::Pause, Text::Pause, PlaybackCommand::Pause)
    } else {
        (PlayerIcon::Play, Text::Play, PlaybackCommand::Play)
    };
    let transport = [
        (
            ButtonKind::Transport,
            PlayerIcon::Previous,
            Text::Previous,
            PlaybackCommand::Previous,
            !on_station,
        ),
        (
            ButtonKind::Primary,
            toggle_icon,
            toggle_text,
            toggle_command,
            true,
        ),
        (
            ButtonKind::Transport,
            PlayerIcon::Stop,
            Text::Stop,
            PlaybackCommand::Stop,
            true,
        ),
        (
            ButtonKind::Transport,
            PlayerIcon::Next,
            Text::Next,
            PlaybackCommand::Next,
            !on_station,
        ),
    ];
    let mut buttons: Vec<PlayerButton> = transport
        .into_iter()
        .map(|(kind, icon, text, command, enabled)| PlayerButton {
            kind,
            icon,
            name: tr(language, text).to_owned(),
            command,
            enabled,
            on: false,
            badge: None,
        })
        .collect();
    let Some(mode) = playback.mode else {
        return buttons;
    };
    let shuffle_value = if mode.shuffle {
        Text::ShuffleOn
    } else {
        Text::ShuffleOff
    };
    buttons.push(PlayerButton {
        kind: ButtonKind::Mode,
        icon: PlayerIcon::Shuffle,
        name: format!(
            "{}: {}",
            tr(language, Text::Shuffle),
            tr(language, shuffle_value)
        ),
        command: PlaybackCommand::SetShuffle(!mode.shuffle),
        enabled: true,
        on: mode.shuffle,
        badge: None,
    });
    let repeat_one = mode.repeat == Repeat::One;
    buttons.push(PlayerButton {
        kind: ButtonKind::Mode,
        icon: PlayerIcon::Repeat,
        name: format!(
            "{}: {}",
            tr(language, Text::Repeat),
            tr(language, repeat_name(mode.repeat))
        ),
        command: PlaybackCommand::SetRepeat(steps::next_repeat(mode.repeat)),
        enabled: true,
        on: mode.repeat != Repeat::Off,
        badge: repeat_one.then_some(REPEAT_ONE_MARK),
    });
    buttons
}

/// A button with a painted symbol; its name is what a screen reader says and the tooltip. A
/// disabled `ui` disables it, and its painter fades it.
fn icon_button(
    ui: &mut Ui,
    button: &PlayerButton,
    size: Vec2,
    paint: fn(&Ui, Rect, &Response, &PlayerButton),
) -> Response {
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = button.name.as_str();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
    if ui.is_rect_visible(rect) {
        paint(ui, rect, &response, button);
    }
    response.on_hover_text(name).on_disabled_hover_text(name)
}

/// Play or pause while it can be pressed is filled with the accent.
fn is_filled(ui: &Ui, button: &PlayerButton) -> bool {
    button.kind == ButtonKind::Primary && ui.is_enabled()
}

fn accent_fill(tokens: &Tokens, response: &Response) -> Color32 {
    if response.hovered() {
        tokens.accent_hover
    } else {
        tokens.accent
    }
}

fn paint_button(ui: &Ui, rect: Rect, response: &Response, button: &PlayerButton) {
    let visuals = ui.style().interact(response);
    let tokens = Tokens::get(ui.ctx());
    let painter = ui.painter();
    let framed = button.kind != ButtonKind::Mode || response.hovered();
    if is_filled(ui, button) {
        let fill = accent_fill(&tokens, response);
        painter.rect_filled(rect, visuals.corner_radius, fill);
    } else if framed {
        painter.rect(
            rect,
            visuals.corner_radius,
            visuals.weak_bg_fill,
            visuals.bg_stroke,
            StrokeKind::Inside,
        );
    }
    paint_symbol(ui, rect, button, visuals.fg_stroke.color);
}

/// A button of the player header: no frame, a circle behind play or pause and under the pointer.
fn paint_round_button(ui: &Ui, rect: Rect, response: &Response, button: &PlayerButton) {
    let tokens = Tokens::get(ui.ctx());
    let radius = rect.width() / 2.0;
    if is_filled(ui, button) {
        let fill = accent_fill(&tokens, response);
        ui.painter().circle_filled(rect.center(), radius, fill);
    } else if response.hovered() && ui.is_enabled() {
        ui.painter()
            .circle_filled(rect.center(), radius, tokens.hover);
    }
    paint_symbol(ui, rect, button, tokens.text);
    if response.has_focus() {
        focus_ring(ui, rect, radius);
    }
}

/// The symbol of `button` with its mark, in `resting` unless the button is filled or on.
fn paint_symbol(ui: &Ui, rect: Rect, button: &PlayerButton, resting: Color32) {
    let tokens = Tokens::get(ui.ctx());
    let painter = ui.painter();
    let colour = if is_filled(ui, button) {
        tokens.accent_text
    } else if button.on {
        tokens.accent_foreground()
    } else {
        resting
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(ICON_SIDE));
    paint_icon(painter, icon_rect, button.icon, colour);
    if let Some(badge) = button.badge {
        painter.text(
            icon_rect.right_bottom(),
            Align2::LEFT_CENTER,
            badge,
            FontId::proportional(REPEAT_ONE_SIZE),
            colour,
        );
    }
}

/// How tall [`progress_bar`] is with its times below.
pub(super) fn progress_bar_height(ui: &Ui) -> f32 {
    BAR_HEIGHT + ui.spacing().item_spacing.y + ui.text_style_height(&TextStyle::Small)
}

/// A bar the width of the card with the elapsed time below on the left and the remaining time on
/// the right; without a duration (a station) only the elapsed time.
pub(super) fn progress_bar(ui: &mut Ui, progress: &Progress) {
    let tokens = Tokens::get(ui.ctx());
    let time = |text: String| RichText::new(text).small().color(tokens.text_dim);
    let Some(remaining) = progress.remaining_text() else {
        ui.label(time(progress.elapsed_text()));
        return;
    };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), BAR_HEIGHT), Sense::hover());
    let rounding = CornerRadius::same((BAR_HEIGHT / 2.0) as u8);
    ui.painter().rect_filled(rect, rounding, tokens.rail());
    let played = Rect::from_min_size(
        rect.min,
        vec2(rect.width() * played_share(progress), rect.height()),
    );
    ui.painter().rect_filled(played, rounding, tokens.accent);
    ui.horizontal(|ui| {
        ui.label(time(progress.elapsed_text()));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(time(remaining));
        });
    });
}

/// How much of the title has played, from 0 to 1.
fn played_share(progress: &Progress) -> f32 {
    let Some(duration) = progress.duration.filter(|duration| !duration.is_zero()) else {
        return 0.0;
    };
    (progress.position.as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
}

fn repeat_name(repeat: Repeat) -> Text {
    match repeat {
        Repeat::Off => Text::RepeatOff,
        Repeat::All => Text::RepeatAll,
        Repeat::One => Text::RepeatOne,
    }
}
