//! The receiver's settings as one list, so that the app needs no call and no rule of its own for
//! each: what a setting holds, what it takes and why it cannot be changed now.

use std::ops::RangeInclusive;

use denon_core::{
    AUDIO_DELAY_MILLISECONDS, AudysseyRefusal, AudysseySetting, AudysseySettingKind,
    BASS_SYNC_LEVELS, BluetoothOutput, Command, ConnectionState, DELAY_TIME_MILLISECONDS,
    DeviceDetail, DeviceDetailKind, DimmerLevel, DynamicCompression, DynamicVolumeLevel,
    EFFECT_LEVEL_DECIBELS, HdmiMonitor, IMAX_HIGH_PASS_HERTZ, IMAX_LOW_PASS_HERTZ, ImaxAudio,
    ImaxMode, ImaxSubwooferOutput, Intensity, KnownDimmerLevel, KnownDynamicVolumeLevel,
    KnownMultEqMode, MultEqMode, REFERENCE_LEVEL_DECIBELS, ReceiverState, SETTABLE_MULT_EQ_MODES,
    SettingRefusal, Snapshot, SoundDetail, SoundDetailKind, SpeakerPreset, audyssey_refusal,
    device_detail_refusal, missing_offer, sound_detail_refusal,
};

use crate::outcome::{CommandOutcome, RefusalReason};
use crate::types::BlockReason;

/// Every setting the app can change with `Session::set_setting`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingId {
    DialogueEnhancer,
    DynamicCompression,
    CinemaEq,
    LoudnessManagement,
    AudioDelay,
    BassSync,
    HeadphoneEq,
    SpeakerVirtualizer,
    Imax,
    ImaxAudio,
    ImaxHighPass,
    ImaxLowPass,
    ImaxSubwooferOutput,
    EffectLevel,
    DelayTime,
    Restorer,
    CenterSpread,
    /// The switch only; its curves are in `ReceiverView::equalizer`.
    GraphicEq,
    MultEq,
    /// Switched on while MultEQ is off, it switches MultEQ on, too.
    DynamicEq,
    ReferenceLevel,
    DynamicVolume,
    /// Loads a whole speaker setup, perhaps one without Dirac filters: ask before.
    SpeakerPreset,
    Dimmer,
    /// The picture can be gone after it: ask before.
    HdmiMonitor,
    BluetoothTransmitter,
    BluetoothOutput,
}

impl SettingId {
    pub(crate) const ALL: [Self; 27] = [
        Self::DialogueEnhancer,
        Self::DynamicCompression,
        Self::CinemaEq,
        Self::LoudnessManagement,
        Self::AudioDelay,
        Self::BassSync,
        Self::HeadphoneEq,
        Self::SpeakerVirtualizer,
        Self::Imax,
        Self::ImaxAudio,
        Self::ImaxHighPass,
        Self::ImaxLowPass,
        Self::ImaxSubwooferOutput,
        Self::EffectLevel,
        Self::DelayTime,
        Self::Restorer,
        Self::CenterSpread,
        Self::GraphicEq,
        Self::MultEq,
        Self::DynamicEq,
        Self::ReferenceLevel,
        Self::DynamicVolume,
        Self::SpeakerPreset,
        Self::Dimmer,
        Self::HdmiMonitor,
        Self::BluetoothTransmitter,
        Self::BluetoothOutput,
    ];
}

/// One setting. A setting the receiver turned out not to have is not listed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SettingView {
    pub id: SettingId,
    pub value: SettingValue,
    /// Why it cannot be changed now; `None` while it can.
    pub block: Option<BlockReason>,
    /// Whether the receiver offers it with the present signal and sound mode, also while something
    /// else blocks it. `None` while it has still to say so.
    #[uniffi(default = Some(true))]
    pub is_offered: Option<bool>,
}

