//! Markdown and Swagger-format HTML documentation exported from a
//! collection, one folder of it, or one request.
//!
//! The HTML export embeds the swagger-ui-dist build output together with the
//! collection's OpenAPI 3 document, so the page renders like swagger-ui and
//! needs no network access. The Markdown export carries the same information
//! as tables: parameters with an inferred type and their value as the
//! example, the request body, and the saved examples as responses. The
//! folder-level and single-request exports render through a synthesized
//! collection, so all entries share one implementation.

use crate::model::{AuthMode, BodyKind, Collection, Item, ItemKind, KeyValue, Request};
use crate::openapi::{export_openapi_value, inferred_type};
use std::collections::HashMap;

// The swagger-ui-dist 5.36.0 build output, vendored under
// assets/swagger-ui/ (its README names the source tarball and the upgrade
// steps). Embedded at compile time; an inline `<script>` page cannot carry
// `<!--` or a literal `</script`, and in JS strings and regexes `\/` and
// `\!` mean the plain characters, so the escaped bundle behaves the same.
const SWAGGER_UI_BUNDLE: &str = include_str!("../assets/swagger-ui/swagger-ui-bundle.js");
const SWAGGER_UI_CSS: &str = include_str!("../assets/swagger-ui/swagger-ui.css");

/// A copy of the collection carrying just one folder's subtree, for the
/// folder-level exports: the folder becomes the name, its docs the
/// description, and the collection's variables still resolve the base URL.
pub fn folder_export_collection(
    collection: &Collection,
    folder_path: &std::path::Path,
) -> Option<Collection> {
    let folder = collection.find(folder_path)?;
    if !folder.is_folder() {
        return None;
    }
    let mut config = collection.config.clone();
    config.name = folder.name.trim().to_string();
    Some(Collection {
        root: collection.root.clone(),
        config,
        defaults: crate::model::RequestDefaults {
            docs: folder.defaults.docs.clone(),
            ..collection.defaults.clone()
        },
        items: vec![folder.clone()],
        environments: Vec::new(),
    })
}

/// A collection holding just one request, for the request-level exports.
/// The collection's variables still resolve the base URL; its docs do not
/// describe the request, so they stay out.
pub fn request_export_collection(
    name: &str,
    request: &Request,
    collection: &Collection,
) -> Collection {
    let name = name.trim();
    let mut config = collection.config.clone();
    config.name = name.to_string();
    Collection {
        root: collection.root.clone(),
        config,
        defaults: crate::model::RequestDefaults {
            docs: String::new(),
            ..collection.defaults.clone()
        },
        items: vec![Item {
            name: name.to_string(),
            seq: Some(1),
            path: std::path::PathBuf::new(),
            kind: ItemKind::Request,
            defaults: crate::model::RequestDefaults::default(),
            request: Some(request.clone()),
            children: Vec::new(),
        }],
        environments: Vec::new(),
    }
}

/// The requests the exports describe: every non-hidden, non-WebSocket one.
/// The status line of an export names this count, so an export that came out
/// empty (a folder of sockets only) says so.
pub fn exportable_requests(collection: &Collection) -> usize {
    fn count(items: &[Item]) -> usize {
        items
            .iter()
            .filter(|item| !item.name.starts_with('.'))
            .map(|item| match item.kind {
                ItemKind::Folder => count(&item.children),
                ItemKind::Request => usize::from(
                    item.request
                        .as_ref()
                        .is_some_and(|request| !request.is_websocket()),
                ),
            })
            .sum()
    }
    count(&collection.items)
}

/// The status line every export ends with: the request count tells an
/// all-socket folder's export from an empty one.
pub fn export_status(count: usize, path: &std::path::Path) -> String {
    let noun = if count == 1 { "request" } else { "requests" };
    format!("Exported {count} {noun} to {}", path.display())
}

/// What the exports need beyond the request itself: the variables the URLs
/// interpolate, and the base URL the collection is served from.
#[derive(Clone, Default)]
pub struct ExportContext {
    /// The variable values the exports interpolate into URLs and bodies.
    pub vars: HashMap<String, String>,
    /// The origin every request of the collection shares, if any.
    pub base_url: Option<String>,
}

impl ExportContext {
    /// The context of a collection on its own: its collection-level
    /// variables and the origin of its requests.
    pub fn of_collection(collection: &Collection) -> Self {
        let mut vars = crate::vars::Vars::new();
        for row in &collection.defaults.vars_pre {
            if row.enabled && !row.key.trim().is_empty() {
                vars.insert(row.key.clone(), row.value.clone());
            }
        }
        let base_url = base_url_of(collection, &vars);
        Self {
            vars: vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            base_url,
        }
    }

    /// The context with the values of one more scope added on top, as the
    /// official spec builder does: the later scope wins.
    pub fn with_vars(mut self, rows: &[KeyValue]) -> Self {
        for row in rows {
            if row.enabled && !row.key.trim().is_empty() {
                self.vars.insert(row.key.clone(), row.value.clone());
            }
        }
        self
    }

    /// The values as the interpolator takes them.
    pub fn vars(&self) -> crate::vars::Vars {
        let mut vars = crate::vars::Vars::new();
        for (key, value) in &self.vars {
            vars.insert(key.clone(), value.clone());
        }
        vars
    }
}

/// A copy of the collection whose collection-level variables carry the
/// values of the named environment, as the official spec builder does: the
/// environment wins over the collection, and a secret keeps its placeholder
/// because its value is not on disk.
pub fn with_environment(collection: &Collection, environment: Option<&str>) -> Collection {
    let Some(name) = environment else {
        return collection.clone();
    };
    let Some(env) = collection.environment(name) else {
        return collection.clone();
    };
    let secrets: Vec<String> = env
        .secrets
        .iter()
        .filter(|secret| secret.enabled)
        .map(|secret| secret.name.trim().to_string())
        .filter(|name| !name.is_empty())
        .collect();
    let mut defaults = collection.defaults.clone();
    // A secret wins at runtime, so the plain value of the same name goes.
    defaults
        .vars_pre
        .retain(|row| !secrets.iter().any(|secret| secret == row.key.trim()));
    for row in &env.vars {
        if !row.enabled || row.key.trim().is_empty() {
            continue;
        }
        if secrets.iter().any(|secret| secret == row.key.trim()) {
            continue;
        }
        // The environment wins over the collection, so a variable of the
        // same name takes its place instead of joining it.
        match defaults
            .vars_pre
            .iter_mut()
            .find(|existing| existing.key == row.key)
        {
            Some(existing) => existing.value = row.value.clone(),
            None => defaults.vars_pre.push(row.clone()),
        }
    }
    Collection {
        defaults,
        ..collection.clone()
    }
}

