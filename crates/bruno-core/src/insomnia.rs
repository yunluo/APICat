//! Imports Insomnia exports into a Bruno collection.
//!
//! Both the v4 export (a flat `resources` list of a workspace, request
//! groups, requests and environments) and the v5 export (a nested
//! `collection` tree) are supported. As in the official importer, requests
//! keep their name, method, URL, query/path parameters, headers, body and
//! basic/bearer auth; environments are flattened with dot notation and
//! sub-environments get the base values merged in.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::Value;

use crate::collection::{
    create_folder, create_imported_collection, create_request, read_request,
    save_imported_environment, save_request,
};
use crate::model::{AuthMode, BodyKind, KeyValue, Request};
use crate::opencollection::file_annotation;

/// Imports the Insomnia export at `source` into a new folder inside
/// `output_dir`. Returns the created collection root.
pub fn import_insomnia(source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let root = parse_document(&text)
        .with_context(|| format!("parsing {}", source.display()))?;
    if is_v5(&root) {
        import_v5(&root, source, output_dir)
    } else {
        import_v4(&root, source, output_dir)
    }
}

fn parse_document(text: &str) -> Result<Value> {
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Ok(value);
    }
    serde_yaml::from_str(text).context("not valid JSON or YAML")
}

fn is_v5(root: &Value) -> bool {
    root.get("type")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind.starts_with("collection.insomnia.rest/5"))
}

fn type_of(resource: &Value) -> &str {
    resource
        .get("_type")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

fn parent_of(resource: &Value) -> Option<&str> {
    resource.get("parentId").and_then(Value::as_str)
}

fn name_of(resource: &Value) -> String {
    resource
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or("Untitled")
        .to_string()
}

fn import_v4(root: &Value, source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let resources = root
        .get("resources")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            anyhow!(
                "{}: no resources array; is this an Insomnia export?",
                source.display()
            )
        })?;
    let workspace = resources
        .iter()
        .find(|resource| type_of(resource) == "workspace")
        .ok_or_else(|| {
            anyhow!(
                "{}: no workspace resource in the Insomnia export",
                source.display()
            )
        })?;
    let name = workspace
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Imported")
                .to_string()
        });
    let target = unique_dir(output_dir, &crate::collection::sanitize_file_name(&name));
    create_imported_collection(&target, &name)?;

    let workspace_id = workspace.get("_id").and_then(Value::as_str).unwrap_or_default();
    let mut visited = HashSet::new();
    let result = (|| -> Result<()> {
        import_v4_children(resources, workspace_id, &target, &mut visited)?;
        import_v4_environments(resources, workspace_id, &target)?;
        Ok(())
    })();
    cleanup_on_error(&target, result)?;
    Ok(target)
}

fn cleanup_on_error(target: &Path, result: Result<()>) -> Result<()> {
    if result.is_err() {
        let _ = fs::remove_dir_all(target);
    }
    result
}

fn import_v4_children(
    resources: &[Value],
    parent: &str,
    dir: &Path,
    visited: &mut HashSet<String>,
) -> Result<()> {
    for folder in resources.iter().filter(|resource| {
        type_of(resource) == "request_group" && parent_of(resource) == Some(parent)
    }) {
        let folder_id = folder.get("_id").and_then(Value::as_str).unwrap_or_default();
        // Malformed exports can repeat an id or point a folder at itself.
        if !visited.insert(folder_id.to_string()) {
            continue;
        }
        let path = create_folder(dir, &name_of(folder))?;
        import_v4_children(resources, folder_id, &path, visited)?;
    }
    for resource in resources
        .iter()
        .filter(|resource| type_of(resource) == "request" && parent_of(resource) == Some(parent))
    {
        save_resource_request(dir, resource)?;
    }
    Ok(())
}

