//! Per-collection cookie jar persisted as `.bruno/cookies.json`.
//!
//! The HTTP client loads the jar before every request and writes it back
//! afterwards, which keeps cookies for the desktop app and the runner alike.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// The cookie file for a collection root.
pub fn path(root: &Path) -> PathBuf {
    root.join(".bruno").join("cookies.json")
}

/// One cookie as shown in the collection settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookieSummary {
    pub domain: String,
    pub name: String,
    pub value: String,
    pub path: String,
}

fn load(root: &Path) -> Option<cookie_store::CookieStore> {
    let file = std::fs::File::open(path(root)).ok()?;
    cookie_store::serde::json::load(std::io::BufReader::new(file)).ok()
}

/// Lists stored cookies, sorted by domain and name.
pub fn list(root: &Path) -> Vec<CookieSummary> {
    let Some(store) = load(root) else {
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
        })
        .collect();
    cookies.sort_by(|left, right| {
        (left.domain.as_str(), left.name.as_str())
            .cmp(&(right.domain.as_str(), right.name.as_str()))
    });
    cookies
}

/// Removes every stored cookie for the collection.
pub fn clear(root: &Path) -> Result<()> {
    let path = path(root);
    if path.exists() {
        std::fs::remove_file(&path)
            .with_context(|| format!("removing cookie jar {}", path.display()))?;
    }
    Ok(())
}
