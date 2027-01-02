//! Reader and writer for the OpenCollection YAML collection format.
//!
//! Bruno 2.0 stores collections as `opencollection.yml` with one `.yml` file
//! per request, folder or environment. This module maps that format onto the
//! same model the `.bru` reader produces. When saving, the original YAML tree
//! is kept as the base so fields this app does not model (app blocks,
//! extensions) survive an edit round trip. Response examples (`examples:`)
//! and tags (`info.tags`) are modeled and written like the official filestore.

use std::collections::HashSet;

use serde_yaml::{Mapping, Value};

use crate::body::{file_annotation, file_row, FormContent, FormValue};
use crate::model::{
    normalize_http_version, AuthMode, BodyKind, ClientCertificate, ClientCertificateSettings,
    CollectionConfig, Environment, HttpSettings, KeyValue, ProxyAuth, ProxyConfig, Request,
    RequestDefaults, RequestExample, RequestKind, WsMessage,
};

// ---------------------------------------------------------------------------
// Small YAML helpers
// ---------------------------------------------------------------------------

fn new_doc(text: &str) -> Value {
    match serde_yaml::from_str::<Value>(text) {
        Ok(value) if value.is_mapping() => value,
        _ => Value::Mapping(Mapping::new()),
    }
}

fn to_yaml(doc: &Value) -> String {
    let mut text = serde_yaml::to_string(doc).unwrap_or_default();
    if let Some(rest) = text.strip_prefix("---\n") {
        text = rest.to_string();
    }
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn root_mut(doc: &mut Value) -> &mut Mapping {
    if !doc.is_mapping() {
        *doc = Value::Mapping(Mapping::new());
    }
    doc.as_mapping_mut().expect("mapping")
}

fn ensure_sub<'a>(m: &'a mut Mapping, key: &str) -> &'a mut Mapping {
    if !matches!(m.get(key), Some(Value::Mapping(_))) {
        m.insert(key.into(), Value::Mapping(Mapping::new()));
    }
    match m.get_mut(key) {
        Some(Value::Mapping(sub)) => sub,
        _ => unreachable!("just inserted a mapping"),
    }
}

fn sub<'a>(m: &'a Mapping, key: &str) -> Option<&'a Mapping> {
    m.get(key).and_then(Value::as_mapping)
}

fn str_at<'a>(m: &'a Mapping, key: &str) -> Option<&'a str> {
    m.get(key).and_then(Value::as_str)
}

fn string_at(m: &Mapping, key: &str) -> String {
    m.get(key).map(scalar).unwrap_or_default()
}

fn scalar(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// A description may be a plain string or `{ content: ... }` in the spec.
fn text_of(value: &Value) -> String {
    match value {
        Value::Mapping(m) => string_at(m, "content"),
        other => scalar(other),
    }
}

fn bool_at(m: &Mapping, key: &str) -> Option<bool> {
    m.get(key).and_then(Value::as_bool)
}

fn i64_at(m: &Mapping, key: &str) -> Option<i64> {
    m.get(key).and_then(|value| match value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.parse().ok(),
        _ => None,
    })
}

fn list_at<'a>(m: &'a Mapping, key: &str) -> &'a [Value] {
    m.get(key)
        .and_then(Value::as_sequence)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn rows(list: &[Value]) -> impl Iterator<Item = &Mapping> {
    list.iter().filter_map(Value::as_mapping)
}

fn set_str(m: &mut Mapping, key: &str, value: impl Into<String>) {
    m.insert(key.into(), Value::String(value.into()));
}

fn set_seq(m: &mut Mapping, key: &str, items: Vec<Value>) {
    if items.is_empty() {
        m.remove(key);
    } else {
        m.insert(key.into(), Value::Sequence(items));
    }
}

fn string_list(items: &[String]) -> Vec<Value> {
    items
        .iter()
        .map(|item| Value::String(item.clone()))
        .collect()
}

fn key_value(key: String, value: String, enabled: bool, description: Option<String>) -> KeyValue {
    KeyValue {
        key,
        value,
        enabled,
        description,
        local: false,
        kind: None,
        content_type: None,
    }
}

fn description_at(m: &Mapping) -> Option<String> {
    m.get("description")
        .map(text_of)
        .filter(|description| !description.trim().is_empty())
}

fn field(fields: &[KeyValue], key: &str) -> String {
    fields
        .iter()
        .find(|field| field.key.eq_ignore_ascii_case(key))
        .map(|field| field.value.clone())
        .unwrap_or_default()
}

fn field_present(fields: &[KeyValue], key: &str) -> bool {
    fields
        .iter()
        .any(|field| field.key.eq_ignore_ascii_case(key))
}

