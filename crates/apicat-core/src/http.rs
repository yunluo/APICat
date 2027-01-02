//! The HTTP transport. Building the request from a .bru model lives in the runner.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use reqwest::blocking::multipart::{Form, Part};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use reqwest::{Method, StatusCode};
use reqwest_cookie_store::CookieStoreMutex;

use crate::model::{ClientCertificateSettings, ProxyConfig};
use crate::sse::{SseEvent, SseParser};

#[derive(Debug, Clone)]
pub enum PreparedBody {
    None,
    Text(Vec<u8>),
    File { path: PathBuf },
    Multipart(Vec<MultipartPart>),
}

#[derive(Debug, Clone)]
pub struct MultipartPart {
    pub name: String,
    pub value: Option<String>,
    pub file: Option<PathBuf>,
    pub content_type: Option<String>,
}

/// One cached OAuth2 credential set, mirroring the official store's
/// in-memory token cache (including the refresh token and both token kinds).
#[derive(Debug, Clone)]
struct CachedOAuth2 {
    tokens: crate::auth::OAuth2Tokens,
    expires_at: std::time::Instant,
}

/// Cached OAuth2 credentials: key -> tokens and expiry.
fn oauth2_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, CachedOAuth2>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, CachedOAuth2>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

/// Additional token-request parameters parsed from the official
/// `auth:oauth2:additional_params:*` sections.
#[derive(Debug, Clone, Default)]
pub struct OAuth2AdditionalParams {
    pub token_headers: Vec<(String, String)>,
    pub token_query: Vec<(String, String)>,
    pub token_body: Vec<(String, String)>,
    pub refresh_headers: Vec<(String, String)>,
    pub refresh_query: Vec<(String, String)>,
    pub refresh_body: Vec<(String, String)>,
}

/// Auth schemes that need work at transport time (a 401 handshake or a
/// token fetch). Everything else is plain headers applied by the runner.
#[derive(Debug, Clone)]
pub enum AuthExecution {
    None,
    Digest {
        username: String,
        password: String,
    },
    OAuth2 {
        grant_type: String,
        token_url: String,
        refresh_token_url: String,
        client_id: String,
        client_secret: String,
        scope: String,
        username: String,
        password: String,
        credentials_id: String,
        credentials_placement: String,
        token_placement: String,
        token_header_prefix: String,
        token_query_key: String,
        token_source: String,
        auto_fetch_token: bool,
        auto_refresh_token: bool,
        additional: OAuth2AdditionalParams,
    },
    Ntlm {
        username: String,
        password: String,
        domain: String,
    },
}

#[derive(Debug, Clone)]
pub struct PreparedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: PreparedBody,
    pub auth: AuthExecution,
}

impl PreparedRequest {
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: PreparedBody::None,
            auth: AuthExecution::None,
        }
    }

    /// Adds a header, replacing any existing value with the same name.
    pub fn header(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        let value = value.into();
        if let Some(existing) = self
            .headers
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(&name))
        {
            existing.1 = value;
        } else {
            self.headers.push((name, value));
        }
    }

    pub fn has_header(&self, name: &str) -> bool {
        self.headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    }
}

#[derive(Debug, Clone)]
pub struct HttpOptions {
    pub timeout_ms: u64,
    pub follow_redirects: bool,
    /// Maximum redirects to follow when `follow_redirects` is true; once the
    /// chain reaches it the last 3xx response is returned, as the official
    /// app does (default 5).
    pub max_redirects: u32,
    pub verify_tls: bool,
    pub insecure: bool,
    pub user_agent: String,
    /// Collection-level proxy. A disabled or host-less config is ignored.
    pub proxy: Option<ProxyConfig>,
    /// Collection-level client certificates, selected per request host.
    pub client_certificates: Option<ClientCertificateSettings>,
    /// When set, cookies for this collection are read from and written to
    /// `<root>/.bruno/cookies.json`.
    pub collection_root: Option<PathBuf>,
    /// Set by the UI so a running request can abort itself between phases
    /// and while a streaming response is consumed.
    pub cancel: Option<Arc<AtomicBool>>,
    /// The official modes: `auto` negotiates, `1.1` pins HTTP/1.1 and `2`
    /// uses HTTP/2 with prior knowledge. Legacy `http1`/`http2` are accepted.
    pub http_version: Option<String>,
    /// Whether Authorization and Proxy-Authorization are forwarded across a
    /// cross-origin redirect (default true, as in the official app).
    pub forward_authorization_header: bool,
    /// Default headers (`User-Agent`, `Accept`, ...) to leave off the wire.
    pub omit_headers: Vec<String>,
    /// Save response cookies into the collection cookie jar.
    pub store_cookies: bool,
    /// Send cookies from the collection cookie jar with requests.
    pub send_cookies: bool,
}

/// The runtime identifier the official app sends as the default User-Agent.
pub fn default_user_agent() -> String {
    format!("bruno-runtime/{}", env!("CARGO_PKG_VERSION"))
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            // 0 means no timeout, the official default preference.
            timeout_ms: 0,
            follow_redirects: true,
            max_redirects: 5,
            verify_tls: true,
            insecure: false,
            user_agent: default_user_agent(),
            proxy: None,
            client_certificates: None,
            collection_root: None,
            cancel: None,
            http_version: None,
            forward_authorization_header: true,
            omit_headers: Vec::new(),
            store_cookies: true,
            send_cookies: true,
        }
    }
}

/// True when the UI asked the running request to abort itself.
fn is_cancelled(options: &HttpOptions) -> bool {
    options
        .cancel
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::Relaxed))
}

/// The phases of one request, in milliseconds. The DNS and TCP times come
/// from a probe connection opened just before the request — every send
/// builds its own client, so the probe repeats the connection setup the
/// request pays; with a proxy configured the request connects elsewhere and
/// the phases stay at zero. The wait covers the TLS handshake and the time
/// to the response headers; the download is the body after them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponseTimeline {
    pub dns_ms: u128,
    pub tcp_ms: u128,
    pub wait_ms: u128,
    pub download_ms: u128,
}

#[derive(Debug, Clone, Default)]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub text: String,
    pub duration_ms: u128,
    pub final_url: String,
    /// Server-sent events parsed from a `text/event-stream` response.
    pub events: Vec<SseEvent>,
    /// True when the stream was cut short, for example by the request timeout.
    pub truncated: bool,
    /// The per-phase timings of the last connection attempt.
    pub timeline: ResponseTimeline,
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    pub fn is_json(&self) -> bool {
        self.header("content-type")
            .map(|value| value.to_ascii_lowercase().contains("json"))
            .unwrap_or(false)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    pub fn pretty_body(&self) -> String {
        if self.body.is_empty() {
            return String::new();
        }
        if self.is_json() {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&self.body) {
                if let Ok(text) = serde_json::to_string_pretty(&value) {
                    return text;
                }
            }
        }
        self.text.clone()
    }
}

