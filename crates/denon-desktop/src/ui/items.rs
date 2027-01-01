//! Draws a section or an item of the dashboard layout by its identity; which ones apply is
//! decided in `model::layout`.

use denon_core::{ConnectionState, SetupValueKind, Zone};
use eframe::egui::{Response, RichText, Role, Sense, Ui, WidgetInfo};

use super::cover::cover;
use super::customise::Edit;
use super::playback::PlaybackPart;
use super::theme::RADIUS_WINDOW;
use super::theme::Tokens;
use super::widgets::{
    RowLabel, UNKNOWN_VALUE, card, focus_ring, section_label, value_chips, value_rows_marked,
};
use super::{ViewState, controls, detail_rows, device_settings, graphic_eq, icons, signal, sound};
use super::{hdmi, hdmi_diagnostics};
use crate::model::action::Action;
use crate::model::dashboard::{signal_chips, signal_line};
use crate::model::device::DeviceModel;
use crate::model::device_details::DetailRow;
use crate::model::layout::{
    CustomKey, ItemId, Section, SectionId, Zone2Row, detail_row, is_chip, mute_in_volume_row,
    own_rows, parent_card,
};
use crate::model::setup_values;
use crate::text::{Language, Text, tr};

/// The cover's preview on its row in Customise mode.
const COVER_THUMBNAIL_SIDE: f32 = 32.0;

/// A section placed in a column: a card, or a sub-section detached from its card.
pub fn draw_section(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    section: &Section,
    actions: &mut Vec<Action>,
) {
    draw_framed(ui, model, view, edit, section, true, actions);
}

fn draw_framed(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    section: &Section,
    as_card: bool,
    actions: &mut Vec<Action>,
) {
    let key = CustomKey::Section(section.id);
    // The Audyssey part is set off by a line; inside the part its box would sit on that line.
    if section.id == SectionId::Audyssey && !as_card {
        ui.separator();
    }
    // Home can hold the same control twice (sound mode on Listen and on Sound): one id scope
    // per card keeps their widget ids apart.
    ui.push_id(section.id, |ui| {
        edit.part(ui, &key, true, |ui, edit| {
            section_frame(ui, model, view, edit, section, as_card, actions);
        });
    });
}

/// How a section is framed: the signal line bare, zones as zone cards, cards as cards, and a
/// sub-section inside its card with a label (Audyssey with a separator only).
#[derive(Debug, PartialEq, Eq)]
enum SectionLook {
    Bare,
    Labelled,
    Card,
    ZoneCard(Zone),
}

fn section_look(id: SectionId, as_card: bool) -> SectionLook {
    if as_card && parent_card(id).is_some() {
        return SectionLook::Card;
    }
    match id {
        SectionId::SignalLine | SectionId::Audyssey => SectionLook::Bare,
        SectionId::MainZone => SectionLook::ZoneCard(Zone::Main),
        SectionId::Zone2 => SectionLook::ZoneCard(Zone::Zone2),
        SectionId::InputSignal
        | SectionId::ActiveSpeakers
        | SectionId::SoundDetails
        | SectionId::ChannelLevels
        | SectionId::TrackDetails
        | SectionId::Playback => SectionLook::Labelled,
        SectionId::ListenSound
        | SectionId::Sound
        | SectionId::NowPlaying
        | SectionId::Queue
        | SectionId::Signal
        | SectionId::Hdmi
        | SectionId::Device
        | SectionId::VolumeSettings
        | SectionId::OnScreenDisplay
        | SectionId::HdmiControl => SectionLook::Card,
    }
}

fn section_frame(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    section: &Section,
    as_card: bool,
    actions: &mut Vec<Action>,
) {
    let title = section_title(section.id, edit.names_listen_tab(), as_card)
        .map_or("", |title| tr(view.language, title));
    let named = names_part(section.id, edit.editing);
    let mut contents = |ui: &mut Ui| section_contents(ui, model, view, edit, section, actions);
    // The signal grids sit below the signal rows: a little air before their label.
    let below_rows = matches!(
        section.id,
        SectionId::InputSignal | SectionId::ActiveSpeakers
    );
    match section_look(section.id, as_card) {
        SectionLook::Bare => contents(ui),
        SectionLook::ZoneCard(zone) => zone_card(ui, model, view, zone, contents),
        SectionLook::Labelled => {
            if below_rows {
                ui.add_space(ui.spacing().item_spacing.y);
            }
            if named {
                section_label(ui, title);
            }
            contents(ui);
        }
        SectionLook::Card => {
            card(ui, title, contents);
        }
    }
}

