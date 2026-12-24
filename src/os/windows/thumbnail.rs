//! Live window thumbnails composed by DWM on top of a Quayra window.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail,
    DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION,
    DWM_TNP_VISIBLE,
};

use super::monitor::PhysicalRect;

pub struct Thumbnail(isize);

impl Thumbnail {
    /// Shows `source` centered inside `area` (client pixels of `host`), keeping its proportions.
    pub fn show(host: HWND, source: HWND, area: PhysicalRect) -> Option<Self> {
        let thumbnail = Self(unsafe { DwmRegisterThumbnail(host, source) }.ok()?);
        let size = unsafe { DwmQueryThumbnailSourceSize(thumbnail.0) }.ok()?;
        let fitted = fit(size.cx, size.cy, area)?;
        let properties = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: fitted.x,
                top: fitted.y,
                right: fitted.x + fitted.width,
                bottom: fitted.y + fitted.height,
            },
            fVisible: true.into(),
            ..Default::default()
        };
        unsafe { DwmUpdateThumbnailProperties(thumbnail.0, &properties) }.ok()?;
        Some(thumbnail)
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.0);
        }
    }
}

fn fit(width: i32, height: i32, area: PhysicalRect) -> Option<PhysicalRect> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let scale = (f64::from(area.width) / f64::from(width))
        .min(f64::from(area.height) / f64::from(height))
        .min(1.0);
    let (w, h) = (
        (f64::from(width) * scale).round() as i32,
        (f64::from(height) * scale).round() as i32,
    );
    Some(PhysicalRect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_keep_their_proportions_and_never_upscale() {
        let area = PhysicalRect {
            x: 10,
            y: 20,
            width: 200,
            height: 100,
        };
        let wide = fit(1920, 540, area).unwrap();
        assert_eq!((wide.x, wide.width, wide.height), (10, 200, 56));
        assert_eq!(wide.y, 20 + (100 - 56) / 2);
        let small = fit(50, 40, area).unwrap();
        assert_eq!((small.width, small.height), (50, 40));
        assert!(fit(0, 0, area).is_none());
    }
}
