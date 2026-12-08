//! The HTTP transport. Building the request from a .bru model lives in the runner.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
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

#[derive(Debug, Clone)]
pub struct PreparedRequest {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: PreparedBody,
}

impl PreparedRequest {
    pub fn new(method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            method: method.into(),
            url: url.into(),
            headers: Vec::new(),
            body: PreparedBody::None,
        }
    }

    pub fn header(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.headers.push((name.into(), value.into()));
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
        if let Ok(value) = HeaderValue::from_str(&options.user_agent) {
            headers.insert("user-agent", value);
        }
    }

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
    let client = builder.build().context("creating HTTP client")?;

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