/// Reads the first spelling that carries a value, for fields stored under
/// either the YAML camelCase or the official `.bru` snake_case key.
fn field_any(fields: &[KeyValue], keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| {
            fields
                .iter()
                .find(|field| field.key.eq_ignore_ascii_case(key))
                .map(|field| field.value.clone())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_default()
}

fn parse_bool_field(fields: &[KeyValue], key: &str) -> Option<bool> {
    match field(fields, key).trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Requests
// ---------------------------------------------------------------------------

/// Parses an OpenCollection request item. Returns `None` for item types this
/// app does not run (gRPC is out of scope; GraphQL items are skipped).
pub fn parse_request(text: &str) -> Option<Request> {
    let doc = new_doc(text);
    let root = doc.as_mapping()?;
    let info = sub(root, "info");
    let declared = info
        .and_then(|info| str_at(info, "type"))
        .unwrap_or_default();
    // Only http and websocket items run; GraphQL items are skipped rather
    // than misread, and unknown types (grpc, script, app, ...) are skipped.
    let ws = match declared {
        "http" => false,
        "websocket" | "ws" => true,
        "graphql" => return None,
        "" if root.contains_key("graphql") && !root.contains_key("http") => return None,
        "" if root.contains_key("websocket") => true,
        "" if root.contains_key("http") => false,
        _ => return None,
    };

    let mut request = Request::default();
    request.name = info
        .map(|info| string_at(info, "name"))
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "Untitled Request".to_string());
    request.seq = info.and_then(|info| i64_at(info, "seq"));
    if let Some(info) = info {
        request.tags = list_at(info, "tags")
            .iter()
            .map(scalar)
            .filter(|tag| !tag.is_empty())
            .collect();
    }

    let empty = Mapping::new();
    if ws {
        // A WebSocket item keeps its URL, headers, messages and auth in a
        // `websocket` section instead of `http`.
        request.kind = RequestKind::Ws;
        request.method = "WS".to_string();
        let section = sub(root, "websocket").unwrap_or(&empty);
        request.url = string_at(section, "url");
        parse_headers(section, &mut request.headers);
        parse_ws_messages(section, &mut request.ws_messages);
        parse_auth_value(
            section.get("auth"),
            &mut request.auth_mode,
            &mut request.auth_fields,
            &mut request.extra_auth,
        );
    } else {
        let section = sub(root, "http").unwrap_or(&empty);
        let method = string_at(section, "method");
        request.method = if method.trim().is_empty() {
            "GET".to_string()
        } else {
            method.trim().to_ascii_uppercase()
        };
        request.url = string_at(section, "url");
        parse_headers(section, &mut request.headers);
        parse_params(section, &mut request.query, &mut request.path_params);
        parse_auth_value(
            section.get("auth"),
            &mut request.auth_mode,
            &mut request.auth_fields,
            &mut request.extra_auth,
        );

        parse_body(section, &mut request);
    }

    if let Some(runtime) = sub(root, "runtime") {
        parse_runtime(runtime, &mut request);
    }
    if let Some(docs) = root.get("docs") {
        request.docs = text_of(docs);
    }
    parse_settings(root, &mut request);
    request.examples = parse_examples(root);
    request.extra_yml = Some(doc);
    Some(request)
}

/// Reads the request's `examples:` array, the OpenCollection form of the
/// official response examples.
fn parse_examples(root: &Mapping) -> Vec<RequestExample> {
    rows(list_at(root, "examples"))
        .map(|example| {
            let mut out = RequestExample::default();
            out.name = string_at(example, "name");
            out.description = description_at(example);
            if let Some(req) = sub(example, "request") {
                out.request.url = string_at(req, "url");
                out.request.method = string_at(req, "method");
                parse_headers(req, &mut out.request.headers);
                let mut path = Vec::new();
                parse_params(req, &mut out.request.query, &mut path);
                out.request.path = path;
                if let Some(body) = sub(req, "body") {
                    let kind = string_at(body, "type");
                    if !kind.is_empty() {
                        out.request.mode = Some(kind.clone());
                    }
                    match kind.as_str() {
                        "form-urlencoded" | "multipart-form" | "file" => {
                            out.request.body_form = rows(list_at(body, "data"))
                                .map(|entry| {
                                    key_value(
                                        string_at(entry, "name"),
                                        string_at(entry, "value"),
                                        bool_at(entry, "disabled") != Some(true),
                                        description_at(entry),
                                    )
                                })
                                .collect();
                        }
                        _ => out.request.body_text = Some(string_at(body, "data")),
                    }
                }
            }
            if let Some(res) = sub(example, "response") {
                out.response.status =
                    i64_at(res, "status").unwrap_or(0).clamp(0, u16::MAX as i64) as u16;
                out.response.status_text = string_at(res, "statusText");
                parse_headers(res, &mut out.response.headers);
                if let Some(body) = sub(res, "body") {
                    out.response.body_type = string_at(body, "type");
                    out.response.body = string_at(body, "data");
                }
            }
            out
        })
        .collect()
}

/// Writes the request's examples into its `examples:` array.
fn write_examples(root: &mut Mapping, examples: &[RequestExample]) {
    let items: Vec<Value> = examples
        .iter()
        .map(|example| {
            let mut m = Mapping::new();
            set_str(&mut m, "name", &example.name);
            if let Some(description) = example
                .description
                .as_deref()
                .filter(|description| !description.trim().is_empty())
            {
                set_str(&mut m, "description", description);
            }
            let mut req = Mapping::new();
            set_str(&mut req, "url", &example.request.url);
            let method = if example.request.method.trim().is_empty() {
                "GET"
            } else {
                example.request.method.trim()
            };
            set_str(&mut req, "method", method);
            write_headers(&mut req, &example.request.headers);
            write_params(&mut req, &example.request.query, &example.request.path);
            if let Some(mode) = example
                .request
                .mode
                .as_deref()
                .filter(|mode| !mode.trim().is_empty())
            {
                let mut body = Mapping::new();
                set_str(&mut body, "type", mode);
                match mode {
                    "form-urlencoded" | "multipart-form" | "file" => {
                        let entries: Vec<Value> = example
                            .request
                            .body_form
                            .iter()
                            .map(|row| {
                                let mut entry = Mapping::new();
                                set_str(&mut entry, "name", &row.key);
                                set_str(&mut entry, "value", &row.value);
                                if let Some(description) = &row.description {
                                    set_str(&mut entry, "description", description);
                                }
                                if !row.enabled {
                                    entry.insert("disabled".into(), Value::Bool(true));
                                }
                                Value::Mapping(entry)
                            })
                            .collect();
                        set_seq(&mut body, "data", entries);
                    }
                    _ => set_str(
                        &mut body,
                        "data",
                        example.request.body_text.as_deref().unwrap_or(""),
                    ),
                }
                req.insert("body".into(), Value::Mapping(body));
            }
            m.insert("request".into(), Value::Mapping(req));
            let mut res = Mapping::new();
            if example.response.status > 0 {
                res.insert("status".into(), Value::from(example.response.status));
            }
            if !example.response.status_text.trim().is_empty() {
                set_str(&mut res, "statusText", example.response.status_text.trim());
            }
            write_headers(&mut res, &example.response.headers);
            if !example.response.body_type.trim().is_empty()
                || !example.response.body.trim().is_empty()
            {
                let mut body = Mapping::new();
                let kind = if example.response.body_type.trim().is_empty() {
                    "text"
                } else {
                    example.response.body_type.trim()
                };
                set_str(&mut body, "type", kind);
                set_str(&mut body, "data", &example.response.body);
                res.insert("body".into(), Value::Mapping(body));
            }
            m.insert("response".into(), Value::Mapping(res));
            Value::Mapping(m)
        })
        .collect();
    set_seq(root, "examples", items);
}

fn parse_headers(section: &Mapping, out: &mut Vec<KeyValue>) {
    out.extend(rows(list_at(section, "headers")).map(|entry| {
        key_value(
            string_at(entry, "name"),
            string_at(entry, "value"),
            bool_at(entry, "disabled") != Some(true),
            description_at(entry),
        )
    }));
}

fn parse_params(section: &Mapping, query: &mut Vec<KeyValue>, path: &mut Vec<KeyValue>) {
    for entry in rows(list_at(section, "params")) {
        let row = key_value(
            string_at(entry, "name"),
            string_at(entry, "value"),
            bool_at(entry, "disabled") != Some(true),
            description_at(entry),
        );
        if str_at(entry, "type") == Some("path") {
            path.push(row);
        } else {
            query.push(row);
        }
    }
}

/// Reads `websocket.message`: the official format stores a single unnamed
/// message flat, and several or named ones as `title`/`selected`/`message`
/// variants.
fn parse_ws_messages(section: &Mapping, out: &mut Vec<WsMessage>) {
    let Some(message) = section.get("message") else {
        return;
    };
    if let Some(items) = message.as_sequence() {
        for item in items.iter().filter_map(Value::as_mapping) {
            let payload = sub(item, "message").unwrap_or(item);
            let kind = string_at(payload, "type");
            let content = string_at(payload, "data");
            out.push(WsMessage {
                name: string_at(item, "title"),
                // The official YAML reader treats a missing type as text.
                kind: if kind.trim().is_empty() {
                    "text".to_string()
                } else {
                    kind
                },
                content,
                selected: bool_at(item, "selected").unwrap_or(false),
            });
        }
        return;
    }
    let Some(flat) = message.as_mapping() else {
        return;
    };
    let content = string_at(flat, "data");
    if content.trim().is_empty() {
        return;
    }
    let kind = string_at(flat, "type");
    out.push(WsMessage {
        name: String::new(),
        kind: if kind.trim().is_empty() {
            "text".to_string()
        } else {
            kind
        },
        content,
        selected: false,
    });
}

fn parse_body(section: &Mapping, request: &mut Request) {
    let Some(body) = sub(section, "body") else {
        return;
    };
    let kind = string_at(body, "type");
    match kind.as_str() {
        "json" | "text" | "xml" | "sparql" => {
            request.body_kind = BodyKind::from_token(&kind);
            request.body_text = string_at(body, "data");
        }
        "form-urlencoded" => {
            request.body_kind = BodyKind::FormUrlEncoded;
            request.body_form = rows(list_at(body, "data"))
                .map(|entry| {
                    key_value(
                        string_at(entry, "name"),
                        string_at(entry, "value"),
                        bool_at(entry, "disabled") != Some(true),
                        description_at(entry),
                    )
                })
                .collect();
        }
        "multipart-form" => {
            request.body_kind = BodyKind::MultipartForm;
            request.body_form = parse_multipart(body);
        }
        "file" => {
            request.body_kind = BodyKind::File;
            request.body_form = rows(list_at(body, "data"))
                .map(|entry| {
                    let path = string_at(entry, "filePath");
                    let content_type = string_at(entry, "contentType");
                    let mut row = key_value(
                        "file".to_string(),
                        file_annotation(&path, &content_type),
                        entry.get("selected").and_then(Value::as_bool) != Some(false),
                        description_at(entry),
                    );
                    row.kind = Some("file".to_string());
                    if !content_type.is_empty() {
                        row.content_type = Some(content_type);
                    }
                    row
                })
                .collect();
        }
        _ => {}
    }
}

fn parse_multipart(body: &Mapping) -> Vec<KeyValue> {
    let mut out = Vec::new();
    for entry in rows(list_at(body, "data")) {
        let name = string_at(entry, "name");
        let enabled = bool_at(entry, "disabled") != Some(true);
        let description = description_at(entry);
        let content_type = string_at(entry, "contentType");
        if string_at(entry, "type") == "file" {
            let paths: Vec<String> = match entry.get("value") {
                Some(Value::Sequence(items)) => items.iter().map(scalar).collect(),
                Some(other) => vec![scalar(other)],
                None => Vec::new(),
            };
            for path in paths.into_iter().filter(|path| !path.is_empty()) {
                let mut row = key_value(
                    name.clone(),
                    file_annotation(&path, &content_type),
                    enabled,
                    description.clone(),
                );
                row.kind = Some("file".to_string());
                if !content_type.is_empty() {
                    row.content_type = Some(content_type.clone());
                }
                out.push(row);
            }
        } else {
            let text = string_at(entry, "value");
            // A type typed into the value as an annotation counts as well.
            let value = FormValue::new(&text, Some(content_type.as_str()));
            let (value, content_type) = match value.content {
                FormContent::Text(text) => {
                    (text.to_string(), value.content_type.map(str::to_string))
                }
                FormContent::Files(_) => (
                    text,
                    (!content_type.is_empty()).then(|| content_type.clone()),
                ),
            };
            let mut row = key_value(name, value, enabled, description);
            row.kind = Some("text".to_string());
            if let Some(content_type) = content_type {
                row.content_type = Some(content_type);
            }
            out.push(row);
        }
    }
    out
}

pub(crate) fn split_file_annotation(value: &str) -> (String, String) {
    let Some(start) = value.find("@file(") else {
        return (value.to_string(), String::new());
    };
    let after = &value[start + 6..];
    let Some(end) = after.find(')') else {
        return (value.to_string(), String::new());
    };
    let path = after[..end].to_string();
    let content_type = value
        .find("@contentType(")
        .and_then(|start| {
            let rest = &value[start + 13..];
            rest.find(')').map(|end| rest[..end].to_string())
        })
        .unwrap_or_default();
    (path, content_type)
}

fn parse_runtime(runtime: &Mapping, request: &mut Request) {
    request.vars_pre = parse_variables(list_at(runtime, "variables"));
    request.vars_post = parse_actions(list_at(runtime, "actions"));
    for script in rows(list_at(runtime, "scripts")) {
        let code = string_at(script, "code");
        match string_at(script, "type").as_str() {
            "before-request" => request.script_pre = code,
            "after-response" => request.script_post = code,
            "tests" => request.tests = code,
            _ => {}
        }
    }
    request.asserts = parse_assertions(list_at(runtime, "assertions"));
}

fn parse_variables(list: &[Value]) -> Vec<KeyValue> {
    rows(list)
        .map(|entry| {
            let mut row = key_value(
                string_at(entry, "name"),
                String::new(),
                bool_at(entry, "disabled") != Some(true),
                description_at(entry),
            );
            match entry.get("value") {
                Some(Value::Mapping(typed))
                    if typed.contains_key("type") || typed.contains_key("data") =>
                {
                    let data_type = string_at(typed, "type");
                    row.value = string_at(typed, "data");
                    if !data_type.is_empty() && data_type != "string" && data_type != "null" {
                        row.kind = Some(data_type);
                    }
                }
                Some(other) => row.value = scalar(other),
                None => {}
            }
            row
        })
        .collect()
}

fn parse_actions(list: &[Value]) -> Vec<KeyValue> {
    rows(list)
        .filter(|action| {
            str_at(action, "type") == Some("set-variable")
                && str_at(action, "phase") == Some("after-response")
        })
        .map(|action| {
            let variable = sub(action, "variable");
            let selector = sub(action, "selector");
            let mut row = key_value(
                variable
                    .map(|variable| string_at(variable, "name"))
                    .unwrap_or_default(),
                selector
                    .map(|selector| string_at(selector, "expression"))
                    .unwrap_or_default(),
                bool_at(action, "disabled") != Some(true),
                description_at(action),
            );
            row.local = variable
                .and_then(|variable| str_at(variable, "scope"))
                .is_some_and(|scope| scope == "request");
            row
        })
        .collect()
}

fn parse_assertions(list: &[Value]) -> Vec<KeyValue> {
    rows(list)
        .map(|entry| {
            let operator = string_at(entry, "operator");
            let value = match entry.get("value") {
                Some(value) if !value.is_null() => format!("{} {}", operator, scalar(value))
                    .trim_end()
                    .to_string(),
                _ => operator,
            };
            key_value(
                string_at(entry, "expression"),
                value,
                bool_at(entry, "disabled") != Some(true),
                description_at(entry),
            )
        })
        .collect()
}

fn parse_settings(root: &Mapping, request: &mut Request) {
    let Some(settings) = sub(root, "settings") else {
        return;
    };
    // Official `parseHttpRequest` defaults: encodeUrl/followRedirects/
    // forwardAuthorizationHeader true, maxRedirects 5, timeout 0 (or the
    // `inherit` sentinel). Unknown values fall back to those defaults.
    request.encode_url = Some(bool_at(settings, "encodeUrl").unwrap_or(true));
    request.follow_redirects = Some(bool_at(settings, "followRedirects").unwrap_or(true));
    let max_redirects = match settings.get("maxRedirects") {
        Some(Value::Number(number)) => number
            .as_f64()
            .filter(|value| value.is_finite() && *value >= 0.0)
            .map(|value| value.trunc() as u32),
        _ => None,
    };
    request.max_redirects = Some(max_redirects.unwrap_or(5));
    let timeout = settings.get("timeout");
    if timeout.and_then(Value::as_str) == Some("inherit") {
        request.timeout_inherit = true;
        request.timeout_ms = None;
    } else {
        request.timeout_inherit = false;
        let value = match timeout {
            Some(Value::Number(number)) => number
                .as_f64()
                .filter(|value| value.is_finite() && *value >= 0.0)
                .and_then(|value| u64::try_from(value.trunc() as u64).ok()),
            _ => None,
        };
        request.timeout_ms = Some(value.unwrap_or(0));
    }
    request.keep_alive_ms = i64_at(settings, "keepAliveInterval")
        .and_then(|value| u64::try_from(value).ok())
        .filter(|value| *value > 0);
    request.verify_tls = bool_at(settings, "verifyTls");
    request.forward_authorization_header =
        Some(bool_at(settings, "forwardAuthorizationHeader").unwrap_or(true));
    request.omit_headers = settings
        .get("omitHeaders")
        .and_then(Value::as_sequence)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::trim))
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
}

// ---------------------------------------------------------------------------
// Request writing
// ---------------------------------------------------------------------------

