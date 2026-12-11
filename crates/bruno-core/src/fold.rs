//! Code folding: the blocks of a text that can be collapsed.
//!
//! The editor shows a marker on the line that opens a block; collapsing it
//! hides the lines below until the block closes.

/// A block of lines that can be folded away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fold {
    /// The one-based line the block opens on.
    pub start: usize,
    /// The one-based line the block closes on.
    pub end: usize,
}

/// The foldable blocks of a text, found by the brackets that open them.
///
/// The blocks nest, and the outer one comes first: an editor draws the
/// markers of the innermost blocks on their own line.
pub fn folds(text: &str) -> Vec<Fold> {
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut found: Vec<Fold> = Vec::new();
    let mut line = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    for ch in text.chars() {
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
            '{' | '[' => stack.push((ch, line)),
            '}' | ']' => {
                let expected = if ch == '}' { '{' } else { '[' };
                // An unmatched closing bracket closes nothing.
                if stack.last().is_some_and(|(open, _)| *open == expected) {
                    let (_, start) = stack.pop().expect("checked above");
                    if line > start {
                        found.push(Fold { start, end: line });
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
}
