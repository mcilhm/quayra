use std::sync::{Arc, Mutex, Once};

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

type HandlerSlot = Option<(u32, Arc<dyn Fn() + Send + Sync>)>;

static ACTIVE_HOTKEY_HANDLER: Mutex<HandlerSlot> = Mutex::new(None);
static HANDLER_INIT: Once = Once::new();

pub struct HotkeyGuard {
    manager: GlobalHotKeyManager,
    hotkey: HotKey,
}

impl Drop for HotkeyGuard {
    fn drop(&mut self) {
        let _ = self.manager.unregister(self.hotkey);
        if let Ok(mut guard) = ACTIVE_HOTKEY_HANDLER.lock() {
            if guard.as_ref().is_some_and(|(id, _)| *id == self.hotkey.id()) {
                *guard = None;
            }
        }
    }
}

fn parse_key_code(token: &str) -> Option<Code> {
    match token.to_ascii_lowercase().as_str() {
        "space" => Some(Code::Space),
        "enter" | "return" => Some(Code::Enter),
        "tab" => Some(Code::Tab),
        "esc" | "escape" => Some(Code::Escape),
        "backspace" => Some(Code::Backspace),
        "slash" | "/" => Some(Code::Slash),
        "backquote" | "`" => Some(Code::Backquote),
        "period" | "." => Some(Code::Period),
        "comma" | "," => Some(Code::Comma),
        "a" => Some(Code::KeyA),
        "b" => Some(Code::KeyB),
        "c" => Some(Code::KeyC),
        "d" => Some(Code::KeyD),
        "e" => Some(Code::KeyE),
        "f" => Some(Code::KeyF),
        "g" => Some(Code::KeyG),
        "h" => Some(Code::KeyH),
        "i" => Some(Code::KeyI),
        "j" => Some(Code::KeyJ),
        "k" => Some(Code::KeyK),
        "l" => Some(Code::KeyL),
        "m" => Some(Code::KeyM),
        "n" => Some(Code::KeyN),
        "o" => Some(Code::KeyO),
        "p" => Some(Code::KeyP),
        "q" => Some(Code::KeyQ),
        "r" => Some(Code::KeyR),
        "s" => Some(Code::KeyS),
        "t" => Some(Code::KeyT),
        "u" => Some(Code::KeyU),
        "v" => Some(Code::KeyV),
        "w" => Some(Code::KeyW),
        "x" => Some(Code::KeyX),
        "y" => Some(Code::KeyY),
        "z" => Some(Code::KeyZ),
        "0" => Some(Code::Digit0),
        "1" => Some(Code::Digit1),
        "2" => Some(Code::Digit2),
        "3" => Some(Code::Digit3),
        "4" => Some(Code::Digit4),
        "5" => Some(Code::Digit5),
        "6" => Some(Code::Digit6),
        "7" => Some(Code::Digit7),
        "8" => Some(Code::Digit8),
        "9" => Some(Code::Digit9),
        "f1" => Some(Code::F1),
        "f2" => Some(Code::F2),
        "f3" => Some(Code::F3),
        "f4" => Some(Code::F4),
        "f5" => Some(Code::F5),
        "f6" => Some(Code::F6),
        "f7" => Some(Code::F7),
        "f8" => Some(Code::F8),
        "f9" => Some(Code::F9),
        "f10" => Some(Code::F10),
        "f11" => Some(Code::F11),
        "f12" => Some(Code::F12),
        _ => None,
    }
}

pub fn parse_hotkey_str(spec: &str) -> Result<HotKey, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("Konfigurasi hotkey kosong.".to_string());
    }

    let mut modifiers = Modifiers::empty();
    let mut main_code: Option<Code> = None;

    for raw_part in trimmed.split('+') {
        let part = raw_part.trim();
        if part.is_empty() {
            return Err(format!("Format hotkey tidak valid: '{spec}'"));
        }
        match part.to_ascii_lowercase().as_str() {
            "alt" => modifiers |= Modifiers::ALT,
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "win" | "super" | "meta" | "cmd" => modifiers |= Modifiers::META,
            _ => {
                let Some(code) = parse_key_code(part) else {
                    return Err(format!("Tombol hotkey tidak dikenali: '{part}'"));
                };
                if main_code.is_some() {
                    return Err(format!("Hotkey memiliki lebih dari satu tombol utama: '{spec}'"));
                }
                main_code = Some(code);
            }
        }
    }

    let Some(code) = main_code else {
        return Err(format!("Hotkey tidak memiliki tombol utama: '{spec}'"));
    };

    let mods = if modifiers.is_empty() {
        None
    } else {
        Some(modifiers)
    };
    Ok(HotKey::new(mods, code))
}

pub fn register_global_hotkey<F>(spec: &str, on_pressed: F) -> Result<HotkeyGuard, String>
where
    F: Fn() + Send + Sync + 'static,
{
    let hotkey = parse_hotkey_str(spec)?;

    HANDLER_INIT.call_once(|| {
        GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }
            let cb = ACTIVE_HOTKEY_HANDLER.lock().ok().and_then(|slot| {
                slot.as_ref()
                    .filter(|(id, _)| *id == event.id)
                    .map(|(_, f)| Arc::clone(f))
            });
            if let Some(handler) = cb {
                handler();
            }
        }));
    });

    let manager = GlobalHotKeyManager::new()
        .map_err(|e| format!("Gagal menginisialisasi GlobalHotKeyManager: {e}"))?;
    manager.register(hotkey).map_err(|_| {
        format!(
            "Shortcut '{spec}' sedang dipakai aplikasi lain. Ubah di config.toml lalu jalankan Reload Quayra Config, atau klik tombol Search di Dock."
        )
    })?;

    if let Ok(mut guard) = ACTIVE_HOTKEY_HANDLER.lock() {
        *guard = Some((hotkey.id(), Arc::new(on_pressed)));
    }

    Ok(HotkeyGuard { manager, hotkey })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_alt_space_and_custom_config_hotkeys_and_reports_invalid_strings_cleanly() {
        let hk = parse_hotkey_str("Alt+Space").expect("Alt+Space should parse");
        assert_eq!(hk, HotKey::new(Some(Modifiers::ALT), Code::Space));

        let custom = parse_hotkey_str("Ctrl + Shift + K").expect("Ctrl+Shift+K should parse");
        assert_eq!(
            custom,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyK)
        );

        assert!(parse_hotkey_str("").is_err());
        assert!(parse_hotkey_str("InvalidModifier+Space").is_err());
        assert!(parse_hotkey_str("Alt+UnknownKeyXYZ").is_err());
    }
}
