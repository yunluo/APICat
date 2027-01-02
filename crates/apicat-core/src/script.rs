//! A small JavaScript runtime for Bruno pre-request scripts, post-response scripts and tests.
//!
//! Scripts run in Boa (pure Rust). The common Bruno APIs are provided as plain JavaScript
//! objects built from JSON, so no unsafe bridge is needed: values enter as JSON and results
//! leave as JSON.

use std::collections::HashMap;
use std::path::PathBuf;

use anyhow::{anyhow, Result};
use boa_engine::{Context as JsContext, JsString, JsValue, NativeFunction};
use serde::{Deserialize, Serialize};

use crate::cookies::{CookieChange, CookieSummary};
use crate::model::{ClientCertificateSettings, ProxyConfig};
use crate::vars::Vars;

#[derive(Debug, Clone, Default, Serialize)]
pub struct ScriptRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: ScriptBody,
    /// Whether a script replaced the body with `req.setBody`, which counts
    /// even when the new body is empty.
    pub body_set: bool,
    /// Request metadata the official `req` object exposes: name, tags, path
    /// params, auth mode, timeout and redirect limit.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(rename = "pathParams", default)]
    pub path_params: Vec<ScriptPathParam>,
    #[serde(default)]
    pub auth_mode: String,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub max_redirects: Option<u32>,
    /// Header names a script deleted; the transport must not add its own
    /// default of that name back.
    #[serde(default)]
    pub headers_to_delete: Vec<String>,
    /// How the request is being run: `standalone` for a Send, `runner` in the
    /// collection runner (`req.getExecutionMode()`).
    #[serde(default)]
    pub execution_mode: String,
}

/// A path parameter as scripts see it: `{ name, value, type, enabled }`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptPathParam {
    pub name: String,
    pub value: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub enabled: bool,
}

/// The body a pre-request script reads with `req.getBody()` and replaces with
/// `req.setBody`: text that goes out as it is, a value a script set as an
/// object or an array, or the parts of a multipart body.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ScriptBody {
    Text(String),
    Multipart(Vec<ScriptFormPart>),
    Json(serde_json::Value),
}

impl Default for ScriptBody {
    fn default() -> Self {
        ScriptBody::Text(String::new())
    }
}

/// One part of a multipart body, in the shape of the official `req.getBody()`:
/// `{ name, type, value, contentType }`. A part is one text or one file, so a
/// field with several files is several parts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptFormPart {
    #[serde(default)]
    pub name: String,
    /// `text` or `file`.
    #[serde(rename = "type", default)]
    pub kind: String,
    /// The text, or the path of the file.
    #[serde(default)]
    pub value: String,
    #[serde(
        default,
        rename = "contentType",
        skip_serializing_if = "Option::is_none"
    )]
    pub content_type: Option<String>,
}

/// The request as the epilogue reports it. The body arrives as the JSON it
/// is: a string, the parts of a multipart body, or a value the script set,
/// which `body_is_parts` tells apart.
#[derive(Deserialize, Default)]
struct RequestOut {
    #[serde(default)]
    method: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    body: serde_json::Value,
    #[serde(default)]
    body_is_parts: bool,
    #[serde(default)]
    body_set: bool,
    #[serde(default)]
    name: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(rename = "pathParams", default)]
    path_params: Vec<ScriptPathParam>,
    #[serde(default)]
    auth_mode: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
    #[serde(default)]
    max_redirects: Option<u32>,
    #[serde(default)]
    headers_to_delete: Vec<String>,
}

