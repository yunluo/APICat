//! Markdown and Swagger-format HTML documentation exported from a
//! collection, one folder of it, or one request.
//!
//! The HTML export embeds the swagger-ui-dist build output together with the
//! collection's OpenAPI 3 document, so the page renders like swagger-ui and
//! needs no network access. The Markdown export carries the same information
//! as tables: parameters with an inferred type and their value as the
//! example, the request body, and the saved examples as responses. The
//! folder-level and single-request exports render through a synthesized
//! collection, so all entries share one implementation.

use crate::model::{BodyKind, Collection, Item, ItemKind, KeyValue, Request};
use crate::openapi::{export_openapi_value, inferred_type};

// The swagger-ui-dist 5.36.0 build output, vendored under
// assets/swagger-ui/ (its README names the source tarball and the upgrade
// steps). Embedded at compile time; an inline `<script>` page cannot carry
// `<!--` or a literal `</script`, and in JS strings and regexes `\/` and
// `\!` mean the plain characters, so the escaped bundle behaves the same.
const SWAGGER_UI_BUNDLE: &str = include_str!("../assets/swagger-ui/swagger-ui-bundle.js");
const SWAGGER_UI_CSS: &str = include_str!("../assets/swagger-ui/swagger-ui.css");

/// A copy of the collection carrying just one folder's subtree, for the
/// folder-level exports: the folder becomes the name, its docs the
/// description, and the collection's variables still resolve the base URL.
pub fn folder_export_collection(
    collection: &Collection,
    folder_path: &std::path::Path,
) -> Option<Collection> {
    let folder = collection.find(folder_path)?;
    if !folder.is_folder() {
        return None;
    }
    let mut config = collection.config.clone();
    config.name = folder.name.trim().to_string();
    Some(Collection {
        root: collection.root.clone(),
        config,
        defaults: crate::model::RequestDefaults {
            docs: folder.defaults.docs.clone(),
            ..collection.defaults.clone()
        },
        items: vec![folder.clone()],
        environments: Vec::new(),
    })
}

/// A collection holding just one request, for the request-level exports.
/// The collection's variables still resolve the base URL; its docs do not
/// describe the request, so they stay out.
pub fn request_export_collection(
    name: &str,
    request: &Request,
    collection: &Collection,
) -> Collection {
    let name = name.trim();
    let mut config = collection.config.clone();
    config.name = name.to_string();
    Collection {
        root: collection.root.clone(),
        config,
        defaults: crate::model::RequestDefaults {
            docs: String::new(),
            ..collection.defaults.clone()
        },
        items: vec![Item {
            name: name.to_string(),
            seq: Some(1),
            path: std::path::PathBuf::new(),
            kind: ItemKind::Request,
            defaults: crate::model::RequestDefaults::default(),
            request: Some(request.clone()),
            children: Vec::new(),
        }],
        environments: Vec::new(),
    }
}

/// The requests the exports describe: every non-hidden, non-WebSocket one.
/// The status line of an export names this count, so an export that came out
/// empty (a folder of sockets only) says so.
pub fn exportable_requests(collection: &Collection) -> usize {
    fn count(items: &[Item]) -> usize {
        items
            .iter()
            .filter(|item| !item.name.starts_with('.'))
            .map(|item| match item.kind {
                ItemKind::Folder => count(&item.children),
                ItemKind::Request => {
                    usize::from(
                        item.request
                            .as_ref()
                            .is_some_and(|request| !request.is_websocket()),
                    )
                }
            })
            .sum()
    }
    count(&collection.items)
}

/// The status line every export ends with: the request count tells an
/// all-socket folder's export from an empty one.
pub fn export_status(count: usize, path: &std::path::Path) -> String {
    let noun = if count == 1 { "request" } else { "requests" };
    format!("Exported {count} {noun} to {}", path.display())
}

/// Renders the collection's docs as one Markdown document: the collection is
/// the top heading, folders nest below it and every request contributes its
/// parameter tables, body and saved responses.
pub fn collection_markdown(collection: &Collection) -> String {
    let name = collection.name().trim();
    let mut sections = Vec::new();
    let mut title = format!("# {}", if name.is_empty() { "Collection" } else { name });
    let docs = collection.defaults.docs.trim();
    if !docs.is_empty() {
        title.push_str("\n\n");
        title.push_str(docs);
    }
    sections.push(title);
    for item in &collection.items {
        write_item(item, 2, &mut sections);
    }
    format!("{}\n", sections.join("\n\n"))
}

