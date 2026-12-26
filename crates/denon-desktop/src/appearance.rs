//! How the window looks, for the whole app: light or dark, zoom and accent
//! colour. Free of egui types; `ui::theme` builds the style from it.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const ZOOM_MIN_PERCENT: u16 = 80;
pub const ZOOM_MAX_PERCENT: u16 = 150;
pub const ZOOM_STEP_PERCENT: u16 = 10;
pub const ZOOM_DEFAULT_PERCENT: u16 = 100;

pub(crate) const COLOUR_PREFIX: &str = "#";
const COLOUR_DIGITS: usize = 6;

const PERCENT: f32 = 100.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Follows the operating system's setting, as before the choice existed.
    #[default]
    System,
    Light,
    Dark,
}

/// How the dashboard labels its buttons, tabs and rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabelStyle {
    /// A symbol before each label; the header shows symbols only.
    #[default]
    SymbolsAndText,
    /// Words only, as before the symbols existed.
    Text,
}

impl LabelStyle {
    pub fn shows_symbols(self) -> bool {
        self != Self::Text
    }
}

/// How the app writes a volume: as decibels, or on the receiver's own 0–98 scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VolumeScale {
    #[default]
    Decibels,
    Absolute,
}

/// How the dashboard is built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DashboardLayout {
    Classic,
    /// What plays, its buttons and the main zone's volume in a strip above the tabs, the cards
    /// without frames.
    #[default]
    PlayerHeader,
}

/// A colour as red, green and blue, stored as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let digits = text.strip_prefix(COLOUR_PREFIX)?;
        if digits.len() != COLOUR_DIGITS || !digits.is_ascii() {
            return None;
        }
        let channel = |index: usize| u8::from_str_radix(&digits[index * 2..index * 2 + 2], 16).ok();
        Some(Self([channel(0)?, channel(1)?, channel(2)?]))
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&crate::colour::hex_of(*self))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Rgb::parse(&text).ok_or_else(|| serde::de::Error::custom(format!("not a colour: {text}")))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default, deserialize_with = "lenient")]
    pub layout: DashboardLayout,
    #[serde(default, deserialize_with = "lenient")]
    pub theme: ThemeChoice,
    #[serde(default = "default_zoom", deserialize_with = "lenient_zoom")]
    pub zoom_percent: u16,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent: Option<Rgb>,
    /// The user's own choice whether the cover sets the accent; read it with
    /// [`Appearance::takes_accent_from_cover`].
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent_from_cover: Option<bool>,
    /// A tab with all its cards in the left column spreads them over two when there is room.
    #[serde(default = "spread_by_default", deserialize_with = "lenient_spread")]
    pub auto_columns: bool,
    /// A window wide enough shows a tab's cards in three columns; only together with
    /// `auto_columns`.
    #[serde(default, deserialize_with = "lenient")]
    pub third_column: bool,
    /// The theme colours the user changed.
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "ColourChoices::is_empty"
    )]
    pub colours: ColourChoices,
    #[serde(default, deserialize_with = "lenient")]
    pub labels: LabelStyle,
    #[serde(default, deserialize_with = "lenient")]
    pub volume_scale: VolumeScale,
    /// Settings that do not apply right now are shown greyed out instead of left out.
    #[serde(default, deserialize_with = "lenient")]
    pub show_unavailable: bool,
}

/// A colour of the light or dark theme the user can change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseColour {
    Canvas,
    Card,
    CardBorder,
    Field,
    FieldBorder,
    Hover,
    Pressed,
    Text,
    TextDim,
    TextFaint,
}

impl BaseColour {
    pub const ALL: [Self; 10] = [
        Self::Canvas,
        Self::Card,
        Self::CardBorder,
        Self::Field,
        Self::FieldBorder,
        Self::Hover,
        Self::Pressed,
        Self::Text,
        Self::TextDim,
        Self::TextFaint,
    ];
}

/// A status colour, the same in both themes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusColour {
    Success,
    Warning,
    Danger,
}

impl StatusColour {
    pub const ALL: [Self; 3] = [Self::Success, Self::Warning, Self::Danger];
}

/// The base colours chosen for one theme; `None` keeps the built-in colour. Like every settings
/// table, each entry loads on its own: an unreadable one costs none of the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BaseColours {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub canvas: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub card: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub card_border: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub field: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub field_border: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub hover: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub pressed: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub text: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub text_dim: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub text_faint: Option<Rgb>,
}

