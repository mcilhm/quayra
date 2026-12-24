pub mod schema;

use std::path::{Path, PathBuf};

use self::schema::AppConfig;

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigLoadOutcome {
    pub config: AppConfig,
    pub path: PathBuf,
    pub warning: Option<String>,
}

pub fn resolve_config_path(exe_dir: &Path, appdata_dir: Option<&Path>) -> PathBuf {
    let portable = exe_dir.join("config.toml");
    if portable.exists() {
        return portable;
    }
    if let Some(appdata) = appdata_dir {
        appdata.join("Quayra").join("config.toml")
    } else {
        portable
    }
}

pub fn load_or_init_config_at(path: &Path) -> ConfigLoadOutcome {
    if !path.exists() {
        let default_cfg = AppConfig::default();
        let warning = save_config_at(path, &default_cfg).err();
        return ConfigLoadOutcome {
            config: default_cfg,
            path: path.to_path_buf(),
            warning,
        };
    }

    match std::fs::read_to_string(path) {
        Ok(raw) => match toml::from_str::<AppConfig>(&raw) {
            Ok(mut config) => ConfigLoadOutcome {
                config: {
                    config.top_bar.add_new_items();
                    config
                },
                path: path.to_path_buf(),
                warning: None,
            },
            Err(err) => ConfigLoadOutcome {
                config: AppConfig::default(),
                path: path.to_path_buf(),
                warning: Some(format!(
                    "config.toml has a mistake ({err}). Using the default settings for now."
                )),
            },
        },
        Err(err) => ConfigLoadOutcome {
            config: AppConfig::default(),
            path: path.to_path_buf(),
            warning: Some(format!(
                "Could not read {} ({err}). Using the default settings for now.",
                path.display()
            )),
        },
    }
}

pub fn save_config_at(path: &Path, config: &AppConfig) -> Result<(), String> {
    let serialized = toml::to_string_pretty(config)
        .map_err(|e| format!("Could not write the settings as TOML: {e}"))?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Could not create the folder {}: {e}", parent.display()))?;
        }
    }
    replace_file(path, serialized.as_bytes())
}

/// Writes next to the old file first, so a crash never leaves half a file behind.
pub fn replace_file(path: &Path, content: &[u8]) -> Result<(), String> {
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, content)
        .and_then(|()| std::fs::rename(&temporary, path))
        .map_err(|e| format!("Could not save {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::config::schema::ThemeMode;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("quayra_{prefix}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn portable_config_next_to_exe_takes_precedence_over_appdata() {
        let root = unique_temp_dir("portable");
        let exe_dir = root.join("exe");
        let appdata_dir = root.join("appdata");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::create_dir_all(&appdata_dir).unwrap();

        let fallback = resolve_config_path(&exe_dir, Some(&appdata_dir));
        assert_eq!(fallback, appdata_dir.join("Quayra").join("config.toml"));

        let portable = exe_dir.join("config.toml");
        fs::write(&portable, "[general]\nhotkey = \"Ctrl+Space\"\n").unwrap();
        let chosen = resolve_config_path(&exe_dir, Some(&appdata_dir));
        assert_eq!(chosen, portable);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_config_writes_default_toml_file_and_parses_cleanly() {
        let root = unique_temp_dir("init");
        let cfg_path = root.join("Quayra").join("config.toml");

        let outcome = load_or_init_config_at(&cfg_path);
        assert!(cfg_path.exists(), "default config.toml must be written");
        assert!(outcome.warning.is_none());
        assert_eq!(outcome.config.general.hotkey, "Alt+Space");
        assert_eq!(outcome.config.general.theme, ThemeMode::Light);
        assert_eq!(outcome.config.dock.pins.len(), 4);

        let reloaded = load_or_init_config_at(&cfg_path);
        assert_eq!(reloaded.config, outcome.config);
        assert!(reloaded.warning.is_none());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn malformed_toml_returns_default_with_warning_without_overwriting_user_file() {
        let root = unique_temp_dir("malformed");
        let cfg_path = root.join("config.toml");
        let broken_content = "[general\nhotkey = ???";
        fs::write(&cfg_path, broken_content).unwrap();

        let outcome = load_or_init_config_at(&cfg_path);
        assert!(
            outcome.warning.is_some(),
            "expected warning for invalid TOML"
        );
        assert_eq!(outcome.config, AppConfig::default());
        assert_eq!(
            fs::read_to_string(&cfg_path).unwrap(),
            broken_content,
            "must never overwrite user file on syntax error"
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn save_config_at_persists_theme_toggle_roundtrip() {
        let root = unique_temp_dir("save");
        let cfg_path = root.join("Quayra").join("config.toml");
        let mut cfg = AppConfig::default();
        cfg.general.theme = ThemeMode::Dark;

        save_config_at(&cfg_path, &cfg).expect("save_config_at should succeed");
        let loaded = load_or_init_config_at(&cfg_path);
        assert_eq!(loaded.config.general.theme, ThemeMode::Dark);

        let _ = fs::remove_dir_all(&root);
    }
}
