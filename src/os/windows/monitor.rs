use std::mem::size_of;

use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetCursorPos, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonitorMetrics {
    pub monitor_rect: PhysicalRect,
    pub work_rect: PhysicalRect,
    pub scale_factor: f64,
}

/// Centers the Dock on the bottom edge of `area`; its margin is part of the window.
pub fn compute_dock_bounds(
    area: PhysicalRect,
    scale: f64,
    logical_width: u32,
    logical_height: u32,
) -> PhysicalRect {
    let width = (f64::from(logical_width) * scale).round() as i32;
    let height = (f64::from(logical_height) * scale).round() as i32;
    PhysicalRect {
        x: area.x + (area.width - width) / 2,
        y: area.y + area.height - height,
        width,
        height,
    }
}

pub fn compute_launcher_bounds(
    metrics: &MonitorMetrics,
    logical_width: u32,
    logical_height: u32,
) -> PhysicalRect {
    let scale = metrics.scale_factor.max(0.5);
    let width = ((logical_width as f64) * scale).round() as i32;
    let height = ((logical_height as f64) * scale).round() as i32;

    let area = metrics.work_rect;
    let x = area.x + (area.width - width) / 2;
    let y = area.y + ((area.height as f64) * 0.20).round() as i32;

    PhysicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Moves the Dock above floating docks that do not reserve their screen space.
pub fn avoid_desktop_panels(bounds: PhysicalRect, area: PhysicalRect, scale: f64) -> PhysicalRect {
    let mut panels: Vec<PhysicalRect> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect_desktop_panel),
            LPARAM(&mut panels as *mut Vec<PhysicalRect> as isize),
        );
    }
    let edge_band = (160.0 * scale).round() as i32;
    panels.retain(|panel| {
        panel.height <= edge_band && panel.y + panel.height > area.y + area.height - edge_band
    });
    avoid_overlapping_panels(bounds, area, (8.0 * scale).round() as i32, &mut panels)
}

fn avoid_overlapping_panels(
    mut bounds: PhysicalRect,
    area: PhysicalRect,
    gap: i32,
    panels: &mut [PhysicalRect],
) -> PhysicalRect {
    panels.sort_unstable_by_key(|panel| -(panel.y + panel.height));
    for panel in panels {
        let bottom = panel.y + panel.height;
        if bounds.x < panel.x + panel.width
            && bounds.x + bounds.width > panel.x
            && bounds.y < bottom + gap
            && bounds.y + bounds.height > panel.y - gap
        {
            let y = panel.y - gap - bounds.height;
            if y >= area.y {
                bounds.y = y;
            }
        }
    }
    bounds
}

unsafe extern "system" fn collect_desktop_panel(hwnd: HWND, data: LPARAM) -> BOOL {
    let styles = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let required = WS_EX_TOPMOST.0 | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0;
    if styles & required != required || !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return true.into();
    }
    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process_id)) };
    if process_id == std::process::id() {
        return true.into();
    }

    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_ok() {
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        if height >= 12 && width >= height * 2 {
            unsafe { &mut *(data.0 as *mut Vec<PhysicalRect>) }.push(PhysicalRect {
                x: rect.left,
                y: rect.top,
                width,
                height,
            });
        }
    }
    true.into()
}

/// Usable area of the monitor that shows most of `hwnd`.
pub(super) fn work_area_of(hwnd: HWND) -> PhysicalRect {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return primary_monitor_metrics().work_rect;
    }
    PhysicalRect {
        x: info.rcWork.left,
        y: info.rcWork.top,
        width: info.rcWork.right - info.rcWork.left,
        height: info.rcWork.bottom - info.rcWork.top,
    }
}

/// Physical pixels on the whole desktop.
pub fn pointer_position() -> (i32, i32) {
    let mut point = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut point);
    }
    (point.x, point.y)
}

pub fn primary_monitor_metrics() -> MonitorMetrics {
    let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    let got_info = unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool();

    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let scale_factor =
        if unsafe { GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) }.is_ok()
            && dpi_x > 0
        {
            (dpi_x as f64) / 96.0
        } else {
            let sys_dpi = unsafe { GetDpiForSystem() };
            if sys_dpi > 0 {
                (sys_dpi as f64) / 96.0
            } else {
                1.0
            }
        };

    if got_info {
        MonitorMetrics {
            monitor_rect: PhysicalRect {
                x: mi.rcMonitor.left,
                y: mi.rcMonitor.top,
                width: (mi.rcMonitor.right - mi.rcMonitor.left).max(640),
                height: (mi.rcMonitor.bottom - mi.rcMonitor.top).max(480),
            },
            work_rect: PhysicalRect {
                x: mi.rcWork.left,
                y: mi.rcWork.top,
                width: (mi.rcWork.right - mi.rcWork.left).max(640),
                height: (mi.rcWork.bottom - mi.rcWork.top).max(480),
            },
            scale_factor,
        }
    } else {
        MonitorMetrics {
            monitor_rect: PhysicalRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_rect: PhysicalRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1032,
            },
            scale_factor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_150_dpi_metrics() -> MonitorMetrics {
        MonitorMetrics {
            monitor_rect: PhysicalRect {
                x: 0,
                y: 0,
                width: 2880,
                height: 1620,
            },
            work_rect: PhysicalRect {
                x: 0,
                y: 0,
                width: 2880,
                height: 1548,
            },
            scale_factor: 1.5,
        }
    }

    #[test]
    fn dock_sits_centered_on_the_bottom_of_the_given_area_at_150_percent_dpi() {
        let m = sample_150_dpi_metrics();
        let rect = compute_dock_bounds(m.work_rect, m.scale_factor, 400, 92);
        assert_eq!((rect.width, rect.height), (600, 138));
        assert_eq!(rect.x, (2880 - 600) / 2);
        assert_eq!(rect.y, 1548 - 138);
        let full = compute_dock_bounds(m.monitor_rect, m.scale_factor, 400, 92);
        assert_eq!(full.y, 1620 - 138);
    }

    #[test]
    fn launcher_bounds_center_horizontally_at_upper_fifth_of_monitor() {
        let m = sample_150_dpi_metrics();
        let rect = compute_launcher_bounds(&m, 640, 420);
        assert_eq!(rect.width, 960);
        assert_eq!(rect.height, 630);
        assert_eq!(rect.x, (2880 - 960) / 2);
        assert!(rect.y > 150 && rect.y < 500);
    }

    #[test]
    fn floating_dock_fits_above_an_existing_dock_with_hover_space() {
        let area = PhysicalRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1029,
        };
        let dock = PhysicalRect {
            x: 792,
            y: 917,
            width: 335,
            height: 98,
        };
        let mut panels = [PhysicalRect {
            x: 654,
            y: 958,
            width: 613,
            height: 122,
        }];
        let placed = avoid_overlapping_panels(dock, area, 8, &mut panels);
        assert_eq!(placed.y + placed.height, 950);
        assert_eq!(placed.x, dock.x);
        assert_eq!(panels[0].y, 958);
    }
}
