//! Recently copied text, newest first.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Longer text is usually a document or a log, not something to paste again from a list.
const MAX_TEXT_BYTES: usize = 100_000;
const MAX_TOTAL_BYTES: usize = 2_000_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistory {
    #[serde(default)]
    items: VecDeque<String>,
}

impl ClipboardHistory {
    /// Returns whether the history changed.
    pub fn push(&mut self, text: String, max_items: usize) -> bool {
        if text.trim().is_empty()
            || text.len() > MAX_TEXT_BYTES
            || self.items.front() == Some(&text)
        {
            return false;
        }
        self.items.retain(|item| *item != text);
        self.items.push_front(text);
        self.items.truncate(max_items.max(1));
        let mut total: usize = self.items.iter().map(String::len).sum();
        while total > MAX_TOTAL_BYTES {
            total -= self.items.pop_back().map_or(total, |item| item.len());
        }
        true
    }

    pub fn remove(&mut self, text: &str) {
        self.items.retain(|item| item != text);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(String::as_str)
    }
}

/// First line with content, short enough for a list row.
pub fn preview_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or_default().chars().take(160).collect()
}

pub fn describe(text: &str) -> String {
    let characters = text.chars().count();
    match text.lines().count() {
        0 | 1 => format!("{characters} karakter"),
        lines => format!("{characters} karakter, {lines} baris"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(history: &ClipboardHistory) -> Vec<&str> {
        history.items().collect()
    }

    #[test]
    fn newest_comes_first_without_duplicates_blank_or_huge_text() {
        let mut history = ClipboardHistory::default();
        assert!(history.push("satu".into(), 3));
        assert!(history.push("dua".into(), 3));
        assert!(!history.push("dua".into(), 3));
        assert!(!history.push("  \n".into(), 3));
        assert!(!history.push("x".repeat(MAX_TEXT_BYTES + 1), 3));
        assert!(history.push("satu".into(), 3));
        assert_eq!(items(&history), ["satu", "dua"]);

        history.push("tiga".into(), 3);
        history.push("empat".into(), 3);
        assert_eq!(items(&history), ["empat", "tiga", "satu"]);
        history.remove("tiga");
        assert_eq!(items(&history), ["empat", "satu"]);
    }

    #[test]
    fn total_size_is_bounded_and_the_newest_survives() {
        let mut history = ClipboardHistory::default();
        for i in 0..30 {
            history.push(format!("{i:02}{}", "x".repeat(MAX_TEXT_BYTES - 2)), 200);
        }
        assert_eq!(history.items.len(), MAX_TOTAL_BYTES / MAX_TEXT_BYTES);
        assert!(history.items[0].starts_with("29"));
    }

    #[test]
    fn stored_text_roundtrips_and_rows_stay_on_one_line() {
        let mut history = ClipboardHistory::default();
        history.push("\n  baris \"satu\"\r\nbaris dua\t\\".into(), 5);
        let text = toml::to_string(&history).unwrap();
        assert_eq!(toml::from_str::<ClipboardHistory>(&text).unwrap(), history);
        assert_eq!(preview_line(&history.items[0]), "baris \"satu\"");
        assert!(describe(&history.items[0]).ends_with("3 baris"));
    }
}
