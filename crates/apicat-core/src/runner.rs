//! Builds and runs requests with inheritance, variables, scripts, assertions and tests.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;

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
    /// The application HTTP version preference (`auto` / `1.1` / `2`), used
    /// when the collection leaves the version to inherit.
    pub http_version: Option<String>,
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
    /// The requests the runner's selection panel ticked, in the order it lists
    /// them. Empty runs every request of the target. A path the target does
    /// not cover is ignored, so a stale selection never runs a request outside
    /// the folder that was opened.
    pub selected_paths: Vec<PathBuf>,
    /// How many requests may be in flight at once (APICat extension; the
    /// official runner is always sequential). `1` keeps the official order and
    /// semantics; above that each batch of requests runs in parallel threads,
    /// which starts every request of a batch from the variables the pass
    /// began with and drops the delay, `setNextRequest` and `stopExecution`
    /// behaviour between them.
    pub concurrency: u32,
    /// Receives server-sent events while a streaming response is consumed.
    pub on_event: Option<crate::sse::EventSink>,
    /// Receives the response body text while it downloads, so the UI can draw
    /// the response as it arrives.
    pub on_body: Option<crate::http::BodySink>,
    /// Set to true to ask the running request to abort itself.
    pub cancel: Option<Arc<AtomicBool>>,
    /// Save response cookies into the collection jar, matching the official
    /// "Store Cookies automatically" preference.
    pub store_cookies: bool,
    /// Send cookies from the collection jar, matching the official "Send
    /// Cookies automatically" preference.
    pub send_cookies: bool,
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
            http_version: None,
            recursive: true,
            iterations: 1,
            data_file: None,
            runtime_vars: Vec::new(),
            prompt_vars: Vec::new(),
            include_tags: Vec::new(),
            exclude_tags: Vec::new(),
            selected_paths: Vec::new(),
            concurrency: 1,
            on_event: None,
            on_body: None,
            cancel: None,
            store_cookies: true,
            send_cookies: true,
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
    /// Set by `bru.runner.stopExecution()` in a script.
    pub stop_run: bool,
    /// Set by `bru.setNextRequest(name)` / `bru.runner.setNextRequest(name)`.
    pub next_request: Option<String>,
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
        stop_run: false,
        next_request: None,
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
        stop_run: false,
        next_request: None,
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
        stop_run: false,
        next_request: None,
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

/// The requests a target covers, in the order the runner lists them: the whole
/// collection, one folder (recursively or one level only) or a single request
/// file.
fn resolve_targets<'a>(collection: &'a Collection, path: &Path, recursive: bool) -> Vec<&'a Item> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let root = std::fs::canonicalize(&collection.root).unwrap_or_else(|_| collection.root.clone());
    if target == root {
        if recursive {
            all_requests(collection)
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
                if recursive {
                    found.extend(requests_in(item));
                } else if item.is_folder() {
                    found.extend(item.children.iter().filter(|child| !child.is_folder()));
                } else {
                    found.push(item);
                }
            }
        }
        if found.is_empty() {
            found = all_requests(collection)
                .into_iter()
                .filter(|item| {
                    let item_path =
                        std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
                    if recursive {
                        item_path.starts_with(&target)
                    } else {
                        item_path.parent() == Some(target.as_path())
                    }
                })
                .collect();
        }
        found
    } else {
        all_requests(collection)
            .into_iter()
            .filter(|item| {
                let item_path =
                    std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone());
                item_path == target
            })
            .collect()
    }
}

/// A request the runner's selection panel lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerTarget {
    pub name: String,
    pub method: String,
    pub path: PathBuf,
    /// The folder under the collection root, `/`-separated; empty at the root.
    pub folder: String,
}

/// The folder path shown beside a request name in the selection panel.
fn folder_of(root: &Path, path: &Path) -> String {
    let parent = path.parent().unwrap_or(path);
    let relative = parent.strip_prefix(root).unwrap_or(Path::new(""));
    relative
        .to_string_lossy()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

/// The requests a target offers to the runner's selection panel, in the order
/// a run without a selection would take them.
pub fn list_targets(path: &Path, recursive: bool) -> Result<Vec<RunnerTarget>, RunError> {
    if !path.exists() {
        return Err(RunError::PathNotFound(path.display().to_string()));
    }
    let collection = load_collection(path).map_err(RunError::Other)?;
    let items = resolve_targets(&collection, path, recursive);
    if items.is_empty() && path.is_file() {
        // A single .bru outside a collection is its own one-request run.
        let text = std::fs::read_to_string(path).map_err(|error| RunError::Other(error.into()))?;
        let request = crate::bru::parse_request(&text);
        return Ok(vec![RunnerTarget {
            name: request.name.clone(),
            method: request.method.clone(),
            path: path.to_path_buf(),
            folder: String::new(),
        }]);
    }
    Ok(items
        .iter()
        .filter_map(|item| {
            let request = item.request.as_ref()?;
            Some(RunnerTarget {
                name: item.name.clone(),
                method: request.method.clone(),
                path: item.path.clone(),
                folder: folder_of(&collection.root, &item.path),
            })
        })
        .collect())
}

/// The panel's selection applied to a target's requests: the chosen ones in
/// the panel's order. A path the target does not cover is ignored.
fn selected_targets<'a>(targets: Vec<&'a Item>, selected: &[PathBuf]) -> Vec<&'a Item> {
    if selected.is_empty() {
        return targets;
    }
    let canonical: Vec<PathBuf> = targets
        .iter()
        .map(|item| std::fs::canonicalize(&item.path).unwrap_or_else(|_| item.path.clone()))
        .collect();
    let mut ordered: Vec<&Item> = Vec::with_capacity(selected.len());
    for path in selected {
        let wanted = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
        let Some(index) = canonical.iter().position(|candidate| *candidate == wanted) else {
            continue;
        };
        let item = targets[index];
        if !ordered.iter().any(|kept| kept.path == item.path) {
            ordered.push(item);
        }
    }
    ordered
}

/// One slot of a parallel pass: a request already decided (skipped with a
/// note) or one still to run.
enum Planned<'a> {
    Done(RequestRun),
    Todo(&'a Item, &'a Request),
}

/// A placeholder for a request whose thread died before producing a result.
fn errored_run(item: &Item, request: &Request, message: &str, iteration: u32) -> RequestRun {
    let mut run = cancelled_run(item, request, iteration);
    run.skipped = false;
    run.error = Some(message.to_string());
    run
}

