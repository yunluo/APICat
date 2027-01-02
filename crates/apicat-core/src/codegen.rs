//! Code snippets for a request, like the official Generate Code dialog.
//!
//! The official app hands a HAR to `httpsnippet`; this module renders the
//! common targets directly from the request, using the same variables the
//! runner would send.

use crate::body::{file_row, FormContent, FormValue};
use crate::model::{AuthMode, BodyKind, Collection, KeyValue, Request};
use crate::runner::{build_vars, effective_headers, resolve_auth};
use crate::vars::{self, Vars};
use base64::Engine;
use std::path::Path;
use url::form_urlencoded;

/// A language the Generate Code dialog can render. The variants and their
/// labels mirror the official dialog: it lists httpsnippet's targets and
/// clients, with Shell-curl moved to the top. The seldom used targets the
/// official list also has (Clojure, Crystal, OCaml, R, Swift, ...) are not
/// offered here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    ShellCurl,
    CLibcurl,
    CSharpHttpClient,
    GoNative,
    HttpRaw,
    JavaOkHttp,
    JavaScriptAxios,
    JavaScriptFetch,
    JavaScriptJquery,
    JavaScriptXhr,
    KotlinOkHttp,
    NodeAxios,
    NodeFetch,
    NodeNative,
    PhpCurl,
    PowerShellRestMethod,
    PythonPython3,
    PythonRequests,
    RubyNetHttp,
    RustReqwest,
}

impl Target {
    /// Every target, in the order the dialog lists them.
    pub const ALL: [Target; 20] = [
        Target::ShellCurl,
        Target::CLibcurl,
        Target::CSharpHttpClient,
        Target::GoNative,
        Target::HttpRaw,
        Target::JavaOkHttp,
        Target::JavaScriptAxios,
        Target::JavaScriptFetch,
        Target::JavaScriptJquery,
        Target::JavaScriptXhr,
        Target::KotlinOkHttp,
        Target::NodeAxios,
        Target::NodeFetch,
        Target::NodeNative,
        Target::PhpCurl,
        Target::PowerShellRestMethod,
        Target::PythonPython3,
        Target::PythonRequests,
        Target::RubyNetHttp,
        Target::RustReqwest,
    ];

    /// The label the dialog shows, built the way the official `getLanguages`
    /// names a target: the title alone when it has one client, `title-client`
    /// otherwise.
    pub fn label(self) -> &'static str {
        match self {
            Target::ShellCurl => "Shell-curl",
            Target::CLibcurl => "C",
            Target::CSharpHttpClient => "C#-httpclient",
            Target::GoNative => "Go",
            Target::HttpRaw => "HTTP",
            Target::JavaOkHttp => "Java-okhttp",
            Target::JavaScriptAxios => "JavaScript-axios",
            Target::JavaScriptFetch => "JavaScript-fetch",
            Target::JavaScriptJquery => "JavaScript-jquery",
            Target::JavaScriptXhr => "JavaScript-xhr",
            Target::KotlinOkHttp => "Kotlin",
            Target::NodeAxios => "Node-axios",
            Target::NodeFetch => "Node-fetch",
            Target::NodeNative => "Node-native",
            Target::PhpCurl => "PHP-curl",
            Target::PowerShellRestMethod => "PowerShell-restmethod",
            Target::PythonPython3 => "Python-python3",
            Target::PythonRequests => "Python-requests",
            Target::RubyNetHttp => "Ruby-native",
            Target::RustReqwest => "Rust",
        }
    }

    /// The highlighting the dialog draws the snippet with. The C family shares
    /// the JavaScript tokenizer, whose comments, strings, numbers and calls
    /// match them too; the `#`-comment languages share the Python one.
    pub fn highlight_kind(self) -> crate::highlight::HighlightKind {
        use crate::highlight::HighlightKind;
        match self {
            Target::ShellCurl | Target::PhpCurl => HighlightKind::Shell,
            Target::PythonRequests
            | Target::PythonPython3
            | Target::RubyNetHttp
            | Target::PowerShellRestMethod => HighlightKind::Python,
            // HTTP raw: headers and a body stay readable as plain text.
            Target::HttpRaw => HighlightKind::Plain,
            // Everything else is C-family enough for the JavaScript tokenizer.
            _ => HighlightKind::JavaScript,
        }
    }
}

/// Renders `request` in `target`. Variable placeholders are substituted when
/// `interpolate` is on, matching the official Interpolate Variables toggle.
pub fn generate(
    target: Target,
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    interpolate: bool,
) -> String {
    let snippet = Snippet::build(collection, path, request, environment, interpolate);
    match target {
        Target::ShellCurl => shell_curl(&snippet),
        Target::CLibcurl => c_libcurl(&snippet),
        Target::CSharpHttpClient => csharp_http_client(&snippet),
        Target::GoNative => go_native(&snippet),
        Target::HttpRaw => http_raw(&snippet),
        Target::JavaOkHttp => java_okhttp(&snippet),
        Target::JavaScriptAxios => javascript_axios(&snippet, false),
        Target::JavaScriptFetch => javascript_fetch(&snippet, false),
        Target::JavaScriptJquery => javascript_jquery(&snippet),
        Target::JavaScriptXhr => javascript_xhr(&snippet),
        Target::KotlinOkHttp => kotlin_okhttp(&snippet),
        Target::NodeAxios => javascript_axios(&snippet, true),
        Target::NodeFetch => javascript_fetch(&snippet, true),
        Target::NodeNative => node_native(&snippet),
        Target::PhpCurl => php_curl(&snippet),
        Target::PowerShellRestMethod => powershell_restmethod(&snippet),
        Target::PythonPython3 => python_python3(&snippet),
        Target::PythonRequests => python_requests(&snippet),
        Target::RubyNetHttp => ruby_net_http(&snippet),
        Target::RustReqwest => rust_reqwest(&snippet),
    }
}

/// The parts of a request every target renders.
struct Snippet {
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Body,
    auth: Auth,
}

enum Body {
    None,
    Text { text: String },
    Form(Vec<(String, String)>),
    Multipart(Vec<Field>),
    Binary { path: String },
}

struct Field {
    name: String,
    value: FieldValue,
    content_type: Option<String>,
}

enum FieldValue {
    Text(String),
    File(String),
}

enum Auth {
    None,
    Basic { user: String, pass: String },
    Bearer(String),
    ApiKeyHeader { name: String, value: String },
}

impl Snippet {
    fn build(
        collection: &Collection,
        path: &Path,
        request: &Request,
        environment: Option<&str>,
        interpolate: bool,
    ) -> Self {
        let chain = collection.defaults_for(path);
        let env = environment.and_then(|name| collection.environment(name));
        let globals = crate::globals::active_global();
        let runtime = Vars::new();
        let vars = build_vars(
            collection,
            &chain,
            request,
            env,
            globals.as_ref(),
            &[],
            &[],
            &[],
            &runtime,
        );
        // With interpolation off, an empty variable set leaves every `{{var}}`
        // placeholder as typed.
        let empty = Vars::new();
        let vars = if interpolate { &vars } else { &empty };
        let interp = |text: &str| vars::interpolate(text, vars);

        // The official builder prepends the default scheme when interpolation
        // is off, substitutes path parameters in full segments, and leaves
        // them alone while placeholders are preserved.
        let mut url = if interpolate {
            interp(&request.url)
        } else {
            crate::urls::prepend_default_scheme(&request.url)
        };
        if interpolate {
            url = crate::urls::substitute_path_params(&url, &request.path_params, vars);
        }

        let (auth_mode, auth_fields) = resolve_auth(collection, &chain, request);
        let mut query_auth: Option<(String, String)> = None;
        let auth = match auth_mode {
            AuthMode::Basic => Auth::Basic {
                user: auth_field(&auth_fields, "username", vars),
                pass: auth_field(&auth_fields, "password", vars),
            },
            AuthMode::Bearer => Auth::Bearer(auth_field(&auth_fields, "token", vars)),
            AuthMode::ApiKey => {
                let name = auth_field(&auth_fields, "key", vars);
                let value = auth_field(&auth_fields, "value", vars);
                let placement = auth_field(&auth_fields, "placement", vars);
                // The editor stores "queryparams"; the YAML import maps
                // "query" onto it, so accept both spellings.
                if placement.eq_ignore_ascii_case("queryparams")
                    || placement.eq_ignore_ascii_case("query")
                {
                    if !name.is_empty() && !value.is_empty() {
                        query_auth = Some((name, value));
                    }
                    Auth::None
                } else if name.is_empty() {
                    Auth::None
                } else {
                    Auth::ApiKeyHeader { name, value }
                }
            }
            _ => Auth::None,
        };

        // The query table is the primary source (the editor keeps it in step
        // with the URL); a URL query is only parsed when the table has no
        // enabled rows, matching the official buildQueryString. The URL's own
        // query is replaced rather than appended to, so a synced URL never
        // sends every parameter twice.
        let mut query: Vec<(String, String)> = request
            .query
            .iter()
            .filter(|row| row.enabled && !row.key.trim().is_empty())
            .map(|row| (interp(&row.key), interp(&row.value)))
            .collect();
        if let Some(pair) = query_auth {
            query.push(pair);
        }
        if !query.is_empty() {
            let (base, _) = crate::urls::split_on_first_outside_templates(&url, '?');
            let encoded = query
                .iter()
                .map(|(key, value)| encode_pair(key, value))
                .collect::<Vec<_>>()
                .join("&");
            url = format!("{base}?{encoded}");
        }

        let mut headers = effective_headers(collection, &chain, request, vars);
        let (body, content_type) = build_body(request, vars);
        if let Some(content_type) = content_type {
            if !headers
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            {
                headers.push(("Content-Type".to_string(), content_type));
            }
        }

        Snippet {
            method: interp(&request.method).to_uppercase(),
            url,
            headers,
            body,
            auth,
        }
    }