/// What a setting holds and what it takes. What it holds is `None` until the receiver told it, and
/// for a word this version does not know.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SettingValue {
    Switch {
        on: Option<bool>,
    },
    Choice {
        options: Vec<SettingOption>,
        /// Not among `options` when the receiver holds something that cannot be set from here.
        chosen: Option<SettingOption>,
    },
    Number {
        /// Outside the range when the receiver holds something that cannot be set from here.
        value: Option<i32>,
        minimum: i32,
        maximum: i32,
        step: i32,
        unit: SettingUnit,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingUnit {
    None,
    Milliseconds,
    Decibels,
}

/// One of the values to choose from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingOption {
    Off,
    Automatic,
    Low,
    /// Also between light and heavy.
    Medium,
    High,
    Light,
    Heavy,
    /// Of `SettingId::MultEq` only shown.
    Manual,
    /// The subwoofer plays the bass of every speaker, too.
    LfeAndMain,
    Lfe,
    /// Audyssey's own target curve.
    Audyssey,
    /// The same without the front speakers.
    BypassLeftRight,
    Flat,
    Bright,
    Dim,
    Dark,
    /// The first HDMI output or speaker preset.
    First,
    Second,
    WithSpeakers,
    BluetoothOnly,
    Hertz {
        value: u16,
    },
    Decibels {
        value: u8,
    },
}

/// A new value, of the same kind as the `SettingValue` listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum SettingChange {
    Switch { on: bool },
    Option { option: SettingOption },
    Number { value: i32 },
}

/// A value of one setting, as the core holds and sets it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Value {
    Sound(SoundDetail),
    Audyssey(AudysseySetting),
    Device(DeviceDetail),
    Dimmer(KnownDimmerLevel),
}

/// The same value as the app shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shown {
    Switch(bool),
    Option(SettingOption),
    Number(i32),
}

/// Where the core keeps a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Sound(SoundDetailKind),
    Audyssey(AudysseySettingKind),
    Device(DeviceDetailKind),
    Dimmer,
}

/// Every value a setting takes.
enum Form {
    Switch([Value; 2]),
    Choice(Vec<Value>),
    Number {
        range: RangeInclusive<i32>,
        /// `None` for a number that does not fit at all.
        value: fn(i32) -> Option<Value>,
        unit: SettingUnit,
    },
}

fn origin(id: SettingId) -> Origin {
    match id {
        SettingId::DialogueEnhancer => Origin::Sound(SoundDetailKind::DialogueEnhancer),
        SettingId::DynamicCompression => Origin::Sound(SoundDetailKind::DynamicCompression),
        SettingId::CinemaEq => Origin::Sound(SoundDetailKind::CinemaEq),
        SettingId::LoudnessManagement => Origin::Sound(SoundDetailKind::LoudnessManagement),
        SettingId::AudioDelay => Origin::Sound(SoundDetailKind::AudioDelay),
        SettingId::BassSync => Origin::Sound(SoundDetailKind::BassSync),
        SettingId::HeadphoneEq => Origin::Sound(SoundDetailKind::HeadphoneEq),
        SettingId::SpeakerVirtualizer => Origin::Sound(SoundDetailKind::SpeakerVirtualizer),
        SettingId::Imax => Origin::Sound(SoundDetailKind::Imax),
        SettingId::ImaxAudio => Origin::Sound(SoundDetailKind::ImaxAudio),
        SettingId::ImaxHighPass => Origin::Sound(SoundDetailKind::ImaxHighPass),
        SettingId::ImaxLowPass => Origin::Sound(SoundDetailKind::ImaxLowPass),
        SettingId::ImaxSubwooferOutput => Origin::Sound(SoundDetailKind::ImaxSubwooferOutput),
        SettingId::EffectLevel => Origin::Sound(SoundDetailKind::EffectLevel),
        SettingId::DelayTime => Origin::Sound(SoundDetailKind::DelayTime),
        SettingId::Restorer => Origin::Sound(SoundDetailKind::Restorer),
        SettingId::CenterSpread => Origin::Sound(SoundDetailKind::CenterSpread),
        SettingId::GraphicEq => Origin::Sound(SoundDetailKind::GraphicEq),
        SettingId::MultEq => Origin::Audyssey(AudysseySettingKind::MultEq),
        SettingId::DynamicEq => Origin::Audyssey(AudysseySettingKind::DynamicEq),
        SettingId::ReferenceLevel => Origin::Audyssey(AudysseySettingKind::ReferenceLevel),
        SettingId::DynamicVolume => Origin::Audyssey(AudysseySettingKind::DynamicVolume),
        SettingId::SpeakerPreset => Origin::Device(DeviceDetailKind::SpeakerPreset),
        SettingId::Dimmer => Origin::Dimmer,
        SettingId::HdmiMonitor => Origin::Device(DeviceDetailKind::HdmiMonitor),
        SettingId::BluetoothTransmitter => Origin::Device(DeviceDetailKind::BluetoothTransmitter),
        SettingId::BluetoothOutput => Origin::Device(DeviceDetailKind::BluetoothOutput),
    }
}

