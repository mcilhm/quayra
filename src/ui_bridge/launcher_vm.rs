use slint::{Image, ModelRc, SharedString, VecModel};

use crate::features::clipboard_history::Clip;
use crate::features::config::schema::BarItem;
use crate::features::launcher::{LauncherMode, LauncherRow, LauncherState, RowCategory};
use crate::features::system_commands::SystemCommandId;
use crate::os::traits::{PlatformServices, WindowPlacement};
use crate::os::windows::clip_images::ClipImageStore;
use crate::os::windows::images::preview;
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image};
use crate::{KeyHint, LauncherRowData, LauncherWindow};

pub const LAUNCHER_LOGICAL_WIDTH: u32 = 700;
pub const LAUNCHER_LOGICAL_HEIGHT: u32 = 516;
/// Matches `result_item.slint`.
const ICON_SIZE: f64 = 28.0;

fn category_label(category: RowCategory) -> &'static str {
    match category {
        RowCategory::Calculator => "Calculator",
        RowCategory::System => "Command",
        RowCategory::App => "App",
        RowCategory::Window => "Open window",
        RowCategory::File => "File",
        RowCategory::Link => "Web",
        RowCategory::Text => "Text",
        RowCategory::Image => "Image",
    }
}

/// Symbols from "Segoe Fluent Icons" and "Segoe MDL2 Assets" for rows without an own icon.
fn glyph(row: &LauncherRow) -> &'static str {
    match row.command {
        Some(SystemCommandId::ClipboardHistory) => "\u{e77f}",
        Some(SystemCommandId::SearchFiles) => "\u{e8b7}",
        Some(SystemCommandId::ArrangeWindow(placement)) => match placement {
            WindowPlacement::LeftHalf => "\u{e90c}",
            WindowPlacement::RightHalf => "\u{e90d}",
            WindowPlacement::BottomHalf => "\u{e90e}",
            WindowPlacement::TopHalf => "\u{e78b}",
            WindowPlacement::Maximize => "\u{e922}",
            WindowPlacement::Center => "\u{e73f}",
            WindowPlacement::Restore => "\u{e923}",
        },
        Some(SystemCommandId::LockScreen) => "\u{e72e}",
        Some(SystemCommandId::Sleep) => "\u{e708}",
        Some(SystemCommandId::RestartWindows) => "\u{e777}",
        Some(SystemCommandId::ToggleTheme) => "\u{e793}",
        Some(SystemCommandId::ReloadConfig) => "\u{e72c}",
        Some(SystemCommandId::EditConfig) => "\u{e70f}",
        Some(SystemCommandId::ClearClipboardHistory) => "\u{e74d}",
        Some(SystemCommandId::OpenSettings) => "\u{e713}",
        Some(SystemCommandId::OpenPanel(item)) => match item {
            BarItem::System => "\u{e7e8}",
            BarItem::Status => "\u{e9e9}",
            BarItem::Shelf => "\u{e8b7}",
            BarItem::Tray => "\u{e71d}",
            BarItem::Notifications => "\u{ea8f}",
            _ => "\u{e787}",
        },
        Some(SystemCommandId::QuitQuayra) => "\u{e711}",
        None => match row.category {
            RowCategory::Calculator => "\u{e8ef}",
            RowCategory::Link => "\u{e774}",
            RowCategory::Text => "\u{e8e4}",
            RowCategory::File => "\u{e8a5}",
            RowCategory::Image => "\u{e8b9}",
            RowCategory::Window => "\u{e737}",
            RowCategory::System | RowCategory::App => "\u{ecaa}",
        },
    }
}

/// An index into `tiles` in `tokens.slint`.
fn hue(category: RowCategory) -> i32 {
    match category {
        RowCategory::Calculator | RowCategory::File => 1,
        RowCategory::System => 5,
        RowCategory::App | RowCategory::Window => 7,
        RowCategory::Link => 4,
        RowCategory::Text => 3,
        RowCategory::Image => 6,
    }
}

pub fn map_row_to_ui(row: &LauncherRow, icon: Option<Image>) -> LauncherRowData {
    LauncherRowData {
        title: row.title.as_str().into(),
        subtitle: row.subtitle.as_str().into(),
        category: category_label(row.category).into(),
        glyph: glyph(row).into(),
        hue: hue(row.category),
        has_icon: icon.is_some(),
        icon: icon.unwrap_or_default(),
        pending_confirm: row.pending_confirm,
    }
}