pub fn write_request(request: &Request) -> String {
    let mut doc = request
        .extra_yml
        .clone()
        .filter(Value::is_mapping)
        .unwrap_or_else(|| Value::Mapping(Mapping::new()));
    let root = root_mut(&mut doc);
    // Requests are always http items now; drop a stale graphql block so a
    // collection written by another tool does not keep one around.
    root.remove("graphql");
    let ws = request.kind == RequestKind::Ws;
    {
        let info = ensure_sub(root, "info");
        let name = request.name.trim();
        set_str(
            info,
            "name",
            if name.is_empty() {
                "Untitled Request"
            } else {
                name
            },
        );
        set_str(info, "type", if ws { "websocket" } else { "http" });
        match request.seq {
            Some(seq) => {
                info.insert("seq".into(), Value::from(seq));
            }
            None => {
                info.remove("seq");
            }
        }
        set_seq(info, "tags", string_list(&request.tags));
    }
    if ws {
        // A WebSocket item's URL, headers, messages and auth live in a
        // `websocket` section; it has no HTTP method, params or body mode.
        root.remove("http");
        let section = ensure_sub(root, "websocket");
        set_str(section, "url", &request.url);
        write_headers(section, &request.headers);
        write_ws_messages(section, &request.ws_messages);
        write_auth(
            section,
            request.auth_mode,
            &request.auth_fields,
            &request.extra_auth,
        );
    } else {
        root.remove("websocket");
        let section = ensure_sub(root, "http");
        let method = request.method.trim();
        set_str(
            section,
            "method",
            if method.is_empty() { "GET" } else { method },
        );
        set_str(section, "url", &request.url);
        write_headers(section, &request.headers);
        write_params(section, &request.query, &request.path_params);
        write_body(section, request);
        write_auth(
            section,
            request.auth_mode,
            &request.auth_fields,
            &request.extra_auth,
        );
    }
    {
        let empty = {
            let runtime = ensure_sub(root, "runtime");
            write_variables(runtime, &request.vars_pre);
            write_scripts(
                runtime,
                &request.script_pre,
                &request.script_post,
                &request.tests,
            );
            write_actions(runtime, &request.vars_post);
            write_assertions(runtime, &request.asserts);
            runtime.is_empty()
        };
        if empty {
            root.remove("runtime");
        }
    }
    if ws {
        // The official WS settings carry only the timeout and the keep-alive
        // interval; the HTTP options below do not apply to a socket. A new
        // request has neither, and gets no settings block, like the
        // official writer.
        let empty = {
            let settings = ensure_sub(root, "settings");
            match (request.timeout_ms, request.keep_alive_ms) {
                (None, None) => {
                    settings.remove("timeout");
                    settings.remove("keepAliveInterval");
                    settings.is_empty()
                }
                (timeout, keep_alive) => {
                    settings.insert("timeout".into(), Value::from(timeout.unwrap_or(0)));
                    settings.insert(
                        "keepAliveInterval".into(),
                        Value::from(keep_alive.unwrap_or(0)),
                    );
                    false
                }
            }
        };
        if empty {
            root.remove("settings");
        }
    } else {
        let settings = ensure_sub(root, "settings");
        settings.remove("keepAliveInterval");
        settings.insert(
            "encodeUrl".into(),
            Value::Bool(request.encode_url.unwrap_or(true)),
        );
        if request.timeout_inherit {
            settings.insert("timeout".into(), Value::String("inherit".into()));
        } else {
            let timeout = request
                .timeout_ms
                .filter(|value| *value > 0)
                .map(Value::from)
                .unwrap_or_else(|| Value::from(0));
            settings.insert("timeout".into(), timeout);
        }
        settings.insert(
            "followRedirects".into(),
            Value::Bool(request.follow_redirects.unwrap_or(true)),
        );
        settings.insert(
            "maxRedirects".into(),
            Value::from(request.max_redirects.unwrap_or(5)),
        );
        settings.insert(
            "forwardAuthorizationHeader".into(),
            Value::Bool(request.forward_authorization_header.unwrap_or(true)),
        );
        let omit_headers: Vec<Value> = request
            .omit_headers
            .iter()
            .map(|header| header.trim())
            .filter(|header| !header.is_empty())
            .map(|header| Value::String(header.to_string()))
            .collect();
        if omit_headers.is_empty() {
            settings.remove("omitHeaders");
        } else {
            settings.insert("omitHeaders".into(), Value::Sequence(omit_headers));
        }
        match request.verify_tls {
            Some(verify) => {
                settings.insert("verifyTls".into(), Value::Bool(verify));
            }
            None => {
                settings.remove("verifyTls");
            }
        }
    }
    if request.docs.trim().is_empty() {
        root.remove("docs");
    } else {
        set_str(root, "docs", &request.docs);
    }
    write_examples(root, &request.examples);
    to_yaml(&doc)
}

fn write_headers(section: &mut Mapping, headers: &[KeyValue]) {
    let items: Vec<Value> = headers
        .iter()
        .map(|header| {
            let mut entry = Mapping::new();
            set_str(&mut entry, "name", &header.key);
            set_str(&mut entry, "value", &header.value);
            if let Some(description) = &header.description {
                set_str(&mut entry, "description", description);
            }
            if !header.enabled {
                entry.insert("disabled".into(), Value::Bool(true));
            }
            Value::Mapping(entry)
        })
        .collect();
    set_seq(section, "headers", items);
}

/// Writes `websocket.message`: a flat message for a single unnamed one and
/// named variants otherwise, as the official serializer chooses.
fn write_ws_messages(section: &mut Mapping, messages: &[WsMessage]) {
    if messages.is_empty() {
        section.remove("message");
        return;
    }
    // The official writer's fallback for a message without a type.
    let kind_of = |message: &WsMessage| {
        let kind = message.kind.trim();
        if kind.is_empty() {
            "text".to_string()
        } else {
            kind.to_string()
        }
    };
    let flat = messages.len() == 1
        && messages[0].name.trim().is_empty()
        && !messages[0].selected
        && !messages[0].content.trim().is_empty();
    if flat {
        let message = &messages[0];
        let mut entry = Mapping::new();
        set_str(&mut entry, "type", &kind_of(message));
        set_str(&mut entry, "data", &message.content);
        section.insert("message".into(), Value::Mapping(entry));
        return;
    }
    let items: Vec<Value> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| {
            let mut entry = Mapping::new();
            let name = if message.name.trim().is_empty() {
                format!("message {}", index + 1)
            } else {
                message.name.clone()
            };
            set_str(&mut entry, "title", &name);
            entry.insert("selected".into(), Value::Bool(message.selected));
            let mut payload = Mapping::new();
            set_str(&mut payload, "type", &kind_of(message));
            set_str(&mut payload, "data", &message.content);
            entry.insert("message".into(), Value::Mapping(payload));
            Value::Mapping(entry)
        })
        .collect();
    section.insert("message".into(), Value::Sequence(items));
}

fn write_params(section: &mut Mapping, query: &[KeyValue], path: &[KeyValue]) {
    let mut items = Vec::new();
    for (list, kind) in [(query, "query"), (path, "path")] {
        for param in list {
            let mut entry = Mapping::new();
            set_str(&mut entry, "name", &param.key);
            set_str(&mut entry, "value", &param.value);
            set_str(&mut entry, "type", kind);
            if let Some(description) = &param.description {
                set_str(&mut entry, "description", description);
            }
            if !param.enabled {
                entry.insert("disabled".into(), Value::Bool(true));
            }
            items.push(Value::Mapping(entry));
        }
    }
    set_seq(section, "params", items);
}

fn write_body(section: &mut Mapping, request: &Request) {
    match request.body_kind {
        BodyKind::None => {
            section.remove("body");
        }
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            let mut body = Mapping::new();
            set_str(&mut body, "type", request.body_kind.token());
            set_str(&mut body, "data", &request.body_text);
            section.insert("body".into(), Value::Mapping(body));
        }
        BodyKind::FormUrlEncoded => {
            let items: Vec<Value> = request
                .body_form
                .iter()
                .map(|row| {
                    let mut entry = Mapping::new();
                    set_str(&mut entry, "name", &row.key);
                    set_str(&mut entry, "value", &row.value);
                    if let Some(description) = &row.description {
                        set_str(&mut entry, "description", description);
                    }
                    if !row.enabled {
                        entry.insert("disabled".into(), Value::Bool(true));
                    }
                    Value::Mapping(entry)
                })
                .collect();
            let mut body = Mapping::new();
            set_str(&mut body, "type", "form-urlencoded");
            body.insert("data".into(), Value::Sequence(items));
            section.insert("body".into(), Value::Mapping(body));
        }
        BodyKind::MultipartForm => {
            let items: Vec<Value> = request
                .body_form
                .iter()
                .map(|row| {
                    let mut entry = Mapping::new();
                    set_str(&mut entry, "name", &row.key);
                    let value = FormValue::of(row);
                    match value.content {
                        FormContent::Files(paths) => {
                            set_str(&mut entry, "type", "file");
                            entry.insert(
                                "value".into(),
                                Value::Sequence(
                                    paths
                                        .iter()
                                        .map(|path| Value::String((*path).to_string()))
                                        .collect(),
                                ),
                            );
                        }
                        FormContent::Text(text) => {
                            set_str(&mut entry, "type", "text");
                            set_str(&mut entry, "value", text);
                        }
                    }
                    if let Some(content_type) = value.content_type {
                        set_str(&mut entry, "contentType", content_type);
                    }
                    if let Some(description) = &row.description {
                        set_str(&mut entry, "description", description);
                    }
                    if !row.enabled {
                        entry.insert("disabled".into(), Value::Bool(true));
                    }
                    Value::Mapping(entry)
                })
                .collect();
            let mut body = Mapping::new();
            set_str(&mut body, "type", "multipart-form");
            body.insert("data".into(), Value::Sequence(items));
            section.insert("body".into(), Value::Mapping(body));
        }
        BodyKind::File => {
            let items: Vec<Value> = request
                .body_form
                .iter()
                .map(|row| {
                    let mut entry = Mapping::new();
                    let (path, content_type) = file_row(row);
                    set_str(&mut entry, "filePath", &path);
                    set_str(
                        &mut entry,
                        "contentType",
                        content_type.as_deref().unwrap_or(""),
                    );
                    entry.insert("selected".into(), Value::Bool(row.enabled));
                    if let Some(description) = &row.description {
                        set_str(&mut entry, "description", description);
                    }
                    Value::Mapping(entry)
                })
                .collect();
            let mut body = Mapping::new();
            set_str(&mut body, "type", "file");
            body.insert("data".into(), Value::Sequence(items));
            section.insert("body".into(), Value::Mapping(body));
        }
    }
}

fn write_variables(m: &mut Mapping, variables: &[KeyValue]) {
    let items: Vec<Value> = variables
        .iter()
        .map(|variable| {
            let mut entry = Mapping::new();
            set_str(&mut entry, "name", &variable.key);
            match &variable.kind {
                Some(kind) if kind != "string" && !kind.is_empty() => {
                    let mut typed = Mapping::new();
                    set_str(&mut typed, "type", kind);
                    set_str(&mut typed, "data", &variable.value);
                    entry.insert("value".into(), Value::Mapping(typed));
                }
                _ => {
                    set_str(&mut entry, "value", &variable.value);
                }
            }
            if let Some(description) = &variable.description {
                set_str(&mut entry, "description", description);
            }
            if !variable.enabled {
                entry.insert("disabled".into(), Value::Bool(true));
            }
            Value::Mapping(entry)
        })
        .collect();
    set_seq(m, "variables", items);
}

fn write_scripts(m: &mut Mapping, pre: &str, post: &str, tests: &str) {
    let mut items = Vec::new();
    let mut push = |kind: &str, code: &str| {
        if code.trim().is_empty() {
            return;
        }
        let mut entry = Mapping::new();
        set_str(&mut entry, "type", kind);
        set_str(&mut entry, "code", code);
        items.push(Value::Mapping(entry));
    };
    push("before-request", pre);
    push("after-response", post);
    push("tests", tests);
    set_seq(m, "scripts", items);
}

fn write_assertions(m: &mut Mapping, assertions: &[KeyValue]) {
    let items: Vec<Value> = assertions
        .iter()
        .map(|assertion| {
            let (operator, value) = split_assertion(&assertion.value);
            let mut entry = Mapping::new();
            set_str(&mut entry, "expression", &assertion.key);
            set_str(&mut entry, "operator", operator);
            if let Some(value) = value {
                set_str(&mut entry, "value", value);
            }
            if let Some(description) = &assertion.description {
                set_str(&mut entry, "description", description);
            }
            if !assertion.enabled {
                entry.insert("disabled".into(), Value::Bool(true));
            }
            Value::Mapping(entry)
        })
        .collect();
    set_seq(m, "assertions", items);
}

/// Splits a stored value such as `eq 200` into operator and operand with the
/// official operator table, so YAML writes stay valid: unknown first words
/// become `eq` with the whole string, unary operators omit the value.
fn split_assertion(value: &str) -> (String, Option<String>) {
    let (operator, operand) = crate::assertion::Operator::parse(value);
    if operator.is_unary() {
        return (operator.as_str().to_string(), None);
    }
    (operator.as_str().to_string(), Some(operand.to_string()))
}

fn is_post_response_set(action: &Value) -> bool {
    let Some(action) = action.as_mapping() else {
        return false;
    };
    str_at(action, "type") == Some("set-variable")
        && str_at(action, "phase") == Some("after-response")
}

