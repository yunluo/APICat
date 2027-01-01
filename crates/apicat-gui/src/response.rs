//! The response pane: body, headers, timeline, tests and events.

use super::*;
use crate::tabs::{overflow_tabs, response_tabs};
use apicat_core::highlight::HighlightSpan;

/// The representation the response body is shown in, matching the official
/// response format selector.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResponseFormat {
    Json,
    Html,
    Xml,
    JavaScript,
    Yaml,
    Raw,
    Hex,
    Base64,
}

impl ResponseFormat {
    pub(crate) const ALL: [ResponseFormat; 8] = [
        ResponseFormat::Json,
        ResponseFormat::Html,
        ResponseFormat::Xml,
        ResponseFormat::JavaScript,
        ResponseFormat::Yaml,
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
            ResponseFormat::Yaml => "YAML",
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
        } else if content_type.contains("yaml") || content_type.contains("yml") {
            ResponseFormat::Yaml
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
            ResponseFormat::Yaml
            | ResponseFormat::Raw
            | ResponseFormat::Hex
            | ResponseFormat::Base64 => highlight::HighlightKind::Plain,
        }
    }

    /// The block syntax the folded body follows: brackets for JSON and
    /// JavaScript, matching tags for markup, and indentation for YAML.
    fn fold_kind(self) -> apicat_core::fold::FoldKind {
        match self {
            ResponseFormat::Json | ResponseFormat::JavaScript => apicat_core::fold::FoldKind::Json,
            ResponseFormat::Html | ResponseFormat::Xml => apicat_core::fold::FoldKind::Markup,
            ResponseFormat::Yaml => apicat_core::fold::FoldKind::Yaml,
            ResponseFormat::Raw | ResponseFormat::Hex | ResponseFormat::Base64 => {
                apicat_core::fold::FoldKind::Json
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
            apicat_core::body::format_xml(&text).unwrap_or(text)
        }
        // YAML keeps the response text as it arrived: re-serializing would
        // drop comments, key order and formatting the server chose.
        ResponseFormat::JavaScript | ResponseFormat::Yaml | ResponseFormat::Raw => {
            response.text.clone()
        }
        ResponseFormat::Hex => hex_dump(&response.body),
        ResponseFormat::Base64 => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&response.body)
        }
    }
}

/// The computed view of one response body: the formatted text, its per-line
/// highlight spans, its fold ranges and its line filter results. Formatted
/// once per response and format, then reused on every frame.
#[derive(Default)]
pub(crate) struct ResponseBodyCache {
    generation: u64,
    format: Option<ResponseFormat>,
    body: String,
    char_count: usize,
    /// Set when the body is over the highlight limit: the truncated preview.
    truncated: Option<String>,
    lines: Vec<Vec<HighlightSpan>>,
    flat_spans: Vec<HighlightSpan>,
    folds: Vec<apicat_core::fold::Fold>,
    line_starts: Vec<usize>,
    filter_query: String,
    filter_total: usize,
    filter_matches: Vec<(usize, String)>,
    filter_dirty: bool,
}

impl ResponseBodyCache {
    fn ensure(&mut self, generation: u64, format: ResponseFormat, response: &HttpResponse) {
        if self.generation == generation && self.format == Some(format) {
            return;
        }
        self.generation = generation;
        self.format = Some(format);
        self.body = formatted_body(response, format);
        self.char_count = self.body.chars().count();
        self.lines.clear();
        self.flat_spans.clear();
        self.folds.clear();
        self.line_starts.clear();
        self.truncated = None;
        if self.char_count > 200_000 {
            self.truncated = Some(truncate_for_display(&self.body));
        } else {
            let kind = format.highlight_kind();
            self.lines = crate::code_editor::highlighted_lines(kind, &self.body);
            if self.lines.len() <= 5_000 {
                self.folds = apicat_core::fold::folds_for(format.fold_kind(), &self.body);
                let mut at = 0usize;
                for line in self.body.split('\n') {
                    self.line_starts.push(at);
                    at += line.len() + 1;
                }
            } else {
                self.flat_spans = highlight::highlight(kind, &self.body);
            }
        }
        self.filter_query.clear();
        self.filter_dirty = true;
    }

