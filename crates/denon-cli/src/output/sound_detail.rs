//! Text for the sound details, shared by `read snapshot` and `watch`.

use denon_core::{
    AuroMaticMode, AuroMaticPreset, Availability, DynamicCompression, ImaxAudio, ImaxMode,
    ImaxSubwooferOutput, Intensity, SoundDetail,
};

/// Choices in lower snake case, numbers with the receiver's unit.
pub fn sound_detail_text(detail: &SoundDetail) -> String {
    match detail {
        SoundDetail::DialogueEnhancer(level) | SoundDetail::Restorer(level) => {
            intensity(*level).to_owned()
        }
        SoundDetail::AudioDelay(milliseconds) | SoundDetail::DelayTime(milliseconds) => {
            format!("{milliseconds} ms")
        }
        SoundDetail::ImaxHighPass(hertz) | SoundDetail::ImaxLowPass(hertz) => format!("{hertz} Hz"),
        SoundDetail::EffectLevel(decibels) => format!("{decibels} dB"),
        SoundDetail::BassSync(number)
        | SoundDetail::ContainmentAmount(number)
        | SoundDetail::DialogControl(number)
        | SoundDetail::AuroMaticStrength(number) => number.to_string(),
        SoundDetail::DynamicCompression(level) => match level {
            DynamicCompression::Off => "off",
            DynamicCompression::Auto => "auto",
            DynamicCompression::Low => "low",
            DynamicCompression::Medium => "medium",
            DynamicCompression::High => "high",
        }
        .to_owned(),
        SoundDetail::GraphicEq(on)
        | SoundDetail::LoudnessManagement(on)
        | SoundDetail::CinemaEq(on)
        | SoundDetail::HeadphoneEq(on)
        | SoundDetail::AudysseyLfc(on)
        | SoundDetail::CenterSpread(on)
        | SoundDetail::SpeakerVirtualizer(on)
        | SoundDetail::NeuralX(on) => if *on { "on" } else { "off" }.to_owned(),
        SoundDetail::Imax(mode) => match mode {
            ImaxMode::Auto => "auto",
            ImaxMode::Off => "off",
        }
        .to_owned(),
        SoundDetail::ImaxAudio(audio) => match audio {
            ImaxAudio::Auto => "auto",
            ImaxAudio::Manual => "manual",
        }
        .to_owned(),
        SoundDetail::ImaxSubwooferOutput(output) => match output {
            ImaxSubwooferOutput::LfeAndMain => "lfe_and_main",
            ImaxSubwooferOutput::Lfe => "lfe",
        }
        .to_owned(),
        SoundDetail::AuroMaticPreset(preset) => match preset {
            AuroMaticPreset::Small => "small",
            AuroMaticPreset::Medium => "medium",
            AuroMaticPreset::Large => "large",
            AuroMaticPreset::Speech => "speech",
            AuroMaticPreset::Movie => "movie",
        }
        .to_owned(),
        SoundDetail::AuroMaticMode(mode) => match mode {
            AuroMaticMode::Direct => "direct",
            AuroMaticMode::Expansion => "expansion",
        }
        .to_owned(),
    }
}

pub fn availability_name(availability: Availability) -> &'static str {
    match availability {
        Availability::Available => "available",
        Availability::NotAdjustable => "not_adjustable",
        Availability::NotAvailable => "not_available",
    }
}

fn intensity(level: Intensity) -> &'static str {
    match level {
        Intensity::Off => "off",
        Intensity::Low => "low",
        Intensity::Medium => "medium",
        Intensity::High => "high",
    }
}