fn write_actions(m: &mut Mapping, variables: &[KeyValue]) {
    let mut items: Vec<Value> = m
        .get("actions")
        .and_then(Value::as_sequence)
        .map(|actions| {
            actions
                .iter()
                .filter(|action| !is_post_response_set(action))
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    items.extend(variables.iter().map(|variable| {
        let mut action = Mapping::new();
        set_str(&mut action, "type", "set-variable");
        set_str(&mut action, "phase", "after-response");
        let mut selector = Mapping::new();
        set_str(&mut selector, "expression", &variable.value);
        set_str(&mut selector, "method", "jsonq");
        action.insert("selector".into(), Value::Mapping(selector));
        let mut target = Mapping::new();
        set_str(&mut target, "name", &variable.key);
        set_str(
            &mut target,
            "scope",
            if variable.local { "request" } else { "runtime" },
        );
        action.insert("variable".into(), Value::Mapping(target));
        if let Some(description) = &variable.description {
            set_str(&mut action, "description", description);
        }
        if !variable.enabled {
            action.insert("disabled".into(), Value::Bool(true));
        }
        Value::Mapping(action)
    }));
    set_seq(m, "actions", items);
}

// ---------------------------------------------------------------------------
// Auth
// ---------------------------------------------------------------------------

const AUTH_TYPES: &[&str] = &[
    "basic",
    "bearer",
    "apikey",
    "digest",
    "ntlm",
    "wsse",
    "awsv4",
    "oauth1",
    "oauth2",
    "akamai-edgegrid",
];

fn parse_auth_value(
    value: Option<&Value>,
    mode: &mut AuthMode,
    fields: &mut Vec<KeyValue>,
    extra_auth: &mut Vec<(String, Vec<KeyValue>)>,
) {
    let Some(value) = value else {
        // In OpenCollection a missing auth block means "no auth"; inheritance
        // is written explicitly as `auth: inherit`.
        *mode = AuthMode::None;
        return;
    };
    match value {
        Value::String(text) if text == "inherit" => {
            *mode = AuthMode::Inherit;
            return;
        }
        Value::Mapping(auth) => {
            let auth_type = string_at(auth, "type");
            let push = |fields: &mut Vec<KeyValue>, key: &str| {
                if let Some(value) = auth.get(key) {
                    let value = scalar(value);
                    if !value.is_empty() {
                        fields.push(KeyValue::new(key, value));
                    }
                }
            };
            match auth_type.as_str() {
                "basic" => {
                    *mode = AuthMode::Basic;
                    push(fields, "username");
                    push(fields, "password");
                }
                "bearer" => {
                    *mode = AuthMode::Bearer;
                    push(fields, "token");
                }
                "digest" => {
                    *mode = AuthMode::Digest;
                    push(fields, "username");
                    push(fields, "password");
                }
                "ntlm" => {
                    *mode = AuthMode::Ntlm;
                    push(fields, "username");
                    push(fields, "password");
                    push(fields, "domain");
                }
                "wsse" => {
                    *mode = AuthMode::Wsse;
                    push(fields, "username");
                    push(fields, "password");
                }
                "apikey" => {
                    *mode = AuthMode::ApiKey;
                    push(fields, "key");
                    push(fields, "value");
                    if let Some(placement) = str_at(auth, "placement") {
                        let placement = match placement {
                            "query" => "queryparams",
                            other => other,
                        };
                        fields.push(KeyValue::new("placement", placement));
                    }
                }
                "awsv4" => {
                    *mode = AuthMode::AwsV4;
                    for key in [
                        "accessKeyId",
                        "secretAccessKey",
                        "sessionToken",
                        "service",
                        "region",
                        "profileName",
                    ] {
                        push(fields, key);
                    }
                }
                "akamai-edgegrid" => {
                    *mode = AuthMode::EdgeGrid;
                    for key in [
                        "accessToken",
                        "clientToken",
                        "clientSecret",
                        "nonce",
                        "timestamp",
                        "baseURL",
                        "headersToSign",
                    ] {
                        push(fields, key);
                    }
                    if let Some(size) = i64_at(auth, "maxBodySize") {
                        fields.push(KeyValue::new("maxBodySize", size.to_string()));
                    }
                }
                "oauth1" => {
                    *mode = AuthMode::Oauth1;
                    // Normalized to the official `.bru` spellings, so the
                    // editor and the runner see one set of keys regardless
                    // of the source format.
                    for (yaml_key, bru_key) in [
                        ("consumerKey", "consumer_key"),
                        ("consumerSecret", "consumer_secret"),
                        ("accessToken", "access_token"),
                        ("accessTokenSecret", "token_secret"),
                        ("callbackUrl", "callback_url"),
                        ("verifier", "verifier"),
                        ("signatureMethod", "signature_method"),
                        ("timestamp", "timestamp"),
                        ("nonce", "nonce"),
                        ("version", "version"),
                        ("realm", "realm"),
                    ] {
                        if let Some(value) = str_at(auth, yaml_key) {
                            fields.push(KeyValue::new(bru_key, value));
                        }
                    }
                    if let Some(placement) = str_at(auth, "placement") {
                        fields.push(KeyValue::new("placement", placement));
                    }
                    if let Some(private_key) = auth.get("privateKey") {
                        if let Value::Mapping(key) = private_key {
                            let value = string_at(key, "value");
                            let kind = string_at(key, "type");
                            if !value.is_empty() {
                                let wire = if kind.eq_ignore_ascii_case("file")
                                    && !value.starts_with("@file(")
                                {
                                    format!("@file({value})")
                                } else {
                                    value
                                };
                                fields.push(KeyValue::new("private_key", wire));
                                fields.push(KeyValue::new(
                                    "privateKeyType",
                                    if kind.is_empty() { "text" } else { &kind },
                                ));
                            }
                        } else {
                            let value = scalar(private_key);
                            if !value.is_empty() {
                                fields.push(KeyValue::new("private_key", value));
                                fields.push(KeyValue::new("privateKeyType", "text"));
                            }
                        }
                    }
                    if let Some(include) = bool_at(auth, "includeBodyHash") {
                        fields.push(KeyValue::new("include_body_hash", include.to_string()));
                    }
                }
                "oauth2" => {
                    *mode = AuthMode::OAuth2;
                    parse_oauth2(auth, fields);
                    parse_oauth2_additional(auth, extra_auth);
                }
                _ => {
                    *mode = AuthMode::None;
                }
            }
        }
        _ => {
            *mode = AuthMode::None;
        }
    }
}

fn parse_oauth2(auth: &Mapping, fields: &mut Vec<KeyValue>) {
    let mut push = |key: &str, value: String| {
        if !value.is_empty() {
            fields.push(KeyValue::new(key, value));
        }
    };
    let flow = string_at(auth, "flow");
    let grant = match flow.as_str() {
        "client_credentials" => "client_credentials",
        "resource_owner_password_credentials" => "password",
        "implicit" => "implicit",
        _ => "authorization_code",
    };
    push("grant_type", grant.to_string());
    push("access_token_url", string_at(auth, "accessTokenUrl"));
    push("refresh_token_url", string_at(auth, "refreshTokenUrl"));
    push("authorization_url", string_at(auth, "authorizationUrl"));
    push("callback_url", string_at(auth, "callbackUrl"));
    push("scope", string_at(auth, "scope"));
    push("state", string_at(auth, "state"));
    if let Some(credentials) = sub(auth, "credentials") {
        push("client_id", string_at(credentials, "clientId"));
        push("client_secret", string_at(credentials, "clientSecret"));
        push("credentials_placement", string_at(credentials, "placement"));
    }
    if let Some(owner) = sub(auth, "resourceOwner") {
        push("username", string_at(owner, "username"));
        push("password", string_at(owner, "password"));
    }
    if let Some(token) = sub(auth, "tokenConfig") {
        push("credentials_id", string_at(token, "id"));
        push("token_source", string_at(token, "source"));
        if let Some(placement) = sub(token, "placement") {
            if placement.contains_key("header") {
                push("token_placement", "header".to_string());
                push("token_header_prefix", string_at(placement, "header"));
            } else if placement.contains_key("query") {
                push("token_placement", "url".to_string());
                push("token_query_key", string_at(placement, "query"));
            }
        }
    }
    if let Some(settings) = sub(auth, "settings") {
        if let Some(fetch) = bool_at(settings, "autoFetchToken") {
            push("auto_fetch_token", fetch.to_string());
        }
        if let Some(refresh) = bool_at(settings, "autoRefreshToken") {
            push("auto_refresh_token", refresh.to_string());
        }
    }
    if let Some(pkce) = auth.get("pkce") {
        let enabled = match pkce {
            Value::Mapping(map) => bool_at(map, "disabled") != Some(true),
            Value::Bool(flag) => *flag,
            _ => true,
        };
        push("pkce", enabled.to_string());
    }
}

/// Reads the OpenCollection `additionalParameters` lists of an OAuth2 auth
/// block into the extra auth sections the `.bru` model uses for them.
fn parse_oauth2_additional(auth: &Mapping, extra_auth: &mut Vec<(String, Vec<KeyValue>)>) {
    let Some(additional) = sub(auth, "additionalParameters") else {
        return;
    };
    for (yaml_key, request_token) in [
        ("authorizationRequest", "auth_req"),
        ("accessTokenRequest", "access_token_req"),
        ("refreshTokenRequest", "refresh_token_req"),
    ] {
        let Some(items) = additional.get(yaml_key).and_then(Value::as_sequence) else {
            continue;
        };
        for item in items {
            let Value::Mapping(item) = item else {
                continue;
            };
            let name = string_at(item, "name");
            if name.trim().is_empty() {
                continue;
            }
            let send_in = match string_at(item, "placement").as_str() {
                "header" => "headers",
                "query" => "queryparams",
                "body" => "body",
                _ => continue,
            };
            let token = format!("oauth2:additional_params:{request_token}:{send_in}");
            let fields =
                if let Some((_, fields)) = extra_auth.iter_mut().find(|(name, _)| name == &token) {
                    fields
                } else {
                    extra_auth.push((token, Vec::new()));
                    &mut extra_auth.last_mut().expect("pushed above").1
                };
            fields.push(KeyValue::new(name.trim(), string_at(item, "value")));
        }
    }
}

fn write_auth(
    section: &mut Mapping,
    mode: AuthMode,
    fields: &[KeyValue],
    extra_auth: &[(String, Vec<KeyValue>)],
) {
    let raw = section.remove("auth");
    if mode == AuthMode::None {
        // Keep an auth block this app does not understand instead of dropping it.
        let unknown = raw
            .as_ref()
            .and_then(Value::as_mapping)
            .and_then(|auth| str_at(auth, "type"))
            .is_some_and(|auth_type| !AUTH_TYPES.contains(&auth_type));
        if unknown {
            if let Some(raw) = raw {
                section.insert("auth".into(), raw);
            }
        }
        return;
    }
    if mode == AuthMode::Inherit {
        section.insert("auth".into(), Value::String("inherit".into()));
        return;
    }
    let auth_type = mode.token();
    let known: &[&str] = match mode {
        AuthMode::Basic | AuthMode::Digest | AuthMode::Wsse => &["username", "password"],
        AuthMode::Bearer => &["token"],
        AuthMode::ApiKey => &["key", "value", "placement"],
        AuthMode::Ntlm => &["username", "password", "domain"],
        AuthMode::AwsV4 => &[
            "accessKeyId",
            "secretAccessKey",
            "sessionToken",
            "service",
            "region",
            "profileName",
        ],
        AuthMode::Oauth1 => &[
            "consumerKey",
            "consumerSecret",
            "accessToken",
            "accessTokenSecret",
            "callbackUrl",
            "verifier",
            "signatureMethod",
            "privateKey",
            "timestamp",
            "nonce",
            "version",
            "realm",
            "placement",
            "includeBodyHash",
        ],
        AuthMode::OAuth2 => &[
            "flow",
            "accessTokenUrl",
            "refreshTokenUrl",
            "authorizationUrl",
            "callbackUrl",
            "credentials",
            "resourceOwner",
            "scope",
            "state",
            "pkce",
            "tokenConfig",
            "settings",
            "additionalParameters",
        ],
        AuthMode::EdgeGrid => &[
            "accessToken",
            "clientToken",
            "clientSecret",
            "nonce",
            "timestamp",
            "baseURL",
            "headersToSign",
            "maxBodySize",
        ],
        _ => &[],
    };
    let mut auth = match raw {
        Some(Value::Mapping(mut existing)) if str_at(&existing, "type") == Some(auth_type) => {
            for key in known {
                existing.remove(*key);
            }
            existing
        }
        _ => Mapping::new(),
    };
    auth.insert("type".into(), Value::String(auth_type.to_string()));
    let put = |auth: &mut Mapping, key: &str| {
        if field_present(fields, key) {
            set_str(auth, key, field(fields, key));
        }
    };
    match mode {
        AuthMode::Basic | AuthMode::Digest | AuthMode::Wsse => {
            put(&mut auth, "username");
            put(&mut auth, "password");
        }
        AuthMode::Bearer => put(&mut auth, "token"),
        AuthMode::ApiKey => {
            put(&mut auth, "key");
            put(&mut auth, "value");
            match field(fields, "placement").as_str() {
                "queryparams" | "query" => set_str(&mut auth, "placement", "query"),
                "header" | "" => set_str(&mut auth, "placement", "header"),
                other => set_str(&mut auth, "placement", other),
            }
        }
        AuthMode::Ntlm => {
            put(&mut auth, "username");
            put(&mut auth, "password");
            put(&mut auth, "domain");
        }
        AuthMode::AwsV4 => {
            for key in [
                "accessKeyId",
                "secretAccessKey",
                "sessionToken",
                "service",
                "region",
                "profileName",
            ] {
                put(&mut auth, key);
            }
        }
        AuthMode::Oauth1 => {
            // The fields live under the official `.bru` spellings since the
            // normalization on parse; the YAML side keeps camelCase.
            let put_any = |auth: &mut Mapping, yaml_key: &str, sources: &[&str]| {
                let value = field_any(fields, sources);
                if !value.is_empty() {
                    set_str(auth, yaml_key, &value);
                }
            };
            put_any(&mut auth, "consumerKey", &["consumer_key", "consumerKey"]);
            put_any(
                &mut auth,
                "consumerSecret",
                &["consumer_secret", "consumerSecret"],
            );
            put_any(&mut auth, "accessToken", &["access_token", "accessToken"]);
            put_any(
                &mut auth,
                "accessTokenSecret",
                &["token_secret", "accessTokenSecret"],
            );
            put_any(
                &mut auth,
                "signatureMethod",
                &["signature_method", "signatureMethod"],
            );
            put_any(&mut auth, "placement", &["placement", "add_params_to"]);
            for (yaml_key, source) in [
                ("callbackUrl", "callback_url"),
                ("verifier", "verifier"),
                ("timestamp", "timestamp"),
                ("nonce", "nonce"),
                ("version", "version"),
                ("realm", "realm"),
            ] {
                put_any(&mut auth, yaml_key, &[source]);
            }
            let private_key = field_any(fields, &["private_key", "privateKey"]);
            if !private_key.is_empty() {
                let (value, inferred_type) = private_key
                    .strip_prefix("@file(")
                    .and_then(|rest| rest.strip_suffix(')'))
                    .map(|path| (path.to_string(), "file"))
                    .unwrap_or((private_key.clone(), "text"));
                let key_type = field(fields, "privateKeyType");
                let mut key = Mapping::new();
                set_str(
                    &mut key,
                    "type",
                    if key_type.is_empty() {
                        inferred_type
                    } else {
                        key_type.as_str()
                    },
                );
                set_str(&mut key, "value", value.as_str());
                auth.insert("privateKey".into(), Value::Mapping(key));
            }
            let include = field_any(fields, &["include_body_hash", "includeBodyHash"]);
            match include.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" => {
                    auth.insert("includeBodyHash".into(), Value::Bool(true));
                }
                "false" | "0" | "no" => {
                    auth.insert("includeBodyHash".into(), Value::Bool(false));
                }
                _ => {}
            }
        }
        AuthMode::OAuth2 => write_oauth2(&mut auth, fields, extra_auth),
        AuthMode::EdgeGrid => {
            for key in [
                "accessToken",
                "clientToken",
                "clientSecret",
                "nonce",
                "timestamp",
                "baseURL",
                "headersToSign",
            ] {
                put(&mut auth, key);
            }
            if let Ok(size) = field(fields, "maxBodySize").parse::<i64>() {
                auth.insert("maxBodySize".into(), Value::from(size));
            }
        }
        _ => {}
    }
    section.insert("auth".into(), Value::Mapping(auth));
}

