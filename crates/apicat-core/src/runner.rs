//! Builds and runs requests with inheritance, variables, scripts, assertions and tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};

use crate::assertion::Operator;
use crate::auth;
use crate::body::{file_row, FormContent, FormValue};
use crate::collection::{all_requests, load_collection, requests_in};
use crate::http::{
    self, AuthExecution, HttpOptions, HttpResponse, MultipartPart, PreparedBody, PreparedRequest,
};
use crate::model::{AuthMode, BodyKind, Collection, Item, KeyValue, Request};
use crate::script::{self, ScriptBody, ScriptFormPart, ScriptRequest, ScriptResponse, TestResult};
use crate::sse::SseEvent;
use crate::vars::{self, Vars};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("path does not exist: {0}")]
    PathNotFound(String),
    #[error("environment not found: {0}")]
    EnvironmentNotFound(String),
    #[error("not inside an APICat collection: {0}")]
    NotACollection(String),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

#[derive(Clone)]
pub struct RunOptions {
    pub environment: Option<String>,
    pub env_overrides: Vec<(String, String)>,
    pub bail: bool,
    pub delay_ms: u64,
    pub tests_only: bool,
    pub insecure: bool,
    /// Verify HTTPS certificates against the system store for requests that
    /// set no `verifyTls` of their own. The desktop app fills this from the
    /// global preference; off, intranet self-signed certificates are
    /// accepted, as they always have been.
    pub verify_tls: bool,
    pub timeout_ms: Option<u64>,
    pub follow_redirects: Option<bool>,
    /// Walk into subfolders. The CLI sets this for -r and for runs without an explicit path.
    pub recursive: bool,
    /// How many times the whole target list runs. The runner's iteration count.
    pub iterations: u32,
    /// A CSV or JSON file of data rows; each row becomes variables for one
    /// iteration, so a data file of N rows runs the target N times.
    pub data_file: Option<PathBuf>,
    /// Session runtime variables the run starts with. The desktop app keeps
    /// the variables sidebar's runtime edits here between sends.
    pub runtime_vars: Vec<(String, String)>,
    /// Values for the request's `{{?name}}` prompt variables, keyed with the
    /// `?` prefix as the official app keys them. The desktop app collects
    /// them in a dialog before sending.
    pub prompt_vars: Vec<(String, String)>,
    /// Tag filters of the official runner: a non-empty include list needs at
    /// least one match on the request's effective tags; any exclude match
    /// drops the request.
    pub include_tags: Vec<String>,
    pub exclude_tags: Vec<String>,
    /// Receives server-sent events while a streaming response is consumed.
    pub on_event: Option<crate::sse::EventSink>,
    /// Set to true to ask the running request to abort itself.
    pub cancel: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for RunOptions {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RunOptions")
            .field("environment", &self.environment)
            .field("recursive", &self.recursive)
            .finish_non_exhaustive()
    }
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            environment: None,
            env_overrides: Vec::new(),
            bail: false,
            delay_ms: 0,
            tests_only: false,
            insecure: false,
            verify_tls: false,
            timeout_ms: None,
            follow_redirects: None,
            recursive: true,
            iterations: 1,
            data_file: None,
            runtime_vars: Vec::new(),
            prompt_vars: Vec::new(),
            include_tags: Vec::new(),
            exclude_tags: Vec::new(),
            on_event: None,
            cancel: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub name: String,
    pub expected: String,
    pub actual: String,
    pub passed: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RequestRun {
    pub name: String,
    pub path: PathBuf,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    pub status_text: String,
    pub success: bool,
    pub skipped: bool,
    pub error: Option<String>,
    pub duration_ms: u128,
    pub response_size: usize,
    pub assertions: Vec<CheckResult>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
    pub response: Option<HttpResponse>,
    pub sent_headers: Vec<(String, String)>,
    pub sent_body: String,
    /// Server-sent events received while the response was streamed.
    pub events: Vec<SseEvent>,
    /// The runtime variables (`bru.setVar`) after the run finished.
    pub runtime_vars: Vec<(String, String)>,
    /// The 1-based run number: which pass over the target this result is
    /// from, when the batch iterates or a data file drives the run.
    pub iteration: u32,
}

impl RequestRun {
    pub fn assertion_failures(&self) -> usize {
        self.assertions.iter().filter(|a| !a.passed).count()
    }

    pub fn test_failures(&self) -> usize {
        self.tests.iter().filter(|t| !t.passed).count()
    }
}

#[derive(Debug, Clone)]
pub struct RunSummary {
    pub collection: String,
    pub environment: Option<String>,
    pub runs: Vec<RequestRun>,
    pub duration_ms: u128,
    /// True when the user cancelled the batch; requests that never started
    /// are listed as skipped.
    pub cancelled: bool,
}

impl RunSummary {
    pub fn passed(&self) -> usize {
        self.runs.iter().filter(|r| r.success && !r.skipped).count()
    }

    pub fn failed(&self) -> usize {
        self.runs
            .iter()
            .filter(|r| !r.success && !r.skipped)
            .count()
    }

    pub fn skipped(&self) -> usize {
        self.runs.iter().filter(|r| r.skipped).count()
    }

    pub fn success(&self) -> bool {
        self.failed() == 0
    }
}

/// Runs a collection, folder or single request file.
/// True when the user asked a running batch to stop.
fn batch_cancelled(options: &RunOptions) -> bool {
    options
        .cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// The runtime variables a run starts with: the desktop app's session
/// runtime, kept alive between sends by the variables sidebar.
fn seeded_runtime(options: &RunOptions) -> Vars {
    let mut runtime = Vars::new();
    for (key, value) in &options.runtime_vars {
        runtime.insert(key.clone(), value.clone());
    }
    runtime
}

/// The request's effective tags: its own plus every folder above it, root
/// first, as the official runner resolves them.
pub fn effective_tags(collection: &Collection, item: &Item, request: &Request) -> Vec<String> {
    let mut tags = Vec::new();
    let push = |tag: &String, tags: &mut Vec<String>| {
        if !tag.trim().is_empty() && !tags.contains(tag) {
            tags.push(tag.clone());
        }
    };
    for defaults in collection.defaults_for(&item.path) {
        for tag in &defaults.tags {
            push(tag, &mut tags);
        }
    }
    for tag in &request.tags {
        push(tag, &mut tags);
    }
    tags
}

/// The official include/exclude semantics: a non-empty include list needs at
/// least one match, and any exclude match drops the request.
pub fn tags_allowed(tags: &[String], include: &[String], exclude: &[String]) -> bool {
    if !include.is_empty() && !include.iter().any(|tag| tags.contains(tag)) {
        return false;
    }
    if exclude.iter().any(|tag| tags.contains(tag)) {
        return false;
    }
    true
}

/// A placeholder for a request that was never started because the batch was
/// cancelled before it got a turn.
fn cancelled_run(item: &Item, request: &Request, iteration: u32) -> RequestRun {
    RequestRun {
        name: request.name.clone(),
        path: item.path.clone(),
        method: request.method.clone(),
        url: String::new(),
        status: None,
        status_text: String::new(),
        success: false,
        skipped: true,
        error: Some("cancelled before start".to_string()),
        duration_ms: 0,
        response_size: 0,
        assertions: Vec::new(),
        tests: Vec::new(),
        logs: Vec::new(),
        response: None,
        sent_headers: Vec::new(),
        sent_body: String::new(),
        events: Vec::new(),
        runtime_vars: Vec::new(),
        iteration,
    }
}

/// A placeholder for a request that asks for `{{?prompt}}` variables: the
/// batch cannot stop and ask, so it is skipped with a note, as the official
/// runner does.
fn prompt_skipped_run(request: &Request, path: &Path, iteration: u32) -> RequestRun {
    RequestRun {
        name: request.name.clone(),
        path: path.to_path_buf(),
        method: request.method.clone(),
        url: String::new(),
        status: None,
        status_text: String::new(),
        success: false,
        skipped: true,
        error: Some(
            "Requests with {{?prompt}} variables are skipped in a collection run".to_string(),
        ),
        duration_ms: 0,
        response_size: 0,
        assertions: Vec::new(),
        tests: Vec::new(),
        logs: Vec::new(),
        response: None,
        sent_headers: Vec::new(),
        sent_body: String::new(),
        events: Vec::new(),
        runtime_vars: Vec::new(),
        iteration,
    }
}

/// A placeholder for a WebSocket request in a collection run: a batch has no
/// interactive socket to talk over, so it is skipped with a note, as the
/// official runner does.
fn websocket_skipped_run(request: &Request, path: &Path, iteration: u32) -> RequestRun {
    RequestRun {
        name: request.name.clone(),
        path: path.to_path_buf(),
        method: request.method.clone(),
        url: request.url.clone(),
        status: None,
        status_text: String::new(),
        success: false,
        skipped: true,
        error: Some("WebSocket requests are sent from the request pane".to_string()),
        duration_ms: 0,
        response_size: 0,
        assertions: Vec::new(),
        tests: Vec::new(),
        logs: Vec::new(),
        response: None,
        sent_headers: Vec::new(),
        sent_body: String::new(),
        events: Vec::new(),
        runtime_vars: Vec::new(),
        iteration,
    }
}

/// One data row of a data-driven run: variable name and value pairs.
pub type DataRow = Vec<(String, String)>;

/// Reads the rows of a data-driven run file. A `.json` file holds an array of
/// objects; any other file is parsed as CSV with a header row. Returns an
/// empty list when the file has no rows.
pub fn load_data_rows(path: &Path) -> Result<Vec<DataRow>, RunError> {
    let text = std::fs::read_to_string(path).map_err(|error| RunError::Other(error.into()))?;
    // Excel's "CSV UTF-8" starts with a BOM; strip it so the first column
    // name survives.
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&text);
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
    {
        let value: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| RunError::Other(error.into()))?;
        let rows = value.as_array().ok_or_else(|| {
            RunError::Other(anyhow::anyhow!(
                "the data file must hold an array of objects"
            ))
        })?;
        Ok(rows
            .iter()
            .map(|row| {
                row.as_object()
                    .map(|object| {
                        object
                            .iter()
                            .map(|(key, value)| {
                                let value = match value {
                                    serde_json::Value::String(text) => text.clone(),
                                    other => other.to_string(),
                                };
                                (key.clone(), value)
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .collect())
    } else {
        Ok(parse_csv_rows(&text)
            .map_err(|error| RunError::Other(anyhow::anyhow!("{error}")))?
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|(key, value)| (key.to_string(), value.to_string()))
                    .collect()
            })
            .collect())
    }
}

/// Splits CSV text into rows of field values: the first row is the header.
/// Quoted fields may hold commas, escaped quotes (`""`, peeked ahead like
/// RFC 4180) and newlines; blank lines are skipped.
fn parse_csv_rows(text: &str) -> Result<Vec<Vec<(String, String)>>, String> {
    // A BOM would otherwise ride into the first column name.
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let mut fields: Vec<Vec<String>> = Vec::new();
    let mut field = String::new();
    let mut row: Vec<String> = Vec::new();
    let mut quoted = false;
    let mut at_field_start = true;
    let mut chars = text.chars().peekable();
    while let Some(character) = chars.next() {
        if quoted {
            if character == '"' {
                // Peek: a doubled quote is a literal quote inside the field;
                // a lone one closes it.
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(character);
            }
        } else {
            match character {
                '"' if at_field_start => quoted = true,
                ',' => {
                    row.push(std::mem::take(&mut field));
                    at_field_start = true;
                }
                '\r' => {}
                '\n' => {
                    // A row of all-empty values is a blank line; the row
                    // buffer is drained either way so the next line starts
                    // clean.
                    row.push(std::mem::take(&mut field));
                    let finished = std::mem::take(&mut row);
                    if finished.iter().any(|value| !value.is_empty()) {
                        fields.push(finished);
                    }
                    at_field_start = true;
                }
                other => {
                    field.push(other);
                    at_field_start = false;
                }
            }
        }
    }
    if quoted {
        return Err("unterminated quoted field in the CSV data file".to_string());
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(std::mem::take(&mut field));
        fields.push(std::mem::take(&mut row));
    }
    let mut rows = fields.into_iter();
    let Some(header) = rows.next() else {
        return Ok(Vec::new());
    };
    Ok(rows
        .map(|values| {
            header
                .iter()
                .enumerate()
                .filter(|(index, name)| !name.trim().is_empty() && *index < values.len())
                .map(|(index, name)| (name.trim().to_string(), values[index].clone()))
                .collect()
        })
        .collect())
}

pub fn run_path(path: &Path, options: &RunOptions) -> Result<RunSummary, RunError> {
    if !path.exists() {
        return Err(RunError::PathNotFound(path.display().to_string()));
    }
    let collection = load_collection(path).map_err(RunError::Other)?;
    if let Some(env) = &options.environment {
        if collection.environment(env).is_none() {
            return Err(RunError::EnvironmentNotFound(env.clone()));
        }
    }
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let root = std::fs::canonicalize(&collection.root).unwrap_or_else(|_| collection.root.clone());
    let targets: Vec<&Item> = if target == root {
        if options.recursive {
            all_requests(&collection)
        } else {
            collection
                .items
                .iter()
                .filter(|item| !item.is_folder())
                .collect()
        }
    } else if target.is_dir() {
        let mut found: Vec<&Item> = Vec::new();
        for item in &collection.items {
            let item_path = std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
            if item_path == target {
                if options.recursive {
                    found.extend(requests_in(item));
                } else if item.is_folder() {
                    found.extend(item.children.iter().filter(|child| !child.is_folder()));
                } else {
                    found.push(item);
                }
            }
        }
        if found.is_empty() {
            found = all_requests(&collection)
                .into_iter()
                .filter(|item| {
                    let item_path =
                        std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
                    if options.recursive {
                        item_path.starts_with(&target)
                    } else {
                        item_path.parent() == Some(target.as_path())
                    }
                })
                .collect();
        }
        found
    } else {
        all_requests(&collection)
            .into_iter()
            .filter(|item| {
                let item_path =
                    std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
                item_path == target
            })
            .collect()
    };
    if targets.is_empty() && path.is_file() {
        // A single .bru outside a collection still runs.
        let text = std::fs::read_to_string(path).map_err(|error| RunError::Other(error.into()))?;
        let request = crate::bru::parse_request(&text);
        let data_rows = match &options.data_file {
            Some(file) => load_data_rows(file)?,
            None => Vec::new(),
        };
        let iterations = options.iterations.max(1) as usize;
        let row_count = data_rows.len().max(1);
        let mut runtime = seeded_runtime(options);
        let mut runs = Vec::new();
        for pass in 0..iterations {
            for row_index in 0..row_count {
                if batch_cancelled(options) {
                    break;
                }
                if !vars::prompt_variables_of_request(&request).is_empty() {
                    runs.push(prompt_skipped_run(
                        &request,
                        path,
                        (pass * row_count + row_index + 1) as u32,
                    ));
                    continue;
                }
                let data = data_rows.get(row_index).cloned().unwrap_or_default();
                let run = execute_request(
                    &collection,
                    path,
                    &request,
                    options.environment.as_deref(),
                    &options.env_overrides,
                    options,
                    &mut runtime,
                    &data,
                    (pass * row_count + row_index + 1) as u32,
                );
                runs.push(run);
            }
        }
        return Ok(RunSummary {
            collection: collection.name().to_string(),
            environment: options.environment.clone(),
            runs,
            duration_ms: 0,
            cancelled: false,
        });
    }

    let data_rows = match &options.data_file {
        Some(file) => load_data_rows(file)?,
        None => Vec::new(),
    };
    let iterations = options.iterations.max(1) as usize;
    let row_count = data_rows.len().max(1);
    let started = Instant::now();
    let mut runtime = seeded_runtime(options);
    let mut runs = Vec::new();
    let mut first = true;
    let mut passed_runs = 0u32;
    'passes: for _pass in 0..iterations {
        for row_index in 0..row_count {
            let data = data_rows.get(row_index).cloned().unwrap_or_default();
            passed_runs += 1;
            for item in &targets {
                let Some(request) = &item.request else {
                    continue;
                };
                // Requests outside the tag filters are not part of the run at
                // all, as in the official runner.
                if !tags_allowed(
                    &effective_tags(&collection, item, request),
                    &options.include_tags,
                    &options.exclude_tags,
                ) {
                    continue;
                }
                // A cancel ends the whole batch: the remaining iterations and
                // data rows are not listed as placeholders.
                if batch_cancelled(options) {
                    runs.push(cancelled_run(item, request, passed_runs));
                    break 'passes;
                }
                // A batch cannot stop to ask for {{?prompt}} values, so the
                // request is skipped with a note.
                if !vars::prompt_variables_of_request(request).is_empty() {
                    runs.push(prompt_skipped_run(request, &item.path, passed_runs));
                    continue;
                }
                // A WebSocket request has no runnable HTTP exchange; the
                // desktop app sends those from its request pane.
                if request.is_websocket() {
                    runs.push(websocket_skipped_run(request, &item.path, passed_runs));
                    continue;
                }
                if options.tests_only && !has_executable_tests(&collection, item, request) {
                    continue;
                }
                if !first && options.delay_ms > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(options.delay_ms));
                }
                first = false;
                let run = execute_request(
                    &collection,
                    &item.path,
                    request,
                    options.environment.as_deref(),
                    &options.env_overrides,
                    options,
                    &mut runtime,
                    &data,
                    passed_runs,
                );
                let stop = options.bail && !run.success;
                runs.push(run);
                if stop {
                    break 'passes;
                }
            }
        }
    }
    Ok(RunSummary {
        collection: collection.name().to_string(),
        environment: options.environment.clone(),
        runs,
        duration_ms: started.elapsed().as_millis(),
        cancelled: batch_cancelled(options),
    })
}

