//! Reader and writer for the Bruno .bru file format.
//!
//! The parser is deliberately line based, like the format itself. It understands all
//! sections used by the desktop app for HTTP requests, folders, collections and environments,
//! and keeps unknown sections out of the way instead of failing on them.

use std::collections::HashSet;

use crate::body::{content_type_annotation, file_annotation, FormContent, FormValue};
use crate::model::{
    AuthMode, BodyContent, BodyKind, CollectionConfig, Environment, KeyValue, Request,
    RequestDefaults, RequestKind, WsMessage,
};

#[derive(Debug, Clone, Default)]
pub struct BruDoc {
    pub sections: Vec<BruSection>,
}

#[derive(Debug, Clone, Default)]
pub struct BruSection {
    pub name: String,
    pub entries: Vec<BruEntry>,
    pub text: String,
    pub list: Vec<String>,
    pub is_text: bool,
    pub is_list: bool,
}

#[derive(Debug, Clone, Default)]
pub struct BruEntry {
    pub key: String,
    pub value: String,
    pub enabled: bool,
    pub local: bool,
    pub annotations: Vec<String>,
}

impl BruDoc {
    pub fn section(&self, name: &str) -> Option<&BruSection> {
        self.sections.iter().find(|s| s.name == name)
    }

    pub fn section_mut(&mut self, name: &str) -> Option<&mut BruSection> {
        self.sections.iter_mut().find(|s| s.name == name)
    }
}

const TEXT_SECTIONS: &[&str] = &[
    "body:json",
    "body:text",
    "body:xml",
    "body:sparql",
    "body:graphql",
    "body:graphql:vars",
    "script:pre-request",
    "script:post-response",
    "tests",
    "docs",
];

const REQUEST_METHODS: &[&str] = &[
    "get", "post", "put", "delete", "patch", "options", "head", "trace", "connect", "http",
    "graphql",
];

fn is_text_section(name: &str) -> bool {
    TEXT_SECTIONS.contains(&name)
}

fn header(line: &str) -> Option<(String, bool)> {
    let trimmed = line.trim_start();
    let brace = trimmed.find('{');
    let bracket = trimmed.find('[');
    let (at, brace_kind) = match (brace, bracket) {
        (Some(a), Some(b)) if a < b => (a, true),
        (Some(a), None) => (a, true),
        (Some(_), Some(b)) => (b, false),
        (None, Some(b)) => (b, false),
        (None, None) => return None,
    };
    let name = trimmed[..at].trim();
    if name.is_empty() {
        return None;
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
    {
        return None;
    }
    let rest = trimmed[at + 1..].trim();
    if brace_kind && !rest.is_empty() {
        return None;
    }
    if !brace_kind && !rest.is_empty() {
        return None;
    }
    Some((name.to_string(), brace_kind))
}

/// Parses a .bru document into sections. Text sections keep their body, dictionary sections
/// keep their key/value rows and list sections keep their items.
pub fn parse_doc(text: &str) -> BruDoc {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    parse_doc_lines(&lines)
}

/// The line-splitting half of [`parse_doc`], so a caller that also needs the
/// lines (the example scanner) splits the document only once.
fn parse_doc_lines(lines: &[&str]) -> BruDoc {
    let mut doc = BruDoc::default();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            i += 1;
            continue;
        }
        // A section header only stands at column zero. An indented line is
        // content of the section above it, so a body line such as
        // `  body:json {` can never come back as a section of its own.
        if line.starts_with([' ', '\t']) {
            i += 1;
            continue;
        }
        let Some((name, brace)) = header(line) else {
            i += 1;
            continue;
        };
        i += 1;
        if brace {
            let start = i;
            while i < lines.len() && !closes_block(lines[i], "}") {
                i += 1;
            }
            let body = &lines[start..i.min(lines.len())];
            if i < lines.len() {
                i += 1;
            }
            let is_text = is_text_section(&name);
            let section = if is_text {
                BruSection {
                    name,
                    text: dedent(body),
                    is_text: true,
                    ..BruSection::default()
                }
            } else {
                BruSection {
                    entries: parse_entries(body),
                    name,
                    ..BruSection::default()
                }
            };
            doc.sections.push(section);
        } else {
            let start = i;
            while i < lines.len() && !closes_block(lines[i], "]") {
                i += 1;
            }
            let body = &lines[start..i.min(lines.len())];
            if i < lines.len() {
                i += 1;
            }
            let mut list = Vec::new();
            for line in body {
                for item in line.split(',') {
                    let item = item.trim();
                    if !item.is_empty() {
                        list.push(item.to_string());
                    }
                }
            }
            doc.sections.push(BruSection {
                name,
                list,
                is_list: true,
                ..BruSection::default()
            });
        }
    }
    doc
}

fn dedent(lines: &[&str]) -> String {
    let indent = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| l.len() - l.trim_start().len())
        .min()
        .unwrap_or(0);
    // Skip the leading and trailing blank lines and write into one buffer,
    // instead of building a String per line and joining them.
    let mut first = 0;
    while first < lines.len() && lines[first].trim().is_empty() {
        first += 1;
    }
    let mut last = lines.len();
    while last > first && lines[last - 1].trim().is_empty() {
        last -= 1;
    }
    let mut out = String::new();
    for line in &lines[first..last] {
        if !out.is_empty() {
            out.push('\n');
        }
        if line.len() >= indent {
            out.push_str(&line[indent..]);
        }
    }
    out
}

fn parse_entries(lines: &[&str]) -> Vec<BruEntry> {
    let mut entries = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            i += 1;
            continue;
        }
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            i += 1;
            continue;
        }
        // Annotations belong to the next row; they are metadata, not values,
        // so they ride along on the entry (@file, @contentType, ...).
        let Some((key, value)) = split_kv(trimmed) else {
            if trimmed.starts_with('@') {
                // A multiline annotation block, e.g. `@description('''`:
                // consume the indented body up to the closing line.
                if let Some(name) = trimmed
                    .strip_prefix('@')
                    .and_then(|rest| rest.strip_suffix("('''"))
                {
                    let mut body = Vec::new();
                    i += 1;
                    while i < lines.len() && lines[i].trim() != "''')" {
                        body.push(lines[i]);
                        i += 1;
                    }
                    let text = unescape_multiline_description(&dedent(&body));
                    pending.push(format!("@{}({})", name, text));
                } else {
                    pending.push(trimmed.to_string());
                }
            }
            i += 1;
            continue;
        };
        let mut key = key;
        let mut enabled = true;
        let mut local = false;
        if let Some(rest) = key.strip_prefix('~') {
            enabled = false;
            key = rest.trim().to_string();
        }
        if let Some(rest) = key.strip_prefix('@') {
            local = true;
            key = rest.trim().to_string();
        }
        let key = unquote(&key);
        let mut value = value;
        // A list value spanning several lines, used by meta tags.
        if value.starts_with('[') && !value.contains(']') {
            let mut items = Vec::new();
            i += 1;
            while i < lines.len() && lines[i].trim() != "]" {
                let item = lines[i].trim().trim_end_matches(',');
                if !item.is_empty() {
                    items.push(item);
                }
                i += 1;
            }
            value = items.join("\n");
        }
        let mut consumed_multiline = false;
        if value == "'''" {
            let mut body: Vec<&str> = Vec::new();
            i += 1;
            // The closing quotes may be followed by an annotation, as in
            // `''' @contentType(text/plain)` after a multiline form value.
            let mut trailing = "";
            while i < lines.len() && !closes_multiline(lines[i]) {
                body.push(lines[i]);
                i += 1;
            }
            if i < lines.len() {
                trailing = lines[i].trim_start()[3..].trim();
            }
            value = unescape_multiline_description(&dedent(&body));
            if !trailing.is_empty() {
                value = format!("{value} {trailing}");
            }
            consumed_multiline = true;
        } else if value.starts_with("'''") && value.ends_with("'''") && value.len() >= 6 {
            value = value[3..value.len() - 3].to_string();
        }
        entries.push(BruEntry {
            key,
            value,
            enabled,
            local,
            annotations: std::mem::take(&mut pending),
        });
        if !consumed_multiline {
            // consumed by the ordinary path below
        }
        i += 1;
    }
    entries
}

/// Whether a line closes a multiline value: the three quotes alone, or
/// followed by whitespace and an annotation such as `@contentType(text/plain)`.
fn closes_multiline(line: &str) -> bool {
    line.trim_start()
        .strip_prefix("'''")
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
}

/// Whether a line closes a top-level block: the marker stands at column zero
/// with at most trailing whitespace after it, the way the writers emit it.
/// An indented marker belongs to the block above it.
fn closes_block(line: &str, marker: &str) -> bool {
    !line.starts_with([' ', '\t']) && line.trim_end() == marker
}

/// Marks the rows of a `body:multipart-form` or `body:file` block the way the
/// YAML format keeps them: a `@file(...)` value is a file row, and the type of
/// a `@contentType(...)` annotation is the row's content type, which a text
/// value does not keep. A File / Binary body keeps its path in a `@file(...)`
/// value, where an earlier table had it typed into the key.
fn read_body_rows(token: &str, rows: &mut [KeyValue]) {
    for row in rows {
        // Read first and write after: the value is borrowed while it is read.
        let (value, content_type, kind) = {
            let value = FormValue::new(&row.value, row.content_type.as_deref());
            let content_type = value.content_type.map(str::to_string);
            match value.content {
                FormContent::Text(text) if token == "file" => {
                    let (path, content_type) = if row.key.is_empty() || row.key == "file" {
                        (text.to_string(), content_type)
                    } else {
                        // The key held the path and the value the type.
                        let typed = (!text.is_empty()).then(|| text.to_string());
                        (row.key.clone(), typed.or(content_type))
                    };
                    (
                        file_annotation(&path, content_type.as_deref().unwrap_or("")),
                        content_type,
                        "file",
                    )
                }
                FormContent::Text(text) => (text.to_string(), content_type, "text"),
                FormContent::Files(paths) => {
                    // `@file()` is a file body row that has no file yet.
                    let kept = token != "file" || !paths.is_empty();
                    (
                        if kept {
                            row.value.clone()
                        } else {
                            String::new()
                        },
                        content_type,
                        "file",
                    )
                }
            }
        };
        row.value = value;
        row.content_type = content_type;
        row.kind = Some(kind.to_string());
        if token == "file" {
            row.key = "file".to_string();
        }
    }
}

