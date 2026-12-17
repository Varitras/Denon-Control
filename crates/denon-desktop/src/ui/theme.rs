//! Colour tokens, fonts and the egui style derived from them. Widgets read colours only from
//! [`Tokens`], so a theme change reaches every custom widget.

use std::sync::Arc;

use crate::appearance::{Appearance, BaseColour, ColourChoices, LabelStyle, Rgb, StatusColour};

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin,
    Shadow, Stroke, Style, TextStyle, Theme, ThemePreference, Vec2, Visuals,
    style::{HandleShape, ScrollStyle, WidgetVisuals},
};

const FONT_REGULAR: &str = "Inter-Regular";
const FONT_MEDIUM: &str = "Inter-Medium";
const FONT_SEMI_BOLD: &str = "Inter-SemiBold";
const FONT_MONOSPACE: &str = "JetBrainsMono-Regular";
const FONT_ICONS: &str = "TablerIcons-subset";

/// Named families for the heavier Inter weights; egui only knows the regular one by default.
pub const FAMILY_MEDIUM: &str = FONT_MEDIUM;
const FAMILY_SEMI_BOLD: &str = FONT_SEMI_BOLD;

const SIZE_SMALL: f32 = 11.0;
const SIZE_BODY: f32 = 13.0;
const SIZE_HEADING: f32 = 15.0;

pub const RADIUS_SMALL: u8 = 3;
const RADIUS_MENU: u8 = 4;
pub const RADIUS_WINDOW: u8 = 6;

/// Compact spacing; there is no density setting.
const ITEM_SPACING: Vec2 = Vec2::new(6.0, 4.5);
const BUTTON_PADDING: Vec2 = Vec2::new(7.5, 3.0);
/// As tall as a padded button (16 points of text and the padding above and below), so a row's
/// label and its buttons share one centre.
const INTERACT_SIZE: Vec2 = Vec2::new(18.0, 22.0);
const WINDOW_MARGIN: i8 = 16;
const MENU_MARGIN: i8 = 6;
const TOOLTIP_WIDTH: f32 = 280.0;
const WINDOW_SHADOW_OFFSET: i8 = 10;
const WINDOW_SHADOW_BLUR: u8 = 32;
const POPUP_SHADOW_OFFSET: i8 = 6;
const POPUP_SHADOW_BLUR: u8 = 20;
const SHADOW_ALPHA: u8 = 90;

const TOKENS_ID: &str = "denon-desktop-tokens";
const LABELS_ID: &str = "denon-desktop-labels";

/// How far an accent's hover shade moves towards white (dark theme) or black (light theme).
const ACCENT_HOVER_MIX: f32 = 0.25;
/// WCAG 2 relative luminance: sRGB channel weights, the linear threshold and the offset of the
/// contrast ratio.
const LUMINANCE_WEIGHTS: [f32; 3] = [0.2126, 0.7152, 0.0722];
const SRGB_LINEAR_LIMIT: f32 = 0.04045;
const SRGB_LINEAR_DIVISOR: f32 = 12.92;
const SRGB_OFFSET: f32 = 0.055;
const SRGB_GAMMA: f32 = 2.4;
const CONTRAST_OFFSET: f32 = 0.05;
/// WCAG 2 minimum contrast for lines and other graphics against their background.
const MINIMUM_GRAPHIC_CONTRAST: f32 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    pub canvas: Color32,
    pub card: Color32,
    pub card_border: Color32,
    pub separator: Color32,
    pub field: Color32,
    pub field_border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
}

impl Tokens {
    /// The "Pro" dark look: neutral greys with a blue accent.
    pub fn dark() -> Self {
        Self {
            dark: true,
            canvas: Color32::from_gray(40),
            card: Color32::from_gray(50),
            card_border: Color32::from_gray(30),
            separator: Color32::from_gray(30),
            field: Color32::from_gray(36),
            field_border: Color32::from_gray(74),
            hover: Color32::from_gray(66),
            pressed: Color32::from_gray(78),
            text: Color32::from_gray(222),
            text_dim: Color32::from_gray(178),
            text_faint: Color32::from_gray(128),
            accent: Color32::from_rgb(55, 142, 240),
            accent_hover: Color32::from_rgb(98, 166, 244),
            accent_text: Color32::WHITE,
            success: Color32::from_rgb(86, 190, 120),
            warning: Color32::from_rgb(232, 176, 70),
            danger: Color32::from_rgb(236, 91, 98),
        }
    }

