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
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.message
        )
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

/// XML formatted: elements with different names sit on their own indented
/// lines, while a run of same-name elements shares one line instead of being
/// broken apart. A text-only element is written inline, a comment or CDATA
/// keeps its content untouched, and a `>` inside them does not end them
/// early. Returns `None` when the text has no complete tag.
pub fn format_xml(text: &str) -> Option<String> {
    let roots = parse_xml(text)?;
    let mut out = String::with_capacity(text.len());
    for node in &roots {
        write_node(node, 0, &mut out);
    }
    Some(out.trim_end().to_string())
}

/// One parsed XML node.
#[derive(Debug, PartialEq, Eq)]
enum XmlNode {
    /// Character data, folded onto one line.
    Text(String),
    /// A comment, CDATA block, processing instruction or doctype, verbatim.
    Block(String),
    Elem(XmlElem),
}

#[derive(Debug, PartialEq, Eq)]
struct XmlElem {
    /// The tag name, the grouping key of the formatter.
    name: String,
    /// The folded open tag, `<note to="a">`.
    open: String,
    /// The matching close tag, empty for a self-closing element.
    close: String,
    children: Vec<XmlNode>,
}

/// Parses the text into nodes. Mismatched or unclosed tags decline the
/// formatting, so broken XML is left as it is.
fn parse_xml(text: &str) -> Option<Vec<XmlNode>> {
    let mut roots = Vec::new();
    let mut stack: Vec<XmlElem> = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let start = rest.find('<')?;
        push_text(&mut stack, &mut roots, &rest[..start]);
        rest = &rest[start..];
        // Comments and CDATA run to their own closing marker; other
        // declarations and processing instructions end at the first `>`
        // outside quotes.
        let block_len = if rest.starts_with("<!--") {
            rest.find("-->")? + "-->".len()
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>")? + "]]>".len()
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            find_tag_end(rest)? + 1
        } else {
            0
        };
        if block_len > 0 {
            let node = XmlNode::Block(rest[..block_len].to_string());
            push_node(&mut stack, &mut roots, node);
            rest = &rest[block_len..];
            continue;
        }
        let end = find_tag_end(rest)?;
        let raw = &rest[..=end];
        if raw.starts_with("</") {
            // The close tag has to match what is open; anything else leaves
            // the text alone rather than re-flowing broken XML.
            let name = tag_name(raw);
            match stack.last() {
                Some(open) if open.name == name => {}
                _ => return None,
            }
            let elem = stack.pop()?;
            push_node(&mut stack, &mut roots, XmlNode::Elem(elem));
        } else {
            let name = tag_name(raw).to_string();
            let elem = XmlElem {
                name: name.clone(),
                open: fold_tag_spaces(raw),
                close: if raw.ends_with("/>") {
                    String::new()
                } else {
                    format!("</{name}>")
                },
                children: Vec::new(),
            };
            if elem.close.is_empty() {
                push_node(&mut stack, &mut roots, XmlNode::Elem(elem));
            } else {
                stack.push(elem);
            }
        }
        rest = &rest[end + 1..];
    }
    if stack.is_empty() {
        Some(roots)
    } else {
        None
    }
}

/// The index of the first `>` outside quoted attribute values.
fn find_tag_end(text: &str) -> Option<usize> {
    let mut quoted = false;
    for (index, character) in text.char_indices() {
        match character {
            '"' => quoted = !quoted,
            '>' if !quoted => return Some(index),
            _ => {}
        }
    }
    None
}

/// The name of an open, close or self-closing tag.
fn tag_name(tag: &str) -> &str {
    let rest = tag.strip_prefix("</").unwrap_or(&tag[1..]);
    let end = rest
        .find(|character: char| character.is_whitespace() || character == '/' || character == '>')
        .unwrap_or(rest.len());
    rest[..end].trim_end()
}

/// Folds runs of whitespace into one space outside quoted attribute values,
/// so a tag written across lines lands on one line with its values intact.
fn fold_tag_spaces(tag: &str) -> String {
    let mut out = String::with_capacity(tag.len());
    let mut quoted = false;
    let mut pending_space = false;
    for character in tag.chars() {
        if character.is_whitespace() && !quoted {
            pending_space = !out.is_empty();
        } else {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(character);
            if character == '"' {
                quoted = !quoted;
            }
        }
    }
    out
}

fn push_text(stack: &mut [XmlElem], roots: &mut Vec<XmlNode>, text: &str) {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if !text.is_empty() {
        push_node(stack, roots, XmlNode::Text(text));
    }
}

fn push_node(stack: &mut [XmlElem], roots: &mut Vec<XmlNode>, node: XmlNode) {
    match stack.last_mut() {
        Some(top) => top.children.push(node),
        None => roots.push(node),
    }
}

