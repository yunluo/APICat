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

/// Cached OAuth2 tokens: key -> (token, expiry).
fn oauth2_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, (String, std::time::Instant)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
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
        client_id: String,
        client_secret: String,
        scope: String,
        username: String,
        password: String,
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
    /// `http1` pins HTTP/1.1, `http2` uses prior knowledge; anything else
    /// negotiates.
    pub http_version: Option<String>,
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 30_000,
            follow_redirects: true,
            verify_tls: true,
            insecure: false,
            user_agent: format!("APICat/{}", env!("CARGO_PKG_VERSION")),
            proxy: None,
            client_certificates: None,
            collection_root: None,
            cancel: None,
            http_version: None,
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

pub fn send(request: &PreparedRequest, options: &HttpOptions) -> Result<HttpResponse> {
    send_with_events(request, options, None)
}

/// Sends the request and streams server-sent events to the sink as they arrive.
pub fn send_with_events(
    request: &PreparedRequest,
    options: &HttpOptions,
    sink: Option<&(dyn Fn(SseEvent) + Send + Sync)>,
) -> Result<HttpResponse> {
    let client = cached_client(options, &request.url)?;
    let result = dispatch(&client.client, request, options, sink);
    persist_cookies(client.cookie_jar.as_deref(), client.cookie_path.as_deref());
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
    let _ = write!(
        key,
        "redirect={};version={:?};proxy={:?};",
        options.follow_redirects, options.http_version, options.proxy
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
        .redirect(if options.follow_redirects {
            reqwest::redirect::Policy::limited(10)
        } else {
            reqwest::redirect::Policy::none()
        })
        // Intranet deployments use self-signed certificates and mismatched
        // hostnames, so verification is off unless the global preference or
        // the request turns it on.
        .tls_danger_accept_invalid_certs(!options.verify_tls)
        .tls_danger_accept_invalid_hostnames(!options.verify_tls);
    match options.http_version.as_deref() {
        Some("http1") => builder = builder.http1_only(),
        Some("http2") => {
            builder = builder
                .http2_prior_knowledge()
                // The 64 KB default receive window throttles large downloads;
                // match the official Bruno's values: 4 MB per stream and 8 MB
                // per connection.
                .http2_initial_stream_window_size(4 * 1024 * 1024)
                .http2_initial_connection_window_size(8 * 1024 * 1024)
        }
        _ => {}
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
    let cookie_jar = cookie_path.as_ref().map(|path| {
        let store = load_cookies(path);
        Arc::new(CookieStoreMutex::new(store))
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
    sink: Option<&(dyn Fn(SseEvent) + Send + Sync)>,
) -> Result<HttpResponse> {
    if is_cancelled(options) {
        return Err(anyhow!("request was cancelled"));
    }
    // The probe is one extra DNS+TCP connection per send; auth handshakes
    // repeat the request several times, so the probe runs once for the send.
    let timeline = probe_timeline(&request.url, options);
    match &request.auth {
        AuthExecution::None => execute_once(client, request, options, sink, &timeline),
        AuthExecution::Digest { username, password } => {
            let first = execute_once(client, request, options, sink, &timeline)?;
            if first.status != 401 {
                return Ok(first);
            }
            let Some(challenge_header) = first.header("www-authenticate") else {
                return Ok(first);
            };
            if !challenge_header.to_ascii_lowercase().starts_with("digest") {
                return Ok(first);
            }
            let url = url::Url::parse(&request.url)?;
            let uri = match url.query() {
                Some(query) => format!("{}?{}", url.path(), query),
                None => url.path().to_string(),
            };
            let challenge = crate::auth::parse_digest_challenge(challenge_header);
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
            execute_once(client, &retry, options, sink, &timeline)
        }
        AuthExecution::OAuth2 {
            grant_type,
            token_url,
            client_id,
            client_secret,
            scope,
            username,
            password,
        } => {
            if token_url.trim().is_empty() {
                return Err(anyhow!("OAuth2 access token URL is not configured"));
            }
            let cache_key = format!(
                "{token_url}\u{1f}{grant_type}\u{1f}{client_id}\u{1f}{client_secret}\u{1f}{scope}\u{1f}{username}"
            );
            let now = std::time::Instant::now();
            if let Some((token, expires_at)) = oauth2_cache()
                .lock()
                .ok()
                .and_then(|cache| cache.get(&cache_key).cloned())
            {
                if expires_at > now {
                    let mut authorized = request.clone();
                    authorized.header("Authorization", format!("Bearer {token}"));
                    return execute_once(client, &authorized, options, sink, &timeline);
                }
            }
            let body = crate::auth::oauth2_token_request_body(
                grant_type,
                client_id,
                client_secret,
                scope,
                username,
                password,
            );
            let mut token_request = client
                .post(token_url)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(body);
            if let Some(timeout) = request_timeout(options) {
                token_request = token_request.timeout(timeout);
            }
            let token_response = token_request.send().context("requesting OAuth2 token")?;
            let token_body = token_response.text().context("reading token response")?;
            let (token, ttl) = crate::auth::oauth2_access_token_with_expiry(&token_body)?;
            if let Ok(mut cache) = oauth2_cache().lock() {
                cache.insert(cache_key, (token.clone(), now + ttl));
            }
            let mut authorized = request.clone();
            authorized.header("Authorization", format!("Bearer {token}"));
            execute_once(client, &authorized, options, sink, &timeline)
        }
        AuthExecution::Ntlm {
            username,
            password,
            domain,
        } => {
            let first = execute_once(client, request, options, sink, &timeline)?;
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
            let second = execute_once(client, &negotiate, options, sink, &timeline)?;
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
            execute_once(client, &authorized, options, sink, &timeline)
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
    let _ = cookie_store::serde::json::save_incl_expired_and_nonpersistent(&store, &mut writer);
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
    let resolve = |raw: &str| -> PathBuf {
        let path = PathBuf::from(raw);
        if path.is_absolute() {
            path
        } else {
            base.join(path)
        }
    };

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

fn execute_once(
    client: &reqwest::blocking::Client,
    request: &PreparedRequest,
    options: &HttpOptions,
    sink: Option<&(dyn Fn(SseEvent) + Send + Sync)>,
    timeline: &ResponseTimeline,
) -> Result<HttpResponse> {
    let user_agent = options.user_agent.as_str();
    if is_cancelled(options) {
        return Err(anyhow!("request was cancelled"));
    }
    let method = Method::from_bytes(request.method.trim().to_ascii_uppercase().as_bytes())
        .with_context(|| format!("invalid HTTP method: {}", request.method))?;
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let Ok(name) = HeaderName::from_bytes(name.trim().as_bytes()) else {
            continue;
        };
        let Ok(value) = HeaderValue::from_str(value) else {
            continue;
        };
        headers.append(name, value);
    }
    if !headers.contains_key("user-agent") {
        if let Ok(value) = HeaderValue::from_str(user_agent) {
            headers.insert("user-agent", value);
        }
    }

    let mut request_builder = client.request(method, &request.url).headers(headers);
    if let Some(timeout) = request_timeout(options) {
        request_builder = request_builder.timeout(timeout);
    }
    match &request.body {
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

    if is_cancelled(options) {
        return Err(anyhow!("request was cancelled"));
    }
    let started = Instant::now();
    let response = request_builder.send().context("sending request")?;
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
        read_event_stream(response, sink, options)?
    } else {
        (
            response.bytes().context("reading response body")?.to_vec(),
            Vec::new(),
            false,
        )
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
