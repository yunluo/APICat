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

/// The find bar state of one request's code editors. The bar attaches to the
/// editor whose text area had focus when Ctrl+F opened it.
pub(crate) struct FindState {
    /// Which editor the bar edits: its `key` in `code_editor`.
    pub key: &'static str,
    pub query: String,
    /// The 1-based lines holding a match, refreshed every frame.
    pub matches: Vec<usize>,
    /// Where the navigation is, an index into `matches`.
    pub current: usize,
    /// Set by the navigation buttons; the text area scrolls to the current
    /// match once it has rendered.
    pub jump: bool,
}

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
/// colored with the syntax of its language and numbered like the response
/// body, all inside a scroll, so long snippets stay reachable.
pub(crate) fn code_preview(ui: &mut Ui<'_>, code: &str, kind: HighlightKind) {
    let t = ui.theme();
    let (line, _advance) = line_metrics(ui);
    let lines = highlighted_lines(kind, code);
    ui.scroll().w_fill().h(440.0).children(|ui| {
        for (index, spans) in lines.iter().enumerate() {
            crate::response::numbered_line(ui, index + 1, spans, &t, 26.0, line);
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
/// the invisible input's own scrolling. Ctrl+F opens a find bar on the editor
/// whose text area has focus; its state rides in `find`.
pub(crate) fn code_editor(
    ui: &mut Ui<'_>,
    code: &mut String,
    rows: u32,
    kind: HighlightKind,
    key: &'static str,
    scroll: &mut std::collections::HashMap<&'static str, f32>,
    find: &mut Option<FindState>,
    find_want: bool,
) {
    let t = ui.theme();
    let (line, advance) = line_metrics(ui);
    let gutter_width = 26.0;
    let gap = 10.0;
    let rows = rows.max(1);
    let viewport = line + advance * (rows - 1) as f32;
    let code_width = (ui.available_width() - gutter_width - gap).max(120.0);
    // The find bar lives on the editor whose text area had focus when
    // Ctrl+F was pressed; it is attached after the text area renders.
    let find_here = find.as_ref().is_some_and(|state| state.key == key);
    if find_here {
        find_bar(ui, find);
    }
    let offset_y = scroll.get(key).copied().unwrap_or(0.0);
    // A huge body is not worth coloring every frame; it keeps the plain editor.
    if code.chars().count() > 200_000 {
        if find_here {
            refresh_matches_text(find, code);
        }
        let mut response = None;
        ui.row().w_fill().gap(gap).items_start().children(|ui| {
            gutter(ui, code.lines().count().max(1), gutter_color(&t), line, advance);
            response = Some(
                ui.textarea(code)
                    .placeholder("...")
                    .mono()
                    .multiline(rows)
                    // Soft wrap would push the lines off their numbers.
                    .no_wrap()
                    .w_fill()
                    .response(),
            );
        });
        if let Some(response) = response {
            settle_find(ui, find, key, find_want, response, advance, viewport);
            scroll.insert(key, ui.scroll_offset(&response));
        }
        return;
    }
    let lines = highlighted_lines(kind, code);
    // While an input method composes, the input's own text must show: the
    // colored copy is hidden and the preedit appears in the normal color.
    let composing = !ui.input().preedit.is_empty();
    if find_here {
        refresh_matches(find, &lines);
    }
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
                            for (index, spans) in lines.iter().enumerate() {
                                // The matched row tints behind its glyphs. The
                                // tint rides on a wrapper: rich_text itself
                                // paints no background.
                                let highlight = find
                                    .as_ref()
                                    .filter(|state| state.key == key)
                                    .and_then(|state| state.matches.get(state.current))
                                    .is_some_and(|&found| found == index + 1);
                                ui.column()
                                    .w(code_width)
                                    .when(highlight, |row| row.bg(t.accent.alpha(0.22)))
                                    .children(|ui| {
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
                                    });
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
        settle_find(ui, find, key, find_want, response, advance, viewport);
        scroll.insert(key, ui.scroll_offset(&response));
    }
}

/// The find bar above the code area: the query, the match counter and the
/// navigation and close buttons.
fn find_bar(ui: &mut Ui<'_>, find: &mut Option<FindState>) {
    let t = ui.theme();
    ui.row().w_fill().pb(6).gap(6).items_center().children(|ui| {
        ui.icon(IconName::Search)
            .size(14)
            .text_color(t.muted_foreground);
        let Some(state) = find.as_mut() else {
            return;
        };
        ui.text_input(&mut state.query)
            .placeholder(tr("Find"))
            .w(220.0);
        let count = if state.query.is_empty() {
            String::new()
        } else {
            format!(
                "{}/{}",
                if state.matches.is_empty() {
                    0
                } else {
                    state.current + 1
                },
                state.matches.len()
            )
        };
        ui.text(count).text_sm().muted();
        if !state.matches.is_empty() {
            if ui
                .button("")
                .icon(IconName::ChevronUp)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Previous match"))
                .clicked()
            {
                state.current = (state.current + state.matches.len() - 1) % state.matches.len();
                state.jump = true;
            }
            if ui
                .button("")
                .icon(IconName::ChevronDown)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Next match"))
                .clicked()
            {
                state.current = (state.current + 1) % state.matches.len();
                state.jump = true;
            }
        }
        ui.spacer();
        if ui
            .button("")
            .icon(IconName::Close)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Close"))
            .clicked()
        {
            *find = None;
        }
    });
}

/// Recomputes the matched lines for the find bar from the colored lines.
fn refresh_matches(find: &mut Option<FindState>, lines: &[Vec<HighlightSpan>]) {
    let Some(state) = find else {
        return;
    };
    let query = state.query.to_lowercase();
    if query.is_empty() {
        state.matches.clear();
        state.current = 0;
        return;
    }
    let matches: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, spans)| {
            let joined: String = spans.iter().map(|span| span.text.as_str()).collect();
            joined.to_lowercase().contains(&query)
        })
        .map(|(index, _)| index + 1)
        .collect();
    if matches != state.matches {
        state.current = 0;
    }
    state.matches = matches;
}

/// The same match search over plain text, for the big-body plain editor.
fn refresh_matches_text(find: &mut Option<FindState>, code: &str) {
    let Some(state) = find else {
        return;
    };
    let query = state.query.to_lowercase();
    if query.is_empty() {
        state.matches.clear();
        state.current = 0;
        return;
    }
    let matches: Vec<usize> = code
        .lines()
        .enumerate()
        .filter(|(_, line)| line.to_lowercase().contains(&query))
        .map(|(index, _)| index + 1)
        .collect();
    if matches != state.matches {
        state.current = 0;
    }
    state.matches = matches;
}

/// Opens the find bar when Ctrl+F hit the focused text area, and scrolls to
/// the current match after a jump. Shared with the plain big-body editor.
fn settle_find(
    ui: &mut Ui<'_>,
    find: &mut Option<FindState>,
    key: &'static str,
    find_want: bool,
    response: cpui::Response,
    advance: f32,
    viewport: f32,
) {
    let focused = response.focused();
    if focused && find_want && find.as_ref().map(|state| state.key) != Some(key) {
        *find = Some(FindState {
            key,
            query: String::new(),
            matches: Vec::new(),
            current: 0,
            jump: false,
        });
    }
    let Some(state) = find else {
        return;
    };
    if state.key != key {
        return;
    }
    if state.jump {
        state.jump = false;
        if let Some(&line) = state.matches.get(state.current) {
            let target = ((line - 1) as f32 * advance - viewport / 3.0).max(0.0);
            ui.set_scroll_offset(&response, target);
        }
    }
}
