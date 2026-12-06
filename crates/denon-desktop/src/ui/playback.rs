//! The HEOS playback rows inside "Now playing": transport buttons (with repeat and shuffle) and the
//! position, each a part of its own. Draws the model and reports actions, never sends.

use denon_core::{
    HeosPlayback, MediaKind, NowPlaying, PlayState, PlaybackCommand, Repeat, is_heos_source,
};
use eframe::egui::{RichText, Ui};

use super::theme::Tokens;
use super::widgets::value_row;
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
    let on_station = media.kind == Some(MediaKind::Station);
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
                value_row(ui, tr(language, Text::Position), &progress.clock_text());
            }
        }
    }
}

/// "Library…" also off the HEOS source; "Save as favourite" only while a station plays on it,
/// because HEOS saves only the station it plays. No star glyph: the app's fonts have none.
pub fn library_row(
    ui: &mut Ui,
    model: &DeviceModel,
    media: &NowPlaying,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let on_heos = is_heos_source(model.state.main.source.as_ref());
    let savable = on_heos && media.kind == Some(MediaKind::Station);
    let pending = model.pending().is_pending(ControlId::Library);
    ui.horizontal(|ui| {
        if ui.button(tr(language, Text::Library)).clicked() {
            actions.push(Action::OpenLibrary);
        }
        if !savable {
            return;
        }
        let save = eframe::egui::Button::new(tr(language, Text::SaveFavourite));
        if ui.add_enabled(!pending, save).clicked() {
            actions.push(Action::AddFavourite);
        }
    });
}

fn transport_row(
    ui: &mut Ui,
    playback: &HeosPlayback,
    on_station: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let (toggle_text, toggle_command) = if playback.state == PlayState::Play {
        (Text::Pause, PlaybackCommand::Pause)
    } else {
        (Text::Play, PlaybackCommand::Play)
    };
    let buttons = [
        (Text::Previous, PlaybackCommand::Previous, !on_station),
        (toggle_text, toggle_command, true),
        (Text::Stop, PlaybackCommand::Stop, true),
        (Text::Next, PlaybackCommand::Next, !on_station),
    ];
    ui.horizontal(|ui| {
        for (text, command, enabled) in buttons {
            if ui
                .add_enabled(enabled, eframe::egui::Button::new(tr(language, text)))
                .clicked()
            {
                actions.push(Action::Playback(command));
            }
        }
        let Some(mode) = playback.mode else {
            return;
        };
        let shuffle_value = if mode.shuffle {
            Text::ShuffleOn
        } else {
            Text::ShuffleOff
        };
        let shuffle_text = format!(
            "{}: {}",
            tr(language, Text::Shuffle),
            tr(language, shuffle_value)
        );
        if ui.button(shuffle_text).clicked() {
            actions.push(Action::Playback(PlaybackCommand::SetShuffle(!mode.shuffle)));
        }
        let repeat_text = format!(
            "{}: {}",
            tr(language, Text::Repeat),
            tr(language, repeat_name(mode.repeat))
        );
        if ui.button(repeat_text).clicked() {
            actions.push(Action::Playback(PlaybackCommand::SetRepeat(
                steps::next_repeat(mode.repeat),
            )));
        }
    });
}

fn repeat_name(repeat: Repeat) -> Text {
    match repeat {
        Repeat::Off => Text::RepeatOff,
        Repeat::All => Text::RepeatAll,
        Repeat::One => Text::RepeatOne,
    }
}
