//! The application icon: five white level bars on a slate rounded square, drawn here instead of
//! shipped as a file. Only `std` is used because the build script includes this file to embed
//! the icon in the executable.

/// The icon is designed on a 96-unit grid and scaled to each pixel size.
const GRID: f32 = 96.0;
const BACKGROUND: [u8; 3] = [0x47, 0x4F, 0x5B];
const FOREGROUND: [u8; 3] = [0xFF, 0xFF, 0xFF];
const CORNER_RADIUS: f32 = 22.0;
const BAR_CORNER_RADIUS: f32 = 3.0;
/// Samples per pixel edge for anti-aliasing.
const SAMPLES: u32 = 4;

struct Shape {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
}

const SQUARE: Shape = Shape {
    x: 0.0,
    y: 0.0,
    width: GRID,
    height: GRID,
    radius: CORNER_RADIUS,
};

const fn bar(x: f32, y: f32, height: f32) -> Shape {
    Shape {
        x,
        y,
        width: 10.0,
        height,
        radius: BAR_CORNER_RADIUS,
    }
}

const BARS: [Shape; 5] = [
    bar(20.0, 54.0, 20.0),
    bar(32.0, 38.0, 36.0),
    bar(44.0, 24.0, 50.0),
    bar(56.0, 44.0, 30.0),
    bar(68.0, 58.0, 16.0),
];

impl Shape {
    fn contains(&self, x: f32, y: f32) -> bool {
        let outside_x = (self.x + self.radius - x).max(x - (self.x + self.width - self.radius));
        let outside_y = (self.y + self.radius - y).max(y - (self.y + self.height - self.radius));
        let in_box =
            x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height;
        in_box && outside_x.max(0.0).hypot(outside_y.max(0.0)) <= self.radius
    }
}

/// Straight (not premultiplied) RGBA rows, top row first, `size` × `size` pixels.
pub fn rgba(size: u32) -> Vec<u8> {
    let scale = GRID / size as f32;
    let total = (SAMPLES * SAMPLES) as f32;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        for column in 0..size {
            let (mut in_square, mut in_bar) = (0, 0);
            for sample in 0..SAMPLES * SAMPLES {
                let offset = |index: u32| (index as f32 + 0.5) / SAMPLES as f32;
                let x = (column as f32 + offset(sample % SAMPLES)) * scale;
                let y = (row as f32 + offset(sample / SAMPLES)) * scale;
                if !SQUARE.contains(x, y) {
                    continue;
                }
                in_square += 1;
                if BARS.iter().any(|bar| bar.contains(x, y)) {
                    in_bar += 1;
                }
            }
            let bar_share = if in_square == 0 {
                0.0
            } else {
                in_bar as f32 / in_square as f32
            };
            for channel in 0..3 {
                pixels.push(mix(BACKGROUND[channel], FOREGROUND[channel], bar_share));
            }
            pixels.push((in_square as f32 / total * 255.0).round() as u8);
        }
    }
    pixels
}

fn mix(background: u8, foreground: u8, share: f32) -> u8 {
    let mixed = f32::from(background) * (1.0 - share) + f32::from(foreground) * share;
    mixed.round().clamp(0.0, 255.0) as u8
}

const BITMAP_HEADER_SIZE: u32 = 40;
const BITS_PER_PIXEL: u16 = 32;

/// One icon image as Windows stores it: a 32-bit bottom-up DIB followed by an all-zero AND
/// mask (the alpha channel decides transparency).
fn icon_image(size: u32) -> Vec<u8> {
    let pixels = rgba(size);
    let mask_row = size.div_ceil(32) * 4;
    let color_bytes = size * size * 4;
    let mut image = Vec::new();
    push_u32(&mut image, BITMAP_HEADER_SIZE);
    push_u32(&mut image, size);
    // The height counts the colour bitmap and the mask.
    push_u32(&mut image, size * 2);
    push_u16(&mut image, 1);
    push_u16(&mut image, BITS_PER_PIXEL);
    push_u32(&mut image, 0);
    push_u32(&mut image, color_bytes + mask_row * size);
    image.extend_from_slice(&[0; 16]);
    for row in (0..size).rev() {
        let start = (row * size * 4) as usize;
        let (row_pixels, _) = pixels[start..start + (size * 4) as usize].as_chunks::<4>();
        for &[red, green, blue, alpha] in row_pixels {
            image.extend_from_slice(&[blue, green, red, alpha]);
        }
    }
    image.resize(image.len() + (mask_row * size) as usize, 0);
    image
}

const RESOURCE_HEADER_SIZE: u32 = 32;
const RESOURCE_TYPE_ICON: u16 = 3;
const RESOURCE_TYPE_GROUP_ICON: u16 = 14;
/// Explorer shows the group icon with the lowest id.
const GROUP_ICON_ID: u16 = 1;
const MOVEABLE_DISCARDABLE: u16 = 0x1010;
const MOVEABLE_PURE_DISCARDABLE: u16 = 0x1030;
const ICON_DIRECTORY_TYPE: u16 = 1;

/// A Win32 `.res` file with one icon image per size and the group that lists them; the MSVC
/// linker takes it as an input, so no resource compiler is needed.
pub fn resource_file(sizes: &[u32]) -> Vec<u8> {
    let mut file = Vec::new();
    // A `.res` file starts with an empty entry that marks the 32-bit format.
    push_resource(&mut file, 0, 0, 0, &[]);
    let mut group = Vec::new();
    push_u16(&mut group, 0);
    push_u16(&mut group, ICON_DIRECTORY_TYPE);
    push_u16(&mut group, sizes.len() as u16);
    for (index, &size) in sizes.iter().enumerate() {
        let id = index as u16 + 1;
        let image = icon_image(size);
        push_resource(
            &mut file,
            RESOURCE_TYPE_ICON,
            id,
            MOVEABLE_DISCARDABLE,
            &image,
        );
        // 256 does not fit the byte and is written as 0.
        let size_byte = (size % 256) as u8;
        group.extend_from_slice(&[size_byte, size_byte, 0, 0]);
        push_u16(&mut group, 1);
        push_u16(&mut group, BITS_PER_PIXEL);
        push_u32(&mut group, image.len() as u32);
        push_u16(&mut group, id);
    }
    push_resource(
        &mut file,
        RESOURCE_TYPE_GROUP_ICON,
        GROUP_ICON_ID,
        MOVEABLE_PURE_DISCARDABLE,
        &group,
    );
    file
}

