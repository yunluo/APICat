//! Auth scheme computations: Digest, WSSE, AWS SigV4, Akamai EdgeGrid.
//!
//! Each function returns ready-to-use header pairs; the transport layer only
//! has to upsert them into the request.

use anyhow::{anyhow, Context, Result};
use hmac::{Hmac, Mac};
use md5::Md5;
use serde_json::Value;
use sha1::Sha1;
use sha2::{Digest as _, Sha256};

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

/// Builds the `Authorization: Digest ...` header value.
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
    let qop = get("qop");
    let algorithm = get("algorithm").to_ascii_uppercase();
    let opaque = get("opaque");
    let charset = get("charset").to_ascii_uppercase();

    let hash = |bytes: &[u8]| -> String {
        match algorithm.as_str() {
            "SHA-256" | "SHA256" => sha256_hex(bytes),
            _ => hex::encode(Md5::digest(bytes)),
        }
    };
    // UTF-8 is what md5/sha see; the MD5-sess variants are not supported.
    if charset.contains("UTF-8") {
        // fine: our inputs are already UTF-8
    }

    let ha1 = hash(format!("{username}:{realm}:{password}").as_bytes());
    let ha2 = hash(format!("{method}:{uri}").as_bytes());
    let response = if qop.contains("auth") {
        hash(format!("{ha1}:{nonce}:{nc}:{cnonce}:auth:{ha2}").as_bytes())
    } else {
        hash(format!("{ha1}:{nonce}:{ha2}").as_bytes())
    };

    let mut parts = vec![
        format!("username=\"{}\"", escape_digest(username)),
        format!("realm=\"{}\"", escape_digest(&realm)),
        format!("nonce=\"{}\"", escape_digest(&nonce)),
        format!("uri=\"{}\"", escape_digest(uri)),
    ];
    if !qop.is_empty() {
        parts.push("qop=auth".to_string());
        parts.push(format!("nc={nc}"));
        parts.push(format!("cnonce=\"{}\"", escape_digest(cnonce)));
    }
    parts.push(format!("response=\"{response}\""));
    if !opaque.is_empty() {
        parts.push(format!("opaque=\"{}\"", escape_digest(&opaque)));
    }
    parts.push(format!(
        "algorithm={}",
        if algorithm.is_empty() {
            "MD5".into()
        } else {
            algorithm
        }
    ));
    Ok(format!("Digest {}", parts.join(", ")))
}

