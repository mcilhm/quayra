use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use windows::core::{Interface, PCWSTR};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, STGM_READ,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, IEnumShellItems, IShellItem, IShellLinkW, SHCreateItemFromParsingName,
    ShellLink, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

use crate::os::traits::IndexedApp;
use crate::os::windows::process::{expand_windows_env, packaged_target};

pub(super) struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    pub(super) fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok(),
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

fn utf16_nul_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

fn collect_lnk_files(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<PathBuf>) {
    if depth > max_depth || !dir.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_lnk_files(&path, depth + 1, max_depth, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
        {
            out.push(path);
        }
    }
}

pub fn scan_default_start_menus() -> Vec<IndexedApp> {
    let mut dirs = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Some(progdata) = std::env::var_os("PROGRAMDATA") {
        dirs.push(PathBuf::from(progdata).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    let mut apps = scan_shortcut_dirs(&dirs);
    apps.extend(scan_packaged_apps().unwrap_or_default());
    deduplicate_apps(apps)
}

fn shell_item_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    let raw = unsafe { item.GetDisplayName(kind) }.ok()?;
    let name = unsafe { raw.to_string() }.ok();
    unsafe { CoTaskMemFree(Some(raw.0 as *const _)) };
    name.filter(|name| !name.trim().is_empty())
}

/// Store apps have no `.lnk`; the shell lists them in its virtual Apps folder.
fn scan_packaged_apps() -> windows::core::Result<Vec<IndexedApp>> {
    let _com = ComGuard::init();
    let mut apps = Vec::new();
    let folder: IShellItem =
        unsafe { SHCreateItemFromParsingName(windows::core::w!("shell:AppsFolder"), None) }?;
    let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }?;
    loop {
        let mut slot = [None];
        let mut fetched = 0;
        let next = unsafe { items.Next(&mut slot, Some(&mut fetched)) };
        let Some(item) = slot[0].take().filter(|_| next.is_ok() && fetched == 1) else {
            break;
        };
        let (Some(name), Some(id)) = (
            shell_item_name(&item, SIGDN_NORMALDISPLAY),
            shell_item_name(&item, SIGDN_PARENTRELATIVEPARSING),
        ) else {
            continue;
        };
        // Only packaged apps carry `Package_hash!App`; the rest are covered by `.lnk` files.
        if id.contains('!') {
            let target = packaged_target(&id);
            apps.push(IndexedApp {
                name,
                subtitle: String::new(),
                launch_path: target.clone(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: target,
            });
        }
    }
    Ok(apps)
}

pub fn scan_shortcut_dirs(dirs: &[PathBuf]) -> Vec<IndexedApp> {
    let mut lnk_paths = Vec::new();
    for dir in dirs {
        collect_lnk_files(dir, 0, 5, &mut lnk_paths);
    }
    if lnk_paths.is_empty() {
        return Vec::new();
    }

    let _com = ComGuard::init();
    let resolver = unsafe {
        CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER)
            .ok()
            .and_then(|sl| sl.cast::<IPersistFile>().ok().map(|pf| (sl, pf)))
    };

    let mut raw_apps = Vec::with_capacity(lnk_paths.len());

    for lnk_path in lnk_paths {
        let Some(stem) = lnk_path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.trim();
        if name.is_empty() {
            continue;
        }
        let lower_name = name.to_ascii_lowercase();
        if lower_name.starts_with("uninstall ") || lower_name.contains("uninstaller") {
            continue;
        }

        let lnk_str = lnk_path.to_string_lossy().to_string();
        let mut target_path = String::new();
        let mut args = String::new();
        let mut working_dir = String::new();
        let mut icon_loc = String::new();

        if let Some((shell_link, persist)) = &resolver {
            let wide_lnk: Vec<u16> = lnk_str.encode_utf16().chain(std::iter::once(0)).collect();
            if unsafe { persist.Load(PCWSTR(wide_lnk.as_ptr()), STGM_READ) }.is_ok() {
                let mut buf = [0u16; 1024];
                if unsafe { shell_link.GetPath(&mut buf, std::ptr::null_mut(), 0) }.is_ok() {
                    target_path = expand_windows_env(&utf16_nul_to_string(&buf));
                }
                buf.fill(0);
                if unsafe { shell_link.GetArguments(&mut buf) }.is_ok() {
                    args = expand_windows_env(&utf16_nul_to_string(&buf));
                }
                buf.fill(0);
                if unsafe { shell_link.GetWorkingDirectory(&mut buf) }.is_ok() {
                    working_dir = expand_windows_env(&utf16_nul_to_string(&buf));
                }
                buf.fill(0);
                let mut icon_idx = 0i32;
                if unsafe { shell_link.GetIconLocation(&mut buf, &mut icon_idx) }.is_ok() {
                    icon_loc = expand_windows_env(&utf16_nul_to_string(&buf));
                }
            }
        }

        if !target_path.is_empty() && !Path::new(&target_path).exists() {
            // Broken shortcut pointing to an uninstalled target file
            continue;
        }
        let launch_path = lnk_str.clone();

        let icon_source = if !icon_loc.is_empty() && Path::new(&icon_loc).exists() {
            icon_loc
        } else if !target_path.is_empty() && Path::new(&target_path).exists() {
            target_path.clone()
        } else {
            lnk_str.clone()
        };

        let final_args = if launch_path == lnk_str {
            String::new()
        } else {
            args
        };

        // Windows shows some shortcuts under another name than that of the file.
        let shown_name = unsafe {
            SHCreateItemFromParsingName::<_, _, IShellItem>(
                &windows::core::HSTRING::from(lnk_path.as_path()),
                None,
            )
        }
        .ok()
        .and_then(|item| shell_item_name(&item, SIGDN_NORMALDISPLAY));
        raw_apps.push(IndexedApp {
            name: shown_name.unwrap_or_else(|| name.to_string()),
            subtitle: String::new(),
            launch_path,
            args: final_args,
            working_dir,
            icon_source,
        });
    }

    deduplicate_apps(raw_apps)
}

