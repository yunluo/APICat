//! Turning a pasted cURL command into a request, as the official From cURL
//! dialog does (`utils/curl`). The parser follows the same flag table and
//! the same defaults: `-d` posts form-urlencoded rows, a structured
//! Content-Type keeps the payload as the body text, `-F` becomes a
//! multipart form, `-u` becomes basic (or digest/ntlm) auth and the method
//! defaults to GET unless the data implies POST.

use crate::model::{AuthMode, BodyKind, KeyValue};

/// A request extracted from a cURL command.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CurlRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<KeyValue>,
    pub body_kind: BodyKind,
    pub body_text: String,
    pub body_form: Vec<KeyValue>,
    pub auth_mode: AuthMode,
    pub auth_fields: Vec<KeyValue>,
}

/// The pieces the flag loop collects before the body is dispatched.
#[derive(Debug, Default)]
struct Parts {
    data: String,
    data_binary: bool,
    multipart: Vec<(String, String, bool)>,
    credentials: Option<(String, String)>,
    digest: bool,
    ntlm: bool,
    as_query: bool,
}

/// Parses a cURL command, returning `None` when it holds no URL.
pub fn parse_curl(command: &str) -> Option<CurlRequest> {
    let tokens = tokenize(command.trim());
    if tokens.is_empty() {
        return None;
    }

    let mut request = CurlRequest::default();
    let mut parts = Parts::default();
    // The flag of the previous token still waiting for its value.
    let mut state: Option<&'static str> = None;

    for token in tokens {
        // A concatenated short flag, `-XPOST`, acts on its own token.
        if token.len() > 3 && token.starts_with("-X") {
            request.method = token[2..].to_uppercase();
            state = None;
            continue;
        }
        // Known flags either act at once or wait for the next token.
        if let Some(action) = flag_action(&token, &mut request, &mut parts) {
            state = action;
            continue;
        }
        // The value of the flag before it.
        if let Some(kind) = state.take() {
            flag_value(kind, &token, &mut request, &mut parts);
            continue;
        }
        // A bare token is the URL, or a piece of one the shell kept apart.
        if url_like(&token) {
            // Without a scheme curl sends plain http, so the official
            // importer tacks that on, not https.
            if request.url.is_empty() && !has_scheme(&token) {
                request.url.push_str("http://");
            }
            request.url.push_str(&token);
        } else if !request.url.is_empty() && query_fragment(&token) {
            // The piece the shell kept apart joins the query with the mark
            // the URL lacks: `?` for the first pair, `&` afterwards.
            let joiner = if request.url.contains('?') { '&' } else { '?' };
            request.url.push(joiner);
            request.url.push_str(&token);
        }
    }

    if request.url.is_empty() {
        return None;
    }
    finish_request(&mut request, parts);
    Some(request)
}

/// The state a flag brings the loop into: `Some` names the value it waits
/// for, `None` acts at once. Unknown flags are skipped, as the official
/// parser does, so options like `-s` or `--location` pass through.
fn flag_action(
    token: &str,
    request: &mut CurlRequest,
    parts: &mut Parts,
) -> Option<Option<&'static str>> {
    match token {
        "-A" | "--user-agent" => Some(Some("user-agent")),
        "-H" | "--header" => Some(Some("header")),
        "-d" | "--data" | "--data-ascii" | "--data-urlencode" | "--data-raw" => {
            Some(Some("data"))
        }
        "--data-binary" => {
            parts.data_binary = true;
            Some(Some("data"))
        }
        "--json" => Some(Some("json")),
        "-u" | "--user" => Some(Some("user")),
        "-X" | "--request" => Some(Some("method")),
        "-b" | "--cookie" => Some(Some("cookie")),
        "-F" | "--form" => Some(Some("form")),
        "-I" | "--head" => {
            request.method = "HEAD".to_string();
            Some(None)
        }
        "--compressed" => {
            set_header(&mut request.headers, "Accept-Encoding", "deflate, gzip");
            Some(None)
        }
        "--digest" => {
            parts.digest = true;
            Some(None)
        }
        "--ntlm" => {
            parts.ntlm = true;
            Some(None)
        }
        "-G" | "--get" => {
            parts.as_query = true;
            Some(None)
        }
        _ => None,
    }
}

