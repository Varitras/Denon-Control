//! The HEOS playback row inside "Now playing": transport buttons, repeat and shuffle, the
//! position and the queue. Draws the model and reports actions, never sends.

use denon_core::{
    HeosPlayback, MediaKind, NowPlaying, PlayState, PlaybackCommand, QueueEntry, Repeat,
    is_heos_source,
};
use eframe::egui::{Align, CollapsingHeader, Layout, RichText, Ui};

use super::theme::Tokens;
use super::widgets::{toggle_row, value_row};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, tr};

const QUEUE_ID: &str = "heos-queue";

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
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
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
    // Left to right whatever the card's layout, so the buttons keep the player's order.
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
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
    let Some(mode) = playback.mode else {
        return;
    };
    let repeat_text = format!(
        "{}: {}",
        tr(language, Text::Repeat),
        tr(language, repeat_name(mode.repeat))
    );
    if ui.button(repeat_text).clicked() {
        actions.push(Action::Playback(PlaybackCommand::SetRepeat(next_repeat(
            mode.repeat,
        ))));
    }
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

fn next_repeat(repeat: Repeat) -> Repeat {
    match repeat {
        Repeat::Off => Repeat::All,
        Repeat::All => Repeat::One,
        Repeat::One => Repeat::Off,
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
