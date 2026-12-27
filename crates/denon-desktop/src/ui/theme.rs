//! Colour tokens, fonts and the egui style derived from them. Widgets read colours only from
//! [`Tokens`], so a theme change reaches every custom widget.

use std::sync::Arc;

use crate::appearance::{
    Appearance, BaseColour, ColourChoices, DashboardLayout, LabelStyle, Rgb, StatusColour,
};
use crate::colour::{Hsv, hsv_of, rgb_of};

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
pub(super) const FAMILY_SEMI_BOLD: &str = FONT_SEMI_BOLD;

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
/// egui measures a new popup within this height or the window's, whichever is less. Its own 400
/// points cut off a long drop-down in a window with room for all of it.
const POPUP_HEIGHT_LIMIT: f32 = 2000.0;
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
/// The same for text.
const MINIMUM_TEXT_CONTRAST: f32 = 4.5;
/// How finely the shades of a cover's colour are tried.
const SHADE_STEPS: u8 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tokens {
    pub dark: bool,
    layout: DashboardLayout,
    /// Cards stand on the canvas without a frame of their own.
    pub flat_cards: bool,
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
            layout: DashboardLayout::Classic,
            flat_cards: false,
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
            layout: DashboardLayout::Classic,
            flat_cards: false,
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

    /// The calmer greys under the player header; the status colours stay.
    fn player_header(dark: bool) -> Self {
        let greys = if dark {
            Self {
                canvas: Color32::from_rgb(26, 27, 30),
                card: Color32::from_rgb(34, 36, 39),
                card_border: Color32::from_rgb(52, 55, 60),
                separator: Color32::from_rgb(52, 55, 60),
                field: Color32::from_rgb(42, 44, 48),
                field_border: Color32::from_rgb(69, 72, 78),
                hover: Color32::from_rgb(56, 59, 65),
                pressed: Color32::from_rgb(68, 71, 78),
                text: Color32::from_rgb(236, 237, 239),
                text_dim: Color32::from_rgb(166, 170, 178),
                text_faint: Color32::from_rgb(136, 141, 150),
                ..Self::dark()
            }
        } else {
            Self {
                canvas: Color32::from_rgb(244, 244, 245),
                card: Color32::WHITE,
                field: Color32::WHITE,
                field_border: Color32::from_rgb(198, 201, 206),
                text_dim: Color32::from_rgb(91, 96, 104),
                ..Self::light()
            }
        };
        Self {
            layout: DashboardLayout::PlayerHeader,
            flat_cards: true,
            ..greys
        }
    }

    /// The colours of a theme and a layout before the user changes any.
    pub fn built_in(layout: DashboardLayout, dark: bool) -> Self {
        match layout {
            DashboardLayout::Classic => Self::for_mode(dark),
            DashboardLayout::PlayerHeader => Self::player_header(dark),
        }
    }

    /// The colours the settings ask for, whatever a cover adds.
    pub fn of_settings(appearance: &Appearance, dark: bool) -> Self {
        let tokens = Self::built_in(appearance.layout, dark).with_colours(&appearance.colours);
        match appearance.accent {
            Some(accent) => tokens.with_accent(colour_of(accent)),
            None => tokens,
        }
    }

    /// The colour of a cover as the accent, in the shade nearest to it that reads as text on the
    /// canvas and on a card. The accent stays as it is where one of the two is so light and the
    /// other so dark that no shade reads on both.
    pub fn with_cover_accent(self, cover: Rgb) -> Self {
        match readable_shade(cover, &[self.canvas, self.card]) {
            Some(shade) => self.with_accent(shade),
            None => self,
        }
    }

    /// The rail of a slider or progress bar where nothing fills it. The header layout's fields
    /// have the shade of its strip, where a rail in it could not be seen.
    pub fn rail(&self) -> Color32 {
        match self.layout {
            DashboardLayout::Classic => self.field,
            DashboardLayout::PlayerHeader => self.field_border,
        }
    }

    /// What fills the volume's rail while the zone is muted.
    pub fn muted_fill(&self) -> Color32 {
        match self.layout {
            DashboardLayout::Classic => self.field_border,
            DashboardLayout::PlayerHeader => self.text_faint,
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
        let stands_out =
            |behind: Color32| contrast_between(self.accent, behind) >= MINIMUM_GRAPHIC_CONTRAST;
        let on_canvas = !self.flat_cards || stands_out(self.canvas);
        if stands_out(self.card) && on_canvas {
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
            // A card or border colour of the user's own shows only on cards with a frame.
            BaseColour::Card => {
                self.flat_cards = false;
                &mut self.card
            }
            // The lines between parts of a card share the card's border colour, so one choice
            // recolours both.
            BaseColour::CardBorder => {
                self.separator = chosen;
                self.flat_cards = false;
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

/// The shade of `colour` nearest to it that reads as text on all of `behind`: lighter up to
/// white or darker down to black, in its own hue.
fn readable_shade(colour: Rgb, behind: &[Color32]) -> Option<Color32> {
    let hsv = hsv_of(colour);
    let shades = (0..=SHADE_STEPS).flat_map(|step| {
        let share = f32::from(step) / f32::from(SHADE_STEPS);
        [lighter(hsv, share), darker(hsv, share)]
    });
    shades.map(|shade| colour_of(rgb_of(shade))).find(|shade| {
        behind
            .iter()
            .all(|colour| contrast_between(*shade, *colour) >= MINIMUM_TEXT_CONTRAST)
    })
}

/// `share` of the way to white: full brightness first, as a paler colour looks washed out.
fn lighter(hsv: Hsv, share: f32) -> Hsv {
    let brighter = (2.0 * share).min(1.0);
    let paler = (2.0 * share - 1.0).max(0.0);
    Hsv {
        value: hsv.value + (1.0 - hsv.value) * brighter,
        saturation: hsv.saturation * (1.0 - paler),
        ..hsv
    }
}

/// `share` of the way to black.
fn darker(hsv: Hsv, share: f32) -> Hsv {
    Hsv {
        value: hsv.value * (1.0 - share),
        ..hsv
    }
}

pub(super) fn contrast_between(first: Color32, second: Color32) -> f32 {
    contrast(relative_luminance(first), relative_luminance(second))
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
    style.spacing.default_area_size.y = POPUP_HEIGHT_LIMIT;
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
    apply_with_cover(ctx, dark, appearance, None);
}

/// [`apply`] with the accent in the colour of `cover`, if there is one.
pub fn apply_with_cover(ctx: &Context, dark: bool, appearance: &Appearance, cover: Option<Rgb>) {
    let settings = Tokens::of_settings(appearance, dark);
    let tokens = cover.map_or(settings, |cover| settings.with_cover_accent(cover));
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
        let layouts = [Appearance::classic(), Appearance::default()];
        for (looks, dark) in layouts
            .iter()
            .flat_map(|looks| [(looks, true), (looks, false)])
        {
            let (ctx, _) = tokens_for(looks, dark);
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
        apply(&ctx, true, &Appearance::classic());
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
        apply(&ctx, false, &Appearance::classic());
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
        let mut appearance = Appearance::classic();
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

    fn header(change: impl FnOnce(&mut Appearance)) -> Appearance {
        let mut appearance = Appearance {
            layout: DashboardLayout::PlayerHeader,
            ..Appearance::default()
        };
        change(&mut appearance);
        appearance
    }

    fn with_cover(appearance: &Appearance, dark: bool, cover: Rgb) -> Tokens {
        let ctx = Context::default();
        apply_with_cover(&ctx, dark, appearance, Some(cover));
        Tokens::get(&ctx)
    }

    const HUE_STEP: usize = 15;

    fn covers() -> Vec<Rgb> {
        let shades = [(1.0, 1.0), (0.5, 1.0), (1.0, 0.3), (0.3, 0.5)];
        let hues = (0..360).step_by(HUE_STEP).map(|hue| hue as f32);
        hues.flat_map(|hue| {
            shades.map(|(saturation, value)| {
                rgb_of(Hsv {
                    hue,
                    saturation,
                    value,
                })
            })
        })
        .chain([Rgb([0, 0, 0]), Rgb([255, 255, 255])])
        .collect()
    }

    /// The accent stands on the strip and on the canvas, also where the user chose those.
    #[test]
    fn every_covers_accent_reads_on_the_strip_and_the_canvas() {
        let own_colours = header(|looks| {
            looks.colours.dark.canvas = Some(Rgb([70, 20, 20]));
            looks.colours.dark.card = Some(Rgb([20, 20, 80]));
            looks.colours.light.canvas = Some(Rgb([255, 240, 200]));
            looks.colours.light.card = Some(Rgb([210, 230, 210]));
        });
        for appearance in [header(|_| {}), own_colours] {
            for dark in [true, false] {
                for cover in covers() {
                    let tokens = with_cover(&appearance, dark, cover);
                    for behind in [tokens.canvas, tokens.card] {
                        let ratio = contrast_between(tokens.accent, behind);
                        assert!(ratio >= 4.5, "{cover:?} dark {dark}: {ratio:.2}");
                    }
                    let on_accent = contrast_between(tokens.accent_text, tokens.accent);
                    assert!(on_accent >= 4.5, "{cover:?} dark {dark}: {on_accent:.2}");
                }
            }
        }
    }

    #[test]
    fn a_covers_accent_keeps_its_hue_and_changes_no_more_than_needed() {
        let readable = Rgb([228, 114, 88]);
        assert_eq!(
            with_cover(&header(|_| {}), true, readable).accent,
            colour_of(readable)
        );
        let blue = Rgb([10, 20, 120]);
        let accent = with_cover(&header(|_| {}), true, blue).accent;
        let hue = hsv_of(Rgb([accent.r(), accent.g(), accent.b()])).hue;
        assert!((hue - hsv_of(blue).hue).abs() < 2.0, "{accent:?}");
    }

    /// No shade reads both on a dark grey canvas and on a white card.
    #[test]
    fn a_cover_no_shade_of_which_is_readable_leaves_the_accent_alone() {
        let appearance = header(|looks| {
            looks.accent = Some(Rgb([9, 9, 9]));
            looks.colours.dark.canvas = Some(Rgb([40, 40, 40]));
            looks.colours.dark.card = Some(Rgb([255, 255, 255]));
        });
        let tokens = with_cover(&appearance, true, Rgb([200, 0, 0]));
        assert_eq!(tokens.accent, Color32::from_rgb(9, 9, 9));
    }

    #[test]
    fn the_header_layout_has_its_own_greys_and_the_same_status_colours() {
        for dark in [true, false] {
            let classic = Tokens::built_in(DashboardLayout::Classic, dark);
            assert_eq!(classic, Tokens::for_mode(dark));
            let (_, tokens) = tokens_for(&header(|_| {}), dark);
            assert_ne!(tokens.canvas, classic.canvas);
            assert_eq!(tokens.accent, classic.accent);
            assert_eq!(
                StatusColour::ALL.map(|colour| tokens.status(colour)),
                StatusColour::ALL.map(|colour| classic.status(colour))
            );
        }
    }

    #[test]
    fn a_chosen_colour_wins_over_the_header_layouts_grey() {
        let chosen = header(|looks| looks.colours.dark.canvas = Some(Rgb([1, 2, 3])));
        let (_, tokens) = tokens_for(&chosen, true);
        assert_eq!(tokens.canvas, Color32::from_rgb(1, 2, 3));
        assert!(tokens.flat_cards);
    }

    /// On a card without a frame a chosen card or border colour could not be seen.
    #[test]
    fn a_chosen_card_colour_brings_the_cards_frame_back() {
        let own = Some(Rgb([1, 2, 3]));
        let flat = |change: fn(&mut Appearance, Option<Rgb>)| {
            let appearance = header(|looks| change(looks, own));
            [true, false].map(|dark| Tokens::of_settings(&appearance, dark).flat_cards)
        };
        assert_eq!(flat(|_, _| {}), [true, true]);
        assert_eq!(
            flat(|looks, own| looks.colours.dark.card = own),
            [false, true]
        );
        assert_eq!(
            flat(|looks, own| looks.colours.light.card_border = own),
            [true, false]
        );
        assert!(!Tokens::dark().flat_cards);
    }

    /// The rail was white on the white strip.
    #[test]
    fn a_rail_stands_out_from_the_strip_the_canvas_and_its_fill() {
        const VISIBLE: f32 = 1.5;
        for dark in [true, false] {
            let tokens = Tokens::built_in(DashboardLayout::PlayerHeader, dark);
            for other in [tokens.card, tokens.canvas, tokens.muted_fill()] {
                let ratio = contrast_between(tokens.rail(), other);
                assert!(ratio >= VISIBLE, "dark {dark}: {ratio:.2}");
            }
            let classic = Tokens::for_mode(dark);
            assert_eq!(classic.rail(), classic.field);
            assert_eq!(classic.muted_fill(), classic.field_border);
        }
    }

    /// Lines in the accent also stand on the canvas where the cards have no fill.
    #[test]
    fn an_accent_lost_on_the_canvas_is_no_foreground_on_flat_cards() {
        let appearance = header(|looks| {
            looks.accent = Some(Rgb([120, 120, 120]));
            looks.colours.dark.canvas = Some(Rgb([110, 110, 110]));
        });
        let tokens = Tokens::of_settings(&appearance, true);
        assert_eq!(tokens.accent_foreground(), tokens.text);
    }

    #[test]
    fn no_accent_keeps_the_blue() {
        let (_, tokens) = tokens_for(&Appearance::classic(), true);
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