fn write_oauth2(auth: &mut Mapping, fields: &[KeyValue], extra_auth: &[(String, Vec<KeyValue>)]) {
    let grant = field(fields, "grant_type");
    let flow = match grant.as_str() {
        "client_credentials" => "client_credentials",
        "password" => "resource_owner_password_credentials",
        "implicit" => "implicit",
        _ => "authorization_code",
    };
    set_str(auth, "flow", flow);
    let put = |auth: &mut Mapping, yaml_key: &str, field_key: &str| {
        let value = field(fields, field_key);
        if value.is_empty() {
            auth.remove(yaml_key);
        } else {
            set_str(auth, yaml_key, value);
        }
    };
    put(auth, "accessTokenUrl", "access_token_url");
    put(auth, "refreshTokenUrl", "refresh_token_url");
    put(auth, "authorizationUrl", "authorization_url");
    put(auth, "callbackUrl", "callback_url");
    put(auth, "scope", "scope");
    put(auth, "state", "state");

    let client_id = field(fields, "client_id");
    let client_secret = field(fields, "client_secret");
    let placement = field(fields, "credentials_placement");
    if client_id.is_empty() && client_secret.is_empty() && placement.is_empty() {
        auth.remove("credentials");
    } else {
        let mut credentials = sub(auth, "credentials").cloned().unwrap_or_default();
        for (key, value) in [
            ("clientId", client_id),
            ("clientSecret", client_secret),
            ("placement", placement),
        ] {
            if value.is_empty() {
                credentials.remove(key);
            } else {
                set_str(&mut credentials, key, value);
            }
        }
        auth.insert("credentials".into(), Value::Mapping(credentials));
    }

    if flow == "resource_owner_password_credentials" {
        let mut owner = sub(auth, "resourceOwner").cloned().unwrap_or_default();
        for (key, value) in [
            ("username", field(fields, "username")),
            ("password", field(fields, "password")),
        ] {
            if value.is_empty() {
                owner.remove(key);
            } else {
                set_str(&mut owner, key, value);
            }
        }
        if owner.is_empty() {
            auth.remove("resourceOwner");
        } else {
            auth.insert("resourceOwner".into(), Value::Mapping(owner));
        }
    }

    if flow == "authorization_code" {
        match parse_bool_field(fields, "pkce") {
            Some(true) => {
                auth.insert("pkce".into(), Value::Mapping(Mapping::new()));
            }
            Some(false) => {
                let mut pkce = Mapping::new();
                pkce.insert("disabled".into(), Value::Bool(true));
                auth.insert("pkce".into(), Value::Mapping(pkce));
            }
            None => {
                auth.remove("pkce");
            }
        }
    }

    let credentials_id = field(fields, "credentials_id");
    let token_source = field(fields, "token_source");
    let token_placement = field(fields, "token_placement");
    if credentials_id.is_empty() && token_source.is_empty() && token_placement.is_empty() {
        auth.remove("tokenConfig");
    } else {
        let mut token = sub(auth, "tokenConfig").cloned().unwrap_or_default();
        if credentials_id.is_empty() {
            token.remove("id");
        } else {
            set_str(&mut token, "id", credentials_id);
        }
        if token_source.is_empty() {
            token.remove("source");
        } else {
            set_str(&mut token, "source", token_source);
        }
        token.remove("placement");
        if token_placement == "header" {
            let mut placement = Mapping::new();
            set_str(
                &mut placement,
                "header",
                field(fields, "token_header_prefix"),
            );
            token.insert("placement".into(), Value::Mapping(placement));
        } else if token_placement == "url" {
            let mut placement = Mapping::new();
            set_str(&mut placement, "query", field(fields, "token_query_key"));
            token.insert("placement".into(), Value::Mapping(placement));
        }
        auth.insert("tokenConfig".into(), Value::Mapping(token));
    }

    let auto_fetch = parse_bool_field(fields, "auto_fetch_token");
    let auto_refresh = parse_bool_field(fields, "auto_refresh_token");
    match (auto_fetch, auto_refresh) {
        (None, None) => {
            auth.remove("settings");
        }
        (fetch, refresh) => {
            let mut settings = sub(auth, "settings").cloned().unwrap_or_default();
            match fetch {
                Some(value) => {
                    settings.insert("autoFetchToken".into(), Value::Bool(value));
                }
                None => {
                    settings.remove("autoFetchToken");
                }
            }
            match refresh {
                Some(value) => {
                    settings.insert("autoRefreshToken".into(), Value::Bool(value));
                }
                None => {
                    settings.remove("autoRefreshToken");
                }
            }
            auth.insert("settings".into(), Value::Mapping(settings));
        }
    }
    write_oauth2_additional(auth, flow, extra_auth);
}

fn write_oauth2_additional(auth: &mut Mapping, flow: &str, extra_auth: &[(String, Vec<KeyValue>)]) {
    auth.remove("additionalParameters");
    let targets: &[(&str, &str)] = match flow {
        "authorization_code" => &[
            ("authorizationRequest", "auth_req"),
            ("accessTokenRequest", "access_token_req"),
            ("refreshTokenRequest", "refresh_token_req"),
        ],
        "implicit" => &[("authorizationRequest", "auth_req")],
        _ => &[
            ("accessTokenRequest", "access_token_req"),
            ("refreshTokenRequest", "refresh_token_req"),
        ],
    };
    let mut additional = Mapping::new();
    for (yaml_key, request_token) in targets {
        let mut items: Vec<Value> = Vec::new();
        for (send_in, placement) in [
            ("headers", "header"),
            ("queryparams", "query"),
            ("body", "body"),
        ] {
            let token = format!("oauth2:additional_params:{request_token}:{send_in}");
            for (_, fields) in extra_auth.iter().filter(|(name, _)| name == &token) {
                for field in fields {
                    let field_name = field.key.trim();
                    if field_name.is_empty() {
                        continue;
                    }
                    let mut row = Mapping::new();
                    set_str(&mut row, "name", field_name);
                    if !field.value.is_empty() {
                        set_str(&mut row, "value", field.value.as_str());
                    }
                    set_str(&mut row, "placement", placement);
                    items.push(Value::Mapping(row));
                }
            }
        }
        if !items.is_empty() {
            additional.insert((*yaml_key).into(), Value::Sequence(items));
        }
    }
    if !additional.is_empty() {
        auth.insert("additionalParameters".into(), Value::Mapping(additional));
    }
}

// ---------------------------------------------------------------------------
// Collection, folder and environment documents
// ---------------------------------------------------------------------------

/// Parses `opencollection.yml`: the collection config plus the request
/// defaults (headers, auth, variables, scripts, tests) and docs.
pub fn parse_collection(text: &str) -> (CollectionConfig, RequestDefaults) {
    let doc = new_doc(text);
    let mut config = CollectionConfig::default();
    let mut defaults = RequestDefaults::default();
    if let Some(root) = doc.as_mapping() {
        if let Some(info) = sub(root, "info") {
            config.name = string_at(info, "name");
            config.version = string_at(info, "version");
        }
        if config.name.trim().is_empty() {
            config.name = "Untitled Collection".to_string();
        }
        if let Some(request) = sub(root, "request") {
            parse_default_request(request, &mut defaults);
        }
        if let Some(docs) = root.get("docs") {
            defaults.docs = text_of(docs);
        }
        config.http = parse_collection_http(root);
        config.proxy = parse_collection_proxy(root);
        config.client_certificates = parse_collection_certs(root);
    }
    (config, defaults)
}

fn parse_collection_http(root: &Mapping) -> Option<HttpSettings> {
    // Official OpenCollection stores the collection's HTTP version in
    // `request.settings.http.httpVersion` (values auto / "1.1" / "2").
    let official = sub(root, "request")
        .and_then(|request| sub(request, "settings"))
        .and_then(|settings| sub(settings, "http"))
        .and_then(|http| {
            http.get("httpVersion")
                .or_else(|| http.get("version"))
                .and_then(|value| match value {
                    Value::String(text) => Some(text.clone()),
                    Value::Number(number) => Some(number.to_string()),
                    _ => None,
                })
        })
        .and_then(|version| normalize_http_version(&version).map(str::to_string));
    // Legacy APICat fields, read for backwards compatibility.
    let legacy = sub(root, "extensions")
        .and_then(|extensions| sub(extensions, "bruno"))
        .and_then(|bruno| sub(bruno, "http"))
        .and_then(|http| str_at(http, "version"))
        .or_else(|| {
            sub(root, "config")
                .and_then(|config| sub(config, "http"))
                .and_then(|http| str_at(http, "version"))
        })
        .and_then(|version| normalize_http_version(&version).map(str::to_string));
    let version = official.or(legacy)?;
    Some(HttpSettings {
        version: Some(version),
    })
}