impl From<RequestOut> for ScriptRequest {
    fn from(out: RequestOut) -> Self {
        let body = if out.body_is_parts {
            ScriptBody::Multipart(serde_json::from_value(out.body).unwrap_or_default())
        } else if let serde_json::Value::String(text) = out.body {
            ScriptBody::Text(text)
        } else {
            ScriptBody::Json(out.body)
        };
        ScriptRequest {
            method: out.method,
            url: out.url,
            headers: out.headers,
            body,
            body_set: out.body_set,
            name: out.name,
            tags: out.tags,
            path_params: out.path_params,
            auth_mode: out.auth_mode,
            timeout_ms: out.timeout_ms,
            max_redirects: out.max_redirects,
            headers_to_delete: out.headers_to_delete,
            execution_mode: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: serde_json::Value,
    pub body_text: String,
    pub response_time_ms: u128,
    pub size: usize,
    /// The final URL of the response (`res.getUrl()`).
    #[serde(default)]
    pub url: String,
    /// The raw response bytes, base64-encoded for `res.getDataBuffer()`.
    #[serde(default)]
    pub data_buffer: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// The HTTP settings `bru.sendRequest` sends with: the collection's proxy and
/// client certificates plus the application's TLS and HTTP-version policy.
/// The official app builds the same `certsAndProxyConfig` for scripted
/// requests, so they ignore the settings of the request being run.
#[derive(Debug, Clone, Default)]
pub struct ScriptHttp {
    pub proxy: Option<ProxyConfig>,
    pub client_certificates: Option<ClientCertificateSettings>,
    pub verify_tls: bool,
    pub insecure: bool,
    pub http_version: Option<String>,
    /// Client certificate paths resolve against the collection, as a request's
    /// do. Scripted requests neither send nor store collection cookies.
    pub collection_root: Option<PathBuf>,
}

/// The variable scopes and global environment a script sees through the
/// `bru.*Var` family.
#[derive(Debug, Clone, Default)]
pub struct ScriptGlobals {
    pub name: Option<String>,
    pub vars: HashMap<String, String>,
    pub env_name: Option<String>,
    pub env_vars: HashMap<String, String>,
    pub runtime_vars: HashMap<String, String>,
    pub collection_vars: HashMap<String, String>,
    pub folder_vars: HashMap<String, String>,
    pub request_vars: HashMap<String, String>,
    pub collection_name: String,
    /// The collection cookie jar as seen by `bru.cookies`.
    pub cookies: Vec<CookieSummary>,
    /// What `bru.sendRequest` sends with.
    pub http: ScriptHttp,
}

#[derive(Debug, Clone, Default)]
pub struct ScriptOutcome {
    pub vars: HashMap<String, String>,
    pub env_vars: HashMap<String, String>,
    pub env_remove: Vec<String>,
    pub remove_vars: Vec<String>,
    /// Writes `bru.setCollectionVar` collected.
    pub collection_vars: HashMap<String, String>,
    pub collection_vars_remove: Vec<String>,
    /// Writes `bru.setGlobalEnvVar` collected; applied to the global
    /// environment store by the runner.
    pub global_env_vars: HashMap<String, String>,
    /// Keys `bru.deleteGlobalEnvVar` removed.
    pub global_env_remove: Vec<String>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
    pub errors: Vec<String>,
    /// `bru.runner.stopExecution()`
    pub stop: bool,
    /// `bru.runner.skipRequest()`
    pub skip: bool,
    pub next_request: Option<String>,
    /// `bru.setNextRequest(null)` ends the run after this request.
    pub next_request_stop: bool,
    pub request: Option<ScriptRequest>,
    /// `res.setBody(...)` in this script, as the value it left.
    pub response_body: Option<serde_json::Value>,
    /// `bru.cookies` changes applied to the collection cookie jar.
    pub cookie_changes: Vec<CookieChange>,
}

impl ScriptOutcome {
    pub fn failed(&self) -> bool {
        !self.errors.is_empty() || self.tests.iter().any(|test| !test.passed)
    }
}

#[derive(Serialize)]
struct Input<'a> {
    req: &'a ScriptRequest,
    res: Option<&'a ScriptResponse>,
    vars: HashMap<String, String>,
    process_env: HashMap<String, String>,
    global_env_name: Option<String>,
    global_env: HashMap<String, String>,
    env_name: Option<String>,
    env_vars: HashMap<String, String>,
    runtime_vars: HashMap<String, String>,
    collection_vars: HashMap<String, String>,
    folder_vars: HashMap<String, String>,
    request_vars: HashMap<String, String>,
    collection_name: String,
    cwd: String,
    cookies: &'a [CookieSummary],
}

#[derive(Deserialize, Default)]
struct Output {
    #[serde(default)]
    vars: HashMap<String, String>,
    #[serde(default)]
    env_vars: HashMap<String, String>,
    #[serde(default)]
    env_remove: Vec<String>,
    #[serde(default)]
    remove_vars: Vec<String>,
    #[serde(default)]
    collection_vars: HashMap<String, String>,
    #[serde(default)]
    collection_vars_remove: Vec<String>,
    #[serde(default)]
    global_env_vars: HashMap<String, String>,
    #[serde(default)]
    global_env_remove: Vec<String>,
    #[serde(default)]
    tests: Vec<TestResult>,
    #[serde(default)]
    errors: Vec<String>,
    #[serde(default)]
    logs: Vec<String>,
    #[serde(default)]
    stop: bool,
    #[serde(default)]
    skip: bool,
    #[serde(default)]
    next_request: Option<String>,
    #[serde(default)]
    next_request_stop: bool,
    #[serde(default)]
    request: Option<RequestOut>,
    #[serde(default)]
    res_body_set: bool,
    #[serde(default)]
    res_body: serde_json::Value,
    #[serde(default)]
    cookie_changes: Vec<CookieChange>,
}

/// Runs a script. Empty scripts are a no-op.
pub fn run(
    script: &str,
    request: &ScriptRequest,
    response: Option<&ScriptResponse>,
    vars: &Vars,
    globals: &ScriptGlobals,
    cwd: &str,
) -> Result<ScriptOutcome> {
    if script.trim().is_empty() {
        return Ok(ScriptOutcome::default());
    }
    // The script's `process.env`: the real environment with the collection's
    // `.env` pairs winning 鈥?the same snapshot interpolation uses. The
    // snapshot costs a walk of the whole environment, so it is skipped when
    // the script never touches `process`.
    let uses_process = script.contains("process");
    let mut process_env: HashMap<String, String> = if uses_process {
        std::env::vars().collect()
    } else {
        HashMap::new()
    };
    if uses_process {
        for (key, value) in crate::vars::dotenv_snapshot() {
            process_env.insert(key, value);
        }
    }
    let input = Input {
        req: request,
        res: response,
        vars: vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        process_env,
        global_env_name: globals.name.clone(),
        global_env: globals.vars.clone(),
        env_name: globals.env_name.clone(),
        env_vars: globals.env_vars.clone(),
        runtime_vars: globals.runtime_vars.clone(),
        collection_vars: globals.collection_vars.clone(),
        folder_vars: globals.folder_vars.clone(),
        request_vars: globals.request_vars.clone(),
        collection_name: globals.collection_name.clone(),
        cwd: cwd.to_string(),
        cookies: &globals.cookies,
    };
    let input_json = serde_json::to_string(&input)?;
    // The script runs inside an async function between the prelude and the
    // epilogue, so `await bru.sendRequest(...)` works and the epilogue
    // snapshots the request after the script could change it. The result is
    // left on a global: reading the promise's settled value would need a
    // second trip through the engine either way.
    let source = format!(
        "const __apicat_input = {input_json};\n{}\n(async () => {{\n  try {{\n{}\n  }} catch (error) {{\n    __apicat_out.errors.push(String(error && error.message || error));\n  }} finally {{\n{}\n  }}\n  if (typeof onResponse === \"function\") {{\n    try {{ onResponse(globalThis.req, globalThis.res); }}\n    catch (error) {{ __apicat_out.errors.push(String(error && error.message || error)); }}\n  }}\n  globalThis.__apicat_result = JSON.stringify(__apicat_out);\n}})();",
        prelude(),
        script,
        epilogue()
    );
    // Boa's parser and VM are recursive. The Windows main thread has a 1 MB stack by
    // default, so evaluate scripts on a thread with headroom instead of risking a crash.
    let http = globals.http.clone();
    let handle = std::thread::Builder::new()
        .name("apicat-script".to_string())
        .stack_size(32 * 1024 * 1024)
        .spawn(move || evaluate(&source, http))?;
    match handle.join() {
        Ok(result) => result,
        Err(_) => Ok(ScriptOutcome {
            errors: vec!["script thread panicked".to_string()],
            ..ScriptOutcome::default()
        }),
    }
}

fn evaluate(source: &str, http: ScriptHttp) -> Result<ScriptOutcome> {
    SCRIPT_HTTP.with(|cell| *cell.borrow_mut() = Some(http));
    let failed = |error: String| ScriptOutcome {
        errors: vec![error],
        ..ScriptOutcome::default()
    };
    let mut context = boa_engine::Context::default();
    // A Boa error is not `Send`, so it is reported as text rather than
    // converted into the anyhow error of this function.
    if let Err(error) = context.register_global_callable(
        JsString::from("__apicat_sendRequest"),
        1,
        NativeFunction::from_copy_closure(js_send_request),
    ) {
        return Ok(failed(format!("{error}")));
    }
    if let Err(error) = context.eval(boa_engine::Source::from_bytes(source)) {
        return Ok(failed(format!("{error}")));
    }
    // The script's `await`s settle through the job queue; every promise here
    // resolves without timers, so one drain finishes the script.
    if let Err(error) = context.run_jobs() {
        return Ok(failed(format!("{error}")));
    }
    let text = match context.eval(boa_engine::Source::from_bytes("globalThis.__apicat_result")) {
        Ok(value) if !value.is_undefined() => value
            .to_string(&mut context)
            .map_err(|error| anyhow!("script result: {error}"))?
            .to_std_string_escaped(),
        _ => return Ok(failed("the script did not finish".to_string())),
    };
    SCRIPT_HTTP.with(|cell| *cell.borrow_mut() = None);
    let out: Output = serde_json::from_str(&text)
        .map_err(|error| anyhow!("script output was not JSON: {error}"))?;
    Ok(ScriptOutcome {
        vars: out.vars,
        env_vars: out.env_vars,
        env_remove: out.env_remove,
        remove_vars: out.remove_vars,
        collection_vars: out.collection_vars,
        collection_vars_remove: out.collection_vars_remove,
        global_env_vars: out.global_env_vars,
        global_env_remove: out.global_env_remove,
        tests: out.tests,
        logs: out.logs,
        errors: out.errors,
        stop: out.stop,
        skip: out.skip,
        next_request: out.next_request,
        next_request_stop: out.next_request_stop,
        request: out.request.map(ScriptRequest::from),
        response_body: if out.res_body_set {
            Some(out.res_body)
        } else {
            None
        },
        cookie_changes: out.cookie_changes,
    })
}

thread_local! {
    /// The settings of the script running on this thread. A Boa native
    /// function carries no captures here, and scripts run on a thread of
    /// their own, so `bru.sendRequest` reads them from a thread local.
    static SCRIPT_HTTP: std::cell::RefCell<Option<ScriptHttp>> =
        const { std::cell::RefCell::new(None) };
}

/// One `bru.sendRequest` call, as the JavaScript side passes it over.
#[derive(Debug, Deserialize)]
struct SendRequestInput {
    url: String,
    #[serde(default)]
    method: String,
    #[serde(default)]
    headers: Vec<(String, String)>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
struct SendRequestOutput {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    response: Option<SendRequestOutputResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct SendRequestOutputResponse {
    status: u16,
    status_text: String,
    headers: Vec<(String, String)>,
    /// The body as text; the JavaScript side parses it when it is JSON, as
    /// axios does for any string body it can parse.
    body: String,
    body_is_json: bool,
    data_buffer: String,
    size: usize,
    duration_ms: u128,
    url: String,
}

/// The native half of `bru.sendRequest`: takes the request as JSON and answers
/// with the response or the failure, also as JSON.
fn js_send_request(
    _this: &JsValue,
    args: &[JsValue],
    _context: &mut JsContext,
) -> boa_engine::JsResult<JsValue> {
    let config = args
        .first()
        .and_then(|value| value.as_string())
        .map(|value| value.to_std_string_escaped())
        .unwrap_or_default();
    Ok(JsValue::from(JsString::from(send_request_json(&config))))
}

fn send_request_json(config: &str) -> String {
    let output = match serde_json::from_str::<SendRequestInput>(config) {
        Ok(input) => match perform_send_request(&input) {
            Ok(response) => SendRequestOutput {
                ok: true,
                response: Some(response),
                error: None,
            },
            Err(error) => SendRequestOutput {
                ok: false,
                response: None,
                error: Some(format!("{error:#}")),
            },
        },
        Err(error) => SendRequestOutput {
            ok: false,
            response: None,
            error: Some(format!("invalid request: {error}")),
        },
    };
    serde_json::to_string(&output)
        .unwrap_or_else(|_| r#"{"ok":false,"error":"could not report the response"}"#.to_string())
}

/// Sends one scripted request. The settings come from the collection and the
/// application preferences, not from the request being run, and no cookie jar
/// is involved — the same as the official `certsAndProxyConfig` send.
fn perform_send_request(input: &SendRequestInput) -> Result<SendRequestOutputResponse> {
    let url = input.url.trim();
    if url.is_empty() {
        return Err(anyhow!("the request has no URL"));
    }
    let settings = SCRIPT_HTTP
        .with(|cell| cell.borrow().clone())
        .unwrap_or_default();
    let method = if input.method.trim().is_empty() {
        "GET".to_string()
    } else {
        input.method.trim().to_ascii_uppercase()
    };
    let mut request = crate::http::PreparedRequest::new(method, url);
    for (name, value) in &input.headers {
        request.header(name.clone(), value.clone());
    }
    if let Some(body) = input.body.as_ref() {
        request.body = crate::http::PreparedBody::Text(body.clone().into_bytes());
    }
    let options = crate::http::HttpOptions {
        timeout_ms: input.timeout_ms.unwrap_or(0),
        follow_redirects: true,
        max_redirects: 5,
        verify_tls: settings.verify_tls,
        insecure: settings.insecure,
        proxy: settings.proxy.clone(),
        client_certificates: settings.client_certificates.clone(),
        collection_root: settings.collection_root.clone(),
        http_version: settings.http_version.clone(),
        store_cookies: false,
        send_cookies: false,
        ..crate::http::HttpOptions::default()
    };
    let response = crate::http::send(&request, &options)?;
    let body_is_json = !response.text.is_empty()
        && serde_json::from_str::<serde_json::Value>(&response.text).is_ok();
    Ok(SendRequestOutputResponse {
        status: response.status,
        status_text: response.status_text.clone(),
        headers: response.headers.clone(),
        body: response.text.clone(),
        body_is_json,
        data_buffer: base64::Engine::encode(
            &base64::engine::general_purpose::STANDARD,
            &response.body,
        ),
        size: response.body.len(),
        duration_ms: response.duration_ms,
        url: response.final_url.clone(),
    })
}

fn prelude() -> &'static str {
    r###"
globalThis.__apicat_out = {
  vars: {}, env_vars: {}, env_remove: [], remove_vars: [],
  collection_vars: {}, collection_vars_remove: [],
  global_env_vars: {}, global_env_remove: [],
  tests: [], errors: [], logs: [],
  stop: false, skip: false, next_request: null, next_request_stop: false, request: null,
  res_body_set: false, res_body: null, cookie_changes: []
};
// Set by `req.setBody`, which the epilogue reports with the request.
globalThis.__apicat_body_set = false;
(function () {
  const input = __apicat_input;
  const out = __apicat_out;
  const isObject = (value) => value !== null && typeof value === "object";
  const clone = (value) => {
    if (!isObject(value)) return value;
    try { return JSON.parse(JSON.stringify(value)); } catch (_) { return value; }
  };
  const deepEqual = (a, b) => {
    if (a === b) return true;
    if (typeof a !== typeof b) return false;
    if (a === null || b === null) return false;
    if (typeof a !== "object") return false;
    if (Array.isArray(a) !== Array.isArray(b)) return false;
    const ka = Object.keys(a), kb = Object.keys(b);
    if (ka.length !== kb.length) return false;
    for (const key of ka) if (!deepEqual(a[key], b[key])) return false;
    return true;
  };
  const contains = (actual, expected) => {
    if (typeof actual === "string") return actual.includes(String(expected));
    if (Array.isArray(actual)) return actual.some((item) => deepEqual(item, expected));
    if (actual && typeof actual === "object") return Object.prototype.hasOwnProperty.call(actual, expected);
    return false;
  };
  const encodeUtf8 = (text) => {
    const bytes = [];
    const value = String(text === undefined || text === null ? "" : text);
    for (let i = 0; i < value.length; i++) {
      const code = value.charCodeAt(i);
      if (code < 0x80) bytes.push(code);
      else if (code < 0x800) {
        bytes.push(0xC0 | (code >> 6), 0x80 | (code & 63));
      } else if (code >= 0xD800 && code <= 0xDBFF && i + 1 < value.length) {
        const low = value.charCodeAt(i + 1);
        const point = 0x10000 + ((code - 0xD800) << 10) + (low - 0xDC00);
        bytes.push(0xF0 | (point >> 18), 0x80 | ((point >> 12) & 63), 0x80 | ((point >> 6) & 63), 0x80 | (point & 63));
        i += 1;
      } else {
        bytes.push(0xE0 | (code >> 12), 0x80 | ((code >> 6) & 63), 0x80 | (code & 63));
      }
    }
    return bytes;
  };
  const byteLength = (text) => encodeUtf8(text).length;
  const decodeBase64 = (text) => {
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    const source = String(text === undefined || text === null ? "" : text).replace(/[^A-Za-z0-9+/=]/g, "");
    const bytes = [];
    let buffer = 0;
    let bits = 0;
    for (let i = 0; i < source.length; i++) {
      const character = source.charAt(i);
      if (character === "=") break;
      const index = alphabet.indexOf(character);
      if (index < 0) continue;
      buffer = (buffer << 6) | index;
      bits += 6;
      if (bits >= 8) {
        bits -= 8;
        bytes.push((buffer >> bits) & 0xFF);
      }
    }
    return bytes;
  };
  const toDataBuffer = (bytes) => {
    if (typeof Uint8Array !== "undefined") {
      try { return new Uint8Array(bytes); } catch (_) {}
    }
    return bytes;
  };

  // ---- @usebruno/query get (callable response) ---------------------------
  const queryNormalize = (value) => {
    if (!Array.isArray(value)) return value;
    const values = [];
    for (const item of value) {
      const normalized = queryNormalize(item);
      if (normalized !== null && normalized !== undefined) {
        if (Array.isArray(normalized)) {
          for (const entry of normalized) values.push(entry);
        } else {
          values.push(normalized);
        }
      }
    }
    return values.length ? values : undefined;
  };
  const queryGetValue = (source, prop, deep) => {
    if (source === null || source === undefined || typeof source !== "object") return undefined;
    let value;
    if (Array.isArray(source)) {
      value = source.map((item) => queryGetValue(item, prop, deep));
    } else {
      value = source[prop];
      if (deep) {
        value = [value];
        for (const key of Object.keys(source)) {
          const item = source[key];
          if (key !== prop && item !== null && typeof item === "object") {
            value.push(queryGetValue(item, prop, deep));
          }
        }
      }
    }
    return queryNormalize(value);
  };
  const queryObjectPredicate = (object) => (item) => {
    for (const key of Object.keys(object)) {
      if (item[key] !== object[key]) return false;
    }
    return true;
  };
  const queryFilterOrMap = (source, funOrObject) => {
    const fun = funOrObject !== null && typeof funOrObject === "object" ? queryObjectPredicate(funOrObject) : funOrObject;
    const isArray = Array.isArray(source);
    const list = isArray ? source : [source];
    const result = [];
    for (const item of list) {
      if (item === null || item === undefined) continue;
      const value = fun(item);
      if (value === true) result.push(item);
      else if (value !== null && value !== undefined && value !== false) result.push(value);
    }
    return queryNormalize(isArray ? result : result[0]);
  };
  const queryGet = (source, path) => {
    const fns = Array.prototype.slice.call(arguments, 2);
    if (path === undefined || path === null) return source;
    const paths = String(path)
      .replace(/\s+/g, "")
      .split(/(\.{1,2}|\[\?\]|\[\d+\])/g)
      .filter((part) => part.length > 0)
      .map((part) => {
        const cleaned = part.replace(/\[|\]/g, "");
        const index = parseInt(cleaned, 10);
        return isNaN(index) ? cleaned : index;
      });
    let index = 0;
    let lookbehind = "";
    let funIndex = 0;
    while (source !== null && source !== undefined && index < paths.length) {
      const token = paths[index++];
      if (token === ".." || token === ".") {
        // navigation token
      } else if (token === "?") {
        const fun = fns[funIndex++];
        if (fun === null || fun === undefined) throw new Error("missing function for " + lookbehind);
        source = queryFilterOrMap(source, fun);
      } else if (typeof token === "number") {
        source = queryNormalize(source[token]);
      } else {
        source = queryGetValue(source, token, lookbehind === "..");
      }
      lookbehind = token;
    }
    return source;
  };
  const parseUrlParts = (raw) => {
    let text = String(raw === undefined || raw === null ? "" : raw);
    const schemeIndex = text.indexOf("://");
    let rest = schemeIndex >= 0 ? text.slice(schemeIndex + 3) : text;
    let queryString = "";
    const hashIndex = rest.indexOf("#");
    if (hashIndex >= 0) rest = rest.slice(0, hashIndex);
    const queryIndex = rest.indexOf("?");
    if (queryIndex >= 0) {
      queryString = rest.slice(queryIndex + 1);
      rest = rest.slice(0, queryIndex);
    }
    const slashIndex = rest.indexOf("/");
    let host = slashIndex >= 0 ? rest.slice(0, slashIndex) : rest;
    let pathname = slashIndex >= 0 ? rest.slice(slashIndex) : "/";
    const atIndex = host.lastIndexOf("@");
    if (atIndex >= 0) host = host.slice(atIndex + 1);
    if (!pathname) pathname = "/";
    return { host: host, pathname: pathname, queryString: queryString };
  };
  const headersObject = (rows) => {
    const object = {};
    for (const [key, value] of rows) object[key] = value;
    return object;
  };
  const lowerHeaders = (rows) => {
    const object = {};
    for (const [key, value] of rows) {
      const lower = String(key).toLowerCase();
      if (object[lower] === undefined) object[lower] = value;
      else if (Array.isArray(object[lower])) object[lower].push(value);
      else object[lower] = [object[lower], value];
    }
    return object;
  };
  const findHeaderValue = (rows, name) => {
    const lower = String(name).toLowerCase();
    for (const [key, value] of rows) if (key.toLowerCase() === lower) return value;
    return undefined;
  };
  const stdout = (value) => {
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };

  const processEnv = Object.assign({}, input.process_env);
  globalThis.process = { env: processEnv };

  // ---- Variable scopes ---------------------------------------------------
  const runtimeVars = Object.assign({}, input.runtime_vars);
  const envVars = Object.assign({}, input.env_vars);
  const collectionVars = Object.assign({}, input.collection_vars);
  const folderVars = Object.assign({}, input.folder_vars);
  const requestVars = Object.assign({}, input.request_vars);
  const globals = Object.assign({}, input.global_env);
  const store = Object.assign({}, input.vars);
  const combinedVars = () => {
    const merged = {};
    Object.assign(merged, globals, collectionVars, envVars, folderVars, requestVars, runtimeVars);
    merged.process = { env: processEnv };
    return merged;
  };
  const getPath = (source, path) => {
    const key = String(path);
    if (source === null || source === undefined) return undefined;
    if (Object.prototype.hasOwnProperty.call(source, key)) return source[key];
    let current = source;
    for (const part of key.split(".")) {
      if (current === null || current === undefined || typeof current !== "object") return undefined;
      if (!Object.prototype.hasOwnProperty.call(current, part)) return undefined;
      current = current[part];
    }
    return current;
  };
  const resolveVariable = (rawName) => {
    const name = String(rawName).trim();
    const merged = combinedVars();
    if (Object.prototype.hasOwnProperty.call(merged, name)) return merged[name];
    return getPath(merged, name);
  };
  const interpolateString = (value, depth) => {
    if (typeof value !== "string" || value.indexOf("{{") < 0) return value;
    if ((depth || 0) > 10) return value;
    return value.replace(/\{\{([^{}]+)\}\}/g, (match, name) => {
      const resolved = resolveVariable(name);
      if (resolved === undefined || resolved === null) return match;
      if (isObject(resolved)) {
        try { return JSON.stringify(resolved); } catch (_) { return String(resolved); }
      }
      if (typeof resolved === "string") return interpolateString(resolved, (depth || 0) + 1);
      return String(resolved);
    });
  };
  const interpolate = (value) => {
    if (typeof value === "string") return interpolateString(value, 0);
    if (isObject(value)) {
      try { return JSON.parse(interpolateString(JSON.stringify(value), 0)); } catch (_) { return value; }
    }
    return value;
  };
  const assertVariableName = (key) => {
    if (!/^[A-Za-z0-9_.-]+$/.test(String(key))) {
      throw new Error("Invalid variable name: " + key);
    }
  };

  // ---- Request -----------------------------------------------------------
  const rawReqHeaders = headersObject(input.req.headers);
  const deletedHeaderNames = (input.req.headers_to_delete || []).slice();
  const trackDeleted = (name) => {
    const key = String(name);
    if (deletedHeaderNames.indexOf(key) < 0) deletedHeaderNames.push(key);
  };
  const untrackDeleted = (name) => {
    const lower = String(name).toLowerCase();
    for (let i = deletedHeaderNames.length - 1; i >= 0; i--) {
      if (deletedHeaderNames[i].toLowerCase() === lower) deletedHeaderNames.splice(i, 1);
    }
  };
  const isJsonHeaders = (headers) => {
    for (const key of Object.keys(headers || {})) {
      if (key.toLowerCase() === "content-type") {
        const media = String(headers[key] || "").split(";")[0].trim().toLowerCase();
        return media.indexOf("json") >= 0;
      }
    }
    return false;
  };
  const parseJsonBody = (raw) => {
    if (typeof raw !== "string") return raw;
    try { return JSON.parse(raw); } catch (_) { return raw; }
  };

  const makeHeaderList = (source, writable) => {
    const headers = () => source.headers;
    const keys = () => Object.keys(headers());
    const findKey = (name) => {
      const lower = String(name).toLowerCase();
      return keys().find((key) => key.toLowerCase() === lower);
    };
    const all = () => keys().map((key) => ({ key: key, value: headers()[key] }));
    const assertWritable = () => {
      if (!writable) throw new Error("HeaderList is read-only (response headers cannot be modified)");
    };
    const list = {
      get(name) {
        const key = findKey(name);
        return key === undefined ? undefined : headers()[key];
      },
      one(name) {
        const key = findKey(name);
        return key === undefined ? undefined : { key: key, value: headers()[key] };
      },
      all: all,
      idx(index) { return all()[index]; },
      count() { return keys().length; },
      has(nameOrItem, value) {
        const name = isObject(nameOrItem) ? nameOrItem.key : nameOrItem;
        const key = findKey(name);
        if (key === undefined) return false;
        if (arguments.length > 1) return headers()[key] === value;
        return true;
      },
      find(fn) { return all().find(fn); },
      filter(fn) { return all().filter(fn); },
      indexOf(item) {
        if (typeof item === "string") {
          const key = findKey(item);
          return key === undefined ? -1 : keys().indexOf(key);
        }
        return all().findIndex((header) => header.key === item.key && header.value === item.value);
      },
      each(fn) { all().forEach(fn); },
      map(fn) { return all().map(fn); },
      reduce(fn, initial) {
        const items = all();
        return arguments.length > 1 ? items.reduce(fn, initial) : items.reduce(fn);
      },
      toObject(excludeDisabled, caseSensitive, multiValue, sanitizeKeys) {
        const object = {};
        for (const key of keys()) {
          const name = caseSensitive ? key : key.toLowerCase();
          if (sanitizeKeys && !name) continue;
          const value = headers()[key];
          if (Array.isArray(value) && multiValue) {
            if (!(name in object)) object[name] = value[0];
          } else {
            object[name] = value;
          }
        }
        return object;
      },
      toString() {
        const items = all();
        if (!items.length) return "";
        return items.map((header) => header.key + ": " + header.value).join("\n") + "\n";
      },
      toJSON() { return all(); },
      add(itemOrName, value) {
        assertWritable();
        return list.upsert(itemOrName, value);
      },
      upsert(itemOrName, value) {
        assertWritable();
        let item = itemOrName;
        if (typeof itemOrName === "string") {
          if (value === undefined && itemOrName.indexOf(":") >= 0) {
            const index = itemOrName.indexOf(":");
            item = { key: itemOrName.slice(0, index).trim(), value: itemOrName.slice(index + 1).trim() };
          } else {
            item = { key: itemOrName, value: value };
          }
        }
        if (!item || typeof item !== "object" || !item.key) return null;
        const existingKey = findKey(item.key);
        const existed = existingKey !== undefined;
        if (existed && existingKey !== item.key) {
          delete headers()[existingKey];
          if (source.trackDeleted) source.trackDeleted(existingKey);
        }
        headers()[item.key] = item.value;
        if (source.untrackDeleted) source.untrackDeleted(item.key);
        return !existed;
      },
      remove(predicate) {
        assertWritable();
        const removeKey = (name) => {
          const key = findKey(name);
          if (key !== undefined) {
            delete headers()[key];
            if (source.trackDeleted) source.trackDeleted(key);
          }
        };
        if (typeof predicate === "function") {
          for (const key of keys().slice()) {
            if (predicate({ key: key, value: headers()[key] })) removeKey(key);
          }
        } else if (typeof predicate === "string") {
          removeKey(predicate);
        } else if (isObject(predicate) && predicate.key) {
          removeKey(predicate.key);
        }
      },
      clear() {
        assertWritable();
        for (const key of keys()) {
          if (source.trackDeleted) source.trackDeleted(key);
          delete headers()[key];
        }
      },
      populate(items) {
        assertWritable();
        const addItem = (item) => {
          if (item && item.key && !list.has(item.key)) list.upsert(item);
        };
        if (typeof items === "string") {
          for (const line of items.split(/\r?\n/)) {
            if (!line.trim()) continue;
            const index = line.indexOf(":");
            if (index >= 0) addItem({ key: line.slice(0, index).trim(), value: line.slice(index + 1).trim() });
          }
        } else if (Array.isArray(items)) {
          items.forEach(addItem);
        }
      },
      repopulate(items) {
        assertWritable();
        list.clear();
        list.populate(items);
      },
      assimilate(sourceList, prune) {
        assertWritable();
        let items = [];
        if (sourceList && typeof sourceList.all === "function") items = sourceList.all();
        else if (Array.isArray(sourceList)) items = sourceList;
        items.forEach((item) => list.upsert(item));
        if (prune && items.length) {
          const keep = {};
          for (const item of items) keep[String(item.key).toLowerCase()] = true;
          for (const key of keys().slice()) {
            if (!keep[key.toLowerCase()]) {
              delete headers()[key];
              if (source.trackDeleted) source.trackDeleted(key);
            }
          }
        }
      }
    };
    return list;
  };

  globalThis.req = {
    method: input.req.method,
    url: input.req.url,
    headers: rawReqHeaders,
    body: parseJsonBody(input.req.body),
    name: input.req.name || "",
    tags: (input.req.tags || []).slice(),
    pathParams: (input.req.pathParams || []).map((param) => ({ name: param.name, value: param.value, type: param.type })),
    timeout: input.req.timeout_ms === null || input.req.timeout_ms === undefined ? undefined : input.req.timeout_ms,
    maxRedirects: input.req.max_redirects === null || input.req.max_redirects === undefined ? undefined : input.req.max_redirects,
    getUrl() { return this.url; },
    setUrl(value) { this.url = String(value); },
    getMethod() { return this.method; },
    setMethod(value) { this.method = String(value); },
    getHost() {
      try { return parseUrlParts(this.url).host; } catch (_) { return ""; }
    },
    getPath() {
      try {
        let pathname = parseUrlParts(this.url).pathname;
        if (this.pathParams && Array.isArray(this.pathParams)) {
          const params = this.pathParams;
          pathname = pathname.split("/").map((segment) => {
            if (segment.startsWith(":")) {
              const name = segment.slice(1);
              const param = params.find((entry) => entry.name === name);
              if (param && param.enabled !== false && param.value !== null && param.value !== undefined && String(param.value).trim() !== "") {
                return String(param.value);
              }
            }
            return segment;
          }).join("/");
        }
        return pathname;
      } catch (_) { return ""; }
    },
    getQueryString() {
      try { return parseUrlParts(this.url).queryString; } catch (_) { return ""; }
    },
    getAuthMode() { return input.req.auth_mode || "none"; },
    getHeaders() { return this.headers; },
    setHeaders(headers) { this.headers = headers || {}; },
    deleteHeaders(names) {
      for (const name of (names || [])) this.deleteHeader(name);
    },
    getHeader(name) { return this.headers[String(name)]; },
    setHeader(name, value) { this.headers[String(name)] = value; },
    deleteHeader(name) {
      const key = String(name);
      delete this.headers[key];
      trackDeleted(key);
    },
    removeHeader(name) { this.deleteHeader(name); },
    getBody(options) {
      if (options && options.raw) return state.rawBody;
      return isJsonHeaders(this.headers) ? parseJsonBody(state.rawBody) : state.rawBody;
    },
    setBody(value, options) {
      globalThis.__apicat_body_set = true;
      const raw = options && options.raw;
      if (raw) {
        state.rawBody = value;
        this.body = value;
        return;
      }
      if (value !== null && typeof value === "object") {
        if (isJsonHeaders(this.headers)) {
          try { state.rawBody = JSON.stringify(value); } catch (_) { state.rawBody = value; }
        } else {
          state.rawBody = value;
        }
        this.body = value;
        return;
      }
      state.rawBody = value === undefined || value === null ? "" : value;
      this.body = state.rawBody;
    },
    getPathParams() {
      return (this.pathParams || []).map((param) => ({ name: param.name, value: param.value, type: param.type }));
    },
    getTags() { return (this.tags || []).slice(); },
    getName() { return this.name; },
    getTimeout() { return this.timeout; },
    setTimeout(value) { this.timeout = Number(value); },
    setMaxRedirects(value) { this.maxRedirects = Number(value); },
    disableParsingResponseJson() { this.__disableParsingResponseJson = true; },
    onFail(callback) {
      if (typeof callback === "function") { this.__onFail = callback; }
      else if (callback) throw new Error(String(callback) + " is not a function");
    },
    getExecutionMode() { return input.req.execution_mode || "standalone"; }
  };
  const state = { rawBody: input.req.body };
  globalThis.__apicat_state = state;
  globalThis.req.__getRawBody = () => state.rawBody;
  globalThis.req.__getDeletedHeaders = () => deletedHeaderNames.slice();
  globalThis.req.headerList = makeHeaderList({
    get headers() { return globalThis.req.headers; },
    trackDeleted: trackDeleted,
    untrackDeleted: untrackDeleted
  }, true);

  // ---- Response ----------------------------------------------------------
  if (input.res) {
    const resHeaders = lowerHeaders(input.res.headers);
    let resBody = parseJsonBody(input.res.body_text);
    let resDataBuffer = input.res.data_buffer
      ? decodeBase64(input.res.data_buffer)
      : encodeUtf8(input.res.body_text);
    const readOnlyList = makeHeaderList({ headers: resHeaders }, false);
    // The official response is callable via @usebruno/query's get.
    const resObject = function (...args) {
      return queryGet.apply(null, [resBody].concat(args));
    };
    resObject.status = input.res.status;
    resObject.statusText = input.res.status_text;
    resObject.body = resBody;
    resObject.headers = resHeaders;
    resObject.responseTime = Number(input.res.response_time_ms);
    resObject.url = input.res.url || "";
    resObject.headerList = readOnlyList;
    resObject.getStatus = function () { return resObject.status; };
    resObject.getStatusText = function () { return resObject.statusText; };
    resObject.getBody = function () { return resBody; };
    resObject.setBody = function (value) {
      resBody = clone(value);
      resObject.body = resBody;
      out.res_body_set = true;
      out.res_body = clone(value);
      if (value === null || value === undefined) {
        resDataBuffer = [];
      } else if (typeof value === "string") {
        resDataBuffer = encodeUtf8(value);
      } else {
        try { resDataBuffer = encodeUtf8(JSON.stringify(value)); } catch (_) { resDataBuffer = []; }
      }
    };
    resObject.getHeader = function (name) {
      if (typeof name !== "string") return null;
      return resHeaders[name.toLowerCase()];
    };
    resObject.getHeaders = function () { return resObject.headers; };
    resObject.getUrl = function () { return resObject.url; };
    resObject.getResponseTime = function () { return resObject.responseTime; };
    resObject.getSize = function () {
      const bodySize = out.res_body_set || input.res.data_buffer
        ? resDataBuffer.length
        : input.res.size;
      const lines = ["HTTP/1.1 " + input.res.status + " " + input.res.status_text];
      for (const [key, value] of input.res.headers) lines.push(key + ": " + value);
      lines.push("", "");
      const headerSize = byteLength(lines.join("\r\n"));
      return { header: headerSize, body: bodySize, total: headerSize + bodySize };
    };
    resObject.getDataBuffer = function () {
      return toDataBuffer(resDataBuffer.slice());
    };
    globalThis.res = resObject;
  }

  // ---- bru ---------------------------------------------------------------
  // Variables keep the value a script set (objects stay objects for
  // getVar/getAllVars and interpolation); the cross-boundary maps receive
  // their JSON text form.
  const storedText = (value) => isObject(value) ? JSON.stringify(value) : String(value);
  const setVar = (name, value) => {
    if (!name) throw new Error("Creating a variable without specifying a name is not allowed.");
    assertVariableName(name);
    const key = String(name);
    runtimeVars[key] = value;
    store[key] = value;
    out.vars[key] = storedText(value);
  };
  const setEnvVar = (name, value) => {
    if (!name) throw new Error("Creating a env variable without specifying a name is not allowed.");
    assertVariableName(name);
    const key = String(name);
    envVars[key] = value;
    store[key] = value;
    out.env_vars[key] = storedText(value);
  };
  const setCollectionVar = (name, value) => {
    if (!name) throw new Error("Creating a variable without specifying a name is not allowed.");
    assertVariableName(name);
    const key = String(name);
    collectionVars[key] = value;
    store[key] = value;
    out.collection_vars[key] = storedText(value);
  };
  // ---- Cookies -----------------------------------------------------------
  const cookieState = (input.cookies || []).map((cookie) => ({
    key: cookie.key,
    value: cookie.value,
    domain: cookie.domain || "",
    path: cookie.path || "/",
    secure: !!cookie.secure,
    httpOnly: !!cookie.httpOnly,
    expires: cookie.expires === undefined ? null : cookie.expires,
    hostOnly: !!cookie.hostOnly,
    sameSite: cookie.sameSite === undefined ? null : cookie.sameSite
  }));
  const cookieHostName = (host) => {
    const text = String(host || "").toLowerCase();
    // IPv6 literals arrive as `[::1]` (or `[::1]:8080` from a raw authority).
    if (text.charAt(0) === "[") {
      const end = text.indexOf("]");
      return end > 0 ? text.slice(0, end + 1) : text;
    }
    const colon = text.indexOf(":");
    return colon >= 0 ? text.slice(0, colon) : text;
  };
  const cookieIsLoopback = (host) => {
    const name = host.replace(/^\[|\]$/g, "").replace(/\.+$/, "");
    if (name === "::1") return true;
    if (name === "localhost" || name.endsWith(".localhost")) return true;
    const octets = name.split(".");
    if (octets.length !== 4) return false;
    return octets[0] === "127" && octets.every((part) => {
      const value = Number(part);
      return part !== "" && Number.isInteger(value) && value >= 0 && value <= 255;
    });
  };
  const cookieUrlParts = (raw) => {
    const text = String(raw === undefined || raw === null ? "" : raw).trim();
    const parts = parseUrlParts(text);
    const scheme = text.indexOf("://") >= 0 ? text.slice(0, text.indexOf("://")).toLowerCase() : "http";
    const host = cookieHostName(parts.host);
    const pathname = parts.pathname || "/";
    // Matches Bruno's `isPotentiallyTrustworthyOrigin`: https/wss/file, or a
    // loopback host (localhost, *.localhost, 127.0.0.0/8, ::1).
    const trustworthy = scheme === "https" || scheme === "wss" || scheme === "file" || cookieIsLoopback(host);
    return { host: host, pathname: pathname, secure: trustworthy };
  };
  const cookieMatchesUrl = (cookie, parts) => {
    const domain = cookieHostName(cookie.domain || "");
    const host = parts.host;
    if (!domain) return false;
    let domainOk = false;
    if (cookie.hostOnly) {
      domainOk = host === domain;
    } else if (domain.charAt(0) === ".") {
      domainOk = host === domain.slice(1) || host.endsWith(domain);
    } else {
      domainOk = host === domain || host.endsWith("." + domain);
    }
    if (!domainOk) return false;
    if (cookie.secure && !parts.secure) return false;
    if (cookie.expires !== null && cookie.expires !== undefined && cookie.expires * 1000 <= Date.now()) return false;
    const path = String(cookie.path || "/");
    if (path === "/") return true;
    if (parts.pathname === path) return true;
    const prefix = path.endsWith("/") ? path : path + "/";
    return parts.pathname.indexOf(prefix) === 0;
  };
  const cookieExpiresValue = (cookie) => {
    if (cookie.expires === null || cookie.expires === undefined) return "Infinity";
    return new Date(cookie.expires * 1000);
  };
  // The official CookieList normalizes items to these seven fields.
  const cookieClone = (cookie) => ({
    key: cookie.key,
    value: cookie.value,
    domain: cookie.domain,
    path: cookie.path,
    secure: !!cookie.secure,
    httpOnly: !!cookie.httpOnly,
    expires: cookieExpiresValue(cookie)
  });
  const cookieJarClone = (cookie) => Object.assign(cookieClone(cookie), {
    hostOnly: !!cookie.hostOnly,
    sameSite: cookie.sameSite === undefined ? null : cookie.sameSite
  });
  const cookieCurrentUrl = () => interpolate(globalThis.req.url || "");
  const cookiesFor = (url) => {
    const parts = cookieUrlParts(url);
    return cookieState.filter((cookie) => cookieMatchesUrl(cookie, parts));
  };
  // Official success callbacks: reads get `(null, value)`, writes get
  // `(undefined)`; failures get the error alone.
  const callCookieCallback = (callback, error, value) => {
    if (typeof callback !== "function") return;
    if (error) {
      callback(error);
    } else if (value !== undefined) {
      callback(null, value);
    } else {
      callback(undefined);
    }
  };
  const cookieDefaultPath = (rawUrl) => {
    const parts = cookieUrlParts(rawUrl);
    const pathname = parts.pathname || "/";
    const end = pathname.lastIndexOf("/");
    return end > 0 ? pathname.slice(0, end) : "/";
  };
  const normalizeCookieExpires = (value) => {
    if (value === undefined || value === null || value === "Infinity") return null;
    if (typeof value === "number" && isFinite(value)) {
      return Math.floor(value > 1e12 ? value / 1000 : value);
    }
    if (typeof value === "string") {
      const time = Date.parse(value);
      return isNaN(time) ? null : Math.floor(time / 1000);
    }
    try {
      if (typeof value.getTime === "function") return Math.floor(value.getTime() / 1000);
    } catch (_) {}
    return null;
  };
  const cookieInputFrom = (obj, url) => {
    if (!obj || typeof obj !== "object") return null;
    // The official jar accepts `{ name }` as an alias for `{ key }`.
    const rawKey = obj.key === undefined || obj.key === null || String(obj.key) === ""
      ? obj.name
      : obj.key;
    const key = rawKey === undefined || rawKey === null ? "" : String(rawKey);
    if (!key) return null;
    const parts = cookieUrlParts(url);
    const explicitDomain = obj.domain !== undefined && obj.domain !== null && String(obj.domain) !== "";
    const hostOnly = !!obj.hostOnly || (key.indexOf("__Host-") === 0 && !explicitDomain);
    const domain = hostOnly || !explicitDomain ? parts.host : String(obj.domain);
    const path = obj.path === undefined || obj.path === null || String(obj.path) === ""
      ? cookieDefaultPath(url)
      : String(obj.path);
    const maxAgeValue = obj.maxAge === undefined || obj.maxAge === null ? null : Number(obj.maxAge);
    return {
      key: key,
      value: obj.value === undefined || obj.value === null ? "" : String(obj.value),
      domain: domain,
      path: path,
      secure: !!obj.secure,
      httpOnly: !!obj.httpOnly,
      expires: normalizeCookieExpires(obj.expires),
      maxAge: maxAgeValue !== null && isFinite(maxAgeValue) ? Math.floor(maxAgeValue) : null,
      sameSite: obj.sameSite === undefined || obj.sameSite === null ? null : String(obj.sameSite),
      hostOnly: hostOnly
    };
  };
  const cookieChangeRemove = (cookie) => {
    out.cookie_changes.push({ op: "remove", domain: cookie.domain, path: cookie.path, name: cookie.key });
  };
  const removeCookieObjects = (list) => {
    for (const cookie of list) {
      const index = cookieState.findIndex((entry) =>
        entry.key === cookie.key && entry.domain === cookie.domain && entry.path === cookie.path);
      if (index >= 0) cookieState.splice(index, 1);
      cookieChangeRemove(cookie);
    }
  };
  const jarSetCookie = (rawUrl, nameOrCookie, valueOrCallback, maybeCallback) => {
    let obj = nameOrCookie;
    let callback = typeof maybeCallback === "function" ? maybeCallback : undefined;
    if (typeof nameOrCookie === "string") {
      obj = { key: nameOrCookie, value: typeof valueOrCallback === "string" ? valueOrCallback : "" };
      if (typeof valueOrCallback === "function") callback = valueOrCallback;
    } else if (callback === undefined && typeof valueOrCallback === "function") {
      callback = valueOrCallback;
    }
    const url = interpolate(String(rawUrl === undefined || rawUrl === null ? "" : rawUrl));
    if (!url) {
      const error = new Error("URL is required");
      if (typeof callback === "function") return callCookieCallback(callback, error);
      throw error;
    }
    if (!cookieUrlParts(url).host) {
      const error = new Error("Invalid URL");
      if (typeof callback === "function") return callCookieCallback(callback, error);
      throw error;
    }
    if (typeof nameOrCookie === "string" && !nameOrCookie) {
      const error = new Error("Cookie name is required");
      if (typeof callback === "function") return callCookieCallback(callback, error);
      throw error;
    }
    if (typeof nameOrCookie !== "string" && (!nameOrCookie || typeof nameOrCookie !== "object")) {
      const error = new Error("Invalid arguments passed to setCookie");
      if (typeof callback === "function") return callCookieCallback(callback, error);
      throw error;
    }
    const input = cookieInputFrom(obj, url);
    if (!input) {
      const error = new Error("cookieObject.key (name) is required");
      if (typeof callback === "function") return callCookieCallback(callback, error);
      throw error;
    }
    // tough-cookie silently drops `__Host-` cookies that are not Secure,
    // not on `/`, or carry an explicit Domain attribute.
    const explicitDomain = obj && typeof obj === "object" && obj.domain !== undefined && obj.domain !== null && String(obj.domain) !== "";
    if (input.key.indexOf("__Host-") === 0
      && (!input.secure || input.path !== "/" || !input.hostOnly || explicitDomain)) {
      if (typeof callback === "function") callCookieCallback(callback, null);
      return;
    }
    const expiresAt = input.maxAge !== null && input.maxAge !== undefined
      ? Math.floor(Date.now() / 1000) + input.maxAge
      : input.expires;
    const index = cookieState.findIndex((entry) =>
      entry.key === input.key && entry.domain.toLowerCase() === input.domain.toLowerCase() && entry.path === input.path);
    if (expiresAt !== null && expiresAt !== undefined && expiresAt * 1000 <= Date.now()) {
      if (index >= 0) cookieState.splice(index, 1);
      cookieChangeRemove({ domain: input.domain, path: input.path, key: input.key });
    } else {
      const stored = {
        key: input.key, value: input.value, domain: input.domain, path: input.path,
        secure: !!input.secure, httpOnly: !!input.httpOnly, expires: expiresAt,
        hostOnly: !!input.hostOnly, sameSite: input.sameSite
      };
      if (index >= 0) cookieState[index] = stored;
      else cookieState.push(stored);
      out.cookie_changes.push({ op: "set", url: url, cookie: input });
    }
    if (typeof callback === "function") callCookieCallback(callback, null);
  };
  const jarDeleteCookie = (rawUrl, name, callback) => {
    const url = interpolate(String(rawUrl === undefined || rawUrl === null ? "" : rawUrl));
    const parts = cookieUrlParts(url);
    const matches = cookiesFor(url).filter((cookie) => cookie.key === String(name));
    if (!matches.length) {
      callCookieCallback(callback, null);
      return;
    }
    let chosen = matches.find((cookie) => cookie.path === parts.pathname);
    if (!chosen) {
      chosen = matches.slice().sort((a, b) => String(b.path).length - String(a.path).length)[0];
    }
    removeCookieObjects([chosen]);
    callCookieCallback(callback, null);
  };
  const jarDeleteCookies = (rawUrl, callback) => {
    const url = interpolate(String(rawUrl === undefined || rawUrl === null ? "" : rawUrl));
    removeCookieObjects(cookiesFor(url));
    callCookieCallback(callback, null);
  };
  const cookieListForUrl = (url) => cookiesFor(url).map(cookieClone);
  const cookieJarListForUrl = (url) => cookiesFor(url).map(cookieJarClone);
  const cookieGetForUrl = (url, name) => {
    const matches = cookiesFor(url).filter((cookie) => cookie.key === String(name));
    if (!matches.length) return undefined;
    // tough-cookie orders cookies with the most specific path first.
    const chosen = matches.slice().sort((a, b) => String(b.path).length - String(a.path).length)[0];
    return cookieJarClone(chosen);
  };
  const jarFailure = (callback, error) => {
    if (typeof callback === "function") {
      callCookieCallback(callback, error);
      return;
    }
    throw error;
  };
  const jarUrlRequired = (url) => {
    const target = interpolate(String(url === undefined || url === null ? "" : url));
    return target ? null : new Error("URL is required");
  };
  const makeCookieJar = () => ({
    getCookie(url, name, callback) {
      if (!url || !name) {
        return jarFailure(callback, new Error("URL and cookie name are required"));
      }
      const result = cookieGetForUrl(url, name);
      const value = result === undefined ? null : result;
      callCookieCallback(callback, null, value);
      return value;
    },
    getCookies(url, callback) {
      const error = jarUrlRequired(url);
      if (error) return jarFailure(callback, error);
      const result = cookieJarListForUrl(url);
      callCookieCallback(callback, null, result);
      return result;
    },
    setCookie(url, nameOrCookie, valueOrCallback, maybeCallback) {
      return jarSetCookie(url, nameOrCookie, valueOrCallback, maybeCallback);
    },
    setCookies(url, cookies, callback) {
      const fail = (error) => {
        if (typeof callback === "function") return callCookieCallback(callback, error);
        throw error;
      };
      const target = interpolate(String(url === undefined || url === null ? "" : url));
      if (!target) return fail(new Error("URL is required"));
      if (!Array.isArray(cookies)) return fail(new Error("setCookies expects an array of cookie objects"));
      try {
        for (const cookie of cookies) jarSetCookie(url, cookie);
      } catch (error) {
        return fail(error);
      }
      callCookieCallback(callback, null);
    },
    hasCookie(url, name, callback) {
      if (!url || !name) {
        return jarFailure(callback, new Error("URL and cookie name are required"));
      }
      const result = cookiesFor(url).some((cookie) => cookie.key === String(name));
      callCookieCallback(callback, null, result);
      return result;
    },
    deleteCookie(url, name, callback) {
      if (!url || !name) {
        return jarFailure(callback, new Error("URL and cookie name are required"));
      }
      jarDeleteCookie(url, name, callback);
    },
    deleteCookies(url, callback) {
      const error = jarUrlRequired(url);
      if (error) return jarFailure(callback, error);
      jarDeleteCookies(url, callback);
    },
    clear(callback) {
      cookieState.length = 0;
      out.cookie_changes.push({ op: "clear_all" });
      callCookieCallback(callback, null);
    }
  });
  const currentCookieList = () => cookieListForUrl(cookieCurrentUrl());
  const currentCookieItem = (name) => {
    const matches = cookiesFor(cookieCurrentUrl()).filter((cookie) => cookie.key === String(name));
    return matches.length ? matches[matches.length - 1] : undefined;
  };
  const cookieListApi = {
    get(name) {
      const cookie = currentCookieItem(name);
      return cookie ? cookie.value : undefined;
    },
    one(name) {
      const cookie = currentCookieItem(name);
      return cookie ? cookieClone(cookie) : undefined;
    },
    all() { return currentCookieList(); },
    idx(index) { return currentCookieList()[Number(index)]; },
    count() { return currentCookieList().length; },
    has(nameOrItem, value) {
      const name = isObject(nameOrItem) ? nameOrItem.key : nameOrItem;
      const matches = cookiesFor(cookieCurrentUrl()).filter((cookie) => cookie.key === String(name));
      if (!matches.length) return false;
      if (value !== undefined) return matches.some((cookie) => cookie.value === value);
      return true;
    },
    find(fn, context) { return currentCookieList().find((cookie, index) => fn.call(context, cookie, index)); },
    filter(fn, context) { return currentCookieList().filter((cookie, index) => fn.call(context, cookie, index)); },
    indexOf(item) {
      const list = currentCookieList();
      if (typeof item === "string") return list.findIndex((cookie) => cookie.key === item);
      if (!item || typeof item !== "object") return -1;
      return list.findIndex((cookie) => cookie.key === item.key && cookie.value === item.value);
    },
    each(fn, context) { currentCookieList().forEach((cookie, index) => fn.call(context, cookie, index)); },
    map(fn, context) { return currentCookieList().map((cookie, index) => fn.call(context, cookie, index)); },
    reduce(fn, initial, context) {
      const list = currentCookieList();
      const callback = (acc, cookie, index) => fn.call(context, acc, cookie, index);
      if (arguments.length > 1) return list.reduce(callback, initial);
      return list.reduce(callback);
    },
    toObject() {
      const object = {};
      for (const cookie of cookiesFor(cookieCurrentUrl())) object[cookie.key] = cookie.value;
      return object;
    },
    toString() {
      return cookiesFor(cookieCurrentUrl()).map((cookie) => cookie.key + "=" + cookie.value).join("; ");
    },
    toJSON() { return currentCookieList(); },
    upsert(cookieObj, callback) {
      if (!cookieObj || typeof cookieObj !== "object") {
        const error = new Error("cookieObj must be a non-null object");
        if (typeof callback === "function") return callCookieCallback(callback, error);
        throw error;
      }
      const url = cookieCurrentUrl();
      if (!url) {
        callCookieCallback(callback, null);
        return;
      }
      jarSetCookie(url, cookieObj, callback);
    },
    add(cookieObj, callback) { return cookieListApi.upsert(cookieObj, callback); },
    append(cookieObj, callback) { return cookieListApi.upsert(cookieObj, callback); },
    remove(name, callback) { jarDeleteCookie(cookieCurrentUrl(), name, callback); },
    delete(name, callback) { return cookieListApi.remove(name, callback); },
    clear(callback) { jarDeleteCookies(cookieCurrentUrl(), callback); },
    jar() { return makeCookieJar(); }
  };

  // ---- bru.sendRequest ---------------------------------------------------
  // The official call hands its config to axios and settles with the axios
  // response; the transport itself runs in Rust behind __apicat_sendRequest.
  // `{{variables}}` are not interpolated here, as in the official API.
  const sendRequestHeaders = (given) => {
    const headers = [];
    if (!given || typeof given !== "object") return headers;
    for (const name of Object.keys(given)) {
      const value = given[name];
      if (value === undefined || value === null) continue;
      headers.push([String(name), Array.isArray(value) ? value.map((item) => String(item)).join(", ") : String(value)]);
    }
    return headers;
  };
  const sendRequestConfig = (options) => {
    const config = typeof options === "string" ? { url: options } : (options || {});
    const headers = sendRequestHeaders(config.headers);
    let url = config.url === undefined || config.url === null ? "" : String(config.url);
    let body = null;
    const data = config.data;
    if (data !== undefined && data !== null) {
      if (typeof data === "string") body = data;
      else if (typeof data === "object") {
        try { body = JSON.stringify(data); } catch (_) { body = String(data); }
        if (!headers.some((pair) => pair[0].toLowerCase() === "content-type")) headers.push(["Content-Type", "application/json"]);
      } else body = String(data);
    }
    const params = config.params;
    if (params && typeof params === "object") {
      const pairs = [];
      for (const name of Object.keys(params)) {
        const value = params[name];
        if (value === undefined || value === null) continue;
        const values = Array.isArray(value) ? value : [value];
        for (const item of values) pairs.push(encodeURIComponent(name) + "=" + encodeURIComponent(String(item)));
      }
      if (pairs.length) url += (url.indexOf("?") >= 0 ? "&" : "?") + pairs.join("&");
    }
    const timeout = Number(config.timeout);
    return {
      method: config.method === undefined || config.method === null ? "GET" : String(config.method),
      url: url,
      headers: headers,
      body: body,
      timeout_ms: isFinite(timeout) && timeout > 0 ? timeout : null
    };
  };
  const sendRequestResponse = (payload) => {
    // Axios hands response headers back with lower-cased names and parses a
    // JSON body whatever its content type.
    const headers = {};
    for (const pair of payload.headers || []) {
      if (!Array.isArray(pair) || pair.length < 2) continue;
      headers[String(pair[0]).toLowerCase()] = pair[1];
    }
    let data = payload.body === undefined || payload.body === null ? "" : payload.body;
    if (payload.body_is_json) {
      try { data = JSON.parse(payload.body); } catch (_) { data = payload.body; }
    }
    return {
      status: payload.status,
      statusText: payload.status_text,
      headers: headers,
      data: data,
      dataBuffer: payload.data_buffer,
      size: payload.size,
      duration: payload.duration_ms,
      responseTime: payload.duration_ms,
      url: payload.url
    };
  };
  // Axios rejects out-of-range statuses unless `validateStatus` accepts them.
  const sendRequestFailure = (message, status, response) => {
    const error = new Error(message);
    if (typeof status === "number") {
      error.status = status;
      error.code = status >= 400 && status < 500 ? "ERR_BAD_REQUEST" : "ERR_BAD_RESPONSE";
    }
    if (response) error.response = response;
    return error;
  };
  const sendRequestApi = (options, callback) => {
    return new Promise((resolve, reject) => {
      const config = typeof options === "object" && options !== null ? options : {};
      let response = null;
      let failure = null;
      try {
        const payload = JSON.parse(__apicat_sendRequest(JSON.stringify(sendRequestConfig(options))));
        if (payload.ok) response = sendRequestResponse(payload.response);
        else failure = sendRequestFailure(String(payload.error), null, null);
      } catch (error) {
        failure = error instanceof Error ? error : sendRequestFailure(String(error && error.message || error), null, null);
      }
      const accepts = typeof config.validateStatus === "function" ? config.validateStatus : (status) => status >= 200 && status < 300;
      if (response && !accepts(response.status)) {
        failure = sendRequestFailure("Request failed with status code " + response.status, response.status, response);
      }
      // With a callback the official call resolves with the response, or with
      // nothing when the request failed, and calls back first.
      if (typeof callback === "function") {
        try { callback(failure, failure ? null : response); } catch (error) { reject(error); return; }
        resolve(failure ? undefined : response);
        return;
      }
      if (failure) { reject(failure); return; }
      resolve(response);
    });
  };

  globalThis.bru = {
    cookies: cookieListApi,
    sendRequest: sendRequestApi,
    setVar: setVar,
    getVar(name) {
      assertVariableName(name);
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(runtimeVars, key) ? interpolate(runtimeVars[key]) : undefined;
    },
    hasVar(name) { return Object.prototype.hasOwnProperty.call(runtimeVars, String(name)); },
    deleteVar(name) { out.remove_vars.push(String(name)); delete store[String(name)]; delete runtimeVars[String(name)]; },
    deleteAllVars() { for (const key of Object.keys(runtimeVars)) out.remove_vars.push(key); for (const key of Object.keys(runtimeVars)) delete runtimeVars[key]; },
    getAllVars() { return Object.assign({}, runtimeVars); },
    setEnvVar: setEnvVar,
    getEnvVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(envVars, key) ? interpolate(envVars[key]) : undefined;
    },
    hasEnvVar(name) { return Object.prototype.hasOwnProperty.call(envVars, String(name)); },
    deleteEnvVar(name) {
      if (String(name) === "__name__") return;
      out.env_remove.push(String(name));
      delete store[String(name)];
      delete envVars[String(name)];
    },
    deleteAllEnvVars() {
      for (const key of Object.keys(envVars)) if (key !== "__name__") out.env_remove.push(key);
      for (const key of Object.keys(envVars)) if (key !== "__name__") delete envVars[key];
    },
    getAllEnvVars() { return Object.assign({}, envVars); },
    getEnvName() { return input.env_name === null || input.env_name === undefined ? undefined : input.env_name; },
    getProcessEnv(key) {
      return Object.prototype.hasOwnProperty.call(processEnv, String(key)) ? processEnv[String(key)] : undefined;
    },
    setCollectionVar: setCollectionVar,
    getCollectionVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(collectionVars, key) ? interpolate(collectionVars[key]) : undefined;
    },
    hasCollectionVar(name) { return Object.prototype.hasOwnProperty.call(collectionVars, String(name)); },
    deleteCollectionVar(name) {
      out.collection_vars_remove.push(String(name));
      delete collectionVars[String(name)];
    },
    deleteAllCollectionVars() {
      for (const key of Object.keys(collectionVars)) out.collection_vars_remove.push(key);
      for (const key of Object.keys(collectionVars)) delete collectionVars[key];
    },
    getAllCollectionVars() { return Object.assign({}, collectionVars); },
    getFolderVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(folderVars, key) ? interpolate(folderVars[key]) : undefined;
    },
    getRequestVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(requestVars, key) ? interpolate(requestVars[key]) : undefined;
    },
    interpolate: interpolate,
    setGlobalEnvVar(name, value) {
      const key = String(name);
      globals[key] = String(value);
      out.global_env_vars[key] = String(value);
    },
    getGlobalEnvVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(globals, key) ? interpolate(globals[key]) : undefined;
    },
    hasGlobalEnvVar(name) { return Object.prototype.hasOwnProperty.call(globals, String(name)); },
    deleteGlobalEnvVar(name) {
      const key = String(name);
      delete globals[key];
      out.global_env_remove.push(key);
    },
    deleteAllGlobalEnvVars() {
      for (const key of Object.keys(globals)) out.global_env_remove.push(key);
      for (const key of Object.keys(globals)) delete globals[key];
    },
    getAllGlobalEnvVars() { return Object.assign({}, globals); },
    getGlobalEnvName() { return input.global_env_name === null ? undefined : input.global_env_name; },
    getCollectionName() { return input.collection_name || ""; },
    isSafeMode() { return false; },
    sleep(ms) {
      const end = Date.now() + Number(ms || 0);
      while (Date.now() < end) {}
      return Promise.resolve();
    },
    utils: {
      minifyJson(value) {
        if (value === null || value === undefined) throw new Error("Failed to minify");
        if (isObject(value)) return JSON.stringify(value);
        if (typeof value === "string") {
          const trimmed = value.trim();
          if (!trimmed) return trimmed;
          return JSON.stringify(JSON.parse(trimmed));
        }
        throw new TypeError("minifyJson expects a string or object");
      },
      minifyXml(value) {
        if (value === null || value === undefined) throw new Error("Failed to minify");
        if (typeof value === "string") return value.replace(/>\s+</g, "><").trim();
        throw new TypeError("minifyXml expects a string");
      }
    },
    cwd() { return input.cwd; },
    runner: {
      stopExecution() { out.stop = true; },
      skipRequest() { out.skip = true; },
      setNextRequest(name) { setNextRequestValue(name); }
    },
    setNextRequest(name) { setNextRequestValue(name); }
  };
  const setNextRequestValue = (name) => {
    if (name === null) {
      out.next_request = null;
      out.next_request_stop = true;
    } else if (name === undefined) {
      out.next_request = null;
      out.next_request_stop = false;
    } else {
      out.next_request = String(name);
      out.next_request_stop = false;
    }
  };

  // ---- expect (Chai subset) ---------------------------------------------
  globalThis.expect = (actual) => {
    const state = { negate: false, deep: false, any: false, all: false };
    const fail = (message) => { throw new Error(message); };
    const check = (ok, description) => {
      const passes = state.negate ? !ok : ok;
      state.negate = false;
      state.deep = false;
      state.any = false;
      state.all = false;
      if (!passes) fail("expected " + stdout(actual) + " to " + description);
      return api;
    };
    const compare = (value) => state.deep ? deepEqual(actual, value) : actual === value;
    const api = {
      get to() { return api; },
      get be() { return api; },
      get been() { return api; },
      get is() { return api; },
      get that() { return api; },
      get which() { return api; },
      get and() { return api; },
      get has() { return api; },
      get have() { return api; },
      get with() { return api; },
      get at() { return api; },
      get of() { return api; },
      get same() { return api; },
      get but() { return api; },
      get does() { return api; },
      get not() { state.negate = !state.negate; return api; },
      get deep() { state.deep = true; return api; },
      get nested() { return api; },
      get own() { return api; },
      get ordered() { return api; },
      get any() { state.any = true; return api; },
      get all() { state.all = true; return api; },
      get true() { return check(actual === true, "be true"); },
      get false() { return check(actual === false, "be false"); },
      get null() { return check(actual === null, "be null"); },
      get undefined() { return check(actual === undefined, "be undefined"); },
      get NaN() { return check(typeof actual === "number" && isNaN(actual), "be NaN"); },
      get exist() { return check(actual !== null && actual !== undefined, "exist"); },
      get ok() { return check(Boolean(actual), "be truthy"); },
      get empty() {
        let empty = false;
        if (actual === null || actual === undefined || actual === "") empty = true;
        else if (Array.isArray(actual)) empty = actual.length === 0;
        else if (typeof actual === "string") empty = actual.length === 0;
        else if (isObject(actual)) empty = Object.keys(actual).length === 0;
        return check(empty, "be empty");
      },
      equal(expected) { return check(compare(expected), "equal " + stdout(expected)); },
      equals(expected) { return check(compare(expected), "equal " + stdout(expected)); },
      eq(expected) { return check(compare(expected), "equal " + stdout(expected)); },
      eql(expected) { return check(deepEqual(actual, expected), "deep equal " + stdout(expected)); },
      eqls(expected) { return check(deepEqual(actual, expected), "deep equal " + stdout(expected)); },
      include(expected) { return check(contains(actual, expected), "include " + stdout(expected)); },
      includes(expected) { return check(contains(actual, expected), "include " + stdout(expected)); },
      contain(expected) { return check(contains(actual, expected), "include " + stdout(expected)); },
      contains(expected) { return check(contains(actual, expected), "include " + stdout(expected)); },
      match(pattern) { return check(new RegExp(pattern).test(String(actual)), "match " + pattern); },
      string(expected) {
        if (expected === undefined) return check(typeof actual === "string", "be a string");
        return check(actual === expected, "equal " + stdout(expected));
      },
      number(expected) {
        if (expected === undefined) return check(typeof actual === "number", "be a number");
        return check(actual === expected, "equal " + stdout(expected));
      },
      boolean(expected) {
        if (expected === undefined) return check(typeof actual === "boolean", "be a boolean");
        return check(actual === expected, "equal " + stdout(expected));
      },
      function() { return check(typeof actual === "function", "be a function"); },
      object() { return check(actual !== null && typeof actual === "object" && !Array.isArray(actual), "be an object"); },
      array() { return check(Array.isArray(actual), "be an array"); },
      instanceof(constructor) { return check(actual instanceof constructor, "be an instance of " + constructor); },
      property(name, value) {
        const has = actual !== null && actual !== undefined && (typeof actual === "object" || typeof actual === "string") && Object.prototype.hasOwnProperty.call(actual, name);
        if (arguments.length > 1) return check(has && deepEqual(actual[name], value), "have property " + name);
        return check(has, "have property " + name);
      },
      ownProperty(name) {
        return check(actual !== null && actual !== undefined && Object.prototype.hasOwnProperty.call(actual, name), "have own property " + name);
      },
      keys() {
        let expected = Array.prototype.slice.call(arguments);
        if (expected.length === 1 && Array.isArray(expected[0])) expected = expected[0];
        const actualKeys = actual !== null && actual !== undefined ? Object.keys(actual) : [];
        const ok = expected.every((key) => actualKeys.indexOf(key) >= 0) && (state.any || actualKeys.length === expected.length);
        return check(ok, "have keys " + stdout(expected));
      },
      members(expected) {
        if (!Array.isArray(actual) || !Array.isArray(expected)) return check(false, "have the same members");
        const remaining = actual.slice();
        let ok = expected.length === actual.length;
        for (const item of expected) {
          const index = remaining.findIndex((entry) => deepEqual(entry, item));
          if (index < 0) { ok = false; break; }
          remaining.splice(index, 1);
        }
        return check(ok, "have the same members");
      },
      oneOf(list) {
        return check(Array.isArray(list) && list.some((item) => deepEqual(item, actual)), "be one of " + stdout(list));
      },
      lengthOf(length) {
        const len = actual === null || actual === undefined ? -1 : actual.length;
        return check(len === length, "have length " + length);
      },
      length(length) { return api.lengthOf(length); },
      above(number) { return check(Number(actual) > number, "be above " + number); },
      greaterThan(number) { return check(Number(actual) > number, "be above " + number); },
      below(number) { return check(Number(actual) < number, "be below " + number); },
      lessThan(number) { return check(Number(actual) < number, "be below " + number); },
      atLeast(number) { return check(Number(actual) >= number, "be at least " + number); },
      least(number) { return api.atLeast(number); },
      atMost(number) { return check(Number(actual) <= number, "be at most " + number); },
      most(number) { return api.atMost(number); },
      within(start, finish) { return check(Number(actual) >= start && Number(actual) <= finish, "be within " + start + ".." + finish); },
      closeTo(expected, delta) {
        const tolerance = delta === undefined ? 0.001 : delta;
        return check(Math.abs(Number(actual) - expected) <= tolerance, "be close to " + expected);
      },
      satisfy(fn) { return check(Boolean(fn(actual)), "satisfy the predicate"); },
      a(type) {
        let kind;
        if (Array.isArray(actual)) kind = "array";
        else if (actual === null) kind = "null";
        else kind = typeof actual;
        return check(kind === type, "be a " + type);
      },
      an(type) { return api.a(type); },
      throw(pattern) {
        let threw = false;
        let error = null;
        try { actual(); } catch (caught) { threw = true; error = caught; }
        if (!threw) return check(false, "throw");
        if (pattern === undefined) return check(true, "throw");
        if (pattern instanceof RegExp) return check(pattern.test(String(error && error.message || error)), "throw matching " + pattern);
        return check(String(error && error.message || error).indexOf(String(pattern)) >= 0, "throw including " + pattern);
      },
      respondTo() { return api; },
      change() { return api; },
      increase() { return api; },
      decrease() { return api; }
    };
    return api;
  };

  // ---- test / console ----------------------------------------------------
  globalThis.test = (name, fn) => {
    try { fn(); out.tests.push({ name: String(name), passed: true, error: null }); }
    catch (error) { out.tests.push({ name: String(name), passed: false, error: String(error && error.message || error) }); }
  };
  globalThis.it = globalThis.test;
  globalThis.describe = (name, fn) => { try { fn(); } catch (error) { out.errors.push(String(error && error.message || error)); } };
  const formatArg = (value) => {
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (_) { return String(value); }
  };
  globalThis.console = {
    log(...args) { out.logs.push(args.map(formatArg).join(" ")); },
    info(...args) { out.logs.push(args.map(formatArg).join(" ")); },
    warn(...args) { out.logs.push(args.map(formatArg).join(" ")); },
    error(...args) { out.logs.push(args.map(formatArg).join(" ")); }
  };
  globalThis.require = (name) => { throw new Error("require is not supported by this build: " + name); };
})();
"###
}