    /// The light counterpart: same blue accent family and small radii.
    pub fn light() -> Self {
        Self {
            dark: false,
            canvas: Color32::from_gray(238),
            card: Color32::from_gray(252),
            card_border: Color32::from_gray(214),
            separator: Color32::from_gray(222),
            field: Color32::from_gray(244),
            field_border: Color32::from_gray(190),
            hover: Color32::from_gray(232),
            pressed: Color32::from_gray(218),
            text: Color32::from_gray(24),
            text_dim: Color32::from_gray(84),
            text_faint: Color32::from_gray(128),
            accent: Color32::from_rgb(30, 110, 220),
            accent_hover: Color32::from_rgb(62, 133, 232),
            accent_text: Color32::WHITE,
            success: Color32::from_rgb(34, 150, 80),
            warning: Color32::from_rgb(196, 124, 10),
            danger: Color32::from_rgb(208, 52, 62),
        }
    }

    /// `colour` as the accent, with a readable text colour and a hover shade derived from it.
    pub fn with_accent(self, colour: Color32) -> Self {
        let towards = if self.dark {
            Color32::WHITE
        } else {
            Color32::BLACK
        };
        Self {
            accent: colour,
            accent_hover: colour.lerp_to_gamma(towards, ACCENT_HOVER_MIX),
            accent_text: readable_on(colour),
            ..self
        }
    }

    /// The accent where it is drawn as a line or text on a card (focus ring, pending marker,
    /// drop line); the text colour when the accent would not stand out there.
    pub fn accent_foreground(&self) -> Color32 {
        let on_card = contrast(
            relative_luminance(self.accent),
            relative_luminance(self.card),
        );
        if on_card >= MINIMUM_GRAPHIC_CONTRAST {
            self.accent
        } else {
            self.text
        }
    }

    /// Text and symbols on a fill of the warning colour, which the user can choose freely.
    pub fn warning_text(&self) -> Color32 {
        readable_on(self.warning)
    }

    /// The colours the user changed in place of the built-in ones: the status colours in both
    /// themes, the base colours of this theme.
    pub fn with_colours(mut self, choices: &ColourChoices) -> Self {
        for colour in StatusColour::ALL {
            if let Some(chosen) = choices.status.get(colour) {
                *self.status_slot(colour) = colour_of(chosen);
            }
        }
        let base = *choices.base(self.dark);
        for colour in BaseColour::ALL {
            if let Some(chosen) = base.get(colour) {
                self.set_base(colour, colour_of(chosen));
            }
        }
        self
    }

    /// The colour shown for `colour` now.
    pub fn base(&self, colour: BaseColour) -> Color32 {
        match colour {
            BaseColour::Canvas => self.canvas,
            BaseColour::Card => self.card,
            BaseColour::CardBorder => self.card_border,
            BaseColour::Field => self.field,
            BaseColour::FieldBorder => self.field_border,
            BaseColour::Hover => self.hover,
            BaseColour::Pressed => self.pressed,
            BaseColour::Text => self.text,
            BaseColour::TextDim => self.text_dim,
            BaseColour::TextFaint => self.text_faint,
        }
    }

    /// The colour shown for `colour` now.
    pub fn status(&self, colour: StatusColour) -> Color32 {
        match colour {
            StatusColour::Success => self.success,
            StatusColour::Warning => self.warning,
            StatusColour::Danger => self.danger,
        }
    }

    fn status_slot(&mut self, colour: StatusColour) -> &mut Color32 {
        match colour {
            StatusColour::Success => &mut self.success,
            StatusColour::Warning => &mut self.warning,
            StatusColour::Danger => &mut self.danger,
        }
    }

    fn set_base(&mut self, colour: BaseColour, chosen: Color32) {
        let slot = match colour {
            BaseColour::Canvas => &mut self.canvas,
            BaseColour::Card => &mut self.card,
            // The lines between parts of a card share the card's border colour, so one choice
            // recolours both.
            BaseColour::CardBorder => {
                self.separator = chosen;
                &mut self.card_border
            }
            BaseColour::Field => &mut self.field,
            BaseColour::FieldBorder => &mut self.field_border,
            BaseColour::Hover => &mut self.hover,
            BaseColour::Pressed => &mut self.pressed,
            BaseColour::Text => &mut self.text,
            BaseColour::TextDim => &mut self.text_dim,
            BaseColour::TextFaint => &mut self.text_faint,
        };
        *slot = chosen;
    }

    pub fn for_mode(dark: bool) -> Self {
        if dark { Self::dark() } else { Self::light() }
    }

