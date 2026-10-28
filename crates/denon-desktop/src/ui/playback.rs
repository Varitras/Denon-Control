//! The HEOS playback row inside "Now playing": transport buttons, repeat and shuffle, the
//! position and the queue. Draws the model and reports actions, never sends.

use std::time::Duration;

use denon_core::{
    HeosPlayback, MediaKind, NowPlaying, PlayState, PlaybackCommand, Progress, QueueEntry, Repeat,
};
use eframe::egui::{Align, CollapsingHeader, Layout, RichText, Ui};

use super::theme::Tokens;
use super::widgets::{toggle_row, value_row};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::text::{Language, Text, tr};

const QUEUE_ID: &str = "heos-queue";
const SECONDS_PER_MINUTE: u64 = 60;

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
        value_row(ui, tr(language, Text::Position), &progress_text(progress));
    }
    queue(ui, playback, media.queue_id, language);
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

fn minutes_and_seconds(duration: Duration) -> String {
    let seconds = duration.as_secs();
    format!(
        "{}:{:02}",
        seconds / SECONDS_PER_MINUTE,
        seconds % SECONDS_PER_MINUTE
    )
}

fn progress_text(progress: Progress) -> String {
    let position = minutes_and_seconds(progress.position);
    match progress.duration {
        Some(duration) => format!("{position} / {}", minutes_and_seconds(duration)),
        None => position,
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
