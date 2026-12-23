use std::rc::Rc;

use slint::{ModelRc, SharedString, VecModel};

use crate::features::dock::DockModel;
use crate::os::traits::PlatformServices;
use crate::ui_bridge::{extract_initial_glyph, rgba_icon_to_slint_image};
use crate::{DockItemData, DockWindow};

pub fn dock_logical_height(icon_size_px: u32) -> u32 {
    icon_size_px.clamp(32, 64) + 62
}

pub fn compute_dock_logical_width(pin_count: usize, icon_size_px: u32) -> u32 {
    let clamped_icon = icon_size_px.clamp(32, 64);
    let total_icons = (pin_count as u32) + 1;
    let item_width = clamped_icon + 4;
    let separator_width = 9;
    let gaps = (pin_count as u32 + 1) * 3;
    let outer_and_inner_padding = 16 + 16;
    outer_and_inner_padding + (total_icons * item_width) + separator_width + gaps
}

pub fn build_dock_items_model(
    dock_model: &DockModel,
    platform: &mut dyn PlatformServices,
) -> ModelRc<DockItemData> {
    let items: Vec<DockItemData> = dock_model
        .pins()
        .iter()
        .map(|pin| {
            let loaded = platform
                .load_icon(&pin.target, 48)
                .map(|rgba| rgba_icon_to_slint_image(&rgba));
            let has_icon = loaded.is_some();
            DockItemData {
                name: SharedString::from(pin.name.as_str()),
                initial: SharedString::from(extract_initial_glyph(&pin.name)),
                icon: loaded.unwrap_or_default(),
                has_icon,
                ..Default::default()
            }
        })
        .collect();

    ModelRc::from(Rc::new(VecModel::from(items)))
}

pub fn apply_dock_view_state(
    dock_win: &DockWindow,
    dock_model: &DockModel,
    icon_size_px: u32,
    brand_icon: slint::Image,
    platform: &mut dyn PlatformServices,
) -> u32 {
    let clamped_icon = icon_size_px.clamp(32, 64);
    let logical_width = compute_dock_logical_width(dock_model.pins().len(), clamped_icon);
    let model = build_dock_items_model(dock_model, platform);

    dock_win.set_icon_box_size(clamped_icon as f32);
    dock_win.set_window_width(logical_width as f32);
    dock_win.set_brand_icon(brand_icon);
    dock_win.set_items(model);
    logical_width
}
