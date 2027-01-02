//! The response pane: body, headers, timeline, tests and events.

use super::*;
use crate::tabs::{overflow_tabs, response_tabs};
use apicat_core::highlight::HighlightSpan;
use cpui::Font;

fn text_width(ui: &Ui<'_>, font: Font, text: &str) -> f32 {
    ui.font_system().measure(font, text).ceil()
}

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

    /// Whether this format accepts the response filter: JSONPath for JSON,
    /// XPath for XML.
    fn accepts_filter(self) -> bool {
        matches!(self, ResponseFormat::Json | ResponseFormat::Xml)
    }

    /// The block syntax the folded body follows: brackets for JSON and
    /// JavaScript, matching tags for markup.
    fn fold_kind(self) -> apicat_core::fold::FoldKind {
        match self {
            ResponseFormat::Json | ResponseFormat::JavaScript => apicat_core::fold::FoldKind::Json,
            ResponseFormat::Html | ResponseFormat::Xml => apicat_core::fold::FoldKind::Markup,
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
        ResponseFormat::JavaScript | ResponseFormat::Raw => response.text.clone(),
        ResponseFormat::Hex => hex_dump(&response.body),
        ResponseFormat::Base64 => {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.encode(&response.body)
        }
    }
}

/// One rendered response body: the formatted text, its per-line highlight
/// spans and its fold ranges. Built once per response/format and once per
/// active filter query, then reused on every frame.
#[derive(Default)]
struct BodyView {
    body: String,
    char_count: usize,
    /// Set when the body is over the highlight limit: the truncated preview.
    truncated: Option<String>,
    lines: Vec<Vec<HighlightSpan>>,
    flat_spans: Vec<HighlightSpan>,
    folds: Vec<apicat_core::fold::Fold>,
    line_starts: Vec<usize>,
}

impl BodyView {
    fn build(format: ResponseFormat, body: String) -> Self {
        let mut view = Self {
            char_count: body.chars().count(),
            body,
            ..Self::default()
        };
        if view.char_count > 200_000 {
            view.truncated = Some(truncate_for_display(&view.body));
        } else {
            let kind = format.highlight_kind();
            view.lines = crate::code_editor::highlighted_lines(kind, &view.body);
            if view.lines.len() <= 5_000 {
                view.folds = apicat_core::fold::folds_for(format.fold_kind(), &view.body);
                let mut at = 0usize;
                for line in view.body.split('\n') {
                    view.line_starts.push(at);
                    at += line.len() + 1;
                }
            } else {
                view.flat_spans = highlight::highlight(kind, &view.body);
            }
        }
        view
    }
}

/// The cached base view of the response body plus the filtered view built
/// from the floating response filter (JSONPath for JSON, XPath for XML).
#[derive(Default)]
pub(crate) struct ResponseBodyCache {
    generation: u64,
    format: Option<ResponseFormat>,
    base: BodyView,
    /// The parsed JSON of the base body, parsed on the first JSONPath query
    /// and kept for later query changes.
    base_json: Option<serde_json::Value>,
    base_json_parsed: bool,
    filtered: Option<BodyView>,
    filter_query: String,
}

impl ResponseBodyCache {
    pub(crate) fn ensure(
        &mut self,
        generation: u64,
        format: ResponseFormat,
        response: &HttpResponse,
    ) {
        if self.generation == generation && self.format == Some(format) {
            return;
        }
        self.generation = generation;
        self.format = Some(format);
        let body = formatted_body(response, format);
        self.base_json = None;
        self.base_json_parsed = false;
        self.base = BodyView::build(format, body);
        self.filtered = None;
        self.filter_query.clear();
    }

    /// Drops the rendered body so the next frame builds it again, for a result
    /// whose response is gone.
    pub(crate) fn clear(&mut self) {
        self.generation = 0;
        self.format = None;
        self.base = BodyView::default();
        self.base_json = None;
        self.base_json_parsed = false;
        self.filtered = None;
        self.filter_query.clear();
    }

    pub(crate) fn ensure_filter(&mut self, format: ResponseFormat, search: &str) {
        let query = if format.accepts_filter() {
            search.trim()
        } else {
            ""
        };
        if self.filter_query == query {
            return;
        }
        self.filter_query = query.to_string();
        self.filtered = None;
        if query.is_empty() {
            return;
        }
        let filtered = match format {
            ResponseFormat::Json => {
                if !self.base_json_parsed {
                    self.base_json_parsed = true;
                    self.base_json =
                        serde_json::from_str::<serde_json::Value>(&self.base.body).ok();
                }
                self.base_json
                    .as_ref()
                    .and_then(|json| apicat_core::filter::filter_json(json, query))
            }
            ResponseFormat::Xml => apicat_core::filter::filter_xml(&self.base.body, query),
            _ => None,
        };
        // An invalid path or document keeps the unfiltered body, matching the
        // official code's catch fallback.
        self.filtered = filtered.map(|body| BodyView::build(format, body));
    }

