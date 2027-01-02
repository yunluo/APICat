//! Response field discovery for the response pane's extract/assert helper.
//!
//! Flattens a JSON or XML response into selectable fields. Each field carries
//! the expression the runner understands (`res.body...` or `res.xpath(...)`),
//! the default assertion row, and a variable expression for post-response
//! captures.

use serde_json::Value;

/// How many fields one response may list.
const MAX_FIELDS: usize = 2000;
/// Longest preview text shown for a value.
const PREVIEW_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponseField {
    /// The path shown in the picker, e.g. `users[0].name` or `/catalog/book`.
    pub path: String,
    /// The assertion expression, e.g. `res.body.users[0].name` or
    /// `res.xpath(/catalog/book)`.
    pub expression: String,
    /// The post-response variable expression, e.g. `$res.body.users[0].name`.
    pub variable: String,
    /// Short preview of the field's value.
    pub value: String,
    /// Default assertion value for the assertion table, e.g. `eq 200`,
    /// `isNull`, `isArray`.
    pub assertion: String,
    /// JSON or XML node kind.
    pub kind: &'static str,
}

impl ResponseField {
    fn new(
        path: String,
        expression: String,
        value: String,
        assertion: String,
        kind: &'static str,
    ) -> Self {
        Self {
            path,
            variable: format!("${expression}"),
            expression,
            value,
            assertion,
            kind,
        }
    }
}

/// Flattens a JSON value into selectable fields. The root itself is skipped
/// for objects and arrays; a scalar root gets a single `res.body` field.
pub fn json_fields(root: &Value) -> Vec<ResponseField> {
    let mut fields = Vec::new();
    match root {
        Value::Object(_) | Value::Array(_) => collect_json(root, "", &mut fields),
        _ => {
            let preview = preview(&value_text(root));
            fields.push(ResponseField::new(
                "body".to_string(),
                "res.body".to_string(),
                preview,
                value_assertion(root),
                json_kind(root),
            ));
        }
    }
    fields
}

fn collect_json(value: &Value, path: &str, fields: &mut Vec<ResponseField>) {
    if fields.len() >= MAX_FIELDS {
        return;
    }
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                if fields.len() >= MAX_FIELDS {
                    break;
                }
                let child_path = object_child(path, key);
                push_json(child, &child_path, fields);
                if child.is_object() || child.is_array() {
                    collect_json(child, &child_path, fields);
                }
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                if fields.len() >= MAX_FIELDS {
                    break;
                }
                let child_path = format!("{path}[{index}]");
                push_json(child, &child_path, fields);
                if child.is_object() || child.is_array() {
                    collect_json(child, &child_path, fields);
                }
            }
        }
        _ => {}
    }
}

fn push_json(value: &Value, path: &str, fields: &mut Vec<ResponseField>) {
    let expression = format!("res.body.{path}");
    fields.push(ResponseField::new(
        path.to_string(),
        expression,
        preview(&value_text(value)),
        value_assertion(value),
        json_kind(value),
    ));
}

fn object_child(parent: &str, key: &str) -> String {
    let simple = !key.is_empty()
        && key
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-');
    if simple {
        if parent.is_empty() {
            key.to_string()
        } else {
            format!("{parent}.{key}")
        }
    } else if key.contains([']', '[', '"', '\'', '\\']) {
        // A key with bracket or quote characters is written as a quoted
        // bracket segment, which the resolver reads back with escapes.
        let escaped = key.replace('\\', "\\\\").replace('"', "\\\"");
        format!("{parent}[\"{escaped}\"]")
    } else {
        // The path resolver splits dots and brackets; wrapping unusual keys
        // in brackets keeps them as one segment.
        format!("{parent}[{key}]")
    }
}

fn json_kind(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_string(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(items) => format!("[{} items]", items.len()),
        Value::Object(map) => format!("{{{} fields}}", map.len()),
    }
}