fn write_item(item: &Item, level: usize, sections: &mut Vec<String>) {
    // Housekeeping folders such as `.bruno` are not part of the API docs.
    if item.name.starts_with('.') {
        return;
    }
    if item.kind == ItemKind::Folder {
        let mut section = format!("{} {}", heading(level), item.name);
        let docs = item.defaults.docs.trim();
        if !docs.is_empty() {
            section.push_str("\n\n");
            section.push_str(docs);
        }
        sections.push(section);
        for child in &item.children {
            write_item(child, level + 1, sections);
        }
        return;
    }
    let Some(request) = &item.request else {
        return;
    };
    let title = if item.name.trim().is_empty() {
        request.name.trim()
    } else {
        item.name.trim()
    };
    // The saved messages belong to the socket's own export; the collection
    // file describes the HTTP API only.
    sections.push(request_section(title, request, level, false));
}

fn heading(level: usize) -> String {
    "#".repeat(level.min(6))
}

/// Renders one request's documentation as a Markdown document: its method
/// and URL, its docs, the parameter tables, the body, the saved responses
/// and the saved socket messages.
pub fn request_markdown(title: &str, request: &Request) -> String {
    format!(
        "{}\n",
        request_section(title, request, 1, true)
    )
}

/// One request's Markdown at `level`: its headings run from there, so the
/// same section serves the standalone export and a nested spot in the
/// collection file.
fn request_section(title: &str, request: &Request, level: usize, messages: bool) -> String {
    let mut sections = Vec::new();
    let mut head = format!(
        "{} {}",
        heading(level),
        if title.trim().is_empty() { "Request" } else { title.trim() }
    );
    let url = request.url.trim();
    if !url.is_empty() {
        head.push_str(&format!(
            "\n\n`{}` `{}`",
            request.method.trim().to_uppercase(),
            url
        ));
    }
    let docs = request.docs.trim();
    if !docs.is_empty() {
        head.push_str("\n\n");
        head.push_str(docs);
    }
    sections.push(head);
    let level = level + 1;
    if let Some(table) = params_markdown("Query parameters", &request.query, level) {
        sections.push(table);
    }
    if let Some(table) = params_markdown("Path parameters", &request.path_params, level) {
        sections.push(table);
    }
    if let Some(table) = params_markdown("Headers", &request.headers, level) {
        sections.push(table);
    }
    if let Some(body) = body_markdown(request, level) {
        sections.push(body);
    }
    if let Some(responses) = responses_markdown(request, level) {
        sections.push(responses);
    }
    if messages {
        if let Some(list) = ws_messages_markdown(request, level) {
            sections.push(list);
        }
    }
    sections.join("\n\n")
}

/// A `## title` table of the enabled rows with an inferred type per row, or
/// `None` when there is none.
fn params_markdown(title: &str, rows: &[KeyValue], level: usize) -> Option<String> {
    let rows: Vec<&KeyValue> = enabled_rows(rows);
    if rows.is_empty() {
        return None;
    }
    let mut table = format!(
        "{} {title}\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n",
        heading(level)
    );
    for row in rows {
        table.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            md_cell(&row.key),
            inferred_type(&row.value),
            md_cell(&row.value),
            md_cell(row.description.as_deref().unwrap_or("")),
        ));
    }
    Some(table.trim_end().to_string())
}

fn enabled_rows(rows: &[KeyValue]) -> Vec<&KeyValue> {
    rows.iter()
        .filter(|row| row.enabled && !row.key.is_empty())
        .collect()
}

/// A Markdown table cell: a carriage return or a line break would end the
/// row, and a pipe would break the table.
fn md_cell(text: &str) -> String {
    text.replace('\r', "")
        .replace('\n', " ")
        .replace('|', "\\|")
}