/// Finds the first colon outside quotes and splits the line there.
fn split_kv(line: &str) -> Option<(String, String)> {
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if in_quotes && ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            in_quotes = !in_quotes;
            continue;
        }
        if ch == ':' && !in_quotes {
            let key = line[..idx].trim().to_string();
            let value = line[idx + 1..].trim().to_string();
            if key.is_empty() {
                return None;
            }
            return Some((key, value));
        }
    }
    None
}

fn unquote(key: &str) -> String {
    let key = key.trim();
    if key.len() >= 2 && key.starts_with('"') && key.ends_with('"') {
        serde_json::from_str(key).unwrap_or_else(|_| key[1..key.len() - 1].to_string())
    } else {
        key.to_string()
    }
}

fn entry_value(entries: &[BruEntry], key: &str) -> String {
    entries
        .iter()
        .find(|e| e.key.eq_ignore_ascii_case(key) && e.enabled)
        .map(|e| e.value.clone())
        .unwrap_or_default()
}

fn entries_to_kv(entries: &[BruEntry]) -> Vec<KeyValue> {
    entries
        .iter()
        .map(|e| KeyValue {
            key: e.key.clone(),
            value: e.value.clone(),
            enabled: e.enabled,
            description: e
                .annotations
                .iter()
                .find_map(|a| annotation_value(a, "description")),
            local: e.local,
            kind: e
                .annotations
                .iter()
                .filter(|a| annotation_name(a) != Some("description"))
                .find_map(|a| a.strip_prefix('@').map(|s| s.to_string())),
            content_type: None,
        })
        .collect()
}

