//! The response pane: body, headers, timeline, tests, events, GraphQL schema.

use super::*;
use bruno_core::highlight::HighlightSpan;
use crate::tabs::{overflow_tabs, response_tabs};

/// The representation the response body is shown in, matching the official
/// response format selector.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResponseFormat {
    Json,
    Html,
    Xml,
    JavaScript,
    Raw,
    Hex,
    Base64,
}

impl ResponseFormat {
    pub(crate) const ALL: [ResponseFormat; 7] = [
        ResponseFormat::Json,
        ResponseFormat::Html,
        ResponseFormat::Xml,
        ResponseFormat::JavaScript,
        ResponseFormat::Raw,
        ResponseFormat::Hex,
        ResponseFormat::Base64,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            ResponseFormat::Json => "JSON",
            ResponseFormat::Html => "HTML",
            ResponseFormat::Xml => "XML",
            ResponseFormat::JavaScript => "JavaScript",
            ResponseFormat::Raw => "Raw",
            ResponseFormat::Hex => "Hex",
            ResponseFormat::Base64 => "Base64",
        }
    }

    /// The format the official client picks for a content type.
    pub(crate) fn for_content_type(content_type: &str) -> Self {
        let content_type = content_type.to_ascii_lowercase();
        if content_type.contains("json") {
            ResponseFormat::Json
        } else if content_type.contains("html") {
            ResponseFormat::Html
        } else if content_type.contains("xml") || content_type.contains("svg") {
            ResponseFormat::Xml
        } else if content_type.contains("javascript") || content_type.contains("ecmascript") {
            ResponseFormat::JavaScript
        } else if content_type.starts_with("image/")
            || content_type.starts_with("audio/")
            || content_type.starts_with("video/")
            || content_type.contains("pdf")
            || content_type.contains("zip")
            || content_type.contains("octet-stream")
        {
            ResponseFormat::Base64
        } else {
            ResponseFormat::Raw
        }
    }

    fn highlight_kind(self) -> highlight::HighlightKind {
        match self {
            ResponseFormat::Json => highlight::HighlightKind::Json,
            ResponseFormat::Html | ResponseFormat::Xml => highlight::HighlightKind::Markup,
            ResponseFormat::JavaScript => highlight::HighlightKind::JavaScript,
            ResponseFormat::Raw | ResponseFormat::Hex | ResponseFormat::Base64 => {
                highlight::HighlightKind::Plain
            }
        }
    }
}

/// The body in `format`, as the editor and the copy/download actions see it.
pub(crate) fn formatted_body(response: &HttpResponse, format: ResponseFormat) -> String {
    match format {
        ResponseFormat::Json => response.pretty_body(),
        ResponseFormat::Html => response.text.clone(),
        ResponseFormat::Xml => {
            let text = response.text.clone();
            crate::request::prettify_xml(&text).unwrap_or(text)
        }
        ResponseFormat::JavaScript | ResponseFormat::Raw => response.text.clone(),
        ResponseFormat::Hex => hex_dump(&response.body),
        ResponseFormat::Base64 => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&response.body)
        }
    }
}

/// A classic 16-bytes-per-line hex dump with an ASCII column.
fn hex_dump(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (row, chunk) in bytes.chunks(16).enumerate() {
        let _ = write!(out, "{:08x}  ", row * 16);
        for column in 0..16 {
            if column == 8 {
                out.push(' ');
            }
            match chunk.get(column) {
                Some(byte) => {
                    let _ = write!(out, "{byte:02x} ");
                }
                None => out.push_str("   "),
            }
        }
        out.push_str(" |");
        for &byte in chunk {
            out.push(if (0x20..0x7f).contains(&byte) {
                byte as char
            } else {
                '.'
            });
        }
        out.push_str("|\n");
    }
    out.trim_end().to_string()
}