    fn ensure_filter(&mut self, search: &str) {
        let needle = search.trim();
        if !self.filter_dirty && self.filter_query == needle {
            return;
        }
        self.filter_query = needle.to_string();
        self.filter_dirty = false;
        self.filter_matches.clear();
        self.filter_total = 0;
        if needle.is_empty() {
            return;
        }
        let lower = needle.to_lowercase();
        let mut total = 0usize;
        for (index, line) in self.body.lines().enumerate() {
            total += 1;
            if line.to_lowercase().contains(&lower) {
                self.filter_matches.push((index, line.to_string()));
            }
        }
        self.filter_total = total;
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

pub(crate) fn response_panel(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    sending: bool,
    empty_hints: &[(String, String)],
) -> ResponseAction {
    // A WebSocket request has no response body: its pane is the message log
    // and the composer.
    if editor.request.is_websocket() {
        return crate::ws::ws_response_panel(ui, editor);
    }
    let t = ui.theme();
    let mut action = ResponseAction::None;
    let events_total = editor.events_total;
    let has_events = editor
        .response
        .as_ref()
        .is_some_and(|run| !run.events.is_empty())
        || !editor.events.is_empty();
    // Rebuild the formatted view only when the response, its format or the
    // filter changed; the response pointer is compared by address, so a new
    // response always invalidates it.
    let response_generation = editor
        .response
        .as_ref()
        .map(|run| std::sync::Arc::as_ptr(run) as usize as u64)
        .unwrap_or(0);
    let mut body_cache = std::mem::take(&mut editor.body_cache);
    {
        let edited_format = editor.response_format;
        let response = editor
            .response
            .as_ref()
            .and_then(|run| run.response.as_ref());
        if let Some(response) = response {
            body_cache.ensure(response_generation, edited_format, response);
            body_cache.ensure_filter(&editor.response_search);
        } else {
            body_cache.generation = 0;
            body_cache.format = None;
        }
    }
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
            let has_body = response
                .and_then(|run| run.response.as_ref())
                .is_some_and(|response| !response.body.is_empty() || !response.text.is_empty());
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(tr("Response")).font_bold();
                if sending {
                    ui.text(tr("Sending...")).text_sm().muted();
                }
                if !editor.events.is_empty() || response.is_some_and(|run| !run.events.is_empty()) {
                    // The log is capped; the counter keeps the true total.
                    ui.text(format_args!("{events_total} {}", tr("events")))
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
                        // The bookmark saves the request/response pair as an
                        // example, as the official ResponseBookmark does.
                        if ui
                            .button("")
                            .icon(IconName::Bookmark)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Save as example"))
                            .clicked()
                        {
                            action = ResponseAction::SaveExample;
                        }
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
                    ui.text_input(&mut editor.response_search)
                        .placeholder(tr("Filter lines"))
                        .w(240);
                }
            });
            if let Some(run) = response {
                let tabs = response_tabs(has_events);
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.column().w_fill().children(|ui| {
                        overflow_tabs(ui, response_tab, &tabs, 5, |_ui| {});
                    });
                    if *response_tab == 0 {
                        format_selector(ui, &mut format);
                    }
                });
                if format != editor.response_format {
                    editor.response_format = format;
                }
                match *response_tab {
                    0 => {
                        response_body(
                            ui,
                            run,
                            &body_cache,
                            format,
                            &editor.response_search,
                            &mut editor.folded,
                        );
                    }
                    1 => response_headers(ui, run),
                    2 => response_cookies(ui, run),
                    3 => response_timeline(ui, run),
                    4 => response_tests(ui, run),
                    _ => response_events(ui, &run.events, events_total),
                };
            } else if has_events {
                let tabs = response_tabs(has_events);
                overflow_tabs(ui, response_tab, &tabs, 5, |_ui| {});
                response_events(ui, &editor.events, events_total);
            } else if sending {
                // While the request runs, a quiet loading note replaces the
                // empty state: the full paper-plane pane would flash in and
                // out on every send, sliding the whole layout.
                ui.column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center()
                    .gap(12)
                    .children(|ui| {
                        ui.icon(IconName::Loader)
                            .size(36)
                            .text_color(t.border_strong);
                        ui.text(tr("Sending...")).muted();
                    });
            } else {
                // Empty state with the paper-plane icon, an explanation and
                // the shortcut list, centered as one group, as in the
                // official response pane. The shortcuts come from the active
                // key bindings. The labels and the shortcuts form two
                // columns, so that both edges stay straight whichever key an
                // action has.
                ui.column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .justify_center()
                    .gap(16)
                    .children(|ui| {
                        ui.icon(IconName::Send)
                            .size(110)
                            .text_color(t.border_strong);
                        ui.text(tr("No response yet. Press Send to make a request."))
                            .muted();
                        ui.row().gap(20).children(|ui| {
                            ui.column().gap(10).items_end().children(|ui| {
                                for (label, _) in empty_hints {
                                    ui.text(label.clone()).text_color(t.muted_foreground);
                                }
                            });
                            ui.column().gap(10).items_start().children(|ui| {
                                for (_, shortcut) in empty_hints {
                                    ui.text(shortcut.clone())
                                        .mono()
                                        .text_color(t.muted_foreground);
                                }
                            });
                        });
                    });
            }
        });
    editor.body_cache = body_cache;
    action
}