fn numbers<T: Copy + Into<i32>>(range: &RangeInclusive<T>) -> RangeInclusive<i32> {
    (*range.start()).into()..=(*range.end()).into()
}

fn form(id: SettingId) -> Form {
    let sounds = |details: &[SoundDetail]| details.iter().copied().map(Value::Sound).collect();
    let switch = |detail: fn(bool) -> SoundDetail| {
        Form::Switch([false, true].map(|on| Value::Sound(detail(on))))
    };
    match id {
        SettingId::DialogueEnhancer => {
            Form::Choice(sounds(&Intensity::ALL.map(SoundDetail::DialogueEnhancer)))
        }
        SettingId::DynamicCompression => Form::Choice(sounds(
            &DynamicCompression::ALL.map(SoundDetail::DynamicCompression),
        )),
        SettingId::CinemaEq => switch(SoundDetail::CinemaEq),
        SettingId::LoudnessManagement => switch(SoundDetail::LoudnessManagement),
        SettingId::AudioDelay => Form::Number {
            range: numbers(&AUDIO_DELAY_MILLISECONDS),
            value: |number| {
                let milliseconds = u16::try_from(number).ok()?;
                Some(Value::Sound(SoundDetail::AudioDelay(milliseconds)))
            },
            unit: SettingUnit::Milliseconds,
        },
        SettingId::BassSync => Form::Number {
            range: numbers(&BASS_SYNC_LEVELS),
            value: |number| {
                let level = u8::try_from(number).ok()?;
                Some(Value::Sound(SoundDetail::BassSync(level)))
            },
            unit: SettingUnit::None,
        },
        SettingId::HeadphoneEq => switch(SoundDetail::HeadphoneEq),
        SettingId::SpeakerVirtualizer => switch(SoundDetail::SpeakerVirtualizer),
        SettingId::Imax => Form::Choice(sounds(&ImaxMode::ALL.map(SoundDetail::Imax))),
        SettingId::ImaxAudio => Form::Choice(sounds(&ImaxAudio::ALL.map(SoundDetail::ImaxAudio))),
        SettingId::ImaxHighPass => {
            Form::Choice(sounds(&IMAX_HIGH_PASS_HERTZ.map(SoundDetail::ImaxHighPass)))
        }
        SettingId::ImaxLowPass => {
            Form::Choice(sounds(&IMAX_LOW_PASS_HERTZ.map(SoundDetail::ImaxLowPass)))
        }
        SettingId::ImaxSubwooferOutput => Form::Choice(sounds(
            &ImaxSubwooferOutput::ALL.map(SoundDetail::ImaxSubwooferOutput),
        )),
        SettingId::EffectLevel => Form::Number {
            range: numbers(&EFFECT_LEVEL_DECIBELS),
            value: |number| {
                let decibels = u8::try_from(number).ok()?;
                Some(Value::Sound(SoundDetail::EffectLevel(decibels)))
            },
            unit: SettingUnit::Decibels,
        },
        SettingId::DelayTime => Form::Number {
            range: numbers(&DELAY_TIME_MILLISECONDS),
            value: |number| {
                let milliseconds = u16::try_from(number).ok()?;
                Some(Value::Sound(SoundDetail::DelayTime(milliseconds)))
            },
            unit: SettingUnit::Milliseconds,
        },
        SettingId::Restorer => Form::Choice(sounds(&Intensity::ALL.map(SoundDetail::Restorer))),
        SettingId::CenterSpread => switch(SoundDetail::CenterSpread),
        SettingId::GraphicEq => switch(SoundDetail::GraphicEq),
        SettingId::MultEq => {
            let modes = SETTABLE_MULT_EQ_MODES.map(AudysseySetting::MultEq);
            Form::Choice(modes.map(Value::Audyssey).to_vec())
        }
        SettingId::DynamicEq => {
            Form::Switch([false, true].map(|on| Value::Audyssey(AudysseySetting::DynamicEq(on))))
        }
        SettingId::ReferenceLevel => {
            let levels = REFERENCE_LEVEL_DECIBELS.map(AudysseySetting::ReferenceLevel);
            Form::Choice(levels.map(Value::Audyssey).to_vec())
        }
        SettingId::DynamicVolume => {
            let levels = KnownDynamicVolumeLevel::ALL.iter().copied();
            let levels = levels.map(AudysseySetting::DynamicVolume);
            Form::Choice(levels.map(Value::Audyssey).collect())
        }
        SettingId::SpeakerPreset => {
            let presets = SpeakerPreset::ALL.map(DeviceDetail::SpeakerPreset);
            Form::Choice(presets.map(Value::Device).to_vec())
        }
        SettingId::Dimmer => {
            let levels = KnownDimmerLevel::ALL.iter().copied();
            Form::Choice(levels.map(Value::Dimmer).collect())
        }
        SettingId::HdmiMonitor => {
            let outputs = HdmiMonitor::ALL.map(DeviceDetail::HdmiMonitor);
            Form::Choice(outputs.map(Value::Device).to_vec())
        }
        SettingId::BluetoothTransmitter => Form::Switch(
            [false, true].map(|on| Value::Device(DeviceDetail::BluetoothTransmitter(on))),
        ),
        SettingId::BluetoothOutput => {
            let outputs = BluetoothOutput::ALL.map(DeviceDetail::BluetoothOutput);
            Form::Choice(outputs.map(Value::Device).to_vec())
        }
    }
}

