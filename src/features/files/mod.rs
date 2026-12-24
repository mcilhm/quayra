//! In-memory index of file and folder names.

use std::fs;
use std::path::{Path, PathBuf};

/// ponytail: a plain walk with a cap, about 50 bytes per entry. Query the Windows Search
/// index instead if whole drives ever need to be covered.
const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 12;
const SKIPPED_FOLDERS: [&str; 5] = ["node_modules", "target", "__pycache__", "venv", "vendor"];

#[derive(Debug, PartialEq, Eq)]
struct Entry {
    folder: u32,
    is_folder: bool,
    name: Box<str>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct FileIndex {
    folders: Vec<Box<str>>,
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, Debug)]
pub struct FileRef<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub is_folder: bool,
}

impl FileRef<'_> {
    pub fn path(&self) -> String {
        Path::new(self.folder)
            .join(self.name)
            .to_string_lossy()
            .into_owned()
    }
}

impl FileIndex {
    pub fn build(roots: &[PathBuf]) -> Self {
        let mut index = Self::default();
        // Breadth first, so the cap drops deeply nested files before nearby ones.
        let mut level: Vec<PathBuf> = Vec::new();
        for root in roots {
            // A folder inside another root would list everything twice.
            if !roots
                .iter()
                .any(|other| other != root && root.starts_with(other))
                && !level.contains(root)
            {
                level.push(root.clone());
            }
        }
        for _ in 0..MAX_DEPTH {
            let mut next = Vec::new();
            for folder in level {
                index.add_folder(&folder, &mut next);
                if index.entries.len() >= MAX_ENTRIES {
                    return index;
                }
            }
            level = next;
        }
        index
    }

    fn add_folder(&mut self, folder: &Path, next: &mut Vec<PathBuf>) {
        let (Some(folder_name), Ok(children)) = (folder.to_str(), fs::read_dir(folder)) else {
            return;
        };
        let folder_id = self.folders.len() as u32;
        self.folders.push(folder_name.into());
        for child in children.flatten() {
            let name = child.file_name();
            let (Some(name), Ok(metadata)) = (name.to_str(), child.metadata()) else {
                continue;
            };
            if name.starts_with('.') || is_hidden(&metadata) {
                continue;
            }
            let is_folder = metadata.is_dir();
            if is_folder
                && SKIPPED_FOLDERS
                    .iter()
                    .any(|skip| name.eq_ignore_ascii_case(skip))
            {
                continue;
            }
            // `metadata` does not follow links, so junctions cannot create cycles.
            if is_folder {
                next.push(child.path());
            }
            self.entries.push(Entry {
                folder: folder_id,
                is_folder,
                name: name.into(),
            });
            if self.entries.len() >= MAX_ENTRIES {
                return;
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = FileRef<'_>> {
        self.entries.iter().map(|entry| FileRef {
            name: &entry.name,
            folder: &self.folders[entry.folder as usize],
            is_folder: entry.is_folder,
        })
    }
}

#[cfg(windows)]
fn is_hidden(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    metadata.file_attributes() & HIDDEN_OR_SYSTEM != 0
}

#[cfg(not(windows))]
fn is_hidden(_metadata: &fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_nested_files_once_and_skips_dependency_and_dot_folders() {
        let root = std::env::temp_dir().join(format!("quayra_files_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for folder in ["project/src", "project/node_modules/paket", ".git"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        for file in [
            "report.pdf",
            "project/src/main.rs",
            "project/node_modules/paket/index.js",
            ".git/config",
        ] {
            fs::write(root.join(file), "").unwrap();
        }

        let index = FileIndex::build(&[root.clone(), root.join("project"), root.clone()]);
        let mut names: Vec<_> = index.iter().map(|file| file.name).collect();
        names.sort_unstable();
        assert_eq!(names, ["main.rs", "project", "report.pdf", "src"]);
        let main = index.iter().find(|file| file.name == "main.rs").unwrap();
        assert_eq!(Path::new(&main.path()), root.join("project/src/main.rs"));

        fs::remove_dir_all(&root).unwrap();
    }
}