fn push_resource(file: &mut Vec<u8>, kind: u16, id: u16, flags: u16, data: &[u8]) {
    push_u32(file, data.len() as u32);
    push_u32(file, RESOURCE_HEADER_SIZE);
    for ordinal in [kind, id] {
        push_u16(file, 0xFFFF);
        push_u16(file, ordinal);
    }
    push_u32(file, 0);
    push_u16(file, flags);
    // Language neutral.
    push_u16(file, 0);
    push_u32(file, 0);
    push_u32(file, 0);
    file.extend_from_slice(data);
    file.resize(file.len().next_multiple_of(4), 0);
}

fn push_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZES: [u32; 3] = [16, 48, 256];

    fn pixel(pixels: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * size + x) * 4) as usize;
        pixels[start..start + 4].try_into().expect("four bytes")
    }

    fn u16_at(bytes: &[u8], at: usize) -> u16 {
        u16::from_le_bytes([bytes[at], bytes[at + 1]])
    }

    fn u32_at(bytes: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
    }

    struct Entry {
        kind: u16,
        id: u16,
        data: Vec<u8>,
    }

    fn entries(file: &[u8]) -> Vec<Entry> {
        let mut entries = Vec::new();
        let mut at = 0;
        while at < file.len() {
            assert_eq!(at % 4, 0, "entries are DWORD aligned");
            let data_size = u32_at(file, at) as usize;
            let header_size = u32_at(file, at + 4) as usize;
            assert_eq!(header_size, RESOURCE_HEADER_SIZE as usize);
            assert_eq!(u16_at(file, at + 8), 0xFFFF);
            assert_eq!(u16_at(file, at + 12), 0xFFFF);
            let data_start = at + header_size;
            entries.push(Entry {
                kind: u16_at(file, at + 10),
                id: u16_at(file, at + 14),
                data: file[data_start..data_start + data_size].to_vec(),
            });
            at = (data_start + data_size).next_multiple_of(4);
        }
        entries
    }

    #[test]
    fn the_icon_is_a_slate_square_with_white_bars() {
        let pixels = rgba(96);
        assert_eq!(pixels.len(), 96 * 96 * 4);
        assert_eq!(pixel(&pixels, 96, 0, 0)[3], 0, "corner is transparent");
        assert_eq!(
            pixel(&pixels, 96, 8, 48),
            [0x47, 0x4F, 0x5B, 255],
            "background"
        );
        assert_eq!(
            pixel(&pixels, 96, 48, 50),
            [255, 255, 255, 255],
            "highest bar"
        );
        assert_eq!(
            pixel(&pixels, 96, 48, 10),
            [0x47, 0x4F, 0x5B, 255],
            "above the bar"
        );
    }

    #[test]
    fn the_icon_scales_to_small_sizes() {
        let pixels = rgba(16);
        assert_eq!(pixels.len(), 16 * 16 * 4);
        assert_eq!(pixel(&pixels, 16, 0, 0)[3], 0);
        assert_eq!(pixel(&pixels, 16, 1, 8), [0x47, 0x4F, 0x5B, 255]);
    }

    #[test]
    fn an_icon_image_is_a_bottom_up_dib_with_mask() {
        let image = icon_image(16);
        assert_eq!(u32_at(&image, 0), BITMAP_HEADER_SIZE);
        assert_eq!(u32_at(&image, 4), 16);
        assert_eq!(u32_at(&image, 8), 32, "colour bitmap and mask");
        assert_eq!(u16_at(&image, 14), 32);
        let mask = 4 * 16;
        assert_eq!(image.len(), 40 + 16 * 16 * 4 + mask);
        let top_left_corner = 40 + 15 * 16 * 4;
        assert_eq!(
            image[top_left_corner + 3],
            0,
            "last stored row is the top row"
        );
    }

    #[test]
    fn the_resource_file_holds_the_images_and_their_group() {
        let file = resource_file(&SIZES);
        let entries = entries(&file);
        assert_eq!(entries.len(), 1 + SIZES.len() + 1);
        assert_eq!(
            (entries[0].kind, entries[0].id, entries[0].data.len()),
            (0, 0, 0)
        );

        let group = entries.last().expect("group");
        assert_eq!(
            (group.kind, group.id),
            (RESOURCE_TYPE_GROUP_ICON, GROUP_ICON_ID)
        );
        assert_eq!(u16_at(&group.data, 2), ICON_DIRECTORY_TYPE);
        assert_eq!(u16_at(&group.data, 4) as usize, SIZES.len());
        for (index, &size) in SIZES.iter().enumerate() {
            let image = &entries[index + 1];
            assert_eq!(image.kind, RESOURCE_TYPE_ICON);
            assert_eq!(image.data, icon_image(size));
            let record = 6 + index * 14;
            let expected_width = if size == 256 { 0 } else { size as u8 };
            assert_eq!(group.data[record], expected_width);
            assert_eq!(u32_at(&group.data, record + 8) as usize, image.data.len());
            assert_eq!(u16_at(&group.data, record + 12), image.id);
        }
    }
}
