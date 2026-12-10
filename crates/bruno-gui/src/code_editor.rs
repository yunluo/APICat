//! A code area with a line-number gutter and syntax highlighting.
//!
//! The official app edits scripts, tests, docs and bodies in CodeMirror, which
//! colors the source as it is typed. A CPUI text input paints its text in one
//! color, so the colored copy is drawn underneath an unframed input whose own
//! text is transparent. Both use the same monospace face, line height and
//! scroll offsets, so the caret, selection and pointer land on the colored
//! glyphs.

use super::*;
use bruno_core::highlight::{self, HighlightKind, HighlightSpan, HighlightToken};
use cpui::Font;

/// The gutter color the official editor uses, sampled from the app.
fn gutter_color(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0xa8a8a8)
    } else {
        Color::hex(0x6e7781)
    }
}

/// The color of a token, shared with the response pane.
pub(crate) fn token_color(t: &Theme, token: HighlightToken) -> Color {
    match token {
        HighlightToken::Key
        | HighlightToken::Tag
        | HighlightToken::Keyword
        | HighlightToken::Func
        | HighlightToken::Property
        | HighlightToken::Heading
        | HighlightToken::Link => t.accent,
        HighlightToken::Str | HighlightToken::Code => t.success,
        HighlightToken::Number | HighlightToken::Attr => t.warning,
        HighlightToken::Bool | HighlightToken::Null => t.danger,
        HighlightToken::Comment => t.muted_foreground,
        _ => t.foreground,
    }
}

/// Splits the spans of a whole document into one list per line, keeping empty
/// lines so the overlay stays aligned with the text area. Shared with the
/// read-only response body.
pub(crate) fn highlighted_lines(kind: HighlightKind, text: &str) -> Vec<Vec<HighlightSpan>> {
    let expected = text.split('\n').count();
    let mut lines = match kind {
        HighlightKind::JavaScript => highlight::highlight_js_lines(text),
        HighlightKind::Markdown => highlight::highlight_markdown_lines(text),
        HighlightKind::Shell => highlight::highlight_shell_lines(text),
        HighlightKind::Python => highlight::highlight_python_lines(text),
        _ => split_spans(highlight::highlight(kind, text)),
    };
    lines.resize_with(expected, || Vec::new());
    lines
}

/// Splits spans that may contain newlines into per-line spans.
fn split_spans(spans: Vec<HighlightSpan>) -> Vec<Vec<HighlightSpan>> {
    let mut lines: Vec<Vec<HighlightSpan>> = vec![Vec::new()];
    for span in spans {
        let mut parts = span.text.split('\n');
        if let Some(first) = parts.next() {
            if !first.is_empty() {
                lines.last_mut().expect("one line").push(HighlightSpan {
                    text: first.to_string(),
                    token: span.token,
                });
            }
        }
        for part in parts {
            lines.push(Vec::new());
            if !part.is_empty() {
                lines.last_mut().expect("just pushed").push(HighlightSpan {
                    text: part.to_string(),
                    token: span.token,
                });
            }
        }
    }
    lines
}

/// The gutter of the code area, listing the line numbers. Each number is as
/// tall as a code line, with the same gap to the next, so the numbers line up
/// with the lines beside them.
fn gutter(ui: &mut Ui<'_>, lines: usize, color: Color, line: f32, advance: f32) {
    ui.column()
        .w(26.0)
        .items_end()
        .gap((advance - line).max(0.0))
        .children(|ui| {
            for number in 1..=lines {
                ui.text(number.to_string())
                    .mono()
                    .text_color(color)
                    .line_height(line)
                    .w(26.0)
                    .text_align(Align::End);
            }
        });
}

/// A read-only code area, used by the Generate Code dialog. The snippet is
/// colored with the syntax of its language and drawn inside a scroll, so the
/// first line is always shown and long snippets stay reachable.
pub(crate) fn code_preview(ui: &mut Ui<'_>, code: &str, kind: HighlightKind) {
    let t = ui.theme();
    let (line, _advance) = line_metrics(ui);
    let lines = highlighted_lines(kind, code);
    ui.scroll().w_fill().h(440.0).children(|ui| {
        for spans in &lines {
            ui.rich_text::<()>(|rt| {
                if spans.is_empty() {
                    // Keeps an empty line one line tall.
                    rt.text(" ");
                } else {
                    for span in spans {
                        rt.text(&span.text)
                            .mono()
                            .text_color(token_color(&t, span.token));
                    }
                }
            })
            .line_height(line)
            .text_size(t.font_size)
            .w_fill();
        }
    });
}

