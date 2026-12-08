//! The rows of the Sound tab (sound mode, Dirac, tone and subwoofer controls, the read-only
//! audio states, sound details and channel levels) and of what HEOS plays.

use denon_core::{
    Channel, DynamicCompression, DynamicVolumeLevel, KnownDynamicCompression,
    KnownDynamicVolumeLevel, KnownMultEqMode, KnownSoundMode, KnownSoundModeCategory, MultEqMode,
    NowPlaying, SoundMode, SoundModeCategory, SoundModeMenu,
};
use eframe::egui::{Id, Label, PopupCloseBehavior, RichText, Ui};

use super::cover::cover;
use super::customise::Edit;
use super::icons;
use super::playback::{self, PlaybackPart};
use super::theme::Tokens;
use super::widgets::{
    RowLabel, StepperLimits, UNKNOWN_VALUE, choice_row, combo_row, combo_row_with,
    limited_stepper_row, section_label, step_row, stepper_row, toggle_row, value_row,
};
use crate::model::action::{Action, ControlId};
use crate::model::device::{DeviceModel, settable_sound_mode_groups, sound_mode_menu_view};
use crate::model::layout::{ChannelKey, CustomKey, ItemId};
use crate::model::sound_details::{
    SoundDetailRow, SoundDetailText, Unit, label as detail_label, sound_detail_rows as detail_rows,
};
use crate::model::steps;
use crate::text::{Language, Text, decibels, tr};

fn pending(model: &DeviceModel, control: ControlId) -> bool {
    model.pending().is_pending(control)
}

fn on_off(language: Language, value: Option<bool>) -> &'static str {
    match value {
        None => UNKNOWN_VALUE,
        Some(true) => tr(language, Text::On),
        Some(false) => tr(language, Text::Off),
    }
}

/// The receiver's menu when it sent one; older models get the fixed list of the modes it takes as
/// a direct set.
pub(crate) fn sound_mode_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let menu = model
        .state
        .audio
        .sound_mode_menu
        .as_ref()
        .filter(|menu| !menu.entries.is_empty());
    match menu {
        Some(menu) => sound_mode_menu_row(ui, model, menu, language, actions),
        None => fixed_sound_mode_row(ui, model, language, actions),
    }
}

/// The category the picker shows: the receiver's own until the user picks another one, and the
/// receiver's again once it reports a different category.
#[derive(Debug, Clone, Copy)]
struct ShownCategory {
    receiver: Option<KnownSoundModeCategory>,
    shown: KnownSoundModeCategory,
}

const CATEGORIES: [(KnownSoundModeCategory, Text); 4] = [
    (KnownSoundModeCategory::Movie, Text::SoundCategoryMovie),
    (KnownSoundModeCategory::Music, Text::SoundCategoryMusic),
    (KnownSoundModeCategory::Game, Text::SoundCategoryGame),
    (KnownSoundModeCategory::Pure, Text::SoundCategoryPure),
];

fn sound_mode_menu_row(
    ui: &mut Ui,
    model: &DeviceModel,
    menu: &SoundModeMenu,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let active_name = menu
        .entries
        .iter()
        .find(|entry| entry.active)
        .map(|entry| entry.name.clone());
    let current_text = active_name
        .or_else(|| {
            model
                .state
                .audio
                .sound_mode
                .as_ref()
                .map(ToString::to_string)
        })
        .unwrap_or_else(|| UNKNOWN_VALUE.to_owned());
    let receiver = match &menu.category {
        Some(SoundModeCategory::Known(known)) => Some(*known),
        _ => None,
    };
    let memory = ui.make_persistent_id(("sound-mode-category", &model.name));
    let chosen = combo_row_with(
        ui,
        RowLabel::of(language, Text::SoundMode),
        "sound-mode",
        &current_text,
        pending(model, ControlId::SoundMode),
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            reserve_tallest_category(ui, menu);
            let shown = shown_category(ui, memory, receiver);
            let shown = category_buttons(ui, shown, language);
            ui.data_mut(|data| data.insert_temp(memory, ShownCategory { receiver, shown }));
            menu_choices(ui, menu, shown, language)
        },
    );
    if let Some(name) = chosen {
        actions.push(Action::SoundModeEntry {
            category: shown_category(ui, memory, receiver),
            name,
        });
    }
}

