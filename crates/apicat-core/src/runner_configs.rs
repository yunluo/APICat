//! Saved collection-runner configurations and presets.
//!
//! Named presets live inside the collection (`.bruno/runner-presets.toml`) so
//! they travel with the folder and can be committed to Git. Only the
//! machine-local last-used configuration stays in the user data directory,
//! keyed by the absolute collection root and the target's path relative to it.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// The runner presets file of a collection.
pub fn collection_path(root: &Path) -> PathBuf {
    root.join(".bruno").join("runner-presets.toml")
}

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

/// One saved run configuration inside a collection. The collection root is
/// implied by the file location, so a record only carries the target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunnerPreset {
    pub name: String,
    /// Target path relative to the collection root with `/` separators; empty
    /// for the collection itself.
    pub target: String,
    pub environment: Option<String>,
    pub iterations: u32,
    pub delay_ms: u64,
    /// Kept relative to the collection root when it lives inside it, so a
    /// moved or renamed checkout still finds the data file.
    pub data_file: Option<PathBuf>,
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
}

/// The presets stored in one collection's `.bruno/runner-presets.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CollectionPresets {
    pub presets: Vec<RunnerPreset>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RunnerConfigs {
    pub last_used: Vec<RunnerConfigRecord>,
    /// Presets written by older versions. Read once to migrate them into the
    /// collection file, then left empty.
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

    /// Removes and returns the presets an older version saved for one
    /// collection, so the caller can move them into the collection file.
    pub fn take_presets_for(&mut self, collection: &Path) -> Vec<RunnerConfigRecord> {
        let mut taken = Vec::new();
        self.presets.retain(|record| {
            if record.collection == collection {
                taken.push(record.clone());
                false
            } else {
                true
            }
        });
        taken
    }
}