impl BaseColours {
    pub fn get(&self, colour: BaseColour) -> Option<Rgb> {
        *self.slot(colour)
    }

    pub fn set(&mut self, colour: BaseColour, chosen: Option<Rgb>) {
        *self.slot_mut(colour) = chosen;
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn slot(&self, colour: BaseColour) -> &Option<Rgb> {
        match colour {
            BaseColour::Canvas => &self.canvas,
            BaseColour::Card => &self.card,
            BaseColour::CardBorder => &self.card_border,
            BaseColour::Field => &self.field,
            BaseColour::FieldBorder => &self.field_border,
            BaseColour::Hover => &self.hover,
            BaseColour::Pressed => &self.pressed,
            BaseColour::Text => &self.text,
            BaseColour::TextDim => &self.text_dim,
            BaseColour::TextFaint => &self.text_faint,
        }
    }

    fn slot_mut(&mut self, colour: BaseColour) -> &mut Option<Rgb> {
        match colour {
            BaseColour::Canvas => &mut self.canvas,
            BaseColour::Card => &mut self.card,
            BaseColour::CardBorder => &mut self.card_border,
            BaseColour::Field => &mut self.field,
            BaseColour::FieldBorder => &mut self.field_border,
            BaseColour::Hover => &mut self.hover,
            BaseColour::Pressed => &mut self.pressed,
            BaseColour::Text => &mut self.text,
            BaseColour::TextDim => &mut self.text_dim,
            BaseColour::TextFaint => &mut self.text_faint,
        }
    }
}

/// The status colours chosen; `None` keeps the built-in colour of each theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusColours {
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub success: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub warning: Option<Rgb>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub danger: Option<Rgb>,
}

impl StatusColours {
    pub fn get(&self, colour: StatusColour) -> Option<Rgb> {
        match colour {
            StatusColour::Success => self.success,
            StatusColour::Warning => self.warning,
            StatusColour::Danger => self.danger,
        }
    }

    pub fn set(&mut self, colour: StatusColour, chosen: Option<Rgb>) {
        let slot = match colour {
            StatusColour::Success => &mut self.success,
            StatusColour::Warning => &mut self.warning,
            StatusColour::Danger => &mut self.danger,
        };
        *slot = chosen;
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Every colour the user changed apart from the accent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColourChoices {
    #[serde(
        deserialize_with = "lenient",
        skip_serializing_if = "StatusColours::is_empty"
    )]
    pub status: StatusColours,
    #[serde(
        deserialize_with = "lenient",
        skip_serializing_if = "BaseColours::is_empty"
    )]
    pub light: BaseColours,
    #[serde(
        deserialize_with = "lenient",
        skip_serializing_if = "BaseColours::is_empty"
    )]
    pub dark: BaseColours,
}

impl ColourChoices {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The base colours of the light or the dark theme.
    pub fn base(&self, dark: bool) -> &BaseColours {
        if dark { &self.dark } else { &self.light }
    }
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            layout: DashboardLayout::default(),
            theme: ThemeChoice::System,
            zoom_percent: ZOOM_DEFAULT_PERCENT,
            accent: None,
            accent_from_cover: None,
            auto_columns: spread_by_default(),
            third_column: false,
            colours: ColourChoices::default(),
            labels: LabelStyle::default(),
            volume_scale: VolumeScale::default(),
            show_unavailable: false,
        }
    }
}

/// `factor` (1.0 = 100 %) as a percentage.
pub fn percent_of(factor: f32) -> f32 {
    factor * PERCENT
}

impl Appearance {
    /// The built-in looks in the classic layout, whose colours most tests name.
    #[cfg(test)]
    pub(crate) fn classic() -> Self {
        Self {
            layout: DashboardLayout::Classic,
            ..Self::default()
        }
    }

    pub fn has_player_header(&self) -> bool {
        self.layout == DashboardLayout::PlayerHeader
    }

    /// The user's choice whether the cover sets the accent, in effect with the player header only:
    /// see [`Appearance::shows_cover_accent`]. Until the user decides it, an accent of their own wins.
    pub fn takes_accent_from_cover(&self) -> bool {
        self.accent_from_cover.unwrap_or(self.accent.is_none())
    }

    /// Whether the cover sets the accent on screen: only a layout with the cover on every tab
    /// explains the colour.
    pub fn shows_cover_accent(&self) -> bool {
        self.has_player_header() && self.takes_accent_from_cover()
    }

