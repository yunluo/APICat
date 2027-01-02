//! Imports a HAR (HTTP Archive 1.2) capture into a Bruno collection.
//!
//! The official app only writes HAR for code generation; it has no HAR
//! importer, so this mapping is an APICat extension and is documented as one
//! in `docs/feature-parity.md`. Requests keep their method, URL, query rows,
//! headers, body and Basic/Bearer auth; entries are grouped into a folder per
//! HAR page. Recorded responses are not imported.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use crate::body::file_annotation;
use crate::collection::{
    create_folder, create_imported_collection, create_request, read_request, sanitize_file_name,
    save_request,
};
use crate::model::{AuthMode, BodyKind, KeyValue, Request};

/// Longest request name an entry may produce. Captured paths can be far
/// longer than a file name allows.
const MAX_NAME_CHARS: usize = 72;

/// Written into the request docs when a body cannot be carried over, so the
/// loss is visible in the request instead of looking like an empty body.
const BINARY_BODY_NOTE: &str =
    "Imported from HAR: the recorded binary request body was not imported.";

/// Imports the HAR file at `source` into a new folder inside `output_dir`.
/// Returns the created collection root.
pub fn import_har(source: &Path, output_dir: &Path) -> Result<PathBuf> {
    let text =
        fs::read_to_string(source).with_context(|| format!("reading {}", source.display()))?;
    let root: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("parsing {}", source.display()))?;
    let log = root
        .get("log")
        .ok_or_else(|| anyhow!("{}: no log object; is this a HAR file?", source.display()))?;
    let entries = log
        .get("entries")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            anyhow!(
                "{}: no entries array; is this a HAR file?",
                source.display()
            )
        })?;

    let name = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Imported")
        .to_string();
    // Every reason the file cannot produce a collection is checked before
    // the collection exists, so a rejected HAR leaves nothing on disk.
    let requests = http_requests(entries);
    if requests.is_empty() {
        bail!(
            "{}: the HAR file holds no http(s) requests",
            source.display()
        );
    }
    let target = unique_dir(output_dir, &sanitize_file_name(&name));
    create_imported_collection(&target, &name)?;
    let result = import_entries(log, &requests, &target);
    if result.is_err() {
        let _ = fs::remove_dir_all(&target);
    }
    result?;
    Ok(target)
}

/// The requests that can become collection requests, with the page each entry
/// belongs to: captures also hold websocket, `data:` and extension requests.
fn http_requests(entries: &[Value]) -> Vec<(&Value, Option<&str>)> {
    entries
        .iter()
        .filter_map(|entry| {
            let request = entry.get("request")?;
            let url = request.get("url").and_then(Value::as_str)?;
            if !is_http_url(url.trim()) {
                return None;
            }
            Some((request, entry.get("pageref").and_then(Value::as_str)))
        })
        .collect()
}

fn import_entries(log: &Value, requests: &[(&Value, Option<&str>)], root: &Path) -> Result<()> {
    let pages = page_titles(log);
    let mut folders: HashMap<String, PathBuf> = HashMap::new();
    for (request, page) in requests {
        let dir = match page.and_then(|id| pages.get(id)) {
            Some(title) => match folders.get(title) {
                Some(path) => path.clone(),
                None => {
                    let path = create_folder(root, title)?;
                    folders.insert(title.clone(), path.clone());
                    path
                }
            },
            None => root.to_path_buf(),
        };
        save_entry(&dir, request)?;
    }
    Ok(())
}

/// The folder title of each HAR page, keyed by its id.
fn page_titles(log: &Value) -> HashMap<String, String> {
    let mut titles = HashMap::new();
    let Some(pages) = log.get("pages").and_then(Value::as_array) else {
        return titles;
    };
    for (index, page) in pages.iter().enumerate() {
        let Some(id) = page.get("id").and_then(Value::as_str) else {
            continue;
        };
        let title = page
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Page {}", index + 1));
        titles.insert(id.to_string(), title);
    }
    titles
}

