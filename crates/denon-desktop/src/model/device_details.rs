//! Rows for the Signal and Device cards from the device details and services; the UI only
//! translates and draws them.

use denon_core::{
    BluetoothOutput, DeviceDetail, DeviceDetailKind, DeviceSettings, FrontSpeakers,
    HdmiAudioOutput, HdmiMonitor, InputMode, KnownAutoStandby, KnownDimmerLevel,
    SETTABLE_DEVICE_DETAILS, SpeakerPreset, SpeakerSelection, VideoProcessing,
};

use crate::model::action::{Action, ControlId};
use crate::model::layout::{ItemId, ServiceKind};
use crate::model::setting_control::{Choice, SWITCH_STATES, choices};
use crate::text::{Language, Text, tr};

#[derive(Debug, Clone, PartialEq)]
pub struct DetailRow {
    pub item: ItemId,
    pub label: Text,
    /// `None` while unknown.
    pub value: Option<Text>,
    /// `None` for a value the receiver takes no set for, or one it has not reported.
    pub control: Option<ControlId>,
    pub choices: Vec<Choice>,
    /// What a settable value that cannot be set now waits for; its choices are then greyed.
    pub needs: Option<Text>,
}

impl DetailRow {
    /// A row the user can only read.
    pub fn shown(item: ItemId, label: Text, value: Option<Text>) -> Self {
        Self {
            item,
            label,
            value,
            control: None,
            choices: Vec::new(),
            needs: None,
        }
    }
}

pub(crate) const SIGNAL_KINDS: [DeviceDetailKind; 5] = [
    DeviceDetailKind::HdmiMonitor,
    DeviceDetailKind::HdmiAudioOutput,
    DeviceDetailKind::VideoProcessing,
    DeviceDetailKind::Upscaler,
    DeviceDetailKind::InputMode,
];
pub(crate) const DEVICE_KINDS: [DeviceDetailKind; 6] = [
    DeviceDetailKind::BluetoothTransmitter,
    DeviceDetailKind::BluetoothOutput,
    DeviceDetailKind::BluetoothHeadphones,
    DeviceDetailKind::SpeakerPreset,
    DeviceDetailKind::SpeakerSelection,
    DeviceDetailKind::FrontSpeakers,
];

/// The details the receiver reported, in kind order.
pub fn signal_detail_rows(device: &DeviceSettings) -> Vec<DetailRow> {
    reported_rows(device, &SIGNAL_KINDS)
}

/// The reported details, then every service, unknown ones included.
pub fn device_detail_rows(device: &DeviceSettings) -> Vec<DetailRow> {
    let mut rows = reported_rows(device, &DEVICE_KINDS);
    let services = &device.services;
    let switch = |on: Option<bool>| on.map(|on| if on { Text::On } else { Text::Off });
    rows.extend([
        DetailRow::shown(
            ItemId::Service(ServiceKind::AirPlay),
            Text::AirPlay,
            switch(services.airplay),
        ),
        DetailRow::shown(
            ItemId::Service(ServiceKind::SpotifyConnect),
            Text::SpotifyConnect,
            switch(services.spotify),
        ),
        DetailRow::shown(
            ItemId::Service(ServiceKind::SetupLock),
            Text::SetupLock,
            switch(services.setup_lock),
        ),
        DetailRow::shown(
            ItemId::Service(ServiceKind::MenuLock),
            Text::MenuLock,
            switch(services.menu_lock),
        ),
    ]);
    rows
}

fn reported_rows(device: &DeviceSettings, kinds: &[DeviceDetailKind]) -> Vec<DetailRow> {
    kinds
        .iter()
        .filter_map(|kind| {
            let detail = device.details.get(kind)?;
            let is_settable = SETTABLE_DEVICE_DETAILS.contains(kind);
            Some(DetailRow {
                item: ItemId::DeviceDetail(*kind),
                label: label(*kind),
                value: Some(shown_value(device, detail)),
                control: is_settable.then_some(ControlId::DeviceDetail(*kind)),
                choices: if is_settable {
                    device_choices(*detail)
                } else {
                    Vec::new()
                },
                needs: refusal_now(device, *kind),
            })
        })
        .collect()
}

fn shown_value(device: &DeviceSettings, detail: &DeviceDetail) -> Text {
    let is_headphones = detail.kind() == DeviceDetailKind::BluetoothHeadphones;
    if is_headphones && device.headphones_searched {
        return Text::HeadphonesSearched;
    }
    value(detail)
}

