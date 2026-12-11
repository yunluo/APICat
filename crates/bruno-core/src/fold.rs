//! Code folding: the blocks of a text that can be collapsed.
//!
//! The editor shows a marker on the line that opens a block; collapsing it
//! hides the lines below until the block closes and leaves a placeholder
//! between the brackets.

/// A block of lines that can be folded away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    /// The one-based line the block opens on.
    pub start: usize,
    /// The one-based line the block closes on.
    pub end: usize,
    /// The byte offset just past the opening bracket.
    pub open_at: usize,
    /// The byte offset of the closing bracket.
    pub close_at: usize,
}

/// The foldable blocks of a text, found by the brackets that open them.
///
/// The blocks nest, and the outer one comes first: an editor draws the
/// markers of the innermost blocks on their own line.
pub fn folds(text: &str) -> Vec<Fold> {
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
pub fn placeholder(text: &str, fold: &Fold, json: bool) -> String {
    let inner = text.get(fold.open_at..fold.close_at).unwrap_or("");
    let count = if json { members(inner) } else { 0 };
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
        let folds = folds(text);
        let (outer, headers) = (&folds[0], &folds[1]);
        assert_eq!((headers.start, headers.end), (2, 6));
        // The commas of the string, the array and the nested object do not count.
        assert_eq!(placeholder(text, headers, true), "\u{21a4}3\u{21a6}");
        assert_eq!(placeholder(text, outer, true), "\u{21a4}2\u{21a6}");

        let array = "[\n  {\"id\": 1},\n  {\"id\": 2}\n]";
        let list = folds(array);
        assert_eq!(placeholder(array, &list[0], true), "\u{21a4}2\u{21a6}");

        // A block that is not JSON, or one that holds nothing, shows a plain double arrow.
        assert_eq!(placeholder(text, headers, false), "\u{2194}");
        let source = "{\n  \"a\": {\n  }\n}";
        let empty = folds(source);
        assert_eq!(placeholder(source, &empty[1], true), "\u{2194}");
    }
}
