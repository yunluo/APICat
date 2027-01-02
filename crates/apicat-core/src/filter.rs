//! Response filters: JSONPath over JSON bodies and XPath over XML bodies.

use serde_json::Value;

/// Evaluates `path` as JSONPath over `json` and returns the selected values
/// as a pretty-printed JSON array, matching the official response filter
/// (`jsonpath-plus` returns an array, then `safeStringifyJSON(..., true)`).
///
/// Returns `None` when the path is invalid, so the caller can keep showing
/// the unfiltered response as the official code does on a filter error.
pub fn filter_json(json: &Value, path: &str) -> Option<String> {
    let selected = jsonpath_lib::select(json, path).ok()?;
    serde_json::to_string_pretty(&selected).ok()
}

/// The scalar type an XPath expression evaluated to, so assertions keep the
/// right comparison type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XPathKind {
    String,
    Number,
    Boolean,
}

/// The namespace bindings declared in an XML document, so prefixed XPath
/// expressions resolve the way they do in the source. Default namespaces get
/// synthetic `d0`, `d1`, ... prefixes in document order, matching
/// [`default_namespace_prefix`].
pub fn xpath_namespaces(doc: &roxmltree::Document<'_>) -> xpath::Namespaces {
    let mut namespaces = xpath::Namespaces::new();
    let mut defaults: Vec<String> = Vec::new();
    for node in doc.descendants().filter(|node| node.is_element()) {
        for declaration in node.namespaces() {
            match declaration.name() {
                Some(prefix) if prefix != "xml" && prefix != "xmlns" => {
                    // The outermost declaration wins when a prefix is rebound
                    // in a nested scope, since one XPath context can only bind
                    // a prefix once.
                    if namespaces.get(prefix).is_none() {
                        namespaces.insert(prefix.to_string(), declaration.uri().to_string());
                    }
                }
                None if !declaration.uri().is_empty()
                    && !defaults.iter().any(|uri| uri == declaration.uri()) =>
                {
                    defaults.push(declaration.uri().to_string());
                }
                _ => {}
            }
        }
    }
    for (index, uri) in defaults.iter().enumerate() {
        namespaces.insert(format!("d{index}"), uri.clone());
    }
    namespaces
}

/// The prefix generated for the default namespace `uri`: `d0`, `d1`, ... in
/// the order the default namespace declarations first appear.
pub fn default_namespace_prefix(doc: &roxmltree::Document<'_>, uri: &str) -> String {
    let mut defaults: Vec<&str> = Vec::new();
    for node in doc.descendants().filter(|node| node.is_element()) {
        for declaration in node.namespaces() {
            if declaration.name().is_none()
                && !declaration.uri().is_empty()
                && !defaults.contains(&declaration.uri())
            {
                defaults.push(declaration.uri());
            }
        }
    }
    defaults
        .iter()
        .position(|candidate| *candidate == uri)
        .map(|index| format!("d{index}"))
        .unwrap_or_default()
}

/// Evaluates `expression` over `xml` as the string-value used by
/// `res.xpath(...)` assertions and captures.
pub fn xpath_typed(xml: &str, expression: &str) -> Option<(String, XPathKind)> {
    let document = xpath::Document::parse(xml).ok()?;
    let namespaces = xpath_namespaces(document.as_roxmltree());
    let compiled = xpath::XPath::compile_with(expression, &namespaces).ok()?;
    let value = compiled.evaluate(&document).ok()?;
    // An empty node-set means the path is missing, like an undefined JSON
    // field, rather than an empty string that `isDefined` would accept.
    if matches!(&value, xpath::Value::Nodes(nodes) if nodes.is_empty()) {
        return None;
    }
    let kind = match &value {
        xpath::Value::Number(_) => XPathKind::Number,
        xpath::Value::Boolean(_) => XPathKind::Boolean,
        xpath::Value::Nodes(_) | xpath::Value::String(_) => XPathKind::String,
    };
    Some((value.to_xpath_string(), kind))
}

