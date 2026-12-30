use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::features::calculator::evaluate_expression;
use crate::features::clipboard_history::{preview_line, Clip, ClipboardHistory};
use crate::features::config::schema::{QuicklinkConfig, SnippetConfig};
use crate::features::files::{FileIndex, FileRef};
use crate::features::system_commands::{
    builtin_system_commands, SystemCommandDef, SystemCommandId,
};
use crate::features::usage::UsageStats;
use crate::os::traits::IndexedApp;

/// Files only join the mixed results once the query is specific enough.
const MIN_FILE_QUERY: usize = 3;
const MIXED_FILE_RESULTS: usize = 3;
const LIST_RESULTS: usize = 50;
/// One letter begins a word in almost every title.
const MIN_WINDOW_QUERY: usize = 2;
const WINDOW_RESULTS: usize = 3;

/// A window that is open now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenWindow {
    /// Finds the window again.
    pub number: isize,
    pub title: String,
    pub app: String,
    pub icon_source: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateAction {
    CopyCalculation(String),
    SystemCommand(SystemCommandId),
    LaunchApp(usize),
    OpenLink(String),
    OpenFile(String),
    ActivateWindow(isize),
    Paste(Clip),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchCandidate {
    pub title: String,
    pub subtitle: String,
    pub icon_source: Option<String>,
    pub action: CandidateAction,
}

impl MatchCandidate {
    /// Identifies the entry in the usage statistics. Results that depend on typed or copied
    /// text, or on the title of a window, have none, so that text is never written to disk.
    pub fn usage_key<'a>(&'a self, apps: &'a [IndexedApp]) -> Option<&'a str> {
        match &self.action {
            CandidateAction::LaunchApp(index) => Some(&apps.get(*index)?.launch_path),
            CandidateAction::SystemCommand(_) => Some(&self.title),
            CandidateAction::OpenFile(path) => Some(path),
            _ => None,
        }
    }
}

pub struct SearchEngine {
    apps: Vec<IndexedApp>,
    max_results: usize,
    matcher: Matcher,
    scratch_buf: Vec<char>,
    pub files: FileIndex,
    pub windows: Vec<OpenWindow>,
    pub quicklinks: Vec<QuicklinkConfig>,
    pub snippets: Vec<SnippetConfig>,
    pub usage: UsageStats,
}

impl SearchEngine {
    pub fn new(apps: Vec<IndexedApp>, max_results: usize) -> Self {
        Self {
            apps,
            max_results: max_results.max(1),
            matcher: Matcher::new(Config::DEFAULT),
            scratch_buf: Vec::with_capacity(128),
            files: FileIndex::default(),
            windows: Vec::new(),
            quicklinks: Vec::new(),
            snippets: Vec::new(),
            usage: UsageStats::default(),
        }
    }

    pub fn replace_index(&mut self, apps: Vec<IndexedApp>, max_results: usize) {
        self.apps = apps;
        self.max_results = max_results.max(1);
    }

    pub fn apps(&self) -> &[IndexedApp] {
        &self.apps
    }

    fn score(&mut self, pattern: &Pattern, text: &str) -> Option<u32> {
        pattern.score(
            Utf32Str::new(text, &mut self.scratch_buf),
            &mut self.matcher,
        )
    }

    pub fn query(&mut self, input: &str, now: u64) -> Vec<MatchCandidate> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return self.suggestions(now);
        }

        let mut results = Vec::with_capacity(self.max_results);
        if let Some(calc) = evaluate_expression(trimmed) {
            results.push(MatchCandidate {
                title: format!("= {}", calc.formatted_result),
                subtitle: format!("{} (press Enter to copy)", calc.normalized_expr),
                icon_source: None,
                action: CandidateAction::CopyCalculation(calc.formatted_result),
            });
        }
        results.extend(
            self.quicklinks
                .iter()
                .filter_map(|link| Some(link_row(link, link.argument(trimmed)?))),
        );

        let pattern = Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart);
        let mut scored: Vec<(u32, MatchCandidate)> = Vec::new();

        for command in builtin_system_commands() {
            let title_score = self.score(&pattern, command.title);
            let keyword_score = keyword_score(trimmed, command.keywords);
            if let Some(best) = title_score.max(keyword_score) {
                let bonus = self.usage.bonus(command.title, now);
                scored.push((best + bonus, command_row(command)));
            }
        }

        for index in 0..self.apps.len() {
            let name = std::mem::take(&mut self.apps[index].name);
            let score = self.score(&pattern, &name);
            self.apps[index].name = name;
            if let Some(score) = score {
                let bonus = self.usage.bonus(&self.apps[index].launch_path, now);
                scored.push((score + bonus, app_row(index, &self.apps[index])));
            }
        }

        let windows = std::mem::take(&mut self.windows);
        let is_specific = trimmed.chars().count() >= MIN_WINDOW_QUERY;
        let mut found: Vec<(u32, MatchCandidate)> = windows
            .iter()
            .filter_map(|window| {
                let text = format!("{} {}", window.title, window.app);
                // Titles are long enough to contain almost any scattered letters.
                let matches = is_specific && begins_words(trimmed, &text);
                let score = matches.then(|| self.score(&pattern, &text))?;
                Some((score?, window_row(window)))
            })
            .collect();
        self.windows = windows;
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        scored.extend(found.into_iter().take(WINDOW_RESULTS));

        for snippet in std::mem::take(&mut self.snippets) {
            let score = self
                .score(&pattern, &snippet.name)
                .max(self.score(&pattern, &snippet.keyword));
            if let Some(score) = score {
                scored.push((score, snippet_row(&snippet)));
            }
            self.snippets.push(snippet);
        }

        // Among equal matches the shortest title is the closest one: "Clipboard history"
        // has to come before "Clear clipboard history".
        scored.sort_by(|a, b| {
            b.0.cmp(&a.0)
                .then_with(|| a.1.title.len().cmp(&b.1.title.len()))
                .then_with(|| a.1.title.cmp(&b.1.title))
        });

        let mut files = if trimmed.chars().count() >= MIN_FILE_QUERY {
            self.search_files(trimmed, MIXED_FILE_RESULTS, now)
        } else {
            Vec::new()
        };
        // Files fill what is left, with one row guaranteed so they stay discoverable.
        let room = self.max_results.saturating_sub(results.len());
        let reserved = files.len().min(1).min(room);
        results.extend(
            scored
                .into_iter()
                .take(room - reserved)
                .map(|(_, candidate)| candidate),
        );
        files.truncate(self.max_results.saturating_sub(results.len()));
        results.append(&mut files);

        if results.is_empty() {
            results.extend(
                self.quicklinks
                    .iter()
                    .filter(|link| link.takes_query())
                    .map(|link| link_row(link, trimmed)),
            );
        }
        results.truncate(self.max_results);
        results
    }

    /// Shown before anything is typed: the most used apps, then the commands.
    fn suggestions(&self, now: u64) -> Vec<MatchCandidate> {
        let mut used: Vec<(u32, usize)> = self
            .apps
            .iter()
            .enumerate()
            .map(|(index, app)| (self.usage.bonus(&app.launch_path, now), index))
            .filter(|(bonus, _)| *bonus > 0)
            .collect();
        used.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        used.into_iter()
            .take(self.max_results.saturating_sub(3).max(1))
            .map(|(_, index)| app_row(index, &self.apps[index]))
            .chain(builtin_system_commands().iter().map(command_row))
            .take(self.max_results)
            .collect()
    }

    pub fn query_files(&mut self, input: &str, now: u64) -> Vec<MatchCandidate> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        self.search_files(trimmed, LIST_RESULTS, now)
    }

    fn search_files(&mut self, input: &str, limit: usize, now: u64) -> Vec<MatchCandidate> {
        let pattern = Pattern::parse(input, CaseMatching::Smart, Normalization::Smart);
        let files = std::mem::take(&mut self.files);
        let mut scored: Vec<(u32, FileRef<'_>)> = files
            .iter()
            .filter_map(|file| Some((self.score(&pattern, file.name)?, file)))
            .collect();
        // Among equal matches the shortest name is the closest one.
        let order = |a: &(u32, FileRef<'_>), b: &(u32, FileRef<'_>)| {
            b.0.cmp(&a.0).then(a.1.name.len().cmp(&b.1.name.len()))
        };
        // Usage needs the full path, so only the best matches are looked up.
        let shortlist = limit.max(LIST_RESULTS);
        if scored.len() > shortlist {
            scored.select_nth_unstable_by(shortlist, order);
            scored.truncate(shortlist);
        }
        for (score, file) in &mut scored {
            *score += self.usage.bonus(&file.path(), now);
        }
        scored.sort_by(order);
        let rows = scored
            .iter()
            .take(limit)
            .map(|(_, file)| file_row(file))
            .collect();
        self.files = files;
        rows
    }

    pub fn query_clipboard(
        &mut self,
        history: &ClipboardHistory,
        input: &str,
    ) -> Vec<MatchCandidate> {
        let trimmed = input.trim();
        // Substring match in order of age: fuzzy matching finds noise in long text.
        let needle = trimmed.to_lowercase();
        history
            .items()
            .filter(|clip| needle.is_empty() || clip.contains(&needle))
            .take(LIST_RESULTS)
            .map(|clip| MatchCandidate {
                title: clip.title(),
                subtitle: clip.description(),
                icon_source: match clip {
                    Clip::Files(paths) => paths.first().map(|path| type_source(path)),
                    _ => None,
                },
                action: CandidateAction::Paste(clip.clone()),
            })
            .collect()
    }
}

