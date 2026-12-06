//! Turns downloaded cover bytes into pixels the window can upload; no egui types here.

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
        assert_eq!(cover.size, [224, 112]);
        assert_eq!(cover.rgba.len(), 224 * 112 * 4);
    }

    #[test]
    fn an_undecodable_cover_fails() {
        assert!(decode_cover(b"<html>").is_err());
    }
}