/// The `## Request body (json)`-style section, or `None` when the request
/// has no body.
fn body_markdown(request: &Request, level: usize) -> Option<String> {
    let head = |label: &str| format!("{} Request body ({label})", heading(level));
    match request.body_kind {
        BodyKind::None => None,
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            let text = request.body_text.trim();
            if text.is_empty() {
                return None;
            }
            let language = match request.body_kind {
                BodyKind::Json => "json",
                BodyKind::Xml => "xml",
                BodyKind::Text => "text",
                _ => "sparql",
            };
            Some(format!(
                "{}\n\n```{language}\n{text}\n```",
                head(language)
            ))
        }
        BodyKind::FormUrlEncoded => {
            if enabled_rows(&request.body_form).is_empty() {
                return None;
            }
            Some(format!(
                "{}\n\n{}",
                head("form-urlencoded"),
                table_markdown(&request.body_form, row_md_cells_form)
            ))
        }
        BodyKind::MultipartForm => {
            if enabled_rows(&request.body_form).is_empty() {
                return None;
            }
            Some(format!(
                "{}\n\n{}",
                head("multipart/form-data"),
                table_markdown(&request.body_form, row_md_cells_multipart)
            ))
        }
        BodyKind::File => {
            let file = request.body_form.iter().find(|row| row.enabled)?;
            let (path, content_type) = crate::body::file_row(file);
            let path = path.trim();
            if path.is_empty() {
                return None;
            }
            Some(match content_type {
                Some(content_type) => format!(
                    "{}\n\n`{path}` ({content_type})",
                    head("file")
                ),
                None => format!("{}\n\n`{path}`", head("file")),
            })
        }
    }
}

/// The saved examples as a `## Responses` section: one summary table row per
/// example, then each example's response headers and body, or `None` when
/// the request has no examples.
fn responses_markdown(request: &Request, level: usize) -> Option<String> {
    if request.examples.is_empty() {
        return None;
    }
    let mut out = format!(
        "{} Responses\n\n| Name | Status | Body type | Description |\n| --- | --- | --- | --- |\n",
        heading(level)
    );
    for (index, example) in request.examples.iter().enumerate() {
        let name = example_label(example, index);
        let status = if example.response.status == 0 {
            "200".to_string()
        } else {
            example.response.status.to_string()
        };
        let status = match example.response.status_text.trim() {
            "" => status,
            text => format!("{status} {text}"),
        };
        let description = example.description.as_deref().unwrap_or("").trim();
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            md_cell(&name),
            md_cell(&status),
            md_cell(example.response.body_type.trim()),
            md_cell(description),
        ));
    }
    for (index, example) in request.examples.iter().enumerate() {
        out.push_str(&format!("\n\n**{}**", example_label(example, index)));
        let headers: Vec<&KeyValue> = enabled_rows(&example.response.headers);
        if !headers.is_empty() {
            out.push_str("\n\n| Header | Value |\n| --- | --- |");
            for row in headers {
                out.push_str(&format!(
                    "\n| {} | {} |",
                    md_cell(&row.key),
                    md_cell(&row.value)
                ));
            }
        }
        let body = example.response.body.trim_end();
        if !body.is_empty() {
            let language = match example.response.body_type.trim().to_ascii_lowercase().as_str() {
                "json" => "json",
                "xml" => "xml",
                _ => "text",
            };
            out.push_str(&format!("\n\n```{language}\n{body}\n```"));
        }
    }
    Some(out)
}

/// An example's name, or a numbered fallback when it has none.
fn example_label(example: &crate::model::RequestExample, index: usize) -> String {
    let name = example.name.trim();
    if name.is_empty() {
        format!("example {}", index + 1)
    } else {
        name.to_string()
    }
}

/// The saved messages of a WebSocket request, one fenced block each, or
/// `None` when the request holds none.
fn ws_messages_markdown(request: &Request, level: usize) -> Option<String> {
    if request.ws_messages.is_empty() {
        return None;
    }
    let mut out = format!("{} Messages", heading(level));
    for (index, message) in request.ws_messages.iter().enumerate() {
        let language = match message.kind.to_ascii_lowercase().as_str() {
            "json" => "json",
            "xml" => "xml",
            _ => "text",
        };
        out.push_str(&format!(
            "\n\n**{}** ({})\n\n```{language}\n{}\n```",
            message.label(index),
            message.kind,
            message.content.trim_end()
        ));
    }
    Some(out)
}

/// The cells of a form row: name, inferred type, value as the example,
/// description.
fn row_md_cells_form(row: &KeyValue) -> Vec<String> {
    vec![
        md_cell(&row.key),
        inferred_type(&row.value).to_string(),
        md_cell(&row.value),
        md_cell(row.description.as_deref().unwrap_or("")),
    ]
}

/// The cells of a multipart row: name, file or inferred text type, the file
/// paths or the text as the example, description.
fn row_md_cells_multipart(row: &KeyValue) -> Vec<String> {
    let value = crate::body::FormValue::of(row);
    let value = match value.content {
        crate::body::FormContent::Text(text) => text.to_string(),
        crate::body::FormContent::Files(paths) => paths.join(", "),
    };
    let kind = if row.kind.as_deref() == Some("file") {
        "file".to_string()
    } else {
        inferred_type(&value).to_string()
    };
    vec![
        md_cell(&row.key),
        kind,
        md_cell(&value),
        md_cell(row.description.as_deref().unwrap_or("")),
    ]
}

