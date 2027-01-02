//! Per-collection cookie jar persisted as `.bruno/cookies.json`.
//!
//! The HTTP client loads the jar before every request and writes it back
//! afterwards, which keeps cookies for the desktop app and the runner alike.
//! The cookie manager and `bru.cookies` scripts read and edit the same file.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};

/// The cookie file for a collection root.
pub fn path(root: &Path) -> PathBuf {
    root.join(".bruno").join("cookies.json")
}

/// One stored cookie as shown in the cookie manager and exposed to scripts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieSummary {
    #[serde(rename = "key")]
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub secure: bool,
    #[serde(default, rename = "httpOnly")]
    pub http_only: bool,
    /// Unix seconds; `None` for a session cookie.
    #[serde(default)]
    pub expires: Option<i64>,
    #[serde(default, rename = "hostOnly")]
    pub host_only: bool,
    #[serde(default, rename = "sameSite")]
    pub same_site: Option<String>,
}

/// A cookie to store, as passed to [`upsert`] or written by a script.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieInput {
    #[serde(rename = "key", default)]
    pub name: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub secure: Option<bool>,
    #[serde(rename = "httpOnly", default)]
    pub http_only: Option<bool>,
    /// Expiry as Unix seconds.
    #[serde(default)]
    pub expires: Option<i64>,
    #[serde(rename = "maxAge", default)]
    pub max_age: Option<i64>,
    #[serde(rename = "sameSite", default)]
    pub same_site: Option<String>,
    /// Store without a `Domain` attribute, so only the exact host matches.
    #[serde(rename = "hostOnly", default)]
    pub host_only: Option<bool>,
}

/// One cookie-jar edit produced by a script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum CookieChange {
    Set {
        url: String,
        cookie: CookieInput,
    },
    Remove {
        domain: String,
        path: String,
        name: String,
    },
    ClearAll,
}

fn load_store(root: &Path) -> Option<cookie_store::CookieStore> {
    let file = std::fs::File::open(path(root)).ok()?;
    cookie_store::serde::json::load(std::io::BufReader::new(file)).ok()
}

fn save_store(root: &Path, store: &cookie_store::CookieStore) -> Result<()> {
    let path = path(root);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating cookie folder {}", parent.display()))?;
    }
    let mut bytes = Vec::new();
    cookie_store::serde::json::save_incl_expired_and_nonpersistent(store, &mut bytes)
        .map_err(|error| anyhow!("serializing cookies: {error}"))?;
    crate::fsutil::write_atomic(&path, bytes)
        .with_context(|| format!("writing cookie jar {}", path.display()))?;
    crate::http::reload_cookie_jars(&path);
    Ok(())
}

/// Lists stored cookies, sorted by domain, path and name.
pub fn list(root: &Path) -> Vec<CookieSummary> {
    let Some(store) = load_store(root) else {
        return Vec::new();
    };
    let mut cookies: Vec<CookieSummary> = store
        .iter_any()
        .map(|cookie| CookieSummary {
            domain: cookie
                .domain
                .as_cow()
                .map(|domain| domain.into_owned())
                .unwrap_or_default(),
            name: cookie.name().to_string(),
            value: cookie.value().to_string(),
            path: cookie.path.to_string(),
            secure: cookie.secure().unwrap_or(false),
            http_only: cookie.http_only().unwrap_or(false),
            // `RawCookie::expires_datetime` only knows the `Expires`
            // attribute, while `cookie_store` also records the absolute time
            // a `Max-Age` cookie expires at. Read the store's own expiry so
            // both forms report the same Unix timestamp.
            expires: match &cookie.expires {
                cookie_store::CookieExpiration::AtUtc(datetime) => Some(datetime.unix_timestamp()),
                cookie_store::CookieExpiration::SessionEnd => None,
            },
            host_only: matches!(cookie.domain, cookie_store::CookieDomain::HostOnly(_)),
            same_site: cookie.same_site().map(|site| site.to_string()),
        })
        .collect();
    cookies.sort_by(|left, right| {
        (left.domain.as_str(), left.path.as_str(), left.name.as_str()).cmp(&(
            right.domain.as_str(),
            right.path.as_str(),
            right.name.as_str(),
        ))
    });
    cookies
}