pub(crate) fn response_panel(ui: &mut Ui<'_>, editor: &mut Editor, sending: bool) -> ResponseAction {
    let t = ui.theme();
    let mut action = ResponseAction::None;
    let live_events = editor.events.clone();
    let run_events = editor
        .response
        .as_ref()
        .map(|run| run.events.clone())
        .unwrap_or_default();
    let has_events = !run_events.is_empty() || !live_events.is_empty();
    let show_schema = editor.request.body_kind == BodyKind::Graphql;
    let response_image = editor.response_image.clone();
    ui.column()
        .w_fill()
        .h_fill()
        .p(10)
        .gap(6)
        .bg(t.surface)
        .children(|ui| {
            let response_tab = &mut editor.response_tab;
            let response = editor.response.as_ref();
            let mut format = editor.response_format;
            let mut preview = editor.response_preview;
            let has_body = response
                .and_then(|run| run.response.as_ref())
                .is_some_and(|response| !response.body.is_empty() || !response.text.is_empty());
            // Formatting is only needed by the text views: an image preview
            // shows the bitmap without building its base64 copy every frame.
            let needs_text = *response_tab == 0 && (!preview || response_image.is_none());
            let formatted = if needs_text {
                response
                    .and_then(|run| run.response.as_ref())
                    .map(|response| formatted_body(response, format))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let preview_now = preview;
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(tr("Response")).font_bold();
                if sending {
                    ui.text(tr("Sending...")).text_sm().muted();
                }
                if !live_events.is_empty() {
                    ui.text(format_args!("{} events", live_events.len()))
                        .text_sm()
                        .muted();
                }
                if let Some(run) = response {
                    if let Some(status) = run.status {
                        let color = if (200..300).contains(&status) {
                            t.success
                        } else if (400..500).contains(&status) {
                            t.warning
                        } else {
                            t.danger
                        };
                        ui.text(format_args!("{status} {}", run.status_text))
                            .mono()
                            .font_bold()
                            .text_color(color);
                    }
                    ui.text(format_args!("{} ms", run.duration_ms))
                        .text_sm()
                        .muted();
                    ui.text(human_size(run.response_size)).text_sm().muted();
                }
                ui.spacer();
                // The response actions live in the header, as in the official
                // pane, instead of taking a row of their own above the body.
                if *response_tab == 0 && response.is_some() {
                    if has_body {
                        if ui
                            .button("")
                            .icon(IconName::Copy)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Copy response"))
                            .clicked()
                        {
                            if let Some(response) = response.and_then(|run| run.response.as_ref()) {
                                ui.copy_text(formatted_body(response, format));
                            }
                        }
                        if ui
                            .button("")
                            .icon(IconName::Download)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Download response"))
                            .clicked()
                        {
                            if let Some(response) = response.and_then(|run| run.response.as_ref()) {
                                action = ResponseAction::Download(formatted_body(response, format));
                            }
                        }
                    }
                    if !preview_now {
                        ui.text_input(&mut editor.response_search)
                            .placeholder(tr("Filter lines"))
                            .w(160);
                    }
                }
            });
            if let Some(run) = response {
                let tabs = response_tabs(has_events, show_schema);
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.column().w_fill().children(|ui| {
                        overflow_tabs(ui, response_tab, &tabs, 4, |_ui| {});
                    });
                    if *response_tab == 0 {
                        format_selector(ui, &mut format);
                        preview_toggle(ui, &mut preview);
                    }
                });
                if format != editor.response_format {
                    editor.response_format = format;
                    editor.response_expanded.clear();
                }
                if preview != editor.response_preview {
                    editor.response_preview = preview;
                }
                match *response_tab {
                    0 => {
                        response_body(
                            ui,
                            run,
                            &formatted,
                            format,
                            preview,
                            &mut editor.response_expanded,
                            &editor.response_search,
                            response_image.as_ref(),
                        );
                    }
                    1 => response_headers(ui, run),
                    2 => response_timeline(ui, run),
                    3 => response_tests(ui, run),
                    4 => response_events(ui, &run_events),
                    _ => gql_schema_panel(
                        ui,
                        &mut editor.gql_schema_search,
                        editor.gql_schema.as_ref(),
                        editor.gql_schema_error.as_ref(),
                    ),
                }
            } else if has_events || show_schema {
                let tabs = response_tabs(has_events, show_schema);
                overflow_tabs(ui, response_tab, &tabs, 4, |_ui| {});
                if *response_tab == 4 {
                    response_events(ui, &live_events);
                } else {
                    gql_schema_panel(
                        ui,
                        &mut editor.gql_schema_search,
                        editor.gql_schema.as_ref(),
                        editor.gql_schema_error.as_ref(),
                    );
                }
            } else {
                // Empty state with the paper-plane icon and shortcut list,
                // as in the official response pane.
                ui.column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center()
                    .gap(10)
                    .children(|ui| {
                        ui.icon(IconName::Send).size(72).text_color(t.border_strong);
                        ui.spacer();
                        ui.column().gap(12).children(|ui| {
                            for (label, shortcut) in [
                                (tr("Send Request"), "Ctrl + Enter"),
                                (tr("New Request"), "Ctrl + N"),
                                (tr("Edit Environments"), "Ctrl + E"),
                            ] {
                                ui.row().w(320).justify_end().gap(20).children(|ui| {
                                    ui.text(label).text_color(t.muted_foreground);
                                    ui.text(shortcut)
                                        .mono()
                                        .text_color(t.muted_foreground);
                                });
                            }
                        });
                    });
            }
        });
    action
}