fn parse_collection_proxy(root: &Mapping) -> Option<ProxyConfig> {
    let proxy = sub(root, "config").and_then(|config| sub(config, "proxy"))?;
    if let Some(settings) = sub(proxy, "config") {
        let inherit = bool_at(proxy, "inherit").unwrap_or(false);
        let disabled = bool_at(proxy, "disabled").unwrap_or(false);
        let auth = sub(settings, "auth");
        return Some(ProxyConfig {
            enabled: !inherit && !disabled,
            protocol: str_at(settings, "protocol")
                .filter(|protocol| !protocol.is_empty())
                .unwrap_or("http")
                .to_string(),
            hostname: string_at(settings, "hostname"),
            port: i64_at(settings, "port").and_then(|port| u16::try_from(port).ok()),
            auth: ProxyAuth {
                enabled: auth.is_some_and(|auth| bool_at(auth, "disabled") != Some(true)),
                username: auth
                    .map(|auth| string_at(auth, "username"))
                    .unwrap_or_default(),
                password: auth
                    .map(|auth| string_at(auth, "password"))
                    .unwrap_or_default(),
            },
            bypass_proxy: string_at(settings, "bypassProxy"),
        });
    }
    // A `bruno.json`-shaped proxy block, for hand-written files.
    let enabled = bool_at(proxy, "enabled")?;
    let auth = sub(proxy, "auth");
    Some(ProxyConfig {
        enabled,
        protocol: str_at(proxy, "protocol")
            .filter(|protocol| !protocol.is_empty())
            .unwrap_or("http")
            .to_string(),
        hostname: string_at(proxy, "hostname"),
        port: i64_at(proxy, "port").and_then(|port| u16::try_from(port).ok()),
        auth: ProxyAuth {
            enabled: auth.is_some_and(|auth| bool_at(auth, "enabled").unwrap_or(false)),
            username: auth
                .map(|auth| string_at(auth, "username"))
                .unwrap_or_default(),
            password: auth
                .map(|auth| string_at(auth, "password"))
                .unwrap_or_default(),
        },
        bypass_proxy: string_at(proxy, "bypassProxy"),
    })
}

fn parse_collection_certs(root: &Mapping) -> Option<ClientCertificateSettings> {
    let config = sub(root, "config")?;
    let list = list_at(config, "clientCertificates");
    if list.is_empty() {
        return None;
    }
    let certs: Vec<ClientCertificate> = rows(list)
        .map(|cert| {
            let cert_type = string_at(cert, "type");
            if cert_type == "pkcs12" || cert_type == "pfx" {
                ClientCertificate {
                    domain: string_at(cert, "domain"),
                    kind: "pfx".to_string(),
                    cert_file_path: String::new(),
                    key_file_path: String::new(),
                    pfx_file_path: string_at(cert, "pkcs12FilePath"),
                    passphrase: string_at(cert, "passphrase"),
                }
            } else {
                ClientCertificate {
                    domain: string_at(cert, "domain"),
                    kind: "cert".to_string(),
                    cert_file_path: string_at(cert, "certificateFilePath"),
                    key_file_path: string_at(cert, "privateKeyFilePath"),
                    pfx_file_path: String::new(),
                    passphrase: string_at(cert, "passphrase"),
                }
            }
        })
        .collect();
    if certs.is_empty() {
        None
    } else {
        Some(ClientCertificateSettings {
            enabled: true,
            certs,
        })
    }
}

fn parse_default_request(request: &Mapping, defaults: &mut RequestDefaults) {
    parse_headers(request, &mut defaults.headers);
    parse_auth_value(
        request.get("auth"),
        &mut defaults.auth_mode,
        &mut defaults.auth_fields,
        &mut defaults.extra_auth,
    );
    defaults.vars_pre = parse_variables(list_at(request, "variables"));
    defaults.vars_post = parse_actions(list_at(request, "actions"));
    for script in rows(list_at(request, "scripts")) {
        let code = string_at(script, "code");
        match string_at(script, "type").as_str() {
            "before-request" => defaults.script_pre = code,
            "after-response" => defaults.script_post = code,
            "tests" => defaults.tests = code,
            _ => {}
        }
    }
}

/// Parses `folder.yml`.
pub fn parse_folder(text: &str) -> RequestDefaults {
    let doc = new_doc(text);
    let mut defaults = RequestDefaults::default();
    if let Some(root) = doc.as_mapping() {
        if let Some(info) = sub(root, "info") {
            defaults.name = string_at(info, "name");
            defaults.seq = i64_at(info, "seq");
            defaults.tags = list_at(info, "tags")
                .iter()
                .map(scalar)
                .filter(|tag| !tag.is_empty())
                .collect();
        }
        if let Some(request) = sub(root, "request") {
            parse_default_request(request, &mut defaults);
        }
        if let Some(docs) = root.get("docs") {
            defaults.docs = text_of(docs);
        }
    }
    defaults.extra_yml = Some(doc);
    defaults
}

/// Writes `folder.yml` or the request defaults of `opencollection.yml`.
pub fn write_defaults(existing: &str, defaults: &RequestDefaults, is_collection: bool) -> String {
    let mut doc = defaults
        .extra_yml
        .clone()
        .filter(Value::is_mapping)
        .unwrap_or_else(|| new_doc(existing));
    let root = root_mut(&mut doc);
    if is_collection {
        if !root.contains_key("opencollection") {
            set_str(root, "opencollection", "1.0.0");
        }
        if !defaults.name.trim().is_empty() {
            let info = ensure_sub(root, "info");
            set_str(info, "name", defaults.name.trim());
        }
    } else {
        let info = ensure_sub(root, "info");
        set_str(
            info,
            "name",
            if defaults.name.trim().is_empty() {
                "Untitled Folder"
            } else {
                defaults.name.trim()
            },
        );
        set_str(info, "type", "folder");
        match defaults.seq {
            Some(seq) => {
                info.insert("seq".into(), Value::from(seq));
            }
            None => {
                info.remove("seq");
            }
        }
        // Folder tags cascade into the requests below them.
        set_seq(info, "tags", string_list(&defaults.tags));
    }
    {
        let empty = {
            let request = ensure_sub(root, "request");
            write_headers(request, &defaults.headers);
            write_auth(
                request,
                defaults.auth_mode,
                &defaults.auth_fields,
                &defaults.extra_auth,
            );
            write_variables(request, &defaults.vars_pre);
            write_scripts(
                request,
                &defaults.script_pre,
                &defaults.script_post,
                &defaults.tests,
            );
            write_actions(request, &defaults.vars_post);
            request.is_empty()
        };
        if empty {
            root.remove("request");
        }
    }
    if defaults.docs.trim().is_empty() {
        root.remove("docs");
    } else {
        let mut docs = Mapping::new();
        set_str(&mut docs, "content", &defaults.docs);
        set_str(&mut docs, "type", "text/markdown");
        root.insert("docs".into(), Value::Mapping(docs));
    }
    to_yaml(&doc)
}

/// Merges the collection config into `opencollection.yml`, keeping everything
/// else in the document (request defaults, docs, extensions) intact.
pub fn write_collection_config(existing: &str, config: &CollectionConfig) -> String {
    let mut doc = new_doc(existing);
    let root = root_mut(&mut doc);
    if !root.contains_key("opencollection") {
        set_str(root, "opencollection", "1.0.0");
    }
    {
        let info = ensure_sub(root, "info");
        set_str(
            info,
            "name",
            if config.name.trim().is_empty() {
                "Untitled Collection"
            } else {
                config.name.trim()
            },
        );
        if config.version.trim().is_empty() {
            info.remove("version");
        } else {
            set_str(info, "version", config.version.trim());
        }
    }
    {
        // Official OpenCollection: `request.settings.http.httpVersion`
        // (auto / "1.1" / "2"); inherit is written by omitting the slot.
        let version = config.http_version();
        let settings_empty = {
            let request = ensure_sub(root, "request");
            let settings = ensure_sub(request, "settings");
            match version {
                Some(version) => {
                    let http = ensure_sub(settings, "http");
                    set_str(http, "httpVersion", version);
                    false
                }
                None => {
                    settings.remove("http");
                    settings.is_empty()
                }
            }
        };
        if settings_empty {
            if let Some(request) = root.get_mut("request").and_then(Value::as_mapping_mut) {
                request.remove("settings");
            }
            let request_empty = root
                .get("request")
                .and_then(Value::as_mapping)
                .is_some_and(Mapping::is_empty);
            if request_empty {
                root.remove("request");
            }
        }
    }
    {
        // The legacy APICat extensions.bruno.http.version slot is migrated
        // into request.settings above and dropped on save.
        let empty = {
            let keep_extensions = if let Some(extensions) =
                root.get_mut("extensions").and_then(Value::as_mapping_mut)
            {
                if let Some(bruno) = extensions.get_mut("bruno").and_then(Value::as_mapping_mut) {
                    bruno.remove("http");
                    if bruno.is_empty() {
                        extensions.remove("bruno");
                    }
                }
                extensions.is_empty()
            } else {
                false
            };
            keep_extensions
        };
        if empty {
            root.remove("extensions");
        }
    }
    {
        let empty = {
            let config_map = ensure_sub(root, "config");
            match &config.proxy {
                Some(proxy) => {
                    config_map.insert("proxy".into(), proxy_value(proxy));
                }
                None => {
                    config_map.remove("proxy");
                }
            }
            match &config.client_certificates {
                Some(certs) if !certs.certs.is_empty() => {
                    config_map.insert(
                        "clientCertificates".into(),
                        Value::Sequence(certs.certs.iter().map(cert_value).collect()),
                    );
                }
                _ => {
                    config_map.remove("clientCertificates");
                }
            }
            config_map.is_empty()
        };
        if empty {
            root.remove("config");
        }
    }
    to_yaml(&doc)
}

fn proxy_value(proxy: &ProxyConfig) -> Value {
    let mut outer = Mapping::new();
    outer.insert("inherit".into(), Value::Bool(false));
    if !proxy.enabled {
        outer.insert("disabled".into(), Value::Bool(true));
    }
    let mut settings = Mapping::new();
    set_str(
        &mut settings,
        "protocol",
        if proxy.protocol.trim().is_empty() {
            "http"
        } else {
            proxy.protocol.trim()
        },
    );
    set_str(&mut settings, "hostname", proxy.hostname.trim());
    match proxy.port {
        Some(port) => {
            settings.insert("port".into(), Value::from(port));
        }
        None => {
            set_str(&mut settings, "port", "");
        }
    }
    let mut auth = Mapping::new();
    if !proxy.auth.enabled {
        auth.insert("disabled".into(), Value::Bool(true));
    }
    set_str(&mut auth, "username", &proxy.auth.username);
    set_str(&mut auth, "password", &proxy.auth.password);
    settings.insert("auth".into(), Value::Mapping(auth));
    set_str(&mut settings, "bypassProxy", proxy.bypass_proxy.trim());
    outer.insert("config".into(), Value::Mapping(settings));
    Value::Mapping(outer)
}

fn cert_value(cert: &ClientCertificate) -> Value {
    let mut entry = Mapping::new();
    set_str(&mut entry, "domain", &cert.domain);
    if cert.kind == "pfx" {
        set_str(&mut entry, "type", "pkcs12");
        set_str(&mut entry, "pkcs12FilePath", &cert.pfx_file_path);
    } else {
        set_str(&mut entry, "type", "pem");
        set_str(&mut entry, "certificateFilePath", &cert.cert_file_path);
        set_str(&mut entry, "privateKeyFilePath", &cert.key_file_path);
    }
    if !cert.passphrase.is_empty() {
        set_str(&mut entry, "passphrase", &cert.passphrase);
    }
    Value::Mapping(entry)
}

/// Renames the collection inside `opencollection.yml`.
pub fn rename_collection(existing: &str, new_name: &str) -> String {
    let mut doc = new_doc(existing);
    let root = root_mut(&mut doc);
    if !root.contains_key("opencollection") {
        set_str(root, "opencollection", "1.0.0");
    }
    let info = ensure_sub(root, "info");
    set_str(info, "name", new_name.trim());
    to_yaml(&doc)
}