/// Runs one in-memory request, used by the desktop app for its Send button.
pub fn run_single(
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    overrides: &[(String, String)],
    options: &RunOptions,
) -> RequestRun {
    // A WebSocket request is a live session, not a request/response pair;
    // the desktop app opens it from the request pane instead.
    if request.is_websocket() {
        return websocket_skipped_run(request, path, 0);
    }
    let mut runtime = seeded_runtime(options);
    execute_request(
        collection,
        path,
        request,
        environment,
        overrides,
        options,
        &mut runtime,
        &[],
        0,
    )
}

/// The effective HTTP options for one request, shared by the runner and the
/// desktop app.
pub fn http_options_for(
    collection: &Collection,
    request: &Request,
    options: &RunOptions,
) -> HttpOptions {
    HttpOptions {
        timeout_ms: request.timeout_ms.or(options.timeout_ms).unwrap_or(30_000),
        follow_redirects: request
            .follow_redirects
            .or(options.follow_redirects)
            .unwrap_or(true),
        // A request that sets its own verifyTls wins; otherwise the global
        // preference decides, off by default for intranet self-signed
        // certificates.
        verify_tls: request.verify_tls.unwrap_or(options.verify_tls),
        insecure: options.insecure,
        proxy: collection.config.proxy.clone(),
        client_certificates: collection.config.client_certificates.clone(),
        collection_root: Some(collection.root.clone()),
        http_version: collection
            .config
            .http
            .as_ref()
            .and_then(|http| http.version.clone()),
        cancel: options.cancel.clone(),
        ..HttpOptions::default()
    }
}

/// The variables a WebSocket request resolves against: collection, folder,
/// environment, global and runtime variables, plus the prompt answers.
fn websocket_vars(
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    overrides: &[(String, String)],
    options: &RunOptions,
) -> Vars {
    let env = environment.and_then(|name| collection.environment(name));
    let globals = crate::globals::active_global();
    let chain = collection.defaults_for(path);
    let mut runtime = seeded_runtime(options);
    build_vars(
        collection,
        &chain,
        request,
        env,
        globals.as_ref(),
        overrides,
        &[],
        &options.prompt_vars,
        &mut runtime,
    )
}

/// The handshake a WebSocket request sends: its URL and headers after the
/// variables, auth and query parameters are applied. The preparation runs
/// through the same path as an HTTP request, so both kinds resolve
/// identically.
pub fn prepare_websocket(
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    overrides: &[(String, String)],
    options: &RunOptions,
) -> anyhow::Result<crate::ws::WsConnectOptions> {
    let vars = websocket_vars(collection, path, request, environment, overrides, options);
    let chain = collection.defaults_for(path);
    let script_req = ScriptRequest {
        method: String::new(),
        url: String::new(),
        headers: Vec::new(),
        body: crate::script::ScriptBody::Text(String::new()),
        body_set: false,
    };
    let prepared = prepare_request(request, &chain, collection, &vars, &script_req, options)?;
    // An unresolved variable would only fail later, inside the HTTP layer,
    // with a message about URI characters; name the actual problem instead.
    if prepared.url.contains("{{") {
        anyhow::bail!(
            "the URL still has unresolved variables: {} (check the active environment)",
            prepared.url
        );
    }
    Ok(crate::ws::WsConnectOptions {
        url: prepared.url,
        headers: prepared.headers,
        keep_alive_ms: request.keep_alive_ms.unwrap_or(0),
        timeout_ms: request.timeout_ms,
        verify_tls: request.verify_tls.unwrap_or(options.verify_tls),
    })
}

/// Interpolates one saved WebSocket message with the request's variables, at
/// send time, as the official app does before queueing a message.
pub fn interpolate_websocket_message(
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    overrides: &[(String, String)],
    options: &RunOptions,
    content: &str,
) -> String {
    let vars = websocket_vars(collection, path, request, environment, overrides, options);
    vars::interpolate(content, &vars)
}

