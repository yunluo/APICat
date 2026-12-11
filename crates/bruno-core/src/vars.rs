//! Variable scopes and {{variable}} interpolation.

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

use chrono::Utc;
use uuid::Uuid;

use crate::model::KeyValue;

/// The pairs of the collection's `.env*` files, consulted before the real
/// process environment when `{{process.env.NAME}}` is resolved. The desktop
/// app fills this when a collection opens.
static DOTENV: OnceLock<RwLock<HashMap<String, String>>> = OnceLock::new();

/// Replaces the `.env` pairs behind `{{process.env.NAME}}`.
pub fn set_dotenv(values: HashMap<String, String>) {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    if let Ok(mut slot) = cell.write() {
        *slot = values;
    }
}

fn dotenv_value(key: &str) -> Option<String> {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    cell.read().ok().and_then(|slot| slot.get(key).cloned())
}

/// A copy of the `.env` pairs, for consumers that need the whole set — the
/// script runtime's `process.env`, so scripts and interpolation share one
/// source instead of re-reading the files per script.
pub fn dotenv_snapshot() -> HashMap<String, String> {
    let cell = DOTENV.get_or_init(|| RwLock::new(HashMap::new()));
    cell.read()
        .map(|slot| slot.clone())
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
pub struct Vars {
    values: HashMap<String, String>,
}

impl Vars {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) {
        self.values.insert(key.into(), value.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    pub fn remove(&mut self, key: &str) {
        self.values.remove(key);
    }

    pub fn contains(&self, key: &str) -> bool {
        self.values.contains_key(key)
    }

    pub fn merge_kv(&mut self, rows: &[KeyValue]) {
        for row in rows {
            if row.enabled && !row.key.is_empty() {
                self.insert(row.key.clone(), row.value.clone());
            }
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &String)> {
        self.values.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    fn resolve_one(&self, name: &str) -> Option<String> {
        let name = name.trim();
        if let Some(env_name) = name.strip_prefix("process.env.") {
            return dotenv_value(env_name).or_else(|| std::env::var(env_name).ok());
        }
        if let Some(value) = self.values.get(name) {
            return Some(value.clone());
        }
        builtin(name)
    }
}

fn builtin(name: &str) -> Option<String> {
    match name {
        "$timestamp" => Some(Utc::now().timestamp().to_string()),
        "$isoTimestamp" => Some(Utc::now().to_rfc3339()),
        "$localTimestamp" => Some(Utc::now().to_rfc3339()),
        "$randomUUID" => Some(Uuid::new_v4().to_string().to_uppercase()),
        "$randomInt" => Some((Uuid::new_v4().as_u128() % 1000).to_string()),
        "$randomString" => {
            let id = Uuid::new_v4().simple().to_string();
            Some(id[..10].to_string())
        }
        "$randomEmail" => Some(format!(
            "{}@example.com",
            &Uuid::new_v4().simple().to_string()[..10]
        )),
        _ => None,
    }
}

/// Replaces {{name}} placeholders until no known variable remains, leaving unknown ones intact.
pub fn interpolate(input: &str, vars: &Vars) -> String {
    let mut current = input.to_string();
    for _ in 0..10 {
        let Some(next) = interpolate_once(&current, vars) else {
            return current;
        };
        if next == current {
            return current;
        }
        current = next;
    }
    current
}

fn interpolate_once(input: &str, vars: &Vars) -> Option<String> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut replaced = false;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return Some(out);
        };
        let name = &after[..end];
        let token = format!("{{{{{}}}}}", name);
        match vars.resolve_one(name) {
            Some(value) => {
                out.push_str(&interpolate(&value, vars));
                replaced = true;
            }
            None => out.push_str(&token),
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    if replaced {
        Some(out)
    } else {
        None
    }
}

/// Resolves a value expression such as $res.body.token or res.body.id.
pub fn json_path<'a>(value: &'a serde_json::Value, path: &[&str]) -> Option<&'a serde_json::Value> {
    let mut current = value;
    for part in path {
        current = match current {
            serde_json::Value::Object(map) => map.get(*part)?,
            serde_json::Value::Array(items) => items.get(part.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

pub fn value_to_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_recursively() {
        let mut vars = Vars::new();
        vars.insert("host", "https://example.com");
        vars.insert("url", "{{host}}/api");
        assert_eq!(
            interpolate("{{url}}/users", &vars),
            "https://example.com/api/users"
        );
    }

    #[test]
    fn keeps_unknown_vars() {
        let vars = Vars::new();
        assert_eq!(interpolate("{{unknown}}", &vars), "{{unknown}}");
    }

    #[test]
    fn reads_environment_flags() {
        let vars = Vars::new();
        let value = interpolate("{{process.env.PATH}}", &vars);
        assert!(!value.starts_with("{{"));
    }

    #[test]
    fn dotenv_pairs_feed_process_env_before_the_system() {
        let mut values = HashMap::new();
        values.insert("BRUNO_DOTENV_TEST".to_string(), "from .env".to_string());
        set_dotenv(values);
        let vars = Vars::new();
        assert_eq!(
            interpolate("{{process.env.BRUNO_DOTENV_TEST}}", &vars),
            "from .env"
        );
        // Leave the global table empty for the other tests.
        set_dotenv(HashMap::new());
    }
}
