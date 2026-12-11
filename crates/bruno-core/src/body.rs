//! Validation of the request body formats that have a syntax of their own.

use crate::model::BodyKind;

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
}