/// Applies the value the waiting flag took.
fn flag_value(kind: &str, token: &str, request: &mut CurlRequest, parts: &mut Parts) {
    match kind {
        "header" => {
            if let Some((name, value)) = token.split_once(':') {
                set_header(&mut request.headers, name.trim(), value.trim_start());
            }
        }
        "user-agent" => set_header(&mut request.headers, "User-Agent", token),
        "method" => request.method = token.to_uppercase(),
        "user" => {
            let (username, password) = token.split_once(':').unwrap_or((token, ""));
            parts.credentials = Some((username.to_string(), password.to_string()));
        }
        "cookie" => {
            // The Cookie header keeps the strings as the shell gave them.
            let existing = request
                .headers
                .iter_mut()
                .find(|row| row.key.eq_ignore_ascii_case("Cookie"));
            match existing {
                Some(row) => {
                    row.value.push_str("; ");
                    row.value.push_str(token);
                }
                None => set_header(&mut request.headers, "Cookie", token),
            }
        }
        "json" => {
            if request.method.is_empty() || request.method == "GET" || request.method == "HEAD" {
                request.method = "POST".to_string();
            }
            set_header(&mut request.headers, "Content-Type", "application/json");
            // A JSON flag replaces the payloads before it.
            parts.data = token.to_string();
        }
        "form" => {
            // `-F name=value`, with a leading `@` naming a file.
            if let Some((name, value)) = token.split_once('=') {
                let is_file = value.starts_with('@');
                let value = value.strip_prefix('@').unwrap_or(value);
                let value = value.trim_matches('"').to_string();
                parts.multipart.push((name.to_string(), value, is_file));
                request.method = "POST".to_string();
            }
        }
        _ => {
            // Several `-d` payloads join with `&`, as a shell would send.
            if parts.data.is_empty() {
                parts.data = token.to_string();
            } else {
                parts.data.push('&');
                parts.data.push_str(token);
            }
        }
    }
}

/// Applies the defaults and the body dispatch of the official importer:
/// data implies POST, `-G` moves the data into the query string, the
/// Content-Type decides between json, xml, form rows and plain text.
fn finish_request(request: &mut CurlRequest, mut parts: Parts) {
    let content_type = request
        .headers
        .iter()
        .find(|row| row.key.eq_ignore_ascii_case("Content-Type"))
        .map(|row| row.value.to_ascii_lowercase());

    if parts.as_query && !parts.data.is_empty() {
        // The data becomes the query string, as `curl -G` sends it.
        if !request.url.contains('?') {
            request.url.push('?');
        } else if !request.url.ends_with('&') {
            request.url.push('&');
        }
        request.url.push_str(&parts.data);
        parts.data.clear();
    } else if !parts.data.is_empty() {
        if request.method.is_empty() || request.method == "HEAD" {
            request.method = "POST".to_string();
        }
        dispatch_body(request, &parts.data, &parts, &content_type);
    } else if !parts.multipart.is_empty() {
        if request
            .headers
            .iter()
            .all(|row| !row.key.eq_ignore_ascii_case("Content-Type"))
        {
            request
                .headers
                .push(KeyValue::new("Content-Type", "multipart/form-data"));
        }
        request.method = "POST".to_string();
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = parts
            .multipart
            .into_iter()
            .map(|(name, value, is_file)| {
                let mut row = if is_file {
                    KeyValue::new(name, format!("@file({value})"))
                } else {
                    KeyValue::new(name, value)
                };
                if is_file {
                    row.kind = Some("file".to_string());
                }
                row
            })
            .collect();
    }

    if let Some((username, password)) = parts.credentials.take() {
        request.auth_mode = if parts.digest {
            AuthMode::Digest
        } else if parts.ntlm {
            AuthMode::Ntlm
        } else {
            AuthMode::Basic
        };
        request.auth_fields = vec![
            KeyValue::new("username", username),
            KeyValue::new("password", password),
        ];
    }

    if request.method.is_empty() {
        request.method = "GET".to_string();
    }
}