/// Receives the response body text as it arrives, for the live preview.
pub type BodySink = Arc<dyn Fn(&str) + Send + Sync>;

/// The sinks a send dispatches to: server-sent events of an event stream, and
/// the body text of `response_body` for every other response.
#[derive(Clone, Copy, Default)]
pub struct StreamSinks<'a> {
    pub events: Option<&'a (dyn Fn(SseEvent) + Send + Sync)>,
    pub body: Option<&'a (dyn Fn(&str) + Send + Sync)>,
}

pub fn send(request: &PreparedRequest, options: &HttpOptions) -> Result<HttpResponse> {
    send_with_events(request, options, StreamSinks::default())
}

/// Sends the request and streams server-sent events to the sink as they arrive.
pub fn send_with_events(
    request: &PreparedRequest,
    options: &HttpOptions,
    sinks: StreamSinks<'_>,
) -> Result<HttpResponse> {
    if options.send_cookies && options.store_cookies {
        let client = cached_client(options, &request.url)?;
        let result = dispatch(&client.client, request, options, sinks);
        persist_cookies(client.cookie_jar.as_deref(), client.cookie_path.as_deref());
        return result;
    }
    // With either cookie preference off the cookie jar must not leak between
    // sends through the pooled client, so this send uses its own client.
    let built = build_client(options, &request.url)?;
    let result = dispatch(&built.client, request, options, sinks);
    if options.store_cookies && !options.send_cookies {
        merge_cookies(
            built.cookie_jar.as_deref(),
            built.cookie_path.as_deref(),
            &request.url,
        );
    }
    result
}

/// A client and its cookie jar, shared across sends that use the same
/// connection settings. Building a `reqwest::blocking::Client` starts a tokio
/// runtime and a fresh TLS context, and throws away the connection pool, so
/// rebuilding one per request costs a full TCP+TLS handshake every time.
struct BuiltClient {
    client: Arc<reqwest::blocking::Client>,
    cookie_jar: Option<Arc<CookieStoreMutex>>,
    cookie_path: Option<PathBuf>,
}

/// How many distinct connection configurations stay cached.
const CLIENT_CACHE_LIMIT: usize = 16;

fn client_cache() -> &'static Mutex<HashMap<String, BuiltClient>> {
    static CACHE: OnceLock<Mutex<HashMap<String, BuiltClient>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cached_client(options: &HttpOptions, request_url: &str) -> Result<BuiltClient> {
    // The timeout is applied per request, so it does not invalidate the
    // connection pool. Everything that shapes the client itself is in the key.
    let key = client_key(options, request_url);
    if let Ok(cache) = client_cache().lock() {
        if let Some(entry) = cache.get(&key) {
            return Ok(BuiltClient {
                client: Arc::clone(&entry.client),
                cookie_jar: entry.cookie_jar.clone(),
                cookie_path: entry.cookie_path.clone(),
            });
        }
    }
    let built = build_client(options, request_url)?;
    let shared = BuiltClient {
        client: Arc::clone(&built.client),
        cookie_jar: built.cookie_jar.clone(),
        cookie_path: built.cookie_path.clone(),
    };
    if let Ok(mut cache) = client_cache().lock() {
        if cache.len() >= CLIENT_CACHE_LIMIT {
            cache.clear();
        }
        cache.insert(key, built);
    }
    Ok(shared)
}

fn client_key(options: &HttpOptions, request_url: &str) -> String {
    use std::fmt::Write;
    let mut key = String::new();
    // Redirects are followed by the request loop, not the client, so only
    // settings that shape the client (version, proxy, certificate, cookies)
    // belong in the key.
    let _ = write!(
        key,
        "version={:?};proxy={:?};",
        options.http_version, options.proxy
    );
    if let Some(settings) = options.client_certificates.as_ref() {
        if settings.enabled {
            if let Ok(url) = url::Url::parse(request_url) {
                if let Some(host) = url.host_str() {
                    if let Some(cert) = settings
                        .certs
                        .iter()
                        .find(|cert| domain_matches(&cert.domain, host))
                    {
                        let _ = write!(key, "cert={:?};", cert);
                    }
                }
            }
        }
    }
    let _ = write!(key, "root={:?}", options.collection_root.as_deref());
    let omit_accept_encoding = options
        .omit_headers
        .iter()
        .any(|name| name.trim().eq_ignore_ascii_case("accept-encoding"));
    let _ = write!(key, "omit_ae={omit_accept_encoding};");
    // The proxy environment the client picks up on its own. Folding it into
    // the key makes a system proxy toggle or an edited variable take effect
    // without a restart, at the price of one pooled client per state.
    let _ = write!(key, "envproxy={};", system_proxy_fingerprint());
    key
}

/// What the environment variables and the Windows proxy settings currently
/// say, in one string. The same sources reqwest's own system proxy reads:
/// `ALL_PROXY`, `HTTP_PROXY`, `HTTPS_PROXY`, `NO_PROXY` (either case) and,
/// on Windows, the Internet Settings registry values.
fn system_proxy_fingerprint() -> String {
    use std::fmt::Write as _;
    let mut fingerprint = String::new();
    for name in [
        "ALL_PROXY",
        "all_proxy",
        "HTTP_PROXY",
        "http_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "NO_PROXY",
        "no_proxy",
    ] {
        if let Ok(value) = std::env::var(name) {
            let _ = write!(fingerprint, "{name}={value};");
        }
    }
    #[cfg(windows)]
    {
        let Ok(settings) = windows_registry::CURRENT_USER
            .open("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings")
        else {
            return fingerprint;
        };
        let _ = write!(
            fingerprint,
            "ProxyEnable={};",
            settings.get_u32("ProxyEnable").unwrap_or(0)
        );
        if let Ok(server) = settings.get_string("ProxyServer") {
            let _ = write!(fingerprint, "ProxyServer={server};");
        }
        if let Ok(overrides) = settings.get_string("ProxyOverride") {
            let _ = write!(fingerprint, "ProxyOverride={overrides};");
        }
    }
    fingerprint
}