/// Evaluates `expression` as XPath 1.0 over `xml` and returns the selected
/// result for the XML response view: matched elements/comments/PIs keep their
/// XML source (re-indented with the same formatter as the response body),
/// attributes keep their `name="value"` source, text nodes return their text
/// and scalar results use the XPath string conversion.
///
/// Returns `None` when the document or expression is invalid, so the caller
/// can keep showing the unfiltered response.
pub fn filter_xml(xml: &str, expression: &str) -> Option<String> {
    let document = xpath::Document::parse(xml).ok()?;
    let namespaces = xpath_namespaces(document.as_roxmltree());
    let compiled = xpath::XPath::compile_with(expression, &namespaces).ok()?;
    let value = compiled.evaluate(&document).ok()?;
    let output = match value {
        xpath::Value::Nodes(nodes) => {
            let mut parts = Vec::with_capacity(nodes.len());
            let mut all_markup = true;
            for node in &nodes {
                match node.node_type() {
                    xpath::NodeType::Element
                    | xpath::NodeType::Comment
                    | xpath::NodeType::ProcessingInstruction
                    | xpath::NodeType::Root => {
                        let raw = node
                            .as_node()
                            .and_then(|node| xml.get(node.range()))
                            .unwrap_or("");
                        let raw = if raw.is_empty() && node.node_type() == xpath::NodeType::Root {
                            xml
                        } else {
                            raw
                        };
                        parts.push(raw.trim().to_string());
                    }
                    xpath::NodeType::Attribute => {
                        let raw = node
                            .attribute()
                            .map(|attribute| {
                                xml.get(attribute.range())
                                    .map(str::to_string)
                                    .unwrap_or_else(|| {
                                        format!("{}=\"{}\"", attribute.name(), attribute.value())
                                    })
                            })
                            .unwrap_or_default();
                        parts.push(raw);
                    }
                    xpath::NodeType::Namespace => {
                        all_markup = false;
                        if let Some((prefix, uri)) = node.namespace() {
                            match prefix {
                                Some(prefix) => parts.push(format!("xmlns:{prefix}=\"{uri}\"")),
                                None => parts.push(format!("xmlns=\"{uri}\"")),
                            }
                        }
                    }
                    xpath::NodeType::Text => {
                        all_markup = false;
                        parts.push(node.string_value().into_owned());
                    }
                }
            }
            let joined = parts.join("\n");
            if all_markup && !joined.is_empty() {
                crate::body::format_xml(&joined).unwrap_or(joined)
            } else {
                joined
            }
        }
        other => other.to_xpath_string(),
    };
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn jsonpath_returns_a_pretty_printed_array_like_official() {
        let data = json!({
            "users": [
                { "name": "John", "age": 30 },
                { "name": "Jane", "age": 25 }
            ]
        });
        assert_eq!(
            filter_json(&data, "$.users[0].name").as_deref(),
            Some("[\n  \"John\"\n]")
        );
        assert_eq!(
            filter_json(&data, "$..name").as_deref(),
            Some("[\n  \"John\",\n  \"Jane\"\n]")
        );
        assert_eq!(
            filter_json(&data, "$.users[?(@.age < 28)].name").as_deref(),
            Some("[\n  \"Jane\"\n]")
        );
        assert_eq!(filter_json(&data, "$.missing").as_deref(), Some("[]"));
        assert_eq!(filter_json(&data, "$.users["), None);
    }

    #[test]
    fn jsonpath_matches_the_official_store_examples() {
        let data = json!({
            "store": {
                "books": [
                    { "author": "A", "price": 8.95 },
                    { "author": "B", "price": 12.99 }
                ],
                "bicycle": { "price": 19.95 }
            }
        });
        assert_eq!(
            filter_json(&data, "$.store.books..author").as_deref(),
            Some("[\n  \"A\",\n  \"B\"\n]")
        );
        assert_eq!(
            filter_json(&data, "$..books[?(@.price < 10)].price").as_deref(),
            Some("[\n  8.95\n]")
        );
    }

    #[test]
    fn xpath_resolves_namespaces_declared_in_the_document() {
        let xml = r#"<feed xmlns="urn:atom" xmlns:dc="urn:dc"><entry><dc:title>One</dc:title></entry></feed>"#;
        assert_eq!(
            filter_xml(xml, "/d0:feed/d0:entry/dc:title/text()").as_deref(),
            Some("One")
        );
        assert_eq!(
            filter_xml(xml, "//dc:title").as_deref(),
            Some("<dc:title>One</dc:title>")
        );
        let (value, kind) = xpath_typed(xml, "/d0:feed/d0:entry/dc:title").expect("typed value");
        assert_eq!(value, "One");
        assert_eq!(kind, XPathKind::String);
        // XPath 1.0 unprefixed name tests match the null namespace only.
        assert_eq!(filter_xml(xml, "/feed/entry"), Some(String::new()));
        assert_eq!(xpath_typed(xml, "/feed"), None);
    }

    #[test]
    fn xpath_returns_formatted_nodes_attributes_text_and_scalars() {
        let xml = "<store><books><book id=\"1\"><author>A</author></book>\
                   <book id=\"2\"><author>B</author></book></books></store>";
        assert_eq!(
            filter_xml(xml, "/store/books//author").as_deref(),
            Some("<author>A</author>\n<author>B</author>")
        );
        assert_eq!(
            filter_xml(xml, "//book/@id").as_deref(),
            Some("id=\"1\"\nid=\"2\"")
        );
        assert_eq!(filter_xml(xml, "//author/text()").as_deref(), Some("A\nB"));
        assert_eq!(filter_xml(xml, "count(//book)").as_deref(), Some("2"));
        assert_eq!(
            filter_xml(xml, "string(//book[1]/author)").as_deref(),
            Some("A")
        );
        assert_eq!(filter_xml(xml, "//missing").as_deref(), Some(""));
        assert_eq!(filter_xml(xml, "//book["), None);
        assert_eq!(filter_xml("<store>", "//book"), None);
    }
}