    /// The headers sent with the request, auth included.
    fn headers_with_auth(&self) -> Vec<(String, String)> {
        let mut headers = self.headers.clone();
        match &self.auth {
            Auth::Basic { user, pass } => {
                let token =
                    base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                headers.push(("Authorization".to_string(), format!("Basic {token}")));
            }
            Auth::Bearer(token) => {
                headers.push(("Authorization".to_string(), format!("Bearer {token}")));
            }
            Auth::ApiKeyHeader { name, value } => {
                headers.push((name.clone(), value.clone()));
            }
            Auth::None => {}
        }
        headers
    }
}

fn build_body(request: &Request, vars: &Vars) -> (Body, Option<String>) {
    let interp = |text: &str| vars::interpolate(text, vars);
    match request.body_kind {
        BodyKind::None => (Body::None, None),
        BodyKind::Json => (
            Body::Text {
                text: interp(&request.body_text),
            },
            Some("application/json".to_string()),
        ),
        BodyKind::Text => (
            Body::Text {
                text: interp(&request.body_text),
            },
            Some("text/plain".to_string()),
        ),
        BodyKind::Xml => (
            Body::Text {
                text: interp(&request.body_text),
            },
            Some("application/xml".to_string()),
        ),
        BodyKind::Sparql => (
            Body::Text {
                text: interp(&request.body_text),
            },
            Some("application/sparql-query".to_string()),
        ),
        BodyKind::FormUrlEncoded => (
            Body::Form(
                request
                    .body_form
                    .iter()
                    .filter(|row| row.enabled && !row.key.is_empty())
                    .map(|row| (interp(&row.key), interp(&row.value)))
                    .collect(),
            ),
            Some("application/x-www-form-urlencoded".to_string()),
        ),
        BodyKind::MultipartForm => (
            Body::Multipart(
                request
                    .body_form
                    .iter()
                    .filter(|row| row.enabled && !row.key.is_empty())
                    .flat_map(|row| {
                        let name = interp(&row.key);
                        let value = FormValue::of(row);
                        let content_type = value
                            .content_type
                            .map(|content_type| interp(content_type))
                            .filter(|content_type| !content_type.is_empty());
                        match value.content {
                            // One field per file, as the request sends.
                            FormContent::Files(paths) => paths
                                .into_iter()
                                .map(move |path| Field {
                                    name: name.clone(),
                                    value: FieldValue::File(interp(path)),
                                    content_type: content_type.clone(),
                                })
                                .collect::<Vec<Field>>(),
                            FormContent::Text(text) => vec![Field {
                                name,
                                value: FieldValue::Text(interp(text)),
                                content_type,
                            }],
                        }
                    })
                    .collect(),
            ),
            None,
        ),
        BodyKind::File => {
            // The first selected row's file, as the runner sends it.
            let (path, content_type) = request
                .body_form
                .iter()
                .find(|row| row.enabled)
                .map(|row| {
                    let (path, content_type) = file_row(row);
                    (
                        interp(&path),
                        content_type.map(|content_type| interp(&content_type)),
                    )
                })
                .unwrap_or_default();
            let content_type = content_type
                .filter(|content_type| !content_type.is_empty())
                .unwrap_or_else(|| "application/octet-stream".to_string());
            (Body::Binary { path }, Some(content_type))
        }
    }
}

fn auth_field(fields: &[KeyValue], name: &str, vars: &Vars) -> String {
    fields
        .iter()
        .find(|field| field.enabled && field.key.eq_ignore_ascii_case(name))
        .map(|field| vars::interpolate(&field.value, vars))
        .unwrap_or_default()
}

fn encode_pair(key: &str, value: &str) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    serializer.append_pair(key, value);
    serializer.finish()
}

fn encode_form(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(key, value)| encode_pair(key, value))
        .collect::<Vec<_>>()
        .join("&")
}

// Escaping helpers, one per language family.

