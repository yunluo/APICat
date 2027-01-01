//! Auth scheme computations: Digest, WSSE, AWS SigV4, Akamai EdgeGrid.
//!
//! Each function returns ready-to-use header pairs; the transport layer only
//! has to upsert them into the request.

use anyhow::{anyhow, Context, Result};
use hmac::{Hmac, Mac};
use md4::Md4;
use md5::Md5;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest as _, Sha256, Sha512};

use crate::model::KeyValue;

type HmacSha256 = Hmac<Sha256>;

fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn hmac_sha256(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

fn b64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn b64_decode(text: &str) -> Result<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|e| anyhow!("base64 decode: {e}"))
}

fn now_utc() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now()
}

// ---------------------------------------------------------------------------
// Digest (RFC 2617 / 7616, MD5 and SHA-256, qop=auth or none)
// ---------------------------------------------------------------------------

/// Parses a `WWW-Authenticate` challenge into key/value pairs.
pub fn parse_digest_challenge(header: &str) -> std::collections::BTreeMap<String, String> {
    let mut map = std::collections::BTreeMap::new();
    let body = header
        .trim()
        .strip_prefix("Digest")
        .or_else(|| header.trim().strip_prefix("digest"))
        .unwrap_or("");
    for part in split_unguarded(body) {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((key, value)) = part.split_once('=') {
            let value = value.trim().trim_matches('"');
            map.insert(key.trim().to_ascii_lowercase(), value.to_string());
        }
    }
    map
}

/// Splits on commas that are not inside quotes.
fn split_unguarded(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut escaped = false;
    for ch in text.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        match ch {
            '\\' if in_quotes => {
                current.push(ch);
                escaped = true;
            }
            '"' => {
                in_quotes = !in_quotes;
                current.push(ch);
            }
            ',' if !in_quotes => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(ch),
        }
    }
    parts.push(current);
    parts
}

/// Builds the `Authorization: Digest ...` header value, matching the official
/// `digestauth-helper` (MD5 only, qop=auth or no qop, exact field order).
///
/// `cnonce` and `nc` are parameters so the response is testable; the caller
/// passes a fresh random nonce and "00000001".
pub fn digest_authorization(
    username: &str,
    password: &str,
    method: &str,
    uri: &str,
    challenge: &std::collections::BTreeMap<String, String>,
    cnonce: &str,
    nc: &str,
) -> Result<String> {
    let get = |key: &str| challenge.get(key).cloned().unwrap_or_default();
    let realm = get("realm");
    let nonce = get("nonce");
    if nonce.is_empty() {
        return Err(anyhow!("digest challenge has no nonce"));
    }
    // The official interceptor only implements MD5: any other advertised
    // algorithm rejects the retry and leaves the 401 response.
    let algorithm = get("algorithm");
    if !algorithm.is_empty() && !algorithm.eq_ignore_ascii_case("MD5") {
        return Err(anyhow!("unsupported Digest algorithm: {algorithm}"));
    }
    let qop = get("qop");
    let uses_qop_auth = qop
        .split(',')
        .map(|value| value.trim().to_ascii_lowercase())
        .any(|value| value == "auth");
    let opaque = get("opaque");

    let md5_hex = |text: String| hex::encode(Md5::digest(text.as_bytes()));
    let ha1 = md5_hex(format!("{username}:{realm}:{password}"));
    let ha2 = md5_hex(format!("{method}:{uri}"));
    let response = if uses_qop_auth {
        md5_hex(format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}"))
    } else {
        md5_hex(format!("{ha1}:{nonce}:{ha2}"))
    };

    let mut parts = vec![
        format!("username=\"{}\"", escape_digest(username)),
        format!("realm=\"{}\"", escape_digest(&realm)),
        format!("nonce=\"{}\"", escape_digest(&nonce)),
        format!("uri=\"{}\"", escape_digest(uri)),
        format!("response=\"{response}\""),
    ];
    if uses_qop_auth {
        // RFC 7616 §3.4: algorithm, qop and nc are unquoted tokens.
        parts.push("qop=auth".to_string());
        parts.push("algorithm=MD5".to_string());
        parts.push(format!("nc={nc}"));
        parts.push(format!("cnonce=\"{}\"", escape_digest(cnonce)));
    }
    if !opaque.is_empty() {
        parts.push(format!("opaque=\"{}\"", escape_digest(&opaque)));
    }
    Ok(format!("Digest {}", parts.join(", ")))
}

