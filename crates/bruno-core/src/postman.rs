//! Imports a Postman v2.1 collection into a Bruno collection on disk.
//!
//! Requests keep their name, method, URL, query parameters, headers, body,
//! basic/bearer/API-key auth and saved response examples. Postman scripts and
//! pre-request flows are not imported.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};

use crate::collection::{
    collection_file, create_folder, create_imported_collection, create_request, load_collection,
    read_request, save_defaults, save_imported_environment, save_request,
};
use crate::model::{
    AuthMode, BodyKind, Collection, Environment, ExampleRequest, ExampleResponse, Item, ItemKind,
    KeyValue, Request, RequestExample, SecretVar,
};
use crate::opencollection::{file_annotation, split_file_annotation};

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
    create_imported_collection(&target, &name)?;

    let result = (|| -> Result<()> {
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
            save_defaults(&collection_file(&target), &defaults, true)?;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&target);
    }
    result?;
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
        existing.graphql_vars = request.graphql_vars;
        existing.auth_mode = request.auth_mode;
        existing.auth_fields = request.auth_fields;
        existing.docs = request.docs;
        existing.examples = import_examples(item);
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
                        let mut kv = KeyValue::new(key, value);
                        kv.enabled = !row
                            .get("disabled")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        kv.description = row
                            .get("description")
                            .and_then(Value::as_str)
                            .filter(|text| !text.trim().is_empty())
                            .map(str::to_string);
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
                let key = row.get("key")?.as_str()?;
                if key.trim().is_empty() {
                    return None;
                }
                let mut entry = KeyValue::new(key, row.get("value").and_then(Value::as_str).unwrap_or(""));
                entry.enabled = !row
                    .get("disabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                entry.description = row
                    .get("description")
                    .and_then(Value::as_str)
                    .filter(|text| !text.trim().is_empty())
                    .map(str::to_string);
                Some(entry)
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
            "graphql" => {
                out.body_kind = BodyKind::Graphql;
                if let Some(graphql) = body.get("graphql") {
                    out.body_text = graphql
                        .get("query")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    out.graphql_vars = match graphql.get("variables") {
                        Some(Value::String(text)) => text.clone(),
                        Some(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
                        None => String::new(),
                    };
                }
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
            Some("apikey") => {
                out.auth_mode = AuthMode::ApiKey;
                out.set_auth_field("key", auth_field(auth, "apikey", "key"));
                out.set_auth_field("value", auth_field(auth, "apikey", "value"));
                let placement = auth_field(auth, "apikey", "in");
                out.set_auth_field(
                    "placement",
                    if placement == "query" {
                        "queryparams"
                    } else {
                        "header"
                    },
                );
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
    let Some(list) = value.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|row| {
            let key = row.get("key")?.as_str()?;
            if key.trim().is_empty() {
                return None;
            }
            let content_type = row
                .get("contentType")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let is_file = row.get("type").and_then(Value::as_str) == Some("file")
                || row.get("src").is_some();
            let raw = row
                .get("value")
                .and_then(Value::as_str)
                .or_else(|| row.get("src").and_then(Value::as_str))
                .unwrap_or_default();
            let mut entry = if is_file {
                KeyValue::new(key, file_annotation(raw, content_type))
            } else {
                KeyValue::new(key, raw)
            };
            if is_file {
                entry.kind = Some("file".to_string());
            }
            if !content_type.is_empty() {
                entry.content_type = Some(content_type.to_string());
            }
            entry.enabled = !row
                .get("disabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            entry.description = row
                .get("description")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string);
            Some(entry)
        })
        .collect()
}

/// Imports the `response` examples Postman stores next to a request.
fn import_examples(item: &Value) -> Vec<RequestExample> {
    let Some(responses) = item.get("response").and_then(Value::as_array) else {
        return Vec::new();
    };
    responses
        .iter()
        .map(|response| {
            let original = response.get("originalRequest");
            let url = original
                .and_then(|request| request.get("url"))
                .map(|url| match url {
                    Value::String(text) => text.clone(),
                    other => other
                        .get("raw")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                })
                .unwrap_or_default();
            let method = original
                .and_then(|request| request.get("method"))
                .and_then(Value::as_str)
                .unwrap_or("GET")
                .to_uppercase();
            let request_headers = header_rows(original.and_then(|request| request.get("header")));
            let headers = header_rows(response.get("header"));
            let status = response
                .get("code")
                .and_then(Value::as_u64)
                .unwrap_or(0)
                .min(u16::MAX as u64) as u16;
            let status_text = response
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let name = response
                .get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .unwrap_or("Example")
                .to_string();
            let (mode, body_text, body_form) =
                example_request_body(original.and_then(|request| request.get("body")));
            RequestExample {
                name,
                description: None,
                request: ExampleRequest {
                    url,
                    method,
                    mode,
                    headers: request_headers,
                    body_text,
                    body_form,
                    ..Default::default()
                },
                response: ExampleResponse {
                    status,
                    status_text,
                    body_type: body_type_from_headers(&headers),
                    headers,
                    body: response
                        .get("body")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                },
            }
        })
        .collect()
}

fn example_request_body(
    body: Option<&Value>,
) -> (Option<String>, Option<String>, Vec<KeyValue>) {
    let Some(body) = body else {
        return (None, None, Vec::new());
    };
    match body.get("mode").and_then(Value::as_str) {
        Some("urlencoded") => (
            Some("form-urlencoded".to_string()),
            None,
            example_form_rows(body.get("urlencoded")),
        ),
        Some("formdata") => (
            Some("multipart-form".to_string()),
            None,
            example_form_rows(body.get("formdata")),
        ),
        Some("file") => {
            let source = body
                .get("file")
                .and_then(|file| file.get("src"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut row = KeyValue::new("file", file_annotation(source, ""));
            row.kind = Some("file".to_string());
            (Some("file".to_string()), None, vec![row])
        }
        Some("graphql") => {
            let query = body
                .get("graphql")
                .and_then(|graphql| graphql.get("query"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            (Some("graphql".to_string()), Some(query), Vec::new())
        }
        _ => {
            let raw = body
                .get("raw")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let language = body
                .get("options")
                .and_then(|options| options.get("raw"))
                .and_then(|raw| raw.get("language"))
                .and_then(Value::as_str)
                .unwrap_or("text");
            let mode = match language {
                "json" => "json",
                "xml" => "xml",
                _ => "text",
            };
            (
                Some(mode.to_string()),
                (!raw.is_empty()).then(|| raw.to_string()),
                Vec::new(),
            )
        }
    }
}

fn example_form_rows(value: Option<&Value>) -> Vec<KeyValue> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let key = row.get("key").and_then(Value::as_str)?;
                    if key.trim().is_empty() {
                        return None;
                    }
                    let content_type = row
                        .get("contentType")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let is_file = row.get("type").and_then(Value::as_str) == Some("file")
                        || row.get("src").is_some();
                    let raw = row
                        .get("value")
                        .and_then(Value::as_str)
                        .or_else(|| row.get("src").and_then(Value::as_str))
                        .unwrap_or_default();
                    Some(KeyValue::new(
                        key,
                        if is_file {
                            file_annotation(raw, content_type)
                        } else {
                            raw.to_string()
                        },
                    ))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn header_rows(value: Option<&Value>) -> Vec<KeyValue> {
    value
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|row| {
                    let key = row.get("key")?.as_str()?;
                    if key.trim().is_empty() {
                        return None;
                    }
                    let mut entry =
                        KeyValue::new(key, row.get("value").and_then(Value::as_str).unwrap_or(""));
                    entry.enabled = !row
                        .get("disabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    Some(entry)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn body_type_from_headers(headers: &[KeyValue]) -> String {
    let content_type = headers
        .iter()
        .find(|row| row.key.eq_ignore_ascii_case("content-type"))
        .map(|row| row.value.to_ascii_lowercase())
        .unwrap_or_default();
    if content_type.contains("json") {
        "json"
    } else if content_type.contains("xml") {
        "xml"
    } else if content_type.contains("html") {
        "html"
    } else {
        "text"
    }
    .to_string()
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

/// Imports a Postman environment export into the collection's
/// `environments` directory. Postman marks secrets with `type: "secret"`;
/// every other value becomes a normal variable. Returns the created file.
pub fn import_postman_environment(source: &Path, collection_root: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("parsing {}", source.display()))?;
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
    let values = root
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            anyhow!(
                "{}: no values array; is this a Postman environment export?",
                source.display()
            )
        })?;

    let mut environment = Environment {
        name: name.clone(),
        ..Environment::default()
    };
    for value in values {
        // Postman writes an entry with neither a key nor a value when the
        // environment editor has an empty row; skip those.
        if value.get("key").is_none() && value.get("value").is_none() {
            continue;
        }
        let key = sanitize_variable_name(value.get("key").and_then(Value::as_str).unwrap_or(""));
        if key.is_empty() {
            continue;
        }
        let enabled = value.get("enabled").and_then(Value::as_bool).unwrap_or(true);
        let mut row = KeyValue::new(
            key.clone(),
            value.get("value").and_then(Value::as_str).unwrap_or(""),
        );
        row.enabled = enabled;
        environment.vars.push(row);
        if value.get("type").and_then(Value::as_str) == Some("secret")
            || value.get("secret").and_then(Value::as_bool) == Some(true)
        {
            environment.secrets.push(SecretVar { name: key, enabled });
        }
    }

    let path = save_imported_environment(
        collection_root,
        &environment.name,
        environment.vars,
        environment.secrets,
    )?;
    Ok(path)
}

/// Postman allows fewer characters in a variable name than the app's
/// `{{name}}` syntax; replace anything else, as the official importer does.
fn sanitize_variable_name(name: &str) -> String {
    name.chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.') {
                character
            } else {
                '_'
            }
        })
        .collect()
}

/// Serializes a collection as a Postman v2.1 collection document.
pub fn export_postman(collection: &Collection) -> String {
    let mut root = serde_json::Map::new();
    root.insert(
        "info".to_string(),
        json!({
            "name": collection.name(),
            "schema": "https://schema.getpostman.com/json/collection/v2.1.0/collection.json"
        }),
    );
    let items: Vec<Value> = collection.items.iter().filter_map(postman_item).collect();
    root.insert("item".to_string(), Value::Array(items));
    let variables: Vec<Value> = collection
        .defaults
        .vars_pre
        .iter()
        .filter(|row| row.enabled && !row.key.trim().is_empty())
        .map(|row| json!({ "key": row.key, "value": row.value }))
        .collect();
    if !variables.is_empty() {
        root.insert("variable".to_string(), Value::Array(variables));
    }
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_else(|_| "{}".to_string())
}

fn postman_item(item: &Item) -> Option<Value> {
    if item.name.starts_with('.') {
        return None;
    }
    if item.kind == ItemKind::Folder {
        let children: Vec<Value> = item.children.iter().filter_map(postman_item).collect();
        return Some(json!({ "name": item.name, "item": children }));
    }
    let request = item.request.as_ref()?;
    let mut entry = serde_json::Map::new();
    entry.insert("name".to_string(), json!(item.name));
    entry.insert("request".to_string(), postman_request(request));
    // Postman keeps saved responses beside `request`, not inside it.
    if !request.examples.is_empty() {
        let responses: Vec<Value> = request.examples.iter().map(postman_example).collect();
        entry.insert("response".to_string(), Value::Array(responses));
    }
    Some(Value::Object(entry))
}

fn postman_request(request: &Request) -> Value {
    let mut out = serde_json::Map::new();
    out.insert(
        "method".to_string(),
        json!(if request.method.trim().is_empty() {
            "GET"
        } else {
            request.method.as_str()
        }),
    );
    let headers: Vec<Value> = request
        .headers
        .iter()
        .filter(|row| !row.key.trim().is_empty())
        .map(postman_header)
        .collect();
    out.insert("header".to_string(), Value::Array(headers));
    out.insert("url".to_string(), postman_url(request));
    if !request.docs.trim().is_empty() {
        out.insert("description".to_string(), json!(request.docs));
    }
    if let Some(auth) = postman_auth(request) {
        out.insert("auth".to_string(), auth);
    }
    if let Some(body) = postman_body(request) {
        out.insert("body".to_string(), body);
    }
    Value::Object(out)
}

fn postman_header(row: &KeyValue) -> Value {
    json!({
        "key": row.key,
        "value": row.value,
        "disabled": !row.enabled,
        "description": row.description.clone().unwrap_or_default()
    })
}

fn postman_url(request: &Request) -> Value {
    let query: Vec<Value> = request
        .query
        .iter()
        .filter(|row| !row.key.trim().is_empty())
        .map(|row| json!({ "key": row.key, "value": row.value, "disabled": !row.enabled }))
        .collect();
    let variables: Vec<Value> = request
        .path_params
        .iter()
        .filter(|row| !row.key.trim().is_empty())
        .map(|row| json!({ "key": row.key, "value": row.value }))
        .collect();
    let mut url = serde_json::Map::new();
    url.insert("raw".to_string(), json!(request.url));
    url.insert("query".to_string(), Value::Array(query));
    if !variables.is_empty() {
        url.insert("variable".to_string(), Value::Array(variables));
    }
    Value::Object(url)
}

fn postman_auth(request: &Request) -> Option<Value> {
    match request.auth_mode {
        AuthMode::Basic => Some(json!({
            "type": "basic",
            "basic": [
                { "key": "username", "value": request.auth_field("username"), "type": "string" },
                { "key": "password", "value": request.auth_field("password"), "type": "string" }
            ]
        })),
        AuthMode::Bearer => Some(json!({
            "type": "bearer",
            "bearer": [
                { "key": "token", "value": request.auth_field("token"), "type": "string" }
            ]
        })),
        AuthMode::ApiKey => {
            let placement = request.auth_field("placement");
            let location = if matches!(placement.as_str(), "query" | "queryparams") {
                "query"
            } else {
                "header"
            };
            Some(json!({
                "type": "apikey",
                "apikey": [
                    { "key": "key", "value": request.auth_field("key"), "type": "string" },
                    { "key": "value", "value": request.auth_field("value"), "type": "string" },
                    { "key": "in", "value": location, "type": "string" }
                ]
            }))
        }
        _ => None,
    }
}

fn postman_body(request: &Request) -> Option<Value> {
    let raw = |language: &str| {
        json!({
            "mode": "raw",
            "raw": request.body_text,
            "options": { "raw": { "language": language } }
        })
    };
    Some(match request.body_kind {
        BodyKind::None => return None,
        BodyKind::Json => raw("json"),
        BodyKind::Xml => raw("xml"),
        BodyKind::Text | BodyKind::Sparql => raw("text"),
        BodyKind::FormUrlEncoded => json!({
            "mode": "urlencoded",
            "urlencoded": request
                .body_form
                .iter()
                .filter(|row| !row.key.trim().is_empty())
                .map(postman_form_row)
                .collect::<Vec<_>>()
        }),
        BodyKind::MultipartForm => json!({
            "mode": "formdata",
            "formdata": request
                .body_form
                .iter()
                .filter(|row| !row.key.trim().is_empty())
                .map(postman_multipart_row)
                .collect::<Vec<_>>()
        }),
        BodyKind::Graphql => json!({
            "mode": "graphql",
            "graphql": {
                "query": request.body_text,
                "variables": request.graphql_vars
            }
        }),
        BodyKind::File => {
            let (path, _) = request
                .body_form
                .first()
                .map(|row| split_file_annotation(&row.value))
                .unwrap_or_default();
            json!({
                "mode": "file",
                "file": { "src": path }
            })
        }
    })
}

fn postman_form_row(row: &KeyValue) -> Value {
    json!({
        "key": row.key,
        "value": row.value,
        "disabled": !row.enabled,
        "type": "default",
        "description": row.description.clone().unwrap_or_default()
    })
}

fn postman_multipart_row(row: &KeyValue) -> Value {
    let is_file = row.kind.as_deref() == Some("file");
    let mut entry = serde_json::Map::new();
    entry.insert("key".to_string(), json!(row.key));
    entry.insert("disabled".to_string(), json!(!row.enabled));
    entry.insert(
        "type".to_string(),
        json!(if is_file { "file" } else { "text" }),
    );
    entry.insert(
        "description".to_string(),
        json!(row.description.clone().unwrap_or_default()),
    );
    if is_file {
        // The app stores uploads as `@file(path) @contentType(type)`; Postman
        // wants the bare path plus a separate contentType.
        let (path, annotated_type) = split_file_annotation(&row.value);
        entry.insert("src".to_string(), json!(path));
        let content_type = row
            .content_type
            .clone()
            .filter(|value| !value.is_empty())
            .or_else(|| (!annotated_type.is_empty()).then_some(annotated_type));
        if let Some(content_type) = content_type {
            entry.insert("contentType".to_string(), json!(content_type));
        }
    } else {
        entry.insert("value".to_string(), json!(row.value));
        if let Some(content_type) = &row.content_type {
            entry.insert("contentType".to_string(), json!(content_type));
        }
    }
    Value::Object(entry)
}

fn postman_example_body(request: &ExampleRequest) -> Option<Value> {
    let mode = request.mode.as_deref().unwrap_or("");
    if !request.body_form.is_empty() {
        let form_mode = if mode == "multipart-form" {
            "formdata"
        } else {
            "urlencoded"
        };
        let rows: Vec<Value> = request
            .body_form
            .iter()
            .map(|row| {
                json!({
                    "key": row.key,
                    "value": row.value,
                    "type": if form_mode == "formdata" { "text" } else { "default" }
                })
            })
            .collect();
        let mut body = serde_json::Map::new();
        body.insert("mode".to_string(), json!(form_mode));
        body.insert(form_mode.to_string(), Value::Array(rows));
        return Some(Value::Object(body));
    }
    let text = request.body_text.as_deref().filter(|text| !text.is_empty())?;
    let language = match mode {
        "json" => "json",
        "xml" => "xml",
        _ => "text",
    };
    Some(json!({
        "mode": "raw",
        "raw": text,
        "options": { "raw": { "language": language } }
    }))
}

fn postman_example(example: &RequestExample) -> Value {
    let mut original = serde_json::Map::new();
    original.insert(
        "method".to_string(),
        json!(if example.request.method.trim().is_empty() {
            "GET"
        } else {
            example.request.method.as_str()
        }),
    );
    original.insert(
        "header".to_string(),
        Value::Array(
            example
                .request
                .headers
                .iter()
                .map(postman_header)
                .collect(),
        ),
    );
    original.insert(
        "url".to_string(),
        json!({ "raw": example.request.url }),
    );
    if let Some(body) = postman_example_body(&example.request) {
        original.insert("body".to_string(), body);
    }
    let headers: Vec<Value> = example.response.headers.iter().map(postman_header).collect();
    let preview = match example.response.body_type.as_str() {
        "json" => "json",
        "xml" => "xml",
        "html" => "html",
        _ => "text",
    };
    json!({
        "name": if example.name.trim().is_empty() { "Example" } else { example.name.as_str() },
        "originalRequest": Value::Object(original),
        "status": if example.response.status_text.trim().is_empty() { "OK".to_string() } else { example.response.status_text.clone() },
        "code": example.response.status,
        "header": headers,
        "body": example.response.body,
        "_postman_previewlanguage": preview
    })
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
        assert!(root.join("opencollection.yml").is_file());
        assert!(!root.join("environments").join("Local.yml").exists());
        let folder = root.join("todos");
        assert!(folder.is_dir());
        let first = read_request(&folder.join("Get todo.yml")).expect("read");
        assert_eq!(first.method, "GET");
        assert_eq!(first.url, "https://example.com/todos/1");
        assert_eq!(first.query.len(), 1);
        assert_eq!(first.headers[0].key, "Accept");
        assert_eq!(first.docs, "Fetches one todo");
        let second = read_request(&folder.join("Create todo.yml")).expect("read");
        assert_eq!(second.body_kind, BodyKind::Json);
        assert_eq!(second.auth_mode, AuthMode::Bearer);
        assert_eq!(second.auth_field("token"), "secret");
        let collection = load_collection(&root).expect("load");
        assert_eq!(collection.config.name, "Demo API");
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn imports_a_postman_environment() {
        let root = env::temp_dir().join(format!("bruno-postman-env-{}", std::process::id()));
        fs::remove_dir_all(&root).ok();
        create_imported_collection(&root, "Env Demo").expect("collection");
        let source = root.join("environment.json");
        let json = r##"{
          "name": "Production",
          "values": [
            { "key": "host", "value": "https://api.example.com", "enabled": true, "type": "default" },
            { "key": "token", "value": "s3cret", "enabled": true, "type": "secret" },
            { "key": "disabled var", "value": "x", "enabled": false }
          ]
        }"##;
        fs::write(&source, json).expect("write");
        let path = import_postman_environment(&source, &root).expect("import");
        assert!(path.ends_with("environments/Production.yml"));
        let environment = crate::collection::load_collection(&root)
            .expect("load")
            .environments
            .into_iter()
            .find(|environment| environment.name == "Production")
            .expect("imported environment");
        assert!(environment
            .vars
            .iter()
            .any(|row| row.key == "host" && row.value == "https://api.example.com"));
        assert!(environment
            .vars
            .iter()
            .any(|row| row.key == "disabled_var" && !row.enabled));
        assert!(environment.secrets.iter().any(|secret| secret.name == "token"));
        assert!(environment
            .vars
            .iter()
            .any(|row| row.key == "token" && row.value == "s3cret"));
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn exports_a_postman_collection() {
        let source = env::temp_dir().join(format!("bruno-postman-export-{}", std::process::id()));
        let output = source.with_extension("out");
        fs::remove_dir_all(&source).ok();
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&source).expect("source");
        create_imported_collection(&source, "Export Demo").expect("collection");
        let created = create_request(&source, "Get todo").expect("request");
        let mut request = read_request(&created).expect("read");
        request.method = "POST".to_string();
        request.url = "{{host}}/todos".to_string();
        request.query.push(KeyValue::new("verbose", "1"));
        request.headers.push(KeyValue::new("Accept", "application/json"));
        request.body_kind = BodyKind::Json;
        request.body_text = "{\"title\":\"buy milk\"}".to_string();
        request.auth_mode = AuthMode::Bearer;
        request.set_auth_field("token", "secret");
        request.examples.push(RequestExample {
            name: "Created".to_string(),
            request: crate::model::ExampleRequest {
                url: request.url.clone(),
                method: "POST".to_string(),
                mode: Some("json".to_string()),
                body_text: Some("{\"title\":\"buy milk\"}".to_string()),
                ..Default::default()
            },
            response: crate::model::ExampleResponse {
                status: 201,
                status_text: "Created".to_string(),
                body_type: "json".to_string(),
                body: "{\"id\":1}".to_string(),
                ..Default::default()
            },
            ..Default::default()
        });
        save_request(&created, &request).expect("save");

        let upload_created = create_request(&source, "Upload").expect("request");
        let mut upload = read_request(&upload_created).expect("read");
        upload.method = "POST".to_string();
        upload.url = "{{host}}/upload".to_string();
        upload.auth_mode = AuthMode::ApiKey;
        upload.set_auth_field("key", "X-Api-Key");
        upload.set_auth_field("value", "secret");
        upload.set_auth_field("placement", "queryparams");
        upload.body_kind = BodyKind::MultipartForm;
        let mut avatar = KeyValue::new("avatar", "@file(/tmp/a.png) @contentType(image/png)");
        avatar.kind = Some("file".to_string());
        avatar.content_type = Some("image/png".to_string());
        upload.body_form = vec![KeyValue::new("note", "hi"), avatar];
        let mut disabled = KeyValue::new("X-Debug", "1");
        disabled.enabled = false;
        upload.headers.push(disabled);
        save_request(&upload_created, &upload).expect("save");

        let collection = load_collection(&source).expect("load");
        let exported = export_postman(&collection);
        let value: Value = serde_json::from_str(&exported).expect("json");
        assert_eq!(value["info"]["name"], "Export Demo");
        assert_eq!(value["item"][0]["request"]["method"], "POST");
        assert_eq!(
            value["item"][0]["request"]["url"]["query"][0]["key"],
            "verbose"
        );
        assert_eq!(value["item"][0]["request"]["auth"]["type"], "bearer");
        assert_eq!(
            value["item"][0]["request"]["body"]["options"]["raw"]["language"],
            "json"
        );
        assert_eq!(value["item"][0]["response"][0]["code"], 201);
        let upload_json = value["item"]
            .as_array()
            .expect("items")
            .iter()
            .find(|item| item["name"] == "Upload")
            .expect("upload item");
        assert_eq!(upload_json["request"]["auth"]["type"], "apikey");
        assert_eq!(upload_json["request"]["auth"]["apikey"][2]["value"], "query");
        assert_eq!(upload_json["request"]["body"]["mode"], "formdata");
        let avatar_json = &upload_json["request"]["body"]["formdata"][1];
        assert_eq!(avatar_json["type"], "file");
        assert_eq!(avatar_json["src"], "/tmp/a.png");
        assert_eq!(avatar_json["contentType"], "image/png");
        assert_eq!(upload_json["request"]["header"][0]["disabled"], true);

        // Export -> import must keep auth, disabled rows, file parts and
        // saved examples.
        let json_path = source.join("export.json");
        fs::write(&json_path, &exported).expect("write export");
        let reimport_out = env::temp_dir().join(format!("bruno-postman-reimport-{}", std::process::id()));
        fs::remove_dir_all(&reimport_out).ok();
        fs::create_dir_all(&reimport_out).expect("dir");
        let reimported_root = import_postman(&json_path, &reimport_out).expect("reimport");
        let reimported = load_collection(&reimported_root).expect("load");
        let find = |name: &str| {
            reimported
                .items
                .iter()
                .find(|item| item.name == name)
                .and_then(|item| item.request.as_ref())
                .expect("reimported request")
        };
        let upload = find("Upload");
        assert_eq!(upload.auth_mode, AuthMode::ApiKey);
        assert_eq!(upload.auth_field("key"), "X-Api-Key");
        assert_eq!(upload.auth_field("placement"), "queryparams");
        assert_eq!(upload.body_kind, BodyKind::MultipartForm);
        assert_eq!(upload.body_form[0].value, "hi");
        assert_eq!(upload.body_form[1].kind.as_deref(), Some("file"));
        assert!(upload.body_form[1].value.contains("@file(/tmp/a.png)"));
        assert!(upload.headers.iter().any(|row| row.key == "X-Debug" && !row.enabled));
        let get = find("Get todo");
        assert_eq!(get.examples.len(), 1);
        assert_eq!(get.examples[0].response.status, 201);
        assert_eq!(get.examples[0].response.body, "{\"id\":1}");
        assert_eq!(get.examples[0].request.mode.as_deref(), Some("json"));
        assert!(get.examples[0]
            .request
            .body_text
            .as_deref()
            .is_some_and(|body| body.contains("buy milk")));

        fs::remove_dir_all(&source).ok();
        fs::remove_dir_all(&output).ok();
        fs::remove_dir_all(&reimport_out).ok();
    }
}
