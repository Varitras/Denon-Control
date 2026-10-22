//! Everything that draws: theme, fonts and the small widget kit. Reads state, never sends.

pub mod theme;
pub mod widgets;

#[cfg(test)]
mod testing {
    use eframe::egui::{Id, Ui};

    use super::theme::{apply, install_fonts};

    const FONTS_REQUESTED: &str = "test-fonts-requested";

    /// Fonts installed in a frame arrive in the next one, and the style names a font family that
    /// must exist by then: the first frame only installs, later ones apply the theme and draw.
    pub fn ready(ui: &Ui) -> bool {
        let ctx = ui.ctx();
        let requested = ctx.data(|data| data.get_temp::<bool>(Id::unique(FONTS_REQUESTED)));
        if requested.is_none() {
            install_fonts(ctx);
            ctx.data_mut(|data| data.insert_temp(Id::unique(FONTS_REQUESTED), true));
            ctx.request_repaint();
            return false;
        }
        apply(ctx, true);
        true
    }
}
