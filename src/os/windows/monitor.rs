use std::mem::size_of;

use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

pub fn compute_dock_bounds(
    metrics: &MonitorMetrics,
    logical_width: u32,
    logical_height: u32,
    margin_bottom_logical_px: i32,
    respect_taskbar_work_area: bool,
) -> PhysicalRect {
    let scale = metrics.scale_factor.max(0.5);
    let width = ((logical_width as f64) * scale).round() as i32;
    let height = ((logical_height as f64) * scale).round() as i32;
    let margin = ((margin_bottom_logical_px as f64) * scale).round() as i32;

    let area = if respect_taskbar_work_area {
        metrics.work_rect
    } else {
        metrics.monitor_rect
    };

    let x = area.x + (area.width - width) / 2;
    let y = area.y + area.height - height - margin;

    PhysicalRect {
        x,
        y,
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

pub fn primary_monitor_metrics() -> MonitorMetrics {
    let hmon = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };

    let got_info = unsafe { GetMonitorInfoW(hmon, &mut mi) }.as_bool();

    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let scale_factor = if unsafe {
        GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y)
    }
    .is_ok()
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
    fn dock_bounds_center_horizontally_above_taskbar_work_area_at_150_percent_dpi() {
        let m = sample_150_dpi_metrics();
        let rect = compute_dock_bounds(&m, 400, 92, 10, true);
        assert_eq!(rect.width, 600);
        assert_eq!(rect.height, 138);
        assert_eq!(rect.x, (2880 - 600) / 2);
        assert_eq!(rect.y, 1548 - 138 - 15);
    }

    #[test]
    fn dock_bounds_use_monitor_bottom_when_respect_taskbar_work_area_is_false() {
        let m = sample_150_dpi_metrics();
        let rect = compute_dock_bounds(&m, 400, 92, 10, false);
        assert_eq!(rect.y, 1620 - 138 - 15);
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
}