/// The annotation's name: `@file(/tmp/x)` yields `file`.
fn annotation_name(annotation: &str) -> Option<&str> {
    let rest = annotation.strip_prefix('@').unwrap_or(annotation);
    let name = match rest.find('(') {
        Some(index) => &rest[..index],
        None => rest,
    };
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// The decoded argument of an annotation, following the official forms:
/// bare text, `'single quoted'` or `"double quoted"` with backslash escapes.
fn annotation_value(annotation: &str, name: &str) -> Option<String> {
    let prefix = format!("@{name}(");
    let rest = annotation.strip_prefix(&prefix)?;
    let arg = rest.strip_suffix(')')?;
    if arg.is_empty() {
        return Some(String::new());
    }
    if let Some(quoted) = arg.strip_prefix('"').and_then(|arg| arg.strip_suffix('"')) {
        Some(unescape_double_quoted(quoted))
    } else if let Some(quoted) = arg
        .strip_prefix('\'')
        .and_then(|arg| arg.strip_suffix('\''))
    {
        Some(quoted.to_string())
    } else {
        Some(arg.to_string())
    }
}

fn unescape_double_quoted(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('r') => out.push('\r'),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn escape_double_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Escapes a description's own delimiters so it survives inside a `'''`
/// block, as in the official writer.
fn escape_multiline_description(value: &str) -> String {
    value.replace("\\'", "\\\\'").replace("'''", "\\'\\'\\'")
}

fn unescape_multiline_description(value: &str) -> String {
    value.replace("\\'\\'\\'", "'''").replace("\\\\'", "\\'")
}

/// Reads a request from .bru text. Unknown or newer sections are ignored rather than rejected.
pub fn parse_request(text: &str) -> Request {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    let doc = parse_doc_lines(&lines);
    let mut req = Request::default();
    // Examples are nested `example { }` blocks; the flat section scanner
    // would cut them at the first closing brace, so they are read from the
    // same split lines instead of rescanning the raw text.
    req.examples = parse_example_lines(&lines);
    let mut method_block = String::new();
    let mut meta_entries: &[BruEntry] = &[];
    let mut body_token = String::new();
    let mut body_blocks: Vec<(String, BodyContent)> = Vec::new();
    let mut auth_token = String::new();
    let mut auth_blocks: Vec<(String, Vec<KeyValue>)> = Vec::new();

    if let Some(meta) = doc.section("meta") {
        meta_entries = &meta.entries;
        req.name = entry_value(&meta.entries, "name");
        req.seq = entry_value(&meta.entries, "seq").parse::<i64>().ok();
        req.kind = RequestKind::from_token(&entry_value(&meta.entries, "type"));
        req.tags = entry_value(&meta.entries, "tags")
            .split([',', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }

    let mut ws_message_blocks: Vec<Vec<KeyValue>> = Vec::new();
    for section in &doc.sections {
        match section.name.as_str() {
            "meta" => {}
            // A WebSocket request replaces the method block with a `ws` block
            // holding the URL and the body selector, as the official file
            // format does.
            "ws" => {
                req.kind = RequestKind::Ws;
                req.method = "WS".to_string();
                req.url = entry_value(&section.entries, "url");
                let body = entry_value(&section.entries, "body");
                if !body.is_empty() {
                    body_token = body;
                }
                let auth = entry_value(&section.entries, "auth");
                if !auth.is_empty() {
                    auth_token = auth;
                }
            }
            "params:query" => req.query = entries_to_kv(&section.entries),
            "params:path" => req.path_params = entries_to_kv(&section.entries),
            "headers" => req.headers = entries_to_kv(&section.entries),
            "vars:pre-request" => req.vars_pre = entries_to_kv(&section.entries),
            "vars:post-response" => req.vars_post = entries_to_kv(&section.entries),
            "assert" | "asserts" => req.asserts = entries_to_kv(&section.entries),
            "script:pre-request" => req.script_pre = section.text.clone(),
            "script:post-response" => req.script_post = section.text.clone(),
            "tests" => req.tests = section.text.clone(),
            "docs" => req.docs = section.text.clone(),
            "auth" => {
                auth_token = entry_value(&section.entries, "mode");
            }
            "settings" => {
                // Mirrors the official `bruToJson` settings rule: a settings
                // block always yields an explicit timeout (default 0, "no
                // timeout") and an encodeUrl (default false), keeps
                // `timeout: inherit` verbatim and accepts the same numeric
                // limits. Zero is a meaningful timeout, so it survives a save.
                let timeout = entry_value(&section.entries, "timeout");
                if timeout.trim() == "inherit" {
                    req.timeout_inherit = true;
                    req.timeout_ms = None;
                } else {
                    req.timeout_inherit = false;
                    req.timeout_ms = Some(
                        timeout
                            .trim()
                            .parse::<i64>()
                            .ok()
                            .and_then(|value| u64::try_from(value).ok())
                            .unwrap_or(0),
                    );
                }
                req.keep_alive_ms = entry_value(&section.entries, "keepAliveInterval")
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .map(|value| value as u64)
                    .filter(|value| *value > 0);
                req.follow_redirects = section
                    .entries
                    .iter()
                    .find(|entry| {
                        entry.key.eq_ignore_ascii_case("followRedirects") && entry.enabled
                    })
                    .map(|entry| entry.value.trim() == "true");
                req.forward_authorization_header = section
                    .entries
                    .iter()
                    .find(|entry| {
                        entry.key.eq_ignore_ascii_case("forwardAuthorizationHeader")
                            && entry.enabled
                    })
                    .map(|entry| entry.value.trim() == "true");
                req.max_redirects = entry_value(&section.entries, "maxRedirects")
                    .trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|value| value.is_finite() && *value >= 0.0)
                    .map(|value| value.trunc())
                    .and_then(|value| u32::try_from(value as u64).ok());
                req.verify_tls = parse_bool(&entry_value(&section.entries, "verifyTls"));
                req.encode_url = Some(entry_value(&section.entries, "encodeUrl").trim() == "true");
                req.omit_headers = omit_header_list(&entry_value(&section.entries, "omitHeaders"));
            }
            name if name.starts_with("body:") => {
                let token = name[5..].to_string();
                // Every `body:ws` block is one saved message of a WebSocket
                // request; unlike body modes they accumulate instead of
                // replacing each other.
                if token == "ws" {
                    ws_message_blocks.push(entries_to_kv(&section.entries));
                    continue;
                }
                let content = match token.as_str() {
                    "form-urlencoded" | "multipart-form" | "file" => {
                        let mut rows = entries_to_kv(&section.entries);
                        read_body_rows(&token, &mut rows);
                        BodyContent::Form(rows)
                    }
                    _ => BodyContent::Text(section.text.clone()),
                };
                if !body_blocks.iter().any(|(existing, _)| existing == &token) {
                    body_blocks.push((token, content));
                }
            }
            name if name.starts_with("auth:") => {
                let token = name[5..].to_string();
                if !auth_blocks.iter().any(|(existing, _)| existing == &token) {
                    auth_blocks.push((token, entries_to_kv(&section.entries)));
                }
            }
            name if REQUEST_METHODS.contains(&name) => {
                method_block = name.to_string();
                let entries = &section.entries;
                req.url = entry_value(entries, "url");
                let body = entry_value(entries, "body");
                if !body.is_empty() {
                    body_token = body;
                }
                let auth = entry_value(entries, "auth");
                if !auth.is_empty() {
                    auth_token = auth;
                }
                if name == "http" {
                    let method = entry_value(entries, "method");
                    if !method.is_empty() {
                        method_block = method.to_lowercase();
                    }
                }
            }
            _ => {}
        }
    }

    req.method = if method_block == "http" || method_block == "graphql" {
        if method_block == "graphql" {
            "POST".into()
        } else {
            "GET".into()
        }
    } else if method_block.is_empty() {
        "GET".into()
    } else {
        method_block.to_uppercase()
    };
    if req.kind == RequestKind::Ws {
        // A WebSocket request has no HTTP method; the tree and the URL bar
        // badge it with WS.
        req.method = "WS".to_string();
    }
    if !body_token.is_empty() {
        req.body_kind = BodyKind::from_token(&body_token);
    } else if let Some((token, _)) = body_blocks.first() {
        // No selector: the first body block is active, as upstream does.
        body_token = token.clone();
        req.body_kind = BodyKind::from_token(&body_token);
    }
    for (token, content) in body_blocks {
        let is_active = token == body_token;
        match content {
            BodyContent::Text(text) => {
                if is_active {
                    req.body_text = text;
                } else {
                    req.extra_bodies.push((token, BodyContent::Text(text)));
                }
            }
            BodyContent::Form(rows) => {
                if is_active {
                    req.body_form = rows;
                } else {
                    req.extra_bodies.push((token, BodyContent::Form(rows)));
                }
            }
        }
    }
    req.ws_messages = ws_message_blocks
        .iter()
        .map(|entries| ws_message_from_entries(entries))
        .collect();
    if req.kind == RequestKind::Ws && req.ws_messages.is_empty() {
        // The official reader gives a WebSocket request without messages one
        // starter message, so the pane always has something to send.
        req.ws_messages.push(WsMessage {
            name: "message 1".to_string(),
            kind: String::new(),
            content: "{}".to_string(),
            selected: false,
        });
    }
    if !auth_blocks.is_empty() {
        // Pick the block the request (or folder) selected; without a
        // selector the first block is active, as upstream does.
        let selected = if auth_token.is_empty() {
            auth_blocks[0].0.clone()
        } else {
            auth_token.clone()
        };
        let active = AuthMode::from_token(&selected);
        for (token, fields) in &auth_blocks {
            if token == &selected {
                let mut fields = fields.clone();
                if active == AuthMode::Oauth1 {
                    normalize_oauth1_fields(&mut fields);
                }
                req.auth_fields = fields;
            }
        }
        req.auth_mode = active;
        req.extra_auth = auth_blocks
            .into_iter()
            .filter(|(token, _)| token != &selected)
            .collect();
    } else if !auth_token.is_empty() {
        // A selector without a block, such as the `auth { mode: none }` this
        // app writes for "No Auth": keep the selected mode, so `none` still
        // opts the request out of the collection and folder auth.
        req.auth_mode = AuthMode::from_token(&auth_token);
    } else {
        // No auth anywhere: Bruno requests inherit collection and folder
        // auth. A WebSocket request without a selector reads as no auth in
        // the official app, so match that for sockets only.
        req.auth_mode = if req.kind == RequestKind::Ws {
            AuthMode::None
        } else {
            AuthMode::Inherit
        };
    }
    if req.name.is_empty() {
        req.name = "Untitled".into();
    }
    req.seq = meta_entries
        .iter()
        .find(|e| e.key == "seq")
        .and_then(|e| e.value.parse::<i64>().ok())
        .or(req.seq);
    req
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// The `omitHeaders: [ ... ]` list of a settings block: the line-based parser
/// joins its items with newlines; a single-line `[a, b]` form is accepted too.
fn omit_header_list(value: &str) -> Vec<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let inner = trimmed.strip_prefix('[').unwrap_or(trimmed);
    let inner = inner.strip_suffix(']').unwrap_or(inner);
    inner
        .split([',', '\n'])
        .map(|item| item.trim().trim_matches('"').trim())
        .filter(|item| !item.is_empty())
        .map(str::to_string)
        .collect()
}

/// Reads one saved WebSocket message from its `body:ws` entries. The
/// official serializer writes `name`, `type` (`json`, `xml` or `text`),
/// `selected` and `content`; a missing type stays empty, which the pane
/// shows as text.
fn ws_message_from_entries(entries: &[KeyValue]) -> WsMessage {
    let field = |key: &str| {
        entries
            .iter()
            .find(|entry| entry.key.eq_ignore_ascii_case(key))
            .map(|entry| entry.value.clone())
            .unwrap_or_default()
    };
    WsMessage {
        name: field("name"),
        kind: field("type"),
        content: field("content"),
        selected: parse_bool(&field("selected")).unwrap_or(false),
    }
}

/// Renames OAuth1 field keys to the official `.bru` spellings, so requests
/// written by older releases of this app (camelCase) open filled-in and the
/// editor, the runner and the writers all share one set of keys.
fn normalize_oauth1_fields(fields: &mut Vec<KeyValue>) {
    // Official `auth:oauth1` keys use snake_case and `placement`; older
    // releases of this app wrote camelCase and `add_params_to`, so both are
    // read into the canonical official spelling.
    const RENAMES: [(&str, &str); 9] = [
        ("consumerKey", "consumer_key"),
        ("consumerSecret", "consumer_secret"),
        ("accessToken", "access_token"),
        ("accessTokenSecret", "token_secret"),
        ("signatureMethod", "signature_method"),
        ("privateKey", "private_key"),
        ("callbackUrl", "callback_url"),
        ("includeBodyHash", "include_body_hash"),
        ("add_params_to", "placement"),
    ];
    for field in fields.iter_mut() {
        if let Some((_, to)) = RENAMES.iter().find(|(from, _)| field.key == *from) {
            field.key = to.to_string();
        }
        if field.key == "placement" && field.value == "queryparams" {
            field.value = "query".to_string();
        }
    }
    if fields.iter().any(|field| field.key == "placement") {
        fields.retain(|field| field.key != "add_params_to");
    }
}

/// Reads collection.bru or folder.bru.
pub fn parse_defaults(text: &str) -> RequestDefaults {
    let doc = parse_doc(text);
    let mut defaults = RequestDefaults::default();
    let mut auth_blocks: Vec<(String, Vec<KeyValue>)> = Vec::new();
    let mut auth_token = String::new();
    if let Some(meta) = doc.section("meta") {
        defaults.name = entry_value(&meta.entries, "name");
        defaults.seq = entry_value(&meta.entries, "seq").parse::<i64>().ok();
        defaults.tags = entry_value(&meta.entries, "tags")
            .split([',', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }
    for section in &doc.sections {
        match section.name.as_str() {
            "headers" => defaults.headers = entries_to_kv(&section.entries),
            "vars:pre-request" => defaults.vars_pre = entries_to_kv(&section.entries),
            "vars:post-response" => defaults.vars_post = entries_to_kv(&section.entries),
            "assert" | "asserts" => defaults.asserts = entries_to_kv(&section.entries),
            "script:pre-request" => defaults.script_pre = section.text.clone(),
            "script:post-response" => defaults.script_post = section.text.clone(),
            "tests" => defaults.tests = section.text.clone(),
            "docs" => defaults.docs = section.text.clone(),
            "auth" => {
                auth_token = entry_value(&section.entries, "mode");
            }
            name if name.starts_with("auth:") => {
                let token = name[5..].to_string();
                if !auth_blocks.iter().any(|(existing, _)| existing == &token) {
                    auth_blocks.push((token, entries_to_kv(&section.entries)));
                }
            }
            _ => {}
        }
    }
    if !auth_blocks.is_empty() {
        let selected = if auth_token.is_empty() {
            auth_blocks[0].0.clone()
        } else {
            auth_token.clone()
        };
        let active = AuthMode::from_token(&selected);
        for (token, fields) in &auth_blocks {
            if token == &selected {
                let mut fields = fields.clone();
                if active == AuthMode::Oauth1 {
                    normalize_oauth1_fields(&mut fields);
                }
                defaults.auth_fields = fields;
            }
        }
        defaults.auth_mode = active;
        defaults.extra_auth = auth_blocks
            .into_iter()
            .filter(|(token, _)| token != &selected)
            .collect();
    } else if !auth_token.is_empty() {
        defaults.auth_mode = AuthMode::from_token(&auth_token);
    }
    defaults
}

/// Reads an environments/*.bru file.
pub fn parse_environment(name: &str, text: &str) -> Environment {
    let doc = parse_doc(text);
    let mut env = Environment {
        name: name.to_string(),
        ..Environment::default()
    };
    if let Some(vars) = doc.section("vars") {
        env.vars = entries_to_kv(&vars.entries);
    }
    if let Some(secrets) = doc.section("vars:secret") {
        // A `~name` entry in the list marks a disabled secret, as in the
        // official format.
        env.secrets = secrets
            .list
            .iter()
            .map(|name| {
                let (enabled, name) = match name.strip_prefix('~') {
                    Some(rest) => (false, rest),
                    None => (true, name.as_str()),
                };
                crate::model::SecretVar {
                    name: name.trim().to_string(),
                    enabled,
                }
            })
            .collect();
    }
    env
}

/// Reads bruno.json.
pub fn parse_collection_config(text: &str) -> CollectionConfig {
    serde_json::from_str(text).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Writing
// ---------------------------------------------------------------------------

pub fn write_request(req: &Request) -> String {
    let mut out = String::new();
    let method = if req.method.trim().is_empty() {
        "GET"
    } else {
        req.method.trim()
    };
    let ws = req.kind == RequestKind::Ws;
    out.push_str("meta {\n");
    out.push_str(&format!("  name: {}\n", format_value(&req.name)));
    out.push_str(if ws { "  type: ws\n" } else { "  type: http\n" });
    if let Some(seq) = req.seq {
        out.push_str(&format!("  seq: {}\n", seq));
    }
    if !req.tags.is_empty() {
        out.push_str("  tags: [\n");
        for tag in &req.tags {
            out.push_str(&format!("    {}\n", tag));
        }
        out.push_str("  ]\n");
    }
    out.push_str("}\n\n");

    if ws {
        // A WebSocket request replaces the method block with a `ws` block:
        // the URL, the body selector and the auth selector.
        out.push_str("ws {\n");
        out.push_str(&format!("  url: {}\n", format_value(&req.url)));
        out.push_str("  body: ws\n");
        out.push_str(&format!("  auth: {}\n", req.auth_mode.token()));
        out.push_str("}\n");
    } else {
        out.push_str(&format!("{} {{\n", method.to_ascii_lowercase()));
        out.push_str(&format!("  url: {}\n", format_value(&req.url)));
        out.push_str(&format!("  body: {}\n", req.body_kind.token()));
        out.push_str(&format!("  auth: {}\n", req.auth_mode.token()));
        out.push_str("}\n");
    }

    write_kv_section(&mut out, "params:query", &req.query);
    write_kv_section(&mut out, "params:path", &req.path_params);
    write_kv_section(&mut out, "headers", &req.headers);

    if req.auth_mode != AuthMode::None
        && req.auth_mode != AuthMode::Inherit
        && !req.auth_fields.is_empty()
    {
        write_kv_section(
            &mut out,
            &format!("auth:{}", req.auth_mode.token()),
            &req.auth_fields,
        );
    }
    // Auth blocks saved by other tools stay in the file.
    for (token, fields) in &req.extra_auth {
        if token.starts_with("oauth2:additional_params:") {
            // The official writer skips unnamed additional parameters (an
            // empty editor row is not persisted).
            let named: Vec<KeyValue> = fields
                .iter()
                .filter(|field| !field.key.trim().is_empty())
                .cloned()
                .collect();
            if named.is_empty() {
                continue;
            }
            write_kv_section(&mut out, &format!("auth:{token}"), &named);
        } else {
            write_kv_section(&mut out, &format!("auth:{token}"), fields);
        }
    }
    if (req.auth_mode == AuthMode::None || req.auth_mode == AuthMode::Inherit)
        && !req.extra_auth.is_empty()
    {
        // Keep the explicit selector so reopening does not activate a block.
        write_kv_section(
            &mut out,
            "auth",
            &[KeyValue::new("mode", req.auth_mode.token())],
        );
    }

    if ws {
        // Each saved message is its own `body:ws` block, in list order.
        for message in &req.ws_messages {
            write_ws_message_section(&mut out, message);
        }
    } else {
        match req.body_kind {
            BodyKind::None => {}
            BodyKind::Json => write_text_section(&mut out, "body:json", &req.body_text),
            BodyKind::Text => write_text_section(&mut out, "body:text", &req.body_text),
            BodyKind::Xml => write_text_section(&mut out, "body:xml", &req.body_text),
            BodyKind::Sparql => write_text_section(&mut out, "body:sparql", &req.body_text),
            BodyKind::FormUrlEncoded => {
                write_kv_section(&mut out, "body:form-urlencoded", &req.body_form)
            }
            BodyKind::MultipartForm => {
                write_kv_section(&mut out, "body:multipart-form", &req.body_form)
            }
            BodyKind::File => write_kv_section(&mut out, "body:file", &req.body_form),
        }
    }

    for (token, content) in &req.extra_bodies {
        match content {
            BodyContent::Text(text) => {
                write_text_section(&mut out, &format!("body:{token}"), text);
            }
            BodyContent::Form(rows) => {
                write_kv_section(&mut out, &format!("body:{token}"), rows);
            }
        }
    }
    write_kv_section(&mut out, "vars:pre-request", &req.vars_pre);
    write_kv_section(&mut out, "vars:post-response", &req.vars_post);
    write_kv_section(&mut out, "assert", &req.asserts);
    if !req.script_pre.trim().is_empty() {
        write_text_section(&mut out, "script:pre-request", &req.script_pre);
    }
    if !req.script_post.trim().is_empty() {
        write_text_section(&mut out, "script:post-response", &req.script_post);
    }
    if !req.tests.trim().is_empty() {
        write_text_section(&mut out, "tests", &req.tests);
    }
    if !req.docs.trim().is_empty() {
        write_text_section(&mut out, "docs", &req.docs);
    }
    if req.timeout_ms.is_some()
        || req.timeout_inherit
        || req.keep_alive_ms.is_some()
        || req.follow_redirects.is_some()
        || req.forward_authorization_header.is_some()
        || req.max_redirects.is_some()
        || req.verify_tls.is_some()
        || req.encode_url.is_some()
        || !req.omit_headers.is_empty()
    {
        out.push_str("\nsettings {\n");
        if req.timeout_inherit {
            out.push_str("  timeout: inherit\n");
        } else if let Some(timeout) = req.timeout_ms {
            out.push_str(&format!("  timeout: {}\n", timeout));
        }
        if let Some(keep_alive) = req.keep_alive_ms {
            out.push_str(&format!("  keepAliveInterval: {}\n", keep_alive));
        }
        if let Some(follow) = req.follow_redirects {
            out.push_str(&format!("  followRedirects: {}\n", follow));
        }
        if let Some(forward) = req.forward_authorization_header {
            out.push_str(&format!("  forwardAuthorizationHeader: {}\n", forward));
        }
        if let Some(redirects) = req.max_redirects {
            out.push_str(&format!("  maxRedirects: {}\n", redirects));
        }
        if let Some(verify) = req.verify_tls {
            out.push_str(&format!("  verifyTls: {}\n", verify));
        }
        if let Some(encode) = req.encode_url {
            out.push_str(&format!("  encodeUrl: {}\n", encode));
        }
        if !req.omit_headers.is_empty() {
            out.push_str("  omitHeaders: [\n");
            for header in &req.omit_headers {
                let header = header.trim();
                if !header.is_empty() {
                    out.push_str(&format!("    {header}\n"));
                }
            }
            out.push_str("  ]\n");
        }
        out.push_str("}\n");
    }
    write_examples(&mut out, &req.examples);
    trim_end(&mut out);
    out.push('\n');
    out
}

pub fn write_defaults(defaults: &RequestDefaults, is_collection: bool) -> String {
    let mut out = String::new();
    out.push_str("meta {\n");
    if !defaults.name.is_empty() {
        out.push_str(&format!("  name: {}\n", format_value(&defaults.name)));
    }
    out.push_str(if is_collection {
        "  type: collection\n"
    } else {
        "  type: folder\n"
    });
    if let Some(seq) = defaults.seq {
        out.push_str(&format!("  seq: {}\n", seq));
    }
    if !defaults.tags.is_empty() {
        out.push_str("  tags: [\n");
        for tag in &defaults.tags {
            out.push_str(&format!("    {tag}\n"));
        }
        out.push_str("  ]\n");
    }
    out.push_str("}\n");
    write_kv_section(&mut out, "headers", &defaults.headers);
    if defaults.auth_mode != AuthMode::None && !defaults.auth_fields.is_empty() {
        write_kv_section(
            &mut out,
            &format!("auth:{}", defaults.auth_mode.token()),
            &defaults.auth_fields,
        );
    } else if defaults.auth_mode == AuthMode::Inherit || defaults.auth_mode == AuthMode::None {
        let auth = vec![KeyValue::new("mode", defaults.auth_mode.token())];
        write_kv_section(&mut out, "auth", &auth);
    }
    // Auth blocks saved by other tools stay in the file.
    for (token, fields) in &defaults.extra_auth {
        write_kv_section(&mut out, &format!("auth:{token}"), fields);
    }
    write_kv_section(&mut out, "vars:pre-request", &defaults.vars_pre);
    write_kv_section(&mut out, "vars:post-response", &defaults.vars_post);
    write_kv_section(&mut out, "assert", &defaults.asserts);
    if !defaults.script_pre.trim().is_empty() {
        write_text_section(&mut out, "script:pre-request", &defaults.script_pre);
    }
    if !defaults.script_post.trim().is_empty() {
        write_text_section(&mut out, "script:post-response", &defaults.script_post);
    }
    if !defaults.tests.trim().is_empty() {
        write_text_section(&mut out, "tests", &defaults.tests);
    }
    if !defaults.docs.trim().is_empty() {
        write_text_section(&mut out, "docs", &defaults.docs);
    }
    trim_end(&mut out);
    out.push('\n');
    out
}

pub fn write_environment(env: &Environment) -> String {
    let mut out = String::new();
    out.push_str("vars {\n");
    // Secret values live in the app-level secret store; the file keeps only
    // their names, as the official format does.
    let secret_names: HashSet<&str> = env.secrets.iter().map(|s| s.name.as_str()).collect();
    for var in &env.vars {
        if !var.key.is_empty() && secret_names.contains(var.key.as_str()) {
            continue;
        }
        if let Some(kind) = &var.kind {
            if !kind.is_empty() && kind != "text" {
                out.push_str(&format!("  @{}\n", kind));
            }
        }
        out.push_str(&format!("  {}", format_entry_line(var)));
    }
    out.push_str("}\n");
    if !env.secrets.is_empty() {
        // The official serializer joins the names with commas and no trailing
        // one, so match it byte for byte.
        let entries: Vec<String> = env
            .secrets
            .iter()
            .map(|secret| {
                let prefix = if secret.enabled { "" } else { "~" };
                format!("  {}{}", prefix, secret.name)
            })
            .collect();
        out.push_str(&format!("\nvars:secret [\n{}\n]\n", entries.join(",\n")));
    }
    out
}

pub fn write_collection_config(config: &CollectionConfig) -> String {
    serde_json::to_string_pretty(&config.clone().normalized()).unwrap_or_else(|_| "{}".to_string())
        + "\n"
}

/// The lines of every top-level `example { }` block, balanced across the
/// nested `request:`/`response:` blocks. Lines inside a `'''` span are never
/// counted, so JSON bodies with braces stay intact.
fn example_blocks<'a>(lines: &[&'a str]) -> Vec<Vec<&'a str>> {
    let mut blocks = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        let Some((name, true)) = header(lines[i]) else {
            i += 1;
            continue;
        };
        if name != "example" {
            i += 1;
            continue;
        }
        let (body, _next) = collect_block(lines, i + 1);
        blocks.push(body);
        i += 1;
        // Skip past the collected block; collect_block returned its lines,
        // and the scan resumes after the closing brace.
        while i < lines.len() && lines[i].trim() != "}" {
            i += 1;
        }
        i += 1;
    }
    blocks
}

/// Collects the lines of a `{ }` block that starts on the line before
/// `start`, until the braces balance. Returns the lines without the closing
/// brace and the index of the closing brace line.
fn collect_block<'a>(lines: &[&'a str], start: usize) -> (Vec<&'a str>, usize) {
    let mut depth = 1i32;
    let mut in_quotes = false;
    let mut body = Vec::new();
    let mut i = start;
    while i < lines.len() && depth > 0 {
        let line = lines[i];
        let mut rest = line;
        if in_quotes {
            if let Some(close) = rest.find("'''") {
                in_quotes = false;
                rest = &rest[close + 3..];
            } else {
                // Still inside the content span; braces never count here.
                body.push(line);
                i += 1;
                continue;
            }
        } else if let Some(open) = rest.find("'''") {
            // Braces before the span still count: `body { content: '''`.
            depth += brace_delta(&rest[..open]);
            in_quotes = true;
            rest = &rest[open + 3..];
            if let Some(close) = rest.find("'''") {
                in_quotes = false;
                rest = &rest[close + 3..];
            } else {
                rest = "";
            }
        }
        if !in_quotes {
            depth += brace_delta(rest);
        }
        body.push(line);
        i += 1;
    }
    // The last line is the block's closing brace; drop it.
    while body.last().is_some_and(|line| line.trim() == "}") {
        body.pop();
    }
    (body, i)
}