fn execute_request(
    collection: &Collection,
    path: &Path,
    request: &Request,
    environment: Option<&str>,
    overrides: &[(String, String)],
    options: &RunOptions,
    runtime: &mut Vars,
    data: &[(String, String)],
    iteration: u32,
) -> RequestRun {
    let mut run = RequestRun {
        name: request.name.clone(),
        path: path.to_path_buf(),
        method: request.method.clone(),
        url: String::new(),
        status: None,
        status_text: String::new(),
        success: false,
        skipped: false,
        error: None,
        duration_ms: 0,
        response_size: 0,
        assertions: Vec::new(),
        tests: Vec::new(),
        logs: Vec::new(),
        response: None,
        sent_headers: Vec::new(),
        sent_body: String::new(),
        events: Vec::new(),
        runtime_vars: Vec::new(),
        iteration,
    };
    let env = environment.and_then(|name| collection.environment(name));
    let globals = crate::globals::active_global();
    let chain = collection.defaults_for(path);
    let mut vars = build_vars(
        collection,
        &chain,
        request,
        env,
        globals.as_ref(),
        overrides,
        data,
        &options.prompt_vars,
        runtime,
    );
    // Scripts read and write the active global environment through the
    // `bru.getGlobalEnvVar` family; writes land back in the store.
    let mut script_globals = script::ScriptGlobals {
        name: globals.as_ref().map(|env| env.name.clone()),
        vars: globals
            .as_ref()
            .map(|env| {
                env.vars
                    .iter()
                    .filter(|row| row.enabled && !row.key.is_empty())
                    .map(|row| (row.key.clone(), row.value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
    };

    // Pre-request scripts run against an interpolated view of the request, and can change it.
    let mut script_req = ScriptRequest {
        method: request.method.clone(),
        url: vars::interpolate(&request.url, &vars),
        headers: effective_headers(collection, &chain, request, &vars),
        body: script_body(request, &vars),
        body_set: false,
    };
    let pre_script = inherited_scripts(collection, &chain, |d| &d.script_pre, &request.script_pre);
    for source in &pre_script {
        match script::run(
            source,
            &script_req,
            None,
            &vars,
            &script_globals,
            &cwd(path),
        ) {
            Ok(outcome) => {
                apply_global_updates(&mut script_globals, &outcome);
                run.logs.extend(outcome.logs);
                run.logs
                    .extend(outcome.errors.iter().map(|e| format!("script error: {e}")));
                for (key, value) in &outcome.vars {
                    vars.insert(key.clone(), value.clone());
                    runtime.insert(key.clone(), value);
                }
                for key in &outcome.remove_vars {
                    vars.remove(key);
                    runtime.remove(key);
                }
                if let Some(updated) = outcome.request {
                    script_req = updated;
                }
                if outcome.stop {
                    run.skipped = true;
                    run.success = true;
                    return run;
                }
            }
            Err(error) => {
                run.logs.push(format!("script error: {error}"));
            }
        }
    }

    let prepared = match prepare_request(request, &chain, collection, &vars, &script_req, options) {
        Ok(prepared) => prepared,
        Err(error) => {
            run.error = Some(format!("building request: {error}"));
            return run;
        }
    };
    run.method = prepared.method.clone();
    run.url = prepared.url.clone();
    run.sent_headers = prepared.headers.clone();
    run.sent_body = prepared.body.body_text();
    let http_options = http_options_for(collection, request, options);
    let mut response =
        match http::send_with_events(&prepared, &http_options, options.on_event.as_deref()) {
            Ok(response) => response,
            Err(error) => {
                run.error = Some(format!("request failed: {error}"));
                return run;
            }
        };
    run.status = Some(response.status);
    run.status_text = response.status_text.clone();
    run.duration_ms = response.duration_ms;
    run.response_size = response.body.len();
    run.url = response.final_url.clone();

    let parsed_json = serde_json::from_slice::<serde_json::Value>(&response.body).ok();
    let script_response = ScriptResponse {
        status: response.status,
        status_text: response.status_text.clone(),
        headers: response.headers.clone(),
        body: parsed_json.clone().unwrap_or(serde_json::Value::Null),
        body_text: response.text.clone(),
        response_time_ms: response.duration_ms,
        size: response.body.len(),
    };
    let mut script_req_final = ScriptRequest {
        method: prepared.method.clone(),
        url: prepared.url.clone(),
        headers: prepared.headers.clone(),
        body: ScriptBody::Text(prepared.body.body_text()),
        body_set: false,
    };
    let post_scripts =
        inherited_scripts(collection, &chain, |d| &d.script_post, &request.script_post);
    for source in &post_scripts {
        match script::run(
            source,
            &script_req_final,
            Some(&script_response),
            &vars,
            &script_globals,
            &cwd(path),
        ) {
            Ok(outcome) => {
                apply_script_outcome(
                    &mut vars,
                    runtime,
                    &mut run,
                    &mut script_req_final,
                    &mut script_globals,
                    outcome,
                );
            }
            Err(error) => run.logs.push(format!("script error: {error}")),
        }
    }

    // Variables captured from the response, such as token: $res.body.token.
    for row in inherited_vars(collection, &chain, |d| &d.vars_post, &request.vars_post) {
        if !row.enabled || row.key.is_empty() {
            continue;
        }
        let value = resolve_value_expression(&row.value, &response, parsed_json.as_ref(), &vars);
        match value {
            Some(value) => {
                vars.insert(row.key.clone(), value.clone());
                runtime.insert(row.key.clone(), value);
            }
            None => run.logs.push(format!(
                "could not resolve variable {} from {}",
                row.key, row.value
            )),
        }
    }

    // Assertions run after the post-response scripts and captured variables,
    // so `{{token}}` set by a script is visible, and before the tests — the
    // official order.
    run.assertions = evaluate_assertions(
        collection,
        &chain,
        request,
        &response,
        parsed_json.as_ref(),
        &vars,
    );

    let tests = inherited_scripts(collection, &chain, |d| &d.tests, &request.tests);
    for source in &tests {
        match script::run(
            source,
            &script_req_final,
            Some(&script_response),
            &vars,
            &script_globals,
            &cwd(path),
        ) {
            Ok(outcome) => {
                run.tests.extend(outcome.tests.clone());
                for test in &outcome.tests {
                    if !test.passed {
                        run.logs.push(format!(
                            "test failed: {} {}",
                            test.name,
                            test.error.clone().unwrap_or_default()
                        ));
                    }
                }
                apply_script_outcome(
                    &mut vars,
                    runtime,
                    &mut run,
                    &mut script_req_final,
                    &mut script_globals,
                    outcome,
                );
            }
            Err(error) => run.logs.push(format!("tests error: {error}")),
        }
    }

    run.success = run.assertion_failures() == 0
        && run.test_failures() == 0
        && run.error.is_none()
        && run
            .logs
            .iter()
            .all(|l| !l.starts_with("script error") && !l.starts_with("tests error"));
    // The variables sidebar shows these until the next run replaces them.
    run.runtime_vars = runtime
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    // Move the events out instead of keeping a second copy on the response.
    run.events = std::mem::take(&mut response.events);
    run.response = Some(response);
    run
}

fn apply_script_outcome(
    vars: &mut Vars,
    runtime: &mut Vars,
    run: &mut RequestRun,
    script_req: &mut ScriptRequest,
    script_globals: &mut script::ScriptGlobals,
    outcome: script::ScriptOutcome,
) {
    apply_global_updates(script_globals, &outcome);
    run.logs.extend(outcome.logs);
    for error in &outcome.errors {
        run.logs.push(format!("script error: {error}"));
    }
    for (key, value) in &outcome.vars {
        vars.insert(key.clone(), value.clone());
        runtime.insert(key.clone(), value);
    }
    for key in &outcome.remove_vars {
        if let Some(name) = key.strip_prefix("env:") {
            vars.remove(name);
            runtime.remove(name);
        } else {
            vars.remove(key);
            runtime.remove(key);
        }
    }
    if let Some(updated) = outcome.request {
        *script_req = updated;
    }
    if outcome.stop {
        run.skipped = true;
    }
}

/// Applies a script's `bru.setGlobalEnvVar` / `deleteGlobalEnvVar` writes to
/// the script's view and persists them in the shared global-environment
/// store, as the official app saves script global-environment changes.
fn apply_global_updates(
    script_globals: &mut script::ScriptGlobals,
    outcome: &script::ScriptOutcome,
) {
    if outcome.global_env_vars.is_empty() && outcome.global_env_remove.is_empty() {
        return;
    }
    for (key, value) in &outcome.global_env_vars {
        script_globals.vars.insert(key.clone(), value.clone());
    }
    for key in &outcome.global_env_remove {
        script_globals.vars.remove(key);
    }
    let _ = crate::globals::apply_updates(&outcome.global_env_vars, &outcome.global_env_remove);
}

fn has_executable_tests(collection: &Collection, item: &Item, request: &Request) -> bool {
    fn checks(script: &str) -> bool {
        script.contains("test(") || script.contains("expect(")
    }
    if !request.tests.trim().is_empty() && checks(&request.tests) {
        return true;
    }
    if !request.script_pre.trim().is_empty() && checks(&request.script_pre) {
        return true;
    }
    if !request.script_post.trim().is_empty() && checks(&request.script_post) {
        return true;
    }
    if request.asserts.iter().any(|row| row.enabled) {
        return true;
    }
    let mut defaults = vec![&collection.defaults];
    defaults.extend(collection.defaults_for(&item.path));
    defaults.into_iter().any(|d| {
        (!d.tests.trim().is_empty() && checks(&d.tests))
            || (!d.script_pre.trim().is_empty() && checks(&d.script_pre))
            || (!d.script_post.trim().is_empty() && checks(&d.script_post))
            || d.asserts.iter().any(|row| row.enabled)
    })
}

fn cwd(path: &Path) -> String {
    path.parent()
        .unwrap_or_else(|| Path::new("."))
        .display()
        .to_string()
}

/// The variable scopes merged into one map for a request, later inserts
/// winning, matching the official precedence: global environment < collection
/// < environment < folder < data row < request < override < runtime < prompt.
pub(crate) fn build_vars(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
    env: Option<&crate::model::Environment>,
    globals: Option<&crate::model::Environment>,
    overrides: &[(String, String)],
    data: &[(String, String)],
    prompt: &[(String, String)],
    runtime: &Vars,
) -> Vars {
    let mut vars = Vars::new();
    if let Some(globals) = globals {
        vars.merge_kv(&globals.vars);
    }
    vars.merge_kv(&collection.defaults.vars_pre);
    if let Some(env) = env {
        vars.merge_kv(&env.vars);
    }
    for defaults in chain {
        vars.merge_kv(&defaults.vars_pre);
    }
    // A data-driven run's row beats the environment but loses to the
    // request's own vars and the run overrides.
    for (key, value) in data {
        vars.insert(key.clone(), value.clone());
    }
    vars.merge_kv(&request.vars_pre);
    for (key, value) in overrides {
        vars.insert(key.clone(), value.clone());
    }
    for (key, value) in runtime.iter() {
        vars.insert(key.clone(), value.clone());
    }
    // Prompt variables answer to nobody: the user typed them this send.
    for (key, value) in prompt {
        vars.insert(key.clone(), value.clone());
    }
    // Resolve variables that refer to other variables, deepest first. Only
    // values that still hold a placeholder are touched, and two passes are
    // enough because interpolate resolves nested references recursively.
    for _ in 0..2 {
        let keys: Vec<String> = vars
            .iter()
            .filter(|(_, value)| value.contains("{{"))
            .map(|(key, _)| key.clone())
            .collect();
        if keys.is_empty() {
            break;
        }
        let updates: Vec<(String, String)> = keys
            .into_iter()
            .filter_map(|key| {
                let value = vars.get(&key)?.to_string();
                let resolved = vars::interpolate(&value, &vars);
                (resolved != value).then_some((key, resolved))
            })
            .collect();
        if updates.is_empty() {
            break;
        }
        for (key, value) in updates {
            vars.insert(key, value);
        }
    }
    vars
}

fn inherited_scripts<'a>(
    collection: &'a Collection,
    chain: &'a [&crate::model::RequestDefaults],
    pick: impl Fn(&'a crate::model::RequestDefaults) -> &'a String,
    request_script: &'a str,
) -> Vec<&'a str> {
    let mut scripts = Vec::new();
    let root = pick(&collection.defaults);
    if !root.trim().is_empty() {
        scripts.push(root.as_str());
    }
    for defaults in chain {
        let script = pick(defaults);
        if !script.trim().is_empty() {
            scripts.push(script.as_str());
        }
    }
    if !request_script.trim().is_empty() {
        scripts.push(request_script);
    }
    scripts
}

fn inherited_vars<'a>(
    collection: &'a Collection,
    chain: &'a [&crate::model::RequestDefaults],
    pick: impl Fn(&'a crate::model::RequestDefaults) -> &'a Vec<KeyValue>,
    request_rows: &'a [KeyValue],
) -> Vec<&'a KeyValue> {
    let mut rows = Vec::new();
    rows.extend(pick(&collection.defaults).iter());
    for defaults in chain {
        rows.extend(pick(defaults).iter());
    }
    rows.extend(request_rows.iter());
    rows
}

pub(crate) fn effective_headers(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
    vars: &Vars,
) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: &str| {
        let value = vars::interpolate(value, vars);
        if let Some(existing) = rows
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            existing.1 = value;
        } else {
            rows.push((name.to_string(), value));
        }
    };
    for header in &collection.defaults.headers {
        if header.enabled && !header.key.is_empty() {
            push(&header.key, &header.value);
        }
    }
    for defaults in chain {
        for header in &defaults.headers {
            if header.enabled && !header.key.is_empty() {
                push(&header.key, &header.value);
            }
        }
    }
    for header in &request.headers {
        if header.enabled && !header.key.is_empty() {
            push(&header.key, &header.value);
        }
    }
    rows
}