fn save_entry(dir: &Path, value: &Value) -> Result<()> {
    let name = entry_name(value);
    let request = entry_request(value);
    let created = create_request(dir, &name)?;
    let mut existing = read_request(&created)?;
    existing.method = request.method;
    existing.url = request.url;
    existing.query = request.query;
    existing.headers = request.headers;
    existing.body_kind = request.body_kind;
    existing.body_text = request.body_text;
    existing.body_form = request.body_form;
    existing.auth_mode = request.auth_mode;
    existing.auth_fields = request.auth_fields;
    if !request.docs.is_empty() {
        existing.docs = request.docs;
    }
    save_request(&created, &existing)?;
    Ok(())
}

/// The request name the entry gets: `METHOD /path`, falling back to the host
/// for a root request.
fn entry_name(value: &Value) -> String {
    let method = method_of(value);
    let raw = value.get("url").and_then(Value::as_str).unwrap_or_default();
    let (base, _) = split_url(raw.trim());
    let path = path_of(base);
    let label = if path.is_empty() || path == "/" {
        host_of(base)
    } else {
        path
    };
    let label = if label.is_empty() { "Request" } else { label };
    truncate_chars(&format!("{method} {label}"), MAX_NAME_CHARS)
}

fn method_of(value: &Value) -> String {
    let method = value
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_uppercase();
    if method.is_empty() {
        "GET".to_string()
    } else {
        method
    }
}

fn entry_request(value: &Value) -> Request {
    let mut request = Request::new(entry_name(value), method_of(value));
    let raw = value.get("url").and_then(Value::as_str).unwrap_or_default();
    let (base, query) = split_url(raw.trim());
    request.url = base.to_string();
    request.query = query_rows(value, query);

    let (headers, auth) = header_rows(value);
    request.headers = headers;
    match auth {
        Some(EntryAuth::Basic { username, password }) => {
            request.auth_mode = AuthMode::Basic;
            request.set_auth_field("username", username);
            request.set_auth_field("password", password);
        }
        Some(EntryAuth::Bearer(token)) => {
            request.auth_mode = AuthMode::Bearer;
            request.set_auth_field("token", token);
        }
        None => {}
    }

    if let Some(post) = value.get("postData") {
        apply_post_data(&mut request, post);
    }
    request
}

/// The request URL split into its base and its raw query, with the fragment
/// removed: the query rows carry the parameters.
fn split_url(raw: &str) -> (&str, &str) {
    let without_fragment = raw.split('#').next().unwrap_or(raw);
    match without_fragment.split_once('?') {
        Some((base, query)) => (base, query),
        None => (without_fragment, ""),
    }
}

fn query_rows(value: &Value, raw_query: &str) -> Vec<KeyValue> {
    if let Some(rows) = value.get("queryString").and_then(Value::as_array) {
        let rows: Vec<KeyValue> = rows
            .iter()
            .filter_map(|row| {
                let key = row.get("name").and_then(Value::as_str)?;
                if key.is_empty() {
                    return None;
                }
                Some(KeyValue::new(
                    key,
                    row.get("value").and_then(Value::as_str).unwrap_or_default(),
                ))
            })
            .collect();
        // Some exporters leave `queryString` empty while the URL still has a
        // query, so an empty list falls through to parsing the URL.
        if !rows.is_empty() {
            return rows;
        }
    }
    parse_query(raw_query)
}

fn parse_query(raw: &str) -> Vec<KeyValue> {
    raw.split('&')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((name, value)) => KeyValue::new(percent_decode(name), percent_decode(value)),
            None => KeyValue::new(percent_decode(part), ""),
        })
        .collect()
}

enum EntryAuth {
    Basic { username: String, password: String },
    Bearer(String),
}

