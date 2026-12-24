# Quayra Implementation Plan

> Finished. This plan built the first version and is kept as a record. The design document describes Quayra as it is now.

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build **Quayra**, a single-binary 100% offline Windows desktop utility in Rust + Slint `~1.19` (Direct3D) with a Dock and a launcher that opens with `Alt + Space`.

**Architecture:** Dual persistent frameless transparent Slint windows (`DockWindow` with `WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` and `LauncherWindow` with event-driven show/hide on main-thread `WM_HOTKEY` and `WindowEvent::Focused(false)`), strictly separated into declarative UI (`ui/` + `src/ui_bridge/`), pure safe OS-agnostic domain features (`src/features/`), and Win32 platform services (`src/os/windows/`). `build.rs` embeds `assets/ico/icon.ico` directly into the PE header and pre-decodes `assets/png/quayra-light-64.png` and `assets/png/quayra-dark-64.png` into `16 KB` RGBA8 buffers matching the official dual-mode palette (Light Mode `#FAF9F6`/`#C94A22` primary default + Dark Mode `#141517`/`#DE5A30`).

**Tech Stack:** Rust (`2024` / `2021` edition), `slint = "~1.19"` (`renderer-femtovg-wgpu`, `backend-winit`, `unstable-winit-030`, Direct3D), `windows` crate (Win32 API), `global-hotkey = "0.11"`, `nucleo-matcher = "0.3"`, `serde` + `toml`, and build-only `slint-build`, `image`, `winresource`.

**Spec:** `docs/superpowers/specs/2026-12-23-quayra-design.md`

## Global Constraints

- `slint` dependency MUST use `version = "~1.19"`, `default-features = false`, `features = ["std", "compat-1-2", "backend-winit", "unstable-winit-030", "renderer-femtovg-wgpu"]`.
- Startup MUST enforce Direct3D: `slint::BackendSelector::new().backend_name("winit".into()).require_d3d().select()`.
- `[profile.release]` MUST set `opt-level = "z"`, `lto = true`, `codegen-units = 1`, `strip = true`, `panic = "abort"`.
- Release binary MUST use `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` and embed `assets/ico/icon.ico` as its PE executable icon via `build.rs`.
- UI theme MUST default to **light mode** (`Surface #FAF9F6`, `Border #D8D6CE`, `Foreground #141517`, `Accent #C94A22`) and fully support **dark mode** (`Surface #141517`, `Border #2B2D33`, `Foreground #F5F4F0`, `Accent #DE5A30`) via `config.toml` and live Launcher command switching.
- 100% offline: zero network crates (`reqwest`, `ureq`, `hyper`), zero `tokio`, zero WebView/Chromium, zero telemetry.
- Zero background polling loops (`thread::sleep` timers) for hotkey or focus detection; all wakeups MUST be Win32/winit event-driven.
- Strict dependency boundary: `src/features/` MUST contain zero `unsafe` blocks and MUST NOT import `slint` or `windows`.
- UI copy and documentation MUST NOT contain the em dash character.

## Review Focus

1. **Environment variables & missing primary binaries in Dock pins** (`"%WINDIR%\\explorer.exe"`, missing `"wt.exe"` falling back to PowerShell): must expand `%VAR%` case-insensitively and select `fallback_target` when primary executable cannot be resolved (tested in Task 2).
2. **Numeric app queries vs math expressions & invalid math** (`"7"`, `"7-Zip"`, `"10 / 0"`, `"sqrt(-4)"`, `"0.1 + 0.2"`): standalone literals and app names starting with digits must not produce calculator rows; `NaN`/`Inf` must return `None`; floating-point noise must format cleanly as `"0.3"` (tested in Task 3).
3. **Armed 2-step confirmation leaking across navigation or edits**: pressing `Enter` once on `Restart Windows` / `Sleep` / `Quit Quayra` arms confirmation, and pressing `Up`, `Down`, `Esc`, or changing the query text must immediately disarm confirmation so a subsequent `Enter` never fires a stale destructive command (tested in Task 4).
4. **Duplicate/broken Start Menu `.lnk` entries, legacy alpha-0 Win32 GDI icons, & unbounded icon growth**: duplicate user/system shortcuts must deduplicate case-insensitively, empty/unreadable targets must be skipped safely, BGRA bitmaps with all-zero alpha channel must restore opaque alpha on non-mask pixels, and the Launcher icon cache must evict entries past 32 items (tested in Task 5).
5. **Malformed `config.toml` on startup or `Reload Quayra Config`**: invalid TOML syntax edited by the user must never panic or overwrite the user's file on disk; it must return a structured warning while keeping fallback/existing configuration active (tested in Task 2 & Task 4).