/// Matches whole beginnings of keywords only: scattered letters in a list of words mean
/// nothing. Scores a little below an equally long match in a name.
fn keyword_score(query: &str, keywords: &str) -> Option<u32> {
    let query = query.to_lowercase();
    let matches = query
        .split_whitespace()
        .all(|word| keywords.split(' ').any(|keyword| keyword.starts_with(word)));
    matches.then(|| query.chars().count() as u32 * 16)
}

/// Whether every word of the query begins a word of the text.
pub fn begins_words(query: &str, text: &str) -> bool {
    let (query, text) = (query.to_lowercase(), text.to_lowercase());
    let begins_a_word = |word: &str| {
        text.match_indices(word)
            .any(|(start, _)| !text[..start].ends_with(char::is_alphanumeric))
    };
    query.split_whitespace().all(begins_a_word)
}

fn window_row(window: &OpenWindow) -> MatchCandidate {
    MatchCandidate {
        title: window.title.clone(),
        subtitle: window.app.clone(),
        icon_source: window.icon_source.clone(),
        action: CandidateAction::ActivateWindow(window.number),
    }
}

fn app_row(index: usize, app: &IndexedApp) -> MatchCandidate {
    MatchCandidate {
        title: app.name.clone(),
        subtitle: app.subtitle.clone(),
        icon_source: Some(app.icon_source.clone()),
        action: CandidateAction::LaunchApp(index),
    }
}