impl CollectionPresets {
    /// Loads the collection's presets and reports a read/parse failure
    /// separately, so the app can tell the user instead of silently starting
    /// with no presets.
    pub fn load(root: &Path) -> (Self, Option<String>) {
        match Self::load_from(&collection_path(root)) {
            Ok(presets) => (presets, None),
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

    /// Whether the collection already has a presets file, used to decide when
    /// legacy app-data presets still need migrating.
    pub fn exists(root: &Path) -> bool {
        collection_path(root).is_file()
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let path = collection_path(root);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let text = toml::to_string_pretty(self).context("serializing runner presets")?;
        crate::fsutil::write_atomic(&path, text)
            .with_context(|| format!("writing {}", path.display()))
    }

    pub fn presets_for(&self, target: &str) -> Vec<&RunnerPreset> {
        self.presets
            .iter()
            .filter(|preset| preset.target == target)
            .collect()
    }

    /// Saves a named preset, replacing one with the same name for the same
    /// target so saving again updates it.
    pub fn save_preset(&mut self, mut preset: RunnerPreset) {
        preset.name = preset.name.trim().to_string();
        if preset.name.is_empty() {
            return;
        }
        if let Some(existing) = self
            .presets
            .iter_mut()
            .find(|existing| existing.target == preset.target && existing.name == preset.name)
        {
            *existing = preset;
            return;
        }
        self.presets.push(preset);
        if self.presets.len() > MAX_PRESETS {
            self.presets.remove(0);
        }
    }

    pub fn delete(&mut self, target: &str, name: &str) {
        self.presets
            .retain(|preset| !(preset.target == target && preset.name == name));
    }

    /// Converts a machine-local record into a collection preset, keeping a
    /// data file that lives inside the collection as a relative path.
    pub fn from_record(root: &Path, record: &RunnerConfigRecord) -> RunnerPreset {
        RunnerPreset {
            name: record.name.clone(),
            target: record.target.clone(),
            environment: record.environment.clone(),
            iterations: record.iterations,
            delay_ms: record.delay_ms,
            data_file: record.data_file.as_ref().map(|path| {
                match crate::ui_state::rel_path(root, path) {
                    Some(relative) => PathBuf::from(relative),
                    None => path.clone(),
                }
            }),
            include_tags: record.include_tags.clone(),
            exclude_tags: record.exclude_tags.clone(),
        }
    }

    /// Resolves a preset's data file against the collection root, so relative
    /// entries keep working after the collection moves.
    pub fn resolve_data_file(root: &Path, data_file: Option<&Path>) -> Option<PathBuf> {
        data_file.map(|path| {
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                crate::ui_state::abs_path(root, &path.to_string_lossy())
            }
        })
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

    fn preset(target: &str, name: &str, iterations: u32) -> RunnerPreset {
        RunnerPreset {
            name: name.to_string(),
            target: target.to_string(),
            environment: Some("Dev".to_string()),
            iterations,
            delay_ms: 50,
            data_file: Some(PathBuf::from("data.csv")),
            include_tags: vec!["smoke".to_string()],
            exclude_tags: Vec::new(),
        }
    }

    #[test]
    fn round_trips_last_used() {
        let path = temp_file("apicat-runner-configs-test");
        let _ = fs::remove_file(&path);
        let mut configs = RunnerConfigs::default();
        configs.remember_last(record("D:\\demo", "", "ignored", 2));
        configs.save_to(&path).expect("save");
        let loaded = RunnerConfigs::load_from(&path).expect("load");
        assert_eq!(loaded, configs);
        assert_eq!(
            loaded
                .last_for(Path::new("D:\\demo"), "")
                .map(|r| r.iterations),
            Some(2)
        );
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn presets_live_in_the_collection_and_replace_by_name() {
        let root =
            std::env::temp_dir().join(format!("apicat-runner-presets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("root");
        let mut presets = CollectionPresets::default();
        presets.save_preset(preset("", "Smoke", 1));
        presets.save_preset(preset("", "Smoke", 5));
        presets.save_preset(preset("users", "Users", 2));
        assert_eq!(presets.presets.len(), 2);
        presets.save(&root).expect("save");
        let (loaded, error) = CollectionPresets::load(&root);
        assert!(error.is_none());
        assert_eq!(loaded, presets);
        assert_eq!(loaded.presets_for("").len(), 1);
        assert_eq!(
            loaded.presets_for("").first().map(|p| p.iterations),
            Some(5)
        );
        assert!(CollectionPresets::exists(&root));
        let mut loaded = loaded;
        loaded.delete("", "Smoke");
        assert!(loaded.presets_for("").is_empty());
        assert_eq!(loaded.presets_for("users").len(), 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn moving_legacy_presets_keeps_only_the_collection_root() {
        let mut configs = RunnerConfigs::default();
        configs.presets.push(record("D:\\demo", "", "A", 1));
        configs.presets.push(record("D:\\demo", "users", "B", 2));
        configs.presets.push(record("D:\\other", "", "C", 3));
        let taken = configs.take_presets_for(Path::new("D:\\demo"));
        assert_eq!(taken.len(), 2);
        assert_eq!(configs.presets.len(), 1);
        assert_eq!(configs.presets[0].collection, PathBuf::from("D:\\other"));
    }

    #[test]
    fn data_files_inside_the_collection_are_stored_relative() {
        let root = PathBuf::from("D:\\demo");
        let mut inside = record("D:\\demo", "", "A", 1);
        inside.data_file = Some(root.join("data").join("users.csv"));
        let stored = CollectionPresets::from_record(&root, &inside);
        assert_eq!(stored.data_file, Some(PathBuf::from("data/users.csv")));
        assert_eq!(
            CollectionPresets::resolve_data_file(&root, stored.data_file.as_deref()),
            Some(root.join("data").join("users.csv"))
        );

        let mut outside = record("D:\\demo", "", "A", 1);
        outside.data_file = Some(PathBuf::from("D:\\shared\\users.csv"));
        let stored = CollectionPresets::from_record(&root, &outside);
        assert_eq!(
            stored.data_file,
            Some(PathBuf::from("D:\\shared\\users.csv"))
        );
        assert_eq!(
            CollectionPresets::resolve_data_file(&root, stored.data_file.as_deref()),
            Some(PathBuf::from("D:\\shared\\users.csv"))
        );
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
