//! Markdown document model for the Docs editor.
//!
//! The official Docs tab edits rich text (TipTap) and serializes it back to
//! Markdown. CPUI has no HTML contenteditable surface, so this module keeps a
//! small block/inline model of the common Markdown syntax: it parses the
//! stored Markdown, the visual editor edits the model, and every edit is
//! serialized back so the collection files keep plain Markdown.

use super::*;

/// The formatting of a run of text. Link targets travel with the run so
/// serializing a link kept its destination.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SpanStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub link: Option<String>,
    pub image: bool,
}

/// A run of visible text in one style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub text: String,
    pub style: SpanStyle,
}

/// Inline content of one paragraph-like block.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct TextBlock {
    pub spans: Vec<Span>,
}

impl TextBlock {
    pub(crate) fn from_plain(text: &str) -> Self {
        let mut block = Self::default();
        block.push_span(text, SpanStyle::default());
        block
    }

    pub(crate) fn push_span(&mut self, text: &str, style: SpanStyle) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.spans.last_mut() {
            if last.style == style {
                last.text.push_str(text);
                return;
            }
        }
        self.spans.push(Span {
            text: text.to_string(),
            style,
        });
    }

    pub(crate) fn normalize(&mut self) {
        let mut out: Vec<Span> = Vec::with_capacity(self.spans.len());
        for span in self.spans.drain(..) {
            if span.text.is_empty() {
                continue;
            }
            if let Some(last) = out.last_mut() {
                if last.style == span.style {
                    last.text.push_str(&span.text);
                    continue;
                }
            }
            out.push(span);
        }
        self.spans = out;
    }

    pub(crate) fn plain(&self) -> String {
        let mut out = String::new();
        for span in &self.spans {
            out.push_str(&span.text);
        }
        out
    }

    pub(crate) fn plain_len(&self) -> usize {
        self.spans.iter().map(|span| span.text.len()).sum()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.spans.iter().all(|span| span.text.is_empty())
    }

    /// The style of the character starting at byte offset `at`, if any.
    pub(crate) fn char_style(&self, at: usize) -> Option<&SpanStyle> {
        let mut start = 0;
        for span in &self.spans {
            let end = start + span.text.len();
            if at >= start && at < end {
                return Some(&span.style);
            }
            start = end;
        }
        None
    }

    /// The style a typed character inherits at `at`: the style of the
    /// character before the caret, or of the first character at the start of
    /// the block.
    pub(crate) fn style_before(&self, at: usize) -> SpanStyle {
        if at > 0 {
            let mut start = 0;
            for span in &self.spans {
                let end = start + span.text.len();
                if at > start && at <= end {
                    return span.style.clone();
                }
                start = end;
            }
        }
        self.spans
            .first()
            .map(|span| span.style.clone())
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColumnAlign {
    None,
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Table {
    pub header: Vec<TextBlock>,
    pub rows: Vec<Vec<TextBlock>>,
    pub align: Vec<ColumnAlign>,
}

impl Table {
    pub(crate) fn columns(&self) -> usize {
        self.header
            .len()
            .max(self.rows.iter().map(Vec::len).max().unwrap_or(0))
            .max(1)
    }

    pub(crate) fn normalize(&mut self) {
        let columns = self.columns();
        self.header.resize_with(columns, TextBlock::default);
        self.align.resize(columns, ColumnAlign::None);
        for row in &mut self.rows {
            row.resize_with(columns, TextBlock::default);
        }
        for cell in self
            .header
            .iter_mut()
            .chain(self.rows.iter_mut().flat_map(|row| row.iter_mut()))
        {
            cell.normalize();
        }
    }

    pub(crate) fn cell(&self, row: usize, col: usize) -> Option<&TextBlock> {
        if row == 0 {
            self.header.get(col)
        } else {
            self.rows.get(row - 1).and_then(|row| row.get(col))
        }
    }

    pub(crate) fn cell_mut(&mut self, row: usize, col: usize) -> Option<&mut TextBlock> {
        if row == 0 {
            self.header.get_mut(col)
        } else {
            self.rows.get_mut(row - 1).and_then(|row| row.get_mut(col))
        }
    }

    pub(crate) fn row_count(&self) -> usize {
        1 + self.rows.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ListMarker {
    Bullet,
    Ordered(u64),
    Task(bool),
}

impl ListMarker {
    pub(crate) fn prefix(&self, depth: usize) -> String {
        let indent = "  ".repeat(depth);
        match self {
            ListMarker::Bullet => format!("{indent}- "),
            ListMarker::Ordered(number) => format!("{indent}{number}. "),
            ListMarker::Task(true) => format!("{indent}- [x] "),
            ListMarker::Task(false) => format!("{indent}- [ ] "),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BlockKind {
    Paragraph(TextBlock),
    Heading {
        level: u8,
        text: TextBlock,
    },
    Quote(TextBlock),
    ListItem {
        depth: usize,
        marker: ListMarker,
        text: TextBlock,
    },
    Code {
        language: String,
        code: TextBlock,
    },
    Table(Table),
    Rule,
    Raw(String),
}

impl BlockKind {
    pub(crate) fn text_mut(&mut self) -> Option<&mut TextBlock> {
        match self {
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Quote(text) => Some(text),
            BlockKind::ListItem { text, .. } => Some(text),
            _ => None,
        }
    }

    pub(crate) fn is_list_item(&self) -> bool {
        matches!(self, BlockKind::ListItem { .. })
    }

    pub(crate) fn is_quote(&self) -> bool {
        matches!(self, BlockKind::Quote(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Block {
    pub id: u64,
    pub kind: BlockKind,
}

/// A parsed Markdown document. Block ids stay stable across edits so the
/// focused block keeps its widget focus while the document is re-serialized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MarkdownDoc {
    pub blocks: Vec<Block>,
    next_id: u64,
}

impl MarkdownDoc {
    pub(crate) fn parse(markdown: &str) -> Self {
        let mut doc = Self::default();
        let lines: Vec<&str> = markdown
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i];
            let trimmed = line.trim();
            if trimmed.is_empty() {
                i += 1;
                continue;
            }
            let leading = line.len() - line.trim_start().len();
            let rest = &line[leading..];
            // Fenced code blocks.
            if let Some((fence_char, fence_len, info)) = fence_open(rest) {
                let language = info.trim().to_string();
                let mut code = Vec::new();
                i += 1;
                while i < lines.len()
                    && !is_fence_close(lines[i].trim_start(), fence_char, fence_len)
                {
                    code.push(lines[i]);
                    i += 1;
                }
                if i < lines.len() {
                    i += 1;
                }
                doc.push(BlockKind::Code {
                    language,
                    code: TextBlock::from_plain(&code.join("\n")),
                });
                continue;
            }
            if let Some((level, text)) = heading(rest) {
                doc.push(BlockKind::Heading {
                    level,
                    text: parse_inline(text),
                });
                i += 1;
                continue;
            }
            if is_rule(rest) {
                doc.push(BlockKind::Rule);
                i += 1;
                continue;
            }
            if rest.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1].trim())
            {
                let (table, next) = parse_table(&lines, i);
                doc.push(BlockKind::Table(table));
                i = next;
                continue;
            }
            if let Some(text) = rest.strip_prefix('>') {
                let text = text.strip_prefix(' ').unwrap_or(text);
                doc.push(BlockKind::Quote(parse_inline(text.trim_end())));
                i += 1;
                continue;
            }
            if let Some((marker, text)) = list_item(line) {
                let depth = leading_indent_cols(&line[..line.len() - line.trim_start().len()]) / 2;
                doc.push(BlockKind::ListItem {
                    depth,
                    marker,
                    text: parse_inline(text.trim_end()),
                });
                i += 1;
                continue;
            }
            if looks_like_html(rest) {
                let mut raw = Vec::new();
                while i < lines.len() && !lines[i].trim().is_empty() {
                    raw.push(lines[i]);
                    i += 1;
                }
                doc.push(BlockKind::Raw(raw.join("\n")));
                continue;
            }
            // A paragraph runs until a blank line or another block.
            let mut parts = vec![trimmed];
            i += 1;
            while i < lines.len() {
                let next = lines[i].trim();
                if next.is_empty() || starts_block(lines[i]) {
                    break;
                }
                parts.push(next);
                i += 1;
            }
            doc.push(BlockKind::Paragraph(parse_inline(&parts.join(" "))));
        }
        doc
    }

    pub(crate) fn push(&mut self, kind: BlockKind) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        let id = self.next_id;
        self.blocks.push(Block { id, kind });
        id
    }

    pub(crate) fn new_id(&mut self) -> u64 {
        self.next_id = self.next_id.saturating_add(1);
        self.next_id
    }

    pub(crate) fn index_of(&self, id: u64) -> Option<usize> {
        self.blocks.iter().position(|block| block.id == id)
    }

    pub(crate) fn block(&self, id: u64) -> Option<&Block> {
        self.blocks.iter().find(|block| block.id == id)
    }

    pub(crate) fn block_mut(&mut self, id: u64) -> Option<&mut Block> {
        self.blocks.iter_mut().find(|block| block.id == id)
    }

    pub(crate) fn to_markdown(&self) -> String {
        let mut out = String::new();
        let mut previous: Option<&BlockKind> = None;
        for block in &self.blocks {
            let chunk = match &block.kind {
                BlockKind::Paragraph(text) if text.is_empty() => continue,
                kind => block_markdown(kind),
            };
            if let Some(prev) = previous {
                let tight = (prev.is_list_item() && block.kind.is_list_item())
                    || (prev.is_quote() && block.kind.is_quote());
                out.push_str(if tight { "\n" } else { "\n\n" });
            }
            out.push_str(&chunk);
            previous = Some(&block.kind);
        }
        out
    }
}

fn block_markdown(kind: &BlockKind) -> String {
    match kind {
        BlockKind::Paragraph(text) => protect_block_start(&inline_markdown(text, false)),
        BlockKind::Heading { level, text } => {
            let level = (*level).clamp(1, 6) as usize;
            let mut out = "#".repeat(level);
            out.push(' ');
            out.push_str(&inline_markdown(text, false));
            out
        }
        BlockKind::Quote(text) => {
            let body = inline_markdown(text, false);
            if body.is_empty() {
                ">".to_string()
            } else {
                format!("> {body}")
            }
        }
        BlockKind::ListItem {
            depth,
            marker,
            text,
        } => {
            let mut out = marker.prefix(*depth);
            out.push_str(&inline_markdown(text, false));
            out
        }
        BlockKind::Code { language, code } => {
            let code = code.plain();
            let fence = if code.contains("```") { "````" } else { "```" };
            if code.is_empty() {
                format!("{fence}{language}\n{fence}")
            } else {
                format!("{fence}{language}\n{code}\n{fence}")
            }
        }
        BlockKind::Table(table) => table_markdown(table),
        BlockKind::Rule => "---".to_string(),
        BlockKind::Raw(raw) => raw.clone(),
    }
}

fn table_markdown(table: &Table) -> String {
    let columns = table.columns();
    let mut lines = Vec::new();
    let mut header = String::from("|");
    for col in 0..columns {
        let cell = table
            .header
            .get(col)
            .map(|cell| inline_markdown(cell, true))
            .unwrap_or_default();
        header.push(' ');
        header.push_str(&cell);
        header.push_str(" |");
    }
    lines.push(header);
    let mut delimiter = String::from("|");
    for col in 0..columns {
        let marker = match table.align.get(col).copied().unwrap_or(ColumnAlign::None) {
            ColumnAlign::Left => ":---",
            ColumnAlign::Center => ":---:",
            ColumnAlign::Right => "---:",
            ColumnAlign::None => "---",
        };
        delimiter.push(' ');
        delimiter.push_str(marker);
        delimiter.push_str(" |");
    }
    lines.push(delimiter);
    for row in &table.rows {
        let mut line = String::from("|");
        for col in 0..columns {
            let cell = row
                .get(col)
                .map(|cell| inline_markdown(cell, true))
                .unwrap_or_default();
            line.push(' ');
            line.push_str(&cell);
            line.push_str(" |");
        }
        lines.push(line);
    }
    lines.join("\n")
}

fn inline_markdown(block: &TextBlock, table: bool) -> String {
    let mut out = String::new();
    for span in &block.spans {
        out.push_str(&span_markdown(span, table));
    }
    out
}

fn span_markdown(span: &Span, table: bool) -> String {
    let mut inner = if span.style.code {
        code_span_markdown(&span.text)
    } else {
        escape_text(&span.text, table)
    };
    if span.style.strike {
        inner = format!("~~{inner}~~");
    }
    match (span.style.bold, span.style.italic) {
        (true, true) => inner = format!("**_{inner}_**"),
        (true, false) => inner = format!("**{inner}**"),
        (false, true) => inner = format!("*{inner}*"),
        (false, false) => {}
    }
    if let Some(url) = &span.style.link {
        let url = link_url_markdown(url);
        inner = if span.style.image {
            format!("![{inner}]({url})")
        } else {
            format!("[{inner}]({url})")
        };
    }
    inner
}

fn code_span_markdown(text: &str) -> String {
    let mut longest = 0usize;
    let mut run = 0usize;
    for ch in text.chars() {
        if ch == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    let delimiter = "`".repeat(longest + 1);
    let pad = text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && !text.trim().is_empty());
    if pad {
        format!("{delimiter} {text} {delimiter}")
    } else {
        format!("{delimiter}{text}{delimiter}")
    }
}

fn link_url_markdown(url: &str) -> String {
    if url.chars().any(char::is_whitespace) && !url.starts_with('<') {
        format!("<{}>", url.replace('>', "%3E"))
    } else {
        url.to_string()
    }
}

fn escape_text(text: &str, table: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    for (index, ch) in chars.iter().copied().enumerate() {
        match ch {
            '\\' | '`' | '*' | '[' | ']' => {
                out.push('\\');
                out.push(ch);
            }
            '_' => {
                let prev_word = index > 0 && chars[index - 1].is_alphanumeric();
                let next_word = index + 1 < chars.len() && chars[index + 1].is_alphanumeric();
                if !(prev_word && next_word) {
                    out.push('\\');
                }
                out.push('_');
            }
            '~' => {
                let paired = (index > 0 && chars[index - 1] == '~')
                    || (index + 1 < chars.len() && chars[index + 1] == '~');
                if paired {
                    out.push('\\');
                }
                out.push('~');
            }
            '|' if table => {
                out.push('\\');
                out.push('|');
            }
            _ => out.push(ch),
        }
    }
    out
}

/// Keeps a paragraph from turning into another block when it is parsed back.
fn protect_block_start(markdown: &str) -> String {
    let mut out = markdown.to_string();
    if out.is_empty() {
        return out;
    }
    let trimmed = out.trim_start();
    let offset = out.len() - trimmed.len();
    let first = trimmed.chars().next().unwrap_or('\0');
    let mut needs_escape = false;
    if first == '#' || first == '>' {
        needs_escape = true;
    } else if matches!(first, '-' | '*' | '+') {
        let after = trimmed[first.len_utf8()..].chars().next();
        needs_escape = after.is_none() || after.is_some_and(char::is_whitespace);
    } else if first.is_ascii_digit() {
        let digits = trimmed.chars().take_while(char::is_ascii_digit).count();
        let rest = &trimmed[digits..];
        if let Some(rest) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')')) {
            if rest.chars().next().is_none_or(char::is_whitespace) {
                // Escape the delimiter, as backslashes only escape punctuation.
                out.insert(offset + digits, '\\');
                return out;
            }
        }
    }
    if is_rule(trimmed) {
        needs_escape = true;
    }
    if needs_escape {
        out.insert(offset, '\\');
    }
    out
}

fn fence_open(line: &str) -> Option<(char, usize, &str)> {
    let fence = line.chars().next().filter(|ch| matches!(ch, '`' | '~'))?;
    let len = line.chars().take_while(|ch| *ch == fence).count();
    if len < 3 {
        return None;
    }
    let info = &line[len..];
    Some((fence, len, info.trim()))
}

fn is_fence_close(line: &str, fence: char, len: usize) -> bool {
    line.chars().take_while(|ch| *ch == fence).count() >= len
        && line
            .chars()
            .skip_while(|ch| *ch == fence)
            .all(|ch| ch.is_whitespace())
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some((hashes as u8, rest.trim()))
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

fn leading_indent_cols(ws: &str) -> usize {
    ws.chars().map(|ch| if ch == '\t' { 4 } else { 1 }).sum()
}

fn list_item(line: &str) -> Option<(ListMarker, &str)> {
    let rest = line.trim_start();
    let (mut marker, mut text) = if let Some(text) = rest
        .strip_prefix("- ")
        .or_else(|| rest.strip_prefix("* "))
        .or_else(|| rest.strip_prefix("+ "))
    {
        (ListMarker::Bullet, text)
    } else if rest == "-" || rest == "*" || rest == "+" {
        (ListMarker::Bullet, "")
    } else {
        let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits == 0 {
            return None;
        }
        let after = &rest[digits..];
        let text = after
            .strip_prefix(". ")
            .or_else(|| after.strip_prefix(") "))?;
        let number = rest[..digits].parse::<u64>().unwrap_or(1);
        (ListMarker::Ordered(number), text)
    };
    if text.starts_with("[ ] ") || text == "[ ]" {
        marker = ListMarker::Task(false);
        text = text.strip_prefix("[ ]").unwrap_or(text);
        text = text.strip_prefix(' ').unwrap_or(text);
    } else if text.starts_with("[x] ") || text.starts_with("[X] ") || text == "[x]" || text == "[X]"
    {
        marker = ListMarker::Task(true);
        text = text
            .strip_prefix("[x]")
            .or_else(|| text.strip_prefix("[X]"))
            .unwrap_or(text);
        text = text.strip_prefix(' ').unwrap_or(text);
    }
    Some((marker, text))
}

fn looks_like_html(line: &str) -> bool {
    let Some(rest) = line.strip_prefix('<') else {
        return false;
    };
    let Some(first) = rest.chars().next() else {
        return false;
    };
    if first == '!' || first == '?' || first == '/' {
        return true;
    }
    if !first.is_ascii_alphabetic() {
        return false;
    }
    // Autolinks such as <https://example.com> are inline, not HTML blocks.
    if line.contains("://") && line.ends_with('>') && !line[1..line.len() - 1].contains(' ') {
        return false;
    }
    true
}

fn starts_block(line: &str) -> bool {
    let rest = line.trim_start();
    fence_open(rest).is_some()
        || heading(rest).is_some()
        || is_rule(rest)
        || rest.starts_with('>')
        || list_item(line).is_some()
        || looks_like_html(rest)
}

fn split_table_row(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars().peekable();
    let mut in_code = false;
    let mut code_ticks = 0usize;
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                if next == '|' && !in_code {
                    cell.push('|');
                } else {
                    cell.push('\\');
                    cell.push(next);
                }
                continue;
            }
        }
        if ch == '`' {
            let mut run = 1usize;
            while chars.peek() == Some(&'`') {
                chars.next();
                run += 1;
            }
            if in_code {
                if run == code_ticks {
                    in_code = false;
                }
            } else {
                in_code = true;
                code_ticks = run;
            }
            for _ in 0..run {
                cell.push('`');
            }
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(cell.trim().to_string());
            cell.clear();
            continue;
        }
        cell.push(ch);
    }
    cells.push(cell.trim().to_string());
    cells
}

fn parse_table(lines: &[&str], start: usize) -> (Table, usize) {
    let header_cells = split_table_row(lines[start]);
    let delimiter_cells = split_table_row(lines[start + 1].trim());
    let columns = header_cells.len().max(1);
    let header: Vec<TextBlock> = header_cells.iter().map(|cell| parse_inline(cell)).collect();
    let mut align = Vec::with_capacity(columns);
    for col in 0..columns {
        let marker = delimiter_cells
            .get(col)
            .map(String::as_str)
            .unwrap_or("---");
        let left = marker.starts_with(':');
        let right = marker.ends_with(':');
        align.push(match (left, right) {
            (true, true) => ColumnAlign::Center,
            (true, false) => ColumnAlign::Left,
            (false, true) => ColumnAlign::Right,
            (false, false) => ColumnAlign::None,
        });
    }
    let mut rows = Vec::new();
    let mut i = start + 2;
    while i < lines.len() {
        let line = lines[i].trim();
        if line.is_empty() || !line.contains('|') {
            break;
        }
        let mut row: Vec<TextBlock> = split_table_row(line)
            .iter()
            .map(|cell| parse_inline(cell))
            .collect();
        row.resize_with(columns, TextBlock::default);
        rows.push(row);
        i += 1;
    }
    let mut table = Table {
        header,
        rows,
        align,
    };
    table.normalize();
    (table, i)
}

fn parse_inline(text: &str) -> TextBlock {
    let chars: Vec<char> = text.chars().collect();
    let mut block = TextBlock::default();
    parse_inline_chars(&chars, SpanStyle::default(), &mut block);
    block.normalize();
    block
}

fn push_literal(block: &mut TextBlock, text: &str, style: &SpanStyle) {
    block.push_span(text, style.clone());
}

fn parse_inline_chars(chars: &[char], style: SpanStyle, out: &mut TextBlock) {
    let mut buffer = String::new();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        // CommonMark backslashes only escape ASCII punctuation; `C:\Users`
        // keeps its backslash.
        if ch == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            buffer.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == '`' {
            let mut run = 1;
            while i + run < chars.len() && chars[i + run] == '`' {
                run += 1;
            }
            if let Some(close) = find_backtick_close(chars, i + run, run) {
                let mut content: String = chars[i + run..close].iter().collect();
                if content.starts_with(' ') && content.ends_with(' ') && !content.trim().is_empty()
                {
                    content = content[1..content.len() - 1].to_string();
                }
                flush_buffer(out, &mut buffer, &style);
                let mut code_style = style.clone();
                code_style.code = true;
                push_literal(out, &content, &code_style);
                i = close + run;
                continue;
            }
        }
        if ch == '<' {
            if let Some(close) = chars[i + 1..].iter().position(|c| *c == '>') {
                let close = i + 1 + close;
                let inside: String = chars[i + 1..close].iter().collect();
                if inside.starts_with("http://")
                    || inside.starts_with("https://")
                    || inside.starts_with("mailto:")
                {
                    flush_buffer(out, &mut buffer, &style);
                    let mut link = style.clone();
                    link.link = Some(inside.clone());
                    let text = if inside.starts_with("mailto:") {
                        inside.trim_start_matches("mailto:").to_string()
                    } else {
                        inside
                    };
                    push_literal(out, &text, &link);
                    i = close + 1;
                    continue;
                }
            }
        }
        if matches!(ch, '*' | '_')
            && i + 2 < chars.len()
            && chars[i + 1] == ch
            && chars[i + 2] == ch
        {
            if let Some(offset) = find_triple(&chars[i + 3..], ch) {
                let inner = &chars[i + 3..i + 3 + offset];
                if !inner.is_empty() {
                    flush_buffer(out, &mut buffer, &style);
                    let mut next = style.clone();
                    next.bold = true;
                    next.italic = true;
                    parse_inline_chars(inner, next, out);
                    i += offset + 6;
                    continue;
                }
            }
        }
        if matches!(ch, '*' | '_' | '~') && i + 1 < chars.len() && chars[i + 1] == ch {
            let doubled = ch == '~' || ch == '*' || ch == '_';
            if doubled {
                if let Some(offset) = find_double(&chars[i + 2..], ch) {
                    let inner = &chars[i + 2..i + 2 + offset];
                    if !inner.is_empty() {
                        flush_buffer(out, &mut buffer, &style);
                        let mut next = style.clone();
                        if ch == '~' {
                            next.strike = true;
                        } else {
                            next.bold = true;
                        }
                        parse_inline_chars(inner, next, out);
                        i += offset + 4;
                        continue;
                    }
                }
            }
        }
        if matches!(ch, '*' | '_') {
            let after = &chars[i + 1..];
            let intraword = ch == '_' && i > 0 && chars[i - 1].is_alphanumeric();
            let can_open = !intraword
                && after
                    .first()
                    .is_some_and(|c| !c.is_whitespace() && *c != ch)
                && !(ch == '_' && after.first().is_some_and(|c| c.is_alphanumeric()) && i > 0);
            if can_open {
                if let Some(offset) = find_emphasis_close(after, ch) {
                    let inner = &after[..offset];
                    if !inner.is_empty() {
                        flush_buffer(out, &mut buffer, &style);
                        let mut next = style.clone();
                        next.italic = true;
                        parse_inline_chars(inner, next, out);
                        i += offset + 2;
                        continue;
                    }
                }
            }
        }
        if ch == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(end) = try_link(chars, i + 1, &style, true, out, &mut buffer) {
                i = end;
                continue;
            }
        }
        if ch == '[' {
            if let Some(end) = try_link(chars, i, &style, false, out, &mut buffer) {
                i = end;
                continue;
            }
        }
        buffer.push(ch);
        i += 1;
    }
    flush_buffer(out, &mut buffer, &style);
}

