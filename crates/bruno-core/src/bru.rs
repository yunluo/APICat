//! Reader and writer for the Bruno .bru file format.
//!
//! The parser is deliberately line based, like the format itself. It understands all
//! sections used by the desktop app for HTTP requests, folders, collections and environments,
//! and keeps unknown sections out of the way instead of failing on them.

use crate::model::{
    AuthMode, BodyKind, CollectionConfig, Environment, KeyValue, Request, RequestDefaults,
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
    let mut doc = BruDoc::default();
    let mut i = 0usize;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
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
            while i < lines.len() && lines[i].trim_end() != "}" {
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
            while i < lines.len() && lines[i].trim_end() != "]" {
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
    let mut out: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.len() >= indent {
                l[indent..].to_string()
            } else {
                String::new()
            }
        })
        .collect();
    while out.last().is_some_and(|l| l.trim().is_empty()) {
        out.pop();
    }
    while out.first().is_some_and(|l| l.trim().is_empty()) {
        out.remove(0);
    }
    out.join("\n")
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
        let Some((key, value)) = split_kv(trimmed) else {
            if trimmed.starts_with('@') {
                pending.push(trimmed.to_string());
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
            while i < lines.len() && lines[i].trim() != "'''" {
                body.push(lines[i]);
                i += 1;
            }
            value = dedent(&body);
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
            description: None,
            local: e.local,
            kind: e
                .annotations
                .iter()
                .find_map(|a| a.strip_prefix('@').map(|s| s.to_string())),
            content_type: None,
        })
        .collect()
}

