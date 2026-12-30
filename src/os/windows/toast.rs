//! Quayra's own notifications. Windows shows them, so they follow its "Do not disturb" and
//! stay in its notification center.

use std::fs;
use std::path::Path;

use windows::core::{h, w, Result, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

const APP_ID: &HSTRING = h!("Quayra");
/// Windows takes the name and the icon from here. Removed by the uninstaller.
const APP_KEY: PCWSTR = w!("Software\\Classes\\AppUserModelId\\Quayra");
const ICON: &[u8] = include_bytes!("../../../assets/png/quayra-dark-256.png");
const EMPTY: &HSTRING =
    h!("<toast><visual><binding template='ToastGeneric'><text/><text/></binding></visual></toast>");

/// Whether a notification came from Quayra itself.
pub fn is_own(app_id: &str) -> bool {
    app_id == APP_ID.to_string_lossy()
}

/// Blocks for a moment. `icon` is where the picture for the notification is kept.
pub fn show(title: &str, body: &str, icon: &Path) -> Result<()> {
    if !icon.exists() {
        // Without it, the notification only lacks its picture.
        let _ = fs::write(icon, ICON);
    }
    register(w!("DisplayName"), APP_ID)?;
    register(w!("IconUri"), &HSTRING::from(icon))?;

    let content = XmlDocument::new()?;
    content.LoadXml(EMPTY)?;
    let texts = content.GetElementsByTagName(h!("text"))?;
    for (index, text) in [title, body].into_iter().enumerate() {
        // Not part of the XML above, so nothing in it has to be escaped.
        texts
            .Item(index as u32)?
            .SetInnerText(&HSTRING::from(text))?;
    }
    let toast = ToastNotification::CreateToastNotification(&content)?;
    ToastNotificationManager::CreateToastNotifierWithId(APP_ID)?.Show(&toast)
}

fn register(name: PCWSTR, value: &HSTRING) -> Result<()> {
    // The stored size includes the terminating zero.
    let bytes = (value.len() + 1) * 2;
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            APP_KEY,
            name,
            REG_SZ.0,
            Some(value.as_ptr().cast()),
            bytes as u32,
        )
    }
    .ok()
}