fn escape_digest(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A fresh client nonce (16 random bytes, hex encoded).
pub fn fresh_cnonce() -> String {
    hex::encode(*uuid::Uuid::new_v4().as_bytes())
}

// ---------------------------------------------------------------------------
// WSSE (PasswordDigest)
// ---------------------------------------------------------------------------

/// Builds the `X-WSSE` header pair for the given credentials.
pub fn wsse_header(username: &str, password: &str) -> Result<Vec<(String, String)>> {
    let nonce = *uuid::Uuid::new_v4().as_bytes();
    let created = now_utc().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
    let digest_input = [&nonce[..], created.as_bytes(), password.as_bytes()].concat();
    let digest = b64(&Sha1::digest(&digest_input));
    Ok(vec![(
        "X-WSSE".to_string(),
        format!(
            "UsernameToken Username=\"{}\", PasswordDigest=\"{digest}\", Nonce=\"{}\", Created=\"{created}\"",
            b64(username.as_bytes()),
            b64(&nonce)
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

/// AWS-style percent encoding (rfc3986 minus ~).
fn aws_uri_encode(text: &str, encode_slash: bool) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            b'/' if !encode_slash => out.push('/'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Akamai EdgeGrid (EG1)
// ---------------------------------------------------------------------------

/// Builds the `Authorization: EG1-HMAC-SHA256 ...` header. `timestamp` uses
/// the format yyyyMMddTHH:mm:ss+0000; `body` is the raw request body (empty
/// for GET).
#[allow(clippy::too_many_arguments)]
pub fn edgegrid_authorization(
    client_token: &str,
    access_token: &str,
    client_secret: &str,
    nonce: &str,
    timestamp: &str,
    body: &[u8],
) -> Result<String> {
    let content_digest = sha256_hex(body);
    let data_to_sign = format!(
        "EG1-HMAC-SHA256 {client_token}:{access_token}:{timestamp}:{nonce}:{content_digest}"
    );
    let signing_key = b64(&hmac_sha256(
        &b64_decode(client_secret)?,
        timestamp.as_bytes(),
    ));
    let signature = b64(&hmac_sha256(
        signing_key.as_bytes(),
        data_to_sign.as_bytes(),
    ));
    Ok(format!(
        "EG1-HMAC-SHA256 {client_token}:{access_token}:{timestamp}:{nonce}:{signature}"
    ))
}

/// The EdgeGrid timestamp format: yyyyMMddTHH:mm:ss+0000.
pub fn edgegrid_timestamp(now: chrono::DateTime<chrono::Utc>) -> String {
    now.format("%Y%m%dT%H:%M:%S+0000").to_string()
}

// ---------------------------------------------------------------------------
// OAuth 2.0 (client credentials / password grants)
// ---------------------------------------------------------------------------

/// Builds the token-request body for the simple OAuth2 grants.
#[allow(clippy::too_many_arguments)]
pub fn oauth2_token_request_body(
    grant_type: &str,
    client_id: &str,
    client_secret: &str,
    scope: &str,
    username: &str,
    password: &str,
) -> String {
    let mut fields: Vec<(String, String)> = vec![("grant_type".into(), grant_type.into())];
    if !client_id.is_empty() {
        fields.push(("client_id".into(), client_id.into()));
    }
    if !client_secret.is_empty() {
        fields.push(("client_secret".into(), client_secret.into()));
    }
    if !scope.is_empty() {
        fields.push(("scope".into(), scope.into()));
    }
    if grant_type == "password" {
        fields.push(("username".into(), username.into()));
        fields.push(("password".into(), password.into()));
    }
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", aws_uri_encode(k, true), aws_uri_encode(v, true)))
        .collect::<Vec<_>>()
        .join("&")
}

/// Extracts the access token from a token endpoint response.
pub fn oauth2_access_token(response_body: &str) -> Result<String> {
    oauth2_access_token_with_expiry(response_body).map(|(token, _)| token)
}

/// Extracts the access token and a usable lifetime from a token response.
/// Defaults to one hour when the endpoint omits `expires_in`; the lifetime
/// is shortened so a cached token is refreshed before it actually expires.
pub fn oauth2_access_token_with_expiry(
    response_body: &str,
) -> Result<(String, std::time::Duration)> {
    let value: serde_json::Value = serde_json::from_str(response_body)
        .with_context(|| "token endpoint returned invalid JSON")?;
    let token = value
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("token response has no access_token"))?;
    let expires_in = value
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600);
    let ttl = std::time::Duration::from_secs(expires_in.saturating_sub(30).max(1));
    Ok((token, ttl))
}

/// Convenience for the vars table when displaying auth fields.
pub fn enabled_fields(fields: &[KeyValue]) -> Vec<(String, String)> {
    fields
        .iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .map(|row| (row.key.clone(), row.value.clone()))
        .collect()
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
        assert!(value.starts_with("UsernameToken Username="));
        assert!(value.contains("PasswordDigest="));
        assert!(value.contains("Nonce="));
        assert!(value.contains("Created="));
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
    fn edgegrid_signature_is_deterministic() {
        let a = edgegrid_authorization(
            "tok",
            "acc",
            "c2VjcmV0",
            "nonce",
            "20240101T00:00:00+0000",
            b"",
        )
        .expect("sign");
        let b = edgegrid_authorization(
            "tok",
            "acc",
            "c2VjcmV0",
            "nonce",
            "20240101T00:00:00+0000",
            b"",
        )
        .expect("sign");
        assert_eq!(a, b);
        assert!(a.starts_with("EG1-HMAC-SHA256 tok:acc:20240101T00:00:00+0000:nonce:"));
    }

    #[test]
    fn oauth2_body_contains_the_grant() {
        let body =
            oauth2_token_request_body("password", "cid", "csecret", "read", "alice", "wonderland");
        assert!(body.contains("grant_type=password"));
        assert!(body.contains("username=alice"));
        let token = oauth2_access_token(r#"{"access_token":"tok123","token_type":"bearer"}"#)
            .expect("token");
        assert_eq!(token, "tok123");

        let (token, ttl) =
            oauth2_access_token_with_expiry(r#"{"access_token":"tok123","expires_in":120}"#)
                .expect("token");
        assert_eq!(token, "tok123");
        assert_eq!(ttl, std::time::Duration::from_secs(90));

        let (_, ttl) =
            oauth2_access_token_with_expiry(r#"{"access_token":"tok123"}"#).expect("token");
        assert_eq!(ttl, std::time::Duration::from_secs(3570));
    }
}