fn parse_url(raw: &str) -> Result<url::Url> {
    let trimmed = raw.trim();
    url::Url::parse(trimmed)
        .or_else(|_| url::Url::parse(&format!("https://{trimmed}")))
        .with_context(|| format!("invalid cookie URL {raw:?}"))
}

fn insert_input(
    store: &mut cookie_store::CookieStore,
    url: &str,
    input: &CookieInput,
) -> Result<()> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(anyhow!("cookie name is required"));
    }
    let url = parse_url(url)?;
    let mut raw = format!("{name}={}", input.value);
    let path = input
        .path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
        .unwrap_or("/");
    raw.push_str(&format!("; Path={path}"));
    // `__Host-` cookies must stay host-only, and a host-only input must not
    // carry a Domain attribute at all; `Cookie::parse` then derives the
    // request host itself.
    let host_only = input.host_only.unwrap_or(false) || name.starts_with("__Host-");
    if !host_only {
        if let Some(domain) = input
            .domain
            .as_deref()
            .map(str::trim)
            .filter(|domain| !domain.is_empty())
        {
            raw.push_str(&format!("; Domain={domain}"));
        }
    }
    if input.secure.unwrap_or(false) {
        raw.push_str("; Secure");
    }
    if input.http_only.unwrap_or(false) {
        raw.push_str("; HttpOnly");
    }
    if let Some(max_age) = input.max_age {
        // Zero or negative Max-Age expires the cookie immediately; parsing it
        // keeps that meaning instead of silently falling back to a session
        // cookie.
        raw.push_str(&format!("; Max-Age={max_age}"));
    } else if let Some(expires) = input.expires {
        if let Some(datetime) = chrono::DateTime::from_timestamp(expires, 0) {
            raw.push_str(&format!(
                "; Expires={}",
                datetime.format("%a, %d %b %Y %H:%M:%S GMT")
            ));
        }
    }
    if let Some(same_site) = input.same_site.as_deref() {
        match same_site.trim().to_ascii_lowercase().as_str() {
            "strict" => raw.push_str("; SameSite=Strict"),
            "lax" => raw.push_str("; SameSite=Lax"),
            "none" => raw.push_str("; SameSite=None"),
            _ => {}
        }
    }
    let cookie = cookie_store::Cookie::parse(raw, &url)
        .map_err(|error| anyhow!("invalid cookie {name:?}: {error}"))?;
    if cookie.is_expired() {
        // An already expired cookie deletes the matching stored cookie (or is
        // simply not stored when there is none).
        if let Some(domain) = cookie.domain.as_cow() {
            store.remove(domain.as_ref(), cookie.path.as_ref(), cookie.name());
        }
        return Ok(());
    }
    store
        .insert(cookie.into_owned(), &url)
        .map_err(|error| anyhow!("storing cookie {name:?}: {error}"))?;
    Ok(())
}

/// Adds or replaces a cookie for `url`, creating the jar when needed.
pub fn upsert(root: &Path, url: &str, input: &CookieInput) -> Result<()> {
    let mut store = load_store(root).unwrap_or_default();
    insert_input(&mut store, url, input)?;
    save_store(root, &store)
}

/// Removes one cookie by its exact identity. Returns whether it existed.
pub fn remove(root: &Path, domain: &str, path: &str, name: &str) -> Result<bool> {
    let Some(mut store) = load_store(root) else {
        return Ok(false);
    };
    let removed = store.remove(domain, path, name).is_some();
    if removed {
        save_store(root, &store)?;
    }
    Ok(removed)
}

