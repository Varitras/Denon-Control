//! Turns downloaded cover bytes into pixels the window can upload; no egui types here.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{ImageFormat, ImageReader, Limits};

use crate::appearance::Rgb;
use crate::colour::{Hsv, hsv_of};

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

const BYTES_PER_PIXEL: usize = 4;
/// The hue circle in this many parts of 20 degrees, the first one around red: finer parts would
/// split one colour of a photo over several.
const HUE_PARTS: usize = 18;
const HUE_PART_DEGREES: f32 = 20.0;
/// Darker or paler pixels have a hue only by rounding, or by the noise of a JPEG.
const MINIMUM_VALUE: f32 = 0.24;
const MINIMUM_CHROMA: f32 = 0.16;
/// A hue that covers less than this of the picture is a speck, not its colour.
const MINIMUM_SHARE: f32 = 0.001;

/// The mean colour of the hue that stands out in `rgba`: the one with the most pixels, each
/// counted by how saturated and bright it is.
fn standing_out(rgba: &[u8]) -> Option<Rgb> {
    let mut sums = [[0.0_f32; 3]; HUE_PARTS];
    let mut weights = [0.0_f32; HUE_PARTS];
    for pixel in rgba.as_chunks::<BYTES_PER_PIXEL>().0 {
        let colour = [pixel[0], pixel[1], pixel[2]];
        let Hsv {
            hue,
            saturation,
            value,
        } = hsv_of(Rgb(colour));
        if value < MINIMUM_VALUE || value * saturation < MINIMUM_CHROMA {
            continue;
        }
        let opacity = f32::from(pixel[3]) / f32::from(u8::MAX);
        let weight = saturation * value * value * opacity;
        let part = (hue / HUE_PART_DEGREES).round() as usize % HUE_PARTS;
        for (sum, channel) in sums[part].iter_mut().zip(colour) {
            *sum += f32::from(channel) * weight;
        }
        weights[part] += weight;
    }
    let strongest = (0..HUE_PARTS).max_by(|&a, &b| weights[a].total_cmp(&weights[b]))?;
    let weight = weights[strongest];
    let pixels = (rgba.len() / BYTES_PER_PIXEL) as f32;
    let stands_out = weight > pixels * MINIMUM_SHARE;
    stands_out.then(|| Rgb(sums[strongest].map(|sum| (sum / weight).round() as u8)))
}

pub fn decode_cover(bytes: &[u8]) -> Result<CoverImage, String> {
    decode_square(bytes, COVER_PIXELS)
}

/// Decodes a PNG or JPEG (format guessed from the bytes), cuts the largest centred square out of
/// it so it fills the square box, and shrinks that to `pixels`; a smaller picture is not
/// enlarged.
fn decode_square(bytes: &[u8], pixels: u32) -> Result<CoverImage, String> {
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
    let scaled = if side <= pixels {
        square
    } else {
        square.resize_exact(pixels, pixels, FilterType::Triangle)
    };
    let rgba = scaled.to_rgba8();
    Ok(CoverImage {
        size: [rgba.width() as usize, rgba.height() as usize],
        accent: standing_out(&rgba),
        rgba: rgba.into_raw(),
    })
}

/// The side kept of a picture beside a library entry: drawn 30 pt square, sharp at 200 % scale.
pub const LIBRARY_PICTURE_PIXELS: u32 = 64;

/// As [`decode_cover`], for a picture beside a library entry.
pub fn decode_library_picture(bytes: &[u8]) -> Result<CoverImage, String> {
    decode_square(bytes, LIBRARY_PICTURE_PIXELS)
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

    /// A list keeps many of them.
    #[test]
    fn a_library_picture_is_kept_small() {
        let picture = decode_library_picture(&png_bytes(300, 400)).unwrap();
        let side = LIBRARY_PICTURE_PIXELS as usize;
        assert_eq!(picture.size, [side, side]);
        assert_eq!(picture.rgba.len(), side * side * BYTES_PER_PIXEL);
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
    fn a_colour_nobody_sees_is_no_accent() {
        let transparent_red = [255, 0, 0, 0].repeat(16);
        let white = [u8::MAX; 4].repeat(16);
        assert_eq!(standing_out(&[transparent_red, white].concat()), None);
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