/// The player's groups are named only while they are arranged: in use the card's title says
/// what they are.
fn names_part(id: SectionId, editing: bool) -> bool {
    let player_group = matches!(id, SectionId::TrackDetails | SectionId::Playback);
    editing || !player_group
}

fn section_contents(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    section: &Section,
    actions: &mut Vec<Action>,
) {
    // Only a connected receiver's missing media means nothing plays; otherwise it is not known.
    let connected = model.connection == ConnectionState::Online;
    let idle = section.id == SectionId::NowPlaying && connected && model.state.media.is_none();
    if idle && !edit.editing {
        let tokens = Tokens::get(ui.ctx());
        let note = RichText::new(tr(view.language, Text::NothingPlaying)).color(tokens.text_dim);
        ui.label(note);
    }
    if section.id == SectionId::TrackDetails && !edit.editing {
        sound::track_header(ui, model, view.language, edit, &section.items);
        return;
    }
    // A section of one part needs no second checkbox for that part.
    let single_part = section.items.len() == 1 && section.subsections.is_empty();
    draw_items(ui, model, view, edit, &section.items, !single_part, actions);
    for subsection in &section.subsections {
        draw_framed(ui, model, view, edit, subsection, false, actions);
    }
}

/// The heading of a card or sub-section; zone cards are named after their zone, the signal
/// line has none, and the Audyssey part only when it stands as a card of its own. Home can hold
/// the sound cards of Listen and of Sound side by side, so there Listen's names its tab.
fn section_title(id: SectionId, names_listen: bool, as_card: bool) -> Option<Text> {
    match id {
        SectionId::Audyssey if as_card => Some(Text::Audyssey),
        SectionId::ListenSound if names_listen => Some(Text::ListenSoundOnHome),
        SectionId::ListenSound | SectionId::Sound => Some(Text::Sound),
        SectionId::NowPlaying => Some(Text::NowPlaying),
        SectionId::Queue => Some(Text::Queue),
        SectionId::Signal => Some(Text::Signal),
        SectionId::Hdmi => Some(Text::HdmiCard),
        SectionId::Device => Some(Text::Device),
        SectionId::VolumeSettings => Some(Text::Volume),
        SectionId::OnScreenDisplay => Some(Text::OnScreenDisplay),
        SectionId::HdmiControl => Some(Text::HdmiControl),
        SectionId::SoundDetails => Some(Text::SoundDetails),
        SectionId::TrackDetails => Some(Text::TrackDetails),
        SectionId::Playback => Some(Text::Playback),
        SectionId::ChannelLevels => Some(Text::ChannelLevels),
        SectionId::InputSignal => Some(Text::InputSignal),
        SectionId::ActiveSpeakers => Some(Text::ActiveSpeakers),
        SectionId::SignalLine | SectionId::MainZone | SectionId::Zone2 | SectionId::Audyssey => {
            None
        }
    }
}

fn zone_card(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    zone: Zone,
    add_contents: impl FnOnce(&mut Ui),
) {
    ui.push_id((model.name.as_str(), format!("{zone:?}")), |ui| {
        let title = controls::zone_heading(model, view, zone);
        card(ui, &title, add_contents);
    });
}

/// A read-only value waiting to be drawn with its neighbours.
struct Chip {
    key: CustomKey,
    label: RowLabel<'static>,
    value: String,
    hint: Option<String>,
    /// Stored by the receiver without being applied now: drawn weak.
    without_effect: bool,
}