/// The GraphQL schema browser built from the introspected schema.
pub(crate) fn gql_schema_panel(
    ui: &mut Ui<'_>,
    search: &mut String,
    schema: Option<&GqlSchema>,
    error: Option<&String>,
) {
    let t = ui.theme();
    if let Some(error) = error {
        ui.text(tr("Failed to load the GraphQL schema."))
            .text_sm()
            .text_color(t.danger);
        ui.text(error.clone()).text_sm().muted();
        return;
    }
    let Some(schema) = schema else {
        ui.text(tr("Send the request to load the GraphQL schema."))
            .text_sm()
            .muted();
        return;
    };
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text_input(search)
            .placeholder(tr("Filter types and fields"))
            .w_fill();
    });
    let filter = search.trim().to_ascii_lowercase();
    let visible = |name: &str| filter.is_empty() || name.to_ascii_lowercase().contains(&filter);
    ui.scroll().h_fill().children(|ui| {
        for (title, root_name) in [
            ("Query", &schema.query_type),
            ("Mutation", &schema.mutation_type),
            ("Subscription", &schema.subscription_type),
        ] {
            let Some(type_def) = schema.root(root_name) else {
                continue;
            };
            let fields: Vec<&GqlField> = type_def
                .fields
                .iter()
                .filter(|field| {
                    visible(&field.name) || field.args.iter().any(|arg| visible(&arg.name))
                })
                .collect();
            if !filter.is_empty() && fields.is_empty() {
                continue;
            }
            ui.text(title).font_bold().text_color(t.accent);
            for field in fields {
                gql_field_line(ui, field);
            }
            ui.separator();
        }
        ui.text(tr("Types")).font_bold();
        let mut shown_any = false;
        for ty in &schema.types {
            let is_root = Some(&ty.name) == schema.query_type.as_ref()
                || Some(&ty.name) == schema.mutation_type.as_ref()
                || Some(&ty.name) == schema.subscription_type.as_ref();
            if is_root {
                continue;
            }
            let type_visible = visible(&ty.name)
                || ty.fields.iter().any(|field| visible(&field.name))
                || ty.input_fields.iter().any(|field| visible(&field.name))
                || ty.enum_values.iter().any(|value| visible(value));
            if !type_visible {
                continue;
            }
            shown_any = true;
            ui.text(format_args!("{} · {}", ty.name, ty.kind))
                .font_bold()
                .text_color(t.accent);
            match ty.kind.as_str() {
                "ENUM" => {
                    for value in &ty.enum_values {
                        ui.text(value.as_str()).mono().text_sm();
                    }
                }
                "INPUT_OBJECT" => {
                    for field in &ty.input_fields {
                        gql_field_line(ui, field);
                    }
                }
                "SCALAR" => {
                    if let Some(description) = &ty.description {
                        ui.text(description.clone()).text_sm().muted();
                    }
                }
                _ => {
                    for field in &ty.fields {
                        gql_field_line(ui, field);
                    }
                }
            }
            ui.separator();
        }
        if !shown_any && !filter.is_empty() {
            ui.text(tr("No types match the filter.")).text_sm().muted();
        }
    });
}

