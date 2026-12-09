//! Imports an OpenAPI 3 (or Swagger 2 JSON) document into a Bruno collection.
//!
//! Each operation becomes a request: `servers[0].url` provides the host
//! variable, path/query/header parameters fill their tables, JSON request
//! bodies get a generated example, and operations are grouped by their first
//! tag.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};

use crate::collection::{
    create_collection, create_folder, create_request, read_request, save_request,
};
use crate::model::{KeyValue, Request};

/// Imports the OpenAPI document at `source` into a new folder inside
/// `output_dir`. Returns the created collection root.
pub fn import_openapi(source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let root: Value =
        parse_document(&text).with_context(|| format!("parsing {}", source.display()))?;
    let title = root
        .get("info")
        .and_then(|info| info.get("title"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| {
            source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Imported")
                .to_string()
        });
    let host = root
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(|server| server.get("url"))
        .and_then(Value::as_str)
        .unwrap_or("/")
        .trim_end_matches('/')
        .to_string();
    let paths = root
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            anyhow!(
                "{}: no paths object; is this an OpenAPI document?",
                source.display()
            )
        })?;

    let target = unique_dir(output_dir, &crate::collection::sanitize_file_name(&title));
    create_collection(&target, &title)?;

    // Host variable used by every request URL.
    let collection = crate::collection::load_collection(&target)?;
    let mut defaults = collection.defaults.clone();
    defaults.vars_pre.push(KeyValue::new("host", host.clone()));
    crate::collection::save_defaults(&target.join("collection.bru"), &defaults, true)?;

    let mut made_folders: Vec<(String, PathBuf)> = Vec::new();
    let mut count = 0usize;
    for (path, item) in paths {
        let path_params: Vec<KeyValue> = item
            .get("parameters")
            .and_then(Value::as_array)
            .map(|list| path_params(list))
            .unwrap_or_default();
        for (method, operation) in item.as_object().into_iter().flatten() {
            let Some(method) = normalize_method(method) else {
                continue;
            };
            let summary = operation
                .get("summary")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let name = if summary.is_empty() {
                operation
                    .get("operationId")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{} {}", method, path))
            } else {
                summary.clone()
            };
            let docs = read_docs(operation);
            let tag = operation
                .get("tags")
                .and_then(Value::as_array)
                .and_then(|tags| tags.first())
                .and_then(Value::as_str)
                .map(str::to_string);
            let dir = match &tag {
                Some(tag) => {
                    let found = made_folders
                        .iter()
                        .find(|(existing, _)| existing == tag)
                        .map(|(_, path)| path.clone());
                    match found {
                        Some(path) => path,
                        None => {
                            let folder = create_folder(&target, tag)?;
                            made_folders.push((tag.clone(), folder.clone()));
                            folder
                        }
                    }
                }
                None => target.clone(),
            };
            let created = create_request(&dir, &name)?;
            let mut request = read_request(&created)?;
            request.method = method.to_string();
            request.url = format!("{{{{host}}}}{}", templated_path(path));
            request.path_params = path_params.clone();
            apply_parameters(operation, &mut request);
            apply_request_body(operation, &mut request);
            if !docs.is_empty() {
                request.docs = docs;
            }
            save_request(&created, &request)?;
            count += 1;
        }
    }
    if count == 0 {
        return Err(anyhow!("{}: no operations found", source.display()));
    }
    Ok(target)
}

/// Accepts strict JSON as well as YAML (many specs ship as YAML).
fn parse_document(text: &str) -> Result<Value> {
    if let Ok(value) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) {
        return Ok(value);
    }
    let yaml: Value = serde_yaml::from_str(text).context("not valid JSON or YAML")?;
    Ok(yaml)
}

fn normalize_method(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "get" => Some("GET"),
        "post" => Some("POST"),
        "put" => Some("PUT"),
        "patch" => Some("PATCH"),
        "delete" => Some("DELETE"),
        "head" => Some("HEAD"),
        "options" => Some("OPTIONS"),
        "trace" => Some("TRACE"),
        _ => None,
    }
}