/// The drop-down takes the height of its tallest category, so switching to a short one (Pure
/// often has two entries) does not make it jump small. Every row is counted at a control's
/// height, the category buttons as one more row.
fn reserve_tallest_category(ui: &mut Ui, menu: &SoundModeMenu) {
    let tallest = CATEGORIES
        .iter()
        .map(|(category, _)| {
            sound_mode_menu_view(menu, *category)
                .iter()
                .map(|(_, choices)| 1 + choices.len())
                .sum::<usize>()
        })
        .max()
        .unwrap_or_default();
    let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
    ui.set_min_height((tallest + 1) as f32 * row);
}

fn shown_category(
    ui: &Ui,
    memory: Id,
    receiver: Option<KnownSoundModeCategory>,
) -> KnownSoundModeCategory {
    let stored: Option<ShownCategory> = ui.data(|data| data.get_temp(memory));
    let fallback = receiver.unwrap_or(KnownSoundModeCategory::Movie);
    stored
        .filter(|stored| stored.receiver == receiver)
        .map_or(fallback, |stored| stored.shown)
}

/// The four mode buttons of the remote; clicking one only changes the list shown.
fn category_buttons(
    ui: &mut Ui,
    shown: KnownSoundModeCategory,
    language: Language,
) -> KnownSoundModeCategory {
    let mut picked = shown;
    ui.horizontal(|ui| {
        for (category, text) in CATEGORIES {
            if ui
                .selectable_label(category == shown, tr(language, text))
                .clicked()
            {
                picked = category;
            }
        }
    });
    picked
}

/// The chosen entry's name; the active one is never returned, the receiver would not answer.
fn menu_choices(
    ui: &mut Ui,
    menu: &SoundModeMenu,
    shown: KnownSoundModeCategory,
    language: Language,
) -> Option<String> {
    let mut chosen = None;
    for (group, choices) in sound_mode_menu_view(menu, shown) {
        section_label(ui, tr(language, group));
        for choice in choices {
            if ui.selectable_label(choice.active, &choice.name).clicked() {
                ui.close();
                if !choice.active {
                    chosen = Some(choice.name);
                }
            }
        }
    }
    chosen
}

fn fixed_sound_mode_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let current = model.state.audio.sound_mode.as_ref();
    let current_text = current.map_or_else(|| UNKNOWN_VALUE.to_owned(), ToString::to_string);
    let chosen = combo_row(
        ui,
        RowLabel::of(language, Text::SoundMode),
        "sound-mode",
        &current_text,
        pending(model, ControlId::SoundMode),
        |ui| {
            let mut chosen = None;
            for (group, modes) in settable_sound_mode_groups() {
                section_label(ui, tr(language, group));
                for mode in modes {
                    if sound_mode_choice(ui, current, mode) {
                        chosen = Some(mode);
                    }
                }
            }
            chosen
        },
    );
    if let Some(mode) = chosen {
        actions.push(Action::SoundMode(mode));
    }
}

fn sound_mode_choice(ui: &mut Ui, current: Option<&SoundMode>, mode: KnownSoundMode) -> bool {
    let selected = current == Some(&SoundMode::Known(mode));
    ui.selectable_label(selected, mode.token()).clicked()
}

pub(crate) fn dirac_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let slots = model.dirac_slots();
    let current = model.state.audio.dirac_active_slot;
    let slot_name = |index: u8| {
        slots
            .iter()
            .find(|(known, _)| *known == index)
            .map_or_else(|| index.to_string(), |(_, name)| name.clone())
    };
    let current_text = match current {
        None => UNKNOWN_VALUE.to_owned(),
        Some(None) => tr(language, Text::DiracOff).to_owned(),
        Some(Some(index)) => slot_name(index),
    };
    let chosen = combo_row(
        ui,
        RowLabel::of(language, Text::DiracSlot),
        "dirac",
        &current_text,
        pending(model, ControlId::Dirac),
        |ui| {
            let off = ui.selectable_label(current == Some(None), tr(language, Text::DiracOff));
            let mut chosen = off.clicked().then_some(None);
            for (index, name) in &slots {
                let selected = current == Some(Some(*index));
                if ui.selectable_label(selected, name).clicked() {
                    chosen = Some(Some(*index));
                }
            }
            chosen
        },
    );
    if let Some(slot) = chosen {
        actions.push(Action::Dirac(slot));
    }
}