/// Runs one pass over the targets with several requests in flight: an APICat
/// extension, as the official runner is always sequential. Every request of a
/// batch starts from the variables the pass began with, so a `bru.setVar` of
/// one request is not visible to the ones running beside it; the delay,
/// `setNextRequest` and `stopExecution` only apply to a sequential run. The
/// results stay in target order and the batch stops after the first failing
/// batch when `bail` is set.
fn run_concurrent_pass(
    collection: &Collection,
    targets: &[&Item],
    options: &RunOptions,
    runtime: &Vars,
    data: &[(String, String)],
    iteration: u32,
    concurrency: usize,
) -> (Vec<RequestRun>, bool) {
    let mut plan: Vec<Planned> = Vec::with_capacity(targets.len());
    for item in targets {
        let Some(request) = item.request.as_ref() else {
            continue;
        };
        if !tags_allowed(
            &effective_tags(collection, item, request),
            &options.include_tags,
            &options.exclude_tags,
        ) {
            continue;
        }
        if !vars::prompt_variables_of_request(request).is_empty() {
            plan.push(Planned::Done(prompt_skipped_run(
                request, &item.path, iteration,
            )));
            continue;
        }
        if request.is_websocket() {
            plan.push(Planned::Done(websocket_skipped_run(
                request, &item.path, iteration,
            )));
            continue;
        }
        if options.tests_only && !has_executable_tests(collection, item, request) {
            continue;
        }
        plan.push(Planned::Todo(item, request));
    }
    let todo: Vec<usize> = plan
        .iter()
        .enumerate()
        .filter_map(|(index, planned)| matches!(planned, Planned::Todo(..)).then_some(index))
        .collect();
    let mut at = 0usize;
    let mut stop = false;
    while at < todo.len() {
        // A cancel ends the batch: the requests that never started are listed
        // as skipped, as a sequential run lists them.
        if batch_cancelled(options) {
            for &slot in &todo[at..] {
                let (item, request) = match &plan[slot] {
                    Planned::Todo(item, request) => (*item, *request),
                    Planned::Done(_) => continue,
                };
                plan[slot] = Planned::Done(cancelled_run(item, request, iteration));
            }
            break;
        }
        let end = (at + concurrency).min(todo.len());
        let chunk = &todo[at..end];
        let mut produced: Vec<(usize, RequestRun)> = Vec::with_capacity(chunk.len());
        std::thread::scope(|scope| {
            let mut handles = Vec::with_capacity(chunk.len());
            for &slot in chunk {
                let (item, request) = match &plan[slot] {
                    Planned::Todo(item, request) => (*item, *request),
                    Planned::Done(_) => continue,
                };
                let seed = runtime.clone();
                let handle = scope.spawn(move || {
                    let mut runtime = seed;
                    execute_request(
                        collection,
                        &item.path,
                        request,
                        options.environment.as_deref(),
                        &options.env_overrides,
                        options,
                        &mut runtime,
                        data,
                        iteration,
                        "runner",
                    )
                });
                handles.push((slot, item, request, handle));
            }
            for (slot, item, request, handle) in handles {
                let run = match handle.join() {
                    Ok(run) => run,
                    Err(_) => errored_run(
                        item,
                        request,
                        "the request thread stopped unexpectedly",
                        iteration,
                    ),
                };
                produced.push((slot, run));
            }
        });
        for (slot, run) in produced {
            plan[slot] = Planned::Done(run);
        }
        // `bail` and stopExecution end the batch, decided in target order.
        for &slot in chunk {
            if let Planned::Done(run) = &plan[slot] {
                if (options.bail && !run.success) || run.stop_run {
                    stop = true;
                }
            }
        }
        at = end;
        if stop {
            break;
        }
    }
    let runs = plan
        .into_iter()
        .filter_map(|planned| match planned {
            Planned::Done(run) => Some(run),
            Planned::Todo(..) => None,
        })
        .collect();
    (runs, stop)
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
    let targets = selected_targets(
        resolve_targets(&collection, path, options.recursive),
        &options.selected_paths,
    );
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
                    "runner",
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
    let concurrency = options.concurrency.max(1) as usize;
    'passes: for _pass in 0..iterations {
        for row_index in 0..row_count {
            let data = data_rows.get(row_index).cloned().unwrap_or_default();
            passed_runs += 1;
            // Above one request at a time the pass runs in parallel batches,
            // which has no room for request-to-request jumps or the delay.
            if concurrency > 1 {
                let (mut batch, stop) = run_concurrent_pass(
                    &collection,
                    &targets,
                    options,
                    &runtime,
                    &data,
                    passed_runs,
                    concurrency,
                );
                runs.append(&mut batch);
                if stop {
                    break 'passes;
                }
                continue;
            }
            let mut index = 0usize;
            let mut jumps = 0usize;
            while index < targets.len() {
                let item = targets[index];
                index += 1;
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
                    "runner",
                );
                let stop = (options.bail && !run.success) || run.stop_run;
                let next_request = run.next_request.clone();
                runs.push(run);
                if stop {
                    break 'passes;
                }
                if let Some(name) = next_request {
                    if jumps < 10000 {
                        if let Some(position) = targets.iter().position(|target| {
                            target
                                .request
                                .as_ref()
                                .is_some_and(|request| request.name == name)
                        }) {
                            jumps += 1;
                            index = position;
                        }
                    }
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
        "standalone",
    )
}

/// The effective HTTP options for one request, shared by the runner and the
/// desktop app.
pub fn http_options_for(
    collection: &Collection,
    path: &Path,
    request: &Request,
    options: &RunOptions,
) -> HttpOptions {
    let follow_redirects = request
        .follow_redirects
        .or(options.follow_redirects)
        .unwrap_or(true);
    // Official sender: followRedirects=false forces zero redirects; otherwise
    // the request's maxRedirects (default 5) limits the chain, and the last
    // redirect response itself is returned once the limit is reached.
    let max_redirects = if follow_redirects {
        request.max_redirects.unwrap_or(5)
    } else {
        0
    };
    // The timeout inherits the application preference (default 0 = no
    // timeout) when the request has no value or writes `inherit`.
    let timeout_ms = if request.timeout_inherit {
        options.timeout_ms.unwrap_or(0)
    } else {
        request.timeout_ms.or(options.timeout_ms).unwrap_or(0)
    };
    // NTLM authenticates the connection itself and always uses HTTP/1.1;
    // otherwise the collection setting wins over the application preference,
    // which defaults to HTTP/1.1 like the official app.
    let chain = collection.defaults_for(path);
    let (auth_mode, _) = resolve_auth(collection, &chain, request);
    let http_version = if auth_mode == AuthMode::Ntlm {
        "1.1".to_string()
    } else {
        collection_http_version(collection, options)
    };
    HttpOptions {
        timeout_ms,
        follow_redirects,
        max_redirects,
        // A request that sets its own verifyTls wins; otherwise the global
        // preference decides, off by default for intranet self-signed
        // certificates.
        verify_tls: request.verify_tls.unwrap_or(options.verify_tls),
        insecure: options.insecure,
        proxy: collection.config.proxy.clone(),
        client_certificates: collection.config.client_certificates.clone(),
        collection_root: Some(collection.root.clone()),
        http_version: Some(http_version),
        forward_authorization_header: request.forward_authorization_header.unwrap_or(true),
        omit_headers: request.omit_headers.clone(),
        cancel: options.cancel.clone(),
        store_cookies: options.store_cookies,
        send_cookies: options.send_cookies,
        ..HttpOptions::default()
    }
}

/// The HTTP version a collection's requests use when the request inherits it:
/// the collection setting wins over the application preference, which defaults
/// to HTTP/1.1 like the official app.
fn collection_http_version(collection: &Collection, options: &RunOptions) -> String {
    collection
        .config
        .http_version()
        .map(str::to_string)
        .or_else(|| {
            options
                .http_version
                .as_deref()
                .and_then(crate::model::normalize_http_version)
                .map(str::to_string)
        })
        .unwrap_or_else(|| "1.1".to_string())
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
    let script_req = initial_script_request(collection, &chain, request, &vars, "standalone");
    let mut prepared = prepare_request(request, &chain, collection, &vars, &script_req, options)?;
    // Several request header rows may name subprotocols; join them as the
    // official prepareWsRequest collects its raw headers.
    let protocols: Vec<String> = request
        .headers
        .iter()
        .filter(|header| {
            header.enabled && header.key.eq_ignore_ascii_case("sec-websocket-protocol")
        })
        .flat_map(|header| {
            vars::interpolate(&header.value, &vars)
                .split(',')
                .map(str::trim)
                .filter(|protocol| !protocol.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    if !protocols.is_empty() {
        upsert_header(
            &mut prepared.headers,
            "Sec-WebSocket-Protocol",
            &protocols.join(", "),
        );
    }
    // An unresolved variable would only fail later, inside the HTTP layer,
    // with a message about URI characters; name the actual problem instead.
    if prepared.url.contains("{{") {
        anyhow::bail!(
            "the URL still has unresolved variables: {} (check the active environment)",
            prepared.url
        );
    }
    // The official WS settings fall back to the Preferences timeout when the
    // request does not set one (or inherits it).
    let timeout_ms = if request.timeout_inherit {
        options.timeout_ms
    } else {
        request.timeout_ms.or(options.timeout_ms)
    };
    Ok(crate::ws::WsConnectOptions {
        url: prepared.url,
        headers: prepared.headers,
        keep_alive_ms: request.keep_alive_ms.unwrap_or(0),
        timeout_ms,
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
    // A JSON message escapes dynamic variable values, like the official
    // WebSocket interpolation does for valid JSON message content.
    if serde_json::from_str::<serde_json::Value>(content).is_ok() {
        vars::interpolate_json(content, &vars)
    } else {
        vars::interpolate(content, &vars)
    }
}

fn enabled_var_map(rows: &[KeyValue]) -> std::collections::HashMap<String, String> {
    rows.iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| (row.key.clone(), row.value.clone()))
        .collect()
}

/// The script-facing variable scopes and global environment of one request.
fn build_script_globals(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
    environment: Option<&crate::model::Environment>,
    globals: Option<&crate::model::Environment>,
    runtime: &Vars,
    options: &RunOptions,
) -> script::ScriptGlobals {
    let mut folder_vars = std::collections::HashMap::new();
    for defaults in chain {
        folder_vars.extend(enabled_var_map(&defaults.vars_pre));
    }
    script::ScriptGlobals {
        name: globals.map(|env| env.name.clone()),
        vars: globals
            .map(|env| enabled_var_map(&env.vars))
            .unwrap_or_default(),
        env_name: environment.map(|env| env.name.clone()),
        env_vars: environment
            .map(|env| enabled_var_map(&env.vars))
            .unwrap_or_default(),
        runtime_vars: runtime
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        collection_vars: enabled_var_map(&collection.defaults.vars_pre),
        folder_vars,
        request_vars: enabled_var_map(&request.vars_pre),
        collection_name: collection.name().to_string(),
        cookies: crate::cookies::list(&collection.root),
        // `bru.sendRequest` sends with the collection's proxy and client
        // certificates and the app's TLS policy, never with the settings of
        // the request being run — the official `certsAndProxyConfig`.
        http: script::ScriptHttp {
            proxy: collection.config.proxy.clone(),
            client_certificates: collection.config.client_certificates.clone(),
            verify_tls: options.verify_tls,
            insecure: options.insecure,
            http_version: Some(collection_http_version(collection, options)),
            collection_root: Some(collection.root.clone()),
        },
    }
}

/// The request snapshot a pre-request script starts from. Like the official
/// app, pre-request scripts run before variable interpolation: `req.getUrl()`
/// and `req.getBody()` see the stored placeholders, and values set through
/// `bru.setEnvVar`/`bru.setVar` are interpolated into the request afterwards.
fn initial_script_request(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
    _vars: &Vars,
    execution_mode: &str,
) -> ScriptRequest {
    let (auth_mode, _) = resolve_auth(collection, chain, request);
    ScriptRequest {
        method: request.method.clone(),
        url: request.url.clone(),
        headers: effective_headers_raw(collection, chain, request),
        body: raw_script_body(request),
        body_set: false,
        name: request.name.clone(),
        tags: request.tags.clone(),
        path_params: request
            .path_params
            .iter()
            .map(|row| script::ScriptPathParam {
                name: row.key.clone(),
                value: row.value.clone(),
                kind: "path".to_string(),
                enabled: row.enabled,
            })
            .collect(),
        auth_mode: auth_mode.token().to_string(),
        timeout_ms: request.timeout_ms,
        max_redirects: request.max_redirects,
        headers_to_delete: Vec::new(),
        execution_mode: execution_mode.to_string(),
    }
}

/// Effective headers with their stored values, before interpolation.
fn effective_headers_raw(
    collection: &Collection,
    chain: &[&crate::model::RequestDefaults],
    request: &Request,
) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut push = |name: &str, value: &str| {
        if let Some(existing) = rows
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
        {
            existing.1 = value.to_string();
        } else {
            rows.push((name.to_string(), value.to_string()));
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

/// The body a pre-request script reads before interpolation: JSON has its
/// comments removed like the official `decomment`, while `{{vars}}` stay.
fn raw_script_body(request: &Request) -> ScriptBody {
    match request.body_kind {
        BodyKind::Json => ScriptBody::Text(crate::theme::strip_json_comments(&request.body_text)),
        BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            ScriptBody::Text(request.body_text.clone())
        }
        BodyKind::FormUrlEncoded => {
            ScriptBody::Text(form_body_text(&request.body_form, &Vars::new()))
        }
        BodyKind::MultipartForm => {
            ScriptBody::Multipart(script_parts(&request.body_form, &Vars::new()))
        }
        BodyKind::File | BodyKind::None => ScriptBody::default(),
    }
}

/// Applies a script's `res.setBody(...)` to the response the runner keeps,
/// the next scripts and the response pane.
fn apply_script_response(
    outcome: &script::ScriptOutcome,
    response: &mut HttpResponse,
    script_response: &mut ScriptResponse,
    parsed_json: &mut Option<serde_json::Value>,
) {
    let Some(body) = &outcome.response_body else {
        return;
    };
    let text = match body {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    response.body = text.as_bytes().to_vec();
    response.text = text.clone();
    script_response.body = body.clone();
    script_response.body_text = text;
    script_response.size = response.body.len();
    *parsed_json = match body {
        serde_json::Value::String(_) => serde_json::from_str(&script_response.body_text).ok(),
        other => Some(other.clone()),
    };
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
    execution_mode: &str,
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
        stop_run: false,
        next_request: None,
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
    // Scripts read and write the active global environment and the variable
    // scopes through the `bru.*Var` family; writes land back in the stores.
    let mut script_globals = build_script_globals(
        collection,
        &chain,
        request,
        env,
        globals.as_ref(),
        runtime,
        options,
    );

    // Pre-request scripts run against an interpolated view of the request, and can change it.
    let mut script_req = initial_script_request(collection, &chain, request, &vars, execution_mode);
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
                let errors = outcome.errors.clone();
                apply_script_outcome(
                    &mut vars,
                    runtime,
                    &mut run,
                    &mut script_req,
                    &mut script_globals,
                    outcome,
                    true,
                    Some(&collection.root),
                );
                if !errors.is_empty() {
                    // A pre-request script error aborts the request: the
                    // official runner sends nothing and reports the error.
                    run.error = Some(format!("pre-request script error: {}", errors.join("; ")));
                    return run;
                }
                if run.skipped {
                    return run;
                }
            }
            Err(error) => {
                run.error = Some(format!("pre-request script error: {error}"));
                return run;
            }
        }
    }

    let prepared = match prepare_request(request, &chain, collection, &vars, &script_req, options) {
        Ok(prepared) => prepared,
        Err(error) => {
            run.error = Some(format!("building request: {error:#}"));
            return run;
        }
    };
    run.method = prepared.method.clone();
    run.url = prepared.url.clone();
    run.sent_headers = prepared.headers.clone();
    run.sent_body = prepared.body.body_text();
    let mut http_options = http_options_for(collection, path, request, options);
    // `req.setTimeout` / `req.setMaxRedirects` in a pre-request script.
    if let Some(timeout) = script_req.timeout_ms {
        http_options.timeout_ms = timeout;
    }
    if http_options.follow_redirects {
        if let Some(max_redirects) = script_req.max_redirects {
            http_options.max_redirects = max_redirects;
        }
    }
    let sinks = crate::http::StreamSinks {
        events: options.on_event.as_deref(),
        body: options.on_body.as_deref(),
    };
    let mut response = match http::send_with_events(&prepared, &http_options, sinks) {
        Ok(response) => response,
        Err(error) => {
            run.error = Some(format!("request failed: {error:#}"));
            return run;
        }
    };
    run.status = Some(response.status);
    run.status_text = response.status_text.clone();
    run.duration_ms = response.duration_ms;
    run.response_size = response.body.len();
    run.url = response.final_url.clone();
    // The response's Set-Cookie headers were stored in the collection jar by
    // the HTTP layer; refresh the script view before the captured variables
    // and post-response scripts read `bru.cookies`.
    if options.store_cookies {
        script_globals.cookies = crate::cookies::list(&collection.root);
    }

    let mut parsed_json = serde_json::from_slice::<serde_json::Value>(&response.body).ok();
    let mut script_response = ScriptResponse {
        status: response.status,
        status_text: response.status_text.clone(),
        headers: response.headers.clone(),
        body: parsed_json.clone().unwrap_or(serde_json::Value::Null),
        body_text: response.text.clone(),
        response_time_ms: response.duration_ms,
        size: response.body.len(),
        url: response.final_url.clone(),
        data_buffer: base64::engine::general_purpose::STANDARD.encode(&response.body),
    };
    let mut script_req_final = ScriptRequest {
        method: prepared.method.clone(),
        url: prepared.url.clone(),
        headers: prepared.headers.clone(),
        body: ScriptBody::Text(prepared.body.body_text()),
        body_set: false,
        name: request.name.clone(),
        tags: request.tags.clone(),
        path_params: script_req.path_params.clone(),
        auth_mode: script_req.auth_mode.clone(),
        timeout_ms: script_req.timeout_ms,
        max_redirects: script_req.max_redirects,
        headers_to_delete: script_req.headers_to_delete.clone(),
        execution_mode: script_req.execution_mode.clone(),
    };

    // Variables captured from the response, such as token: $res.body.token,
    // run before the post-response script, as in the official runPostResponse.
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
    // The captured variables become runtime variables for the scripts below.
    script_globals.runtime_vars = runtime
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();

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
                apply_script_response(
                    &outcome,
                    &mut response,
                    &mut script_response,
                    &mut parsed_json,
                );
                apply_script_outcome(
                    &mut vars,
                    runtime,
                    &mut run,
                    &mut script_req_final,
                    &mut script_globals,
                    outcome,
                    false,
                    Some(&collection.root),
                );
            }
            Err(error) => run.logs.push(format!("script error: {error}")),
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
                apply_script_response(
                    &outcome,
                    &mut response,
                    &mut script_response,
                    &mut parsed_json,
                );
                apply_script_outcome(
                    &mut vars,
                    runtime,
                    &mut run,
                    &mut script_req_final,
                    &mut script_globals,
                    outcome,
                    false,
                    Some(&collection.root),
                );
            }
            Err(error) => run.logs.push(format!("tests error: {error}")),
        }
    }

    run.success = run.assertion_failures() == 0
        && run.test_failures() == 0
        && run.error.is_none()
        && run.logs.iter().all(|l| {
            !l.starts_with("script error")
                && !l.starts_with("tests error")
                && !l.starts_with("cookie update error")
        });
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
    allow_skip: bool,
    cookie_root: Option<&Path>,
) {
    apply_global_updates(script_globals, &outcome);
    run.logs.extend(outcome.logs);
    for error in &outcome.errors {
        run.logs.push(format!("script error: {error}"));
    }
    for test in &outcome.tests {
        run.tests.push(test.clone());
        if !test.passed {
            run.logs.push(format!(
                "test failed: {} {}",
                test.name,
                test.error.clone().unwrap_or_default()
            ));
        }
    }
    // Runtime variables (`bru.setVar`).
    for (key, value) in &outcome.vars {
        vars.insert(key.clone(), value.clone());
        runtime.insert(key.clone(), value);
        script_globals
            .runtime_vars
            .insert(key.clone(), value.clone());
    }
    for key in &outcome.remove_vars {
        if let Some(name) = key.strip_prefix("env:") {
            vars.remove(name);
            runtime.remove(name);
            script_globals.env_vars.remove(name);
        } else {
            vars.remove(key);
            runtime.remove(key);
            script_globals.runtime_vars.remove(key);
        }
    }
    // Environment variables (`bru.setEnvVar`): visible to the rest of this
    // request's scripts and interpolation, as the official environment update.
    for (key, value) in &outcome.env_vars {
        vars.insert(key.clone(), value.clone());
        script_globals.env_vars.insert(key.clone(), value.clone());
    }
    for key in &outcome.env_remove {
        vars.remove(key);
        script_globals.env_vars.remove(key);
    }
    // Collection variables (`bru.setCollectionVar`).
    for (key, value) in &outcome.collection_vars {
        vars.insert(key.clone(), value.clone());
        script_globals
            .collection_vars
            .insert(key.clone(), value.clone());
    }
    for key in &outcome.collection_vars_remove {
        vars.remove(key);
        script_globals.collection_vars.remove(key);
    }
    if let Some(updated) = outcome.request {
        // The script's `req.setTimeout` / `req.setMaxRedirects` only matter
        // when the script changed them from the request's own values. The
        // execution mode is not part of the script's request snapshot.
        let execution_mode = script_req.execution_mode.clone();
        *script_req = updated;
        script_req.execution_mode = execution_mode;
    }
    if outcome.stop {
        run.stop_run = true;
    }
    // skipRequest takes effect only in a pre-request script, as the official
    // runner documents and enforces.
    if outcome.skip && allow_skip {
        run.skipped = true;
    }
    if outcome.next_request_stop {
        // `bru.setNextRequest(null)` ends the run after this request.
        run.next_request = None;
        run.stop_run = true;
    } else if outcome.next_request.is_some() {
        run.next_request = outcome.next_request;
    }
    if !outcome.cookie_changes.is_empty() {
        if let Some(root) = cookie_root {
            if let Err(error) = crate::cookies::apply_changes(root, &outcome.cookie_changes) {
                run.logs.push(format!("cookie update error: {error}"));
            }
            crate::http::reload_cookie_jars(&crate::cookies::path(root));
            script_globals.cookies = crate::cookies::list(root);
        }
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
    chain: &'a [&'a crate::model::RequestDefaults],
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

/// The extra auth sections (`auth:oauth2:additional_params:*`) of the same
/// source whose auth [resolve_auth] returns.
fn resolve_extra_auth<'a>(
    collection: &'a Collection,
    chain: &'a [&'a crate::model::RequestDefaults],
    request: &'a Request,
) -> &'a [(String, Vec<KeyValue>)] {
    if request.auth_mode != AuthMode::Inherit {
        return &request.extra_auth;
    }
    for defaults in chain.iter().rev() {
        if defaults.auth_mode != AuthMode::Inherit {
            return &defaults.extra_auth;
        }
    }
    &collection.defaults.extra_auth
}