pub(crate) fn resolve_auth<'a>(
    collection: &'a Collection,
    chain: &'a [&crate::model::RequestDefaults],
    request: &'a Request,
) -> (AuthMode, Vec<KeyValue>) {
    if request.auth_mode != AuthMode::Inherit {
        return (request.auth_mode, request.auth_fields.clone());
    }
    for defaults in chain.iter().rev() {
        if defaults.auth_mode != AuthMode::Inherit {
            return (defaults.auth_mode, defaults.auth_fields.clone());
        }
    }
    (
        collection.defaults.auth_mode,
        collection.defaults.auth_fields.clone(),
    )
}

fn prepare_request(
    request: &Request,
    chain: &[&crate::model::RequestDefaults],
    collection: &Collection,
    vars: &Vars,
    script_req: &ScriptRequest,
    options: &RunOptions,
) -> anyhow::Result<PreparedRequest> {
    let method = vars::interpolate(
        if script_req.method.trim().is_empty() {
            &request.method
        } else {
            &script_req.method
        },
        vars,
    );
    let mut url_text = vars::interpolate(
        if script_req.url.trim().is_empty() {
            &request.url
        } else {
            &script_req.url
        },
        vars,
    );
    for param in &request.path_params {
        if param.enabled && !param.key.is_empty() {
            let value = vars::interpolate(&param.value, vars);
            let encoded: String = utf8_percent_encode(&value, NON_ALPHANUMERIC).to_string();
            url_text = url_text.replace(&format!(":{}", param.key), &encoded);
        }
    }
    if request.is_websocket() {
        // The official app lets a socket URL omit the scheme: a local host
        // gets ws:// and any other host wss://.
        url_text = crate::ws::normalize_url(&url_text);
    }
    let mut url = url::Url::parse(&url_text)
        .map_err(|error| anyhow::anyhow!("invalid URL {url_text}: {error}"))?;
    let mut prepared = PreparedRequest::new(method, url.as_str());
    let mut headers = if script_req.headers.is_empty() {
        effective_headers(collection, chain, request, vars)
    } else {
        script_req
            .headers
            .iter()
            .map(|(k, v)| (k.clone(), vars::interpolate(v, vars)))
            .collect()
    };
    let (auth_mode, auth_fields) = resolve_auth(collection, chain, request);
    if auth_mode == AuthMode::ApiKey {
        let key = auth_field(&auth_fields, "key", vars);
        let value = auth_field(&auth_fields, "value", vars);
        let placement = auth_field(&auth_fields, "placement", vars);
        if !key.is_empty() {
            if placement.eq_ignore_ascii_case("queryparams") {
                url.query_pairs_mut().append_pair(&key, &value);
            } else {
                upsert_header(&mut headers, &key, &value);
            }
        }
    }
    for (name, value) in &headers {
        prepared.header(name.clone(), value.clone());
    }
    if let Some(params) = query_params(request, vars) {
        for (key, value) in params {
            url.query_pairs_mut().append_pair(&key, &value);
        }
    }
    prepared.url = url.to_string();

    if let Some((body, content_type)) = build_body(
        request,
        vars,
        &collection.root,
        &script_req.body,
        script_req.body_set,
    )? {
        if let Some(content_type) = content_type {
            // The content type of a File / Binary body belongs to the file, so
            // it replaces a header the request lists. Every other body's type
            // is a default: it stands only while the request names none.
            if request.body_kind == BodyKind::File || !prepared.has_header("content-type") {
                prepared.header("content-type", content_type);
            }
        } else if request.body_kind == BodyKind::File && !prepared.has_header("content-type") {
            // The type the official app sends a file without one with.
            prepared.header("content-type", "application/octet-stream");
        }
        prepared.body = body;
    }

    match auth_mode {
        AuthMode::Basic => {
            let username = auth_field(&auth_fields, "username", vars);
            let password = auth_field(&auth_fields, "password", vars);
            // Empty credentials would send `Authorization: Basic base64(":")`,
            // which no server wants; skip like the other header schemes do.
            if !username.is_empty() || !password.is_empty() {
                let token = base64::engine::general_purpose::STANDARD
                    .encode(format!("{username}:{password}"));
                upsert_header(
                    &mut prepared.headers,
                    "Authorization",
                    &format!("Basic {token}"),
                );
            }
        }
        AuthMode::Bearer => {
            let token = auth_field(&auth_fields, "token", vars);
            if !token.is_empty() {
                upsert_header(
                    &mut prepared.headers,
                    "Authorization",
                    &format!("Bearer {token}"),
                );
            }
        }
        AuthMode::Digest => {
            prepared.auth = AuthExecution::Digest {
                username: auth_field(&auth_fields, "username", vars),
                password: auth_field(&auth_fields, "password", vars),
            };
        }
        AuthMode::OAuth2 => {
            let grant_type = auth_field_first(&auth_fields, &["grant_type", "grantType"], vars);
            let token_url =
                auth_field_first(&auth_fields, &["access_token_url", "accessTokenUrl"], vars);
            prepared.auth = AuthExecution::OAuth2 {
                grant_type,
                token_url,
                client_id: auth_field_first(&auth_fields, &["client_id", "clientId"], vars),
                client_secret: auth_field_first(
                    &auth_fields,
                    &["client_secret", "clientSecret"],
                    vars,
                ),
                scope: auth_field(&auth_fields, "scope", vars),
                username: auth_field(&auth_fields, "username", vars),
                password: auth_field(&auth_fields, "password", vars),
            };
        }
        AuthMode::Ntlm => {
            prepared.auth = AuthExecution::Ntlm {
                username: auth_field(&auth_fields, "username", vars),
                password: auth_field(&auth_fields, "password", vars),
                domain: auth_field(&auth_fields, "domain", vars),
            };
        }
        AuthMode::Oauth1 => {
            // Official `.bru` files store snake_case keys, while YAML imports
            // and older collections of this app use camelCase; read both.
            let consumer_key =
                auth_field_first(&auth_fields, &["consumer_key", "consumerKey"], vars);
            if !consumer_key.is_empty() {
                let consumer_secret =
                    auth_field_first(&auth_fields, &["consumer_secret", "consumerSecret"], vars);
                let access_token =
                    auth_field_first(&auth_fields, &["access_token", "accessToken"], vars);
                let access_token_secret =
                    auth_field_first(&auth_fields, &["token_secret", "accessTokenSecret"], vars);
                let signature_method = {
                    let value = auth_field_first(
                        &auth_fields,
                        &["signature_method", "signatureMethod"],
                        vars,
                    );
                    if value.is_empty() {
                        "HMAC-SHA1".to_string()
                    } else {
                        value
                    }
                };
                let placement = {
                    // Official `.bru` spells the field `add_params_to`; the
                    // canonical values here match the ApiKey placement.
                    let value =
                        auth_field_first(&auth_fields, &["add_params_to", "placement"], vars);
                    match value.to_ascii_lowercase().as_str() {
                        "queryparams" | "query" => "query".to_string(),
                        "body" => "body".to_string(),
                        _ => "header".to_string(),
                    }
                };
                let realm = auth_field(&auth_fields, "realm", vars);
                let mut nonce = auth_field(&auth_fields, "nonce", vars);
                if nonce.is_empty() {
                    nonce = auth::fresh_cnonce();
                }
                let mut timestamp = auth_field(&auth_fields, "timestamp", vars);
                if timestamp.is_empty() {
                    timestamp = chrono::Utc::now().timestamp().to_string();
                }
                let version = {
                    let value = auth_field(&auth_fields, "version", vars);
                    if value.is_empty() {
                        "1.0".to_string()
                    } else {
                        value
                    }
                };

                let params: Vec<(String, String)> = url.query_pairs().into_owned().collect();
                let is_form = prepared.headers.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("content-type")
                        && value
                            .to_ascii_lowercase()
                            .contains("application/x-www-form-urlencoded")
                });
                let mut body_params: Vec<(String, String)> = Vec::new();
                if is_form {
                    if let PreparedBody::Text(bytes) = &prepared.body {
                        if let Ok(text) = std::str::from_utf8(bytes) {
                            body_params = url::form_urlencoded::parse(text.as_bytes())
                                .into_owned()
                                .collect();
                        }
                    }
                }

                let mut oauth_params: Vec<(String, String)> = vec![
                    ("oauth_consumer_key".into(), consumer_key),
                    ("oauth_nonce".into(), nonce),
                    ("oauth_signature_method".into(), signature_method.clone()),
                    ("oauth_timestamp".into(), timestamp),
                    ("oauth_version".into(), version),
                ];
                if !access_token.is_empty() {
                    oauth_params.push(("oauth_token".into(), access_token));
                }
                let mut signing = params.clone();
                signing.extend(body_params.iter().cloned());
                signing.extend(oauth_params.iter().cloned());

                let mut base = url.clone();
                base.set_query(None);
                base.set_fragment(None);
                let signature = auth::oauth1_signature(
                    &prepared.method,
                    base.as_str(),
                    &signing,
                    &consumer_secret,
                    &access_token_secret,
                    &signature_method,
                )?;

                match placement.as_str() {
                    "query" => {
                        for (key, value) in &oauth_params {
                            url.query_pairs_mut().append_pair(key, value);
                        }
                        url.query_pairs_mut()
                            .append_pair("oauth_signature", &signature);
                        prepared.url = url.to_string();
                    }
                    "body" if is_form => {
                        body_params.extend(oauth_params.iter().cloned());
                        body_params.push(("oauth_signature".into(), signature));
                        let encoded = url::form_urlencoded::Serializer::new(String::new())
                            .extend_pairs(&body_params)
                            .finish();
                        prepared.body = PreparedBody::Text(encoded.into_bytes());
                    }
                    _ => {
                        prepared.header(
                            "Authorization",
                            auth::oauth1_header(&oauth_params, &signature, &realm),
                        );
                    }
                }
            }
        }
        AuthMode::AwsV4 => {
            let access_key_id = auth_field(&auth_fields, "accessKeyId", vars);
            let secret_access_key = auth_field(&auth_fields, "secretAccessKey", vars);
            let session_token = auth_field(&auth_fields, "sessionToken", vars);
            let service = auth_field(&auth_fields, "service", vars);
            let region = auth_field(&auth_fields, "region", vars);
            if !access_key_id.is_empty() && !secret_access_key.is_empty() {
                let body = prepared_body_bytes(&prepared.body);
                let signed = auth::awsv4_headers(
                    &prepared.method,
                    &url,
                    &prepared.headers,
                    &body,
                    &access_key_id,
                    &secret_access_key,
                    &session_token,
                    if service.is_empty() {
                        "execute-api"
                    } else {
                        &service
                    },
                    if region.is_empty() {
                        "us-east-1"
                    } else {
                        &region
                    },
                    chrono::Utc::now(),
                )?;
                for (name, value) in signed {
                    upsert_header(&mut prepared.headers, &name, &value);
                }
            }
        }
        AuthMode::Wsse => {
            let username = auth_field(&auth_fields, "username", vars);
            let password = auth_field(&auth_fields, "password", vars);
            if !username.is_empty() {
                for (name, value) in auth::wsse_header(&username, &password)? {
                    upsert_header(&mut prepared.headers, &name, &value);
                }
            }
        }
        AuthMode::EdgeGrid => {
            let client_token = auth_field(&auth_fields, "clientToken", vars);
            let access_token = auth_field(&auth_fields, "accessToken", vars);
            let client_secret = auth_field(&auth_fields, "clientSecret", vars);
            if !client_token.is_empty() && !access_token.is_empty() && !client_secret.is_empty() {
                let mut nonce = auth_field(&auth_fields, "nonce", vars);
                if nonce.is_empty() {
                    nonce = auth::fresh_cnonce();
                }
                let mut timestamp = auth_field(&auth_fields, "timestamp", vars);
                if timestamp.is_empty() {
                    timestamp = auth::edgegrid_timestamp(chrono::Utc::now());
                }
                let body = prepared_body_bytes(&prepared.body);
                let value = auth::edgegrid_authorization(
                    &client_token,
                    &access_token,
                    &client_secret,
                    &nonce,
                    &timestamp,
                    &body,
                )?;
                upsert_header(&mut prepared.headers, "Authorization", &value);
            }
        }
        _ => {}
    }
    let _ = options;
    Ok(prepared)
}