/// The active slot's filter type and state, for its status chip; nothing while Dirac is off or
/// the slot has not been read.
pub(crate) fn dirac_filter_text(model: &DeviceModel, language: Language) -> Option<String> {
    let audio = &model.state.audio;
    let Some(Some(active)) = audio.dirac_active_slot else {
        return None;
    };
    let slot = audio.dirac_slots.get(&active)?;
    let loaded = slot.filter_loaded.map(|loaded| {
        let text = if loaded {
            Text::FilterLoaded
        } else {
            Text::FilterEmpty
        };
        tr(language, text)
    });
    let parts: Vec<&str> = [slot.filter_type.as_deref(), loaded]
        .into_iter()
        .flatten()
        .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

pub(crate) fn tone_control_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let tone_pending = pending(model, ControlId::ToneControl);
    let tone_on = model.state.audio.tone_control.unwrap_or(false);
    if let Some(on) = toggle_row(
        ui,
        RowLabel::of(language, Text::ToneControl),
        tone_on,
        tone_pending,
    ) {
        actions.push(Action::ToneControl(on));
    }
}

pub(crate) fn bass_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let level = model.state.audio.bass;
    if let Some(level) = tone_row(ui, model, language, Text::Bass, level, ControlId::Bass) {
        actions.push(Action::Bass(level));
    }
}

pub(crate) fn treble_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let level = model.state.audio.treble;
    if let Some(level) = tone_row(ui, model, language, Text::Treble, level, ControlId::Treble) {
        actions.push(Action::Treble(level));
    }
}

/// One bass or treble stepper; returns the level a click asks for.
fn tone_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    label: Text,
    current: Option<i8>,
    control: ControlId,
) -> Option<i8> {
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let step = stepper_row(
        ui,
        RowLabel::of(language, label),
        &value_text,
        pending(model, control),
    );
    steps::tone(current).chosen(step.up, step.down)
}

pub(crate) fn subwoofer_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    index: u8,
    actions: &mut Vec<Action>,
) {
    let Some(level) = model.state.audio.subwoofer_levels.get(&index) else {
        return;
    };
    let label = format!("{} {index}", tr(language, Text::Subwoofer));
    let control = ControlId::SubwooferLevel(index);
    let value_text = decibels(language, level.decibels());
    let step = ui
        .push_id(("subwoofer", index), |ui| {
            let row = RowLabel::dashboard(icons::for_text(Text::Subwoofer), &label);
            stepper_row(ui, row, &value_text, pending(model, control))
        })
        .inner;
    let next = steps::level(Some(level.decibels())).chosen(step.up, step.down);
    if let Some(decibels) = next {
        actions.push(Action::SubwooferLevel { index, decibels });
    }
}

pub(crate) fn subwoofer_mode_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let mode_pending = pending(model, ControlId::SubwooferMode);
    let mode_on = model.state.audio.subwoofer_mode.unwrap_or(false);
    if let Some(on) = toggle_row(
        ui,
        RowLabel::of(language, Text::SubwooferMode),
        mode_on,
        mode_pending,
    ) {
        actions.push(Action::SubwooferMode(on));
    }
}

/// Known values are translated; a token this build does not know is shown as the device sent it.
fn dynamic_volume_text(language: Language, level: Option<&DynamicVolumeLevel>) -> String {
    let text = match level {
        None => return UNKNOWN_VALUE.to_owned(),
        Some(DynamicVolumeLevel::Unknown(raw)) => return raw.clone(),
        Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Off)) => Text::Off,
        Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Light)) => Text::DynamicVolumeLight,
        Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Medium)) => {
            Text::DynamicVolumeMedium
        }
        Some(DynamicVolumeLevel::Known(KnownDynamicVolumeLevel::Heavy)) => Text::DynamicVolumeHeavy,
    };
    tr(language, text).to_owned()
}

fn mult_eq_text(language: Language, mode: Option<&MultEqMode>) -> String {
    let text = match mode {
        None => return UNKNOWN_VALUE.to_owned(),
        Some(MultEqMode::Unknown(raw)) => return raw.clone(),
        Some(MultEqMode::Known(KnownMultEqMode::Off)) => Text::Off,
        Some(MultEqMode::Known(KnownMultEqMode::Audyssey)) => Text::MultEqAudyssey,
        Some(MultEqMode::Known(KnownMultEqMode::BypassLeftRight)) => Text::MultEqBypassLeftRight,
        Some(MultEqMode::Known(KnownMultEqMode::Flat)) => Text::MultEqFlat,
        Some(MultEqMode::Known(KnownMultEqMode::Manual)) => Text::MultEqManual,
    };
    tr(language, text).to_owned()
}

