//! Imports a Postman v2.1 collection into a Bruno collection on disk.
//!
//! Requests keep their name, method, URL, query parameters, headers, body
//! and basic auth. Postman scripts and pre-request flows are not imported.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::collection::{
    create_collection, create_folder, create_request, load_collection, read_request,
    save_collection_config, save_defaults, save_request,
};
use crate::model::{AuthMode, BodyKind, CollectionConfig, KeyValue, Request};

/// Imports the Postman collection at `source` into a new folder inside
/// `output_dir`. Returns the created collection root.
pub fn import_postman(source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("parsing {}", source.display()))?;
    let name = root
        .get("info")
        .and_then(|info| info.get("name"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Imported")
                .to_string()
        });
    let items = root.get("item").and_then(Value::as_array).ok_or_else(|| {
        anyhow!(
            "{}: no item array; is this a Postman v2 collection?",
            source.display()
        )
    })?;

    let target = unique_dir(output_dir, &crate::collection::sanitize_file_name(&name));
    create_collection(&target, &name)?;

    import_items(items, &target)?;

    // Collection-level variables become pre-request variables.
    let variables: Vec<KeyValue> = root
        .get("variable")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|entry| {
                    let key = entry.get("key")?.as_str()?.to_string();
                    let value = entry
                        .get("value")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    Some(KeyValue::new(key, value))
                })
                .collect()
        })
        .unwrap_or_default();
    if !variables.is_empty() {
        let collection = load_collection(&target)?;
        let mut defaults = collection.defaults.clone();
        defaults.vars_pre = variables;
        save_defaults(&target.join("collection.bru"), &defaults, true)?;
    }

    // Keep the collection name as written by Postman (create_collection
    // already sets it, but honor later changes in the file).
    let config_path = target.join("bruno.json");
    if config_path.is_file() {
        let config = CollectionConfig {
            name: name.clone(),
            ..CollectionConfig::default()
        };
        save_collection_config(&target, &config)?;
    }
    Ok(target)
}

fn import_items(items: &[Value], dir: &Path) -> Result<()> {
    for item in items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Unnamed")
            .to_string();
        if let Some(children) = item.get("item").and_then(Value::as_array) {
            let folder = create_folder(dir, &name)?;
            import_items(children, &folder)?;
            continue;
        }
        let Some(request) = item.get("request") else {
            continue;
        };
        let request = import_request(&name, request)?;
        let created = create_request(dir, &name)?;
        let mut existing = read_request(&created)?;
        existing.method = request.method;
        existing.url = request.url;
        existing.query = request.query;
        existing.path_params = request.path_params;
        existing.headers = request.headers;
        existing.body_kind = request.body_kind;
        existing.body_text = request.body_text;
        existing.body_form = request.body_form;
        existing.auth_mode = request.auth_mode;
        existing.auth_fields = request.auth_fields;
        existing.docs = request.docs;
        save_request(&created, &existing)?;
    }
    Ok(())
}

fn import_request(name: &str, request: &Value) -> Result<Request> {
    let mut out = Request::new(name, "GET");
    out.method = request
        .get("method")
        .and_then(Value::as_str)
        .map(|method| method.to_uppercase())
        .unwrap_or_else(|| "GET".to_string());

    match request.get("url") {
        Some(Value::String(raw)) => {
            out.url = raw.clone();
        }
        Some(url @ Value::Object(_)) => {
            let raw = url
                .get("raw")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let (base, _) = split_query(&raw);
            out.url = base;
            if let Some(query) = url.get("query").and_then(Value::as_array) {
                out.query = query
                    .iter()
                    .filter_map(|row| {
                        let key = row.get("key")?.as_str()?.to_string();
                        let value = row
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        let enabled = !row
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        let mut kv = KeyValue::new(key, value);
                        kv.enabled = enabled;
                        Some(kv)
                    })
                    .collect();
            }
            if let Some(variables) = url.get("variable").and_then(Value::as_array) {
                out.path_params = variables
                    .iter()
                    .filter_map(|row| {
                        let key = row
                            .get("key")?
                            .as_str()?
                            .trim_start_matches(':')
                            .to_string();
                        let value = row
                            .get("value")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        Some(KeyValue::new(key, value))
                    })
                    .collect();
            }
        }
        _ => {}
    }

    if let Some(headers) = request.get("header").and_then(Value::as_array) {
        out.headers = headers
            .iter()
            .filter_map(|row| {
                let key = row.get("key")?.as_str()?.to_string();
                let value = row
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                Some(KeyValue::new(key, value))
            })
            .collect();
    }

    if let Some(body) = request.get("body") {
        let mode = body.get("mode").and_then(Value::as_str).unwrap_or("raw");
        match mode {
            "raw" => {
                let raw = body.get("raw").and_then(Value::as_str).unwrap_or_default();
                let language = body
                    .get("options")
                    .and_then(|options| options.get("raw"))
                    .and_then(|options| options.get("language"))
                    .and_then(Value::as_str)
                    .unwrap_or("text");
                out.body_kind = if language == "json" {
                    BodyKind::Json
                } else if language == "xml" {
                    BodyKind::Xml
                } else {
                    BodyKind::Text
                };
                out.body_text = raw.to_string();
            }
            "urlencoded" => {
                out.body_kind = BodyKind::FormUrlEncoded;
                out.body_form = params_list(body.get("urlencoded"));
            }
            "formdata" => {
                out.body_kind = BodyKind::MultipartForm;
                out.body_form = params_list(body.get("formdata"));
            }
            "file" => {
                out.body_kind = BodyKind::File;
                let src = body
                    .get("file")
                    .and_then(|file| file.get("src"))
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                out.body_form = vec![KeyValue::new("file", src)];
            }
            _ => {}
        }
    }

    if let Some(auth) = request.get("auth") {
        match auth.get("type").and_then(Value::as_str) {
            Some("basic") => {
                out.auth_mode = AuthMode::Basic;
                out.set_auth_field("username", auth_field(auth, "basic", "user"));
                out.set_auth_field("password", auth_field(auth, "basic", "pass"));
            }
            Some("bearer") => {
                out.auth_mode = AuthMode::Bearer;
                out.set_auth_field("token", auth_field(auth, "bearer", "token"));
            }
            _ => {}
        }
    }

    if let Some(description) = request.get("description") {
        out.docs = match description {
            Value::String(text) => text.clone(),
            Value::Object(_) => description
                .get("content")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            _ => String::new(),
        };
    }
    Ok(out)
}

