//! A small Markdown renderer for the Docs preview.
//!
//! The official Docs tab renders Markdown as rich text; CPUI has no HTML
//! surface, so this module turns the common Markdown blocks into native CPUI
//! elements. It covers headings, paragraphs with bold/italic/inline code/link
//! spans, lists and task lists, block quotes, fenced code (with the same
//! syntax highlighting as the editors), rules and simple tables.

use super::*;
use apicat_core::highlight::HighlightKind;

use crate::code_editor::{highlighted_lines, token_color};

/// Inline formatting of a text run. Link styling is separate from bold/italic
/// so `[**text**](url)` keeps both.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct InlineStyle {
    bold: bool,
    italic: bool,
    code: bool,
    link: bool,
}

/// The Docs mode switch, at the right end of the Docs tab row like the
/// official Docs action: "Edit" while previewing, "Preview" while editing.
pub(crate) fn docs_toggle(ui: &mut Ui<'_>, preview: &mut bool) {
    let (label, icon) = if *preview {
        (tr("Edit"), IconName::Edit)
    } else {
        (tr("Preview"), IconName::Eye)
    };
    if ui
        .button(label)
        .small()
        .ghost()
        .icon(icon)
        .tooltip(if *preview {
            tr("Switch to Edit to write Markdown.")
        } else {
            tr("Show the rendered documentation.")
        })
        .clicked()
    {
        *preview = !*preview;
    }
}

/// Renders request/folder docs as Markdown.
pub(crate) fn docs_preview(ui: &mut Ui<'_>, markdown: &str) {
    let t = ui.theme();
    if markdown.trim().is_empty() {
        ui.text(tr("No documentation yet.")).text_sm().muted();
        ui.text(tr("Switch to Edit to write Markdown."))
            .text_sm()
            .muted();
        return;
    }
    let lines: Vec<&str> = markdown.lines().collect();
    ui.column().w_fill().gap(6).children(|ui| {
        let mut i = 0;
        while i < lines.len() {
            let trimmed = lines[i].trim();
            if trimmed.is_empty() {
                i += 1;
                continue;
            }
            if let Some(fence) = trimmed.strip_prefix("```") {
                let language = fence.trim().to_string();
                let mut code = Vec::new();
                i += 1;
                while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                    code.push(lines[i]);
                    i += 1;
                }
                if i < lines.len() {
                    i += 1;
                }
                render_code(ui, &code.join("\n"), &language);
                continue;
            }
            if let Some((level, text)) = heading(trimmed) {
                render_heading(ui, level, text);
                i += 1;
                continue;
            }
            if is_rule(trimmed) {
                ui.column().w_fill().h(1).bg(t.border);
                i += 1;
                continue;
            }
            if trimmed.starts_with('>') {
                let mut quote = Vec::new();
                while i < lines.len() && lines[i].trim_start().starts_with('>') {
                    let line = lines[i].trim_start().trim_start_matches('>').trim_start();
                    quote.push(line.to_string());
                    i += 1;
                }
                render_quote(ui, &quote);
                continue;
            }
            if trimmed.contains('|')
                && i + 1 < lines.len()
                && is_table_separator(lines[i + 1].trim())
            {
                let header = table_cells(trimmed);
                i += 2;
                let mut rows = Vec::new();
                while i < lines.len() {
                    let line = lines[i].trim();
                    if line.is_empty() || !line.contains('|') {
                        break;
                    }
                    rows.push(table_cells(line));
                    i += 1;
                }
                render_table(ui, &header, &rows);
                continue;
            }
            if let Some(item) = list_item(trimmed) {
                render_list_item(ui, &item);
                i += 1;
                continue;
            }
            let mut paragraph = vec![trimmed.to_string()];
            i += 1;
            while i < lines.len() {
                let next = lines[i].trim();
                if next.is_empty() || starts_block(next) {
                    break;
                }
                paragraph.push(next.to_string());
                i += 1;
            }
            render_inline(
                ui,
                &paragraph.join(" "),
                t.font_size,
                InlineStyle::default(),
            );
        }
    });
}