/// A POSIX shell single-quoted string.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// A single-quoted JavaScript string.
fn js_string(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// A double-quoted string as Java, C#, PHP (double quotes) and Ruby accept.
fn dq_string(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A Python string literal; `\n` keeps generated code readable.
fn py_string(text: &str) -> String {
    dq_string(text)
}

/// A single-quoted PHP string: no `$` interpolation, only `\` and `'` need
/// escaping.
fn php_string(text: &str) -> String {
    let mut out = String::from("'");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            _ => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// A single-quoted Ruby string: no `#{}` interpolation, only `\` and `'` need
/// escaping.
fn ruby_string(text: &str) -> String {
    php_string(text)
}

/// A Go double-quoted string.
fn go_string(text: &str) -> String {
    dq_string(text)
}

/// A Rust raw string when possible, a quoted one otherwise.
fn rust_string(text: &str) -> String {
    if !text.contains("\"#") {
        format!("r#\"{text}\"#")
    } else {
        dq_string(text)
    }
}

/// A Go or Rust raw body when it has no backtick, a quoted one otherwise.
fn backtick_string(text: &str) -> String {
    if text.contains('`') {
        dq_string(text)
    } else {
        format!("`{text}`")
    }
}

fn host_and_path(url: &str) -> (String, String) {
    match url::Url::parse(url) {
        Ok(parsed) => (
            parsed
                .host_str()
                .map(|host| match parsed.port() {
                    Some(port) => format!("{host}:{port}"),
                    None => host.to_string(),
                })
                .unwrap_or_default(),
            match parsed.query() {
                Some(query) => format!("{}?{}", parsed.path(), query),
                None => parsed.path().to_string(),
            },
        ),
        Err(_) => (String::new(), url.to_string()),
    }
}

// Targets.

fn shell_curl(s: &Snippet) -> String {
    let mut parts = vec![
        format!("curl --request {}", s.method),
        format!("  --url {}", shell_quote(&s.url)),
    ];
    let multipart = matches!(s.body, Body::Multipart(_));
    for (name, value) in &s.headers {
        // `--form` builds the type with its own boundary.
        if multipart && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        parts.push(format!(
            "  --header {}",
            shell_quote(&format!("{name}: {value}"))
        ));
    }
    if let Auth::Basic { user, pass } = &s.auth {
        parts.push(format!(
            "  --user {}",
            shell_quote(&format!("{user}:{pass}"))
        ));
    } else if let Auth::Bearer(token) = &s.auth {
        parts.push(format!(
            "  --header {}",
            shell_quote(&format!("Authorization: Bearer {token}"))
        ));
    } else if let Auth::ApiKeyHeader { name, value } = &s.auth {
        parts.push(format!(
            "  --header {}",
            shell_quote(&format!("{name}: {value}"))
        ));
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => parts.push(format!("  --data {}", shell_quote(text))),
        Body::Form(fields) => parts.push(format!("  --data {}", shell_quote(&encode_form(fields)))),
        Body::Multipart(fields) => {
            for field in fields {
                let value = match &field.value {
                    FieldValue::Text(text) => format!("{}={text}", field.name),
                    FieldValue::File(path) => format!("{}=@{path}", field.name),
                };
                parts.push(format!("  --form {}", shell_quote(&value)));
            }
        }
        Body::Binary { path, .. } => parts.push(format!(
            "  --data-binary {}",
            shell_quote(&format!("@{path}"))
        )),
    }
    parts.join(" \\\n")
}

fn http_raw(s: &Snippet) -> String {
    let (host, target) = host_and_path(&s.url);
    // The multipart type names the boundary the parts below use, so it is a
    // header; writing it after the blank line would make it body content.
    let boundary = "----ApicatBoundary";
    let headers = match &s.body {
        Body::Multipart(_) => s.headers_with_multipart_boundary(boundary),
        _ => s.snippet_headers(),
    };
    let mut out = String::new();
    out.push_str(&format!("{} {} HTTP/1.1\n", s.method, target));
    if !host.is_empty() {
        out.push_str(&format!("Host: {host}\n"));
    }
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\n"));
    }
    out.push('\n');
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => out.push_str(text),
        Body::Form(fields) => out.push_str(&encode_form(fields)),
        Body::Multipart(fields) => {
            for field in fields {
                out.push_str(&format!("--{boundary}\n"));
                match &field.value {
                    FieldValue::Text(text) => {
                        out.push_str(&format!(
                            "Content-Disposition: form-data; name=\"{}\"\n\n{text}\n",
                            field.name
                        ));
                    }
                    FieldValue::File(path) => {
                        let content_type = field
                            .content_type
                            .clone()
                            .unwrap_or_else(|| "application/octet-stream".to_string());
                        out.push_str(&format!(
                            "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\nContent-Type: {content_type}\n\n<{}>\n",
                            field.name,
                            file_name(path),
                            path
                        ));
                    }
                }
            }
            out.push_str(&format!("--{boundary}--"));
        }
        Body::Binary { path, .. } => out.push_str(&format!("<{}>", path)),
    }
    out
}

fn javascript_fetch(s: &Snippet, node: bool) -> String {
    let mut out = String::new();
    let uses_files = s.body.has_files();
    if node {
        out.push_str("const fetch = require('node-fetch');\n");
        if uses_files {
            out.push_str("const fs = require('fs');\n");
        }
        if s.body.requires_multipart() {
            out.push_str("const FormData = require('form-data');\n");
        }
        out.push('\n');
    }
    let mut form_prelude = String::new();
    let mut body_line = String::new();
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => body_line = format!("  body: {},\n", js_string(text)),
        Body::Form(fields) => {
            let params = fields
                .iter()
                .map(|(key, value)| format!("    {}: {}", js_string(key), js_string(value)))
                .collect::<Vec<_>>()
                .join(",\n");
            body_line = format!("  body: new URLSearchParams({{\n{params}\n  }}),\n");
        }
        Body::Multipart(fields) => {
            form_prelude.push_str("const form = new FormData();\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => form_prelude.push_str(&format!(
                        "form.append({}, {});\n",
                        js_string(&field.name),
                        js_string(text)
                    )),
                    FieldValue::File(path) => {
                        if node {
                            form_prelude.push_str(&format!(
                                "form.append({}, fs.createReadStream({}));\n",
                                js_string(&field.name),
                                js_string(path)
                            ));
                        } else {
                            form_prelude.push_str(&format!(
                                "form.append({}, fileInput.files[0]); // {path}\n",
                                js_string(&field.name)
                            ));
                        }
                    }
                }
            }
            form_prelude.push('\n');
            body_line = "  body: form,\n".to_string();
        }
        Body::Binary { path, .. } => {
            body_line = if node {
                format!("  body: fs.createReadStream({}),\n", js_string(path))
            } else {
                format!("  body: fileInput.files[0], // {path}\n")
            }
        }
    }
    let headers = s.snippet_headers();
    let mut options = String::from("const options = {\n");
    options.push_str(&format!("  method: {},\n", js_string(&s.method)));
    if !headers.is_empty() {
        options.push_str("  headers: {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            options.push_str(&format!(
                "    {}: {}{comma}\n",
                js_string(name),
                js_string(value)
            ));
        }
        options.push_str("  },\n");
    }
    options.push_str(&body_line);
    options.push_str("};\n");
    out.push_str(&form_prelude);
    out.push_str(&options);
    out.push_str(&format!(
        "\nfetch({}, options)\n  .then(response => response.json())\n  .then(data => console.log(data))\n  .catch(error => console.error(error));\n",
        js_string(&s.url)
    ));
    out
}

fn javascript_axios(s: &Snippet, node: bool) -> String {
    let mut out = String::new();
    if node {
        out.push_str("const axios = require('axios');\n");
        if s.body.has_files() {
            out.push_str("const fs = require('fs');\n");
        }
        if s.body.requires_multipart() {
            out.push_str("const FormData = require('form-data');\n");
        }
        out.push('\n');
    }
    let headers = s.snippet_headers();
    if s.body.requires_multipart() {
        out.push_str("const form = new FormData();\n");
        if let Body::Multipart(fields) = &s.body {
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "form.append({}, {});\n",
                        js_string(&field.name),
                        js_string(text)
                    )),
                    FieldValue::File(path) => {
                        if node {
                            out.push_str(&format!(
                                "form.append({}, fs.createReadStream({}));\n",
                                js_string(&field.name),
                                js_string(path)
                            ));
                        } else {
                            out.push_str(&format!(
                                "form.append({}, fileInput.files[0]); // {path}\n",
                                js_string(&field.name)
                            ));
                        }
                    }
                }
            }
        }
        out.push('\n');
    }
    out.push_str("const options = {\n");
    out.push_str(&format!("  method: {},\n", js_string(&s.method)));
    out.push_str(&format!("  url: {},\n", js_string(&s.url)));
    if !headers.is_empty() {
        out.push_str("  headers: {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            out.push_str(&format!(
                "    {}: {}{comma}\n",
                js_string(name),
                js_string(value)
            ));
        }
        out.push_str("  },\n");
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!("  data: {},\n", js_string(text)));
        }
        Body::Form(fields) => {
            let params = fields
                .iter()
                .map(|(key, value)| format!("    {}: {}", js_string(key), js_string(value)))
                .collect::<Vec<_>>()
                .join(",\n");
            out.push_str(&format!(
                "  data: new URLSearchParams({{\n{params}\n  }}),\n"
            ));
        }
        Body::Multipart(_) => out.push_str("  data: form,\n"),
        Body::Binary { path, .. } => {
            if node {
                out.push_str(&format!(
                    "  data: fs.createReadStream({}),\n",
                    js_string(path)
                ));
            } else {
                out.push_str(&format!("  data: fileInput.files[0], // {path}\n"));
            }
        }
    }
    out.push_str("};\n\n");
    out.push_str("axios.request(options)\n  .then(response => console.log(response.data))\n  .catch(error => console.error(error));\n");
    out
}

impl Body {
    fn requires_multipart(&self) -> bool {
        matches!(self, Body::Multipart(_))
    }

    /// True when the body reads a file, so a snippet needs the file helpers
    /// of its language.
    fn has_files(&self) -> bool {
        match self {
            Body::Binary { .. } => true,
            Body::Multipart(fields) => fields
                .iter()
                .any(|field| matches!(field.value, FieldValue::File(_))),
            _ => false,
        }
    }
}

