//! Kept responses of a request and the line diff between two of them.
//!
//! Official Bruno keeps no response history, so this is an APICat extension.
//! The desktop app stores the newest responses per request under
//! `.bruno/response-history.json` inside the collection, next to the cookie
//! jar, so a collection always carries its own records. Records are capped per
//! request and in total, and a body is cut at a size limit: the file is a
//! convenience, not a second copy of every response.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::runner::RequestRun;

/// How many responses one request keeps.
pub const MAX_RECORDS_PER_REQUEST: usize = 20;
/// How many responses the whole collection file keeps.
pub const MAX_RECORDS: usize = 120;
/// The largest body a record stores; a bigger body is cut and marked.
pub const MAX_BODY_BYTES: usize = 128 * 1024;
/// The total body budget of the file, so many large records cannot grow it
/// without bound; the oldest records are dropped past it.
const MAX_TOTAL_BODY_BYTES: usize = 8 * 1024 * 1024;

/// The history file for a collection root.
pub fn path(root: &Path) -> PathBuf {
    root.join(".bruno").join("response-history.json")
}

/// The key a record is stored and looked up with: the request file relative to
/// the collection root, always with `/` separators so the file reads the same
/// on every platform.
pub fn request_key(root: &Path, path: &Path) -> String {
    crate::fsutil::relative_path(root, path).replace('\\', "/")
}

/// One kept response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResponseRecord {
    pub id: String,
    /// [`request_key`] of the request the response belongs to.
    pub request_path: String,
    pub sent_at: DateTime<Utc>,
    #[serde(default)]
    pub environment: Option<String>,
    pub method: String,
    pub url: String,
    pub status: Option<u16>,
    #[serde(default)]
    pub status_text: String,
    pub duration_ms: u128,
    pub response_size: usize,
    /// The response body as text, cut at [`MAX_BODY_BYTES`].
    #[serde(default)]
    pub body: String,
    /// Whether `body` is only the beginning of the whole response.
    #[serde(default)]
    pub truncated: bool,
}

impl ResponseRecord {
    /// The record for a finished run, or `None` when it produced no response.
    pub fn from_run(
        request_path: &str,
        environment: Option<&str>,
        run: &RequestRun,
    ) -> Option<Self> {
        let response = run.response.as_ref()?;
        let (body, truncated) = cut_body(&response.text);
        Some(Self {
            id: uuid::Uuid::new_v4().to_string(),
            request_path: request_path.to_string(),
            sent_at: Utc::now(),
            environment: environment.map(str::to_string),
            method: run.method.clone(),
            url: run.url.clone(),
            status: run.status,
            status_text: run.status_text.clone(),
            duration_ms: run.duration_ms,
            response_size: run.response_size,
            body,
            truncated,
        })
    }
}

/// Cuts a body at [`MAX_BODY_BYTES`] on a character boundary.
fn cut_body(text: &str) -> (String, bool) {
    if text.len() <= MAX_BODY_BYTES {
        return (text.to_string(), false);
    }
    let mut end = MAX_BODY_BYTES;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_string(), true)
}

/// The kept responses of one collection, newest first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ResponseHistory {
    #[serde(default)]
    pub entries: Vec<ResponseRecord>,
}

