//! Code folding: the blocks of a text that can be collapsed.
//!
//! The editor shows a marker on the line that opens a block; collapsing it
//! hides the lines below until the block closes and leaves a placeholder
//! where its content was. JSON (and JavaScript) fold by brackets, markup by
//! matching tags, and YAML by indentation; all three answer with the same
//! `Fold` ranges, so the response pane draws them the same way.

/// The block syntax of a foldable text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FoldKind {
    /// Braces and brackets, skipping strings (JSON and JavaScript).
    Json,
    /// Matching open and close tags (XML and HTML).
    Markup,
    /// Indented lines below a key or list item.
    Yaml,
}

/// A block of lines that can be folded away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    /// The one-based line the block opens on.
    pub start: usize,
    /// The one-based line the block closes on.
    pub end: usize,
    /// The byte offset just past the opening bracket, tag or key.
    pub open_at: usize,
    /// The byte offset of the closing bracket or tag; for a YAML block, the
    /// end of its last line, since indentation has no closing mark.
    pub close_at: usize,
}

/// The foldable blocks of a text in `kind`.
pub fn folds_for(kind: FoldKind, text: &str) -> Vec<Fold> {
    match kind {
        FoldKind::Json => json_folds(text),
        FoldKind::Markup => markup_folds(text),
        FoldKind::Yaml => yaml_folds(text),
    }
}

/// The foldable blocks of a JSON text, found by the brackets that open them.
///
/// The blocks nest, and the outer one comes first: an editor draws the
/// markers of the innermost blocks on their own line.
pub fn folds(text: &str) -> Vec<Fold> {
    json_folds(text)
}

fn json_folds(text: &str) -> Vec<Fold> {
    let mut stack: Vec<(char, usize, usize)> = Vec::new();
    let mut found: Vec<Fold> = Vec::new();
    let mut line = 1usize;
    let mut offset = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
        let at = offset;
        offset += ch.len_utf8();
        match ch {
            '\n' => {
                line += 1;
                in_string = false;
                escaped = false;
                continue;
            }
            _ => {}
        }
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' | '[' => stack.push((ch, line, offset)),
            '}' | ']' => {
                let expected = if ch == '}' { '{' } else { '[' };
                // An unmatched closing bracket closes nothing.
                if stack.last().is_some_and(|(open, _, _)| *open == expected) {
                    let (_, start, open_at) = stack.pop().expect("checked above");
                    if line > start {
                        found.push(Fold {
                            start,
                            end: line,
                            open_at,
                            close_at: at,
                        });
                    }
                }
            }
            _ => {}
        }
    }
    // The outermost blocks first, so an editor can draw the inner ones on
    // their own line.
    found.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    found
}

/// What a folded block leaves in place of its content, as the official editor
/// does: a JSON object or array shows the number of its members between two
/// arrows, and anything else shows a double arrow.
pub fn placeholder(text: &str, fold: &Fold, kind: FoldKind) -> String {
    let inner = text.get(fold.open_at..fold.close_at).unwrap_or("");
    let count = if kind == FoldKind::Json {
        members(inner)
    } else {
        0
    };
    if count > 0 {
        format!("\u{21a4}{count}\u{21a6}")
    } else {
        "\u{2194}".to_string()
    }
}

/// The members of a JSON object or array, counted without parsing it: one
/// more than the commas that sit neither inside a nested block nor inside a
/// string. A block holding nothing but whitespace has none.
fn members(inner: &str) -> usize {
    let mut depth = 0usize;
    let mut commas = 0usize;
    let mut empty = true;
    let mut in_string = false;
    let mut escaped = false;
    for ch in inner.chars() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => commas += 1,
            ch if ch.is_whitespace() => continue,
            _ => {}
        }
        empty = false;
    }
    if empty {
        0
    } else {
        commas + 1
    }
}