fn import_v4_environments(resources: &[Value], workspace_id: &str, root: &Path) -> Result<()> {
    let environments: Vec<&Value> = resources
        .iter()
        .filter(|resource| type_of(resource) == "environment")
        .collect();
    let base = environments
        .iter()
        .find(|environment| parent_of(environment) == Some(workspace_id))
        .copied();
    let base_vars = base.map(environment_vars).unwrap_or_default();
    let mut index = 0;
    if let Some(base) = base {
        index += 1;
        let name = match base.get("name").and_then(Value::as_str) {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => format!("Environment {index}"),
        };
        save_imported_environment(root, &name, to_rows(&base_vars), Vec::new())?;
    }
    for sub in environments
        .iter()
        .filter(|environment| parent_of(environment) != Some(workspace_id))
    {
        index += 1;
        let name = match sub.get("name").and_then(Value::as_str) {
            Some(name) if !name.trim().is_empty() => name.trim().to_string(),
            _ => format!("Environment {index}"),
        };
        let vars = merge_vars(&base_vars, &environment_vars(sub));
        save_imported_environment(root, &name, to_rows(&vars), Vec::new())?;
    }
    Ok(())
}

fn import_v5(root: &Value, source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            source
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("Imported")
                .to_string()
        });
    let nodes = root
        .get("collection")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            anyhow!(
                "{}: no collection array; is this an Insomnia v5 export?",
                source.display()
            )
        })?;
    let target = unique_dir(output_dir, &crate::collection::sanitize_file_name(&name));
    create_imported_collection(&target, &name)?;
    let result = (|| -> Result<()> {
        import_v5_nodes(nodes, &target)?;
        if let Some(environments) = root.get("environments") {
            import_v5_environments(environments, &target)?;
        }
        Ok(())
    })();
    cleanup_on_error(&target, result)?;
    Ok(target)
}

fn import_v5_nodes(nodes: &[Value], dir: &Path) -> Result<()> {
    for node in nodes {
        if let Some(children) = node.get("children").and_then(Value::as_array) {
            let path = create_folder(dir, &name_of(node))?;
            import_v5_nodes(children, &path)?;
            continue;
        }
        if node.get("url").is_some() || node.get("method").is_some() {
            save_resource_request(dir, node)?;
        }
    }
    Ok(())
}

fn import_v5_environments(environments: &Value, root: &Path) -> Result<()> {
    if !environments.is_object() {
        return Ok(());
    }
    let base_vars = environment_vars(environments);
    let mut index = 1;
    let base_name = match environments.get("name").and_then(Value::as_str) {
        Some(name) if !name.trim().is_empty() => name.trim().to_string(),
        _ => format!("Environment {index}"),
    };
    save_imported_environment(root, &base_name, to_rows(&base_vars), Vec::new())?;
    if let Some(subs) = environments
        .get("subEnvironments")
        .and_then(Value::as_array)
    {
        for sub in subs {
            index += 1;
            let name = match sub.get("name").and_then(Value::as_str) {
                Some(name) if !name.trim().is_empty() => name.trim().to_string(),
                _ => format!("Environment {index}"),
            };
            let vars = merge_vars(&base_vars, &environment_vars(sub));
            save_imported_environment(root, &name, to_rows(&vars), Vec::new())?;
        }
    }
    Ok(())
}

/// Writes one Insomnia request resource into `dir`.
fn save_resource_request(dir: &Path, resource: &Value) -> Result<()> {
    let name = name_of(resource);
    let request = resource_request(resource);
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
    existing.graphql_vars = request.graphql_vars;
    existing.auth_mode = request.auth_mode;
    existing.auth_fields = request.auth_fields;
    existing.docs = request.docs;
    save_request(&created, &existing)?;
    Ok(())
}