fn value_assertion(value: &Value) -> String {
    match value {
        Value::Null => "isNull".to_string(),
        Value::Bool(flag) => format!("eq {flag}"),
        Value::Number(number) => format!("eq {number}"),
        Value::String(text) => format!("eq {}", string_operand(text)),
        Value::Array(_) => "isArray".to_string(),
        Value::Object(_) => "isJson".to_string(),
    }
}

/// The operand an `eq` assertion needs so the runner's template evaluation
/// reads the same text. Strings that look like numbers, booleans or null (or
/// are empty or padded) are quoted, matching `parse_rhs`'s quote stripping.
pub fn string_operand(text: &str) -> String {
    let trimmed = text.trim();
    let needs_quotes = text.is_empty()
        || trimmed != text
        || matches!(trimmed, "true" | "false" | "null")
        || trimmed.parse::<f64>().is_ok()
        || text.contains('\n')
        || text.contains('\r')
        || text.starts_with('"')
        || text.ends_with('"')
        || text.starts_with('\'')
        || text.ends_with('\'');
    if !needs_quotes {
        return text.to_string();
    }
    if !text.contains('"') {
        format!("\"{text}\"")
    } else if !text.contains('\'') {
        format!("'{text}'")
    } else {
        text.to_string()
    }
}

fn preview(text: &str) -> String {
    let one_line = text.replace(['\r', '\n'], " ");
    let mut out: String = one_line.chars().take(PREVIEW_CHARS).collect();
    if one_line.chars().count() > PREVIEW_CHARS {
        out.push('…');
    }
    out
}

/// Flattens an XML document into element and attribute fields. Each element's
/// expression evaluates to its XPath string-value; attributes evaluate to
/// their value.
pub fn xml_fields(xml: &str) -> Vec<ResponseField> {
    let Ok(document) = xpath::Document::parse(xml) else {
        return Vec::new();
    };
    let doc = document.as_roxmltree();
    let root = doc.root_element();
    let mut fields = Vec::new();
    for node in root.descendants() {
        if !node.is_element() {
            continue;
        }
        if fields.len() >= MAX_FIELDS {
            break;
        }
        let path = xml_node_path(doc, &node);
        let text: String = node
            .descendants()
            .filter(|child| child.is_text())
            .filter_map(|child| child.text())
            .collect();
        let has_children = node.children().any(|child| child.is_element());
        let assertion = if has_children {
            if text.trim().is_empty() {
                "isDefined".to_string()
            } else {
                "isNotEmpty".to_string()
            }
        } else {
            format!("eq {}", string_operand(&text))
        };
        let expression = format!("res.xpath({path})");
        fields.push(ResponseField::new(
            path.clone(),
            expression,
            preview(&text),
            assertion,
            "element",
        ));
        for attribute in node.attributes() {
            if fields.len() >= MAX_FIELDS {
                break;
            }
            let attribute_path = format!("{path}/@{}", xml_attribute_name(doc, &attribute));
            let expression = format!("res.xpath({attribute_path})");
            fields.push(ResponseField::new(
                attribute_path,
                expression,
                preview(attribute.value()),
                format!("eq {}", string_operand(attribute.value())),
                "attribute",
            ));
        }
    }
    fields
}

/// The name an attribute has in an XPath step: prefixed when it belongs to a
/// namespace, plain otherwise.
fn xml_attribute_name(
    doc: &roxmltree::Document<'_>,
    attribute: &roxmltree::Attribute<'_, '_>,
) -> String {
    let Some(uri) = attribute.namespace() else {
        return attribute.name().to_string();
    };
    let written = doc
        .input_text()
        .get(attribute.range_qname())
        .unwrap_or_default();
    if let Some((prefix, _)) = written.split_once(':') {
        return format!("{prefix}:{}", attribute.name());
    }
    let prefix = doc
        .root_element()
        .lookup_prefix(uri)
        .filter(|prefix| !prefix.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| crate::filter::default_namespace_prefix(doc, uri));
    format!("{prefix}:{}", attribute.name())
}