fn build_client(options: &HttpOptions, request_url: &str) -> Result<BuiltClient> {
    let mut builder = reqwest::blocking::Client::builder()
        // Redirects are handled by `execute_once`, because the official app
        // can keep Authorization on cross-origin redirects and returns the
        // last 3xx response once the redirect limit is reached.
        .redirect(reqwest::redirect::Policy::none())
        // Intranet deployments use self-signed certificates and mismatched
        // hostnames, so verification is off unless the global preference or
        // the request turns it on.
        .tls_danger_accept_invalid_certs(!options.verify_tls)
        .tls_danger_accept_invalid_hostnames(!options.verify_tls);
    // Without Accept-Encoding the client must not quietly add its own.
    if options
        .omit_headers
        .iter()
        .any(|name| name.trim().eq_ignore_ascii_case("accept-encoding"))
    {
        builder = builder.no_gzip().no_deflate().no_brotli();
    }
    match options.http_version.as_deref() {
        Some("auto") => {}
        Some("2") | Some("http2") => {
            builder = builder
                .http2_prior_knowledge()
                // The 64 KB default receive window throttles large downloads;
                // match the official Bruno's values: 4 MB per stream and 8 MB
                // per connection.
                .http2_initial_stream_window_size(4 * 1024 * 1024)
                .http2_initial_connection_window_size(8 * 1024 * 1024)
        }
        // Official default and explicit HTTP/1.1 (`1.1`, legacy `http1`).
        _ => builder = builder.http1_only(),
    }
    if let Some(config) = options.proxy.as_ref() {
        if let Some(proxy) = proxy_for(config)? {
            builder = builder.proxy(proxy);
        }
    }
    if let Some(settings) = options.client_certificates.as_ref() {
        if let Some(identity) =
            select_identity(settings, request_url, options.collection_root.as_deref())?
        {
            builder = builder.identity(identity);
        }
    }

    let cookie_path = options
        .collection_root
        .as_ref()
        .map(|root| root.join(".bruno").join("cookies.json"));
    let cookie_jar = cookie_path.as_ref().and_then(|path| {
        if !options.send_cookies && !options.store_cookies {
            return None;
        }
        // "Send Cookies automatically" off starts an empty in-memory jar so
        // stored cookies are not sent; its new cookies merge into the file
        // afterwards. "Store Cookies automatically" off still sends the
        // stored cookies, but the caller discards the mutated jar.
        let store = if options.send_cookies {
            load_cookies(path)
        } else {
            cookie_store::CookieStore::default()
        };
        Some(Arc::new(CookieStoreMutex::new(store)))
    });
    if let Some(jar) = cookie_jar.as_ref() {
        builder = builder.cookie_provider(Arc::clone(jar));
    }

    let client = Arc::new(builder.build().context("creating HTTP client")?);
    Ok(BuiltClient {
        client,
        cookie_jar,
        cookie_path,
    })
}

