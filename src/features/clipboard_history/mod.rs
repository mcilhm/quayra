//! What was copied recently, newest first.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

/// Longer text is usually a document or a log, not something to paste again from a list.
const MAX_TEXT_BYTES: usize = 100_000;
const MAX_TOTAL_BYTES: usize = 2_000_000;
/// Images are stored as files, so there are fewer of them.
const MAX_IMAGES: usize = 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Clip {
    Text(String),
    /// Paths of copied files and folders.
    Files(Vec<String>),
    Image(ImageClip),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageClip {
    /// Derived from the content, so the same image is stored once. Hexadecimal, because
    /// TOML has no unsigned 64-bit numbers.
    pub id: String,
    pub width: u32,
    pub height: u32,
}

impl Clip {
    fn text_bytes(&self) -> usize {
        match self {
            Self::Text(text) => text.len(),
            Self::Files(paths) => paths.iter().map(String::len).sum(),
            Self::Image(_) => 0,
        }
    }

    fn is_worth_keeping(&self) -> bool {
        match self {
            Self::Text(text) => !text.trim().is_empty() && text.len() <= MAX_TEXT_BYTES,
            Self::Files(paths) => !paths.is_empty() && self.text_bytes() <= MAX_TEXT_BYTES,
            Self::Image(_) => true,
        }
    }

    /// One line that identifies the entry in a list.
    pub fn title(&self) -> String {
        match self {
            Self::Text(text) => preview_line(text),
            Self::Files(paths) => {
                let first = paths.first().map_or("", |path| file_name(path));
                match paths.len() {
                    0 | 1 => first.to_string(),
                    count => format!("{first} and {} more", count - 1),
                }
            }
            Self::Image(image) => format!("Image {} × {}", image.width, image.height),
        }
    }

    pub fn description(&self) -> String {
        match self {
            Self::Text(text) => {
                let characters = match text.chars().count() {
                    1 => "1 character".to_string(),
                    count => format!("{count} characters"),
                };
                match text.lines().count() {
                    0 | 1 => characters,
                    lines => format!("{characters}, {lines} lines"),
                }
            }
            Self::Files(paths) if paths.len() == 1 => "1 file".to_string(),
            Self::Files(paths) => format!("{} files", paths.len()),
            Self::Image(_) => "Image".to_string(),
        }
    }

    /// `needle` has to be lowercase.
    pub fn contains(&self, needle: &str) -> bool {
        match self {
            Self::Text(text) => text.to_lowercase().contains(needle),
            Self::Files(paths) => paths
                .iter()
                .any(|path| path.to_lowercase().contains(needle)),
            Self::Image(_) => self.title().to_lowercase().contains(needle),
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipboardHistory {
    #[serde(default)]
    items: VecDeque<Clip>,
}

impl ClipboardHistory {
    /// Returns whether the history changed.
    pub fn push(&mut self, clip: Clip, max_items: usize) -> bool {
        if !clip.is_worth_keeping() || self.items.front() == Some(&clip) {
            return false;
        }
        self.items.retain(|item| *item != clip);
        self.items.push_front(clip);
        self.items.truncate(max_items.max(1));
        let mut images = 0;
        self.items.retain(|item| {
            images += usize::from(matches!(item, Clip::Image(_)));
            !matches!(item, Clip::Image(_)) || images <= MAX_IMAGES
        });
        let mut total: usize = self.items.iter().map(Clip::text_bytes).sum();
        while total > MAX_TOTAL_BYTES {
            total -= self
                .items
                .pop_back()
                .map_or(total, |item| item.text_bytes());
        }
        true
    }

    pub fn remove(&mut self, clip: &Clip) {
        self.items.retain(|item| item != clip);
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn items(&self) -> impl Iterator<Item = &Clip> {
        self.items.iter()
    }

    /// Whether the image with this id is still part of the history.
    pub fn has_image(&self, id: &str) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, Clip::Image(image) if image.id == id))
    }
}

/// First line with content, short enough for a list row.
pub fn preview_line(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty());
    line.unwrap_or_default().chars().take(160).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Clip {
        Clip::Text(text.to_string())
    }

    fn image(id: &str) -> Clip {
        Clip::Image(ImageClip {
            id: id.to_string(),
            width: 640,
            height: 480,
        })
    }

    fn titles(history: &ClipboardHistory) -> Vec<String> {
        history.items().map(Clip::title).collect()
    }

    #[test]
    fn newest_comes_first_without_duplicates_blank_or_huge_text() {
        let mut history = ClipboardHistory::default();
        assert!(history.push(text("one"), 3));
        assert!(history.push(text("two"), 3));
        assert!(!history.push(text("two"), 3));
        assert!(!history.push(text("  \n"), 3));
        assert!(!history.push(text(&"x".repeat(MAX_TEXT_BYTES + 1)), 3));
        assert!(history.push(text("one"), 3));
        assert_eq!(titles(&history), ["one", "two"]);

        history.push(text("three"), 3);
        history.push(text("four"), 3);
        assert_eq!(titles(&history), ["four", "three", "one"]);
        history.remove(&text("three"));
        assert_eq!(titles(&history), ["four", "one"]);
    }

    #[test]
    fn total_size_and_number_of_images_are_bounded_and_the_newest_survive() {
        let mut history = ClipboardHistory::default();
        for i in 0..30 {
            history.push(
                text(&format!("{i:02}{}", "x".repeat(MAX_TEXT_BYTES - 2))),
                200,
            );
        }
        assert_eq!(history.items.len(), MAX_TOTAL_BYTES / MAX_TEXT_BYTES);
        assert!(titles(&history)[0].starts_with("29"));

        let mut history = ClipboardHistory::default();
        for i in 0..MAX_IMAGES + 2 {
            history.push(image(&i.to_string()), 200);
        }
        assert_eq!(history.items.len(), MAX_IMAGES);
        assert!(history.has_image("31") && !history.has_image("1"));
    }

    #[test]
    fn every_kind_roundtrips_and_old_files_with_plain_text_still_load() {
        let mut history = ClipboardHistory::default();
        history.push(text("\n  line \"one\"\r\nline two\t\\"), 5);
        history.push(
            Clip::Files(vec!["C:\\Data\\Report.pdf".into(), "D:\\b.txt".into()]),
            5,
        );
        history.push(image("00ff"), 5);
        let stored = toml::to_string(&history).unwrap();
        assert_eq!(
            toml::from_str::<ClipboardHistory>(&stored).unwrap(),
            history
        );
        assert_eq!(
            titles(&history),
            [
                "Image 640 × 480",
                "Report.pdf and 1 more",
                "line \"one\""
            ]
        );
        let files = &history.items[1];
        assert!(files.contains("report") && !files.contains("image"));
        assert!(history.items[2].description().ends_with("3 lines"));

        let old: ClipboardHistory = toml::from_str("items = [\"a\", \"b\"]").unwrap();
        assert_eq!(titles(&old), ["a", "b"]);
    }
}
