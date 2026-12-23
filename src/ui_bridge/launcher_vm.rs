use slint::{Image, SharedString, VecModel};

use crate::features::launcher::{LauncherMode, LauncherRow, LauncherState, RowCategory};
use crate::os::traits::PlatformServices;
use crate::ui_bridge::{extract_initial_glyph, rgba_icon_to_slint_image};
use crate::{LauncherRowData, LauncherWindow};

pub const LAUNCHER_LOGICAL_WIDTH: u32 = 656;
pub const LAUNCHER_LOGICAL_HEIGHT: u32 = 484;

pub fn category_badge_text(cat: RowCategory) -> &'static str {
    match cat {
        RowCategory::Calculator => "CALC",
        RowCategory::System => "SYS",
        RowCategory::App => "APP",
        RowCategory::File => "FILE",
        RowCategory::Link => "WEB",
        RowCategory::Text => "TEKS",
    }
}

pub fn map_row_to_ui(
    row: &LauncherRow,
    app_icon: Option<Image>,
    brand_icon: &Image,
) -> LauncherRowData {
    let (icon, has_icon) = if row.use_brand_icon {
        (brand_icon.clone(), true)
    } else if let Some(img) = app_icon {
        (img, true)
    } else {
        (Image::default(), false)
    };

    LauncherRowData {
        title: SharedString::from(row.title.as_str()),
        subtitle: SharedString::from(row.subtitle.as_str()),
        category_badge: SharedString::from(category_badge_text(row.category)),
        initial: SharedString::from(extract_initial_glyph(&row.title)),
        icon,
        has_icon,
        pending_confirm: row.pending_confirm,
    }
}

pub fn sync_launcher_rows(
    rows_model: &VecModel<LauncherRowData>,
    state: &LauncherState,
    brand_icon: &Image,
    platform: &mut dyn PlatformServices,
) {
    let mapped: Vec<LauncherRowData> = state
        .rows()
        .iter()
        .map(|row| {
            let app_icon = row
                .icon_source
                .as_deref()
                .and_then(|src| platform.load_icon(src, 32))
                .map(|rgba| rgba_icon_to_slint_image(&rgba));
            map_row_to_ui(row, app_icon, brand_icon)
        })
        .collect();

    rows_model.set_vec(mapped);
}

pub fn sync_launcher_mode(launcher_win: &LauncherWindow, state: &LauncherState) {
    let (placeholder, hints, empty_title, empty_hint) = match state.mode() {
        LauncherMode::Everything => (
            "Cari aplikasi, file, hitung (mis. 125 * 48), atau ketik perintah...",
            "↑↓ Navigasi  ·  Enter Jalankan  ·  Esc Tutup",
            "Tidak ada yang cocok",
            "Coba kata lain, hitungan (mis. 125 * 48), atau perintah sistem",
        ),
        LauncherMode::Clipboard => (
            "Cari teks yang pernah disalin...",
            "Enter Tempel  ·  Ctrl+Enter Salin  ·  Ctrl+Del Hapus  ·  Esc Kembali",
            "Tidak ada teks",
            "Teks yang Anda salin akan muncul di sini",
        ),
        LauncherMode::Files => (
            "Cari file atau folder...",
            "Enter Buka  ·  Ctrl+Enter Tampilkan di folder  ·  Esc Kembali",
            if state.query().is_empty() {
                "Ketik nama file atau folder"
            } else {
                "File tidak ditemukan"
            },
            "Folder lain bisa ditambahkan di bagian [files] pada config.toml",
        ),
    };
    launcher_win.set_placeholder(placeholder.into());
    launcher_win.set_hints(hints.into());
    launcher_win.set_empty_title(empty_title.into());
    launcher_win.set_empty_hint(empty_hint.into());
    launcher_win.set_selected_index(state.selected_index() as i32);
    launcher_win.set_banner_text(SharedString::from(state.banner().unwrap_or("")));
}