fn dynamic_compression_text(
    language: Language,
    compression: Option<&DynamicCompression>,
) -> String {
    let text = match compression {
        None => return UNKNOWN_VALUE.to_owned(),
        Some(DynamicCompression::Unknown(raw)) => return raw.clone(),
        Some(DynamicCompression::Known(KnownDynamicCompression::Off)) => Text::Off,
        Some(DynamicCompression::Known(KnownDynamicCompression::Auto)) => Text::Automatic,
        Some(DynamicCompression::Known(KnownDynamicCompression::Low)) => Text::CompressionLow,
        Some(DynamicCompression::Known(KnownDynamicCompression::Middle)) => Text::CompressionMiddle,
        Some(DynamicCompression::Known(KnownDynamicCompression::High)) => Text::CompressionHigh,
    };
    tr(language, text).to_owned()
}

/// Shown only: the receiver does not accept these over the network.
pub(crate) fn audyssey_value_rows(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let audio = &model.state.audio;
    let reference_level = audio.reference_level.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let rows = [
        (
            Text::DynamicEq,
            on_off(language, audio.dynamic_eq).to_owned(),
        ),
        (
            Text::DynamicVolume,
            dynamic_volume_text(language, audio.dynamic_volume.as_ref()),
        ),
        (Text::MultEq, mult_eq_text(language, audio.mult_eq.as_ref())),
        (Text::ReferenceLevel, reference_level),
        (Text::CinemaEq, on_off(language, audio.cinema_eq).to_owned()),
        (
            Text::DynamicCompression,
            dynamic_compression_text(language, audio.dynamic_compression.as_ref()),
        ),
        (
            Text::LoudnessManagement,
            on_off(language, audio.loudness_management).to_owned(),
        ),
    ];
    for (label, value) in rows {
        value_row(ui, RowLabel::of(language, label), &value);
    }
}

/// One sound detail row the receiver offers in the current mode.
pub(crate) fn sound_detail_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    item: &ItemId,
    actions: &mut Vec<Action>,
) {
    let Some(row) = detail_rows(&model.state.audio)
        .into_iter()
        .find(|row| &row.item == item)
    else {
        // Only reached with greyed-out settings shown: a detail the mode does not offer.
        if let ItemId::SoundDetail(kind) = item {
            value_row(
                ui,
                RowLabel::of(language, detail_label(*kind)),
                UNKNOWN_VALUE,
            );
        }
        return;
    };
    let label = RowLabel::of(language, row.label);
    let value = sound_detail_text(language, row.value);
    let pending = row
        .control
        .is_some_and(|control| model.pending().is_pending(control));
    let requested = sound_detail_control(ui, language, &row, label, &value, pending);
    actions.extend(requested);
}

fn sound_detail_control(
    ui: &mut Ui,
    language: Language,
    row: &SoundDetailRow,
    label: RowLabel,
    value: &str,
    pending: bool,
) -> Option<Action> {
    if let Some(step) = &row.step {
        return step_row(ui, label, value, step, pending);
    }
    if row.choices.is_empty() {
        value_row(ui, label, value);
        return None;
    }
    let text = |text: &SoundDetailText| sound_detail_text(language, *text);
    choice_row(ui, label, value, &row.choices, text, pending)
}

fn sound_detail_text(language: Language, text: SoundDetailText) -> String {
    match text {
        SoundDetailText::Fixed(text) => tr(language, text).to_owned(),
        SoundDetailText::Number(number) => number.to_string(),
        SoundDetailText::Amount { amount, unit } => {
            let unit = match unit {
                Unit::Milliseconds => "ms",
                Unit::Decibels => "dB",
                Unit::Hertz => "Hz",
            };
            format!("{amount} {unit}")
        }
    }
}

pub(crate) fn lfe_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let current = model.state.audio.lfe;
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let neighbours = steps::lfe(current);
    let pending = pending(model, ControlId::Lfe);
    let can_step = StepperLimits::from(&neighbours);
    let step = limited_stepper_row(
        ui,
        RowLabel::of(language, Text::Lfe),
        &value_text,
        pending,
        can_step,
    );
    if let Some(level) = neighbours.chosen(step.up, step.down) {
        actions.push(Action::Lfe(level));
    }
}

