pub mod dock_vm;
pub mod launcher_vm;
pub mod status_vm;

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

use crate::brand_icon::{brand_rgba_icon_dark, brand_rgba_icon_light};
use crate::features::config::schema::ThemeMode;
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

pub fn brand_slint_image_for_theme(theme: ThemeMode) -> Image {
    let rgba = if theme.is_dark() {
        brand_rgba_icon_dark()
    } else {
        brand_rgba_icon_light()
    };
    rgba_icon_to_slint_image(&rgba)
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
    fn converts_brand_rgba_icons_into_64x64_slint_images() {
        let light = brand_slint_image_for_theme(ThemeMode::Light);
        assert_eq!(light.size().width, 64);
        assert_eq!(light.size().height, 64);

        let dark = brand_slint_image_for_theme(ThemeMode::Dark);
        assert_eq!(dark.size().width, 64);
        assert_eq!(dark.size().height, 64);
    }

    #[test]
    fn maps_launcher_rows_and_dock_width_accurately() {
        assert_eq!(extract_initial_glyph("Visual Studio Code"), "V");
        assert_eq!(extract_initial_glyph("= 6000"), "=");
        assert_eq!(
            launcher_vm::category_badge_text(RowCategory::Calculator),
            "CALC"
        );
        assert_eq!(launcher_vm::category_badge_text(RowCategory::System), "SYS");
        assert_eq!(launcher_vm::category_badge_text(RowCategory::App), "APP");

        let row = LauncherRow {
            category: RowCategory::Calculator,
            title: "= 6000".to_string(),
            subtitle: "125 * 48".to_string(),
            icon_source: None,
            use_brand_icon: false,
            pending_confirm: false,
        };
        let ui_row = launcher_vm::map_row_to_ui(&row, None, &Image::default());
        assert_eq!(ui_row.category_badge.as_str(), "CALC");
        assert_eq!(ui_row.initial.as_str(), "=");
        assert!(!ui_row.has_icon);

        let mut dock = crate::features::config::schema::DockConfig::default();
        assert_eq!(dock_vm::dock_rest_width(4, &dock), 32 + 7 * 48 + 9 + 7 * 3);
        dock.show_recycle_bin = false;
        assert_eq!(dock_vm::dock_rest_width(4, &dock), 32 + 6 * 48 + 9 + 6 * 3);
        assert_eq!(
            dock_vm::dock_full_width(4, &dock),
            dock_vm::dock_rest_width(4, &dock) + 40
        );
        dock.magnification = false;
        assert_eq!(
            dock_vm::dock_full_width(4, &dock),
            dock_vm::dock_rest_width(4, &dock)
        );
    }
}
