use crate::features::config::schema::PinConfig;
use crate::os::traits::PlatformServices;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPin {
    pub name: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
    /// Applications in this folder; empty for an application.
    pub items: Vec<ResolvedPin>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockModel {
    pins: Vec<ResolvedPin>,
}

fn resolve(pins: &[PinConfig], platform: &dyn PlatformServices) -> Vec<ResolvedPin> {
    pins.iter()
        .map(|pin| {
            let expand = |text: &str| platform.expand_env(text.trim());
            let primary = expand(&pin.target);
            let fallback = pin
                .fallback_target
                .as_deref()
                .filter(|_| !platform.executable_exists(&primary))
                .map(expand)
                .filter(|fallback| platform.executable_exists(fallback));
            ResolvedPin {
                name: pin.name.clone(),
                target: fallback.unwrap_or(primary),
                args: expand(&pin.args),
                working_dir: expand(&pin.working_dir),
                items: resolve(&pin.items, platform),
            }
        })
        .collect()
}

impl DockModel {
    pub fn from_config(pins: &[PinConfig], platform: &dyn PlatformServices) -> Self {
        Self {
            pins: resolve(pins, platform),
        }
    }

    pub fn pins(&self) -> &[ResolvedPin] {
        &self.pins
    }

    pub fn launch_pin(&self, index: usize, platform: &dyn PlatformServices) -> Result<(), String> {
        let pin = self
            .pins
            .get(index)
            .ok_or_else(|| format!("Indeks pin Dock tidak ditemukan: {index}"))?;
        platform.launch_target(&pin.target, &pin.args, &pin.working_dir)
    }
}

/// Puts the pin at `from` into the one at `onto`, which becomes a folder if it is not one yet.
pub fn merge_pins(pins: &mut Vec<PinConfig>, from: usize, onto: usize) {
    let valid = from < pins.len() && onto < pins.len() && from != onto;
    // Folders do not nest.
    if !valid || !pins[from].items.is_empty() {
        return;
    }
    let moved = pins[from].clone();
    if pins[onto].items.is_empty() {
        let first = pins[onto].clone();
        pins[onto] = PinConfig {
            items: vec![first],
            ..PinConfig::new("Folder", "")
        };
    }
    pins[onto].items.push(moved);
    pins.remove(from);
}

/// Takes one application out of the folder at `folder` and places it behind the folder. A
/// folder with a single application left turns back into that application.
pub fn take_from_folder(pins: &mut Vec<PinConfig>, folder: usize, item: usize) {
    let Some(items) = pins.get_mut(folder).map(|pin| &mut pin.items) else {
        return;
    };
    if item >= items.len() {
        return;
    }
    let taken = items.remove(item);
    if items.len() == 1 {
        pins[folder] = pins[folder].items.remove(0);
    }
    pins.insert(folder + 1, taken);
}

/// Replaces the folder at `folder` with its applications.
pub fn ungroup(pins: &mut Vec<PinConfig>, folder: usize) {
    if pins.get(folder).is_some_and(|pin| !pin.items.is_empty()) {
        let items = pins.remove(folder).items;
        pins.splice(folder..folder, items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::clipboard_history::Clip;
    use crate::os::traits::{PowerAction, RgbaIcon};
    use std::cell::RefCell;

    struct FakePlatform {
        launched: RefCell<Vec<(String, String, String)>>,
    }

    impl FakePlatform {
        fn new() -> Self {
            Self {
                launched: RefCell::new(Vec::new()),
            }
        }
    }

    impl PlatformServices for FakePlatform {
        fn expand_env(&self, input: &str) -> String {
            input
                .replace("%WINDIR%", "C:\\Windows")
                .replace("%SystemRoot%", "C:\\Windows")
        }

        fn executable_exists(&self, target: &str) -> bool {
            matches!(
                target,
                "C:\\Windows\\explorer.exe"
                    | "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
            )
        }

        fn launch_target(&self, target: &str, args: &str, working_dir: &str) -> Result<(), String> {
            self.launched.borrow_mut().push((
                target.to_string(),
                args.to_string(),
                working_dir.to_string(),
            ));
            Ok(())
        }

        fn reveal_file(&self, _path: &str) -> Result<(), String> {
            Ok(())
        }

        fn execute_power(&self, _action: PowerAction) -> Result<(), String> {
            Ok(())
        }

        fn copy_clip(&self, _clip: &Clip) -> Result<(), String> {
            Ok(())
        }

        fn copy_clipboard_text(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }

        fn load_icon(&mut self, _source_path: &str, _sizes: &[u32]) -> Vec<RgbaIcon> {
            Vec::new()
        }
    }

    #[test]
    fn dock_resolves_env_vars_and_falls_back_when_primary_target_missing() {
        let pins = vec![
            PinConfig::new("Explorer", "%WINDIR%\\explorer.exe"),
            PinConfig {
                name: "Terminal".to_string(),
                target: "wt.exe".to_string(),
                fallback_target: Some(
                    "%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe".to_string(),
                ),
                args: "-NoLogo".to_string(),
                working_dir: "%WINDIR%".to_string(),
                items: Vec::new(),
            },
        ];

        let platform = FakePlatform::new();
        let dock = DockModel::from_config(&pins, &platform);

        assert_eq!(dock.pins().len(), 2);
        assert_eq!(dock.pins()[0].target, "C:\\Windows\\explorer.exe");
        assert_eq!(
            dock.pins()[1].target,
            "C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
        );
        assert_eq!(dock.pins()[1].args, "-NoLogo");
        assert_eq!(dock.pins()[1].working_dir, "C:\\Windows");
    }

    #[test]
    fn launch_pin_dispatches_to_platform_and_rejects_out_of_bounds() {
        let pins = vec![PinConfig::new("Explorer", "%WINDIR%\\explorer.exe")];
        let platform = FakePlatform::new();
        let dock = DockModel::from_config(&pins, &platform);

        dock.launch_pin(0, &platform).expect("pin 0 should launch");
        assert_eq!(platform.launched.borrow().len(), 1);
        assert_eq!(platform.launched.borrow()[0].0, "C:\\Windows\\explorer.exe");

        assert!(dock.launch_pin(99, &platform).is_err());
    }
    #[test]
    fn folders_form_grow_shrink_and_dissolve_without_losing_a_pin() {
        let mut pins: Vec<PinConfig> = ["a", "b", "c", "d"]
            .iter()
            .map(|name| PinConfig::new(name, name))
            .collect();
        let shape = |pins: &[PinConfig]| -> String {
            let names = |pins: &[PinConfig]| {
                let names: Vec<_> = pins.iter().map(|pin| pin.name.as_str()).collect();
                names.join("")
            };
            pins.iter()
                .map(|pin| match pin.items.as_slice() {
                    [] => pin.name.clone(),
                    items => format!("({})", names(items)),
                })
                .collect()
        };
        merge_pins(&mut pins, 0, 2);
        assert_eq!(shape(&pins), "b(ca)d");
        merge_pins(&mut pins, 2, 1);
        assert_eq!(shape(&pins), "b(cad)");
        merge_pins(&mut pins, 1, 0);
        assert_eq!(shape(&pins), "b(cad)");
        take_from_folder(&mut pins, 1, 1);
        assert_eq!(shape(&pins), "b(cd)a");
        take_from_folder(&mut pins, 1, 0);
        assert_eq!(shape(&pins), "bdca");
        merge_pins(&mut pins, 0, 1);
        ungroup(&mut pins, 0);
        ungroup(&mut pins, 0);
        assert_eq!(shape(&pins), "dbca");
        merge_pins(&mut pins, 9, 0);
        take_from_folder(&mut pins, 0, 0);
        assert_eq!(shape(&pins), "dbca");
    }
}
