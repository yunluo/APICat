//! Cross-request content search over an opened collection.
//!
//! Mirrors the official global search: every term of the query must match
//! somewhere in a request (AND semantics), across the name, URL, query
//! parameters, headers, body, GraphQL variables and docs.

use std::path::{Path, PathBuf};

use crate::collection::all_requests;
use crate::model::{Collection, KeyValue, Request};

/// Where a match was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchField {
    Name,
    Url,
    Query,
    Header,
    Body,
    Vars,
    Docs,
}

impl SearchField {
    /// The i18n key shown next to a result.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Url => "url",
            Self::Query => "query",
            Self::Header => "header",
            Self::Body => "body",
            Self::Vars => "vars",
            Self::Docs => "docs",
        }
    }
}

/// One matching request.
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub path: PathBuf,
    pub name: String,
    pub method: String,
    pub field: SearchField,
    /// The matching line, trimmed and capped.
    pub snippet: String,
}

/// Result cap so a huge collection cannot flood the UI.
const MAX_HITS: usize = 100;

/// All requests whose name, URL, query parameters, headers, body, GraphQL
/// variables or docs contain every term of `query` (case-insensitive).
pub fn search(collection: &Collection, query: &str) -> Vec<SearchHit> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|term| !term.is_empty())
        .collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for item in all_requests(collection) {
        let Some(request) = &item.request else {
            continue;
        };
        search_request(&item.path, request, &terms, &mut hits);
        if hits.len() >= MAX_HITS {
            break;
        }
    }
    hits
}

fn search_request(path: &Path, request: &Request, terms: &[String], hits: &mut Vec<SearchHit>) {
    let mut check = |field: SearchField, text: &str| {
        if hits.len() >= MAX_HITS {
            return;
        }
        let lower = text.to_lowercase();
        if terms.iter().all(|term| lower.contains(term)) {
            hits.push(SearchHit {
                path: path.to_path_buf(),
                name: request.name.clone(),
                method: request.method.clone(),
                field,
                snippet: snippet_for(text, terms),
            });
        }
    };
    check(SearchField::Name, &request.name);
    check(SearchField::Url, &request.url);
    check(SearchField::Query, &entries_text(&request.query));
    check(SearchField::Header, &entries_text(&request.headers));
    check(SearchField::Body, &request.body_text);
    check(SearchField::Vars, &request.graphql_vars);
    check(SearchField::Docs, &request.docs);
}

fn entries_text(entries: &[KeyValue]) -> String {
    entries
        .iter()
        .map(|entry| format!("{}: {}", entry.key, entry.value))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The first line containing any term, trimmed and capped at 160 chars.
fn snippet_for(text: &str, terms: &[String]) -> String {
    for line in text.lines() {
        let lower = line.to_lowercase();
        if terms.iter().any(|term| lower.contains(term)) {
            return cap(line.trim());
        }
    }
    cap(text.trim())
}

fn cap(text: &str) -> String {
    let text = text.trim();
    let mut out: String = text.chars().take(160).collect();
    if text.chars().count() > 160 {
        out.push('…');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_long_lines() {
        let long = "x".repeat(300);
        assert_eq!(cap(&long).chars().count(), 161);
        assert!(cap(&long).ends_with('…'));
        assert_eq!(cap("  trimmed  "), "trimmed");
    }

    #[test]
    fn snippets_pick_the_matching_line() {
        let text = "first line\nthe webhook payload here\nlast line";
        assert_eq!(
            snippet_for(text, &["webhook".to_string()]),
            "the webhook payload here"
        );
    }
}
