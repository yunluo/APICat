//! Imports an OpenAPI 3 (or Swagger 2 JSON) document into a Bruno collection.
//!
//! Each operation becomes a request: `servers[0].url` provides the host
//! variable, path/query/header parameters fill their tables, JSON request
//! bodies get a generated example, and operations are grouped by their first
//! tag.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Map, Value};

use crate::body::file_annotation;
use crate::collection::{
    create_folder, create_imported_collection, create_request, read_request, save_request,
};
use crate::model::{
    AuthMode, BodyKind, Collection, Item, ItemKind, KeyValue, Request, RequestExample,
};
use crate::opencollection::split_file_annotation;

/// Imports the OpenAPI document at `source` into a new folder inside
/// `output_dir`. Returns the created collection root.
pub fn import_openapi(source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let fallback = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("Imported")
        .to_string();
    import_openapi_text(&text, &fallback, output_dir)
        .with_context(|| format!("importing {}", source.display()))
}

/// Imports an OpenAPI 3 or Swagger 2 document held in memory, from a file or
/// fetched from a URL. `source_name` labels parse errors and names the
/// collection when the document has no `info.title`.
pub fn import_openapi_text(text: &str, source_name: &str, output_dir: &Path) -> Result<PathBuf> {
    let root: Value =
        parse_document(text).with_context(|| format!("parsing {source_name}"))?;
    let title = root
        .get("info")
        .and_then(|info| info.get("title"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| source_name.to_string());
    let host = spec_base_url(&root);
    let has_host = !host.is_empty() && host != "/";
    let paths = root
        .get("paths")
        .and_then(Value::as_object)
        .ok_or_else(|| anyhow!("{source_name}: no paths object; is this an OpenAPI document?"))?;

    let target = unique_dir(output_dir, &crate::collection::sanitize_file_name(&title));
    create_imported_collection(&target, &title)?;

    // Host variable used by every request URL.
    let collection = crate::collection::load_collection(&target)?;
    let mut defaults = collection.defaults.clone();
    if has_host {
        defaults.vars_pre.push(KeyValue::new("host", host.clone()));
    }
    if let Some(variables) = root
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(|server| server.get("variables"))
        .and_then(Value::as_object)
    {
        for (name, value) in variables {
            if let Some(default) = value.get("default").and_then(Value::as_str) {
                if !default.is_empty() {
                    defaults.vars_pre.push(KeyValue::new(name, default));
                }
            }
        }
    }
    crate::collection::save_defaults(&crate::collection::collection_file(&target), &defaults, true)?;

    let result = (|| -> Result<()> {
        let mut made_folders: Vec<(String, PathBuf)> = Vec::new();
        let mut count = 0usize;
        for (path, item) in paths {
            let item = resolve_ref(&root, item);
            let path_params: Vec<KeyValue> = item
                .get("parameters")
                .and_then(Value::as_array)
                .map(|list| path_params(&root, list))
                .unwrap_or_default();
            for (method, operation) in item.as_object().into_iter().flatten() {
                let Some(method) = normalize_method(method) else {
                    continue;
                };
                let operation = resolve_ref(&root, operation);
                // A request that shared a method and path was exported under a
                // path of its own so a reader of the specification sees it;
                // it comes back through the vendor variants of the first one.
                if operation.get("x-apicat-variant-of").is_some() {
                    continue;
                }
                create_imported_operation(
                    &target,
                    &mut made_folders,
                    item,
                    path,
                    &path_params,
                    method,
                    operation,
                    &root,
                    has_host,
                )?;
                count += 1;
                // Requests that shared a method and path were exported as
                // vendor variants; import each as its own request.
                if let Some(variants) = operation.get("x-apicat-variants").and_then(Value::as_array)
                {
                    for variant in variants {
                        create_imported_operation(
                            &target,
                            &mut made_folders,
                            item,
                            path,
                            &path_params,
                            method,
                            variant,
                            &root,
                            has_host,
                        )?;
                        count += 1;
                    }
                }
            }
        }
        if count == 0 {
            return Err(anyhow!("{source_name}: no operations found"));
        }
        Ok(())
    })();
    if result.is_err() {
        // Do not leave an empty half-imported collection behind.
        let _ = fs::remove_dir_all(&target);
    }
    result?;
    Ok(target)
}

#[allow(clippy::too_many_arguments)]
fn create_imported_operation(
    target: &Path,
    made_folders: &mut Vec<(String, PathBuf)>,
    path_item: &Value,
    path: &str,
    path_params: &[KeyValue],
    method: &str,
    operation: &Value,
    root: &Value,
    use_host: bool,
) -> Result<()> {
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
                    let folder = create_folder(target, tag)?;
                    made_folders.push((tag.clone(), folder.clone()));
                    folder
                }
            }
        }
        None => target.to_path_buf(),
    };
    let created = create_request(&dir, &name)?;
    let mut request = read_request(&created)?;
    request.method = method.to_string();
    let operation_server = operation
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first());
    let suffix = templated_path(path);
    if let Some(server) = operation_server
        .and_then(|server| server.get("url"))
        .and_then(Value::as_str)
    {
        request.url = format!(
            "{}{}",
            server_url_to_path_params(server.trim_end_matches('/')),
            suffix
        );
        if let Some(variables) = operation_server
            .and_then(|server| server.get("variables"))
            .and_then(Value::as_object)
        {
            for (name, value) in variables {
                if let Some(default) = value.get("default").and_then(Value::as_str) {
                    if !default.is_empty() {
                        request.vars_pre.push(KeyValue::new(name, default));
                    }
                }
            }
        }
    } else if use_host {
        request.url = format!("{{{{host}}}}{suffix}");
    } else {
        request.url = suffix;
    }
    request.path_params = path_params.to_vec();
    // Path-level parameters apply to every operation below the path;
    // operation-level entries with the same name and location win.
    apply_path_level_parameters(root, path_item, operation, &mut request);
    apply_request_body(root, operation, &mut request);
    apply_swagger_body(root, path_item, operation, &mut request);
    apply_security(root, operation, &mut request);
    if !docs.is_empty() {
        request.docs = docs;
    }
    save_request(&created, &request)?;
    Ok(())
}

/// The collection's base URL: `servers[0].url` for OpenAPI 3, or
/// `schemes[0]://host/basePath` for a Swagger 2 document.
fn spec_base_url(root: &Value) -> String {
    if let Some(url) = root
        .get("servers")
        .and_then(Value::as_array)
        .and_then(|servers| servers.first())
        .and_then(|server| server.get("url"))
        .and_then(Value::as_str)
    {
        return server_url_to_path_params(url.trim_end_matches('/'));
    }
    if let Some(host) = root.get("host").and_then(Value::as_str) {
        let scheme = root
            .get("schemes")
            .and_then(Value::as_array)
            .and_then(|schemes| schemes.first())
            .and_then(Value::as_str)
            .unwrap_or("https");
        let base_path = root
            .get("basePath")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim_end_matches('/');
        return format!("{scheme}://{host}{base_path}");
    }
    "/".to_string()
}