fn starts_block(line: &str) -> bool {
    line.starts_with("```")
        || heading(line).is_some()
        || is_rule(line)
        || line.starts_with('>')
        || line.starts_with('|')
        || list_item(line).is_some()
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes, rest.trim()))
}

fn is_rule(line: &str) -> bool {
    let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 3
        && (compact.chars().all(|c| c == '-')
            || compact.chars().all(|c| c == '*')
            || compact.chars().all(|c| c == '_'))
}

fn is_table_separator(line: &str) -> bool {
    line.contains('-')
        && line
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
        && line.chars().filter(|c| *c == '-').count() >= 3
}

fn table_cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|')
        .map(|cell| cell.trim().to_string())
        .collect()
}

struct ListItem {
    depth: usize,
    marker: ListMarker,
    text: String,
}

enum ListMarker {
    Bullet,
    Ordered(String),
    Task(bool),
}

fn list_item(line: &str) -> Option<ListItem> {
    let indent = line.len() - line.trim_start().len();
    let rest = line.trim_start();
    let (marker, text) = if let Some(text) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        (ListMarker::Bullet, text)
    } else {
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let after = &rest[digits..];
        let text = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))?;
        (ListMarker::Ordered(rest[..digits].to_string()), text)
    };
    let (marker, text) = match text {
        text if text.starts_with("[ ] ") => (ListMarker::Task(false), &text[4..]),
        text if text.starts_with("[x] ") || text.starts_with("[X] ") => {
            (ListMarker::Task(true), &text[4..])
        }
        text => (marker, text),
    };
    Some(ListItem {
        depth: indent / 2,
        marker,
        text: text.trim_end().to_string(),
    })
}

fn render_heading(ui: &mut Ui<'_>, level: usize, text: &str) {
    let t = ui.theme();
    let size = match level {
        1 => (t.font_size * 1.5).round(),
        2 => (t.font_size * 1.28).round(),
        3 => (t.font_size * 1.12).round(),
        _ => t.font_size,
    };
    if level <= 2 {
        ui.column()
            .w_fill()
            .pt(if level == 1 { 6 } else { 2 })
            .children(|ui| {
                render_inline(
                    ui,
                    text,
                    size,
                    InlineStyle {
                        bold: true,
                        ..InlineStyle::default()
                    },
                );
            });
        if level == 1 {
            ui.column().w_fill().h(1).bg(t.border);
        }
    } else {
        render_inline(
            ui,
            text,
            size,
            InlineStyle {
                bold: true,
                ..InlineStyle::default()
            },
        );
    }
}

fn render_quote(ui: &mut Ui<'_>, lines: &[String]) {
    let t = ui.theme();
    ui.row().w_fill().items_start().gap(10).children(|ui| {
        ui.text("▎").text_color(t.accent);
        ui.column().w_fill().gap(2).children(|ui| {
            for line in lines {
                render_inline(
                    ui,
                    line,
                    t.font_size,
                    InlineStyle {
                        italic: true,
                        ..InlineStyle::default()
                    },
                );
            }
        });
    });
}

fn render_list_item(ui: &mut Ui<'_>, item: &ListItem) {
    let t = ui.theme();
    let size = t.font_size;
    ui.row()
        .w_fill()
        .items_start()
        .gap(8)
        .pl(8.0 + item.depth as f32 * 16.0)
        .children(|ui| {
            match &item.marker {
                ListMarker::Bullet => {
                    ui.text("•").text_color(t.muted_foreground);
                }
                ListMarker::Ordered(number) => {
                    ui.text(format!("{number}.")).text_color(t.muted_foreground);
                }
                ListMarker::Task(done) => {
                    ui.text(if *done { "☑" } else { "☐" }).text_color(if *done {
                        t.success
                    } else {
                        t.muted_foreground
                    });
                }
            }
            render_inline(ui, &item.text, size, InlineStyle::default());
        });
}

