//! The symbols the app draws, as characters of the embedded Tabler Icons subset
//! (`assets/fonts/TablerIcons-subset.ttf`). The subset holds exactly these codepoints; rebuild it
//! when this list changes, a test checks that every symbol has its glyph.

use denon_core::{KnownSource, Source};

use crate::model::dashboard::DashboardTab;
use crate::model::layout::SignalValue;

pub const DEVICE_MENU: char = '\u{EA94}';
pub const CUSTOMISE: char = '\u{F02C}';
pub const SETTINGS: char = '\u{EB20}';
pub const POWER: char = '\u{EB0D}';
pub const VOLUME: char = '\u{EB51}';
pub const MUTE: char = '\u{F1C3}';
pub const SOURCE: char = '\u{F00A}';
pub const QUICK_SELECT: char = '\u{EA38}';
pub const SLEEP: char = '\u{EAF8}';
const HOME: char = '\u{EAC1}';
const LISTEN: char = '\u{EABD}';
const SOUND: char = '\u{EC38}';
const SIGNAL: char = '\u{ECD4}';
const SPEAKER: char = '\u{EA8B}';
const DEVICE: char = '\u{EF8E}';
const SATELLITE: char = '\u{F094}';
const MEDIA_PLAYER: char = '\u{F1D3}';
const DISC: char = '\u{EA90}';
const GAME: char = '\u{F1D2}';
const PLUG: char = '\u{EBD9}';
const TV: char = '\u{EA8D}';
const VINYL: char = '\u{F00D}';
const RADIO: char = '\u{EF2D}';
const NETWORK: char = '\u{EB54}';
const BLUETOOTH: char = '\u{EA37}';
const PICTURE: char = '\u{EA89}';

/// Every symbol above, for the subset font and its test.
pub const ALL: [char; 26] = [
    DEVICE_MENU,
    CUSTOMISE,
    SETTINGS,
    POWER,
    VOLUME,
    MUTE,
    SOURCE,
    QUICK_SELECT,
    SLEEP,
    HOME,
    LISTEN,
    SOUND,
    SIGNAL,
    SPEAKER,
    DEVICE,
    SATELLITE,
    MEDIA_PLAYER,
    DISC,
    GAME,
    PLUG,
    TV,
    VINYL,
    RADIO,
    NETWORK,
    BLUETOOTH,
    PICTURE,
];

pub fn tab(tab: DashboardTab) -> char {
    match tab {
        DashboardTab::Home => HOME,
        DashboardTab::Listen => LISTEN,
        DashboardTab::Sound => SOUND,
        DashboardTab::Signal => SIGNAL,
        DashboardTab::Zone2 => SPEAKER,
        DashboardTab::Device => DEVICE,
    }
}

/// By the receiver's token, so a renamed source keeps its symbol; an unknown one gets a plug.
pub fn source(token: &str) -> char {
    let Source::Known(known) = Source::from_token(token) else {
        return PLUG;
    };
    match known {
        KnownSource::BluRay | KnownSource::Cd => DISC,
        KnownSource::Tv => TV,
        KnownSource::SatelliteCable => SATELLITE,
        KnownSource::MediaPlayer => MEDIA_PLAYER,
        KnownSource::Game1 => GAME,
        KnownSource::Phono => VINYL,
        KnownSource::Tuner => RADIO,
        KnownSource::Network => NETWORK,
        KnownSource::Bluetooth => BLUETOOTH,
        KnownSource::Aux1 | KnownSource::Aux2 | KnownSource::FollowMainZone => PLUG,
    }
}

/// The sample rate needs none: its unit says what it is.
pub fn signal(value: SignalValue) -> Option<char> {
    match value {
        SignalValue::InputFormat => Some(SIGNAL),
        SignalValue::ChannelLayout => Some(SPEAKER),
        SignalValue::InputResolution | SignalValue::OutputResolution => Some(PICTURE),
        SignalValue::SampleRate => None,
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Context, FontId, RawInput};

    use super::*;
    use crate::ui::theme::install_fonts;

    /// The subset holds only the listed codepoints; a symbol added here without rebuilding it
    /// would draw as an empty box.
    #[test]
    fn every_symbol_has_its_glyph_in_the_subset() {
        let ctx = Context::default();
        install_fonts(&ctx);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let font = FontId::proportional(13.0);
        for symbol in ALL {
            let found = ctx.fonts_mut(|fonts| fonts.has_glyph(&font, symbol));
            assert!(found, "U+{:04X}", u32::from(symbol));
        }
    }

    #[test]
    fn a_renamed_or_unknown_source_keeps_a_symbol_by_its_token() {
        assert_eq!(source("BD"), DISC);
        assert_eq!(source("TV"), TV);
        assert_eq!(source("NET"), NETWORK);
        assert_eq!(source("SOMETHING NEW"), PLUG);
    }
}