fn python_requests(s: &Snippet) -> String {
    let mut out = String::from("import requests\n\n");
    out.push_str(&format!("url = {}\n\n", py_string(&s.url)));
    let headers = s.snippet_headers();
    if !headers.is_empty() {
        out.push_str("headers = {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            out.push_str(&format!(
                "    {}: {}{comma}\n",
                py_string(name),
                py_string(value)
            ));
        }
        out.push_str("}\n\n");
    }
    let mut has_payload = false;
    let mut files = Vec::new();
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!("payload = {}\n\n", py_string(text)));
            has_payload = true;
        }
        Body::Form(fields) => {
            out.push_str("payload = {\n");
            for (index, (key, value)) in fields.iter().enumerate() {
                let comma = if index + 1 == fields.len() { "" } else { "," };
                out.push_str(&format!(
                    "    {}: {}{comma}\n",
                    py_string(key),
                    py_string(value)
                ));
            }
            out.push_str("}\n\n");
            has_payload = true;
        }
        Body::Multipart(fields) => {
            out.push_str("payload = {\n");
            let mut texts = Vec::new();
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => texts.push((field.name.clone(), text.clone())),
                    FieldValue::File(path) => {
                        files.push((field.name.clone(), path.clone(), field.content_type.clone()))
                    }
                }
            }
            for (index, (key, value)) in texts.iter().enumerate() {
                let comma = if index + 1 == texts.len() { "" } else { "," };
                out.push_str(&format!(
                    "    {}: {}{comma}\n",
                    py_string(key),
                    py_string(value)
                ));
            }
            out.push_str("}\n\n");
            if !files.is_empty() {
                out.push_str("files = [\n");
                for (name, path, content_type) in &files {
                    let tuple = match content_type {
                        Some(content_type) => format!(
                            "({}, open({}, 'rb'), {})",
                            py_string(name),
                            py_string(path),
                            py_string(content_type)
                        ),
                        None => format!("({}, open({}, 'rb'))", py_string(name), py_string(path)),
                    };
                    out.push_str(&format!("    {tuple},\n"));
                }
                out.push_str("]\n\n");
            }
            has_payload = true;
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "with open({}, 'rb') as file:\n    payload = file.read()\n\n",
                py_string(path)
            ));
            has_payload = true;
        }
    }
    let mut call = format!("requests.request({}, url", py_string(&s.method));
    if !headers.is_empty() {
        call.push_str(", headers=headers");
    }
    if has_payload {
        match &s.body {
            Body::Binary { .. } => call.push_str(", data=payload"),
            Body::Multipart(_) if !files.is_empty() => call.push_str(", data=payload, files=files"),
            _ => call.push_str(", data=payload"),
        }
    }
    call.push(')');
    out.push_str(&format!("response = {call}\n\nprint(response.text)\n"));
    out
}

fn go_native(s: &Snippet) -> String {
    let mut out = String::from("package main\n\nimport (\n");
    out.push_str("\t\"fmt\"\n\t\"io\"\n\t\"net/http\"\n");
    if s.body.requires_multipart() {
        out.push_str("\t\"bytes\"\n\t\"mime/multipart\"\n\t\"os\"\n\t\"path/filepath\"\n");
    } else if !matches!(s.body, Body::None) {
        out.push_str("\t\"strings\"\n");
    }
    out.push_str(")\n\nfunc main() {\n");
    out.push_str(&format!("\turl := {}\n\n", go_string(&s.url)));
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!(
                "\tpayload := strings.NewReader({})\n\n",
                backtick_string(text)
            ));
        }
        Body::Form(fields) => {
            out.push_str(&format!(
                "\tpayload := strings.NewReader({})\n\n",
                go_string(&encode_form(fields))
            ));
        }
        Body::Multipart(fields) => {
            out.push_str("\tvar buffer bytes.Buffer\n");
            out.push_str("\twriter := multipart.NewWriter(&buffer)\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "\twriter.WriteField({}, {})\n",
                        go_string(&field.name),
                        go_string(text)
                    )),
                    FieldValue::File(path) => {
                        out.push_str(&format!(
                            "\tfile, _ := os.Open({})\n\tdefer file.Close()\n\tpart, _ := writer.CreateFormFile({}, filepath.Base({}))\n\tio.Copy(part, file)\n",
                            go_string(path),
                            go_string(&field.name),
                            go_string(path)
                        ));
                    }
                }
            }
            out.push_str("\twriter.Close()\n\tpayload := &buffer\n\n");
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "\tfile, _ := os.Open({})\n\tdefer file.Close()\n\tpayload := file\n\n",
                go_string(path)
            ));
        }
    }
    let payload = if matches!(s.body, Body::None) {
        "nil"
    } else {
        "payload"
    };
    out.push_str(&format!(
        "\treq, _ := http.NewRequest({}, url, {payload})\n\n",
        go_string(&s.method)
    ));
    if matches!(s.body, Body::Multipart(_)) {
        // The writer chose the boundary, so the type comes from it.
        out.push_str("\treq.Header.Set(\"Content-Type\", writer.FormDataContentType())\n");
    }
    for (name, value) in s.snippet_headers() {
        out.push_str(&format!(
            "\treq.Header.Add({}, {})\n",
            go_string(&name),
            go_string(&value)
        ));
    }
    out.push_str("\n\tres, _ := http.DefaultClient.Do(req)\n\tdefer res.Body.Close()\n\tbody, _ := io.ReadAll(res.Body)\n\n\tfmt.Println(string(body))\n}\n");
    out
}

fn rust_reqwest(s: &Snippet) -> String {
    let mut out = String::from("use reqwest::Client;\n\n#[tokio::main]\nasync fn main() -> Result<(), Box<dyn std::error::Error>> {\n    let client = Client::new();\n");
    let mut call = format!(
        "    let res = client\n        .request(reqwest::Method::from_bytes({}.as_bytes())?, {})\n",
        dq_string(&s.method),
        rust_string(&s.url)
    );
    for (name, value) in s.snippet_headers() {
        call.push_str(&format!(
            "        .header({}, {})\n",
            dq_string(&name),
            rust_string(&value)
        ));
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            call.push_str(&format!("        .body({})\n", rust_string(text)));
        }
        Body::Form(fields) => {
            let entries = fields
                .iter()
                .map(|(key, value)| {
                    format!("            ({}, {}),", dq_string(key), dq_string(value))
                })
                .collect::<Vec<_>>()
                .join("\n");
            call.push_str(&format!("        .form(&[\n{entries}\n        ])\n"));
        }
        Body::Multipart(fields) => {
            out.push_str("    let form = reqwest::multipart::Form::new()\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "        .text({}, {})\n",
                        dq_string(&field.name),
                        rust_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "        .file({}, {})\n        .await?\n",
                        dq_string(&field.name),
                        dq_string(path)
                    )),
                }
            }
            out.push_str("        ;\n");
            call.push_str("        .multipart(form)\n");
        }
        Body::Binary { path, .. } => {
            call.push_str(&format!(
                "        .body(std::fs::read({})?)\n",
                dq_string(path)
            ));
        }
    }
    call.push_str("        .send()\n        .await?;\n\n    println!(\"{}\", res.text().await?);\n    Ok(())\n}\n");
    out.push_str(&call);
    out
}

fn java_okhttp(s: &Snippet) -> String {
    let mut out = String::from("OkHttpClient client = new OkHttpClient();\n\n");
    let mut builder = String::from("Request request = new Request.Builder()\n");
    builder.push_str(&format!("  .url({})\n", dq_string(&s.url)));
    let has_body = !matches!(s.body, Body::None);
    for (name, value) in s.snippet_headers() {
        // The body builder below sets the content type itself.
        if has_body && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        builder.push_str(&format!(
            "  .addHeader({}, {})\n",
            dq_string(&name),
            dq_string(&value)
        ));
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!(
                "MediaType mediaType = MediaType.parse({});\nRequestBody body = RequestBody.create({}, mediaType);\n\n",
                dq_string(&content_type_of(s)),
                dq_string(text)
            ));
            builder.push_str(&format!("  .method({}, body)\n", dq_string(&s.method)));
        }
        Body::Form(fields) => {
            out.push_str("RequestBody body = new FormBody.Builder()\n");
            for (key, value) in fields {
                out.push_str(&format!(
                    "  .add({}, {})\n",
                    dq_string(key),
                    dq_string(value)
                ));
            }
            out.push_str("  .build();\n\n");
            builder.push_str(&format!("  .method({}, body)\n", dq_string(&s.method)));
        }
        Body::Multipart(fields) => {
            out.push_str(
                "RequestBody body = new MultipartBody.Builder()\n  .setType(MultipartBody.FORM)\n",
            );
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "  .addFormDataPart({}, {})\n",
                        dq_string(&field.name),
                        dq_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "  .addFormDataPart({}, {}, RequestBody.create(new File({}), null))\n",
                        dq_string(&field.name),
                        dq_string(&file_name(path)),
                        dq_string(path)
                    )),
                }
            }
            out.push_str("  .build();\n\n");
            builder.push_str(&format!("  .method({}, body)\n", dq_string(&s.method)));
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "RequestBody body = RequestBody.create(new File({}), null);\n\n",
                dq_string(path)
            ));
            builder.push_str(&format!("  .method({}, body)\n", dq_string(&s.method)));
        }
    }
    builder.push_str("  .build();\n\n");
    out.push_str(&builder);
    out.push_str("Response response = client.newCall(request).execute();\n");
    out
}