impl Value {
    fn command(self) -> Command {
        match self {
            Self::Sound(detail) => Command::SetSoundDetail(detail),
            Self::Audyssey(setting) => Command::SetAudyssey(setting),
            Self::Device(detail) => Command::SetDeviceDetail(detail),
            Self::Dimmer(level) => Command::Dimmer(level),
        }
    }

    /// `None` for a detail that is no setting of the app.
    fn shown(self) -> Option<Shown> {
        match self {
            Self::Sound(detail) => shown_sound(detail),
            Self::Audyssey(setting) => Some(shown_audyssey(setting)),
            Self::Device(detail) => shown_device(detail),
            Self::Dimmer(level) => Some(Shown::Option(match level {
                KnownDimmerLevel::Bright => SettingOption::Bright,
                KnownDimmerLevel::Dim => SettingOption::Dim,
                KnownDimmerLevel::Dark => SettingOption::Dark,
                KnownDimmerLevel::Off => SettingOption::Off,
            })),
        }
    }

    fn switch(self) -> Option<bool> {
        match self.shown()? {
            Shown::Switch(on) => Some(on),
            Shown::Option(_) | Shown::Number(_) => None,
        }
    }

    fn option(self) -> Option<SettingOption> {
        match self.shown()? {
            Shown::Option(option) => Some(option),
            Shown::Switch(_) | Shown::Number(_) => None,
        }
    }

    fn number(self) -> Option<i32> {
        match self.shown()? {
            Shown::Number(number) => Some(number),
            Shown::Switch(_) | Shown::Option(_) => None,
        }
    }
}