impl ResponseHistory {
    pub fn load(root: &Path) -> Self {
        Self::load_from(&path(root)).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        let path = path(root);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating history folder {}", parent.display()))?;
        }
        let bytes = serde_json::to_vec(self).context("serializing response history")?;
        crate::fsutil::write_atomic(&path, bytes)
            .with_context(|| format!("writing response history {}", path.display()))
    }

    /// Adds a record as the newest one and trims the file back to its caps.
    pub fn append(&mut self, record: ResponseRecord) {
        self.entries.insert(0, record);
        self.trim();
    }

    /// The records of one request, newest first.
    pub fn for_request<'a>(
        &'a self,
        request_path: &'a str,
    ) -> impl Iterator<Item = &'a ResponseRecord> + 'a {
        self.entries
            .iter()
            .filter(move |entry| entry.request_path == request_path)
    }

    pub fn request_count(&self, request_path: &str) -> usize {
        self.for_request(request_path).count()
    }

    /// Drops every record of one request.
    pub fn clear_request(&mut self, request_path: &str) {
        self.entries
            .retain(|entry| entry.request_path != request_path);
    }

    fn trim(&mut self) {
        // The per-request cap first, walking newest to oldest.
        let mut counts: Vec<(String, usize)> = Vec::new();
        let mut kept: Vec<ResponseRecord> = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            let index = match counts
                .iter()
                .position(|(path, _)| path == &entry.request_path)
            {
                Some(index) => index,
                None => {
                    counts.push((entry.request_path.clone(), 0));
                    counts.len() - 1
                }
            };
            if counts[index].1 < MAX_RECORDS_PER_REQUEST {
                counts[index].1 += 1;
                kept.push(entry);
            }
        }
        self.entries = kept;
        self.entries.truncate(MAX_RECORDS);
        // Then the total body budget, again dropping from the oldest end.
        let mut total = 0usize;
        let mut kept: Vec<ResponseRecord> = Vec::with_capacity(self.entries.len());
        for entry in self.entries.drain(..) {
            total += entry.body.len();
            if total <= MAX_TOTAL_BODY_BYTES {
                kept.push(entry);
            }
        }
        self.entries = kept;
    }
}

/// How one diff line relates to the two bodies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    Equal,
    Delete,
    Insert,
}

/// One line of a body diff with its 1-based line numbers on each side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    /// The line's number in the older body; `None` for an inserted line.
    pub old_line: Option<usize>,
    /// The line's number in the newer body; `None` for a deleted line.
    pub new_line: Option<usize>,
    pub text: String,
}

/// A run of changed lines with a few unchanged lines of context around it,
/// like the hunks of a unified diff.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiffHunk {
    pub old_start: usize,
    pub new_start: usize,
    pub lines: Vec<DiffLine>,
}

impl DiffHunk {
    pub fn old_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.old_line.is_some())
            .count()
    }

    pub fn new_count(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.new_line.is_some())
            .count()
    }
}

/// The hunks between two bodies and how many lines each side gained or lost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BodyDiff {
    pub hunks: Vec<DiffHunk>,
    /// Lines only the newer body has.
    pub added: usize,
    /// Lines only the older body has.
    pub removed: usize,
}

/// Lines of context kept around a change, as a unified diff uses.
const CONTEXT_LINES: usize = 3;
/// The largest line-pair table the diff builds; a bigger change falls back to
/// "everything replaced", which stays responsive on huge bodies.
const MAX_DIFF_CELLS: usize = 2_000_000;

/// Diffs two bodies line by line, ignoring the difference between `\n` and
/// `\r\n` line endings.
pub fn diff(old: &str, new: &str) -> BodyDiff {
    let old_lines = split_lines(old);
    let new_lines = split_lines(new);
    // Unchanged head and tail are matched directly, which keeps the edit table
    // small for the usual case of one changed value in a long pretty body.
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let mut lines: Vec<DiffLine> = Vec::with_capacity(old_lines.len().max(new_lines.len()));
    for index in 0..prefix {
        lines.push(equal_line(index, index, old_lines[index]));
    }
    lines.extend(diff_middle(
        &old_lines[prefix..old_lines.len() - suffix],
        &new_lines[prefix..new_lines.len() - suffix],
        prefix,
    ));
    for offset in 0..suffix {
        let old_index = old_lines.len() - suffix + offset;
        let new_index = new_lines.len() - suffix + offset;
        lines.push(equal_line(old_index, new_index, old_lines[old_index]));
    }
    BodyDiff {
        added: lines
            .iter()
            .filter(|line| line.kind == DiffKind::Insert)
            .count(),
        removed: lines
            .iter()
            .filter(|line| line.kind == DiffKind::Delete)
            .count(),
        hunks: hunks(&lines),
    }
}

fn split_lines(text: &str) -> Vec<&str> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut lines: Vec<&str> = text
        .split('\n')
        .map(|line| line.trim_end_matches('\r'))
        .collect();
    // A body ending in a newline does not have an extra empty last line.
    if lines.last() == Some(&"") {
        lines.pop();
    }
    lines
}

fn equal_line(old_index: usize, new_index: usize, text: &str) -> DiffLine {
    DiffLine {
        kind: DiffKind::Equal,
        old_line: Some(old_index + 1),
        new_line: Some(new_index + 1),
        text: text.to_string(),
    }
}