fn dispatch(
    client: &reqwest::blocking::Client,
    request: &PreparedRequest,
    options: &HttpOptions,
    sinks: StreamSinks<'_>,
) -> Result<HttpResponse> {
    if is_cancelled(options) {
        return Err(anyhow!("request was cancelled"));
    }
    // The probe is one extra DNS+TCP connection per send; auth handshakes
    // repeat the request several times, so the probe runs once for the send.
    let timeline = probe_timeline(&request.url, options);
    match &request.auth {
        AuthExecution::None => execute_once(client, request, options, sinks, &timeline),
        AuthExecution::Digest { username, password } => {
            let present = |value: &str| {
                let trimmed = value.trim();
                !trimmed.is_empty() && trimmed != "undefined"
            };
            // The official digest interceptor is skipped without credentials
            // and never retries a request that already carries Authorization.
            if !present(username) || !present(password) || request.has_header("authorization") {
                return execute_once(client, request, options, sinks, &timeline);
            }
            let first = execute_once(client, request, options, sinks, &timeline)?;
            if first.status != 401 {
                return Ok(first);
            }
            let Some(challenge_header) = first.header("www-authenticate") else {
                return Ok(first);
            };
            if !challenge_header
                .trim()
                .to_ascii_lowercase()
                .starts_with("digest")
            {
                return Ok(first);
            }
            let challenge = crate::auth::parse_digest_challenge(challenge_header);
            // Official validation: realm and nonce are required, and only MD5
            // is supported (any other advertised algorithm rejects the retry).
            if challenge.get("realm").is_none_or(|value| value.is_empty())
                || challenge.get("nonce").is_none_or(|value| value.is_empty())
            {
                return Ok(first);
            }
            if let Some(algorithm) = challenge.get("algorithm") {
                if !algorithm.eq_ignore_ascii_case("MD5") {
                    return Ok(first);
                }
            }
            let url = url::Url::parse(&request.url)?;
            let uri = match url.query() {
                Some(query) => format!("{}?{}", url.path(), query),
                None => url.path().to_string(),
            };
            let value = crate::auth::digest_authorization(
                username,
                password,
                &request.method,
                &uri,
                &challenge,
                &crate::auth::fresh_cnonce(),
                "00000001",
            )?;
            let mut retry = request.clone();
            retry.header("Authorization", value);
            execute_once(client, &retry, options, sinks, &timeline)
        }
        AuthExecution::OAuth2 {
            grant_type,
            token_url,
            refresh_token_url,
            client_id,
            client_secret,
            scope,
            username,
            password,
            credentials_id,
            credentials_placement,
            token_placement,
            token_header_prefix,
            token_query_key,
            token_source,
            auto_fetch_token,
            auto_refresh_token,
            additional,
        } => {
            let auto_fetch_token = *auto_fetch_token;
            let auto_refresh_token = *auto_refresh_token;
            // Validation messages and requirements follow the official
            // desktop OAuth2 utilities.
            match grant_type.as_str() {
                "client_credentials" => {
                    if token_url.trim().is_empty() {
                        return Err(anyhow!(
                            "Access Token URL is required for OAuth2 client credentials flow"
                        ));
                    }
                    if client_id.is_empty() {
                        return Err(anyhow!(
                            "Client ID is required for OAuth2 client credentials flow"
                        ));
                    }
                }
                "password" => {
                    if token_url.trim().is_empty() {
                        return Err(anyhow!(
                            "Access Token URL is required for OAuth2 password credentials flow"
                        ));
                    }
                    if username.is_empty() {
                        return Err(anyhow!(
                            "Username is required for OAuth2 password credentials flow"
                        ));
                    }
                    if password.is_empty() {
                        return Err(anyhow!(
                            "Password is required for OAuth2 password credentials flow"
                        ));
                    }
                    if client_id.is_empty() {
                        return Err(anyhow!(
                            "Client ID is required for OAuth2 password credentials flow"
                        ));
                    }
                }
                other => {
                    return Err(anyhow!(
                        "Unsupported grant type: {other}. Supported types: client_credentials, password"
                    ));
                }
            }
            // The official credential store is keyed by collection, token URL
            // and credentials id.
            let collection_scope = options
                .collection_root
                .as_ref()
                .map(|root| root.to_string_lossy().into_owned())
                .unwrap_or_default();
            let cache_key = format!("{collection_scope}\u{1f}{token_url}\u{1f}{credentials_id}");
            let now = std::time::Instant::now();
            let cached = oauth2_cache()
                .lock()
                .ok()
                .and_then(|cache| cache.get(&cache_key).cloned());
            let mut token: Option<String> = None;
            let mut should_fetch = false;
            if let Some(entry) = cached {
                if entry.expires_at > now {
                    token = entry.tokens.selected(token_source);
                } else if auto_refresh_token && entry.tokens.refresh_token.is_some() {
                    let refresh_url = if refresh_token_url.trim().is_empty() {
                        token_url.as_str()
                    } else {
                        refresh_token_url.as_str()
                    };
                    let (basic, fields) = crate::auth::oauth2_refresh_fields(
                        client_id,
                        client_secret,
                        entry.tokens.refresh_token.as_deref().unwrap_or_default(),
                        credentials_placement,
                    );
                    let refreshed = post_oauth2_token(
                        client,
                        refresh_url,
                        basic,
                        fields,
                        &additional.refresh_headers,
                        &additional.refresh_query,
                        &additional.refresh_body,
                        request_timeout(options),
                    );
                    match refreshed {
                        Ok(tokens) => {
                            if let Ok(mut cache) = oauth2_cache().lock() {
                                cache.insert(
                                    cache_key.clone(),
                                    CachedOAuth2 {
                                        expires_at: now + tokens.ttl(),
                                        tokens: tokens.clone(),
                                    },
                                );
                            }
                            token = tokens.selected(token_source);
                        }
                        Err(_) => {
                            // A failed refresh clears the stored credentials,
                            // then falls back to a fresh fetch or the expired
                            // token as the official flow does.
                            if let Ok(mut cache) = oauth2_cache().lock() {
                                cache.remove(&cache_key);
                            }
                            if auto_fetch_token {
                                should_fetch = true;
                            } else {
                                token = entry.tokens.selected(token_source);
                            }
                        }
                    }
                } else if auto_refresh_token {
                    if auto_fetch_token {
                        if let Ok(mut cache) = oauth2_cache().lock() {
                            cache.remove(&cache_key);
                        }
                        should_fetch = true;
                    } else {
                        token = entry.tokens.selected(token_source);
                    }
                } else if auto_fetch_token {
                    if let Ok(mut cache) = oauth2_cache().lock() {
                        cache.remove(&cache_key);
                    }
                    should_fetch = true;
                } else {
                    token = entry.tokens.selected(token_source);
                }
            } else if auto_fetch_token {
                should_fetch = true;
            }
            if should_fetch {
                let (basic, fields) = crate::auth::oauth2_token_fields(
                    grant_type,
                    client_id,
                    client_secret,
                    scope,
                    username,
                    password,
                    credentials_placement,
                );
                let tokens = post_oauth2_token(
                    client,
                    token_url,
                    basic,
                    fields,
                    &additional.token_headers,
                    &additional.token_query,
                    &additional.token_body,
                    request_timeout(options),
                )?;
                if let Ok(mut cache) = oauth2_cache().lock() {
                    cache.insert(
                        cache_key,
                        CachedOAuth2 {
                            expires_at: now + tokens.ttl(),
                            tokens: tokens.clone(),
                        },
                    );
                }
                token = tokens.selected(token_source);
            }
            let Some(token) = token.filter(|token| !token.is_empty()) else {
                // No token to attach: the request proceeds as configured.
                return execute_once(client, request, options, sinks, &timeline);
            };
            let mut authorized = request.clone();
            if token_placement == "header" {
                // Official: `${tokenHeaderPrefix} ${token}`.trim(), so an
                // empty prefix sends the bare token.
                let mut value = String::new();
                if !token_header_prefix.is_empty() {
                    value.push_str(token_header_prefix);
                    value.push(' ');
                }
                value.push_str(&token);
                authorized.header("Authorization", value.trim().to_string());
            } else {
                let key = if token_query_key.trim().is_empty() {
                    "access_token"
                } else {
                    token_query_key.as_str()
                };
                if let Ok(url) = url::Url::parse(&authorized.url) {
                    let updated = crate::urls::url_with_query_param(&url, key, &token);
                    authorized.url = updated.to_string();
                }
            }
            execute_once(client, &authorized, options, sinks, &timeline)
        }
        AuthExecution::Ntlm {
            username,
            password,
            domain,
        } => {
            let first = execute_once(client, request, options, sinks, &timeline)?;
            if first.status != 401 {
                return Ok(first);
            }
            let Some(challenge) = first.header("www-authenticate") else {
                return Ok(first);
            };
            if !crate::auth::ntlm_offered(challenge) {
                return Ok(first);
            }
            let mut negotiate = request.clone();
            negotiate.header(
                "Authorization",
                format!("NTLM {}", crate::auth::ntlm_type1_message()),
            );
            let second = execute_once(client, &negotiate, options, sinks, &timeline)?;
            if second.status != 401 {
                return Ok(second);
            }
            let Some(challenge) = second.header("www-authenticate") else {
                return Ok(second);
            };
            let Some(token) = crate::auth::ntlm_challenge_token(challenge) else {
                return Ok(second);
            };
            let authenticate = crate::auth::ntlm_type3_message(&token, username, password, domain)?;
            let mut authorized = request.clone();
            authorized.header("Authorization", format!("NTLM {authenticate}"));
            execute_once(client, &authorized, options, sinks, &timeline)
        }
    }
}

fn request_timeout(options: &HttpOptions) -> Option<Duration> {
    if options.timeout_ms == 0 {
        None
    } else {
        Some(Duration::from_millis(options.timeout_ms))
    }
}

/// Sets a header, replacing an existing header of the same name
/// case-insensitively (the object-assignment semantics the official token
/// request uses for its additional parameters).
fn set_header_ci(headers: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some(existing) = headers
        .iter_mut()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
    {
        existing.1 = value.to_string();
    } else {
        headers.push((name.to_string(), value.to_string()));
    }
}

/// Sends one OAuth2 token or refresh POST with the official base headers,
/// credentials placement and additional parameters, returning the parsed
/// token response.
#[allow(clippy::too_many_arguments)]
fn post_oauth2_token(
    client: &reqwest::blocking::Client,
    url: &str,
    basic: Option<String>,
    mut fields: Vec<(String, String)>,
    extra_headers: &[(String, String)],
    extra_query: &[(String, String)],
    extra_body: &[(String, String)],
    timeout: Option<Duration>,
) -> Result<crate::auth::OAuth2Tokens> {
    let final_url = if extra_query.is_empty() {
        url.to_string()
    } else {
        let mut parsed =
            url::Url::parse(url).with_context(|| format!("Invalid token URL: {url}"))?;
        {
            let mut pairs = parsed.query_pairs_mut();
            for (name, value) in extra_query {
                pairs.append_pair(name, value);
            }
        }
        parsed.to_string()
    };
    let mut headers: Vec<(String, String)> = vec![
        (
            CONTENT_TYPE.to_string(),
            "application/x-www-form-urlencoded".to_string(),
        ),
        ("Accept".to_string(), "application/json".to_string()),
    ];
    if let Some(basic) = basic {
        set_header_ci(&mut headers, "Authorization", &basic);
    }
    for (name, value) in extra_headers {
        set_header_ci(&mut headers, name, value);
    }
    for (name, value) in extra_body {
        crate::auth::oauth2_set_form_field(&mut fields, name, value);
    }
    let body = crate::auth::oauth2_encode_fields(&fields);
    let mut header_map = HeaderMap::new();
    for (name, value) in &headers {
        let Ok(name) = HeaderName::from_bytes(name.trim().as_bytes()) else {
            continue;
        };
        let Ok(value) = HeaderValue::from_str(value) else {
            continue;
        };
        header_map.insert(name, value);
    }
    let mut request = client.post(&final_url).headers(header_map).body(body);
    if let Some(timeout) = timeout {
        request = request.timeout(timeout);
    }
    let response = request.send().context("requesting OAuth2 token")?;
    let token_body = response.text().context("reading token response")?;
    crate::auth::oauth2_parse_tokens(&token_body)
}