fn render_table(ui: &mut Ui<'_>, header: &[String], rows: &[Vec<String>]) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            render_table_row(ui, header, true);
            for row in rows {
                ui.column().w_fill().h(1).bg(t.border);
                render_table_row(ui, row, false);
            }
        });
}

fn render_table_row(ui: &mut Ui<'_>, cells: &[String], header: bool) {
    let t = ui.theme();
    ui.row().w_fill().items_start().children(|ui| {
        for cell in cells {
            ui.column().w_fill().px(8).py(6).children(|ui| {
                render_inline(
                    ui,
                    cell,
                    t.font_size_sm,
                    InlineStyle {
                        bold: header,
                        ..InlineStyle::default()
                    },
                );
            });
        }
    });
}

fn render_code(ui: &mut Ui<'_>, code: &str, language: &str) {
    let t = ui.theme();
    let kind = fence_kind(language);
    let size = (t.font_size - 1.0).max(11.0);
    let line_height = (size * 1.45).round();
    ui.column()
        .w_fill()
        .p(10)
        .bg(t.muted)
        .rounded(t.radius_sm)
        .children(|ui| {
            for spans in highlighted_lines(kind, code) {
                ui.rich_text::<()>(|rt| {
                    if spans.is_empty() {
                        rt.text(" ");
                        return;
                    }
                    for span in spans {
                        rt.text(&span.text)
                            .mono()
                            .text_color(token_color(&t, span.token));
                    }
                })
                .text_size(size)
                .line_height(line_height)
                .w_fill()
                .selectable();
            }
        });
}

fn fence_kind(language: &str) -> HighlightKind {
    match language.trim().to_ascii_lowercase().as_str() {
        "json" => HighlightKind::Json,
        "js" | "javascript" | "ts" | "typescript" | "jsx" | "tsx" => HighlightKind::JavaScript,
        "xml" | "html" | "svg" => HighlightKind::Markup,
        "md" | "markdown" => HighlightKind::Markdown,
        _ => HighlightKind::Plain,
    }
}

fn render_inline(ui: &mut Ui<'_>, text: &str, size: f32, base: InlineStyle) {
    let t = ui.theme();
    let spans = parse_inline(text, base);
    ui.rich_text::<()>(|rt| {
        if spans.is_empty() {
            rt.text(" ");
            return;
        }
        for (text, style) in &spans {
            if style.code {
                rt.text(text).mono().text_color(t.success);
                continue;
            }
            let run = rt.text(text);
            let run = if style.bold { run.font_bold() } else { run };
            let run = if style.italic { run.italic() } else { run };
            let run = if style.link {
                run.text_color(t.accent).underline()
            } else {
                run
            };
            let _ = run;
        }
    })
    .text_size(size)
    .line_height((size * 1.5).round())
    .w_fill()
    .selectable();
}

fn parse_inline(text: &str, base: InlineStyle) -> Vec<(String, InlineStyle)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    parse_inline_chars(&chars, base, &mut out);
    out
}

fn flush(buffer: &mut String, style: InlineStyle, out: &mut Vec<(String, InlineStyle)>) {
    if buffer.is_empty() {
        return;
    }
    push_run(out, buffer, style);
    buffer.clear();
}

fn push_run(out: &mut Vec<(String, InlineStyle)>, text: &str, style: InlineStyle) {
    if text.is_empty() {
        return;
    }
    if let Some((last, last_style)) = out.last_mut() {
        if *last_style == style {
            last.push_str(text);
            return;
        }
    }
    out.push((text.to_string(), style));
}

