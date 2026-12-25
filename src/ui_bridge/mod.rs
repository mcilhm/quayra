pub mod dock_vm;
pub mod flyout_vm;
pub mod launcher_vm;
pub mod status_vm;

use slint::{Image, Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};

use crate::brand_icon::brand_icon;
use crate::features::config::schema::IconStyle;
use crate::icon_look::IconLook;
use crate::os::traits::RgbaIcon;
use crate::ThemeTokens;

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

/// Changes a list in place. A new model would build every row again, and the control with
/// the keyboard focus would lose it.
pub fn update_rows<T: Clone + 'static>(current: ModelRc<T>, rows: Vec<T>) -> ModelRc<T> {
    let Some(model) = current.as_any().downcast_ref::<VecModel<T>>() else {
        return ModelRc::new(VecModel::from(rows));
    };
    while model.row_count() > rows.len() {
        model.remove(model.row_count() - 1);
    }
    for (index, row) in rows.into_iter().enumerate() {
        if index < model.row_count() {
            model.set_row_data(index, row);
        } else {
            model.push(row);
        }
    }
    current
}

/// Physical pixels for a square of `logical` pixels, rounded the way the `.slint` files do.
pub fn physical_size(logical: f64, scale: f64) -> u32 {
    (logical * scale).round().max(1.0) as u32
}

/// The style with the colors of the theme. Two equal looks draw the same icons.
pub fn icon_look(theme: &ThemeTokens, style: IconStyle) -> IconLook {
    match style {
        IconStyle::Original | IconStyle::Monochrome => IconLook {
            style,
            ..Default::default()
        },
        IconStyle::Rounded | IconStyle::Circle | IconStyle::Accent => {
            let accent = theme.get_accent();
            IconLook {
                style,
                dark: theme.get_dark_mode(),
                accent: [accent.red(), accent.green(), accent.blue()],
            }
        }
    }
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

    #[test]
    fn lists_change_in_place() {
        let first = update_rows(ModelRc::default(), vec![1, 2, 3]);
        for rows in [vec![4, 5], vec![6, 7, 8, 9], vec![]] {
            let same = update_rows(first.clone(), rows.clone());
            assert!(same == first);
            assert_eq!(first.iter().collect::<Vec<_>>(), rows);
        }
    }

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
        // Start, four pins, and two places, in two groups.
        assert_eq!(
            dock_vm::dock_rest_width(4, 4, &dock),
            32 + 7 * 48 + 6 * 3 + 13
        );
        // Two open apps without a pin form a group of their own.
        assert_eq!(
            dock_vm::dock_rest_width(6, 4, &dock),
            32 + 9 * 48 + 8 * 3 + 2 * 13
        );
        // Nothing follows the pins, so no line does either.
        let pins_only = crate::features::config::schema::DockConfig {
            show_start: false,
            show_downloads: false,
            show_recycle_bin: false,
            ..dock.clone()
        };
        assert_eq!(
            dock_vm::dock_rest_width(4, 4, &pins_only),
            32 + 4 * 48 + 3 * 3
        );
        assert_eq!(dock_vm::dock_rest_width(0, 0, &pins_only), 32);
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
