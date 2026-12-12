//! Validation of the request body formats that have a syntax of their own,
//! and the `@file(...)` and `@contentType(...)` annotations of the form rows.

use crate::model::{BodyKind, KeyValue};

/// A syntax error in a request body, with the place it was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BodyError {
    /// The one-based line the error was found on.
    pub line: usize,
    /// The one-based column the error was found on.
    pub column: usize,
    /// What is wrong, in the words of the parser.
    pub message: String,
}

impl std::fmt::Display for BodyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "line {}, column {}: {}", self.line, self.column, self.message)
    }
}

/// Checks a body against the syntax of its kind. Formats without a syntax
/// of their own are always valid.
pub fn validate(kind: BodyKind, text: &str) -> Result<(), BodyError> {
    match kind {
        BodyKind::Json => validate_json(text),
        BodyKind::Xml => validate_xml(text),
        _ => Ok(()),
    }
}

/// The JSON parser reports a line and a column, so the error can point at
/// the exact spot.
fn validate_json(text: &str) -> Result<(), BodyError> {
    if text.trim().is_empty() {
        return Ok(());
    }
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(_) => Ok(()),
        Err(error) => Err(BodyError {
            line: error.line().max(1),
            column: error.column().max(1),
            message: error.to_string(),
        }),
    }
}

/// The XML check is a well-formedness check: every tag closes, and the
/// tags nest.
fn validate_xml(text: &str) -> Result<(), BodyError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let mut stack: Vec<String> = Vec::new();
    let mut line = 1usize;
    let mut column = 1usize;
    let bytes: Vec<char> = trimmed.chars().collect();
    let mut index = 0usize;
    while index < bytes.len() {
        let ch = bytes[index];
        if ch == '\n' {
            line += 1;
            column = 1;
            index += 1;
            continue;
        }
        if ch != '<' {
            column += 1;
            index += 1;
            continue;
        }
        // Read the tag up to its closing angle bracket.
        let start_line = line;
        let start_column = column;
        let mut end = index + 1;
        while end < bytes.len() && bytes[end] != '>' {
            if bytes[end] == '\n' {
                line += 1;
                column = 1;
            } else {
                column += 1;
            }
            end += 1;
        }
        if end >= bytes.len() {
            return Err(BodyError {
                line: start_line,
                column: start_column,
                message: "the tag is never closed".to_string(),
            });
        }
        let tag: String = bytes[index + 1..end].iter().collect();
        let tag = tag.trim().to_string();
        index = end + 1;
        column += 1;
        if tag.starts_with('?') || tag.starts_with('!') {
            // A declaration or a comment.
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            match stack.pop() {
                Some(open) if open == name => {}
                Some(open) => {
                    return Err(BodyError {
                        line: start_line,
                        column: start_column,
                        message: format!("`</{name}>` closes `<{open}>`"),
                    })
                }
                None => {
                    return Err(BodyError {
                        line: start_line,
                        column: start_column,
                        message: format!("`</{name}>` has no opening tag"),
                    })
                }
            }
            continue;
        }
        if tag.ends_with('/') {
            // A self-closing tag.
            continue;
        }
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        if name.is_empty() {
            return Err(BodyError {
                line: start_line,
                column: start_column,
                message: "the tag has no name".to_string(),
            });
        }
        stack.push(name);
    }
    if let Some(open) = stack.pop() {
        return Err(BodyError {
            line: 1,
            column: 1,
            message: format!("`<{open}>` is never closed"),
        });
    }
    Ok(())
}

/// What a row of a form body sends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormContent<'a> {
    /// Text, sent as it is.
    Text(&'a str),
    /// The files of a `@file(a|b)` annotation, one part each.
    Files(Vec<&'a str>),
}

/// A row of a form body the way the official format reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormValue<'a> {
    pub content: FormContent<'a>,
    /// The content type of a `@contentType(...)` annotation at the end of the
    /// value, or else the one the row was saved with.
    pub content_type: Option<&'a str>,
}

impl<'a> FormValue<'a> {
    /// Reads a value and the content type saved with it.
    pub fn new(value: &'a str, content_type: Option<&'a str>) -> Self {
        let (text, annotated) = split_annotation(value);
        let content = match file_paths(text) {
            Some(paths) => FormContent::Files(paths),
            None => FormContent::Text(text),
        };
        Self {
            content,
            content_type: annotated
                .or(content_type)
                .filter(|content_type| !content_type.is_empty()),
        }
    }

    /// Reads a row. One saved as a file without a path is a file row still.
    pub fn of(row: &'a KeyValue) -> Self {
        let value = Self::new(&row.value, row.content_type.as_deref());
        if row.kind.as_deref() == Some("file") && !value.is_file() {
            Self {
                content: FormContent::Files(Vec::new()),
                ..value
            }
        } else {
            value
        }
    }

    pub fn is_file(&self) -> bool {
        matches!(self.content, FormContent::Files(_))
    }
}

