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
            body_cache.ensure_filter(&editor.response_search);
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
            let tabs = response_tabs(headers_count, tests_total, tests_failed);
            let active_tab = *response_tab;
            let events_label = if !editor.events.is_empty()
                || response.is_some_and(|run| !run.events.is_empty())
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
            if sending {
                groups.push(text_width(ui, small_font, tr("Sending...")) + 2.0);
            }
            if let Some(label) = &events_label {
                groups.push(text_width(ui, small_font, label) + 2.0);
            }
            if let Some(run) = response {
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
                let action_count = if active_tab != 2 {
                    if has_body {
                        4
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
                        response,
                        sending,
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
                                response,
                                sending,
                                events_label.as_deref(),
                                has_body,
                                &mut action,
                            );
                        });
                }
            }
            if *response_tab == 0 && has_body && !has_events {
                // The line filter follows the body rather than sharing the tab
                // row, where it would crowd the official status and actions.
                ui.row()
                    .w_fill()
                    .justify_end()
                    .items_center()
                    .children(|ui| {
                        ui.text_input(&mut editor.response_search)
                            .placeholder(tr("Filter lines"))
                            .w(160);
                    });
            }
            if format != editor.response_format {
                editor.response_format = format;
            }
            if let Some(run) = response {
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
                                &editor.response_search,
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

/// The right-hand side of the response tab row: format selector, sending and
/// event notes, status/time/size and the official action order Copy, Save as
/// example, Download, Clear. The pieces are grouped so the row keeps tight
/// gaps like the official header instead of spacing every icon apart.
#[allow(clippy::too_many_arguments)]
fn response_header_controls(
    ui: &mut Ui<'_>,
    response_tab: &mut usize,
    format: &mut ResponseFormat,
    response: Option<&std::sync::Arc<RequestRun>>,
    sending: bool,
    events_label: Option<&str>,
    has_body: bool,
    action: &mut ResponseAction,
) {
    let t = ui.theme();
    if *response_tab == 0 && response.is_some() {
        format_selector(ui, format);
    }
    if sending {
        ui.text(tr("Sending...")).text_sm().muted();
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
                if cache.body.trim().is_empty() {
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
