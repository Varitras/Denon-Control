//! Native window settings: title, size, icon and the presentation setup.

use std::sync::Arc;

use eframe::egui::{IconData, Pos2, Rect, Vec2, ViewportBuilder, ViewportInfo};
use eframe::{NativeOptions, egui_wgpu, wgpu};

use crate::settings::SavedWindow;

pub const WINDOW_TITLE: &str = "Denon Control";

const INITIAL_SIZE: Vec2 = Vec2::new(1200.0, 780.0);
const MINIMUM_SIZE: Vec2 = Vec2::new(640.0, 480.0);
/// Title bar and borders around the content area. At 250 % scaling the fixed initial size left
/// the bottom edge under the taskbar.
const WINDOW_FRAME: Vec2 = Vec2::new(16.0, 40.0);

/// Mailbox with one queued frame: under Remote Desktop the default (Fifo, two frames) waits for
/// the remote's slow vblank and input feels sluggish.
#[cfg(windows)]
const PRESENT_MODE: wgpu::PresentMode = wgpu::PresentMode::Mailbox;
/// Not every Linux driver offers Mailbox, and egui-wgpu does not ask before using it.
#[cfg(not(windows))]
const PRESENT_MODE: wgpu::PresentMode = wgpu::PresentMode::AutoVsync;
const FRAME_LATENCY: u32 = 1;

/// DX12 always lists Mailbox among its present modes; egui-wgpu does not check the surface's
/// capabilities before configuring it, and the default backends may pick Vulkan.
#[cfg(windows)]
const BACKENDS: wgpu::Backends = wgpu::Backends::DX12;
/// OpenGL as well, for drivers without Vulkan.
#[cfg(not(windows))]
const BACKENDS: wgpu::Backends = wgpu::Backends::PRIMARY.union(wgpu::Backends::GL);

/// Where the window opens and how large its content area is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// Outer top-left corner, title bar included; without one the system places the window.
    pub position: Option<Pos2>,
    pub inner_size: Vec2,
}

/// Fits the window into the free screen area (without the taskbar), in points.
pub fn initial_placement(work_area: Rect) -> Placement {
    let room = (work_area.size() - WINDOW_FRAME).max(MINIMUM_SIZE);
    let inner_size = INITIAL_SIZE.min(room).max(MINIMUM_SIZE);
    let spare = work_area.size() - (inner_size + WINDOW_FRAME);
    let position = (work_area.min + spare / 2.0).max(work_area.min);
    Placement {
        position: Some(position),
        inner_size,
    }
}

/// Where a saved window opens again: its size fitted into the free area, its position moved
/// inside it (the screen may have changed since); without a known area, as it was saved.
pub fn restored_placement(saved: SavedWindow, work_area: Option<Rect>) -> Placement {
    let position = saved.x.zip(saved.y).map(|(x, y)| Pos2::new(x, y));
    let size = Vec2::new(saved.width, saved.height).max(MINIMUM_SIZE);
    let Some(work_area) = work_area else {
        return Placement {
            position,
            inner_size: size,
        };
    };
    let room = (work_area.size() - WINDOW_FRAME).max(MINIMUM_SIZE);
    let inner_size = size.min(room);
    let last_corner = (work_area.max - (inner_size + WINDOW_FRAME)).max(work_area.min);
    Placement {
        position: position.map(|corner| corner.clamp(work_area.min, last_corner)),
        inner_size,
    }
}

/// One screen as Windows reports it: its whole area and its free area (without the taskbar)
/// in pixels, and how many pixels make a point on it. Compared in pixels, as screens of
/// different scale overlap when each is counted in its own points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub area: Rect,
    pub work_area: Rect,
    pub scale: f32,
}

/// The screen a saved window was left on: the one its middle was on. The middle, as a window
/// put against a screen's edge has its corner a few pixels beyond it.
fn screen_left_on(saved: SavedWindow, screens: &[Screen]) -> Option<Screen> {
    let corner = Pos2::new(saved.x?, saved.y?);
    let outer_size = Vec2::new(saved.width, saved.height) + WINDOW_FRAME;
    screens
        .iter()
        .find(|screen| {
            screen
                .area
                .contains(corner + outer_size * screen.scale / 2.0)
        })
        .copied()
}