// ---------------------------------------------------------------------------
// Environments
// ---------------------------------------------------------------------------

pub fn parse_environment(fallback_name: &str, text: &str) -> Environment {
    let doc = new_doc(text);
    let mut env = Environment {
        name: fallback_name.to_string(),
        ..Environment::default()
    };
    if let Some(root) = doc.as_mapping() {
        let name = string_at(root, "name");
        if !name.trim().is_empty() {
            env.name = name;
        }
        for entry in rows(list_at(root, "variables")) {
            let name = string_at(entry, "name");
            // Secret rows keep their value in `vars` (the value is masked in
            // the UI); `secrets` only marks which names are secret.
            if bool_at(entry, "secret") == Some(true) {
                env.secrets.push(crate::model::SecretVar {
                    name: name.clone(),
                    enabled: bool_at(entry, "disabled") != Some(true),
                });
            }
            let mut row = key_value(
                name,
                String::new(),
                bool_at(entry, "disabled") != Some(true),
                description_at(entry),
            );
            match entry.get("value") {
                Some(Value::Mapping(typed))
                    if typed.contains_key("type") || typed.contains_key("data") =>
                {
                    let data_type = string_at(typed, "type");
                    row.value = string_at(typed, "data");
                    if !data_type.is_empty() && data_type != "string" && data_type != "null" {
                        row.kind = Some(data_type);
                    }
                }
                Some(other) => row.value = scalar(other),
                None => {}
            }
            env.vars.push(row);
        }
    }
    env.extra_yml = Some(doc);
    env
}