fn escape_digest(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A fresh client nonce (24 random bytes, hex encoded, like the official
/// digest and EdgeGrid nonces).
pub fn fresh_cnonce() -> String {
    let first = *uuid::Uuid::new_v4().as_bytes();
    let second = *uuid::Uuid::new_v4().as_bytes();
    hex::encode(&[&first[..], &second[..8]].concat())
}

// ---------------------------------------------------------------------------
// WSSE (PasswordDigest)
// ---------------------------------------------------------------------------

/// Builds the `X-WSSE` header pair for the given credentials, byte-for-byte
/// like the official app: a 32-character hex nonce, the SHA-1 digest encoded
/// as lowercase hex and then base64 (the official `digest('hex')` + base64
/// sequence) and the plain username.
pub fn wsse_header(username: &str, password: &str) -> Result<Vec<(String, String)>> {
    let nonce = hex::encode(*uuid::Uuid::new_v4().as_bytes());
    let created = now_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let digest_input = format!("{nonce}{created}{password}");
    let digest_hex = hex::encode(Sha1::digest(digest_input.as_bytes()));
    let digest = b64(digest_hex.as_bytes());
    Ok(vec![(
        "X-WSSE".to_string(),
        format!(
            "UsernameToken Username=\"{username}\", PasswordDigest=\"{digest}\", Nonce=\"{nonce}\", Created=\"{created}\""
        ),
    )])
}

// ---------------------------------------------------------------------------
// AWS Signature v4
// ---------------------------------------------------------------------------

/// Builds the auth headers for an AWS SigV4 request (Authorization,
/// x-amz-date and, when a session token is present, x-amz-security-token).
#[allow(clippy::too_many_arguments)]
pub fn awsv4_headers(
    method: &str,
    url: &url::Url,
    request_headers: &[(String, String)],
    body: &[u8],
    access_key_id: &str,
    secret_access_key: &str,
    session_token: &str,
    service: &str,
    region: &str,
    now: chrono::DateTime<chrono::Utc>,
) -> Result<Vec<(String, String)>> {
    let amz_date = now.format("%Y%m%dT%H%M%SZ").to_string();
    let date_stamp = now.format("%Y%m%d").to_string();

    let (canonical_request, signed_headers) =
        canonical_aws_request(method, url, request_headers, body, &amz_date, session_token);
    let scope = format!("{date_stamp}/{region}/{service}/aws4_request");
    let string_to_sign = format!(
        "AWS4-HMAC-SHA256\n{amz_date}\n{scope}\n{}",
        sha256_hex(canonical_request.as_bytes())
    );

    let k_date = hmac_sha256(
        format!("AWS4{secret_access_key}").as_bytes(),
        date_stamp.as_bytes(),
    );
    let k_region = hmac_sha256(&k_date, region.as_bytes());
    let k_service = hmac_sha256(&k_region, service.as_bytes());
    let k_signing = hmac_sha256(&k_service, b"aws4_request");
    let signature = hex::encode(hmac_sha256(&k_signing, string_to_sign.as_bytes()));

    let authorization = format!(
        "AWS4-HMAC-SHA256 Credential={}/{}, SignedHeaders={}, Signature={}",
        access_key_id, scope, signed_headers, signature
    );
    let mut headers = vec![
        ("Authorization".to_string(), authorization),
        ("x-amz-date".to_string(), amz_date),
    ];
    if !session_token.is_empty() {
        headers.push((
            "x-amz-security-token".to_string(),
            session_token.to_string(),
        ));
    }
    Ok(headers)
}

/// Builds the AWS SigV4 canonical request; returns it with the signed
/// headers list.
fn canonical_aws_request(
    method: &str,
    url: &url::Url,
    request_headers: &[(String, String)],
    body: &[u8],
    amz_date: &str,
    session_token: &str,
) -> (String, String) {
    let canonical_uri = if url.path().is_empty() {
        "/".to_string()
    } else {
        url.path().to_string()
    };
    let mut query_pairs: Vec<(String, String)> = url
        .query_pairs()
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    query_pairs.sort();
    let canonical_query = query_pairs
        .iter()
        .map(|(k, v)| format!("{}={}", aws_uri_encode(k, true), aws_uri_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&");

    let payload_hash = sha256_hex(body);

    let mut canonical_headers: Vec<(String, String)> = request_headers
        .iter()
        .map(|(k, v)| (k.to_ascii_lowercase(), v.trim().to_string()))
        .collect();
    canonical_headers.push(("host".into(), host_header(url)));
    canonical_headers.push(("x-amz-date".into(), amz_date.to_string()));
    if !session_token.is_empty() {
        canonical_headers.push(("x-amz-security-token".into(), session_token.to_string()));
    }
    canonical_headers.sort_by(|a, b| a.0.cmp(&b.0));
    canonical_headers.dedup_by(|a, b| a.0 == b.0);
    let canonical_headers_text = canonical_headers
        .iter()
        .map(|(k, v)| format!("{k}:{v}\n"))
        .collect::<String>();
    let signed_headers = canonical_headers
        .iter()
        .map(|(k, _)| k.as_str())
        .collect::<Vec<_>>()
        .join(";");

    let canonical_request = format!(
        "{}\n{}\n{}\n{}\n{}\n{}",
        method.to_ascii_uppercase(),
        canonical_uri,
        canonical_query,
        canonical_headers_text,
        signed_headers,
        payload_hash
    );
    (canonical_request, signed_headers)
}

fn host_header(url: &url::Url) -> String {
    match url.port() {
        Some(port) => format!("{}:{}", url.host_str().unwrap_or_default(), port),
        None => url.host_str().unwrap_or_default().to_string(),
    }
}

/// Reads one AWS profile from the shared credentials and config files, as the
/// official `fromIni({ profileName })` credential provider does. Credentials
/// in the shared credentials file win over the config file.
pub fn aws_profile_credentials(profile: &str) -> Option<(String, String, String)> {
    fn parse_ini(
        text: &str,
    ) -> std::collections::HashMap<String, std::collections::HashMap<String, String>> {
        let mut sections: std::collections::HashMap<
            String,
            std::collections::HashMap<String, String>,
        > = std::collections::HashMap::new();
        let mut current: Option<String> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some(inner) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                let name = inner.trim();
                let name = name.strip_prefix("profile ").unwrap_or(name).trim();
                current = Some(name.to_string());
                continue;
            }
            let (Some(section), Some((key, value))) = (current.as_ref(), line.split_once('='))
            else {
                continue;
            };
            sections
                .entry(section.clone())
                .or_default()
                .insert(key.trim().to_ascii_lowercase(), value.trim().to_string());
        }
        sections
    }
    let home = dirs::home_dir();
    let read = |env: &str, fallback: &str| -> Option<String> {
        let path = std::env::var_os(env)
            .map(std::path::PathBuf::from)
            .or_else(|| home.as_ref().map(|home| home.join(".aws").join(fallback)))?;
        std::fs::read_to_string(path).ok()
    };
    let mut merged: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    if let Some(config) = read("AWS_CONFIG_FILE", "config") {
        if let Some(values) = parse_ini(&config).remove(profile) {
            merged.extend(values);
        }
    }
    if let Some(credentials) = read("AWS_SHARED_CREDENTIALS_FILE", "credentials") {
        if let Some(values) = parse_ini(&credentials).remove(profile) {
            merged.extend(values);
        }
    }
    let access_key = merged.get("aws_access_key_id")?.trim().to_string();
    let secret_key = merged.get("aws_secret_access_key")?.trim().to_string();
    if access_key.is_empty() || secret_key.is_empty() {
        return None;
    }
    let session_token = merged
        .get("aws_session_token")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();
    Some((access_key, secret_key, session_token))
}

/// AWS-style percent encoding (rfc3986 minus ~).
fn aws_uri_encode(text: &str, encode_slash: bool) -> String {
    const HEX_UPPER: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            b'/' if !encode_slash => out.push('/'),
            _ => {
                out.push('%');
                out.push(HEX_UPPER[(byte >> 4) as usize] as char);
                out.push(HEX_UPPER[(byte & 0xf) as usize] as char);
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Akamai EdgeGrid (EG1)
// ---------------------------------------------------------------------------

/// Default maximum body bytes hashed by EdgeGrid (`MAX_BODY_SIZE_DEFAULT`).
pub const EDGEGRID_MAX_BODY_SIZE: usize = 131_072;

/// `base64(HMAC-SHA256(data, key))`, key taken as a UTF-8 string (the EdgeGrid
/// signing key is itself the base64 string of a prior HMAC).
fn base64_hmac_sha256(data: &str, key: &str) -> String {
    b64(&hmac_sha256(key.as_bytes(), data.as_bytes()))
}

/// `name:value` per header in `headers_to_sign` present on the request,
/// lowercased name and trimmed whitespace-collapsed value, tab-joined in the
/// configured order.
fn edgegrid_canonical_headers(headers_to_sign: &str, headers: &[(String, String)]) -> String {
    let trimmed = headers_to_sign.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let lookup = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| {
                value
                    .trim()
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
            })
    };
    trimmed
        .split(',')
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .filter_map(|name| lookup(&name).map(|value| format!("{name}:{value}")))
        .collect::<Vec<_>>()
        .join("\t")
}

/// Builds the official `Authorization: EG1-HMAC-SHA256 ...` header value.
///
/// `url` is the request URL; `base_url` optionally replaces the host it is
/// signed against (a scheme-less value borrows the request scheme inside
/// `url_with_base` by the caller or here); `headers_to_sign` is a
/// comma-separated list; `max_body_size` limits the hashed POST body.
#[allow(clippy::too_many_arguments)]
pub fn edgegrid_authorization(
    method: &str,
    url: &url::Url,
    headers: &[(String, String)],
    body: &[u8],
    client_token: &str,
    access_token: &str,
    client_secret: &str,
    nonce: &str,
    timestamp: &str,
    base_url: &str,
    headers_to_sign: &str,
    max_body_size: usize,
) -> Result<String> {
    let require = |value: &str, name: &str| -> Result<()> {
        if value.trim().is_empty() || value.trim() == "undefined" {
            Err(anyhow!("EdgeGrid: {name} is required"))
        } else {
            Ok(())
        }
    };
    require(access_token, "accessToken")?;
    require(client_token, "clientToken")?;
    require(client_secret, "clientSecret")?;

    // Sign against the base URL's scheme and host when one is configured.
    let signed_url = if base_url.trim().is_empty() {
        url.clone()
    } else {
        let base = base_url.trim();
        let base_text = if crate::urls::has_explicit_scheme(base) {
            base.to_string()
        } else {
            format!("{}://{base}", url.scheme())
        };
        let base = url::Url::parse(&base_text)
            .with_context(|| format!("invalid EdgeGrid baseURL {base_url}"))?;
        let mut signed = base.origin().ascii_serialization();
        signed.push_str(url.path());
        if let Some(query) = url.query() {
            signed.push('?');
            signed.push_str(query);
        }
        url::Url::parse(&signed).with_context(|| format!("invalid EdgeGrid signed URL {signed}"))?
    };

    let host = match signed_url.port() {
        Some(port) => format!("{}:{port}", signed_url.host_str().unwrap_or_default()),
        None => signed_url.host_str().unwrap_or_default().to_string(),
    };
    let mut path_and_search = signed_url.path().to_string();
    if let Some(query) = signed_url.query() {
        path_and_search.push('?');
        path_and_search.push_str(query);
    }

    // Akamai hashes the body for POST only, over the bytes as sent, truncated
    // to maxBodySize.
    let content_hash = if method.eq_ignore_ascii_case("POST") && !body.is_empty() {
        let truncated = if body.len() > max_body_size {
            &body[..max_body_size]
        } else {
            body
        };
        b64(&Sha256::digest(truncated))
    } else {
        String::new()
    };

    let auth_header = format!(
        "EG1-HMAC-SHA256 client_token={client_token};access_token={access_token};timestamp={timestamp};nonce={nonce};"
    );
    let data_to_sign = [
        method.to_ascii_uppercase(),
        signed_url.scheme().to_string(),
        host,
        path_and_search,
        edgegrid_canonical_headers(headers_to_sign, headers),
        content_hash,
        auth_header.clone(),
    ]
    .join("\t");
    let signing_key = base64_hmac_sha256(timestamp, client_secret);
    let signature = base64_hmac_sha256(&data_to_sign, &signing_key);
    Ok(format!("{auth_header}signature={signature}"))
}

/// The EdgeGrid timestamp format: yyyyMMddTHH:mm:ss+0000.
pub fn edgegrid_timestamp(now: chrono::DateTime<chrono::Utc>) -> String {
    now.format("%Y%m%dT%H:%M:%S+0000").to_string()
}

// ---------------------------------------------------------------------------
// OAuth 2.0 (client credentials / password grants)
// ---------------------------------------------------------------------------

/// The fields the official OAuth2 token request sends for the
/// `client_credentials` and `password` grants, with the optional Basic
/// authorization header.
#[allow(clippy::too_many_arguments)]
pub fn oauth2_token_fields(
    grant_type: &str,
    client_id: &str,
    client_secret: &str,
    scope: &str,
    username: &str,
    password: &str,
    credentials_placement: &str,
) -> (Option<String>, Vec<(String, String)>) {
    let mut fields: Vec<(String, String)> = vec![("grant_type".into(), grant_type.into())];
    if grant_type == "password" {
        fields.push(("username".into(), username.into()));
        fields.push(("password".into(), password.into()));
    }
    if !scope.trim().is_empty() {
        fields.push(("scope".into(), scope.into()));
    }
    let basic = credentials_placement
        .trim()
        .eq_ignore_ascii_case("basic_auth_header");
    let basic_header = if basic {
        let secret = if client_secret.is_empty() {
            ""
        } else {
            client_secret
        };
        Some(format!(
            "Basic {}",
            b64(format!("{client_id}:{secret}").as_bytes())
        ))
    } else {
        fields.push(("client_id".into(), client_id.into()));
        if !client_secret.trim().is_empty() {
            fields.push(("client_secret".into(), client_secret.into()));
        }
        None
    };
    (basic_header, fields)
}

/// The fields of the official refresh-token request.
pub fn oauth2_refresh_fields(
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
    credentials_placement: &str,
) -> (Option<String>, Vec<(String, String)>) {
    let mut fields: Vec<(String, String)> = vec![
        ("grant_type".into(), "refresh_token".into()),
        ("refresh_token".into(), refresh_token.into()),
    ];
    let basic = credentials_placement
        .trim()
        .eq_ignore_ascii_case("basic_auth_header");
    let basic_header = if basic {
        Some(format!(
            "Basic {}",
            b64(format!("{client_id}:{client_secret}").as_bytes())
        ))
    } else {
        fields.push(("client_id".into(), client_id.into()));
        if !client_secret.trim().is_empty() {
            fields.push(("client_secret".into(), client_secret.into()));
        }
        None
    };
    (basic_header, fields)
}

/// Applies the official additional token-request parameters to a form body
/// object: `data[param.name] = param.value`, replacing an existing field.
pub fn oauth2_set_form_field(fields: &mut Vec<(String, String)>, name: &str, value: &str) {
    if let Some(existing) = fields.iter_mut().find(|(key, _)| key == name) {
        existing.1 = value.to_string();
    } else {
        fields.push((name.to_string(), value.to_string()));
    }
}

/// Form-encodes OAuth2 token fields with the official `encodeURIComponent`
/// escaping.
pub fn oauth2_encode_fields(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(key, value)| {
            format!(
                "{}={}",
                crate::urls::encode_uri_component(key),
                crate::urls::encode_uri_component(value)
            )
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// The OAuth2 token request for the official client_credentials and password
/// grants: returns the optional `Authorization: Basic ...` value (when
/// `credentialsPlacement` is `basic_auth_header`) and the form-encoded body,
/// in the official field order.
#[allow(clippy::too_many_arguments)]
pub fn oauth2_token_request(
    grant_type: &str,
    client_id: &str,
    client_secret: &str,
    scope: &str,
    username: &str,
    password: &str,
    credentials_placement: &str,
) -> (Option<String>, String) {
    let (basic, fields) = oauth2_token_fields(
        grant_type,
        client_id,
        client_secret,
        scope,
        username,
        password,
        credentials_placement,
    );
    (basic, oauth2_encode_fields(&fields))
}

/// The parsed token endpoint response: both token flavours and the refresh
/// token, as the official credential store keeps them.
#[derive(Debug, Clone, Default)]
pub struct OAuth2Tokens {
    pub access_token: Option<String>,
    pub id_token: Option<String>,
    pub refresh_token: Option<String>,
    pub expires_in: Option<u64>,
}

impl OAuth2Tokens {
    /// The token `tokenSource` selects (`access_token` by default,
    /// `id_token` when configured), as the official app picks it.
    pub fn selected(&self, token_source: &str) -> Option<String> {
        let chosen = if token_source.eq_ignore_ascii_case("id_token") {
            self.id_token.as_deref()
        } else {
            self.access_token.as_deref()
        };
        chosen.filter(|token| !token.is_empty()).map(str::to_string)
    }

    /// The lifetime of the token: no `expires_in` means it does not expire
    /// during the session, mirroring the official store.
    pub fn ttl(&self) -> std::time::Duration {
        match self.expires_in {
            Some(seconds) if seconds > 0 => std::time::Duration::from_secs(seconds),
            _ => std::time::Duration::from_secs(100 * 365 * 24 * 3600),
        }
    }
}

/// Parses a token endpoint response. Like the official token store, an
/// `error` member is an error and an `access_token` field is required.
pub fn oauth2_parse_tokens(response_body: &str) -> Result<OAuth2Tokens> {
    let value: serde_json::Value = serde_json::from_str(response_body)
        .with_context(|| "token endpoint returned invalid JSON")?;
    if value.get("error").is_some() {
        return Err(anyhow!("{value}"));
    }
    let access_token = value
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string);
    if access_token.is_none() {
        return Err(anyhow!("No access token received from server"));
    }
    Ok(OAuth2Tokens {
        access_token,
        id_token: value
            .get("id_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        refresh_token: value
            .get("refresh_token")
            .and_then(Value::as_str)
            .map(str::to_string),
        expires_in: value.get("expires_in").and_then(Value::as_u64).or_else(|| {
            // A numeric string is accepted by the JS store (truthy check
            // plus multiplication).
            value
                .get("expires_in")
                .and_then(Value::as_str)
                .and_then(|text| text.trim().parse::<u64>().ok())
        }),
    })
}

/// Extracts the access token from a token endpoint response.
pub fn oauth2_access_token(response_body: &str) -> Result<String> {
    oauth2_access_token_with_expiry(response_body).map(|(token, _)| token)
}

/// Parses a token endpoint response into the token named by `token_source`
/// (`access_token` by default, `id_token` when configured) and its lifetime.
/// The official app requires an `access_token` field, treats a token without
/// `expires_in` as never expiring and expires it at `expires_in` seconds.
pub fn oauth2_token_with_expiry(
    response_body: &str,
    token_source: &str,
) -> Result<(String, std::time::Duration)> {
    let tokens = oauth2_parse_tokens(response_body)?;
    Ok((
        tokens.selected(token_source).unwrap_or_default(),
        tokens.ttl(),
    ))
}

/// Extracts the access token and lifetime from a token response (the
/// `access_token` source).
pub fn oauth2_access_token_with_expiry(
    response_body: &str,
) -> Result<(String, std::time::Duration)> {
    oauth2_token_with_expiry(response_body, "access_token")
}

/// Convenience for the vars table when displaying auth fields.
pub fn enabled_fields(fields: &[KeyValue]) -> Vec<(String, String)> {
    fields
        .iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| (row.key.clone(), row.value.clone()))
        .collect()
}

// ---------------------------------------------------------------------------
// OAuth 1.0 (HMAC-SHA1 / HMAC-SHA256 / PLAINTEXT)
// ---------------------------------------------------------------------------

/// Percent-encodes one OAuth 1.0 component (RFC 3986 unreserved set only).
fn oauth1_encode(text: &str) -> String {
    aws_uri_encode(text, true)
}

/// Normalizes parameters for the OAuth 1.0 signature base string: values are
/// encoded, then sorted by encoded name and encoded value.
fn oauth1_normalized_params(params: &[(String, String)]) -> String {
    let mut encoded: Vec<(String, String)> = params
        .iter()
        .filter(|(key, _)| !key.is_empty() && !key.eq_ignore_ascii_case("oauth_signature"))
        .map(|(key, value)| (oauth1_encode(key), oauth1_encode(value)))
        .collect();
    encoded.sort();
    encoded
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}

/// Builds the OAuth 1.0 signature base string (RFC 5849 §3.4.1).
pub fn oauth1_base_string(method: &str, base_url: &str, params: &[(String, String)]) -> String {
    format!(
        "{}&{}&{}",
        method.to_ascii_uppercase(),
        oauth1_encode(base_url),
        oauth1_encode(&oauth1_normalized_params(params))
    )
}

/// Computes the OAuth 1.0 signature for the given parameters.
pub fn oauth1_signature(
    method: &str,
    base_url: &str,
    params: &[(String, String)],
    consumer_secret: &str,
    token_secret: &str,
    signature_method: &str,
) -> Result<String> {
    oauth1_signature_with_private_key(
        method,
        base_url,
        params,
        consumer_secret,
        token_secret,
        signature_method,
        None,
    )
}

/// Computes the OAuth 1.0 signature, including the RSA-SHA1/SHA256/SHA512
/// methods that need the request's PEM private key.
#[allow(clippy::too_many_arguments)]
pub fn oauth1_signature_with_private_key(
    method: &str,
    base_url: &str,
    params: &[(String, String)],
    consumer_secret: &str,
    token_secret: &str,
    signature_method: &str,
    private_key: Option<&str>,
) -> Result<String> {
    use rsa::pkcs1::DecodeRsaPrivateKey;
    use rsa::pkcs8::DecodePrivateKey;
    use rsa::{Pkcs1v15Sign, RsaPrivateKey};

    let base = oauth1_base_string(method, base_url, params);
    let key = format!(
        "{}&{}",
        oauth1_encode(consumer_secret),
        oauth1_encode(token_secret)
    );
    match signature_method.to_ascii_uppercase().as_str() {
        "PLAINTEXT" => Ok(key),
        "HMAC-SHA256" => Ok(b64(&hmac_sha256(key.as_bytes(), base.as_bytes()))),
        "HMAC-SHA512" => {
            let mut mac = Hmac::<Sha512>::new_from_slice(key.as_bytes())
                .map_err(|error| anyhow!("oauth1 hmac key: {error}"))?;
            mac.update(base.as_bytes());
            Ok(b64(&mac.finalize().into_bytes()))
        }
        "HMAC-SHA1" => {
            let mut mac = Hmac::<Sha1>::new_from_slice(key.as_bytes())
                .map_err(|error| anyhow!("oauth1 hmac key: {error}"))?;
            mac.update(base.as_bytes());
            Ok(b64(&mac.finalize().into_bytes()))
        }
        upper @ ("RSA-SHA1" | "RSA-SHA256" | "RSA-SHA512") => {
            let Some(key_text) = private_key.filter(|key| !key.trim().is_empty()) else {
                return Err(anyhow!(
                    "Private key is required for {upper} signature method"
                ));
            };
            let key_text = key_text.replace("\\n", "\n");
            let private_key = RsaPrivateKey::from_pkcs8_pem(&key_text)
                .or_else(|_| RsaPrivateKey::from_pkcs1_pem(&key_text))
                .map_err(|error| anyhow!("Invalid OAuth1 private key: {error}"))?;
            let (padding, digest) = match upper {
                "RSA-SHA1" => (
                    Pkcs1v15Sign::new::<Sha1>(),
                    Sha1::digest(base.as_bytes()).to_vec(),
                ),
                "RSA-SHA256" => (
                    Pkcs1v15Sign::new::<Sha256>(),
                    Sha256::digest(base.as_bytes()).to_vec(),
                ),
                _ => (
                    Pkcs1v15Sign::new::<Sha512>(),
                    Sha512::digest(base.as_bytes()).to_vec(),
                ),
            };
            let signature = private_key
                .sign(padding, &digest)
                .map_err(|error| anyhow!("OAuth1 RSA signing failed: {error}"))?;
            Ok(b64(&signature))
        }
        other => Err(anyhow!("unsupported OAuth1 signature method: {other}")),
    }
}

/// The OAuth 1.0 body hash of the draft-eaton-oauth-bodyhash-00 extension:
/// the request body hashed with SHA-1 (by default) or the hash matching the
/// signature method, base64-encoded.
pub fn oauth1_body_hash(body: &str, signature_method: &str) -> String {
    match signature_method.to_ascii_uppercase().as_str() {
        "HMAC-SHA256" | "RSA-SHA256" => b64(&Sha256::digest(body.as_bytes())),
        "HMAC-SHA512" | "RSA-SHA512" => b64(&Sha512::digest(body.as_bytes())),
        _ => b64(&Sha1::digest(body.as_bytes())),
    }
}

/// Builds the `Authorization: OAuth ...` header value. The realm comes first
/// and every `oauth_*` parameter (signature included) follows sorted by key,
/// with percent-encoded values, as the official `toHeader` writes them.
pub fn oauth1_header(params: &[(String, String)], signature: &str, realm: &str) -> String {
    let mut parts = Vec::new();
    if !realm.is_empty() {
        parts.push(format!(
            "realm=\"{}\"",
            realm.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    let mut entries: Vec<(String, String)> = params
        .iter()
        .filter(|(key, _)| key.to_ascii_lowercase().starts_with("oauth_"))
        .cloned()
        .collect();
    entries.push(("oauth_signature".to_string(), signature.to_string()));
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    for (key, value) in entries {
        parts.push(format!(
            "{}=\"{}\"",
            oauth1_encode(&key),
            oauth1_encode(&value)
        ));
    }
    format!("OAuth {}", parts.join(", "))
}

// ---------------------------------------------------------------------------
// NTLM (NTLMv2, single sign-on over the 401 handshake)
// ---------------------------------------------------------------------------

fn utf16le(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .flat_map(|unit| unit.to_le_bytes())
        .collect()
}

fn push_secbuf(out: &mut Vec<u8>, data: &[u8], offset: usize) {
    out.extend((data.len() as u16).to_le_bytes());
    out.extend((data.len() as u16).to_le_bytes());
    out.extend((offset as u32).to_le_bytes());
}

fn hmac_md5(key: &[u8], data: &[u8]) -> Vec<u8> {
    type HmacMd5 = Hmac<Md5>;
    let mut mac = HmacMd5::new_from_slice(key).expect("hmac accepts any key length");
    mac.update(data);
    mac.finalize().into_bytes().to_vec()
}

/// The base64 Type 1 (negotiate) NTLM message.
pub fn ntlm_type1_message() -> String {
    // UNICODE | OEM | REQUEST_TARGET | NTLM | ALWAYS_SIGN |
    // EXTENDED_SESSIONSECURITY | 128 | 56
    let flags: u32 = 0xA008_8207;
    let mut message = Vec::new();
    message.extend(b"NTLMSSP\0");
    message.extend(1u32.to_le_bytes());
    message.extend(flags.to_le_bytes());
    for _ in 0..2 {
        // Empty domain and workstation security buffers.
        push_secbuf(&mut message, &[], 32);
    }
    b64(&message)
}

/// True when a `WWW-Authenticate` header offers NTLM.
pub fn ntlm_offered(header: &str) -> bool {
    header
        .split(',')
        .any(|part| part.trim().to_ascii_uppercase().starts_with("NTLM"))
}

/// Extracts the base64 Type 2 token from a `WWW-Authenticate` header.
pub fn ntlm_challenge_token(header: &str) -> Option<String> {
    for part in header.split(',') {
        let mut words = part.trim().splitn(2, char::is_whitespace);
        let scheme = words.next()?;
        if scheme.eq_ignore_ascii_case("NTLM") {
            if let Some(token) = words.next() {
                let token = token.trim();
                if !token.is_empty() {
                    return Some(token.to_string());
                }
            }
        }
    }
    None
}

fn split_domain(username: &str, domain: &str) -> (String, String) {
    if !domain.is_empty() {
        return (domain.to_string(), username.to_string());
    }
    match username.split_once('\\') {
        Some((prefix, user)) => (prefix.to_string(), user.to_string()),
        None => (String::new(), username.to_string()),
    }
}

/// Builds the base64 Type 3 (authenticate) NTLMv2 message from a Type 2
/// challenge.
pub fn ntlm_type3_message(
    challenge_b64: &str,
    username: &str,
    password: &str,
    domain: &str,
) -> Result<String> {
    let challenge = b64_decode(challenge_b64)?;
    if challenge.len() < 48 || &challenge[..8] != b"NTLMSSP\0" {
        return Err(anyhow!("invalid NTLM type 2 message"));
    }
    if u32::from_le_bytes(challenge[8..12].try_into().unwrap()) != 2 {
        return Err(anyhow!("unexpected NTLM message type"));
    }
    let flags = u32::from_le_bytes(challenge[20..24].try_into().unwrap());
    let mut server_challenge = [0u8; 8];
    server_challenge.copy_from_slice(&challenge[24..32]);

    let target_info_len = u16::from_le_bytes(challenge[40..42].try_into().unwrap()) as usize;
    let target_info_offset = u32::from_le_bytes(challenge[44..48].try_into().unwrap()) as usize;
    let target_info_end = target_info_offset.checked_add(target_info_len);
    let target_info = match target_info_end {
        Some(end) if target_info_len > 0 && end <= challenge.len() => {
            &challenge[target_info_offset..end]
        }
        _ => &[][..],
    };

    let (domain, user) = split_domain(username, domain);
    let user_upper = user.to_uppercase();
    let nt_hash = Md4::digest(utf16le(password));
    let ntlmv2_hash = hmac_md5(&nt_hash, &utf16le(&format!("{user_upper}{domain}")));

    let client_challenge: [u8; 8] = uuid::Uuid::new_v4().as_bytes()[..8]
        .try_into()
        .expect("8 bytes");
    let timestamp = chrono::Utc::now().timestamp_millis() as u64 + 11_644_473_600_000;
    let timestamp = timestamp * 10_000;

    let mut blob = Vec::new();
    blob.extend([0x01, 0x01, 0x00, 0x00]);
    blob.extend([0u8; 4]);
    blob.extend(timestamp.to_le_bytes());
    blob.extend(client_challenge);
    blob.extend([0u8; 4]);
    blob.extend(target_info);
    blob.extend([0u8; 4]);

    let mut proof_input = Vec::new();
    proof_input.extend(server_challenge);
    proof_input.extend(&blob);
    let nt_proof = hmac_md5(&ntlmv2_hash, &proof_input);
    let mut nt_response = nt_proof;
    nt_response.extend(&blob);

    let mut lm_input = Vec::new();
    lm_input.extend(server_challenge);
    lm_input.extend(client_challenge);
    let mut lm_response = hmac_md5(&ntlmv2_hash, &lm_input);
    lm_response.extend(client_challenge);

    let domain_bytes = utf16le(&domain);
    let user_bytes = utf16le(&user);
    let workstation = "WORKSTATION";
    let workstation_bytes = utf16le(workstation);

    let lm_offset = 64;
    let nt_offset = lm_offset + lm_response.len();
    let domain_offset = nt_offset + nt_response.len();
    let user_offset = domain_offset + domain_bytes.len();
    let workstation_offset = user_offset + user_bytes.len();
    let session_offset = workstation_offset + workstation_bytes.len();

    let mut payload: Vec<u8> = Vec::new();
    payload.extend(&lm_response);
    payload.extend(&nt_response);
    payload.extend(&domain_bytes);
    payload.extend(&user_bytes);
    payload.extend(&workstation_bytes);

    let mut message = Vec::new();
    message.extend(b"NTLMSSP\0");
    message.extend(3u32.to_le_bytes());
    push_secbuf(&mut message, &lm_response, lm_offset);
    push_secbuf(&mut message, &nt_response, nt_offset);
    push_secbuf(&mut message, &domain_bytes, domain_offset);
    push_secbuf(&mut message, &user_bytes, user_offset);
    push_secbuf(&mut message, &workstation_bytes, workstation_offset);
    push_secbuf(&mut message, &[], session_offset);
    message.extend(flags.to_le_bytes());
    message.extend(payload);
    Ok(b64(&message))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_is_deterministic_and_well_formed() {
        let challenge: std::collections::BTreeMap<String, String> = [
            ("realm".into(), "test@host".into()),
            ("nonce".into(), "dcd98b7102dd2f0e8b11d0f600bfb0c093".into()),
            ("qop".into(), "auth".into()),
            ("opaque".into(), "5ccc069c403ebaf9f0171e9517f40e41".into()),
        ]
        .into_iter()
        .collect();
        let value = digest_authorization(
            "Mufasa",
            "Circle Of Life",
            "GET",
            "/dir/index.html",
            &challenge,
            "0a4f113b",
            "00000001",
        )
        .expect("digest");
        assert!(value.starts_with("Digest username=\"Mufasa\""));
        assert!(value.contains("realm=\"test@host\""));
        assert!(value.contains("nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\""));
        assert!(value.contains("qop=auth"));
        assert!(value.contains("nc=00000001"));
        assert!(value.contains("cnonce=\"0a4f113b\""));
        assert!(value.contains("opaque=\"5ccc069c403ebaf9f0171e9517f40e41\""));
        assert!(value.contains("response=\""));
        // deterministic for a fixed cnonce
        let again = digest_authorization(
            "Mufasa",
            "Circle Of Life",
            "GET",
            "/dir/index.html",
            &challenge,
            "0a4f113b",
            "00000001",
        )
        .expect("digest");
        assert_eq!(value, again);
    }

    #[test]
    fn parses_quoted_challenge_values() {
        let map = parse_digest_challenge(
            r#"Digest realm="j@<htdigest test>", nonce="abc", qop="auth, auth-int""#,
        );
        assert_eq!(map["realm"], "j@<htdigest test>");
        assert_eq!(map["qop"], "auth, auth-int");
    }

    #[test]
    fn wsse_header_has_all_fields() {
        let headers = wsse_header("user", "secret").expect("wsse");
        let value = &headers[0].1;
        assert!(
            value.starts_with("UsernameToken Username=\"user\", PasswordDigest=\""),
            "{value}"
        );
        assert!(value.contains("Nonce=\""), "{value}");
        assert!(value.contains("Created=\""), "{value}");
        // Nonce is a 32-char hex string, PasswordDigest is base64 of the
        // lowercase hex SHA-1 digest (the official algorithm).
        let nonce_start = value.find("Nonce=\"").unwrap() + 7;
        let nonce_end = value[nonce_start..].find('"').unwrap() + nonce_start;
        assert_eq!(nonce_end - nonce_start, 32, "{value}");
        assert!(value[nonce_start..nonce_end]
            .chars()
            .all(|c| c.is_ascii_hexdigit()));
        let created_start = value.find("Created=\"").unwrap() + 9;
        let created_end = value[created_start..].find('"').unwrap() + created_start;
        let created = &value[created_start..created_end];
        let nonce = &value[nonce_start..nonce_end];
        let digest_hex = hex::encode(Sha1::digest(format!("{nonce}{created}secret").as_bytes()));
        let expected = b64(digest_hex.as_bytes());
        assert!(
            value.contains(&format!("PasswordDigest=\"{expected}\"")),
            "{value}"
        );
    }

    #[test]
    fn awsv4_canonical_request_has_the_documented_shape() {
        let url = url::Url::parse("https://iam.amazonaws.com/?Action=ListUsers&Version=2010-05-08")
            .expect("url");
        let headers = vec![
            ("Host".into(), "iam.amazonaws.com".into()),
            (
                "Content-Type".into(),
                "application/x-www-form-urlencoded; charset=utf-8".into(),
            ),
        ];
        let (canonical, signed) =
            canonical_aws_request("GET", &url, &headers, b"", "20150830T123600Z", "");
        let expected = "GET\n/\nAction=ListUsers&Version=2010-05-08\ncontent-type:application/x-www-form-urlencoded; charset=utf-8\nhost:iam.amazonaws.com\nx-amz-date:20150830T123600Z\n\ncontent-type;host;x-amz-date\ne3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(canonical, expected);
        assert_eq!(signed, "content-type;host;x-amz-date");
        let headers = awsv4_headers(
            "GET",
            &url,
            &headers,
            b"",
            "AKIDEXAMPLE",
            "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY",
            "",
            "iam",
            "us-east-1",
            chrono::DateTime::parse_from_rfc3339("2015-08-30T12:36:00Z")
                .expect("time")
                .with_timezone(&chrono::Utc),
        )
        .expect("sign");
        let authorization = &headers[0].1;
        assert!(
            authorization.contains("Credential=AKIDEXAMPLE/20150830/us-east-1/iam/aws4_request")
        );
        assert!(authorization.contains("SignedHeaders=content-type;host;x-amz-date"));
        let signature = authorization.rsplit('=').next().expect("signature");
        assert_eq!(signature.len(), 64);
    }

    #[test]
    fn edgegrid_signature_uses_the_official_format() {
        let url = url::Url::parse("https://example.com/some/path?q=1").expect("url");
        let headers = vec![
            ("Content-Type".into(), "application/json".into()),
            ("Host".into(), "example.com".into()),
        ];
        let sign = || {
            edgegrid_authorization(
                "GET",
                &url,
                &headers,
                b"",
                "client",
                "access",
                "secret",
                "nonce-1",
                "20240101T00:00:00+0000",
                "https://other.example.com",
                "Content-Type, X-Missing",
                EDGEGRID_MAX_BODY_SIZE,
            )
            .expect("sign")
        };
        let a = sign();
        assert_eq!(a, sign());
        assert!(a.starts_with(
            "EG1-HMAC-SHA256 client_token=client;access_token=access;timestamp=20240101T00:00:00+0000;nonce=nonce-1;signature="
        ));
        assert_eq!(
            a.rsplit_once("signature=").map(|(_, value)| value.len()),
            Some(44),
            "base64 HMAC-SHA256 signature"
        );
        // Missing credentials are rejected with the official message.
        let missing = edgegrid_authorization(
            "GET",
            &url,
            &headers,
            b"",
            "client",
            "",
            "secret",
            "nonce-1",
            "20240101T00:00:00+0000",
            "",
            "",
            EDGEGRID_MAX_BODY_SIZE,
        );
        assert!(missing
            .unwrap_err()
            .to_string()
            .contains("accessToken is required"));
    }

    #[test]
    fn oauth1_matches_the_rfc5849_normalization_example() {
        let params: Vec<(String, String)> = vec![
            ("b5".into(), "=%3D".into()),
            ("a3".into(), "a".into()),
            ("c@".into(), String::new()),
            ("a2".into(), "r b".into()),
            ("c2".into(), String::new()),
            ("a3".into(), "2 q".into()),
            ("oauth_consumer_key".into(), "9djdj82h48djs9d2".into()),
            ("oauth_token".into(), "kkk9d7dh3k39sjv7".into()),
            ("oauth_signature_method".into(), "HMAC-SHA1".into()),
            ("oauth_timestamp".into(), "137131201".into()),
            ("oauth_nonce".into(), "7d8f3e4a".into()),
        ];
        let normalized = oauth1_normalized_params(&params);
        assert_eq!(
            normalized,
            "a2=r%20b&a3=2%20q&a3=a&b5=%3D%253D&c%40=&c2=&oauth_consumer_key=9djdj82h48djs9d2&oauth_nonce=7d8f3e4a&oauth_signature_method=HMAC-SHA1&oauth_timestamp=137131201&oauth_token=kkk9d7dh3k39sjv7"
        );
        let base = oauth1_base_string("POST", "http://example.com/request", &params);
        assert!(base.starts_with("POST&http%3A%2F%2Fexample.com%2Frequest&a2%3Dr%2520b%26"));
        assert!(!base.contains("oauth_signature="));
    }

    #[test]
    fn oauth1_signature_is_deterministic() {
        let params = vec![
            ("oauth_consumer_key".to_string(), "key".to_string()),
            ("oauth_nonce".to_string(), "nonce".to_string()),
            (
                "oauth_signature_method".to_string(),
                "HMAC-SHA1".to_string(),
            ),
            ("oauth_timestamp".to_string(), "1700000000".to_string()),
            ("oauth_version".to_string(), "1.0".to_string()),
        ];
        let first = oauth1_signature(
            "GET",
            "https://api.example.com/resource",
            &params,
            "consumer-secret",
            "token-secret",
            "HMAC-SHA1",
        )
        .expect("signature");
        let again = oauth1_signature(
            "GET",
            "https://api.example.com/resource",
            &params,
            "consumer-secret",
            "token-secret",
            "HMAC-SHA1",
        )
        .expect("signature");
        assert_eq!(first, again);
        assert_eq!(first.len(), 28);
        let header = oauth1_header(&params, &first, "photos");
        assert!(header.starts_with("OAuth realm=\"photos\", "));
        assert!(header.contains("oauth_consumer_key=\"key\""));
        assert!(header.contains("oauth_signature=\""));
    }

    #[test]
    fn oauth1_rsa_signatures_accept_pkcs8_and_pkcs1_keys() {
        struct TestRng(u64);
        impl rsa::rand_core::RngCore for TestRng {
            fn next_u32(&mut self) -> u32 {
                (self.next_u64() >> 32) as u32
            }
            fn next_u64(&mut self) -> u64 {
                self.0 = self
                    .0
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                self.0
            }
            fn fill_bytes(&mut self, dest: &mut [u8]) {
                for chunk in dest.chunks_mut(8) {
                    let bytes = self.next_u64().to_le_bytes();
                    chunk.copy_from_slice(&bytes[..chunk.len()]);
                }
            }
            fn try_fill_bytes(&mut self, dest: &mut [u8]) -> Result<(), rsa::rand_core::Error> {
                self.fill_bytes(dest);
                Ok(())
            }
        }
        impl rsa::rand_core::CryptoRng for TestRng {}

        use rsa::pkcs1::EncodeRsaPrivateKey;
        use rsa::pkcs8::EncodePrivateKey;
        use rsa::pkcs8::LineEnding;

        let mut rng = TestRng(0x1234_5678_9abc_def0);
        let key = rsa::RsaPrivateKey::new(&mut rng, 1024).expect("test key");
        let pkcs8 = key
            .to_pkcs8_pem(LineEnding::LF)
            .expect("pkcs8 pem")
            .to_string();
        let pkcs1 = key
            .to_pkcs1_pem(LineEnding::LF)
            .expect("pkcs1 pem")
            .to_string();
        let params = vec![
            ("oauth_consumer_key".to_string(), "key".to_string()),
            (
                "oauth_signature_method".to_string(),
                "RSA-SHA256".to_string(),
            ),
        ];
        let base = oauth1_base_string("POST", "https://api.example.com/resource", &params);
        for pem in [pkcs8, pkcs1] {
            let signature = oauth1_signature_with_private_key(
                "POST",
                "https://api.example.com/resource",
                &params,
                "ignored",
                "ignored",
                "RSA-SHA256",
                Some(&pem),
            )
            .expect("rsa signature");
            let signature_bytes = b64_decode(&signature).expect("base64");
            key.to_public_key()
                .verify(
                    rsa::Pkcs1v15Sign::new::<Sha256>(),
                    &Sha256::digest(base.as_bytes()),
                    &signature_bytes,
                )
                .expect("signature verifies");
        }
        assert!(oauth1_signature_with_private_key(
            "POST",
            "https://api.example.com/resource",
            &params,
            "ignored",
            "ignored",
            "RSA-SHA256",
            None,
        )
        .is_err());
    }

    #[test]
    fn ntlm_messages_have_the_expected_fields() {
        let type1 = ntlm_type1_message();
        let bytes = b64_decode(&type1).expect("type1");
        assert_eq!(&bytes[..8], b"NTLMSSP\0");
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);

        // Minimal Type 2 challenge: signature, type, empty target, UNICODE
        // flag, an 8-byte server challenge and no target info.
        let mut challenge = Vec::new();
        challenge.extend(b"NTLMSSP\0");
        challenge.extend(2u32.to_le_bytes());
        challenge.extend([0u8; 8]);
        challenge.extend(1u32.to_le_bytes());
        challenge.extend([1u8, 2, 3, 4, 5, 6, 7, 8]);
        challenge.extend([0u8; 8]);
        challenge.extend([0u8; 8]);
        let message =
            ntlm_type3_message(&b64(&challenge), "DOMAIN\\alice", "Password", "").expect("type3");
        let bytes = b64_decode(&message).expect("type3 bytes");
        assert_eq!(&bytes[..8], b"NTLMSSP\0");
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 3);

        let secbuf = |offset: usize| {
            let len = u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap()) as usize;
            let start =
                u32::from_le_bytes(bytes[offset + 4..offset + 8].try_into().unwrap()) as usize;
            let units: Vec<u16> = bytes[start..start + len]
                .chunks(2)
                .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
                .collect();
            String::from_utf16(&units).expect("utf16")
        };
        assert_eq!(secbuf(28), "DOMAIN");
        assert_eq!(secbuf(36), "alice");
    }

    #[test]
    fn ntlm_type3_ignores_out_of_range_target_info() {
        let mut challenge = Vec::new();
        challenge.extend(b"NTLMSSP\0");
        challenge.extend(2u32.to_le_bytes());
        challenge.extend([0u8; 8]);
        challenge.extend(1u32.to_le_bytes());
        challenge.extend([1u8, 2, 3, 4, 5, 6, 7, 8]);
        challenge.extend([0u8; 8]);
        // Target info length and offset that would wrap on a 32-bit target.
        challenge.extend(2u16.to_le_bytes());
        challenge.extend([0u8; 2]);
        challenge.extend(u32::MAX.to_le_bytes());
        assert_eq!(challenge.len(), 48);
        let message = ntlm_type3_message(&b64(&challenge), "alice", "Password", "").expect("type3");
        assert!(!message.is_empty());
    }

    #[test]
    fn ntlm_challenge_header_parsing() {
        assert!(ntlm_offered("NTLM"));
        assert!(ntlm_offered("Negotiate, NTLM"));
        assert!(!ntlm_offered("Basic realm=\"x\""));
        assert_eq!(
            ntlm_challenge_token("Negotiate, NTLM TlRMTVNT"),
            Some("TlRMTVNT".to_string())
        );
        assert_eq!(ntlm_challenge_token("NTLM"), None);
    }

    #[test]
    fn oauth2_body_contains_the_grant() {
        let (basic, body) = oauth2_token_request(
            "password",
            "cid",
            "csecret",
            "read",
            "alice",
            "wonderland",
            "body",
        );
        assert!(basic.is_none());
        assert!(body.starts_with("grant_type=password&username=alice&password=wonderland"));
        assert!(body.contains("scope=read"));
        assert!(body.contains("client_id=cid"));
        assert!(body.contains("client_secret=csecret"));
        let (basic, body) = oauth2_token_request(
            "client_credentials",
            "cid",
            "",
            "read write",
            "",
            "",
            "basic_auth_header",
        );
        assert!(basic.as_deref().unwrap().starts_with("Basic "));
        assert_eq!(body, "grant_type=client_credentials&scope=read%20write");
        let token = oauth2_access_token(r#"{"access_token":"tok123","token_type":"bearer"}"#)
            .expect("token");
        assert_eq!(token, "tok123");

        let (token, ttl) =
            oauth2_access_token_with_expiry(r#"{"access_token":"tok123","expires_in":120}"#)
                .expect("token");
        assert_eq!(token, "tok123");
        assert_eq!(ttl, std::time::Duration::from_secs(120));

        let (_, ttl) =
            oauth2_access_token_with_expiry(r#"{"access_token":"tok123"}"#).expect("token");
        assert!(ttl > std::time::Duration::from_secs(24 * 3600));
    }
}