---

### Task 1: Project Foundation, Build-Time Asset Pack Pipeline (`assets/`), & Platform Traits

**Files:**
- Create: `.gitignore`
- Create: `Cargo.toml`
- Create: `build.rs`
- Create: `ui/app.slint`
- Create: `src/lib.rs`
- Create: `src/main.rs`
- Create: `src/brand_icon.rs`
- Create: `src/os/mod.rs`
- Create: `src/os/traits.rs`

**Interfaces:**
- Produces:
  - `quayra::brand_icon::{BRAND_ICON_WIDTH, BRAND_ICON_HEIGHT}` (`64`, `64`)
  - `quayra::brand_icon::{brand_rgba_icon_light() -> RgbaIcon, brand_rgba_icon_dark() -> RgbaIcon}`
  - `quayra::os::traits::{RgbaIcon, IndexedApp, PowerAction, PlatformError, PlatformServices}`:
    ```rust
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct RgbaIcon {
        pub width: u32,
        pub height: u32,
        pub data: Vec<u8>,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct IndexedApp {
        pub name: String,
        pub subtitle: String,
        pub launch_path: String,
        pub args: String,
        pub working_dir: String,
        pub icon_source: String,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PowerAction {
        Lock,
        Sleep,
        Restart,
    }

    pub trait PlatformServices {
        fn expand_env(&self, input: &str) -> String;
        fn executable_exists(&self, target: &str) -> bool;
        fn launch_target(&self, target: &str, args: &str, working_dir: &str) -> Result<(), String>;
        fn execute_power(&self, action: PowerAction) -> Result<(), String>;
        fn copy_clipboard_text(&self, text: &str) -> Result<(), String>;
        fn scan_start_menu_apps(&self) -> Vec<IndexedApp>;
        fn load_icon(&mut self, source_path: &str, size_px: u32) -> Option<RgbaIcon>;
    }
    ```

- [ ] **Step 1: Initialize Git repository and create `.gitignore`, `Cargo.toml`, minimal `ui/app.slint`, and `src/os/traits.rs`**

Initialize `git init` (ignoring `/target`), commit `docs/` and `assets/` first, then configure `Cargo.toml` with exact Global Constraints (`slint = "~1.19"`, `windows = "0.58"`, `global-hotkey = "0.11"`, `nucleo-matcher = "0.3"`, `serde = "1.0"`, `toml = "0.8"`, and `[build-dependencies]`: `slint-build = "~1.19"`, `image = { version = "0.25", default-features = false, features = ["png"] }`, `winresource = "0.1"`).