fn command_row(command: &SystemCommandDef) -> MatchCandidate {
    MatchCandidate {
        title: command.title.to_string(),
        subtitle: command.subtitle.to_string(),
        icon_source: None,
        action: CandidateAction::SystemCommand(command.id),
    }
}

fn link_row(link: &QuicklinkConfig, query: &str) -> MatchCandidate {
    let (title, subtitle) = if !link.takes_query() {
        (link.name.clone(), link.url.clone())
    } else if query.is_empty() {
        (
            link.name.clone(),
            format!("Type your search after '{}'", link.keyword),
        )
    } else {
        (
            format!("{}: {query}", link.name),
            "Open in browser".to_string(),
        )
    };
    MatchCandidate {
        title,
        subtitle,
        icon_source: None,
        action: CandidateAction::OpenLink(link.target(query)),
    }
}

fn snippet_row(snippet: &SnippetConfig) -> MatchCandidate {
    MatchCandidate {
        title: snippet.name.clone(),
        subtitle: preview_line(&snippet.text),
        icon_source: None,
        action: CandidateAction::Paste(Clip::Text(snippet.text.clone())),
    }
}

/// Icon by file type: reading each file's own icon is too slow while typing.
fn type_source(name: &str) -> String {
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    match extension.filter(|extension| !extension.contains(['\\', '/'])) {
        Some(extension) => format!("type:.{extension}"),
        None => "type:.".to_string(),
    }
}

