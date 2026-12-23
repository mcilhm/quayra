use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::features::calculator::evaluate_expression;
use crate::features::system_commands::{builtin_system_commands, SystemCommandId};
use crate::os::traits::IndexedApp;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CandidateAction {
    CopyCalculation(String),
    SystemCommand(SystemCommandId),
    LaunchApp(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchCandidate {
    pub title: String,
    pub subtitle: String,
    pub icon_source: Option<String>,
    pub use_brand_icon: bool,
    pub action: CandidateAction,
}

pub struct SearchEngine {
    apps: Vec<IndexedApp>,
    max_results: usize,
    matcher: Matcher,
    scratch_buf: Vec<char>,
}

impl SearchEngine {
    pub fn new(apps: Vec<IndexedApp>, max_results: usize) -> Self {
        Self {
            apps,
            max_results: max_results.max(1),
            matcher: Matcher::new(Config::DEFAULT),
            scratch_buf: Vec::with_capacity(128),
        }
    }

    pub fn replace_index(&mut self, apps: Vec<IndexedApp>, max_results: usize) {
        self.apps = apps;
        self.max_results = max_results.max(1);
    }

    pub fn apps(&self) -> &[IndexedApp] {
        &self.apps
    }

    pub fn query(&mut self, input: &str) -> Vec<MatchCandidate> {
        let trimmed = input.trim();
        let mut results = Vec::with_capacity(self.max_results);

        if trimmed.is_empty() {
            let app_quota = self.max_results.saturating_sub(4).max(2);
            for (idx, app) in self.apps.iter().enumerate().take(app_quota) {
                if results.len() >= self.max_results {
                    break;
                }
                results.push(MatchCandidate {
                    title: app.name.clone(),
                    subtitle: app.subtitle.clone(),
                    icon_source: Some(app.icon_source.clone()),
                    use_brand_icon: false,
                    action: CandidateAction::LaunchApp(idx),
                });
            }

            for cmd in builtin_system_commands() {
                if results.len() >= self.max_results {
                    break;
                }
                results.push(MatchCandidate {
                    title: cmd.title.to_string(),
                    subtitle: cmd.subtitle.to_string(),
                    icon_source: None,
                    use_brand_icon: cmd.id.is_quayra_brand(),
                    action: CandidateAction::SystemCommand(cmd.id),
                });
            }
            return results;
        }

        if let Some(calc) = evaluate_expression(trimmed) {
            results.push(MatchCandidate {
                title: format!("= {}", calc.formatted_result),
                subtitle: format!(
                    "{} (Tekan Enter untuk salin ke Clipboard)",
                    calc.normalized_expr
                ),
                icon_source: None,
                use_brand_icon: false,
                action: CandidateAction::CopyCalculation(calc.formatted_result),
            });
        }

        let pattern = Pattern::parse(trimmed, CaseMatching::Smart, Normalization::Smart);
        let mut scored: Vec<(u32, MatchCandidate)> = Vec::new();

        for cmd in builtin_system_commands() {
            let title_score = pattern
                .score(
                    Utf32Str::new(cmd.title, &mut self.scratch_buf),
                    &mut self.matcher,
                )
                .map(|s| s.saturating_add(25));
            let kw_score = pattern.score(
                Utf32Str::new(cmd.keywords, &mut self.scratch_buf),
                &mut self.matcher,
            );
            if let Some(best) = title_score.into_iter().chain(kw_score).max() {
                scored.push((
                    best,
                    MatchCandidate {
                        title: cmd.title.to_string(),
                        subtitle: cmd.subtitle.to_string(),
                        icon_source: None,
                        use_brand_icon: cmd.id.is_quayra_brand(),
                        action: CandidateAction::SystemCommand(cmd.id),
                    },
                ));
            }
        }

        for (idx, app) in self.apps.iter().enumerate() {
            if let Some(score) = pattern.score(
                Utf32Str::new(&app.name, &mut self.scratch_buf),
                &mut self.matcher,
            ) {
                scored.push((
                    score,
                    MatchCandidate {
                        title: app.name.clone(),
                        subtitle: app.subtitle.clone(),
                        icon_source: Some(app.icon_source.clone()),
                        use_brand_icon: false,
                        action: CandidateAction::LaunchApp(idx),
                    },
                ));
            }
        }

        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));

        for (_, candidate) in scored {
            if results.len() >= self.max_results {
                break;
            }
            results.push(candidate);
        }

        results
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_apps() -> Vec<IndexedApp> {
        vec![
            IndexedApp {
                name: "Visual Studio Code".to_string(),
                subtitle: "Aplikasi".to_string(),
                launch_path: "C:\\Program Files\\Microsoft VS Code\\Code.exe".to_string(),
                args: String::new(),
                working_dir: String::new(),
                icon_source: "C:\\Program Files\\Microsoft VS Code\\Code.exe".to_string(),
            },
            IndexedApp {
                name: "7-Zip File Manager".to_string(),
                subtitle: "Aplikasi".to_string(),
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
        let results = engine.query("7 + 5");
        assert!(!results.is_empty());
        assert_eq!(
            results[0].action,
            CandidateAction::CopyCalculation("12".to_string())
        );
    }

    #[test]
    fn fuzzy_search_matches_apps_and_indonesian_or_english_system_keywords() {
        let mut engine = SearchEngine::new(sample_apps(), 8);

        let vsc = engine.query("vsc");
        assert!(!vsc.is_empty());
        assert_eq!(vsc[0].title, "Visual Studio Code");
        assert_eq!(vsc[0].action, CandidateAction::LaunchApp(0));

        let sleep = engine.query("tidur");
        assert!(sleep
            .iter()
            .any(|c| c.action == CandidateAction::SystemCommand(SystemCommandId::Sleep)));

        let lock = engine.query("kunci");
        assert!(lock
            .iter()
            .any(|c| c.action == CandidateAction::SystemCommand(SystemCommandId::LockScreen)));
    }
}