fn brace_delta(line: &str) -> i32 {
    let mut delta = 0;
    for c in line.chars() {
        match c {
            '{' => delta += 1,
            '}' => delta -= 1,
            _ => {}
        }
    }
    delta
}

/// Reads every `example { }` block of a request file.
pub fn parse_examples(text: &str) -> Vec<crate::model::RequestExample> {
    let lines: Vec<&str> = text.lines().map(|l| l.trim_end_matches('\r')).collect();
    parse_example_lines(&lines)
}

/// The example reader over lines that were split once for the whole file.
fn parse_example_lines<'a>(lines: &[&'a str]) -> Vec<crate::model::RequestExample> {
    example_blocks(lines)
        .iter()
        .map(|lines| parse_example(lines))
        .collect()
}

/// One nested block inside an example: `request: {`, `body:json: {`, ...
fn nested_block<'a>(lines: &[&'a str], i: &mut usize) -> Option<(String, Vec<&'a str>)> {
    let (name, true) = header(lines[*i])? else {
        return None;
    };
    let name = name.trim_end_matches(':').to_string();
    let (body, next) = collect_block(lines, *i + 1);
    *i = next;
    if *i < lines.len() {
        *i += 1; // past the closing brace line
    }
    Some((name, body))
}

fn parse_example(lines: &[&str]) -> crate::model::RequestExample {
    use crate::model::RequestExample;
    let mut example = RequestExample::default();
    let mut top = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        if header(lines[i]).is_some() {
            if let Some((name, body)) = nested_block(lines, &mut i) {
                match name.as_str() {
                    "request" => example.request = parse_example_request(&body),
                    "response" => example.response = parse_example_response(&body),
                    _ => {}
                }
                continue;
            }
        }
        top.push(lines[i]);
        i += 1;
    }
    let entries = parse_entries(&top);
    example.name = entry_value(&entries, "name");
    let description = entry_value(&entries, "description");
    example.description = if description.is_empty() {
        None
    } else {
        Some(description)
    };
    example
}

