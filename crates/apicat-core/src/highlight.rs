//! Lightweight syntax highlighting for response bodies and code editors.
//!
//! The tokenizers are deliberately simple: they color JSON and markup
//! (XML/HTML/SVG) well enough for a response pane, and never fail — anything
//! they do not understand stays plain text.

/// The kind of a highlighted span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightToken {
    Text,
    /// A JSON object key.
    Key,
    /// A quoted string.
    Str,
    Number,
    Bool,
    Null,
    Punct,
    /// A markup tag, including its angle brackets.
    Tag,
    /// An attribute name inside a tag.
    Attr,
    Comment,
    /// A reserved word, such as `const` or `return`.
    Keyword,
    /// A function name, recognized by the parenthesis that follows it.
    Func,
    /// A member of an object, such as the `length` of `body.length`.
    Property,
    /// A markdown heading.
    Heading,
    /// Emphasized markdown, in bold or italics.
    Emphasis,
    /// A markdown link.
    Link,
    /// An inline code span or a fenced code block.
    Code,
}

/// A run of text sharing one token kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HighlightSpan {
    pub text: String,
    pub token: HighlightToken,
}

/// What to highlight a body as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HighlightKind {
    Plain,
    Json,
    Markup,
    JavaScript,
    Markdown,
    /// Shell scripts: `#` comments, quoted strings and flags.
    Shell,
    /// Python: `#` comments, quoted strings and its keywords.
    Python,
}

/// Picks the highlighting kind from a `Content-Type` header.
pub fn kind_for_content_type(content_type: &str) -> HighlightKind {
    let ct = content_type.to_ascii_lowercase();
    if ct.contains("json") {
        HighlightKind::Json
    } else if ct.contains("html") || ct.contains("xml") || ct.contains("svg") {
        HighlightKind::Markup
    } else {
        HighlightKind::Plain
    }
}

/// Tokenizes `text` for the given kind. Plain text yields one span.
pub fn highlight(kind: HighlightKind, text: &str) -> Vec<HighlightSpan> {
    match kind {
        HighlightKind::Plain => plain(text),
        HighlightKind::Json => highlight_json(text),
        HighlightKind::Markup => highlight_markup(text),
        HighlightKind::JavaScript => highlight_js_lines(text).into_iter().flatten().collect(),
        HighlightKind::Markdown => highlight_markdown_lines(text)
            .into_iter()
            .flatten()
            .collect(),
        HighlightKind::Shell => highlight_shell_lines(text).into_iter().flatten().collect(),
        HighlightKind::Python => highlight_python_lines(text).into_iter().flatten().collect(),
    }
}

fn plain(text: &str) -> Vec<HighlightSpan> {
    if text.is_empty() {
        Vec::new()
    } else {
        vec![HighlightSpan {
            text: text.to_string(),
            token: HighlightToken::Text,
        }]
    }
}

/// Merges a run into the list, joining spans of the same token.
fn push_span(spans: &mut Vec<HighlightSpan>, token: HighlightToken, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.token == token {
            last.text.push_str(text);
            return;
        }
    }
    spans.push(HighlightSpan {
        text: text.to_string(),
        token,
    });
}

