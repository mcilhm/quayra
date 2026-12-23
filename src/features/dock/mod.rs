use crate::features::config::schema::PinConfig;
use crate::os::traits::PlatformServices;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedPin {
    pub name: String,
    pub target: String,
    pub args: String,
    pub working_dir: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DockModel {
    pins: Vec<ResolvedPin>,
}

impl DockModel {
    pub fn from_config(pins: &[PinConfig], platform: &dyn PlatformServices) -> Self {
        let resolved = pins
            .iter()
            .map(|pin| {
                let primary = platform.expand_env(pin.target.trim());
                let target = if platform.executable_exists(&primary) {
                    primary
                } else if let Some(fallback) = &pin.fallback_target {
                    let expanded_fb = platform.expand_env(fallback.trim());
                    if platform.executable_exists(&expanded_fb) {
                        expanded_fb
                    } else {
                        primary
                    }
                } else {
                    primary
                };

                let args = if pin.args.is_empty() {
                    String::new()
                } else {
                    platform.expand_env(&pin.args)
                };
                let working_dir = if pin.working_dir.trim().is_empty() {
                    String::new()
                } else {
                    platform.expand_env(pin.working_dir.trim())
                };

                ResolvedPin {
                    name: pin.name.clone(),
                    target,
                    args,
                    working_dir,
                }
            })
            .collect();

        Self { pins: resolved }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::traits::{IndexedApp, PowerAction, RgbaIcon};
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

        fn execute_power(&self, _action: PowerAction) -> Result<(), String> {
            Ok(())
        }

        fn copy_clipboard_text(&self, _text: &str) -> Result<(), String> {
            Ok(())
        }

        fn scan_start_menu_apps(&self) -> Vec<IndexedApp> {
            Vec::new()
        }

        fn load_icon(&mut self, _source_path: &str, _size_px: u32) -> Option<RgbaIcon> {
            None
        }
    }

    #[test]
    fn dock_resolves_env_vars_and_falls_back_when_primary_target_missing() {
        let pins = vec![
            PinConfig {
                name: "Explorer".to_string(),
                target: "%WINDIR%\\explorer.exe".to_string(),
                fallback_target: None,
                args: String::new(),
                working_dir: String::new(),
            },
            PinConfig {
                name: "Terminal".to_string(),
                target: "wt.exe".to_string(),
                fallback_target: Some(
                    "%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe".to_string(),
                ),
                args: "-NoLogo".to_string(),
                working_dir: "%WINDIR%".to_string(),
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
        let pins = vec![PinConfig {
            name: "Explorer".to_string(),
            target: "%WINDIR%\\explorer.exe".to_string(),
            fallback_target: None,
            args: String::new(),
            working_dir: String::new(),
        }];
        let platform = FakePlatform::new();
        let dock = DockModel::from_config(&pins, &platform);

        dock.launch_pin(0, &platform).expect("pin 0 should launch");
        assert_eq!(platform.launched.borrow().len(), 1);
        assert_eq!(platform.launched.borrow()[0].0, "C:\\Windows\\explorer.exe");

        assert!(dock.launch_pin(99, &platform).is_err());
    }
}