/// Reads a request from .bru text. Unknown or newer sections are ignored rather than rejected.
pub fn parse_request(text: &str) -> Request {
    let doc = parse_doc(text);
    let mut req = Request::default();
    let mut method_block = String::new();
    let mut meta_entries: &[BruEntry] = &[];
    let mut body_token = String::new();
    let mut auth_token = String::new();
    let mut auth_specified = false;

    if let Some(meta) = doc.section("meta") {
        meta_entries = &meta.entries;
        req.name = entry_value(&meta.entries, "name");
        req.seq = entry_value(&meta.entries, "seq").parse::<i64>().ok();
        req.tags = entry_value(&meta.entries, "tags")
            .split(|c| c == ',' || c == '\n')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
    }

    for section in &doc.sections {
        match section.name.as_str() {
            "meta" => {}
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
                auth_specified = true;
            }
            "settings" => {
                req.timeout_ms = entry_value(&section.entries, "timeout")
                    .parse::<u64>()
                    .ok()
                    .filter(|v| *v > 0);
                req.follow_redirects =
                    parse_bool(&entry_value(&section.entries, "followRedirects"));
                req.verify_tls = parse_bool(&entry_value(&section.entries, "verifyTls"));
                req.encode_url = parse_bool(&entry_value(&section.entries, "encodeUrl"));
            }
            "body:json" => {
                body_token = "json".into();
                req.body_text = section.text.clone();
            }
            "body:text" => {
                body_token = "text".into();
                req.body_text = section.text.clone();
            }
            "body:xml" => {
                body_token = "xml".into();
                req.body_text = section.text.clone();
            }
            "body:sparql" => {
                body_token = "sparql".into();
                req.body_text = section.text.clone();
            }
            "body:graphql" => {
                body_token = "graphql".into();
                req.body_text = section.text.clone();
            }
            "body:graphql:vars" => req.graphql_vars = section.text.clone(),
            "body:form-urlencoded" => {
                body_token = "form-urlencoded".into();
                req.body_form = entries_to_kv(&section.entries);
            }
            "body:multipart-form" => {
                body_token = "multipart-form".into();
                req.body_form = entries_to_kv(&section.entries);
            }
            "body:file" => {
                body_token = "file".into();
                req.body_form = entries_to_kv(&section.entries);
            }
            name if name.starts_with("auth:") => {
                let token = &name[5..];
                req.auth_mode = AuthMode::from_token(token);
                req.auth_fields = entries_to_kv(&section.entries);
                auth_specified = true;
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
                    auth_specified = true;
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
    if !body_token.is_empty() {
        req.body_kind = BodyKind::from_token(&body_token);
    }
    if !auth_token.is_empty() {
        req.auth_mode = AuthMode::from_token(&auth_token);
    } else if !auth_specified {
        // Bruno requests inherit collection and folder auth unless they opt out with auth: none.
        req.auth_mode = AuthMode::Inherit;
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

/// Reads collection.bru or folder.bru.
pub fn parse_defaults(text: &str) -> RequestDefaults {
    let doc = parse_doc(text);
    let mut defaults = RequestDefaults::default();
    if let Some(meta) = doc.section("meta") {
        defaults.name = entry_value(&meta.entries, "name");
        defaults.seq = entry_value(&meta.entries, "seq").parse::<i64>().ok();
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
                defaults.auth_mode = AuthMode::from_token(&entry_value(&section.entries, "mode"))
            }
            name if name.starts_with("auth:") => {
                defaults.auth_mode = AuthMode::from_token(&name[5..]);
                defaults.auth_fields = entries_to_kv(&section.entries);
            }
            _ => {}
        }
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
        env.secrets = secrets.list.clone();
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
    out.push_str("meta {\n");
    out.push_str(&format!("  name: {}\n", format_value(&req.name)));
    let kind = if req.body_kind == BodyKind::Graphql {
        "graphql"
    } else {
        "http"
    };
    out.push_str(&format!("  type: {}\n", kind));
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

    out.push_str(&format!("{} {{\n", method.to_ascii_lowercase()));
    out.push_str(&format!("  url: {}\n", format_value(&req.url)));
    out.push_str(&format!("  body: {}\n", req.body_kind.token()));
    out.push_str(&format!("  auth: {}\n", req.auth_mode.token()));
    out.push_str("}\n");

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

    match req.body_kind {
        BodyKind::None => {}
        BodyKind::Json => write_text_section(&mut out, "body:json", &req.body_text),
        BodyKind::Text => write_text_section(&mut out, "body:text", &req.body_text),
        BodyKind::Xml => write_text_section(&mut out, "body:xml", &req.body_text),
        BodyKind::Sparql => write_text_section(&mut out, "body:sparql", &req.body_text),
        BodyKind::Graphql => {
            write_text_section(&mut out, "body:graphql", &req.body_text);
            if !req.graphql_vars.trim().is_empty() {
                write_text_section(&mut out, "body:graphql:vars", &req.graphql_vars);
            }
        }
        BodyKind::FormUrlEncoded => {
            write_kv_section(&mut out, "body:form-urlencoded", &req.body_form)
        }
        BodyKind::MultipartForm => {
            write_kv_section(&mut out, "body:multipart-form", &req.body_form)
        }
        BodyKind::File => write_kv_section(&mut out, "body:file", &req.body_form),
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
        || req.follow_redirects.is_some()
        || req.verify_tls.is_some()
        || req.encode_url.is_some()
    {
        out.push_str("\nsettings {\n");
        if let Some(timeout) = req.timeout_ms {
            out.push_str(&format!("  timeout: {}\n", timeout));
        }
        if let Some(follow) = req.follow_redirects {
            out.push_str(&format!("  followRedirects: {}\n", follow));
        }
        if let Some(verify) = req.verify_tls {
            out.push_str(&format!("  verifyTls: {}\n", verify));
        }
        if let Some(encode) = req.encode_url {
            out.push_str(&format!("  encodeUrl: {}\n", encode));
        }
        out.push_str("}\n");
    }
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
    out.push_str("}\n");
    write_kv_section(&mut out, "headers", &defaults.headers);
    if defaults.auth_mode != AuthMode::None && !defaults.auth_fields.is_empty() {
        write_kv_section(
            &mut out,
            &format!("auth:{}", defaults.auth_mode.token()),
            &defaults.auth_fields,
        );
    } else if defaults.auth_mode == AuthMode::Inherit || defaults.auth_mode == AuthMode::None {
        let mut auth = Vec::new();
        auth.push(KeyValue::new("mode", defaults.auth_mode.token()));
        write_kv_section(&mut out, "auth", &auth);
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
    for var in &env.vars {
        if let Some(kind) = &var.kind {
            if !kind.is_empty() && kind != "text" {
                out.push_str(&format!("  @{}\n", kind));
            }
        }
        out.push_str(&format!("  {}", format_entry_line(var)));
    }
    out.push_str("}\n");
    if !env.secrets.is_empty() {
        out.push_str("\nvars:secret [\n");
        for secret in &env.secrets {
            out.push_str(&format!("  {}\n", secret));
        }
        out.push_str("]\n");
    }
    out
}

pub fn write_collection_config(config: &CollectionConfig) -> String {
    serde_json::to_string_pretty(config).unwrap_or_else(|_| "{}".to_string()) + "\n"
}

fn write_kv_section(out: &mut String, name: &str, entries: &[KeyValue]) {
    if entries.is_empty() {
        return;
    }
    out.push('\n');
    out.push_str(name);
    out.push_str(" {\n");
    for entry in entries {
        out.push_str(&format!("  {}\n", format_entry_line(entry)));
    }
    out.push_str("}\n");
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
        out.push_str("  ");
        out.push_str(line);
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
        for line in entry.value.lines() {
            out.push_str("    ");
            out.push_str(line);
            out.push('\n');
        }
        out.push_str("  '''");
    } else {
        out.push_str(&entry.value);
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

fn trim_end(out: &mut String) {
    while out.ends_with('\n') || out.ends_with(' ') {
        out.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn parses_environment() {
        let env = parse_environment(
            "Local",
            "vars {\n  host: http://localhost\n  @number\n  port: 3000\n}\nvars:secret [\n  token,\n  password\n]\n",
        );
        assert_eq!(env.name, "Local");
        assert_eq!(env.vars[0].value, "http://localhost");
        assert_eq!(env.vars[1].kind.as_deref(), Some("number"));
        assert_eq!(env.secrets, vec!["token", "password"]);
    }
}