/// Where the window opens: on the screen a saved window was left on while that screen is
/// there, else on `primary`. Windows creates the window on the primary screen and the window
/// library converts the position with that screen's scale, so the position is given in its
/// points. Without a known primary screen a saved window opens at its corner in the points of
/// the screen it was saved on, an unsaved one where the system puts it.
pub fn opening_placement(
    saved: Option<SavedWindow>,
    screens: &[Screen],
    primary: Option<Screen>,
) -> Option<Placement> {
    let Some(primary) = primary else {
        return saved.map(|saved| restored_placement(in_saved_points(saved), None));
    };
    let saved = saved.map(|saved| in_pixels(saved, primary.scale));
    let screen = saved
        .and_then(|saved| screen_left_on(saved, screens))
        .unwrap_or(primary);
    let work_area = screen.work_area / screen.scale;
    let placement = match saved {
        Some(saved) => restored_placement(in_points(saved, screen.scale), Some(work_area)),
        None => initial_placement(work_area),
    };
    Some(Placement {
        position: placement
            .position
            .map(|corner| corner * screen.scale / primary.scale),
        ..placement
    })
}

/// The saved corner, kept in pixels, in the points of a screen at `scale`.
fn in_points(saved: SavedWindow, scale: f32) -> SavedWindow {
    SavedWindow {
        x: saved.x.map(|x| x / scale),
        y: saved.y.map(|y| y / scale),
        ..saved
    }
}

/// The saved corner in pixels. Settings from before 0.8.29 hold it in points, which the window
/// library converted with the primary screen's scale, `primary_scale`. The unreleased builds
/// 0.8.29 to 0.8.59 saved pixels without the scale; on a scaled primary screen such a window
/// opens offset once and is saved in the current form after that.
fn in_pixels(saved: SavedWindow, primary_scale: f32) -> SavedWindow {
    if saved.pixels_per_point.is_some() {
        return saved;
    }
    SavedWindow {
        x: saved.x.map(|x| x * primary_scale),
        y: saved.y.map(|y| y * primary_scale),
        pixels_per_point: Some(primary_scale),
        ..saved
    }
}

/// The saved corner in the points of the screen it was saved on: without a list of screens
/// (X11) the window library converts the position with that screen's scale again.
fn in_saved_points(saved: SavedWindow) -> SavedWindow {
    match saved.pixels_per_point {
        Some(scale) => in_points(saved, scale),
        None => saved,
    }
}

/// What to remember of the window after this frame. A maximized window keeps the size it had
/// before, a minimized one changes nothing; `zoom` is taken out, so the size fits the screen
/// whatever zoom the app shows. The corner is kept in pixels, the size in the screen's points.
/// `content` is the size of the content area: Wayland reports no window rectangles, and the
/// corner stays as last known then.
pub fn remembered_window(
    info: &ViewportInfo,
    content: Vec2,
    zoom: f32,
    previous: Option<SavedWindow>,
) -> Option<SavedWindow> {
    if info.minimized == Some(true) {
        return previous;
    }
    let maximized = info.maximized == Some(true);
    if maximized {
        return previous.map(|before| SavedWindow {
            maximized: true,
            ..before
        });
    }
    let size = content * zoom;
    let Some((outer, scale)) = info.outer_rect.zip(info.native_pixels_per_point) else {
        // The last known corner stays, in the unit it was saved in.
        return Some(SavedWindow {
            x: previous.and_then(|before| before.x),
            y: previous.and_then(|before| before.y),
            width: size.x,
            height: size.y,
            maximized: false,
            pixels_per_point: previous.and_then(|before| before.pixels_per_point),
        });
    };
    let corner = outer.min * zoom * scale;
    Some(SavedWindow {
        x: Some(corner.x),
        y: Some(corner.y),
        width: size.x,
        height: size.y,
        maximized: false,
        pixels_per_point: Some(scale),
    })
}