/// Converts an OpenAPI server template (`https://{env}.example.com`) to the
/// app's `{{env}}` variable syntax; existing `{{var}}` markers are kept.
fn server_url_to_path_params(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    let mut rest = url;
    while let Some(start) = rest.find('{') {
        if rest[start..].starts_with("{{") {
            out.push_str(&rest[..start + 2]);
            rest = &rest[start + 2..];
            continue;
        }
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            break;
        };
        out.push_str(&rest[..start]);
        let name = after[..end].trim();
        if name.is_empty() {
            out.push_str("{}");
        } else {
            out.push_str("{{");
            out.push_str(name);
            out.push_str("}}");
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Applies the first operation security requirement (Basic, Bearer or API
/// key). Values are not part of a spec, so the auth fields start empty.
fn apply_security(root: &Value, operation: &Value, request: &mut Request) {
    let Some(schemes) = root
        .get("components")
        .and_then(|components| components.get("securitySchemes"))
    else {
        return;
    };
    let Some(requirement) = operation
        .get("security")
        .and_then(Value::as_array)
        .and_then(|security| security.first())
        .and_then(Value::as_object)
    else {
        return;
    };
    let Some((name, _)) = requirement.iter().next() else {
        return;
    };
    let Some(scheme) = schemes.get(name.as_str()) else {
        return;
    };
    let scheme = resolve_ref(root, scheme);
    match scheme.get("type").and_then(Value::as_str) {
        Some("http") => match scheme.get("scheme").and_then(Value::as_str) {
            Some("basic") => {
                request.auth_mode = AuthMode::Basic;
                request.set_auth_field("username", "");
                request.set_auth_field("password", "");
            }
            Some("bearer") => {
                request.auth_mode = AuthMode::Bearer;
                request.set_auth_field("token", "");
            }
            _ => {}
        },
        Some("apiKey") => {
            request.auth_mode = AuthMode::ApiKey;
            request.set_auth_field(
                "key",
                scheme
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("X-API-Key"),
            );
            request.set_auth_field("value", "");
            request.set_auth_field(
                "placement",
                if scheme.get("in").and_then(Value::as_str) == Some("query") {
                    "queryparams"
                } else {
                    "header"
                },
            );
        }
        _ => {}
    }
}

/// Downloads an OpenAPI/Swagger document for Import from URL.
pub fn fetch_document(url: &str) -> Result<String> {
    let client = reqwest::blocking::Client::builder()
        .tls_danger_accept_invalid_certs(true)
        .tls_danger_accept_invalid_hostnames(true)
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .context("creating the HTTP client")?;
    let response = client
        .get(url)
        .header(
            reqwest::header::ACCEPT,
            "application/yaml, application/json, text/yaml, text/plain, */*",
        )
        .header(
            reqwest::header::USER_AGENT,
            concat!("APICat/", env!("CARGO_PKG_VERSION")),
        )
        .send()
        .with_context(|| format!("fetching {url}"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(anyhow!("the server responded with {}", status.as_u16()));
    }
    response.text().context("reading the response body")
}

/// Follows local `#/...` references so components and parameters can be
/// shared the way real specs write them. Cycles are bounded.
fn resolve_ref<'a>(root: &'a Value, value: &'a Value) -> &'a Value {
    let mut current = value;
    for _ in 0..16 {
        let Some(reference) = current.get("$ref").and_then(Value::as_str) else {
            return current;
        };
        let Some(target) = resolve_pointer(root, reference) else {
            return current;
        };
        current = target;
    }
    current
}

fn resolve_pointer<'a>(root: &'a Value, reference: &str) -> Option<&'a Value> {
    let pointer = reference.strip_prefix("#/")?;
    let mut current = root;
    for token in pointer.split('/') {
        let token = token.replace("~1", "/").replace("~0", "~");
        current = match token.parse::<usize>() {
            Ok(index) => current.get(index)?,
            Err(_) => current.get(&token)?,
        };
    }
    Some(current)
}

/// Accepts strict JSON as well as YAML (many specs ship as YAML).
fn parse_document(text: &str) -> Result<Value> {
    let text = text.trim_start_matches('\u{feff}');
    if let Ok(value) = serde_json::from_str::<Value>(text) {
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

fn path_params(root: &Value, list: &[Value]) -> Vec<KeyValue> {
    list.iter()
        .map(|parameter| resolve_ref(root, parameter))
        .filter(|parameter| parameter.get("in").and_then(Value::as_str) == Some("path"))
        .filter_map(|parameter| {
            let name = parameter.get("name")?.as_str()?.to_string();
            Some(KeyValue::new(name, String::new()))
        })
        .collect()
}

fn apply_parameters(root: &Value, operation: &Value, request: &mut Request) {
    let Some(list) = operation.get("parameters").and_then(Value::as_array) else {
        return;
    };
    for parameter in list {
        apply_parameter(root, parameter, request);
    }
}

/// Applies the path item's parameters, skipping entries the operation
/// overrides with the same name and location.
fn apply_path_level_parameters(
    root: &Value,
    path_item: &Value,
    operation: &Value,
    request: &mut Request,
) {
    let overridden: HashSet<(String, String)> = operation
        .get("parameters")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|parameter| resolve_ref(root, parameter))
                .filter_map(|parameter| {
                    let name = parameter.get("name")?.as_str()?.to_string();
                    let location = parameter
                        .get("in")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    Some((name, location))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(list) = path_item.get("parameters").and_then(Value::as_array) {
        for parameter in list {
            let parameter = resolve_ref(root, parameter);
            let name = parameter.get("name").and_then(Value::as_str).unwrap_or("");
            let location = parameter.get("in").and_then(Value::as_str).unwrap_or("");
            if overridden.contains(&(name.to_string(), location.to_string())) {
                continue;
            }
            apply_parameter(root, parameter, request);
        }
    }
    apply_parameters(root, operation, request);
}

fn apply_parameter(root: &Value, parameter: &Value, request: &mut Request) {
    let parameter = resolve_ref(root, parameter);
    let Some(name) = parameter.get("name").and_then(Value::as_str) else {
        return;
    };
    let location = parameter.get("in").and_then(Value::as_str);
    let schema = parameter
        .get("schema")
        .map(|schema| resolve_ref(root, schema));
    let value = parameter
        .get("example")
        .or_else(|| parameter.get("default"))
        .or_else(|| schema.and_then(|schema| schema.get("example")))
        .and_then(value_text)
        .unwrap_or_default();
    match location {
        Some("query") => {
            if !request.query.iter().any(|row| row.key == name) {
                let mut row = KeyValue::new(name, value);
                row.enabled = parameter
                    .get("x-apicat-disabled")
                    .and_then(Value::as_bool)
                    != Some(true);
                request.query.push(row);
            }
        }
        Some("header") => {
            if !request.headers.iter().any(|row| row.key == name) {
                let mut row = KeyValue::new(name, value);
                row.enabled = parameter
                    .get("x-apicat-disabled")
                    .and_then(Value::as_bool)
                    != Some(true);
                request.headers.push(row);
            }
        }
        Some("path") => {
            if let Some(row) = request.path_params.iter_mut().find(|row| row.key == name) {
                if row.value.is_empty() {
                    row.value = value;
                }
            } else {
                request.path_params.push(KeyValue::new(name, value));
            }
        }
        _ => {}
    }
}

/// Applies Swagger 2 request bodies (`in: body` and `in: formData`
/// parameters), which predate `requestBody`.
fn apply_swagger_body(root: &Value, item: &Value, operation: &Value, request: &mut Request) {
    if operation.get("requestBody").is_some() {
        return;
    }
    let mut parameters: Vec<&Value> = Vec::new();
    for source in [item, operation] {
        let Some(list) = source.get("parameters").and_then(Value::as_array) else {
            continue;
        };
        for parameter in list {
            let parameter = resolve_ref(root, parameter);
            let name = parameter.get("name").and_then(Value::as_str).unwrap_or("");
            let location = parameter.get("in").and_then(Value::as_str).unwrap_or("");
            parameters.retain(|existing| {
                !(existing.get("name").and_then(Value::as_str).unwrap_or("") == name
                    && existing.get("in").and_then(Value::as_str).unwrap_or("") == location)
            });
            parameters.push(parameter);
        }
    }
    if let Some(body) = parameters
        .iter()
        .find(|parameter| parameter.get("in").and_then(Value::as_str) == Some("body"))
    {
        request.body_kind = BodyKind::Json;
        let schema = body
            .get("schema")
            .map(|schema| resolve_ref(root, schema));
        request.body_text = example_from_schema(schema);
        return;
    }
    let form: Vec<&Value> = parameters
        .iter()
        .filter(|parameter| parameter.get("in").and_then(Value::as_str) == Some("formData"))
        .copied()
        .collect();
    if form.is_empty() {
        return;
    }
    let multipart = form
        .iter()
        .any(|parameter| parameter.get("type").and_then(Value::as_str) == Some("file"));
    request.body_kind = if multipart {
        BodyKind::MultipartForm
    } else {
        BodyKind::FormUrlEncoded
    };
    request.body_form = form
        .iter()
        .filter_map(|parameter| {
            let name = parameter.get("name").and_then(Value::as_str)?;
            let schema = parameter
                .get("schema")
                .map(|schema| resolve_ref(root, schema));
            let value = parameter
                .get("example")
                .or_else(|| parameter.get("default"))
                .or_else(|| schema.and_then(|schema| schema.get("example")))
                .and_then(value_text)
                .unwrap_or_default();
            Some(KeyValue::new(name, value))
        })
        .collect();
}

fn apply_request_body(root: &Value, operation: &Value, request: &mut Request) {
    let Some(body) = operation.get("requestBody") else {
        return;
    };
    let body = resolve_ref(root, body);
    let Some(content) = body.get("content").and_then(Value::as_object) else {
        return;
    };
    let Some((media_type, spec)) = content.iter().next() else {
        return;
    };
    let spec = resolve_ref(root, spec);
    let base = media_type
        .split(';')
        .next()
        .unwrap_or(media_type)
        .trim()
        .to_ascii_lowercase();
    let schema = spec
        .get("schema")
        .map(|schema| resolve_ref(root, schema));
    if base == "application/json" || base.ends_with("+json") {
        request.body_kind = BodyKind::Json;
        request.body_text =
            example_text(spec, schema).unwrap_or_else(|| example_from_schema(schema));
    } else if base == "application/xml" || base == "text/xml" || base.ends_with("+xml") {
        request.body_kind = BodyKind::Xml;
        request.body_text =
            example_text(spec, schema).unwrap_or_else(|| example_from_schema(schema));
    } else if base == "application/x-www-form-urlencoded" {
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = form_body_rows(root, schema, false);
    } else if base == "multipart/form-data" {
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = form_body_rows(root, schema, true);
    } else if base == "application/octet-stream" {
        request.body_kind = BodyKind::File;
        let path = example_text(spec, schema).unwrap_or_default();
        let mut row = KeyValue::new(
            "file",
            if path.is_empty() {
                String::new()
            } else {
                file_annotation(&path, "")
            },
        );
        row.kind = Some("file".to_string());
        request.body_form = vec![row];
    } else if base.starts_with("text/") {
        request.body_kind = BodyKind::Text;
        request.body_text =
            example_text(spec, schema).unwrap_or_else(|| example_from_schema(schema));
    } else if let Some(text) = example_text(spec, schema) {
        // Unknown media type: keep the example instead of dropping the body.
        request.body_kind = BodyKind::Text;
        request.body_text = text;
    }
}

/// The media-type example, then the schema example, rendered as text.
fn example_text(spec: &Value, schema: Option<&Value>) -> Option<String> {
    spec.get("example")
        .or_else(|| {
            spec.get("examples")
                .and_then(Value::as_object)
                .and_then(|examples| examples.values().next())
                .and_then(|example| example.get("value"))
        })
        .or_else(|| schema.and_then(|schema| schema.get("example")))
        .map(|value| match value {
            Value::String(text) => text.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        })
}

fn form_body_rows(root: &Value, schema: Option<&Value>, multipart: bool) -> Vec<KeyValue> {
    let Some(properties) = schema
        .and_then(|schema| schema.get("properties"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    properties
        .iter()
        .map(|(name, property)| {
            let property = resolve_ref(root, property);
            let is_file = multipart
                && property.get("format").and_then(Value::as_str) == Some("binary");
            let raw = property
                .get("example")
                .or_else(|| property.get("default"))
                .and_then(value_text)
                .unwrap_or_default();
            let content_type = property
                .get("contentMediaType")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut row = if is_file {
                let mut row = KeyValue::new(
                    name,
                    if raw.is_empty() {
                        String::new()
                    } else {
                        file_annotation(&raw, content_type)
                    },
                );
                row.kind = Some("file".to_string());
                row
            } else {
                KeyValue::new(name, raw)
            };
            if !content_type.is_empty() {
                row.content_type = Some(content_type.to_string());
            }
            row
        })
        .collect()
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

/// Exports a collection as an OpenAPI 3 YAML document. Requests become
/// operations grouped by their path; the first folder above a request becomes
/// its tag. Query/path/header rows, bodies and supported auth are carried over,
/// and saved examples become the responses.
pub fn export_openapi(collection: &Collection) -> String {
    serde_yaml::to_string(&export_openapi_value(collection)).unwrap_or_default()
}

/// The same export as the JSON document, for callers that embed it rather
/// than ship it as YAML — the Swagger-format HTML export builds on this.
pub fn export_openapi_value(collection: &Collection) -> Value {
    let variables: HashMap<String, String> = collection
        .defaults
        .vars_pre
        .iter()
        .filter(|row| row.enabled && !row.key.trim().is_empty())
        .map(|row| (row.key.clone(), row.value.clone()))
        .collect();
    let mut paths: Map<String, Value> = Map::new();
    let mut servers: Vec<Value> = Vec::new();
    let mut schemes: Map<String, Value> = Map::new();
    let mut used_ids: HashSet<String> = HashSet::new();
    export_openapi_items(
        &collection.items,
        None,
        &variables,
        &mut paths,
        &mut servers,
        &mut schemes,
        &mut used_ids,
    );

    let mut doc = Map::new();
    doc.insert("openapi".to_string(), json!("3.0.0"));
    let mut info = Map::new();
    info.insert("title".to_string(), json!(collection.name()));
    info.insert("version".to_string(), json!("1.0.0"));
    if !collection.defaults.docs.trim().is_empty() {
        info.insert("description".to_string(), json!(collection.defaults.docs));
    }
    doc.insert("info".to_string(), Value::Object(info));
    doc.insert("paths".to_string(), Value::Object(paths));
    if !servers.is_empty() {
        doc.insert("servers".to_string(), Value::Array(servers));
    }
    if !schemes.is_empty() {
        let mut components = Map::new();
        components.insert("securitySchemes".to_string(), Value::Object(schemes));
        doc.insert("components".to_string(), Value::Object(components));
    }
    Value::Object(doc)
}

#[allow(clippy::too_many_arguments)]
fn export_openapi_items(
    items: &[Item],
    tag: Option<&str>,
    variables: &HashMap<String, String>,
    paths: &mut Map<String, Value>,
    servers: &mut Vec<Value>,
    schemes: &mut Map<String, Value>,
    used_ids: &mut HashSet<String>,
) {
    for item in items {
        if item.name.starts_with('.') {
            continue;
        }
        if item.kind == ItemKind::Folder {
            let folder_tag = tag.or(Some(item.name.as_str()));
            export_openapi_items(
                &item.children,
                folder_tag,
                variables,
                paths,
                servers,
                schemes,
                used_ids,
            );
            continue;
        }
        let Some(request) = &item.request else {
            continue;
        };
        // OpenAPI describes HTTP operations only; a WebSocket request has no
        // path or method to export.
        if request.is_websocket() {
            continue;
        }
        let (server, raw_path) = split_request_url(&request.url, variables);
        let mut operation_server = None;
        if let Some(server) = server {
            let entry = server_entry(&server);
            if !servers
                .iter()
                .any(|existing| existing.get("url") == entry.get("url"))
            {
                servers.push(entry.clone());
            }
            // Operations on a non-primary host get their own server entry so
            // a multi-host collection survives the round trip.
            if servers.first().and_then(|first| first.get("url")) != entry.get("url") {
                operation_server = Some(entry);
            }
        }
        let path_only = raw_path
            .split(['?', '#'])
            .next()
            .unwrap_or("/")
            .to_string();
        let (path, placeholders) = openapi_path(&path_only);
        let method = request.method.trim().to_ascii_lowercase();
        if method.is_empty() {
            continue;
        }
        let mut operation = export_operation(
            item,
            request,
            tag,
            &placeholders,
            &raw_path,
            schemes,
            used_ids,
        );
        if let Some(server) = operation_server {
            if let Value::Object(map) = &mut operation {
                map.insert("servers".to_string(), Value::Array(vec![server]));
            }
        }
        let path_item = paths.entry(path.clone()).or_insert_with(|| json!({}));
        let mut variant_path = None;
        if let Value::Object(map) = path_item {
            if let Some(existing) = map.get_mut(method.as_str()) {
                // OpenAPI allows one operation per path and method, so a
                // request that shares both with an earlier one gets a path of
                // its own; the vendor extension keeps the pair together for
                // the round trip back into Bruno.
                let mut variants = existing
                    .get("x-apicat-variants")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                variants.push(operation.clone());
                if let Value::Object(existing) = existing {
                    existing.insert(
                        "x-apicat-variants".to_string(),
                        Value::Array(variants),
                    );
                }
                let mut index = 2;
                loop {
                    let candidate = format!("{path}-{index}");
                    if !paths.contains_key(&candidate) {
                        variant_path = Some(candidate);
                        break;
                    }
                    index += 1;
                }
            } else {
                map.insert(method.clone(), operation.clone());
            }
        }
        if let Some(variant_path) = variant_path {
            // The variant leaves the way the first request took, so a reader
            // of the specification sees both. The marker tells the importer
            // that this path repeats a vendor variant.
            let mut variant = operation;
            if let Value::Object(map) = &mut variant {
                map.insert("x-apicat-variant-of".to_string(), json!(path));
            }
            paths.insert(variant_path, json!({ method: variant }));
        }
    }
}

fn export_operation(
    item: &Item,
    request: &Request,
    tag: Option<&str>,
    placeholders: &[String],
    raw_path: &str,
    schemes: &mut Map<String, Value>,
    used_ids: &mut HashSet<String>,
) -> Value {
    let mut operation = Map::new();
    operation.insert(
        "summary".to_string(),
        json!(if item.name.trim().is_empty() {
            request.name.as_str()
        } else {
            item.name.as_str()
        }),
    );
    operation.insert(
        "operationId".to_string(),
        json!(unique_operation_id(&item.name, used_ids)),
    );
    if !request.docs.trim().is_empty() {
        operation.insert("description".to_string(), json!(request.docs));
    }
    if let Some(tag) = tag.filter(|tag| !tag.trim().is_empty()) {
        operation.insert("tags".to_string(), json!([tag]));
    }
    let parameters = export_parameters(request, placeholders, raw_path);
    if !parameters.is_empty() {
        operation.insert("parameters".to_string(), Value::Array(parameters));
    }
    if let Some(body) = export_request_body(request) {
        operation.insert("requestBody".to_string(), body);
    }
    operation.insert("responses".to_string(), export_responses(request));
    if let Some(security) = export_security(request, schemes) {
        operation.insert("security".to_string(), security);
    }
    Value::Object(operation)
}

/// A row's OpenAPI type, inferred from its value: `true`/`false` read as a
/// boolean, integral text as an integer, other numbers as a number, and
/// everything else (including empty) as a string. The model keeps no per-row
/// type, so this one rule feeds both the spec's `schema.type` and the Type
/// column of the Markdown exports.
pub fn inferred_type(value: &str) -> &'static str {
    let value = value.trim();
    if value == "true" || value == "false" {
        return "boolean";
    }
    if value.parse::<i64>().is_ok() {
        return "integer";
    }
    if value.parse::<f64>().is_ok() {
        return "number";
    }
    "string"
}

fn export_parameters(
    request: &Request,
    placeholders: &[String],
    raw_path: &str,
) -> Vec<Value> {    let mut out = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut push =
        |location: &str,
         name: &str,
         value: &str,
         required: bool,
         enabled: bool,
         description: Option<&str>| {
            if name.trim().is_empty() || !seen.insert((location.to_string(), name.to_string())) {
                return;
            }
            let mut entry = json!({
                "name": name,
                "in": location,
                "required": required,
                // The model keeps no per-row type, so Swagger UI's type column
                // reads the same inference the Markdown export's Type column
                // shows.
                "schema": { "type": inferred_type(value) }
            });
            if !value.is_empty() {
                entry["example"] = json!(value);
            }
            if !enabled {
                // `required` is about the API contract; keep the row's enabled
                // state in a vendor extension so disabled rows round-trip.
                entry["x-apicat-disabled"] = json!(true);
            }
            if let Some(description) = description.filter(|text| !text.trim().is_empty()) {
                entry["description"] = json!(description);
            }
            out.push(entry);
        };
    for row in &request.query {
        push(
            "query",
            &row.key,
            &row.value,
            false,
            row.enabled,
            row.description.as_deref(),
        );
    }
    let known_query: HashSet<&str> = request.query.iter().map(|row| row.key.as_str()).collect();
    for (name, value) in url_query_params(raw_path) {
        if !known_query.contains(name.as_str()) {
            push("query", &name, &value, false, true, None);
        }
    }
    for row in &request.headers {
        push(
            "header",
            &row.key,
            &row.value,
            false,
            row.enabled,
            row.description.as_deref(),
        );
    }
    for row in &request.path_params {
        push(
            "path",
            &row.key,
            &row.value,
            true,
            true,
            row.description.as_deref(),
        );
    }
    for placeholder in placeholders {
        push("path", placeholder, "", true, true, None);
    }
    out
}

fn export_request_body(request: &Request) -> Option<Value> {
    let string_body = |content_type: &str| {
        Some(json!({
            "content": {
                (content_type): {
                    "schema": { "type": "string" },
                    "example": request.body_text
                }
            }
        }))
    };
    match request.body_kind {
        BodyKind::None => None,
        BodyKind::Json => {
            let schema = match serde_json::from_str::<Value>(&request.body_text) {
                Ok(value) => {
                    let mut schema = schema_of(&value);
                    schema["example"] = value;
                    schema
                }
                Err(_) => json!({ "type": "string" }),
            };
            Some(json!({
                "content": {
                    "application/json": { "schema": schema }
                }
            }))
        }
        BodyKind::Xml => string_body("application/xml"),
        BodyKind::Text | BodyKind::Sparql => string_body("text/plain"),
        BodyKind::FormUrlEncoded => Some(json!({
            "content": {
                "application/x-www-form-urlencoded": {
                    "schema": form_schema(request, false)
                }
            }
        })),
        BodyKind::MultipartForm => Some(json!({
            "content": {
                "multipart/form-data": {
                    "schema": form_schema(request, true)
                }
            }
        })),
        BodyKind::File => {
            let (path, _) = request
                .body_form
                .first()
                .map(|row| split_file_annotation(&row.value))
                .unwrap_or_default();
            let mut media = json!({
                "schema": { "type": "string", "format": "binary" }
            });
            if !path.trim().is_empty() {
                media["example"] = json!(path);
            }
            Some(json!({
                "content": { "application/octet-stream": media }
            }))
        }
    }
}

fn form_schema(request: &Request, multipart: bool) -> Value {
    let mut properties = Map::new();
    for row in &request.body_form {
        if row.key.trim().is_empty() {
            continue;
        }
        let is_file = multipart && row.kind.as_deref() == Some("file");
        let mut property = json!({ "type": "string" });
        if is_file {
            property["format"] = json!("binary");
        }
        let (path, annotated_type) = split_file_annotation(&row.value);
        let example = if is_file {
            path
        } else {
            row.value.clone()
        };
        if !example.trim().is_empty() {
            property["example"] = json!(example);
        }
        let content_type = row
            .content_type
            .clone()
            .filter(|value| !value.is_empty())
            .or_else(|| (!annotated_type.is_empty()).then_some(annotated_type));
        if let Some(content_type) = content_type {
            property["contentMediaType"] = json!(content_type);
        }
        if let Some(description) = row
            .description
            .as_deref()
            .filter(|text| !text.trim().is_empty())
        {
            property["description"] = json!(description);
        }
        properties.insert(row.key.clone(), property);
    }
    json!({ "type": "object", "properties": properties })
}

/// The saved examples as the operation's responses: one response per status
/// code, and several examples sharing a status land in that response's
/// media-type `examples` map, which Swagger UI renders as a dropdown. A
/// media type with a single example keeps the plain `example` form.
fn export_responses(request: &Request) -> Value {
    let mut grouped: BTreeMap<u16, Vec<&RequestExample>> = BTreeMap::new();
    for example in &request.examples {
        let status = if (100..600).contains(&example.response.status) {
            example.response.status
        } else {
            200
        };
        grouped.entry(status).or_default().push(example);
    }
    if grouped.is_empty() {
        let mut responses = Map::new();
        responses.insert(
            "200".to_string(),
            json!({ "description": "Successful response" }),
        );
        return Value::Object(responses);
    }
    let mut responses = Map::new();
    for (status, examples) in grouped {
        let description = examples
            .iter()
            .map(|example| example.response.status_text.trim())
            .find(|text| !text.is_empty())
            .unwrap_or("Successful response");
        let mut media_by_type: BTreeMap<&str, Vec<&&RequestExample>> = BTreeMap::new();
        for example in &examples {
            if example.response.body.trim().is_empty() {
                continue;
            }
            let content_type = example
                .response
                .headers
                .iter()
                .find(|row| row.key.eq_ignore_ascii_case("content-type"))
                .and_then(|row| row.value.split(';').next())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .unwrap_or("application/json");
            media_by_type.entry(content_type).or_default().push(example);
        }
        let mut response = Map::new();
        response.insert("description".to_string(), json!(description));
        if !media_by_type.is_empty() {
            let mut content = Map::new();
            for (content_type, group) in media_by_type {
                let mut media = Map::new();
                if group.len() == 1 {
                    media.insert("example".to_string(), example_body(group[0]));
                } else {
                    let mut named = Map::new();
                    for (index, example) in group.iter().enumerate() {
                        let name = example.name.trim();
                        let name = if name.is_empty() {
                            format!("example {}", index + 1)
                        } else {
                            name.to_string()
                        };
                        named.insert(name, json!({ "value": example_body(example) }));
                    }
                    media.insert("examples".to_string(), Value::Object(named));
                }
                content.insert(content_type.to_string(), Value::Object(media));
            }
            response.insert("content".to_string(), Value::Object(content));
        }
        responses.insert(status.to_string(), Value::Object(response));
    }
    Value::Object(responses)
}

/// One example's response body as the spec value: parsed JSON keeps its
/// shape, everything else travels as a string.
fn example_body(example: &RequestExample) -> Value {
    serde_json::from_str::<Value>(&example.response.body)
        .unwrap_or_else(|_| Value::String(example.response.body.clone()))
}

fn export_security(request: &Request, schemes: &mut Map<String, Value>) -> Option<Value> {
    let (name, scheme) = match request.auth_mode {
        AuthMode::Basic => (
            "basicAuth".to_string(),
            json!({ "type": "http", "scheme": "basic" }),
        ),
        AuthMode::Bearer => (
            "bearerAuth".to_string(),
            json!({ "type": "http", "scheme": "bearer" }),
        ),
        AuthMode::ApiKey => {
            let key = request.auth_field("key");
            let key = if key.trim().is_empty() {
                "X-API-Key".to_string()
            } else {
                key
            };
            let location = if matches!(
                request.auth_field("placement").as_str(),
                "query" | "queryparams"
            ) {
                "query"
            } else {
                "header"
            };
            // Different API keys or locations need separate schemes.
            let name = format!("apiKeyAuth_{}_{}", sanitize_component(&key), location);
            (
                name,
                json!({ "type": "apiKey", "name": key, "in": location }),
            )
        }
        _ => return None,
    };
    let base_name = name.clone();
    let mut name = name;
    let mut index = 2;
    while let Some(existing) = schemes.get(&name) {
        if *existing == scheme {
            break;
        }
        name = format!("{base_name}_{index}");
        index += 1;
    }
    schemes.entry(name.clone()).or_insert(scheme);
    let mut requirement = Map::new();
    requirement.insert(name, json!([]));
    Some(json!([Value::Object(requirement)]))
}

fn sanitize_component(value: &str) -> String {
    let cleaned: String = value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('_');
    if cleaned.is_empty() {
        "apiKey".to_string()
    } else {
        cleaned.to_string()
    }
}

fn unique_operation_id(name: &str, used: &mut HashSet<String>) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect();
    let base = cleaned.trim_matches('_').to_ascii_lowercase();
    let base = if base.is_empty() {
        "request".to_string()
    } else {
        base
    };
    let mut id = base.clone();
    let mut index = 2;
    while !used.insert(id.clone()) {
        id = format!("{base}_{index}");
        index += 1;
    }
    id
}

/// Builds a server entry, turning `{{name}}` host placeholders into OpenAPI
/// server variables.
fn server_entry(url: &str) -> Value {
    let mut converted = String::with_capacity(url.len());
    let mut variables = Map::new();
    let mut rest = url;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        converted.push_str(&rest[..start]);
        let name = after[..end].trim();
        if name.is_empty() {
            converted.push_str("{{}}");
        } else {
            converted.push('{');
            converted.push_str(name);
            converted.push('}');
            variables.insert(name.to_string(), json!({ "default": "" }));
        }
        rest = &after[end + 2..];
    }
    converted.push_str(rest);
    let mut entry = Map::new();
    entry.insert("url".to_string(), json!(converted));
    if !variables.is_empty() {
        entry.insert("variables".to_string(), Value::Object(variables));
    }
    Value::Object(entry)
}

/// Splits a request URL into a base URL (when one is known) and a path,
/// resolving `{{var}}` prefixes through the collection variables.
fn split_request_url(
    url: &str,
    variables: &HashMap<String, String>,
) -> (Option<String>, String) {
    let url = url.trim();
    if let Some(rest) = url.strip_prefix("{{") {
        if let Some(end) = rest.find("}}") {
            let name = rest[..end].trim();
            let suffix = &rest[end + 2..];
            let path = if suffix.is_empty() {
                "/".to_string()
            } else if suffix.starts_with('/') {
                suffix.to_string()
            } else {
                format!("/{suffix}")
            };
            let server = match variables.get(name) {
                Some(base) => base.trim_end_matches('/').to_string(),
                // An unresolved host variable becomes a server template.
                None => format!("{{{{{name}}}}}"),
            };
            return (Some(server), path);
        }
    }
    if let Some(separator) = url.find("://") {
        let after = &url[separator + 3..];
        let end = after
            .find(['/', '?', '#'])
            .unwrap_or(after.len());
        let origin = format!("{}{}", &url[..separator + 3], &after[..end]);
        let rest = &after[end..];
        let path = if rest.is_empty() {
            "/".to_string()
        } else if rest.starts_with(['/', '?', '#']) {
            rest.to_string()
        } else {
            format!("/{rest}")
        };
        return (Some(origin), path);
    }
    (None, url.to_string())
}

/// Turns a Bruno path into an OpenAPI template: `:id` segments and
/// `{{name}}` placeholders become `{name}`. Returns the template plus every
/// parameter name it contains.
fn openapi_path(path: &str) -> (String, Vec<String>) {
    let mut expanded = String::with_capacity(path.len());
    let mut names: Vec<String> = Vec::new();
    let mut rest = path;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            break;
        };
        expanded.push_str(&rest[..start]);
        let name = after[..end].trim();
        if !name.is_empty() {
            expanded.push('{');
            expanded.push_str(name);
            expanded.push('}');
            names.push(name.to_string());
        }
        rest = &after[end + 2..];
    }
    expanded.push_str(rest);
    if !expanded.is_empty() && !expanded.starts_with('/') {
        expanded.insert(0, '/');
    }

    let mut segments = Vec::new();
    for segment in expanded.split('/') {
        if let Some(name) = segment.strip_prefix(':') {
            if !name.is_empty() && !name.contains(['{', '}']) {
                segments.push(format!("{{{name}}}"));
                names.push(name.to_string());
                continue;
            }
        }
        segments.push(segment.to_string());
    }
    let mut template = segments.join("/");
    if template.is_empty() {
        template = "/".to_string();
    }

    let mut offset = 0;
    while let Some(relative) = template[offset..].find('{') {
        let start = offset + relative;
        let Some(relative_end) = template[start + 1..].find('}') else {
            break;
        };
        let end = start + 1 + relative_end;
        let name = template[start + 1..end].trim();
        if !name.is_empty() && !name.contains('{') && !names.iter().any(|existing| existing == name)
        {
            names.push(name.to_string());
        }
        offset = end + 1;
    }
    (template, names)
}

fn url_query_params(url: &str) -> Vec<(String, String)> {
    let Some((_, query)) = url.split_once('?') else {
        return Vec::new();
    };
    let query = query.split('#').next().unwrap_or(query);
    query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            (percent_decode(key), percent_decode(value))
        })
        .collect()
}

fn percent_decode(text: &str) -> String {
    // In a query string `+` stands for a space.
    let text = text.replace('+', " ");
    percent_encoding::percent_decode_str(&text)
        .decode_utf8_lossy()
        .to_string()
}

fn schema_of(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut properties = Map::new();
            for (key, child) in map {
                properties.insert(key.clone(), schema_of(child));
            }
            json!({ "type": "object", "properties": properties })
        }
        Value::Array(items) => json!({
            "type": "array",
            "items": items
                .first()
                .map(schema_of)
                .unwrap_or_else(|| json!({ "type": "string" }))
        }),
        Value::String(_) => json!({ "type": "string" }),
        Value::Bool(_) => json!({ "type": "boolean" }),
        Value::Number(number) => {
            if number.is_i64() || number.is_u64() {
                json!({ "type": "integer" })
            } else {
                json!({ "type": "number" })
            }
        }
        Value::Null => json!({ "type": "string", "nullable": true }),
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
    fn imports_an_openapi_document() {
        let source = env::temp_dir().join(format!("apicat-openapi-{}.yaml", std::process::id()));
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
        let output = env::temp_dir().join(format!("apicat-openapi-out-{}", std::process::id()));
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
        let list = read_request(&todos.join("List todos.yml")).expect("list");
        assert_eq!(list.url, "{{host}}/todos");
        assert_eq!(list.query[0].value, "10");
        let create = read_request(&todos.join("createTodo.yml")).expect("create");
        assert!(create.body_text.contains("buy milk"));
        let one = read_request(&root.join("Get one todo.yml")).expect("one");
        assert_eq!(one.url, "{{host}}/todos/:id");
        assert!(one.path_params.iter().any(|row| row.key == "id"));
        assert!(one.headers.iter().any(|row| row.key == "X-Trace"));
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn imports_a_swagger_2_document() {
        let source = env::temp_dir().join(format!("apicat-swagger-{}.yaml", std::process::id()));
        let yaml = r##"
swagger: "2.0"
info:
  title: Legacy API
host: legacy.example.com
basePath: /v1
schemes: [https]
paths:
  /pets:
    post:
      summary: Add pet
      tags: [pets]
      parameters:
        - name: pet
          in: body
          schema:
            type: object
            properties:
              name:
                type: string
                example: Rex
        - name: limit
          in: query
          type: integer
          default: 5
        - name: X-Trace
          in: header
          type: string
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("apicat-swagger-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_openapi(&source, &output).expect("import");
        let collection = crate::collection::load_collection(&root).expect("load");
        let host = collection
            .defaults
            .vars_pre
            .iter()
            .find(|row| row.key == "host")
            .expect("host var");
        assert_eq!(host.value, "https://legacy.example.com/v1");
        let request = read_request(&root.join("pets").join("Add pet.yml")).expect("request");
        assert_eq!(request.url, "{{host}}/pets");
        assert_eq!(request.query[0].value, "5");
        assert!(request.headers.iter().any(|row| row.key == "X-Trace"));
        assert!(request.body_text.contains("Rex"));
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn operation_parameters_override_path_level_ones() {
        let source = env::temp_dir().join(format!("apicat-openapi-params-{}.yaml", std::process::id()));
        let yaml = r##"
openapi: 3.0.3
info:
  title: Params API
servers:
  - url: https://example.com
paths:
  /things/{id}:
    parameters:
      - name: id
        in: path
        required: true
        example: path-id
      - name: X-Trace
        in: header
        example: from-path
    get:
      summary: Get thing
      parameters:
        - name: X-Trace
          in: header
          example: from-operation
      responses: {}
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("apicat-openapi-params-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_openapi(&source, &output).expect("import");
        let request = read_request(&root.join("Get thing.yml")).expect("request");
        assert_eq!(
            request
                .path_params
                .iter()
                .find(|row| row.key == "id")
                .expect("path id")
                .value,
            "path-id"
        );
        let trace: Vec<&KeyValue> = request
            .headers
            .iter()
            .filter(|row| row.key == "X-Trace")
            .collect();
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].value, "from-operation");
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn resolves_local_component_references() {
        let source = env::temp_dir().join(format!("apicat-openapi-ref-{}.yaml", std::process::id()));
        let yaml = r##"
openapi: 3.0.3
info:
  title: Ref API
servers:
  - url: https://example.com
paths:
  /todos:
    post:
      summary: Create todo
      parameters:
        - $ref: '#/components/parameters/Limit'
      requestBody:
        $ref: '#/components/requestBodies/CreateTodo'
      security:
        - BearerAuth: []
      responses: {}
components:
  parameters:
    Limit:
      name: limit
      in: query
      example: 10
  requestBodies:
    CreateTodo:
      content:
        application/json:
          schema:
            $ref: '#/components/schemas/Todo'
  schemas:
    Todo:
      type: object
      properties:
        title:
          type: string
          example: buy milk
  securitySchemes:
    BearerAuth:
      type: http
      scheme: bearer
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("apicat-openapi-ref-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_openapi(&source, &output).expect("import");
        let request = read_request(&root.join("Create todo.yml")).expect("request");
        assert_eq!(request.query[0].key, "limit");
        assert_eq!(request.query[0].value, "10");
        assert!(request.body_text.contains("buy milk"));
        assert_eq!(request.auth_mode, AuthMode::Bearer);
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn round_trips_bodies_and_auth_through_openapi() {
        let root = env::temp_dir().join(format!("apicat-openapi-bodies-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        create_imported_collection(&root, "Round Trip").expect("collection");

        let mut xml = read_request(&create_request(&root, "Xml").expect("create")).expect("read");
        xml.url = "https://example.com/xml".to_string();
        xml.body_kind = BodyKind::Xml;
        xml.body_text = "<root/>".to_string();
        xml.auth_mode = AuthMode::Basic;
        xml.set_auth_field("username", "user");
        let mut disabled_header = KeyValue::new("X-Skip", "1");
        disabled_header.enabled = false;
        xml.headers.push(disabled_header);
        save_request(&root.join("Xml.yml"), &xml).expect("save");

        let mut text =
            read_request(&create_request(&root, "Text").expect("create")).expect("read");
        text.url = "https://example.com/text".to_string();
        text.body_kind = BodyKind::Text;
        text.body_text = "hello".to_string();
        text.auth_mode = AuthMode::Bearer;
        text.set_auth_field("token", "token");
        save_request(&root.join("Text.yml"), &text).expect("save");

        let mut form =
            read_request(&create_request(&root, "Form").expect("create")).expect("read");
        form.url = "https://example.com/form".to_string();
        form.body_kind = BodyKind::FormUrlEncoded;
        form.body_form = vec![KeyValue::new("a", "1"), KeyValue::new("b", "2")];
        form.auth_mode = AuthMode::ApiKey;
        form.set_auth_field("key", "X-Key");
        form.set_auth_field("value", "secret");
        form.set_auth_field("placement", "queryparams");
        save_request(&root.join("Form.yml"), &form).expect("save");

        let mut multipart =
            read_request(&create_request(&root, "Multipart").expect("create")).expect("read");
        multipart.url = "https://example.com/multipart".to_string();
        multipart.body_kind = BodyKind::MultipartForm;
        let mut upload = KeyValue::new("avatar", "@file(/tmp/a.png) @contentType(image/png)");
        upload.kind = Some("file".to_string());
        upload.content_type = Some("image/png".to_string());
        multipart.body_form = vec![KeyValue::new("note", "hi"), upload];
        save_request(&root.join("Multipart.yml"), &multipart).expect("save");

        let mut file =
            read_request(&create_request(&root, "File").expect("create")).expect("read");
        file.url = "https://example.com/file".to_string();
        file.body_kind = BodyKind::File;
        let mut file_row = KeyValue::new("file", "@file(/tmp/data.bin)");
        file_row.kind = Some("file".to_string());
        file.body_form = vec![file_row];
        save_request(&root.join("File.yml"), &file).expect("save");

        let collection = crate::collection::load_collection(&root).expect("load");
        let document = export_openapi(&collection);
        let output = env::temp_dir().join(format!("apicat-openapi-bodies-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let imported_root =
            import_openapi_text(&document, "Round Trip", &output).expect("reimport");
        let imported = crate::collection::load_collection(&imported_root).expect("load");
        let find = |name: &str| {
            imported
                .items
                .iter()
                .find(|item| item.name == name)
                .and_then(|item| item.request.as_ref())
                .expect("request")
        };

        let xml = find("Xml");
        assert_eq!(xml.body_kind, BodyKind::Xml);
        assert_eq!(xml.body_text, "<root/>");
        assert_eq!(xml.auth_mode, AuthMode::Basic);
        assert!(xml
            .headers
            .iter()
            .any(|row| row.key == "X-Skip" && !row.enabled));
        let text = find("Text");
        assert_eq!(text.body_kind, BodyKind::Text);
        assert_eq!(text.body_text, "hello");
        assert_eq!(text.auth_mode, AuthMode::Bearer);
        let form = find("Form");
        assert_eq!(form.body_kind, BodyKind::FormUrlEncoded);
        assert_eq!(form.body_form[0].value, "1");
        assert_eq!(form.auth_mode, AuthMode::ApiKey);
        assert_eq!(form.auth_field("key"), "X-Key");
        assert_eq!(form.auth_field("placement"), "queryparams");
        let multipart = find("Multipart");
        assert_eq!(multipart.body_kind, BodyKind::MultipartForm);
        assert_eq!(multipart.body_form[0].value, "hi");
        assert_eq!(multipart.body_form[1].kind.as_deref(), Some("file"));
        assert!(multipart.body_form[1].value.contains("@file(/tmp/a.png)"));
        assert_eq!(
            multipart.body_form[1].content_type.as_deref(),
            Some("image/png")
        );
        let file = find("File");
        assert_eq!(file.body_kind, BodyKind::File);
        assert!(file.body_form[0].value.contains("@file(/tmp/data.bin)"));

        fs::remove_dir_all(&root).ok();
        fs::remove_dir_all(&output).ok();
    }

    #[test]
    fn round_trips_multiple_hosts_and_duplicate_operations() {
        let root = env::temp_dir().join(format!("apicat-openapi-hosts-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        create_imported_collection(&root, "Hosts").expect("collection");
        for (name, url) in [
            ("First", "https://one.example.com/items?limit=1"),
            ("Second", "https://two.example.com/items?limit=2"),
            ("Third", "https://two.example.com/items?limit=3"),
        ] {
            let path = create_request(&root, name).expect("create");
            let mut request = read_request(&path).expect("read");
            request.method = "GET".to_string();
            request.url = url.to_string();
            save_request(&path, &request).expect("save");
        }
        let collection = crate::collection::load_collection(&root).expect("load");
        let document = export_openapi(&collection);
        let value: Value = serde_yaml::from_str(&document).expect("yaml");
        let operation = &value["paths"]["/items"]["get"];
        assert_eq!(operation["summary"], "First");
        assert_eq!(operation["x-apicat-variants"].as_array().expect("variants").len(), 2);
        assert_eq!(operation["x-apicat-variants"][0]["servers"][0]["url"], "https://two.example.com");
        // A request that shares a method and path also gets a path of its
        // own, so a reader of the specification sees all of them.
        let variant = &value["paths"]["/items-2"]["get"];
        assert_eq!(variant["summary"], "Second");
        assert_eq!(variant["x-apicat-variant-of"], "/items");
        assert_eq!(value["paths"]["/items-3"]["get"]["summary"], "Third");

        let output = env::temp_dir().join(format!("apicat-openapi-hosts-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let imported_root = import_openapi_text(&document, "Hosts", &output).expect("reimport");
        let imported = crate::collection::load_collection(&imported_root).expect("load");
        let find = |name: &str| {
            imported
                .items
                .iter()
                .find(|item| item.name == name)
                .and_then(|item| item.request.as_ref())
                .expect("request")
        };
        assert_eq!(find("First").url, "{{host}}/items");
        assert_eq!(find("First").query[0].value, "1");
        assert_eq!(find("Second").url, "https://two.example.com/items");
        assert_eq!(find("Second").query[0].value, "2");
        assert_eq!(find("Third").query[0].value, "3");
        // A variant carries a path of its own so a reader sees it, but it
        // comes back through the vendor variants, so it lands once.
        fn count_requests(items: &[crate::model::Item]) -> usize {
            items
                .iter()
                .map(|item| match item.kind {
                    crate::model::ItemKind::Folder => count_requests(&item.children),
                    crate::model::ItemKind::Request => {
                        usize::from(item.request.is_some())
                    }
                })
                .sum()
        }
        assert_eq!(
            count_requests(&imported.items),
            3,
            "no request comes back twice"
        );
        fs::remove_dir_all(&root).ok();
        fs::remove_dir_all(&output).ok();
    }

    #[test]
    fn exports_an_openapi_document() {
        let source = env::temp_dir().join(format!("apicat-openapi-export-{}.yaml", std::process::id()));
        let yaml = r##"
openapi: 3.0.3
info:
  title: Export API
servers:
  - url: https://api.example.com
paths:
  /todos/{id}:
    get:
      summary: Get todo
      tags: [todos]
      parameters:
        - name: id
          in: path
          required: true
          schema:
            type: integer
  /todos:
    post:
      summary: Create todo
      requestBody:
        content:
          application/json:
            schema:
              type: object
              properties:
                title:
                  type: string
"##;
        fs::write(&source, yaml).expect("write");
        let output = env::temp_dir().join(format!("apicat-openapi-export-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let root = import_openapi(&source, &output).expect("import");
        let collection = crate::collection::load_collection(&root).expect("load");
        let exported = export_openapi(&collection);
        let doc: Value = serde_yaml::from_str(&exported).expect("yaml");
        assert_eq!(doc["openapi"], "3.0.0");
        assert_eq!(doc["info"]["title"], "Export API");
        assert_eq!(doc["servers"][0]["url"], "https://api.example.com");
        let paths = doc["paths"].as_object().expect("paths");
        assert!(paths.contains_key("/todos"));
        let get = &paths["/todos/{id}"]["get"];
        assert_eq!(get["summary"], "Get todo");
        assert_eq!(get["operationId"], "get_todo");
        assert_eq!(get["tags"][0], "todos");
        assert!(get["parameters"]
            .as_array()
            .expect("parameters")
            .iter()
            .any(|parameter| parameter["in"] == "path" && parameter["name"] == "id"));
        let post = &paths["/todos"]["post"];
        assert!(post["requestBody"]["content"]["application/json"]["schema"]["properties"]
            .get("title")
            .is_some());

        // The exported document can be imported again.
        let second = env::temp_dir().join(format!("apicat-openapi-reimport-{}", std::process::id()));
        fs::remove_dir_all(&second).ok();
        fs::create_dir_all(&second).expect("dir");
        import_openapi_text(&exported, "Exported", &second).expect("re-import");
        fs::remove_dir_all(&output).ok();
        fs::remove_dir_all(&second).ok();
        fs::remove_file(&source).ok();
    }
}
