use std::time::{SystemTime, UNIX_EPOCH};

use crate::features::clipboard_history::{Clip, ClipboardHistory};
use crate::features::config::schema::BarItem;
use crate::features::config::schema::{QuicklinkConfig, SnippetConfig};
use crate::features::files::FileIndex;
use crate::features::search::{CandidateAction, MatchCandidate, OpenWindow, SearchEngine};
use crate::features::system_commands::SystemCommandId;
use crate::features::usage::UsageStats;
use crate::os::traits::{IndexedApp, PlatformServices, PowerAction, WindowPlacement};

const CONFIRM_PROMPT: &str = "Press Enter again to confirm, or Esc to cancel";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowCategory {
    Calculator,
    System,
    App,
    Window,
    File,
    Link,
    Text,
    Image,
}

/// What the list searches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherMode {
    #[default]
    Everything,
    Clipboard,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherRow {
    pub category: RowCategory,
    pub title: String,
    pub subtitle: String,
    pub icon_source: Option<String>,
    pub command: Option<SystemCommandId>,
    pub pending_confirm: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherEffect {
    None,
    HideWindow,
    /// The mode changed, so the search field has to be emptied.
    ClearQuery,
    /// The text is on the clipboard; paste it into the previous window.
    Paste,
    ArrangeWindow(WindowPlacement),
    /// `OpenWindow::number` of the window to switch to.
    ActivateWindow(isize),
    SaveClipboardHistory,
    ToggleTheme,
    ReloadConfig,
    EditConfig,
    OpenSettings,
    OpenPanel(BarItem),
    QuitApp,
}

pub struct LauncherState {
    engine: SearchEngine,
    history: ClipboardHistory,
    mode: LauncherMode,
    /// Whether Esc returns to the full search instead of closing.
    mode_is_nested: bool,
    query: String,
    candidates: Vec<MatchCandidate>,
    rows: Vec<LauncherRow>,
    /// Changes whenever `rows` does, so unchanged lists are not drawn again.
    revision: u64,
    selected_index: usize,
    pending_confirm_index: Option<usize>,
    banner: Option<String>,
    usage_changed: bool,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

impl LauncherState {
    pub fn new(apps: Vec<IndexedApp>, max_results: usize) -> Self {
        let mut state = Self {
            engine: SearchEngine::new(apps, max_results),
            history: ClipboardHistory::default(),
            mode: LauncherMode::Everything,
            mode_is_nested: false,
            query: String::new(),
            candidates: Vec::new(),
            rows: Vec::new(),
            revision: 0,
            selected_index: 0,
            pending_confirm_index: None,
            banner: None,
            usage_changed: false,
        };
        state.search();
        state
    }

    pub fn replace_index(&mut self, apps: Vec<IndexedApp>, files: FileIndex, max_results: usize) {
        self.engine.replace_index(apps, max_results);
        self.engine.files = files;
        self.search();
    }

    pub fn set_shortcuts(
        &mut self,
        quicklinks: Vec<QuicklinkConfig>,
        snippets: Vec<SnippetConfig>,
    ) {
        self.engine.quicklinks = quicklinks;
        self.engine.snippets = snippets;
        self.search();
    }

    pub fn set_windows(&mut self, windows: Vec<OpenWindow>) {
        self.engine.windows = windows;
        self.search();
    }

    pub fn set_usage(&mut self, usage: UsageStats) {
        self.engine.usage = usage;
        self.search();
    }

    /// The statistics, if they changed since the last call.
    pub fn take_changed_usage(&mut self) -> Option<&UsageStats> {
        std::mem::take(&mut self.usage_changed).then_some(&self.engine.usage)
    }

    pub fn set_history(&mut self, history: ClipboardHistory) {
        self.history = history;
        self.search();
    }

    pub fn history(&self) -> &ClipboardHistory {
        &self.history
    }

    /// Returns whether the history changed.
    pub fn remember_copy(&mut self, clip: Clip, max_items: usize) -> bool {
        let changed = self.history.push(clip, max_items);
        if changed && self.mode == LauncherMode::Clipboard {
            self.search();
        }
        changed
    }

    pub fn mode(&self) -> LauncherMode {
        self.mode
    }

    /// Opens the launcher directly in `mode`, so Esc closes it.
    pub fn open_mode(&mut self, mode: LauncherMode) {
        self.enter_mode(mode, false);
    }

    fn enter_mode(&mut self, mode: LauncherMode, nested: bool) {
        self.mode = mode;
        self.mode_is_nested = nested;
        self.banner = None;
        self.on_query_changed("");
    }

    /// Every app, sorted by name.
    pub fn apps(&self) -> &[IndexedApp] {
        self.engine.apps()
    }

    /// Positions in `apps` of the ones the user opens most, the best first.
    pub fn often_used(&self) -> Vec<usize> {
        let now = unix_now();
        let bonus = |app: &IndexedApp| self.engine.usage.bonus(&app.launch_path, now);
        let mut used: Vec<(u32, usize)> = self
            .apps()
            .iter()
            .enumerate()
            .map(|(index, app)| (bonus(app), index))
            .filter(|(bonus, _)| *bonus > 0)
            .collect();
        used.sort_by_key(|(bonus, index)| (std::cmp::Reverse(*bonus), *index));
        used.into_iter().map(|(_, index)| index).collect()
    }

    /// Nothing is typed and nothing has to be said, so Start can show its apps.
    pub fn is_idle(&self) -> bool {
        self.mode == LauncherMode::Everything && self.query.is_empty() && self.banner.is_none()
    }

    /// Opens an app from the list of all apps, as if it had been searched for.
    pub fn launch_app(&mut self, index: usize, platform: &dyn PlatformServices) -> LauncherEffect {
        let Some(app) = self.engine.apps().get(index).cloned() else {
            return LauncherEffect::None;
        };
        let result = platform.launch_target(&app.launch_path, &app.args, &app.working_dir);
        let effect = self.finish(result, LauncherEffect::HideWindow);
        if effect != LauncherEffect::None {
            self.engine.usage.record(&app.launch_path, unix_now());
            self.usage_changed = true;
        }
        effect
    }

    pub fn is_index_empty(&self) -> bool {
        self.engine.apps().is_empty()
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

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn on_query_changed(&mut self, query: &str) {
        self.query.clear();
        self.query.push_str(query);
        self.selected_index = 0;
        self.search();
    }

    fn search(&mut self) {
        self.pending_confirm_index = None;
        self.candidates = match self.mode {
            LauncherMode::Everything => self.engine.query(&self.query, unix_now()),
            LauncherMode::Files => self.engine.query_files(&self.query, unix_now()),
            LauncherMode::Clipboard => self.engine.query_clipboard(&self.history, &self.query),
        };
        if self.selected_index >= self.candidates.len() {
            self.selected_index = 0;
        }
        self.rebuild_rows();
    }

    fn cancel_confirmation(&mut self) -> bool {
        let pending = self.pending_confirm_index.take().is_some();
        if pending {
            self.rebuild_rows();
        }
        pending
    }

    pub fn move_up(&mut self) {
        self.cancel_confirmation();
        let count = self.candidates.len();
        if count > 0 {
            self.selected_index = (self.selected_index + count - 1) % count;
        }
    }

    pub fn move_down(&mut self) {
        self.cancel_confirmation();
        let count = self.candidates.len();
        if count > 0 {
            self.selected_index = (self.selected_index + 1) % count;
        }
    }

    pub fn on_escape(&mut self) -> LauncherEffect {
        if self.cancel_confirmation() {
            LauncherEffect::None
        } else if self.mode_is_nested {
            self.enter_mode(LauncherMode::Everything, false);
            LauncherEffect::ClearQuery
        } else {
            LauncherEffect::HideWindow
        }
    }

    pub fn reset_on_hide(&mut self) {
        self.enter_mode(LauncherMode::Everything, false);
    }

    /// The selected entry of the clipboard history, for the detail view.
    pub fn selected_clip(&self) -> Option<&Clip> {
        let candidate = self.candidates.get(self.selected_index)?;
        match &candidate.action {
            CandidateAction::Paste(clip) if self.mode == LauncherMode::Clipboard => Some(clip),
            _ => None,
        }
    }

    /// Removes the selected entry from the clipboard history.
    pub fn delete_selected(&mut self) -> LauncherEffect {
        if self.mode != LauncherMode::Clipboard {
            return LauncherEffect::None;
        }
        let Some(clip) = self.selected_clip().cloned() else {
            return LauncherEffect::None;
        };
        self.history.remove(&clip);
        self.search();
        LauncherEffect::SaveClipboardHistory
    }

    /// Ctrl+Enter: copy text without pasting it, or show a file in its folder.
    pub fn activate_selected_alternative(
        &mut self,
        platform: &dyn PlatformServices,
    ) -> LauncherEffect {
        let action = self
            .candidates
            .get(self.selected_index)
            .map(|candidate| candidate.action.clone());
        match action {
            Some(CandidateAction::Paste(clip)) => {
                self.finish(platform.copy_clip(&clip), LauncherEffect::HideWindow)
            }
            Some(CandidateAction::OpenFile(path)) => {
                self.finish(platform.reveal_file(&path), LauncherEffect::HideWindow)
            }
            _ => self.activate_selected(platform),
        }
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
        let Some(candidate) = self.candidates.get(index).cloned() else {
            return LauncherEffect::None;
        };
        if self.selected_index != index {
            self.selected_index = index;
            self.cancel_confirmation();
        }

        let effect = match &candidate.action {
            CandidateAction::CopyCalculation(value) => self.finish(
                platform.copy_clipboard_text(value),
                LauncherEffect::HideWindow,
            ),
            CandidateAction::Paste(clip) => {
                self.finish(platform.copy_clip(clip), LauncherEffect::Paste)
            }
            CandidateAction::OpenLink(target) | CandidateAction::OpenFile(target) => self.finish(
                platform.launch_target(target, "", ""),
                LauncherEffect::HideWindow,
            ),
            CandidateAction::ActivateWindow(number) => {
                self.finish(Ok(()), LauncherEffect::ActivateWindow(*number))
            }
            CandidateAction::LaunchApp(app_idx) => {
                let result = match self.engine.apps().get(*app_idx) {
                    Some(app) => {
                        platform.launch_target(&app.launch_path, &app.args, &app.working_dir)
                    }
                    None => Err("This app is no longer available.".to_string()),
                };
                self.finish(result, LauncherEffect::HideWindow)
            }
            CandidateAction::SystemCommand(command) => {
                if command.requires_confirmation() && self.pending_confirm_index != Some(index) {
                    self.pending_confirm_index = Some(index);
                    self.rebuild_rows();
                    return LauncherEffect::None;
                }
                self.cancel_confirmation();
                self.run_command(*command, platform)
            }
        };
        if effect != LauncherEffect::None {
            if let Some(key) = candidate.usage_key(self.engine.apps()) {
                let key = key.to_string();
                self.engine.usage.record(&key, unix_now());
                self.usage_changed = true;
            }
        }
        effect
    }

    fn run_command(
        &mut self,
        command: SystemCommandId,
        platform: &dyn PlatformServices,
    ) -> LauncherEffect {
        let power = |action| (platform.execute_power(action), LauncherEffect::HideWindow);
        let (result, effect) = match command {
            SystemCommandId::LockScreen => power(PowerAction::Lock),
            SystemCommandId::Sleep => power(PowerAction::Sleep),
            SystemCommandId::RestartWindows => power(PowerAction::Restart),
            SystemCommandId::ClipboardHistory => {
                self.enter_mode(LauncherMode::Clipboard, true);
                (Ok(()), LauncherEffect::ClearQuery)
            }
            SystemCommandId::SearchFiles => {
                self.enter_mode(LauncherMode::Files, true);
                (Ok(()), LauncherEffect::ClearQuery)
            }
            SystemCommandId::ClearClipboardHistory => {
                self.history.clear();
                (Ok(()), LauncherEffect::SaveClipboardHistory)
            }
            SystemCommandId::ArrangeWindow(placement) => {
                (Ok(()), LauncherEffect::ArrangeWindow(placement))
            }
            SystemCommandId::ToggleTheme => (Ok(()), LauncherEffect::ToggleTheme),
            SystemCommandId::ReloadConfig => (Ok(()), LauncherEffect::ReloadConfig),
            SystemCommandId::EditConfig => (Ok(()), LauncherEffect::EditConfig),
            SystemCommandId::OpenSettings => (Ok(()), LauncherEffect::OpenSettings),
            SystemCommandId::OpenPanel(item) => (Ok(()), LauncherEffect::OpenPanel(item)),
            SystemCommandId::QuitQuayra => (Ok(()), LauncherEffect::QuitApp),
        };
        self.finish(result, effect)
    }

    /// Reports a failure in the banner and keeps the launcher open.
    fn finish(&mut self, result: Result<(), String>, effect: LauncherEffect) -> LauncherEffect {
        self.banner = result.err();
        if self.banner.is_some() {
            LauncherEffect::None
        } else {
            effect
        }
    }

    fn rebuild_rows(&mut self) {
        self.revision += 1;
        self.rows.clear();
        for (idx, candidate) in self.candidates.iter().enumerate() {
            let category = match candidate.action {
                CandidateAction::CopyCalculation(_) => RowCategory::Calculator,
                CandidateAction::SystemCommand(_) => RowCategory::System,
                CandidateAction::LaunchApp(_) => RowCategory::App,
                CandidateAction::ActivateWindow(_) => RowCategory::Window,
                CandidateAction::OpenFile(_) => RowCategory::File,
                CandidateAction::OpenLink(_) => RowCategory::Link,
                CandidateAction::Paste(Clip::Text(_)) => RowCategory::Text,
                CandidateAction::Paste(Clip::Image(_)) => RowCategory::Image,
                CandidateAction::Paste(Clip::Files(_)) => RowCategory::File,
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
                command: match candidate.action {
                    CandidateAction::SystemCommand(command) => Some(command),
                    _ => None,
                },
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

        fn launch_target(
            &self,
            target: &str,
            _args: &str,
            _working_dir: &str,
        ) -> Result<(), String> {
            if self.fail_launch {
                Err("Could not start the test target".to_string())
            } else {
                self.launched.borrow_mut().push(target.to_string());
                Ok(())
            }
        }

        fn reveal_file(&self, _path: &str) -> Result<(), String> {
            Ok(())
        }

        fn execute_power(&self, action: PowerAction) -> Result<(), String> {
            self.power_calls.borrow_mut().push(action);
            Ok(())
        }

        fn copy_clip(&self, clip: &Clip) -> Result<(), String> {
            match clip {
                Clip::Text(text) => self.copy_clipboard_text(text),
                _ => Ok(()),
            }
        }

        fn copy_clipboard_text(&self, text: &str) -> Result<(), String> {
            *self.clipboard.borrow_mut() = Some(text.to_string());
            Ok(())
        }

        fn load_icon(&mut self, _source_path: &str, _sizes: &[u32]) -> Vec<RgbaIcon> {
            Vec::new()
        }
    }

    fn test_apps() -> Vec<IndexedApp> {
        vec![
            IndexedApp {
                name: "Notepad".to_string(),
                subtitle: "App".to_string(),
                launch_path: "notepad.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "notepad.exe".to_string(),
            },
            IndexedApp {
                name: "Explorer".to_string(),
                subtitle: "App".to_string(),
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
        assert!(state.rows()[0].subtitle.contains("Press Enter again"));

        // Moving selection disarms confirmation immediately
        state.move_down();
        assert!(state.rows().iter().all(|r| !r.pending_confirm));

        // Re-select Restart Windows, arm again, then edit query -> disarms
        state.on_query_changed("Restart Windows");
        let _ = state.activate_selected(&platform);
        assert!(state.rows()[0].pending_confirm);

        state.on_query_changed("Lock");
        assert!(state.rows().iter().all(|r| !r.pending_confirm));
        // Lock Screen does NOT require double confirmation -> fires immediately on first Enter
        let lock_effect = state.activate_selected(&platform);
        assert_eq!(lock_effect, LauncherEffect::HideWindow);
        assert_eq!(*platform.power_calls.borrow(), vec![PowerAction::Lock]);

        // Now test full 2-step Enter confirmation on Restart Windows
        state.on_query_changed("Restart Windows");
        assert_eq!(state.activate_selected(&platform), LauncherEffect::None);
        assert_eq!(
            state.activate_selected(&platform),
            LauncherEffect::HideWindow
        );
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
    fn start_shows_all_apps_until_something_is_typed_or_goes_wrong() {
        let mut platform = MockPlatform::new();
        let mut state = LauncherState::new(test_apps(), 8);
        assert!(state.is_idle());
        assert_eq!(state.launch_app(1, &platform), LauncherEffect::HideWindow);
        assert_eq!(*platform.launched.borrow(), ["explorer.exe"]);
        assert!(state.take_changed_usage().is_some());
        assert_eq!(state.launch_app(9, &platform), LauncherEffect::None);

        state.on_query_changed("note");
        assert!(!state.is_idle());
        state.on_query_changed("");
        assert!(state.is_idle());

        platform.fail_launch = true;
        assert_eq!(state.launch_app(0, &platform), LauncherEffect::None);
        assert!(!state.is_idle(), "the banner has to be seen");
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
    #[test]
    fn clipboard_mode_pastes_copies_deletes_and_returns_with_escape() {
        let platform = MockPlatform::new();
        let mut state = LauncherState::new(test_apps(), 8);
        state.remember_copy(Clip::Text("pertama".into()), 10);
        state.remember_copy(Clip::Text("kedua".into()), 10);

        state.on_query_changed("Clipboard history");
        assert_eq!(
            state.activate_selected(&platform),
            LauncherEffect::ClearQuery
        );
        assert_eq!(state.mode(), LauncherMode::Clipboard);
        assert_eq!(state.rows()[0].title, "kedua");

        state.move_down();
        assert_eq!(state.activate_selected(&platform), LauncherEffect::Paste);
        assert_eq!(platform.clipboard.borrow().as_deref(), Some("pertama"));
        state.move_up();
        assert_eq!(
            state.activate_selected_alternative(&platform),
            LauncherEffect::HideWindow
        );
        assert_eq!(platform.clipboard.borrow().as_deref(), Some("kedua"));

        assert_eq!(
            state.delete_selected(),
            LauncherEffect::SaveClipboardHistory
        );
        assert_eq!(state.rows().len(), 1);
        assert_eq!(state.on_escape(), LauncherEffect::ClearQuery);
        assert_eq!(state.mode(), LauncherMode::Everything);
        assert_eq!(state.on_escape(), LauncherEffect::HideWindow);

        state.open_mode(LauncherMode::Clipboard);
        assert_eq!(state.on_escape(), LauncherEffect::HideWindow);
    }

    #[test]
    fn launches_are_counted_but_copied_text_never_reaches_the_statistics() {
        let platform = MockPlatform::new();
        let mut state = LauncherState::new(test_apps(), 8);
        state.on_query_changed("Notepad");
        assert_eq!(
            state.activate_selected(&platform),
            LauncherEffect::HideWindow
        );
        assert!(state.take_changed_usage().is_some());
        assert!(state.take_changed_usage().is_none());
        assert_eq!(state.often_used(), [0]);
        state.on_query_changed("");
        assert_eq!(state.rows()[0].title, "Notepad");

        state.remember_copy(Clip::Text("secret".into()), 10);
        state.open_mode(LauncherMode::Clipboard);
        assert_eq!(state.activate_selected(&platform), LauncherEffect::Paste);
        assert!(state.take_changed_usage().is_none());
    }

    #[test]
    fn moving_the_selection_does_not_redraw_the_list() {
        let mut state = LauncherState::new(test_apps(), 8);
        let revision = state.revision();
        state.move_down();
        state.move_up();
        assert_eq!(state.revision(), revision);
        state.on_query_changed("note");
        assert_ne!(state.revision(), revision);
    }
}