fn query_params(request: &Request, vars: &Vars) -> Option<Vec<(String, String)>> {
    let rows: Vec<(String, String)> = request
        .query
        .iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| {
            (
                vars::interpolate(&row.key, vars),
                vars::interpolate(&row.value, vars),
            )
        })
        .collect();
    if rows.is_empty() {
        None
    } else {
        Some(rows)
    }
}

fn auth_field(fields: &[KeyValue], name: &str, vars: &Vars) -> String {
    fields
        .iter()
        .find(|f| f.key.eq_ignore_ascii_case(name) && f.enabled)
        .map(|f| vars::interpolate(&f.value, vars))
        .unwrap_or_default()
}

/// Reads the first non-empty field among `names` (aliases across formats).
fn auth_field_first(fields: &[KeyValue], names: &[&str], vars: &Vars) -> String {
    for name in names {
        let value = auth_field(fields, name, vars);
        if !value.is_empty() {
            return value;
        }
    }
    String::new()
}

/// The bytes a signing scheme sees for the request body.
fn prepared_body_bytes(body: &PreparedBody) -> Vec<u8> {
    match body {
        PreparedBody::Text(bytes) => bytes.clone(),
        _ => Vec::new(),
    }
}

fn upsert_header(headers: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some(existing) = headers
        .iter_mut()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
    {
        existing.1 = value.to_string();
    } else {
        headers.push((name.to_string(), value.to_string()));
    }
}

/// The body a pre-request script starts from: the text of a text body, the
/// encoded pairs of a form body, or the parts of a multipart body. A form
/// body must not show the text of an earlier JSON body here.
fn script_body(request: &Request, vars: &Vars) -> ScriptBody {
    match request.body_kind {
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            ScriptBody::Text(vars::interpolate(&request.body_text, vars))
        }
        BodyKind::FormUrlEncoded => ScriptBody::Text(form_body_text(&request.body_form, vars)),
        BodyKind::MultipartForm => ScriptBody::Multipart(script_parts(&request.body_form, vars)),
        BodyKind::File | BodyKind::None => ScriptBody::default(),
    }
}

/// The parts of a multipart body's rows as a script sees them: one per text
/// and per file.
fn script_parts(rows: &[KeyValue], vars: &Vars) -> Vec<ScriptFormPart> {
    let mut parts = Vec::new();
    for row in rows.iter().filter(|row| row.enabled && !row.key.is_empty()) {
        let value = FormValue::of(row);
        let name = vars::interpolate(&row.key, vars);
        let content_type = value
            .content_type
            .map(|content_type| vars::interpolate(content_type, vars))
            .filter(|content_type| !content_type.is_empty());
        let mut push = |kind: &str, text: &str| {
            parts.push(ScriptFormPart {
                name: name.clone(),
                kind: kind.to_string(),
                value: vars::interpolate(text, vars),
                content_type: content_type.clone(),
            })
        };
        match value.content {
            FormContent::Text(text) => push("text", text),
            FormContent::Files(paths) => {
                for path in paths {
                    push("file", path);
                }
            }
        }
    }
    parts
}

/// The parts a script leaves, ready to send. A file path is relative to the
/// collection root, as in the official app.
fn prepared_parts(parts: &[ScriptFormPart], vars: &Vars, root: &Path) -> Vec<MultipartPart> {
    parts
        .iter()
        .map(|part| {
            let name = vars::interpolate(&part.name, vars);
            let content_type = part
                .content_type
                .as_deref()
                .map(|content_type| vars::interpolate(content_type, vars))
                .filter(|content_type| !content_type.is_empty());
            if part.kind == "file" {
                MultipartPart {
                    name,
                    value: None,
                    file: Some(resolve_path(root, &vars::interpolate(&part.value, vars))),
                    content_type,
                }
            } else {
                MultipartPart {
                    name,
                    value: Some(vars::interpolate(&part.value, vars)),
                    file: None,
                    content_type,
                }
            }
        })
        .collect()
}

/// The text a pre-request script's body goes out as, when it is not the
/// parts of a multipart body: the text it set, or the JSON of a value it set.
fn script_text(body: Option<&ScriptBody>) -> Option<String> {
    match body {
        Some(ScriptBody::Text(text)) => Some(text.clone()),
        Some(ScriptBody::Json(value)) => Some(value.to_string()),
        _ => None,
    }
}

/// The pairs of the object, or of the `{ name, value }` array, a script set as
/// the body of a form request: the way the official app stringifies either.
fn json_form_pairs(value: &serde_json::Value) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    if let serde_json::Value::Array(items) = value {
        for item in items {
            let Some(object) = item.as_object() else {
                continue;
            };
            if let Some(serde_json::Value::String(name)) = object.get("name") {
                pairs.push((name.clone(), json_scalar(object.get("value"))));
            }
        }
    } else {
        push_form_pairs(&mut pairs, None, value);
    }
    pairs
}

/// Adds an object's leaves to the pairs. A key nested in an object is written
/// `outer[inner]`, and an array gives one pair per item, as `qs.stringify` does.
fn push_form_pairs(
    pairs: &mut Vec<(String, String)>,
    key: Option<&str>,
    value: &serde_json::Value,
) {
    match value {
        serde_json::Value::Object(map) => {
            for (name, value) in map {
                let nested = match key {
                    Some(key) => format!("{key}[{name}]"),
                    None => name.clone(),
                };
                push_form_pairs(pairs, Some(&nested), value);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                push_form_pairs(pairs, key, item);
            }
        }
        _ => pairs.push((key.unwrap_or("").to_string(), json_scalar(Some(value)))),
    }
}

/// A pair's value as text: a string as it is, null as empty, anything else as
/// the JSON it is written as.
fn json_scalar(value: Option<&serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(text)) => text.clone(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(value) => value.to_string(),
    }
}

fn encode_pairs(pairs: Vec<(String, String)>) -> String {
    url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish()
}

/// The content type of a text body, which stands while the request names none.
fn text_content_type(kind: BodyKind) -> &'static str {
    match kind {
        BodyKind::Json => "application/json",
        BodyKind::Xml => "application/xml",
        BodyKind::Sparql => "application/sparql-query",
        _ => "text/plain",
    }
}

/// The enabled rows of a form body as the `a=1&b=2` string that goes out.
fn form_body_text(rows: &[KeyValue], vars: &Vars) -> String {
    let pairs: Vec<(String, String)> = rows
        .iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| {
            (
                vars::interpolate(&row.key, vars),
                vars::interpolate(&row.value, vars),
            )
        })
        .collect();
    encode_pairs(pairs)
}

fn build_body(
    request: &Request,
    vars: &Vars,
    root: &Path,
    script_body: &ScriptBody,
    body_set: bool,
) -> anyhow::Result<Option<(PreparedBody, Option<String>)>> {
    // The body a pre-request script set with `req.setBody`, when it set one.
    let set = body_set.then_some(script_body);
    let body = match request.body_kind {
        // Nothing goes out unless a pre-request script gave the request a body.
        BodyKind::None => match set {
            // An object is sent as JSON, the way axios sends one.
            Some(ScriptBody::Json(value)) => (
                PreparedBody::Text(value.to_string().into_bytes()),
                Some("application/json".to_string()),
            ),
            _ => match script_text(set) {
                Some(text) if !text.is_empty() => (PreparedBody::Text(text.into_bytes()), None),
                _ => return Ok(None),
            },
        },
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            // A pre-request script's `req.setBody` replaces the text, whatever
            // the body type; a body it left alone is the request's own text.
            let text =
                script_text(set).unwrap_or_else(|| vars::interpolate(&request.body_text, vars));
            (
                PreparedBody::Text(text.into_bytes()),
                Some(text_content_type(request.body_kind).to_string()),
            )
        }
        BodyKind::FormUrlEncoded => {
            // The script starts from the encoded pairs, so a body it left alone
            // sends them unchanged. `req.setBody("a=1&b=2")` replaces them, and
            // so does an object, which is encoded into pairs.
            let encoded = match set {
                Some(ScriptBody::Json(value)) => encode_pairs(json_form_pairs(value)),
                _ => script_text(set).unwrap_or_else(|| form_body_text(&request.body_form, vars)),
            };
            (
                PreparedBody::Text(encoded.into_bytes()),
                Some("application/x-www-form-urlencoded".to_string()),
            )
        }
        BodyKind::MultipartForm => match script_body {
            // The parts as the script left them, changed in place or replaced.
            ScriptBody::Multipart(parts) => (
                PreparedBody::Multipart(prepared_parts(parts, vars, root)),
                None,
            ),
            // A string a script set goes out as it is, as in the official app,
            // under the request's own type while it names none.
            _ if body_set => (
                PreparedBody::Text(script_text(set).unwrap_or_default().into_bytes()),
                Some("multipart/form-data".to_string()),
            ),
            _ => (
                PreparedBody::Multipart(prepared_parts(
                    &script_parts(&request.body_form, vars),
                    vars,
                    root,
                )),
                None,
            ),
        },
        BodyKind::File => {
            // The first selected row's file goes out, as in the official app,
            // and its type names the request's. A row without a file leaves
            // the request without a body, unless a script set one in its place.
            let (path, content_type) = request
                .body_form
                .iter()
                .find(|row| row.enabled)
                .map(file_row)
                .unwrap_or_default();
            let path = vars::interpolate(path.trim(), vars);
            let content_type = content_type
                .filter(|content_type| !content_type.is_empty())
                .map(|content_type| vars::interpolate(&content_type, vars));
            let body = match script_text(set) {
                Some(text) => PreparedBody::Text(text.into_bytes()),
                None if path.is_empty() => PreparedBody::None,
                None => PreparedBody::File {
                    path: resolve_path(root, &path),
                },
            };
            (body, content_type)
        }
    };
    Ok(Some(body))
}

trait BodyText {
    fn body_text(&self) -> String;
}