/// The origin the collection's requests share, if they share one: the
/// origin most of the requests point at names the base URL. The URLs are
/// read with their variables resolved, so a `{{host}}/todos` request counts
/// for the host the environment names.
fn base_url_of(collection: &Collection, vars: &crate::vars::Vars) -> Option<String> {
    fn origins(items: &[Item], vars: &crate::vars::Vars, out: &mut Vec<String>) {
        for item in items {
            if item.name.starts_with('.') {
                continue;
            }
            if item.kind == ItemKind::Folder {
                origins(&item.children, vars, out);
                continue;
            }
            let Some(request) = &item.request else {
                continue;
            };
            let url = crate::vars::interpolate(request.url.trim(), vars);
            let Some(rest) = url
                .strip_prefix("http://")
                .or_else(|| url.strip_prefix("https://"))
            else {
                continue;
            };
            let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let scheme = if url.starts_with("https://") {
                "https"
            } else {
                "http"
            };
            out.push(format!("{scheme}://{}", &rest[..end]));
        }
    }
    let mut found: Vec<String> = Vec::new();
    origins(&collection.items, vars, &mut found);
    let mut best: Option<(String, usize)> = None;
    for origin in &found {
        let count = found.iter().filter(|other| *other == origin).count();
        let better = match &best {
            Some((_, best_count)) => count > *best_count,
            None => true,
        };
        if better {
            best = Some((origin.clone(), count));
        }
    }
    best.map(|(origin, _)| origin)
}

/// Renders the collection's docs as one Markdown document: the collection is
/// the top heading, folders nest below it and every request contributes its
/// parameter tables, body and saved responses.
pub fn collection_markdown(collection: &Collection) -> String {
    collection_markdown_with(collection, &ExportContext::of_collection(collection))
}

/// The collection's Markdown with the variables and base URL the caller
/// resolved, so the URLs and the cURL examples read as they are served.
pub fn collection_markdown_with(collection: &Collection, context: &ExportContext) -> String {
    let name = collection.name().trim();
    let mut sections = Vec::new();
    let mut title = format!("# {}", if name.is_empty() { "Collection" } else { name });
    let docs = collection.defaults.docs.trim();
    if !docs.is_empty() {
        title.push_str("\n\n");
        title.push_str(docs);
    }
    if let Some(base_url) = &context.base_url {
        title.push_str(&format!("\n\nBase URL: `{base_url}`"));
    }
    sections.push(title);
    let inherited = (
        collection.defaults.auth_mode,
        collection.defaults.auth_fields.clone(),
    );
    for item in &collection.items {
        write_item(item, 2, &mut sections, context, &inherited);
    }
    format!("{}\n", sections.join("\n\n"))
}

/// The authentication a request inherits: the mode and its fields, taken
/// from the nearest folder or collection that sets them.
type InheritedAuth = (AuthMode, Vec<KeyValue>);

fn write_item(
    item: &Item,
    level: usize,
    sections: &mut Vec<String>,
    context: &ExportContext,
    inherited: &InheritedAuth,
) {
    // Housekeeping folders such as `.bruno` are not part of the API docs.
    if item.name.starts_with('.') {
        return;
    }
    if item.kind == ItemKind::Folder {
        let mut section = format!("{} {}", heading(level), item.name);
        let docs = item.defaults.docs.trim();
        if !docs.is_empty() {
            section.push_str("\n\n");
            section.push_str(docs);
        }
        sections.push(section);
        // The folder's own authentication replaces the inherited one; an
        // inheriting folder passes it on.
        let folder_auth = if item.defaults.auth_mode == AuthMode::Inherit {
            inherited.clone()
        } else {
            (item.defaults.auth_mode, item.defaults.auth_fields.clone())
        };
        for child in &item.children {
            write_item(child, level + 1, sections, context, &folder_auth);
        }
        return;
    }
    let Some(request) = &item.request else {
        return;
    };
    let title = if item.name.trim().is_empty() {
        request.name.trim()
    } else {
        item.name.trim()
    };
    let auth = if request.auth_mode == AuthMode::Inherit {
        inherited.clone()
    } else {
        (request.auth_mode, request.auth_fields.clone())
    };
    // The saved messages belong to the socket's own export; the collection
    // file describes the HTTP API only.
    sections.push(request_section(
        title, request, level, false, context, &auth,
    ));
}

fn heading(level: usize) -> String {
    "#".repeat(level.min(6))
}

/// Renders one request's documentation as a Markdown document: its method
/// and URL, its docs, the parameter tables, the body, the saved responses
/// and the saved socket messages.
pub fn request_markdown(title: &str, request: &Request) -> String {
    request_markdown_with(title, request, &ExportContext::default())
}

/// The request's Markdown with the variables and base URL the caller
/// resolved, so the URLs and the cURL examples read as they are served.
pub fn request_markdown_with(title: &str, request: &Request, context: &ExportContext) -> String {
    let auth = (request.auth_mode, request.auth_fields.clone());
    format!(
        "{}\n",
        request_section(title, request, 1, true, context, &auth)
    )
}