/// Points are pixels at this density.
#[cfg(windows)]
const DEFAULT_DPI: f32 = 96.0;

/// The primary screen.
#[cfg(windows)]
pub fn primary_screen() -> Option<Screen> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};

    let origin = POINT { x: 0, y: 0 };
    // SAFETY: plain value arguments; with MONITOR_DEFAULTTOPRIMARY it always returns a monitor.
    let monitor = unsafe { MonitorFromPoint(origin, MONITOR_DEFAULTTOPRIMARY) };
    per_monitor_aware(|| screen_of(monitor))
}

#[cfg(not(windows))]
pub fn primary_screen() -> Option<Screen> {
    None
}

/// Every screen attached now; a screen whose size or density cannot be read is left out.
#[cfg(windows)]
pub fn screens() -> Vec<Screen> {
    use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, HMONITOR};

    let mut monitors: Vec<HMONITOR> = Vec::new();
    let context = &raw mut monitors as isize;
    // SAFETY: no device context and no clip rectangle list every monitor; `context` points to
    // `monitors`, which outlives the call, and `collect_monitor` only pushes onto it.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect_monitor),
            context,
        )
    };
    per_monitor_aware(|| monitors.into_iter().filter_map(screen_of).collect())
}

#[cfg(not(windows))]
pub fn screens() -> Vec<Screen> {
    Vec::new()
}

/// Any non-zero value lets `EnumDisplayMonitors` go on with the next monitor.
#[cfg(windows)]
const CONTINUE_ENUMERATION: windows_sys::core::BOOL = 1;

#[cfg(windows)]
unsafe extern "system" fn collect_monitor(
    monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR,
    _device_context: windows_sys::Win32::Graphics::Gdi::HDC,
    _area: *mut windows_sys::Win32::Foundation::RECT,
    context: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::core::BOOL {
    let monitors = context as *mut Vec<windows_sys::Win32::Graphics::Gdi::HMONITOR>;
    // SAFETY: `screens` passes the address of its live vector, and nothing else touches it
    // during the enumeration.
    unsafe { (*monitors).push(monitor) };
    CONTINUE_ENUMERATION
}

/// Runs `read` as a per-monitor DPI-aware thread: the process only becomes DPI-aware once the
/// window library starts, and before that Windows reports scaled values.
#[cfg(windows)]
fn per_monitor_aware<T>(read: impl FnOnce() -> T) -> T {
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext,
    };
    // SAFETY: takes a predefined context value and returns the previous one, or null on failure.
    let previous =
        unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let result = read();
    // SAFETY: restores the context returned above; a null context is rejected without effect.
    unsafe { SetThreadDpiAwarenessContext(previous) };
    result
}

#[cfg(windows)]
fn screen_of(monitor: windows_sys::Win32::Graphics::Gdi::HMONITOR) -> Option<Screen> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITORINFO};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

    let mut information = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..MONITORINFO::default()
    };
    // SAFETY: `information` is a live MONITORINFO with cbSize set, as the call requires.
    let found = unsafe { GetMonitorInfoW(monitor, &mut information) };
    if found == 0 {
        return None;
    }
    let mut horizontal_dpi = 0;
    let mut vertical_dpi = 0;
    // SAFETY: both out-pointers point to live u32 values.
    let result = unsafe {
        GetDpiForMonitor(
            monitor,
            MDT_EFFECTIVE_DPI,
            &mut horizontal_dpi,
            &mut vertical_dpi,
        )
    };
    if result < 0 || horizontal_dpi == 0 {
        return None;
    }
    let rectangle = |pixels: RECT| {
        Rect::from_min_max(
            Pos2::new(pixels.left as f32, pixels.top as f32),
            Pos2::new(pixels.right as f32, pixels.bottom as f32),
        )
    };
    Some(Screen {
        area: rectangle(information.rcMonitor),
        work_area: rectangle(information.rcWork),
        scale: horizontal_dpi as f32 / DEFAULT_DPI,
    })
}