    /// The tokens of the last [`apply`]; the dark ones before any was made.
    pub fn get(ctx: &Context) -> Self {
        ctx.data(|data| data.get_temp(Id::unique(TOKENS_ID)))
            .unwrap_or_else(Self::dark)
    }
}

/// WCAG 2 relative luminance of `colour`, 0 (black) to 1 (white).
fn relative_luminance(colour: Color32) -> f32 {
    let linear = |channel: u8| {
        let value = f32::from(channel) / f32::from(u8::MAX);
        if value <= SRGB_LINEAR_LIMIT {
            value / SRGB_LINEAR_DIVISOR
        } else {
            ((value + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_GAMMA)
        }
    };
    let channels = [colour.r(), colour.g(), colour.b()];
    channels
        .iter()
        .zip(LUMINANCE_WEIGHTS)
        .map(|(channel, weight)| linear(*channel) * weight)
        .sum()
}

/// Black or white, whichever stands out more on `fill`.
fn readable_on(fill: Color32) -> Color32 {
    let luminance = relative_luminance(fill);
    let white_contrast = contrast(luminance, relative_luminance(Color32::WHITE));
    let black_contrast = contrast(luminance, relative_luminance(Color32::BLACK));
    if white_contrast >= black_contrast {
        Color32::WHITE
    } else {
        Color32::BLACK
    }
}

fn contrast(first: f32, second: f32) -> f32 {
    (first.max(second) + CONTRAST_OFFSET) / (first.min(second) + CONTRAST_OFFSET)
}

const TEXT_FONTS: [(&str, &[u8]); 4] = [
    (
        FONT_REGULAR,
        include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    ),
    (
        FONT_MEDIUM,
        include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    ),
    (
        FONT_SEMI_BOLD,
        include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    ),
    (
        FONT_MONOSPACE,
        include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    ),
];
const ICON_FONT: &[u8] = include_bytes!("../../assets/fonts/TablerIcons-subset.ttf");

fn embedded(name: &str, bytes: &'static [u8], fonts: &mut FontDefinitions) {
    fonts
        .font_data
        .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
}

/// The app's own fonts are the only fonts (eframe is built without the default ones), so every
/// glyph the UI shows must exist in Inter, JetBrains Mono or the symbol subset. Takes effect from
/// the next pass.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in TEXT_FONTS {
        embedded(name, bytes, &mut fonts);
    }
    embedded(FONT_ICONS, ICON_FONT, &mut fonts);
    let families = [
        (FontFamily::Proportional, FONT_REGULAR),
        (FontFamily::Monospace, FONT_MONOSPACE),
        (FontFamily::Name(FAMILY_MEDIUM.into()), FONT_MEDIUM),
        (FontFamily::Name(FAMILY_SEMI_BOLD.into()), FONT_SEMI_BOLD),
    ];
    // The symbols come last in every family, so any text can carry one (see `icons`).
    for (family, font) in families {
        fonts
            .families
            .insert(family, vec![font.to_owned(), FONT_ICONS.to_owned()]);
    }
    ctx.set_fonts(fonts);
}

fn widget_visuals(
    fill: Color32,
    stroke: Stroke,
    text: Color32,
    radius: CornerRadius,
) -> WidgetVisuals {
    WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: stroke,
        corner_radius: radius,
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    }
}