/// The server-sent events received while the response was streamed.
/// `total` is the true number received: the list may hold only the newest
/// `events.len()` of them, so the numbering starts after the dropped ones.
pub(crate) fn response_events(ui: &mut Ui<'_>, events: &[SseEvent], total: usize) {
    let t = ui.theme();
    if events.is_empty() {
        ui.text(tr("No server-sent events yet.")).text_sm().muted();
        return;
    }
    let dropped = total.saturating_sub(events.len());
    ui.scroll().h_fill().children(|ui| {
        for (index, event) in events.iter().enumerate() {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("#{}", dropped + index + 1))
                    .text_sm()
                    .muted()
                    .w(32);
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
pub(crate) fn gutter_width(size: f32, lines: usize) -> f32 {
    let digits = lines.max(1).to_string().len() as f32;
    (digits * size * 0.62 + 10.0).max(30.0)
}

/// One numbered line of a response body: the number in the gutter and the
/// highlighted source beside it. The number stays at the top when the line
/// wraps. Shared with the Generate Code preview.
pub(crate) fn numbered_line(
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
        // Long lines wrap under themselves, as CodeMirror does; the number
        // stays on the first visual row of its logical line.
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
        for option in ResponseFormat::ALL.iter() {
            // The structured formats come first, the byte views after them.
            if option.label() == "Raw" {
                ui.menu_separator();
            }
            if ui.menu_item(option.label()).clicked() {
                *format = *option;
            }
        }
    });
}

/// The response body, in a bordered card: source with a line-number gutter
/// and syntax highlighting. The body is always shown as source; there is no
/// rendered preview mode.
pub(crate) fn response_body(
    ui: &mut Ui<'_>,
    run: &RequestRun,
    cache: &ResponseBodyCache,
    format: ResponseFormat,
    search: &str,
    folded: &mut crate::code_editor::FoldedBlocks,
) {
    let t = ui.theme();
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
                if cache.body.trim().is_empty() {
                    ui.text(tr("(empty response body)")).muted().text_sm();
                    return;
                }
                if let Some(truncated) = &cache.truncated {
                    // Too large to number and color every frame.
                    ui.text(truncated.as_str()).mono().text_sm().selectable();
                    return;
                }
                let needle = search.trim();
                if needle.is_empty() {
                    // One row per line keeps the gutter aligned; a very large
                    // body falls back to the single colored paragraph.
                    if cache.lines.len() <= 5_000 && !cache.lines.is_empty() {
                        // The blocks of a structured body can be folded away.
                        crate::code_editor::foldable_code(
                            ui,
                            &cache.body,
                            format.highlight_kind(),
                            format.fold_kind(),
                            "response_body",
                            folded,
                            &cache.lines,
                            &cache.folds,
                            &cache.line_starts,
                        );
                    } else if !cache.flat_spans.is_empty() {
                        ui.rich_text::<()>(|rt| {
                            for span in &cache.flat_spans {
                                rt.text(&span.text)
                                    .mono()
                                    .text_color(crate::code_editor::token_color(&t, span.token));
                            }
                        })
                        .line_height(line_height)
                        .text_size(t.font_size);
                    } else {
                        // Lines were built on demand from the cached body.
                        for (index, spans) in cache.lines.iter().enumerate() {
                            numbered_line(ui, index + 1, spans, &t, 30.0, line_height);
                        }
                    }
                    return;
                }
                let total = cache.filter_total;
                ui.text(trf(
                    "{count}/{total} lines match “{query}”",
                    &[
                        ("count", &cache.filter_matches.len().to_string()),
                        ("total", &total.to_string()),
                        ("query", needle),
                    ],
                ))
                .text_sm()
                .muted();
                ui.separator();
                let gutter = gutter_width(t.font_size, total);
                for (index, line) in cache.filter_matches.iter().take(500) {
                    let spans = [HighlightSpan {
                        text: line.clone(),
                        token: highlight::HighlightToken::Text,
                    }];
                    numbered_line(ui, index + 1, &spans, &t, gutter, line_height);
                }
                if cache.filter_matches.len() > 500 {
                    ui.text(trf(
                        "… and {count} more lines",
                        &[("count", &(cache.filter_matches.len() - 500).to_string())],
                    ))
                    .text_sm()
                    .muted();
                }
            });
        });
}