/// One field line in the schema browser: `name(arg: Type = default): ReturnType`.
pub(crate) fn gql_field_line(ui: &mut Ui<'_>, field: &GqlField) {
    let mut line = format!("{}(", field.name);
    for (index, arg) in field.args.iter().enumerate() {
        if index > 0 {
            line.push_str(", ");
        }
        line.push_str(&arg.name);
        line.push_str(": ");
        line.push_str(&arg.type_ref);
        if let Some(default) = &arg.default_value {
            line.push_str(&format!(" = {default}"));
        }
    }
    line.push_str("): ");
    line.push_str(&field.type_ref);
    ui.text(line).mono().text_sm();
}

/// The server-sent events received while the response was streamed.
pub(crate) fn response_events(ui: &mut Ui<'_>, events: &[SseEvent]) {
    let t = ui.theme();
    if events.is_empty() {
        ui.text(tr("No server-sent events yet.")).text_sm().muted();
        return;
    }
    ui.scroll().h_fill().children(|ui| {
        for (index, event) in events.iter().enumerate() {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("#{}", index + 1)).text_sm().muted().w(32);
                ui.text(event.event.as_str())
                    .text_sm()
                    .font_bold()
                    .text_color(t.accent);
                if let Some(id) = event.id.as_ref() {
                    ui.text(format!("id: {id}")).text_sm().muted();
                }
                if let Some(retry) = event.retry {
                    ui.text(format!("retry: {retry}")).text_sm().muted();
                }
            });
            if let Some(comment) = event.comment.as_ref() {
                ui.text(format!(": {comment}")).text_sm().muted();
            }
            if !event.data.is_empty() {
                ui.text(event.data.as_str()).mono().text_sm();
            }
            ui.separator();
        }
    });
}

/// The gutter width for a body with `lines` lines, close to CodeMirror's
/// line-number column.
fn gutter_width(size: f32, lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len() as f32;
    (digits * size * 0.62 + 10.0).max(30.0)
}

/// One numbered line of a response body: the number in the gutter and the
/// highlighted source beside it. The number stays at the top when the line
/// wraps.
fn numbered_line(
    ui: &mut Ui<'_>,
    number: usize,
    spans: &[HighlightSpan],
    t: &Theme,
    gutter: f32,
    line_height: f32,
) {
    ui.row().w_fill().items_start().gap(8).children(|ui| {
        ui.text(format_args!("{number}"))
            .mono()
            .text_color(t.muted_foreground)
            .line_height(line_height)
            .w(gutter);
        ui.rich_text::<()>(|rt| {
            if spans.is_empty() {
                // Keeps an empty line one line tall.
                rt.text(" ");
            } else {
                for span in spans {
                    rt.text(&span.text)
                        .mono()
                        .text_color(crate::code_editor::token_color(t, span.token));
                }
            }
        })
        .line_height(line_height)
        .text_size(t.font_size)
        .w_fill()
        .selectable();
    });
}

/// The response format dropdown, matching the official format selector.
fn format_selector(ui: &mut Ui<'_>, format: &mut ResponseFormat) {
    let trigger = ui
        .button(format.label())
        .small()
        .outline()
        .icon_end(IconName::ChevronDown)
        .response();
    ui.dropdown_menu(&trigger).children(|ui| {
        for (index, option) in ResponseFormat::ALL.iter().enumerate() {
            if index == 4 {
                ui.menu_separator();
            }
            if ui.menu_item(option.label()).clicked() {
                *format = *option;
            }
        }
    });
}

/// Turns the rendered preview on and off, like the official Preview switch.
fn preview_toggle(ui: &mut Ui<'_>, preview: &mut bool) {
    let button = ui
        .button(tr("Preview"))
        .small()
        .icon(if *preview { IconName::EyeOff } else { IconName::Eye });
    let button = if *preview {
        button.primary()
    } else {
        button.outline()
    };
    if button.clicked() {
        *preview = !*preview;
    }
}