/// One request's Markdown at `level`: its headings run from there, so the
/// same section serves the standalone export and a nested spot in the
/// collection file.
fn request_section(
    title: &str,
    request: &Request,
    level: usize,
    messages: bool,
    context: &ExportContext,
    auth: &InheritedAuth,
) -> String {
    let mut sections = Vec::new();
    let mut head = format!(
        "{} {}",
        heading(level),
        if title.trim().is_empty() {
            "Request"
        } else {
            title.trim()
        }
    );
    let url = request.url.trim();
    if !url.is_empty() {
        head.push_str(&format!(
            "\n\n`{}` `{}`",
            request.method.trim().to_uppercase(),
            url
        ));
    }
    let docs = request.docs.trim();
    if !docs.is_empty() {
        head.push_str("\n\n");
        head.push_str(docs);
    }
    sections.push(head);
    let level = level + 1;
    if let Some(table) = params_markdown("Query parameters", &request.query, level, false) {
        sections.push(table);
    }
    if let Some(table) = params_markdown("Path parameters", &request.path_params, level, true) {
        sections.push(table);
    }
    if let Some(table) = params_markdown("Headers", &request.headers, level, false) {
        sections.push(table);
    }
    if let Some(auth) = auth_markdown(auth, level) {
        sections.push(auth);
    }
    if let Some(body) = body_markdown(request, level) {
        sections.push(body);
    }
    if let Some(responses) = responses_markdown(request, level) {
        sections.push(responses);
    }
    if let Some(curl) = curl_markdown(request, level, context) {
        sections.push(curl);
    }
    if messages {
        if let Some(list) = ws_messages_markdown(request, level) {
            sections.push(list);
        }
    }
    sections.join("\n\n")
}

/// A `## title` table of the enabled rows with an inferred type per row, or
/// `None` when there is none. A path parameter is required by the contract;
/// the others are optional.
fn params_markdown(title: &str, rows: &[KeyValue], level: usize, required: bool) -> Option<String> {
    let rows: Vec<&KeyValue> = enabled_rows(rows);
    if rows.is_empty() {
        return None;
    }
    let mut table = format!(
        "{} {title}\n\n| Name | Type | Required | Example | Description |\n| --- | --- | --- | --- | --- |\n",
        heading(level)
    );
    for row in rows {
        table.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            md_cell(&row.key),
            inferred_type(&row.value),
            if required { "yes" } else { "no" },
            md_cell(&row.value),
            md_cell(row.description.as_deref().unwrap_or("")),
        ));
    }
    Some(table.trim_end().to_string())
}

/// The `## Authentication` section: the mode and the fields it uses. A
/// secret's value is masked: the documentation travels to people.
fn auth_markdown(auth: &InheritedAuth, level: usize) -> Option<String> {
    let (mode, fields) = auth;
    match mode {
        // Nothing to say: the request asks for no authentication.
        AuthMode::None | AuthMode::Inherit => None,
        mode => {
            let rows = auth_fields_of(mode, fields);
            if rows.is_empty() {
                return Some(format!(
                    "{} Authentication\n\n{}",
                    heading(level),
                    mode.label()
                ));
            }
            let mut section = format!(
                "{} Authentication\n\n{}\n\n| Name | Value |\n| --- | --- |",
                heading(level),
                mode.label()
            );
            for (name, value) in rows {
                section.push_str(&format!("\n| {} | {} |", md_cell(&name), md_cell(&value)));
            }
            Some(section)
        }
    }
}

/// The fields an authentication mode uses, with the secret ones masked.
fn auth_fields_of(mode: &AuthMode, fields: &[KeyValue]) -> Vec<(String, String)> {
    let secret = |value: &str| {
        if value.trim().is_empty() {
            "not set".to_string()
        } else {
            "\u{2022}".repeat(8)
        }
    };
    let field = |key: &str| {
        fields
            .iter()
            .find(|row| row.key.eq_ignore_ascii_case(key))
            .map(|row| row.value.clone())
            .unwrap_or_default()
    };
    match mode {
        AuthMode::Basic => vec![
            ("username".to_string(), field("username")),
            ("password".to_string(), secret(&field("password"))),
        ],
        AuthMode::Bearer => vec![("token".to_string(), secret(&field("token")))],
        AuthMode::ApiKey => vec![
            ("key".to_string(), field("key")),
            ("value".to_string(), secret(&field("value"))),
            (
                "placement".to_string(),
                if field("placement").eq_ignore_ascii_case("queryparams") {
                    "query".to_string()
                } else {
                    "header".to_string()
                },
            ),
        ],
        AuthMode::OAuth2 => vec![
            ("grant_type".to_string(), field("grant_type")),
            ("access_token_url".to_string(), field("access_token_url")),
            ("client_id".to_string(), field("client_id")),
            ("client_secret".to_string(), secret(&field("client_secret"))),
            ("scope".to_string(), field("scope")),
        ],
        AuthMode::Oauth1 => vec![
            ("username".to_string(), field("username")),
            ("consumer_key".to_string(), field("consumer_key")),
            (
                "consumer_secret".to_string(),
                secret(&field("consumer_secret")),
            ),
            ("access_token".to_string(), secret(&field("access_token"))),
            ("token_secret".to_string(), secret(&field("token_secret"))),
            ("signature_method".to_string(), field("signature_method")),
        ],
        AuthMode::AwsV4 => vec![
            ("accessKeyId".to_string(), field("accessKeyId")),
            (
                "secretAccessKey".to_string(),
                secret(&field("secretAccessKey")),
            ),
            ("sessionToken".to_string(), secret(&field("sessionToken"))),
            ("service".to_string(), field("service")),
            ("region".to_string(), field("region")),
        ],
        AuthMode::Wsse => vec![
            ("username".to_string(), field("username")),
            ("password".to_string(), secret(&field("password"))),
            ("nonce".to_string(), field("nonce")),
            ("timestamp".to_string(), field("timestamp")),
        ],
        AuthMode::EdgeGrid => vec![
            ("clientToken".to_string(), secret(&field("clientToken"))),
            ("accessToken".to_string(), secret(&field("accessToken"))),
            ("clientSecret".to_string(), secret(&field("clientSecret"))),
            ("nonce".to_string(), field("nonce")),
            ("timestamp".to_string(), field("timestamp")),
        ],
        AuthMode::Digest => vec![
            ("username".to_string(), field("username")),
            ("password".to_string(), secret(&field("password"))),
        ],
        AuthMode::Ntlm => vec![
            ("username".to_string(), field("username")),
            ("password".to_string(), secret(&field("password"))),
            ("domain".to_string(), field("domain")),
        ],
        AuthMode::None | AuthMode::Inherit => Vec::new(),
    }
}

