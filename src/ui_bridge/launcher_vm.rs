use slint::{Image, ModelRc, SharedString, VecModel};

use crate::features::clipboard_history::Clip;
use crate::features::launcher::{LauncherMode, LauncherRow, LauncherState, RowCategory};
use crate::features::system_commands::SystemCommandId;
use crate::os::traits::{PlatformServices, WindowPlacement};
use crate::os::windows::images::preview;
use crate::os::windows::pictures::PictureStore;
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image};
use crate::{KeyHint, LauncherRowData, LauncherWindow};

pub const LAUNCHER_LOGICAL_WIDTH: u32 = 700;
pub const LAUNCHER_LOGICAL_HEIGHT: u32 = 516;
/// Matches `result_item.slint`.
const ICON_SIZE: f64 = 28.0;

fn category_label(category: RowCategory) -> &'static str {
    match category {
        RowCategory::Calculator => "Kalkulator",
        RowCategory::System => "Perintah",
        RowCategory::App => "Aplikasi",
        RowCategory::File => "File",
        RowCategory::Link => "Web",
        RowCategory::Text => "Teks",
        RowCategory::Image => "Gambar",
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
        Some(SystemCommandId::QuitQuayra) => "\u{e711}",
        None => match row.category {
            RowCategory::Calculator => "\u{e8ef}",
            RowCategory::Link => "\u{e774}",
            RowCategory::Text => "\u{e8e4}",
            RowCategory::File => "\u{e8a5}",
            RowCategory::Image => "\u{e8b9}",
            RowCategory::System | RowCategory::App => "\u{ecaa}",
        },
    }
}

pub fn map_row_to_ui(row: &LauncherRow, icon: Option<Image>) -> LauncherRowData {
    LauncherRowData {
        title: row.title.as_str().into(),
        subtitle: row.subtitle.as_str().into(),
        category: category_label(row.category).into(),
        glyph: glyph(row).into(),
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
            "Cari aplikasi, file, atau perintah",
            hints(&[("Jalankan", "Enter"), ("Tutup", "Esc")]),
            "Tidak ada yang cocok",
            "Coba kata lain, atau hitungan seperti 125 * 48",
        ),
        LauncherMode::Clipboard => (
            "Riwayat clipboard",
            "\u{e77f}",
            "Cari teks, gambar, atau file yang pernah disalin",
            hints(&[
                ("Tempel", "Enter"),
                ("Salin", "Ctrl Enter"),
                ("Hapus", "Ctrl Del"),
                ("Kembali", "Esc"),
            ]),
            "Belum ada isi",
            "Yang Anda salin akan muncul di sini",
        ),
        LauncherMode::Files => (
            "Cari file",
            "\u{e8b7}",
            "Cari file atau folder",
            hints(&[
                ("Buka", "Enter"),
                ("Tampilkan di folder", "Ctrl Enter"),
                ("Kembali", "Esc"),
            ]),
            if state.query().is_empty() {
                "Ketik nama file atau folder"
            } else {
                "File tidak ditemukan"
            },
            "Folder lain bisa ditambahkan di bagian [files] pada config.toml",
        ),
    };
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
    pictures: &PictureStore,
) {
    launcher_win.set_has_detail(clip.is_some());
    let mut picture = Image::default();
    let text = match clip {
        Some(Clip::Text(text)) => text.chars().take(DETAIL_CHARACTERS).collect(),
        Some(Clip::Files(paths)) => paths.join("\n"),
        Some(Clip::Image(image)) => {
            let shown = pictures.load(&image.id).and_then(|png| {
                preview(
                    &png,
                    physical_size(DETAIL_SIZE.0, scale),
                    physical_size(DETAIL_SIZE.1, scale),
                )
            });
            match shown {
                Some(shown) => {
                    picture = rgba_icon_to_slint_image(&shown);
                    String::new()
                }
                None => "Gambar ini sudah tidak tersimpan.".to_string(),
            }
        }
        None => String::new(),
    };
    launcher_win.set_detail_text(text.into());
    launcher_win.set_detail_image(picture);
    launcher_win.set_detail_info(
        clip.map(|clip| match clip {
            Clip::Image(_) => clip.title(),
            _ => clip.description(),
        })
        .unwrap_or_default()
        .into(),
    );
}