/// The line metrics of the editor: the glyph line and the pitch between lines,
/// the same values the text area uses.
fn line_metrics(ui: &Ui<'_>) -> (f32, f32) {
    let size = ui.theme().font_size;
    let metrics = ui.font_system().metrics(Font::mono(size));
    let line = (metrics.ascent + metrics.descent).ceil();
    let advance = (size * 1.5).max(line).round();
    (line, advance)
}

/// The code of a request, editable with syntax highlighting: a line-number
/// gutter beside colored text. `rows` sizes the viewport so it fills the
/// request pane, as the official CodeEditor does. The vertical scroll offset
/// of each editor is kept in `scroll` under `key`, so the colored copy follows
/// the invisible input's own scrolling.
pub(crate) fn code_editor(
    ui: &mut Ui<'_>,
    code: &mut String,
    rows: u32,
    kind: HighlightKind,
    key: &'static str,
    scroll: &mut std::collections::HashMap<&'static str, f32>,
) {
    let t = ui.theme();
    let (line, advance) = line_metrics(ui);
    let gutter_width = 26.0;
    let gap = 10.0;
    let rows = rows.max(1);
    let viewport = line + advance * (rows - 1) as f32;
    let code_width = (ui.available_width() - gutter_width - gap).max(120.0);
    let offset_y = scroll.get(key).copied().unwrap_or(0.0);
    // A huge body is not worth coloring every frame; it keeps the plain editor.
    if code.chars().count() > 200_000 {
        ui.row().w_fill().gap(gap).items_start().children(|ui| {
            gutter(ui, code.lines().count().max(1), gutter_color(&t), line, advance);
            ui.textarea(code)
                .placeholder("...")
                .mono()
                .multiline(rows)
                // Soft wrap would push the lines off their numbers.
                .no_wrap()
                .w_fill();
        });
        return;
    }
    let lines = highlighted_lines(kind, code);
    // While an input method composes, the input's own text must show: the
    // colored copy is hidden and the preedit appears in the normal color.
    let composing = !ui.input().preedit.is_empty();
    let mut response = None;
    ui.row().w_fill().items_start().gap(gap).children(|ui| {
        ui.column()
            .w(gutter_width)
            .h(viewport)
            .overflow_hidden()
            .children(|ui| {
                ui.column()
                    .w(gutter_width)
                    .items_end()
                    .gap((advance - line).max(0.0))
                    .offset(0.0, -offset_y)
                    .children(|ui| {
                        for number in 1..=lines.len() {
                            ui.text(number.to_string())
                                .mono()
                                .text_color(gutter_color(&t))
                                .line_height(line)
                                .w(gutter_width)
                                .text_align(Align::End);
                        }
                    });
            });
        ui.stack()
            .w(code_width)
            .h(viewport)
            .overflow_hidden()
            .children(|ui| {
                if !composing {
                    ui.column()
                        .w(code_width)
                        .gap((advance - line).max(0.0))
                        .offset(0.0, -offset_y)
                        .children(|ui| {
                            for spans in &lines {
                                ui.rich_text::<()>(|rt| {
                                    if spans.is_empty() {
                                        // Keeps an empty line one line tall.
                                        rt.text(" ");
                                    } else {
                                        for span in spans {
                                            rt.text(&span.text)
                                                .mono()
                                                .text_color(token_color(&t, span.token));
                                        }
                                    }
                                })
                                .line_height(line)
                                .text_size(t.font_size)
                                .w(code_width);
                            }
                        });
                }
                let mut theme = t;
                if !composing {
                    theme.foreground = theme.foreground.alpha(0.0);
                }
                response = Some(ui.with_theme(theme, |ui| {
                    ui.textarea(code)
                        .placeholder("...")
                        .mono()
                        .unframed()
                        .multiline(rows)
                        // Soft wrap would push the lines off their numbers.
                        .no_wrap()
                        .w_fill()
                        .response()
                }));
            });
    });
    if let Some(response) = response {
        scroll.insert(key, ui.scroll_offset(&response));
    }
}