/// The changed middle of two bodies. `offset` is the number of unchanged
/// lines before it, so the line numbers stay absolute.
fn diff_middle(old: &[&str], new: &[&str], offset: usize) -> Vec<DiffLine> {
    if old.is_empty() || new.is_empty() || old.len().saturating_mul(new.len()) > MAX_DIFF_CELLS {
        let mut lines = Vec::with_capacity(old.len() + new.len());
        for (index, text) in old.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffKind::Delete,
                old_line: Some(offset + index + 1),
                new_line: None,
                text: (*text).to_string(),
            });
        }
        for (index, text) in new.iter().enumerate() {
            lines.push(DiffLine {
                kind: DiffKind::Insert,
                old_line: None,
                new_line: Some(offset + index + 1),
                text: (*text).to_string(),
            });
        }
        return lines;
    }
    // Longest-common-subsequence table over the middle, walked from the end so
    // a line's successors are known when it is decided.
    let width = new.len() + 1;
    let mut table = vec![0u32; (old.len() + 1) * width];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            table[i * width + j] = if old[i] == new[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let mut lines = Vec::with_capacity(old.len().max(new.len()));
    let (mut i, mut j) = (0usize, 0usize);
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            lines.push(equal_line(offset + i, offset + j, old[i]));
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            lines.push(DiffLine {
                kind: DiffKind::Delete,
                old_line: Some(offset + i + 1),
                new_line: None,
                text: old[i].to_string(),
            });
            i += 1;
        } else {
            lines.push(DiffLine {
                kind: DiffKind::Insert,
                old_line: None,
                new_line: Some(offset + j + 1),
                text: new[j].to_string(),
            });
            j += 1;
        }
    }
    while i < old.len() {
        lines.push(DiffLine {
            kind: DiffKind::Delete,
            old_line: Some(offset + i + 1),
            new_line: None,
            text: old[i].to_string(),
        });
        i += 1;
    }
    while j < new.len() {
        lines.push(DiffLine {
            kind: DiffKind::Insert,
            old_line: None,
            new_line: Some(offset + j + 1),
            text: new[j].to_string(),
        });
        j += 1;
    }
    lines
}

