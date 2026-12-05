//! How the window looks, for the whole app: light or dark, zoom, accent colour
//! and density. Free of egui types; `ui::theme` builds the style from it.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const ZOOM_MIN_PERCENT: u16 = 80;
pub const ZOOM_MAX_PERCENT: u16 = 150;
pub const ZOOM_STEP_PERCENT: u16 = 10;
pub const ZOOM_DEFAULT_PERCENT: u16 = 100;

pub(crate) const COLOUR_PREFIX: &str = "#";
const COLOUR_DIGITS: usize = 6;

const PERCENT: f32 = 100.0;

const COMPACT_FACTOR: f32 = 0.75;
const NORMAL_FACTOR: f32 = 1.0;
const SPACIOUS_FACTOR: f32 = 1.25;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    /// Follows the Windows setting, as before the choice existed.
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    Compact,
    #[default]
    Normal,
    Spacious,
}

impl Density {
    /// What spacing is multiplied by; font sizes stay, zoom is for size.
    pub fn factor(self) -> f32 {
        match self {
            Self::Compact => COMPACT_FACTOR,
            Self::Normal => NORMAL_FACTOR,
            Self::Spacious => SPACIOUS_FACTOR,
        }
    }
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
    pub theme: ThemeChoice,
    #[serde(default = "default_zoom", deserialize_with = "lenient_zoom")]
    pub zoom_percent: u16,
    #[serde(
        default,
        deserialize_with = "lenient",
        skip_serializing_if = "Option::is_none"
    )]
    pub accent: Option<Rgb>,
    #[serde(default, deserialize_with = "lenient")]
    pub density: Density,
    /// A tab with all its cards in the left column spreads them over two when there is room.
    #[serde(default = "spread_by_default", deserialize_with = "lenient_spread")]
    pub auto_columns: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            zoom_percent: ZOOM_DEFAULT_PERCENT,
            accent: None,
            density: Density::Normal,
            auto_columns: spread_by_default(),
        }
    }
}

/// `factor` (1.0 = 100 %) as a percentage.
pub fn percent_of(factor: f32) -> f32 {
    factor * PERCENT
}

impl Appearance {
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

    /// A hand-edited `nan` made the zoom 0 and the window crash at every start.
    #[test]
    fn a_non_finite_zoom_is_the_default() {
        assert_eq!(clamped_zoom(f32::NAN), ZOOM_DEFAULT_PERCENT);
        assert_eq!(clamped_zoom(f32::INFINITY), ZOOM_DEFAULT_PERCENT);
    }

    #[test]
    fn density_factors() {
        assert_eq!(Density::Compact.factor(), 0.75);
        assert_eq!(Density::Normal.factor(), 1.0);
        assert_eq!(Density::Spacious.factor(), 1.25);
    }
}