fn parse_inline_chars(chars: &[char], style: InlineStyle, out: &mut Vec<(String, InlineStyle)>) {
    let mut buffer = String::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            buffer.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == '`' {
            if let Some(offset) = chars[i + 1..].iter().position(|c| *c == '`') {
                let code: String = chars[i + 1..i + 1 + offset].iter().collect();
                flush(&mut buffer, style, out);
                let code_style = InlineStyle {
                    code: true,
                    ..style
                };
                push_run(out, &code, code_style);
                i += offset + 2;
                continue;
            }
        }
        if matches!(ch, '*' | '_') && i + 1 < chars.len() && chars[i + 1] == ch {
            if let Some(offset) = find_double(&chars[i + 2..], ch) {
                let inner = &chars[i + 2..i + 2 + offset];
                if !inner.is_empty() {
                    flush(&mut buffer, style, out);
                    let mut bold = style;
                    bold.bold = true;
                    parse_inline_chars(inner, bold, out);
                    i += offset + 4;
                    continue;
                }
            }
        }
        if matches!(ch, '*' | '_') {
            let after = &chars[i + 1..];
            let intraword = ch == '_' && i > 0 && chars[i - 1].is_alphanumeric();
            if !intraword && after.first().is_some_and(|c| !c.is_whitespace()) {
                if let Some(offset) = find_emphasis_close(after, ch) {
                    let inner = &after[..offset];
                    flush(&mut buffer, style, out);
                    let mut italic = style;
                    italic.italic = true;
                    parse_inline_chars(inner, italic, out);
                    i += offset + 2;
                    continue;
                }
            }
        }
        if ch == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|c| *c == ']') {
                let close = i + 1 + close;
                if close + 1 < chars.len() && chars[close + 1] == '(' {
                    if let Some(paren) = chars[close + 2..].iter().position(|c| *c == ')') {
                        let label = &chars[i + 1..close];
                        flush(&mut buffer, style, out);
                        let mut link = style;
                        link.link = true;
                        if label.is_empty() {
                            push_run(out, "[link]", link);
                        } else {
                            parse_inline_chars(label, link, out);
                        }
                        i = close + 2 + paren + 1;
                        continue;
                    }
                }
            }
        }
        buffer.push(ch);
        i += 1;
    }
    flush(&mut buffer, style, out);
}

/// Finds the closing `**` (or `__`) of a bold span.
fn find_double(chars: &[char], delimiter: char) -> Option<usize> {
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == delimiter && chars[i + 1] == delimiter {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the closing `*`/`_` of an italic span; the closing marker must not be
/// followed directly by another marker or start a word for underscores.
fn find_emphasis_close(chars: &[char], delimiter: char) -> Option<usize> {
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == delimiter {
            let doubled = i + 1 < chars.len() && chars[i + 1] == delimiter;
            if doubled {
                i += 2;
                continue;
            }
            let preceding_ok = i > 0 && !chars[i - 1].is_whitespace();
            let following_ok = i + 1 == chars.len() || !chars[i + 1].is_alphanumeric();
            if preceding_ok && following_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(spans: &[(String, InlineStyle)]) -> String {
        spans.iter().map(|(text, _)| text.as_str()).collect()
    }

    #[test]
    fn parses_inline_emphasis_code_and_links() {
        let spans = parse_inline("a **b** c *d* `e` [f](https://x)", InlineStyle::default());
        assert_eq!(plain(&spans), "a b c d e f");
        assert!(spans.iter().any(|(text, style)| text == "b" && style.bold));
        assert!(spans
            .iter()
            .any(|(text, style)| text == "d" && style.italic));
        assert!(spans.iter().any(|(text, style)| text == "e" && style.code));
        assert!(spans.iter().any(|(text, style)| text == "f" && style.link));
    }

    #[test]
    fn leaves_unmatched_markers_and_snake_case_alone() {
        let spans = parse_inline("a * b snake_case_name **", InlineStyle::default());
        assert_eq!(plain(&spans), "a * b snake_case_name **");
        assert!(spans.iter().all(|(_, style)| !style.italic && !style.bold));
    }

    #[test]
    fn recognizes_markdown_blocks() {
        assert_eq!(heading("## Title"), Some((2, "Title")));
        assert_eq!(heading("####### no"), None);
        assert!(is_rule("---"));
        assert!(!is_rule("--"));
        assert!(list_item("- one").is_some());
        assert!(matches!(
            list_item("  - [x] done").map(|item| item.marker),
            Some(ListMarker::Task(true))
        ));
        assert!(is_table_separator("| --- | :---: |"));
    }
}