fn visuals(tokens: &Tokens) -> Visuals {
    let mut visuals = if tokens.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let small = CornerRadius::same(RADIUS_SMALL);
    let border = Stroke::new(1.0, tokens.field_border);
    let shadow = |offset: i8, blur: u8| Shadow {
        offset: [0, offset],
        blur,
        spread: 0,
        color: Color32::from_black_alpha(SHADOW_ALPHA),
    };

    // No override: it would win over `selection.stroke`, the text colour on the accent. Labels get
    // their colour from the non-interactive widget state instead.
    visuals.override_text_color = None;
    visuals.panel_fill = tokens.canvas;
    visuals.window_fill = tokens.card;
    visuals.window_stroke = Stroke::new(1.0, tokens.card_border);
    visuals.extreme_bg_color = tokens.field;
    visuals.faint_bg_color = tokens.card;
    visuals.hyperlink_color = tokens.accent;
    visuals.warn_fg_color = tokens.warning;
    visuals.error_fg_color = tokens.danger;
    visuals.selection.bg_fill = tokens.accent;
    visuals.selection.stroke = Stroke::new(1.0, tokens.accent_text);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_WINDOW);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MENU);
    visuals.window_shadow = shadow(WINDOW_SHADOW_OFFSET, WINDOW_SHADOW_BLUR);
    visuals.popup_shadow = shadow(POPUP_SHADOW_OFFSET, POPUP_SHADOW_BLUR);
    visuals.slider_trailing_fill = true;
    visuals.handle_shape = HandleShape::Circle;
    visuals.grid.striped = false;
    visuals.table.striped = false;
    visuals.indent_has_left_vline = false;
    visuals.widgets.noninteractive = widget_visuals(
        tokens.card,
        Stroke::new(1.0, tokens.separator),
        tokens.text,
        small,
    );
    // A resting button or drop-down on a card or dialog shared the card's fill and read as text;
    // the field fill and border set it off. Slider rails keep `bg_fill`.
    visuals.widgets.inactive = WidgetVisuals {
        weak_bg_fill: tokens.field,
        bg_stroke: border,
        ..widget_visuals(tokens.card, Stroke::NONE, tokens.text, small)
    };
    visuals.widgets.hovered = widget_visuals(tokens.hover, border, tokens.text, small);
    visuals.widgets.active = widget_visuals(tokens.pressed, border, tokens.text, small);
    visuals.widgets.open = widget_visuals(tokens.pressed, border, tokens.text, small);
    visuals
}