fn load_cookies(path: &Path) -> cookie_store::CookieStore {
    let loaded = std::fs::File::open(path)
        .ok()
        .map(std::io::BufReader::new)
        .and_then(|reader| cookie_store::serde::json::load(reader).ok());
    loaded.unwrap_or_default()
}

fn persist_cookies(jar: Option<&CookieStoreMutex>, path: Option<&Path>) {
    let (Some(jar), Some(path)) = (jar, path) else {
        return;
    };
    let Ok(store) = jar.lock() else {
        return;
    };
    save_cookie_store(&store, path);
}

fn save_cookie_store(store: &cookie_store::CookieStore, path: &Path) {
    let Some(parent) = path.parent() else {
        return;
    };
    if std::fs::create_dir_all(parent).is_err() {
        return;
    }
    let Ok(file) = std::fs::File::create(path) else {
        return;
    };
    let mut writer = std::io::BufWriter::new(file);
    let _ = cookie_store::serde::json::save_incl_expired_and_nonpersistent(store, &mut writer);
}

/// Merges the cookies a send collected in an empty jar into the persisted
/// jar, for "Send Cookies automatically" off with storing still on.
fn merge_cookies(jar: Option<&CookieStoreMutex>, path: Option<&Path>, request_url: &str) {
    let (Some(jar), Some(path)) = (jar, path) else {
        return;
    };
    let Ok(new_cookies) = jar.lock() else {
        return;
    };
    if new_cookies.iter_any().next().is_none() {
        return;
    }
    let mut store = load_cookies(path);
    let fallback_host = url::Url::parse(request_url)
        .ok()
        .and_then(|url| url.host_str().map(str::to_string))
        .unwrap_or_default();
    for cookie in new_cookies.iter_any() {
        let domain = cookie
            .domain()
            .map(|domain| domain.trim_start_matches('.').to_string())
            .filter(|domain| !domain.is_empty())
            .unwrap_or_else(|| fallback_host.clone());
        let path_part = cookie.path().unwrap_or("/");
        let scheme = if cookie.secure().unwrap_or(false) {
            "https"
        } else {
            "http"
        };
        let Ok(url) = url::Url::parse(&format!("{scheme}://{domain}{path_part}")) else {
            continue;
        };
        let _ = store.insert(cookie.clone(), &url);
    }
    save_cookie_store(&store, path);
    drop(new_cookies);
    // The pooled client for the ordinary send+store path keeps its own jar
    // in memory; fold the merged cookies into it so the next default send
    // sees what this one stored.
    reload_cookie_jars(path);
}

/// Reloads the pooled clients' in-memory jars after the cookie file changed
/// outside a send, such as a `bru.cookies` script write or the cookie manager.
pub(crate) fn reload_cookie_jars(path: &Path) {
    if let Ok(cache) = client_cache().lock() {
        for built in cache.values() {
            if built.cookie_path.as_deref() != Some(path) {
                continue;
            }
            if let Some(jar) = built.cookie_jar.as_ref() {
                if let Ok(mut locked) = jar.lock() {
                    *locked = load_cookies(path);
                }
            }
        }
    }
}

fn proxy_for(config: &ProxyConfig) -> Result<Option<reqwest::Proxy>> {
    if !config.enabled || config.hostname.trim().is_empty() {
        return Ok(None);
    }
    let protocol = config.protocol.trim().to_ascii_lowercase();
    let scheme = match protocol.as_str() {
        "https" | "socks4" | "socks4a" | "socks5" | "socks5h" => protocol.as_str(),
        _ => "http",
    };
    let host = config.hostname.trim();
    let authority = match config.port {
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    let mut proxy = reqwest::Proxy::all(format!("{scheme}://{authority}"))
        .with_context(|| format!("invalid proxy address {scheme}://{authority}"))?;
    if config.auth.enabled && !config.auth.username.is_empty() {
        proxy = proxy.basic_auth(&config.auth.username, &config.auth.password);
    }
    if !config.bypass_proxy.trim().is_empty() {
        proxy = proxy.no_proxy(reqwest::NoProxy::from_string(config.bypass_proxy.trim()));
    }
    Ok(Some(proxy))
}

fn select_identity(
    settings: &ClientCertificateSettings,
    request_url: &str,
    base: Option<&Path>,
) -> Result<Option<reqwest::Identity>> {
    if !settings.enabled || settings.certs.is_empty() {
        return Ok(None);
    }
    let Ok(url) = url::Url::parse(request_url) else {
        return Ok(None);
    };
    let Some(host) = url.host_str() else {
        return Ok(None);
    };
    let Some(cert) = settings
        .certs
        .iter()
        .find(|cert| domain_matches(&cert.domain, host))
    else {
        return Ok(None);
    };
    let base = base.unwrap_or_else(|| Path::new("."));
    let resolve = |raw: &str| -> PathBuf { crate::fsutil::resolve_relative_path(base, raw) };

    if cert.kind.eq_ignore_ascii_case("pfx") {
        let path = resolve(&cert.pfx_file_path);
        let bytes = std::fs::read(&path)
            .with_context(|| format!("reading client certificate {}", path.display()))?;
        let identity = reqwest::Identity::from_pkcs12_der(&bytes, &cert.passphrase)
            .context("parsing client certificate (PFX)")?;
        return Ok(Some(identity));
    }

    let cert_path = resolve(&cert.cert_file_path);
    let cert_text = std::fs::read_to_string(&cert_path)
        .with_context(|| format!("reading client certificate {}", cert_path.display()))?;
    let key_text = if cert.key_file_path.trim().is_empty() {
        String::new()
    } else {
        let key_path = resolve(&cert.key_file_path);
        std::fs::read_to_string(&key_path)
            .with_context(|| format!("reading client key {}", key_path.display()))?
    };
    let (cert_bundle, key_bundle) = if key_text.trim().is_empty() {
        split_combined_pem(&cert_text)?
    } else {
        (cert_text, key_text)
    };
    let identity = reqwest::Identity::from_pkcs8_pem(cert_bundle.as_bytes(), key_bundle.as_bytes())
        .context("parsing client certificate and PKCS#8 key")?;
    Ok(Some(identity))
}

/// Splits a combined PEM file into a certificate chain and a PKCS#8 key block.
fn split_combined_pem(text: &str) -> Result<(String, String)> {
    let mut certificates = String::new();
    let mut key: Option<String> = None;
    let mut rest = text;
    while let Some(begin) = rest.find("-----BEGIN ") {
        let label_start = begin + "-----BEGIN ".len();
        let Some(label_end) = rest[label_start..].find("-----") else {
            break;
        };
        let label = &rest[label_start..label_start + label_end];
        let end_marker = format!("-----END {label}-----");
        let Some(end) = rest[begin..].find(&end_marker) else {
            break;
        };
        let block_end = begin + end + end_marker.len();
        let block = &rest[begin..block_end];
        if label == "CERTIFICATE" {
            certificates.push_str(block);
            certificates.push('\n');
        } else if label == "PRIVATE KEY" {
            key = Some(block.to_string());
        }
        rest = &rest[block_end..];
    }
    let key = key.ok_or_else(|| {
        anyhow!(
            "the PEM client certificate has no PKCS#8 private key; \
             provide a separate key file or use a PFX certificate"
        )
    })?;
    if certificates.trim().is_empty() {
        return Err(anyhow!(
            "the PEM client certificate has no certificate block"
        ));
    }
    Ok((certificates, key))
}

fn domain_matches(pattern: &str, host: &str) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    if pattern.is_empty() {
        return false;
    }
    let wildcard = pattern.starts_with("*.");
    let pattern = pattern.trim_start_matches("*.");
    let host = host.to_ascii_lowercase();
    host == pattern || (wildcard && host.ends_with(&format!(".{pattern}")))
}

