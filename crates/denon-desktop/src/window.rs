//! Native window settings: title, size, icon and the presentation setup.

use std::sync::Arc;

use eframe::egui::{IconData, Pos2, Rect, Vec2, ViewportBuilder};
use eframe::{NativeOptions, egui_wgpu, wgpu};

pub const WINDOW_TITLE: &str = "Denon Control";

const INITIAL_SIZE: Vec2 = Vec2::new(1200.0, 780.0);
const MINIMUM_SIZE: Vec2 = Vec2::new(640.0, 480.0);
/// Title bar and borders around the content area. At 250 % scaling the fixed initial size left
/// the bottom edge under the taskbar.
const WINDOW_FRAME: Vec2 = Vec2::new(16.0, 40.0);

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

/// Where the window opens and how large its content area is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Outer top-left corner, title bar included.
    pub position: Pos2,
    pub inner_size: Vec2,
}

/// Fits the window into the free screen area (without the taskbar), in points.
pub fn initial_placement(work_area: Rect) -> Placement {
    Placement {
        position: work_area.min,
        inner_size: INITIAL_SIZE,
    }
}

/// `work_area` is the free area of the primary screen in points; without it the system places
/// the window at its initial size.
pub fn native_options(work_area: Option<Rect>) -> NativeOptions {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = BACKENDS;
    let viewport = ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size(INITIAL_SIZE)
        .with_min_inner_size(MINIMUM_SIZE)
        .with_icon(Arc::new(icon()));
    NativeOptions {
        viewport,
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

pub fn icon() -> IconData {
    IconData {
        rgba: crate::icon::rgba(ICON_SIZE),
        width: ICON_SIZE,
        height: ICON_SIZE,
    }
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
        let options = native_options(None);
        let surface = options.wgpu_options.surface;
        assert_eq!(surface.present_mode, wgpu::PresentMode::Mailbox);
        assert_eq!(surface.desired_maximum_frame_latency, Some(1));
    }

    #[cfg(windows)]
    #[test]
    fn the_backend_is_dx12() {
        let options = native_options(None);
        let egui_wgpu::WgpuSetup::CreateNew(setup) = options.wgpu_options.wgpu_setup else {
            panic!("a new setup is created");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::DX12);
    }

    const LOW_SCREEN: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1536.0, 816.0));
    const LARGE_SCREEN: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(2560.0, 1400.0));

    fn outer_bottom(placement: Placement) -> f32 {
        placement.position.y + placement.inner_size.y + WINDOW_FRAME.y
    }

    #[test]
    fn the_window_stays_above_the_taskbar_on_a_low_screen() {
        let placement = initial_placement(LOW_SCREEN);
        assert!(
            outer_bottom(placement) <= LOW_SCREEN.max.y,
            "window ends at {} below the free area {}",
            outer_bottom(placement),
            LOW_SCREEN.max.y
        );
        assert!(placement.position.y >= LOW_SCREEN.min.y);
        assert_eq!(placement.inner_size.x, INITIAL_SIZE.x);
    }

    #[test]
    fn the_window_keeps_its_size_and_is_centred_on_a_large_screen() {
        let placement = initial_placement(LARGE_SCREEN);
        assert_eq!(placement.inner_size, INITIAL_SIZE);
        let outer = INITIAL_SIZE + WINDOW_FRAME;
        assert_eq!(placement.position, LARGE_SCREEN.center() - outer / 2.0);
    }

    #[test]
    fn the_window_never_opens_below_its_minimum_size() {
        let tiny = Rect::from_min_max(Pos2::new(100.0, 50.0), Pos2::new(700.0, 500.0));
        let placement = initial_placement(tiny);
        assert_eq!(placement.inner_size, MINIMUM_SIZE);
        assert_eq!(placement.position, tiny.min);
    }

    #[test]
    fn the_options_open_the_window_at_its_placement() {
        let viewport = native_options(Some(LOW_SCREEN)).viewport;
        let placement = initial_placement(LOW_SCREEN);
        assert_eq!(viewport.inner_size, Some(placement.inner_size));
        assert_eq!(viewport.position, Some(placement.position));
    }

    #[test]
    fn the_window_has_a_title_a_minimum_size_and_an_icon() {
        let viewport = native_options(None).viewport;
        assert_eq!(viewport.title.as_deref(), Some(WINDOW_TITLE));
        assert_eq!(viewport.min_inner_size, Some(MINIMUM_SIZE));
        assert!(viewport.icon.is_some());
    }

    #[test]
    fn the_window_icon_is_the_slate_level_bar_icon() {
        let icon = icon();
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
        assert_eq!(pixel(&icon, 0, 0)[3], 0, "corner is transparent");
        assert_eq!(
            pixel(&icon, 6, 32),
            [0x47, 0x4F, 0x5B, 255],
            "slate background"
        );
        assert_eq!(pixel(&icon, 32, 34), [255, 255, 255, 255], "highest bar");
    }
}