/// Removes every cookie belonging to `domain`.
pub fn clear_domain(root: &Path, domain: &str) -> Result<usize> {
    let Some(mut store) = load_store(root) else {
        return Ok(0);
    };
    let doomed: Vec<(String, String, String)> = store
        .iter_any()
        .filter(|cookie| {
            cookie
                .domain
                .as_cow()
                .is_some_and(|value| value.eq_ignore_ascii_case(domain))
        })
        .map(|cookie| {
            (
                cookie
                    .domain
                    .as_cow()
                    .map(|value| value.into_owned())
                    .unwrap_or_default(),
                cookie.path.to_string(),
                cookie.name().to_string(),
            )
        })
        .collect();
    let count = doomed.len();
    for (domain, path, name) in doomed {
        store.remove(&domain, &path, &name);
    }
    if count > 0 {
        save_store(root, &store)?;
    }
    Ok(count)
}

/// Removes every stored cookie for the collection.
pub fn clear(root: &Path) -> Result<()> {
    let path = path(root);
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("removing cookie jar {}", path.display()))?;
    }
    crate::http::reload_cookie_jars(&path);
    Ok(())
}

/// Applies the edits a script made through `bru.cookies`.
///
/// Every valid edit is kept even when another one fails; the errors are
/// returned together after the store is saved.
pub fn apply_changes(root: &Path, changes: &[CookieChange]) -> Result<()> {
    if changes.is_empty() {
        return Ok(());
    }
    let mut store = load_store(root).unwrap_or_default();
    let mut changed = false;
    let mut errors = Vec::new();
    for change in changes {
        match change {
            CookieChange::Set { url, cookie } => match insert_input(&mut store, url, cookie) {
                Ok(()) => changed = true,
                Err(error) => errors.push(error.to_string()),
            },
            CookieChange::Remove { domain, path, name } => {
                changed |= store.remove(domain, path, name).is_some();
            }
            CookieChange::ClearAll => {
                store = cookie_store::CookieStore::default();
                changed = true;
            }
        }
    }
    if changed {
        save_store(root, &store)?;
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(anyhow!(errors.join("; ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("apicat-cookies-{name}-{}", std::process::id()))
    }

    #[test]
    fn upsert_lists_and_removes_cookies() {
        let root = temp_root("crud");
        let _ = std::fs::remove_dir_all(&root);
        let input = CookieInput {
            name: "sid".to_string(),
            value: "abc".to_string(),
            domain: Some("example.test".to_string()),
            path: Some("/".to_string()),
            secure: Some(true),
            http_only: Some(true),
            ..CookieInput::default()
        };
        upsert(&root, "https://example.test/login", &input).expect("upsert");
        let cookies = list(&root);
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].name, "sid");
        assert_eq!(cookies[0].value, "abc");
        assert_eq!(cookies[0].domain, "example.test");
        assert_eq!(cookies[0].path, "/");
        assert!(cookies[0].secure);
        assert!(cookies[0].http_only);

        let replaced = CookieInput {
            value: "xyz".to_string(),
            ..input
        };
        upsert(&root, "https://example.test/login", &replaced).expect("replace");
        assert_eq!(list(&root)[0].value, "xyz");

        assert!(remove(&root, "example.test", "/", "sid").expect("remove"));
        assert!(list(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_changes_sets_deletes_and_clears() {
        let root = temp_root("changes");
        let _ = std::fs::remove_dir_all(&root);
        let changes = vec![
            CookieChange::Set {
                url: "http://api.test/v1".to_string(),
                cookie: CookieInput {
                    name: "token".to_string(),
                    value: "t1".to_string(),
                    ..CookieInput::default()
                },
            },
            CookieChange::Set {
                url: "http://api.test/v1".to_string(),
                cookie: CookieInput {
                    name: "second".to_string(),
                    value: "2".to_string(),
                    ..CookieInput::default()
                },
            },
        ];
        apply_changes(&root, &changes).expect("apply");
        let cookies = list(&root);
        assert_eq!(cookies.len(), 2);
        apply_changes(
            &root,
            &[CookieChange::Remove {
                domain: "api.test".to_string(),
                path: "/".to_string(),
                name: "token".to_string(),
            }],
        )
        .expect("remove");
        assert_eq!(list(&root).len(), 1);
        apply_changes(&root, &[CookieChange::ClearAll]).expect("clear");
        assert!(list(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn negative_max_age_removes_an_existing_cookie() {
        let root = temp_root("expire");
        let _ = std::fs::remove_dir_all(&root);
        let input = CookieInput {
            name: "sid".to_string(),
            value: "1".to_string(),
            ..CookieInput::default()
        };
        upsert(&root, "https://example.test/", &input).expect("upsert");
        assert_eq!(list(&root).len(), 1);
        upsert(
            &root,
            "https://example.test/",
            &CookieInput {
                max_age: Some(-1),
                ..input
            },
        )
        .expect("expire");
        assert!(list(&root).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keeps_host_only_expiry_and_same_site() {
        let root = temp_root("attrs");
        let _ = std::fs::remove_dir_all(&root);
        upsert(
            &root,
            "https://example.test/login",
            &CookieInput {
                name: "sid".to_string(),
                value: "abc".to_string(),
                host_only: Some(true),
                path: Some("/".to_string()),
                expires: Some(1_900_000_000),
                same_site: Some("Strict".to_string()),
                ..CookieInput::default()
            },
        )
        .expect("upsert");
        let cookies = list(&root);
        assert_eq!(cookies.len(), 1);
        assert!(cookies[0].host_only);
        assert_eq!(cookies[0].domain, "example.test");
        assert_eq!(cookies[0].expires, Some(1_900_000_000));
        assert_eq!(cookies[0].same_site.as_deref(), Some("Strict"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn max_age_expiry_is_reported_as_a_timestamp() {
        let root = temp_root("max-age");
        let _ = std::fs::remove_dir_all(&root);
        upsert(
            &root,
            "https://example.test/",
            &CookieInput {
                name: "sid".to_string(),
                value: "1".to_string(),
                max_age: Some(3600),
                ..CookieInput::default()
            },
        )
        .expect("upsert");
        let expires = list(&root)[0].expires.expect("persistent cookie");
        let now = chrono::Utc::now().timestamp();
        assert!((expires - (now + 3600)).abs() <= 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn host_prefixed_cookie_is_stored_host_only() {
        let root = temp_root("host-prefix");
        let _ = std::fs::remove_dir_all(&root);
        upsert(
            &root,
            "https://example.test/",
            &CookieInput {
                name: "__Host-SESSION".to_string(),
                value: "1".to_string(),
                domain: Some("example.test".to_string()),
                secure: Some(true),
                path: Some("/".to_string()),
                ..CookieInput::default()
            },
        )
        .expect("upsert");
        let cookies = list(&root);
        assert_eq!(cookies.len(), 1);
        assert!(cookies[0].host_only);
        assert_eq!(cookies[0].domain, "example.test");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_changes_keeps_valid_edits_when_another_fails() {
        let root = temp_root("partial");
        let _ = std::fs::remove_dir_all(&root);
        let error = apply_changes(
            &root,
            &[
                CookieChange::Set {
                    url: "https://example.test/".to_string(),
                    cookie: CookieInput {
                        name: String::new(),
                        value: "bad".to_string(),
                        ..CookieInput::default()
                    },
                },
                CookieChange::Set {
                    url: "https://example.test/".to_string(),
                    cookie: CookieInput {
                        name: "ok".to_string(),
                        value: "1".to_string(),
                        ..CookieInput::default()
                    },
                },
            ],
        )
        .expect_err("the invalid cookie reports an error");
        assert!(error.to_string().contains("cookie name is required"));
        let cookies = list(&root);
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].name, "ok");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_domain_only_touches_that_domain() {
        let root = temp_root("domain");
        let _ = std::fs::remove_dir_all(&root);
        for domain in ["a.test", "b.test"] {
            upsert(
                &root,
                &format!("https://{domain}/"),
                &CookieInput {
                    name: "k".to_string(),
                    value: domain.to_string(),
                    ..CookieInput::default()
                },
            )
            .expect("upsert");
        }
        assert_eq!(clear_domain(&root, "a.test").expect("clear domain"), 1);
        let cookies = list(&root);
        assert_eq!(cookies.len(), 1);
        assert_eq!(cookies[0].domain, "b.test");
        let _ = std::fs::remove_dir_all(&root);
    }
}