pub struct Shortcut {
    pub target: String,
    pub args: String,
    pub working_dir: String,
}

/// The program behind a `.lnk` file. `None` for anything else, such as a Store app or a
/// document.
pub fn resolve_shortcut(path: &str) -> Option<Shortcut> {
    if !path.to_ascii_lowercase().ends_with(".lnk") {
        return None;
    }
    let _com = ComGuard::init();
    let mut buffer = [0u16; 1024];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&windows::core::HSTRING::from(path), STGM_READ)
            .ok()?;
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
        let target = expand_windows_env(&utf16_nul_to_string(&buffer));
        let is_program = target.to_ascii_lowercase().ends_with(".exe");
        if !is_program || !Path::new(&target).exists() {
            return None;
        }
        buffer.fill(0);
        let _ = link.GetArguments(&mut buffer);
        let args = expand_windows_env(&utf16_nul_to_string(&buffer));
        buffer.fill(0);
        let _ = link.GetWorkingDirectory(&mut buffer);
        Some(Shortcut {
            target,
            args,
            working_dir: expand_windows_env(&utf16_nul_to_string(&buffer)),
        })
    }
}

pub fn deduplicate_apps(raw: Vec<IndexedApp>) -> Vec<IndexedApp> {
    let mut seen = HashSet::with_capacity(raw.len());
    let mut out = Vec::with_capacity(raw.len());

    for app in raw {
        if app.name.trim().is_empty() || app.launch_path.trim().is_empty() {
            continue;
        }
        let key = app.name.trim().to_ascii_lowercase();
        if seen.insert(key) {
            out.push(app);
        }
    }

    out.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicate_apps_merges_case_insensitive_names_and_skips_empty_targets() {
        let raw = vec![
            IndexedApp {
                name: "Visual Studio Code".to_string(),
                subtitle: "App".to_string(),
                launch_path: "C:\\VSCode\\Code.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "C:\\VSCode\\Code.exe".to_string(),
            },
            IndexedApp {
                name: "visual studio code".to_string(),
                subtitle: "App".to_string(),
                launch_path: "C:\\Program Files\\VSCode\\Code.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "C:\\Program Files\\VSCode\\Code.exe".to_string(),
            },
            IndexedApp {
                name: "Broken Shortcut".to_string(),
                subtitle: "App".to_string(),
                launch_path: "   ".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: String::new(),
            },
        ];

        let deduped = deduplicate_apps(raw);
        assert_eq!(deduped.len(), 1);
        assert_eq!(deduped[0].name, "Visual Studio Code");
        assert_eq!(deduped[0].launch_path, "C:\\VSCode\\Code.exe");
    }

    #[test]
    fn live_start_menu_scan_returns_valid_non_empty_entries() {
        let apps = scan_default_start_menus();
        assert!(
            !apps.is_empty(),
            "Windows Start Menu scan should find installed shortcuts"
        );
        assert!(apps
            .iter()
            .all(|a| !a.name.is_empty() && !a.launch_path.is_empty()));
        assert!(
            apps.iter()
                .any(|a| a.launch_path.starts_with("shell:AppsFolder")),
            "Store apps should be listed next to .lnk shortcuts"
        );
        let programs = apps
            .iter()
            .filter_map(|app| resolve_shortcut(&app.launch_path));
        assert!(programs.count() > 0);
        assert!(resolve_shortcut("shell:AppsFolder\\App!App").is_none());
    }
}