impl BodyText for PreparedBody {
    fn body_text(&self) -> String {
        match self {
            PreparedBody::None => String::new(),
            PreparedBody::Text(bytes) => String::from_utf8_lossy(bytes).to_string(),
            PreparedBody::File { path, .. } => format!("<file {}>", path.display()),
            PreparedBody::Multipart(parts) => parts
                .iter()
                .map(|part| {
                    part.value.clone().unwrap_or_else(|| {
                        part.file
                            .as_ref()
                            .map(|p| format!("<file {}>", p.display()))
                            .unwrap_or_default()
                    })
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

/// A file path of a request body: one written relative to the collection
/// root, as the official app resolves the paths its files store.
fn resolve_path(root: &Path, path: &str) -> PathBuf {
    let path = PathBuf::from(path.trim());
    let path = if path.is_absolute() {
        path
    } else {
        root.join(path)
    };
    // The paths the official app writes start with `./`.
    path.components().collect()
}

// ---------------------------------------------------------------------------
// Assertions and response values
// ---------------------------------------------------------------------------

/// What an assertion path resolved to. The type is kept alongside the string
/// form so the typed operators (`isNull`, `isNumber`, ...) behave like the
/// official engine instead of comparing against rendered text.
/// How many assertion patterns stay compiled at once.
const REGEX_CACHE_LIMIT: usize = 64;

fn regex_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, Option<regex_lite::Regex>>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, Option<regex_lite::Regex>>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// The compiled assertion pattern, cached so a Runner pass with many
/// `matches` assertions compiles each pattern once, not once per request.
fn compiled_pattern(pattern: &str) -> Option<regex_lite::Regex> {
    let mut cache = regex_cache().lock().ok()?;
    if let Some(cached) = cache.get(pattern) {
        return cached.clone();
    }
    let compiled = regex_lite::Regex::new(pattern).ok();
    if cache.len() >= REGEX_CACHE_LIMIT {
        cache.clear();
    }
    cache.insert(pattern.to_string(), compiled.clone());
    compiled
}

#[derive(Debug, Clone)]
enum Actual {
    /// The path did not resolve (the official `undefined`).
    Missing,
    /// A JSON null.
    Null,
    /// A value with its string form and source JSON kind.
    Value { text: String, kind: JsonKind },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsonKind {
    Number,
    String,
    Boolean,
    Array,
    Object,
}

impl Actual {
    fn value(text: impl Into<String>, kind: JsonKind) -> Self {
        Actual::Value {
            text: text.into(),
            kind,
        }
    }

    /// The rendered form shown in the results table.
    fn text(&self) -> String {
        match self {
            Actual::Missing => "<missing>".to_string(),
            Actual::Null => "null".to_string(),
            Actual::Value { text, .. } => text.clone(),
        }
    }

    /// Strict `true`/`false` equality, as in the official `isTruthy`/`isFalsy`
    /// (chai `to.be.true`/`to.be.false`), not JavaScript truthiness.
    fn is_boolean_literal(&self, expected: bool) -> bool {
        matches!(
            self,
            Actual::Value { text, kind: JsonKind::Boolean }
                if *text == if expected { "true" } else { "false" }
        )
    }
}

fn json_kind(value: &serde_json::Value) -> JsonKind {
    match value {
        serde_json::Value::Number(_) => JsonKind::Number,
        serde_json::Value::String(_) => JsonKind::String,
        serde_json::Value::Bool(_) => JsonKind::Boolean,
        serde_json::Value::Array(_) => JsonKind::Array,
        serde_json::Value::Object(_) => JsonKind::Object,
        // Nulls are routed to their own Actual variant earlier; keep the
        // match exhaustive with the string form.
        serde_json::Value::Null => JsonKind::String,
    }
}

fn evaluate_assertions(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
    response: &HttpResponse,
    json: Option<&serde_json::Value>,
    vars: &Vars,
) -> Vec<CheckResult> {
    inherited_vars(collection, chain, |d| &d.asserts, &request.asserts)
        .into_iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| {
            // The official engine evaluates the left side as an expression, so
            // `{{userId}}` inside the path resolves against the variable scope.
            let name = vars::interpolate(&row.key, vars);
            let value = vars::interpolate(&row.value, vars);
            let (operator, operand) = Operator::parse(&value);
            let actual = resolve_response_value(&name, response, json);
            let (passed, error) = evaluate_check(&actual, operator, operand);
            CheckResult {
                name,
                expected: operator.join(operand),
                actual: actual.text(),
                passed,
                error,
            }
        })
        .collect()
}

fn resolve_response_value(
    raw: &str,
    response: &HttpResponse,
    json: Option<&serde_json::Value>,
) -> Actual {
    let key = raw.trim().trim_start_matches('$');
    let Some(key) = key
        .strip_prefix("res.")
        .or_else(|| key.strip_prefix("response."))
    else {
        return Actual::Missing;
    };
    match key {
        "status" => Actual::value(response.status.to_string(), JsonKind::Number),
        "statusText" | "status_text" => {
            Actual::value(response.status_text.clone(), JsonKind::String)
        }
        "responseTime" | "response_time" => {
            Actual::value(response.duration_ms.to_string(), JsonKind::Number)
        }
        // Extension over the official parser: the decoded body byte count.
        "size" => Actual::value(response.body.len().to_string(), JsonKind::Number),
        "url" => Actual::value(response.final_url.clone(), JsonKind::String),
        "body" => Actual::value(response.text.clone(), JsonKind::String),
        _ => {
            if let Some(path) = key.strip_prefix("body.") {
                let Some(value) = json else {
                    return Actual::Missing;
                };
                let parts = vars::split_json_path(path);
                let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
                return match vars::json_path(value, &parts) {
                    Some(serde_json::Value::Null) => Actual::Null,
                    Some(value) => Actual::value(vars::value_to_string(value), json_kind(value)),
                    None => Actual::Missing,
                };
            }
            if let Some(header) = key.strip_prefix("headers.") {
                return match response.header(header) {
                    Some(value) => Actual::value(value, JsonKind::String),
                    None => Actual::Missing,
                };
            }
            Actual::Missing
        }
    }
}

/// The right-hand operand parsed like the official template evaluation:
/// literals become typed values, numbers become numbers, anything else stays
/// text.
#[derive(Debug, Clone, PartialEq)]
enum Rhs {
    Number(f64),
    Bool(bool),
    Null,
    Text(String),
}

fn parse_rhs(operand: &str) -> Rhs {
    match operand.trim() {
        "true" => Rhs::Bool(true),
        "false" => Rhs::Bool(false),
        "null" => Rhs::Null,
        trimmed => trimmed
            .parse::<f64>()
            .map(Rhs::Number)
            .unwrap_or_else(|_| Rhs::Text(operand.to_string())),
    }
}

/// Strict equality in the sense of the official `eq` (chai `equal` on typed
/// values): number vs number by value, everything else by exact match of the
/// resolved types. Arrays and objects compare as JSON.
fn strictly_equal(actual: &Actual, rhs: &Rhs) -> bool {
    match (actual, rhs) {
        (Actual::Null, Rhs::Null) => true,
        (
            Actual::Value {
                text,
                kind: JsonKind::Number,
            },
            Rhs::Number(number),
        ) => text
            .parse::<f64>()
            .map(|value| value == *number)
            .unwrap_or(false),
        (
            Actual::Value {
                text,
                kind: JsonKind::Boolean,
            },
            Rhs::Bool(value),
        ) => *text == if *value { "true" } else { "false" },
        (
            Actual::Value {
                text,
                kind: JsonKind::String,
            },
            Rhs::Text(expected),
        ) => text == expected,
        (
            Actual::Value {
                text,
                kind: JsonKind::Array | JsonKind::Object,
            },
            Rhs::Text(expected),
        ) => match (
            serde_json::from_str::<serde_json::Value>(text),
            serde_json::from_str::<serde_json::Value>(expected),
        ) {
            (Ok(actual_json), Ok(expected_json)) => actual_json == expected_json,
            _ => text == expected,
        },
        _ => false,
    }
}

/// The numeric value of the left side; only JSON numbers compare numerically,
/// as in the official engine where strings fail the chai numeric assertions.
fn numeric_value(actual: &Actual) -> Option<f64> {
    match actual {
        Actual::Value {
            text,
            kind: JsonKind::Number,
        } => text.parse::<f64>().ok(),
        _ => None,
    }
}

fn evaluate_check(actual: &Actual, operator: Operator, operand: &str) -> (bool, Option<String>) {
    let failure = |message: String| (false, Some(message));
    let mismatch = |expected: &str, actual: &Actual| {
        (
            false,
            Some(format!("expected {expected:?}, got {}", actual.text())),
        )
    };
    let rhs = parse_rhs(operand);
    let pass = match operator {
        Operator::Eq => strictly_equal(actual, &rhs),
        Operator::Neq => !strictly_equal(actual, &rhs),
        Operator::Gt | Operator::Gte | Operator::Lt | Operator::Lte => {
            let Some(value) = numeric_value(actual) else {
                return failure(format!(
                    "cannot compare {} with {operand:?}: the value is not a number",
                    operator.as_str()
                ));
            };
            let Some(expected) = operand.trim().parse::<f64>().ok() else {
                return failure(format!("operand {operand:?} is not a number"));
            };
            match operator {
                Operator::Gt => value > expected,
                Operator::Gte => value >= expected,
                Operator::Lt => value < expected,
                _ => value <= expected,
            }
        }
        Operator::In | Operator::NotIn => {
            // Gracefully allow both `1, 2` and `[1, 2]`, as in the official
            // operand evaluation.
            let list = operand.trim();
            let list = list
                .strip_prefix('[')
                .and_then(|list| list.strip_suffix(']'))
                .unwrap_or(list);
            let found = list
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .any(|item| strictly_equal(actual, &parse_rhs(item)));
            found == (operator == Operator::In)
        }
        Operator::Contains | Operator::NotContains => {
            // chai's `include`: a substring on strings, a strict member check
            // on arrays.
            let found = match actual {
                Actual::Value {
                    text,
                    kind: JsonKind::String,
                } => text.contains(operand),
                Actual::Value {
                    text,
                    kind: JsonKind::Array,
                } => serde_json::from_str::<serde_json::Value>(text)
                    .ok()
                    .and_then(|value| value.as_array().cloned())
                    .map(|items| {
                        items
                            .iter()
                            .any(|item| strictly_equal(&json_actual(item), &rhs))
                    })
                    .unwrap_or(false),
                _ => false,
            };
            found == (operator == Operator::Contains)
        }
        Operator::Length => {
            let Some(expected) = operand.trim().parse::<f64>().ok() else {
                return failure(format!("operand {operand:?} is not a number"));
            };
            let Some(length) = container_length(actual) else {
                return failure(format!(
                    "cannot take the length of {}; the value is not a string, array or object",
                    actual.text()
                ));
            };
            length as f64 == expected
        }
        Operator::Matches | Operator::NotMatches => {
            // Gracefully allow both `^abc` and `/^abc/`, as in the official
            // operand evaluation.
            let pattern = operand.trim();
            let pattern = pattern
                .strip_prefix('/')
                .and_then(|pattern| pattern.strip_suffix('/'))
                .unwrap_or(pattern);
            let text = match actual {
                Actual::Value { text, .. } => text.clone(),
                _ => {
                    return mismatch(operand, actual);
                }
            };
            match compiled_pattern(pattern) {
                Some(regex) => regex.is_match(&text) == (operator == Operator::Matches),
                None => {
                    return failure(format!("invalid pattern {pattern:?}"));
                }
            }
        }
        Operator::StartsWith | Operator::EndsWith => {
            let text = match actual {
                Actual::Value { text, .. } => text.clone(),
                _ => return mismatch(operand, actual),
            };
            if operator == Operator::StartsWith {
                text.starts_with(operand)
            } else {
                text.ends_with(operand)
            }
        }
        Operator::Between => {
            let Some(value) = numeric_value(actual) else {
                return failure(format!(
                    "cannot compare {operand:?} with a non-numeric value"
                ));
            };
            let parts: Vec<&str> = operand.split(',').collect();
            let (min, max) = match parts.as_slice() {
                [min, max] => match (min.trim().parse::<f64>(), max.trim().parse::<f64>()) {
                    (Ok(min), Ok(max)) => (min, max),
                    _ => return failure(format!("operand {operand:?} is not `min, max`")),
                },
                _ => return failure(format!("operand {operand:?} is not `min, max`")),
            };
            value >= min && value <= max
        }
        Operator::IsEmpty => is_empty(actual),
        Operator::IsNotEmpty => !is_empty(actual),
        Operator::IsNull => matches!(actual, Actual::Null),
        Operator::IsUndefined => matches!(actual, Actual::Missing),
        Operator::IsDefined => !matches!(actual, Actual::Missing),
        Operator::IsTruthy => actual.is_boolean_literal(true),
        Operator::IsFalsy => actual.is_boolean_literal(false),
        Operator::IsJson => match actual {
            Actual::Value { text, kind } => match kind {
                JsonKind::Array | JsonKind::Object => true,
                JsonKind::String => serde_json::from_str::<serde_json::Value>(text).is_ok(),
                _ => false,
            },
            _ => false,
        },
        Operator::IsNumber => matches!(
            actual,
            Actual::Value {
                kind: JsonKind::Number,
                ..
            }
        ),
        Operator::IsString => matches!(
            actual,
            Actual::Value {
                kind: JsonKind::String,
                ..
            }
        ),
        Operator::IsBoolean => matches!(
            actual,
            Actual::Value {
                kind: JsonKind::Boolean,
                ..
            }
        ),
        Operator::IsArray => matches!(
            actual,
            Actual::Value {
                kind: JsonKind::Array,
                ..
            }
        ),
    };
    if pass {
        (true, None)
    } else {
        mismatch(operand, actual)
    }
}

/// Wraps a JSON value as an `Actual`, so array members compare through the
/// same strict rules as the whole value.
fn json_actual(value: &serde_json::Value) -> Actual {
    match value {
        serde_json::Value::Null => Actual::Null,
        other => Actual::value(vars::value_to_string(other), json_kind(other)),
    }
}

fn container_length(actual: &Actual) -> Option<usize> {
    match actual {
        Actual::Value {
            text,
            kind: JsonKind::String,
        } => Some(text.chars().count()),
        Actual::Value { text, .. } => serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| match value {
                serde_json::Value::Array(items) => Some(items.len()),
                serde_json::Value::Object(map) => Some(map.len()),
                _ => None,
            }),
        _ => None,
    }
}

fn is_empty(actual: &Actual) -> bool {
    match actual {
        // chai's `.empty` treats null and undefined as empty.
        Actual::Null | Actual::Missing => true,
        Actual::Value {
            text,
            kind: JsonKind::String,
        } => text.is_empty(),
        Actual::Value { text, .. } => serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .and_then(|value| match value {
                serde_json::Value::Array(items) => Some(items.is_empty()),
                serde_json::Value::Object(map) => Some(map.is_empty()),
                _ => None,
            })
            .unwrap_or(false),
    }
}

fn resolve_value_expression(
    expression: &str,
    response: &HttpResponse,
    json: Option<&serde_json::Value>,
    vars: &Vars,
) -> Option<String> {
    let expression = vars::interpolate(expression, vars);
    let trimmed = expression.trim();
    if trimmed.starts_with("$res.") || trimmed.starts_with("res.") {
        match resolve_response_value(trimmed, response, json) {
            Actual::Value { text, .. } => Some(text),
            // A null keeps the rendered empty form; a missing path stays
            // unresolved so the caller reports it.
            Actual::Null => Some(String::new()),
            Actual::Missing => None,
        }
    } else {
        Some(expression)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::ResponseTimeline;

    fn actual_number(text: &str) -> Actual {
        Actual::value(text.to_string(), JsonKind::Number)
    }

    fn actual_string(text: &str) -> Actual {
        Actual::value(text.to_string(), JsonKind::String)
    }

    /// The text and the content type `build_body` sends for a request.
    fn sent_text(
        request: &Request,
        vars: &Vars,
        script_body: ScriptBody,
        body_set: bool,
    ) -> (String, Option<String>) {
        let (body, content_type) =
            build_body(request, vars, Path::new("."), &script_body, body_set)
                .expect("body")
                .expect("a body is sent");
        let PreparedBody::Text(bytes) = body else {
            panic!("the body is sent as text");
        };
        (String::from_utf8(bytes).expect("utf-8"), content_type)
    }

    #[test]
    fn a_form_body_is_the_encoded_pairs_unless_a_script_replaces_it() {
        let mut request = Request::new("Post form", "POST");
        request.body_kind = BodyKind::FormUrlEncoded;
        // Text left over from an earlier JSON body must not leak anywhere.
        request.body_text = r#"{"stale": true}"#.to_string();
        request.body_form = vec![
            KeyValue::new("title", "{{title}}"),
            KeyValue::new("a&b", "c=d e"),
            KeyValue::new("off", "not sent"),
        ];
        request.body_form[2].enabled = false;
        let mut vars = Vars::new();
        vars.insert("title", "a title");

        // A pre-request script sees the pairs, not the stale JSON text.
        let ScriptBody::Text(pairs) = script_body(&request, &vars) else {
            panic!("the script sees the pairs as text");
        };
        assert_eq!(pairs, "title=a+title&a%26b=c%3Dd+e");
        // Without a script, and with the pairs the script read and left alone.
        let body_and_set = [
            (ScriptBody::Text(String::new()), false),
            (ScriptBody::Text(pairs.clone()), true),
        ];
        for (script_body, body_set) in body_and_set {
            let (sent, content_type) = sent_text(&request, &vars, script_body, body_set);
            assert_eq!(sent, pairs);
            assert_eq!(
                content_type.as_deref(),
                Some("application/x-www-form-urlencoded")
            );
        }
        let set = |body: ScriptBody| sent_text(&request, &vars, body, true).0;
        // `req.setBody("grant_type=client_credentials")` replaces the pairs,
        // and so does an object, which is encoded into pairs.
        assert_eq!(
            set(ScriptBody::Text("grant_type=client_credentials".into())),
            "grant_type=client_credentials"
        );
        let form = serde_json::json!({ "grant_type": "client_credentials", "scope": ["a", "b"] });
        assert_eq!(
            set(ScriptBody::Json(form)),
            "grant_type=client_credentials&scope=a&scope=b"
        );
        // A body the script empties is sent empty.
        assert_eq!(set(ScriptBody::Text(String::new())), "");
    }

    #[test]
    fn a_text_body_a_script_sets_replaces_the_stored_one() {
        for (kind, content_type) in [
            (BodyKind::Json, "application/json"),
            (BodyKind::Text, "text/plain"),
            (BodyKind::Xml, "application/xml"),
            (BodyKind::Sparql, "application/sparql-query"),
        ] {
            let mut request = Request::new("Body", "POST");
            request.body_kind = kind;
            request.body_text = "stored".to_string();
            let vars = Vars::new();

            let (sent, type_of) = sent_text(&request, &vars, ScriptBody::default(), false);
            assert_eq!(sent, "stored");
            assert_eq!(type_of.as_deref(), Some(content_type));

            let (sent, _) = sent_text(
                &request,
                &vars,
                ScriptBody::Text("set by the script".into()),
                true,
            );
            assert_eq!(sent, "set by the script");
            // Text a script left alone is not one it set.
            let (sent, _) = sent_text(&request, &vars, ScriptBody::Text("not set".into()), false);
            assert_eq!(sent, "stored");
            // An object goes out as JSON.
            let (sent, _) = sent_text(
                &request,
                &vars,
                ScriptBody::Json(serde_json::json!({ "a": 1 })),
                true,
            );
            assert_eq!(sent, r#"{"a":1}"#);
        }
    }

    #[test]
    fn a_request_without_a_body_sends_the_one_a_script_sets() {
        let mut request = Request::new("Get", "GET");
        request.body_kind = BodyKind::None;
        let vars = Vars::new();

        let body = build_body(
            &request,
            &vars,
            Path::new("."),
            &ScriptBody::default(),
            false,
        )
        .unwrap();
        assert!(body.is_none());
        let (sent, type_of) = sent_text(&request, &vars, ScriptBody::Text("<a/>".into()), true);
        assert_eq!(sent, "<a/>");
        assert_eq!(type_of, None);
        // An object is sent as JSON.
        let (sent, type_of) = sent_text(
            &request,
            &vars,
            ScriptBody::Json(serde_json::json!({ "a": 1 })),
            true,
        );
        assert_eq!(sent, r#"{"a":1}"#);
        assert_eq!(type_of.as_deref(), Some("application/json"));
    }

    #[test]
    fn a_multipart_body_sends_each_part_with_its_type() {
        let mut request = Request::new("Upload", "POST");
        request.body_kind = BodyKind::MultipartForm;
        let mut note = KeyValue::new("note", "a note");
        note.content_type = Some("text/plain".to_string());
        let files = KeyValue::new("files", "@file(./a.png|./b.png) @contentType(image/png)");
        // A type typed into the value goes out with the text before it.
        let typed = KeyValue::new("typed", "hi @contentType(text/x-custom)");
        let mut off = KeyValue::new("off", "not sent");
        off.enabled = false;
        request.body_form = vec![note, files, typed, off, KeyValue::new("", "no name")];
        let vars = Vars::new();

        // A script sees one part per text and per file.
        let parts = script_parts(&request.body_form, &vars);
        let seen: Vec<(&str, &str, &str)> = parts
            .iter()
            .map(|part| (part.name.as_str(), part.kind.as_str(), part.value.as_str()))
            .collect();
        assert_eq!(
            seen,
            vec![
                ("note", "text", "a note"),
                ("files", "file", "./a.png"),
                ("files", "file", "./b.png"),
                ("typed", "text", "hi"),
            ]
        );
        assert_eq!(parts[1].content_type.as_deref(), Some("image/png"));
        assert_eq!(parts[3].content_type.as_deref(), Some("text/x-custom"));

        let root = Path::new("C:/demo");
        let (body, content_type) = build_body(&request, &vars, root, &ScriptBody::default(), false)
            .unwrap()
            .expect("a body is sent");
        let PreparedBody::Multipart(parts) = body else {
            panic!("the body is sent as multipart");
        };
        assert_eq!(content_type, None);
        assert_eq!(parts.len(), 4);
        assert_eq!(parts[0].value.as_deref(), Some("a note"));
        assert_eq!(parts[0].content_type.as_deref(), Some("text/plain"));
        // A file path is relative to the collection root.
        assert_eq!(parts[1].file.as_deref(), Some(root.join("a.png").as_path()));
        assert_eq!(parts[2].file.as_deref(), Some(root.join("b.png").as_path()));
        assert_eq!(parts[3].value.as_deref(), Some("hi"));
        assert_eq!(parts[3].content_type.as_deref(), Some("text/x-custom"));
    }

    #[test]
    fn a_multipart_body_a_script_changes_is_the_one_it_leaves() {
        let mut request = Request::new("Upload", "POST");
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![KeyValue::new("note", "stored")];
        let vars = Vars::new();
        // `req.getBody().push(...)`: the part a script adds is sent, though the
        // script never calls `req.setBody`.
        let mut parts = script_parts(&request.body_form, &vars);
        parts.push(ScriptFormPart {
            name: "file".into(),
            kind: "file".into(),
            value: "./a.png".into(),
            content_type: Some("application/xml".into()),
        });
        let (body, _) = build_body(
            &request,
            &vars,
            Path::new("."),
            &ScriptBody::Multipart(parts),
            false,
        )
        .unwrap()
        .expect("a body is sent");
        let PreparedBody::Multipart(parts) = body else {
            panic!("the body is sent as multipart");
        };
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].value.as_deref(), Some("stored"));
        assert_eq!(
            parts[1].file.as_deref(),
            Some(Path::new(".").join("a.png").as_path())
        );
        assert_eq!(parts[1].content_type.as_deref(), Some("application/xml"));
        // A string a script sets goes out as it is.
        let (sent, _) = sent_text(&request, &vars, ScriptBody::Text("a=1".into()), true);
        assert_eq!(sent, "a=1");
    }

    #[test]
    fn a_file_body_sends_the_first_selected_file() {
        let mut request = Request::new("Upload", "POST");
        request.body_kind = BodyKind::File;
        let mut skipped = KeyValue::new("file", "@file(./old.bin)");
        skipped.enabled = false;
        let selected = KeyValue::new("file", "@file(./data.bin) @contentType(image/png)");
        request.body_form = vec![skipped, selected];
        let vars = Vars::new();
        let root = Path::new("C:/demo");

        let (body, content_type) = build_body(&request, &vars, root, &ScriptBody::default(), false)
            .unwrap()
            .expect("a body is sent");
        let PreparedBody::File { path } = body else {
            panic!("the body is the file");
        };
        assert_eq!(path, root.join("data.bin"));
        assert_eq!(content_type.as_deref(), Some("image/png"));

        // A body a script set takes the file's place; the file still names
        // the type.
        let (sent, type_of) = sent_text(
            &request,
            &vars,
            ScriptBody::Text("set by the script".into()),
            true,
        );
        assert_eq!(sent, "set by the script");
        assert_eq!(type_of.as_deref(), Some("image/png"));

        // Without a selected file the request has no body, and no type of
        // its own: the caller then falls back to the default for a file.
        request.body_form[1].enabled = false;
        let (body, content_type) = build_body(&request, &vars, root, &ScriptBody::default(), false)
            .unwrap()
            .expect("a body is returned");
        assert!(matches!(body, PreparedBody::None));
        assert_eq!(content_type, None);
    }

    /// Collection > Folder (Basic) > Request, for the inheritance tests.
    fn auth_collection() -> Collection {
        use crate::model::{CollectionConfig, ItemKind, RequestDefaults};
        Collection {
            root: std::path::PathBuf::from("C:/demo"),
            config: CollectionConfig {
                version: "1".into(),
                name: "Demo".into(),
                kind: "collection".into(),
                http: None,
                proxy: None,
                client_certificates: None,
                extra: Default::default(),
            },
            defaults: RequestDefaults {
                auth_mode: AuthMode::Bearer,
                auth_fields: vec![KeyValue::new("token", "collection-token")],
                ..RequestDefaults::default()
            },
            items: vec![Item {
                name: "Api".into(),
                path: std::path::PathBuf::from("C:/demo/Api"),
                seq: None,
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    name: "Api".into(),
                    auth_mode: AuthMode::Basic,
                    auth_fields: vec![
                        KeyValue::new("username", "folder-user"),
                        KeyValue::new("password", "folder-pass"),
                    ],
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![Item {
                    name: "Get".into(),
                    path: std::path::PathBuf::from("C:/demo/Api/Get.bru"),
                    seq: None,
                    kind: ItemKind::Request,
                    defaults: RequestDefaults::default(),
                    request: None,
                    children: vec![],
                }],
            }],
            environments: vec![],
        }
    }

    #[test]
    fn inherit_resolves_to_the_nearest_folder_then_the_collection() {
        let collection = auth_collection();
        let request_path = std::path::PathBuf::from("C:/demo/Api/Get.bru");
        let chain = collection.defaults_for(&request_path);
        // A request that inherits says so; the default mode is "none".
        let mut request = Request::new("Get", "GET");
        request.auth_mode = AuthMode::Inherit;

        // The folder defines Basic, so it wins over the collection's Bearer.
        let (mode, fields) = resolve_auth(&collection, &chain, &request);
        assert_eq!(mode, AuthMode::Basic);
        assert_eq!(fields[0].value, "folder-user");

        // An explicit "No Auth" is never overridden by inherited credentials.
        let mut opt_out = Request::new("Get", "GET");
        opt_out.auth_mode = AuthMode::None;
        let (mode, fields) = resolve_auth(&collection, &chain, &opt_out);
        assert_eq!(mode, AuthMode::None);
        assert!(fields.is_empty());

        // A request outside the folder falls back to the collection.
        let elsewhere = std::path::PathBuf::from("C:/demo/Other.bru");
        let chain = collection.defaults_for(&elsewhere);
        let (mode, fields) = resolve_auth(&collection, &chain, &request);
        assert_eq!(mode, AuthMode::Bearer);
        assert_eq!(fields[0].value, "collection-token");
    }

    #[test]
    fn evaluates_the_official_operator_table() {
        // (stored value, actual, expected pass) — one row per operator family.
        let cases: Vec<(&str, Actual, bool)> = vec![
            ("eq 200", actual_number("200"), true),
            ("eq 0.3", actual_number("0.30000000000000004"), false),
            ("eq hello", actual_string("hello"), true),
            ("eq null", Actual::Null, true),
            ("eq null", actual_string("null"), false),
            ("neq 200", actual_number("404"), true),
            ("neq 200", actual_number("200"), false),
            ("gt 100", actual_number("101"), true),
            ("gt 100", actual_string("101"), false),
            ("gte 200", actual_number("200"), true),
            ("lt 500", actual_number("404"), true),
            ("lte 500", actual_number("500"), true),
            ("in 200, 404", actual_number("404"), true),
            ("in [200, 404]", actual_number("500"), false),
            ("notIn 200, 404", actual_number("500"), true),
            ("contains ell", actual_string("hello"), true),
            ("contains 5", actual_number("12345"), false),
            ("notContains xyz", actual_string("hello"), true),
            ("length 5", actual_string("hello"), true),
            (
                "length 2",
                Actual::value(r#"[1,2]"#.to_string(), JsonKind::Array),
                true,
            ),
            ("matches ^hel+o$", actual_string("hello"), true),
            ("matches /^wor.d$/", actual_string("world"), true),
            ("notMatches ^x", actual_string("hello"), true),
            ("startsWith hel", actual_string("hello"), true),
            ("endsWith lo", actual_string("hello"), true),
            ("between 200, 299", actual_number("204"), true),
            ("between 200, 299", actual_number("500"), false),
            ("isEmpty", actual_string(""), true),
            (
                "isEmpty",
                Actual::value(r#"[]"#.to_string(), JsonKind::Array),
                true,
            ),
            ("isEmpty", Actual::Null, true),
            ("isEmpty", actual_string("x"), false),
            ("isEmpty", actual_number("0"), false),
            ("isNotEmpty", actual_string("x"), true),
            ("isNull", Actual::Null, true),
            ("isNull", Actual::Missing, false),
            ("isUndefined", Actual::Missing, true),
            ("isDefined", Actual::Null, true),
            ("isDefined", Actual::Missing, false),
            (
                "isTruthy",
                Actual::value("true".to_string(), JsonKind::Boolean),
                true,
            ),
            ("isTruthy", actual_string("yes"), false),
            (
                "isFalsy",
                Actual::value("false".to_string(), JsonKind::Boolean),
                true,
            ),
            (
                "isJson",
                Actual::value(r#"{"a":1}"#.to_string(), JsonKind::Object),
                true,
            ),
            (
                "isJson",
                Actual::value(r#"{"a":1}"#.to_string(), JsonKind::String),
                true,
            ),
            ("isNumber", actual_number("1.5"), true),
            ("isString", actual_string("1.5"), true),
            (
                "isBoolean",
                Actual::value("true".to_string(), JsonKind::Boolean),
                true,
            ),
            (
                "isArray",
                Actual::value("[]".to_string(), JsonKind::Array),
                true,
            ),
        ];
        for (value, actual, expected) in cases {
            let (operator, operand) = Operator::parse(value);
            let (passed, _error) = evaluate_check(&actual, operator, operand);
            assert_eq!(passed, expected, "case {value:?} on {:?}", actual.text());
        }
    }

    #[test]
    fn unknown_operators_fall_back_to_eq_like_the_official_engine() {
        let (operator, operand) = Operator::parse("foo bar");
        assert_eq!(operator, Operator::Eq);
        assert_eq!(operand, "foo bar");
        let (passed, _) = evaluate_check(&actual_string("foo bar"), operator, operand);
        assert!(passed);
    }

    #[test]
    fn numeric_comparison_failures_explain_themselves() {
        let (passed, error) = evaluate_check(&actual_string("ok"), Operator::Gt, "100");
        assert!(!passed);
        let error = error.expect("error explains the failure");
        assert!(error.contains("not a number"), "{error}");
    }

    #[test]
    fn bracket_paths_and_negative_indices_resolve() {
        let value: serde_json::Value =
            serde_json::from_str(r#"{"items":[{"id":7},{"id":8}], "tag": "x"}"#).unwrap();
        let segments = vars::split_json_path("items[0].id");
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        assert_eq!(
            vars::json_path(&value, &segments).map(vars::value_to_string),
            Some("7".to_string())
        );
        let segments = vars::split_json_path(r#"items[-1]["id"]"#);
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        assert_eq!(
            vars::json_path(&value, &segments).map(vars::value_to_string),
            Some("8".to_string())
        );
    }

    #[test]
    fn missing_paths_drive_the_undefined_operators() {
        let response = HttpResponse {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body: Vec::new(),
            text: String::new(),
            duration_ms: 0,
            final_url: String::new(),
            events: Vec::new(),
            truncated: false,
            timeline: ResponseTimeline {
                dns_ms: 0,
                tcp_ms: 0,
                wait_ms: 0,
                download_ms: 0,
            },
        };
        let actual = resolve_response_value("res.body.missing.deep", &response, None);
        let (passed, _) = evaluate_check(&actual, Operator::IsUndefined, "");
        assert!(passed);
        let (passed, _) = evaluate_check(&actual, Operator::IsDefined, "");
        assert!(!passed);
        let (passed, _) = evaluate_check(&actual, Operator::Eq, "anything");
        assert!(!passed);
    }

    #[test]
    fn parses_csv_escapes_and_quoted_newlines() {
        let rows = parse_csv_rows("name,note\nalice,\"line1\nline2\"\nbob,\"say \"\"hi\"\"\"\r\n")
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][0], ("name".to_string(), "alice".to_string()));
        assert_eq!(rows[0][1], ("note".to_string(), "line1\nline2".to_string()));
        assert_eq!(rows[1][1], ("note".to_string(), "say \"hi\"".to_string()));
    }

    #[test]
    fn parses_csv_without_trailing_newline_and_skips_blank_rows() {
        let rows = parse_csv_rows("a,b\n\n1,2").unwrap();
        assert_eq!(
            rows,
            vec![vec![
                ("a".to_string(), "1".to_string()),
                ("b".to_string(), "2".to_string())
            ]]
        );
    }

    #[test]
    fn strips_the_bom_from_the_first_column() {
        let rows = parse_csv_rows("\u{FEFF}id,val\n7,x\n").unwrap();
        assert_eq!(rows[0][0].0, "id");
    }

    #[test]
    fn rejects_unterminated_quotes() {
        assert!(parse_csv_rows("a,b\n\"oops\n1,2\n").is_err());
    }
}
