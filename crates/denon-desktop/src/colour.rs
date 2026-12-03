//! Colour maths for the accent colour wheel: kept free of egui so it can be tested on its own.

use crate::appearance::{COLOUR_PREFIX, Rgb};

/// Hue in degrees (0..360), saturation and value 0..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

const FULL_TURN: f32 = 360.0;
/// The hue circle in six sectors of 60 degrees, red at 0, green at 2, blue at 4.
const SECTOR: f32 = 60.0;
const SECTORS: f32 = 6.0;
const GREEN_SECTOR: f32 = 2.0;
const BLUE_SECTOR: f32 = 4.0;
/// Where each channel's ramp starts on the sector scale (the usual HSV-to-RGB formula).
const RED_OFFSET: f32 = 5.0;
const GREEN_OFFSET: f32 = 3.0;
const BLUE_OFFSET: f32 = 1.0;
const CHANNEL_MAX: f32 = 255.0;

pub fn hsv_of(rgb: Rgb) -> Hsv {
    let [red, green, blue] = rgb.0.map(|channel| f32::from(channel) / CHANNEL_MAX);
    let max = red.max(green).max(blue);
    let spread = max - red.min(green).min(blue);
    let sector = if spread == 0.0 {
        0.0
    } else if max == red {
        ((green - blue) / spread).rem_euclid(SECTORS)
    } else if max == green {
        (blue - red) / spread + GREEN_SECTOR
    } else {
        (red - green) / spread + BLUE_SECTOR
    };
    let saturation = if max == 0.0 { 0.0 } else { spread / max };
    Hsv {
        hue: sector * SECTOR,
        saturation,
        value: max,
    }
}

pub fn rgb_of(hsv: Hsv) -> Rgb {
    let channel = |offset: f32| {
        let position = (offset + hsv.hue.rem_euclid(FULL_TURN) / SECTOR) % SECTORS;
        let ramp = position.min(BLUE_SECTOR - position).clamp(0.0, 1.0);
        let level = hsv.value - hsv.value * hsv.saturation * ramp;
        (level * CHANNEL_MAX).round() as u8
    };
    Rgb([
        channel(RED_OFFSET),
        channel(GREEN_OFFSET),
        channel(BLUE_OFFSET),
    ])
}

/// `x`, `y` relative to the wheel's centre in units of its radius, y pointing down; returns
/// (hue, saturation) with the hue measured from the right towards the bottom. A point outside
/// the disc counts as its edge.
pub fn wheel_pick(x: f32, y: f32) -> (f32, f32) {
    let hue = y.atan2(x).to_degrees().rem_euclid(FULL_TURN);
    (hue, x.hypot(y).min(1.0))
}

/// The point of (hue, saturation) on the wheel, in units of its radius.
pub fn wheel_point(hue: f32, saturation: f32) -> (f32, f32) {
    let angle = hue.to_radians();
    (angle.cos() * saturation, angle.sin() * saturation)
}

/// `#rrggbb` or `rrggbb`, any case, surrounding spaces ignored.
pub fn parse_hex(text: &str) -> Option<Rgb> {
    let text = text.trim();
    let digits = text.strip_prefix(COLOUR_PREFIX).unwrap_or(text);
    Rgb::parse(&format!("{COLOUR_PREFIX}{digits}"))
}

pub fn hex_of(rgb: Rgb) -> String {
    let [red, green, blue] = rgb.0;
    format!("{COLOUR_PREFIX}{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOLERANCE: f32 = 0.01;

    fn close(left: f32, right: f32) -> bool {
        (left - right).abs() < TOLERANCE
    }

    fn rgb(text: &str) -> Rgb {
        parse_hex(text).expect("valid test colour")
    }

    #[test]
    fn rgb_round_trips_through_hsv() {
        for text in [
            "#ff0000", "#a3a0d8", "#202060", "#ffd400", "#000000", "#ffffff",
        ] {
            let colour = rgb(text);
            assert_eq!(rgb_of(hsv_of(colour)), colour, "{text}");
        }
    }

    #[test]
    fn pure_red_is_hue_zero() {
        let hsv = hsv_of(Rgb([255, 0, 0]));
        assert!(close(hsv.hue, 0.0) && close(hsv.saturation, 1.0) && close(hsv.value, 1.0));
    }

    #[test]
    fn the_wheel_centre_is_grey() {
        assert!(close(wheel_pick(0.0, 0.0).1, 0.0));
    }

    #[test]
    fn the_wheel_edge_is_full() {
        let (hue, saturation) = wheel_pick(1.0, 0.0);
        assert!(close(hue, 0.0) && close(saturation, 1.0));
    }

    #[test]
    fn down_is_ninety_degrees() {
        let (hue, saturation) = wheel_pick(0.0, 0.5);
        assert!(close(hue, 90.0) && close(saturation, 0.5));
    }

    #[test]
    fn outside_the_disc_clamps() {
        let (hue, saturation) = wheel_pick(1.0, 1.0);
        assert!(close(hue, 45.0) && close(saturation, 1.0));
    }

    #[test]
    fn wheel_point_inverts_wheel_pick() {
        let (x, y) = wheel_point(200.0, 0.6);
        let (hue, saturation) = wheel_pick(x, y);
        assert!(close(hue, 200.0) && close(saturation, 0.6));
    }

    #[test]
    fn hex_is_parsed() {
        for text in ["#A3A0D8", "a3a0d8", " #a3a0d8 "] {
            assert_eq!(parse_hex(text), Some(Rgb([0xa3, 0xa0, 0xd8])), "{text}");
        }
    }

    #[test]
    fn hex_is_refused() {
        for text in ["#a3a0d", "zzzzzz", "#a3a0d8ff", ""] {
            assert_eq!(parse_hex(text), None, "{text}");
        }
    }

    #[test]
    fn hex_is_written_lower_case() {
        assert_eq!(hex_of(Rgb([0xA3, 0xA0, 0xD8])), "#a3a0d8");
    }
}