/// Splits the payload into the body kinds the request file can hold, the
/// way `getRequestFromCurlCommand` walks its Content-Type checks.
fn dispatch_body(
    request: &mut CurlRequest,
    data: &str,
    parts: &Parts,
    content_type: &Option<String>,
) {
    let kind = content_type.as_deref().unwrap_or("");
    // NDJSON stays raw text, ahead of the JSON check, as the official
    // importer reads it.
    if kind.contains("application/x-ndjson") || kind.contains("application/ndjson") {
        request.body_kind = BodyKind::Text;
        request.body_text = data.to_string();
        return;
    }
    // A binary upload of a file path sends the file itself, even when a
    // structured Content-Type rides along.
    if parts.data_binary && data.starts_with('@') {
        let path = data[1..].to_string();
        let mut value = format!("@file({path})");
        if let Some(kind) = content_type {
            value = format!("{value} @contentType({kind})");
        }
        let mut row = KeyValue::new("file", value);
        row.kind = Some("file".to_string());
        request.body_kind = BodyKind::File;
        request.body_form = vec![row];
        return;
    }
    // A JSON payload is prettified; XML and plain text stay verbatim.
    if kind.contains("application/json") || kind.contains("+json") {
        request.body_kind = BodyKind::Json;
        request.body_text = pretty_json(data);
        return;
    }
    if kind.contains("xml") {
        request.body_kind = BodyKind::Xml;
        request.body_text = data.to_string();
        return;
    }
    if kind.contains("text/plain") {
        request.body_kind = BodyKind::Text;
        request.body_text = data.to_string();
        return;
    }
    // Without a structured type the payload reads as form fields: `a=1&b=2`
    // becomes rows, while `--data-binary` or a payload without an `=` stays
    // one nameless row, as the official importer does.
    if kind.is_empty() || kind.contains("x-www-form-urlencoded") {
        request.body_kind = BodyKind::FormUrlEncoded;
        if parts.data_binary || !data.contains('=') {
            request.body_form = vec![KeyValue::new(data.to_string(), "")];
            return;
        }
        request.body_form = data
            .split('&')
            .filter(|part| !part.is_empty())
            .map(|part| match part.split_once('=') {
                Some((name, value)) => {
                    KeyValue::new(percent_decode(name), percent_decode(value))
                }
                None => KeyValue::new(percent_decode(part), ""),
            })
            .collect();
        return;
    }
    // Any other typed payload keeps its text verbatim.
    request.body_kind = BodyKind::Text;
    request.body_text = data.to_string();
}

/// Prettifies a JSON payload, keeping the raw text when it does not parse.
fn pretty_json(text: &str) -> String {
    serde_json::from_str::<serde_json::Value>(text)
        .map(|value| serde_json::to_string_pretty(&value).unwrap_or_else(|_| text.to_string()))
        .unwrap_or_else(|_| text.to_string())
}

/// Sets a header, replacing the one already there under either spelling.
fn set_header(headers: &mut Vec<KeyValue>, name: &str, value: &str) {
    if name.is_empty() {
        return;
    }
    let found = headers
        .iter()
        .position(|row| row.key == name)
        .or_else(|| headers.iter().position(|row| row.key.eq_ignore_ascii_case(name)));
    match found {
        Some(index) => headers[index].value = value.to_string(),
        None => headers.push(KeyValue::new(name, value)),
    }
}

/// Whether a bare token names a host: a scheme, or a domain with a dot.
fn url_like(token: &str) -> bool {
    has_scheme(token) || {
        let host = token.split(['/', '?']).next().unwrap_or(token);
        host.contains('.') && !host.starts_with('.') && !host.ends_with('.')
    }
}

fn has_scheme(token: &str) -> bool {
    token.contains("://")
}

