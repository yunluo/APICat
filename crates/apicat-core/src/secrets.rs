//! Secret variable values, kept out of the collection the way the official
//! app keeps them.
//!
//! An environment file only lists the names of its secret variables
//! (`vars:secret [...]` in `.bru`, `secret: true` in `opencollection.yml`).
//! The values live in an app-level `secrets.json`, keyed by the collection
//! path and the environment name, exactly like the official
//! `EnvironmentSecretsStore`; each value is protected with Windows DPAPI (the
//! same per-user protection the official app gets from Electron
//! `safeStorage`) and stored with the official `$00:<hex>` prefix.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::model::{Environment, KeyValue};

/// The prefix the official app writes for values protected by the operating
/// system's secret storage.
const OS_PREFIX: &str = "$00:";

/// One secret name and its plain value.
pub struct SecretValue {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct SecretFile {
    #[serde(default)]
    collections: Vec<StoredCollection>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredCollection {
    path: String,
    #[serde(default)]
    environments: Vec<StoredEnvironment>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredEnvironment {
    name: String,
    #[serde(default)]
    secrets: Vec<StoredSecret>,
}

#[derive(Debug, Serialize, Deserialize)]
struct StoredSecret {
    name: String,
    value: String,
}

/// The app-level secret store. The default one lives in the app data
/// directory; tests point one at a temporary file.
pub struct SecretsStore {
    path: PathBuf,
}

impl SecretsStore {
    /// The store the app uses: `%APPDATA%\APICat\secrets.json`.
    pub fn app_default() -> Self {
        Self {
            path: crate::paths::app_data_dir().join("secrets.json"),
        }
    }

    pub fn at(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// The plain values stored for one environment. A value that cannot be
    /// decrypted (another Windows account, another machine) is left out
    /// instead of failing the whole collection.
    pub fn values(&self, root: &Path, environment: &str) -> Vec<SecretValue> {
        let key = collection_key(root);
        let file = self.read();
        let Some(collection) = file.collections.iter().find(|entry| entry.path == key) else {
            return Vec::new();
        };
        let Some(stored) = collection
            .environments
            .iter()
            .find(|entry| entry.name == environment)
        else {
            return Vec::new();
        };
        stored
            .secrets
            .iter()
            .filter_map(|secret| {
                let value = decode(&secret.value)?;
                Some(SecretValue {
                    name: secret.name.clone(),
                    value,
                })
            })
            .collect()
    }

    /// Replaces the stored values of one environment.
    pub fn store(&self, root: &Path, environment: &str, secrets: &[SecretValue]) -> Result<()> {
        let key = collection_key(root);
        let mut encoded = Vec::with_capacity(secrets.len());
        for secret in secrets {
            encoded.push(StoredSecret {
                name: secret.name.clone(),
                value: encode(&secret.value)?,
            });
        }
        let mut file = self.read();
        match file.collections.iter_mut().find(|entry| entry.path == key) {
            Some(collection) => {
                match collection
                    .environments
                    .iter_mut()
                    .find(|entry| entry.name == environment)
                {
                    Some(stored) => stored.secrets = encoded,
                    None => collection.environments.push(StoredEnvironment {
                        name: environment.to_string(),
                        secrets: encoded,
                    }),
                }
            }
            None => file.collections.push(StoredCollection {
                path: key,
                environments: vec![StoredEnvironment {
                    name: environment.to_string(),
                    secrets: encoded,
                }],
            }),
        }
        self.write(&file)
    }

    /// Follows an environment rename, so its values stay reachable.
    pub fn rename_environment(&self, root: &Path, old: &str, new: &str) -> Result<()> {
        let key = collection_key(root);
        let mut file = self.read();
        let Some(collection) = file.collections.iter_mut().find(|entry| entry.path == key) else {
            return Ok(());
        };
        if let Some(stored) = collection
            .environments
            .iter_mut()
            .find(|entry| entry.name == old)
        {
            stored.name = new.to_string();
        }
        self.write(&file)
    }

    /// Drops the values of a deleted environment.
    pub fn delete_environment(&self, root: &Path, environment: &str) -> Result<()> {
        let key = collection_key(root);
        let mut file = self.read();
        let Some(collection) = file.collections.iter_mut().find(|entry| entry.path == key) else {
            return Ok(());
        };
        collection
            .environments
            .retain(|entry| entry.name != environment);
        // A collection with no environments left is dropped, so the store
        // does not grow entries for paths that are gone.
        file.collections
            .retain(|entry| !entry.environments.is_empty());
        self.write(&file)
    }

    fn read(&self) -> SecretFile {
        fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default()
    }

    fn write(&self, file: &SecretFile) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let text = format!(
            "{}\n",
            serde_json::to_string_pretty(file).context("serializing the secret store")?
        );
        crate::fsutil::write_atomic(&self.path, text)
            .with_context(|| format!("writing {}", self.path.display()))
    }
}

/// Moves an environment's secret values into the store and takes them out of
/// its rows, which are what the environment file keeps. A value that was
/// stored in the file by an older APICat (or a collected file) is migrated
/// here, on the first save.
pub fn move_values_out(
    environment: &mut Environment,
    store: &SecretsStore,
    root: &Path,
) -> Result<()> {
    if environment.secrets.is_empty() {
        return Ok(());
    }
    let names: HashSet<&str> = environment
        .secrets
        .iter()
        .map(|secret| secret.name.as_str())
        .collect();
    let values: Vec<SecretValue> = environment
        .vars
        .iter()
        .filter(|row| !row.key.is_empty() && names.contains(row.key.as_str()))
        .map(|row| SecretValue {
            name: row.key.clone(),
            value: row.value.clone(),
        })
        .collect();
    store.store(root, &environment.name, &values)?;
    environment
        .vars
        .retain(|row| row.key.is_empty() || !names.contains(row.key.as_str()));
    Ok(())
}

/// Fills the stored secret values into the loaded environments, so variable
/// interpolation sees a secret like any other variable.
pub fn inject_values(environments: &mut [Environment], store: &SecretsStore, root: &Path) {
    for environment in environments.iter_mut() {
        // Only environments that list secrets can have stored values.
        if environment.secrets.is_empty() {
            continue;
        }
        for value in store.values(root, &environment.name) {
            match environment
                .vars
                .iter_mut()
                .find(|row| row.key == value.name)
            {
                Some(row) => row.value = value.value,
                None => environment
                    .vars
                    .push(KeyValue::new(value.name, value.value)),
            }
        }
    }
}

/// The key a collection is stored under: the official store uses the
/// collection path with forward slashes.
fn collection_key(root: &Path) -> String {
    root.to_string_lossy().replace('\\', "/")
}

fn encode(value: &str) -> Result<String> {
    if value.is_empty() {
        return Ok(String::new());
    }
    let protected = dpapi::protect(value.as_bytes())
        .context("encrypting a secret value for this Windows account")?;
    Ok(format!("{OS_PREFIX}{}", hex::encode(protected)))
}

/// The plain value of a stored secret, or `None` when it cannot be read.
fn decode(stored: &str) -> Option<String> {
    if stored.is_empty() {
        return Some(String::new());
    }
    let encoded = stored.strip_prefix(OS_PREFIX)?;
    let protected = hex::decode(encoded).ok()?;
    let plain = dpapi::unprotect(&protected)?;
    String::from_utf8(plain).ok()
}

#[cfg(windows)]
mod dpapi {
    use std::ffi::c_void;
    use std::ptr;

    /// Windows `DATA_BLOB`.
    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            data_in: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            data_in: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *const c_void,
            prompt: *const c_void,
            flags: u32,
            data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    /// No prompt: the call must not wait for a window that is not there.
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    pub fn protect(data: &[u8]) -> Option<Vec<u8>> {
        let input = DataBlob {
            cb_data: u32::try_from(data.len()).ok()?,
            pb_data: data.as_ptr().cast_mut(),
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptProtectData(
                &input,
                ptr::null(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        take(output, ok)
    }

    pub fn unprotect(data: &[u8]) -> Option<Vec<u8>> {
        let input = DataBlob {
            cb_data: u32::try_from(data.len()).ok()?,
            pb_data: data.as_ptr().cast_mut(),
        };
        let mut output = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };
        let ok = unsafe {
            CryptUnprotectData(
                &input,
                ptr::null_mut(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        take(output, ok)
    }

    /// Copies the buffer Windows allocated into a `Vec` and frees it.
    fn take(output: DataBlob, ok: i32) -> Option<Vec<u8>> {
        if ok == 0 || output.pb_data.is_null() {
            return None;
        }
        let bytes =
            unsafe { std::slice::from_raw_parts(output.pb_data, output.cb_data as usize) }.to_vec();
        unsafe {
            LocalFree(output.pb_data.cast());
        }
        Some(bytes)
    }
}

#[cfg(not(windows))]
mod dpapi {
    //! The secret store needs the Windows per-user protection; on any other
    //! platform the values cannot be encrypted, so they are not stored.

    pub fn protect(_data: &[u8]) -> Option<Vec<u8>> {
        None
    }

    pub fn unprotect(_data: &[u8]) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::model::SecretVar;
    use std::env;

    fn temp_store(name: &str) -> (SecretsStore, PathBuf) {
        let dir = env::temp_dir().join(format!("apicat-secrets-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).expect("dir");
        let store = SecretsStore::at(dir.join("secrets.json"));
        (store, dir)
    }

    fn environment(name: &str, vars: Vec<KeyValue>, secrets: Vec<&str>) -> Environment {
        Environment {
            name: name.to_string(),
            vars,
            secrets: secrets
                .into_iter()
                .map(|name| SecretVar {
                    name: name.to_string(),
                    enabled: true,
                })
                .collect(),
            ..Environment::default()
        }
    }

    #[test]
    fn values_round_trip_encrypted() {
        let (store, dir) = temp_store("round-trip");
        let root = dir.join("collection");
        store
            .store(
                &root,
                "Local",
                &[SecretValue {
                    name: "token".to_string(),
                    value: "abracadabra".to_string(),
                }],
            )
            .expect("store");

        // The value is not readable in the file, and it comes back through
        // the store.
        let text = fs::read_to_string(dir.join("secrets.json")).expect("read");
        assert!(!text.contains("abracadabra"), "{text}");
        assert!(text.contains("$00:"), "{text}");
        let values = store.values(&root, "Local");
        assert_eq!(values.len(), 1);
        assert_eq!(values[0].name, "token");
        assert_eq!(values[0].value, "abracadabra");

        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn environments_are_keyed_by_collection_path() {
        let (store, dir) = temp_store("keys");
        let first = dir.join("one");
        let second = dir.join("two");
        let value = |name: &str, value: &str| SecretValue {
            name: name.to_string(),
            value: value.to_string(),
        };
        store
            .store(&first, "Local", &[value("token", "one")])
            .expect("store first");
        store
            .store(&second, "Local", &[value("token", "two")])
            .expect("store second");
        assert_eq!(store.values(&first, "Local")[0].value, "one");
        assert_eq!(store.values(&second, "Local")[0].value, "two");
        // An environment that was never stored has no values.
        assert!(store.values(&first, "Staging").is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rename_and_delete_follow_the_environment() {
        let (store, dir) = temp_store("rename");
        let root = dir.join("collection");
        store
            .store(
                &root,
                "Local",
                &[SecretValue {
                    name: "token".to_string(),
                    value: "abc".to_string(),
                }],
            )
            .expect("store");
        store
            .rename_environment(&root, "Local", "Dev")
            .expect("rename");
        assert!(store.values(&root, "Local").is_empty());
        assert_eq!(store.values(&root, "Dev")[0].value, "abc");
        store.delete_environment(&root, "Dev").expect("delete");
        assert!(store.values(&root, "Dev").is_empty());
        // The collection record goes with its last environment.
        let file: SecretFile =
            serde_json::from_str(&fs::read_to_string(dir.join("secrets.json")).expect("read"))
                .expect("parse");
        assert!(file.collections.is_empty());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn moving_values_out_leaves_names_in_the_file() {
        let (store, dir) = temp_store("move");
        let root = dir.join("collection");
        let mut env = environment(
            "Local",
            vec![
                KeyValue::new("host", "https://example.com"),
                KeyValue::new("token", "abc"),
                KeyValue::new("password", "xyz"),
            ],
            vec!["token", "password"],
        );
        move_values_out(&mut env, &store, &root).expect("move");
        assert_eq!(env.vars.len(), 1);
        assert_eq!(env.vars[0].key, "host");
        let values = store.values(&root, "Local");
        assert_eq!(values.len(), 2);
        assert!(values
            .iter()
            .any(|value| value.name == "token" && value.value == "abc"));
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn injecting_fills_the_secret_rows() {
        let (store, dir) = temp_store("inject");
        let root = dir.join("collection");
        let value = |value: &str| SecretValue {
            name: "token".to_string(),
            value: value.to_string(),
        };
        store
            .store(&root, "Local", &[value("from-store")])
            .expect("store");
        let mut environments = vec![
            environment("Local", vec![KeyValue::new("token", "")], vec!["token"]),
            environment("Staging", vec![KeyValue::new("host", "a")], Vec::new()),
        ];
        inject_values(&mut environments, &store, &root);
        assert_eq!(environments[0].vars[0].value, "from-store");
        // An environment without secrets is left untouched.
        assert_eq!(environments[1].vars.len(), 1);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_value_that_is_not_ours_is_left_out() {
        let (store, dir) = temp_store("unreadable");
        fs::write(
            dir.join("secrets.json"),
            r#"{"collections":[{"path":"x","environments":[{"name":"Local","secrets":[{"name":"token","value":"$00:00ff"}]}]}]}"#,
        )
        .expect("write");
        assert!(store.values(Path::new("x"), "Local").is_empty());
        fs::remove_dir_all(&dir).ok();
    }
}