/// A table of the enabled rows built through `cells`.
fn table_markdown(rows: &[KeyValue], cells: fn(&KeyValue) -> Vec<String>) -> String {
    let mut table =
        "| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n".to_string();
    for row in enabled_rows(rows) {
        table.push_str(&format!("| {} |\n", cells(row).join(" | ")));
    }
    table.trim_end().to_string()
}

/// Renders a collection as one self-contained Swagger UI page: the
/// swagger-ui-dist assets and the collection's OpenAPI document are inlined,
/// so the page renders and navigates like swagger-ui with no network access.
pub fn swagger_html(collection: &Collection) -> String {
    let name = collection.name().trim();
    let title = escape_html(if name.is_empty() { "Collection" } else { name });
    let spec = export_openapi_value(collection);
    // A `</` in the spec (say, in a doc string) would end our script block;
    // in JSON strings `\/` means the same character, so this rewrite is
    // invisible to the reader.
    let spec_json = serde_json::to_string(&spec)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/");
    let bundle = SWAGGER_UI_BUNDLE
        .replace("</script", "<\\/script")
        .replace("<!--", "<\\!--");
    let css = SWAGGER_UI_CSS
        .replace("/*# sourceMappingURL=swagger-ui.css.map */", "")
        .replace("</style", "<\\/style");
    format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title} — API documentation</title>