fn resource_request(resource: &Value) -> Request {
    let name = name_of(resource);
    let method = resource
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_uppercase();
    let mut request = Request::new(name, method);
    request.url = normalize_variables(
        resource
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    );

    if let Some(headers) = resource.get("headers").and_then(Value::as_array) {
        request.headers = headers
            .iter()
            .filter_map(|header| {
                let key = header.get("name").and_then(Value::as_str)?;
                if key.trim().is_empty() {
                    return None;
                }
                let mut row = KeyValue::new(
                    key,
                    normalize_variables(&text_value(header.get("value"))),
                );
                row.enabled = !disabled(header);
                row.description = header
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_string);
                Some(row)
            })
            .collect();
    }

    if let Some(parameters) = resource.get("parameters").and_then(Value::as_array) {
        request.query = parameters
            .iter()
            .filter_map(|parameter| {
                let key = parameter.get("name").and_then(Value::as_str)?;
                if key.trim().is_empty() {
                    return None;
                }
                let mut row = KeyValue::new(
                    key,
                    normalize_variables(&text_value(parameter.get("value"))),
                );
                row.enabled = !disabled(parameter);
                row.description = parameter
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_string);
                Some(row)
            })
            .collect();
    }

    if let Some(parameters) = resource.get("pathParameters").and_then(Value::as_array) {
        request.path_params = parameters
            .iter()
            .filter_map(|parameter| {
                let key = parameter.get("name").and_then(Value::as_str)?;
                if key.trim().is_empty() {
                    return None;
                }
                Some(KeyValue::new(
                    key,
                    normalize_variables(&text_value(parameter.get("value"))),
                ))
            })
            .collect();
    }

    if let Some(authentication) = resource.get("authentication") {
        match authentication.get("type").and_then(Value::as_str) {
            Some("basic") => {
                request.auth_mode = AuthMode::Basic;
                request.set_auth_field(
                    "username",
                    normalize_variables(&text_value(authentication.get("username"))),
                );
                request.set_auth_field(
                    "password",
                    normalize_variables(&text_value(authentication.get("password"))),
                );
            }
            Some("bearer") => {
                request.auth_mode = AuthMode::Bearer;
                request.set_auth_field(
                    "token",
                    normalize_variables(&text_value(authentication.get("token"))),
                );
            }
            _ => {}
        }
    }

    if let Some(body) = resource.get("body") {
        apply_body(&mut request, body);
    }

    if let Some(description) = resource.get("description") {
        request.docs = match description {
            Value::String(text) => text.clone(),
            other => text_value(Some(other)),
        };
    }
    request
}

fn apply_body(request: &mut Request, body: &Value) {
    let raw_mime = body.get("mimeType").and_then(Value::as_str).unwrap_or("");
    let mime = raw_mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let text = body.get("text").and_then(Value::as_str).unwrap_or("");
    if mime == "application/json" || mime.ends_with("+json") {
        request.body_kind = BodyKind::Json;
        request.body_text = normalize_variables(text);
    } else if mime == "application/x-www-form-urlencoded" {
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = body_rows(body);
    } else if mime == "multipart/form-data" {
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = body_rows(body);
    } else if mime == "text/xml" || mime == "application/xml" || mime.ends_with("+xml") {
        request.body_kind = BodyKind::Xml;
        request.body_text = normalize_variables(text);
    } else if mime == "application/graphql" {
        request.body_kind = BodyKind::Graphql;
        if let Ok(parsed) = serde_json::from_str::<Value>(text) {
            if let Some(query) = parsed.get("query").and_then(Value::as_str) {
                request.body_text = normalize_variables(query);
            }
            if let Some(variables) = parsed.get("variables") {
                request.graphql_vars = serde_json::to_string_pretty(variables).unwrap_or_default();
            }
        } else {
            request.body_text = normalize_variables(text);
        }
    } else if mime == "application/octet-stream" {
        request.body_kind = BodyKind::File;
        let mut row = KeyValue::new(
            "file",
            if text.is_empty() {
                String::new()
            } else {
                file_annotation(text, "")
            },
        );
        row.kind = Some("file".to_string());
        request.body_form = vec![row];
    } else if mime.starts_with("text/") || !text.is_empty() {
        // Text-like and unknown media types keep their body instead of
        // silently dropping it.
        request.body_kind = BodyKind::Text;
        request.body_text = normalize_variables(text);
    }
}

