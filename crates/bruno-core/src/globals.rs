//! App-wide global environments, the official app's "Global Environment".
//!
//! The official app keeps several named global environments with one active
//! entry in an app-level store (`global-environments.json`); their variables
//! sit at the bottom of the interpolation precedence, below the collection's
//! own variables. Scripts can read and write them through
//! `bru.getGlobalEnvVar` and friends, and a write is saved back to this store.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::Environment;

/// The named global environments of the app and the active one.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GlobalEnvironments {
    #[serde(default)]
    pub environments: Vec<Environment>,
    /// The name of the active global environment, when one is selected.
    #[serde(default)]
    pub active: Option<String>,
}

impl GlobalEnvironments {
    pub fn path() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("bruno-rust")
            .join("global-environments.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    }

    /// The active global environment, when a name is selected and exists.
    pub fn active(&self) -> Option<&Environment> {
        let name = self.active.as_ref()?;
        self.environments.iter().find(|env| &env.name == name)
    }

    /// The active environment's variables, interpolated view included later
    /// by the caller. Secret names carry no values here.
    pub fn active_vars(&self) -> Vec<(String, String)> {
        self.active()
        .map(|env| {
            env.vars
                .iter()
                .filter(|row| row.enabled && !row.key.is_empty())
                .map(|row| (row.key.clone(), row.value.clone()))
                .collect()
        })
        .unwrap_or_default()
    }

    /// Sets a variable on the active environment; false when none is active.
    pub fn set_var(&mut self, key: &str, value: &str) -> bool {
        let Some(env) = self.active_mut() else {
            return false;
        };
        match env.vars.iter_mut().find(|row| row.key == key) {
            Some(row) => row.value = value.to_string(),
            None => env.vars.push(crate::model::KeyValue::new(key, value)),
        }
        true
    }

    /// Removes a variable from the active environment; false when none is
    /// active.
    pub fn remove_var(&mut self, key: &str) -> bool {
        let Some(env) = self.active_mut() else {
            return false;
        };
        env.vars.retain(|row| row.key != key);
        env.secrets.retain(|secret| secret.name != key);
        true
    }

    fn active_mut(&mut self) -> Option<&mut Environment> {
        let name = self.active.clone()?;
        self.environments.iter_mut().find(|env| env.name == name)
    }
}

/// The store shared with the runner: the desktop app fills it when it starts
/// and after every edit, so scripts and interpolation see one snapshot.
static GLOBALS: OnceLock<RwLock<GlobalEnvironments>> = OnceLock::new();

fn cell() -> &'static RwLock<GlobalEnvironments> {
    GLOBALS.get_or_init(|| RwLock::new(GlobalEnvironments::default()))
}

/// Replaces the shared store, as when the app starts or saves an edit.
pub fn set_shared(store: GlobalEnvironments) {
    if let Ok(mut slot) = cell().write() {
        *slot = store;
    }
}

/// A copy of the shared store, for the desktop app to refresh its state.
pub fn shared() -> GlobalEnvironments {
    cell()
        .read()
        .map(|store| store.clone())
        .unwrap_or_default()
}

/// The active global environment of the shared store, if one is selected.
pub fn active_global() -> Option<Environment> {
    cell()
        .read()
        .ok()
        .and_then(|store| store.active().cloned())
}

/// Applies script writes (`bru.setGlobalEnvVar` / `deleteGlobalEnvVar`) to
/// the shared store and saves the file, as the official app persists script
/// global-environment changes. Returns false when no environment is active.
pub fn apply_updates(
    sets: &std::collections::HashMap<String, String>,
    removes: &[String],
) -> bool {
    let mut store = shared();
    let mut changed = false;
    for (key, value) in sets {
        changed |= store.set_var(key, value);
    }
    for key in removes {
        changed |= store.remove_var(key);
    }
    if !changed {
        return true;
    }
    let saved = store.save();
    set_shared(store);
    saved.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::KeyValue;

    #[test]
    fn round_trips_the_store() {
        let path = std::env::temp_dir().join("bruno-globals-test.json");
        let _ = fs::remove_file(&path);
        let mut store = GlobalEnvironments::default();
        store.environments.push(Environment {
            name: "staging".into(),
            vars: vec![KeyValue::new("host", "staging.example.com")],
            ..Environment::default()
        });
        store.active = Some("staging".into());
        store.save_to(&path).expect("save");
        let loaded = GlobalEnvironments::load_from(&path).expect("load");
        assert_eq!(loaded.active.as_deref(), Some("staging"));
        assert_eq!(loaded.active_vars(), vec![(
            "host".to_string(),
            "staging.example.com".to_string()
        )]);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn set_and_remove_edit_the_active_environment_only() {
        let mut store = GlobalEnvironments::default();
        store.environments.push(Environment {
            name: "a".into(),
            ..Environment::default()
        });
        store.environments.push(Environment {
            name: "b".into(),
            ..Environment::default()
        });
        store.active = Some("b".into());
        assert!(store.set_var("token", "abc"));
        let active = store.active().expect("active env");
        assert_eq!(active.vars[0].key, "token");
        assert!(store.environments[0].vars.is_empty());
        assert!(store.remove_var("token"));
        assert!(store.active().expect("active env").vars.is_empty());
        store.active = None;
        assert!(!store.set_var("token", "abc"));
    }
}