pub fn highlight_json(text: &str) -> Vec<HighlightSpan> {
    let chars: Vec<char> = text.chars().collect();
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut plain_run = String::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '"' {
            plain_run = flush(&mut spans, plain_run);
            let start = index;
            index += 1;
            while index < chars.len() {
                if chars[index] == '\\' {
                    index += 2;
                } else {
                    if chars[index] == '"' {
                        index += 1;
                        break;
                    }
                    index += 1;
                }
            }
            let word: String = chars[start..index.min(chars.len())].iter().collect();
            // A string followed by a colon is a key.
            let mut lookahead = index;
            while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            let token = if lookahead < chars.len() && chars[lookahead] == ':' {
                HighlightToken::Key
            } else {
                HighlightToken::Str
            };
            push_span(&mut spans, token, &word);
        } else if c.is_ascii_digit()
            || (c == '-' && index + 1 < chars.len() && chars[index + 1].is_ascii_digit())
        {
            plain_run = flush(&mut spans, plain_run);
            let start = index;
            index += 1;
            while index < chars.len()
                && (chars[index].is_ascii_digit()
                    || matches!(chars[index], '.' | 'e' | 'E' | '+' | '-'))
            {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            push_span(&mut spans, HighlightToken::Number, &word);
        } else if c.is_ascii_alphabetic() {
            plain_run = flush(&mut spans, plain_run);
            let start = index;
            while index < chars.len() && chars[index].is_ascii_alphabetic() {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            let token = match word.as_str() {
                "true" | "false" => HighlightToken::Bool,
                "null" => HighlightToken::Null,
                _ => HighlightToken::Text,
            };
            push_span(&mut spans, token, &word);
        } else {
            plain_run.push(c);
            index += 1;
        }
    }
    flush(&mut spans, plain_run);
    spans
}

fn flush(spans: &mut Vec<HighlightSpan>, plain_run: String) -> String {
    if !plain_run.is_empty() {
        push_span(spans, HighlightToken::Punct, &plain_run);
    }
    String::new()
}

/// The reserved words of JavaScript, colored like CodeMirror does.
const JS_KEYWORDS: &[&str] = &[
    "async",
    "await",
    "break",
    "case",
    "catch",
    "class",
    "const",
    "continue",
    "debugger",
    "default",
    "delete",
    "do",
    "else",
    "export",
    "extends",
    "false",
    "finally",
    "for",
    "function",
    "get",
    "if",
    "import",
    "in",
    "instanceof",
    "let",
    "new",
    "null",
    "of",
    "return",
    "set",
    "static",
    "super",
    "switch",
    "this",
    "throw",
    "true",
    "try",
    "typeof",
    "undefined",
    "var",
    "void",
    "while",
    "with",
    "yield",
];

/// Tokenizes JavaScript one line at a time, so a caller can draw a line-number
/// gutter beside the code. A block comment opened on one line stays a comment on
/// the lines that follow it.
pub fn highlight_js_lines(text: &str) -> Vec<Vec<HighlightSpan>> {
    let mut lines = Vec::new();
    let mut in_block_comment = false;
    for line in text.split('\n') {
        lines.push(highlight_js_line(line, &mut in_block_comment));
    }
    lines
}

fn highlight_js_line(line: &str, in_block_comment: &mut bool) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut punct = String::new();
    let mut index = 0;

    while index < chars.len() {
        if *in_block_comment {
            let start = index;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            if index + 1 < chars.len() {
                index += 2;
                *in_block_comment = false;
            } else {
                index = chars.len();
            }
            let word: String = chars[start..index].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Comment, &word);
            continue;
        }
        let c = chars[index];
        // A line comment runs to the end of the line.
        if c == '/' && index + 1 < chars.len() && chars[index + 1] == '/' {
            let word: String = chars[index..].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Comment, &word);
            break;
        }
        // A block comment may span several lines.
        if c == '/' && index + 1 < chars.len() && chars[index + 1] == '*' {
            let start = index;
            index += 2;
            while index + 1 < chars.len() && !(chars[index] == '*' && chars[index + 1] == '/') {
                index += 1;
            }
            if index + 1 < chars.len() {
                index += 2;
            } else {
                *in_block_comment = true;
            }
            let word: String = chars[start..index].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Comment, &word);
            continue;
        }
        // A quoted string.
        if c == '"' || c == '\'' || c == '`' {
            let start = index;
            index += 1;
            while index < chars.len() {
                if chars[index] == '\\' {
                    index += 2;
                    continue;
                }
                if chars[index] == c {
                    index += 1;
                    break;
                }
                index += 1;
            }
            let word: String = chars[start..index.min(chars.len())].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Str, &word);
            continue;
        }
        // A number, with its decimals and exponent.
        if c.is_ascii_digit() {
            let start = index;
            while index < chars.len()
                && (chars[index].is_ascii_alphanumeric()
                    || chars[index] == '.'
                    || chars[index] == '_')
            {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Number, &word);
            continue;
        }
        // A name: a keyword, a member, a call or plain text.
        if c.is_alphabetic() || c == '_' || c == '$' {
            let start = index;
            while index < chars.len()
                && (chars[index].is_alphanumeric() || chars[index] == '_' || chars[index] == '$')
            {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            // A name that follows a dot is a member of something.
            let mut back = start;
            while back > 0 && chars[back - 1].is_whitespace() {
                back -= 1;
            }
            let member = back > 0 && chars[back - 1] == '.';
            let mut lookahead = index;
            while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            let called = lookahead < chars.len() && chars[lookahead] == '(';
            let token = if JS_KEYWORDS.contains(&word.as_str()) {
                HighlightToken::Keyword
            } else if member {
                HighlightToken::Property
            } else if called {
                HighlightToken::Func
            } else {
                HighlightToken::Text
            };
            punct = flush(&mut spans, punct);
            push_span(&mut spans, token, &word);
            continue;
        }
        punct.push(c);
        index += 1;
    }
    flush(&mut spans, punct);
    spans
}

