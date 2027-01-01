//! URL helpers matching the official Bruno semantics: explicit-scheme checks,
//! `encodeUrl`, path-parameter substitution, query-string parsing/building and
//! the `URLSearchParams.set`-style query update used by API key auth.

use crate::model::KeyValue;

/// Whether `url` carries an explicit network scheme (`scheme://`). Following
/// the WHATWG URL Standard, a bare `host:port` is not a scheme: the colon
/// separates host and port.
pub fn has_explicit_scheme(url: &str) -> bool {
    let Some(index) = url.find("://") else {
        return false;
    };
    if index < 1 {
        return false;
    }
    let scheme = &url[..index];
    let mut chars = scheme.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Prepends `http://` when the URL has no explicit scheme, leaving blank URLs
/// and leading `{{var}}` templates alone.
pub fn prepend_default_scheme(url: &str) -> String {
    if url.is_empty() || has_explicit_scheme(url) || url.starts_with("{{") {
        url.to_string()
    } else {
        format!("http://{url}")
    }
}

/// The JS `encodeURIComponent` escape set: `A-Z a-z 0-9 - _ . ! ~ * ' ( )`.
fn is_uri_component_unescaped(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
        || matches!(
            byte,
            b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
        )
}

/// Percent-encodes one UTF-8 string the way JavaScript's `encodeURIComponent`
/// does (uppercase hex).
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for &byte in value.as_bytes() {
        if is_uri_component_unescaped(byte) {
            out.push(byte as char);
        } else {
            out.push('%');
            out.push(hex_digit(byte >> 4));
            out.push(hex_digit(byte & 0x0f));
        }
    }
    out
}