fn body_rows(body: &Value) -> Vec<KeyValue> {
    body.get("params")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let key = row.get("name").and_then(Value::as_str)?;
                    if key.trim().is_empty() {
                        return None;
                    }
                    let is_file = row.get("type").and_then(Value::as_str) == Some("file")
                        || row.get("fileName").is_some();
                    let content_type = row
                        .get("contentType")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let raw = row
                        .get("value")
                        .and_then(Value::as_str)
                        .or_else(|| row.get("fileName").and_then(Value::as_str))
                        .unwrap_or_default();
                    let mut entry = if is_file {
                        KeyValue::new(
                            key,
                            if raw.is_empty() {
                                String::new()
                            } else {
                                file_annotation(raw, content_type)
                            },
                        )
                    } else {
                        KeyValue::new(key, normalize_variables(raw))
                    };
                    if is_file {
                        entry.kind = Some("file".to_string());
                        if !content_type.is_empty() {
                            entry.content_type = Some(content_type.to_string());
                        }
                    }
                    entry.enabled = !disabled(row);
                    entry.description = row
                        .get("description")
                        .and_then(Value::as_str)
                        .filter(|text| !text.trim().is_empty())
                        .map(str::to_string);
                    Some(entry)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn disabled(row: &Value) -> bool {
    row.get("disabled").and_then(Value::as_bool).unwrap_or(false)
}

fn text_value(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// Insomnia writes variables as `{{ _.name }}`; Bruno resolves `{{name}}`.
fn normalize_variables(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        out.push_str(&rest[..start]);
        out.push_str("{{");
        let inner = after[..end].replace("_.", "");
        out.extend(inner.chars().filter(|character| !character.is_whitespace()));
        out.push_str("}}");
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
}

/// Flattens an Insomnia environment `data` object into `path=value` pairs,
/// using dot notation for nested objects and `[i]` for array entries.
fn environment_vars(environment: &Value) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(data) = environment.get("data") {
        flatten(data, "", &mut out);
    }
    out
}

fn flatten(value: &Value, prefix: &str, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten(child, &path, out);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                let path = format!("{prefix}[{index}]");
                flatten(child, &path, out);
            }
        }
        Value::Null => {
            if !prefix.is_empty() {
                out.push((prefix.to_string(), "null".to_string()));
            }
        }
        Value::String(text) => {
            if !prefix.is_empty() {
                out.push((prefix.to_string(), text.clone()));
            }
        }
        other => {
            if !prefix.is_empty() {
                out.push((prefix.to_string(), other.to_string()));
            }
        }
    }
}

fn merge_vars(base: &[(String, String)], overrides: &[(String, String)]) -> Vec<(String, String)> {
    let mut merged = base.to_vec();
    for (key, value) in overrides {
        if let Some(existing) = merged.iter_mut().find(|(name, _)| name == key) {
            existing.1 = value.clone();
        } else {
            merged.push((key.clone(), value.clone()));
        }
    }
    merged
}