/// The default headers the official runtime adds to every HTTP request when
/// the request does not name them itself and they are not in `omitHeaders`.
/// Called while the request is built, before auth signs the headers.
pub(crate) fn add_default_headers(headers: &mut Vec<(String, String)>, options: &HttpOptions) {
    let omitted: Vec<String> = options
        .omit_headers
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    let has = |headers: &[(String, String)], name: &str| {
        headers
            .iter()
            .any(|(key, _)| key.eq_ignore_ascii_case(name))
    };
    if !has(headers, "user-agent")
        && !options.user_agent.is_empty()
        && !omitted.iter().any(|name| name == "user-agent")
    {
        headers.push(("User-Agent".to_string(), options.user_agent.clone()));
    }
    if !has(headers, "accept") && !omitted.iter().any(|name| name == "accept") {
        headers.push((
            "Accept".to_string(),
            "application/json, text/plain, */*".to_string(),
        ));
    }
    if !has(headers, "accept-encoding") && !omitted.iter().any(|name| name == "accept-encoding") {
        headers.push((
            "Accept-Encoding".to_string(),
            "gzip, compress, deflate, br".to_string(),
        ));
    }
    // HTTP/2 forbids Connection; the official default header list drops it
    // for version 2 (and Auto strips it when HTTP/2 is negotiated).
    let http2 = matches!(
        options.http_version.as_deref(),
        Some("2") | Some("http2") | Some("http/2") | Some("auto")
    );
    if !http2 && !has(headers, "connection") && !omitted.iter().any(|name| name == "connection") {
        headers.push(("Connection".to_string(), "keep-alive".to_string()));
    }
}

/// Sends one HTTP hop without following redirects. The request body is built
/// from `body` every time so a 307/308 redirect can resend it.
fn send_hop(
    client: &reqwest::blocking::Client,
    method: &str,
    url: &url::Url,
    headers: &[(String, String)],
    body: &PreparedBody,
    options: &HttpOptions,
) -> Result<reqwest::blocking::Response> {
    let method = Method::from_bytes(method.as_bytes())
        .with_context(|| format!("invalid HTTP method: {method}"))?;
    let mut header_map = HeaderMap::new();
    for (name, value) in headers {
        let Ok(name) = HeaderName::from_bytes(name.trim().as_bytes()) else {
            continue;
        };
        let Ok(value) = HeaderValue::from_str(value) else {
            continue;
        };
        header_map.append(name, value);
    }
    let mut request_builder = client.request(method, url.as_str()).headers(header_map);
    if let Some(timeout) = request_timeout(options) {
        request_builder = request_builder.timeout(timeout);
    }
    match body {
        PreparedBody::None => {}
        PreparedBody::Text(bytes) => {
            request_builder = request_builder.body(bytes.clone());
        }
        PreparedBody::File { path } => {
            let bytes = std::fs::read(path)
                .with_context(|| format!("reading request body file {}", path.display()))?;
            request_builder = request_builder.body(bytes);
        }
        PreparedBody::Multipart(parts) => {
            let mut form = Form::new();
            for part in parts {
                if let Some(path) = &part.file {
                    let bytes = std::fs::read(path)
                        .with_context(|| format!("reading multipart file {}", path.display()))?;
                    let mut reqwest_part = Part::bytes(bytes);
                    if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                        reqwest_part = reqwest_part.file_name(file_name.to_string());
                    }
                    if let Some(content_type) = &part.content_type {
                        if let Ok(value) = HeaderValue::from_str(content_type) {
                            let mut part_headers = HeaderMap::new();
                            part_headers.insert(CONTENT_TYPE, value);
                            reqwest_part = reqwest_part.headers(part_headers);
                        }
                    }
                    form = form.part(part.name.clone(), reqwest_part);
                } else {
                    let value = part.value.clone().unwrap_or_default();
                    let mut text_part = Part::text(value.clone());
                    // The type a text field names is its own. Without one, or
                    // with one that does not parse as a type, the part goes
                    // out as the plain text every text field is.
                    if let Some(content_type) = &part.content_type {
                        text_part = text_part
                            .mime_str(content_type)
                            .unwrap_or_else(|_| Part::text(value));
                    }
                    form = form.part(part.name.clone(), text_part);
                }
            }
            request_builder = request_builder.multipart(form);
        }
    }
    request_builder.send().context("sending request")
}

