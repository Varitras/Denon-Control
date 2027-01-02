//! Everything that draws: theme, fonts, the small widget kit and the dashboard views. Reads
//! state and reports actions, never sends.

pub mod add_parts;
pub mod controls;
pub mod cover;
pub mod customise;
pub mod detail_rows;
pub mod device_dialog;
pub mod device_info;
pub mod device_settings;
mod dialog_list;
pub mod dirac_details;
pub mod discovery;
pub mod graphic_eq;
pub mod hdmi;
pub mod hdmi_diagnostics;
pub mod header;
pub mod history;
pub mod icons;
pub mod inputs;
pub mod items;
pub mod layout;
pub mod library;
mod library_keys;
mod library_rows;
mod overview_cards;
pub mod playback;
mod player_header;
pub mod player_icons;
mod position_bar;
pub mod problem;
pub mod queue;
pub mod remote;
pub mod settings;
mod settings_colours;
pub mod setup;
pub mod setup_overview;
pub mod signal;
pub mod sound;
pub mod sources;
pub mod speaker_grid;
pub mod speaker_setup;
pub mod theme;
pub mod widgets;

use crate::appearance::Appearance;
use crate::model::dashboard::DashboardTab;
use crate::settings::StartTab;
use crate::text::Language;

/// What the views need to know about the window besides the device itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewState {
    pub language: Language,
    /// "Allow loud": volumes above 0 dB, for this window session only.
    pub loud: bool,
    /// Whether the dark theme is applied.
    pub dark: bool,
    /// Whether zone and quick select names from the receiver are shown.
    pub receiver_names: bool,
    /// The dashboard tab chosen last; a device without it shows Listen.
    pub tab: DashboardTab,
    /// The tab the window opens on, from the Settings menu.
    pub start_tab: StartTab,
    /// How the window looks, from the Settings menu.
    pub appearance: Appearance,
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use eframe::egui::{Id, Ui};

    use super::theme::{apply, install_fonts};

    const FONTS_REQUESTED: &str = "test-fonts-requested";
    const THEME_APPLIED: &str = "test-theme-applied";

    /// Fonts installed in a frame arrive in the next one, and the style names a font family that
    /// must exist by then: the first frame only installs, the second applies the dark theme
    /// once, and from then on the caller draws.
    pub fn ready(ui: &Ui) -> bool {
        let ctx = ui.ctx();
        let flag = |name: &str| {
            ctx.data(|data| data.get_temp::<bool>(Id::unique(name)))
                .is_some()
        };
        let set = |name: &str| ctx.data_mut(|data| data.insert_temp(Id::unique(name), true));
        if !flag(FONTS_REQUESTED) {
            install_fonts(ctx);
            set(FONTS_REQUESTED);
            ctx.request_repaint();
            return false;
        }
        if !flag(THEME_APPLIED) {
            apply(ctx, true, &crate::appearance::Appearance::default());
            set(THEME_APPLIED);
        }
        true
    }
}
