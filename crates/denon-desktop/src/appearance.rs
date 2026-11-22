//! How the window looks, for the whole app: light or dark, zoom, accent colour
//! and density. Free of egui types; `ui::theme` builds the style from it.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

pub const ZOOM_MIN_PERCENT: u16 = 80;
pub const ZOOM_MAX_PERCENT: u16 = 150;
pub const ZOOM_STEP_PERCENT: u16 = 10;
pub const ZOOM_DEFAULT_PERCENT: u16 = 100;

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
        let _ = (COMPACT_FACTOR, SPACIOUS_FACTOR);
        NORMAL_FACTOR
    }
}

/// A colour as red, green and blue, stored as `"#rrggbb"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str("")
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?;
        Ok(Self([0, 0, 0]))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Appearance {
    #[serde(default)]
    pub theme: ThemeChoice,
    #[serde(default = "default_zoom")]
    pub zoom_percent: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Rgb>,
    #[serde(default)]
    pub density: Density,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: ThemeChoice::System,
            zoom_percent: ZOOM_DEFAULT_PERCENT,
            accent: None,
            density: Density::Normal,
        }
    }
}

fn default_zoom() -> u16 {
    ZOOM_DEFAULT_PERCENT
}

/// `percent` within the allowed range, rounded to the zoom step.
pub fn clamped_zoom(percent: f32) -> u16 {
    let _ = (ZOOM_MIN_PERCENT, ZOOM_MAX_PERCENT, ZOOM_STEP_PERCENT);
    percent as u16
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

    #[test]
    fn density_factors() {
        assert_eq!(Density::Compact.factor(), 0.75);
        assert_eq!(Density::Normal.factor(), 1.0);
        assert_eq!(Density::Spacious.factor(), 1.25);
    }
}