/// The elements HTML and XML readers take as empty even without a slash, so
/// a document that leaves them open does not swallow its following siblings.
const VOID_ELEMENTS: [&str; 14] = [
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

fn is_void_element(name: &str) -> bool {
    VOID_ELEMENTS
        .iter()
        .any(|void| name.eq_ignore_ascii_case(void))
}

/// The folds of a markup text: an element whose open tag starts one line and
/// whose close tag ends a later one. The open tag stays on the folded line
/// followed by the placeholder, then the close tag, so the line reads
/// `<div>…</div>`. Comments, CDATA sections, declarations and the quotes of
/// attribute values are stepped over; a tag that never closes opens no fold.
fn markup_folds(text: &str) -> Vec<Fold> {
    let bytes = text.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut line = 1usize;
    let mut stack: Vec<(String, usize, usize)> = Vec::new();
    let mut found: Vec<Fold> = Vec::new();
    // Steps over `end` (not included), counting the newlines on the way.
    let skip_to = |mut at: usize, end: usize, line: &mut usize| {
        while at < end {
            if bytes[at] == b'\n' {
                *line += 1;
            }
            at += 1;
        }
        end
    };
    while i < len {
        if bytes[i] != b'<' {
            if bytes[i] == b'\n' {
                line += 1;
            }
            i += 1;
            continue;
        }
        if text[i..].starts_with("<!--") {
            let mut end = i + 4;
            while end < len && !text[end..].starts_with("-->") {
                end += 1;
            }
            i = skip_to(i + 4, (end + 3).min(len), &mut line);
            continue;
        }
        if text[i..].starts_with("<![CDATA[") {
            let mut end = i + 9;
            while end < len && !text[end..].starts_with("]]>") {
                end += 1;
            }
            i = skip_to(i + 9, (end + 3).min(len), &mut line);
            continue;
        }
        if text[i..].starts_with("<?") {
            let mut end = i + 2;
            while end < len && !text[end..].starts_with("?>") {
                end += 1;
            }
            i = skip_to(i + 2, (end + 2).min(len), &mut line);
            continue;
        }
        if text[i..].starts_with("<!") {
            let mut end = i + 2;
            while end < len && bytes[end] != b'>' {
                end += 1;
            }
            i = skip_to(i + 2, (end + 1).min(len), &mut line);
            continue;
        }
        if text[i..].starts_with("</") {
            let name_start = i + 2;
            let mut name_end = name_start;
            while name_end < len
                && !bytes[name_end].is_ascii_whitespace()
                && bytes[name_end] != b'>'
            {
                name_end += 1;
            }
            let name = &text[name_start..name_end];
            let close_at = i;
            let mut end = name_end;
            while end < len && bytes[end] != b'>' {
                end += 1;
            }
            let after = skip_to(name_end, (end + 1).min(len), &mut line);
            if !name.is_empty() {
                // The nearest open tag of the same name closes; markup that
                // leaves tags unclosed must not strand the outer folds.
                if let Some(position) = stack
                    .iter()
                    .rposition(|(open, _, _)| open.eq_ignore_ascii_case(name))
                {
                    let (_, start, open_at) = stack.remove(position);
                    if line > start {
                        found.push(Fold {
                            start,
                            end: line,
                            open_at,
                            close_at,
                        });
                    }
                }
            }
            i = after;
            continue;
        }
        // An open tag: a name, then attributes up to the closing angle, whose
        // quotes may hold `>` themselves.
        let name_start = i + 1;
        if name_start >= len
            || !(bytes[name_start].is_ascii_alphabetic()
                || bytes[name_start] == b'_'
                || bytes[name_start] == b':')
        {
            i += 1;
            continue;
        }
        let mut name_end = name_start;
        while name_end < len
            && !bytes[name_end].is_ascii_whitespace()
            && bytes[name_end] != b'>'
            && bytes[name_end] != b'/'
        {
            name_end += 1;
        }
        let name = &text[name_start..name_end];
        let mut end = name_end;
        let mut quote: Option<u8> = None;
        while end < len {
            let byte = bytes[end];
            match quote {
                Some(quote_byte) => {
                    if byte == quote_byte {
                        quote = None;
                    } else if byte == b'\n' {
                        line += 1;
                    }
                }
                None => {
                    if byte == b'"' || byte == b'\'' {
                        quote = Some(byte);
                    } else if byte == b'>' {
                        break;
                    } else if byte == b'\n' {
                        line += 1;
                    }
                }
            }
            end += 1;
        }
        let self_closing = {
            let mut before = end.min(len);
            while before > name_end && bytes[before - 1].is_ascii_whitespace() {
                before -= 1;
            }
            before > name_end && bytes[before - 1] == b'/'
        };
        let open_at = (end + 1).min(len);
        if !self_closing && !is_void_element(name) {
            stack.push((name.to_string(), line, open_at));
        }
        i = open_at;
    }
    found.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    found
}

/// The folds of a YAML text: a line whose following lines are indented
/// deeper. The folded line keeps its own text and gains the placeholder; the
/// last indented line closes the block, there being no closing mark to keep.
/// Blank lines, comment lines and document markers neither open nor close a
/// block.
fn yaml_folds(text: &str) -> Vec<Fold> {
    struct Open {
        indent: usize,
        line: usize,
        open_at: usize,
    }
    let mut stack: Vec<Open> = Vec::new();
    let mut found: Vec<Fold> = Vec::new();
    let mut offset = 0usize;
    let mut last_line = 0usize;
    let mut last_end = 0usize;
    for (index, raw) in text.split('\n').enumerate() {
        let number = index + 1;
        let line_start = offset;
        offset += raw.len() + 1;
        let content = raw.trim_end();
        let trimmed = content.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "---" || trimmed == "..." {
            continue;
        }
        let indent = content.len() - trimmed.len();
        let line_end = line_start + content.len();
        while let Some(top) = stack.last() {
            if indent > top.indent {
                break;
            }
            let open = stack.pop().expect("checked above");
            if last_line > open.line {
                found.push(Fold {
                    start: open.line,
                    end: last_line,
                    open_at: open.open_at,
                    close_at: last_end,
                });
            }
        }
        stack.push(Open {
            indent,
            line: number,
            open_at: line_end,
        });
        last_line = number;
        last_end = line_end;
    }
    while let Some(open) = stack.pop() {
        if last_line > open.line {
            found.push(Fold {
                start: open.line,
                end: last_line,
                open_at: open.open_at,
                close_at: last_end,
            });
        }
    }
    found.sort_by(|a, b| a.start.cmp(&b.start).then(b.end.cmp(&a.end)));
    found
}

/// The lines a set of folds hides: the lines between the opening line of a
/// folded block and its closing line.
pub fn hidden_lines(folds: &[Fold], collapsed: &[usize]) -> Vec<usize> {
    let mut hidden = Vec::new();
    for fold in folds {
        if !collapsed.contains(&fold.start) {
            continue;
        }
        for line in (fold.start + 1)..=fold.end {
            hidden.push(line);
        }
    }
    hidden.sort_unstable();
    hidden.dedup();
    hidden
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_object_is_one_fold() {
        let text = "{\n  \"a\": 1\n}";
        let folds = folds(text);
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].start, 1);
        assert_eq!(folds[0].end, 3);
    }

    #[test]
    fn nested_blocks_are_found() {
        let text = "{\n  \"a\": {\n    \"b\": 1\n  }\n}";
        let folds = folds(text);
        assert_eq!(folds.len(), 2);
        // The outer block comes first.
        assert_eq!(folds[0].start, 1);
        assert_eq!(folds[0].end, 5);
        assert_eq!(folds[1].start, 2);
        assert_eq!(folds[1].end, 4);
    }

    #[test]
    fn brackets_in_strings_do_not_open_a_block() {
        let text = "{\n  \"a\": \"{\"\n}";
        let folds = folds(text);
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].end, 3);
    }

    #[test]
    fn an_unclosed_bracket_opens_no_block() {
        assert!(folds("{\n  \"a\": 1").is_empty());
    }

    #[test]
    fn a_folded_block_hides_the_lines_below_it() {
        let folds = folds("{\n  \"a\": {\n    \"b\": 1\n  }\n}");
        let hidden = hidden_lines(&folds, &[2]);
        assert_eq!(hidden, vec![3, 4]);
        // Nothing is hidden when the block is open.
        assert!(hidden_lines(&folds, &[]).is_empty());
    }

    #[test]
    fn a_fold_spans_its_brackets() {
        let text = "{\n  \"a\": \"🐱\",\n  \"b\": [\n    1\n  ]\n}";
        let folds = folds(text);
        assert_eq!(folds.len(), 2);
        // Offsets count bytes, so the emoji does not move the inner block.
        assert_eq!(
            &text[folds[0].open_at..folds[0].close_at],
            "\n  \"a\": \"🐱\",\n  \"b\": [\n    1\n  ]\n"
        );
        assert_eq!(&text[folds[1].open_at..folds[1].close_at], "\n    1\n  ");
    }

    #[test]
    fn a_folded_json_block_shows_how_many_members_it_hides() {
        let text = "{\n  \"headers\": {\n    \"a\": \"x,y\",\n    \"b\": [1, 2, 3],\n    \"c\": {}\n  },\n  \"method\": \"POST\"\n}";
        let blocks = folds(text);
        let (outer, headers) = (&blocks[0], &blocks[1]);
        assert_eq!((headers.start, headers.end), (2, 6));
        // The commas of the string, the array and the nested object do not count.
        assert_eq!(
            placeholder(text, headers, FoldKind::Json),
            "\u{21a4}3\u{21a6}"
        );
        assert_eq!(
            placeholder(text, outer, FoldKind::Json),
            "\u{21a4}2\u{21a6}"
        );

        let array = "[\n  {\"id\": 1},\n  {\"id\": 2}\n]";
        let list = folds(array);
        assert_eq!(
            placeholder(array, &list[0], FoldKind::Json),
            "\u{21a4}2\u{21a6}"
        );

        // A block that is not JSON, or one that holds nothing, shows a plain double arrow.
        assert_eq!(placeholder(text, headers, FoldKind::Markup), "\u{2194}");
        let source = "{\n  \"a\": {\n  }\n}";
        let empty = folds(source);
        assert_eq!(placeholder(source, &empty[1], FoldKind::Json), "\u{2194}");
    }

    #[test]
    fn markup_folds_follow_matching_tags() {
        let text = "<root>\n  <item>\n    <name>x</name>\n  </item>\n</root>";
        let folds = folds_for(FoldKind::Markup, text);
        assert_eq!(folds.len(), 2);
        assert_eq!((folds[0].start, folds[0].end), (1, 5));
        assert_eq!((folds[1].start, folds[1].end), (2, 4));
        // The folded line keeps its open tag and the close tag stays after
        // the placeholder.
        assert_eq!(
            &text[folds[0].open_at..folds[0].close_at],
            "\n  <item>\n    <name>x</name>\n  </item>\n"
        );
        assert_eq!(placeholder(text, &folds[0], FoldKind::Markup), "\u{2194}");
    }

    #[test]
    fn markup_skips_quotes_comments_and_empty_tags() {
        let text = "<a title=\"1>2\">\n  <!-- <b> -->\n  <img src=\"x\">\n  <b>t</b>\n</a>";
        let folds = folds_for(FoldKind::Markup, text);
        // The attribute's `>` opens nothing, the comment hides nothing, and
        // the void img neither opens nor closes a block.
        assert_eq!(folds.len(), 1);
        assert_eq!((folds[0].start, folds[0].end), (1, 5));
        assert_eq!(
            &text[folds[0].open_at..folds[0].close_at],
            "\n  <!-- <b> -->\n  <img src=\"x\">\n  <b>t</b>\n"
        );
        // A self-closing tag starts no block.
        assert_eq!(folds_for(FoldKind::Markup, "<a>\n<br/>\n</a>").len(), 1);
        // An unclosed tag produces no fold.
        assert!(folds_for(FoldKind::Markup, "<a>\n  <b>\n").is_empty());
    }

    #[test]
    fn markup_ignores_case_in_tag_names() {
        let text = "<Root>\n  body\n</ROOT>";
        let folds = folds_for(FoldKind::Markup, text);
        assert_eq!(folds.len(), 1);
        assert_eq!(folds[0].end, 3);
    }

    #[test]
    fn yaml_folds_follow_indentation() {
        let text = "server:\n  host: localhost\n  ports:\n    - 80\n    - 443\nusers:\n  - name: a";
        let folds = folds_for(FoldKind::Yaml, text);
        // server (1-5), ports (3-5), users (6-7).
        assert_eq!(folds.len(), 3);
        assert_eq!((folds[0].start, folds[0].end), (1, 5));
        assert_eq!((folds[1].start, folds[1].end), (3, 5));
        assert_eq!((folds[2].start, folds[2].end), (6, 7));
        // The folded line keeps its key and gains the placeholder.
        assert_eq!(
            &text[folds[0].open_at..folds[0].close_at],
            "\n  host: localhost\n  ports:\n    - 80\n    - 443"
        );
    }

    #[test]
    fn yaml_ignores_blank_lines_comments_and_markers() {
        let text = "---\n# top\nkey:\n  a: 1\n\n  # inner\n  b: 2\n---\nother: 3";
        let folds = folds_for(FoldKind::Yaml, text);
        assert_eq!(folds.len(), 1);
        assert_eq!((folds[0].start, folds[0].end), (3, 7));
        // A flat document folds nothing.
        assert!(folds_for(FoldKind::Yaml, "a: 1\nb: 2").is_empty());
        // A leaf key with no nested lines folds nothing; the one above it does.
        assert_eq!(folds_for(FoldKind::Yaml, "a:\n  b: 1\nc: 2").len(), 1);
    }
}