/// Groups the changed lines into hunks with context, merging changes that are
/// close enough that their context would overlap.
fn hunks(lines: &[DiffLine]) -> Vec<DiffHunk> {
    let changed: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.kind != DiffKind::Equal)
        .map(|(index, _)| index)
        .collect();
    let mut groups: Vec<(usize, usize)> = Vec::new();
    for index in changed {
        match groups.last_mut() {
            Some((_, last)) if index - *last <= 2 * CONTEXT_LINES + 1 => *last = index,
            _ => groups.push((index, index)),
        }
    }
    groups
        .into_iter()
        .map(|(first, last)| {
            let start = first.saturating_sub(CONTEXT_LINES);
            let stop = (last + CONTEXT_LINES + 1).min(lines.len());
            let slice = &lines[start..stop];
            let old_start = slice
                .iter()
                .find_map(|line| line.old_line)
                .unwrap_or_else(|| {
                    1 + lines[..start]
                        .iter()
                        .filter(|line| line.old_line.is_some())
                        .count()
                });
            let new_start = slice
                .iter()
                .find_map(|line| line.new_line)
                .unwrap_or_else(|| {
                    1 + lines[..start]
                        .iter()
                        .filter(|line| line.new_line.is_some())
                        .count()
                });
            DiffHunk {
                old_start,
                new_start,
                lines: slice.to_vec(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "apicat-response-history-{name}-{}",
            std::process::id()
        ))
    }

    fn record(request_path: &str, body: &str) -> ResponseRecord {
        ResponseRecord {
            id: uuid::Uuid::new_v4().to_string(),
            request_path: request_path.to_string(),
            sent_at: Utc::now(),
            environment: None,
            method: "GET".to_string(),
            url: "https://example.test/".to_string(),
            status: Some(200),
            status_text: "OK".to_string(),
            duration_ms: 5,
            response_size: body.len(),
            body: body.to_string(),
            truncated: false,
        }
    }

    #[test]
    fn append_keeps_newest_first_and_evicts_per_request() {
        let mut history = ResponseHistory::default();
        for index in 0..(MAX_RECORDS_PER_REQUEST + 3) {
            history.append(record("a.bru", &format!("body {index}")));
        }
        history.append(record("b.bru", "other"));
        assert_eq!(history.request_count("a.bru"), MAX_RECORDS_PER_REQUEST);
        assert_eq!(history.request_count("b.bru"), 1);
        // The newest of the request's records comes first.
        let newest = history.for_request("a.bru").next().expect("a record");
        assert_eq!(newest.body, format!("body {}", MAX_RECORDS_PER_REQUEST + 2));
        let oldest = history.for_request("a.bru").last().expect("a record");
        assert_eq!(oldest.body, "body 3");
    }

    #[test]
    fn append_trims_the_whole_file() {
        let mut history = ResponseHistory::default();
        for index in 0..(MAX_RECORDS + 20) {
            history.append(record(&format!("{index}.bru"), "x"));
        }
        assert_eq!(history.entries.len(), MAX_RECORDS);
    }

    #[test]
    fn save_and_load_round_trip() {
        let root = temp_root("round-trip");
        let _ = std::fs::remove_dir_all(&root);
        let mut history = ResponseHistory::default();
        let mut first = record("a.bru", "{\n  \"a\": 1\n}\n");
        first.environment = Some("dev".to_string());
        history.append(first);
        history.append(record("b.bru", "plain"));
        history.save(&root).expect("save");
        assert!(path(&root).is_file());
        let loaded = ResponseHistory::load(&root);
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].request_path, "b.bru");
        assert_eq!(
            loaded.for_request("a.bru").next().map(|r| r.body.as_str()),
            Some("{\n  \"a\": 1\n}\n")
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_file_loads_empty_and_a_broken_one_falls_back() {
        let root = temp_root("broken");
        let _ = std::fs::remove_dir_all(&root);
        assert!(ResponseHistory::load(&root).entries.is_empty());
        std::fs::create_dir_all(root.join(".bruno")).expect("dir");
        std::fs::write(path(&root), "{not json").expect("write");
        assert!(ResponseHistory::load(&root).entries.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn clear_request_keeps_the_other_requests() {
        let mut history = ResponseHistory::default();
        history.append(record("a.bru", "a"));
        history.append(record("b.bru", "b"));
        history.clear_request("a.bru");
        assert_eq!(history.request_count("a.bru"), 0);
        assert_eq!(history.request_count("b.bru"), 1);
    }

    #[test]
    fn bodies_are_cut_on_a_character_boundary() {
        let mut text = "a".repeat(MAX_BODY_BYTES - 1);
        text.push('数');
        let (body, truncated) = cut_body(&text);
        assert!(truncated);
        assert!(body.len() <= MAX_BODY_BYTES);
        assert!(body.is_char_boundary(body.len()));
        let (small, truncated) = cut_body("ok");
        assert!(!truncated);
        assert_eq!(small, "ok");
    }

    #[test]
    fn request_keys_use_forward_slashes() {
        let root = Path::new("C:/work/demo");
        let key = request_key(root, Path::new("C:/work/demo/api/users.bru"));
        assert_eq!(key, "api/users.bru");
    }

    fn run_with_response(text: &str) -> RequestRun {
        RequestRun {
            name: "List users".to_string(),
            path: PathBuf::from("users.bru"),
            method: "GET".to_string(),
            url: "https://example.test/users".to_string(),
            status: Some(200),
            status_text: "OK".to_string(),
            success: true,
            skipped: false,
            error: None,
            duration_ms: 12,
            response_size: text.len(),
            assertions: Vec::new(),
            tests: Vec::new(),
            logs: Vec::new(),
            response: Some(crate::http::HttpResponse {
                status: 200,
                status_text: "OK".to_string(),
                text: text.to_string(),
                ..crate::http::HttpResponse::default()
            }),
            sent_headers: Vec::new(),
            sent_body: String::new(),
            events: Vec::new(),
            runtime_vars: Vec::new(),
            iteration: 1,
            stop_run: false,
            next_request: None,
        }
    }

    #[test]
    fn a_finished_run_becomes_a_record() {
        let run = run_with_response("{\n  \"ok\": true\n}");
        let record =
            ResponseRecord::from_run("api/users.bru", Some("dev"), &run).expect("a record");
        assert_eq!(record.request_path, "api/users.bru");
        assert_eq!(record.environment.as_deref(), Some("dev"));
        assert_eq!(record.status, Some(200));
        assert_eq!(record.body, "{\n  \"ok\": true\n}");
        assert!(!record.truncated);
        // A run without a response (a connection failure) keeps nothing.
        let failed = RequestRun {
            response: None,
            ..run_with_response("")
        };
        assert!(ResponseRecord::from_run("api/users.bru", None, &failed).is_none());
    }

    #[test]
    fn identical_bodies_have_no_hunks() {
        let result = diff("{\n  \"a\": 1\n}", "{\n  \"a\": 1\n}");
        assert!(result.hunks.is_empty());
        assert_eq!(result.added, 0);
        assert_eq!(result.removed, 0);
    }

    #[test]
    fn line_endings_do_not_count_as_changes() {
        let result = diff("a\r\nb\r\n", "a\nb\n");
        assert!(result.hunks.is_empty());
    }

    #[test]
    fn changed_value_is_one_delete_and_one_insert() {
        let result = diff("{\n  \"a\": 1\n}", "{\n  \"a\": 2\n}");
        assert_eq!(result.added, 1);
        assert_eq!(result.removed, 1);
        assert_eq!(result.hunks.len(), 1);
        let hunk = &result.hunks[0];
        // The hunk keeps the whole short body as context.
        assert_eq!(hunk.old_start, 1);
        assert_eq!(hunk.new_start, 1);
        assert_eq!(hunk.lines.len(), 4);
        let kinds: Vec<DiffKind> = hunk.lines.iter().map(|line| line.kind).collect();
        assert_eq!(
            kinds,
            vec![
                DiffKind::Equal,
                DiffKind::Delete,
                DiffKind::Insert,
                DiffKind::Equal
            ]
        );
        assert_eq!(hunk.lines[0].old_line, Some(1));
        assert_eq!(hunk.lines[1].old_line, Some(2));
        assert_eq!(hunk.lines[1].new_line, None);
        assert_eq!(hunk.lines[2].new_line, Some(2));
    }

    #[test]
    fn insertions_and_deletions_keep_line_numbers() {
        let result = diff("one\ntwo\nthree\n", "one\nthree\nfour\n");
        assert_eq!(result.added, 1);
        assert_eq!(result.removed, 1);
        let hunk = &result.hunks[0];
        let deleted = hunk
            .lines
            .iter()
            .find(|line| line.kind == DiffKind::Delete)
            .expect("a deleted line");
        assert_eq!(deleted.text, "two");
        assert_eq!(deleted.old_line, Some(2));
        let inserted = hunk
            .lines
            .iter()
            .find(|line| line.kind == DiffKind::Insert)
            .expect("an inserted line");
        assert_eq!(inserted.text, "four");
        assert_eq!(inserted.new_line, Some(3));
    }

    #[test]
    fn distant_changes_split_into_hunks_with_context() {
        let old: String = (0..40).map(|index| format!("line {index}\n")).collect();
        let mut new_lines: Vec<String> = (0..40).map(|index| format!("line {index}")).collect();
        new_lines[2] = "changed early".to_string();
        new_lines[30] = "changed late".to_string();
        let new = new_lines.join("\n");
        let result = diff(&old, &new);
        assert_eq!(result.hunks.len(), 2);
        assert_eq!(result.hunks[0].old_start, 1);
        // Three lines of context above the change at line 31.
        assert_eq!(result.hunks[1].old_start, 28);
        assert!(result.hunks[0].old_count() <= 3 + 1 + 3);
    }

    #[test]
    fn added_tail_is_one_hunk() {
        let result = diff("a\n", "a\nb\nc\n");
        assert_eq!(result.added, 2);
        assert_eq!(result.removed, 0);
        assert_eq!(result.hunks.len(), 1);
        assert_eq!(result.hunks[0].new_count(), 3);
    }

    #[test]
    fn empty_bodies_diff_cleanly() {
        let result = diff("", "");
        assert!(result.hunks.is_empty());
        let added = diff("", "a\n");
        assert_eq!(added.added, 1);
        assert_eq!(added.hunks.len(), 1);
        let removed = diff("a\n", "");
        assert_eq!(removed.removed, 1);
        assert_eq!(removed.hunks.len(), 1);
    }
}