/// The request headers, minus the ones the client derives itself, plus the
/// auth the `Authorization` header carried.
fn header_rows(value: &Value) -> (Vec<KeyValue>, Option<EntryAuth>) {
    let mut rows = Vec::new();
    let mut auth = None;
    for header in value
        .get("headers")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = header.get("name").and_then(Value::as_str) else {
            continue;
        };
        let name = name.trim();
        // HTTP/2 captures carry pseudo headers, and Content-Length is
        // recomputed from the body when the request is sent.
        if name.is_empty() || name.starts_with(':') || name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        let value = header
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if auth.is_none() && name.eq_ignore_ascii_case("authorization") {
            if let Some(parsed) = parse_authorization(value.trim()) {
                auth = Some(parsed);
                continue;
            }
        }
        rows.push(KeyValue::new(name, value));
    }
    (rows, auth)
}

/// Basic and Bearer credentials become auth settings, as the other importers
/// do; any other scheme keeps its header verbatim.
fn parse_authorization(value: &str) -> Option<EntryAuth> {
    let (scheme, credential) = value.split_once(' ')?;
    let credential = credential.trim();
    if credential.is_empty() {
        return None;
    }
    if scheme.eq_ignore_ascii_case("basic") {
        let decoded = decode_base64_text(credential)?;
        let (username, password) = decoded.split_once(':')?;
        Some(EntryAuth::Basic {
            username: username.to_string(),
            password: password.to_string(),
        })
    } else if scheme.eq_ignore_ascii_case("bearer") {
        Some(EntryAuth::Bearer(credential.to_string()))
    } else {
        None
    }
}

fn apply_post_data(request: &mut Request, post: &Value) {
    let raw_mime = post.get("mimeType").and_then(Value::as_str).unwrap_or("");
    let mime = raw_mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let text = match post.get("text").and_then(Value::as_str) {
        Some(text) => {
            if post.get("encoding").and_then(Value::as_str) != Some("base64") {
                text.to_string()
            } else {
                // A binary payload can decode to valid UTF-8, so control
                // characters, not the encoding alone, mark it as binary.
                match decode_base64_text(text).filter(|text| !has_binary_controls(text)) {
                    Some(decoded) => decoded,
                    None => {
                        request.docs = BINARY_BODY_NOTE.to_string();
                        return;
                    }
                }
            }
        }
        None => String::new(),
    };
    if is_json(&mime) {
        request.body_kind = BodyKind::Json;
        request.body_text = text;
    } else if mime == "application/x-www-form-urlencoded" {
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = post_rows(post);
    } else if mime == "multipart/form-data" {
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = post_rows(post);
    } else if is_xml(&mime) {
        request.body_kind = BodyKind::Xml;
        request.body_text = text;
    } else if mime.starts_with("text/") || !text.is_empty() {
        // Text-like and unknown media types keep their body instead of
        // silently dropping it.
        request.body_kind = BodyKind::Text;
        request.body_text = text;
    }
}

fn is_json(mime: &str) -> bool {
    mime == "application/json" || mime.ends_with("+json")
}

fn is_xml(mime: &str) -> bool {
    mime == "text/xml" || mime == "application/xml" || mime.ends_with("+xml")
}

fn post_rows(post: &Value) -> Vec<KeyValue> {
    post.get("params")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let key = row.get("name").and_then(Value::as_str).unwrap_or_default();
                    let file = row
                        .get("fileName")
                        .and_then(Value::as_str)
                        .filter(|name| !name.is_empty());
                    if key.is_empty() && file.is_none() {
                        return None;
                    }
                    let content_type = row
                        .get("contentType")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    match file {
                        Some(name) => {
                            let mut entry = KeyValue::new(key, file_annotation(name, content_type));
                            entry.kind = Some("file".to_string());
                            if !content_type.is_empty() {
                                entry.content_type = Some(content_type.to_string());
                            }
                            Some(entry)
                        }
                        None => Some(KeyValue::new(
                            key,
                            row.get("value").and_then(Value::as_str).unwrap_or_default(),
                        )),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn is_http_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

fn path_of(url: &str) -> &str {
    match url.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(index) => &rest[index..],
            None => "",
        },
        None => url,
    }
}

