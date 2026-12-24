//! Images of the clipboard history, one encrypted file each.

use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::path::PathBuf;

use super::protect::{protect, unprotect};
use crate::features::config::replace_file;

/// Larger images stay on the clipboard but are not kept.
const MAX_BYTES: usize = 20_000_000;

#[derive(Clone)]
pub struct ClipImageStore(PathBuf);

impl ClipImageStore {
    pub fn new(folder: PathBuf) -> Self {
        Self(folder)
    }

    fn file(&self, id: &str) -> PathBuf {
        self.0.join(format!("{id}.bin"))
    }

    /// Stores a PNG and returns its id. Slow for large images.
    pub fn save(&self, png: &[u8]) -> Option<String> {
        if png.len() > MAX_BYTES {
            return None;
        }
        let mut hasher = DefaultHasher::new();
        hasher.write(png);
        let id = format!("{:016x}", hasher.finish());
        if !self.file(&id).exists() {
            fs::create_dir_all(&self.0).ok()?;
            replace_file(&self.file(&id), &protect(png).ok()?).ok()?;
        }
        Some(id)
    }

    pub fn load(&self, id: &str) -> Option<Vec<u8>> {
        // Ids come from a file that could have been edited, so they must not leave the folder.
        let is_id = id.len() == 16 && id.bytes().all(|byte| byte.is_ascii_hexdigit());
        unprotect(&fs::read(self.file(id)).ok().filter(|_| is_id)?)
    }

    /// Deletes every image `is_used` does not know any more.
    pub fn remove_unused(&self, is_used: impl Fn(&str) -> bool) {
        for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let path = entry.path();
            let id = path.file_stem().and_then(|name| name.to_str());
            let is_image = path.extension().is_some_and(|extension| extension == "bin");
            if is_image && id.is_some_and(|id| !is_used(id)) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_stored_once_encrypted_and_removed_when_unused() {
        let folder = std::env::temp_dir().join(format!("quayra_clips_{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let store = ClipImageStore::new(folder.clone());
        let id = store.save(b"first image").unwrap();
        assert_eq!(store.save(b"first image"), Some(id.clone()));
        let other = store.save(b"second image").unwrap();
        assert_eq!(store.load(&id).as_deref(), Some(&b"first image"[..]));
        let on_disk = fs::read(store.file(&id)).unwrap();
        assert!(!on_disk.windows(6).any(|part| part == b"first "));
        assert_eq!(store.load("..\\..\\secret"), None);

        store.remove_unused(|used| used == other);
        assert_eq!(store.load(&id), None);
        assert!(store.load(&other).is_some());
        fs::remove_dir_all(&folder).unwrap();
    }
}