fn csharp_http_client(s: &Snippet) -> String {
    let mut out = String::from("using var client = new HttpClient();\n\n");
    out.push_str("var request = new HttpRequestMessage\n{\n");
    out.push_str(&format!(
        "    Method = new HttpMethod({}),\n",
        dq_string(&s.method)
    ));
    out.push_str(&format!(
        "    RequestUri = new Uri({}),\n",
        dq_string(&s.url)
    ));
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!(
                "    Content = new StringContent({}, Encoding.UTF8, {}),\n",
                dq_string(text),
                dq_string(&content_type_of(s))
            ));
        }
        Body::Form(fields) => {
            out.push_str(&format!(
                "    Content = new FormUrlEncodedContent(new Dictionary<string, string>\n    {{\n"
            ));
            for (key, value) in fields {
                out.push_str(&format!(
                    "        {{ {}, {} }},\n",
                    dq_string(key),
                    dq_string(value)
                ));
            }
            out.push_str("    }),\n");
        }
        Body::Multipart(fields) => {
            out.push_str("    Content = new MultipartFormDataContent\n    {\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "        {{ new StringContent({}), {} }},\n",
                        dq_string(text),
                        dq_string(&field.name)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "        {{ new ByteArrayContent(File.ReadAllBytes({})), {}, {} }},\n",
                        dq_string(path),
                        dq_string(&field.name),
                        dq_string(&file_name(path))
                    )),
                }
            }
            out.push_str("    },\n");
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "    Content = new ByteArrayContent(File.ReadAllBytes({})),\n",
                dq_string(path)
            ));
        }
    }
    out.push_str("};\n\n");
    let has_body = !matches!(s.body, Body::None);
    for (name, value) in s.snippet_headers() {
        // Content headers belong to Content, which the body above already set.
        if has_body && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        out.push_str(&format!(
            "request.Headers.Add({}, {});\n",
            dq_string(&name),
            dq_string(&value)
        ));
    }
    if matches!(s.body, Body::Binary { .. }) {
        out.push_str(&format!(
            "request.Content.Headers.ContentType = new MediaTypeHeaderValue({});\n",
            dq_string(&content_type_of(s))
        ));
    }
    out.push_str("\nusing var response = await client.SendAsync(request);\nresponse.EnsureSuccessStatusCode();\nvar body = await response.Content.ReadAsStringAsync();\nConsole.WriteLine(body);\n");
    out
}

fn php_curl(s: &Snippet) -> String {
    let q = php_string;
    let mut out = String::from("<?php\n$curl = curl_init();\n\ncurl_setopt_array($curl, [\n");
    out.push_str(&format!("  CURLOPT_URL => {},\n", q(&s.url)));
    out.push_str("  CURLOPT_RETURNTRANSFER => true,\n");
    out.push_str(&format!("  CURLOPT_CUSTOMREQUEST => {},\n", q(&s.method)));
    let headers = s.snippet_headers();
    let headers: Vec<_> = headers
        .iter()
        .filter(|(name, _)| {
            // The multipart array below sets its own boundary.
            !(matches!(s.body, Body::Multipart(_)) && name.eq_ignore_ascii_case("content-type"))
        })
        .collect();
    if !headers.is_empty() {
        out.push_str("  CURLOPT_HTTPHEADER => [\n");
        for (name, value) in &headers {
            out.push_str(&format!("    {},\n", q(&format!("{name}: {value}"))));
        }
        out.push_str("  ],\n");
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            out.push_str(&format!("  CURLOPT_POSTFIELDS => {},\n", q(text)));
        }
        Body::Form(fields) => {
            out.push_str(&format!(
                "  CURLOPT_POSTFIELDS => {},\n",
                q(&encode_form(fields))
            ));
        }
        Body::Multipart(fields) => {
            out.push_str("  CURLOPT_POSTFIELDS => [\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => {
                        out.push_str(&format!("    {} => {},\n", q(&field.name), q(text)))
                    }
                    FieldValue::File(path) => out.push_str(&format!(
                        "    {} => new CURLFile({}),\n",
                        q(&field.name),
                        q(path)
                    )),
                }
            }
            out.push_str("  ],\n");
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "  CURLOPT_POSTFIELDS => file_get_contents({}),\n",
                q(path)
            ));
        }
    }
    out.push_str("]);\n\n$response = curl_exec($curl);\ncurl_close($curl);\necho $response;\n");
    out
}

fn ruby_net_http(s: &Snippet) -> String {
    let q = ruby_string;
    let mut out = String::from("require 'net/http'\nrequire 'uri'\n");
    if s.body.requires_multipart() {
        out.push_str("require 'net/http/post/multipart'\n");
    }
    out.push_str(&format!("\nuri = URI({})\n", q(&s.url)));
    out.push_str(
        "http = Net::HTTP.new(uri.host, uri.port)\nhttp.use_ssl = uri.scheme == 'https'\n\n",
    );
    let class = if matches!(s.body, Body::Multipart(_)) {
        "Net::HTTP::Post::Multipart".to_string()
    } else {
        match s.method.as_str() {
            "GET" => "Net::HTTP::Get",
            "PUT" => "Net::HTTP::Put",
            "DELETE" => "Net::HTTP::Delete",
            "PATCH" => "Net::HTTP::Patch",
            "HEAD" => "Net::HTTP::Head",
            "OPTIONS" => "Net::HTTP::Options",
            _ => "Net::HTTP::Post",
        }
        .to_string()
    };
    let mut request = if matches!(s.body, Body::Multipart(_)) {
        let fields = if let Body::Multipart(fields) = &s.body {
            fields
        } else {
            unreachable!()
        };
        let mut entries = Vec::new();
        for field in fields {
            match &field.value {
                FieldValue::Text(text) => {
                    entries.push(format!("  {} => {}", q(&field.name), q(text)))
                }
                FieldValue::File(path) => entries.push(format!(
                    "  {} => UploadIO.new({}, {}, {})",
                    q(&field.name),
                    q(path),
                    q(field
                        .content_type
                        .as_deref()
                        .unwrap_or("application/octet-stream")),
                    q(&file_name(path))
                )),
            }
        }
        format!(
            "request = {class}.new(uri, {{\n{}\n}})\n",
            entries.join(",\n")
        )
    } else {
        format!("request = {class}.new(uri)\n")
    };
    let sets_own_type = matches!(s.body, Body::Form(_) | Body::Multipart(_));
    for (name, value) in s.snippet_headers() {
        if sets_own_type && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        request.push_str(&format!("request[{}] = {}\n", q(&name), q(&value)));
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            request.push_str(&format!("request.body = {}\n", q(text)));
        }
        Body::Form(fields) => {
            request.push_str("request.set_form_data({\n");
            for (index, (key, value)) in fields.iter().enumerate() {
                let comma = if index + 1 == fields.len() { "" } else { "," };
                request.push_str(&format!("  {} => {}{comma}\n", q(key), q(value)));
            }
            request.push_str("})\n");
        }
        Body::Multipart(_) => {}
        Body::Binary { path, .. } => {
            request.push_str(&format!("request.body = File.binread({})\n", q(path)));
        }
    }
    out.push_str(&request);
    out.push_str("\nresponse = http.request(request)\nputs response.read_body\n");
    out
}