pub fn sync_launcher_rows(
    rows_model: &VecModel<LauncherRowData>,
    state: &LauncherState,
    scale: f64,
    platform: &mut dyn PlatformServices,
) {
    let size = [physical_size(ICON_SIZE, scale)];
    let mapped: Vec<LauncherRowData> = state
        .rows()
        .iter()
        .map(|row| {
            let icon = row
                .icon_source
                .as_deref()
                .and_then(|source| platform.load_icon(source, &size).pop())
                .map(|icon| rgba_icon_to_slint_image(&icon));
            map_row_to_ui(row, icon)
        })
        .collect();
    rows_model.set_vec(mapped);
}

pub fn sync_launcher_mode(launcher_win: &LauncherWindow, state: &LauncherState) {
    let hints = |pairs: &[(&str, &str)]| -> ModelRc<KeyHint> {
        let rows: Vec<KeyHint> = pairs
            .iter()
            .map(|(action, keys)| KeyHint {
                keys: (*keys).into(),
                action: (*action).into(),
            })
            .collect();
        ModelRc::from(rows.as_slice())
    };
    let (name, glyph, placeholder, keys, empty_title, empty_hint) = match state.mode() {
        LauncherMode::Everything => (
            "Quayra",
            "\u{e721}",
            "Search apps, windows, files, or commands",
            hints(&[("Run", "Enter"), ("Close", "Esc")]),
            "No results",
            "Try another word, or a calculation such as 125 * 48",
        ),
        LauncherMode::Clipboard => (
            "Clipboard history",
            "\u{e77f}",
            "Search copied text, images, or files",
            hints(&[
                ("Paste", "Enter"),
                ("Copy", "Ctrl Enter"),
                ("Delete", "Ctrl Del"),
                ("Back", "Esc"),
            ]),
            "Nothing copied yet",
            "Things you copy appear here",
        ),
        LauncherMode::Files => (
            "Search files",
            "\u{e8b7}",
            "Search files or folders",
            hints(&[
                ("Open", "Enter"),
                ("Show in folder", "Ctrl Enter"),
                ("Back", "Esc"),
            ]),
            if state.query().is_empty() {
                "Type a file or folder name"
            } else {
                "No files found"
            },
            "Add more folders under [files] in config.toml",
        ),
    };
    launcher_win.set_browses(state.is_idle());
    launcher_win.set_mode_name(name.into());
    launcher_win.set_glyph(glyph.into());
    launcher_win.set_placeholder(placeholder.into());
    launcher_win.set_hints(keys);
    launcher_win.set_empty_title(empty_title.into());
    launcher_win.set_empty_hint(empty_hint.into());
    launcher_win.set_selected_index(state.selected_index() as i32);
    launcher_win.set_banner_text(SharedString::from(state.banner().unwrap_or("")));
}

/// Matches the detail view in `launcher_window.slint`.
const DETAIL_SIZE: (f64, f64) = (358.0, 350.0);
const DETAIL_CHARACTERS: usize = 3_000;

/// Shows the selected entry of the clipboard history in full.
pub fn sync_clip_detail(
    launcher_win: &LauncherWindow,
    clip: Option<&Clip>,
    scale: f64,
    images: &ClipImageStore,
) {
    launcher_win.set_has_detail(clip.is_some());
    let mut shown_image = Image::default();
    let text = match clip {
        Some(Clip::Text(text)) => text.chars().take(DETAIL_CHARACTERS).collect(),
        Some(Clip::Files(paths)) => paths.join("\n"),
        Some(Clip::Image(image)) => {
            let shown = images.load(&image.id).and_then(|png| {
                preview(
                    &png,
                    physical_size(DETAIL_SIZE.0, scale),
                    physical_size(DETAIL_SIZE.1, scale),
                )
            });
            match shown {
                Some(shown) => {
                    shown_image = rgba_icon_to_slint_image(&shown);
                    String::new()
                }
                None => "This image is no longer saved.".to_string(),
            }
        }
        None => String::new(),
    };
    launcher_win.set_detail_text(text.into());
    launcher_win.set_detail_image(shown_image);
}