/// Why the receiver would not take a change of `kind` now. An unknown state gives no reason.
pub fn refusal_now(device: &DeviceSettings, kind: DeviceDetailKind) -> Option<Text> {
    let needs_transmitter = matches!(
        kind,
        DeviceDetailKind::BluetoothOutput | DeviceDetailKind::BluetoothHeadphones
    );
    let transmitter = device.details.get(&DeviceDetailKind::BluetoothTransmitter);
    let is_off = transmitter == Some(&DeviceDetail::BluetoothTransmitter(false));
    if needs_transmitter && is_off {
        return Some(Text::ReasonBluetoothTransmitterOff);
    }
    // It ignores a disconnection until it found them.
    let is_searched = kind == DeviceDetailKind::BluetoothHeadphones && device.headphones_searched;
    is_searched.then_some(Text::ReasonHeadphonesSearched)
}

fn device_choices(detail: DeviceDetail) -> Vec<Choice> {
    let candidates: Vec<DeviceDetail> = match detail {
        DeviceDetail::HdmiMonitor(_) => HdmiMonitor::ALL.map(DeviceDetail::HdmiMonitor).to_vec(),
        DeviceDetail::HdmiAudioOutput(_) => HdmiAudioOutput::ALL
            .map(DeviceDetail::HdmiAudioOutput)
            .to_vec(),
        DeviceDetail::Upscaler(_) => SWITCH_STATES.map(DeviceDetail::Upscaler).to_vec(),
        DeviceDetail::BluetoothTransmitter(_) => SWITCH_STATES
            .map(DeviceDetail::BluetoothTransmitter)
            .to_vec(),
        DeviceDetail::BluetoothOutput(_) => BluetoothOutput::ALL
            .map(DeviceDetail::BluetoothOutput)
            .to_vec(),
        DeviceDetail::BluetoothHeadphones(_) => SWITCH_STATES
            .map(DeviceDetail::BluetoothHeadphones)
            .to_vec(),
        DeviceDetail::SpeakerPreset(_) => {
            SpeakerPreset::ALL.map(DeviceDetail::SpeakerPreset).to_vec()
        }
        // Shown only: the receiver takes no set for them, or they were not probed.
        DeviceDetail::VideoProcessing(_)
        | DeviceDetail::InputMode(_)
        | DeviceDetail::SpeakerSelection(_)
        | DeviceDetail::FrontSpeakers(_) => Vec::new(),
    };
    choices(
        candidates,
        detail,
        |candidate| value(&candidate),
        Action::SetDeviceDetail,
    )
}

pub fn label(kind: DeviceDetailKind) -> Text {
    match kind {
        DeviceDetailKind::HdmiMonitor => Text::HdmiMonitor,
        DeviceDetailKind::HdmiAudioOutput => Text::HdmiAudioOutput,
        DeviceDetailKind::VideoProcessing => Text::VideoProcessing,
        DeviceDetailKind::Upscaler => Text::Upscaler,
        DeviceDetailKind::InputMode => Text::InputMode,
        DeviceDetailKind::BluetoothTransmitter => Text::BluetoothTransmitter,
        DeviceDetailKind::BluetoothOutput => Text::BluetoothOutput,
        DeviceDetailKind::BluetoothHeadphones => Text::BluetoothHeadphones,
        DeviceDetailKind::SpeakerPreset => Text::SpeakerPreset,
        DeviceDetailKind::SpeakerSelection => Text::SpeakerSelection,
        DeviceDetailKind::FrontSpeakers => Text::FrontSpeakers,
    }
}

