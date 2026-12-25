//! Turns downloaded cover bytes into pixels the window can upload; no egui types here.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits};

use crate::appearance::Rgb;

/// The side kept: the player card draws the cover 112 pt square, so this is sharp at 200 % scale;
/// the player header's 150 pt are sharp up to about 150 %.
pub const COVER_PIXELS: u32 = 224;

/// Refuses a cover that would need more memory than this to decode.
const DECODE_MEMORY_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverImage {
    pub size: [usize; 2],
    /// Straight (non-premultiplied) RGBA, four bytes per pixel.
    pub rgba: Vec<u8>,
    /// The colour that stands out; `None` for a cover without one (black and white).
    pub accent: Option<Rgb>,
}

#[cfg(test)]
const BYTES_PER_PIXEL: usize = 4;
/// The mean colour of the hue that stands out in `rgba`: the one with the most pixels, each
/// counted by how saturated and bright it is.
fn standing_out(rgba: &[u8]) -> Option<Rgb> {
    let _ = rgba;
    None
}

/// Decodes a PNG or JPEG (format guessed from the bytes), cuts the largest centred square out of
/// it so it fills the square box, and shrinks that to [`COVER_PIXELS`]; a small cover is not
/// enlarged.
pub fn decode_cover(bytes: &[u8]) -> Result<CoverImage, String> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let format = reader.format();
    if !matches!(format, Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("the cover is not a PNG or JPEG picture".to_string());
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(DECODE_MEMORY_LIMIT_BYTES);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|error| error.to_string())?;
    let side = decoded.width().min(decoded.height());
    let left = (decoded.width() - side) / 2;
    let top = (decoded.height() - side) / 2;
    let square = decoded.crop_imm(left, top, side, side);
    let scaled = if side <= COVER_PIXELS {
        square
    } else {
        square.resize_exact(COVER_PIXELS, COVER_PIXELS, FilterType::Triangle)
    };
    let rgba = scaled.to_rgba8();
    Ok(CoverImage {
        size: [rgba.width() as usize, rgba.height() as usize],
        accent: standing_out(&rgba),
        rgba: rgba.into_raw(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::codecs::jpeg::JpegEncoder;
    use image::codecs::png::PngEncoder;
    use image::{ExtendedColorType, ImageEncoder};

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![200_u8; (width * height * 4) as usize];
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, width, height, ExtendedColorType::Rgba8)
            .unwrap();
        bytes
    }

    fn jpeg_bytes(width: u32, height: u32) -> Vec<u8> {
        let pixels = vec![120_u8; (width * height * 3) as usize];
        let mut bytes = Vec::new();
        JpegEncoder::new(&mut bytes)
            .write_image(&pixels, width, height, ExtendedColorType::Rgb8)
            .unwrap();
        bytes
    }

    #[test]
    fn a_png_cover_is_decoded() {
        let cover = decode_cover(&png_bytes(2, 2)).unwrap();
        assert_eq!(cover.size, [2, 2]);
        assert_eq!(cover.rgba.len(), 16);
    }

    #[test]
    fn a_large_cover_is_scaled_down() {
        let cover = decode_cover(&jpeg_bytes(1000, 500)).unwrap();
        assert_eq!(cover.size, [224, 224]);
        assert_eq!(cover.rgba.len(), 224 * 224 * 4);
    }

    /// The cover fills its square box: a portrait picture is cropped to a square first.
    #[test]
    fn a_portrait_cover_is_cropped_to_a_square() {
        let cover = decode_cover(&png_bytes(300, 400)).unwrap();
        assert_eq!(cover.size, [224, 224]);
    }

    #[test]
    fn the_square_is_cut_from_the_middle() {
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        let pixels: Vec<u8> = [red, green, blue].concat();
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, 3, 1, ExtendedColorType::Rgba8)
            .unwrap();
        let cover = decode_cover(&bytes).unwrap();
        assert_eq!(cover.size, [1, 1]);
        assert_eq!(cover.rgba, green);
    }

    /// The accent of a cover made of `areas`: so many pixels of a colour each.
    fn accent_of(areas: &[(usize, [u8; 3])]) -> Option<Rgb> {
        let pixels: Vec<u8> = areas
            .iter()
            .flat_map(|(count, [red, green, blue])| [*red, *green, *blue, u8::MAX].repeat(*count))
            .collect();
        let width = (pixels.len() / BYTES_PER_PIXEL) as u32;
        let square: Vec<u8> = pixels.repeat(width as usize);
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&square, width, width, ExtendedColorType::Rgba8)
            .unwrap();
        decode_cover(&bytes).unwrap().accent
    }

    #[test]
    fn the_accent_is_the_colour_that_stands_out() {
        const RED: [u8; 3] = [200, 30, 30];
        const BLUE: [u8; 3] = [30, 30, 200];
        let grey = [120, 120, 120];
        assert_eq!(
            accent_of(&[(20, grey), (8, RED), (4, BLUE)]),
            Some(Rgb(RED))
        );
        assert_eq!(
            accent_of(&[(20, grey), (4, RED), (8, BLUE)]),
            Some(Rgb(BLUE))
        );
    }

    /// Red lies on both sides of the start of the hue circle; split there, it lost to a smaller
    /// area of another colour.
    #[test]
    fn a_red_cover_is_not_split_at_the_start_of_the_hue_circle() {
        let accent = accent_of(&[(5, [200, 20, 30]), (5, [200, 30, 20]), (7, [20, 60, 200])]);
        assert_eq!(accent, Some(Rgb([200, 25, 25])));
    }

    #[test]
    fn a_cover_without_a_colour_has_no_accent() {
        for areas in [
            [(8, [0, 0, 0]), (8, [255, 255, 255])],
            [(8, [128, 126, 130]), (8, [30, 20, 24])],
        ] {
            assert_eq!(accent_of(&areas), None, "{areas:?}");
        }
    }

    #[test]
    fn an_undecodable_cover_fails() {
        assert!(decode_cover(b"<html>").is_err());
    }
}