fn write_node(node: &XmlNode, depth: usize, out: &mut String) {
    match node {
        XmlNode::Elem(elem) => write_elem(elem, depth, out),
        XmlNode::Text(text) | XmlNode::Block(text) => write_line(depth, text, out),
    }
}

/// Writes one element. One holding child elements spreads them over indented
/// lines — a run of same-name children shares one line — while a text-only
/// or empty element is written inline.
fn write_elem(elem: &XmlElem, depth: usize, out: &mut String) {
    let holds_elements = elem
        .children
        .iter()
        .any(|child| matches!(child, XmlNode::Elem(_)));
    if !holds_elements {
        write_line(depth, &inline_elem(elem), out);
        return;
    }
    write_line(depth, &elem.open, out);
    let mut index = 0;
    while index < elem.children.len() {
        let XmlNode::Elem(child) = &elem.children[index] else {
            write_node(&elem.children[index], depth + 1, out);
            index += 1;
            continue;
        };
        // A run of same-name siblings goes on one line, inline.
        let name = child.name.as_str();
        let mut run_end = index;
        while matches!(elem.children.get(run_end + 1), Some(XmlNode::Elem(next)) if next.name == name)
        {
            run_end += 1;
        }
        if run_end == index {
            write_elem(child, depth + 1, out);
        } else {
            let mut run = inline_elem(child);
            for sibling in &elem.children[index + 1..=run_end] {
                if let XmlNode::Elem(sibling) = sibling {
                    run.push_str(&inline_elem(sibling));
                }
            }
            write_line(depth + 1, &run, out);
        }
        index = run_end + 1;
    }
    write_line(depth, &elem.close, out);
}

/// The element and everything it holds, on one line.
fn inline_elem(elem: &XmlElem) -> String {
    if elem.close.is_empty() {
        return elem.open.clone();
    }
    let mut out = elem.open.clone();
    for child in &elem.children {
        out.push_str(&match child {
            XmlNode::Text(text) | XmlNode::Block(text) => text.clone(),
            XmlNode::Elem(child) => inline_elem(child),
        });
    }
    out.push_str(&elem.close);
    out
}

fn write_line(depth: usize, text: &str, out: &mut String) {
    if text.is_empty() {
        return;
    }
    out.push_str(&"  ".repeat(depth));
    out.push_str(text);
    out.push('\n');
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
    Some(paths.split('|').filter(|path| !path.is_empty()).collect())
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
            validate(
                BodyKind::Xml,
                "<?xml version=\"1.0\"?><a><!-- c --><b/></a>"
            ),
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

    #[test]
    fn format_xml_keeps_same_name_siblings_on_one_line() {
        let xml = "<list>\n  <item>1</item>\n  <item>2</item>\n</list>\n";
        assert_eq!(
            format_xml(xml).as_deref(),
            Some("<list>\n  <item>1</item><item>2</item>\n</list>")
        );
        // Different names each get their own line.
        assert_eq!(
            format_xml("<note><to>a</to><from>b</from></note>").as_deref(),
            Some("<note>\n  <to>a</to>\n  <from>b</from>\n</note>")
        );
        // The children of a shared line stay inline with it.
        assert_eq!(
            format_xml("<a><b><x>1</x><x>2</x></b><b><x>3</x></b></a>").as_deref(),
            Some("<a>\n  <b><x>1</x><x>2</x></b><b><x>3</x></b>\n</a>")
        );
    }

    #[test]
    fn format_xml_indents_and_keeps_declarations() {
        let xml =
            "<?xml version=\"1.0\"?>\n<note to=\"a\">\n  <body>hello\nworld</body>\n</note>\n";
        assert_eq!(
            format_xml(xml).as_deref(),
            Some("<?xml version=\"1.0\"?>\n<note to=\"a\">\n  <body>hello world</body>\n</note>")
        );
        // A value keeps the spaces inside its quotes; a tag written across
        // lines lands on one line.
        assert_eq!(
            format_xml("<note\n  to=\"a  b\"\n  from=\"c\">x</note>").as_deref(),
            Some("<note to=\"a  b\" from=\"c\">x</note>")
        );
        // Comments and CDATA keep their content, and a `>` inside them does
        // not end them early.
        let comment = "<!-- a > b\nmultiline -->\n<a/>";
        assert_eq!(format_xml(comment).as_deref(), Some(comment.trim_end()));
        let cdata = "<a><![CDATA[x > y\nz]]></a>";
        assert_eq!(format_xml(cdata).as_deref(), Some(cdata));
        assert_eq!(format_xml("<a/>").as_deref(), Some("<a/>"));
    }

    #[test]
    fn format_xml_needs_a_complete_tag() {
        assert_eq!(format_xml("<a"), None);
        assert_eq!(format_xml("plain text"), None);
        assert_eq!(format_xml("<!-- x"), None);
        assert_eq!(format_xml("<a><b></a></b>"), None);
        assert_eq!(format_xml("</a>"), None);
    }
}