/// `/todos/{id}` becomes `/todos/:id`, as Bruno path parameters expect.
fn templated_path(path: &str) -> String {
    if !path.contains('{') {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(current) = chars.next() {
        if current == '{' {
            let mut name = String::new();
            for next in chars.by_ref() {
                if next == '}' {
                    break;
                }
                name.push(next);
            }
            out.push(':');
            out.push_str(&name);
        } else {
            out.push(current);
        }
    }
    out
}

fn path_params(list: &[Value]) -> Vec<KeyValue> {
    list.iter()
        .filter(|parameter| parameter.get("in").and_then(Value::as_str) == Some("path"))
        .filter_map(|parameter| {
            let name = parameter.get("name")?.as_str()?.to_string();
            Some(KeyValue::new(name, String::new()))
        })
        .collect()
}

fn apply_parameters(operation: &Value, request: &mut Request) {
    let Some(list) = operation.get("parameters").and_then(Value::as_array) else {
        return;
    };
    for parameter in list {
        let Some(name) = parameter.get("name").and_then(Value::as_str) else {
            continue;
        };
        let location = parameter.get("in").and_then(Value::as_str);
        let value = parameter
            .get("example")
            .or_else(|| {
                parameter
                    .get("schema")
                    .and_then(|schema| schema.get("example"))
            })
            .and_then(value_text)
            .unwrap_or_default();
        match location {
            Some("query") => request.query.push(KeyValue::new(name, value)),
            Some("header") => request.headers.push(KeyValue::new(name, value)),
            Some("path") if !request.path_params.iter().any(|row| row.key == name) => {
                request.path_params.push(KeyValue::new(name, String::new()));
            }
            _ => {}
        }
    }
}

fn apply_request_body(operation: &Value, request: &mut Request) {
    let Some(body) = operation.get("requestBody") else {
        return;
    };
    let Some(content) = body.get("content").and_then(Value::as_object) else {
        return;
    };
    if let Some((media_type, spec)) = content.iter().next() {
        let schema = spec.get("schema");
        match media_type.as_str() {
            "application/json" => {
                request.body_kind = crate::model::BodyKind::Json;
                request.body_text = example_from_schema(schema);
            }
            "application/x-www-form-urlencoded" => {
                request.body_kind = crate::model::BodyKind::FormUrlEncoded;
                request.body_text = String::new();
                if let Some(properties) = schema
                    .and_then(|schema| schema.get("properties"))
                    .and_then(Value::as_object)
                {
                    for (name, property) in properties {
                        request.body_form.push(KeyValue::new(
                            name.clone(),
                            property
                                .get("example")
                                .and_then(value_text)
                                .unwrap_or_default(),
                        ));
                    }
                }
            }
            _ => {}
        }
    }
}

fn read_docs(operation: &Value) -> String {
    let summary = operation
        .get("summary")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let description = operation
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if description.is_empty() {
        return summary.to_string();
    }
    if summary.is_empty() {
        return description.to_string();
    }
    format!("{summary}\n\n{description}")
}

fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

/// Builds a small JSON example from a schema, recursing one level deep.
fn example_from_schema(schema: Option<&Value>) -> String {
    let Some(schema) = schema else {
        return "{}".to_string();
    };
    if let Some(example) = schema.get("example") {
        return serde_json::to_string_pretty(example).unwrap_or_else(|_| "{}".to_string());
    }
    let built = match schema.get("type").and_then(Value::as_str) {
        Some("object") => {
            let mut object = json!({});
            if let Some(map) = schema.get("properties").and_then(Value::as_object) {
                for (name, property) in map {
                    let value = match property.get("type").and_then(Value::as_str) {
                        Some("integer") | Some("number") => json!(0),
                        Some("boolean") => json!(false),
                        Some("array") => json!([]),
                        Some("string") => json!(property
                            .get("example")
                            .cloned()
                            .unwrap_or_else(|| json!("string"))),
                        _ => json!(null),
                    };
                    object[name] = value;
                }
            }
            object
        }
        Some("array") => json!([]),
        Some("integer") | Some("number") => json!(0),
        Some("boolean") => json!(false),
        _ => json!({}),
    };
    serde_json::to_string_pretty(&built).unwrap_or_else(|_| "{}".to_string())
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
    fn imports_an_openapi_document() {
        let source = env::temp_dir().join(format!("bruno-openapi-{}.yaml", std::process::id()));
        let yaml = r##"
openapi: 3.0.3
info:
  title: Todos API
servers:
  - url: https://api.example.com
paths:
  /todos:
    get:
      summary: List todos
      tags: [todos]
      parameters:
        - name: limit
          in: query
          schema:
            type: integer
            example: 10
    post:
      operationId: createTodo
      tags: [todos]
      requestBody:
        content:
          application/json:
            schema:
              type: object
              properties:
                title:
                  type: string
                  example: buy milk
                done:
                  type: boolean
  /todos/{id}:
    get:
      summary: Get one todo
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
        - name: X-Trace
          in: header
          schema:
            type: string
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("bruno-openapi-out-{}", std::process::id()));
        fs::create_dir_all(&output).expect("dir");
        let root = import_openapi(&source, &output).expect("import");
        let collection = crate::collection::load_collection(&root).expect("load");
        assert_eq!(collection.config.name, "Todos API");
        let host = collection
            .defaults
            .vars_pre
            .iter()
            .find(|row| row.key == "host")
            .expect("host var");
        assert_eq!(host.value, "https://api.example.com");
        let todos = root.join("todos");
        let list = read_request(&todos.join("List todos.bru")).expect("list");
        assert_eq!(list.url, "{{host}}/todos");
        assert_eq!(list.query[0].value, "10");
        let create = read_request(&todos.join("createTodo.bru")).expect("create");
        assert!(create.body_text.contains("buy milk"));
        let one = read_request(&root.join("Get one todo.bru")).expect("one");
        assert_eq!(one.url, "{{host}}/todos/:id");
        assert!(one.path_params.iter().any(|row| row.key == "id"));
        assert!(one.headers.iter().any(|row| row.key == "X-Trace"));
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }
}
