pub mod dock_vm;
pub mod flyout_vm;
pub mod launcher_vm;
pub mod status_vm;

use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer};

use crate::brand_icon::brand_icon;
use crate::os::traits::RgbaIcon;

pub fn rgba_icon_to_slint_image(icon: &RgbaIcon) -> Image {
    if icon.width == 0
        || icon.height == 0
        || icon.data.len() != (icon.width as usize) * (icon.height as usize) * 4
    {
        return Image::default();
    }
    let buffer =
        SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&icon.data, icon.width, icon.height);
    Image::from_rgba8(buffer)
}

pub fn icon_model(icons: &[RgbaIcon]) -> ModelRc<Image> {
    let images: Vec<Image> = icons.iter().map(rgba_icon_to_slint_image).collect();
    ModelRc::from(images.as_slice())
}

/// Physical pixels for a square of `logical` pixels, rounded the way the `.slint` files do.
pub fn physical_size(logical: f64, scale: f64) -> u32 {
    (logical * scale).round().max(1.0) as u32
}

pub fn brand_image(dark: bool, logical: f64, scale: f64) -> Image {
    rgba_icon_to_slint_image(&brand_icon(dark, physical_size(logical, scale)))
}

pub fn extract_initial_glyph(title: &str) -> String {
    let trimmed = title.trim();
    if trimmed.starts_with('=') {
        return "=".to_string();
    }
    trimmed
        .chars()
        .find(|c| c.is_alphanumeric())
        .or_else(|| trimmed.chars().next())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "Q".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::launcher::{LauncherRow, RowCategory};

    #[test]
    fn maps_launcher_rows_and_dock_width_accurately() {
        assert_eq!(extract_initial_glyph("Visual Studio Code"), "V");
        assert_eq!(extract_initial_glyph("= 6000"), "=");

        let row = LauncherRow {
            category: RowCategory::Calculator,
            title: "= 6000".to_string(),
            subtitle: "125 * 48".to_string(),
            icon_source: None,
            command: None,
            pending_confirm: false,
        };
        let ui_row = launcher_vm::map_row_to_ui(&row, None);
        assert_eq!(ui_row.category.as_str(), "Calculator");
        assert!(!ui_row.has_icon && !ui_row.glyph.is_empty());

        let mut dock = crate::features::config::schema::DockConfig::default();
        // Start, four pins, two places, and the launcher, in two groups.
        assert_eq!(
            dock_vm::dock_rest_width(4, 4, &dock),
            32 + 8 * 48 + 7 * 3 + 13
        );
        // Two open apps without a pin form a group of their own.
        assert_eq!(
            dock_vm::dock_rest_width(6, 4, &dock),
            32 + 10 * 48 + 9 * 3 + 2 * 13
        );
        assert_eq!(
            dock_vm::dock_full_width(4, 4, &dock),
            dock_vm::dock_rest_width(4, 4, &dock) + 40
        );
        assert_eq!(dock_vm::dock_icon_sizes(&dock, 1.25), [45, 50, 55, 60, 65]);
        dock.magnification = false;
        assert_eq!(
            dock_vm::dock_full_width(4, 4, &dock),
            dock_vm::dock_rest_width(4, 4, &dock)
        );
        assert_eq!(dock_vm::dock_icon_sizes(&dock, 1.25), [45]);
    }
}
