//! Whether an application is using the microphone or camera right now.

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY,
    HKEY_CURRENT_USER, KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, REG_NOTIFY_CHANGE_NAME,
    RRF_RT_REG_QWORD,
};

const CONSENT_STORE: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SensorUse {
    pub microphone: bool,
    pub camera: bool,
}

struct Key(HKEY);

impl Key {
    fn open(path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Option<Self> {
        let mut key = HKEY::default();
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), 0, access, &mut key) }
            .is_ok()
            .then_some(Self(key))
    }

    fn children(&self) -> Vec<String> {
        let mut names = Vec::new();
        let mut buffer = [0u16; 512];
        loop {
            let mut length = buffer.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    self.0,
                    names.len() as u32,
                    PWSTR(buffer.as_mut_ptr()),
                    &mut length,
                    None,
                    PWSTR::null(),
                    None,
                    None,
                )
            };
            if result.is_err() {
                return names;
            }
            names.push(String::from_utf16_lossy(&buffer[..length as usize]));
        }
    }

    fn number(&self, child: &str, value: &str) -> Option<u64> {
        let mut number = 0u64;
        let mut size = 8;
        unsafe {
            RegGetValueW(
                self.0,
                &HSTRING::from(child),
                &HSTRING::from(value),
                RRF_RT_REG_QWORD,
                None,
                Some((&mut number as *mut u64).cast()),
                Some(&mut size),
            )
        }
        .is_ok()
        .then_some(number)
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Windows writes a start time when an application begins and an end time when it stops.
fn in_use(sensor: &str) -> bool {
    [
        format!("{CONSENT_STORE}\\{sensor}"),
        format!("{CONSENT_STORE}\\{sensor}\\NonPackaged"),
    ]
    .iter()
    .filter_map(|path| Key::open(path, KEY_READ))
    .any(|key| {
        key.children().iter().any(|app| {
            key.number(app, "LastUsedTimeStop") == Some(0)
                && key
                    .number(app, "LastUsedTimeStart")
                    .is_some_and(|time| time > 0)
        })
    })
}

pub fn read() -> SensorUse {
    SensorUse {
        microphone: in_use("microphone"),
        camera: in_use("webcam"),
    }
}

/// Calls `changed` from a waiting thread for as long as Quayra runs.
pub fn watch(changed: fn()) {
    watch_key(CONSENT_STORE, changed);
}

/// The same for any key of the current user and everything below it.
pub(super) fn watch_key(path: &'static str, changed: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let Some(key) = Key::open(path, KEY_NOTIFY) else {
            return;
        };
        while unsafe {
            RegNotifyChangeKeyValue(
                key.0,
                true,
                REG_NOTIFY_CHANGE_NAME | REG_NOTIFY_CHANGE_LAST_SET,
                HANDLE::default(),
                false,
            )
        }
        .is_ok()
        {
            changed();
        }
    });
}