pub fn write_environment(environment: &Environment) -> String {
    let mut doc = environment
        .extra_yml
        .clone()
        .filter(Value::is_mapping)
        .unwrap_or_else(|| Value::Mapping(Mapping::new()));
    let root = root_mut(&mut doc);
    set_str(
        root,
        "name",
        if environment.name.trim().is_empty() {
            "Untitled Environment"
        } else {
            environment.name.trim()
        },
    );
    let raw: Vec<Value> = root
        .get("variables")
        .and_then(Value::as_sequence)
        .cloned()
        .unwrap_or_default();
    let raw_by_name = |name: &str| -> Option<Mapping> {
        rows(&raw)
            .find(|entry| string_at(entry, "name") == name)
            .cloned()
    };
    let mut items = Vec::new();
    let mut used: HashSet<String> = HashSet::new();
    for variable in &environment.vars {
        let mut entry = raw_by_name(&variable.key).unwrap_or_default();
        used.insert(variable.key.clone());
        set_str(&mut entry, "name", &variable.key);
        // A variable listed in `secrets` keeps its `secret: true` marker, so
        // the value stays masked after a round trip. Its value lives in the
        // app-level secret store, never in the file.
        let secret = environment
            .secrets
            .iter()
            .find(|secret| secret.name == variable.key);
        if secret.is_some() {
            entry.insert("secret".into(), Value::Bool(true));
            entry.remove("value");
        } else {
            entry.remove("secret");
            match &variable.kind {
                Some(kind) if kind != "string" && !kind.is_empty() => {
                    let mut typed = Mapping::new();
                    set_str(&mut typed, "type", kind);
                    set_str(&mut typed, "data", &variable.value);
                    entry.insert("value".into(), Value::Mapping(typed));
                }
                _ => {
                    set_str(&mut entry, "value", &variable.value);
                }
            }
        }
        match &variable.description {
            Some(description) if !description.trim().is_empty() => {
                set_str(&mut entry, "description", description);
            }
            _ => {
                entry.remove("description");
            }
        }
        // A disabled secret stays disabled even when its value row is enabled.
        let enabled = variable.enabled && secret.is_none_or(|secret| secret.enabled);
        if enabled {
            entry.remove("disabled");
        } else {
            entry.insert("disabled".into(), Value::Bool(true));
        }
        items.push(Value::Mapping(entry));
    }
    for secret in &environment.secrets {
        if used.contains(&secret.name) {
            continue;
        }
        let mut entry = raw_by_name(&secret.name).unwrap_or_default();
        set_str(&mut entry, "name", &secret.name);
        entry.insert("secret".into(), Value::Bool(true));
        if secret.enabled {
            entry.remove("disabled");
        } else {
            entry.insert("disabled".into(), Value::Bool(true));
        }
        entry.remove("value");
        items.push(Value::Mapping(entry));
    }
    set_seq(root, "variables", items);
    to_yaml(&doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assertion_split_follows_the_official_operator_table() {
        assert_eq!(
            split_assertion("hello world"),
            ("eq".to_string(), Some("hello world".to_string()))
        );
        assert_eq!(
            split_assertion("eq 200"),
            ("eq".to_string(), Some("200".to_string()))
        );
        assert_eq!(
            split_assertion("notContains foo"),
            ("notContains".to_string(), Some("foo".to_string()))
        );
        assert_eq!(
            split_assertion("not contains foo"),
            ("notContains".to_string(), Some("foo".to_string()))
        );
        assert_eq!(split_assertion("isNull"), ("isNull".to_string(), None));
    }

    #[test]
    fn yaml_assertions_round_trip_operators_and_values() {
        let rows = vec![KeyValue::new("res.body.msg", "eq hello world")];
        let mut mapping = Mapping::new();
        write_assertions(&mut mapping, &rows);
        let list = mapping.get("assertions").unwrap().as_sequence().unwrap();
        let entry = list[0].as_mapping().unwrap();
        assert_eq!(string_at(entry, "operator"), "eq");
        assert_eq!(string_at(entry, "value"), "hello world");
    }

    const REQUEST: &str = r#"info:
  name: delayed body
  type: http
  seq: 2

http:
  method: GET
  url: "{{localhost}}/api/wait-for/body?time=1000"
  params:
    - name: time
      value: "1000"
      type: query

runtime:
  scripts:
    - type: tests
      code: |-
        test("x", function() {});
  assertions:
    - expression: res.status
      operator: eq
      value: "200"

settings:
  encodeUrl: true
  timeout: 0
  followRedirects: true
  maxRedirects: 5
  forwardAuthorizationHeader: true
"#;

    #[test]
    fn parses_an_official_request() {
        let request = parse_request(REQUEST).expect("request");
        assert_eq!(request.name, "delayed body");
        assert_eq!(request.seq, Some(2));
        assert_eq!(request.method, "GET");
        assert!(request.url.contains("/api/wait-for/body"));
        assert_eq!(request.query.len(), 1);
        assert_eq!(request.query[0].key, "time");
        assert!(request.tests.contains("test(\"x\""));
        assert_eq!(request.asserts[0].key, "res.status");
        assert_eq!(request.asserts[0].value, "eq 200");
        assert_eq!(request.max_redirects, Some(5));
        // A timeout of zero means no timeout, so it is kept.
        assert_eq!(request.timeout_ms, Some(0));
    }

    #[test]
    fn round_trips_a_request_and_keeps_unmodeled_settings() {
        let request = parse_request(REQUEST).expect("request");
        let text = write_request(&request);
        assert!(!text.starts_with("---"));
        assert!(text.contains("forwardAuthorizationHeader: true"));
        assert!(text.contains("timeout: 0"));
        let again = parse_request(&text).expect("reparsed");
        assert_eq!(again.name, request.name);
        assert_eq!(again.url, request.url);
        assert_eq!(again.query.len(), 1);
        assert_eq!(again.tests.trim(), request.tests.trim());
        assert_eq!(again.asserts[0].value, "eq 200");
    }

    #[test]
    fn yaml_settings_keep_official_inherit_forward_and_omit_fields() {
        let text = r#"info:
  name: settings
  type: http
http:
  method: GET
  url: https://example.com
settings:
  encodeUrl: true
  followRedirects: true
  maxRedirects: 9
  forwardAuthorizationHeader: false
  timeout: inherit
  omitHeaders:
    - User-Agent
    - Accept
"#;
        let request = parse_request(text).expect("request");
        assert_eq!(request.encode_url, Some(true));
        assert_eq!(request.follow_redirects, Some(true));
        assert_eq!(request.max_redirects, Some(9));
        assert_eq!(request.forward_authorization_header, Some(false));
        assert!(request.timeout_inherit);
        assert_eq!(request.timeout_ms, None);
        assert_eq!(
            request.omit_headers,
            vec!["User-Agent".to_string(), "Accept".to_string()]
        );
        let written = write_request(&request);
        assert!(written.contains("timeout: inherit") || written.contains("timeout: \"inherit\""));
        assert!(written.contains("forwardAuthorizationHeader: false"));
        assert!(written.contains("omitHeaders:"));
        let again = parse_request(&written).expect("reparsed");
        assert!(again.timeout_inherit);
        assert_eq!(again.timeout_ms, None);
        assert_eq!(again.omit_headers, request.omit_headers);
        assert_eq!(again.max_redirects, Some(9));
        assert_eq!(again.forward_authorization_header, Some(false));
    }

    #[test]
    fn yaml_settings_defaults_follow_the_official_parser() {
        let text = r#"info:
  name: defaults
  type: http
http:
  method: GET
  url: https://example.com
settings: {}
"#;
        let request = parse_request(text).expect("request");
        assert_eq!(request.encode_url, Some(true));
        assert_eq!(request.follow_redirects, Some(true));
        assert_eq!(request.max_redirects, Some(5));
        assert_eq!(request.timeout_ms, Some(0));
        assert!(!request.timeout_inherit);
        assert_eq!(request.forward_authorization_header, Some(true));
        assert!(request.omit_headers.is_empty());
        // Without a settings block the values stay unset (inherit).
        let plain =
            parse_request("info:\n  name: p\n  type: http\nhttp:\n  url: https://example.com\n")
                .unwrap();
        assert_eq!(plain.encode_url, None);
        assert_eq!(plain.timeout_ms, None);
        assert_eq!(plain.max_redirects, None);
    }

    #[test]
    fn collection_http_version_uses_the_official_request_settings_slot() {
        let text = "opencollection: 1.0.0\ninfo:\n  name: c\nrequest:\n  settings:\n    http:\n      httpVersion: 2\n";
        let (config, _) = parse_collection(text);
        assert_eq!(config.http_version(), Some("2"));
        let written = write_collection_config(text, &config);
        assert!(written.contains("httpVersion:"));
        let (again, _) = parse_collection(&written);
        assert_eq!(again.http_version(), Some("2"));
        // Inherit ("inherit" or an invalid value) resolves to no collection
        // override.
        let inherit = "opencollection: 1.0.0\ninfo:\n  name: c\nrequest:\n  settings:\n    http:\n      httpVersion: inherit\n";
        let (config, _) = parse_collection(inherit);
        assert_eq!(config.http_version(), None);
    }

    /// The `examples:` array shape the official filestore reads and writes.
    const EXAMPLES: &str = r#"info:
  name: with examples
  type: http
  seq: 1
  tags:
    - smoke

http:
  url: https://api.example.com/json
  method: POST
  params:
    - name: limit
      value: "10"
      type: query
    - name: id
      value: "7"
      type: path
  headers:
    - name: accept
      value: application/json
  body:
    type: json
    data: '{"format":"json"}'

examples:
  - name: JSON API Example
    description: An example using JSON format
    request:
      url: https://api.example.com/json
      method: POST
      params:
        - name: limit
          value: "5"
          type: query
      headers:
        - name: accept
          value: application/json
      body:
        type: json
        data: '{"a":1}'
    response:
      status: 201
      statusText: Created
      headers:
        - name: content-type
          value: application/json
      body:
        type: json
        data: '{"id":1}'
  - name: Form Example
    request:
      url: https://api.example.com/form
      method: POST
      body:
        type: form-urlencoded
        data:
          - name: key
            value: value
    response:
      status: 200
      body:
        type: text
        data: done
"#;

    #[test]
    fn parses_and_writes_yaml_examples() {
        let request = parse_request(EXAMPLES).expect("request");
        assert_eq!(request.tags, vec!["smoke".to_string()]);
        assert_eq!(request.examples.len(), 2, "both examples");

        let first = &request.examples[0];
        assert_eq!(first.name, "JSON API Example");
        assert_eq!(
            first.description.as_deref(),
            Some("An example using JSON format")
        );
        assert_eq!(first.request.method, "POST");
        assert_eq!(first.request.query[0].key, "limit");
        assert_eq!(first.request.mode.as_deref(), Some("json"));
        assert!(first
            .request
            .body_text
            .as_deref()
            .is_some_and(|body| body.contains("\"a\":1")));
        assert_eq!(first.response.status, 201);
        assert_eq!(first.response.status_text, "Created");
        assert_eq!(first.response.body_type, "json");
        assert!(first.response.body.contains("\"id\":1"));

        let second = &request.examples[1];
        assert_eq!(second.request.mode.as_deref(), Some("form-urlencoded"));
        assert_eq!(second.request.body_form[0].key, "key");
        assert_eq!(second.response.body, "done");

        let written = write_request(&request);
        assert!(written.contains("examples:"));
        assert!(written.contains("statusText: Created"));
        let again = parse_request(&written).expect("reparsed");
        assert_eq!(again.examples, request.examples);
    }

    #[test]
    fn round_trips_folder_tags() {
        let defaults = parse_folder(
            "info:\n  name: api\n  type: folder\n  tags:\n    - smoke\n    - regression\n",
        );
        assert_eq!(
            defaults.tags,
            vec!["smoke".to_string(), "regression".to_string()]
        );
        let written = write_defaults("", &defaults, false);
        assert!(written.contains("tags:"));
        assert!(written.contains("- smoke"));
        let again = parse_folder(&written);
        assert_eq!(again.tags, defaults.tags);
    }

    #[test]
    fn skips_graphql_items_instead_of_misreading_them() {
        let text = r#"info:
  name: launch
  type: graphql
  seq: 3

graphql:
  url: "{{host}}/graphql"
  method: POST
  body:
    query: |-
      query Launch { launch { id } }
"#;
        assert!(parse_request(text).is_none());
    }

    #[test]
    fn round_trips_auth_bodies_and_path_parameters() {
        let text = r#"info:
  name: upload
  type: http

http:
  method: POST
  url: "{{host}}/users/:id"
  auth:
    type: bearer
    token: secret
  params:
    - name: id
      value: "42"
      type: path
    - name: q
      value: hello
      type: query
  headers:
    - name: content-type
      value: application/json
  body:
    type: multipart-form
    data:
      - name: title
        type: text
        value: hello
        description: a title
      - name: avatar
        type: file
        value:
          - /tmp/avatar.png
        contentType: image/png
"#;
        let request = parse_request(text).expect("request");
        assert_eq!(request.path_params.len(), 1);
        assert_eq!(request.query.len(), 1);
        assert_eq!(request.auth_mode, AuthMode::Bearer);
        assert_eq!(request.auth_fields[0].value, "secret");
        assert_eq!(request.body_kind, BodyKind::MultipartForm);
        assert!(request.body_form[1]
            .value
            .contains("@file(/tmp/avatar.png)"));
        let written = write_request(&request);
        let again = parse_request(&written).expect("reparsed");
        assert_eq!(again.path_params.len(), 1);
        assert_eq!(again.auth_mode, AuthMode::Bearer);
        assert_eq!(again.body_form.len(), 2);
        assert!(again.body_form[1].value.contains("@file(/tmp/avatar.png)"));
        assert_eq!(
            again.body_form[1].content_type.as_deref(),
            Some("image/png")
        );
    }

    #[test]
    fn parses_a_collection_and_writes_only_known_config() {
        let text = r#"opencollection: "1.0.0"
info:
  name: apicat-yml-testbench
  version: "2"
request:
  variables:
    - name: coll_str
      value: collection_string
  headers:
    - name: x-collection
      value: "1"
config:
  proxy:
    inherit: false
    config:
      protocol: http
      hostname: 127.0.0.1
      port: 8080
      bypassProxy: localhost
      auth:
        username: u
        password: p
extensions:
  bruno:
    http:
      version: http1
    ignore:
      - node_modules
"#;
        let (config, defaults) = parse_collection(text);
        assert_eq!(config.name, "apicat-yml-testbench");
        assert_eq!(config.version, "2");
        assert_eq!(config.http_version(), Some("1.1"));
        let proxy = config.proxy.as_ref().expect("proxy");
        assert!(proxy.enabled);
        assert_eq!(proxy.port, Some(8080));
        assert_eq!(defaults.vars_pre.len(), 1);
        assert_eq!(defaults.headers.len(), 1);

        let written = write_collection_config(text, &config);
        assert!(written.contains("ignore:"));
        assert!(
            written.contains("opencollection: 1.0.0")
                || written.contains("opencollection: \"1.0.0\"")
        );
        // The HTTP version is written in the official request.settings slot;
        // the legacy extensions.bruno.http slot is migrated away.
        assert!(written.contains("httpVersion:"));
        assert!(!written.contains("http1"));
        let (again, _) = parse_collection(&written);
        assert_eq!(again.name, config.name);
        assert_eq!(again.http_version(), Some("1.1"));
        assert_eq!(again.proxy.expect("proxy kept").hostname, "127.0.0.1");
    }

    #[test]
    fn parses_and_writes_an_environment() {
        let text = r#"name: Local
variables:
  - name: host
    value: http://localhost:8080
  - name: typed_env_num
    value:
      type: number
      data: "300"
  - name: token
    secret: true
"#;
        let environment = parse_environment("Local", text);
        assert_eq!(environment.name, "Local");
        assert_eq!(environment.vars.len(), 3);
        assert_eq!(environment.vars[1].kind.as_deref(), Some("number"));
        assert!(environment
            .vars
            .iter()
            .any(|row| row.key == "token" && row.value.is_empty()));
        assert_eq!(
            environment.secrets,
            vec![crate::model::SecretVar {
                name: "token".to_string(),
                enabled: true
            }]
        );
        let written = write_environment(&environment);
        assert!(written.contains("secret: true"));
        let again = parse_environment("Local", &written);
        assert_eq!(again.vars.len(), 3);
        assert_eq!(
            again.secrets,
            vec![crate::model::SecretVar {
                name: "token".to_string(),
                enabled: true
            }]
        );
    }

    #[test]
    fn keeps_a_disabled_secret_whose_value_row_is_enabled() {
        let environment = Environment {
            name: "Local".to_string(),
            vars: vec![KeyValue::new("token", "value")],
            secrets: vec![crate::model::SecretVar {
                name: "token".to_string(),
                enabled: false,
            }],
            ..Environment::default()
        };
        let written = write_environment(&environment);
        assert!(written.contains("secret: true"));
        assert!(written.contains("disabled: true"));
        let again = parse_environment("Local", &written);
        assert_eq!(
            again.secrets,
            vec![crate::model::SecretVar {
                name: "token".to_string(),
                enabled: false
            }]
        );
    }

    #[test]
    fn folder_defaults_round_trip() {
        let text = r#"info:
  name: response-time
  type: folder
  seq: 4
request:
  auth:
    type: basic
    username: u
    password: p
  variables:
    - name: fold_num
      value:
        type: number
        data: "200"
"#;
        let defaults = parse_folder(text);
        assert_eq!(defaults.name, "response-time");
        assert_eq!(defaults.seq, Some(4));
        assert_eq!(defaults.auth_mode, AuthMode::Basic);
        assert_eq!(defaults.vars_pre[0].kind.as_deref(), Some("number"));
        let written = write_defaults("", &defaults, false);
        let again = parse_folder(&written);
        assert_eq!(again.name, "response-time");
        assert_eq!(again.auth_mode, AuthMode::Basic);
        assert_eq!(again.vars_pre[0].value, "200");
    }

    #[test]
    fn round_trips_a_websocket_item() {
        let text = "info:\n  name: Echo\n  type: websocket\n  seq: 3\nwebsocket:\n  url: ws://localhost:9001\n  headers:\n    - name: x-token\n      value: abc\n  message:\n    - title: greeting\n      selected: true\n      message:\n        type: json\n        data: '{\"hello\":\"world\"}'\n    - title: plain\n      selected: false\n      message:\n        type: text\n        data: ping\nsettings:\n  timeout: 0\n  keepAliveInterval: 5000\n";
        let request = parse_request(text).expect("parse websocket");
        assert_eq!(request.kind, RequestKind::Ws);
        assert_eq!(request.method, "WS");
        assert_eq!(request.url, "ws://localhost:9001");
        assert_eq!(request.headers[0].key, "x-token");
        assert_eq!(request.ws_messages.len(), 2);
        assert_eq!(request.ws_messages[0].name, "greeting");
        assert!(request.ws_messages[0].selected);
        assert_eq!(request.ws_messages[1].content, "ping");
        assert_eq!(request.keep_alive_ms, Some(5000));

        let written = write_request(&request);
        assert!(written.contains("type: websocket"), "{written}");
        assert!(written.contains("websocket:"));
        assert!(written.contains("keepAliveInterval: 5000"));
        assert!(!written.contains("http:"));
        let again = parse_request(&written).expect("parse written");
        assert_eq!(again.kind, RequestKind::Ws);
        assert_eq!(again.ws_messages, request.ws_messages);
        assert_eq!(again.headers, request.headers);
    }

    #[test]
    fn reads_a_flat_single_websocket_message() {
        let text = "info:\n  name: Ping\n  type: websocket\nwebsocket:\n  url: wss://example.com/socket\n  message:\n    type: text\n    data: hello\n";
        let request = parse_request(text).expect("parse");
        assert_eq!(request.ws_messages.len(), 1);
        assert_eq!(request.ws_messages[0].content, "hello");
        assert_eq!(request.ws_messages[0].kind, "text");
        assert!(request.ws_messages[0].name.is_empty());
    }

    #[test]
    fn round_trips_oauth2_additional_parameters_in_yaml() {
        let text = r#"info:
  name: OAuth
  type: http
http:
  method: GET
  url: https://example.com
  auth:
    type: oauth2
    flow: client_credentials
    accessTokenUrl: https://example.com/token
    refreshTokenUrl: https://example.com/refresh
    credentials:
      clientId: cid
      clientSecret: secret
      placement: body
    additionalParameters:
      accessTokenRequest:
        - name: audience
          value: api
          placement: body
        - name: X-Token
          placement: header
      refreshTokenRequest:
        - name: refresh_extra
          value: "yes"
          placement: query
    tokenConfig:
      id: creds
      source: id_token
      placement:
        header: Bearer
    settings:
      autoFetchToken: true
      autoRefreshToken: true
"#;
        let request = parse_request(text).expect("parse");
        assert_eq!(request.auth_mode, AuthMode::OAuth2);
        assert_eq!(request.auth_field("grant_type"), "client_credentials");
        assert_eq!(request.auth_field("credentials_id"), "creds");
        assert_eq!(request.auth_field("auto_refresh_token"), "true");
        let section = |name: &str| -> Vec<(String, String)> {
            request
                .extra_auth
                .iter()
                .find(|(token, _)| token == name)
                .map(|(_, fields)| {
                    fields
                        .iter()
                        .map(|field| (field.key.clone(), field.value.clone()))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(
            section("oauth2:additional_params:access_token_req:body"),
            vec![("audience".to_string(), "api".to_string())]
        );
        assert_eq!(
            section("oauth2:additional_params:access_token_req:headers"),
            vec![("X-Token".to_string(), String::new())]
        );
        assert_eq!(
            section("oauth2:additional_params:refresh_token_req:queryparams"),
            vec![("refresh_extra".to_string(), "yes".to_string())]
        );

        let written = write_request(&request);
        assert!(written.contains("additionalParameters:"), "{written}");
        assert!(written.contains("accessTokenRequest:"), "{written}");
        assert!(written.contains("placement: query"), "{written}");
        let again = parse_request(&written).expect("reparse");
        let again_section = |name: &str| -> Vec<(String, String)> {
            again
                .extra_auth
                .iter()
                .find(|(token, _)| token == name)
                .map(|(_, fields)| {
                    fields
                        .iter()
                        .map(|field| (field.key.clone(), field.value.clone()))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(
            again_section("oauth2:additional_params:access_token_req:body"),
            vec![("audience".to_string(), "api".to_string())]
        );
        assert_eq!(
            again_section("oauth2:additional_params:refresh_token_req:queryparams"),
            vec![("refresh_extra".to_string(), "yes".to_string())]
        );
    }
}