fn to_rows(vars: &[(String, String)]) -> Vec<KeyValue> {
    vars.iter()
        .map(|(key, value)| KeyValue::new(key, value))
        .collect()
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

    const V4: &str = r##"{
      "_type": "export",
      "resources": [
        { "_id": "wrk_1", "_type": "workspace", "name": "Insomnia Demo" },
        { "_id": "fld_1", "_type": "request_group", "parentId": "wrk_1", "name": "Todos" },
        {
          "_id": "req_1", "_type": "request", "parentId": "fld_1", "name": "Create todo",
          "method": "POST", "url": "{{ _.host }}/todos",
          "headers": [{ "name": "Accept", "value": "application/json" }],
          "parameters": [{ "name": "verbose", "value": "1" }],
          "pathParameters": [{ "name": "id", "value": "7" }],
          "authentication": { "type": "bearer", "token": "{{ _.token }}" },
          "body": {
            "mimeType": "application/vnd.api+json",
            "text": "{\"title\": \"{{ _.title }}\"}"
          }
        },
        {
          "_id": "req_2", "_type": "request", "parentId": "fld_1", "name": "Upload",
          "method": "POST", "url": "{{ _.host }}/upload",
          "body": {
            "mimeType": "multipart/form-data",
            "params": [
              { "name": "avatar", "type": "file", "fileName": "/tmp/a.png", "contentType": "image/png" },
              { "name": "note", "value": "hi" }
            ]
          }
        },
        {
          "_id": "env_base", "_type": "environment", "parentId": "wrk_1", "name": "Base",
          "data": { "host": "https://example.com", "nested": { "key": "base" } }
        },
        {
          "_id": "env_dev", "_type": "environment", "parentId": "env_base", "name": "Dev",
          "data": { "token": "secret", "nested": { "key": "dev" } }
        }
      ]
    }"##;

    #[test]
    fn imports_an_insomnia_v4_export() {
        let source = env::temp_dir().join(format!("bruno-insomnia-{}.json", std::process::id()));
        fs::write(&source, V4).expect("write");
        let output = env::temp_dir().join(format!("bruno-insomnia-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_insomnia(&source, &output).expect("import");
        let collection = crate::collection::load_collection(&root).expect("load");
        assert_eq!(collection.name(), "Insomnia Demo");
        let folder = root.join("Todos");
        let request =
            read_request(&folder.join("Create todo.yml")).expect("request");
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "{{host}}/todos");
        assert_eq!(request.query[0].key, "verbose");
        assert_eq!(request.path_params[0].value, "7");
        assert_eq!(request.auth_mode, AuthMode::Bearer);
        assert_eq!(request.auth_field("token"), "{{token}}");
        assert_eq!(request.body_kind, BodyKind::Json);
        assert!(request.body_text.contains("{{title}}"));
        let upload = read_request(&folder.join("Upload.yml")).expect("upload");
        assert_eq!(upload.body_kind, BodyKind::MultipartForm);
        assert_eq!(upload.body_form[1].key, "note");
        assert_eq!(upload.body_form[1].value, "hi");
        assert_eq!(upload.body_form[0].kind.as_deref(), Some("file"));
        assert!(upload.body_form[0].value.contains("@file(/tmp/a.png)"));
        assert_eq!(
            upload.body_form[0].content_type.as_deref(),
            Some("image/png")
        );

        let base = collection
            .environments
            .iter()
            .find(|environment| environment.name == "Base")
            .expect("base environment");
        assert!(base
            .vars
            .iter()
            .any(|row| row.key == "nested.key" && row.value == "base"));
        let dev = collection
            .environments
            .iter()
            .find(|environment| environment.name == "Dev")
            .expect("dev environment");
        assert!(dev
            .vars
            .iter()
            .any(|row| row.key == "host" && row.value == "https://example.com"));
        assert!(dev
            .vars
            .iter()
            .any(|row| row.key == "nested.key" && row.value == "dev"));
        assert!(dev
            .vars
            .iter()
            .any(|row| row.key == "token" && row.value == "secret"));
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn imports_an_insomnia_v5_export() {
        let source = env::temp_dir().join(format!("bruno-insomnia5-{}.json", std::process::id()));
        let yaml = r##"
type: collection.insomnia.rest/5.0
name: Insomnia Five
collection:
  - name: Folder1
    children:
      - name: Ping
        url: https://example.com/ping
        method: GET
        parameters:
          - name: date
            value: "2026-01-02"
  - name: Root request
    url: "{{ _.base_url }}/health"
    method: HEAD
environments:
  name: Base
  data:
    base_url: https://example.com
  subEnvironments:
    - name: Dev
      data:
        token: abc
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("bruno-insomnia5-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_insomnia(&source, &output).expect("import");
        let collection = crate::collection::load_collection(&root).expect("load");
        assert_eq!(collection.name(), "Insomnia Five");
        let ping = read_request(&root.join("Folder1").join("Ping.yml")).expect("ping");
        assert_eq!(ping.query[0].value, "2026-01-02");
        let root_request = read_request(&root.join("Root request.yml")).expect("root");
        assert_eq!(root_request.method, "HEAD");
        assert_eq!(root_request.url, "{{base_url}}/health");
        assert!(collection
            .environments
            .iter()
            .any(|environment| environment.name == "Base"));
        let dev = collection
            .environments
            .iter()
            .find(|environment| environment.name == "Dev")
            .expect("dev");
        assert!(dev
            .vars
            .iter()
            .any(|row| row.key == "base_url" && row.value == "https://example.com"));
        assert!(dev.vars.iter().any(|row| row.key == "token"));
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }
}
