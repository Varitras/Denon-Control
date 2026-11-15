//! Column 3: sound mode, Dirac, tone and subwoofer controls, the read-only audio states and
//! channel levels, and what HEOS plays.

use denon_core::{
    Channel, ChannelLevel, DynamicCompression, DynamicVolumeLevel, KnownDynamicCompression,
    KnownDynamicVolumeLevel, KnownMultEqMode, KnownSoundMode, KnownSoundModeCategory,
    LEVEL_LIMIT_DECIBELS, LFE_DECIBELS, MultEqMode, NowPlaying, SoundMode, SoundModeCategory,
    SoundModeMenu,
};
use eframe::egui::{Id, PopupCloseBehavior, Ui};

use super::ViewState;
use super::playback;
use super::widgets::{
    CARD_GAP, StepperLimits, UNKNOWN_VALUE, card, choice_row, combo_row, combo_row_with,
    limited_stepper_row, section_label, step_row, stepper_row, toggle_row, value_row,
};
use crate::model::action::{Action, CHANNEL_STEP_DECIBELS, ControlId};
use crate::model::device::{DeviceModel, settable_sound_mode_groups, sound_mode_menu_view};
use crate::model::sound_details::{SoundDetailText, Unit, sound_detail_rows as detail_rows};
use crate::text::{Language, Text, decibels, tr};

/// The receiver's range for bass and treble.
const TONE_MINIMUM_DECIBELS: i8 = -6;
const TONE_MAXIMUM_DECIBELS: i8 = 6;
const TONE_STEP_DECIBELS: i8 = 1;
/// The receiver's range for a subwoofer level relative to its calibration.
const SUBWOOFER_MINIMUM_DECIBELS: f32 = -12.0;
const SUBWOOFER_MAXIMUM_DECIBELS: f32 = 12.0;
const SUBWOOFER_STEP_DECIBELS: f32 = 0.5;

pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    let language = view.language;
    card(ui, tr(language, Text::Sound), |ui| {
        sound_mode_row(ui, model, language, actions);
        let has_dirac = model
            .capabilities
            .as_ref()
            .is_some_and(|capabilities| capabilities.has_dirac);
        if has_dirac {
            dirac_row(ui, model, language, actions);
            dirac_filter_row(ui, model, language);
        }
        tone_rows(ui, model, language, actions);
        subwoofer_rows(ui, model, language, actions);
        lfe_row(ui, model, language, actions);
        ui.separator();
        audio_states(ui, model, language);
        sound_detail_rows(ui, model, language, actions);
        channel_level_rows(ui, model, language, actions);
    });
    now_playing(ui, model, language, actions);
}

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
fn sound_mode_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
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
        tr(language, Text::SoundMode),
        "sound-mode",
        &current_text,
        pending(model, ControlId::SoundMode),
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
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
        tr(language, Text::SoundMode),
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

fn dirac_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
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
        tr(language, Text::DiracSlot),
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

/// What the receiver reports about the active slot's filter; nothing while Dirac is off or the
/// slot has not been read.
fn dirac_filter_row(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let audio = &model.state.audio;
    let Some(Some(active)) = audio.dirac_active_slot else {
        return;
    };
    let Some(slot) = audio.dirac_slots.get(&active) else {
        return;
    };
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
    if parts.is_empty() {
        return;
    }
    value_row(ui, tr(language, Text::DiracFilter), &parts.join(", "));
}

/// The next value one step away, or `None` at the end of the range or while unknown.
fn tone_step(current: Option<i8>, up: bool) -> Option<i8> {
    let delta = if up {
        TONE_STEP_DECIBELS
    } else {
        -TONE_STEP_DECIBELS
    };
    let next = current?.checked_add(delta)?;
    (TONE_MINIMUM_DECIBELS..=TONE_MAXIMUM_DECIBELS)
        .contains(&next)
        .then_some(next)
}