/// One row of the JSON preview: a collapsible object or array, or a leaf.
fn json_node(
    ui: &mut Ui<'_>,
    value: &serde_json::Value,
    key: Option<&str>,
    path: &str,
    depth: usize,
    expanded: &mut HashSet<String>,
    t: &Theme,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let indent = depth as f32 * 14.0;
    match value {
        serde_json::Value::Object(map) => {
            let open = depth == 0 || expanded.contains(path);
            let (_, row) = ui
                .row()
                .w_fill()
                .items_center()
                .gap(4)
                .pl(indent)
                .hover(|style| style.bg(t.foreground.alpha(0.04)))
                .children_with_response(|ui| {
                    ui.icon(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(12)
                    .text_color(t.muted_foreground);
                    if let Some(key) = key {
                        ui.text(format_args!("\"{key}\":"))
                            .mono()
                            .text_size(t.font_size)
                            .text_color(t.accent)
                            .truncate();
                    }
                    ui.text(format_args!("{{{}}}", map.len()))
                        .mono()
                        .text_sm()
                        .muted();
                });
            if row.clicked() && depth > 0 {
                if open {
                    expanded.remove(path);
                } else {
                    expanded.insert(path.to_string());
                }
            }
            if open {
                for (child_key, child) in map {
                    let child_path = if path.is_empty() {
                        child_key.clone()
                    } else {
                        format!("{path}/{child_key}")
                    };
                    json_node(
                        ui,
                        child,
                        Some(child_key),
                        &child_path,
                        depth + 1,
                        expanded,
                        t,
                        budget,
                    );
                }
            }
        }
        serde_json::Value::Array(items) => {
            let open = depth == 0 || expanded.contains(path);
            let (_, row) = ui
                .row()
                .w_fill()
                .items_center()
                .gap(4)
                .pl(indent)
                .hover(|style| style.bg(t.foreground.alpha(0.04)))
                .children_with_response(|ui| {
                    ui.icon(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .size(12)
                    .text_color(t.muted_foreground);
                    if let Some(key) = key {
                        ui.text(format_args!("{key}:"))
                            .mono()
                            .text_size(t.font_size)
                            .text_color(t.accent);
                    }
                    ui.text(format_args!("[{}]", items.len()))
                        .mono()
                        .text_sm()
                        .muted();
                });
            if row.clicked() && depth > 0 {
                if open {
                    expanded.remove(path);
                } else {
                    expanded.insert(path.to_string());
                }
            }
            if open {
                for (index, child) in items.iter().enumerate() {
                    let child_path = format!("{path}/{index}");
                    json_node(
                        ui,
                        child,
                        Some(&index.to_string()),
                        &child_path,
                        depth + 1,
                        expanded,
                        t,
                        budget,
                    );
                }
            }
        }
        _ => {
            let (text, color) = match value {
                serde_json::Value::String(value) => (format!("\"{value}\""), t.success),
                serde_json::Value::Number(value) => (value.to_string(), t.warning),
                serde_json::Value::Bool(value) => (value.to_string(), t.danger),
                serde_json::Value::Null => ("null".to_string(), t.danger),
                _ => (String::new(), t.foreground),
            };
            ui.row()
                .w_fill()
                .items_center()
                .gap(4)
                .pl(indent)
                .children(|ui| {
                    ui.row().w(16.0).children(|_| {});
                    if let Some(key) = key {
                        ui.text(format_args!("\"{key}\":"))
                            .mono()
                            .text_size(t.font_size)
                            .text_color(t.accent)
                            .truncate();
                    }
                    ui.text(text)
                        .mono()
                        .text_size(t.font_size)
                        .text_color(color)
                        .truncate();
                });
        }
    }
}

/// The JSON preview: a collapsible tree like the official `react-json-view`.
fn json_preview(
    ui: &mut Ui<'_>,
    body: &str,
    expanded: &mut HashSet<String>,
    t: &Theme,
) {
    match serde_json::from_str::<serde_json::Value>(body) {
        Ok(value) => {
            let mut budget = 4_000;
            json_node(ui, &value, None, "", 0, expanded, t, &mut budget);
            if budget == 0 {
                ui.text("... tree truncated").text_sm().muted();
            }
        }
        Err(error) => {
            ui.text(format_args!("Cannot preview as JSON: {error}"))
                .text_color(t.danger)
                .text_sm();
            ui.separator();
            ui.text(truncate_for_display(body))
                .mono()
                .text_sm()
                .selectable();
        }
    }
}

/// One element of the XML preview.
fn xml_node(
    ui: &mut Ui<'_>,
    node: roxmltree::Node<'_, '_>,
    depth: usize,
    path: &str,
    expanded: &mut HashSet<String>,
    t: &Theme,
    budget: &mut usize,
) {
    if *budget == 0 {
        return;
    }
    *budget -= 1;
    let indent = depth as f32 * 14.0;
    let children: Vec<_> = node.children().filter(|child| child.is_element()).collect();
    let text = node
        .children()
        .filter(|child| child.is_text())
        .filter_map(|child| child.text())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string();
    let open = depth == 0 || expanded.contains(path);
    let (_, row) = ui
        .row()
        .w_fill()
        .items_center()
        .gap(2)
        .pl(indent)
        .hover(|style| style.bg(t.foreground.alpha(0.04)))
        .children_with_response(|ui| {
            if children.is_empty() {
                ui.row().w(16.0).children(|_| {});
            } else {
                ui.icon(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(12)
                .text_color(t.muted_foreground);
            }
            ui.text("<").mono().text_size(t.font_size).muted();
            ui.text(node.tag_name().name())
                .mono()
                .text_size(t.font_size)
                .text_color(t.accent)
                .truncate();
            ui.text(">").mono().text_size(t.font_size).muted();
            if !text.is_empty() && children.is_empty() {
                ui.text(text.clone())
                    .mono()
                    .text_size(t.font_size)
                    .truncate();
            } else if !children.is_empty() && !open {
                ui.text("...").mono().text_sm().muted();
            }
        });
    if row.clicked() && !children.is_empty() && depth > 0 {
        if open {
            expanded.remove(path);
        } else {
            expanded.insert(path.to_string());
        }
    }
    if open {
        for attribute in node.attributes() {
            ui.row()
                .w_fill()
                .items_center()
                .gap(4)
                .pl((depth as f32 + 1.0) * 14.0)
                .children(|ui| {
                    ui.text(format_args!("@{}", attribute.name()))
                        .mono()
                        .text_size(t.font_size)
                        .text_color(t.muted_foreground)
                        .truncate();
                    ui.text(format_args!("= \"{}\"", attribute.value()))
                        .mono()
                        .text_size(t.font_size)
                        .text_color(t.success)
                        .truncate();
                });
        }
        for (index, child) in children.iter().enumerate() {
            let child_path = format!("{path}/{index}");
            xml_node(
                ui,
                *child,
                depth + 1,
                &child_path,
                expanded,
                t,
                budget,
            );
        }
    }
}

/// The XML/HTML preview: a collapsible element tree.
fn xml_preview(
    ui: &mut Ui<'_>,
    body: &str,
    expanded: &mut HashSet<String>,
    t: &Theme,
) {
    match roxmltree::Document::parse(body) {
        Ok(document) => {
            let mut budget = 4_000;
            xml_node(
                ui,
                document.root_element(),
                0,
                "",
                expanded,
                t,
                &mut budget,
            );
            if budget == 0 {
                ui.text("... tree truncated").text_sm().muted();
            }
        }
        Err(error) => {
            ui.text(format_args!("Cannot preview as XML: {error}"))
                .text_color(t.danger)
                .text_sm();
            ui.separator();
            ui.text(truncate_for_display(body))
                .mono()
                .text_sm()
                .selectable();
        }
    }
}

/// The response body, in a bordered card: source with a line-number gutter,
/// or the rendered JSON/XML preview.
pub(crate) fn response_body(
    ui: &mut Ui<'_>,
    run: &RequestRun,
    body: &str,
    format: ResponseFormat,
    preview: bool,
    expanded: &mut HashSet<String>,
    search: &str,
    image: Option<&cpui::Bitmap>,
) {
    let t = ui.theme();
    let kind = format.highlight_kind();
    let line_height = (t.font_size * 1.4).round();
    // A bordered card makes the body's edge clear against the response pane.
    ui.column()
        .w_fill()
        .h_fill()
        .p(4)
        .bg(t.surface)
        .border(1, t.border)
        .rounded(t.radius_sm)
        .overflow_hidden()
        .children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                if let Some(error) = &run.error {
                    ui.text(error).text_color(t.danger);
                    ui.separator();
                }
                if body.trim().is_empty() && image.is_none() {
                    ui.text(tr("(empty response body)")).muted().text_sm();
                    return;
                }
                if preview {
                    if let Some(bitmap) = image {
                        ui.image(bitmap);
                        return;
                    }
                    match format {
                        ResponseFormat::Json => json_preview(ui, body, expanded, &t),
                        ResponseFormat::Xml => xml_preview(ui, body, expanded, &t),
                        ResponseFormat::Html => {
                            // Rendering HTML needs a browser engine; show the source.
                            ui.text(tr("HTML preview is not available; showing source."))
                                .text_sm()
                                .muted();
                            ui.separator();
                            ui.text(truncate_for_display(body))
                                .mono()
                                .text_size(t.font_size)
                                .selectable();
                        }
                        _ => {
                            ui.text(truncate_for_display(body))
                                .mono()
                                .text_size(t.font_size)
                                .selectable();
                        }
                    }
                    return;
                }
                if body.chars().count() > 200_000 {
                    // Too large to number and color every frame.
                    ui.text(truncate_for_display(body))
                        .mono()
                        .text_sm()
                        .selectable();
                    return;
                }
                let needle = search.trim().to_lowercase();
                if needle.is_empty() {
                    let lines = crate::code_editor::highlighted_lines(kind, body);
                    // One row per line keeps the gutter aligned; a very large
                    // body falls back to the single colored paragraph.
                    if lines.len() <= 5_000 {
                        let gutter = gutter_width(t.font_size, lines.len());
                        for (index, spans) in lines.iter().enumerate() {
                            numbered_line(ui, index + 1, spans, &t, gutter, line_height);
                        }
                    } else {
                        let spans = highlight::highlight(kind, body);
                        ui.rich_text::<()>(|rt| {
                            for span in &spans {
                                rt.text(&span.text)
                                    .mono()
                                    .text_color(crate::code_editor::token_color(&t, span.token));
                            }
                        })
                        .line_height(line_height)
                        .text_size(t.font_size);
                    }
                    return;
                }
                let lines: Vec<&str> = body.lines().collect();
                let matches: Vec<(usize, &str)> = lines
                    .iter()
                    .enumerate()
                    .filter(|(_, line)| line.to_lowercase().contains(&needle))
                    .map(|(index, line)| (index, *line))
                    .collect();
                ui.text(format_args!(
                    "{}/{} lines match \u{201c}{}\u{201d}",
                    matches.len(),
                    lines.len(),
                    search.trim()
                ))
                .text_sm()
                .muted();
                ui.separator();
                let gutter = gutter_width(t.font_size, lines.len());
                for (index, line) in matches.iter().take(500) {
                    let spans = [HighlightSpan {
                        text: (*line).to_string(),
                        token: highlight::HighlightToken::Text,
                    }];
                    numbered_line(ui, index + 1, &spans, &t, gutter, line_height);
                }
                if matches.len() > 500 {
                    ui.text(format_args!("... and {} more lines", matches.len() - 500))
                        .text_sm()
                        .muted();
                }
            });
        });
}

