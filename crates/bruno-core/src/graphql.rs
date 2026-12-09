//! GraphQL schema introspection and the small docs model behind the app's
//! schema browser.
//!
//! After a GraphQL request succeeds, the app sends the standard introspection
//! query to the same endpoint and renders the returned schema as a searchable
//! type/field listing.

use anyhow::{anyhow, Context, Result};

use crate::http::{HttpOptions, PreparedBody, PreparedRequest};

/// The standard introspection query, without deprecated-specific details.
pub const INTROSPECTION_QUERY: &str = r#"query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
  }
}

fragment FullType on __Type {
  kind
  name
  description
  fields(includeDeprecated: true) {
    name
    description
    args { ...InputValue }
    type { ...TypeRef }
  }
  inputFields { ...InputValue }
  enumValues(includeDeprecated: true) { name description }
  interfaces { ...TypeRef }
}

fragment InputValue on __InputValue {
  name
  description
  type { ...TypeRef }
  defaultValue
}

fragment TypeRef on __Type {
  kind
  name
  ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } }
}"#;

/// An introspected schema.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GqlSchema {
    pub query_type: Option<String>,
    pub mutation_type: Option<String>,
    pub subscription_type: Option<String>,
    pub types: Vec<GqlType>,
}

impl GqlSchema {
    /// The root type (query/mutation/subscription) with the given name.
    pub fn root(&self, name: &Option<String>) -> Option<&GqlType> {
        let name = name.as_ref()?;
        self.types.iter().find(|ty| &ty.name == name)
    }
}

/// One type of the schema: an object, scalar, enum, input object, and so on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GqlType {
    pub kind: String,
    pub name: String,
    pub description: Option<String>,
    /// Output fields of objects and interfaces.
    pub fields: Vec<GqlField>,
    /// Input fields of input objects.
    pub input_fields: Vec<GqlField>,
    /// Values of enums.
    pub enum_values: Vec<String>,
}

/// One output or input field of a type.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GqlField {
    pub name: String,
    pub description: Option<String>,
    /// The referenced type, rendered like `[String!]!`.
    pub type_ref: String,
    pub args: Vec<GqlInputValue>,
}

/// One argument or input field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GqlInputValue {
    pub name: String,
    pub description: Option<String>,
    pub type_ref: String,
    pub default_value: Option<String>,
}

/// Sends the introspection query to the endpoint and parses the schema.
pub fn introspect(
    url: &str,
    headers: &[(String, String)],
    options: &HttpOptions,
) -> Result<GqlSchema> {
    let mut request = PreparedRequest::new("POST", url);
    for (name, value) in headers {
        let lower = name.to_ascii_lowercase();
        if lower == "content-type" || lower == "content-length" {
            continue;
        }
        request.header(name, value);
    }
    // Mirrors the official app: reuse the sent headers (they already carry
    // auth) and post a JSON body with only the query.
    request.header("accept", "application/json");
    request.header("content-type", "application/json");
    request.body = PreparedBody::Text(
        serde_json::json!({ "query": INTROSPECTION_QUERY })
            .to_string()
            .into_bytes(),
    );
    let response = crate::http::send(&request, options)?;
    if !(200..300).contains(&response.status) {
        return Err(anyhow!(
            "introspection query returned HTTP {}",
            response.status
        ));
    }
    parse_introspection(&response.text)
}

/// Parses an introspection response (the `data` envelope is optional).
pub fn parse_introspection(text: &str) -> Result<GqlSchema> {
    let json: serde_json::Value =
        serde_json::from_str(text).context("parsing the introspection response as JSON")?;
    let envelope = json.get("data").unwrap_or(&json);
    let schema = envelope
        .get("__schema")
        .ok_or_else(|| anyhow!("the response has no __schema"))?;
    let type_name = |value: Option<&serde_json::Value>| -> Option<String> {
        value
            .and_then(|value| value.get("name"))
            .and_then(|name| name.as_str())
            .map(str::to_string)
    };
    let mut parsed = GqlSchema {
        query_type: type_name(schema.get("queryType")),
        mutation_type: type_name(schema.get("mutationType")),
        subscription_type: type_name(schema.get("subscriptionType")),
        types: Vec::new(),
    };
    let empty = Vec::new();
    let types = schema
        .get("types")
        .and_then(|types| types.as_array())
        .unwrap_or(&empty);
    for ty in types {
        let name = ty
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or_default()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let fields_json = ty
            .get("fields")
            .and_then(|fields| fields.as_array())
            .unwrap_or(&empty);
        let mut fields = Vec::new();
        for field in fields_json {
            fields.push(parse_field(field));
        }
        let input_json = ty
            .get("inputFields")
            .and_then(|fields| fields.as_array())
            .unwrap_or(&empty);
        let mut input_fields = Vec::new();
        for field in input_json {
            input_fields.push(parse_field(field));
        }
        let enum_values = ty
            .get("enumValues")
            .and_then(|values| values.as_array())
            .unwrap_or(&empty)
            .iter()
            .filter_map(|value| value.get("name"))
            .filter_map(|name| name.as_str())
            .map(str::to_string)
            .collect();
        parsed.types.push(GqlType {
            kind: ty
                .get("kind")
                .and_then(|kind| kind.as_str())
                .unwrap_or_default()
                .to_string(),
            name,
            description: ty
                .get("description")
                .and_then(|value| value.as_str())
                .map(str::to_string),
            fields,
            input_fields,
            enum_values,
        });
    }
    Ok(parsed)
}

