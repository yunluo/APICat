//! Per-collection sidebar state, persisted as TOML in the user data dir.
//!
//! Remembers which folders the user collapsed so reopening a collection
//! restores the tree as they left it. Folder paths are stored relative to
//! the collection root with `/` separators, so moving a collection keeps
//! its state.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// Sidebar state for one collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CollectionUiState {
    /// Absolute path of the collection root folder.
    pub root: PathBuf,
    /// Whether the collection's root row is collapsed.
    pub collection_collapsed: bool,
    /// Collapsed folders, relative to the collection root.
    pub collapsed_folders: Vec<String>,
}

/// The persisted sidebar state of every recently opened collection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct UiState {
    /// One entry per collection, ordered from least to most recently updated.
    pub collections: Vec<CollectionUiState>,
}

const MAX_ENTRIES: usize = 100;

impl UiState {
    /// `%APPDATA%\APICat\ui-state.toml`.
    pub fn path() -> PathBuf {
        crate::paths::app_data_dir().join("ui-state.toml")
    }

    /// Reads the user's state file; a corrupt or missing file yields the
    /// default "everything expanded".
    pub fn load() -> Self {
        let path = Self::path();
        // Sidebar state is a cache; a corrupt or missing file just means the
        // default "everything expanded".
        Self::load_from(&path).unwrap_or_default()
    }

    /// Reads state from a file; a missing file yields the default.
    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// Writes to the user's state file.
    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    /// Writes state to a TOML file, creating parent folders as needed.
    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).context("serializing ui state")?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// The stored state for a collection root, if any.
    pub fn entry(&self, root: &Path) -> Option<&CollectionUiState> {
        self.collections.iter().find(|entry| entry.root == root)
    }

    /// Inserts or replaces the entry for a collection root, refreshing its
    /// recency. When over `MAX_ENTRIES`, the least recently updated entry is
    /// dropped.
    pub fn upsert(&mut self, state: CollectionUiState) {
        if let Some(index) = self
            .collections
            .iter()
            .position(|entry| entry.root == state.root)
        {
            // Re-inserting moves the entry to the back, so eviction drops the
            // least recently updated collection rather than a long-standing one.
            self.collections.remove(index);
        }
        self.collections.push(state);
        if self.collections.len() > MAX_ENTRIES {
            self.collections.remove(0);
        }
    }
}

impl CollectionUiState {
    /// Whether this stored state equals the given live state, i.e. persisting
    /// would write nothing new. Folder order is ignored.
    pub fn matches(
        &self,
        collection_collapsed: bool,
        folders: &std::collections::BTreeSet<&str>,
    ) -> bool {
        self.collection_collapsed == collection_collapsed
            && self.collapsed_folders.len() == folders.len()
            && self
                .collapsed_folders
                .iter()
                .all(|rel| folders.contains(rel.as_str()))
    }
}

/// Encodes a folder path relative to the collection root, with `/` separators.
pub fn rel_path(root: &Path, folder: &Path) -> Option<String> {
    let rel = folder.strip_prefix(root).ok()?;
    Some(
        rel.to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/"),
    )
}

/// Resolves a stored relative path against the collection root.
pub fn abs_path(root: &Path, rel: &str) -> PathBuf {
    let mut path = root.to_path_buf();
    for part in rel.split('/') {
        if !part.is_empty() {
            path.push(part);
        }
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{}-{}.toml", name, std::process::id()))
    }

    #[test]
    fn round_trips_ui_state() {
        let path = temp_file("apicat-ui-state-test");
        let _ = fs::remove_file(&path);
        let mut state = UiState::default();
        state.upsert(CollectionUiState {
            root: PathBuf::from("D:\\demo"),
            collection_collapsed: false,
            collapsed_folders: vec!["posts".to_string(), "auth/nested".to_string()],
        });
        state.save_to(&path).expect("save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.contains("collection_collapsed = false"));
        assert!(text.contains("\"auth/nested\""));
        let loaded = UiState::load_from(&path).expect("load");
        assert_eq!(loaded, state);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn upsert_replaces_the_entry_for_a_root() {
        let mut state = UiState::default();
        state.upsert(CollectionUiState {
            root: PathBuf::from("D:\\demo"),
            collection_collapsed: false,
            collapsed_folders: vec!["a".to_string()],
        });
        state.upsert(CollectionUiState {
            root: PathBuf::from("D:\\demo"),
            collection_collapsed: true,
            collapsed_folders: vec![],
        });
        assert_eq!(state.collections.len(), 1);
        assert!(state.collections[0].collection_collapsed);
        assert!(state.collections[0].collapsed_folders.is_empty());
    }

    #[test]
    fn upsert_refreshes_recency_for_eviction() {
        let mut state = UiState::default();
        for index in 0..MAX_ENTRIES {
            state.upsert(CollectionUiState {
                root: PathBuf::from(format!("D:\\col{index}")),
                collection_collapsed: false,
                collapsed_folders: vec![],
            });
        }
        // Touch the oldest entry, then overflow by one.
        state.upsert(CollectionUiState {
            root: PathBuf::from("D:\\col0"),
            collection_collapsed: false,
            collapsed_folders: vec!["touched".to_string()],
        });
        state.upsert(CollectionUiState {
            root: PathBuf::from("D:\\new"),
            collection_collapsed: false,
            collapsed_folders: vec![],
        });
        assert_eq!(state.collections.len(), MAX_ENTRIES);
        // `col0` was refreshed, so `col1` is the one evicted.
        assert!(state.entry(Path::new("D:\\col0")).is_some());
        assert!(state.entry(Path::new("D:\\col1")).is_none());
        assert!(state.entry(Path::new("D:\\new")).is_some());
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = temp_file("apicat-ui-state-missing");
        let _ = fs::remove_file(&path);
        let state = UiState::load_from(&path).expect("load");
        assert_eq!(state, UiState::default());
    }

    #[test]
    fn corrupt_file_is_treated_as_empty() {
        let path = temp_file("apicat-ui-state-corrupt");
        fs::write(&path, "not [valid toml").expect("write");
        let _ = UiState::load_from(&path).expect_err("corrupt file must fail parsing");
        // `load()` resolves the real user file, so exercise its recovery path
        // through the fixture instead.
        let state = UiState::load_from(&path).unwrap_or_default();
        assert!(state.collections.is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn folder_paths_convert_across_separators() {
        let root = PathBuf::from("D:\\demo");
        let folder = root.join("posts").join("nested");
        let rel = rel_path(&root, &folder).expect("inside root");
        assert_eq!(rel, "posts/nested");
        assert_eq!(abs_path(&root, &rel), folder);
    }

    #[test]
    fn matches_ignores_folder_order() {
        let use_std = std::collections::BTreeSet::from(["a", "b"]);
        let stored = CollectionUiState {
            root: PathBuf::from("D:\\demo"),
            collection_collapsed: false,
            collapsed_folders: vec!["b".to_string(), "a".to_string()],
        };
        assert!(stored.matches(false, &use_std));
        assert!(!stored.matches(true, &use_std));
        let extra = std::collections::BTreeSet::from(["a", "b", "c"]);
        assert!(!stored.matches(false, &extra));
    }
}