    fn view(&self) -> &BodyView {
        self.filtered.as_ref().unwrap_or(&self.base)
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
    history: &apicat_core::response_history::ResponseHistory,
    request_key: &str,
    sending: bool,
    empty_hints: &[(String, String)],
    pane_width: f32,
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
            body_cache.ensure_filter(edited_format, &editor.response_search);
        } else {
            body_cache.generation = 0;
            body_cache.format = None;
        }
    }
    // Official RequestTabPanel/ResponsePane: the pane keeps the theme base
    // background, px-4 horizontal padding, a 1rem gap under the tab strip
    // and 1rem along the bottom (the old surface fill came from the body card).
    ui.column()
        .w_fill()
        .h_fill()
        .px(16)
        .pb(16)
        .gap(16)
        .children(|ui| {
            let response_tab = &mut editor.response_tab;
            let response = editor.response.as_ref();
            let mut format = editor.response_format;
            // The History tab shows kept responses only: the current
            // response's format selector, status and actions do not apply.
            let on_history = *response_tab == 4;
            let header_response = if on_history { None } else { response };
            let has_body = response
                .and_then(|run| run.response.as_ref())
                .is_some_and(|response| !response.body.is_empty() || !response.text.is_empty());
            let headers_count = response
                .and_then(|run| run.response.as_ref())
                .map(|response| response.headers.len())
                .unwrap_or(0);
            let (tests_total, tests_failed) = response
                .map(|run| {
                    (
                        run.assertions.len() + run.tests.len(),
                        run.assertion_failures() + run.test_failures(),
                    )
                })
                .unwrap_or((0, 0));
            let tabs = response_tabs(
                headers_count,
                tests_total,
                tests_failed,
                history.request_count(request_key),
            );
            let active_tab = *response_tab;
            let events_label = if !on_history
                && (!editor.events.is_empty() || response.is_some_and(|run| !run.events.is_empty()))
            {
                // The log is capped; the counter keeps the true total.
                Some(format!("{events_total} {}", tr("events")))
            } else {
                None
            };
            // The official ResponsiveTabs keeps the format selector, status
            // and actions on the tab row and moves tabs that no longer fit
            // under ">>". Measure the right-hand controls so the tab strip
            // gets the exact remainder; CPUI paints a growing child's content
            // even when the row leaves it no room, which would overlap them.
            let small_font = Font::ui(t.font_size_sm);
            let mut groups: Vec<f32> = Vec::new();
            if active_tab == 0 && response.is_some() {
                groups.push(text_width(ui, small_font, format.label()) + 44.0);
            }
            if let Some(label) = &events_label {
                groups.push(text_width(ui, small_font, label) + 2.0);
            }
            if let Some(run) = header_response {
                let mut status_width = 0.0;
                let mut status_items = 0usize;
                if let Some(status) = run.status {
                    let label = format!("{status} {}", run.status_text);
                    status_width += text_width(ui, small_font, label.trim_end()) + 8.0;
                    status_items += 1;
                }
                status_width += text_width(ui, small_font, &format_duration(run.duration_ms)) + 8.0;
                status_width += text_width(ui, small_font, &human_size(run.response_size)) + 8.0;
                status_items += 2;
                status_width += 8.0 * (status_items - 1) as f32;
                groups.push(status_width);
                let fields_button =
                    has_body && matches!(format, ResponseFormat::Json | ResponseFormat::Xml);
                let action_count = if active_tab != 2 && active_tab != 4 {
                    if has_body {
                        4 + usize::from(fields_button)
                    } else {
                        1
                    }
                } else {
                    0
                };
                if action_count > 0 {
                    groups.push(action_count as f32 * 24.0 + (action_count - 1) as f32 * 4.0);
                }
            }
            let groups_width: f32 = groups.iter().sum();
            let reserve = groups_width + groups.len() as f32 * 8.0;
            let available = (pane_width - 32.0).max(0.0);
            let tabs_width = (available - reserve).max(0.0);
            let active_width = tabs
                .iter()
                .find(|(tab, _)| *tab == active_tab)
                .map(|(_, label)| crate::tabs::tab_label_width(label) + 4.0 + 37.0)
                .unwrap_or(0.0);
            if tabs_width >= active_width {
                let inline = crate::tabs::fit_tab_count(ui, &tabs, reserve);
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.column().w(tabs_width).children(|ui| {
                        overflow_tabs(ui, response_tab, &tabs, inline, |_ui| {});
                    });
                    response_header_controls(
                        ui,
                        response_tab,
                        &mut format,
                        header_response,
                        events_label.as_deref(),
                        has_body,
                        &mut action,
                    );
                });
            } else {
                let inline = crate::tabs::fit_tab_count(ui, &tabs, 0.0);
                overflow_tabs(ui, response_tab, &tabs, inline, |_ui| {});
                if !groups.is_empty() {
                    ui.row()
                        .w_fill()
                        .gap(8)
                        .items_center()
                        .justify_end()
                        .children(|ui| {
                            response_header_controls(
                                ui,
                                response_tab,
                                &mut format,
                                header_response,
                                events_label.as_deref(),
                                has_body,
                                &mut action,
                            );
                        });
                }
            }
            if format != editor.response_format {
                editor.response_format = format;
            }
            if on_history {
                crate::response_history::history_panel(ui, editor, history, request_key);
            } else if let Some(run) = response {
                match *response_tab {
                    0 => {
                        if !run.events.is_empty() {
                            response_events(ui, &run.events, events_total);
                        } else {
                            response_body(
                                ui,
                                run,
                                &body_cache,
                                format,
                                &mut editor.response_search,
                                &mut editor.response_filter_expanded,
                                &mut editor.folded,
                            );
                        }
                    }
                    1 => response_headers(ui, run),
                    2 => response_timeline(ui, run),
                    3 => response_tests(ui, run),
                    _ => {}
                };
            } else if has_events {
                response_events(ui, &editor.events, events_total);
            } else if sending {
                if editor.stream_lines.is_empty() && editor.stream_partial.is_empty() {
                    // While the first request runs and no body has arrived,
                    // keep only the quiet loader icon in place of the empty
                    // state; no sending caption is drawn.
                    ui.column()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .justify_center()
                        .children(|ui| {
                            ui.icon(IconName::Loader)
                                .size(36)
                                .text_color(t.border_strong);
                        });
                } else {
                    // The body is still downloading: draw what has arrived,
                    // like the official ResponsePane's streaming preview.
                    response_stream_body(
                        ui,
                        &editor.stream_lines,
                        editor.stream_lines_total,
                        &editor.stream_partial,
                        editor.stream_truncated,
                    );
                }
            } else {
                // Official Placeholder: 150px send icon in the surface2 tone
                // starting 20% down the pane, then the shortcut rows split into
                // two equal halves (labels right-aligned, keys left-aligned).
                let icon_color = if t.is_dark() {
                    t.border_strong
                } else {
                    t.border
                };
                let top = (ui.available_width() * 0.20).max(24.0);
                ui.column()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .pt(top)
                    .gap(16)
                    .children(|ui| {
                        ui.icon(IconName::Send).size(150).text_color(icon_color);
                        ui.row().w_fill().items_start().children(|ui| {
                            ui.column().w_fill().items_end().children(|ui| {
                                for (label, _) in empty_hints {
                                    ui.row().px(4).py(8).children(|ui| {
                                        ui.text(label.clone());
                                    });
                                }
                            });
                            ui.column().w_fill().items_start().children(|ui| {
                                for (_, shortcut) in empty_hints {
                                    ui.row().px(4).py(8).children(|ui| {
                                        ui.text(shortcut.clone());
                                    });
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

/// The response body of a request that is still downloading: the lines that
/// have arrived, numbered and monospaced, without highlighting or folding —
/// the finished response replaces them and is highlighted once. `total` keeps
/// the true line count so the numbering stays right when older lines were
/// dropped from the preview.
fn response_stream_body(
    ui: &mut Ui<'_>,
    lines: &[String],
    total: usize,
    partial: &str,
    truncated: bool,
) {
    let t = ui.theme();
    let line_height = (t.font_size * 1.4).round();
    let numbers = total + usize::from(!partial.is_empty());
    let gutter = gutter_width(t.font_size, numbers);
    let dropped = total.saturating_sub(lines.len());
    ui.column()
        .w_fill()
        .h_fill()
        .overflow_hidden()
        .children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                let row = |ui: &mut Ui<'_>, number: usize, text: &str| {
                    ui.row().w_fill().items_start().gap(8).children(|ui| {
                        ui.text(format_args!("{number}"))
                            .mono()
                            .text_color(t.muted_foreground)
                            .line_height(line_height)
                            .w(gutter);
                        ui.text(text)
                            .mono()
                            .line_height(line_height)
                            .text_size(t.font_size)
                            .w_fill()
                            .selectable();
                    });
                };
                for (index, line) in lines.iter().enumerate() {
                    row(ui, dropped + index + 1, line);
                }
                if !partial.is_empty() {
                    row(ui, dropped + lines.len() + 1, partial);
                }
                if truncated {
                    ui.text(tr(
                        "The preview keeps only the newest part of the response.",
                    ))
                    .text_sm()
                    .muted();
                }
            });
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

/// The right-hand side of the response tab row: format selector, event note,
/// status/time/size and the official action order Copy, Save as example,
/// Download, Clear. The pieces are grouped so the row keeps tight gaps like
/// the official header instead of spacing every icon apart.
#[allow(clippy::too_many_arguments)]
fn response_header_controls(
    ui: &mut Ui<'_>,
    response_tab: &mut usize,
    format: &mut ResponseFormat,
    response: Option<&std::sync::Arc<RequestRun>>,
    events_label: Option<&str>,
    has_body: bool,
    action: &mut ResponseAction,
) {
    let t = ui.theme();
    if *response_tab == 0 && response.is_some() {
        format_selector(ui, format);
    }
    if let Some(label) = events_label {
        ui.text(label).text_sm().muted();
    }
    if let Some(run) = response {
        ui.row().gap(8).items_center().children(|ui| {
            if let Some(status) = run.status {
                // Official StatusCode: 12px, weight 600, no monospace; 1xx/2xx
                // are green, 3xx/4xx/5xx red.
                let color = if (100..300).contains(&status) {
                    t.success
                } else {
                    t.danger
                };
                let label = format!("{status} {}", run.status_text);
                ui.text(label.trim_end().to_string())
                    .text_sm()
                    .font_bold()
                    .text_color(color);
            }
            ui.text(format_duration(run.duration_ms)).text_sm().muted();
            ui.text(human_size(run.response_size)).text_sm().muted();
        });
        if *response_tab != 2 {
            ui.row().gap(4).items_center().children(|ui| {
                if has_body {
                    if matches!(*format, ResponseFormat::Json | ResponseFormat::Xml)
                        && ui
                            .button("")
                            .icon(IconName::ListTree)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Extract field to assertion or variable"))
                            .clicked()
                    {
                        *action = ResponseAction::OpenFields;
                    }
                    if ui
                        .button("")
                        .icon(IconName::Copy)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Copy response to clipboard"))
                        .clicked()
                    {
                        if let Some(response) = run.response.as_ref() {
                            ui.copy_text(formatted_body(response, *format));
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Bookmark)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Save current response as example"))
                        .clicked()
                    {
                        *action = ResponseAction::SaveExample;
                    }
                    if ui
                        .button("")
                        .icon(IconName::Download)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Save response to file"))
                        .clicked()
                    {
                        if let Some(response) = run.response.as_ref() {
                            *action = ResponseAction::Download(formatted_body(response, *format));
                        }
                    }
                }
                if ui
                    .button("")
                    .icon(IconName::Trash)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Clear response"))
                    .clicked()
                {
                    *action = ResponseAction::Clear;
                }
            });
        }
    }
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

/// The response body: source with a line-number gutter and syntax
/// highlighting. The body is always shown as source; there is no rendered
/// preview mode.
///
/// For JSON/XML responses the official QueryResultFilter floats at the
/// bottom-right over the body instead of taking a row above it, so the
/// response never shifts down when the filter is shown or hidden. The text
/// comes from the cache's base or filtered view.
#[allow(clippy::too_many_arguments)]
pub(crate) fn response_body(
    ui: &mut Ui<'_>,
    run: &RequestRun,
    cache: &ResponseBodyCache,
    format: ResponseFormat,
    search: &mut String,
    filter_expanded: &mut bool,
    folded: &mut crate::code_editor::FoldedBlocks,
) {
    let t = ui.theme();
    let line_height = (t.font_size * 1.4).round();
    let view = cache.view();
    // Official QueryResult: the response editor fills the pane on the theme
    // base background with no separate card border (CodeEditor's border is
    // the same color as its background) and no inner padding.
    ui.column()
        .w_fill()
        .h_fill()
        .overflow_hidden()
        .children(|ui| {
            ui.scroll().w_fill().h_fill().children(|ui| {
                if let Some(error) = &run.error {
                    ui.text(error).text_color(t.danger);
                    ui.separator();
                }
                if view.body.trim().is_empty() {
                    return;
                }
                if let Some(truncated) = &view.truncated {
                    // Too large to number and color every frame.
                    ui.text(truncated.as_str()).mono().text_sm().selectable();
                    return;
                }
                // One row per line keeps the gutter aligned; a very large
                // body falls back to the single colored paragraph.
                if view.lines.len() <= 5_000 && !view.lines.is_empty() {
                    // The blocks of a structured body can be folded away.
                    crate::code_editor::foldable_code(
                        ui,
                        &view.body,
                        format.highlight_kind(),
                        format.fold_kind(),
                        "response_body",
                        folded,
                        &view.lines,
                        &view.folds,
                        &view.line_starts,
                    );
                } else if !view.flat_spans.is_empty() {
                    ui.rich_text::<()>(|rt| {
                        for span in &view.flat_spans {
                            rt.text(&span.text)
                                .mono()
                                .text_color(crate::code_editor::token_color(&t, span.token));
                        }
                    })
                    .line_height(line_height)
                    .text_size(t.font_size);
                } else {
                    // Lines were built on demand from the cached body.
                    for (index, spans) in view.lines.iter().enumerate() {
                        numbered_line(ui, index + 1, spans, &t, 30.0, line_height);
                    }
                }
            });
            if format.accepts_filter() {
                response_filter(ui, search, filter_expanded, format);
            }
        });
}

/// Official QueryResultFilter: a funnel at the bottom-right over the response
/// body that expands into a filter input over the body, and clears the filter
/// when closed. It floats over the content instead of taking a layout row, so
/// the response body never moves down. The placeholder and tooltip follow the
/// official JSONPath/XPath modes.
fn response_filter(
    ui: &mut Ui<'_>,
    search: &mut String,
    expanded: &mut bool,
    format: ResponseFormat,
) {
    let t = ui.theme();
    let (placeholder, tooltip) = match format {
        ResponseFormat::Json => ("$.store.books..author", tr("Filter with JSONPath")),
        ResponseFormat::Xml => ("/store/books//author", tr("Filter with XPath")),
        _ => return,
    };
    let mut toggle = false;
    ui.row()
        .absolute()
        .inset_x(0)
        .bottom(0)
        .px(8)
        .py(16)
        .gap(8)
        .items_center()
        .justify_end()
        .children(|ui| {
            if *expanded {
                // Official StyledWrapper `.response-filter input`: theme base
                // background, 1px theme border2 (border_strong) and small
                // radius; CPUI's framed input uses the card surface instead.
                let (input, frame) = ui
                    .row()
                    .w_fill()
                    .ml(56)
                    .h(30)
                    .px(8)
                    .items_center()
                    .bg(t.background)
                    .border(1, t.border_strong)
                    .rounded(t.radius_sm)
                    .children_with_response(|ui| {
                        ui.text_input(search)
                            .placeholder(placeholder)
                            .unframed()
                            .w_fill()
                            .response()
                    });
                if frame.clicked() {
                    ui.focus(&input);
                }
                if ui
                    .button("")
                    .icon(IconName::Close)
                    .icon_only()
                    .ghost()
                    .tooltip(tr("Close"))
                    .clicked()
                {
                    toggle = true;
                }
            } else if ui
                .button("")
                .icon(IconName::Filter)
                .icon_only()
                .ghost()
                .tooltip(tooltip)
                .clicked()
            {
                toggle = true;
            }
        });
    if toggle {
        if *expanded {
            search.clear();
        }
        *expanded = !*expanded;
    }
}

pub(crate) fn response_headers(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    let Some(response) = &run.response else {
        return;
    };
    // Official ResponseHeaders: a rounded, bordered two-column table with
    // 4px/8px cell padding, 1px grid lines, a transparent header row and
    // striped odd body rows.
    let striped = if t.is_dark() { t.muted } else { t.surface };
    let total_width = (ui.available_width() - 2.0).max(240.0);
    let name_w = (total_width * 0.38).clamp(140.0, 320.0);
    ui.column()
        .w_fill()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            ui.row().w_fill().h(28.0).items_stretch().children(|ui| {
                ui.row()
                    .w(name_w)
                    .h_fill()
                    .items_center()
                    .px(8.0)
                    .children(|ui| {
                        ui.text(tr("Name"))
                            .text_sm()
                            .font_bold()
                            .text_color(t.muted_foreground);
                    });
                ui.vertical_separator();
                ui.row()
                    .w_fill()
                    .h_fill()
                    .items_center()
                    .px(8.0)
                    .children(|ui| {
                        ui.text(tr("Value"))
                            .text_sm()
                            .font_bold()
                            .text_color(t.muted_foreground);
                    });
            });
            for (index, (name, value)) in response.headers.iter().enumerate() {
                ui.separator();
                ui.row()
                    .w_fill()
                    .items_stretch()
                    .when(index % 2 == 0, |row| row.bg(striped))
                    .children(|ui| {
                        ui.column().w(name_w).px(8.0).py(4.0).children(|ui| {
                            ui.text(name.as_str()).text_sm().selectable();
                        });
                        ui.vertical_separator();
                        ui.column().w_fill().px(8.0).py(4.0).children(|ui| {
                            ui.text(value.as_str()).text_sm().w_fill().selectable();
                        });
                    });
            }
        });
}

pub(crate) fn response_tests(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if run.assertions.is_empty() && run.tests.is_empty() {
        ui.text(tr("No tests found")).muted().text_sm();
        return;
    }
    let section = |ui: &mut Ui<'_>, title: &str, results: &[(String, bool, Option<String>)]| {
        if results.is_empty() {
            return;
        }
        let passed = results.iter().filter(|(_, passed, _)| *passed).count();
        let failed = results.len() - passed;
        ui.column().w_fill().gap(4).children(|ui| {
            ui.text(format!(
                "{title} ({}), Passed: {passed}, Failed: {failed}",
                results.len()
            ))
            .font_bold();
            for (label, ok, error) in results {
                let color = if *ok { t.success } else { t.danger };
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.icon(if *ok {
                        IconName::Check
                    } else {
                        IconName::Close
                    })
                    .size(14)
                    .text_color(color);
                    ui.text(label.clone()).text_sm().text_color(color);
                });
                if let Some(error) = error {
                    ui.text(error.clone()).text_sm().text_color(color).ml(20);
                }
            }
        });
    };
    let tests: Vec<(String, bool, Option<String>)> = run
        .tests
        .iter()
        .map(|test| (test.name.clone(), test.passed, test.error.clone()))
        .collect();
    let assertions: Vec<(String, bool, Option<String>)> = run
        .assertions
        .iter()
        .map(|assertion| {
            (
                format!("{}: {}", assertion.name, assertion.expected),
                assertion.passed,
                assertion.error.clone(),
            )
        })
        .collect();
    section(ui, tr("Tests"), &tests);
    section(ui, tr("Assertions"), &assertions);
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
        ui.text(format_duration(run.duration_ms)).mono().text_sm();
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

/// The official `formatSize(size, 2)`: bytes with no space, two decimals
/// from KB up.
pub(crate) fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{:.2}KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.2}MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.2}GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

/// The official `formatDuration`: whole milliseconds under a second, seconds
/// with two decimals from a second up.
pub(crate) fn format_duration(duration_ms: u128) -> String {
    if duration_ms < 1000 {
        format!("{duration_ms}ms")
    } else {
        format!("{:.2}s", duration_ms as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{App, Context, Offscreen, Theme};

    struct Stream {
        lines: Vec<String>,
        total: usize,
        partial: String,
        truncated: bool,
    }

    impl App for Stream {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            response_stream_body(ui, &self.lines, self.total, &self.partial, self.truncated);
        }
    }

    #[test]
    fn the_streaming_body_draws_in_both_themes_at_narrow_and_wide_widths() {
        for dark in [false, true] {
            for width in [380.0f32, 1200.0] {
                let mut app = Stream {
                    lines: vec![
                        "{\"a\": 1}".to_string(),
                        String::new(),
                        "partial".to_string(),
                    ],
                    // Older lines were dropped, so the numbering starts after
                    // them; the arriving line follows the complete ones.
                    total: 5,
                    partial: "still arriving".to_string(),
                    truncated: true,
                };
                let mut ctx = Context::new(if dark { Theme::dark() } else { Theme::light() });
                let mut target = Offscreen::new(width, 480.0, 1.0).expect("target");
                for _ in 0..3 {
                    ctx.frame(&mut target, &mut app);
                }
            }
        }
    }
}
