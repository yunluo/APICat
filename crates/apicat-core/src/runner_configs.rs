//! Saved collection-runner configurations and presets.
//!
//! Stored in the user data directory like the sidebar UI state, keyed by the
//! absolute collection root and the target's path relative to it. Moving or
//! renaming a collection folder therefore starts with fresh last-used entries
//! and presets.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunnerConfigRecord {
    /// Empty for the automatic last-used entry, the preset name otherwise.
    pub name: String,
    pub collection: PathBuf,
    /// Target path relative to the collection root with `/` separators; empty
    /// for the collection itself.
    pub target: String,
    pub environment: Option<String>,
    pub iterations: u32,
    pub delay_ms: u64,
    pub data_file: Option<PathBuf>,
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunnerConfigs {
    pub last_used: Vec<RunnerConfigRecord>,
    pub presets: Vec<RunnerConfigRecord>,
}

const MAX_LAST_USED: usize = 100;
const MAX_PRESETS: usize = 300;

impl RunnerConfigs {
    pub fn path() -> PathBuf {
        crate::paths::app_data_dir().join("runner-configs.toml")
    }

    pub fn load() -> Self {
        Self::load_checked().0
    }

    /// Loads the saved configs and reports a read/parse failure separately,
    /// so the app can tell the user instead of silently starting empty.
    pub fn load_checked() -> (Self, Option<String>) {
        Self::load_checked_from(&Self::path())
    }

    pub fn load_checked_from(path: &Path) -> (Self, Option<String>) {
        match Self::load_from(path) {
            Ok(configs) => (configs, None),
            Err(error) => (Self::default(), Some(error.to_string())),
        }
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).context("serializing runner configs")?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// The target key used to compare records: collection root plus the
    /// target's relative path.
    pub fn target_key(collection: &Path, target: &Path) -> (PathBuf, String) {
        let relative = crate::ui_state::rel_path(collection, target).unwrap_or_else(|| {
            target
                .to_string_lossy()
                .replace(std::path::MAIN_SEPARATOR, "/")
        });
        (collection.to_path_buf(), relative)
    }

    fn matches_key(record: &RunnerConfigRecord, collection: &Path, target: &str) -> bool {
        record.collection == collection && record.target == target
    }

    pub fn last_for(&self, collection: &Path, target: &str) -> Option<&RunnerConfigRecord> {
        self.last_used
            .iter()
            .find(|record| Self::matches_key(record, collection, target))
    }

    /// Remembers the configuration a run started with, replacing any older
    /// last-used entry for the same target.
    pub fn remember_last(&mut self, mut record: RunnerConfigRecord) {
        record.name.clear();
        self.last_used
            .retain(|existing| !Self::matches_key(existing, &record.collection, &record.target));
        self.last_used.push(record);
        if self.last_used.len() > MAX_LAST_USED {
            self.last_used.remove(0);
        }
    }

    pub fn presets_for(&self, collection: &Path, target: &str) -> Vec<&RunnerConfigRecord> {
        self.presets
            .iter()
            .filter(|record| Self::matches_key(record, collection, target))
            .collect()
    }

    /// Saves a named preset, replacing one with the same name for the same
    /// target so saving again updates it.
    pub fn save_preset(&mut self, mut record: RunnerConfigRecord) {
        record.name = record.name.trim().to_string();
        if record.name.is_empty() {
            return;
        }
        if let Some(existing) = self.presets.iter_mut().find(|existing| {
            Self::matches_key(existing, &record.collection, &record.target)
                && existing.name == record.name
        }) {
            *existing = record;
            return;
        }
        self.presets.push(record);
        if self.presets.len() > MAX_PRESETS {
            self.presets.remove(0);
        }
    }

    pub fn delete_preset(&mut self, collection: &Path, target: &str, name: &str) {
        self.presets.retain(|record| {
            !(Self::matches_key(record, collection, target) && record.name == name)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("{}-{}.toml", name, std::process::id()))
    }

    fn record(collection: &str, target: &str, name: &str, iterations: u32) -> RunnerConfigRecord {
        RunnerConfigRecord {
            name: name.to_string(),
            collection: PathBuf::from(collection),
            target: target.to_string(),
            environment: Some("Dev".to_string()),
            iterations,
            delay_ms: 50,
            data_file: Some(PathBuf::from("data.csv")),
            include_tags: vec!["smoke".to_string()],
            exclude_tags: vec!["slow".to_string()],
        }
    }

    #[test]
    fn round_trips_last_used_and_presets() {
        let path = temp_file("apicat-runner-configs-test");
        let _ = fs::remove_file(&path);
        let mut configs = RunnerConfigs::default();
        configs.remember_last(record("D:\\demo", "", "ignored", 2));
        configs.save_preset(record("D:\\demo", "users", "Users smoke", 3));
        configs.save_to(&path).expect("save");
        let loaded = RunnerConfigs::load_from(&path).expect("load");
        assert_eq!(loaded, configs);
        assert_eq!(
            loaded
                .last_for(Path::new("D:\\demo"), "")
                .map(|r| r.iterations),
            Some(2)
        );
        let presets = loaded.presets_for(Path::new("D:\\demo"), "users");
        assert_eq!(presets.len(), 1);
        assert_eq!(presets[0].name, "Users smoke");
        assert!(loaded.presets_for(Path::new("D:\\demo"), "").is_empty());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn saving_same_name_replaces_and_delete_removes() {
        let mut configs = RunnerConfigs::default();
        configs.save_preset(record("D:\\demo", "", "Smoke", 1));
        configs.save_preset(record("D:\\demo", "", "Smoke", 5));
        assert_eq!(configs.presets.len(), 1);
        assert_eq!(configs.presets[0].iterations, 5);
        configs.delete_preset(Path::new("D:\\demo"), "", "Smoke");
        assert!(configs.presets.is_empty());
    }

    #[test]
    fn last_used_replaces_existing_target_entry() {
        let mut configs = RunnerConfigs::default();
        configs.remember_last(record("D:\\demo", "", "a", 1));
        configs.remember_last(record("D:\\demo", "", "b", 4));
        assert_eq!(configs.last_used.len(), 1);
        let last = configs.last_for(Path::new("D:\\demo"), "").expect("last");
        assert_eq!(last.iterations, 4);
        assert!(last.name.is_empty());
    }

    #[test]
    fn load_checked_reports_a_corrupt_file() {
        let path = temp_file("apicat-runner-configs-corrupt");
        fs::write(&path, "not = [valid toml").expect("write");
        let (configs, error) = RunnerConfigs::load_checked_from(&path);
        assert!(configs == RunnerConfigs::default());
        assert!(error.is_some());
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn target_key_is_relative_with_forward_slashes() {
        let root = PathBuf::from("D:\\demo");
        let target = root.join("users").join("nested");
        let (collection, rel) = RunnerConfigs::target_key(&root, &target);
        assert_eq!(collection, root);
        assert_eq!(rel, "users/nested");
        let (_, root_rel) = RunnerConfigs::target_key(&root, &root);
        assert_eq!(root_rel, "");
    }
}