fn execute_once(
    client: &reqwest::blocking::Client,
    request: &PreparedRequest,
    options: &HttpOptions,
    sinks: StreamSinks<'_>,
    timeline: &ResponseTimeline,
) -> Result<HttpResponse> {
    if is_cancelled(options) {
        return Err(anyhow!("request was cancelled"));
    }
    let mut method = request.method.trim().to_ascii_uppercase();
    Method::from_bytes(method.as_bytes())
        .with_context(|| format!("invalid HTTP method: {}", request.method))?;
    let mut headers = request.headers.clone();
    let mut url =
        url::Url::parse(&request.url).with_context(|| format!("invalid URL {}", request.url))?;
    let mut body = request.body.clone();
    let started = Instant::now();
    let mut followed: u32 = 0;
    let response = loop {
        if is_cancelled(options) {
            return Err(anyhow!("request was cancelled"));
        }
        let response = send_hop(client, &method, &url, &headers, &body, options)?;
        let status = response.status();
        // The official redirect set; 300/304 and other statuses are ordinary
        // responses.
        let is_redirect = matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308);
        if options.follow_redirects && is_redirect && followed < options.max_redirects {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|location| !location.is_empty())
                .map(str::to_string);
            let Some(location) = location else {
                break response;
            };
            let Ok(next_url) = url.join(&location) else {
                break response;
            };
            // Drain the redirect body so the connection can be reused.
            let _ = response.bytes();
            let same_origin = url.host_str() == next_url.host_str()
                && url.port_or_known_default() == next_url.port_or_known_default()
                && url.scheme() == next_url.scheme();
            // 301/302/303 become GET (except HEAD) and drop the body and its
            // headers; 307/308 keep the method and body.
            if matches!(status.as_u16(), 301 | 302 | 303) && method != "HEAD" {
                method = "GET".to_string();
                body = PreparedBody::None;
                headers.retain(|(name, _)| {
                    let lower = name.trim().to_ascii_lowercase();
                    lower != "content-length" && lower != "content-type"
                });
            }
            if !same_origin {
                // AWS SigV4 signs a host-specific request; its x-amz-* headers
                // never cross origins, and Authorization/Proxy-Authorization
                // follow the forwardAuthorizationHeader setting.
                headers.retain(|(name, _)| !name.trim().to_ascii_lowercase().starts_with("x-amz-"));
                if !options.forward_authorization_header {
                    headers.retain(|(name, _)| {
                        let lower = name.trim().to_ascii_lowercase();
                        lower != "authorization" && lower != "proxy-authorization"
                    });
                }
            }
            url = next_url;
            followed += 1;
            continue;
        }
        break response;
    };
    let wait_ms = started.elapsed().as_millis();
    let status = response.status();
    let final_url = response.url().to_string();
    let header_rows: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                value.to_str().unwrap_or("<binary>").to_string(),
            )
        })
        .collect();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let (body, events, truncated) = if content_type.contains("text/event-stream") {
        read_event_stream(response, sinks.events, options)?
    } else {
        read_response_body(response, sinks.body, options)?
    };
    let duration_ms = started.elapsed().as_millis();
    let text = String::from_utf8_lossy(&body).to_string();
    Ok(HttpResponse {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        headers: header_rows,
        body,
        text,
        duration_ms,
        final_url,
        events,
        truncated,
        timeline: ResponseTimeline {
            dns_ms: timeline.dns_ms,
            tcp_ms: timeline.tcp_ms,
            wait_ms,
            download_ms: duration_ms.saturating_sub(wait_ms),
        },
    })
}

/// The DNS and TCP timings of a probe connection: the request's host is
/// resolved and a socket is connected to, timing each step. A configured
/// proxy carries the real connection instead, so probing would time a
/// connection the request never makes, and the phases stay at zero. A
/// failed probe leaves its phase at zero too — the request itself surfaces
/// the real error.
fn probe_timeline(url: &str, options: &HttpOptions) -> ResponseTimeline {
    let mut timeline = ResponseTimeline::default();
    let proxied = options
        .proxy
        .as_ref()
        .is_some_and(|proxy| proxy.enabled && !proxy.hostname.trim().is_empty());
    if proxied {
        return timeline;
    }
    let Ok(url) = url::Url::parse(url) else {
        return timeline;
    };
    let Some(host) = url.host_str() else {
        return timeline;
    };
    // A loopback target resolves and connects in microseconds; probing it
    // would only spend one more connection on the local server.
    if host.eq_ignore_ascii_case("localhost")
        || host.eq_ignore_ascii_case("::1")
        || host.split('.').all(|part| part.parse::<u8>().is_ok())
    {
        return timeline;
    }
    let port = url
        .port_or_known_default()
        .unwrap_or(if url.scheme() == "https" { 443 } else { 80 });
    let started = Instant::now();
    let Ok(addresses) = std::net::ToSocketAddrs::to_socket_addrs(&(host, port)) else {
        return timeline;
    };
    timeline.dns_ms = started.elapsed().as_millis();
    // The first address that connects wins, so an unreachable IPv6 does not
    // turn the whole wait into a "connect time".
    let started = Instant::now();
    let connected = addresses.into_iter().any(|address| {
        std::net::TcpStream::connect_timeout(&address, std::time::Duration::from_secs(3)).is_ok()
    });
    if connected {
        timeline.tcp_ms = started.elapsed().as_millis();
    }
    timeline
}

/// How many bytes accumulate before a streaming body is dispatched, and how
/// long the reader lets a smaller growth wait before dispatching it.
const STREAM_BYTES: usize = 8 * 1024;
const STREAM_INTERVAL: Duration = Duration::from_millis(100);

/// Reads a response body, dispatching its text to `sink` as it arrives so the
/// UI can draw the download while it is still running. The complete body is
/// returned as before; a timed-out read keeps what arrived, marked truncated.
fn read_response_body(
    mut response: reqwest::blocking::Response,
    sink: Option<&(dyn Fn(&str) + Send + Sync)>,
    options: &HttpOptions,
) -> Result<(Vec<u8>, Vec<SseEvent>, bool)> {
    use std::io::Read;

    let mut body: Vec<u8> = Vec::new();
    let mut buffer = [0u8; STREAM_BYTES];
    let mut emitted = 0usize;
    let mut last_emit = Instant::now();
    let mut truncated = false;
    loop {
        if is_cancelled(options) {
            return Err(anyhow!("request was cancelled"));
        }
        match response.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                body.extend_from_slice(&buffer[..count]);
                if let Some(sink) = sink {
                    let grown = body.len() - emitted;
                    if grown >= STREAM_BYTES || last_emit.elapsed() >= STREAM_INTERVAL {
                        emit_growth(&body, &mut emitted, sink);
                        last_emit = Instant::now();
                    }
                }
            }
            Err(error) => {
                let timed_out = error.kind() == std::io::ErrorKind::TimedOut
                    || error.to_string().to_ascii_lowercase().contains("timed out");
                if timed_out {
                    truncated = true;
                    break;
                }
                return Err(error).context("reading response body");
            }
        }
    }
    if let Some(sink) = sink {
        emit_growth(&body, &mut emitted, sink);
    }
    Ok((body, Vec::new(), truncated))
}