/// The XPath name of an element: its source prefix when it has one, a
/// generated prefix for a default namespace, and its local name otherwise.
fn xml_element_name(doc: &roxmltree::Document<'_>, element: &roxmltree::Node<'_, '_>) -> String {
    let name = element.tag_name();
    let Some(uri) = name.namespace().filter(|uri| !uri.is_empty()) else {
        return name.name().to_string();
    };
    let written = doc
        .input_text()
        .get(element.range())
        .unwrap_or_default()
        .strip_prefix('<')
        .unwrap_or_default();
    let written = written
        .split(|ch: char| ch.is_whitespace() || ch == '>' || ch == '/')
        .next()
        .unwrap_or_default();
    if let Some((prefix, local)) = written.split_once(':') {
        if local == name.name() && element.lookup_namespace_uri(Some(prefix)) == Some(uri) {
            return format!("{prefix}:{}", name.name());
        }
    }
    if written == name.name() && element.default_namespace() == Some(uri) {
        let prefix = crate::filter::default_namespace_prefix(doc, uri);
        return format!("{prefix}:{}", name.name());
    }
    let prefix = element
        .namespaces()
        .filter(|declaration| declaration.uri() == uri)
        .filter_map(|declaration| declaration.name())
        .next()
        .map(str::to_string)
        .unwrap_or_else(|| crate::filter::default_namespace_prefix(doc, uri));
    format!("{prefix}:{}", name.name())
}

