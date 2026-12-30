//! Finds a setting by the words on it, or by other words people use for it.

use std::rc::Rc;

use slint::{ComponentHandle, ModelRc};

use crate::features::search::begins_words;
use crate::SettingsHitData;

use super::settings::{toggle_text, ITEMS, TOGGLES};
use super::AppController;

const MAX_HITS: usize = 9;
/// In the order of `pages` in `settings_window.slint`.
const PAGES: [&str; 9] = [
    "General",
    "Appearance",
    "Wallpaper",
    "Dock",
    "Top bar",
    "Start and search",
    "Calendar",
    "Screen time",
    "About",
];
const TOP_BAR_PAGE: i32 = 4;

struct Entry {
    page: i32,
    /// What its section or row is called in the window, which marks it there.
    target: &'static str,
    title: &'static str,
    /// Not shown, only searched.
    words: &'static str,
}

const fn entry(page: i32, target: &'static str, title: &'static str, words: &'static str) -> Entry {
    Entry {
        page,
        target,
        title,
        words,
    }
}

/// Everything besides the switches and the items of the top bar.
const OTHERS: [Entry; 29] = [
    entry(
        0,
        "Hot corners",
        "Hot corners",
        "screen edge pointer lock desktop",
    ),
    entry(1, "Theme", "Theme", "light dark mode night color"),
    entry(
        1,
        "Accent color",
        "Accent color",
        "blue green violet rose amber",
    ),
    entry(2, "Desktop background", "Wallpaper", "picture photo image"),
    entry(
        2,
        "Change automatically",
        "Change the wallpaper automatically",
        "slideshow random",
    ),
    entry(
        2,
        "Your own pictures",
        "Your own pictures",
        "folder wallpaper photo",
    ),
    entry(
        3,
        "Style",
        "Dock style",
        "floating glass solid capsule panel",
    ),
    entry(
        3,
        "Icons",
        "Dock icons",
        "tiles circles monochrome accent look",
    ),
    entry(3, "Icon size", "Dock icon size", "bigger smaller large"),
    entry(
        3,
        "Enlarged icon size",
        "Enlarged icon size",
        "dock magnification zoom bigger",
    ),
    entry(
        3,
        "Distance from bottom",
        "Distance from bottom",
        "dock margin gap edge",
    ),
    entry(
        3,
        "Mark for running apps",
        "Mark for running apps",
        "dock dash dot tile indicator",
    ),
    entry(
        4,
        "Style",
        "Top bar style",
        "full width glass solid floating islands",
    ),
    entry(
        4,
        "Icons",
        "Top bar icons",
        "tiles circles monochrome accent look",
    ),
    entry(4, "Height", "Top bar height", "bigger smaller size"),
    entry(
        4,
        "Items",
        "Top bar items",
        "left center right hidden order move",
    ),
    entry(
        5,
        "Search",
        "Search shortcut",
        "hotkey keyboard keys launcher",
    ),
    entry(
        5,
        "Clipboard history",
        "Clipboard shortcut",
        "hotkey keyboard keys history",
    ),
    entry(
        5,
        "Quicklinks and snippets",
        "Quicklinks and snippets",
        "config.toml file text links",
    ),
    entry(
        5,
        "Results shown",
        "Results shown",
        "number launcher search list",
    ),
    entry(6, "City", "City", "location place prayer weather"),
    entry(
        6,
        "iCal calendar",
        "iCal calendar",
        "google agenda address events",
    ),
    entry(
        7,
        "Record screen time",
        "Clear screen time",
        "delete history usage",
    ),
    entry(
        8,
        "Version",
        "Version and updates",
        "about upgrade download new install",
    ),
    entry(8, "What is new", "What is new", "changelog changes version"),
    entry(8, "Documentation", "Documentation", "help manual guide"),
    entry(
        8,
        "Report a problem",
        "Report a problem",
        "bug issue help feedback",
    ),
    entry(8, "Support Quayra", "Support Quayra", "donate saweria"),
    entry(8, "Licenses", "Licenses", "credits mit open source slint"),
];

fn entries() -> impl Iterator<Item = Entry> {
    let toggles = TOGGLES.iter().flat_map(|(page, toggles)| {
        toggles.iter().map(|toggle| {
            let (label, hint) = toggle_text(*toggle);
            entry(*page, label, label, hint)
        })
    });
    let items = ITEMS
        .iter()
        .map(|(_, label, _)| entry(TOP_BAR_PAGE, label, label, "item show hide move"));
    OTHERS.into_iter().chain(toggles).chain(items)
}

/// Those with every word in their title come first.
fn find(query: &str) -> Vec<Entry> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let mut found: Vec<Entry> = entries()
        .filter(|entry| {
            let page = PAGES[entry.page as usize];
            begins_words(query, &format!("{} {page} {}", entry.title, entry.words))
        })
        .collect();
    found.sort_by_key(|entry| !begins_words(query, entry.title));
    found.truncate(MAX_HITS);
    found
}

impl AppController {
    pub(super) fn wire_settings_search(self: &Rc<Self>) {
        let weak = self.settings_window.as_weak();
        self.settings_window.on_query_edited(move |query| {
            let Some(window) = weak.upgrade() else { return };
            let hits: Vec<SettingsHitData> = find(&query)
                .into_iter()
                .map(|entry| SettingsHitData {
                    target: entry.target.into(),
                    title: entry.title.into(),
                    place: PAGES[entry.page as usize].into(),
                    page: entry.page,
                })
                .collect();
            window.set_hits(ModelRc::from(hits.as_slice()));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str) -> Vec<&'static str> {
        find(query).iter().map(|entry| entry.title).collect()
    }

    #[test]
    fn settings_are_found_by_their_name_page_and_other_words() {
        assert_eq!(titles("accent")[0], "Accent color");
        assert_eq!(titles("dark"), ["Theme"]);
        assert_eq!(titles("dock size")[0], "Dock icon size");
        assert_eq!(titles("hotkey"), ["Search shortcut", "Clipboard shortcut"]);
        assert!(titles("taskbar").contains(&"Hide the Windows taskbar"));
        assert!(titles("ramadan").contains(&"Remind me of each prayer"));
        assert!(titles("").is_empty());
        assert!(titles("zzz").is_empty());
        assert!(find("t").len() <= MAX_HITS);
    }

    #[test]
    fn every_target_has_a_place_in_the_window() {
        let window = include_str!("../../ui/windows/settings_window.slint");
        let controls = include_str!("../../ui/components/settings_controls.slint");
        for entry in OTHERS {
            let name = format!("\"{}\"", entry.target);
            let is_toggle = entries()
                .skip(OTHERS.len())
                .any(|other| other.target == entry.target);
            assert!(
                is_toggle || window.contains(&name) || controls.contains(&name),
                "{name}"
            );
        }
        for page in PAGES {
            assert!(window.contains(&format!("title: \"{page}\"")), "{page}");
        }
    }
}
