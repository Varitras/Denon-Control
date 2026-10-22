//! Native window settings: title, size, the generated icon and the presentation setup.

use std::sync::Arc;

use eframe::egui::{IconData, Vec2, ViewportBuilder};
use eframe::{NativeOptions, egui_wgpu, wgpu};

use crate::ui::theme::Tokens;

pub const WINDOW_TITLE: &str = "Denon Control";

const INITIAL_SIZE: Vec2 = Vec2::new(1200.0, 780.0);
const MINIMUM_SIZE: Vec2 = Vec2::new(640.0, 480.0);

/// Mailbox with one queued frame: under Remote Desktop the default (Fifo, two frames) waits for
/// the remote's slow vblank and input feels sluggish.
const PRESENT_MODE: wgpu::PresentMode = wgpu::PresentMode::Mailbox;
const FRAME_LATENCY: u32 = 1;

/// DX12 always lists Mailbox among its present modes; egui-wgpu does not check the surface's
/// capabilities before configuring it, and the default backends may pick Vulkan.
#[cfg(windows)]
const BACKENDS: wgpu::Backends = wgpu::Backends::DX12;
#[cfg(not(windows))]
const BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY;

pub fn native_options() -> NativeOptions {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = BACKENDS;
    NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title(WINDOW_TITLE)
            .with_inner_size(INITIAL_SIZE)
            .with_min_inner_size(MINIMUM_SIZE)
            .with_icon(Arc::new(icon())),
        wgpu_options: egui_wgpu::WgpuConfiguration {
            surface: egui_wgpu::SurfaceConfig {
                present_mode: PRESENT_MODE,
                desired_maximum_frame_latency: Some(FRAME_LATENCY),
            },
            wgpu_setup: egui_wgpu::WgpuSetup::CreateNew(setup),
            ..Default::default()
        },
        ..Default::default()
    }
}

const ICON_SIZE: u32 = 64;
/// Corner radius of the rounded square, in pixels of the 64 px icon.
const ICON_CORNER_RADIUS: f32 = 14.0;
/// Samples per pixel edge for the glyph's anti-aliasing.
const GLYPH_SAMPLES: u32 = 3;

/// A neutral mark, drawn here instead of shipped as a file: a rounded square in the accent
/// colour with a speaker.
pub fn icon() -> IconData {
    let accent = Tokens::dark().accent;
    let mut rgba = Vec::with_capacity((ICON_SIZE * ICON_SIZE * 4) as usize);
    for y in 0..ICON_SIZE {
        for x in 0..ICON_SIZE {
            let square = square_coverage(x, y);
            let glyph = glyph_coverage(x, y);
            let channel = |background: u8| mix(background, 255, glyph);
            rgba.extend_from_slice(&[
                channel(accent.r()),
                channel(accent.g()),
                channel(accent.b()),
                coverage_byte(square),
            ]);
        }
    }
    IconData {
        rgba,
        width: ICON_SIZE,
        height: ICON_SIZE,
    }
}

fn square_coverage(x: u32, y: u32) -> f32 {
    let half = ICON_SIZE as f32 / 2.0;
    let from_centre_x = (x as f32 + 0.5 - half).abs();
    let from_centre_y = (y as f32 + 0.5 - half).abs();
    let inner = half - ICON_CORNER_RADIUS;
    let outside_x = (from_centre_x - inner).max(0.0);
    let outside_y = (from_centre_y - inner).max(0.0);
    let distance = outside_x.hypot(outside_y) - ICON_CORNER_RADIUS;
    (0.5 - distance).clamp(0.0, 1.0)
}

/// The share of the pixel that speaker body, cone and sound wave cover.
fn glyph_coverage(x: u32, y: u32) -> f32 {
    let mut inside = 0;
    for sample_y in 0..GLYPH_SAMPLES {
        for sample_x in 0..GLYPH_SAMPLES {
            let offset = |sample: u32| (sample as f32 + 0.5) / GLYPH_SAMPLES as f32;
            if in_glyph(x as f32 + offset(sample_x), y as f32 + offset(sample_y)) {
                inside += 1;
            }
        }
    }
    inside as f32 / (GLYPH_SAMPLES * GLYPH_SAMPLES) as f32
}

/// Coordinates are pixels on the 64 px icon grid, vertically centred on y = 32: the body spans
/// x 14 to 24, the cone widens from x 24 to 38 (half height 7 to 19), and one sound wave is a
/// ring of radius 11 to 15 around the cone's mouth at (38, 32), kept to x 44 and beyond.
fn in_glyph(x: f32, y: f32) -> bool {
    let body = (14.0..24.0).contains(&x) && (25.0..39.0).contains(&y);
    let cone_progress = (x - 24.0) / 14.0;
    let cone_half_height = 7.0 + cone_progress * 12.0;
    let cone = (24.0..38.0).contains(&x) && (y - 32.0).abs() <= cone_half_height;
    let wave_distance = (x - 38.0).hypot(y - 32.0);
    let wave = x >= 44.0 && (11.0..15.0).contains(&wave_distance);
    body || cone || wave
}

fn mix(background: u8, foreground: u8, share: f32) -> u8 {
    let mixed = f32::from(background) * (1.0 - share) + f32::from(foreground) * share;
    mixed.round().clamp(0.0, 255.0) as u8
}

fn coverage_byte(coverage: f32) -> u8 {
    (coverage * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel(icon: &IconData, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * icon.width + x) * 4) as usize;
        icon.rgba[start..start + 4].try_into().expect("four bytes")
    }

    #[test]
    fn presentation_is_mailbox_with_one_queued_frame() {
        let options = native_options();
        let surface = options.wgpu_options.surface;
        assert_eq!(surface.present_mode, wgpu::PresentMode::Mailbox);
        assert_eq!(surface.desired_maximum_frame_latency, Some(1));
    }

    #[cfg(windows)]
    #[test]
    fn the_backend_is_dx12() {
        let options = native_options();
        let egui_wgpu::WgpuSetup::CreateNew(setup) = options.wgpu_options.wgpu_setup else {
            panic!("a new setup is created");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::DX12);
    }

    #[test]
    fn the_window_has_a_title_a_minimum_size_and_an_icon() {
        let viewport = native_options().viewport;
        assert_eq!(viewport.title.as_deref(), Some(WINDOW_TITLE));
        assert_eq!(viewport.min_inner_size, Some(MINIMUM_SIZE));
        assert!(viewport.icon.is_some());
    }

    #[test]
    fn the_icon_is_a_rounded_accent_square_with_a_light_speaker() {
        let icon = icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        assert_eq!(pixel(&icon, 0, 0)[3], 0, "corner is transparent");
        let accent = Tokens::dark().accent;
        assert_eq!(
            pixel(&icon, 6, 32),
            [accent.r(), accent.g(), accent.b(), 255],
            "background is the accent colour"
        );
        assert_eq!(pixel(&icon, 18, 32), [255, 255, 255, 255], "speaker body");
    }
}
