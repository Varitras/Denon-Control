//! Native window settings: title, size, icon and the presentation setup.

use std::sync::Arc;

use eframe::egui::{IconData, Vec2, ViewportBuilder};
use eframe::{NativeOptions, egui_wgpu, wgpu};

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