fn style(tokens: &Tokens) -> Style {
    let mut style = Style {
        visuals: visuals(tokens),
        ..Style::default()
    };
    style.text_styles = [
        (
            TextStyle::Small,
            FontId::new(SIZE_SMALL, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(SIZE_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(SIZE_BODY, FontFamily::Proportional),
        ),
        (
            TextStyle::Heading,
            FontId::new(SIZE_HEADING, FontFamily::Name(FAMILY_SEMI_BOLD.into())),
        ),
        (
            TextStyle::Monospace,
            FontId::new(SIZE_BODY, FontFamily::Monospace),
        ),
    ]
    .into();
    style.spacing.item_spacing = ITEM_SPACING;
    style.spacing.button_padding = BUTTON_PADDING;
    style.spacing.interact_size = INTERACT_SIZE;
    style.spacing.window_margin = Margin::same(WINDOW_MARGIN);
    style.spacing.menu_margin = Margin::same(MENU_MARGIN);
    style.spacing.tooltip_width = TOOLTIP_WIDTH;
    // egui's floating bars lay over the content and covered the end of drop-down entries.
    style.spacing.scroll = ScrollStyle::solid();
    // The handle then takes the text colour of its state; the card colour it took otherwise sat
    // on a bar of nearly the same shade.
    style.spacing.scroll.foreground_color = true;
    style
}

/// Applies the appearance: tokens, spacing and zoom. Writes the same style into both egui themes:
/// egui picks one from the OS appearance, so an OS light/dark switch would otherwise swap in
/// egui's default style.
pub fn apply(ctx: &Context, dark: bool, appearance: &Appearance) {
    let mut tokens = Tokens::for_mode(dark).with_colours(&appearance.colours);
    if let Some(accent) = appearance.accent {
        tokens = tokens.with_accent(colour_of(accent));
    }
    ctx.set_zoom_factor(appearance.zoom_factor());
    let style = Arc::new(style(&tokens));
    ctx.set_theme(ThemePreference::System);
    ctx.set_style_of(Theme::Light, Arc::clone(&style));
    ctx.set_style_of(Theme::Dark, style);
    ctx.data_mut(|data| {
        data.insert_temp(Id::unique(TOKENS_ID), tokens);
        data.insert_temp(Id::unique(LABELS_ID), appearance.labels);
    });
}

/// How labels are shown, as last applied; symbols and text before the first `apply`.
pub fn labels(ctx: &Context) -> LabelStyle {
    ctx.data(|data| data.get_temp(Id::unique(LABELS_ID)))
        .unwrap_or_default()
}

pub(crate) fn colour_of(Rgb([red, green, blue]): Rgb) -> Color32 {
    Color32::from_rgb(red, green, blue)
}

#[cfg(test)]
mod tests {
    use eframe::egui::{RawInput, ThemePreference};

    use super::*;
    use crate::text::{Language, Text, tr};

    /// Whether the font `bytes` alone draws `symbol`.
    fn draws(bytes: &'static [u8], symbol: char) -> bool {
        let mut fonts = FontDefinitions::empty();
        embedded("only", bytes, &mut fonts);
        fonts
            .families
            .insert(FontFamily::Proportional, vec!["only".to_owned()]);
        let ctx = Context::default();
        ctx.set_fonts(fonts);
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        ctx.fonts_mut(|all| all.has_glyph(&FontId::proportional(13.0), symbol))
    }

    /// The symbol font comes last in every family; a text font that also had one of the
    /// private-use codepoints would draw its own glyph instead. Inter has some in the same range.
    #[test]
    fn only_the_symbol_font_draws_the_symbols() {
        for symbol in crate::ui::icons::ALL {
            let code = u32::from(symbol);
            for (name, bytes) in TEXT_FONTS {
                assert!(!draws(bytes, symbol), "U+{code:04X} also in {name}");
            }
            assert!(
                draws(ICON_FONT, symbol),
                "U+{code:04X} missing in the subset"
            );
        }
    }

    /// Symbols the widgets draw themselves, outside the translated texts.
    const WIDGET_SYMBOLS: &str = "−+…·°|–";

    /// egui's floating scroll bars lay over the content; in a drop-down the bar covered the
    /// end of the source names.
    #[test]
    fn scroll_bars_take_their_own_space() {
        let ctx = Context::default();
        apply(&ctx, true, &Appearance::default());
        for theme in [Theme::Light, Theme::Dark] {
            assert!(!ctx.style_of(theme).spacing.scroll.floating, "{theme:?}");
        }
    }

    /// The bar's handle took the card colour (`bg_fill` of a resting widget) on a bar drawn in the
    /// field colour: the horizontal bar of the Inputs table was invisible.
    #[test]
    fn the_scroll_bar_handle_stands_out_from_its_bar_and_the_window() {
        for dark in [true, false] {
            let (ctx, _) = tokens_for(&Appearance::default(), dark);
            let style = ctx.global_style();
            let widgets = &style.visuals.widgets;
            for (state, visuals) in [
                ("resting", &widgets.inactive),
                ("hovered", &widgets.hovered),
                ("dragged", &widgets.active),
            ] {
                let handle = if style.spacing.scroll.foreground_color {
                    visuals.fg_stroke.color
                } else {
                    visuals.bg_fill
                };
                for (behind, name) in [
                    (style.visuals.extreme_bg_color, "bar"),
                    (style.visuals.window_fill, "window"),
                ] {
                    let ratio = contrast(relative_luminance(handle), relative_luminance(behind));
                    assert!(
                        ratio >= MINIMUM_GRAPHIC_CONTRAST,
                        "dark {dark}: {state} handle on the {name}: {ratio:.2}"
                    );
                }
            }
        }
    }

    #[test]
    fn theme_survives_os_light_dark_switch() {
        let ctx = Context::default();
        apply(&ctx, true, &Appearance::default());
        ctx.set_theme(ThemePreference::Light);
        let light = ctx.global_style();
        ctx.set_theme(ThemePreference::Dark);
        let dark = ctx.global_style();

        assert_eq!(light, dark);
        assert_eq!(dark.visuals.panel_fill, Tokens::dark().canvas);
        assert_eq!(Tokens::get(&ctx), Tokens::dark());
    }

    #[test]
    fn light_mode_uses_light_tokens_in_both_themes() {
        let ctx = Context::default();
        apply(&ctx, false, &Appearance::default());
        ctx.set_theme(ThemePreference::Dark);

        assert_eq!(
            ctx.global_style().visuals.panel_fill,
            Tokens::light().canvas
        );
        assert!(!ctx.global_style().visuals.dark_mode);
        assert_eq!(Tokens::get(&ctx), Tokens::light());
    }

    fn tokens_for(appearance: &Appearance, dark: bool) -> (Context, Tokens) {
        let ctx = Context::default();
        apply(&ctx, dark, appearance);
        let tokens = Tokens::get(&ctx);
        (ctx, tokens)
    }

    fn with_accent(rgb: [u8; 3]) -> Appearance {
        Appearance {
            accent: Some(Rgb(rgb)),
            ..Appearance::default()
        }
    }

    #[test]
    fn a_light_accent_gets_black_text() {
        for dark in [true, false] {
            let (_, tokens) = tokens_for(&with_accent([0xff, 0xd4, 0x00]), dark);
            assert_eq!(tokens.accent, Color32::from_rgb(0xff, 0xd4, 0x00));
            assert_eq!(tokens.accent_text, Color32::BLACK);
        }
    }

    /// egui's text override would win over the selection colour: selected tabs and entries
    /// were drawn in the normal text colour on the accent.
    #[test]
    fn selected_text_takes_the_accent_text_colour() {
        let (ctx, tokens) = tokens_for(&with_accent([0xff, 0xd4, 0x00]), true);
        let visuals = ctx.global_style().visuals.clone();
        assert_eq!(visuals.override_text_color, None);
        assert_eq!(visuals.text_color(), tokens.text);
        assert_eq!(visuals.selection.stroke.color, Color32::BLACK);
    }

    #[test]
    fn a_light_accent_is_no_foreground_on_a_light_card() {
        let (_, light) = tokens_for(&with_accent([0xff, 0xd4, 0x00]), false);
        assert_eq!(light.accent_foreground(), light.text);
        let (_, dark) = tokens_for(&with_accent([0xff, 0xd4, 0x00]), true);
        assert_eq!(dark.accent_foreground(), dark.accent);
    }

    #[test]
    fn a_dark_accent_gets_white_text() {
        let (_, tokens) = tokens_for(&with_accent([0x20, 0x20, 0x60]), false);
        assert_eq!(tokens.accent, Color32::from_rgb(0x20, 0x20, 0x60));
        assert_eq!(tokens.accent_text, Color32::WHITE);
        assert_ne!(tokens.accent_hover, tokens.accent);
    }

    /// Base colours can be changed per theme, not only the accent.
    #[test]
    fn a_chosen_base_colour_replaces_only_its_themes_colour() {
        let mut appearance = Appearance::default();
        appearance
            .colours
            .dark
            .set(BaseColour::Card, Some(Rgb([1, 2, 3])));
        let (_, dark) = tokens_for(&appearance, true);
        let (_, light) = tokens_for(&appearance, false);
        assert_eq!(dark.card, Color32::from_rgb(1, 2, 3));
        assert_eq!(light.card, Tokens::light().card);
    }

    #[test]
    fn a_chosen_status_colour_applies_to_both_themes() {
        let mut appearance = Appearance::default();
        appearance
            .colours
            .status
            .set(StatusColour::Danger, Some(Rgb([9, 8, 7])));
        for dark in [true, false] {
            let (_, tokens) = tokens_for(&appearance, dark);
            assert_eq!(tokens.danger, Color32::from_rgb(9, 8, 7));
        }
    }

    #[test]
    fn a_chosen_card_border_draws_the_separators_too() {
        let mut appearance = Appearance::default();
        appearance
            .colours
            .dark
            .set(BaseColour::CardBorder, Some(Rgb([5, 5, 5])));
        let (_, tokens) = tokens_for(&appearance, true);
        assert_eq!(tokens.separator, Color32::from_rgb(5, 5, 5));
    }

    #[test]
    fn no_accent_keeps_the_blue() {
        let (_, tokens) = tokens_for(&Appearance::default(), true);
        assert_eq!(tokens, Tokens::dark());
    }

    #[test]
    fn zoom_is_applied() {
        let zoomed = Appearance {
            zoom_percent: 130,
            ..Appearance::default()
        };
        let (ctx, _) = tokens_for(&zoomed, true);
        // egui takes a new zoom at the start of the next frame.
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();
        assert!((ctx.zoom_factor() - 1.3).abs() < 0.001);
    }

    #[test]
    fn every_ui_text_has_glyphs() {
        let ctx = Context::default();
        install_fonts(&ctx);
        // Fonts installed during a pass take effect in the next one.
        ctx.run_ui(RawInput::default(), |_| {})
            .textures_delta
            .clear();

        let families = [
            FontFamily::Proportional,
            FontFamily::Monospace,
            FontFamily::Name(FAMILY_MEDIUM.into()),
            FontFamily::Name(FAMILY_SEMI_BOLD.into()),
        ];
        let mut missing = Vec::new();
        ctx.fonts_mut(|fonts| {
            for family in families {
                let font = FontId::new(SIZE_BODY, family);
                for language in [Language::German, Language::English] {
                    for text in Text::ALL {
                        if !fonts.has_glyphs(&font, tr(language, text)) {
                            missing.push(format!("{text:?} {language:?}"));
                        }
                    }
                }
                if !fonts.has_glyphs(&font, WIDGET_SYMBOLS) {
                    missing.push(format!("widget symbols in {:?}", font.family));
                }
                let symbols: String = crate::ui::icons::ALL.iter().collect();
                if !fonts.has_glyphs(&font, &symbols) {
                    missing.push(format!("icon symbols in {:?}", font.family));
                }
            }
        });
        assert!(missing.is_empty(), "missing glyphs: {missing:?}");
    }
}
