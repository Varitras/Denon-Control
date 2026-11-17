//! The "Device" card: ECO mode (shown only: the receiver ignores ECO commands), front display
//! brightness, auto standby, and the device details and services.

use denon_core::{
    AutoStandby, DimmerLevel, EcoMode, KnownAutoStandby, KnownDimmerLevel, KnownEcoMode,
};
use eframe::egui::Ui;

use super::widgets::{UNKNOWN_VALUE, card, combo_row, status_chips};
use super::{ViewState, detail_rows};
use crate::model::action::{Action, ControlId};
use crate::model::device::DeviceModel;
use crate::model::device_details::device_detail_rows;
use crate::text::{Language, Text, tr};

const STANDBY_MINUTES_15: u16 = 15;
const STANDBY_MINUTES_30: u16 = 30;
const STANDBY_MINUTES_60: u16 = 60;

pub fn show(ui: &mut Ui, model: &DeviceModel, view: &ViewState, actions: &mut Vec<Action>) {
    let language = view.language;
    let settings = &model.state.device;
    card(ui, tr(language, Text::Device), |ui| {
        let dimmer = setting_row(
            ui,
            model,
            language,
            Setting {
                label: Text::Dimmer,
                id_salt: "dimmer",
                control: ControlId::Dimmer,
                current: settings.dimmer.as_ref().map(|level| match level {
                    DimmerLevel::Known(known) => Ok(*known),
                    DimmerLevel::Unknown(raw) => Err(raw.clone()),
                }),
                choices: KnownDimmerLevel::ALL,
                name: dimmer_text,
            },
        );
        if let Some(level) = dimmer {
            actions.push(Action::Dimmer(level));
        }
        let standby = setting_row(
            ui,
            model,
            language,
            Setting {
                label: Text::AutoStandby,
                id_salt: "auto-standby",
                control: ControlId::AutoStandby,
                current: settings.auto_standby.as_ref().map(|setting| match setting {
                    AutoStandby::Known(known) => Ok(*known),
                    AutoStandby::Unknown(raw) => Err(raw.clone()),
                }),
                choices: KnownAutoStandby::ALL,
                name: auto_standby_text,
            },
        );
        if let Some(setting) = standby {
            actions.push(Action::AutoStandby(setting));
        }
        let rows = device_detail_rows(settings);
        detail_rows::show_settable(ui, model, language, &rows, actions);
        let eco = eco_text(language, settings.eco.as_ref());
        let mut chips = vec![(tr(language, Text::EcoMode), eco.as_str())];
        chips.extend(detail_rows::read_only_chips(language, &rows));
        status_chips(ui, &chips);
    });
}

/// One drop-down setting; `current` is the receiver's value, `Err` its raw token when unknown.
struct Setting<Value: 'static> {
    label: Text,
    id_salt: &'static str,
    control: ControlId,
    current: Option<Result<Value, String>>,
    choices: &'static [Value],
    name: fn(Language, Value) -> String,
}

fn setting_row<Value: Copy + PartialEq>(
    ui: &mut Ui,
    model: &DeviceModel,
    language: Language,
    setting: Setting<Value>,
) -> Option<Value> {
    let current_text = match &setting.current {
        None => UNKNOWN_VALUE.to_owned(),
        Some(Ok(value)) => (setting.name)(language, *value),
        Some(Err(raw)) => raw.clone(),
    };
    let current = setting.current.and_then(Result::ok);
    combo_row(
        ui,
        tr(language, setting.label),
        setting.id_salt,
        &current_text,
        model.pending().is_pending(setting.control),
        |ui| {
            let mut chosen = None;
            for choice in setting.choices {
                let selected = current == Some(*choice);
                let name = (setting.name)(language, *choice);
                if ui.selectable_label(selected, name).clicked() {
                    chosen = Some(*choice);
                }
            }
            chosen
        },
    )
}

fn eco_text(language: Language, mode: Option<&EcoMode>) -> String {
    let text = match mode {
        None => return UNKNOWN_VALUE.to_owned(),
        Some(EcoMode::Unknown(raw)) => return raw.clone(),
        Some(EcoMode::Known(KnownEcoMode::On)) => Text::On,
        Some(EcoMode::Known(KnownEcoMode::Auto)) => Text::Automatic,
        Some(EcoMode::Known(KnownEcoMode::Off)) => Text::Off,
    };
    tr(language, text).to_owned()
}

fn dimmer_text(language: Language, level: KnownDimmerLevel) -> String {
    let text = match level {
        KnownDimmerLevel::Bright => Text::DimmerBright,
        KnownDimmerLevel::Dim => Text::DimmerDim,
        KnownDimmerLevel::Dark => Text::DimmerDark,
        KnownDimmerLevel::Off => Text::Off,
    };
    tr(language, text).to_owned()
}

fn auto_standby_text(language: Language, setting: KnownAutoStandby) -> String {
    let minutes = match setting {
        KnownAutoStandby::Minutes15 => STANDBY_MINUTES_15,
        KnownAutoStandby::Minutes30 => STANDBY_MINUTES_30,
        KnownAutoStandby::Minutes60 => STANDBY_MINUTES_60,
        KnownAutoStandby::Off => return tr(language, Text::Off).to_owned(),
    };
    format!("{minutes} {}", tr(language, Text::Minutes))
}