/// Consecutive read-only values (chip items) are drawn together, one row each.
fn draw_items(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    items: &[ItemId],
    checkboxes: bool,
    actions: &mut Vec<Action>,
) {
    let controllable = model.can_control();
    let mut chips: Vec<Chip> = Vec::new();
    // Customise shows every part in a row of its own, to hide and drag it.
    let rows: Vec<&ItemId> = if edit.editing {
        items.iter().collect()
    } else {
        own_rows(items).collect()
    };
    for item in rows {
        let key = CustomKey::Item(item.clone());
        // Here rather than in `draw_item`, which the values only shown do not pass.
        if let ItemId::SetupValue(kind) = item {
            actions.push(Action::RefreshSetupValue(*kind));
        }
        if let Some((label, value)) = chip(model, view.language, item) {
            chips.push(Chip {
                key,
                label,
                value,
                hint: chip_hint(model, view.language, item),
                without_effect: no_effect_reason(model, item).is_some(),
            });
            continue;
        }
        flush_chips(ui, edit, controllable, &mut chips);
        // A hidden only row keeps its own checkbox, or it could not be ticked back.
        let checkbox = checkboxes || edit.is_hidden(&key);
        // Only the receiver's controls follow its connection; hiding stays possible meanwhile.
        let available = controllable && !edit.unavailable.contains(item);
        let carries_mute = |zone: &Zone| !edit.editing && mute_in_volume_row(items, *zone);
        let with_mute = match item {
            ItemId::Volume(zone) => Some(*zone).filter(carries_mute),
            _ => None,
        };
        edit.part(ui, &key, checkbox, |ui, edit| {
            ui.add_enabled_ui(available, |ui| match with_mute {
                Some(zone) => volume_with_mute(ui, model, view, edit, zone, actions),
                None => draw_item(ui, model, view, item, actions),
            });
        });
    }
    flush_chips(ui, edit, controllable, &mut chips);
}

/// The volume row with the mute part as a button, which keeps its own menu.
fn volume_with_mute(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    edit: &mut Edit,
    zone: Zone,
    actions: &mut Vec<Action>,
) {
    let zone_on = model.zone_is_on(zone) != Some(false);
    let response = ui
        .add_enabled_ui(zone_on, |ui| {
            controls::volume_rows(ui, model, view, zone, true, actions)
        })
        .inner;
    if let Some(response) = response {
        let row = CustomKey::Item(ItemId::Volume(zone));
        edit.button_menu(&response, &CustomKey::Item(ItemId::Mute(zone)), &row);
    }
}

/// In edit mode a click on a chip hides or shows it, and the chip reads as a checkbox.
fn flush_chips(ui: &mut Ui, edit: &mut Edit, controllable: bool, chips: &mut Vec<Chip>) {
    if chips.is_empty() {
        return;
    }
    let marked: Vec<(RowLabel, &str, bool)> = chips
        .iter()
        .map(|chip| {
            let weak = chip.without_effect || edit.fades(&chip.key);
            (chip.label, chip.value.as_str(), weak)
        })
        .collect();
    let responses = ui
        .add_enabled_ui(controllable, |ui| value_rows_marked(ui, &marked))
        .inner;
    for (Chip { key, hint, .. }, chip) in chips.iter().zip(responses) {
        let chip = match hint {
            Some(hint) => chip.on_hover_text(hint),
            None => chip,
        };
        let can_hide = edit.can_hide(key);
        let response = if edit.edits_parts() {
            edit_mode_chip(ui, edit, key, &chip, can_hide)
        } else {
            chip
        };
        edit.context_menu(&response, key, can_hide);
    }
    chips.clear();
}

/// In edit mode a chip is a checkbox: focusable, operable by click, keyboard and screen reader.
fn edit_mode_chip(
    ui: &mut Ui,
    edit: &mut Edit,
    key: &CustomKey,
    chip: &Response,
    can_hide: bool,
) -> Response {
    let shown = !edit.is_hidden(key);
    let enabled = can_hide || !shown;
    let sense = if enabled {
        Sense::click_and_drag()
    } else {
        // A chip that cannot be hidden can still be moved.
        Sense::DRAG
    };
    let response = ui.interact(chip.rect, ui.scope_id().with(key.key()), sense);
    let label = edit.show_label(key);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, shown, &label));
    if response.has_focus() {
        focus_ring(ui, chip.rect, f32::from(RADIUS_WINDOW));
    }
    if response.clicked() {
        edit.toggle(key, !shown);
    }
    edit.start_drag(ui, &response, key);
    edit.drop_slot(ui, key, chip.rect, false);
    response
}