fn tone_rows(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let audio = &model.state.audio;
    let tone_pending = pending(model, ControlId::ToneControl);
    let tone_on = audio.tone_control.unwrap_or(false);
    if let Some(on) = toggle_row(ui, tr(language, Text::ToneControl), tone_on, tone_pending) {
        actions.push(Action::ToneControl(on));
    }
    // The receiver ignores bass and treble while tone control is off.
    let tone_off = audio.tone_control == Some(false);
    if tone_off {
        ui.label(tr(language, Text::ToneControlIsOff));
    }
    ui.add_enabled_ui(!tone_off, |ui| {
        let bass = tone_row(ui, model, language, Text::Bass, audio.bass, ControlId::Bass);
        if let Some(level) = bass {
            actions.push(Action::Bass(level));
        }
        let treble = tone_row(
            ui,
            model,
            language,
            Text::Treble,
            audio.treble,
            ControlId::Treble,
        );
        if let Some(level) = treble {
            actions.push(Action::Treble(level));
        }
    });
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
        tr(language, label),
        &value_text,
        pending(model, control),
    );
    let requested = step.up || step.down;
    requested.then(|| tone_step(current, step.up)).flatten()
}

fn subwoofer_step(level: ChannelLevel, up: bool) -> Option<f32> {
    let delta = if up {
        SUBWOOFER_STEP_DECIBELS
    } else {
        -SUBWOOFER_STEP_DECIBELS
    };
    let next = level.decibels() + delta;
    (SUBWOOFER_MINIMUM_DECIBELS..=SUBWOOFER_MAXIMUM_DECIBELS)
        .contains(&next)
        .then_some(next)
}

