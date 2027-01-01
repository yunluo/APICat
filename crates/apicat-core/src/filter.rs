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

/// Evaluates `expression` over `xml` as the string-value used by
/// `res.xpath(...)` assertions and captures.
pub fn xpath_typed(xml: &str, expression: &str) -> Option<(String, XPathKind)> {
    let document = xpath::Document::parse(xml).ok()?;
    let compiled = xpath::XPath::compile(expression).ok()?;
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
    let compiled = xpath::XPath::compile(expression).ok()?;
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
