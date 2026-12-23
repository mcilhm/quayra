use slint::{Model, ModelRc, SharedString, VecModel};

use crate::features::config::schema::DockConfig;
use crate::features::dock::DockModel;
use crate::os::traits::PlatformServices;
use crate::ui_bridge::{extract_initial_glyph, rgba_icon_to_slint_image};
use crate::{DockItemData, DockWindow};

/// Icons after the separator that are not part of the item model.
const TRAILING_ICONS: u32 = 1;

pub fn dock_logical_height(dock: &DockConfig) -> u32 {
    dock.magnified_size() + 62
}

/// Height of the glass strip including its shadow margin; the rest of the window is headroom.
pub fn dock_strip_height(dock: &DockConfig) -> u32 {
    dock.icon_size() + 22
}

/// Strip width at rest. Must match the paddings and spacing in `dock_window.slint`.
pub fn dock_rest_width(item_count: usize, dock: &DockConfig) -> u32 {
    let items = item_count as u32;
    let padding = 32;
    let separator = 9;
    let icons = (items + TRAILING_ICONS) * (dock.icon_size() + 4);
    let gaps = (items + TRAILING_ICONS) * 3;
    padding + icons + separator + gaps
}

/// Widest strip while magnified: the falloff in `dock_icon.slint` adds up to 2.5 icons of growth.
pub fn dock_full_width(item_count: usize, dock: &DockConfig) -> u32 {
    let growth = (dock.magnified_size() - dock.icon_size()) * 5;
    dock_rest_width(item_count, dock) + growth.div_ceil(2)
}

pub fn build_dock_items(
    dock_model: &DockModel,
    platform: &mut dyn PlatformServices,
) -> Vec<DockItemData> {
    dock_model
        .pins()
        .iter()
        .map(|pin| {
            let icon = platform
                .load_icon(&pin.target, 48)
                .map(|rgba| rgba_icon_to_slint_image(&rgba));
            DockItemData {
                name: SharedString::from(pin.name.as_str()),
                initial: SharedString::from(extract_initial_glyph(&pin.name)),
                has_icon: icon.is_some(),
                icon: icon.unwrap_or_default(),
                pinned: true,
                ..Default::default()
            }
        })
        .collect()
}

/// Updates rows in place so an ongoing hover, drag, or menu keeps its element.
pub fn sync_dock_items(dock_win: &DockWindow, rows: Vec<DockItemData>) {
    let current = dock_win.get_items();
    let Some(model) = current.as_any().downcast_ref::<VecModel<DockItemData>>() else {
        dock_win.set_items(ModelRc::new(VecModel::from(rows)));
        return;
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
}

pub fn apply_dock_view_state(
    dock_win: &DockWindow,
    dock_model: &DockModel,
    dock: &DockConfig,
    brand_icon: slint::Image,
    platform: &mut dyn PlatformServices,
) {
    dock_win.set_icon_box_size(dock.icon_size() as f32);
    dock_win.set_magnified_size(dock.magnified_size() as f32);
    dock_win.set_pin_count(dock_model.pins().len() as i32);
    dock_win.set_brand_icon(brand_icon);
    sync_dock_items(dock_win, build_dock_items(dock_model, platform));
}