/// The multipart body as it goes on the wire, for the targets that take the
/// encoded body instead of building the parts themselves.
fn multipart_text(fields: &[Field], boundary: &str) -> String {
    let mut out = String::new();
    for field in fields {
        out.push_str(&format!("--{boundary}\r\n"));
        match &field.value {
            FieldValue::Text(text) => out.push_str(&format!(
                "Content-Disposition: form-data; name=\"{}\"\r\n\r\n{text}\r\n",
                field.name
            )),
            FieldValue::File(path) => {
                let content_type = field
                    .content_type
                    .clone()
                    .unwrap_or_else(|| "application/octet-stream".to_string());
                out.push_str(&format!(
                    "Content-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {content_type}\r\n\r\n<{}>\r\n",
                    field.name,
                    file_name(path),
                    path
                ));
            }
        }
    }
    out.push_str(&format!("--{boundary}--\r\n"));
    out
}

/// The host, the explicit port and the path with its query, for the targets
/// whose HTTP client takes them separately.
fn url_parts(url: &str) -> (String, Option<u16>, String) {
    match url::Url::parse(url) {
        Ok(parsed) => (
            parsed.host_str().unwrap_or_default().to_string(),
            parsed.port(),
            match parsed.query() {
                Some(query) => format!("{}?{}", parsed.path(), query),
                None => parsed.path().to_string(),
            },
        ),
        Err(_) => (String::new(), None, url.to_string()),
    }
}

impl Snippet {
    /// The headers with a multipart type carrying `boundary`, for the targets
    /// that take an encoded multipart body.
    fn headers_with_multipart_boundary(&self, boundary: &str) -> Vec<(String, String)> {
        // The declared type is replaced, and added when the request carries
        // none: a multipart body without the type and boundary is not a
        // multipart request at all.
        let mut headers = self.headers_with_auth();
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
        headers.push((
            "Content-Type".to_string(),
            format!("multipart/form-data; boundary={boundary}"),
        ));
        headers
    }

    /// The headers a snippet sends. A multipart body builder sets its own
    /// Content-Type with the boundary it chose, so the declared type would
    /// override the boundary and break the body.
    fn snippet_headers(&self) -> Vec<(String, String)> {
        let headers = self.headers_with_auth();
        if self.body.requires_multipart() {
            headers
                .into_iter()
                .filter(|(name, _)| !name.eq_ignore_ascii_case("content-type"))
                .collect()
        } else {
            headers
        }
    }
}

fn c_libcurl(s: &Snippet) -> String {
    let mut out = String::from("#include <curl/curl.h>\n");
    if matches!(s.body, Body::Binary { .. }) {
        out.push_str("#include <stdio.h>\n");
    }
    out.push_str("\nCURL *hnd = curl_easy_init();\n\n");
    out.push_str(&format!(
        "curl_easy_setopt(hnd, CURLOPT_CUSTOMREQUEST, {});\n",
        dq_string(&s.method)
    ));
    out.push_str(&format!(
        "curl_easy_setopt(hnd, CURLOPT_URL, {});\n",
        dq_string(&s.url)
    ));
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => out.push_str(&format!(
            "curl_easy_setopt(hnd, CURLOPT_POSTFIELDS, {});\n",
            dq_string(text)
        )),
        Body::Form(fields) => out.push_str(&format!(
            "curl_easy_setopt(hnd, CURLOPT_POSTFIELDS, {});\n",
            dq_string(&encode_form(fields))
        )),
        Body::Multipart(fields) => {
            out.push_str("\ncurl_mime *mime = curl_mime_init(hnd);\ncurl_mimepart *part;\n\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "part = curl_mime_addpart(mime);\ncurl_mime_name(part, {});\ncurl_mime_data(part, {}, CURL_ZERO_TERMINATED);\n\n",
                        dq_string(&field.name),
                        dq_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "part = curl_mime_addpart(mime);\ncurl_mime_name(part, {});\ncurl_mime_filedata(part, {});\n\n",
                        dq_string(&field.name),
                        dq_string(path)
                    )),
                }
            }
            out.push_str("curl_easy_setopt(hnd, CURLOPT_MIMEPOST, mime);\n");
        }
        Body::Binary { path, .. } => out.push_str(&format!(
            "FILE *body = fopen({}, \"rb\");\ncurl_easy_setopt(hnd, CURLOPT_READDATA, body);\ncurl_easy_setopt(hnd, CURLOPT_UPLOAD, 1L);\n",
            dq_string(path)
        )),
    }
    let headers = s.snippet_headers();
    if !headers.is_empty() {
        out.push_str("\nstruct curl_slist *headers = NULL;\n");
        for (name, value) in &headers {
            out.push_str(&format!(
                "headers = curl_slist_append(headers, {});\n",
                dq_string(&format!("{name}: {value}"))
            ));
        }
        out.push_str("curl_easy_setopt(hnd, CURLOPT_HTTPHEADER, headers);\n");
    }
    out.push_str("\nCURLcode ret = curl_easy_perform(hnd);\n");
    out
}

fn javascript_jquery(s: &Snippet) -> String {
    let mut out = String::new();
    let headers = s.snippet_headers();
    let mut settings = String::from("const settings = {\n");
    settings.push_str("  \"async\": true,\n  \"crossDomain\": true,\n");
    settings.push_str(&format!("  \"url\": {},\n", js_string(&s.url)));
    settings.push_str(&format!("  \"method\": {},\n", js_string(&s.method)));
    if !headers.is_empty() {
        settings.push_str("  \"headers\": {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            settings.push_str(&format!(
                "    {}: {}{comma}\n",
                js_string(name),
                js_string(value)
            ));
        }
        settings.push_str("  },\n");
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => {
            settings.push_str(&format!("  \"data\": {},\n", js_string(text)))
        }
        Body::Form(fields) => {
            settings.push_str("  \"data\": {\n");
            for (index, (key, value)) in fields.iter().enumerate() {
                let comma = if index + 1 == fields.len() { "" } else { "," };
                settings.push_str(&format!(
                    "    {}: {}{comma}\n",
                    js_string(key),
                    js_string(value)
                ));
            }
            settings.push_str("  },\n");
        }
        Body::Multipart(fields) => {
            out.push_str("const form = new FormData();\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "form.append({}, {});\n",
                        js_string(&field.name),
                        js_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "form.append({}, fileInput.files[0]); // {path}\n",
                        js_string(&field.name)
                    )),
                }
            }
            out.push('\n');
            settings.push_str(
                "  \"data\": form,\n  \"processData\": false,\n  \"contentType\": false,\n",
            );
        }
        Body::Binary { path, .. } => {
            settings.push_str(&format!(
                "  \"data\": fileInput.files[0], // {path}\n  \"processData\": false,\n  \"contentType\": false,\n"
            ));
        }
    }
    settings.push_str("};\n");
    out.push_str(&settings);
    out.push_str("\n$.ajax(settings).done(function (response) {\n  console.log(response);\n});\n");
    out
}

fn javascript_xhr(s: &Snippet) -> String {
    let mut out =
        String::from("const xhr = new XMLHttpRequest();\nxhr.withCredentials = true;\n\n");
    out.push_str("xhr.addEventListener(\"readystatechange\", function () {\n  if (this.readyState === this.DONE) {\n    console.log(this.responseText);\n  }\n});\n\n");
    out.push_str(&format!(
        "xhr.open({}, {});\n",
        js_string(&s.method),
        js_string(&s.url)
    ));
    for (name, value) in s.snippet_headers() {
        out.push_str(&format!(
            "xhr.setRequestHeader({}, {});\n",
            js_string(&name),
            js_string(&value)
        ));
    }
    out.push('\n');
    match &s.body {
        Body::None => out.push_str("xhr.send();\n"),
        Body::Text { text, .. } => out.push_str(&format!("xhr.send({});\n", js_string(text))),
        Body::Form(fields) => {
            out.push_str("const data = new URLSearchParams();\n");
            for (key, value) in fields {
                out.push_str(&format!(
                    "data.append({}, {});\n",
                    js_string(key),
                    js_string(value)
                ));
            }
            out.push_str("\nxhr.send(data);\n");
        }
        Body::Multipart(fields) => {
            out.push_str("const data = new FormData();\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "data.append({}, {});\n",
                        js_string(&field.name),
                        js_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "data.append({}, fileInput.files[0]); // {path}\n",
                        js_string(&field.name)
                    )),
                }
            }
            out.push_str("\nxhr.send(data);\n");
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!("xhr.send(fileInput.files[0]); // {path}\n"))
        }
    }
    out
}