fn subwoofer_rows(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let audio = &model.state.audio;
    for (index, level) in &audio.subwoofer_levels {
        let label = format!("{} {index}", tr(language, Text::Subwoofer));
        let control = ControlId::SubwooferLevel(*index);
        let value_text = decibels(language, level.decibels());
        let step = ui
            .push_id(("subwoofer", *index), |ui| {
                stepper_row(ui, &label, &value_text, pending(model, control))
            })
            .inner;
        let requested = step.up || step.down;
        let next = requested.then(|| subwoofer_step(*level, step.up)).flatten();
        if let Some(decibels) = next {
            actions.push(Action::SubwooferLevel {
                index: *index,
                decibels,
            });
        }
    }
    let mode_pending = pending(model, ControlId::SubwooferMode);
    let mode_on = audio.subwoofer_mode.unwrap_or(false);
    if let Some(on) = toggle_row(ui, tr(language, Text::SubwooferMode), mode_on, mode_pending) {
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

fn audio_states(ui: &mut Ui, model: &DeviceModel, language: Language) {
    let audio = &model.state.audio;
    // Without a calibration the receiver ignores these settings; they are greyed with the
    // reason instead of looking like stuck values.
    let not_calibrated = audio.audyssey_calibrated == Some(false);
    if not_calibrated {
        ui.label(tr(language, Text::AudysseyNotCalibrated));
    }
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
    ui.add_enabled_ui(!not_calibrated, |ui| {
        for (label, value) in rows {
            value_row(ui, tr(language, label), &value);
        }
    });
}

/// Greyed when the receiver says the detail does not apply in the current mode.
fn sound_detail_rows(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let rows = detail_rows(&model.state.audio);
    if rows.is_empty() {
        return;
    }
    section_label(ui, tr(language, Text::SoundDetails));
    for row in rows {
        let label = tr(language, row.label);
        let value = sound_detail_text(language, row.value);
        let pending = row
            .control
            .is_some_and(|control| model.pending().is_pending(control));
        let requested = ui
            .add_enabled_ui(row.enabled, |ui| {
                if let Some(step) = &row.step {
                    return step_row(ui, label, &value, step, pending);
                }
                if row.choices.is_empty() {
                    value_row(ui, label, &value);
                    return None;
                }
                let text = |text: &SoundDetailText| sound_detail_text(language, *text);
                choice_row(ui, label, &value, &row.choices, text, pending)
            })
            .inner;
        actions.extend(requested);
    }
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

/// `+` makes the LFE louder: the receiver stores it as attenuation (0 to -10 dB).
fn lfe_row(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let current = model.state.audio.lfe;
    let value_text = current.map_or_else(
        || UNKNOWN_VALUE.to_owned(),
        |level| decibels(language, f32::from(level)),
    );
    let can_step = StepperLimits {
        down: current.is_some_and(|level| level > *LFE_DECIBELS.start()),
        up: current.is_some_and(|level| level < *LFE_DECIBELS.end()),
    };
    let pending = pending(model, ControlId::Lfe);
    let step = limited_stepper_row(ui, tr(language, Text::Lfe), &value_text, pending, can_step);
    let Some(level) = current else {
        return;
    };
    if step.up {
        actions.push(Action::Lfe(level + 1));
    }
    if step.down {
        actions.push(Action::Lfe(level - 1));
    }
}

/// The levels the receiver has reported; it lists them after every step, so a channel shows
/// up here once it was reported at least once.
fn channel_level_rows(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    actions: &mut Vec<Action>,
) {
    let levels = &model.state.audio.channel_volumes;
    if levels.is_empty() {
        return;
    }
    section_label(ui, tr(language, Text::ChannelLevels));
    for (channel, level) in levels {
        let value_text = decibels(language, level.decibels());
        let Channel::Known(known) = channel else {
            value_row(ui, &channel.to_string(), &value_text);
            continue;
        };
        let can_step = StepperLimits {
            down: level.decibels() - CHANNEL_STEP_DECIBELS >= -LEVEL_LIMIT_DECIBELS,
            up: level.decibels() + CHANNEL_STEP_DECIBELS <= LEVEL_LIMIT_DECIBELS,
        };
        let pending = pending(model, ControlId::ChannelLevel(*known));
        let step = ui
            .push_id(("channel-level", known.token()), |ui| {
                limited_stepper_row(ui, known.token(), &value_text, pending, can_step)
            })
            .inner;
        let requested = step.up || step.down;
        if requested {
            actions.push(Action::StepChannelLevel {
                channel: *known,
                up: step.up,
            });
        }
    }
}

/// Always shown: the library opens also off the HEOS source. Rows and playback appear while HEOS
/// reports a title or playback; after stop HEOS may report no title while the play button is
/// still needed.
fn now_playing(ui: &mut Ui, model: &DeviceModel, language: Language, actions: &mut Vec<Action>) {
    let empty = NowPlaying::default();
    let media = model.state.media.as_ref().unwrap_or(&empty);
    let rows = [
        (Text::Song, &media.song),
        (Text::Artist, &media.artist),
        (Text::Album, &media.album),
        (Text::Station, &media.station),
    ];
    ui.add_space(CARD_GAP);
    card(ui, tr(language, Text::NowPlaying), |ui| {
        for (label, value) in rows {
            if let Some(value) = value {
                value_row(ui, tr(language, label), value);
            }
        }
        let source = media
            .source_name
            .clone()
            .or_else(|| media.source_id.map(|identifier| identifier.to_string()));
        if let Some(source) = source {
            value_row(ui, tr(language, Text::MusicSource), &source);
        }
        playback::show(ui, model, media, language, actions);
        playback::library_row(ui, model, media, language, actions);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tone_steps_stay_within_the_receiver_range() {
        assert_eq!(tone_step(Some(0), true), Some(1));
        assert_eq!(tone_step(Some(0), false), Some(-1));
        assert_eq!(tone_step(Some(TONE_MAXIMUM_DECIBELS), true), None);
        assert_eq!(tone_step(Some(TONE_MINIMUM_DECIBELS), false), None);
        assert_eq!(tone_step(None, true), None);
    }

    #[test]
    fn subwoofer_steps_move_half_a_decibel_within_range() {
        let level = |decibels| ChannelLevel::from_decibels(decibels).expect("level");
        assert_eq!(subwoofer_step(level(-2.5), true), Some(-2.0));
        assert_eq!(subwoofer_step(level(-2.5), false), Some(-3.0));
        assert_eq!(
            subwoofer_step(level(SUBWOOFER_MAXIMUM_DECIBELS), true),
            None
        );
        assert_eq!(
            subwoofer_step(level(SUBWOOFER_MINIMUM_DECIBELS), false),
            None
        );
    }
}