/// A leftover `name=value` piece the shell kept apart from its URL, as in
/// the official `isURLFragment`.
fn query_fragment(token: &str) -> bool {
    match token.split_once('=') {
        Some((name, value)) => !name.is_empty() && !value.contains('&'),
        None => false,
    }
}

/// Decodes `%XX` escapes, keeping bad escapes and `+` as they are, the way
/// the official importer's `query-string` parse does.
fn percent_decode(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

/// Splits a command into tokens the way a shell would: whitespace between
/// words, single quotes literal, `$'..'` with ANSI escapes, double quotes
/// and backslashes with escapes, `\<newline>` a continuation.
fn tokenize(command: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut token = String::new();
    let mut started = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                while let Some(inner) = chars.next() {
                    // A `\'` inside single quotes, which a shell never allows
                    // but pasted commands often carry, is a literal quote.
                    if inner == '\\' && chars.peek() == Some(&'\'') {
                        chars.next();
                        token.push('\'');
                    } else if inner == '\'' {
                        break;
                    } else {
                        token.push(inner);
                    }
                }
            }
            '$' if chars.peek() == Some(&'\'') => {
                chars.next();
                started = true;
                while let Some(inner) = chars.next() {
                    match inner {
                        '\'' => break,
                        '\\' => push_ansi_escape(&mut chars, &mut token),
                        other => token.push(other),
                    }
                }
            }
            '"' => {
                started = true;
                while let Some(inner) = chars.next() {
                    match inner {
                        '"' => break,
                        '\\' => match chars.next() {
                            Some('"') => token.push('"'),
                            Some('\\') => token.push('\\'),
                            Some('$') => token.push('$'),
                            Some(other) => {
                                token.push('\\');
                                token.push(other);
                            }
                            None => {}
                        },
                        other => token.push(other),
                    }
                }
            }
            '\\' => {
                let escaped = chars.next();
                match escaped {
                    // A continuation joins the lines without a space, over a
                    // bare newline or a Windows `\r\n`.
                    Some('\n') => {}
                    Some('\r') => {
                        if chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                    }
                    Some(escaped) => {
                        started = true;
                        token.push(escaped);
                    }
                    None => {}
                }
            }
            c if c.is_whitespace() => {
                if started {
                    tokens.push(std::mem::take(&mut token));
                    started = false;
                }
            }
            other => {
                started = true;
                token.push(other);
            }
        }
    }
    if started {
        tokens.push(token);
    }
    tokens
}