fn host_of(url: &str) -> &str {
    match url.split_once("://") {
        Some((_, rest)) => match rest.find('/') {
            Some(index) => &rest[..index],
            None => rest,
        },
        None => url,
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max).collect()
}

/// Decodes `%XX` escapes, keeping bad escapes and `+` as they are, the way
/// the other importers' query parse does.
fn percent_decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

fn decode_base64_text(text: &str) -> Option<String> {
    use base64::Engine as _;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(text.trim())
        .ok()?;
    String::from_utf8(bytes).ok()
}

/// Whether decoded bytes are a binary payload rather than text: control
/// characters outside the whitespace a body legitimately carries.
fn has_binary_controls(text: &str) -> bool {
    text.chars()
        .any(|character| character.is_control() && !matches!(character, '\n' | '\r' | '\t'))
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

    const CAPTURE: &str = r##"{
      "log": {
        "version": "1.2",
        "creator": { "name": "WebInspector", "version": "1.0" },
        "pages": [
          { "id": "page_1", "title": "Shop", "startedDateTime": "2026-01-02T10:00:00Z" }
        ],
        "entries": [
          {
            "pageref": "page_1",
            "request": {
              "method": "POST",
              "url": "https://api.example.com/v1/orders?page=2&q=blue%20shoes#top",
              "headers": [
                { "name": ":authority", "value": "api.example.com" },
                { "name": "Accept", "value": "application/json" },
                { "name": "Content-Length", "value": "42" },
                { "name": "Authorization", "value": "Basic dXNlcjpwYXNz" }
              ],
              "queryString": [{ "name": "page", "value": "2" }],
              "postData": {
                "mimeType": "application/json; charset=utf-8",
                "text": "{\"total\": 10}"
              }
            }
          },
          {
            "request": {
              "method": "post",
              "url": "https://api.example.com/v1/uploads",
              "headers": [
                { "name": "Authorization", "value": "Bearer abc.def" },
                { "name": "Accept-Language", "value": "en" }
              ],
              "postData": {
                "mimeType": "multipart/form-data",
                "params": [
                  { "name": "avatar", "fileName": "C:/tmp/a.png", "contentType": "image/png" },
                  { "name": "note", "value": "hi" }
                ]
              }
            }
          },
          {
            "request": {
              "method": "PUT",
              "url": "https://api.example.com/v1/form?flag",
              "headers": [],
              "postData": {
                "mimeType": "application/x-www-form-urlencoded",
                "params": [{ "name": "kind", "value": "fast" }]
              }
            }
          },
          {
            "request": {
              "method": "GET",
              "url": "https://api.example.com/v1/binary",
              "headers": [],
              "postData": {
                "mimeType": "application/octet-stream",
                "encoding": "base64",
                "text": "AAECAwQ="
              }
            }
          },
          { "request": { "method": "GET", "url": "data:text/plain,hello" } },
          { "request": { "method": "GET", "url": "wss://api.example.com/ws" } }
        ]
      }
    }"##;

    #[test]
    fn imports_a_har_capture() {
        let source = env::temp_dir().join(format!("apicat-har-{}.har", std::process::id()));
        fs::write(&source, CAPTURE).expect("write");
        let output = env::temp_dir().join(format!("apicat-har-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");

        let root = import_har(&source, &output).expect("import");
        let expected = format!("apicat-har-{}", std::process::id());
        assert_eq!(
            root.file_name().and_then(|name| name.to_str()),
            Some(expected.as_str())
        );

        // The page title becomes the folder of the entries that name it.
        let shop = root.join("Shop");
        let order = read_request(&shop.join("POST -v1-orders.yml")).expect("order request");
        assert_eq!(order.method, "POST");
        assert_eq!(order.url, "https://api.example.com/v1/orders");
        assert_eq!(order.query.len(), 1);
        assert_eq!(order.query[0].key, "page");
        assert_eq!(order.query[0].value, "2");
        assert_eq!(order.body_kind, BodyKind::Json);
        assert_eq!(order.body_text, "{\"total\": 10}");
        assert_eq!(order.auth_mode, AuthMode::Basic);
        assert_eq!(order.auth_field("username"), "user");
        assert_eq!(order.auth_field("password"), "pass");
        // Pseudo headers, Content-Length and the consumed Authorization
        // header stay out of the request.
        assert_eq!(order.headers.len(), 1);
        assert_eq!(order.headers[0].key, "Accept");

        let upload = read_request(&root.join("POST -v1-uploads.yml")).expect("upload request");
        assert_eq!(upload.auth_mode, AuthMode::Bearer);
        assert_eq!(upload.auth_field("token"), "abc.def");
        assert_eq!(upload.headers.len(), 1);
        assert_eq!(upload.body_kind, BodyKind::MultipartForm);
        assert_eq!(upload.body_form[0].kind.as_deref(), Some("file"));
        assert!(upload.body_form[0].value.contains("@file(C:/tmp/a.png)"));
        assert_eq!(
            upload.body_form[0].content_type.as_deref(),
            Some("image/png")
        );
        assert_eq!(upload.body_form[1].value, "hi");

        let form = read_request(&root.join("PUT -v1-form.yml")).expect("form request");
        assert_eq!(form.body_kind, BodyKind::FormUrlEncoded);
        assert_eq!(form.body_form[0].key, "kind");
        // No `queryString` at all: the raw query is percent-decoded instead.
        assert_eq!(form.query.len(), 1);
        assert_eq!(form.query[0].key, "flag");
        assert_eq!(form.query[0].value, "");

        // A binary body cannot live in a .bru file; the request says so.
        let binary = read_request(&root.join("GET -v1-binary.yml")).expect("binary request");
        assert_eq!(binary.body_kind, BodyKind::None);
        assert_eq!(binary.docs, BINARY_BODY_NOTE);

        // data: and wss: entries are not requests; nothing else was created.
        let collection = crate::collection::load_collection(&root).expect("load");
        let names: Vec<&str> = crate::collection::all_requests(&collection)
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names.len(), 4, "{names:?}");

        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn rejects_a_file_that_is_not_a_har() {
        let source = env::temp_dir().join(format!("apicat-har-bad-{}.json", std::process::id()));
        fs::write(&source, r#"{"info": {"name": "Postman"}}"#).expect("write");
        let output = env::temp_dir().join(format!("apicat-har-bad-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let error = import_har(&source, &output).expect_err("no log object");
        assert!(error.to_string().contains("is this a HAR file?"), "{error}");
        // A failed import leaves no half-written collection behind.
        assert!(fs::read_dir(&output).expect("dir").next().is_none());
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }

    #[test]
    fn rejects_a_capture_without_requests() {
        let source = env::temp_dir().join(format!("apicat-har-empty-{}.har", std::process::id()));
        fs::write(&source, r#"{"log": {"version": "1.2", "entries": []}}"#).expect("write");
        let output = env::temp_dir().join(format!("apicat-har-empty-out-{}", std::process::id()));
        fs::remove_dir_all(&output).ok();
        fs::create_dir_all(&output).expect("dir");
        let error = import_har(&source, &output).expect_err("no requests");
        assert!(error.to_string().contains("no http(s) requests"), "{error}");
        let left: Vec<_> = fs::read_dir(&output)
            .expect("dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .collect();
        assert!(left.is_empty(), "{left:?}");
        fs::remove_dir_all(&output).ok();
        fs::remove_file(&source).ok();
    }
}
