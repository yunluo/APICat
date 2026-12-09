//! The HTTP transport. Building the request from a .bru model lives in the runner.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use reqwest::blocking::multipart::{Form, Part};
use reqwest::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use reqwest::{Method, StatusCode};

#[derive(Debug, Clone)]
pub enum PreparedBody {
    None,
    Text(Vec<u8>),
    File {
        path: PathBuf,
        content_type: Option<String>,
    },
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
}

impl Default for HttpOptions {
    fn default() -> Self {
        Self {
            timeout_ms: 30_000,
            follow_redirects: true,
            verify_tls: true,
            insecure: false,
            user_agent: format!("bruno-rust/{}", env!("CARGO_PKG_VERSION")),
        }
    }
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
    let client = build_client(options)?;
    match &request.auth {
        AuthExecution::None => execute_once(&client, request, &options.user_agent),
        AuthExecution::Digest { username, password } => {
            let first = execute_once(&client, request, &options.user_agent)?;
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
            execute_once(&client, &retry, &options.user_agent)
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
                "{token_url}\u{1f}{grant_type}\u{1f}{client_id}\u{1f}{scope}\u{1f}{username}"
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
                    return execute_once(&client, &authorized, &options.user_agent);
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
            let token_response = client
                .post(token_url)
                .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(body)
                .send()
                .context("requesting OAuth2 token")?;
            let token_body = token_response.text().context("reading token response")?;
            let (token, ttl) = crate::auth::oauth2_access_token_with_expiry(&token_body)?;
            if let Ok(mut cache) = oauth2_cache().lock() {
                cache.insert(cache_key, (token.clone(), now + ttl));
            }
            let mut authorized = request.clone();
            authorized.header("Authorization", format!("Bearer {token}"));
            execute_once(&client, &authorized, &options.user_agent)
        }
        AuthExecution::Ntlm {
            username,
            password,
            domain,
        } => {
            let first = execute_once(&client, request, &options.user_agent)?;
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
            let second = execute_once(&client, &negotiate, &options.user_agent)?;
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
            execute_once(&client, &authorized, &options.user_agent)
        }
    }
}

fn build_client(options: &HttpOptions) -> Result<reqwest::blocking::Client> {
    let timeout = if options.timeout_ms == 0 {
        None
    } else {
        Some(Duration::from_millis(options.timeout_ms))
    };
    let mut builder = reqwest::blocking::Client::builder()
        .redirect(if options.follow_redirects {
            reqwest::redirect::Policy::limited(10)
        } else {
            reqwest::redirect::Policy::none()
        })
        .danger_accept_invalid_certs(options.insecure || !options.verify_tls);
    if let Some(timeout) = timeout {
        builder = builder.timeout(timeout);
    }
    builder.build().context("creating HTTP client")
}

fn execute_once(
    client: &reqwest::blocking::Client,
    request: &PreparedRequest,
    user_agent: &str,
) -> Result<HttpResponse> {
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
    match &request.body {
        PreparedBody::None => {}
        PreparedBody::Text(bytes) => {
            request_builder = request_builder.body(bytes.clone());
        }
        PreparedBody::File { path, content_type } => {
            let bytes = std::fs::read(path)
                .with_context(|| format!("reading request body file {}", path.display()))?;
            if let Some(content_type) = content_type {
                request_builder = request_builder.header(CONTENT_TYPE, content_type);
            }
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
                    form = form.text(part.name.clone(), part.value.clone().unwrap_or_default());
                }
            }
            request_builder = request_builder.multipart(form);
        }
    }

    let started = Instant::now();
    let response = request_builder.send().context("sending request")?;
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
    let body = response.bytes().context("reading response body")?.to_vec();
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
    })
}

pub fn status_label(status: u16) -> &'static str {
    match StatusCode::from_u16(status) {
        Ok(code) => code.canonical_reason().unwrap_or("Unknown"),
        Err(_) => "Unknown",
    }
}