fn flush_buffer(out: &mut TextBlock, buffer: &mut String, style: &SpanStyle) {
    if !buffer.is_empty() {
        out.push_span(buffer, style.clone());
        buffer.clear();
    }
}

/// Tries to parse `[label](url)` at `open` (the '[' index). Returns the index
/// after the closing ')' on success.
fn try_link(
    chars: &[char],
    open: usize,
    style: &SpanStyle,
    image: bool,
    out: &mut TextBlock,
    buffer: &mut String,
) -> Option<usize> {
    let mut depth = 0usize;
    let mut close = None;
    let mut j = open;
    while j < chars.len() {
        match chars[j] {
            '\\' if j + 1 < chars.len() && chars[j + 1].is_ascii_punctuation() => {
                j += 2;
                continue;
            }
            '[' => depth += 1,
            ']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            _ => {}
        }
        j += 1;
    }
    let close = close?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let mut paren = 0usize;
    let mut end = None;
    let mut k = close + 2;
    while k < chars.len() {
        match chars[k] {
            '\\' if k + 1 < chars.len() && chars[k + 1].is_ascii_punctuation() => {
                k += 2;
                continue;
            }
            '(' => paren += 1,
            ')' => {
                if paren == 0 {
                    end = Some(k);
                    break;
                }
                paren -= 1;
            }
            _ => {}
        }
        k += 1;
    }
    let end = end?;
    let label = &chars[open + 1..close];
    let mut url: String = chars[close + 2..end].iter().collect();
    url = url.trim().to_string();
    if url.starts_with('<') && url.ends_with('>') && url.len() >= 2 {
        url = url[1..url.len() - 1].to_string();
    }
    if url.is_empty() {
        return None;
    }
    flush_buffer(out, buffer, style);
    let mut link_style = style.clone();
    link_style.link = Some(url.clone());
    link_style.image = image;
    if label.is_empty() {
        push_literal(out, &url, &link_style);
    } else {
        parse_inline_chars(label, link_style, out);
    }
    Some(end + 1)
}