/// The bash `$'..'` escape: the common ones, `\xHH` and `\uHHHH`.
fn push_ansi_escape(chars: &mut std::iter::Peekable<std::str::Chars<'_>>, token: &mut String) {
    let escape = match chars.next() {
        Some(escape) => escape,
        None => return,
    };
    let mut hex = |chars: &mut std::iter::Peekable<std::str::Chars<'_>>, count: usize| {
        let mut digits = String::new();
        for _ in 0..count {
            match chars.peek() {
                Some(c) if c.is_ascii_hexdigit() => digits.push(chars.next().unwrap()),
                _ => break,
            }
        }
        u32::from_str_radix(&digits, 16)
            .ok()
            .and_then(char::from_u32)
            .map(|c| {
                token.push(c);
                digits.len()
            })
            .unwrap_or(0)
    };
    match escape {
        'n' => token.push('\n'),
        'r' => token.push('\r'),
        't' => token.push('\t'),
        'v' => token.push('\u{b}'),
        'f' => token.push('\u{c}'),
        'a' => token.push('\u{7}'),
        'b' => token.push('\u{8}'),
        'x' => {
            let used = hex(chars, 2);
            if used == 0 {
                token.push('x');
            }
        }
        'u' => {
            let used = hex(chars, 4);
            if used == 0 {
                token.push('u');
            }
        }
        other => token.push(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_method_url_headers_and_json_body() {
        let parsed = parse_curl(
            "curl -X POST 'https://api.example.com/orders' \
             -H 'Content-Type: application/json' \
             -H 'Authorization: Bearer token' \
             -d '{\"name\": \"cat\"}'",
        )
        .expect("parse");
        assert_eq!(parsed.url, "https://api.example.com/orders");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.headers.len(), 2);
        assert_eq!(parsed.headers[0].key, "Content-Type");
        assert_eq!(parsed.headers[1].value, "Bearer token");
        assert_eq!(parsed.body_kind, BodyKind::Json);
        assert_eq!(parsed.body_text, "{\n  \"name\": \"cat\"\n}");
        assert_eq!(parsed.auth_mode, AuthMode::None);
    }

    #[test]
    fn reads_a_bare_domain_as_http() {
        let parsed = parse_curl("curl example.com/api/items").expect("parse");
        assert_eq!(parsed.url, "http://example.com/api/items");
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.body_kind, BodyKind::None);
    }

    #[test]
    fn joins_repeated_data_flags_and_reads_form_rows() {
        let parsed = parse_curl("curl -d 'name=cat' -d 'age=3' https://example.com/form")
            .expect("parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.body_kind, BodyKind::FormUrlEncoded);
        assert_eq!(
            parsed.body_form,
            vec![KeyValue::new("name", "cat"), KeyValue::new("age", "3")]
        );
    }

    #[test]
    fn reads_basic_digest_and_ntlm_users() {
        let basic = parse_curl("curl -u cat:meow https://example.com").expect("parse");
        assert_eq!(basic.auth_mode, AuthMode::Basic);
        assert_eq!(basic.auth_fields[0].value, "cat");
        assert_eq!(basic.auth_fields[1].value, "meow");

        let digest = parse_curl("curl --digest -u cat https://example.com").expect("parse");
        assert_eq!(digest.auth_mode, AuthMode::Digest);
        assert_eq!(digest.auth_fields[1].value, "");

        let ntlm = parse_curl("curl --ntlm -u cat:meow https://example.com").expect("parse");
        assert_eq!(ntlm.auth_mode, AuthMode::Ntlm);
    }

    #[test]
    fn reads_multipart_form_fields_and_files() {
        let parsed =
            parse_curl("curl -F 'name=cat' -F 'doc=@/tmp/a.pdf' https://example.com/upload")
                .expect("parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.body_kind, BodyKind::MultipartForm);
        assert_eq!(
            parsed.header_value("Content-Type"),
            "multipart/form-data"
        );
        assert_eq!(parsed.body_form[0].key, "name");
        assert_eq!(parsed.body_form[0].value, "cat");
        assert_eq!(parsed.body_form[1].value, "@file(/tmp/a.pdf)");
        assert_eq!(parsed.body_form[1].kind.as_deref(), Some("file"));
    }

    #[test]
    fn reads_a_binary_upload_as_a_file_body() {
        let parsed = parse_curl(
            "curl --data-binary '@/tmp/a.png' -H 'Content-Type: image/png' https://example.com",
        )
        .expect("parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.body_kind, BodyKind::File);
        assert_eq!(
            parsed.body_form[0].value,
            "@file(/tmp/a.png) @contentType(image/png)"
        );
    }

    #[test]
    fn xml_payloads_cookies_and_the_head_flag() {
        let parsed = parse_curl(
            "curl -I -b 'a=1; b=2' https://example.com/x",
        )
        .expect("parse");
        assert_eq!(parsed.method, "HEAD");
        assert_eq!(parsed.header_value("Cookie"), "a=1; b=2");

        let xml = parse_curl(
            "curl -H 'Content-Type: application/xml' -d '<a/>' https://example.com/x",
        )
        .expect("parse");
        assert_eq!(xml.method, "POST");
        assert_eq!(xml.body_kind, BodyKind::Xml);
        assert_eq!(xml.body_text, "<a/>");
    }

    #[test]
    fn the_get_flag_moves_the_data_into_the_query() {
        let parsed = parse_curl("curl -G -d 'q=cats' https://example.com/search").expect("parse");
        assert_eq!(parsed.url, "https://example.com/search?q=cats");
        assert_eq!(parsed.method, "GET");
        assert_eq!(parsed.body_kind, BodyKind::None);
    }

    #[test]
    fn concatenated_and_quoted_forms_parse_the_same() {
        let flat = parse_curl("curl -XPOST https://example.com -d 'a=1'").expect("parse");
        assert_eq!(flat.method, "POST");

        let multiline = parse_curl(
            "curl https://example.com \\\n  -H 'X-Tag: me\\'ow' \\\n  -d 'a=1'",
        )
        .expect("parse");
        assert_eq!(multiline.header_value("X-Tag"), "me'ow");

        let dollar = parse_curl("curl $'https://example.com/na\\u00efve'").expect("parse");
        // The expectation stays escaped, so no editor can mangle the letter.
        assert_eq!(dollar.url, "https://example.com/na\u{ef}ve");
    }

    #[test]
    fn a_command_without_a_url_is_rejected() {
        assert!(parse_curl("").is_none());
        assert!(parse_curl("curl -X POST").is_none());
    }

    #[test]
    fn a_windows_line_continuation_joins_the_tokens() {
        let parsed = parse_curl(
            "curl https://example.com \\\r\n  -X POST \\\r\n  -d 'a=1&b=%202'",
        )
        .expect("parse");
        assert_eq!(parsed.method, "POST");
        assert_eq!(parsed.body_kind, BodyKind::FormUrlEncoded);
        assert_eq!(parsed.body_form[0].key, "a");
        assert_eq!(parsed.body_form[0].value, "1");
        assert_eq!(parsed.body_form[1].value, " 2");
    }

    #[test]
    fn a_url_fragment_joins_with_the_mark_the_url_lacks() {
        let bare = parse_curl("curl https://example.com/search 'q=cats'").expect("parse");
        assert_eq!(bare.url, "https://example.com/search?q=cats");

        let joined =
            parse_curl("curl 'https://example.com/search?lang=en' 'q=cats'").expect("parse");
        assert_eq!(joined.url, "https://example.com/search?lang=en&q=cats");
    }

    #[test]
    fn a_form_plus_sign_stays_a_plus_sign() {
        let parsed = parse_curl("curl -d 'q=a+b' https://example.com").expect("parse");
        assert_eq!(parsed.body_form[0].value, "a+b");
    }

    #[test]
    fn typed_payloads_keep_their_text() {
        let ndjson = parse_curl(
            "curl -H 'Content-Type: application/x-ndjson' -d '{\"a\":1}\n{\"a\":2}' https://example.com",
        )
        .expect("parse");
        assert_eq!(ndjson.body_kind, BodyKind::Text);
        assert_eq!(ndjson.body_text, "{\"a\":1}\n{\"a\":2}");

        let plain = parse_curl(
            "curl -H 'Content-Type: text/plain' -d 'just text' https://example.com",
        )
        .expect("parse");
        assert_eq!(plain.body_kind, BodyKind::Text);
        assert_eq!(plain.body_text, "just text");

        let other = parse_curl(
            "curl -H 'Content-Type: application/custom' -d 'payload' https://example.com",
        )
        .expect("parse");
        assert_eq!(other.body_kind, BodyKind::Text);

        let binary = parse_curl("curl --data-binary 'a=1&b=2' https://example.com").expect("parse");
        assert_eq!(binary.body_kind, BodyKind::FormUrlEncoded);
        assert_eq!(binary.body_form.len(), 1);
        assert_eq!(binary.body_form[0].key, "a=1&b=2");
    }

    #[test]
    fn a_binary_upload_wins_over_a_json_content_type() {
        let parsed = parse_curl(
            "curl --data-binary '@/tmp/a.json' -H 'Content-Type: application/json' https://example.com",
        )
        .expect("parse");
        assert_eq!(parsed.body_kind, BodyKind::File);
        assert_eq!(
            parsed.body_form[0].value,
            "@file(/tmp/a.json) @contentType(application/json)"
        );
    }

    impl CurlRequest {
        fn header_value(&self, name: &str) -> &str {
            self.headers
                .iter()
                .find(|row| row.key.eq_ignore_ascii_case(name))
                .map(|row| row.value.as_str())
                .unwrap_or("")
        }
    }
}