/// Tokenizes Markdown one line at a time.
pub fn highlight_markdown_lines(text: &str) -> Vec<Vec<HighlightSpan>> {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for line in text.split('\n') {
        lines.push(highlight_markdown_line(line, &mut in_fence));
    }
    lines
}

fn highlight_markdown_line(line: &str, in_fence: &mut bool) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let trimmed = line.trim_start();
    // A fenced code block, and the lines inside it.
    if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
        *in_fence = !*in_fence;
        push_span(&mut spans, HighlightToken::Code, line);
        return spans;
    }
    if *in_fence {
        push_span(&mut spans, HighlightToken::Code, line);
        return spans;
    }
    // A heading.
    if trimmed.starts_with('#') {
        push_span(&mut spans, HighlightToken::Heading, line);
        return spans;
    }
    let mut index = 0;
    while index < chars.len() && chars[index].is_whitespace() {
        index += 1;
    }
    // A block quote marker.
    if index < chars.len() && chars[index] == '>' {
        let marker: String = chars[index..index + 1].iter().collect();
        push_span(&mut spans, HighlightToken::Punct, &marker);
        index += 1;
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
    }
    // A list marker.
    let rest: String = chars[index..].iter().collect();
    let rest_trimmed = rest.trim_start();
    let marker_len = if rest_trimmed.starts_with("- ")
        || rest_trimmed.starts_with("* ")
        || rest_trimmed.starts_with("+ ")
    {
        Some(2)
    } else {
        let digits = rest_trimmed
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .count();
        if digits > 0 && rest_trimmed[digits..].starts_with(". ") {
            Some(digits + 2)
        } else {
            None
        }
    };
    if let Some(len) = marker_len {
        let marker: String = rest[..len].to_string();
        push_span(&mut spans, HighlightToken::Punct, &marker);
        index += len;
    }
    // Inline code, emphasis and links.
    let mut plain = String::new();
    while index < chars.len() {
        let c = chars[index];
        if c == '`' {
            let start = index;
            index += 1;
            while index < chars.len() && chars[index] != '`' {
                index += 1;
            }
            if index < chars.len() {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            plain = flush_text(&mut spans, plain);
            push_span(&mut spans, HighlightToken::Code, &word);
            continue;
        }
        let word_start = index > 0 && chars[index - 1].is_alphanumeric();
        if (c == '*' || c == '_') && !(c == '_' && word_start) {
            let double = index + 1 < chars.len() && chars[index + 1] == c;
            let marker: String = if double {
                format!("{c}{c}")
            } else {
                c.to_string()
            };
            let start = index;
            index += marker.chars().count();
            while index < chars.len() && chars[index] != c {
                index += 1;
            }
            if index < chars.len() {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            plain = flush_text(&mut spans, plain);
            push_span(&mut spans, HighlightToken::Emphasis, &word);
            continue;
        }
        if c == '[' {
            let start = index;
            let mut depth = 0;
            while index < chars.len() {
                if chars[index] == '[' {
                    depth += 1;
                }
                if chars[index] == ']' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                index += 1;
            }
            if index + 1 < chars.len() && chars[index] == ']' && chars[index + 1] == '(' {
                index += 2;
                while index < chars.len() && chars[index] != ')' {
                    index += 1;
                }
                if index < chars.len() {
                    index += 1;
                }
                let word: String = chars[start..index].iter().collect();
                plain = flush_text(&mut spans, plain);
                push_span(&mut spans, HighlightToken::Link, &word);
                continue;
            }
            index = start + 1;
            plain.push('[');
            continue;
        }
        plain.push(c);
        index += 1;
    }
    flush_text(&mut spans, plain);
    spans
}

/// Flushes a run of plain markdown text.
fn flush_text(spans: &mut Vec<HighlightSpan>, plain_run: String) -> String {
    if !plain_run.is_empty() {
        push_span(spans, HighlightToken::Text, &plain_run);
    }
    String::new()
}

pub fn highlight_markup(text: &str) -> Vec<HighlightSpan> {
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut plain_run = String::new();
    let bytes = text.as_bytes();
    let mut index = 0;
    while index < text.len() {
        if text[index..].starts_with("<!--") {
            plain_run = flush(&mut spans, plain_run);
            let end = text[index..]
                .find("-->")
                .map(|position| index + position + 3)
                .unwrap_or(text.len());
            push_span(&mut spans, HighlightToken::Comment, &text[index..end]);
            index = end;
        } else if bytes[index] == b'<' {
            plain_run = flush(&mut spans, plain_run);
            let end = text[index..]
                .find('>')
                .map(|position| index + position + 1)
                .unwrap_or(text.len());
            highlight_tag(&text[index..end], &mut spans);
            index = end;
        } else {
            let char_len = text[index..].chars().next().map_or(1, char::len_utf8);
            plain_run.push_str(&text[index..index + char_len]);
            index += char_len;
        }
    }
    flush(&mut spans, plain_run);
    spans
}

fn highlight_tag(tag: &str, spans: &mut Vec<HighlightSpan>) {
    // Split the tag into name, attributes and brackets.
    let mut rest = tag;
    let open_len = rest.chars().take_while(|c| *c == '<' || *c == '/').count();
    let (brackets, inner) = rest.split_at(open_len);
    push_span(spans, HighlightToken::Tag, brackets);
    rest = inner;
    // Declaration and processing instructions stay one blob.
    if rest.starts_with('!')
        || rest.starts_with('?')
        || tag.starts_with("</")
        || tag.ends_with("/>")
    {
        let name_end = rest
            .find(|c: char| c.is_whitespace() || c == '>')
            .unwrap_or(rest.len());
        let (name, tail) = rest.split_at(name_end);
        push_span(spans, HighlightToken::Tag, name);
        if tail.starts_with('/') {
            if let Some(position) = tail.find('/') {
                push_span(spans, HighlightToken::Tag, &tail[..position + 1]);
                push_span(spans, HighlightToken::Attr, &tail[position + 1..]);
                return;
            }
        }
        push_span(spans, HighlightToken::Attr, tail);
        return;
    }
    let name_end = rest
        .find(|c: char| c.is_whitespace() || c == '>')
        .unwrap_or(rest.len());
    let (name, tail) = rest.split_at(name_end);
    push_span(spans, HighlightToken::Tag, name);
    // Attributes: name = "value" pairs.
    let mut attr_rest = tail;
    while let Some(position) = attr_rest.find(['=', '>', '/']) {
        let (attr, after) = attr_rest.split_at(position);
        if attr.trim().is_empty() {
            // A '>' or '/>' bracket.
            push_span(spans, HighlightToken::Tag, after);
            return;
        }
        push_span(spans, HighlightToken::Attr, attr.trim_end());
        let skip_eq = after.starts_with('=');
        push_span(spans, HighlightToken::Punct, if skip_eq { "=" } else { "" });
        attr_rest = if skip_eq { &after[1..] } else { after };
        let trimmed = attr_rest.trim_start();
        let skipped = attr_rest.len() - trimmed.len();
        if skipped > 0 {
            push_span(spans, HighlightToken::Punct, &attr_rest[..skipped]);
        }
        if trimmed.starts_with('"') || trimmed.starts_with('\'') {
            let quote = trimmed.chars().next().unwrap_or('"');
            let value_end = trimmed[1..]
                .find(quote)
                .map(|position| position + 2)
                .unwrap_or(trimmed.len());
            push_span(spans, HighlightToken::Str, &trimmed[..value_end]);
            attr_rest = &trimmed[value_end..];
        } else if trimmed.is_empty() {
            break;
        } else {
            let value_end = trimmed
                .find(|c: char| c.is_whitespace())
                .unwrap_or(trimmed.len());
            push_span(spans, HighlightToken::Str, &trimmed[..value_end]);
            attr_rest = &trimmed[value_end..];
        }
    }
}

/// The reserved words of Python, kept to what generated snippets use.
const PYTHON_KEYWORDS: &[&str] = &[
    "and", "as", "assert", "async", "await", "break", "class", "continue", "def", "del", "elif",
    "else", "except", "False", "finally", "for", "from", "global", "if", "import", "in", "is",
    "lambda", "None", "nonlocal", "not", "or", "pass", "raise", "return", "True", "try", "while",
    "with", "yield",
];

/// Tokenizes a shell or Python line: a `#` comment, quoted strings, numbers
/// and names. `keywords` selects the language's reserved words.
fn highlight_hash_line(line: &str, keywords: &[&str]) -> Vec<HighlightSpan> {
    let chars: Vec<char> = line.chars().collect();
    let mut spans: Vec<HighlightSpan> = Vec::new();
    let mut punct = String::new();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        // A comment runs to the end of the line.
        if c == '#' {
            let word: String = chars[index..].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Comment, &word);
            break;
        }
        // A quoted string.
        if c == '"' || c == '\'' {
            let start = index;
            index += 1;
            while index < chars.len() {
                if chars[index] == '\\' {
                    index += 2;
                    continue;
                }
                if chars[index] == c {
                    index += 1;
                    break;
                }
                index += 1;
            }
            let word: String = chars[start..index.min(chars.len())].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Str, &word);
            continue;
        }
        // A number.
        if c.is_ascii_digit() {
            let start = index;
            while index < chars.len()
                && (chars[index].is_ascii_alphanumeric() || matches!(chars[index], '.' | '_'))
            {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            punct = flush(&mut spans, punct);
            push_span(&mut spans, HighlightToken::Number, &word);
            continue;
        }
        // A name: a keyword, a call, or plain text.
        if c.is_alphabetic() || c == '_' {
            let start = index;
            while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
                index += 1;
            }
            let word: String = chars[start..index].iter().collect();
            let mut lookahead = index;
            while lookahead < chars.len() && chars[lookahead].is_whitespace() {
                lookahead += 1;
            }
            let called = lookahead < chars.len() && chars[lookahead] == '(';
            let token = if keywords.contains(&word.as_str()) {
                HighlightToken::Keyword
            } else if called {
                HighlightToken::Func
            } else {
                HighlightToken::Text
            };
            punct = flush(&mut spans, punct);
            push_span(&mut spans, token, &word);
            continue;
        }
        punct.push(c);
        index += 1;
    }
    flush(&mut spans, punct);
    spans
}