fn enabled_rows(rows: &[KeyValue]) -> Vec<&KeyValue> {
    rows.iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .collect()
}

/// Prettifies a JSON payload for the documentation, keeping the text as it
/// is when it does not parse. A saved response body is whatever the server
/// sent, usually one long line, which reads terribly in a document.
fn pretty_json_text(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|value| serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.to_string()))
        .unwrap_or_else(|_| text.to_string())
}

/// A Markdown table cell: a carriage return or a line break would end the
/// row, and a pipe would break the table.
fn md_cell(text: &str) -> String {
    text.replace('\r', "")
        .replace('\n', " ")
        .replace('|', "\\|")
}

/// The `## Request body (json)`-style section, or `None` when the request
/// has no body.
fn body_markdown(request: &Request, level: usize) -> Option<String> {
    let head = |label: &str| format!("{} Request body ({label})", heading(level));
    match request.body_kind {
        BodyKind::None => None,
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            let text = request.body_text.trim();
            if text.is_empty() {
                return None;
            }
            let language = match request.body_kind {
                BodyKind::Json => "json",
                BodyKind::Xml => "xml",
                BodyKind::Text => "text",
                _ => "sparql",
            };
            let text = if request.body_kind == BodyKind::Json {
                pretty_json_text(text)
            } else {
                text.to_string()
            };
            let mut section = format!("{}\n\n```{language}\n{text}\n```", head(language));
            // A JSON body also gets its fields listed, the way an interface
            // document names them.
            if request.body_kind == BodyKind::Json {
                if let Some(fields) = json_fields_markdown(&text, level + 1) {
                    section.push_str("\n\n");
                    section.push_str(&fields);
                }
            }
            Some(section)
        }
        BodyKind::FormUrlEncoded => {
            if enabled_rows(&request.body_form).is_empty() {
                return None;
            }
            Some(format!(
                "{}\n\n{}",
                head("form-urlencoded"),
                table_markdown(&request.body_form, row_md_cells_form)
            ))
        }
        BodyKind::MultipartForm => {
            if enabled_rows(&request.body_form).is_empty() {
                return None;
            }
            Some(format!(
                "{}\n\n{}",
                head("multipart/form-data"),
                table_markdown(&request.body_form, row_md_cells_multipart)
            ))
        }
        BodyKind::File => {
            let file = request.body_form.iter().find(|row| row.enabled)?;
            let (path, content_type) = crate::body::file_row(file);
            let path = path.trim();
            if path.is_empty() {
                return None;
            }
            Some(match content_type {
                Some(content_type) => format!("{}\n\n`{path}` ({content_type})", head("file")),
                None => format!("{}\n\n`{path}`", head("file")),
            })
        }
    }
}

/// The fields of a JSON body or response, one row per field: the path into
/// the document, the type and the value as the example. A nested object
/// gets a row per leaf, so the table names what the body holds.
fn json_fields_markdown(text: &str, level: usize) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut rows: Vec<(String, String, String)> = Vec::new();
    json_field_rows(&value, "", &mut rows);
    if rows.is_empty() {
        return None;
    }
    let mut table = format!(
        "{} Fields\n\n| Field | Type | Example |\n| --- | --- | --- |\n",
        heading(level)
    );
    for (path, kind, example) in rows {
        table.push_str(&format!(
            "| {} | {} | {} |\n",
            md_cell(&path),
            kind,
            md_cell(&example)
        ));
    }
    Some(table.trim_end().to_string())
}

/// The leaves of a JSON document: every scalar gets a row, and an object or
/// an array gets a row of its own before its members.
fn json_field_rows(
    value: &serde_json::Value,
    prefix: &str,
    rows: &mut Vec<(String, String, String)>,
) {
    match value {
        serde_json::Value::Object(map) => {
            if !prefix.is_empty() {
                rows.push((prefix.to_string(), "object".to_string(), String::new()));
            }
            for (key, child) in map {
                let path = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                json_field_rows(child, &path, rows);
            }
        }
        serde_json::Value::Array(items) => {
            rows.push((
                prefix.to_string(),
                "array".to_string(),
                format!("{} items", items.len()),
            ));
            if let Some(first) = items.first() {
                if first.is_object() || first.is_array() {
                    json_field_rows(first, &format!("{prefix}[0]"), rows);
                }
            }
        }
        scalar => {
            let kind = match scalar {
                serde_json::Value::Bool(_) => "boolean",
                serde_json::Value::Number(_) => "number",
                serde_json::Value::Null => "null",
                _ => "string",
            };
            let example = match scalar {
                serde_json::Value::String(text) => text.clone(),
                other => other.to_string(),
            };
            rows.push((prefix.to_string(), kind.to_string(), example));
        }
    }
}

/// The `## cURL` section: the request as a command line a reader can run.
/// The URL carries the resolved variables, and the secrets stay placeholders.
fn curl_markdown(request: &Request, level: usize, context: &ExportContext) -> Option<String> {
    let url = request.url.trim();
    if url.is_empty() {
        return None;
    }
    let method = request.method.trim().to_uppercase();
    let vars = context.vars();
    let url = crate::vars::interpolate(url, &vars);
    let mut parts = vec![format!("curl -X {method} {}", shell_quote(&url))];
    for row in enabled_rows(&request.headers) {
        let value = crate::vars::interpolate(&row.value, &vars);
        parts.push(format!(
            "  -H {}",
            shell_quote(&format!("{}: {}", row.key, value))
        ));
    }
    for (name, value) in auth_header_of(request) {
        parts.push(format!("  -H {}", shell_quote(&format!("{name}: {value}"))));
    }
    let body = match request.body_kind {
        BodyKind::None => String::new(),
        BodyKind::FormUrlEncoded => {
            let rows: Vec<String> = enabled_rows(&request.body_form)
                .iter()
                .map(|row| {
                    format!(
                        "{}={}",
                        row.key,
                        crate::vars::interpolate(&row.value, &vars)
                    )
                })
                .collect();
            rows.join("&")
        }
        BodyKind::MultipartForm | BodyKind::File => {
            let rows: Vec<String> = enabled_rows(&request.body_form)
                .iter()
                .map(|row| format!("{}=@{}", row.key, row.value))
                .collect();
            rows.join("&")
        }
        // The command shows the body the way the document does: a JSON
        // payload reads formatted, the rest stays as it is.
        _ => {
            let text = if request.body_kind == BodyKind::Json {
                pretty_json_text(request.body_text.trim())
            } else {
                request.body_text.trim().to_string()
            };
            crate::vars::interpolate(&text, &vars)
        }
    };
    if !body.is_empty() {
        parts.push(format!("  -d {}", shell_quote(&body)));
    }
    let command = parts.join(" \\\n");
    Some(format!(
        "{} cURL\n\n```bash\n{command}\n```",
        heading(level)
    ))
}