pub(crate) fn value(detail: &DeviceDetail) -> Text {
    let switch = |on: bool| if on { Text::On } else { Text::Off };
    match detail {
        DeviceDetail::HdmiMonitor(monitor) => match monitor {
            HdmiMonitor::Auto => Text::Automatic,
            HdmiMonitor::First => Text::OutputFirst,
            HdmiMonitor::Second => Text::OutputSecond,
        },
        DeviceDetail::HdmiAudioOutput(output) => match output {
            HdmiAudioOutput::Amplifier => Text::Amplifier,
            HdmiAudioOutput::Television => Text::Television,
        },
        DeviceDetail::VideoProcessing(mode) => match mode {
            VideoProcessing::Auto => Text::Automatic,
            VideoProcessing::Game => Text::Game,
            VideoProcessing::Movie => Text::SoundCategoryMovie,
            VideoProcessing::Bypass => Text::Bypass,
        },
        // The sheet and the receiver call the switched-on upscaler Auto.
        DeviceDetail::Upscaler(true) => Text::Automatic,
        DeviceDetail::Upscaler(false) => Text::Off,
        DeviceDetail::BluetoothTransmitter(on) => switch(*on),
        DeviceDetail::InputMode(mode) => match mode {
            InputMode::Auto => Text::Automatic,
            InputMode::Hdmi => Text::Hdmi,
            InputMode::Digital => Text::Digital,
            InputMode::Analog => Text::Analog,
            InputMode::Arc => Text::Arc,
            InputMode::EnhancedArc => Text::Earc,
            InputMode::None => Text::NoInput,
        },
        DeviceDetail::BluetoothHeadphones(true) => Text::HeadphonesConnected,
        DeviceDetail::BluetoothHeadphones(false) => Text::HeadphonesDisconnected,
        DeviceDetail::BluetoothOutput(output) => match output {
            BluetoothOutput::WithSpeakers => Text::WithSpeakers,
            BluetoothOutput::BluetoothOnly => Text::BluetoothOnly,
        },
        DeviceDetail::SpeakerPreset(preset) => match preset {
            SpeakerPreset::One => Text::OutputFirst,
            SpeakerPreset::Two => Text::OutputSecond,
        },
        DeviceDetail::SpeakerSelection(selection) => match selection {
            SpeakerSelection::Floor => Text::Floor,
            SpeakerSelection::HeightAndFloor => Text::HeightAndFloor,
        },
        DeviceDetail::FrontSpeakers(front) => match front {
            FrontSpeakers::A => Text::SpeakerA,
            FrontSpeakers::B => Text::SpeakerB,
            FrontSpeakers::AAndB => Text::SpeakerAAndB,
        },
    }
}

const STANDBY_MINUTES_15: u16 = 15;
const STANDBY_MINUTES_30: u16 = 30;
const STANDBY_MINUTES_60: u16 = 60;

pub fn dimmer_text(language: Language, level: KnownDimmerLevel) -> String {
    let text = match level {
        KnownDimmerLevel::Bright => Text::DimmerBright,
        KnownDimmerLevel::Dim => Text::DimmerDim,
        KnownDimmerLevel::Dark => Text::DimmerDark,
        KnownDimmerLevel::Off => Text::Off,
    };
    tr(language, text).to_owned()
}

pub fn auto_standby_text(language: Language, setting: KnownAutoStandby) -> String {
    let minutes = match setting {
        KnownAutoStandby::Minutes15 => STANDBY_MINUTES_15,
        KnownAutoStandby::Minutes30 => STANDBY_MINUTES_30,
        KnownAutoStandby::Minutes60 => STANDBY_MINUTES_60,
        KnownAutoStandby::Off => return tr(language, Text::Off).to_owned(),
    };
    format!("{minutes} {}", tr(language, Text::Minutes))
}

#[cfg(test)]
pub(super) mod tests {
    use denon_core::{
        BluetoothOutput, DeviceDetail, DeviceServices, HdmiAudioOutput, InputMode, SpeakerPreset,
        VideoProcessing,
    };

    use super::*;
    use crate::model::action::{Action, ControlId};
    use crate::model::setting_control::Choice;

    /// A value of every kind, in the order of `DeviceDetailKind::ALL`.
    pub fn one_of_each() -> [DeviceDetail; 11] {
        [
            DeviceDetail::HdmiMonitor(HdmiMonitor::Auto),
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
            DeviceDetail::VideoProcessing(VideoProcessing::Auto),
            DeviceDetail::Upscaler(false),
            DeviceDetail::InputMode(InputMode::Auto),
            DeviceDetail::BluetoothTransmitter(false),
            DeviceDetail::BluetoothOutput(BluetoothOutput::WithSpeakers),
            DeviceDetail::BluetoothHeadphones(false),
            DeviceDetail::SpeakerPreset(SpeakerPreset::One),
            DeviceDetail::SpeakerSelection(SpeakerSelection::Floor),
            DeviceDetail::FrontSpeakers(FrontSpeakers::A),
        ]
    }

    fn settings_with(details: &[DeviceDetail]) -> DeviceSettings {
        let mut settings = DeviceSettings::default();
        for detail in details {
            settings.details.insert(detail.kind(), *detail);
        }
        settings
    }

    #[test]
    fn signal_rows_follow_the_kind_order() {
        let settings = settings_with(&[
            DeviceDetail::InputMode(InputMode::EnhancedArc),
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
            DeviceDetail::VideoProcessing(VideoProcessing::Auto),
        ]);
        let shown: Vec<(Text, Option<Text>)> = signal_detail_rows(&settings)
            .into_iter()
            .map(|row| (row.label, row.value))
            .collect();
        assert_eq!(
            shown,
            [
                (Text::HdmiAudioOutput, Some(Text::Amplifier)),
                (Text::VideoProcessing, Some(Text::Automatic)),
                (Text::InputMode, Some(Text::Earc)),
            ]
        );
    }

