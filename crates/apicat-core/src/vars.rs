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

/// The `{{?name}}` prompt variables of a text, in order of first appearance
/// and deduplicated. As in the official app the name may contain inner
/// spaces, but may not start or end with one and may not contain braces;
/// `{{? name}}` with a space after the marker is not a prompt variable.
pub fn extract_prompt_variables(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in brace_tokens(text) {
        let Some(name) = token.strip_prefix('?') else {
            continue;
        };
        if is_prompt_name(name) && !out.iter().any(|seen| seen == name) {
            out.push(name.to_string());
        }
    }
    out
}

fn is_prompt_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['{', '}', ' ', '\t'])
        && !name.ends_with(['{', '}', ' ', '\t'])
        && !name.contains(['{', '}'])
}

/// The `{{name}}` references of a text, first appearance first and
/// deduplicated. Prompt (`?`) and dynamic (`$`) variables are left out: the
/// prompts are asked per send and the `$` ones resolve at runtime.
pub fn extract_references(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in brace_tokens(text) {
        if token.starts_with(['?', '$']) {
            continue;
        }
        let name = token.trim();
        if name.is_empty() || name.contains("{{") {
            continue;
        }
        if !out.iter().any(|seen| seen == name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The texts between `{{` and `}}` markers, left to right. An unterminated
/// marker yields nothing; nested braces read greedily, as in interpolation.
fn brace_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                tokens.push(&after[..end]);
                rest = &after[end + 2..];
            }
            None => break,
        }
    }
    tokens
}

/// The prompt variables a request asks for when it is sent: the URL, the
/// tables, the body, the auth fields and the variable values are scanned,
/// as in the official app's send path.
pub fn prompt_variables_of_request(request: &crate::model::Request) -> Vec<String> {
    let mut texts: Vec<&str> = vec![
        request.url.as_str(),
        request.body_text.as_str(),
    ];
    for rows in [
        &request.query,
        &request.path_params,
        &request.headers,
        &request.body_form,
        &request.auth_fields,
        &request.vars_pre,
        &request.vars_post,
        &request.asserts,
    ] {
        for row in rows {
            texts.push(row.key.as_str());
            texts.push(row.value.as_str());
        }
    }
    let mut out: Vec<String> = Vec::new();
    for text in texts {
        for name in extract_prompt_variables(text) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// Replaces {{name}} placeholders until no known variable remains, leaving unknown ones intact.
pub fn interpolate(input: &str, vars: &Vars) -> String {
    interpolate_at(input, vars, 0)
}

fn interpolate_at(input: &str, vars: &Vars, depth: usize) -> String {
    if depth >= 10 || !input.contains("{{") {
        return input.to_string();
    }
    let mut current = input.to_string();
    for _ in 0..10 {
        let Some(next) = interpolate_once(&current, vars, depth) else {
            return current;
        };
        if next == current {
            return current;
        }
        current = next;
    }
    current
}

fn interpolate_once(input: &str, vars: &Vars, depth: usize) -> Option<String> {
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
        match vars.resolve_one(name) {
            Some(value) => {
                // A cycle such as a = "{{b}}", b = "{{a}}" would recurse
                // forever; stop at the same depth budget the passes use.
                if depth + 1 < 10 {
                    out.push_str(&interpolate_at(&value, vars, depth + 1));
                } else {
                    out.push_str(&value);
                }
                replaced = true;
            }
            None => {
                out.push_str("{{");
                out.push_str(name);
                out.push_str("}}");
            }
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
            serde_json::Value::Array(items) => {
                // Negative indices count from the end, as in the official
                // lodash-style access.
                let index = match part.parse::<i64>() {
                    Ok(index) if index < 0 => {
                        let index = items.len() as i64 + index;
                        if index < 0 {
                            None
                        } else {
                            Some(index as usize)
                        }
                    }
                    Ok(index) => Some(index as usize),
                    Err(_) => None,
                }?;
                items.get(index)?
            }
            _ => return None,
        };
    }
    Some(current)
}

/// Splits a lookup path into segments, so `items[0].id`, `a["b.c"]` and
/// `items[-1]` resolve like the official lodash-style paths.
pub fn split_json_path(path: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut current = String::new();
    let mut chars = path.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '.' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
            }
            '[' => {
                if !current.is_empty() {
                    segments.push(std::mem::take(&mut current));
                }
                let mut bracket = String::new();
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                    bracket.push(inner);
                }
                let key = bracket.trim().trim_matches('"').trim_matches('\'');
                if !key.is_empty() {
                    segments.push(key.to_string());
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        segments.push(current);
    }
    segments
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
        values.insert("APICAT_DOTENV_TEST".to_string(), "from .env".to_string());
        set_dotenv(values);
        let vars = Vars::new();
        assert_eq!(
            interpolate("{{process.env.APICAT_DOTENV_TEST}}", &vars),
            "from .env"
        );
        // Leave the global table empty for the other tests.
        set_dotenv(HashMap::new());
    }

    #[test]
    fn extracts_prompt_variables_deduplicated() {
        let text = "{{?token}}/x/{{?user name}}?t={{?token}}";
        assert_eq!(
            extract_prompt_variables(text),
            vec!["token".to_string(), "user name".to_string()]
        );
        // A space after the marker or inside braces is not a prompt variable.
        assert!(extract_prompt_variables("{{? token}}").is_empty());
        assert!(extract_prompt_variables("{{?}}").is_empty());
        assert_eq!(extract_references(text), Vec::<String>::new());
    }

    #[test]
    fn extracts_references_without_prompts_and_dynamics() {
        let text = "{{host}}/{{?ask}}/{{$timestamp}}/{{ base }}";
        assert_eq!(
            extract_references(text),
            vec!["host".to_string(), "base".to_string()]
        );
    }

    #[test]
    fn finds_the_prompts_a_request_asks_for() {
        use crate::model::{KeyValue, Request};
        let mut request = Request::new("r", "GET");
        request.url = "{{base}}/{{?path}}".to_string();
        request.query.push(KeyValue::new("t", "{{?token}}"));
        request.query.push(KeyValue::new("plain", "1"));
        assert_eq!(
            prompt_variables_of_request(&request),
            vec!["path".to_string(), "token".to_string()]
        );
    }
}