/// Decodes the response body into an image when the content type is a picture.
pub(crate) fn decode_response_image(response: &Option<HttpResponse>) -> Option<cpui::Bitmap> {
    let response = response.as_ref()?;
    let content_type = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.to_ascii_lowercase())
        .unwrap_or_default();
    let bytes: &[u8] = &response.body;
    if bytes.is_empty() || !content_type.starts_with("image/") {
        return None;
    }
    if content_type.contains("png") {
        return cpui::Bitmap::from_png(bytes).ok();
    }
    if content_type.contains("jpeg") || content_type.contains("jpg") {
        return cpui::Bitmap::from_jpeg(bytes).ok();
    }
    if content_type.contains("webp") {
        return cpui::Bitmap::from_webp(bytes).ok();
    }
    cpui::Bitmap::from_png(bytes)
        .ok()
        .or_else(|| cpui::Bitmap::from_jpeg(bytes).ok())
        .or_else(|| cpui::Bitmap::from_webp(bytes).ok())
}

pub(crate) fn response_headers(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if let Some(response) = &run.response {
        if response.headers.is_empty() {
            ui.text(tr("(no headers)")).muted().text_sm();
        }
        for (name, value) in &response.headers {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text(name.clone())
                    .mono()
                    .text_sm()
                    .font_bold()
                    .text_color(t.muted_foreground)
                    .w(220);
                ui.text(value.clone()).mono().text_sm().selectable();
            });
        }
    }
}