/// Takes a `@contentType(...)` annotation off the end of a value, as the
/// official parser does: the value without it, and the type.
fn split_annotation(value: &str) -> (&str, Option<&str>) {
    let Some(start) = value.rfind("@contentType(") else {
        return (value, None);
    };
    let rest = &value[start + "@contentType(".len()..];
    match rest.find(')') {
        Some(end) if rest[end + 1..].trim().is_empty() => {
            (value[..start].trim_end(), Some(&rest[..end]))
        }
        _ => (value, None),
    }
}

/// The paths of a `@file(a|b)` value, or `None` for any other value.
fn file_paths(value: &str) -> Option<Vec<&str>> {
    let paths = value.strip_prefix("@file(")?.strip_suffix(')')?;
    Some(
        paths
            .split('|')
            .filter(|path| !path.is_empty())
            .collect(),
    )
}

/// The value that stores a file path with its content type.
pub fn file_annotation(path: &str, content_type: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    if content_type.is_empty() {
        format!("@file({path})")
    } else {
        format!("@file({path}) @contentType({content_type})")
    }
}

/// The `@contentType(...)` annotation to write after a form row's value, when
/// the row names a content type its value does not end with one for.
pub(crate) fn content_type_annotation(row: &KeyValue) -> Option<String> {
    if split_annotation(&row.value).1.is_some() {
        return None;
    }
    row.content_type
        .as_deref()
        .filter(|content_type| !content_type.is_empty())
        .map(|content_type| format!(" @contentType({content_type})"))
}

/// The file a row of a File / Binary body sends, and its content type. The
/// row keeps both the way the file does, in a `@file(path) @contentType(type)`
/// value; a value without the annotation is a path on its own.
pub fn file_row(row: &KeyValue) -> (String, Option<String>) {
    let value = FormValue::new(&row.value, row.content_type.as_deref());
    let content_type = value.content_type.map(str::to_string);
    match value.content {
        FormContent::Files(paths) => (
            paths.first().copied().unwrap_or("").to_string(),
            content_type,
        ),
        FormContent::Text(text) => (text.trim().to_string(), content_type),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_json_passes() {
        assert_eq!(validate(BodyKind::Json, r#"{"a": 1}"#), Ok(()));
        assert_eq!(validate(BodyKind::Json, ""), Ok(()));
        assert_eq!(validate(BodyKind::Json, "   "), Ok(()));
    }

    #[test]
    fn broken_json_reports_the_place() {
        let error = validate(BodyKind::Json, "{\n  \"a\": ,\n}").unwrap_err();
        assert_eq!(error.line, 2);
        assert!(error.message.contains("expected"));
    }

    #[test]
    fn valid_xml_passes() {
        assert_eq!(validate(BodyKind::Xml, "<a><b/></a>"), Ok(()));
        assert_eq!(
            validate(BodyKind::Xml, "<?xml version=\"1.0\"?><a><!-- c --><b/></a>"),
            Ok(())
        );
    }

    #[test]
    fn xml_tags_must_nest_and_close() {
        let error = validate(BodyKind::Xml, "<a><b></a>").unwrap_err();
        assert!(error.message.contains("</a>"));
        let error = validate(BodyKind::Xml, "<a><b>").unwrap_err();
        assert!(error.message.contains("never closed"));
        let error = validate(BodyKind::Xml, "<a").unwrap_err();
        assert!(error.message.contains("never closed"));
    }

    #[test]
    fn formats_without_a_syntax_are_always_valid() {
        assert_eq!(validate(BodyKind::Text, "anything goes"), Ok(()));
        assert_eq!(validate(BodyKind::None, ""), Ok(()));
    }

    #[test]
    fn a_file_annotation_lists_its_files() {
        let value = FormValue::new("@file(/tmp/a.png|/tmp/b.png) @contentType(image/png)", None);
        assert_eq!(
            value.content,
            FormContent::Files(vec!["/tmp/a.png", "/tmp/b.png"])
        );
        assert_eq!(value.content_type, Some("image/png"));
        // `@file()` is a file row that has no file yet.
        assert!(FormValue::new("@file()", None).is_file());
        assert!(!FormValue::new("see @file(x) for details", None).is_file());
    }

    #[test]
    fn a_text_value_ends_before_its_annotation() {
        let value = FormValue::new("line one\nline two @contentType(text/plain)", None);
        assert_eq!(value.content, FormContent::Text("line one\nline two"));
        assert_eq!(value.content_type, Some("text/plain"));
        // An annotation that is not at the end is part of the text, and the
        // type the row was saved with stands.
        let value = FormValue::new("see @contentType(x) docs", Some("text/y"));
        assert_eq!(value.content, FormContent::Text("see @contentType(x) docs"));
        assert_eq!(value.content_type, Some("text/y"));
    }

    #[test]
    fn a_file_body_row_keeps_its_path_and_type() {
        let mut upload = KeyValue::new("file", "@file(./a.png) @contentType(image/png)");
        upload.kind = Some("file".to_string());
        assert_eq!(
            file_row(&upload),
            ("./a.png".to_string(), Some("image/png".to_string()))
        );
        assert_eq!(file_row(&KeyValue::new("", "")), (String::new(), None));
    }
}