/// Tokenizes shell code one line at a time for the read-only panes.
pub fn highlight_shell_lines(text: &str) -> Vec<Vec<HighlightSpan>> {
    text.split('\n')
        .map(|line| highlight_hash_line(line, &[]))
        .collect()
}

/// Tokenizes Python one line at a time for the read-only panes.
pub fn highlight_python_lines(text: &str) -> Vec<Vec<HighlightSpan>> {
    text.split('\n')
        .map(|line| highlight_hash_line(line, PYTHON_KEYWORDS))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(spans: &[HighlightSpan]) -> Vec<HighlightToken> {
        spans.iter().map(|span| span.token).collect()
    }

    fn joined(spans: &[HighlightSpan]) -> String {
        spans.iter().map(|span| span.text.as_str()).collect()
    }

    #[test]
    fn highlights_json_keys_strings_and_numbers() {
        let spans = highlight(
            HighlightKind::Json,
            r#"{"name": "Bot", "count": 42, "ok": true, "n": null}"#,
        );
        assert_eq!(
            joined(&spans),
            r#"{"name": "Bot", "count": 42, "ok": true, "n": null}"#
        );
        assert!(kinds(&spans).contains(&HighlightToken::Key));
        assert!(kinds(&spans).contains(&HighlightToken::Str));
        assert!(kinds(&spans).contains(&HighlightToken::Number));
        assert!(kinds(&spans).contains(&HighlightToken::Bool));
        assert!(kinds(&spans).contains(&HighlightToken::Null));
    }

    #[test]
    fn json_strings_with_escapes_stay_intact() {
        let spans = highlight(HighlightKind::Json, r#"{"a": "quote \" and \\ end"}"#);
        assert_eq!(joined(&spans), r#"{"a": "quote \" and \\ end"}"#);
    }

    #[test]
    fn highlights_markup_tags_and_attributes() {
        let text = r#"<?xml version="1.0"?><!-- note --><html><a href="https://x">link</a></html>"#;
        let spans = highlight(HighlightKind::Markup, text);
        assert_eq!(joined(&spans), text);
        assert!(kinds(&spans).contains(&HighlightToken::Comment));
        assert!(kinds(&spans).contains(&HighlightToken::Tag));
        assert!(kinds(&spans).contains(&HighlightToken::Attr));
        assert!(kinds(&spans).contains(&HighlightToken::Str));
    }

    #[test]
    fn picks_the_kind_from_content_type() {
        assert_eq!(
            kind_for_content_type("application/json; charset=utf-8"),
            HighlightKind::Json
        );
        assert_eq!(kind_for_content_type("text/html"), HighlightKind::Markup);
        assert_eq!(
            kind_for_content_type("image/svg+xml"),
            HighlightKind::Markup
        );
        assert_eq!(kind_for_content_type("text/plain"), HighlightKind::Plain);
    }

    #[test]
    fn highlights_javascript_keywords_strings_and_calls() {
        let lines = highlight_js_lines("const id = res.getBody().id; // note");
        assert_eq!(lines.len(), 1);
        let kinds: Vec<HighlightToken> = lines[0].iter().map(|span| span.token).collect();
        assert!(kinds.contains(&HighlightToken::Keyword));
        assert!(kinds.contains(&HighlightToken::Property));
        assert!(kinds.contains(&HighlightToken::Comment));
        let text: String = lines[0].iter().map(|span| span.text.as_str()).collect();
        assert_eq!(text, "const id = res.getBody().id; // note");
    }

    #[test]
    fn a_name_that_follows_a_dot_is_a_member() {
        let lines = highlight_js_lines("expect(res.getStatus()).to.equal(200);");
        let kinds: Vec<HighlightToken> = lines[0].iter().map(|span| span.token).collect();
        assert!(kinds.contains(&HighlightToken::Func));
        assert!(kinds.contains(&HighlightToken::Property));
        assert!(kinds.contains(&HighlightToken::Number));
    }

    #[test]
    fn javascript_block_comments_span_lines() {
        let lines = highlight_js_lines("/* one\ntwo */ let x = 1;");
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0][0].token, HighlightToken::Comment);
        assert_eq!(lines[1][0].token, HighlightToken::Comment);
        assert!(lines[1]
            .iter()
            .any(|span| span.token == HighlightToken::Keyword));
    }

    #[test]
    fn highlights_markdown_headings_code_and_links() {
        let lines = highlight_markdown_lines("# Title\n`code` and [text](http://x)");
        let kinds: Vec<HighlightToken> = lines.iter().flatten().map(|span| span.token).collect();
        assert!(kinds.contains(&HighlightToken::Heading));
        assert!(kinds.contains(&HighlightToken::Code));
        assert!(kinds.contains(&HighlightToken::Link));
        let text: String = lines
            .iter()
            .flatten()
            .map(|span| span.text.as_str())
            .collect();
        assert!(text.contains("# Title"));
        assert!(text.contains("[text](http://x)"));
    }

    #[test]
    fn markdown_code_fences_color_their_body() {
        let lines = highlight_markdown_lines("```js\nlet x = 1;\n```");
        assert_eq!(lines.len(), 3);
        assert!(lines[1]
            .iter()
            .all(|span| span.token == HighlightToken::Code));
    }
}