pub(crate) fn response_tests(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if run.assertions.is_empty() && run.tests.is_empty() {
        ui.text(tr("No assertions or tests in this request."))
            .muted()
            .text_sm();
    }
    for assertion in &run.assertions {
        let color = if assertion.passed {
            t.success
        } else {
            t.danger
        };
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(if assertion.passed {
                tr("PASS")
            } else {
                tr("FAIL")
            })
            .mono()
            .text_sm()
            .text_color(color);
            ui.text(format_args!("{} = {}", assertion.name, assertion.expected))
                .mono();
        });
        if let Some(error) = &assertion.error {
            ui.text(error).text_sm().text_color(color);
        }
    }
    for test in &run.tests {
        let color = if test.passed { t.success } else { t.danger };
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(if test.passed { tr("PASS") } else { tr("FAIL") })
                .mono()
                .text_sm()
                .text_color(color);
            ui.text(test.name.clone());
        });
        if let Some(error) = &test.error {
            ui.text(error).text_sm().text_color(color);
        }
    }
    if !run.logs.is_empty() {
        ui.separator();
        ui.text(tr("Logs")).text_sm().muted().font_bold();
        for log in &run.logs {
            ui.text(log.clone()).mono().text_sm().selectable();
        }
    }
}

/// The official Timeline tab: request metadata followed by what was sent.
pub(crate) fn response_timeline(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    ui.text(tr("Summary")).text_sm().muted().font_bold();
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Method")).text_sm().muted().w(120);
        ui.text(run.method.clone()).mono().text_sm();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("URL")).text_sm().muted().w(120);
        ui.text(run.url.clone()).mono().text_sm().selectable();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Status")).text_sm().muted().w(120);
        match run.status {
            Some(status) => {
                let color = if (200..300).contains(&status) {
                    t.success
                } else if (400..500).contains(&status) {
                    t.warning
                } else {
                    t.danger
                };
                ui.text(format_args!("{status} {}", run.status_text))
                    .mono()
                    .text_sm()
                    .text_color(color);
            }
            None => {
                let label = run
                    .error
                    .clone()
                    .unwrap_or_else(|| "no response".to_string());
                ui.text(label).text_sm().text_color(t.danger);
            }
        }
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Duration")).text_sm().muted().w(120);
        ui.text(format_args!("{} ms", run.duration_ms))
            .mono()
            .text_sm();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Response size")).text_sm().muted().w(120);
        ui.text(human_size(run.response_size)).mono().text_sm();
    });
    ui.separator();
    ui.text(tr("Sent headers")).text_sm().muted().font_bold();
    for (name, value) in &run.sent_headers {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(name.clone())
                .mono()
                .text_sm()
                .font_bold()
                .text_color(t.muted_foreground)
                .w(220);
            ui.text(value.clone()).mono().text_sm().selectable();
        });
    }
    if !run.sent_body.trim().is_empty() {
        ui.separator();
        ui.text(tr("Sent body")).text_sm().muted().font_bold();
        ui.text(truncate_for_display(&run.sent_body))
            .mono()
            .text_sm()
            .selectable();
    }
}

pub(crate) fn truncate_for_display(text: &str) -> String {
    const LIMIT: usize = 120_000;
    if text.len() <= LIMIT {
        return text.to_string();
    }
    let mut end = LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n\n... response truncated for display ...", &text[..end])
}

pub(crate) fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