/// Reads the official OAuth2 additional-parameter sections out of an extra
/// auth block, interpolating names and values.
fn oauth2_additional_params(
    extra: &[(String, Vec<KeyValue>)],
    vars: &Vars,
) -> http::OAuth2AdditionalParams {
    let rows = |token: &str| -> Vec<(String, String)> {
        extra
            .iter()
            .filter(|(name, _)| name == token)
            .flat_map(|(_, fields)| {
                fields
                    .iter()
                    .filter(|field| field.enabled && !field.key.is_empty())
                    .map(|field| {
                        (
                            vars::interpolate(&field.key, vars),
                            vars::interpolate(&field.value, vars),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    http::OAuth2AdditionalParams {
        token_headers: rows("oauth2:additional_params:access_token_req:headers"),
        token_query: rows("oauth2:additional_params:access_token_req:queryparams"),
        token_body: rows("oauth2:additional_params:access_token_req:body"),
        refresh_headers: rows("oauth2:additional_params:refresh_token_req:headers"),
        refresh_query: rows("oauth2:additional_params:refresh_token_req:queryparams"),
        refresh_body: rows("oauth2:additional_params:refresh_token_req:body"),
    }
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
    url_text = crate::urls::substitute_path_params(&url_text, &request.path_params, vars);
    if request.is_websocket() {
        // The official app lets a socket URL omit the scheme: a local host
        // gets ws:// and any other host wss://.
        url_text = crate::ws::normalize_url(&url_text);
    } else {
        // The official prepareRequestAfterScript: the scheme must be present
        // before encoding and parsing; schemeless URLs go over plain HTTP.
        if !url_text.trim().is_empty() && !crate::urls::has_explicit_scheme(&url_text) {
            url_text = format!("http://{url_text}");
        }
        if request.encode_url.unwrap_or(false) {
            url_text = crate::urls::encode_url(&url_text);
        }
        // Backwards compatibility with requests saved by earlier APICAT
        // builds, which kept the query rows only in `params:query` and left
        // the URL bare. Official files mirror the query in the URL, so only
        // a URL without any query falls back to the table.
        let (base, query) = crate::urls::split_on_first_outside_templates(&url_text, '?');
        if query.is_empty() && base == url_text && !request.query.is_empty() {
            let pairs: Vec<(String, String)> = request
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
            if !pairs.is_empty() {
                let encoded = url::form_urlencoded::Serializer::new(String::new())
                    .extend_pairs(pairs)
                    .finish();
                url_text.push('?');
                url_text.push_str(&encoded);
            }
        }
    }
    let mut url = url::Url::parse(&url_text)
        .map_err(|error| anyhow::anyhow!("invalid URL {url_text}: {error}"))?;
    let mut prepared = PreparedRequest::new(method, url.as_str());
    // The pre-request script starts from the effective headers (collection,
    // folder and request) and returns them changed or unchanged; an emptied
    // set stays empty instead of falling back to the original headers.
    let mut headers: Vec<(String, String)> = script_req
        .headers
        .iter()
        .map(|(name, value)| (name.clone(), vars::interpolate(value, vars)))
        .collect();
    let (auth_mode, auth_fields) = resolve_auth(collection, chain, request);
    if auth_mode == AuthMode::ApiKey {
        let key = auth_field(&auth_fields, "key", vars);
        let value = auth_field(&auth_fields, "value", vars);
        let placement = auth_field(&auth_fields, "placement", vars);
        if !key.is_empty() {
            if placement.eq_ignore_ascii_case("queryparams") {
                // `URLSearchParams.set`: replaces an existing key of the same
                // name rather than appending a duplicate.
                url = crate::urls::url_with_query_param(&url, &key, &value);
            } else {
                upsert_header(&mut headers, &key, &value);
            }
        }
    }
    for (name, value) in &headers {
        prepared.header(name.clone(), value.clone());
    }
    prepared.url = url.to_string();
    if !request.is_websocket() {
        // The official runtime adds its default headers before auth signs
        // the request; WebSocket handshakes carry only their own headers.
        // Headers a script deleted are never added back as defaults.
        let mut omit_headers = request.omit_headers.clone();
        omit_headers.extend(script_req.headers_to_delete.iter().cloned());
        let defaults = HttpOptions {
            omit_headers,
            ..HttpOptions::default()
        };
        http::add_default_headers(&mut prepared.headers, &defaults);
    }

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
            // Official Bruno always writes `Basic base64(user:pass)`, even
            // when the fields are blank.
            let username = auth_field(&auth_fields, "username", vars);
            let password = auth_field(&auth_fields, "password", vars);
            let token =
                base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
            upsert_header(
                &mut prepared.headers,
                "Authorization",
                &format!("Basic {token}"),
            );
        }
        AuthMode::Bearer => {
            // Official Bruno always writes `Bearer <token>`, blank included.
            let token = auth_field(&auth_fields, "token", vars);
            upsert_header(
                &mut prepared.headers,
                "Authorization",
                &format!("Bearer {token}"),
            );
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
            let token_placement =
                auth_field_first(&auth_fields, &["token_placement", "tokenPlacement"], vars);
            let token_header_prefix = auth_field_first(
                &auth_fields,
                &["token_header_prefix", "tokenHeaderPrefix"],
                vars,
            );
            let token_query_key =
                auth_field_first(&auth_fields, &["token_query_key", "tokenQueryKey"], vars);
            let token_source =
                auth_field_first(&auth_fields, &["token_source", "tokenSource"], vars);
            let credentials_placement = auth_field_first(
                &auth_fields,
                &["credentials_placement", "credentialsPlacement"],
                vars,
            );
            let refresh_token_url = auth_field_first(
                &auth_fields,
                &["refresh_token_url", "refreshTokenUrl"],
                vars,
            );
            let credentials_id =
                auth_field_first(&auth_fields, &["credentials_id", "credentialsId"], vars);
            let auto_fetch =
                auth_field_first(&auth_fields, &["auto_fetch_token", "autoFetchToken"], vars);
            let auto_refresh = auth_field_first(
                &auth_fields,
                &["auto_refresh_token", "autoRefreshToken"],
                vars,
            );
            let extra_auth = resolve_extra_auth(collection, chain, request);
            prepared.auth = AuthExecution::OAuth2 {
                grant_type,
                token_url,
                refresh_token_url,
                client_id: auth_field_first(&auth_fields, &["client_id", "clientId"], vars),
                client_secret: auth_field_first(
                    &auth_fields,
                    &["client_secret", "clientSecret"],
                    vars,
                ),
                scope: auth_field(&auth_fields, "scope", vars),
                username: auth_field(&auth_fields, "username", vars),
                password: auth_field(&auth_fields, "password", vars),
                credentials_id: if credentials_id.is_empty() {
                    "credentials".to_string()
                } else {
                    credentials_id
                },
                credentials_placement: if credentials_placement.is_empty() {
                    // The official .bru parser defaults this to `body`.
                    "body".to_string()
                } else {
                    credentials_placement
                },
                token_placement: if token_placement.is_empty() {
                    "header".to_string()
                } else {
                    token_placement
                },
                token_header_prefix,
                token_query_key: if token_query_key.is_empty() {
                    "access_token".to_string()
                } else {
                    token_query_key
                },
                token_source: if token_source.is_empty() {
                    "access_token".to_string()
                } else {
                    token_source
                },
                auto_fetch_token: !auto_fetch.trim().eq_ignore_ascii_case("false"),
                auto_refresh_token: auto_refresh.trim().eq_ignore_ascii_case("true"),
                additional: oauth2_additional_params(extra_auth, vars),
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

                let is_form = prepared.headers.iter().any(|(key, value)| {
                    key.eq_ignore_ascii_case("content-type")
                        && value
                            .to_ascii_lowercase()
                            .contains("application/x-www-form-urlencoded")
                });
                let method_upper = prepared.method.to_ascii_uppercase();
                let has_body = method_upper != "GET" && method_upper != "HEAD";
                let include_body_in_signature = placement == "body" || has_body;
                let body_text = match &prepared.body {
                    PreparedBody::Text(bytes) => String::from_utf8_lossy(bytes).to_string(),
                    PreparedBody::None => String::new(),
                    PreparedBody::File { path } => std::fs::read(path)
                        .map(|bytes| String::from_utf8_lossy(&bytes).to_string())
                        .unwrap_or_default(),
                    PreparedBody::Multipart(parts) => parts
                        .iter()
                        .map(|part| part.value.clone().unwrap_or_default())
                        .collect::<Vec<_>>()
                        .join(""),
                };
                let mut body_params: Vec<(String, String)> = Vec::new();
                if include_body_in_signature && is_form && !body_text.is_empty() {
                    body_params = url::form_urlencoded::parse(body_text.as_bytes())
                        .into_owned()
                        .collect();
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
                let callback_url =
                    auth_field_first(&auth_fields, &["callback_url", "callbackUrl"], vars);
                if !callback_url.is_empty() {
                    oauth_params.push(("oauth_callback".into(), callback_url));
                }
                let verifier = auth_field(&auth_fields, "verifier", vars);
                if !verifier.is_empty() {
                    oauth_params.push(("oauth_verifier".into(), verifier));
                }
                let include_body_hash = {
                    let value = auth_field_first(
                        &auth_fields,
                        &["include_body_hash", "includeBodyHash"],
                        vars,
                    );
                    value.trim().eq_ignore_ascii_case("true")
                };
                if include_body_hash && !is_form {
                    oauth_params.push((
                        "oauth_body_hash".into(),
                        auth::oauth1_body_hash(&body_text, &signature_method),
                    ));
                }

                let mut signing = oauth1_query_pairs(&url);
                if include_body_in_signature {
                    signing.extend(body_params.iter().cloned());
                }
                signing.extend(oauth_params.iter().cloned());

                let mut base = url.clone();
                base.set_query(None);
                base.set_fragment(None);
                // RSA signature methods read the private key either as text
                // (`\n` escapes included) or from a file relative to the
                // collection, as the official `applyOAuth1ToRequest` does.
                let private_key_raw =
                    auth_field_first(&auth_fields, &["private_key", "privateKey"], vars);
                let private_key_type =
                    auth_field_first(&auth_fields, &["privateKeyType", "private_key_type"], vars);
                let private_key = if private_key_raw.is_empty() {
                    None
                } else if let Some(file) = private_key_raw
                    .strip_prefix("@file(")
                    .and_then(|rest| rest.strip_suffix(')'))
                {
                    let path = crate::fsutil::resolve_relative_path(&collection.root, file);
                    Some(std::fs::read_to_string(&path).map_err(|error| {
                        anyhow::anyhow!("reading OAuth1 private key {}: {error}", path.display())
                    })?)
                } else if private_key_type.eq_ignore_ascii_case("file") {
                    let path =
                        crate::fsutil::resolve_relative_path(&collection.root, &private_key_raw);
                    Some(std::fs::read_to_string(&path).map_err(|error| {
                        anyhow::anyhow!("reading OAuth1 private key {}: {error}", path.display())
                    })?)
                } else {
                    Some(private_key_raw)
                };
                let signature = auth::oauth1_signature_with_private_key(
                    &method_upper,
                    base.as_str(),
                    &signing,
                    &consumer_secret,
                    &access_token_secret,
                    &signature_method,
                    private_key.as_deref(),
                )?;

                match placement.as_str() {
                    "query" => {
                        let mut updated = url.clone();
                        for (key, value) in &oauth_params {
                            if !value.is_empty() {
                                updated = crate::urls::url_with_query_param(&updated, key, value);
                            }
                        }
                        updated = crate::urls::url_with_query_param(
                            &updated,
                            "oauth_signature",
                            &signature,
                        );
                        url = updated;
                        prepared.url = url.to_string();
                    }
                    "body" => {
                        let mut params = body_params.clone();
                        for (key, value) in &oauth_params {
                            form_set(&mut params, key, value);
                        }
                        form_set(&mut params, "oauth_signature", &signature);
                        let encoded = url::form_urlencoded::Serializer::new(String::new())
                            .extend_pairs(&params)
                            .finish();
                        prepared.body = PreparedBody::Text(encoded.into_bytes());
                        if !is_form {
                            if let Some(existing) = prepared
                                .headers
                                .iter_mut()
                                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                            {
                                existing.1 = "application/x-www-form-urlencoded".to_string();
                            } else {
                                prepared
                                    .header("content-type", "application/x-www-form-urlencoded");
                            }
                        }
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
            let mut access_key_id = auth_field(&auth_fields, "accessKeyId", vars);
            let mut secret_access_key = auth_field(&auth_fields, "secretAccessKey", vars);
            let mut session_token = auth_field(&auth_fields, "sessionToken", vars);
            let service = auth_field(&auth_fields, "service", vars);
            let region = auth_field(&auth_fields, "region", vars);
            // A configured profile overrides the inline credentials, like
            // the official `fromIni({ profileName })` provider.
            let profile_name = auth_field(&auth_fields, "profileName", vars);
            if !profile_name.is_empty() {
                if let Some((key, secret, token)) = auth::aws_profile_credentials(&profile_name) {
                    access_key_id = key;
                    secret_access_key = secret;
                    session_token = token;
                }
            }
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
            // Official Bruno always emits X-WSSE when the mode is selected.
            let username = auth_field(&auth_fields, "username", vars);
            let password = auth_field(&auth_fields, "password", vars);
            for (name, value) in auth::wsse_header(&username, &password)? {
                upsert_header(&mut prepared.headers, &name, &value);
            }
        }
        AuthMode::EdgeGrid => {
            let client_token = auth_field(&auth_fields, "clientToken", vars);
            let access_token = auth_field(&auth_fields, "accessToken", vars);
            let client_secret = auth_field(&auth_fields, "clientSecret", vars);
            let base_url =
                auth_field_first(&auth_fields, &["baseURL", "baseUrl", "base_url"], vars);
            let headers_to_sign =
                auth_field_first(&auth_fields, &["headersToSign", "headers_to_sign"], vars);
            let max_body_size =
                auth_field_first(&auth_fields, &["maxBodySize", "max_body_size"], vars)
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(auth::EDGEGRID_MAX_BODY_SIZE);
            let mut nonce = auth_field(&auth_fields, "nonce", vars);
            if nonce.is_empty() {
                nonce = uuid::Uuid::new_v4().to_string();
            }
            let mut timestamp = auth_field(&auth_fields, "timestamp", vars);
            if timestamp.is_empty() {
                timestamp = auth::edgegrid_timestamp(chrono::Utc::now());
            }
            let body = prepared_body_bytes(&prepared.body);
            let value = auth::edgegrid_authorization(
                &prepared.method,
                &url,
                &prepared.headers,
                &body,
                &client_token,
                &access_token,
                &client_secret,
                &nonce,
                &timestamp,
                &base_url,
                &headers_to_sign,
                max_body_size,
            )?;
            upsert_header(&mut prepared.headers, "Authorization", &value);
        }
        _ => {}
    }
    let _ = options;
    Ok(prepared)
}

/// The query pairs of a URL as the official OAuth1 signer sees them: a bare
/// `+` stays a literal plus (URLSearchParams would turn it into a space), and
/// each pair is decoded like `URLSearchParams`.
fn oauth1_query_pairs(url: &url::Url) -> Vec<(String, String)> {
    let Some(query) = url.query() else {
        return Vec::new();
    };
    let safe = query.replace('+', "%2B");
    url::form_urlencoded::parse(safe.as_bytes())
        .into_owned()
        .collect()
}

/// `URLSearchParams.set` on an ordered pair list: replace the first matching
/// name, drop later duplicates, append when absent.
fn form_set(pairs: &mut Vec<(String, String)>, key: &str, value: &str) {
    let mut replaced = false;
    let mut next = Vec::with_capacity(pairs.len() + 1);
    for (name, existing) in pairs.drain(..) {
        if name == key {
            if !replaced {
                next.push((name, value.to_string()));
                replaced = true;
            }
        } else {
            next.push((name, existing));
        }
    }
    if !replaced {
        next.push((key.to_string(), value.to_string()));
    }
    *pairs = next;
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
#[cfg(test)]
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
            // A JSON body goes out with its comments stripped, as the official
            // `decomment` does before the request is built, and escaping the
            // values of dynamic variables that land inside JSON strings.
            let json = request.body_kind == BodyKind::Json;
            let text = match script_text(set) {
                Some(text) => {
                    if json {
                        vars::interpolate_json(&text, vars)
                    } else {
                        vars::interpolate(&text, vars)
                    }
                }
                None => {
                    let text = if json {
                        vars::interpolate_json(&request.body_text, vars)
                    } else {
                        vars::interpolate(&request.body_text, vars)
                    };
                    if json {
                        crate::theme::strip_json_comments(&text)
                    } else {
                        text
                    }
                }
            };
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
                _ => script_text(set)
                    .map(|text| vars::interpolate(&text, vars))
                    .unwrap_or_else(|| form_body_text(&request.body_form, vars)),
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
                PreparedBody::Text(
                    vars::interpolate(&script_text(set).unwrap_or_default(), vars).into_bytes(),
                ),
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
                Some(text) => PreparedBody::Text(vars::interpolate(&text, vars).into_bytes()),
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
    // The paths the official app writes start with `./`.
    crate::fsutil::resolve_relative_path(root, path.trim())
        .components()
        .collect()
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
    // Extension over the official JSON path lookup: `res.xpath(/store/book)`
    // reads an XML response through the same XPath engine as the response
    // filter. Generated XML assertions and captures use this form.
    if let Some(expression) = key
        .strip_prefix("xpath(")
        .and_then(|rest| rest.strip_suffix(')'))
    {
        return match crate::filter::xpath_typed(&response.text, expression.trim()) {
            Some((text, crate::filter::XPathKind::Number)) => Actual::value(text, JsonKind::Number),
            Some((text, crate::filter::XPathKind::Boolean)) => {
                Actual::value(text, JsonKind::Boolean)
            }
            Some((text, crate::filter::XPathKind::String)) => Actual::value(text, JsonKind::String),
            None => Actual::Missing,
        };
    }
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
    let trimmed = operand.trim();
    // A quoted literal is a string operand, as the official template
    // evaluation strips matching single or double quotes.
    for quote in ['"', '\''] {
        if trimmed.len() >= 2 && trimmed.starts_with(quote) && trimmed.ends_with(quote) {
            return Rhs::Text(trimmed[1..trimmed.len() - 1].to_string());
        }
    }
    match trimmed {
        "true" => Rhs::Bool(true),
        "false" => Rhs::Bool(false),
        "null" => Rhs::Null,
        _ => trimmed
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
                ..Default::default()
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
            // Quoted operands are strings, so a numeric-looking JSON string
            // matches only when quoted.
            ("eq \"42\"", actual_string("42"), true),
            ("eq '42'", actual_string("42"), true),
            ("eq 42", actual_string("42"), false),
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
    fn xml_xpath_expressions_resolve_namespaced_documents() {
        let xml = r#"<feed xmlns="urn:atom" xmlns:dc="urn:dc"><entry><dc:title>One</dc:title></entry></feed>"#;
        let response = HttpResponse {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body: xml.as_bytes().to_vec(),
            text: xml.to_string(),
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
        let actual =
            resolve_response_value("res.xpath(/d0:feed/d0:entry/dc:title)", &response, None);
        assert!(evaluate_check(&actual, Operator::Eq, "One").0);
        let captured = resolve_value_expression(
            "$res.xpath(/d0:feed/d0:entry/dc:title)",
            &response,
            None,
            &Vars::new(),
        );
        assert_eq!(captured.as_deref(), Some("One"));
    }

    #[test]
    fn xml_xpath_expressions_resolve_for_assertions_and_captures() {
        let response = HttpResponse {
            status: 200,
            status_text: "OK".to_string(),
            headers: Vec::new(),
            body: br#"<catalog><book id="b1"><title>A</title></book><book id="b2"><title>B</title></book></catalog>"#.to_vec(),
            text: r#"<catalog><book id="b1"><title>A</title></book><book id="b2"><title>B</title></book></catalog>"#.to_string(),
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
        let actual = resolve_response_value("res.xpath(/catalog/book[2]/title)", &response, None);
        assert!(evaluate_check(&actual, Operator::Eq, "B").0);
        let count = resolve_response_value("res.xpath(count(//book))", &response, None);
        assert!(evaluate_check(&count, Operator::Eq, "2").0);
        let captured = resolve_value_expression(
            "$res.xpath(/catalog/book[1]/@id)",
            &response,
            None,
            &Vars::new(),
        );
        assert_eq!(captured.as_deref(), Some("b1"));
        let missing = resolve_response_value("res.xpath(/catalog/none)", &response, None);
        assert!(evaluate_check(&missing, Operator::IsUndefined, "").0);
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

    #[test]
    fn websocket_subprotocols_join_and_timeout_inherits_the_preference() {
        let collection = Collection {
            root: PathBuf::from("/tmp/demo"),
            config: crate::model::CollectionConfig::default(),
            defaults: crate::model::RequestDefaults::default(),
            items: Vec::new(),
            environments: Vec::new(),
        };
        let mut request = Request::new_websocket("Socket");
        request.url = "ws://localhost:9001/socket".to_string();
        request.headers = vec![
            KeyValue::new("Sec-WebSocket-Protocol", "chat"),
            KeyValue::new("Sec-WebSocket-Protocol", "superchat"),
        ];
        let options = RunOptions {
            timeout_ms: Some(2500),
            ..RunOptions::default()
        };
        let prepared = prepare_websocket(
            &collection,
            Path::new("/tmp/demo/Socket.bru"),
            &request,
            None,
            &[],
            &options,
        )
        .expect("prepare websocket");
        assert_eq!(prepared.timeout_ms, Some(2500));
        let protocol = prepared
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("sec-websocket-protocol"))
            .map(|(_, value)| value.as_str());
        assert_eq!(protocol, Some("chat, superchat"));
    }
}