fn find_backtick_close(chars: &[char], from: usize, run: usize) -> Option<usize> {
    let mut i = from;
    while i < chars.len() {
        if chars[i] == '`' {
            let mut count = 1;
            while i + count < chars.len() && chars[i + count] == '`' {
                count += 1;
            }
            if count == run {
                return Some(i);
            }
            i += count;
            continue;
        }
        i += 1;
    }
    None
}

/// Finds the closing `**` (or `__` / `~~`) of a doubled span.
fn find_double(chars: &[char], delimiter: char) -> Option<usize> {
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            i += 2;
            continue;
        }
        if chars[i] == delimiter && chars[i + 1] == delimiter {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the closing `***` / `___` of a bold-italic span.
fn find_triple(chars: &[char], delimiter: char) -> Option<usize> {
    let mut i = 0;
    while i + 2 < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            i += 2;
            continue;
        }
        if chars[i] == delimiter && chars[i + 1] == delimiter && chars[i + 2] == delimiter {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Finds the closing `*`/`_` of an italic span; the closing marker must not be
/// part of a doubled marker and must end a word.
fn find_emphasis_close(chars: &[char], delimiter: char) -> Option<usize> {
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\' && i + 1 < chars.len() && chars[i + 1].is_ascii_punctuation() {
            i += 2;
            continue;
        }
        if chars[i] == delimiter {
            let doubled = (i + 1 < chars.len() && chars[i + 1] == delimiter)
                || (i > 0 && chars[i - 1] == delimiter);
            if doubled {
                i += 1;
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

/// The Docs mode switch at the right end of the Docs tab row: switching to
/// Markdown shows the source editor, while the rendered view is directly
/// editable with visual formatting.
pub(crate) fn docs_toggle(ui: &mut Ui<'_>, preview: &mut bool) {
    let (label, icon) = if *preview {
        (tr("Markdown"), IconName::Code)
    } else {
        (tr("Rich Text"), IconName::Edit)
    };
    if ui
        .button(label)
        .small()
        .ghost()
        .icon(icon)
        .tooltip(if *preview {
            tr("Edit the Markdown source.")
        } else {
            tr("Edit with visual formatting.")
        })
        .clicked()
    {
        *preview = !*preview;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(block: &TextBlock) -> String {
        block.plain()
    }

    #[test]
    fn parses_inline_emphasis_code_links_and_strike() {
        let block = parse_inline("a **b** c *d* `e` [f](https://x) ~~g~~ snake_case_name * h **");
        assert_eq!(plain(&block), "a b c d e f g snake_case_name * h **");
        assert!(block
            .spans
            .iter()
            .any(|span| span.text == "b" && span.style.bold));
        assert!(block
            .spans
            .iter()
            .any(|span| span.text == "d" && span.style.italic));
        assert!(block
            .spans
            .iter()
            .any(|span| span.text == "e" && span.style.code));
        assert!(block
            .spans
            .iter()
            .any(|span| span.text == "f" && span.style.link.as_deref() == Some("https://x")));
        assert!(block
            .spans
            .iter()
            .any(|span| span.text == "g" && span.style.strike));
        assert!(!block
            .spans
            .iter()
            .any(|span| span.style.link.is_some() && span.text.contains("snake")));
    }

    #[test]
    fn parses_and_serializes_blocks() {
        let source = "\
# Title

Intro **bold** and [link](https://example.com).

- one
- [x] done
1. first

> quoted

| Name | Value |
| --- | :---: |
| a | b |

```json
{\"a\": 1}
```

---
";
        let doc = MarkdownDoc::parse(source);
        let kinds: Vec<&str> = doc
            .blocks
            .iter()
            .map(|block| match &block.kind {
                BlockKind::Heading { .. } => "h",
                BlockKind::Paragraph(_) => "p",
                BlockKind::ListItem { .. } => "li",
                BlockKind::Quote(_) => "q",
                BlockKind::Table(_) => "table",
                BlockKind::Code { .. } => "code",
                BlockKind::Rule => "rule",
                BlockKind::Raw(_) => "raw",
            })
            .collect();
        assert_eq!(
            kinds,
            ["h", "p", "li", "li", "li", "q", "table", "code", "rule"]
        );
        let serialized = doc.to_markdown();
        assert!(serialized.contains("# Title"));
        assert!(serialized.contains("Intro **bold** and [link](https://example.com)."));
        assert!(serialized.contains("- one\n- [x] done\n1. first"));
        assert!(serialized.contains("> quoted"));
        assert!(serialized.contains("| Name | Value |\n| --- | :---: |\n| a | b |"));
        assert!(serialized.contains("```json\n{\"a\": 1}\n```"));
        assert!(serialized.ends_with("---"));
        // Re-parsing the canonical output yields the same document.
        let reparsed = MarkdownDoc::parse(&serialized);
        assert_eq!(reparsed.to_markdown(), serialized);
    }

    #[test]
    fn round_trips_windows_paths_and_triple_emphasis() {
        let doc = MarkdownDoc::parse("Path C:\\Users\\name stays and ***both*** works.");
        let BlockKind::Paragraph(text) = &doc.blocks[0].kind else {
            panic!("expected paragraph");
        };
        assert_eq!(text.plain(), "Path C:\\Users\\name stays and both works.");
        assert!(text
            .spans
            .iter()
            .any(|span| span.text == "both" && span.style.bold && span.style.italic));
        let serialized = doc.to_markdown();
        let reparsed = MarkdownDoc::parse(&serialized);
        let BlockKind::Paragraph(text) = &reparsed.blocks[0].kind else {
            panic!("expected paragraph");
        };
        assert_eq!(text.plain(), "Path C:\\Users\\name stays and both works.");
    }

    #[test]
    fn preserves_bold_italic_combinations_and_escapes() {
        let mut block = TextBlock::default();
        let mut both = SpanStyle::default();
        both.bold = true;
        both.italic = true;
        block.push_span("both", both);
        block.push_span(" ", SpanStyle::default());
        block.push_span("*star*", SpanStyle::default());
        let markdown = inline_markdown(&block, false);
        assert_eq!(markdown, "**_both_** \\*star\\*");
        let parsed = parse_inline(&markdown);
        assert_eq!(parsed.plain(), "both *star*");
        assert!(parsed
            .spans
            .iter()
            .any(|span| span.text == "both" && span.style.bold && span.style.italic));
    }

    #[test]
    fn parses_tables_with_escaped_pipes_and_code() {
        let row = split_table_row("| a\\|b | `x|y` | c |");
        assert_eq!(row, ["a|b", "`x|y`", "c"]);
        let doc = MarkdownDoc::parse("| A | B |\n| :--- | ---: |\n| `x|y` | a\\|b |");
        let BlockKind::Table(table) = &doc.blocks[0].kind else {
            panic!("expected table");
        };
        assert_eq!(table.align, [ColumnAlign::Left, ColumnAlign::Right]);
        assert_eq!(table.rows[0][0].plain(), "x|y");
        assert_eq!(table.rows[0][1].plain(), "a|b");
        let serialized = doc.to_markdown();
        assert!(serialized.contains("| `x|y` | a\\|b |"), "{serialized}");
    }

    #[test]
    fn protects_paragraph_block_markers_and_lists() {
        let mut doc = MarkdownDoc::default();
        doc.push(BlockKind::Paragraph(TextBlock::from_plain("- not a list")));
        doc.push(BlockKind::Paragraph(TextBlock::from_plain(
            "# not a heading",
        )));
        doc.push(BlockKind::Paragraph(TextBlock::from_plain(
            "1. not ordered",
        )));
        let md = doc.to_markdown();
        assert_eq!(
            md,
            "\\- not a list\n\n\\# not a heading\n\n1\\. not ordered"
        );
        let reparsed = MarkdownDoc::parse(&md);
        assert!(reparsed
            .blocks
            .iter()
            .all(|block| matches!(block.kind, BlockKind::Paragraph(_))));
        assert_eq!(reparsed.to_markdown(), md);
    }

    #[test]
    fn parses_empty_and_raw_blocks_without_panicking() {
        let doc = MarkdownDoc::parse("<div class=\"note\">Note</div>\n\nAfter <b>x</b>.");
        assert!(matches!(doc.blocks[0].kind, BlockKind::Raw(_)));
        let serialized = doc.to_markdown();
        assert!(serialized.starts_with("<div class=\"note\">Note</div>"));
        assert!(serialized.contains("After <b>x</b>."));
        let empty = MarkdownDoc::parse("");
        assert!(empty.blocks.is_empty());
        assert_eq!(empty.to_markdown(), "");
        let unclosed = MarkdownDoc::parse("```rust\nlet x = 1;");
        assert!(matches!(unclosed.blocks[0].kind, BlockKind::Code { .. }));
        let _ = unclosed.to_markdown();
    }
}