fn shown_sound(detail: SoundDetail) -> Option<Shown> {
    let shown = match detail {
        SoundDetail::DialogueEnhancer(level) | SoundDetail::Restorer(level) => {
            Shown::Option(match level {
                Intensity::Off => SettingOption::Off,
                Intensity::Low => SettingOption::Low,
                Intensity::Medium => SettingOption::Medium,
                Intensity::High => SettingOption::High,
            })
        }
        SoundDetail::DynamicCompression(level) => Shown::Option(match level {
            DynamicCompression::Off => SettingOption::Off,
            DynamicCompression::Auto => SettingOption::Automatic,
            DynamicCompression::Low => SettingOption::Low,
            DynamicCompression::Medium => SettingOption::Medium,
            DynamicCompression::High => SettingOption::High,
        }),
        SoundDetail::CinemaEq(on)
        | SoundDetail::LoudnessManagement(on)
        | SoundDetail::HeadphoneEq(on)
        | SoundDetail::SpeakerVirtualizer(on)
        | SoundDetail::CenterSpread(on)
        | SoundDetail::GraphicEq(on) => Shown::Switch(on),
        SoundDetail::AudioDelay(number) | SoundDetail::DelayTime(number) => {
            Shown::Number(i32::from(number))
        }
        SoundDetail::BassSync(number) | SoundDetail::EffectLevel(number) => {
            Shown::Number(i32::from(number))
        }
        SoundDetail::Imax(mode) => Shown::Option(match mode {
            ImaxMode::Auto => SettingOption::Automatic,
            ImaxMode::Off => SettingOption::Off,
        }),
        SoundDetail::ImaxAudio(audio) => Shown::Option(match audio {
            ImaxAudio::Auto => SettingOption::Automatic,
            ImaxAudio::Manual => SettingOption::Manual,
        }),
        SoundDetail::ImaxHighPass(value) | SoundDetail::ImaxLowPass(value) => {
            Shown::Option(SettingOption::Hertz { value })
        }
        SoundDetail::ImaxSubwooferOutput(output) => Shown::Option(match output {
            ImaxSubwooferOutput::LfeAndMain => SettingOption::LfeAndMain,
            ImaxSubwooferOutput::Lfe => SettingOption::Lfe,
        }),
        // The receiver takes no set for these.
        SoundDetail::AudysseyLfc(_)
        | SoundDetail::ContainmentAmount(_)
        | SoundDetail::NeuralX(_)
        | SoundDetail::DialogControl(_)
        | SoundDetail::AuroMaticPreset(_)
        | SoundDetail::AuroMaticStrength(_)
        | SoundDetail::AuroMaticMode(_) => return None,
    };
    Some(shown)
}

fn shown_audyssey(setting: AudysseySetting) -> Shown {
    match setting {
        AudysseySetting::DynamicEq(on) => Shown::Switch(on),
        AudysseySetting::DynamicVolume(level) => Shown::Option(match level {
            KnownDynamicVolumeLevel::Off => SettingOption::Off,
            KnownDynamicVolumeLevel::Light => SettingOption::Light,
            KnownDynamicVolumeLevel::Medium => SettingOption::Medium,
            KnownDynamicVolumeLevel::Heavy => SettingOption::Heavy,
        }),
        AudysseySetting::MultEq(mode) => Shown::Option(match mode {
            KnownMultEqMode::Off => SettingOption::Off,
            KnownMultEqMode::Audyssey => SettingOption::Audyssey,
            KnownMultEqMode::BypassLeftRight => SettingOption::BypassLeftRight,
            KnownMultEqMode::Flat => SettingOption::Flat,
            KnownMultEqMode::Manual => SettingOption::Manual,
        }),
        AudysseySetting::ReferenceLevel(value) => Shown::Option(SettingOption::Decibels { value }),
    }
}

fn shown_device(detail: DeviceDetail) -> Option<Shown> {
    let shown = match detail {
        DeviceDetail::SpeakerPreset(preset) => Shown::Option(match preset {
            SpeakerPreset::One => SettingOption::First,
            SpeakerPreset::Two => SettingOption::Second,
        }),
        DeviceDetail::HdmiMonitor(output) => Shown::Option(match output {
            HdmiMonitor::Auto => SettingOption::Automatic,
            HdmiMonitor::First => SettingOption::First,
            HdmiMonitor::Second => SettingOption::Second,
        }),
        DeviceDetail::BluetoothTransmitter(on) => Shown::Switch(on),
        DeviceDetail::BluetoothOutput(output) => Shown::Option(match output {
            BluetoothOutput::WithSpeakers => SettingOption::WithSpeakers,
            BluetoothOutput::BluetoothOnly => SettingOption::BluetoothOnly,
        }),
        DeviceDetail::HdmiAudioOutput(_)
        | DeviceDetail::VideoProcessing(_)
        | DeviceDetail::Upscaler(_)
        | DeviceDetail::InputMode(_)
        | DeviceDetail::BluetoothHeadphones(_)
        | DeviceDetail::SpeakerSelection(_)
        | DeviceDetail::FrontSpeakers(_) => return None,
    };
    Some(shown)
}