/// The content of a bare `''' ... '''` span inside a nested block. Unlike
/// parse_entries, the span has no `key:` prefix, so its lines are never read
/// as key/value rows.
fn triple_quoted_content(lines: &[&str]) -> Option<String> {
    let start = lines.iter().position(|line| line.contains("'''"))?;
    let mut end = start + 1;
    while end < lines.len() && !lines[end].contains("'''") {
        end += 1;
    }
    if start + 1 > end {
        return None;
    }
    let body: Vec<&str> = lines[start + 1..end.min(lines.len())].to_vec();
    if body.is_empty() {
        return None;
    }
    Some(dedent(&body))
}

fn parse_example_request(lines: &[&str]) -> crate::model::ExampleRequest {
    use crate::model::ExampleRequest;
    let mut out = ExampleRequest::default();
    let mut plain = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        if header(lines[i]).is_some() {
            if let Some((name, body)) = nested_block(lines, &mut i) {
                let entries = parse_entries(&body);
                match name.as_str() {
                    "params:query" => out.query = entries_to_kv(&entries),
                    "params:path" => out.path = entries_to_kv(&entries),
                    "headers" => out.headers = entries_to_kv(&entries),
                    token if token.starts_with("body:") => {
                        let token = token.trim_start_matches("body:").to_string();
                        let text_body = matches!(
                            token.as_str(),
                            "json" | "text" | "xml" | "sparql" | "graphql" | "graphql:vars"
                        );
                        if text_body {
                            out.body_text = triple_quoted_content(&body);
                        } else {
                            out.body_form = entries_to_kv(&entries);
                        }
                        out.mode = Some(token);
                    }
                    _ => {}
                }
                continue;
            }
        }
        plain.push(lines[i]);
        i += 1;
    }
    let entries = parse_entries(&plain);
    out.url = entry_value(&entries, "url");
    out.method = entry_value(&entries, "method");
    let mode = entry_value(&entries, "mode");
    if !mode.is_empty() {
        out.mode = Some(mode);
    }
    out
}

fn parse_example_response(lines: &[&str]) -> crate::model::ExampleResponse {
    use crate::model::ExampleResponse;
    let mut out = ExampleResponse::default();
    let mut plain = Vec::new();
    let mut i = 0usize;
    while i < lines.len() {
        if header(lines[i]).is_some() {
            if let Some((name, body)) = nested_block(lines, &mut i) {
                let entries = parse_entries(&body);
                match name.as_str() {
                    "status" => {
                        out.status = entry_value(&entries, "code").parse().unwrap_or(0);
                        out.status_text = entry_value(&entries, "text");
                    }
                    "headers" => out.headers = entries_to_kv(&entries),
                    "body" => {
                        out.body_type = entry_value(&entries, "type");
                        out.body = entry_value(&entries, "content");
                    }
                    _ => {}
                }
                continue;
            }
        }
        plain.push(lines[i]);
        i += 1;
    }
    out
}

