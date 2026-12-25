use std::mem::size_of;
use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath, ShellExecuteExW, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI,
    SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const APPS_FOLDER: &str = r"shell:AppsFolder\";

/// Launch target for a packaged (Store) app, e.g. `shell:AppsFolder\Pkg_hash!App`.
pub fn packaged_target(app_id: &str) -> String {
    format!("{APPS_FOLDER}{app_id}")
}

pub fn packaged_app_id(target: &str) -> Option<&str> {
    let prefix = target.get(..APPS_FOLDER.len())?;
    prefix
        .eq_ignore_ascii_case(APPS_FOLDER)
        .then(|| &target[APPS_FOLDER.len()..])
}

/// Anything the shell opens by name: packaged apps and folders such as `shell:Downloads`.
pub fn is_shell_target(target: &str) -> bool {
    target
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("shell:"))
}

/// Windows ships these commands as aliases of packaged apps.
pub fn aliased_app_id(target: &str) -> Option<&'static str> {
    let name = Path::new(target).file_name()?.to_str()?;
    Some(match name.to_ascii_lowercase().as_str() {
        "wt.exe" | "windowsterminal.exe" => "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
        "calc.exe" | "calculatorapp.exe" => "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
        "notepad.exe" => "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App",
        _ => return None,
    })
}

pub fn expand_windows_env(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + rel_end;
                if end > i + 1 {
                    let var_name: String = chars[i + 1..end].iter().collect();
                    if let Ok(val) = std::env::var(&var_name) {
                        result.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        result.push(chars[i]);
        i += 1;
    }

    result
}

pub fn resolve_command_on_path(target: &str) -> Option<String> {
    let cleaned = target.trim().trim_matches('"');
    if cleaned.is_empty() {
        return None;
    }
    let path = Path::new(cleaned);
    if path.is_file() {
        return Some(cleaned.to_string());
    }
    if path.components().count() > 1 {
        return None;
    }

    let has_ext = path.extension().is_some();
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(cleaned);
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().to_string());
            }
            if !has_ext {
                let exe_candidate = dir.join(format!("{cleaned}.exe"));
                if exe_candidate.is_file() {
                    return Some(exe_candidate.to_string_lossy().to_string());
                }
            }
        }
    }
    None
}

/// The folders people keep their own files in, wherever they were moved to.
/// For work nobody waits for: the thread gets the lowest priority for processor and disk.
pub fn rest_in_background() {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

pub fn personal_folders() -> Vec<PathBuf> {
    [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
    ]
    .iter()
    .filter_map(|id| unsafe {
        let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0 as *const _));
        path.map(PathBuf::from)
    })
    .collect()
}

pub fn check_executable_exists(target: &str) -> bool {
    let expanded = expand_windows_env(target);
    is_shell_target(&expanded) || resolve_command_on_path(&expanded).is_some()
}

pub fn shell_execute_detached(target: &str, args: &str, working_dir: &str) -> Result<(), String> {
    let expanded_target = expand_windows_env(target.trim().trim_matches('"'));
    if expanded_target.is_empty() {
        return Err("There is nothing to open: the target is empty.".to_string());
    }

    let file_w: Vec<u16> = expanded_target
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let expanded_args = expand_windows_env(args.trim());
    let args_w: Option<Vec<u16>> = if expanded_args.is_empty() {
        None
    } else {
        Some(
            expanded_args
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
        )
    };

    let expanded_dir = expand_windows_env(working_dir.trim().trim_matches('"'));
    let dir_w: Option<Vec<u16>> = if expanded_dir.is_empty() {
        None
    } else {
        Some(
            expanded_dir
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect(),
        )
    };

    let mut sei = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR::null(),
        lpFile: PCWSTR(file_w.as_ptr()),
        lpParameters: args_w
            .as_ref()
            .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        lpDirectory: dir_w
            .as_ref()
            .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    unsafe { ShellExecuteExW(&mut sei) }
        .map_err(|e| format!("Could not open '{expanded_target}': {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_env_expands_windows_environment_variables() {
        let expanded = expand_windows_env("%WINDIR%\\explorer.exe");
        assert!(!expanded.contains("%WINDIR%"));
        assert!(expanded.to_ascii_lowercase().ends_with("\\explorer.exe"));
        assert!(check_executable_exists(&expanded));
        assert!(check_executable_exists("notepad.exe"));
        assert!(!check_executable_exists(
            "definitely_nonexistent_quayra_binary_12345.exe"
        ));
    }

    #[test]
    fn packaged_targets_roundtrip_and_ignore_plain_paths() {
        let target = packaged_target("Pkg_hash!App");
        assert_eq!(packaged_app_id(&target), Some("Pkg_hash!App"));
        assert!(check_executable_exists(&target));
        assert_eq!(packaged_app_id("C:\\Windows\\explorer.exe"), None);
        assert_eq!(packaged_app_id("é"), None);
    }
}
