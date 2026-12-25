use slint::{ComponentHandle, ModelRc, SharedString};

use crate::features::config::schema::{DockConfig, DockStyle, IndicatorStyle};
use crate::features::dock::DockModel;
use crate::icon_look::{start_logo, IconLook};
use crate::icon_scaling::folder_icon;
use crate::os::traits::PlatformServices;
use crate::ui_bridge::{extract_initial_glyph, icon_look, icon_model, physical_size, update_rows};
use crate::{DockIndicator, DockItemData, DockItemKind, DockShape, DockWindow, ThemeTokens};

/// Fixed places shown after the apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockExtra {
    Downloads,
    RecycleBin,
}

impl DockExtra {
    pub fn target(self) -> &'static str {
        match self {
            Self::Downloads => "shell:Downloads",
            Self::RecycleBin => "shell:RecycleBinFolder",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Downloads => "Downloads",
            Self::RecycleBin => "Recycle Bin",
        }
    }

    fn kind(self) -> DockItemKind {
        match self {
            Self::Downloads => DockItemKind::Downloads,
            Self::RecycleBin => DockItemKind::RecycleBin,
        }
    }
}

pub fn dock_extras(dock: &DockConfig) -> Vec<DockExtra> {
    [
        (dock.show_downloads, DockExtra::Downloads),
        (dock.show_recycle_bin, DockExtra::RecycleBin),
    ]
    .into_iter()
    .filter_map(|(shown, extra)| shown.then_some(extra))
    .collect()
}

pub fn dock_logical_height(dock: &DockConfig) -> u32 {
    dock.magnified_size() + 62 + dock.margin_bottom()
}

/// From the top of the glass strip to the bottom of the window; the rest is headroom.
pub fn dock_strip_height(dock: &DockConfig) -> u32 {
    dock.icon_size() + 22 + dock.margin_bottom()
}

/// Strip width at rest. Must match the paddings and spacing in `dock_window.slint`.
pub fn dock_rest_width(item_count: usize, pin_count: usize, dock: &DockConfig) -> u32 {
    let start_button = usize::from(dock.show_start);
    let extras = dock_extras(dock).len();
    let count = (start_button + item_count + extras) as u32;
    let padding = 32;
    let icons = count * (dock.icon_size() + 4);
    let gaps = count.saturating_sub(1) * 3;
    let has_unpinned = pin_count > 0 && item_count > pin_count;
    let separators = (u32::from(extras > 0) + u32::from(has_unpinned)) * 13;
    padding + icons + gaps + separators
}

/// Widest strip while magnified: the falloff in `dock_icon.slint` adds up to 2.5 icons of growth.
pub fn dock_full_width(item_count: usize, pin_count: usize, dock: &DockConfig) -> u32 {
    let growth = (dock.magnified_size() - dock.icon_size()) * 5;
    dock_rest_width(item_count, pin_count, dock) + growth.div_ceil(2)
}

/// Pixel sizes to prepare for each icon, from resting to fully magnified. The renderer then
/// always finds one that needs little or no scaling.
pub fn dock_icon_sizes(dock: &DockConfig, scale: f64) -> Vec<u32> {
    const STEPS: u32 = 4;
    // An icon leaves 4 px around it.
    let rest = physical_size(f64::from(dock.icon_size() - 8), scale);
    let full = physical_size(f64::from(dock.magnified_size() - 8), scale);
    if rest == full {
        return vec![rest];
    }
    (0..=STEPS)
        .map(|step| rest + ((full - rest) * step + STEPS / 2) / STEPS)
        .collect()
}

pub fn build_dock_items(
    dock_model: &DockModel,
    sizes: &[u32],
    look: IconLook,
    platform: &mut dyn PlatformServices,
) -> Vec<DockItemData> {
    dock_model
        .pins()
        .iter()
        .map(|pin| {
            let (kind, icons) = if pin.items.is_empty() {
                let icons = look.draw(sizes, |sizes| platform.load_icon(&pin.target, sizes));
                (DockItemKind::App, icons)
            } else {
                let contents: Vec<_> = pin
                    .items
                    .iter()
                    .take(4)
                    .flat_map(|item| platform.load_icon(&item.target, &[96]))
                    .collect();
                let folder = folder_icon(&contents);
                let resized =
                    |sizes: &[u32]| sizes.iter().map(|size| folder.resized(*size)).collect();
                (DockItemKind::Folder, look.draw(sizes, resized))
            };
            DockItemData {
                name: SharedString::from(pin.name.as_str()),
                initial: SharedString::from(extract_initial_glyph(&pin.name)),
                icons: icon_model(&icons),
                pinned: true,
                kind,
                ..Default::default()
            }
        })
        .collect()
}

/// Updates rows in place so an ongoing hover, drag, or menu keeps its element.
pub fn sync_dock_items(dock_win: &DockWindow, rows: Vec<DockItemData>) {
    dock_win.set_items(update_rows(dock_win.get_items(), rows));
}

pub fn apply_dock_view_state(
    dock_win: &DockWindow,
    dock_model: &DockModel,
    dock: &DockConfig,
    scale: f64,
    platform: &mut dyn PlatformServices,
) {
    let sizes = dock_icon_sizes(dock, scale);
    let look = icon_look(&dock_win.global::<ThemeTokens>(), dock.icon_style);
    dock_win.set_icon_box_size(dock.icon_size() as f32);
    dock_win.set_magnified_size(dock.magnified_size() as f32);
    dock_win.set_pin_count(dock_model.pins().len() as i32);
    dock_win.set_show_start(dock.show_start);
    dock_win.set_shape(match dock.style {
        DockStyle::Floating | DockStyle::Glass => DockShape::Strip,
        DockStyle::Solid => DockShape::Solid,
        DockStyle::Capsule => DockShape::Capsule,
        DockStyle::Panel => DockShape::Panel,
        DockStyle::Clear => DockShape::Clear,
    });
    dock_win.set_indicator(match dock.indicator {
        IndicatorStyle::Dash => DockIndicator::Dash,
        IndicatorStyle::Dot => DockIndicator::Dot,
        IndicatorStyle::Tile => DockIndicator::Tile,
    });
    dock_win.set_bounces(dock.launch_bounce);
    let logo = look.draw(&sizes, |sizes| {
        sizes.iter().map(|size| start_logo(*size)).collect()
    });
    dock_win.set_start_icons(icon_model(&logo));
    sync_dock_items(
        dock_win,
        build_dock_items(dock_model, &sizes, look, platform),
    );
    dock_win.set_show_tooltips_for_open_apps(!dock.window_previews);
    sync_dock_extras(dock_win, dock, scale, platform);
}

/// Also refreshes the Recycle Bin icon, which shows whether it is empty.
pub fn sync_dock_extras(
    dock_win: &DockWindow,
    dock: &DockConfig,
    scale: f64,
    platform: &mut dyn PlatformServices,
) {
    let sizes = dock_icon_sizes(dock, scale);
    let look = icon_look(&dock_win.global::<ThemeTokens>(), dock.icon_style);
    let rows: Vec<DockItemData> = dock_extras(dock)
        .into_iter()
        .map(|extra| DockItemData {
            name: extra.label().into(),
            initial: extract_initial_glyph(extra.label()).into(),
            icons: icon_model(
                &look.draw(&sizes, |sizes| platform.load_icon(extra.target(), sizes)),
            ),
            kind: extra.kind(),
            ..Default::default()
        })
        .collect();
    dock_win.set_extras(ModelRc::from(rows.as_slice()));
}