pub(crate) fn response_headers(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if let Some(response) = &run.response {
        if response.headers.is_empty() {
            ui.text(tr("(no headers)")).muted().text_sm();
        }
        for (name, value) in &response.headers {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text(name.as_str())
                    .mono()
                    .text_sm()
                    .font_bold()
                    .text_color(t.muted_foreground)
                    .w(220);
                ui.text(value.as_str()).mono().text_sm().selectable();
            });
        }
    }
}

/// The cookies the response set, from its `set-cookie` headers: each one's
/// name and value, with the attributes that follow in muted small text.
pub(crate) fn response_cookies(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    let Some(response) = &run.response else {
        return;
    };
    let cookies: Vec<&str> = response
        .headers
        .iter()
        .filter(|(name, _)| name.eq_ignore_ascii_case("set-cookie"))
        .map(|(_, value)| value.as_str())
        .collect();
    if cookies.is_empty() {
        ui.text(tr("(no cookies)")).muted().text_sm();
        return;
    }
    for cookie in cookies {
        let (pair, attributes) = match cookie.split_once(';') {
            Some((pair, attributes)) => (pair.trim(), attributes.trim()),
            None => (cookie.trim(), ""),
        };
        let (name, value) = match pair.split_once('=') {
            Some((name, value)) => (name.trim(), value.trim()),
            None => (pair, ""),
        };
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.text(name)
                .mono()
                .text_sm()
                .font_bold()
                .text_color(t.muted_foreground)
                .w(220);
            ui.text(value).mono().text_sm().selectable();
            if !attributes.is_empty() {
                ui.text(attributes)
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .truncate();
            }
        });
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
            ui.text(test.name.as_str());
        });
        if let Some(error) = &test.error {
            ui.text(error).text_sm().text_color(color);
        }
    }
    if !run.logs.is_empty() {
        ui.separator();
        ui.text(tr("Logs")).text_sm().muted().font_bold();
        for log in &run.logs {
            ui.text(log.as_str()).mono().text_sm().selectable();
        }
    }
}

/// The official Timeline tab: request metadata followed by what was sent.
pub(crate) fn response_timeline(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    ui.text(tr("Summary")).text_sm().muted().font_bold();
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Method")).text_sm().muted().w(120);
        ui.text(run.method.as_str()).mono().text_sm();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("URL")).text_sm().muted().w(120);
        ui.text(run.url.as_str()).mono().text_sm().selectable();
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
                    .unwrap_or_else(|| tr("no response").to_string());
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
    if let Some(response) = &run.response {
        let timeline = &response.timeline;
        ui.separator();
        ui.text(tr("Phases")).text_sm().muted().font_bold();
        for (label, ms) in [
            (tr("DNS lookup"), timeline.dns_ms),
            (tr("TCP connect"), timeline.tcp_ms),
            (tr("Waiting for response (incl. TLS)"), timeline.wait_ms),
            (tr("Content download"), timeline.download_ms),
        ] {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text(label).text_sm().muted().w(170);
                ui.text(format_args!("{ms} ms")).mono().text_sm();
            });
        }
    }
    ui.separator();
    ui.text(tr("Sent headers")).text_sm().muted().font_bold();
    for (name, value) in &run.sent_headers {
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(name.as_str())
                .mono()
                .text_sm()
                .font_bold()
                .text_color(t.muted_foreground)
                .w(220);
            ui.text(value.as_str()).mono().text_sm().selectable();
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