fn kotlin_okhttp(s: &Snippet) -> String {
    let mut out = String::from("val client = OkHttpClient()\n\n");
    let has_body = !matches!(s.body, Body::None);
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => out.push_str(&format!(
            "val mediaType = {}.toMediaType()\nval body = {}.toRequestBody(mediaType)\n\n",
            dq_string(&content_type_of(s)),
            dq_string(text)
        )),
        Body::Form(fields) => {
            out.push_str("val body = FormBody.Builder()\n");
            for (key, value) in fields {
                out.push_str(&format!(
                    "  .add({}, {})\n",
                    dq_string(key),
                    dq_string(value)
                ));
            }
            out.push_str("  .build()\n\n");
        }
        Body::Multipart(fields) => {
            out.push_str("val body = MultipartBody.Builder()\n  .setType(MultipartBody.FORM)\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "  .addFormDataPart({}, {})\n",
                        dq_string(&field.name),
                        dq_string(text)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "  .addFormDataPart({}, {}, File({}).asRequestBody(null))\n",
                        dq_string(&field.name),
                        dq_string(&file_name(path)),
                        dq_string(path)
                    )),
                }
            }
            out.push_str("  .build()\n\n");
        }
        Body::Binary { path, .. } => out.push_str(&format!(
            "val body = File({}).asRequestBody(null)\n\n",
            dq_string(path)
        )),
    }
    out.push_str("val request = Request.Builder()\n");
    out.push_str(&format!("  .url({})\n", dq_string(&s.url)));
    for (name, value) in s.snippet_headers() {
        if has_body && name.eq_ignore_ascii_case("content-type") {
            continue;
        }
        out.push_str(&format!(
            "  .addHeader({}, {})\n",
            dq_string(&name),
            dq_string(&value)
        ));
    }
    if has_body {
        out.push_str(&format!("  .method({}, body)\n", dq_string(&s.method)));
    } else {
        out.push_str(&format!("  .method({}, null)\n", dq_string(&s.method)));
    }
    out.push_str("  .build()\n\nval response = client.newCall(request).execute()\nprintln(response.body?.string())\n");
    out
}

fn node_native(s: &Snippet) -> String {
    let module = if s.url.starts_with("https://") {
        "https"
    } else {
        "http"
    };
    let (host, port, path) = url_parts(&s.url);
    let mut out = format!("const {module} = require('{module}');\n");
    if s.body.has_files() {
        out.push_str("const fs = require('fs');\n");
    }
    out.push('\n');
    out.push_str("const options = {\n");
    out.push_str(&format!("  method: {},\n", js_string(&s.method)));
    out.push_str(&format!("  hostname: {},\n", js_string(&host)));
    if let Some(port) = port {
        out.push_str(&format!("  port: {port},\n"));
    }
    out.push_str(&format!("  path: {},\n", js_string(&path)));
    let headers = if s.body.requires_multipart() {
        s.headers_with_multipart_boundary("----ApicatBoundary")
    } else {
        s.snippet_headers()
    };
    if !headers.is_empty() {
        out.push_str("  headers: {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            out.push_str(&format!(
                "    {}: {}{comma}\n",
                js_string(name),
                js_string(value)
            ));
        }
        out.push_str("  },\n");
    }
    out.push_str("};\n\n");
    out.push_str(&format!(
        "const req = {module}.request(options, function (res) {{\n  const chunks = [];\n\n  res.on('data', function (chunk) {{\n    chunks.push(chunk);\n  }});\n\n  res.on('end', function () {{\n    const body = Buffer.concat(chunks);\n    console.log(body.toString());\n  }});\n}});\n\n"
    ));
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => out.push_str(&format!("req.write({});\n", js_string(text))),
        Body::Form(fields) => out.push_str(&format!(
            "req.write({});\n",
            js_string(&encode_form(fields))
        )),
        Body::Multipart(fields) => {
            out.push_str(&format!(
                "req.write({});\n",
                js_string(&multipart_text(fields, "----ApicatBoundary"))
            ));
        }
        Body::Binary { path, .. } => out.push_str(&format!(
            "req.write(fs.readFileSync({}));\n",
            js_string(path)
        )),
    }
    out.push_str("\nreq.end();\n");
    out
}

fn powershell_restmethod(s: &Snippet) -> String {
    let mut out = String::new();
    let headers = s.snippet_headers();
    if !headers.is_empty() {
        out.push_str("$headers = @{\n");
        for (name, value) in &headers {
            out.push_str(&format!("  {} = {}\n", dq_string(name), dq_string(value)));
        }
        out.push_str("}\n\n");
    }
    let mut call = format!(
        "Invoke-RestMethod -Uri {} -Method {}",
        php_string(&s.url),
        s.method
    );
    if !headers.is_empty() {
        call.push_str(" -Headers $headers");
    }
    match &s.body {
        Body::None => {}
        Body::Text { text, .. } => call.push_str(&format!(" -Body {}", php_string(text))),
        Body::Form(fields) => {
            call.push_str(&format!(" -Body {}", php_string(&encode_form(fields))))
        }
        Body::Multipart(fields) => {
            out.push_str("$MultipartContent = [System.Net.Http.MultipartFormDataContent]::new()\n");
            for field in fields {
                match &field.value {
                    FieldValue::Text(text) => out.push_str(&format!(
                        "$StringContent = [System.Net.Http.StringContent]::new({})\n$MultipartContent.Add($StringContent, {})\n",
                        php_string(text),
                        php_string(&field.name)
                    )),
                    FieldValue::File(path) => out.push_str(&format!(
                        "$FileStream = [System.IO.File]::OpenRead({})\n$FileContent = [System.Net.Http.StreamContent]::new($FileStream)\n$MultipartContent.Add($FileContent, {}, {})\n",
                        php_string(path),
                        php_string(&field.name),
                        php_string(&file_name(path))
                    )),
                }
            }
            out.push('\n');
            call.push_str(" -Body $MultipartContent");
        }
        Body::Binary { path, .. } => {
            out.push_str(&format!(
                "$body = [System.IO.File]::ReadAllBytes({})\n\n",
                php_string(path)
            ));
            call.push_str(" -Body $body");
        }
    }
    out.push_str(&format!("$response = {call}\n\n$response\n"));
    out
}

fn python_python3(s: &Snippet) -> String {
    // The Python snippet uses the standard library's `urllib.request` rather
    // than httpsnippet's `http.client`, as asked for the product.
    let mut out = String::from("import urllib.error\nimport urllib.request\n\n");
    out.push_str(&format!("url = {}\n\n", py_string(&s.url)));
    let headers = if s.body.requires_multipart() {
        s.headers_with_multipart_boundary("----ApicatBoundary")
    } else {
        s.snippet_headers()
    };
    if !headers.is_empty() {
        out.push_str("headers = {\n");
        for (index, (name, value)) in headers.iter().enumerate() {
            let comma = if index + 1 == headers.len() { "" } else { "," };
            out.push_str(&format!(
                "    {}: {}{comma}\n",
                py_string(name),
                py_string(value)
            ));
        }
        out.push_str("}\n\n");
    }
    let data = match &s.body {
        Body::None => None,
        Body::Text { text, .. } => Some(format!("{}.encode(\"utf-8\")", py_string(text))),
        Body::Form(fields) => Some(format!(
            "{}.encode(\"utf-8\")",
            py_string(&encode_form(fields))
        )),
        Body::Multipart(fields) => Some(format!(
            "{}.encode(\"utf-8\")",
            py_string(&multipart_text(fields, "----ApicatBoundary"))
        )),
        Body::Binary { path, .. } => Some(format!("open({}, \"rb\").read()", py_string(path))),
    };
    let mut args = vec!["url".to_string()];
    if let Some(data) = data {
        args.push(format!("data={data}"));
    }
    if !headers.is_empty() {
        args.push("headers=headers".to_string());
    }
    args.push(format!("method={}", py_string(&s.method)));
    out.push_str(&format!(
        "request = urllib.request.Request({})\n\n",
        args.join(", ")
    ));
    out.push_str("try:\n    with urllib.request.urlopen(request) as response:\n        print(response.read().decode(\"utf-8\"))\nexcept urllib.error.URLError as error:\n    print(error)\n");
    out
}