/// The header a request's authentication adds. The secret stays a
/// placeholder: the documentation travels to people.
fn auth_header_of(request: &Request) -> Vec<(String, String)> {
    match request.auth_mode {
        AuthMode::None | AuthMode::Inherit => Vec::new(),
        AuthMode::Basic => vec![(
            "Authorization".to_string(),
            "Basic <credentials>".to_string(),
        )],
        AuthMode::Bearer => vec![("Authorization".to_string(), "Bearer <token>".to_string())],
        AuthMode::ApiKey => {
            let key = request.auth_field("key");
            if request
                .auth_field("placement")
                .eq_ignore_ascii_case("queryparams")
            {
                // A query key travels in the URL, not in a header.
                Vec::new()
            } else if key.trim().is_empty() {
                Vec::new()
            } else {
                vec![(key, "<api-key>".to_string())]
            }
        }
        _ => Vec::new(),
    }
}

/// A value quoted for a POSIX shell, with the single quotes escaped.
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// The saved examples as a `## Responses` section: one summary table row per
/// example, then each example's response headers and body, or `None` when
/// the request has no examples.
fn responses_markdown(request: &Request, level: usize) -> Option<String> {
    if request.examples.is_empty() {
        return None;
    }
    let mut out = format!(
        "{} Responses\n\n| Name | Status | Body type | Description |\n| --- | --- | --- | --- |\n",
        heading(level)
    );
    for (index, example) in request.examples.iter().enumerate() {
        let name = example_label(example, index);
        let status = if example.response.status == 0 {
            "200".to_string()
        } else {
            example.response.status.to_string()
        };
        let status = match example.response.status_text.trim() {
            "" => status,
            text => format!("{status} {text}"),
        };
        let description = example.description.as_deref().unwrap_or("").trim();
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            md_cell(&name),
            md_cell(&status),
            md_cell(example.response.body_type.trim()),
            md_cell(description),
        ));
    }
    for (index, example) in request.examples.iter().enumerate() {
        out.push_str(&format!("\n\n**{}**", example_label(example, index)));
        let headers: Vec<&KeyValue> = enabled_rows(&example.response.headers);
        if !headers.is_empty() {
            out.push_str("\n\n| Header | Value |\n| --- | --- |");
            for row in headers {
                out.push_str(&format!(
                    "\n| {} | {} |",
                    md_cell(&row.key),
                    md_cell(&row.value)
                ));
            }
        }
        let body = example.response.body.trim_end();
        if !body.is_empty() {
            let language = match example
                .response
                .body_type
                .trim()
                .to_ascii_lowercase()
                .as_str()
            {
                "json" => "json",
                "xml" => "xml",
                _ => "text",
            };
            let shown = if language == "json" {
                pretty_json_text(body)
            } else {
                body.to_string()
            };
            out.push_str(&format!("\n\n```{language}\n{shown}\n```"));
            // A JSON response also gets its fields listed, the way an
            // interface document names them.
            if language == "json" {
                if let Some(fields) = json_fields_markdown(body, level + 1) {
                    out.push_str("\n\n");
                    out.push_str(&fields);
                }
            }
        }
    }
    Some(out)
}

/// An example's name, or a numbered fallback when it has none.
fn example_label(example: &crate::model::RequestExample, index: usize) -> String {
    let name = example.name.trim();
    if name.is_empty() {
        format!("example {}", index + 1)
    } else {
        name.to_string()
    }
}

/// The saved messages of a WebSocket request, one fenced block each, or
/// `None` when the request holds none.
fn ws_messages_markdown(request: &Request, level: usize) -> Option<String> {
    if request.ws_messages.is_empty() {
        return None;
    }
    let mut out = format!("{} Messages", heading(level));
    for (index, message) in request.ws_messages.iter().enumerate() {
        let language = match message.kind.to_ascii_lowercase().as_str() {
            "json" => "json",
            "xml" => "xml",
            _ => "text",
        };
        let content = message.content.trim_end();
        let shown = if language == "json" {
            pretty_json_text(content)
        } else {
            content.to_string()
        };
        out.push_str(&format!(
            "\n\n**{}** ({})\n\n```{language}\n{shown}\n```",
            message.label(index),
            message.kind,
        ));
    }
    Some(out)
}

/// The cells of a form row: name, inferred type, value as the example,
/// description.
fn row_md_cells_form(row: &KeyValue) -> Vec<String> {
    vec![
        md_cell(&row.key),
        inferred_type(&row.value).to_string(),
        md_cell(&row.value),
        md_cell(row.description.as_deref().unwrap_or("")),
    ]
}

/// The cells of a multipart row: name, file or inferred text type, the file
/// paths or the text as the example, description.
fn row_md_cells_multipart(row: &KeyValue) -> Vec<String> {
    let value = crate::body::FormValue::of(row);
    let value = match value.content {
        crate::body::FormContent::Text(text) => text.to_string(),
        crate::body::FormContent::Files(paths) => paths.join(", "),
    };
    let kind = if row.kind.as_deref() == Some("file") {
        "file".to_string()
    } else {
        inferred_type(&value).to_string()
    };
    vec![
        md_cell(&row.key),
        kind,
        md_cell(&value),
        md_cell(row.description.as_deref().unwrap_or("")),
    ]
}

/// A table of the enabled rows built through `cells`.
fn table_markdown(rows: &[KeyValue], cells: fn(&KeyValue) -> Vec<String>) -> String {
    let mut table =
        "| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n".to_string();
    for row in enabled_rows(rows) {
        table.push_str(&format!("| {} |\n", cells(row).join(" | ")));
    }
    table.trim_end().to_string()
}