/// Runs after the script: the request it leaves behind is the one the script
/// changed. The body a script reads is the raw value; `req.setBody` updates
/// the raw data the epilogue returns, so merely reading `req.body` (parsed
/// JSON) never rewrites the stored text.
fn epilogue() -> &'static str {
    r###"
(function () {
  // A field with several values is one part per value, and a file part
  // without a path is left out.
  const formParts = (items) => {
    const parts = [];
    for (const item of items) {
      if (!item || typeof item !== "object") continue;
      const name = item.name === undefined || item.name === null ? "" : String(item.name);
      const contentType = item.contentType ? String(item.contentType) : null;
      const values = Array.isArray(item.value) ? item.value : [item.value];
      const file = item.type === "file";
      for (let value of values) {
        if (value === undefined || value === null) value = "";
        value = String(value);
        if (file && value === "") continue;
        const part = { name: name, type: file ? "file" : "text", value: value };
        if (contentType) part.contentType = contentType;
        parts.push(part);
      }
    }
    return parts;
  };
  const input = __apicat_input.req;
  const state = globalThis.__apicat_state || { rawBody: input.body };
  // Only a multipart request's array is parts; elsewhere an array is a value.
  const parts = Array.isArray(input.body) && Array.isArray(state.rawBody);
  let body = parts ? formParts(state.rawBody) : state.rawBody;
  if (body === undefined || typeof body === "function") body = "";
  const reqObject = globalThis.req || {};
  const deleted = typeof reqObject.__getDeletedHeaders === "function" ? reqObject.__getDeletedHeaders() : (input.headers_to_delete || []);
  const timeout = reqObject.timeout === undefined || reqObject.timeout === null || isNaN(Number(reqObject.timeout)) ? null : Number(reqObject.timeout);
  const maxRedirects = reqObject.maxRedirects === undefined || reqObject.maxRedirects === null || isNaN(Number(reqObject.maxRedirects)) ? null : Number(reqObject.maxRedirects);
  // Header objects hold values the way the official script API does: an
  // undefined or null value (`req.setHeader('X', bru.getVar('missing'))`)
  // omits the header, and other values go out as text.
  const headerEntries = Object.keys(reqObject.headers || {}).flatMap((key) => {
    const value = reqObject.headers[key];
    if (value === undefined || value === null) return [];
    const text = Array.isArray(value) ? value.map((item) => String(item)).join(", ") : String(value);
    return [[String(key), text]];
  });
  __apicat_out.request = {
    method: reqObject.method === undefined || reqObject.method === null ? input.method : String(reqObject.method),
    url: reqObject.url === undefined || reqObject.url === null ? input.url : String(reqObject.url),
    headers: headerEntries,
    body: body,
    body_is_parts: parts,
    body_set: globalThis.__apicat_body_set || input.body_set === true,
    name: input.name || "",
    tags: input.tags || [],
    pathParams: input.pathParams || [],
    auth_mode: input.auth_mode || "",
    timeout_ms: timeout,
    max_redirects: maxRedirects,
    headers_to_delete: deleted
  };
})();
"###
}
#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ScriptRequest {
        ScriptRequest {
            method: "GET".into(),
            url: "https://example.com".into(),
            headers: Vec::new(),
            body: ScriptBody::Text("stored".into()),
            body_set: false,
            ..ScriptRequest::default()
        }
    }

    #[test]
    fn runs_tests_and_vars() {
        let script = r#"
test("status", function () { expect(200).to.equal(200); });
test("failure", function () { expect(1).to.equal(2); });
bru.setVar("token", "abc");
"#;
        let vars = Vars::new();
        let out = run(
            script,
            &request(),
            None,
            &vars,
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert_eq!(out.tests.len(), 2);
        assert!(out.tests[0].passed);
        assert!(!out.tests[1].passed);
        assert_eq!(out.vars.get("token").map(String::as_str), Some("abc"));
    }

    #[test]
    fn exposes_response() {
        let script = r#"test("json", function () { expect(res.getStatus()).to.equal(200); expect(res.getBody().name).to.equal("apicat"); });"#;
        let response = ScriptResponse {
            status: 200,
            body: serde_json::json!({"name": "apicat"}),
            body_text: r#"{"name":"apicat"}"#.into(),
            ..ScriptResponse::default()
        };
        let out = run(
            script,
            &request(),
            Some(&response),
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.tests[0].passed, "{:?}", out.tests);
    }

    #[test]
    fn cookie_api_reads_and_writes_the_jar() {
        let globals = ScriptGlobals {
            cookies: vec![crate::cookies::CookieSummary {
                name: "sid".to_string(),
                value: "abc".to_string(),
                domain: "example.com".to_string(),
                path: "/".to_string(),
                secure: false,
                http_only: false,
                expires: None,
                host_only: false,
                same_site: None,
            }],
            ..ScriptGlobals::default()
        };
        let script = r#"
test("reads", function () {
  expect(bru.cookies.get("sid")).to.equal("abc");
  expect(bru.cookies.has("sid")).to.be.true;
  expect(bru.cookies.count()).to.equal(1);
  expect(bru.cookies.toObject().sid).to.equal("abc");
  expect(bru.cookies.toString()).to.equal("sid=abc");
});
bru.cookies.upsert({ key: "lang", value: "zh" });
bru.cookies.remove("sid");
const jar = bru.cookies.jar();
test("jar", function () {
  expect(jar.getCookie("https://example.com/", "lang").value).to.equal("zh");
  jar.setCookie("https://other.test/path", "x", "1");
  expect(jar.hasCookie("https://other.test/path", "x")).to.be.true;
  jar.deleteCookie("https://other.test/path", "x");
  expect(jar.hasCookie("https://other.test/path", "x")).to.be.false;
});
"#;
        let out = run(script, &request(), None, &Vars::new(), &globals, ".").unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        assert!(out.cookie_changes.iter().any(|change| matches!(
            change,
            CookieChange::Set { cookie, .. } if cookie.name == "lang" && cookie.value == "zh"
        )));
        assert!(out.cookie_changes.iter().any(|change| matches!(
            change,
            CookieChange::Remove { name, .. } if name == "sid"
        )));
        assert!(out.cookie_changes.iter().any(|change| matches!(
            change,
            CookieChange::Remove { name, .. } if name == "x"
        )));
    }

    #[test]
    fn cookie_matching_uses_the_host_without_the_port() {
        let globals = ScriptGlobals {
            cookies: vec![crate::cookies::CookieSummary {
                name: "sid".to_string(),
                value: "abc".to_string(),
                domain: "localhost".to_string(),
                path: "/".to_string(),
                secure: false,
                http_only: false,
                expires: None,
                host_only: true,
                same_site: None,
            }],
            ..ScriptGlobals::default()
        };
        let mut req = request();
        req.url = "http://localhost:8080/api".to_string();
        let script = r#"
test("port", function () {
  expect(bru.cookies.get("sid")).to.equal("abc");
  expect(bru.cookies.one("sid").expires).to.equal("Infinity");
});
"#;
        let out = run(script, &req, None, &Vars::new(), &globals, ".").unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
    }

    #[test]
    fn cookie_secure_flag_expires_and_host_only_match_like_official() {
        let globals = ScriptGlobals {
            cookies: vec![
                crate::cookies::CookieSummary {
                    name: "secure".to_string(),
                    value: "s".to_string(),
                    domain: "api.test".to_string(),
                    path: "/".to_string(),
                    secure: true,
                    http_only: false,
                    expires: Some(1_900_000_000),
                    host_only: false,
                    same_site: None,
                },
                crate::cookies::CookieSummary {
                    name: "host".to_string(),
                    value: "h".to_string(),
                    domain: "api.test".to_string(),
                    path: "/".to_string(),
                    secure: false,
                    http_only: false,
                    expires: None,
                    host_only: true,
                    same_site: None,
                },
                crate::cookies::CookieSummary {
                    name: "old".to_string(),
                    value: "o".to_string(),
                    domain: "api.test".to_string(),
                    path: "/".to_string(),
                    secure: false,
                    http_only: false,
                    expires: Some(1),
                    host_only: false,
                    same_site: None,
                },
                crate::cookies::CookieSummary {
                    name: "loop".to_string(),
                    value: "l".to_string(),
                    domain: "localhost".to_string(),
                    path: "/".to_string(),
                    secure: true,
                    http_only: false,
                    expires: None,
                    host_only: true,
                    same_site: None,
                },
            ],
            ..ScriptGlobals::default()
        };
        let mut req = request();
        req.url = "http://api.test/".to_string();
        let script = r#"
const jar = bru.cookies.jar();
test("http", function () {
  expect(bru.cookies.get("secure")).to.be.undefined;
  expect(bru.cookies.get("old")).to.be.undefined;
  expect(jar.getCookie("http://api.test/", "secure")).to.equal(null);
  expect(jar.getCookie("https://api.test/", "secure").value).to.equal("s");
  expect(jar.getCookie("http://sub.api.test/", "host")).to.equal(null);
  expect(jar.getCookie("http://api.test/", "host").value).to.equal("h");
  expect(jar.getCookie("https://api.test/", "secure").expires.getTime()).to.equal(1900000000 * 1000);
});
test("loopback is trustworthy", function () {
  expect(jar.getCookie("http://localhost:3000/", "loop").value).to.equal("l");
  expect(jar.getCookie("http://127.0.0.1/", "loop")).to.equal(null);
});
"#;
        let out = run(script, &req, None, &Vars::new(), &globals, ".").unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
    }

    #[test]
    fn cookie_set_cookie_forms_and_errors_follow_official() {
        let mut req = request();
        req.url = "http://localhost:8080/app/page".to_string();
        let script = r#"
const jar = bru.cookies.jar();
const results = [];
jar.setCookie("http://localhost:8080/", "theme", "dark", function (error) {
  results.push(error === undefined);
});
jar.setCookie("http://localhost:8080/", { name: "named", value: "1", maxAge: 60 });
jar.setCookie("http://localhost:8080/", { key: "__Host-BAD", value: "1" });
jar.setCookie("http://localhost:8080/", { key: "__Host-OK", value: "1", secure: true, path: "/" });
test("forms", function () {
  expect(results).to.deep.equal([true]);
  expect(jar.getCookie("http://localhost:8080/", "theme").value).to.equal("dark");
  expect(jar.getCookie("http://localhost:8080/", "named").value).to.equal("1");
  expect(jar.getCookie("http://localhost:8080/", "__Host-BAD")).to.equal(null);
  expect(jar.getCookie("https://localhost/", "__Host-OK").value).to.equal("1");
});
let upsertError = null;
bru.cookies.upsert(null, function (error) { upsertError = error; });
let setError = null;
jar.setCookie("", "a", "b", function (error) { setError = error; });
test("errors", function () {
  expect(upsertError.message).to.equal("cookieObj must be a non-null object");
  expect(setError.message).to.equal("URL is required");
});
"#;
        let out = run(
            script,
            &req,
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        assert!(
            out.cookie_changes
                .iter()
                .any(|change| matches!(change, CookieChange::Set { cookie, .. } if cookie.name == "theme" && cookie.value == "dark")),
            "{:?}",
            out.cookie_changes
        );
        assert!(
            out.cookie_changes
                .iter()
                .any(|change| matches!(change, CookieChange::Set { cookie, .. } if cookie.name == "__Host-OK" && cookie.host_only == Some(true))),
            "{:?}",
            out.cookie_changes
        );
    }

    #[test]
    fn returns_the_request_the_script_changed() {
        // The snapshot of `req` runs after the script, so its changes survive.
        let script = r#"
req.setHeader("X-Trace", "1");
req.setUrl("https://example.com/other");
req.setBody("a=1");
"#;
        let out = run(
            script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        let request = out.request.expect("the script's request is returned");
        assert_eq!(request.url, "https://example.com/other");
        assert_eq!(request.body, ScriptBody::Text("a=1".into()));
        assert!(request.body_set);
        assert_eq!(
            request.headers,
            vec![("X-Trace".to_string(), "1".to_string())]
        );
    }

    #[test]
    fn a_body_the_script_leaves_alone_is_not_one_it_set() {
        let out = run(
            "console.log('hi');",
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        let request = out.request.expect("the request is returned");
        assert_eq!(request.body, ScriptBody::Text("stored".into()));
        assert!(!request.body_set);
    }

    #[test]
    fn an_object_body_is_kept_as_a_value() {
        // The runner encodes it by content type: JSON text, or form pairs.
        let script = r#"
req.setBody({ grant_type: "client_credentials" });
"#;
        let out = run(
            script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        let body = out.request.expect("the script's request is returned");
        assert_eq!(
            body.body,
            ScriptBody::Json(serde_json::json!({ "grant_type": "client_credentials" }))
        );
        // Clearing the body counts as setting it, even to nothing.
        let out = run(
            "req.setBody();",
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        let request = out.request.expect("the script's request is returned");
        assert_eq!(request.body, ScriptBody::Text(String::new()));
        assert!(request.body_set);
    }

    #[test]
    fn a_multipart_body_is_read_and_replaced_as_parts() {
        let part = |name: &str, kind: &str, value: &str| ScriptFormPart {
            name: name.into(),
            kind: kind.into(),
            value: value.into(),
            content_type: None,
        };
        let mut request = request();
        request.body = ScriptBody::Multipart(vec![part("note", "text", "hi")]);
        // The shape of the official `req.getBody()`: a file field's value is
        // the list of its paths, and a field may list several values.
        let script = r#"
const body = req.getBody();
test("reads the parts", function () {
  expect(body.length).to.equal(1);
  expect(body[0].type).to.equal("text");
});
body.push({
  name: "upload", type: "file", value: ["/tmp/a.png", "/tmp/b.png"], contentType: "image/png"
});
body.push({ name: "tag", type: "text", value: ["one", "two"] });
body.push({ name: "gone", type: "file", value: "" });
req.setBody(body);
"#;
        let out = run(
            script,
            &request,
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.tests[0].passed, "{:?}", out.tests);
        let request = out.request.expect("the script's request is returned");
        let mut upload = part("upload", "file", "/tmp/a.png");
        upload.content_type = Some("image/png".into());
        let mut upload_b = part("upload", "file", "/tmp/b.png");
        upload_b.content_type = Some("image/png".into());
        assert_eq!(
            request.body,
            ScriptBody::Multipart(vec![
                part("note", "text", "hi"),
                upload,
                upload_b,
                part("tag", "text", "one"),
                part("tag", "text", "two"),
            ])
        );
        assert!(request.body_set);
        // A string a script sets on a multipart request is not parts.
        let out = run(
            "req.setBody('a=1');",
            &request,
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        let request = out.request.expect("the script's request is returned");
        assert_eq!(request.body, ScriptBody::Text("a=1".into()));
    }

    #[test]
    fn reads_and_writes_global_env() {
        let mut globals = ScriptGlobals::default();
        globals.name = Some("staging".into());
        globals
            .vars
            .insert("host".into(), "staging.example.com".into());
        let script = r#"
const seen = bru.getGlobalEnvVar("host");
const named = bru.getGlobalEnvName();
bru.setGlobalEnvVar("host", "prod.example.com");
bru.deleteGlobalEnvVar("gone");
test("reads", function () { expect(seen).to.equal("staging.example.com"); expect(named).to.equal("staging"); });
test("sees the write in place", function () { expect(bru.getGlobalEnvVar("host")).to.equal("prod.example.com"); });
"#;
        let out = run(script, &request(), None, &Vars::new(), &globals, ".").unwrap();
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        assert_eq!(
            out.global_env_vars.get("host").map(String::as_str),
            Some("prod.example.com")
        );
        assert_eq!(out.global_env_remove, vec!["gone".to_string()]);
    }

    #[test]
    fn request_api_matches_the_official_shape() {
        let mut req = request();
        req.url = "https://api.example.com/users/:id?x=1".into();
        req.headers = vec![
            ("Content-Type".into(), "application/json".into()),
            ("X-Delete".into(), "1".into()),
        ];
        req.body = ScriptBody::Text("{\"a\":1}".into());
        req.name = "Demo".into();
        req.tags = vec!["smoke".into()];
        req.auth_mode = "bearer".into();
        req.timeout_ms = Some(5000);
        req.max_redirects = Some(3);
        req.execution_mode = "runner".into();
        req.path_params = vec![ScriptPathParam {
            name: "id".into(),
            value: "42".into(),
            kind: "path".into(),
            enabled: true,
        }];
        let script = r#"
test("url helpers", function () {
  expect(req.getExecutionMode()).to.equal("runner");
  expect(req.getHost()).to.equal("api.example.com");
  expect(req.getPath()).to.equal("/users/42");
  expect(req.getQueryString()).to.equal("x=1");
  expect(req.getAuthMode()).to.equal("bearer");
  expect(req.getName()).to.equal("Demo");
  expect(req.getTags()[0]).to.equal("smoke");
  expect(req.getPathParams()[0].name).to.equal("id");
  expect(req.getHeaders()["Content-Type"]).to.equal("application/json");
});
test("body helpers", function () {
  expect(req.body.a).to.equal(1);
  expect(req.getBody({ raw: true })).to.equal('{"a":1}');
  req.setBody({ b: 2 });
  expect(req.getBody().b).to.equal(2);
  expect(req.getBody({ raw: true })).to.equal('{"b":2}');
});
test("header helpers", function () {
  req.setHeader("X-New", "v");
  expect(req.getHeader("X-New")).to.equal("v");
  expect(req.getHeader("x-new")).to.be.undefined;
  expect(req.headerList.has("content-type")).to.be.true;
  req.headerList.add("X-List", "1");
  expect(req.headerList.get("x-list")).to.equal("1");
  req.deleteHeader("X-Delete");
  expect(req.headerList.has("x-delete")).to.be.false;
  req.setTimeout(1234);
  req.setMaxRedirects(2);
});
"#;
        let out = run(
            script,
            &req,
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        let updated = out.request.expect("request");
        assert_eq!(updated.timeout_ms, Some(1234));
        assert_eq!(updated.max_redirects, Some(2));
        assert_eq!(updated.headers_to_delete, vec!["X-Delete".to_string()]);
        assert_eq!(updated.body, ScriptBody::Text("{\"b\":2}".into()));
        assert!(updated.body_set);
        assert!(updated
            .headers
            .iter()
            .any(|(key, value)| key == "X-List" && value == "1"));
        assert!(updated
            .headers
            .iter()
            .any(|(key, value)| key == "X-New" && value == "v"));
        assert!(!updated.headers.iter().any(|(key, _)| key == "X-Delete"));
    }

    #[test]
    fn response_api_matches_the_official_shape() {
        let response = ScriptResponse {
            status: 200,
            status_text: "OK".into(),
            headers: vec![
                ("Content-Type".into(), "application/json".into()),
                ("Set-Cookie".into(), "a=1".into()),
                ("Set-Cookie".into(), "b=2".into()),
            ],
            body: serde_json::json!({"x": 1}),
            body_text: "{\"x\":1}".into(),
            response_time_ms: 42,
            size: 7,
            url: "https://api.example.com/x".into(),
            data_buffer: "eyJ4IjoxfQ==".into(),
        };
        let script = r#"
test("headers", function () {
  expect(res.getHeader("content-type")).to.equal("application/json");
  expect(res.headers["content-type"]).to.equal("application/json");
  expect(res.headers["set-cookie"].length).to.equal(2);
  expect(res.headerList.get("set-cookie")[0]).to.equal("a=1");
  expect(res.getHeaders()["content-type"]).to.equal("application/json");
});
test("url and size", function () {
  expect(res.getUrl()).to.equal("https://api.example.com/x");
  expect(res.getResponseTime()).to.equal(42);
  expect(res.getSize().body).to.equal(7);
  expect(res.getSize().header).to.be.above(0);
  expect(res.getSize().total).to.equal(res.getSize().header + res.getSize().body);
});
test("read only header list", function () {
  var threw = false;
  try { res.headerList.add("X-Bad", "1"); } catch (error) { threw = true; }
  expect(threw).to.be.true;
});
test("set body", function () {
  res.setBody({ y: 2 });
  expect(res.getBody().y).to.equal(2);
  expect(res.getSize().body).to.equal(7);
});
test("callable and buffer", function () {
  expect(res("y")).to.equal(2);
  expect(res.getDataBuffer().length).to.equal(7);
});
"#;
        let out = run(
            script,
            &request(),
            Some(&response),
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        assert_eq!(out.response_body, Some(serde_json::json!({"y": 2})));
    }

    #[test]
    fn variable_scopes_and_expect_api_match_the_official_behaviour() {
        let mut globals = ScriptGlobals::default();
        globals.env_name = Some("Dev".into());
        globals.env_vars.insert("token".into(), "abc".into());
        globals.env_vars.insert("host".into(), "http://env".into());
        globals.runtime_vars.insert("r".into(), "1".into());
        globals.collection_vars.insert("c".into(), "2".into());
        globals.folder_vars.insert("f".into(), "3".into());
        globals.request_vars.insert("q".into(), "4".into());
        globals.collection_name = "Demo".into();
        let script = r#"
test("scopes", function () {
  expect(bru.getEnvName()).to.equal("Dev");
  expect(bru.getCollectionName()).to.equal("Demo");
  expect(bru.hasEnvVar("token")).to.be.true;
  expect(bru.hasEnvVar("missing")).to.be.false;
  expect(bru.getEnvVar("missing")).to.be.undefined;
  expect(bru.getAllEnvVars().token).to.equal("abc");
  expect(bru.interpolate("{{host}}/{{c}}")).to.equal("http://env/2");
  expect(bru.getVar("r")).to.equal("1");
  expect(bru.getCollectionVar("c")).to.equal("2");
  expect(bru.getFolderVar("f")).to.equal("3");
  expect(bru.getRequestVar("q")).to.equal("4");
  bru.setEnvVar("token", "xyz");
  bru.deleteEnvVar("host");
  bru.setVar("n", 5);
  bru.setCollectionVar("c", "9");
});
test("objects and nested paths", function () {
  bru.setVar("cfg", { port: 4000, nested: { host: "local" } });
  expect(bru.getVar("cfg").port).to.equal(4000);
  expect(bru.getAllVars().cfg.nested.host).to.equal("local");
  expect(bru.interpolate("{{cfg.port}} {{cfg}}")).to.equal("4000 {\"port\":4000,\"nested\":{\"host\":\"local\"}}");
});
test("expect", function () {
  expect([1, 2, 3]).to.have.lengthOf(3);
  expect([1, 2, 3]).to.be.an("array");
  expect([1, 2, 3]).to.include(2);
  expect({ a: 1 }).to.have.property("a", 1);
  expect(5).to.be.at.least(5);
  expect(5).to.be.at.most(5);
  expect(4).to.be.within(3, 5);
  expect("abc").to.match(/^a/);
  expect([1, 2]).to.have.members([2, 1]);
  expect(2).to.be.oneOf([1, 2]);
  expect({ a: { b: 1 } }).to.deep.equal({ a: { b: 1 } });
  expect([1]).to.have.length(1);
});
"#;
        let out = run(script, &request(), None, &Vars::new(), &globals, ".").unwrap();
        assert!(out.tests.iter().all(|test| test.passed), "{:?}", out.tests);
        assert_eq!(
            out.env_vars.get("token").map(String::as_str),
            Some("xyz"),
            "{out:?}"
        );
        assert_eq!(out.env_remove, vec!["host".to_string()]);
        assert_eq!(out.vars.get("n").map(String::as_str), Some("5"));
        assert_eq!(out.collection_vars.get("c").map(String::as_str), Some("9"));
    }

    #[test]
    fn runner_control_calls_are_reported() {
        let out = run(
            "bru.runner.skipRequest();",
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.skip);
        let out = run(
            "bru.runner.stopExecution(); bru.setNextRequest('Next One');",
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.stop);
        assert_eq!(out.next_request.as_deref(), Some("Next One"));
        let out = run(
            "bru.setNextRequest(null);",
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.next_request_stop);
        assert_eq!(out.next_request, None);
    }

    #[test]
    fn undefined_headers_are_omitted_and_other_values_become_text() {
        let script = r#"
req.setHeader("X-Missing", bru.getVar("missing"));
req.setHeader("X-Null", null);
req.setHeader("X-Number", 42);
"#;
        let out = run(
            script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .expect("the script output stays valid JSON");
        let updated = out.request.expect("the request is returned");
        assert_eq!(
            updated.headers,
            vec![("X-Number".to_string(), "42".to_string())]
        );
    }

    /// A loopback server answering `requests` calls with one fixed response;
    /// the requests it saw come back once it has answered them all.
    fn loopback(
        status: &'static str,
        headers: Vec<(&'static str, &'static str)>,
        body: &'static str,
        requests: usize,
    ) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut data: Vec<u8> = Vec::new();
                let mut buffer = [0u8; 4096];
                loop {
                    let count = match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(count) => count,
                    };
                    data.extend_from_slice(&buffer[..count]);
                    if let Some(position) = data.windows(4).position(|window| window == b"\r\n\r\n")
                    {
                        let head = String::from_utf8_lossy(&data[..position]).to_ascii_lowercase();
                        let length = head
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length:")
                                    .and_then(|value| value.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if data.len() >= position + 4 + length {
                            break;
                        }
                    }
                }
                let mut response = format!("HTTP/1.1 {status}\r\n");
                for (name, value) in &headers {
                    response.push_str(&format!("{name}: {value}\r\n"));
                }
                response.push_str(&format!(
                    "Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ));
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
                seen.push(String::from_utf8_lossy(&data).to_string());
            }
            seen
        });
        (port, handle)
    }

    #[test]
    fn send_request_sends_the_config_and_parses_the_response() {
        let (port, server) = loopback(
            "200 OK",
            vec![("Content-Type", "application/json")],
            r#"{"token":"abc"}"#,
            1,
        );
        let script = format!(
            r#"
const res = await bru.sendRequest({{
  method: "post",
  url: "http://127.0.0.1:{port}/login",
  headers: {{ "X-Test": "yes" }},
  params: {{ q: "a b" }},
  data: {{ name: "apicat" }}
}});
bru.setVar("status", String(res.status));
bru.setVar("token", res.data.token);
bru.setVar("type", res.headers["content-type"]);
"#
        );
        let out = run(
            &script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert_eq!(out.vars.get("status").map(String::as_str), Some("200"));
        assert_eq!(out.vars.get("token").map(String::as_str), Some("abc"));
        assert_eq!(
            out.vars.get("type").map(String::as_str),
            Some("application/json")
        );
        let seen = server.join().unwrap();
        assert!(seen[0].starts_with("POST /login?q=a%20b "), "{}", seen[0]);
        let lower = seen[0].to_ascii_lowercase();
        assert!(lower.contains("x-test: yes"), "{}", seen[0]);
        assert!(
            lower.contains("content-type: application/json"),
            "{}",
            seen[0]
        );
        assert!(seen[0].contains(r#"{"name":"apicat"}"#), "{}", seen[0]);
    }

    #[test]
    fn send_request_rejects_a_status_outside_the_success_range() {
        let (port, server) = loopback("404 Not Found", Vec::new(), "missing", 1);
        let script = format!(
            r#"
let message = "";
let status = 0;
try {{ await bru.sendRequest("http://127.0.0.1:{port}/missing"); }}
catch (error) {{ message = error.message; status = error.response.status; }}
bru.setVar("message", message);
bru.setVar("status", String(status));
"#
        );
        let out = run(
            &script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert_eq!(
            out.vars.get("message").map(String::as_str),
            Some("Request failed with status code 404")
        );
        assert_eq!(out.vars.get("status").map(String::as_str), Some("404"));
        server.join().unwrap();
    }

    #[test]
    fn send_request_accepts_validate_status_and_the_callback_form() {
        let (port, server) = loopback("500 Internal Server Error", Vec::new(), "boom", 2);
        let script = format!(
            r#"
const accepted = await bru.sendRequest({{ url: "http://127.0.0.1:{port}/one", validateStatus: function () {{ return true; }} }});
bru.setVar("accepted", String(accepted.status));
let reported = "";
await bru.sendRequest("http://127.0.0.1:{port}/two", function (error, response) {{ reported = error && !response ? "error " + error.status : "response"; }});
bru.setVar("reported", reported);
"#
        );
        let out = run(
            &script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert_eq!(out.vars.get("accepted").map(String::as_str), Some("500"));
        assert_eq!(
            out.vars.get("reported").map(String::as_str),
            Some("error 500")
        );
        server.join().unwrap();
    }

    #[test]
    fn send_request_reports_a_connection_failure() {
        // A bound then dropped listener leaves a port nothing answers on.
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let script = format!(
            r#"
let message = "";
try {{ await bru.sendRequest("http://127.0.0.1:{port}/"); }}
catch (error) {{ message = error.message; }}
bru.setVar("message", message);
"#
        );
        let out = run(
            &script,
            &request(),
            None,
            &Vars::new(),
            &ScriptGlobals::default(),
            ".",
        )
        .unwrap();
        assert!(out.errors.is_empty(), "{:?}", out.errors);
        assert!(
            !out.vars
                .get("message")
                .map(String::as_str)
                .unwrap_or("")
                .is_empty(),
            "the failure is reported"
        );
    }
}