fn file_row(file: &FileRef<'_>) -> MatchCandidate {
    MatchCandidate {
        title: file.name.to_string(),
        subtitle: file.folder.to_string(),
        icon_source: Some(if file.is_folder {
            "type:folder".to_string()
        } else {
            type_source(file.name)
        }),
        action: CandidateAction::OpenFile(file.path()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_apps() -> Vec<IndexedApp> {
        vec![
            IndexedApp {
                name: "Visual Studio Code".to_string(),
                subtitle: "App".to_string(),
                launch_path: "C:\\Program Files\\Microsoft VS Code\\Code.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "C:\\Program Files\\Microsoft VS Code\\Code.exe".to_string(),
            },
            IndexedApp {
                name: "7-Zip File Manager".to_string(),
                subtitle: "App".to_string(),
                launch_path: "C:\\Program Files\\7-Zip\\7zFM.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "C:\\Program Files\\7-Zip\\7zFM.exe".to_string(),
            },
        ]
    }

    #[test]
    fn calculator_row_ranks_above_fuzzy_matches_when_query_is_math() {
        let mut engine = SearchEngine::new(sample_apps(), 8);
        let results = engine.query("7 + 5", 0);
        assert!(!results.is_empty());
        assert_eq!(
            results[0].action,
            CandidateAction::CopyCalculation("12".to_string())
        );
    }

    #[test]
    fn fuzzy_search_matches_apps_and_command_keywords() {
        let mut engine = SearchEngine::new(sample_apps(), 8);

        let vsc = engine.query("vsc", 0);
        assert!(!vsc.is_empty());
        assert_eq!(vsc[0].title, "Visual Studio Code");
        assert_eq!(vsc[0].action, CandidateAction::LaunchApp(0));

        let sleep = engine.query("suspend", 0);
        assert!(sleep
            .iter()
            .any(|c| c.action == CandidateAction::SystemCommand(SystemCommandId::Sleep)));

        assert!(!engine
            .query("note", 0)
            .iter()
            .any(|row| row.title.contains("Center")));

        let lock = engine.query("lock", 0);
        assert!(lock
            .iter()
            .any(|c| c.action == CandidateAction::SystemCommand(SystemCommandId::LockScreen)));
    }
    #[test]
    fn used_apps_lead_the_suggestions_and_win_close_matches() {
        let mut engine = SearchEngine::new(sample_apps(), 8);
        assert!(engine
            .query("", 0)
            .iter()
            .all(|row| matches!(row.action, CandidateAction::SystemCommand(_))));

        let zip = engine.apps()[1].launch_path.clone();
        engine.usage.record(&zip, 0);
        assert_eq!(engine.query("", 0)[0].title, "7-Zip File Manager");
        // Both names contain an "i"; the used one comes first.
        let rows = engine.query("i", 0);
        let app = rows
            .iter()
            .find(|row| matches!(row.action, CandidateAction::LaunchApp(_)));
        assert_eq!(app.unwrap().title, "7-Zip File Manager");
        assert_eq!(engine.apps()[0].name, "Visual Studio Code");
    }

    #[test]
    fn quicklinks_open_by_keyword_and_serve_as_fallback() {
        let mut engine = SearchEngine::new(sample_apps(), 8);
        engine.quicklinks = vec![QuicklinkConfig {
            name: "YouTube".into(),
            keyword: "yt".into(),
            url: "https://yt.test/?q={query}".into(),
        }];
        let link = |query: &str| CandidateAction::OpenLink(format!("https://yt.test/?q={query}"));
        assert_eq!(engine.query("yt song", 0)[0].action, link("song"));
        let fallback = engine.query("zzqqxxjj", 0);
        assert_eq!(fallback.len(), 1);
        assert_eq!(fallback[0].action, link("zzqqxxjj"));
        assert_eq!(fallback[0].usage_key(engine.apps()), None);
    }

    #[test]
    fn snippets_and_clipboard_items_paste_their_full_text() {
        let mut engine = SearchEngine::new(Vec::new(), 8);
        engine.snippets = vec![SnippetConfig {
            name: "Office address".into(),
            keyword: "alamat".into(),
            text: "1 Example Street\nJakarta".into(),
        }];
        let rows = engine.query("alamat", 0);
        assert!(rows.iter().any(|row| row.action
            == CandidateAction::Paste(Clip::Text("1 Example Street\nJakarta".into()))));
        assert_eq!(engine.snippets.len(), 1);

        let mut history = ClipboardHistory::default();
        history.push(Clip::Text("Invoice April".into()), 10);
        history.push(Clip::Text("tracking number".into()), 10);
        assert_eq!(engine.query_clipboard(&history, "").len(), 2);
        let found = engine.query_clipboard(&history, "invoice");
        assert_eq!(
            found[0].action,
            CandidateAction::Paste(Clip::Text("Invoice April".into()))
        );
    }

    #[test]
    fn open_windows_are_found_by_the_words_in_their_title_or_app() {
        let window = |number, title: &str, app: &str| OpenWindow {
            number,
            title: title.into(),
            app: app.into(),
            icon_source: None,
        };
        let mut engine = SearchEngine::new(sample_apps(), 8);
        engine.windows = vec![
            window(
                1,
                "main.rs - quayra - Visual Studio Code",
                "Visual Studio Code",
            ),
            window(2, "Invoice (April).pdf", "Edge"),
        ];
        let mut found = |query: &str| -> Vec<isize> {
            let rows = engine.query(query, 0);
            rows.iter()
                .filter_map(|row| match row.action {
                    CandidateAction::ActivateWindow(number) => Some(number),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(found("main.rs"), [1]);
        assert_eq!(found("edge april"), [2]);
        assert!(found("voice").is_empty());
        assert!(found("i").is_empty());

        let rows = engine.query("visual", 0);
        assert_eq!(rows[0].action, CandidateAction::LaunchApp(0));
        assert_eq!(rows[1].action, CandidateAction::ActivateWindow(1));
        // Titles can hold private text.
        assert_eq!(rows[1].usage_key(engine.apps()), None);

        // Scattered letters in the name of an app are a worse match than a word in a title.
        engine.windows = vec![window(3, "Vessel code list", "Excel")];
        let rows = engine.query("vess", 0);
        assert_eq!(rows[0].action, CandidateAction::ActivateWindow(3));

        engine.windows = (0..5).map(|n| window(n, "Notes", "Notepad")).collect();
        let rows = engine.query("notes", 0);
        let is_window =
            |row: &&MatchCandidate| matches!(row.action, CandidateAction::ActivateWindow(_));
        assert_eq!(rows.iter().filter(is_window).count(), WINDOW_RESULTS);
    }

    #[test]
    fn files_join_mixed_results_without_pushing_out_apps() {
        let root = std::env::temp_dir().join(format!("quayra_search_{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for i in 0..5 {
            std::fs::write(root.join(format!("studio notes {i}.txt")), "").unwrap();
        }
        let mut engine = SearchEngine::new(sample_apps(), 8);
        engine.files = FileIndex::build(std::slice::from_ref(&root));
        std::fs::remove_dir_all(&root).unwrap();

        let is_file = |row: &&MatchCandidate| matches!(row.action, CandidateAction::OpenFile(_));
        let mixed = engine.query("studio", 0);
        assert_eq!(mixed[0].title, "Visual Studio Code");
        assert_eq!(mixed.iter().filter(is_file).count(), MIXED_FILE_RESULTS);
        assert!(engine.query("st", 0).iter().filter(is_file).count() == 0);
        assert_eq!(engine.query_files("studio", 0).len(), 5);
        assert_eq!(
            engine.query_files("studio", 0)[0].icon_source.as_deref(),
            Some("type:.txt")
        );
    }
}