fn parse_field(field: &serde_json::Value) -> GqlField {
    let empty = Vec::new();
    GqlField {
        name: field
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or_default()
            .to_string(),
        description: field
            .get("description")
            .and_then(|value| value.as_str())
            .map(str::to_string),
        type_ref: render_type_ref(&field.get("type").cloned().unwrap_or_default()),
        args: field
            .get("args")
            .and_then(|args| args.as_array())
            .unwrap_or(&empty)
            .iter()
            .map(|arg| GqlInputValue {
                name: arg
                    .get("name")
                    .and_then(|name| name.as_str())
                    .unwrap_or_default()
                    .to_string(),
                description: arg
                    .get("description")
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
                type_ref: render_type_ref(&arg.get("type").cloned().unwrap_or_default()),
                default_value: arg
                    .get("defaultValue")
                    .and_then(|value| value.as_str())
                    .map(str::to_string),
            })
            .collect(),
    }
}

/// Renders nested `__Type` refs the way GraphQL prints them: `[String!]!`.
fn render_type_ref(value: &serde_json::Value) -> String {
    let kind = value
        .get("kind")
        .and_then(|kind| kind.as_str())
        .unwrap_or("");
    match kind {
        "NON_NULL" => format!(
            "{}!",
            render_type_ref(&value.get("ofType").cloned().unwrap_or_default())
        ),
        "LIST" => format!(
            "[{}]",
            render_type_ref(&value.get("ofType").cloned().unwrap_or_default())
        ),
        _ => value
            .get("name")
            .and_then(|name| name.as_str())
            .unwrap_or(kind)
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_small_schema() {
        let text = r#"{
          "data": {
            "__schema": {
              "queryType": { "name": "QueryRoot" },
              "mutationType": null,
              "subscriptionType": null,
              "types": [
                {
                  "kind": "OBJECT",
                  "name": "QueryRoot",
                  "fields": [
                    {
                      "name": "user",
                      "args": [
                        { "name": "id", "type": { "kind": "NON_NULL", "name": null, "ofType": { "kind": "SCALAR", "name": "ID" } }, "defaultValue": null }
                      ],
                      "type": { "kind": "LIST", "name": null, "ofType": { "kind": "OBJECT", "name": "User" } }
                    }
                  ],
                  "inputFields": [],
                  "enumValues": [],
                  "interfaces": []
                },
                { "kind": "OBJECT", "name": "User", "fields": [], "inputFields": [], "enumValues": [], "interfaces": [] },
                { "kind": "ENUM", "name": "Role", "fields": null, "inputFields": [], "enumValues": [{ "name": "ADMIN" }, { "name": "USER" }], "interfaces": [] }
              ]
            }
          }
        }"#;
        let schema = parse_introspection(text).unwrap();
        assert_eq!(schema.query_type.as_deref(), Some("QueryRoot"));
        assert_eq!(schema.types.len(), 3);
        let query = schema
            .types
            .iter()
            .find(|ty| ty.name == "QueryRoot")
            .unwrap();
        let field = &query.fields[0];
        assert_eq!(field.name, "user");
        assert_eq!(field.type_ref, "[User]");
        assert_eq!(field.args[0].type_ref, "ID!");
        let role = schema.types.iter().find(|ty| ty.name == "Role").unwrap();
        assert_eq!(
            role.enum_values,
            vec!["ADMIN".to_string(), "USER".to_string()]
        );
    }

    #[test]
    fn renders_nested_type_refs() {
        let value = serde_json::json!({
            "kind": "NON_NULL",
            "name": null,
            "ofType": {
                "kind": "LIST",
                "name": null,
                "ofType": { "kind": "SCALAR", "name": "String" }
            }
        });
        assert_eq!(render_type_ref(&value), "[String]!");
    }
}