fn hex_digit(value: u8) -> char {
    match value {
        0..=9 => (b'0' + value) as char,
        _ => (b'A' + value - 10) as char,
    }
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Percent-decodes the well-formed escapes of a string. Returns `None` when
/// any `%XX` sequence is malformed or the decoded bytes are not valid UTF-8.
fn strict_percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let high = hex_value(*bytes.get(i + 1)?)?;
            let low = hex_value(*bytes.get(i + 2)?)?;
            out.push((high << 4) | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// The official `safeDecodeURIComponent`: the full URI decode when it
/// succeeds, otherwise each single `%XX` escape decoded when it is a valid
/// one-byte character and kept verbatim otherwise.
pub fn safe_decode_uri_component(value: &str) -> String {
    if let Some(decoded) = strict_percent_decode(value) {
        return decoded;
    }
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if let (Some(high), Some(low)) = (
                bytes.get(i + 1).and_then(|b| hex_value(*b)),
                bytes.get(i + 2).and_then(|b| hex_value(*b)),
            ) {
                let byte = (high << 4) | low;
                if byte < 0x80 {
                    out.push(byte as char);
                } else {
                    out.push_str(&value[i..i + 3]);
                }
                i += 3;
                continue;
            }
        }
        // Copy one UTF-8 character unchanged.
        let Some(ch) = value[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// The official `encodePathSegments`: decode then re-encode every segment so
/// an already-encoded path is not double-encoded.
fn encode_path_segments(path: &str) -> String {
    path.split('/')
        .map(|segment| encode_uri_component(&safe_decode_uri_component(segment)))
        .collect::<Vec<_>>()
        .join("/")
}

fn split_query(url: &str) -> (&str, Option<&str>) {
    match url.find('?') {
        Some(index) => (&url[..index], Some(&url[index + 1..])),
        None => (url, None),
    }
}

/// Splits `originAndPath` into the origin (`scheme://authority`) and the path,
/// mirroring `^([a-z][a-z0-9+.-]*:\/\/[^/?#]*)?(.*)$` from the official
/// implementation (`#` is not a delimiter in the origin).
fn split_origin(url: &str) -> (&str, &str) {
    let Some(scheme_end) = url.find("://") else {
        return ("", url);
    };
    if scheme_end < 1 || !has_explicit_scheme(url) {
        return ("", url);
    }
    let after = scheme_end + 3;
    let end = url[after..]
        .find(['/', '?', '#'])
        .map(|offset| after + offset)
        .unwrap_or(url.len());
    (&url[..end], &url[end..])
}

/// The official `encodeUrl`: percent-encodes path segments and query
/// name/value pairs, preserving the scheme and authority verbatim. `#` is
/// data, not a fragment delimiter.
pub fn encode_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let (origin_and_path, query) = split_query(url);
    let (origin, path) = split_origin(origin_and_path);
    let mut result = String::with_capacity(url.len() + 8);
    result.push_str(origin);
    result.push_str(&encode_path_segments(path));
    if let Some(query) = query {
        let params = parse_query_params(query, false);
        let rebuilt: Vec<String> = params
            .into_iter()
            .filter(|(name, _)| !name.is_empty())
            .map(|(name, value)| match value {
                Some(value) => format!(
                    "{}={}",
                    encode_uri_component(&name),
                    encode_uri_component(&value)
                ),
                None => encode_uri_component(&name),
            })
            .filter(|pair| !pair.is_empty() && !pair.starts_with('='))
            .collect();
        result.push('?');
        result.push_str(&rebuilt.join("&"));
    }
    result
}

/// The official `parseQueryParams`: splits on `&` and the first `=`. With
/// `strip_fragment` a `#` suffix is discarded first; `encodeUrl` passes
/// `false` so `#` is treated as data.
pub fn parse_query_params(query: &str, strip_fragment: bool) -> Vec<(String, Option<String>)> {
    if query.is_empty() {
        return Vec::new();
    }
    let query = if strip_fragment {
        query.split('#').next().unwrap_or(query)
    } else {
        query
    };
    let mut out = Vec::new();
    for pair in query.split('&') {
        let (name, value) = match pair.split_once('=') {
            Some((name, rest)) => (name, Some(rest.to_string())),
            None => (pair, None),
        };
        if name.is_empty() {
            continue;
        }
        out.push((name.to_string(), value));
    }
    out
}

/// The official `buildQueryString` over query rows: enabled rows with a
/// non-blank key, joined with `&`; a row with `encode` set is
/// `encodeURIComponent`-encoded. Values are kept as typed when `encode` is
/// false (the URL-sync reducer's behaviour).
pub fn build_query_string(rows: &[KeyValue], encode: bool) -> String {
    rows.iter()
        .filter(|row| row.enabled && !row.key.trim().is_empty())
        .map(|row| {
            if encode {
                format!(
                    "{}={}",
                    encode_uri_component(&row.key),
                    encode_uri_component(&row.value)
                )
            } else {
                format!("{}={}", row.key, row.value)
            }
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Splits at the first `char`, ignoring occurrences inside `{{ ... }}`
/// templates (the official `splitOnFirst` masks templates first).
pub fn split_on_first_outside_templates<'a>(url: &'a str, delimiter: char) -> (&'a str, &'a str) {
    let bytes = url.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 1 < bytes.len() && bytes[i + 1] == b'{' {
            // Skip the template up to `}}`.
            let mut j = i + 2;
            while j + 1 < bytes.len() && !(bytes[j] == b'}' && bytes[j + 1] == b'}') {
                j += 1;
            }
            i = (j + 2).min(bytes.len());
            continue;
        }
        if bytes[i] == delimiter as u8 {
            return (&url[..i], &url[i + 1..]);
        }
        i += 1;
    }
    (url, "")
}

/// Rebuilds the URL query from the enabled query rows, as the official
/// reducer does after the Params table changes: the part before the first
/// `?` is kept as typed and the query is replaced (or removed when empty).
pub fn url_with_query_rows(url: &str, rows: &[KeyValue]) -> String {
    let (base, _) = split_on_first_outside_templates(url, '?');
    let query = build_query_string(rows, false);
    if query.is_empty() {
        base.to_string()
    } else {
        format!("{base}?{query}")
    }
}

/// The path segments that look like `:name` parameters, in URL order
/// (OData-style `EntitySet(:key)` parameters included), as the official
/// `parsePathParams` finds them.
pub fn parse_path_params(url: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    if url.is_empty() {
        return found;
    }
    let without_query = url.split('?').next().unwrap_or(url);
    let probe = if has_explicit_scheme(without_query) {
        without_query.to_string()
    } else {
        format!("http://{without_query}")
    };
    let path = probe
        .find("://")
        .map(|index| {
            let after = &probe[index + 3..];
            match after.find('/') {
                Some(slash) => &after[slash..],
                None => "/",
            }
        })
        .unwrap_or(probe.as_str());
    for segment in path.split('/') {
        if segment.is_empty() {
            continue;
        }
        if let Some(name) = segment.strip_prefix(':') {
            if !name.is_empty() && !found.iter().any(|existing| existing == name) {
                found.push(name.to_string());
            }
            continue;
        }
        if !is_odata_segment(segment) {
            continue;
        }
        for name in odata_param_names(segment) {
            if !found.iter().any(|existing| existing == &name) {
                found.push(name);
            }
        }
    }
    found
}

/// Reads the path parameters of a URL into rows for the Params table, keeping
/// the values of rows that still exist and adding new placeholder rows.
pub fn sync_path_param_rows(url: &str, existing: &[KeyValue]) -> Vec<KeyValue> {
    let names = parse_path_params(url);
    let mut rows: Vec<KeyValue> = names
        .iter()
        .map(|name| {
            existing
                .iter()
                .find(|row| row.key == *name)
                .cloned()
                .unwrap_or_else(|| KeyValue::new(name.clone(), ""))
        })
        .collect();
    for row in existing {
        if row.key.is_empty() && row.value.is_empty() {
            continue;
        }
        if !row.enabled && !rows.iter().any(|kept| kept.key == row.key) {
            rows.push(row.clone());
        }
    }
    for row in &mut rows {
        row.enabled = true;
    }
    rows
}

fn is_odata_segment(segment: &str) -> bool {
    let Some(open) = segment.find('(') else {
        return false;
    };
    if !segment.ends_with(')') {
        return false;
    }
    let name = &segment[..open];
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
    {
        return false;
    }
    !segment[open + 1..segment.len() - 1].contains(')')
}

fn odata_param_names(segment: &str) -> Vec<String> {
    let bytes = segment.as_bytes();
    let mut names = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b':' {
            let start = i + 1;
            if start < bytes.len() && (bytes[start].is_ascii_alphabetic() || bytes[start] == b'_') {
                let mut end = start + 1;
                while end < bytes.len()
                    && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                {
                    end += 1;
                }
                names.push(segment[start..end].to_string());
                i = end;
                continue;
            }
        }
        i += 1;
    }
    names
}

/// Whether a path-parameter row has a value that can be substituted, as the
/// official `hasResolvablePathParamValue` decides.
fn resolvable_value(row: &KeyValue, vars: &crate::vars::Vars) -> Option<String> {
    if !row.enabled {
        return None;
    }
    let value = crate::vars::interpolate(&row.value, vars);
    if value.trim().is_empty() {
        None
    } else {
        Some(value)
    }
}

/// Substitutes path parameters the official way: only full `:name` path
/// segments (and `:name` inside OData-style parenthesised segments) are
/// replaced, with the raw interpolated value; a scheme-less URL gets the
/// `http://` scheme for parsing, and the query string is kept verbatim.
pub fn substitute_path_params(url: &str, params: &[KeyValue], vars: &crate::vars::Vars) -> String {
    if params.is_empty() {
        return url.to_string();
    }
    let (base, query) = split_query(url);
    let had_http_scheme = base.starts_with("http://") || base.starts_with("https://");
    let probe = if had_http_scheme {
        base.to_string()
    } else {
        format!("http://{base}")
    };
    let Some(scheme_end) = probe.find("://") else {
        return url.to_string();
    };
    let after_scheme = scheme_end + 3;
    let path_start = probe[after_scheme..]
        .find('/')
        .map(|offset| after_scheme + offset);
    let (origin, path) = match path_start {
        Some(index) => (&probe[..index], &probe[index..]),
        None => (probe.as_str(), ""),
    };
    let trailing_slash = path.ends_with('/');
    let mut replaced_segments: Vec<String> = Vec::new();
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        if let Some(name) = segment.strip_prefix(':') {
            let replacement = params
                .iter()
                .find(|row| row.key == name)
                .and_then(|row| resolvable_value(row, vars));
            replaced_segments.push(match replacement {
                Some(value) => value,
                None => segment.to_string(),
            });
            continue;
        }
        if is_odata_segment(segment) {
            let mut result = segment.to_string();
            for name in odata_param_names(segment) {
                let replacement = params
                    .iter()
                    .find(|row| row.key == name)
                    .and_then(|row| resolvable_value(row, vars));
                if let Some(value) = replacement {
                    result = result.replace(&format!(":{name}"), &value);
                }
            }
            replaced_segments.push(result);
            continue;
        }
        replaced_segments.push(segment.to_string());
    }
    let mut out = String::with_capacity(probe.len() + 8);
    out.push_str(origin);
    if !replaced_segments.is_empty() {
        out.push('/');
        out.push_str(&replaced_segments.join("/"));
    }
    if trailing_slash {
        out.push('/');
    }
    if let Some(query) = query {
        out.push('?');
        out.push_str(query);
    }
    out
}

/// `URLSearchParams.set` semantics for a query parameter: replaces the first
/// matching name (in place), drops later duplicates and appends the pair
/// when no name matches.
pub fn url_with_query_param(url: &url::Url, key: &str, value: &str) -> url::Url {
    let mut next = url.clone();
    let pairs: Vec<(String, String)> = next.query_pairs().into_owned().collect();
    let mut replaced = false;
    let mut rebuilt: Vec<(String, String)> = Vec::with_capacity(pairs.len() + 1);
    for (name, existing) in pairs {
        if name == key {
            if !replaced {
                rebuilt.push((name, value.to_string()));
                replaced = true;
            }
        } else {
            rebuilt.push((name, existing));
        }
    }
    if !replaced {
        rebuilt.push((key.to_string(), value.to_string()));
    }
    next.set_query(None);
    {
        let mut query = next.query_pairs_mut();
        for (name, value) in rebuilt {
            query.append_pair(&name, &value);
        }
    }
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_scheme_follows_the_whatwg_rule() {
        assert!(has_explicit_scheme("https://example.com"));
        assert!(has_explicit_scheme("http://localhost:8080/x"));
        assert!(!has_explicit_scheme("localhost:8080"));
        assert!(!has_explicit_scheme("proxy.internal:8080"));
        assert!(!has_explicit_scheme("example.com/api"));
        assert!(!has_explicit_scheme("{{host}}/api"));
        assert_eq!(
            prepend_default_scheme("localhost:6000/x"),
            "http://localhost:6000/x"
        );
        assert_eq!(prepend_default_scheme("{{host}}/x"), "{{host}}/x");
    }

    #[test]
    fn encode_url_matches_the_official_examples() {
        assert_eq!(
            encode_url("https://example.com/a b?q=hello world&x=1"),
            "https://example.com/a%20b?q=hello%20world&x=1"
        );
        // # is data, not a fragment delimiter.
        assert_eq!(
            encode_url("https://example.com/x?token=abc#def"),
            "https://example.com/x?token=abc%23def"
        );
        // Path segments are idempotent: an encoded input is not double-encoded.
        assert_eq!(
            encode_url("https://example.com/a%20b/c\"d"),
            "https://example.com/a%20b/c%22d"
        );
        // Pre-encoded query values are intentionally encoded again.
        assert_eq!(
            encode_url("https://example.com/x?q=%20"),
            "https://example.com/x?q=%2520"
        );
        // Origin (scheme, userinfo, host, port, IPv6) is preserved verbatim.
        assert_eq!(
            encode_url("http://user:p@ss@[::1]:8080/a b"),
            "http://user:p@ss@[::1]:8080/a%20b"
        );
        // Unreserved characters stay unescaped; spaces become %20.
        assert_eq!(
            encode_url("http://h/a-b_c.d!~*'()"),
            "http://h/a-b_c.d!~*'()"
        );
    }

    #[test]
    fn query_parsing_keeps_bare_params_and_equals() {
        let params = parse_query_params("a=1&b&c=x=y", true);
        assert_eq!(
            params,
            vec![
                ("a".to_string(), Some("1".to_string())),
                ("b".to_string(), None),
                ("c".to_string(), Some("x=y".to_string())),
            ]
        );
        assert_eq!(encode_url("http://h/x?b&c=x=y"), "http://h/x?b&c=x%3Dy");
    }

    #[test]
    fn path_params_substitute_only_full_segments_and_odata() {
        let vars = crate::vars::Vars::new();
        let params = vec![
            KeyValue::new("id", "a b"),
            KeyValue::new("key", "v"),
            KeyValue {
                enabled: false,
                ..KeyValue::new("off", "x")
            },
        ];
        assert_eq!(
            substitute_path_params("https://h/users/:id/posts/:id2?x=:id", &params, &vars),
            "https://h/users/a b/posts/:id2?x=:id"
        );
        assert_eq!(
            substitute_path_params("localhost:6000/odata/EntitySet(:key)", &params, &vars),
            "http://localhost:6000/odata/EntitySet(v)"
        );
        assert_eq!(
            parse_path_params("/users/:id/EntitySet(:key)"),
            vec!["id", "key"]
        );
    }

    #[test]
    fn query_rows_rebuild_the_url_query() {
        let rows = vec![
            KeyValue::new("q", "hello world"),
            KeyValue {
                enabled: false,
                ..KeyValue::new("debug", "1")
            },
        ];
        assert_eq!(
            url_with_query_rows("https://h/x?old=1", &rows),
            "https://h/x?q=hello world"
        );
        assert_eq!(url_with_query_rows("https://h/x?old=1", &[]), "https://h/x");
        assert_eq!(
            split_on_first_outside_templates("https://h/x?p={{?prompt}}&a=1", '?'),
            ("https://h/x", "p={{?prompt}}&a=1")
        );
    }

    #[test]
    fn query_param_set_replaces_or_appends() {
        let url = url::Url::parse("https://h/x?a=1&b=2&a=3").unwrap();
        let updated = url_with_query_param(&url, "a", "9");
        assert_eq!(updated.as_str(), "https://h/x?a=9&b=2");
        let appended = url_with_query_param(&url, "c", "4");
        assert_eq!(appended.as_str(), "https://h/x?a=1&b=2&a=3&c=4");
    }
}