/// Label and value of an item that is drawn as a status chip.
fn chip(
    model: &DeviceModel,
    language: Language,
    item: &ItemId,
) -> Option<(RowLabel<'static>, String)> {
    if !is_chip(model, item) {
        return None;
    }
    match item {
        ItemId::SignalChip(wanted) => signal_chips(&model.state.signal)
            .into_iter()
            .find(|(value_kind, _)| value_kind == wanted)
            .map(|(value_kind, value)| {
                let value = value.unwrap_or(UNKNOWN_VALUE).to_owned();
                (RowLabel::of(language, value_kind.label()), value)
            }),
        ItemId::EcoChip => {
            let eco = device_settings::eco_text(language, model.state.device.eco.as_ref());
            Some((RowLabel::of(language, Text::EcoMode), eco))
        }
        ItemId::DiracFilter => sound::dirac_filter_text(model, language)
            .map(|filter| (RowLabel::of(language, Text::DiracFilter), filter)),
        ItemId::SetupValue(kind) => setup_values::value_text(model, language, *kind)
            .map(|value| (RowLabel::of(language, setup_values::label(*kind)), value)),
        _ => detail_row(model, item).map(|row| {
            let value = row.value.map_or(UNKNOWN_VALUE, |value| tr(language, value));
            (RowLabel::of(language, row.label), value.to_owned())
        }),
    }
}

fn no_effect_reason(model: &DeviceModel, item: &ItemId) -> Option<Text> {
    let ItemId::SetupValue(kind) = item else {
        return None;
    };
    setup_values::no_effect_reason(&model.state, *kind)
}

/// What a value that only counts stands for, or why a value has no effect, shown on hover.
fn chip_hint(model: &DeviceModel, language: Language, item: &ItemId) -> Option<String> {
    let ItemId::SetupValue(kind) = item else {
        return None;
    };
    let reason = || no_effect_reason(model, item).map(|reason| tr(language, reason).to_owned());
    setup_values::list_text(model, language, *kind).or_else(reason)
}

/// One row or block; chips go through [`chip`].
pub fn draw_item(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    item: &ItemId,
    actions: &mut Vec<Action>,
) {
    let language = view.language;
    match item {
        ItemId::SignalLine => {
            let chips: Vec<(Option<char>, &str, &str)> = signal_line(&model.state.signal)
                .into_iter()
                .map(|(kind, value)| (icons::signal(kind), tr(language, kind.label()), value))
                .collect();
            value_chips(ui, &chips);
        }
        ItemId::Power(zone) => controls::power_row(ui, model, language, *zone, actions),
        ItemId::ZoneOffNotice(_) => {
            ui.label(tr(language, Text::ZoneIsOff));
        }
        ItemId::Volume(zone)
        | ItemId::Mute(zone)
        | ItemId::Source(zone)
        | ItemId::QuickSelect(zone)
        | ItemId::Sleep(zone) => {
            let chooses_zone2_source = matches!(
                item,
                ItemId::Source(Zone::Zone2) | ItemId::QuickSelect(Zone::Zone2)
            );
            let takes_it = !chooses_zone2_source || model.takes_zone2_source();
            let usable = takes_it && model.zone_is_on(*zone) != Some(false);
            ui.add_enabled_ui(usable, |ui| zone_control(ui, model, view, item, actions));
        }
        ItemId::Zone2Line => controls::zone2_line(ui, model, view, actions),
        ItemId::SoundMode | ItemId::ListenSoundMode => {
            sound::sound_mode_row(ui, model, language, actions)
        }
        ItemId::DiracSlot | ItemId::ListenDiracSlot => {
            sound::dirac_row(ui, model, language, actions)
        }
        ItemId::ToneControl => sound::tone_control_row(ui, model, language, actions),
        ItemId::Bass => sound::bass_row(ui, model, language, actions),
        ItemId::Treble => sound::treble_row(ui, model, language, actions),
        ItemId::Subwoofer(index) => sound::subwoofer_row(ui, model, language, *index, actions),
        ItemId::SubwooferMode => sound::subwoofer_mode_row(ui, model, language, actions),
        ItemId::Lfe => sound::lfe_row(ui, model, language, actions),
        ItemId::AudysseyValues => sound::audyssey_value_rows(ui, model, language),
        ItemId::AudysseyNote => {
            ui.label(tr(language, Text::AudysseyNotCalibrated));
        }
        ItemId::SoundDetail(_) => sound::sound_detail_row(ui, model, language, item, actions),
        ItemId::ChannelLevel(key) => sound::channel_level_row(ui, model, language, key, actions),
        ItemId::MusicSource => sound::music_source_row(ui, model, language),
        ItemId::Cover => {
            ui.horizontal(|ui| {
                ui.label(tr(language, Text::Cover));
                let url = model
                    .state
                    .media
                    .as_ref()
                    .and_then(|media| media.image_url.as_deref());
                cover(ui, &model.covers, url, COVER_THUMBNAIL_SIDE, language);
            });
        }
        ItemId::Song | ItemId::Artist | ItemId::Album | ItemId::Station => {
            sound::track_row(ui, model, language, item);
        }
        ItemId::PlaybackButtons => {
            sound::playback_part(ui, model, language, PlaybackPart::Buttons, actions)
        }
        ItemId::Position => {
            sound::playback_part(ui, model, language, PlaybackPart::Position, actions)
        }
        ItemId::Queue => super::queue::show(ui, model, language, actions),
        ItemId::Library => sound::library_row(ui, model, language, actions),
        ItemId::InputSignalGrid => signal::input_signal_grid(ui, model, language),
        ItemId::ActiveSpeakersGrid => signal::active_speakers_grid(ui, model, language),
        ItemId::Zone2Setting(
            row @ (Zone2Row::Bass | Zone2Row::Treble | Zone2Row::FrontLeft | Zone2Row::FrontRight),
        ) => controls::zone2_stepper_row(ui, model, language, *row, actions),
        ItemId::Zone2Setting(_) | ItemId::DeviceDetail(_) | ItemId::Service(_) => {
            let rows: Vec<DetailRow> = detail_row(model, item).into_iter().collect();
            detail_rows::show(ui, model, language, &rows, actions);
        }
        ItemId::Dimmer => device_settings::dimmer_row(ui, model, language, actions),
        ItemId::AutoStandby => device_settings::auto_standby_row(ui, model, language, actions),
        ItemId::SetupValue(SetupValueKind::EqualizerSpeakers) => {
            graphic_eq::sound_row(ui, model, language, actions);
        }
        ItemId::SetupValue(SetupValueKind::TriggerAssignments) => {
            detail_rows::trigger(ui, model, language, actions);
        }
        ItemId::SetupValue(kind) => {
            detail_rows::setup_value(ui, model, language, *kind, actions);
        }
        ItemId::DiracFilter | ItemId::SignalChip(_) | ItemId::EcoChip => {}
        // Each part of the card reports itself drawn, so the app can ask for a due read.
        ItemId::HdmiTelevision => {
            hdmi::television(ui, model, language);
            actions.push(Action::RefreshHdmi);
        }
        ItemId::HdmiSignal(row) => {
            hdmi::signal_row(ui, model, language, *row);
            actions.push(Action::RefreshHdmi);
        }
        ItemId::HdmiSetting(kind) => {
            hdmi::setting_row(ui, model, language, *kind, actions);
            actions.push(Action::RefreshHdmi);
        }
        ItemId::HdmiDiagnostics => hdmi_diagnostics::card_row(ui, model, language, actions),
    }
}

