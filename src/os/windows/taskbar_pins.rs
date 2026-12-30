//! The apps the user pinned to the Windows taskbar, so that a new Dock starts with them.

use std::path::Path;

use windows::core::{w, HSTRING};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    SHGetNameFromIDList, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY,
};

use super::process::packaged_target;
use super::shortcuts::{resolve_shortcut, ComGuard};
use super::window_tasks::{program_of_app, shell_text};
use crate::features::config::schema::PinConfig;

const EXPLORER_ID: &str = "Microsoft.Windows.Explorer";
/// The folder with all apps, as Windows writes it in front of the id of an app.
const APPS_FOLDER: &str = "::{4234d49b-0245-4df3-b780-3893943456e1}\\";

/// In the order of the taskbar. Leaves out what cannot be opened without the taskbar.
pub fn read() -> Vec<PinConfig> {
    let _com = ComGuard::init();
    let list = favorites().unwrap_or_default();
    let mut pins: Vec<PinConfig> = Vec::new();
    for entry in entries(&list) {
        let Some(pin) = pin(entry) else { continue };
        if !pins.contains(&pin) {
            pins.push(pin);
        }
    }
    pins
}

fn favorites() -> Option<Vec<u8>> {
    let read = |buffer: Option<&mut [u8]>, size: &mut u32| unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband"),
            w!("Favorites"),
            RRF_RT_REG_BINARY,
            None,
            buffer.map(|buffer| buffer.as_mut_ptr().cast()),
            Some(size),
        )
    };
    let mut size = 0;
    read(None, &mut size).ok().ok()?;
    let mut list = vec![0; size as usize];
    read(Some(&mut list), &mut size).ok().ok()?;
    list.truncate(size as usize);
    Some(list)
}

/// Each entry is a zero, its length in four bytes, and the id list of a shortcut or an app.
/// Anything else ends the list. Windows does not document this, so nothing is taken on trust.
fn entries(mut list: &[u8]) -> Vec<&[u8]> {
    let mut found = Vec::new();
    while let [0, a, b, c, d, rest @ ..] = list {
        let length = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        let Some((entry, rest)) = rest.split_at_checked(length) else {
            break;
        };
        if !is_id_list(entry) {
            break;
        }
        found.push(entry);
        list = rest;
    }
    found
}

/// Whether the parts of an id list, each starting with its length, end within `bytes`.
fn is_id_list(mut bytes: &[u8]) -> bool {
    while let [low, high, ..] = bytes {
        match usize::from(u16::from_le_bytes([*low, *high])) {
            0 => return true,
            length if length >= 2 && length <= bytes.len() => bytes = &bytes[length..],
            _ => return false,
        }
    }
    false
}

fn pin(id_list: &[u8]) -> Option<PinConfig> {
    let name = name_of(id_list, SIGDN_NORMALDISPLAY)?;
    let path = name_of(id_list, SIGDN_DESKTOPABSOLUTEPARSING)?;
    if let Some(shortcut) = resolve_shortcut(&path) {
        return Some(PinConfig {
            args: shortcut.args,
            working_dir: shortcut.working_dir,
            ..PinConfig::new(&name, &shortcut.target)
        });
    }
    let app_id = match path.strip_prefix(APPS_FOLDER) {
        Some(app_id) => app_id.to_string(),
        // File Explorer has a shortcut that names no program.
        None => shell_text(&HSTRING::from(&path), &PKEY_AppUserModel_ID)?,
    };
    Some(PinConfig::new(&name, &target_of(&app_id)?))
}

fn target_of(app_id: &str) -> Option<String> {
    if app_id == EXPLORER_ID {
        return Some("%WINDIR%\\explorer.exe".to_string());
    }
    if app_id.contains('!') {
        return Some(packaged_target(app_id));
    }
    let program = program_of_app(app_id).filter(|program| Path::exists(program))?;
    Some(program.to_str()?.to_string())
}

fn name_of(id_list: &[u8], kind: SIGDN) -> Option<String> {
    // Windows expects the numbers in an id list at even addresses.
    let aligned: Vec<u16> = id_list
        .chunks(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]))
        .collect();
    // SAFETY: `is_id_list` made sure that the list ends within its bytes.
    unsafe {
        let raw = SHGetNameFromIDList(aligned.as_ptr().cast::<ITEMIDLIST>(), kind).ok()?;
        let name = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        name.filter(|name| !name.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_of_pins_ends_where_it_stops_making_sense() {
        let item = |id_list: &[u8]| -> Vec<u8> {
            let length = (id_list.len() as u32).to_le_bytes();
            [&[0], &length[..], id_list].concat()
        };
        // One part of four bytes, and the end.
        let (first, second) = ([4, 0, 7, 7, 0, 0], [3, 0, 9, 0, 0]);
        let list = [item(&first), item(&second), vec![255]].concat();
        assert_eq!(entries(&list), [&first[..], &second[..]]);

        // Cut off in the middle of the second one.
        assert_eq!(entries(&list[..list.len() - 3]), [&first[..]]);
        // A part that claims to be longer than the entry, or has no end.
        assert!(entries(&item(&[200, 0, 7, 7, 0, 0])).is_empty());
        assert!(entries(&item(&[4, 0, 7, 7])).is_empty());
        assert!(entries(&item(&[1, 0, 0, 0])).is_empty());
        assert!(entries(&[]).is_empty());
        assert!(entries(&[0, 255, 255, 255, 255]).is_empty());
    }

    #[test]
    fn ids_lead_to_something_the_dock_can_open() {
        assert_eq!(target_of(EXPLORER_ID).unwrap(), "%WINDIR%\\explorer.exe");
        assert_eq!(
            target_of("Pkg_hash!App").unwrap(),
            "shell:AppsFolder\\Pkg_hash!App"
        );
        assert_eq!(target_of("An.App.That.Is.Not.Installed"), None);
    }
}