- [ ] **Step 2: Write failing brand icon unit test in `src/brand_icon.rs`**

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_light_and_dark_brand_icons_have_exact_64x64_rgba_dimensions() {
        for icon in [brand_rgba_icon_light(), brand_rgba_icon_dark()] {
            assert_eq!(icon.width, 64);
            assert_eq!(icon.height, 64);
            assert_eq!(icon.data.len(), 64 * 64 * 4);
            assert!(icon.data.chunks_exact(4).any(|px| px[3] > 0));
        }
    }
}
```

- [ ] **Step 3: Implement `build.rs` and `src/brand_icon.rs`**

In `build.rs`:
1. Compile `ui/app.slint` via `slint_build::compile("ui/app.slint").unwrap()`.
2. Declare `cargo:rerun-if-changed` for `assets/ico/icon.ico`, `assets/png/quayra-light-64.png`, and `assets/png/quayra-dark-64.png`.
3. Decode `assets/png/quayra-light-64.png` and `assets/png/quayra-dark-64.png` (`to_rgba8()`) into `$OUT_DIR/quayra_light_64.rgba` and `$OUT_DIR/quayra_dark_64.rgba` (`16,384` bytes each).
4. On Windows target, embed `assets/ico/icon.ico` directly into PE resources via `winresource::WindowsResource::new().set_icon("assets/ico/icon.ico")`.

- [ ] **Step 4: Run `cargo test` to verify build-time icon downscaling, PE resource embedding, and Slint compilation**

Run: `cargo test --lib brand_icon`
Expected: PASS (`embedded_brand_icon_has_exact_64x64_rgba_dimensions_and_visible_pixels ... ok`)

- [ ] **Step 5: Commit foundation**

```bash
git add .gitignore Cargo.toml Cargo.lock build.rs ui/app.slint src/
git commit -m "build: scaffold Quayra crate, traits, and build-time logo.png icon pipeline"
```

---

### Task 2: Configuration (`config.toml`) & Dock Domain Logic

**Files:**
- Create: `src/features/mod.rs`
- Create: `src/features/config/mod.rs`
- Create: `src/features/config/schema.rs`
- Create: `src/features/dock/mod.rs`
- Modify: `src/lib.rs`

**Interfaces:**
- Consumes: `PlatformServices` (`expand_env`, `executable_exists`, `launch_target`)
- Produces:
  - `features::config::schema::{AppConfig, GeneralConfig, ThemeMode, DockConfig, LauncherConfig, PinConfig}` (`ThemeMode::{Light, Dark}` defaulting to `ThemeMode::Light`)
  - `features::config::{ConfigLoadOutcome, resolve_config_path, load_or_init_config_at, save_config_at}`:
    ```rust
    pub struct ConfigLoadOutcome {
        pub config: AppConfig,
        pub path: std::path::PathBuf,
        pub warning: Option<String>,
    }
    pub fn resolve_config_path(exe_dir: &std::path::Path, appdata_dir: Option<&std::path::Path>) -> std::path::PathBuf;
    pub fn load_or_init_config_at(path: &std::path::Path) -> ConfigLoadOutcome;
    ```
  - `features::dock::{ResolvedPin, DockModel}`:
    ```rust
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct ResolvedPin {
        pub name: String,
        pub target: String,
        pub args: String,
        pub working_dir: String,
    }
    impl DockModel {
        pub fn from_config(pins: &[PinConfig], platform: &dyn PlatformServices) -> Self;
        pub fn pins(&self) -> &[ResolvedPin];
        pub fn launch_pin(&self, index: usize, platform: &dyn PlatformServices) -> Result<(), String>;
    }
    ```

- [ ] **Step 1: Write failing tests for config resolution, malformed TOML protection, env expansion, and fallback target selection**

Include tests in `src/features/config/mod.rs` and `src/features/dock/mod.rs`:
- `portable_config_next_to_exe_takes_precedence_over_appdata`
- `missing_config_writes_default_toml_file_and_parses_cleanly`
- `malformed_toml_returns_default_with_warning_without_overwriting_user_file` (Review Focus #5)
- `dock_resolves_env_vars_and_falls_back_when_primary_target_missing` (Review Focus #1: `"wt.exe"` missing -> selects expanded `"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"`)

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --lib features::`
Expected: FAIL (unimplemented functions/types)

- [ ] **Step 3: Implement `features::config` and `features::dock`**

Implement `AppConfig::default()` matching Spec §6.5 (`hotkey = "Alt+Space"`, `theme = ThemeMode::Light`, `icon_size_px = 44`, `margin_bottom_px = 10`, `respect_taskbar_work_area = true`, `hide_on_fullscreen = true`, `max_results = 8`, and the 4 default pins). Implement `save_config_at` for persisting live theme toggles cleanly. Ensure `load_or_init_config_at` creates parent directories and writes default TOML only when `!path.exists()`, and NEVER overwrites an existing unreadable/malformed file.

- [ ] **Step 4: Run tests to verify they pass**

Run: `cargo test --lib features::`
Expected: PASS (all config and dock unit tests pass)

- [ ] **Step 5: Commit config and dock domain modules**

```bash
git add src/lib.rs src/features/
git commit -m "feat(domain): add offline config.toml loader and dock pin resolver"
```

---

### Task 3: Fast Offline Calculator Engine

**Files:**
- Create: `src/features/calculator/mod.rs`
- Modify: `src/features/mod.rs`

**Interfaces:**
- Produces:
  - `features::calculator::{CalcEvaluation, evaluate_expression}`:
    ```rust
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct CalcEvaluation {
        pub formatted_result: String,
        pub normalized_expr: String,
    }
    pub fn evaluate_expression(query: &str) -> Option<CalcEvaluation>;
    ```