/// Dispatches the bytes received since the last dispatch as text. A multibyte
/// character split across reads stays pending until its last byte arrives, so
/// the live preview never flashes a replacement character; bytes that are not
/// UTF-8 at all are replaced once their sequence is complete.
fn emit_growth(body: &[u8], emitted: &mut usize, sink: &(dyn Fn(&str) + Send + Sync)) {
    if *emitted >= body.len() {
        return;
    }
    let pending = &body[*emitted..];
    let (text, used) = match std::str::from_utf8(pending) {
        Ok(text) => (text, pending.len()),
        Err(error) => {
            let valid = error.valid_up_to();
            let invalid = error.error_len().unwrap_or(0);
            // The prefix before `valid` was validated by the error itself.
            (
                std::str::from_utf8(&pending[..valid]).unwrap_or(""),
                valid + invalid,
            )
        }
    };
    if !text.is_empty() {
        sink(text);
    }
    *emitted += used;
}

/// Reads a `text/event-stream` response, dispatching events as they arrive.
fn read_event_stream(
    mut response: reqwest::blocking::Response,
    sink: Option<&(dyn Fn(SseEvent) + Send + Sync)>,
    options: &HttpOptions,
) -> Result<(Vec<u8>, Vec<SseEvent>, bool)> {
    use std::io::Read;

    let mut parser = SseParser::new();
    let mut events: Vec<SseEvent> = Vec::new();
    let mut body: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 4096];
    let mut truncated = false;
    loop {
        if is_cancelled(options) {
            return Err(anyhow!("request was cancelled"));
        }
        match response.read(&mut buffer) {
            Ok(0) => break,
            Ok(count) => {
                body.extend_from_slice(&buffer[..count]);
                for event in parser.push(&buffer[..count]) {
                    if let Some(sink) = sink {
                        sink(event.clone());
                    }
                    events.push(event);
                }
            }
            Err(error) => {
                let timed_out = error.kind() == std::io::ErrorKind::TimedOut
                    || error.to_string().to_ascii_lowercase().contains("timed out");
                if timed_out {
                    truncated = true;
                    break;
                }
                return Err(error).context("reading event stream");
            }
        }
    }
    for event in parser.flush() {
        if let Some(sink) = sink {
            sink(event.clone());
        }
        events.push(event);
    }
    Ok((body, events, truncated))
}

pub fn status_label(status: u16) -> &'static str {
    match StatusCode::from_u16(status) {
        Ok(code) => code.canonical_reason().unwrap_or("Unknown"),
        Err(_) => "Unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn streamed_growth_waits_for_complete_characters() {
        use std::sync::Mutex;

        let seen = Arc::new(Mutex::new(String::new()));
        let sink_text = Arc::clone(&seen);
        let sink = move |chunk: &str| {
            if let Ok(mut text) = sink_text.lock() {
                text.push_str(chunk);
            }
        };
        let body = "héllo".as_bytes();
        let mut emitted = 0usize;
        // The first read cuts the two-byte `é` after its first byte: only
        // the `h` is complete enough to draw.
        emit_growth(&body[..2], &mut emitted, &sink);
        assert_eq!(seen.lock().unwrap().as_str(), "h");
        assert_eq!(emitted, 1);
        emit_growth(body, &mut emitted, &sink);
        assert_eq!(seen.lock().unwrap().as_str(), "héllo");
        assert_eq!(emitted, body.len());
        // Nothing new to dispatch.
        emit_growth(body, &mut emitted, &sink);
        assert_eq!(seen.lock().unwrap().as_str(), "héllo");
    }

    #[test]
    fn streamed_growth_skips_bytes_that_are_not_utf8() {
        use std::sync::Mutex;

        let seen = Arc::new(Mutex::new(String::new()));
        let sink_text = Arc::clone(&seen);
        let sink = move |chunk: &str| {
            if let Ok(mut text) = sink_text.lock() {
                text.push_str(chunk);
            }
        };
        let mut emitted = 0usize;
        // The invalid byte is skipped, and the text after it follows on the
        // next dispatch.
        emit_growth(b"ab\xffcd", &mut emitted, &sink);
        assert_eq!(seen.lock().unwrap().as_str(), "ab");
        assert_eq!(emitted, 3);
        emit_growth(b"ab\xffcd", &mut emitted, &sink);
        assert_eq!(seen.lock().unwrap().as_str(), "abcd");
        assert_eq!(emitted, 5);
    }

    #[test]
    fn client_certificate_domains_match_hosts() {
        assert!(domain_matches("api.example.com", "api.example.com"));
        assert!(domain_matches("API.Example.com", "api.example.com"));
        assert!(domain_matches("*.example.com", "api.example.com"));
        assert!(domain_matches("*.example.com", "example.com"));
        assert!(!domain_matches("api.example.com", "other.example.com"));
        assert!(!domain_matches("*.example.com", "example.org"));
        assert!(!domain_matches("", "example.com"));
    }

    #[test]
    fn selects_client_certificates_by_host() {
        let base = std::env::temp_dir().join(format!("apicat-cert-{}", std::process::id()));
        std::fs::create_dir_all(&base).unwrap();
        let cert = crate::model::ClientCertificate {
            domain: "api.example.com".to_string(),
            kind: "cert".to_string(),
            cert_file_path: "missing.pem".to_string(),
            key_file_path: "missing.key".to_string(),
            ..crate::model::ClientCertificate::default()
        };
        let settings = ClientCertificateSettings {
            enabled: true,
            certs: vec![cert],
        };
        assert!(
            select_identity(&settings, "https://api.example.com/x", Some(&base)).is_err(),
            "a matching certificate should be loaded"
        );
        assert!(
            select_identity(&settings, "https://other.example.com/x", Some(&base))
                .unwrap()
                .is_none()
        );
        let disabled = ClientCertificateSettings {
            enabled: false,
            ..settings
        };
        assert!(
            select_identity(&disabled, "https://api.example.com/x", Some(&base))
                .unwrap()
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn splits_combined_pem_certificate_and_key() {
        let text = "-----BEGIN CERTIFICATE-----\nAAA\n-----END CERTIFICATE-----\n\
                    -----BEGIN PRIVATE KEY-----\nBBB\n-----END PRIVATE KEY-----\n";
        let (certificates, key) = split_combined_pem(text).expect("split");
        assert!(certificates.contains("BEGIN CERTIFICATE"));
        assert!(key.contains("BEGIN PRIVATE KEY"));
        assert!(split_combined_pem("not a pem").is_err());
    }

    #[test]
    fn proxy_configs_build_only_when_enabled() {
        let disabled = ProxyConfig::default();
        assert!(proxy_for(&disabled).unwrap().is_none());

        let enabled = ProxyConfig {
            enabled: true,
            protocol: "socks5".to_string(),
            hostname: "127.0.0.1".to_string(),
            port: Some(1080),
            ..ProxyConfig::default()
        };
        assert!(proxy_for(&enabled).unwrap().is_some());

        let invalid = ProxyConfig {
            enabled: true,
            hostname: "bad host".to_string(),
            ..ProxyConfig::default()
        };
        assert!(proxy_for(&invalid).is_err());
    }
}
