//! Colour maths for the accent colour wheel: kept free of egui so it can be tested on its own.

use crate::appearance::Rgb;

/// Hue in degrees (0..360), saturation and value 0..=1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

pub fn hsv_of(_rgb: Rgb) -> Hsv {
    Hsv {
        hue: 0.0,
        saturation: 0.0,
        value: 0.0,
    }
}

pub fn rgb_of(_hsv: Hsv) -> Rgb {
    Rgb([0, 0, 0])
}

/// `x`, `y` relative to the wheel's centre in units of its radius, y pointing down; returns
/// (hue, saturation) with the hue measured from the right towards the bottom.
pub fn wheel_pick(_x: f32, _y: f32) -> (f32, f32) {
    (0.0, 0.0)
}

/// The point of (hue, saturation) on the wheel, in units of its radius.
pub fn wheel_point(_hue: f32, _saturation: f32) -> (f32, f32) {
    (0.0, 0.0)
}

pub fn parse_hex(_text: &str) -> Option<Rgb> {
    None
}

pub fn hex_of(_rgb: Rgb) -> String {
    String::new()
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
        for text in ["#ff0000", "#a3a0d8", "#202060", "#ffd400", "#000000", "#ffffff"] {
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