    /// Sets the accent, `None` for the built-in one, and leaves the cover's colour undecided
    /// again: a colour just picked shows at once, one just taken back makes room for the cover's.
    pub fn choose_accent(&mut self, chosen: Option<Rgb>) {
        self.accent = chosen;
        self.accent_from_cover = None;
    }

    pub fn allows_third_column(&self) -> bool {
        self.auto_columns && self.third_column
    }

    /// The zoom as a factor (1.0 = 100 %).
    pub fn zoom_factor(&self) -> f32 {
        f32::from(self.zoom_percent) / PERCENT
    }
}

fn spread_by_default() -> bool {
    true
}

fn lenient_spread<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    Ok(bool::deserialize(value).unwrap_or_else(|_| spread_by_default()))
}

fn default_zoom() -> u16 {
    ZOOM_DEFAULT_PERCENT
}

/// A value this version cannot read falls back to its default; the rest of the file stays.
pub fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(
    deserializer: D,
) -> Result<T, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    Ok(T::deserialize(value).unwrap_or_default())
}

fn lenient_zoom<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u16, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    let percent = f32::deserialize(value).unwrap_or(f32::from(ZOOM_DEFAULT_PERCENT));
    Ok(clamped_zoom(percent))
}

/// `percent` within the allowed range, rounded to the zoom step.
pub fn clamped_zoom(percent: f32) -> u16 {
    if !percent.is_finite() {
        return ZOOM_DEFAULT_PERCENT;
    }
    let step = f32::from(ZOOM_STEP_PERCENT);
    let rounded = (percent / step).round() * step;
    let clamped = rounded.clamp(f32::from(ZOOM_MIN_PERCENT), f32::from(ZOOM_MAX_PERCENT));
    // Within 80..=150 after the clamp, so the conversion is exact.
    clamped as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_is_clamped_and_rounded() {
        assert_eq!(clamped_zoom(77.0), 80);
        assert_eq!(clamped_zoom(156.0), 150);
        assert_eq!(clamped_zoom(114.0), 110);
        assert_eq!(clamped_zoom(115.0), 120);
        assert_eq!(clamped_zoom(100.0), 100);
    }

    const RED: Rgb = Rgb([255, 0, 0]);

    #[test]
    fn the_covers_colour_is_used_until_an_accent_is_chosen() {
        let mut looks = Appearance::default();
        assert!(looks.takes_accent_from_cover());
        looks.accent = Some(RED);
        assert!(!looks.takes_accent_from_cover());
        looks.accent_from_cover = Some(true);
        assert!(looks.takes_accent_from_cover());
        looks.accent = None;
        looks.accent_from_cover = Some(false);
        assert!(!looks.takes_accent_from_cover());
    }

    #[test]
    fn the_classic_layout_never_shows_the_covers_colour() {
        for decided in [None, Some(true)] {
            let mut looks = Appearance {
                accent_from_cover: decided,
                ..Appearance::classic()
            };
            assert!(!looks.shows_cover_accent(), "{decided:?}");
            looks.layout = DashboardLayout::PlayerHeader;
            assert!(looks.shows_cover_accent(), "{decided:?}");
            looks.accent_from_cover = Some(false);
            assert!(!looks.shows_cover_accent());
        }
    }

    /// With the cover's colour on, a picked accent would have changed nothing on screen.
    #[test]
    fn a_picked_accent_shows_at_once_and_its_reset_brings_the_cover_back() {
        for decided in [None, Some(true), Some(false)] {
            let mut looks = Appearance {
                accent_from_cover: decided,
                ..Appearance::default()
            };
            looks.choose_accent(Some(RED));
            assert_eq!(looks.accent, Some(RED), "{decided:?}");
            assert!(!looks.takes_accent_from_cover(), "{decided:?}");
            looks.accent_from_cover = decided;
            looks.choose_accent(None);
            assert_eq!(looks.accent, None, "{decided:?}");
            assert!(looks.takes_accent_from_cover(), "{decided:?}");
        }
    }

    /// A hand-edited `nan` made the zoom 0 and the window crash at every start.
    #[test]
    fn a_non_finite_zoom_is_the_default() {
        assert_eq!(clamped_zoom(f32::NAN), ZOOM_DEFAULT_PERCENT);
        assert_eq!(clamped_zoom(f32::INFINITY), ZOOM_DEFAULT_PERCENT);
    }
}