/// One reported channel level; the receiver lists them after every step, so a channel shows up
/// once it was reported at least once.
pub(crate) fn channel_level_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    key: &ChannelKey,
    actions: &mut Vec<Action>,
) {
    let channel = Channel::from(key);
    let Some(level) = model.state.audio.channel_volumes.get(&channel) else {
        return;
    };
    let value_text = decibels(language, level.decibels());
    let Channel::Known(known) = channel else {
        value_row(ui, &channel.to_string(), &value_text);
        return;
    };
    let can_step = StepperLimits::from(&steps::level(Some(level.decibels())));
    let pending = pending(model, ControlId::ChannelLevel(known));
    let step = ui
        .push_id(("channel-level", known.token()), |ui| {
            limited_stepper_row(ui, known.token(), &value_text, pending, can_step)
        })
        .inner;
    let requested = step.up || step.down;
    if requested {
        actions.push(Action::StepChannelLevel {
            channel: known,
            up: step.up,
        });
    }
}

/// The song's size in the player header.
const TITLE_SIZE: f32 = 20.0;
/// The cover beside the track rows in the player header.
const HEADER_COVER_SIDE: f32 = 112.0;

/// The track rows outside Customise mode: the cover on the left, beside it the shown rows in
/// their order without labels, the title large. Each row stays a part, so its menu still opens.
pub(crate) fn track_header(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    edit: &mut Edit,
    items: &[ItemId],
) {
    let Some(media) = &model.state.media else {
        return;
    };
    ui.horizontal_top(|ui| {
        if items.contains(&ItemId::Cover) {
            edit.part(ui, &CustomKey::Item(ItemId::Cover), false, |ui, _| {
                let url = media.image_url.as_deref();
                cover(ui, &model.covers, url, HEADER_COVER_SIDE, language);
            });
        }
        ui.vertical(|ui| {
            for item in items.iter().filter(|item| **item != ItemId::Cover) {
                let Some(text) = header_text(ui, media, item) else {
                    continue;
                };
                edit.part(ui, &CustomKey::Item(item.clone()), false, |ui, _| {
                    ui.add(Label::new(text).wrap());
                });
            }
        });
    });
}

/// How a track row reads in the player header; `None` for a row HEOS does not report.
fn header_text(ui: &Ui, media: &NowPlaying, item: &ItemId) -> Option<RichText> {
    let tokens = Tokens::get(ui.ctx());
    let text = match item {
        ItemId::Song => RichText::new(media.song.as_deref()?)
            .size(TITLE_SIZE)
            .strong(),
        ItemId::Artist => RichText::new(media.artist.as_deref()?),
        ItemId::Album => RichText::new(media.album.as_deref()?).color(tokens.text_dim),
        ItemId::Station => RichText::new(media.station.as_deref()?).color(tokens.text_dim),
        ItemId::MusicSource => RichText::new(music_source(media)?)
            .small()
            .color(tokens.text_dim),
        _ => return None,
    };
    Some(text)
}

/// One of title, artist, album and station with its label, as Customise mode lists them.
pub(crate) fn track_row(ui: &mut Ui, model: &DeviceModel, language: Language, item: &ItemId) {
    let Some(media) = &model.state.media else {
        return;
    };
    let (label, value) = match item {
        ItemId::Song => (Text::Song, &media.song),
        ItemId::Artist => (Text::Artist, &media.artist),
        ItemId::Album => (Text::Album, &media.album),
        ItemId::Station => (Text::Station, &media.station),
        _ => return,
    };
    if let Some(value) = value {
        value_row(ui, RowLabel::of(language, label), value);
    }
}

/// One row of the playback group; after stop HEOS may report no title while the buttons are
/// still needed.
pub(crate) fn playback_part(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    part: PlaybackPart,
    actions: &mut Vec<Action>,
) {
    let empty = NowPlaying::default();
    let media = model.state.media.as_ref().unwrap_or(&empty);
    playback::show_part(ui, model, media, language, part, actions);
}

pub(crate) fn music_source_row(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let Some(source) = model.state.media.as_ref().and_then(music_source) else {
        return;
    };
    value_row(ui, RowLabel::of(language, Text::MusicSource), &source);
}

/// The music service's name, or its number while HEOS has not named it.
fn music_source(media: &NowPlaying) -> Option<String> {
    media
        .source_name
        .clone()
        .or_else(|| media.source_id.map(|identifier| identifier.to_string()))
}

/// The library opens also off the HEOS source.
pub(crate) fn library_row(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let empty = NowPlaying::default();
    let media = model.state.media.as_ref().unwrap_or(&empty);
    playback::library_row(ui, model, media, language, actions);
}