<style>
{css}
</style>
</head>
<body>
<div id="swagger-ui"></div>
<script>
{bundle}
</script>
<script>
window.onload = function () {{
  SwaggerUIBundle({{
    spec: {spec_json},
    dom_id: '#swagger-ui',
    deepLinking: true,
    presets: [SwaggerUIBundle.presets.apis],
    layout: 'BaseLayout',
    validatorUrl: null
  }});
}};
</script>
</body>
</html>
"#
    )
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{CollectionConfig, RequestDefaults, RequestExample, WsMessage};

    fn collection(items: Vec<Item>, docs: &str) -> Collection {
        Collection {
            root: std::path::PathBuf::from("."),
            config: CollectionConfig {
                name: "Todo API".to_string(),
                ..CollectionConfig::default()
            },
            defaults: RequestDefaults {
                docs: docs.to_string(),
                ..RequestDefaults::default()
            },
            items,
            environments: Vec::new(),
        }
    }

    fn request_item(name: &str, request: Request) -> Item {
        Item {
            name: name.to_string(),
            seq: Some(1),
            path: std::path::PathBuf::from(format!("{name}.yml")),
            kind: ItemKind::Request,
            defaults: RequestDefaults::default(),
            request: Some(request),
            children: Vec::new(),
        }
    }

    #[test]
    fn exports_collection_folders_and_request_docs() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        request.docs = "Returns every todo.".to_string();
        let mut nested = Request::new("Create todo", "POST");
        nested.url = "{{host}}/todos".to_string();
        nested.docs = "Creates one todo.".to_string();
        let items = vec![
            Item {
                name: "Todos".to_string(),
                seq: Some(1),
                path: "Todos".into(),
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    docs: "Everything about todos.".to_string(),
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![request_item("Create todo", nested)],
            },
            request_item("List todos", request),
        ];
        let markdown = collection_markdown(&collection(items, "The todo service."));
        assert!(markdown.starts_with("# Todo API\n\nThe todo service."));
        assert!(markdown.contains("## Todos\n\nEverything about todos."));
        assert!(markdown.contains("### Create todo\n\n`POST` `{{host}}/todos`\n\nCreates one todo."));
        assert!(markdown.contains("## List todos\n\n`GET` `{{host}}/todos`\n\nReturns every todo."));
        assert!(markdown.ends_with('\n'));
    }

    #[test]
    fn keeps_headings_for_items_without_docs() {
        let request = Request::new("Ping", "GET");
        let markdown = collection_markdown(&collection(vec![request_item("Ping", request)], ""));
        assert_eq!(markdown, "# Todo API\n\n## Ping\n");
    }

    fn sample_request() -> Request {
        let mut request = Request::new("Create todo", "POST");
        request.url = "{{host}}/todos?dry=<run>".to_string();
        request.docs = "Creates one todo.".to_string();
        request.path_params = vec![KeyValue::new("id", "42")];
        let mut off = KeyValue::new("off", "not sent");
        off.enabled = false;
        request.query = vec![KeyValue::new("dry", "<run>"), off];
        let mut header = KeyValue::new("X-Trace", "a|b");
        header.description = Some("tracing".to_string());
        request.headers = vec![header];
        request.body_kind = BodyKind::Json;
        request.body_text = "{\n  \"title\": \"milk\"\n}".to_string();
        request
    }

    #[test]
    fn exports_one_request_as_markdown() {
        let markdown = request_markdown("Create todo", &sample_request());
        assert!(markdown.starts_with("# Create todo\n\n`POST` `{{host}}/todos?dry=<run>`\n\nCreates one todo.\n"));
        assert!(markdown.contains("## Query parameters\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| dry | string | <run> |  |"));
        assert!(!markdown.contains("not sent"), "disabled rows stay out");
        assert!(markdown.contains("## Headers\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| X-Trace | string | a\\|b | tracing |"));
        assert!(markdown.contains("## Path parameters\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| id | integer | 42 |  |"));
        assert!(markdown.contains("## Request body (json)\n\n```json\n{\n  \"title\": \"milk\"\n}\n```"));
        assert!(markdown.ends_with('\n'));

        // An empty title falls back to Request.
        let request = Request::new("", "GET");
        assert!(request_markdown("", &request).starts_with("# Request\n"));
    }

    #[test]
    fn exports_saved_examples_as_responses() {
        let mut request = sample_request();
        let mut ok = RequestExample::default();
        ok.name = "ok".to_string();
        ok.response.status = 200;
        ok.response.status_text = "OK".to_string();
        ok.response.body_type = "text".to_string();
        ok.response.body = "created".to_string();
        let mut denied = RequestExample::default();
        denied.name = "denied".to_string();
        denied.description = Some("no session".to_string());
        denied.response.status = 403;
        denied.response.status_text = "Forbidden".to_string();
        denied.response.body_type = "json".to_string();
        denied.response.headers = vec![KeyValue::new("Content-Type", "application/json")];
        denied.response.body = "{\"error\": \"denied\"}".to_string();
        request.examples = vec![ok, denied];
        let markdown = request_markdown("Create todo", &request);
        assert!(markdown.contains("## Responses\n\n| Name | Status | Body type | Description |\n| --- | --- | --- | --- |\n| ok | 200 OK | text |  |\n| denied | 403 Forbidden | json | no session |"));
        assert!(markdown.contains("**ok**\n\n```text\ncreated\n```"));
        assert!(markdown.contains("**denied**\n\n| Header | Value |\n| --- | --- |\n| Content-Type | application/json |\n\n```json\n{\"error\": \"denied\"}\n```"));

        // The spec export groups the same examples by status code.
        let doc = export_openapi_value(&request_export_collection("Todo", &request, &collection(Vec::new(), "")));
        let responses = &doc["paths"]["/todos"]["post"]["responses"];
        assert_eq!(responses["200"]["description"], "OK");
        assert_eq!(responses["200"]["content"]["application/json"]["example"], "created");
        assert_eq!(responses["403"]["description"], "Forbidden");
    }

    #[test]
    fn groups_same_status_examples_under_a_dropdown() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        let mut first = RequestExample::default();
        first.name = "first page".to_string();
        first.response.status = 200;
        first.response.body = "first body".to_string();
        let mut second = RequestExample::default();
        second.response.status = 200;
        second.response.body = "second body".to_string();
        request.examples = vec![first, second];
        let doc = export_openapi_value(&request_export_collection("Todo", &request, &collection(Vec::new(), "")));
        let media = &doc["paths"]["/todos"]["get"]["responses"]["200"]["content"]["application/json"];
        assert_eq!(media["examples"]["first page"]["value"], "first body");
        assert_eq!(media["examples"]["example 2"]["value"], "second body");
    }

    #[test]
    fn exports_form_bodies_as_tables() {
        let mut request = Request::new("Post form", "POST");
        request.body_kind = BodyKind::FormUrlEncoded;
        let mut row = KeyValue::new("title", "a title");
        row.description = Some("the title".to_string());
        request.body_form = vec![row];
        let markdown = request_markdown("Post form", &request);
        assert!(markdown.contains("## Request body (form-urlencoded)\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| title | string | a title | the title |"));

        let mut upload = KeyValue::new("files", "@file(./a.png|./b.png) @contentType(image/png)");
        upload.kind = Some("file".to_string());
        request.body_kind = BodyKind::MultipartForm;
        request.body_form = vec![KeyValue::new("note", "hi"), upload.clone()];
        let markdown = request_markdown("Upload", &request);
        assert!(markdown.contains("## Request body (multipart/form-data)\n\n| Name | Type | Example | Description |\n| --- | --- | --- | --- |\n| note | string | hi |  |\n| files | file | ./a.png, ./b.png |  |"));

        // The File body takes the first enabled row, so it gets its own.
        request.body_kind = BodyKind::File;
        request.body_form = vec![upload];
        let markdown = request_markdown("Upload", &request);
        assert!(markdown.contains("## Request body (file)\n\n`./a.png` (image/png)"));

        // A form whose every row is disabled has nothing to show.
        let mut off = KeyValue::new("off", "not sent");
        off.enabled = false;
        request.body_kind = BodyKind::FormUrlEncoded;
        request.body_form = vec![off];
        assert!(!request_markdown("Empty form", &request).contains("Request body"));

        // A carriage return must not break the table row.
        request.body_form = vec![KeyValue::new("crlf", "a\r\nb")];
        let markdown = request_markdown("CRLF", &request);
        assert!(markdown.contains("| crlf | string | a b |  |"));

        // No body, no section.
        request.body_kind = BodyKind::None;
        assert!(!request_markdown("Ping", &request).contains("Request body"));
    }

    #[test]
    fn exports_a_swagger_page() {
        let mut request = Request::new("List todos", "GET");
        request.url = "{{host}}/todos".to_string();
        request.docs = "Returns every todo. Reads `</script>` safely.".to_string();
        let mut socket = Request::new_websocket("Chat");
        socket.url = "ws://host/chat".to_string();
        socket.ws_messages = vec![WsMessage::new("hello", "json")];
        let items = vec![request_item("List todos", request), request_item("Chat", socket)];
        let html = swagger_html(&collection(items, "The todo service."));
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("<title>Todo API — API documentation</title>"));
        assert!(html.contains("SwaggerUIBundle({"));
        assert!(html.contains("validatorUrl: null"));
        assert!(html.contains("\"openapi\":\"3.0.0\""));
        assert!(html.contains("\"title\":\"Todo API\""));
        assert!(html.contains(".swagger-ui"), "the stylesheet is inlined");
        // A literal `</script>` in a doc string cannot end the script block.
        assert!(html.contains("<\\/script>` safely"));
        // The socket request has no path to export.
        assert!(!html.contains("\"/chat\""));
    }

    #[test]
    fn synthesizes_folder_and_request_collections() {
        let mut request = Request::new("Create todo", "POST");
        request.url = "{{host}}/todos".to_string();
        let mut socket = Request::new_websocket("Chat");
        socket.url = "ws://host/chat".to_string();
        let mut vars = crate::model::KeyValue::new("host", "https://api.example.com");
        vars.enabled = true;
        let mut outer = collection(
            vec![Item {
                name: "Todos".to_string(),
                seq: Some(1),
                path: "Todos".into(),
                kind: ItemKind::Folder,
                defaults: RequestDefaults {
                    docs: "Everything about todos.".to_string(),
                    ..RequestDefaults::default()
                },
                request: None,
                children: vec![request_item("Create todo", request), request_item("Chat", socket)],
            }],
            "The todo service.",
        );
        outer.defaults.vars_pre = vec![vars];

        let folder = folder_export_collection(&outer, std::path::Path::new("Todos")).unwrap();
        assert_eq!(folder.name(), "Todos");
        assert_eq!(folder.defaults.docs, "Everything about todos.");
        assert_eq!(folder.defaults.vars_pre.len(), 1);
        assert_eq!(exportable_requests(&folder), 1);
        assert_eq!(folder.items.len(), 1);
        assert_eq!(folder.items[0].children.len(), 2);

        assert!(folder_export_collection(&outer, std::path::Path::new("Nope")).is_none());

        let inner = folder.items[0].children[0].request.clone().unwrap();
        let single = request_export_collection("Create todo", &inner, &folder);
        assert_eq!(single.name(), "Create todo");
        assert!(single.defaults.docs.is_empty(), "collection docs do not describe one request");
        assert_eq!(exportable_requests(&single), 1);

        // The sockets stay out of the count that names the export.
        assert_eq!(exportable_requests(&outer), 1);
    }
}