- [ ] **Step 1: Write failing unit tests in `src/features/calculator/mod.rs`**

```rust
#[test]
fn evaluates_arithmetic_precedence_parentheses_powers_and_functions() {
    assert_eq!(evaluate_expression("125 * 48").unwrap().formatted_result, "6000");
    assert_eq!(evaluate_expression("(1920 - 640) / 2").unwrap().formatted_result, "640");
    assert_eq!(evaluate_expression("2^10 + sqrt(144) - abs(-5)").unwrap().formatted_result, "1031");
}

#[test]
fn eliminates_floating_point_noise_and_trailing_zeros() {
    assert_eq!(evaluate_expression("0.1 + 0.2").unwrap().formatted_result, "0.3");
    assert_eq!(evaluate_expression("10 / 4").unwrap().formatted_result, "2.5");
}

#[test]
fn rejects_standalone_numbers_app_names_and_invalid_math() {
    assert!(evaluate_expression("").is_none());
    assert!(evaluate_expression("42").is_none());
    assert!(evaluate_expression("-7").is_none());
    assert!(evaluate_expression("7-Zip").is_none());
    assert!(evaluate_expression("10 / 0").is_none());
    assert!(evaluate_expression("sqrt(-4)").is_none());
    assert!(evaluate_expression("2 ^ 10000").is_none());
}
```

- [ ] **Step 2: Run calculator tests to verify failure**

Run: `cargo test --lib features::calculator`
Expected: FAIL

- [ ] **Step 3: Implement zero-dependency recursive-descent parser in `src/features/calculator/mod.rs`**

Require at least one binary operator (`+`, `-`, `*`, `/`, `%`, `^`) or function call (`sqrt`, `abs`) or constant expression (`pi * 2`) so bare numbers (`"42"`, `"-7"`) return `None`; reject any leftover unexpected identifier tokens (`"7-Zip"` -> `None`); guard `!val.is_finite()` -> `None`; format `f64` rounded to 10 significant decimal places with trailing fractional zeros stripped and `-0` normalized to `"0"`.

- [ ] **Step 4: Run calculator tests to verify pass**

Run: `cargo test --lib features::calculator`
Expected: PASS

- [ ] **Step 5: Commit calculator module**

```bash
git add src/features/mod.rs src/features/calculator/mod.rs
git commit -m "feat(calculator): implement zero-dep offline math expression engine"
```

---

### Task 4: Fuzzy Search (`nucleo-matcher`), System Commands, & Launcher State Machine

**Files:**
- Create: `src/features/system_commands/mod.rs`
- Create: `src/features/search/mod.rs`
- Create: `src/features/launcher/mod.rs`
- Modify: `src/features/mod.rs`

**Interfaces:**
- Consumes: `IndexedApp`, `PowerAction`, `PlatformServices`, `evaluate_expression`
- Produces:
  - `features::system_commands::{SystemCommandId, SystemCommandDef, builtin_system_commands}`:
    - `SystemCommandId::{LockScreen, Sleep, RestartWindows, ToggleTheme, ReloadConfig, QuitQuayra}`
    - `requires_confirmation(&self) -> bool` (`true` for `Sleep`, `RestartWindows`, `QuitQuayra`; `false` for `LockScreen`, `ToggleTheme`, `ReloadConfig`)
  - `features::search::{SearchEngine, MatchCandidate, CandidateAction}`
  - `features::launcher::{LauncherState, LauncherRow, RowCategory, LauncherEffect}`:
    ```rust
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RowCategory {
        Calculator,
        System,
        App,
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum LauncherEffect {
        None,
        HideWindow,
        ToggleTheme,
        ReloadConfig,
        QuitApp,
    }

    impl LauncherState {
        pub fn new(apps: Vec<IndexedApp>, max_results: usize) -> Self;
        pub fn replace_index(&mut self, apps: Vec<IndexedApp>, max_results: usize);
        pub fn set_banner(&mut self, warning: Option<String>);
        pub fn banner(&self) -> Option<&str>;
        pub fn query(&self) -> &str;
        pub fn rows(&self) -> &[LauncherRow];
        pub fn selected_index(&self) -> usize;
        pub fn on_query_changed(&mut self, query: &str);
        pub fn move_up(&mut self);
        pub fn move_down(&mut self);
        pub fn on_escape(&mut self) -> LauncherEffect;
        pub fn reset_on_hide(&mut self);
        pub fn activate_selected(&mut self, platform: &dyn PlatformServices) -> LauncherEffect;
        pub fn activate_index(&mut self, index: usize, platform: &dyn PlatformServices) -> LauncherEffect;
    }
    ```

