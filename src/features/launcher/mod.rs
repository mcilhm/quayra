use crate::features::search::{CandidateAction, MatchCandidate, SearchEngine};
use crate::features::system_commands::SystemCommandId;
use crate::os::traits::{IndexedApp, PlatformServices, PowerAction};

const CONFIRM_PROMPT: &str = "Tekan Enter sekali lagi untuk konfirmasi (Esc untuk batal)";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowCategory {
    Calculator,
    System,
    App,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherRow {
    pub category: RowCategory,
    pub title: String,
    pub subtitle: String,
    pub icon_source: Option<String>,
    pub use_brand_icon: bool,
    pub pending_confirm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherEffect {
    None,
    HideWindow,
    ToggleTheme,
    ReloadConfig,
    OpenSettings,
    QuitApp,
}

pub struct LauncherState {
    engine: SearchEngine,
    query: String,
    candidates: Vec<MatchCandidate>,
    rows: Vec<LauncherRow>,
    selected_index: usize,
    pending_confirm_index: Option<usize>,
    banner: Option<String>,
}

impl LauncherState {
    pub fn new(apps: Vec<IndexedApp>, max_results: usize) -> Self {
        let mut engine = SearchEngine::new(apps, max_results);
        let candidates = engine.query("");
        let mut state = Self {
            engine,
            query: String::new(),
            candidates,
            rows: Vec::new(),
            selected_index: 0,
            pending_confirm_index: None,
            banner: None,
        };
        state.rebuild_rows();
        state
    }

    pub fn replace_index(&mut self, apps: Vec<IndexedApp>, max_results: usize) {
        self.engine.replace_index(apps, max_results);
        self.pending_confirm_index = None;
        self.candidates = self.engine.query(&self.query);
        if self.selected_index >= self.candidates.len() {
            self.selected_index = 0;
        }
        self.rebuild_rows();
    }

    /// Display name of an indexed app, looked up by its launch target.
    pub fn app_name(&self, target: &str) -> Option<&str> {
        self.engine
            .apps()
            .iter()
            .find(|app| app.launch_path.eq_ignore_ascii_case(target))
            .map(|app| app.name.as_str())
    }

    /// Launch target of the indexed app with this display name.
    pub fn app_target(&self, name: &str) -> Option<&str> {
        self.engine
            .apps()
            .iter()
            .find(|app| app.name.eq_ignore_ascii_case(name))
            .map(|app| app.launch_path.as_str())
    }

    pub fn set_banner(&mut self, warning: Option<String>) {
        self.banner = warning;
    }

    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn rows(&self) -> &[LauncherRow] {
        &self.rows
    }

    pub fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub fn on_query_changed(&mut self, query: &str) {
        self.query.clear();
        self.query.push_str(query);
        self.pending_confirm_index = None;
        self.selected_index = 0;
        self.candidates = self.engine.query(&self.query);
        self.rebuild_rows();
    }

    pub fn move_up(&mut self) {
        if self.candidates.is_empty() {
            self.selected_index = 0;
            return;
        }
        self.pending_confirm_index = None;
        if self.selected_index == 0 {
            self.selected_index = self.candidates.len() - 1;
        } else {
            self.selected_index -= 1;
        }
        self.rebuild_rows();
    }

    pub fn move_down(&mut self) {
        if self.candidates.is_empty() {
            self.selected_index = 0;
            return;
        }
        self.pending_confirm_index = None;
        self.selected_index = (self.selected_index + 1) % self.candidates.len();
        self.rebuild_rows();
    }

    pub fn on_escape(&mut self) -> LauncherEffect {
        if self.pending_confirm_index.take().is_some() {
            self.rebuild_rows();
            LauncherEffect::None
        } else {
            LauncherEffect::HideWindow
        }
    }

    pub fn reset_on_hide(&mut self) {
        self.pending_confirm_index = None;
        self.banner = None;
        self.on_query_changed("");
    }

    pub fn activate_selected(&mut self, platform: &dyn PlatformServices) -> LauncherEffect {
        let idx = self.selected_index;
        self.activate_index(idx, platform)
    }

    pub fn activate_index(
        &mut self,
        index: usize,
        platform: &dyn PlatformServices,
    ) -> LauncherEffect {
        if index >= self.candidates.len() {
            return LauncherEffect::None;
        }
        if self.selected_index != index {
            self.selected_index = index;
            self.pending_confirm_index = None;
        }

        let action = self.candidates[index].action.clone();
        match action {
            CandidateAction::CopyCalculation(value) => match platform.copy_clipboard_text(&value) {
                Ok(()) => {
                    self.banner = None;
                    LauncherEffect::HideWindow
                }
                Err(err) => {
                    self.banner = Some(err);
                    LauncherEffect::None
                }
            },
            CandidateAction::LaunchApp(app_idx) => {
                let Some(app) = self.engine.apps().get(app_idx) else {
                    self.banner = Some("Entri aplikasi tidak lagi tersedia.".to_string());
                    return LauncherEffect::None;
                };
                match platform.launch_target(&app.launch_path, &app.args, &app.working_dir) {
                    Ok(()) => {
                        self.banner = None;
                        LauncherEffect::HideWindow
                    }
                    Err(err) => {
                        self.banner = Some(err);
                        LauncherEffect::None
                    }
                }
            }
            CandidateAction::SystemCommand(cmd_id) => {
                if cmd_id.requires_confirmation() && self.pending_confirm_index != Some(index) {
                    self.pending_confirm_index = Some(index);
                    self.rebuild_rows();
                    return LauncherEffect::None;
                }

                self.pending_confirm_index = None;
                self.rebuild_rows();

                match cmd_id {
                    SystemCommandId::LockScreen => {
                        self.run_power(PowerAction::Lock, platform)
                    }
                    SystemCommandId::Sleep => {
                        self.run_power(PowerAction::Sleep, platform)
                    }
                    SystemCommandId::RestartWindows => {
                        self.run_power(PowerAction::Restart, platform)
                    }
                    SystemCommandId::ToggleTheme => {
                        self.banner = None;
                        LauncherEffect::ToggleTheme
                    }
                    SystemCommandId::ReloadConfig => {
                        self.banner = None;
                        LauncherEffect::ReloadConfig
                    }
                    SystemCommandId::OpenSettings => LauncherEffect::OpenSettings,
                    SystemCommandId::QuitQuayra => {
                        self.banner = None;
                        LauncherEffect::QuitApp
                    }
                }
            }
        }
    }

    fn run_power(
        &mut self,
        action: PowerAction,
        platform: &dyn PlatformServices,
    ) -> LauncherEffect {
        match platform.execute_power(action) {
            Ok(()) => {
                self.banner = None;
                LauncherEffect::HideWindow
            }
            Err(err) => {
                self.banner = Some(err);
                LauncherEffect::None
            }
        }
    }

    fn rebuild_rows(&mut self) {
        self.rows.clear();
        for (idx, candidate) in self.candidates.iter().enumerate() {
            let category = match candidate.action {
                CandidateAction::CopyCalculation(_) => RowCategory::Calculator,
                CandidateAction::SystemCommand(_) => RowCategory::System,
                CandidateAction::LaunchApp(_) => RowCategory::App,
            };
            let pending_confirm = self.pending_confirm_index == Some(idx);
            let subtitle = if pending_confirm {
                CONFIRM_PROMPT.to_string()
            } else {
                candidate.subtitle.clone()
            };
            self.rows.push(LauncherRow {
                category,
                title: candidate.title.clone(),
                subtitle,
                icon_source: candidate.icon_source.clone(),
                use_brand_icon: candidate.use_brand_icon,
                pending_confirm,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::os::traits::{PowerAction, RgbaIcon};
    use std::cell::RefCell;

    struct MockPlatform {
        fail_launch: bool,
        power_calls: RefCell<Vec<PowerAction>>,
        clipboard: RefCell<Option<String>>,
        launched: RefCell<Vec<String>>,
    }

    impl MockPlatform {
        fn new() -> Self {
            Self {
                fail_launch: false,
                power_calls: RefCell::new(Vec::new()),
                clipboard: RefCell::new(None),
                launched: RefCell::new(Vec::new()),
            }
        }
    }

    impl PlatformServices for MockPlatform {
        fn expand_env(&self, input: &str) -> String {
            input.to_string()
        }

        fn executable_exists(&self, _target: &str) -> bool {
            true
        }

        fn launch_target(&self, target: &str, _args: &str, _working_dir: &str) -> Result<(), String> {
            if self.fail_launch {
                Err("Gagal meluncurkan target uji".to_string())
            } else {
                self.launched.borrow_mut().push(target.to_string());
                Ok(())
            }
        }

        fn execute_power(&self, action: PowerAction) -> Result<(), String> {
            self.power_calls.borrow_mut().push(action);
            Ok(())
        }

        fn copy_clipboard_text(&self, text: &str) -> Result<(), String> {
            *self.clipboard.borrow_mut() = Some(text.to_string());
            Ok(())
        }

        fn load_icon(&mut self, _source_path: &str, _size_px: u32) -> Option<RgbaIcon> {
            None
        }
    }

    fn test_apps() -> Vec<IndexedApp> {
        vec![
            IndexedApp {
                name: "Notepad".to_string(),
                subtitle: "Aplikasi".to_string(),
                launch_path: "notepad.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "notepad.exe".to_string(),
            },
            IndexedApp {
                name: "Explorer".to_string(),
                subtitle: "Aplikasi".to_string(),
                launch_path: "explorer.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "explorer.exe".to_string(),
            },
        ]
    }

    #[test]
    fn up_and_down_navigation_wraps_around_result_bounds() {
        let mut state = LauncherState::new(test_apps(), 8);
        let count = state.rows().len();
        assert!(count >= 2);
        assert_eq!(state.selected_index(), 0);

        state.move_up();
        assert_eq!(state.selected_index(), count - 1);

        state.move_down();
        assert_eq!(state.selected_index(), 0);
    }

    #[test]
    fn destructive_command_requires_double_enter_and_disarms_on_move_edit_or_escape() {
        let platform = MockPlatform::new();
        let mut state = LauncherState::new(test_apps(), 8);

        state.on_query_changed("Restart Windows");
        assert!(!state.rows().is_empty());
        assert_eq!(state.rows()[0].title, "Restart Windows");

        // First Enter arms confirmation without firing power action
        let effect1 = state.activate_selected(&platform);
        assert_eq!(effect1, LauncherEffect::None);
        assert!(platform.power_calls.borrow().is_empty());
        assert!(state.rows()[0].pending_confirm);
        assert!(state.rows()[0].subtitle.contains("Tekan Enter sekali lagi"));

        // Moving selection disarms confirmation immediately
        state.move_down();
        assert!(state.rows().iter().all(|r| !r.pending_confirm));

        // Re-select Restart Windows, arm again, then edit query -> disarms
        state.on_query_changed("Restart Windows");
        let _ = state.activate_selected(&platform);
        assert!(state.rows()[0].pending_confirm);

        state.on_query_changed("Lock Screen");
        assert!(state.rows().iter().all(|r| !r.pending_confirm));
        // Lock Screen does NOT require double confirmation -> fires immediately on first Enter
        let lock_effect = state.activate_selected(&platform);
        assert_eq!(lock_effect, LauncherEffect::HideWindow);
        assert_eq!(*platform.power_calls.borrow(), vec![PowerAction::Lock]);

        // Now test full 2-step Enter confirmation on Restart Windows
        state.on_query_changed("Restart Windows");
        assert_eq!(state.activate_selected(&platform), LauncherEffect::None);
        assert_eq!(state.activate_selected(&platform), LauncherEffect::HideWindow);
        assert_eq!(
            *platform.power_calls.borrow(),
            vec![PowerAction::Lock, PowerAction::Restart]
        );
    }

    #[test]
    fn escape_cancels_pending_confirmation_first_then_hides_window_on_second_escape() {
        let platform = MockPlatform::new();
        let mut state = LauncherState::new(test_apps(), 8);

        state.on_query_changed("Quit Quayra");
        assert_eq!(state.activate_selected(&platform), LauncherEffect::None);
        assert!(state.rows()[0].pending_confirm);

        // First Esc cancels confirmation only
        assert_eq!(state.on_escape(), LauncherEffect::None);
        assert!(!state.rows()[0].pending_confirm);

        // Second Esc hides window
        assert_eq!(state.on_escape(), LauncherEffect::HideWindow);
    }

    #[test]
    fn failed_launch_sets_non_fatal_banner_and_keeps_launcher_open() {
        let mut platform = MockPlatform::new();
        platform.fail_launch = true;
        let mut state = LauncherState::new(test_apps(), 8);

        state.on_query_changed("Notepad");
        let effect = state.activate_selected(&platform);
        assert_eq!(effect, LauncherEffect::None);
        assert!(state.banner().is_some());
    }
}
