//! A small JavaScript runtime for Bruno pre-request scripts, post-response scripts and tests.
//!
//! Scripts run in Boa (pure Rust). The common Bruno APIs are provided as plain JavaScript
//! objects built from JSON, so no unsafe bridge is needed: values enter as JSON and results
//! leave as JSON.

use std::collections::HashMap;

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};

use crate::vars::Vars;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScriptRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestResult {
    pub name: String,
    pub passed: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// The active global environment a script sees through the
/// `bru.getGlobalEnvVar` family.
#[derive(Debug, Clone, Default)]
pub struct ScriptGlobals {
    pub name: Option<String>,
    pub vars: HashMap<String, String>,
}

#[derive(Debug, Clone, Default)]
pub struct ScriptOutcome {
    pub vars: HashMap<String, String>,
    pub env_vars: HashMap<String, String>,
    pub remove_vars: Vec<String>,
    /// Writes `bru.setGlobalEnvVar` collected; applied to the global
    /// environment store by the runner.
    pub global_env_vars: HashMap<String, String>,
    /// Keys `bru.deleteGlobalEnvVar` removed.
    pub global_env_remove: Vec<String>,
    pub tests: Vec<TestResult>,
    pub logs: Vec<String>,
    pub errors: Vec<String>,
    pub stop: bool,
    pub next_request: Option<String>,
    pub request: Option<ScriptRequest>,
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
    cwd: String,
}

#[derive(Deserialize, Default)]
struct Output {
    #[serde(default)]
    vars: HashMap<String, String>,
    #[serde(default)]
    env_vars: HashMap<String, String>,
    #[serde(default)]
    remove_vars: Vec<String>,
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
    next_request: Option<String>,
    #[serde(default)]
    request: Option<ScriptRequest>,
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
    // `.env` pairs winning — the same snapshot interpolation uses.
    let mut process_env: HashMap<String, String> = std::env::vars().collect();
    for (key, value) in crate::vars::dotenv_snapshot() {
        process_env.insert(key, value);
    }
    let input = Input {
        req: request,
        res: response,
        vars: vars.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        process_env,
        global_env_name: globals.name.clone(),
        global_env: globals.vars.clone(),
        cwd: cwd.to_string(),
    };
    let input_json = serde_json::to_string(&input)?;
    // The script runs between the prelude and the epilogue, so the epilogue
    // snapshots the request after the script could change it.
    let source = format!(
        "const __bruno_input = {input_json};\n{}\n{}\n{}\nJSON.stringify(__bruno_out)",
        prelude(),
        script,
        epilogue()
    );
    // Boa's parser and VM are recursive. The Windows main thread has a 1 MB stack by
    // default, so evaluate scripts on a thread with headroom instead of risking a crash.
    let handle = std::thread::Builder::new()
        .name("bruno-script".to_string())
        .stack_size(32 * 1024 * 1024)
        .spawn(move || evaluate(&source))?;
    match handle.join() {
        Ok(result) => result,
        Err(_) => Ok(ScriptOutcome {
            errors: vec!["script thread panicked".to_string()],
            ..ScriptOutcome::default()
        }),
    }
}

fn evaluate(source: &str) -> Result<ScriptOutcome> {
    let mut context = boa_engine::Context::default();
    let result = context.eval(boa_engine::Source::from_bytes(&source));
    let value = match result {
        Ok(value) => value,
        Err(error) => {
            return Ok(ScriptOutcome {
                errors: vec![format!("{error}")],
                ..ScriptOutcome::default()
            })
        }
    };
    let text = value
        .to_string(&mut context)
        .map_err(|error| anyhow!("script result: {error}"))?
        .to_std_string_escaped();
    let out: Output = serde_json::from_str(&text)
        .map_err(|error| anyhow!("script output was not JSON: {error}"))?;
    Ok(ScriptOutcome {
        vars: out.vars,
        env_vars: out.env_vars,
        remove_vars: out.remove_vars,
        global_env_vars: out.global_env_vars,
        global_env_remove: out.global_env_remove,
        tests: out.tests,
        logs: out.logs,
        errors: out.errors,
        stop: out.stop,
        next_request: out.next_request,
        request: out.request,
    })
}

fn prelude() -> &'static str {
    r#"
globalThis.__bruno_out = {
  vars: {}, env_vars: {}, remove_vars: [], global_env_vars: {}, global_env_remove: [],
  tests: [], errors: [], logs: [],
  stop: false, next_request: null, request: null
};
(function () {
  const input = __bruno_input;
  const out = __bruno_out;
  const store = Object.assign({}, input.vars);
  const globals = Object.assign({}, input.global_env);
  const headersObject = (rows) => {
    const o = {};
    for (const [k, v] of rows) o[k] = v;
    return o;
  };
  globalThis.process = { env: Object.assign({}, input.process_env) };
  const findHeader = (rows, name) => {
    const lower = name.toLowerCase();
    for (const [k, v] of rows) if (k.toLowerCase() === lower) return v;
    return null;
  };

  globalThis.req = {
    method: input.req.method,
    url: input.req.url,
    headers: headersObject(input.req.headers),
    body: input.req.body,
    getUrl() { return this.url; },
    setUrl(value) { this.url = String(value); },
    getMethod() { return this.method; },
    setMethod(value) { this.method = String(value).toUpperCase(); },
    getHeader(name) {
      const lower = String(name).toLowerCase();
      for (const key of Object.keys(this.headers)) if (key.toLowerCase() === lower) return this.headers[key];
      return null;
    },
    setHeader(name, value) { this.headers[String(name)] = String(value); },
    removeHeader(name) {
      const lower = String(name).toLowerCase();
      for (const key of Object.keys(this.headers)) if (key.toLowerCase() === lower) delete this.headers[key];
    },
    getHeaders() { return Object.assign({}, this.headers); },
    getBody() { return this.body; },
    setBody(value) { this.body = typeof value === "string" ? value : JSON.stringify(value); }
  };

  if (input.res) {
    const parsed = (() => {
      try { return JSON.parse(input.res.body_text); } catch (_) { return input.res.body_text; }
    })();
    globalThis.res = {
      status: input.res.status,
      statusText: input.res.status_text,
      body: parsed,
      headers: headersObject(input.res.headers),
      responseTime: Number(input.res.response_time_ms),
      size: input.res.size,
      getStatus() { return this.status; },
      getStatusText() { return this.statusText; },
      getBody() { return this.body; },
      getHeader(name) { return findHeader(input.res.headers, String(name)); },
      getHeaders() { return Object.assign({}, this.headers); },
      getResponseTime() { return this.responseTime; },
      getSize() { return this.size; }
    };
  }

  const setVar = (name, value) => { out.vars[String(name)] = String(value); store[String(name)] = String(value); };
  const setEnvVar = (name, value) => { out.env_vars[String(name)] = String(value); };
  globalThis.bru = {
    setVar: setVar,
    getVar(name) { return Object.prototype.hasOwnProperty.call(store, name) ? store[name] : null; },
    deleteVar(name) { out.remove_vars.push(String(name)); delete store[name]; },
    setEnvVar: setEnvVar,
    getEnvVar(name) { return input.vars[name] === undefined ? null : input.vars[name]; },
    deleteEnvVar(name) { out.remove_vars.push("env:" + String(name)); },
    setGlobalEnvVar(name, value) {
      const key = String(name);
      globals[key] = String(value);
      out.global_env_vars[key] = String(value);
    },
    getGlobalEnvVar(name) {
      const key = String(name);
      return Object.prototype.hasOwnProperty.call(globals, key) ? globals[key] : null;
    },
    hasGlobalEnvVar(name) { return Object.prototype.hasOwnProperty.call(globals, String(name)); },
    deleteGlobalEnvVar(name) {
      const key = String(name);
      delete globals[key];
      out.global_env_remove.push(key);
    },
    getAllGlobalEnvVars() { return Object.assign({}, globals); },
    getGlobalEnvName() { return input.global_env_name === null ? undefined : input.global_env_name; },
    cwd() { return input.cwd; },
    runner: {
      stopExecution() { out.stop = true; },
      skipRequest() { out.stop = true; },
      setNextRequest(name) { out.next_request = String(name); }
    },
    setNextRequest(name) { out.next_request = String(name); }
  };

  const fmt = (value) => {
    if (typeof value === "string") return JSON.stringify(value);
    try { return JSON.stringify(value); } catch (_) { return String(value); }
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
  globalThis.expect = (actual) => {
    const state = { negate: false };
    const check = (ok, description) => {
      const passes = state.negate ? !ok : ok;
      state.negate = false;
      if (!passes) throw new Error("expected " + fmt(actual) + " to " + description);
      return api;
    };
    const api = {
      get to() { return api; },
      get be() { return api; },
      get have() { return api; },
      get not() { state.negate = true; return api; },
      get true() { return check(actual === true, "be true"); },
      get false() { return check(actual === false, "be false"); },
      get null() { return check(actual === null, "be null"); },
      get undefined() { return check(actual === undefined, "be undefined"); },
      get ok() { return check(Boolean(actual), "be truthy"); },
      get empty() {
        const empty = actual == null || actual === "" || (Array.isArray(actual) && actual.length === 0) ||
          (typeof actual === "object" && Object.keys(actual).length === 0);
        return check(empty, "be empty");
      },
      equal(expected) { return check(actual === expected, "equal " + fmt(expected)); },
      equals(expected) { return check(actual === expected, "equal " + fmt(expected)); },
      eql(expected) { return check(deepEqual(actual, expected), "deep equal " + fmt(expected)); },
      include(expected) { return check(contains(actual, expected), "include " + fmt(expected)); },
      contain(expected) { return check(contains(actual, expected), "contain " + fmt(expected)); },
      match(pattern) { return check(new RegExp(pattern).test(String(actual)), "match " + pattern); },
      property(name, value) {
        const has = actual != null && Object.prototype.hasOwnProperty.call(actual, name);
        if (arguments.length > 1) return check(has && deepEqual(actual[name], value), "have property " + name);
        return check(has, "have property " + name);
      },
      lengthOf(length) {
        const len = actual == null ? -1 : actual.length;
        return check(len === length, "have length " + length);
      },
      above(number) { return check(Number(actual) > number, "be above " + number); },
      below(number) { return check(Number(actual) < number, "be below " + number); },
      atLeast(number) { return check(Number(actual) >= number, "be at least " + number); },
      atMost(number) { return check(Number(actual) <= number, "be at most " + number); },
      a(type) {
        const kind = type === "array" ? Array.isArray(actual) : typeof actual;
        return check(kind === type, "be a " + type);
      },
      an(type) { return api.a(type); }
    };
    return api;
  };
  globalThis.test = (name, fn) => {
    try { fn(); out.tests.push({ name: String(name), passed: true, error: null }); }
    catch (error) { out.tests.push({ name: String(name), passed: false, error: String(error && error.message || error) }); }
  };
  globalThis.it = globalThis.test;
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
(function () {
  const out = __bruno_out;
  try {
    if (typeof onResponse === "function") onResponse(globalThis.req, globalThis.res);
  } catch (error) {
    out.errors.push(String(error && error.message || error));
  }
})();
"#
}

/// Runs after the script: the request it leaves behind is the one the script
/// changed. While this snapshot ran before the script, `req.setHeader`,
/// `req.setUrl`, `req.setMethod` and `req.setBody` had no effect.
fn epilogue() -> &'static str {
    r#"
(function () {
  __bruno_out.request = {
    method: req.method,
    url: req.url,
    headers: Object.keys(req.headers).map((k) => [k, req.headers[k]]),
    body: typeof req.body === "string" ? req.body : JSON.stringify(req.body)
  };
})();
"#
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ScriptRequest {
        ScriptRequest {
            method: "GET".into(),
            url: "https://example.com".into(),
            headers: Vec::new(),
            body: String::new(),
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
        let out = run(script, &request(), None, &vars, &ScriptGlobals::default(), ".").unwrap();
        assert_eq!(out.tests.len(), 2);
        assert!(out.tests[0].passed);
        assert!(!out.tests[1].passed);
        assert_eq!(out.vars.get("token").map(String::as_str), Some("abc"));
    }

    #[test]
    fn exposes_response() {
        let script = r#"test("json", function () { expect(res.getStatus()).to.equal(200); expect(res.getBody().name).to.equal("bruno"); });"#;
        let response = ScriptResponse {
            status: 200,
            body: serde_json::json!({"name": "bruno"}),
            body_text: r#"{"name":"bruno"}"#.into(),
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
    fn returns_the_request_the_script_changed() {
        // The snapshot of `req` runs after the script, so its changes survive.
        let script = r#"
req.setHeader("X-Trace", "1");
req.setUrl("https://example.com/other");
req.setBody("a=1");
"#;
        let out =
            run(script, &request(), None, &Vars::new(), &ScriptGlobals::default(), ".").unwrap();
        let request = out.request.expect("the script's request is returned");
        assert_eq!(request.url, "https://example.com/other");
        assert_eq!(request.body, "a=1");
        assert_eq!(request.headers, vec![("X-Trace".to_string(), "1".to_string())]);
    }

    #[test]
    fn reads_and_writes_global_env() {
        let mut globals = ScriptGlobals::default();
        globals.name = Some("staging".into());
        globals.vars.insert("host".into(), "staging.example.com".into());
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
}