fn zone_control(
    ui: &mut Ui,
    model: &DeviceModel,
    view: &ViewState,
    item: &ItemId,
    actions: &mut Vec<Action>,
) {
    let language = view.language;
    match *item {
        ItemId::Volume(zone) => {
            controls::volume_rows(ui, model, view, zone, false, actions);
        }
        ItemId::Mute(zone) => controls::mute_row(ui, model, language, zone, actions),
        ItemId::Source(Zone::Main) => controls::source_row(ui, model, language, actions),
        ItemId::Source(Zone::Zone2) => controls::zone2_source_row(ui, model, language, actions),
        ItemId::QuickSelect(zone) => controls::quick_select_row(ui, model, view, zone, actions),
        ItemId::Sleep(zone) => controls::sleep_row(ui, model, language, zone, actions),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A detached sub-section stands as a card with its own title.
    #[test]
    fn a_detached_sub_section_is_drawn_as_a_card() {
        for id in [
            SectionId::Audyssey,
            SectionId::SoundDetails,
            SectionId::ChannelLevels,
            SectionId::InputSignal,
            SectionId::ActiveSpeakers,
            SectionId::TrackDetails,
            SectionId::Playback,
        ] {
            assert_eq!(section_look(id, true), SectionLook::Card, "{id:?}");
        }
    }

    #[test]
    fn inside_its_card_a_sub_section_keeps_its_label() {
        assert_eq!(
            section_look(SectionId::ChannelLevels, false),
            SectionLook::Labelled
        );
        assert_eq!(section_look(SectionId::Audyssey, false), SectionLook::Bare);
        assert_eq!(section_look(SectionId::Sound, false), SectionLook::Card);
        assert_eq!(
            section_look(SectionId::MainZone, true),
            SectionLook::ZoneCard(Zone::Main)
        );
    }
}