- [ ] **Step 1: Write failing unit tests for search ranking, wrap-around keyboard nav, 2-step confirmation disarming, and error banner handling**

Include tests in `src/features/search/mod.rs` and `src/features/launcher/mod.rs`:
- `calculator_row_ranks_above_fuzzy_matches_when_query_is_math`
- `fuzzy_search_matches_apps_and_indonesian_or_english_system_keywords` (`"tidur"` -> `Sleep`, `"kunci"` -> `Lock Screen`, `"vsc"` -> `"Visual Studio Code"`)
- `up_and_down_navigation_wraps_around_result_bounds`
- `destructive_command_requires_double_enter_and_disarms_on_move_edit_or_escape` (Review Focus #3)
- `escape_cancels_pending_confirmation_first_then_hides_window_on_second_escape`
- `failed_launch_sets_non_fatal_banner_and_keeps_launcher_open`

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --lib features::`
Expected: FAIL

- [ ] **Step 3: Implement `system_commands`, `search` (`nucleo_matcher::Matcher` with reusable `Vec<char>` buffer), and `launcher` state machine**

Ensure `SearchEngine` reuses a single `nucleo_matcher::Matcher` and `Vec<char>` UTF-32 buffer (`Utf32Str::new(text, &mut self.buf)`) across queries with zero per-item heap allocation. On empty query `""`, return up to `max_results` quick items (apps + `Lock Screen` + `Reload Quayra Config` + `Quit Quayra`). When `PendingConfirm` is active on the selected row, rewrite that row's display subtitle to `"Tekan Enter sekali lagi untuk konfirmasi (Esc untuk batal)"`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --lib features::`
Expected: PASS

- [ ] **Step 5: Commit search, system commands, and launcher state machine**

```bash
git add src/features/
git commit -m "feat(launcher): add nucleo fuzzy search, system commands, and 2-step safety state machine"
```

---

### Task 5: Windows OS Layer Part 1 (`.lnk` Scanner, Bounded LRU Icon Extractor, Process, Power, & Clipboard)

**Files:**
- Create: `src/os/windows/mod.rs`
- Create: `src/os/windows/shortcuts.rs`
- Create: `src/os/windows/icons.rs`
- Create: `src/os/windows/process.rs`
- Create: `src/os/windows/power.rs`
- Create: `src/os/windows/clipboard.rs`
- Modify: `src/os/mod.rs`

**Interfaces:**
- Consumes: `RgbaIcon`, `IndexedApp`, `PowerAction`, `PlatformServices`
- Produces:
  - `os::windows::WindowsPlatform` implementing `PlatformServices`
  - `os::windows::icons::{IconCache, bgra_to_rgba_in_place}` (32-entry bounded LRU cache for `32x32` Launcher icons; direct extraction for `48x48` Dock icons)
  - `os::windows::shortcuts::{scan_shortcut_dirs, deduplicate_apps}`

- [ ] **Step 1: Write failing unit tests for BGRA-to-RGBA conversion (including legacy alpha-0 GDI icons), 32-entry LRU eviction, and `.lnk` deduplication**

Include tests in `src/os/windows/icons.rs` and `src/os/windows/shortcuts.rs`:
- `bgra_to_rgba_swaps_channels_and_preserves_alpha_when_present`
- `bgra_to_rgba_restores_opaque_alpha_for_legacy_zero_alpha_gdi_icons` (Review Focus #4)
- `lru_icon_cache_never_exceeds_32_entries_and_retains_recently_used` (Review Focus #4)
- `deduplicate_apps_merges_case_insensitive_names_and_skips_empty_targets` (Review Focus #4)
- `expand_env_expands_windows_environment_variables` (`%WINDIR%\explorer.exe` -> existing `explorer.exe`)

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --lib os::windows::`
Expected: FAIL

- [ ] **Step 3: Implement `shortcuts.rs`, `icons.rs`, `process.rs`, `power.rs`, `clipboard.rs`, and `WindowsPlatform`**

- `shortcuts.rs`: Walk `%APPDATA%\Microsoft\Windows\Start Menu\Programs` and `%PROGRAMDATA%\Microsoft\Windows\Start Menu\Programs` up to depth 5; initialize COM (`CoInitializeEx(None, COINIT_APARTMENTTHREADED)`) safely (accepting `S_OK`, `S_FALSE`, or `RPC_E_CHANGED_MODE`), resolve `.lnk` via `IShellLinkW` + `IPersistFile`, fall back to launching the `.lnk` path itself via `ShellExecuteExW` when a UWP/advertised `.lnk` has an empty raw target path so valid Start Menu shortcuts still work!
- `icons.rs`: Extract `HICON` via `SHGetFileInfoW` (`SHGFI_ICON`), read `GetIconInfo` + `GetDIBits` (`BI_RGB`, 32-bit top-down `-height`), destroy `HBITMAP`s and `DestroyIcon` immediately in a RAII guard so zero GDI handles leak, convert BGRA -> RGBA8, and cache `32x32` icons in a 32-capacity `VecDeque`.
- `process.rs`: Non-blocking `ShellExecuteExW` (`SW_SHOWNORMAL`, `SEE_MASK_FLAG_NO_UI`).
- `power.rs`: `LockWorkStation()`, `SetSuspendState(false, false, false)`, and `OpenProcessToken` + `LookupPrivilegeValueW(SE_SHUTDOWN_NAME)` + `AdjustTokenPrivileges` + `ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER)`.
- `clipboard.rs`: `OpenClipboard` + `EmptyClipboard` + `GlobalAlloc(GMEM_MOVEABLE)` UTF-16 null-terminated + `SetClipboardData(CF_UNICODETEXT)`.

- [ ] **Step 4: Run tests (including live local Start Menu scan smoke test on Windows) to verify pass**

Run: `cargo test --lib os::windows::`
Expected: PASS

- [ ] **Step 5: Commit Windows OS services**

```bash
git add src/os/
git commit -m "feat(os-win32): add Start Menu .lnk scanner, bounded LRU icon loader, process, power, and clipboard"
```

---

### Task 6: Windows OS Layer Part 2 (Single-Instance, Fullscreen Watcher, Monitor/DPI Positioning, HWND Styles/DWM, & Global Hotkey)

**Files:**
- Create: `src/os/windows/single_instance.rs`
- Create: `src/os/windows/shell_events.rs`
- Create: `src/os/windows/hwnd.rs`
- Create: `src/os/windows/window_style.rs`
- Create: `src/os/windows/monitor.rs`
- Create: `src/os/windows/hotkey.rs`
- Modify: `src/os/windows/mod.rs`

**Interfaces:**
- Produces:
  - `os::windows::single_instance::{SingleInstanceGuard, InstanceCheckResult}` (`Primary(SingleInstanceGuard)` or `SecondaryNotified`)
  - `os::windows::shell_events::{ShellEventReceiver, ShellEvent}` (`FullscreenChanged(bool)`, `ActivateLauncherIpc`)
  - `os::windows::monitor::{MonitorMetrics, PhysicalRect, compute_dock_bounds, compute_launcher_bounds, primary_monitor_metrics}`
  - `os::windows::hwnd::extract_hwnd(window: &slint::Window) -> Option<windows::Win32::Foundation::HWND>`
  - `os::windows::window_style::{apply_dock_window_style, apply_launcher_window_style, set_window_bounds_topmost, focus_launcher_window, attach_brand_window_icon}` (`attach_brand_window_icon(window: &slint::Window, dark_mode: bool)`)
  - `os::windows::hotkey::{HotkeyGuard, register_global_hotkey}`

- [ ] **Step 1: Write failing unit tests for DPI-aware Dock & Launcher positioning math and hotkey string parsing**

Include tests in `src/os/windows/monitor.rs` and `src/os/windows/hotkey.rs`:
- `dock_bounds_center_horizontally_above_taskbar_work_area_at_150_percent_dpi`
- `dock_bounds_use_monitor_bottom_when_respect_taskbar_work_area_is_false`
- `launcher_bounds_center_horizontally_at_upper_fifth_of_monitor`
- `parses_alt_space_and_custom_config_hotkeys_and_reports_invalid_strings_cleanly`

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test --lib os::windows::`
Expected: FAIL

- [ ] **Step 3: Implement `single_instance.rs`, `shell_events.rs`, `hwnd.rs`, `window_style.rs`, `monitor.rs`, and `hotkey.rs`**

- `single_instance.rs` & `shell_events.rs`: `CreateMutexW` on `"Local\\QuayraSingleInstance_v1"`. Hidden `0x0` Win32 window class `"QuayraShellEventReceiver"` registered with `SHAppBarMessage(ABM_NEW)` (`uCallbackMessage = WM_APP + 1`) to catch `ABN_FULLSCREENAPP` (`lParam != 0`) and `WM_APP + 2` (secondary instance launch IPC), invoking a Rust callback on the main thread and unregistering `ABM_REMOVE` + `DestroyWindow` in `Drop`.
- `window_style.rs`: Set `GWL_EXSTYLE` (`(ex | WS_EX_TOOLWINDOW) & !WS_EX_APPWINDOW`, plus `WS_EX_NOACTIVATE` on Dock only), call `DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND)` so outer transparent frames never render rectangular Win11 DWM borders/shadows, and implement `focus_launcher_window(hwnd)` using `ShowWindow(SW_SHOW)` + `SetWindowPos(HWND_TOPMOST)` + `SetForegroundWindow(hwnd)`. Also set `winit` window icon via `attach_brand_window_icon(window, dark_mode)` using `brand_rgba_icon_dark()` when `dark_mode` is `true` and `brand_rgba_icon_light()` otherwise.
- `hotkey.rs`: Parse `"Alt+Space"` (or `Ctrl+...`, `Shift+...`, `Super+...`) into `global_hotkey::hotkey::HotKey`, initialize `GlobalHotKeyManager::new()` on the main thread, and wire `GlobalHotKeyEvent::set_event_handler` filtering exclusively `HotKeyState::Pressed` -> `slint::invoke_from_event_loop`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test --lib os::windows::`
Expected: PASS

- [ ] **Step 5: Commit Win32 windowing, monitor, single-instance, shell events, and hotkey modules**

```bash
git add src/os/windows/
git commit -m "feat(os-windowing): add Win32 HWND/DWM styling, DPI positioning, fullscreen watcher, and WM_HOTKEY"
```

---

### Task 7: Slint `~1.19` Modular UI (`ui/`), UI Bridge (`src/ui_bridge/`), & Full Application Wiring

**Files:**
- Create: `ui/theme/tokens.slint`
- Create: `ui/components/glass_surface.slint`
- Create: `ui/components/dock_icon.slint`
- Create: `ui/components/search_input.slint`
- Create: `ui/components/result_item.slint`
- Create: `ui/windows/dock_window.slint`
- Create: `ui/windows/launcher_window.slint`
- Modify: `ui/app.slint`
- Create: `src/ui_bridge/mod.rs`
- Create: `src/ui_bridge/dock_vm.rs`
- Create: `src/ui_bridge/launcher_vm.rs`
- Create: `src/app_controller.rs`
- Modify: `src/lib.rs`
- Modify: `src/main.rs`

**Interfaces:**
- Consumes: All modules from Tasks 1-6.
- Produces:
  - Slint components exported in `ui/app.slint`: `DockWindow`, `LauncherWindow`, `DockItemData`, `LauncherRowData`
  - `src/app_controller::AppController::initialize_and_run() -> Result<(), Box<dyn std::error::Error>>`
  - Final single binary `target/release/quayra.exe`

- [ ] **Step 1: Build modular Slint UI components (`ui/theme/`, `ui/components/`, `ui/windows/`, `ui/app.slint`)**

Implement the light and dark palette via `export global ThemeTokens` in `ui/theme/tokens.slint`:
- `tokens.slint`: `in-out property <bool> dark-mode: false;` exposing reactive computed properties:
  - Light (Default): `surface-glass: rgba(250, 249, 246, 0.92)` (`#FAF9F6`), `border-subtle: #D8D6CE`, `text-primary: #141517`, `text-secondary: #5C5A54`, `accent: #C94A22`, `row-selected-bg: rgba(201, 74, 34, 0.12)`
  - Dark: `surface-glass: rgba(20, 21, 23, 0.90)` (`#141517`), `border-subtle: #2B2D33`, `text-primary: #F5F4F0`, `text-secondary: #A3A098`, `accent: #DE5A30`, `row-selected-bg: rgba(222, 90, 48, 0.16)`
  - Tiered border radii: `16px` surface, `10px` items, `6px` category badges.
- `dock_window.slint`: `no-frame: true; background: transparent; always-on-top: true;` logical height `92px` (`58px` glass pill anchored at bottom + `34px` headroom at top for `140ms` smooth hover lift + tooltip pill), pinned app icons + `1px` vertical divider + built-in Quayra Launcher button using the theme-matched Quayra brand icon (`quayra-light-64` / `quayra-dark-64`).
- `launcher_window.slint`: `no-frame: true; background: transparent; always-on-top: true; width: 640px; height: 420px;`, `SearchInput` forwarding `UpArrow`, `DownArrow`, `Return`, `Escape` keys and exposing `public function focus-input()`, optional warning/error banner strip, 8-row result list (`APP` / `CALC` / `SYS` badge, icon or initial fallback, title, subtitle, `3px` left Terracotta focus indicator), and explicit empty-state view (`"Tidak ditemukan aplikasi atau perintah yang cocok"`).

- [ ] **Step 2: Write unit/integration tests for `ui_bridge` RGBA-to-`slint::Image` conversion and `AppController` state coordination**

Verify headless model adapter tests in `src/ui_bridge/` that `rgba_icon_to_slint_image(&brand_rgba_icon_light())` and `brand_rgba_icon_dark()` produce `64x64` `slint::Image`s, `ThemeMode` maps cleanly to `dark_mode: bool`, and `LauncherRow` maps cleanly to `LauncherRowData` (category badge strings `"CALC"`, `"SYS"`, `"APP"`, initial fallback letter, and active selection highlight).

- [ ] **Step 3: Implement `src/ui_bridge/`, `src/app_controller.rs`, and `src/main.rs`**

In `src/main.rs`:
1. `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`
2. Check `SingleInstanceGuard`: if `SecondaryNotified`, return `Ok(())` immediately.
3. Configure `slint::BackendSelector::new().backend_name("winit".into()).require_d3d().select()?`.
4. Initialize `AppController`:
   - Load `config.toml` (`resolve_config_path` + `load_or_init_config_at`), scan Start Menu `.lnk` shortcuts, extract `48x48` icons for Dock pins + `64x64` Quayra brand icon for the Dock's right-end Launcher toggle button.
   - Show `DockWindow`, apply Win32 `DockWindow` styles (`WS_EX_TOOLWINDOW`, remove `WS_EX_APPWINDOW`, `WS_EX_NOACTIVATE`, `DWMWCP_DONOTROUND`, `HWND_TOPMOST` positioned via `compute_dock_bounds`, attach Quayra window icon).
   - Prepare `LauncherWindow`: on initial setup, realize `HWND` positioned off-screen or hidden immediately after applying `WS_EX_TOOLWINDOW` + removing `WS_EX_APPWINDOW` + `DWMWCP_DONOTROUND` + `on_winit_window_event` watching `WindowEvent::Focused(false)` -> hide & reset state.
   - Register `ShellEventReceiver` (`ABN_FULLSCREENAPP` -> auto-hide/restore `DockWindow` when `hide_on_fullscreen` is `true`; `ActivateLauncherIpc` -> show & focus `LauncherWindow`).
   - Register `Alt + Space` (or configured hotkey) via `register_global_hotkey`. If hotkey registration fails or `ConfigLoadOutcome.warning` is `Some`, open `LauncherWindow` once on startup displaying the warning banner so the user is informed immediately.
   - Run `slint::run_event_loop_until_quit()?`.

- [ ] **Step 4: Build debug & release binaries, run full test suite, and verify runtime behavior & memory footprint**

Run:
```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```
Then launch `target\release\quayra.exe` briefly in background, verify process runs without crashing, measure working-set memory via `Get-Process quayra`, verify PE icon exists on `target\release\quayra.exe`, and stop cleanly.
Expected:
- All unit & integration tests PASS, zero clippy warnings.
- `target\release\quayra.exe` builds cleanly with `opt-level = "z"`, `lto = true`, `strip = true`, `panic = "abort"`.
- Process starts cleanly under Direct3D without console window or crash.

- [ ] **Step 5: Commit UI, bridge, controller, and release wiring**

```bash
git add ui/ src/
git commit -m "feat(ui): wire Direct3D DockWindow and LauncherWindow with modular Slint components"
```
