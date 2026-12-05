//! The HEOS playback row inside "Now playing": transport buttons, repeat and shuffle, the
//! position and the queue. Draws the model and reports actions, never sends.

use denon_core::{
    HeosPlayback, MediaKind, NowPlaying, PlayState, PlaybackCommand, QueueEntry, Repeat,
    is_heos_source,
};
use eframe::egui::{CollapsingHeader, RichText, Ui};

use super::theme::Tokens;
use super::widgets::{toggle_row, value_row};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::steps;
use crate::text::{Language, Text, tr};

const QUEUE_ID: &str = "heos-queue";

/// One row of the playback group, each a part of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaybackPart {
    Buttons,
    Repeat,
    Shuffle,
    Position,
    Queue,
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
        PlaybackPart::Repeat => {
            ui.add_enabled_ui(!pending, |ui| {
                repeat_button(ui, playback, language, actions)
            });
        }
        PlaybackPart::Shuffle => {
            ui.add_enabled_ui(!pending, |ui| {
                shuffle_row(ui, playback, pending, language, actions)
            });
        }
        PlaybackPart::Position => {
            let now = ui.input(|input| input.time);
            if let Some(progress) = model.shown_progress(now) {
                value_row(ui, tr(language, Text::Position), &progress.clock_text());
            }
        }
        PlaybackPart::Queue => queue(ui, playback, media.queue_id, language),
    }
}

pub fn show(
    ui: &mut Ui,
    model: &DeviceModel,
    media: &NowPlaying,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let Some(playback) = &model.state.playback else {
        return;
    };
    let pending = model.pending().is_pending(ControlId::Playback);
    let on_station = media.kind == Some(MediaKind::Station);
    let now = ui.input(|input| input.time);
    ui.add_enabled_ui(!pending, |ui| {
        transport_row(ui, playback, on_station, language, actions);
        if on_station {
            let tokens = Tokens::get(ui.ctx());
            ui.label(RichText::new(tr(language, Text::NotForStation)).color(tokens.text_dim));
        }
        mode_rows(ui, playback, pending, language, actions);
    });
    if let Some(progress) = model.shown_progress(now) {
        value_row(ui, tr(language, Text::Position), &progress.clock_text());
    }
    queue(ui, playback, media.queue_id, language);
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
    });
}

fn mode_rows(
    ui: &mut Ui,
    playback: &HeosPlayback,
    pending: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    repeat_button(ui, playback, language, actions);
    shuffle_row(ui, playback, pending, language, actions);
}

fn repeat_button(
    ui: &mut Ui,
    playback: &HeosPlayback,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let Some(mode) = playback.mode else {
        return;
    };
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
}

fn shuffle_row(
    ui: &mut Ui,
    playback: &HeosPlayback,
    pending: bool,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let Some(mode) = playback.mode else {
        return;
    };
    if let Some(shuffle) = toggle_row(ui, tr(language, Text::Shuffle), mode.shuffle, pending) {
        actions.push(Action::Playback(PlaybackCommand::SetShuffle(shuffle)));
    }
}

fn repeat_name(repeat: Repeat) -> Text {
    match repeat {
        Repeat::Off => Text::RepeatOff,
        Repeat::All => Text::RepeatAll,
        Repeat::One => Text::RepeatOne,
    }
}

fn queue(ui: &mut Ui, playback: &HeosPlayback, playing: Option<i64>, language: Language) {
    if playback.queue_count == 0 {
        return;
    }
    let header = format!("{} ({})", tr(language, Text::Queue), playback.queue_count);
    CollapsingHeader::new(header)
        .id_salt(QUEUE_ID)
        .show(ui, |ui| {
            for entry in &playback.queue {
                queue_row(ui, entry, playing == Some(entry.queue_id));
            }
            let more = playback.queue_count.saturating_sub(playback.queue.len());
            if more > 0 {
                ui.label(format!("+ {more} {}", tr(language, Text::QueueMore)));
            }
        });
}

fn queue_row(ui: &mut Ui, entry: &QueueEntry, is_playing: bool) {
    let parts: Vec<&str> = [entry.song.as_deref(), entry.artist.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    let text = RichText::new(parts.join(" – "));
    let text = if is_playing { text.strong() } else { text };
    ui.label(text);
}