/// Appends every example as an `example { }` block, as the official
/// jsonToBru example serializer lays them out.
fn write_examples(out: &mut String, examples: &[crate::model::RequestExample]) {
    use crate::model::ExampleRequest;
    for example in examples {
        out.push_str("\nexample {\n");
        out.push_str(&format!("  name: {}\n", format_value(&example.name)));
        if let Some(description) = example
            .description
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            out.push_str(&format!("  description: {}\n", format_value(description)));
        }
        let request: &ExampleRequest = &example.request;
        let method = if request.method.trim().is_empty() {
            "get".to_string()
        } else {
            request.method.trim().to_ascii_lowercase()
        };
        out.push_str("\n  request: {\n");
        out.push_str(&format!("    url: {}\n", format_value(&request.url)));
        out.push_str(&format!("    method: {method}\n"));
        if let Some(mode) = request.mode.as_deref().filter(|m| !m.trim().is_empty()) {
            out.push_str(&format!("    mode: {mode}\n"));
        }
        nested_kv(out, "params:query", &request.query);
        nested_kv(out, "params:path", &request.path);
        nested_kv(out, "headers", &request.headers);
        match request.mode.as_deref() {
            Some("form-urlencoded") | Some("multipart-form") | Some("file") => {
                nested_kv(
                    out,
                    &format!("body:{}", request.mode.clone().unwrap()),
                    &request.body_form,
                );
            }
            _ => {
                if let Some(text) = request
                    .body_text
                    .as_deref()
                    .filter(|text| !text.trim().is_empty())
                {
                    let token = request.mode.clone().unwrap_or_else(|| "json".to_string());
                    nested_text(out, &format!("body:{token}:"), text);
                }
            }
        }
        out.push_str("  }\n");
        out.push_str("\n  response: {\n");
        out.push_str("    status: {\n");
        out.push_str(&format!("      code: {}\n", example.response.status));
        if !example.response.status_text.trim().is_empty() {
            out.push_str(&format!(
                "      text: {}\n",
                format_value(example.response.status_text.trim())
            ));
        }
        out.push_str("    }\n");
        nested_kv(out, "headers", &example.response.headers);
        if !example.response.body.trim().is_empty() || !example.response.body_type.is_empty() {
            out.push_str("\n    body {\n");
            if !example.response.body_type.is_empty() {
                out.push_str(&format!("      type: {}\n", example.response.body_type));
            }
            if !example.response.body.trim().is_empty() {
                out.push_str("      content: '''\n");
                for line in example.response.body.lines() {
                    if line.is_empty() {
                        out.push('\n');
                    } else {
                        out.push_str("      ");
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                out.push_str("      '''\n");
            }
            out.push_str("    }\n");
        }
        out.push_str("  }\n");
        out.push_str("}\n");
    }
}

/// A `name { }` block nested inside an example, at one indent level deeper
/// than `write_kv_section` emits.
fn nested_kv(out: &mut String, name: &str, entries: &[KeyValue]) {
    if entries.is_empty() {
        return;
    }
    out.push('\n');
    out.push_str("    ");
    out.push_str(name);
    out.push_str(" {\n");
    for entry in entries {
        out.push_str("      ");
        out.push_str(&format_entry_line(entry));
        out.push('\n');
    }
    out.push_str("    }\n");
}

/// A `name: { ''' ... ''' }` text block inside an example.
fn nested_text(out: &mut String, name: &str, text: &str) {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.trim().is_empty() {
        return;
    }
    out.push('\n');
    out.push_str("    ");
    out.push_str(name);
    out.push_str(" {\n");
    out.push_str("      '''\n");
    for line in text.lines() {
        if line.is_empty() {
            out.push('\n');
        } else {
            out.push_str("      ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push_str("      '''\n");
    out.push_str("    }\n");
}

fn write_kv_section(out: &mut String, name: &str, entries: &[KeyValue]) {
    if entries.is_empty() {
        return;
    }
    out.push('\n');
    out.push_str(name);
    out.push_str(" {\n");
    for entry in entries {
        if let Some(description) = &entry.description {
            if !description.is_empty() {
                for line in description_annotation(description) {
                    out.push_str("  ");
                    out.push_str(&line);
                    out.push('\n');
                }
            }
        }
        out.push_str(&format!("  {}\n", format_entry_line(entry)));
    }
    out.push_str("}\n");
}

/// The `@description(...)` annotation lines for an entry, following the
/// official serialization: single-quoted when plain, double-quoted when the
/// text contains quotes, and a `'''` block across multiple lines.
fn description_annotation(description: &str) -> Vec<String> {
    if description.contains('\n') {
        let mut lines = vec!["@description('''".to_string()];
        let block = escape_multiline_description(description);
        for line in block.lines() {
            lines.push(format!("  {line}"));
        }
        lines.push("''')".to_string());
        return lines;
    }
    if description.contains('\'') {
        return vec![format!(
            "@description(\"{}\")",
            escape_double_quoted(description)
        )];
    }
    vec![format!("@description('{description}')")]
}

fn write_text_section(out: &mut String, name: &str, text: &str) {
    let text = text.trim_end_matches(['\r', '\n']);
    if text.trim().is_empty() {
        return;
    }
    out.push('\n');
    out.push_str(name);
    out.push_str(" {\n");
    for line in text.lines() {
        // An empty line stays empty: indenting it would leave trailing spaces.
        if !line.is_empty() {
            out.push_str("  ");
            out.push_str(line);
        }
        out.push('\n');
    }
    out.push_str("}\n");
}

fn format_entry_line(entry: &KeyValue) -> String {
    let mut out = String::new();
    if !entry.enabled {
        out.push('~');
    }
    if entry.local {
        out.push('@');
    }
    out.push_str(&format_key(&entry.key));
    out.push_str(": ");
    if entry.value.contains('\n') {
        out.push_str("'''\n");
        // A value carrying its own triple quotes is escaped, the way
        // descriptions are, so it cannot close the block early.
        let escaped = escape_multiline_description(&entry.value);
        for line in escaped.lines() {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("  '''");
    } else {
        out.push_str(&entry.value);
    }
    // The content type of a multipart part or of a File / Binary body's file
    // is an annotation after the value, unless the value ends with one.
    if let Some(annotation) = content_type_annotation(entry) {
        out.push_str(&annotation);
    }
    out
}

fn format_key(key: &str) -> String {
    if key.is_empty()
        || key.chars().any(|c| {
            c.is_whitespace() || matches!(c, ':' | '"' | '{' | '}' | '#' | '~' | '@' | '\'')
        })
    {
        serde_json::to_string(key).unwrap_or_else(|_| format!("\"{}\"", key.replace('"', "\\\"")))
    } else {
        key.to_string()
    }
}

fn format_value(value: &str) -> String {
    value.replace('\r', "").replace('\n', " ")
}

/// One `body:ws` block, as the official serializer writes it: the name, the
/// type only when set, `selected` only when true, and the content always in
/// a `'''` block.
fn write_ws_message_section(out: &mut String, message: &WsMessage) {
    out.push('\n');
    out.push_str("body:ws {\n");
    out.push_str(&format!("  name: {}\n", format_value(&message.name)));
    let kind = message.kind.trim();
    if !kind.is_empty() {
        out.push_str(&format!("  type: {}\n", format_value(kind)));
    }
    if message.selected {
        out.push_str("  selected: true\n");
    }
    out.push_str("  content: '''\n");
    for line in message.content.replace('\r', "").split('\n') {
        // An empty line stays empty: indenting it would leave trailing spaces.
        if !line.is_empty() {
            out.push_str("    ");
            out.push_str(line);
        }
        out.push('\n');
    }
    out.push_str("  '''\n");
    out.push_str("}\n");
}

fn trim_end(out: &mut String) {
    while out.ends_with('\n') || out.ends_with(' ') {
        out.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assert_descriptions_round_trip_through_annotations() {
        let mut plain = KeyValue::new("res.status", "eq 200");
        plain.description = Some("checks the status".to_string());
        let mut multiline = KeyValue::new("res.body.id", "eq 1");
        multiline.enabled = false;
        multiline.description = Some("line one\nline two".to_string());
        let rows = vec![plain, multiline];
        let mut text = String::new();
        write_kv_section(&mut text, "assert", &rows);

        let request = parse_request(&format!("meta {{\n  name: X\n  type: http\n}}\n{text}"));
        assert_eq!(request.asserts.len(), 2);
        assert_eq!(
            request.asserts[0].description.as_deref(),
            Some("checks the status")
        );
        assert!(request.asserts[0].enabled);
        // The multiline block keeps its line breaks and the disabled marker.
        assert_eq!(
            request.asserts[1].description.as_deref(),
            Some("line one\nline two")
        );
        assert!(!request.asserts[1].enabled);
    }

    #[test]
    fn a_request_that_inherits_auth_keeps_it() {
        let text = "meta {\n  name: X\n  type: http\n}\n\nget {\n  url: {{host}}/json\n  body: none\n  auth: inherit\n}\n";
        let request = parse_request(text);
        assert_eq!(request.auth_mode, AuthMode::Inherit);
        assert!(request.auth_fields.is_empty());
    }

    #[test]
    fn a_request_without_auth_stays_without_auth() {
        // "No Auth" must survive the round trip: it opts the request out of
        // the collection and folder auth at send time.
        let text = "meta {\n  name: X\n  type: http\n}\n\nget {\n  url: {{host}}/json\n  body: none\n  auth: none\n}\n";
        let request = parse_request(text);
        assert_eq!(request.auth_mode, AuthMode::None);
        assert!(request.auth_fields.is_empty());
        // And the selector the writer emits round-trips as well.
        assert!(write_request(&request).contains("auth: none"));
    }

    #[test]
    fn official_oauth1_field_spellings_are_read() {
        // Official Bruno writes snake_case keys in `auth:oauth1` (upstream
        // bruToJson.js); the request must open with the values in place.
        let text = "meta {\n  name: X\n  type: http\n}\n\nget {\n  url: {{host}}/json\n  body: none\n  auth: oauth1\n}\n\nauth:oauth1 {\n  consumer_key: ck\n  consumer_secret: cs\n  access_token: at\n  token_secret: ts\n  signature_method: HMAC-SHA256\n  placement: header\n  include_body_hash: true\n}\n";
        let request = parse_request(text);
        assert_eq!(request.auth_mode, AuthMode::Oauth1);
        let field = |key: &str| {
            request
                .auth_fields
                .iter()
                .find(|field| field.key == key)
                .map(|field| field.value.as_str())
        };
        assert_eq!(field("consumer_key"), Some("ck"));
        assert_eq!(field("consumer_secret"), Some("cs"));
        assert_eq!(field("access_token"), Some("at"));
        assert_eq!(field("token_secret"), Some("ts"));
        assert_eq!(field("signature_method"), Some("HMAC-SHA256"));
        assert_eq!(field("placement"), Some("header"));
        assert_eq!(field("include_body_hash"), Some("true"));
        // Older files with the legacy key still open with the placement in place.
        let legacy =
            parse_request(&text.replace("placement: header", "add_params_to: queryparams"));
        assert!(legacy
            .auth_fields
            .iter()
            .any(|field| field.key == "placement" && field.value == "query"));
    }

    #[test]
    fn preserves_proxy_and_client_certificates() {
        let text = r#"{
  "version": "1",
  "name": "Net",
  "type": "collection",
  "http": { "version": "http1" },
  "proxy": {
    "enabled": true,
    "protocol": "socks5",
    "hostname": "127.0.0.1",
    "port": 1080,
    "auth": { "enabled": true, "username": "u", "password": "p" },
    "bypassProxy": "localhost,*.internal"
  },
  "clientCertificates": {
    "enabled": true,
    "certs": [
      {
        "domain": "api.example.com",
        "type": "pfx",
        "certFilePath": "",
        "keyFilePath": "",
        "pfxFilePath": "client.pfx",
        "passphrase": "secret"
      }
    ]
  }
}"#;
        let config = parse_collection_config(text);
        assert_eq!(config.http_version(), Some("1.1"));
        let proxy = config.proxy.as_ref().expect("proxy parsed");
        assert!(proxy.enabled);
        assert_eq!(proxy.protocol, "socks5");
        assert_eq!(proxy.port, Some(1080));
        assert_eq!(proxy.bypass_proxy, "localhost,*.internal");
        let certs = config.client_certificates.as_ref().expect("certs parsed");
        assert_eq!(certs.certs.len(), 1);
        assert_eq!(certs.certs[0].pfx_file_path, "client.pfx");
        assert_eq!(certs.certs[0].passphrase, "secret");

        // Saving migrates the legacy `http` field to the official
        // requestSettings.http.httpVersion shape.
        let written = write_collection_config(&config);
        assert!(written.contains("requestSettings"));
        assert!(written.contains("\"httpVersion\": \"1.1\""));
        assert!(!written.contains("\"http1\""));
        let reparsed = parse_collection_config(&written);
        assert_eq!(reparsed.http_version(), Some("1.1"));
        assert_eq!(
            reparsed.proxy.as_ref().expect("proxy kept").bypass_proxy,
            "localhost,*.internal"
        );
        assert_eq!(
            reparsed.client_certificates.expect("certs kept").certs[0].domain,
            "api.example.com"
        );
    }

    const SAMPLE: &str = r#"meta {
  name: Send Bulk SMS
  type: http
  seq: 1
  tags: [
    foo
    bar
  ]
}

get {
  url: https://example.com/send
  body: json
  auth: bearer
}

params:query {
  apiKey: secret
  ~message: hello
}

headers {
  content-type: application/json
}

auth:bearer {
  token: 123
}

body:json {
  {
    "hello": "world"
  }
}

tests {
  test("ok", function() {
    expect(res.getStatus()).to.equal(200);
  });
}
"#;

    #[test]
    fn parses_request() {
        let req = parse_request(SAMPLE);
        assert_eq!(req.name, "Send Bulk SMS");
        assert_eq!(req.method, "GET");
        assert_eq!(req.url, "https://example.com/send");
        assert_eq!(req.body_kind, BodyKind::Json);
        assert_eq!(req.query.len(), 2);
        assert!(!req.query[1].enabled);
        assert_eq!(req.auth_mode, AuthMode::Bearer);
        assert_eq!(req.auth_field("token"), "123");
        assert_eq!(req.body_text, "{\n  \"hello\": \"world\"\n}");
        assert!(req.tests.contains("expect(res.getStatus())"));
        assert_eq!(req.tags, vec!["foo", "bar"]);
    }

    #[test]
    fn round_trips_request() {
        let req = parse_request(SAMPLE);
        let text = write_request(&req);
        let again = parse_request(&text);
        assert_eq!(again.name, req.name);
        assert_eq!(again.url, req.url);
        assert_eq!(again.body_text, req.body_text);
        assert_eq!(again.auth_mode, req.auth_mode);
        assert_eq!(again.query.len(), req.query.len());
        assert_eq!(again.tests.trim(), req.tests.trim());
    }

    #[test]
    fn settings_round_trip_including_max_redirects() {
        let input = concat!(
            "meta {\n  name: Settings\n  type: http\n}\n\n",
            "get {\n  url: https://example.com/send\n}\n\n",
            "settings {\n  timeout: 60000\n  followRedirects: false\n",
            "  maxRedirects: 7\n  verifyTls: false\n  encodeUrl: true\n}\n",
        );
        let req = parse_request(input);
        assert_eq!(req.max_redirects, Some(7));
        let again = parse_request(&write_request(&req));
        assert_eq!(again.max_redirects, Some(7));
        assert_eq!(again.follow_redirects, Some(false));
        assert_eq!(again.timeout_ms, Some(60000));
        assert_eq!(again.verify_tls, Some(false));
        assert_eq!(again.encode_url, Some(true));
    }

    #[test]
    fn settings_keep_the_official_inherit_forward_and_omit_fields() {
        let input = concat!(
            "meta {\n  name: Settings\n  type: http\n}\n\n",
            "get {\n  url: https://example.com/send\n}\n\n",
            "settings {\n  timeout: inherit\n  forwardAuthorizationHeader: false\n",
            "  encodeUrl: false\n  maxRedirects: 0\n",
            "  omitHeaders: [\n    User-Agent\n    Accept\n  ]\n}\n",
        );
        let req = parse_request(input);
        assert!(req.timeout_inherit);
        assert_eq!(req.timeout_ms, None);
        assert_eq!(req.forward_authorization_header, Some(false));
        assert_eq!(req.encode_url, Some(false));
        assert_eq!(req.max_redirects, Some(0));
        assert_eq!(
            req.omit_headers,
            vec!["User-Agent".to_string(), "Accept".to_string()]
        );
        let written = write_request(&req);
        assert!(written.contains("timeout: inherit"), "{written}");
        assert!(
            written.contains("forwardAuthorizationHeader: false"),
            "{written}"
        );
        assert!(written.contains("maxRedirects: 0"), "{written}");
        assert!(written.contains("omitHeaders: ["), "{written}");
        assert!(written.contains("User-Agent"), "{written}");
        let again = parse_request(&written);
        assert_eq!(again.timeout_inherit, true);
        assert_eq!(again.timeout_ms, None);
        assert_eq!(again.forward_authorization_header, Some(false));
        assert_eq!(again.omit_headers, req.omit_headers);
        assert_eq!(again.max_redirects, Some(0));
    }

    #[test]
    fn settings_defaults_follow_the_official_parser() {
        // A settings block always yields timeout 0 and encodeUrl false when
        // they are absent, like the official `bruToJson` settings rule.
        let req = parse_request(
            "meta {\n  name: Defaults\n  type: http\n}\n\nget {\n  url: https://example.com\n}\n\nsettings {\n  followRedirects: true\n}\n",
        );
        assert_eq!(req.timeout_ms, Some(0));
        assert!(!req.timeout_inherit);
        assert_eq!(req.encode_url, Some(false));
        assert_eq!(req.follow_redirects, Some(true));
        assert_eq!(req.forward_authorization_header, None);
        assert_eq!(req.max_redirects, None);

        // Without a settings block nothing is set and the fields inherit.
        let plain = parse_request(
            "meta {\n  name: Plain\n  type: http\n}\n\nget {\n  url: https://example.com\n}\n",
        );
        assert_eq!(plain.timeout_ms, None);
        assert_eq!(plain.encode_url, None);
        assert_eq!(plain.follow_redirects, None);
    }

    #[test]
    fn an_indented_line_never_opens_a_top_level_section() {
        // A crafted body line that looks like a section header stays body
        // text: it must not come back as a section of its own on reload.
        let input = concat!(
            "meta {\n  name: Hooked\n  type: http\n}\n\n",
            "script:pre-request {\n  body:json {\n    injected\n  }\n}\n",
        );
        let doc = parse_doc(input);
        assert!(doc.section("body:json").is_none());
        let req = parse_request(input);
        assert!(
            req.script_pre.contains("body:json {"),
            "{:?}",
            req.script_pre
        );
        let again = parse_request(&write_request(&req));
        assert_eq!(again.script_pre, req.script_pre);
    }

    #[test]
    fn a_multiline_value_escapes_its_triple_quotes() {
        let input = concat!(
            "meta {\n  name: Quotes\n  type: http\n}\n\n",
            "headers {\n  note: '''\n    a\n    b\n  '''\n}\n",
        );
        let mut req = parse_request(input);
        req.headers[0].value = "a\n''' quoted '''\nb".to_string();
        let text = write_request(&req);
        // The inner quotes are escaped, so the block does not close early.
        assert!(text.contains("    \\'\\'\\' quoted \\'\\'\\'\n"), "{text}");
        let again = parse_request(&text);
        assert_eq!(again.headers[0].value, "a\n''' quoted '''\nb");
        assert_eq!(again.headers.len(), 1);
    }

    #[test]
    fn multipart_rows_keep_their_type_and_write_it_as_an_annotation() {
        let input = r#"meta {
  name: Upload
  type: http
}

post {
  url: https://example.com/upload
  body: multipart-form
  auth: none
}

body:multipart-form {
  note: hi @contentType(text/plain)
  ~off: skipped
  upload: @file(./a.png|./b.png) @contentType(image/png)
  field: '''
    Line1
    Line2
  ''' @contentType(text/plain)
}
"#;
        let req = parse_request(input);
        let rows = &req.body_form;
        // The type leaves the text value, as in the YAML format.
        assert_eq!(rows[0].value, "hi");
        assert_eq!(rows[0].kind.as_deref(), Some("text"));
        assert_eq!(rows[0].content_type.as_deref(), Some("text/plain"));
        assert!(!rows[1].enabled);
        assert_eq!(rows[2].kind.as_deref(), Some("file"));
        assert_eq!(
            rows[2].value,
            "@file(./a.png|./b.png) @contentType(image/png)"
        );
        assert_eq!(rows[2].content_type.as_deref(), Some("image/png"));
        assert_eq!(rows[3].value, "Line1\nLine2");
        assert_eq!(rows[3].content_type.as_deref(), Some("text/plain"));

        // The type is written back as the annotation the official format has.
        let text = write_request(&req);
        assert!(
            text.contains("  note: hi @contentType(text/plain)\n"),
            "{text}"
        );
        assert!(text.contains("  ~off: skipped\n"), "{text}");
        assert!(
            text.contains("  upload: @file(./a.png|./b.png) @contentType(image/png)\n"),
            "{text}"
        );
        assert!(text.contains("  ''' @contentType(text/plain)\n"), "{text}");
        assert_eq!(parse_request(&text).body_form, req.body_form);
    }

    #[test]
    fn a_file_body_keeps_its_path_in_the_value() {
        let input = r#"meta {
  name: Upload
  type: http
}

post {
  url: https://example.com/file
  body: file
  auth: none
}

body:file {
  file: @file(./data.bin) @contentType(image/png)
  ~file: @file(./old.bin)
}
"#;
        let req = parse_request(input);
        assert_eq!(
            req.body_form[0].value,
            "@file(./data.bin) @contentType(image/png)"
        );
        assert_eq!(req.body_form[0].content_type.as_deref(), Some("image/png"));
        assert_eq!(req.body_form[1].value, "@file(./old.bin)");
        assert!(!req.body_form[1].enabled);
        let text = write_request(&req);
        assert!(
            text.contains("  file: @file(./data.bin) @contentType(image/png)\n"),
            "{text}"
        );
        assert!(text.contains("  ~file: @file(./old.bin)\n"), "{text}");
        assert_eq!(parse_request(&text).body_form, req.body_form);

        // An earlier table had the path typed into the key and the type into
        // the value; both come back the way the file keeps them.
        let typed = "body:file {\n  ./data.bin: image/png\n}\n";
        let req = parse_request(typed);
        assert_eq!(req.body_form[0].key, "file");
        assert_eq!(
            req.body_form[0].value,
            "@file(./data.bin) @contentType(image/png)"
        );
        assert_eq!(req.body_form[0].content_type.as_deref(), Some("image/png"));
    }

    #[test]
    fn round_trips_extended_auth_blocks() {
        let input = r#"meta {
  name: Extended auth
  type: http
}

get {
  url: https://example.com/resource
  auth: akamai-edgegrid
}

auth:akamai-edgegrid {
  accessToken: access
  clientToken: client
  clientSecret: secret
}

auth:awsv4 {
  accessKeyId: AKIDEXAMPLE
  secretAccessKey: secret
  service: execute-api
  region: us-east-1
}

auth:oauth2 {
  grant_type: client_credentials
  access_token_url: https://example.com/token
  client_id: id
  client_secret: secret
  scope: read
}
"#;
        let req = parse_request(input);
        assert_eq!(req.auth_mode, AuthMode::EdgeGrid);
        assert_eq!(req.auth_field("clientToken"), "client");
        assert_eq!(req.extra_auth.len(), 2);

        let text = write_request(&req);
        assert!(text.contains("auth: akamai-edgegrid"));
        assert!(text.contains("auth:akamai-edgegrid {"));
        assert!(text.contains("auth:awsv4 {"));
        assert!(text.contains("auth:oauth2 {"));

        let again = parse_request(&text);
        assert_eq!(again.auth_mode, AuthMode::EdgeGrid);
        assert_eq!(again.auth_field("clientSecret"), "secret");
        assert_eq!(again.extra_auth.len(), 2);

        // The OAuth2 block selected explicitly uses the official snake_case keys.
        let oauth = input.replace("auth: akamai-edgegrid", "auth: oauth2");
        let oauth_req = parse_request(&oauth);
        assert_eq!(oauth_req.auth_mode, AuthMode::OAuth2);
        assert_eq!(oauth_req.auth_field("grant_type"), "client_credentials");
        assert_eq!(
            oauth_req.auth_field("access_token_url"),
            "https://example.com/token"
        );
    }

    #[test]
    fn parses_environment() {
        let env = parse_environment(
            "Local",
            "vars {\n  host: http://localhost\n  @number\n  port: 3000\n}\nvars:secret [\n  token,\n  password\n]\n",
        );
        assert_eq!(env.name, "Local");
        assert_eq!(env.vars[0].value, "http://localhost");
        assert_eq!(env.vars[1].kind.as_deref(), Some("number"));
        assert_eq!(
            env.secrets,
            vec![
                crate::model::SecretVar {
                    name: "token".to_string(),
                    enabled: true
                },
                crate::model::SecretVar {
                    name: "password".to_string(),
                    enabled: true
                },
            ]
        );
    }

    #[test]
    fn keeps_disabled_secrets_and_drops_their_values() {
        let env = parse_environment(
            "Local",
            "vars {\n  token: abc\n  ~old: xyz\n}\nvars:secret [\n  token,\n  ~old\n]\n",
        );
        assert_eq!(
            env.secrets,
            vec![
                crate::model::SecretVar {
                    name: "token".to_string(),
                    enabled: true
                },
                crate::model::SecretVar {
                    name: "old".to_string(),
                    enabled: false
                },
            ]
        );
        // A value read from a file written by an older APICat is kept in
        // memory, so it can be migrated into the secret store on save.
        assert!(env.vars.iter().any(|row| row.key == "token" && row.enabled));
        assert!(!env.vars.iter().any(|row| row.key == "old" && row.enabled));
        let written = write_environment(&env);
        // The file keeps the names only, as in the official format.
        assert!(written.contains("vars:secret [\n  token,\n  ~old\n]"));
        assert!(!written.contains("abc"), "{written}");
        assert!(!written.contains("xyz"), "{written}");
    }

    /// The example block layout of the official
    /// `v2/tests/examples/fixtures/bru/examples-complex.bru` fixture.
    const EXAMPLES_FIXTURE: &str = r#"meta {
  name: With Examples
  type: http
  seq: 1
}