    #[test]
    fn device_rows_offer_choices_for_settable_details_only() {
        let settings = settings_with(&[
            DeviceDetail::HdmiAudioOutput(HdmiAudioOutput::Amplifier),
            DeviceDetail::VideoProcessing(VideoProcessing::Auto),
        ]);
        let rows = signal_detail_rows(&settings);
        assert_eq!(
            rows[0].control,
            Some(ControlId::DeviceDetail(DeviceDetailKind::HdmiAudioOutput))
        );
        assert_eq!(
            rows[0].choices,
            [
                Choice {
                    text: Text::Amplifier,
                    action: Action::SetDeviceDetail(DeviceDetail::HdmiAudioOutput(
                        HdmiAudioOutput::Amplifier
                    )),
                    current: true
                },
                Choice {
                    text: Text::Television,
                    action: Action::SetDeviceDetail(DeviceDetail::HdmiAudioOutput(
                        HdmiAudioOutput::Television
                    )),
                    current: false
                },
            ]
        );
        assert_eq!(rows[1].control, None);
        assert!(rows[1].choices.is_empty());
    }

    /// A kind added to the settable list needs its own choices.
    #[test]
    fn every_settable_device_detail_offers_choices() {
        let samples = one_of_each();
        let kinds: Vec<DeviceDetailKind> = samples.iter().map(DeviceDetail::kind).collect();
        assert_eq!(kinds, DeviceDetailKind::ALL);
        let settings = settings_with(&samples);
        let mut rows = signal_detail_rows(&settings);
        rows.extend(device_detail_rows(&settings));
        for row in &rows {
            assert_eq!(
                !row.choices.is_empty(),
                row.control.is_some(),
                "{:?}",
                row.label
            );
        }
        let controls = rows.iter().filter(|row| row.control.is_some()).count();
        assert_eq!(controls, SETTABLE_DEVICE_DETAILS.len());
    }

    #[test]
    fn speaker_preset_and_transmitter_offer_their_choices() {
        let settings = settings_with(&[
            DeviceDetail::BluetoothTransmitter(false),
            DeviceDetail::SpeakerPreset(SpeakerPreset::One),
        ]);
        let rows = device_detail_rows(&settings);
        assert_eq!(rows[0].choices.len(), 2);
        assert_eq!(
            rows[1].choices[1].action,
            Action::SetDeviceDetail(DeviceDetail::SpeakerPreset(SpeakerPreset::Two))
        );
        assert!(rows[2..].iter().all(|row| row.control.is_none()));
    }

    /// The receiver and the sheet call the setting Auto; "On" was a wrong word.
    #[test]
    fn upscaler_auto_reads_auto() {
        let settings = settings_with(&[DeviceDetail::Upscaler(true)]);
        assert_eq!(
            signal_detail_rows(&settings)[0].value,
            Some(Text::Automatic)
        );
    }

    /// Services are always listed: an unknown one shows as unknown, not as off.
    #[test]
    fn device_rows_include_services_and_skip_missing_details() {
        let mut settings =
            settings_with(&[DeviceDetail::SpeakerSelection(SpeakerSelection::Floor)]);
        settings.services = DeviceServices {
            airplay: Some(false),
            spotify: None,
            setup_lock: Some(true),
            menu_lock: Some(false),
        };
        assert_eq!(
            device_detail_rows(&settings),
            [
                DetailRow {
                    item: ItemId::DeviceDetail(DeviceDetailKind::SpeakerSelection),
                    label: Text::SpeakerSelection,
                    value: Some(Text::Floor),
                    control: None,
                    choices: Vec::new(),
                    needs: None,
                },
                DetailRow {
                    item: ItemId::Service(ServiceKind::AirPlay),
                    label: Text::AirPlay,
                    value: Some(Text::Off),
                    control: None,
                    choices: Vec::new(),
                    needs: None,
                },
                DetailRow {
                    item: ItemId::Service(ServiceKind::SpotifyConnect),
                    label: Text::SpotifyConnect,
                    value: None,
                    control: None,
                    choices: Vec::new(),
                    needs: None,
                },
                DetailRow {
                    item: ItemId::Service(ServiceKind::SetupLock),
                    label: Text::SetupLock,
                    value: Some(Text::On),
                    control: None,
                    choices: Vec::new(),
                    needs: None,
                },
                DetailRow {
                    item: ItemId::Service(ServiceKind::MenuLock),
                    label: Text::MenuLock,
                    value: Some(Text::Off),
                    control: None,
                    choices: Vec::new(),
                    needs: None,
                },
            ]
        );
    }
}