fn auth_field(auth: &Value, group: &str, key: &str) -> String {
    auth.get(group)
        .and_then(Value::as_array)
        .and_then(|list| {
            list.iter().find_map(|entry| {
                if entry.get("key").and_then(Value::as_str) == Some(key) {
                    entry
                        .get("value")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                } else {
                    None
                }
            })
        })
        .unwrap_or_default()
}

fn params_list(value: Option<&Value>) -> Vec<KeyValue> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|row| {
                    let key = row.get("key")?.as_str()?.to_string();
                    let value = row
                        .get("value")
                        .and_then(Value::as_str)
                        .or_else(|| row.get("src").and_then(Value::as_str))
                        .unwrap_or_default()
                        .to_string();
                    Some(KeyValue::new(key, value))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Splits `url?query` into the base and the query string.
fn split_query(raw: &str) -> (String, String) {
    match raw.split_once('?') {
        Some((base, query)) => (base.to_string(), query.to_string()),
        None => (raw.to_string(), String::new()),
    }
}

fn unique_dir(parent: &Path, stem: &str) -> PathBuf {
    let mut target = parent.join(stem);
    let mut index = 2;
    while target.exists() {
        target = parent.join(format!("{stem} {index}"));
        index += 1;
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn imports_a_postman_collection() {
        let source = env::temp_dir().join(format!("bruno-postman-{}.json", std::process::id()));
        let json = r##"{
          "info": { "name": "Demo API", "schema": "v2.1.0" },
          "variable": [{ "key": "host", "value": "https://example.com" }],
          "item": [
            {
              "name": "Todos",
              "item": [
                {
                  "name": "Get todo",
                  "request": {
                    "method": "GET",
                    "url": { "raw": "https://example.com/todos/1?verbose=1", "query": [{ "key": "verbose", "value": "1" }] },
                    "header": [{ "key": "Accept", "value": "application/json" }],
                    "description": "Fetches one todo"
                  }
                },
                {
                  "name": "Create todo",
                  "request": {
                    "method": "POST",
                    "url": "https://example.com/todos",
                    "body": { "mode": "raw", "raw": "{}", "options": { "raw": { "language": "json" } } },
                    "auth": { "type": "bearer", "bearer": [{ "key": "token", "value": "secret" }] }
                  }
                }
              ]
            }
          ]
        }"##;
        fs::write(&source, json).expect("write");
        let output = env::temp_dir().join(format!("bruno-postman-out-{}", std::process::id()));
        fs::create_dir_all(&output).expect("dir");
        let root = import_postman(&source, &output).expect("import");
        assert!(root.join("bruno.json").is_file());
        let folder = root.join("todos");
        assert!(folder.is_dir());
        let first = read_request(&folder.join("Get todo.bru")).expect("read");
        assert_eq!(first.method, "GET");
        assert_eq!(first.url, "https://example.com/todos/1");
        assert_eq!(first.query.len(), 1);
        assert_eq!(first.headers[0].key, "Accept");
        assert_eq!(first.docs, "Fetches one todo");
        let second = read_request(&folder.join("Create todo.bru")).expect("read");
        assert_eq!(second.body_kind, BodyKind::Json);
        assert_eq!(second.auth_mode, AuthMode::Bearer);
        assert_eq!(second.auth_field("token"), "secret");
        let collection = load_collection(&root).expect("load");
        assert_eq!(collection.config.name, "Demo API");
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }
}