get {
  url: https://api.example.com/json
  body: none
  auth: none
}

example {
  name: JSON API Example
  description: An example using JSON format

  request: {
    url: https://api.example.com/json
    method: post
    mode: json

    params:query {
      limit: 10
    }

    headers {
      accept: application/json
    }

    body:json: {
      '''
      { "format": "json", "nested": { "brace": 1 } }
      '''
    }
  }

  response: {
    status: {
      code: 201
      text: Created
    }

    headers {
      content-type: application/json
    }

    body {
      type: json
      content: '''
      { "id": 1, "ok": true }
      '''
    }
  }
}

example {
  name: Form Example

  request: {
    url: https://api.example.com/form
    method: post
    mode: form-urlencoded

    body:form-urlencoded {
      key: value
    }
  }

  response: {
    status: {
      code: 200
    }

    body {
      type: text
      content: '''
      done
      '''
    }
  }
}
"#;

    #[test]
    fn parses_and_writes_examples() {
        let req = parse_request(EXAMPLES_FIXTURE);
        assert_eq!(req.examples.len(), 2, "both example blocks");

        let first = &req.examples[0];
        assert_eq!(first.name, "JSON API Example");
        assert_eq!(
            first.description.as_deref(),
            Some("An example using JSON format")
        );
        assert_eq!(first.request.url, "https://api.example.com/json");
        assert_eq!(first.request.method, "post");
        assert_eq!(first.request.mode.as_deref(), Some("json"));
        assert_eq!(first.request.query.len(), 1);
        assert_eq!(first.request.query[0].key, "limit");
        assert_eq!(first.request.headers[0].key, "accept");
        assert!(first
            .request
            .body_text
            .as_deref()
            .is_some_and(|body| body.contains("\"nested\"")));
        assert_eq!(first.response.status, 201);
        assert_eq!(first.response.status_text, "Created");
        assert_eq!(first.response.body_type, "json");
        assert!(first.response.body.contains("\"ok\": true"));

        let second = &req.examples[1];
        assert_eq!(second.description, None);
        assert_eq!(second.request.mode.as_deref(), Some("form-urlencoded"));
        assert_eq!(second.request.body_form[0].key, "key");
        assert_eq!(second.response.status, 200);
        assert_eq!(second.response.body_type, "text");

        // The written file parses back into the same examples.
        let written = write_request(&req);
        let again = parse_request(&written);
        assert_eq!(again.examples, req.examples);
        assert!(written.contains("example {"));
        assert!(written.contains("body:json: {"));
        assert!(written.contains("content: '''"));
    }

    #[test]
    fn round_trips_a_websocket_request_and_its_messages() {
        let text = "meta {\n  name: Echo\n  type: ws\n  seq: 2\n}\n\nws {\n  url: ws://localhost:9001/socket\n  body: ws\n  auth: inherit\n}\n\nheaders {\n  x-token: abc\n}\n\nbody:ws {\n  name: greeting\n  type: json\n  selected: true\n  content: '''\n    {\n      \"hello\": \"world\"\n    }\n  '''\n}\n\nbody:ws {\n  name: plain\n  type: text\n  selected: false\n  content: ping\n}\n";
        let request = parse_request(text);
        assert_eq!(request.kind, RequestKind::Ws);
        assert_eq!(request.method, "WS");
        assert_eq!(request.url, "ws://localhost:9001/socket");
        assert_eq!(request.auth_mode, AuthMode::Inherit);
        assert_eq!(request.headers.len(), 1);
        assert_eq!(request.ws_messages.len(), 2);
        assert_eq!(request.ws_messages[0].name, "greeting");
        assert_eq!(request.ws_messages[0].kind, "json");
        assert!(request.ws_messages[0].selected);
        assert!(request.ws_messages[0]
            .content
            .contains("\"hello\": \"world\""));
        assert_eq!(request.ws_messages[1].content, "ping");
        assert!(!request.ws_messages[1].selected);

        let written = write_request(&request);
        assert!(written.contains("  type: ws\n"), "{written}");
        assert!(written.contains("ws {\n  url: ws://localhost:9001/socket\n"));
        assert_eq!(written.matches("body:ws {").count(), 2);
        let again = parse_request(&written);
        assert_eq!(again.kind, RequestKind::Ws);
        assert_eq!(again.ws_messages, request.ws_messages);
        assert_eq!(again.headers, request.headers);
    }

    #[test]
    fn round_trips_oauth2_additional_parameter_sections() {
        let text = "meta {\n  name: OAuth2 Additional Params\n  type: http\n}\n\nget {\n  url: https://api.usebruno.com/protected\n  body: none\n  auth: oauth2\n}\n\nauth:oauth2 {\n  grant_type: authorization_code\n  client_id: cid\n  client_secret: secret\n  authorization_url: https://auth.example.com/authorize\n  access_token_url: https://auth.example.com/token\n}\n\nauth:oauth2:additional_params:auth_req:headers {\n  auth-header: auth-header-value\n  ~disabled-auth-header: disabled-auth-header-value\n}\n\nauth:oauth2:additional_params:access_token_req:body {\n  token-body: token-body-value\n  ~disabled-token-body: disabled-token-body-value\n}\n\nauth:oauth2:additional_params:refresh_token_req:queryparams {\n  refresh-query: refresh-query-value\n}\n";
        let request = parse_request(text);
        assert_eq!(request.auth_mode, AuthMode::OAuth2);
        assert_eq!(request.auth_field("grant_type"), "authorization_code");
        assert_eq!(request.extra_auth.len(), 3);
        let headers = request
            .extra_auth
            .iter()
            .find(|(name, _)| name == "oauth2:additional_params:auth_req:headers")
            .expect("auth headers");
        assert_eq!(headers.1.len(), 2);
        assert!(headers.1[0].enabled);
        assert_eq!(headers.1[0].key, "auth-header");
        assert!(!headers.1[1].enabled);
        assert_eq!(headers.1[1].key, "disabled-auth-header");

        let written = write_request(&request);
        assert!(
            written.contains("auth:oauth2:additional_params:auth_req:headers {"),
            "{written}"
        );
        assert!(written.contains("~disabled-auth-header"), "{written}");
        let again = parse_request(&written);
        assert_eq!(again.extra_auth.len(), 3);
        let headers = again
            .extra_auth
            .iter()
            .find(|(name, _)| name == "oauth2:additional_params:auth_req:headers")
            .expect("auth headers after roundtrip");
        assert_eq!(headers.1.len(), 2);
        assert!(!headers.1[1].enabled);
    }
}