/// Renders a collection as one self-contained Swagger UI page: the
/// swagger-ui-dist assets and the collection's OpenAPI document are inlined,
/// so the page renders and navigates like swagger-ui with no network access.
pub fn swagger_html(collection: &Collection) -> String {
    let name = collection.name().trim();
    let title = escape_html(if name.is_empty() { "Collection" } else { name });
    let spec = export_openapi_value(collection);
    // A `</` in the spec (say, in a doc string) would end our script block;
    // in JSON strings `\/` means the same character, so this rewrite is
    // invisible to the reader.
    let spec_json = serde_json::to_string(&spec)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/");
    let bundle = SWAGGER_UI_BUNDLE
        .replace("</script", "<\\/script")
        .replace("<!--", "<\\!--");
    let css = SWAGGER_UI_CSS
        .replace("/*# sourceMappingURL=swagger-ui.css.map */", "")
        .replace("</style", "<\\/style");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — API documentation</title>
<style>
{css}
</style>
</head>
<body>
<div id="swagger-ui"></div>
<script>
{bundle}
</script>
<script>
window.onload = function () {{
  SwaggerUIBundle({{
    spec: {spec_json},
    dom_id: '#swagger-ui',
    deepLinking: true,
    presets: [SwaggerUIBundle.presets.apis],
    layout: 'BaseLayout',
    validatorUrl: null
  }});
}};
</script>
</body>
</html>
"#
    )
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CollectionConfig, RequestDefaults, RequestExample, WsMessage};

    fn collection(items: Vec<Item>, docs: &str) -> Collection {
        Collection {
            root: std::path::PathBuf::from("."),
            config: CollectionConfig {
                name: "Todo API".to_string(),
                ..CollectionConfig::default()
            },
            defaults: RequestDefaults {
                docs: docs.to_string(),
                ..RequestDefaults::default()
            },
            items,
            environments: Vec::new(),
        }
    }

    fn request_item(name: &str, request: Request) -> Item {
        Item {
            name: name.to_string(),
            seq: Some(1),
            path: std::path::PathBuf::from(format!("{name}.yml")),
            kind: ItemKind::Request,
            defaults: RequestDefaults::default(),
            request: Some(request),
            children: Vec::new(),
        }
    }

    #[test]
    fn exports_collection_folders_and_request_docs() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        request.docs = "Returns every todo.".to_string();
        let mut nested = Request::new("Create todo", "POST");
        nested.url = "{{host}}/todos".to_string();
        nested.docs = "Creates one todo.".to_string();
        let items = vec![
            Item {
                name: "Todos".to_string(),
                seq: Some(1),
                path: "Todos".into(),
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    docs: "Everything about todos.".to_string(),
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![request_item("Create todo", nested)],
            },
            request_item("List todos", request),
        ];
        let markdown = collection_markdown(&collection(items, "The todo service."));
        assert!(markdown.starts_with("# Todo API\n\nThe todo service."));
        assert!(markdown.contains("## Todos\n\nEverything about todos."));
        assert!(
            markdown.contains("### Create todo\n\n`POST` `{{host}}/todos`\n\nCreates one todo.")
        );
        assert!(markdown.contains("## List todos\n\n`GET` `{{host}}/todos`\n\nReturns every todo."));
        assert!(markdown.ends_with('\n'));
    }

    #[test]
    fn keeps_headings_for_items_without_docs() {
        let request = Request::new("Ping", "GET");
        let markdown = collection_markdown(&collection(vec![request_item("Ping", request)], ""));
        assert_eq!(markdown, "# Todo API\n\n## Ping\n");
    }

    fn sample_request() -> Request {
        let mut request = Request::new("Create todo", "POST");
        request.url = "{{host}}/todos?dry=<run>".to_string();
        request.docs = "Creates one todo.".to_string();
        request.path_params = vec![KeyValue::new("id", "42")];
        let mut off = KeyValue::new("off", "not sent");
        off.enabled = false;
        request.query = vec![KeyValue::new("dry", "<run>"), off];
        let mut header = KeyValue::new("X-Trace", "a|b");
        header.description = Some("tracing".to_string());
        request.headers = vec![header];
        request.body_kind = BodyKind::Json;
        request.body_text = "{\n  \"title\": \"milk\"\n}".to_string();
        request
    }

    #[test]
    fn exports_one_request_as_markdown() {
        let markdown = request_markdown("Create todo", &sample_request());
        assert!(markdown.starts_with(
            "# Create todo\n\n`POST` `{{host}}/todos?dry=<run>`\n\nCreates one todo.\n"
        ));
        assert!(markdown.contains("## Query parameters\n\n| Name | Type | Required | Example | Description |\n| --- | --- | --- | --- | --- |\n| dry | string | no | <run> |  |"));
        assert!(!markdown.contains("not sent"), "disabled rows stay out");
        assert!(markdown.contains("## Headers\n\n| Name | Type | Required | Example | Description |\n| --- | --- | --- | --- | --- |\n| X-Trace | string | no | a\\|b | tracing |"));
        assert!(markdown.contains("## Path parameters\n\n| Name | Type | Required | Example | Description |\n| --- | --- | --- | --- | --- |\n| id | integer | yes | 42 |  |"));
        assert!(markdown
            .contains("## Request body (json)\n\n```json\n{\n  \"title\": \"milk\"\n}\n```"));
        assert!(markdown.ends_with('\n'));

        // An empty title falls back to Request.
        let request = Request::new("", "GET");
        assert!(request_markdown("", &request).starts_with("# Request\n"));
    }

    #[test]
    fn names_the_authentication_and_masks_its_secrets() {
        let mut request = sample_request();
        request.auth_mode = AuthMode::Bearer;
        request.set_auth_field("token", "s3cret-token");
        let markdown = request_markdown("Create todo", &request);
        assert!(markdown.contains("## Authentication\n\nBearer Token\n\n| Name | Value |\n| --- | --- |\n| token | \u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022} |"));
        assert!(!markdown.contains("s3cret-token"), "the secret stays out");

        // A request without authentication says nothing about it.
        let plain = sample_request();
        assert!(!request_markdown("Plain", &plain).contains("Authentication"));
    }

    #[test]
    fn writes_a_curl_example_with_the_resolved_url() {
        let mut request = sample_request();
        request.url = "{{host}}/todos".to_string();
        let context = ExportContext {
            vars: HashMap::from([("host".to_string(), "https://api.example.com".to_string())]),
            base_url: Some("https://api.example.com".to_string()),
        };
        let markdown = request_markdown_with("Create todo", &request, &context);
        assert!(
            markdown.contains("## cURL\n\n```bash\ncurl -X POST 'https://api.example.com/todos'")
        );
        assert!(markdown.contains("-H 'X-Trace: a|b'"), "{}", markdown);
        assert!(
            markdown.contains("-d '{\n  \"title\": \"milk\"\n}'"),
            "{}",
            markdown
        );
    }

    #[test]
    fn lists_the_fields_of_a_json_body() {
        let mut request = sample_request();
        request.body_text =
            "{\"title\": \"milk\", \"done\": false, \"user\": {\"id\": 7}, \"tags\": [1, 2]}"
                .to_string();
        let markdown = request_markdown("Create todo", &request);
        assert!(markdown.contains("### Fields\n\n| Field | Type | Example |\n| --- | --- | --- |\n| title | string | milk |\n| done | boolean | false |\n| user | object |  |\n| user.id | number | 7 |\n| tags | array | 2 items |"), "{}", markdown);
    }

    #[test]
    fn names_the_base_url_of_the_collection() {
        let mut request = Request::new("List", "GET");
        request.url = "{{host}}/todos".to_string();
        let mut vars = KeyValue::new("host", "https://api.example.com");
        vars.enabled = true;
        let mut collection = collection(vec![request_item("List", request)], "");
        collection.defaults.vars_pre = vec![vars];
        let context = ExportContext::of_collection(&collection);
        assert_eq!(context.base_url.as_deref(), Some("https://api.example.com"));
        let markdown = collection_markdown_with(&collection, &context);
        assert!(markdown.starts_with("# Todo API\n\nBase URL: `https://api.example.com`\n"));
    }

    #[test]
    fn the_environment_wins_over_the_collection_variables() {
        let mut request = Request::new("List", "GET");
        request.url = "{{host}}/todos".to_string();
        let mut collection = collection(vec![request_item("List", request)], "");
        let mut host = KeyValue::new("host", "https://collection.example.com");
        host.enabled = true;
        collection.defaults.vars_pre = vec![host];
        let mut environment = crate::model::Environment {
            name: "Local".to_string(),
            ..Default::default()
        };
        let mut env_host = KeyValue::new("host", "https://local.example.com");
        env_host.enabled = true;
        environment.vars = vec![env_host];
        collection.environments = vec![environment];

        let resolved = with_environment(&collection, Some("Local"));
        assert_eq!(
            resolved.defaults.vars_pre[0].value, "https://local.example.com",
            "the environment wins"
        );
        // A secret keeps its placeholder, so its value never leaves the app.
        let mut secret = crate::model::SecretVar {
            name: "token".to_string(),
            enabled: true,
        };
        secret.enabled = true;
        let mut with_secret = resolved.clone();
        let mut secret_env = crate::model::Environment {
            name: "Prod".to_string(),
            ..Default::default()
        };
        secret_env.secrets = vec![secret];
        with_secret.environments = vec![secret_env];
        let mut plain = KeyValue::new("token", "plain-token");
        plain.enabled = true;
        with_secret.defaults.vars_pre.push(plain);
        let resolved = with_environment(&with_secret, Some("Prod"));
        assert!(!resolved
            .defaults
            .vars_pre
            .iter()
            .any(|row| row.key == "token" && row.value == "plain-token"));
    }

    #[test]
    fn exports_saved_examples_as_responses() {
        let mut request = sample_request();
        let mut ok = RequestExample::default();
        ok.name = "ok".to_string();
        ok.response.status = 200;
        ok.response.status_text = "OK".to_string();
        ok.response.body_type = "text".to_string();
        ok.response.body = "created".to_string();
        let mut denied = RequestExample::default();
        denied.name = "denied".to_string();
        denied.description = Some("no session".to_string());
        denied.response.status = 403;
        denied.response.status_text = "Forbidden".to_string();
        denied.response.body_type = "json".to_string();
        denied.response.headers = vec![KeyValue::new("Content-Type", "application/json")];
        denied.response.body = "{\"error\": \"denied\"}".to_string();
        request.examples = vec![ok, denied];
        let markdown = request_markdown("Create todo", &request);
        assert!(markdown.contains("## Responses\n\n| Name | Status | Body type | Description |\n| --- | --- | --- | --- |\n| ok | 200 OK | text |  |\n| denied | 403 Forbidden | json | no session |"));
        assert!(markdown.contains("**ok**\n\n```text\ncreated\n```"));
        assert!(markdown.contains("**denied**\n\n| Header | Value |\n| --- | --- |\n| Content-Type | application/json |\n\n```json\n{\n  \"error\": \"denied\"\n}\n```"));

        // The spec export groups the same examples by status code.
        let doc = export_openapi_value(&request_export_collection(
            "Todo",
            &request,
            &collection(Vec::new(), ""),
        ));
        let responses = &doc["paths"]["/todos"]["post"]["responses"];
        assert_eq!(responses["200"]["description"], "OK");
        assert_eq!(
            responses["200"]["content"]["application/json"]["example"],
            "created"
        );
        assert_eq!(responses["403"]["description"], "Forbidden");
    }

    #[test]
    fn groups_same_status_examples_under_a_dropdown() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        let mut first = RequestExample::default();
        first.name = "first page".to_string();
        first.response.status = 200;
        first.response.body = "first body".to_string();
        let mut second = RequestExample::default();
        second.response.status = 200;
        second.response.body = "second body".to_string();
        request.examples = vec![first, second];
        let doc = export_openapi_value(&request_export_collection(
            "Todo",
            &request,
            &collection(Vec::new(), ""),
        ));
        let media =
            &doc["paths"]["/todos"]["get"]["responses"]["200"]["content"]["application/json"];
        assert_eq!(media["examples"]["first page"]["value"], "first body");
        assert_eq!(media["examples"]["example 2"]["value"], "second body");
    }

    #[test]
    fn exports_form_bodies_as_tables() {
        let mut request = Request::new("Post form", "POST");
        request.body_kind = BodyKind::FormUrlEncoded;
        let mut row = KeyValue::new("title", "a title");
        row.description = Some("the title".to_string());
        request.body_form = vec![row];
        let markdown = request_markdown("Post form", &request);
        assert!(markdown.contains("## Request body (form-urlencoded)\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| title | string | a title | the title |"));

        let mut upload = KeyValue::new("files", "@file(./a.png|./b.png) @contentType(image/png)");
        upload.kind = Some("file".to_string());
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![KeyValue::new("note", "hi"), upload.clone()];
        let markdown = request_markdown("Upload", &request);
        assert!(markdown.contains("## Request body (multipart/form-data)\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| note | string | hi |  |\n| files | file | ./a.png, ./b.png |  |"));

        // The File body takes the first enabled row, so it gets its own.
        request.body_kind = BodyKind::File;
        request.body_form = vec![upload];
        let markdown = request_markdown("Upload", &request);
        assert!(markdown.contains("## Request body (file)\n\n`./a.png` (image/png)"));

        // A form whose every row is disabled has nothing to show.
        let mut off = KeyValue::new("off", "not sent");
        off.enabled = false;
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = vec![off];
        assert!(!request_markdown("Empty form", &request).contains("Request body"));

        // A carriage return must not break the table row.
        request.body_form = vec![KeyValue::new("crlf", "a\r\nb")];
        let markdown = request_markdown("CRLF", &request);
        assert!(markdown.contains("| crlf | string | a b |  |"));

        // No body, no section.
        request.body_kind = BodyKind::None;
        assert!(!request_markdown("Ping", &request).contains("Request body"));
    }

    #[test]
    fn exports_a_swagger_page() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        request.docs = "Returns every todo. Reads `</script>` safely.".to_string();
        let mut socket = Request::new_websocket("Chat");
        socket.url = "ws://host/chat".to_string();
        socket.ws_messages = vec![WsMessage::new("hello", "json")];
        let items = vec![
            request_item("List todos", request),
            request_item("Chat", socket),
        ];
        let html = swagger_html(&collection(items, "The todo service."));
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Todo API — API documentation</title>"));
        assert!(html.contains("SwaggerUIBundle({"));
        assert!(html.contains("validatorUrl: null"));
        assert!(html.contains("\"openapi\":\"3.0.0\""));
        assert!(html.contains("\"title\":\"Todo API\""));
        assert!(html.contains(".swagger-ui"), "the stylesheet is inlined");
        // A literal `</script>` in a doc string cannot end the script block.
        assert!(html.contains("<\\/script>` safely"));
        // The socket request has no path to export.
        assert!(!html.contains("\"/chat\""));
    }

    #[test]
    fn synthesizes_folder_and_request_collections() {
        let mut request = Request::new("Create todo", "POST");
        request.url = "{{host}}/todos".to_string();
        let mut socket = Request::new_websocket("Chat");
        socket.url = "ws://host/chat".to_string();
        let mut vars = crate::model::KeyValue::new("host", "https://api.example.com");
        vars.enabled = true;
        let mut outer = collection(
            vec![Item {
                name: "Todos".to_string(),
                seq: Some(1),
                path: "Todos".into(),
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    docs: "Everything about todos.".to_string(),
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![
                    request_item("Create todo", request),
                    request_item("Chat", socket),
                ],
            }],
            "The todo service.",
        );
        outer.defaults.vars_pre = vec![vars];

        let folder = folder_export_collection(&outer, std::path::Path::new("Todos")).unwrap();
        assert_eq!(folder.name(), "Todos");
        assert_eq!(folder.defaults.docs, "Everything about todos.");
        assert_eq!(folder.defaults.vars_pre.len(), 1);
        assert_eq!(exportable_requests(&folder), 1);
        assert_eq!(folder.items.len(), 1);
        assert_eq!(folder.items[0].children.len(), 2);

        assert!(folder_export_collection(&outer, std::path::Path::new("Nope")).is_none());

        let inner = folder.items[0].children[0].request.clone().unwrap();
        let single = request_export_collection("Create todo", &inner, &folder);
        assert_eq!(single.name(), "Create todo");
        assert!(
            single.defaults.docs.is_empty(),
            "collection docs do not describe one request"
        );
        assert_eq!(exportable_requests(&single), 1);

        // The sockets stay out of the count that names the export.
        assert_eq!(exportable_requests(&outer), 1);
    }

    #[test]
    fn a_minified_json_pretty_prints_in_the_docs() {
        let mut request = Request::new("Create order", "post");
        request.url = "https://api.example.com/orders".to_string();
        request.body_kind = BodyKind::Json;
        // The body as a user pasted it, in one line.
        request.body_text = "{\"title\":\"milk\"}".to_string();
        let mut example = RequestExample::default();
        example.name = "created".to_string();
        example.response.status = 201;
        example.response.body_type = "json".to_string();
        // A saved response body is whatever the server sent, usually one
        // long line.
        example.response.body = "{\"id\":1,\"title\":\"milk\"}".to_string();
        request.examples.push(example);

        let md = request_markdown("Create order", &request);
        assert!(
            md.contains("```json\n{\n  \"title\": \"milk\"\n}\n```"),
            "{md}"
        );
        assert!(
            md.contains("```json\n{\n  \"id\": 1,\n  \"title\": \"milk\"\n}\n```"),
            "{md}"
        );
        // The curl example shows the same formatted payload.
        assert!(
            md.contains("curl -X POST 'https://api.example.com/orders' \\\n  -d '{\n  \"title\": \"milk\"\n}'"),
            "{md}"
        );
        // A payload that is not JSON keeps its text as it is.
        let mut text_request = Request::new("Note", "post");
        text_request.body_kind = BodyKind::Text;
        text_request.body_text = "one two  three".to_string();
        let md = request_markdown("Note", &text_request);
        assert!(md.contains("```text\none two  three\n```"), "{md}");
    }
}