fn content_type_of(s: &Snippet) -> String {
    s.headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| "text/plain".to_string())
}

fn file_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(path)
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyValue, Request};

    fn collection() -> Collection {
        Collection {
            root: std::path::PathBuf::from("/tmp/demo"),
            config: crate::model::CollectionConfig::default(),
            defaults: crate::model::RequestDefaults::default(),
            items: Vec::new(),
            environments: vec![crate::model::Environment {
                name: "Local".to_string(),
                path: std::path::PathBuf::from("/tmp/demo/environments/Local.bru"),
                vars: vec![KeyValue::new("host", "https://httpbin.org")],
                secrets: Vec::new(),
                extra_yml: None,
            }],
        }
    }

    fn request() -> Request {
        let mut request = Request::default();
        request.method = "get".to_string();
        request.url = "{{host}}/get".to_string();
        request.query = vec![KeyValue::new("q", "hello world")];
        request.headers = vec![KeyValue::new("Accept", "application/json")];
        request
    }

    fn snippet(target: Target) -> String {
        generate(
            target,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request(),
            Some("Local"),
            true,
        )
    }

    #[test]
    fn curl_includes_method_url_headers_and_query() {
        let code = snippet(Target::ShellCurl);
        assert!(code.contains("curl --request GET"));
        assert!(code.contains("https://httpbin.org/get?q=hello+world"));
        assert!(code.contains("--header 'Accept: application/json'"));
    }

    #[test]
    fn interpolation_can_be_off() {
        let code = generate(
            Target::ShellCurl,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request(),
            Some("Local"),
            false,
        );
        assert!(code.contains("{{host}}/get"));
    }

    #[test]
    fn a_synced_url_query_is_not_added_twice() {
        let mut request = request();
        request.url = "{{host}}/get?q=hello%20world&page=2".to_string();
        request.query = vec![
            KeyValue::new("q", "hello world"),
            KeyValue::new("page", "2"),
        ];
        let code = generate(
            Target::ShellCurl,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            Some("Local"),
            true,
        );
        assert!(code.contains("https://httpbin.org/get?q=hello+world&page=2"));
        assert!(!code.contains("q=hello%20world"));
        assert_eq!(code.matches("page=").count(), 1);
    }

    #[test]
    fn a_url_query_is_used_when_the_table_is_empty() {
        let mut request = request();
        request.url = "{{host}}/get?q=hello+world".to_string();
        request.query.clear();
        let code = generate(
            Target::ShellCurl,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            Some("Local"),
            true,
        );
        assert!(code.contains("https://httpbin.org/get?q=hello+world"));
        assert_eq!(code.matches("q=").count(), 1);
    }

    #[test]
    fn python_renders_a_form_body() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = vec![KeyValue::new("name", "apicat")];
        let code = generate(
            Target::PythonRequests,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            None,
            true,
        );
        assert!(code.contains("payload = {"));
        assert!(code.contains("\"name\": \"apicat\""));
        assert!(code.contains("requests.request(\"POST\""));
    }

    #[test]
    fn bearer_auth_becomes_a_header() {
        let mut request = request();
        request.auth_mode = AuthMode::Bearer;
        request.auth_fields = vec![KeyValue::new("token", "secret")];
        let code = generate(
            Target::JavaScriptFetch,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            None,
            true,
        );
        assert!(code.contains("'Authorization': 'Bearer secret'"));
    }

    #[test]
    fn curl_uses_user_for_basic_auth() {
        let mut request = request();
        request.auth_mode = AuthMode::Basic;
        request.auth_fields = vec![
            KeyValue::new("username", "alice"),
            KeyValue::new("password", "wonder"),
        ];
        let code = generate(
            Target::ShellCurl,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            None,
            true,
        );
        assert!(code.contains("--user 'alice:wonder'"));
    }

    #[test]
    fn multipart_files_become_curl_forms() {
        let mut request = request();
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![
            KeyValue::new("name", "apicat"),
            KeyValue::new("avatar", "@file(/tmp/avatar.png) @contentType(image/png)"),
        ];
        let code = generate(
            Target::ShellCurl,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            None,
            true,
        );
        assert!(code.contains("--form 'name=apicat'"));
        assert!(code.contains("--form 'avatar=@/tmp/avatar.png'"));
    }

    #[test]
    fn raw_http_has_a_request_line_and_host() {
        let code = snippet(Target::HttpRaw);
        assert!(code.starts_with("GET /get?q=hello+world HTTP/1.1"));
        assert!(code.contains("Host: httpbin.org"));
    }

    #[test]
    fn every_target_renders_a_json_request() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::Json;
        request.body_text = "{\"name\":\"apicat\"}".to_string();
        request.auth_mode = AuthMode::Bearer;
        request.auth_fields = vec![KeyValue::new("token", "secret")];
        for target in Target::ALL {
            let code = generate(
                target,
                &collection(),
                Path::new("/tmp/demo.bru"),
                &request,
                Some("Local"),
                true,
            );
            assert!(
                code.contains("httpbin.org") || code.contains("Host: httpbin.org"),
                "{} rendered no URL:\n{code}",
                target.label()
            );
        }
    }

    #[test]
    fn every_target_renders_a_multipart_request() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![
            KeyValue::new("name", "apicat"),
            KeyValue::new("avatar", "@file(/tmp/avatar.png) @contentType(image/png)"),
        ];
        for target in Target::ALL {
            let code = generate(
                target,
                &collection(),
                Path::new("/tmp/demo.bru"),
                &request,
                None,
                true,
            );
            assert!(
                code.contains("/tmp/avatar.png"),
                "{} lost the file field:\n{code}",
                target.label()
            );
        }
    }

    #[test]
    fn http_raw_puts_the_multipart_type_in_the_header_block() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![KeyValue::new("name", "apicat")];
        let code = generate(
            Target::HttpRaw,
            &collection(),
            Path::new("/tmp/demo.bru"),
            &request,
            None,
            true,
        );
        let (head, body) = code
            .split_once("\n\n")
            .unwrap_or_else(|| panic!("no header/body separator:\n{code}"));
        assert!(
            head.contains("Content-Type: multipart/form-data; boundary=----ApicatBoundary"),
            "the multipart type is missing from the headers:\n{code}"
        );
        assert!(
            !body.contains("Content-Type"),
            "the multipart type leaked into the body:\n{code}"
        );
        assert!(
            body.starts_with("------ApicatBoundary\n"),
            "the body does not start with the first part:\n{code}"
        );
    }

    #[test]
    fn every_target_renders_a_form_request() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = vec![KeyValue::new("name", "apicat")];
        for target in Target::ALL {
            let code = generate(
                target,
                &collection(),
                Path::new("/tmp/demo.bru"),
                &request,
                None,
                true,
            );
            assert!(
                code.contains("name") && code.contains("apicat"),
                "{} lost the form body:\n{code}",
                target.label()
            );
        }
    }

    #[test]
    fn every_target_renders_a_binary_body() {
        let mut request = request();
        request.method = "POST".to_string();
        request.body_kind = BodyKind::File;
        request.body_form = vec![KeyValue::new("file", "@/tmp/payload.bin")];
        for target in Target::ALL {
            let code = generate(
                target,
                &collection(),
                Path::new("/tmp/demo.bru"),
                &request,
                None,
                true,
            );
            assert!(
                code.contains("/tmp/payload.bin"),
                "{} lost the file body:\n{code}",
                target.label()
            );
        }
    }

    #[test]
    fn the_dialog_lists_httpsnippet_targets() {
        assert_eq!(Target::ALL.len(), 20);
        let mut labels: Vec<&str> = Target::ALL.iter().map(|target| target.label()).collect();
        assert_eq!(labels[0], "Shell-curl");
        labels.sort_unstable();
        labels.dedup();
        assert_eq!(labels.len(), Target::ALL.len(), "labels must be unique");
    }
}