/// What the receiver told; `Some(None)` for a word this version does not know.
fn told(state: &ReceiverState, origin: Origin) -> Option<Option<Value>> {
    let audio = &state.audio;
    let audyssey = |setting: Option<AudysseySetting>| setting.map(Value::Audyssey);
    match origin {
        Origin::Sound(kind) => {
            let detail = audio.sound_details.get(&kind)?;
            Some(Some(Value::Sound(*detail)))
        }
        Origin::Device(kind) => {
            let detail = state.device.details.get(&kind)?;
            Some(Some(Value::Device(*detail)))
        }
        Origin::Dimmer => Some(match state.device.dimmer.as_ref()? {
            DimmerLevel::Known(level) => Some(Value::Dimmer(*level)),
            DimmerLevel::Unknown(_) => None,
        }),
        Origin::Audyssey(AudysseySettingKind::DynamicEq) => Some(audyssey(Some(
            AudysseySetting::DynamicEq(audio.dynamic_eq?),
        ))),
        Origin::Audyssey(AudysseySettingKind::ReferenceLevel) => {
            let level = AudysseySetting::ReferenceLevel(audio.reference_level?);
            Some(audyssey(Some(level)))
        }
        Origin::Audyssey(AudysseySettingKind::DynamicVolume) => {
            Some(audyssey(match audio.dynamic_volume.as_ref()? {
                DynamicVolumeLevel::Known(level) => Some(AudysseySetting::DynamicVolume(*level)),
                DynamicVolumeLevel::Unknown(_) => None,
            }))
        }
        Origin::Audyssey(AudysseySettingKind::MultEq) => {
            Some(audyssey(match audio.mult_eq.as_ref()? {
                MultEqMode::Known(mode) => Some(AudysseySetting::MultEq(*mode)),
                MultEqMode::Unknown(_) => None,
            }))
        }
    }
}

fn setting_value(id: SettingId, held: Option<Value>) -> SettingValue {
    match form(id) {
        Form::Switch(_) => SettingValue::Switch {
            on: held.and_then(Value::switch),
        },
        Form::Choice(values) => SettingValue::Choice {
            options: values.into_iter().filter_map(Value::option).collect(),
            chosen: held.and_then(Value::option),
        },
        Form::Number { range, unit, .. } => SettingValue::Number {
            value: held.and_then(Value::number),
            minimum: *range.start(),
            maximum: *range.end(),
            step: NUMBER_STEP,
            unit,
        },
    }
}

/// Every number moves by one.
const NUMBER_STEP: i32 = 1;

/// The X3800H names Audyssey beside Dirac and takes none of its values.
fn is_of_another_model(snapshot: &Snapshot, origin: Origin) -> bool {
    let is_audyssey = matches!(origin, Origin::Audyssey(_));
    let model = snapshot.capabilities.as_ref();
    is_audyssey && model.is_some_and(|model| model.has_dirac || !model.has_audyssey)
}

/// The first reason that holds, the most general one first. The main zone is the app's own rule: the
/// receiver was seen to ignore settings while it is off, though not every one was tried.
pub(crate) fn general_block(snapshot: &Snapshot) -> Option<BlockReason> {
    if snapshot.connection != ConnectionState::Online {
        return Some(BlockReason::Offline);
    }
    (snapshot.state.main.power == Some(false)).then_some(BlockReason::MainZoneOff)
}

pub(crate) fn refusal_block(refusal: SettingRefusal) -> BlockReason {
    match refusal {
        SettingRefusal::MainZoneOff => BlockReason::MainZoneOff,
        SettingRefusal::DiracOn => BlockReason::DiracOn,
        SettingRefusal::MultEqOn => BlockReason::MultEqOn,
        SettingRefusal::HeadphonesMissing => BlockReason::HeadphonesMissing,
        SettingRefusal::BluetoothTransmitterOff => BlockReason::BluetoothTransmitterOff,
        // The search is about connecting Bluetooth headphones, which is none of the settings.
        SettingRefusal::NotOffered | SettingRefusal::HeadphonesSearched => {
            BlockReason::NotForThisSignal
        }
    }
}