/// Without a `placement` the system places the window at its initial size.
pub fn native_options(placement: Option<Placement>, maximized: bool) -> NativeOptions {
    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = BACKENDS;
    let viewport = ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size(INITIAL_SIZE)
        .with_min_inner_size(MINIMUM_SIZE)
        .with_icon(Arc::new(icon()));
    let viewport = match placement {
        Some(placement) => viewport.with_inner_size(placement.inner_size),
        None => viewport,
    };
    let viewport = match placement.and_then(|placement| placement.position) {
        Some(position) => viewport.with_position(position),
        None => viewport,
    };
    let viewport = viewport.with_maximized(maximized);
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

    fn corner(placement: Placement) -> Pos2 {
        placement.position.expect("a known corner")
    }

    const WORK_AREA: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1920.0, 1040.0));

    /// A corner saved in pixels on a screen without scaling.
    fn saved(x: f32, y: f32, width: f32, height: f32) -> SavedWindow {
        SavedWindow {
            x: Some(x),
            y: Some(y),
            width,
            height,
            maximized: false,
            pixels_per_point: Some(1.0),
        }
    }

    /// The window size was not restored on a restart.
    #[test]
    fn a_saved_window_opens_where_it_was() {
        let placement = restored_placement(saved(100.0, 50.0, 900.0, 600.0), Some(WORK_AREA));
        assert_eq!(placement.position, Some(Pos2::new(100.0, 50.0)));
        assert_eq!(placement.inner_size, Vec2::new(900.0, 600.0));
    }

    #[test]
    fn a_saved_window_too_large_for_the_screen_is_fitted() {
        let placement = restored_placement(saved(0.0, 0.0, 3000.0, 2000.0), Some(WORK_AREA));
        assert_eq!(placement.inner_size, WORK_AREA.size() - WINDOW_FRAME);
        assert_eq!(placement.position, Some(WORK_AREA.min));
    }

    #[test]
    fn a_window_left_on_a_missing_screen_comes_back() {
        let placement = restored_placement(saved(3000.0, -500.0, 900.0, 600.0), Some(WORK_AREA));
        let outer = Rect::from_min_size(corner(placement), placement.inner_size + WINDOW_FRAME);
        assert!(WORK_AREA.contains_rect(outer), "{outer:?}");
    }

    const PRIMARY_SCREEN: Screen = Screen {
        area: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1920.0, 1080.0)),
        work_area: WORK_AREA,
        scale: 1.0,
    };
    /// Right of the primary screen, at the same scale.
    const SECOND_SCREEN: Screen = Screen {
        area: Rect::from_min_max(Pos2::new(1920.0, 0.0), Pos2::new(3200.0, 1024.0)),
        work_area: Rect::from_min_max(Pos2::new(1920.0, 0.0), Pos2::new(3200.0, 984.0)),
        scale: 1.0,
    };
    /// Right of the primary screen at 200 %: in its own points it starts at 960, inside the
    /// primary screen's points.
    const DENSE_RIGHT: Screen = Screen {
        area: Rect::from_min_max(Pos2::new(1920.0, 0.0), Pos2::new(5760.0, 2160.0)),
        work_area: Rect::from_min_max(Pos2::new(1920.0, 0.0), Pos2::new(5760.0, 2080.0)),
        scale: 2.0,
    };
    const SCALED_PRIMARY: Screen = Screen {
        area: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(2560.0, 1440.0)),
        work_area: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(2560.0, 1380.0)),
        scale: 1.5,
    };
    const PLAIN_RIGHT: Screen = Screen {
        area: Rect::from_min_max(Pos2::new(2560.0, 0.0), Pos2::new(4480.0, 1080.0)),
        work_area: Rect::from_min_max(Pos2::new(2560.0, 0.0), Pos2::new(4480.0, 1040.0)),
        scale: 1.0,
    };

    /// The window as egui reports it while its outer corner is at `corner` pixels on `screen`.
    fn shown_at(corner: Pos2, screen: Screen) -> ViewportInfo {
        let outer_pixels = Rect::from_min_size(corner, (CONTENT + WINDOW_FRAME) * screen.scale);
        ViewportInfo {
            outer_rect: Some(outer_pixels / screen.scale),
            native_pixels_per_point: Some(screen.scale),
            maximized: Some(false),
            minimized: Some(false),
            ..ViewportInfo::default()
        }
    }

    /// Where a window opens, the first screen being the primary one.
    fn opening(saved: Option<SavedWindow>, screens: &[Screen]) -> Placement {
        opening_placement(saved, screens, Some(screens[0])).expect("a known screen")
    }

    /// The pixel the outer corner of a reopened window lands on: the window library converts
    /// the position with the primary screen's scale and rounds it to whole pixels.
    fn opening_corner(saved: SavedWindow, screens: &[Screen]) -> Pos2 {
        let viewport = native_options(Some(opening(Some(saved), screens)), false).viewport;
        (viewport.position.expect("a place") * screens[0].scale).round()
    }

    /// A window last on the second screen opened on the primary one.
    #[test]
    fn a_window_reopens_on_the_screen_it_was_left_on() {
        let left = saved(2000.0, 100.0, 900.0, 600.0);
        let placement = opening(Some(left), &[PRIMARY_SCREEN, SECOND_SCREEN]);
        assert_eq!(placement.position, Some(Pos2::new(2000.0, 100.0)));
    }

    #[test]
    fn a_window_left_on_a_screen_now_gone_opens_on_the_primary_one() {
        let left = saved(2000.0, 100.0, 900.0, 600.0);
        let placement = opening(Some(left), &[PRIMARY_SCREEN]);
        let outer = Rect::from_min_size(corner(placement), placement.inner_size + WINDOW_FRAME);
        assert!(WORK_AREA.contains_rect(outer), "{outer:?}");
    }

    #[test]
    fn a_window_without_a_saved_place_opens_on_the_primary_screen() {
        let screens = [PRIMARY_SCREEN, SECOND_SCREEN];
        assert_eq!(opening(None, &screens), initial_placement(WORK_AREA));
        let unplaced = SavedWindow {
            x: None,
            y: None,
            ..saved(0.0, 0.0, 900.0, 600.0)
        };
        let placement = opening(Some(unplaced), &screens);
        assert_eq!(placement.position, None);
        assert_eq!(placement.inner_size, Vec2::new(900.0, 600.0));
    }

    /// A window much larger than the 200 % screen in its points is fitted to it.
    #[test]
    fn a_window_is_fitted_into_the_screen_it_opens_on_in_that_screens_points() {
        let left = saved(2000.0, 100.0, 2500.0, 1400.0);
        let placement = opening(Some(left), &[PRIMARY_SCREEN, DENSE_RIGHT]);
        let room = DENSE_RIGHT.work_area.size() / DENSE_RIGHT.scale - WINDOW_FRAME;
        assert_eq!(placement.inner_size, room);
    }

    fn reopened(corner: Pos2, screen: Screen, screens: &[Screen]) -> Pos2 {
        let saved = remembered_window(&shown_at(corner, screen), CONTENT, 1.0, None);
        opening_corner(saved.expect("a remembered window"), screens)
    }

    /// Each screen counted in its own points: the 200 % screen overlapped the primary one, and
    /// the window came back on the primary screen.
    #[test]
    fn a_window_left_on_a_denser_screen_reopens_there() {
        let corner = Pos2::new(2400.0, 200.0);
        let screens = [PRIMARY_SCREEN, DENSE_RIGHT];
        assert_eq!(reopened(corner, DENSE_RIGHT, &screens), corner);
    }

    /// The position was handed over in the right screen's points, then converted with the
    /// primary screen's scale.
    #[test]
    fn a_window_beside_a_scaled_primary_screen_reopens_where_it_was() {
        let corner = Pos2::new(2700.0, 100.0);
        let screens = [SCALED_PRIMARY, PLAIN_RIGHT];
        assert_eq!(reopened(corner, PLAIN_RIGHT, &screens), corner);
    }

    #[test]
    fn a_window_on_a_scaled_primary_screen_reopens_where_it_was() {
        let corner = Pos2::new(300.0, 150.0);
        let screens = [SCALED_PRIMARY, PLAIN_RIGHT];
        assert_eq!(reopened(corner, SCALED_PRIMARY, &screens), corner);
    }

    /// The window library on X11 places a window given in points with the screen's scale, so
    /// a corner saved in pixels on a 200 % screen came back at twice the distance, and further
    /// on with every restart.
    #[test]
    fn a_scaled_x11_window_reopens_where_it_was_left() {
        const DENSE_SCALE: f32 = 2.0;
        let dense = Screen {
            scale: DENSE_SCALE,
            ..PRIMARY_SCREEN
        };
        let left_at = Pos2::new(200.0, 100.0);
        let mut corner = left_at;
        for restart in 0..2 {
            let saved = remembered_window(&shown_at(corner, dense), CONTENT, 1.0, None);
            let placement = opening_placement(saved, &[], None).expect("a saved window");
            corner = placement.position.expect("a saved corner") * DENSE_SCALE;
            assert_eq!(corner, left_at, "restart {restart}");
        }
    }

    /// Settings from before 0.8.29 hold the corner in points under the same keys; read as
    /// pixels, it opened elsewhere on a scaled screen.
    #[test]
    fn a_corner_from_settings_before_0_8_29_opens_where_it_was() {
        let old_settings = "x = 300.0\ny = 150.0\nwidth = 900.0\nheight = 600.0\n";
        let saved: SavedWindow = toml::from_str(old_settings).expect("older settings");
        let in_points = Pos2::new(300.0, 150.0);
        let without_screens = opening_placement(Some(saved), &[], None).expect("a saved window");
        assert_eq!(without_screens.position, Some(in_points));
        let on_scaled_primary = opening(Some(saved), &[SCALED_PRIMARY, PLAIN_RIGHT]);
        assert_eq!(on_scaled_primary.position, Some(in_points));
    }

    #[test]
    fn without_a_known_screen_the_saved_window_is_used_as_it_is() {
        let placement = restored_placement(saved(100.0, 50.0, 900.0, 600.0), None);
        assert_eq!(placement.position, Some(Pos2::new(100.0, 50.0)));
        assert_eq!(placement.inner_size, Vec2::new(900.0, 600.0));
    }

    const CONTENT: Vec2 = Vec2::new(800.0, 600.0);

    fn viewport(maximized: bool, minimized: bool) -> ViewportInfo {
        ViewportInfo {
            outer_rect: Some(Rect::from_min_size(
                Pos2::new(10.0, 20.0),
                Vec2::new(816.0, 640.0),
            )),
            native_pixels_per_point: Some(1.0),
            maximized: Some(maximized),
            minimized: Some(minimized),
            ..ViewportInfo::default()
        }
    }

    #[test]
    fn the_window_is_remembered_without_the_apps_zoom() {
        let remembered = remembered_window(&viewport(false, false), CONTENT, 1.25, None);
        assert_eq!(
            remembered,
            Some(SavedWindow {
                x: Some(12.5),
                y: Some(25.0),
                width: 1000.0,
                height: 750.0,
                maximized: false,
                pixels_per_point: Some(1.0),
            })
        );
    }

    #[test]
    fn without_a_reported_place_the_last_known_one_stays() {
        let before = saved(100.0, 50.0, 900.0, 600.0);
        let remembered = remembered_window(&ViewportInfo::default(), CONTENT, 1.0, Some(before));
        assert_eq!(remembered, Some(saved(100.0, 50.0, CONTENT.x, CONTENT.y)));
    }

    #[test]
    fn a_saved_size_without_a_place_leaves_the_place_to_the_system() {
        let sized = SavedWindow {
            x: None,
            y: None,
            ..saved(0.0, 0.0, 900.0, 600.0)
        };
        let placement = opening(Some(sized), &[PRIMARY_SCREEN]);
        let viewport = native_options(Some(placement), false).viewport;
        assert_eq!(viewport.inner_size, Some(Vec2::new(900.0, 600.0)));
        assert_eq!(viewport.position, None);
    }

    #[test]
    fn a_maximized_window_keeps_its_size_from_before() {
        let before = saved(100.0, 50.0, 900.0, 600.0);
        let remembered = remembered_window(&viewport(true, false), CONTENT, 1.0, Some(before));
        assert_eq!(
            remembered,
            Some(SavedWindow {
                maximized: true,
                ..before
            })
        );
    }

    #[test]
    fn a_minimized_window_changes_nothing() {
        let before = saved(100.0, 50.0, 900.0, 600.0);
        assert_eq!(
            remembered_window(&viewport(false, true), CONTENT, 1.0, Some(before)),
            Some(before)
        );
    }

    fn pixel(icon: &IconData, x: u32, y: u32) -> [u8; 4] {
        let start = ((y * icon.width + x) * 4) as usize;
        icon.rgba[start..start + 4].try_into().expect("four bytes")
    }

    /// Not every Linux graphics driver offers Mailbox or Vulkan.
    #[cfg(not(windows))]
    #[test]
    fn linux_takes_what_the_driver_offers() {
        let options = native_options(None, false).wgpu_options;
        assert_eq!(options.surface.present_mode, wgpu::PresentMode::AutoVsync);
        let egui_wgpu::WgpuSetup::CreateNew(setup) = options.wgpu_setup else {
            panic!("a new setup is created");
        };
        let backends = setup.instance_descriptor.backends;
        assert!(backends.contains(wgpu::Backends::VULKAN | wgpu::Backends::GL));
    }

    #[cfg(windows)]
    #[test]
    fn presentation_is_mailbox_with_one_queued_frame() {
        let options = native_options(None, false);
        let surface = options.wgpu_options.surface;
        assert_eq!(surface.present_mode, wgpu::PresentMode::Mailbox);
        assert_eq!(surface.desired_maximum_frame_latency, Some(1));
    }

    #[cfg(windows)]
    #[test]
    fn the_backend_is_dx12() {
        let options = native_options(None, false);
        let egui_wgpu::WgpuSetup::CreateNew(setup) = options.wgpu_options.wgpu_setup else {
            panic!("a new setup is created");
        };
        assert_eq!(setup.instance_descriptor.backends, wgpu::Backends::DX12);
    }

    const LOW_SCREEN: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1536.0, 816.0));
    const LARGE_SCREEN: Rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(2560.0, 1400.0));

    fn outer_bottom(placement: Placement) -> f32 {
        corner(placement).y + placement.inner_size.y + WINDOW_FRAME.y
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
        assert!(corner(placement).y >= LOW_SCREEN.min.y);
        assert_eq!(placement.inner_size.x, INITIAL_SIZE.x);
    }

    #[test]
    fn the_window_keeps_its_size_and_is_centred_on_a_large_screen() {
        let placement = initial_placement(LARGE_SCREEN);
        assert_eq!(placement.inner_size, INITIAL_SIZE);
        let outer = INITIAL_SIZE + WINDOW_FRAME;
        assert_eq!(corner(placement), LARGE_SCREEN.center() - outer / 2.0);
    }

    #[test]
    fn the_window_never_opens_below_its_minimum_size() {
        let tiny = Rect::from_min_max(Pos2::new(100.0, 50.0), Pos2::new(700.0, 500.0));
        let placement = initial_placement(tiny);
        assert_eq!(placement.inner_size, MINIMUM_SIZE);
        assert_eq!(corner(placement), tiny.min);
    }

    #[test]
    fn the_options_open_the_window_at_its_placement() {
        let placement = initial_placement(LOW_SCREEN);
        let viewport = native_options(Some(placement), false).viewport;
        assert_eq!(viewport.inner_size, Some(placement.inner_size));
        assert_eq!(viewport.position, placement.position);
    }

    #[test]
    fn the_window_has_a_title_a_minimum_size_and_an_icon() {
        let viewport = native_options(None, false).viewport;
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