fn xml_node_path(doc: &roxmltree::Document<'_>, node: &roxmltree::Node<'_, '_>) -> String {
    let mut parts = Vec::new();
    let mut current = Some(*node);
    while let Some(element) = current {
        if element.is_element() {
            let name = xml_element_name(doc, &element);
            let local = element.tag_name().name();
            let namespace = element.tag_name().namespace();
            let same_name = |child: &roxmltree::Node<'_, '_>| {
                child.is_element()
                    && child.tag_name().name() == local
                    && child.tag_name().namespace() == namespace
            };
            let siblings = element
                .parent()
                .map(|parent| parent.children().filter(same_name).count())
                .unwrap_or(1);
            if siblings > 1 {
                let index = element
                    .prev_siblings()
                    // The iterator starts at the node itself.
                    .skip(1)
                    .filter(same_name)
                    .count()
                    + 1;
                parts.push(format!("{name}[{index}]"));
            } else {
                parts.push(name);
            }
        }
        current = element.parent();
    }
    parts.reverse();
    format!("/{}", parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flattens_json_with_paths_assertions_and_variables() {
        let value = json!({
            "user": {"id": 7, "name": "Ada", "active": true, "note": null},
            "items": [{"sku": "A-1"}],
            "odd.key": "x"
        });
        let fields = json_fields(&value);
        let id = fields
            .iter()
            .find(|field| field.path == "user.id")
            .expect("user.id");
        assert_eq!(id.expression, "res.body.user.id");
        assert_eq!(id.variable, "$res.body.user.id");
        assert_eq!(id.assertion, "eq 7");
        let name = fields
            .iter()
            .find(|field| field.path == "user.name")
            .expect("name");
        assert_eq!(name.assertion, "eq Ada");
        let note = fields
            .iter()
            .find(|field| field.path == "user.note")
            .expect("note");
        assert_eq!(note.assertion, "isNull");
        let sku = fields
            .iter()
            .find(|field| field.path == "items[0].sku")
            .expect("sku");
        assert_eq!(sku.expression, "res.body.items[0].sku");
        let odd = fields
            .iter()
            .find(|field| field.path == "[odd.key]")
            .expect("odd key");
        assert_eq!(odd.expression, "res.body.[odd.key]");
    }

    #[test]
    fn string_operands_keep_ambiguous_values_quoted() {
        assert_eq!(string_operand("hello"), "hello");
        assert_eq!(string_operand("123"), "\"123\"");
        assert_eq!(string_operand(""), "\"\"");
        assert_eq!(string_operand("true"), "\"true\"");
        assert_eq!(string_operand("hello world"), "hello world");
    }

    #[test]
    fn flattens_xml_elements_attributes_and_paths() {
        let xml = r#"<catalog><book id="b1"><title>A</title></book><book id="b2"><title>B</title></book></catalog>"#;
        let fields = xml_fields(xml);
        let second = fields
            .iter()
            .find(|field| field.path == "/catalog/book[2]/title")
            .expect("second title");
        assert_eq!(second.expression, "res.xpath(/catalog/book[2]/title)");
        assert_eq!(second.variable, "$res.xpath(/catalog/book[2]/title)");
        assert_eq!(second.assertion, "eq B");
        let attribute = fields
            .iter()
            .find(|field| field.path == "/catalog/book[1]/@id")
            .expect("attribute");
        assert_eq!(attribute.assertion, "eq b1");
        assert_eq!(attribute.kind, "attribute");
    }

    #[test]
    fn xml_namespace_paths_resolve_with_the_document_bindings() {
        let xml = r#"<feed xmlns="urn:atom" xmlns:dc="urn:dc"><entry id="e1"><dc:title>One</dc:title></entry></feed>"#;
        let fields = xml_fields(xml);
        let title = fields
            .iter()
            .find(|field| field.kind == "element" && field.path.ends_with("title"))
            .expect("title field");
        assert_eq!(title.path, "/d0:feed/d0:entry/dc:title");
        assert_eq!(title.expression, "res.xpath(/d0:feed/d0:entry/dc:title)");
        let expression = title
            .expression
            .strip_prefix("res.xpath(")
            .and_then(|rest| rest.strip_suffix(')'))
            .expect("xpath expression");
        let (value, _) = crate::filter::xpath_typed(xml, expression).expect("title resolves");
        assert_eq!(value, "One");
        let attribute = fields
            .iter()
            .find(|field| field.kind == "attribute")
            .expect("attribute field");
        assert_eq!(attribute.path, "/d0:feed/d0:entry/@id");
        assert!(crate::filter::xpath_typed(xml, "/d0:feed/d0:entry/@id").is_some());

        let prefixed = r#"<root xmlns:x="urn:x" x:id="7"><x:item>v</x:item></root>"#;
        let fields = xml_fields(prefixed);
        let attribute = fields
            .iter()
            .find(|field| field.kind == "attribute")
            .expect("prefixed attribute");
        assert_eq!(attribute.path, "/root/@x:id");
        assert_eq!(
            crate::filter::xpath_typed(prefixed, "/root/@x:id"),
            Some(("7".to_string(), crate::filter::XPathKind::String))
        );
        let item = fields
            .iter()
            .find(|field| field.path == "/root/x:item")
            .expect("prefixed element");
        assert_eq!(item.expression, "res.xpath(/root/x:item)");
    }

    #[test]
    fn json_keys_with_brackets_and_quotes_round_trip_through_the_resolver() {
        let value = json!({
            "odd]key": 1,
            "quote\"key": 2,
            "slash\\key": 3,
            "dot.key": 4
        });
        let fields = json_fields(&value);
        for field in &fields {
            let path = field.expression.strip_prefix("res.body.").unwrap_or("body");
            let segments = crate::vars::split_json_path(path);
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            assert!(
                crate::vars::json_path(&value, &refs).is_some(),
                "{} did not resolve",
                field.expression
            );
        }
        let odd = fields
            .iter()
            .find(|field| field.path == "[\"odd]key\"]")
            .expect("bracket key");
        assert_eq!(odd.assertion, "eq 1");
    }

    #[test]
    fn json_paths_resolve_through_the_runner_parser() {
        let value = json!({"items": [{"sku": "A-1"}], "odd.key": "x"});
        let fields = json_fields(&value);
        for field in &fields {
            let path = field.expression.strip_prefix("res.body.").unwrap_or("body");
            let segments = crate::vars::split_json_path(path);
            let refs: Vec<&str> = segments.iter().map(String::as_str).collect();
            assert!(
                crate::vars::json_path(&value, &refs).is_some(),
                "{} did not resolve",
                field.expression
            );
        }
    }
}