fn refusal(state: &ReceiverState, origin: Origin) -> Option<BlockReason> {
    match origin {
        Origin::Sound(kind) => sound_detail_refusal(state, kind).map(refusal_block),
        Origin::Device(kind) => device_detail_refusal(&state.device, kind).map(refusal_block),
        Origin::Audyssey(kind) => audyssey_refusal(state, kind).map(|refusal| match refusal {
            AudysseyRefusal::NotCalibrated => BlockReason::NotCalibrated,
            AudysseyRefusal::DynamicEqOff => BlockReason::DynamicEqOff,
        }),
        Origin::Dimmer => None,
    }
}

/// Whether the receiver offers `kind` with the present signal and sound mode; `None` while it has
/// still to say so. What it leaves out once everything was asked counts as offered.
pub(crate) fn is_offered(snapshot: &Snapshot, kind: SoundDetailKind) -> Option<bool> {
    let audio = &snapshot.state.audio;
    let is_told = audio.sound_detail_availability.contains_key(&kind);
    (is_told || !snapshot.details_expected).then(|| missing_offer(audio, kind).is_none())
}

/// Whether something `refusal` goes by is still to come. The receiver tells the values first, and
/// last whether it takes them now.
fn is_undecided(snapshot: &Snapshot, origin: Origin) -> bool {
    let audio = &snapshot.state.audio;
    let is_open = match origin {
        Origin::Sound(kind) => is_offered(snapshot, kind).is_none(),
        Origin::Audyssey(kind) => {
            let needs_dynamic_eq = kind == AudysseySettingKind::ReferenceLevel;
            audio.audyssey_calibrated.is_none() || needs_dynamic_eq && audio.dynamic_eq.is_none()
        }
        Origin::Device(DeviceDetailKind::BluetoothOutput) => {
            let transmitter = DeviceDetailKind::BluetoothTransmitter;
            !snapshot.state.device.details.contains_key(&transmitter)
        }
        Origin::Device(_) | Origin::Dimmer => false,
    };
    is_open && snapshot.details_expected
}

/// `None` for a setting the receiver does not have.
fn setting(snapshot: &Snapshot, id: SettingId) -> Option<SettingView> {
    let origin = origin(id);
    let told = told(&snapshot.state, origin);
    let is_missing = told.is_none() && !snapshot.details_expected;
    if is_missing || is_of_another_model(snapshot, origin) {
        return None;
    }
    let not_read = Some(BlockReason::NotReadYet);
    let unread = not_read.filter(|_| told.is_none());
    let undecided = || not_read.filter(|_| is_undecided(snapshot, origin));
    Some(SettingView {
        id,
        value: setting_value(id, told.flatten()),
        block: general_block(snapshot)
            .or(unread)
            .or_else(|| refusal(&snapshot.state, origin))
            .or_else(undecided),
        is_offered: match origin {
            Origin::Sound(kind) => is_offered(snapshot, kind),
            Origin::Device(_) | Origin::Audyssey(_) | Origin::Dimmer => Some(true),
        },
    })
}

pub(crate) fn settings(snapshot: &Snapshot) -> Vec<SettingView> {
    let listed = SettingId::ALL.into_iter();
    listed.filter_map(|id| setting(snapshot, id)).collect()
}

/// The command for `change`, or why there is none.
pub(crate) fn setting_command(
    snapshot: &Snapshot,
    id: SettingId,
    change: SettingChange,
) -> Result<Command, CommandOutcome> {
    let unsupported = || CommandOutcome::refused(RefusalReason::NotSupported);
    let setting = setting(snapshot, id).ok_or_else(unsupported)?;
    if let Some(block) = setting.block {
        return Err(CommandOutcome::blocked(block));
    }
    let value = match (form(id), change) {
        (Form::Switch(values), SettingChange::Switch { on }) => {
            values.into_iter().find(|value| value.switch() == Some(on))
        }
        (Form::Choice(values), SettingChange::Option { option }) => values
            .into_iter()
            .find(|value| value.option() == Some(option)),
        (Form::Number { range, value, .. }, SettingChange::Number { value: number }) => {
            Some(number)
                .filter(|number| range.contains(number))
                .and_then(value)
        }
        _ => return Err(unsupported()),
    };
    let value = value.ok_or_else(|| CommandOutcome::refused(RefusalReason::OutOfRange))?;
    Ok(value.command())
}

#[cfg(test)]
mod tests;
