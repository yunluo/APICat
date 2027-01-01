//! A code area with a line-number gutter and syntax highlighting.
//!
//! The official app edits scripts, tests, docs and bodies in CodeMirror, which
//! paints its own text, caret and selection. CPUI's text input keeps its
//! wrapping private, so a colored copy underneath it can never agree with it
//! once a line wraps: the two break the line at different characters and the
//! caret drifts off the glyphs.
//!
//! This editor therefore paints itself, the way Winc (the CPUI code editor)
//! does: one layout table of display rows serves the text, the numbers, the
//! caret, the selection and the pointer. CPUI still provides the input — the
//! canvas takes typed, pasted and composed text through [`Ui::ime_on`], and the
//! keys through the input state — so no platform behavior is reimplemented.

use super::*;
use apicat_core::highlight::{self, HighlightKind, HighlightSpan, HighlightToken};
use cpui::{Font, Place, Rect};

/// One occurrence found by the find bar: a 1-based line and the byte range
/// of the text inside that line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FindMatch {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// The find bar state of one request's code editors. The bar attaches to the
/// editor whose text area had focus when Ctrl+F opened it.
pub(crate) struct FindState {
    /// Which editor the bar edits: its `key` in `code_editor`.
    pub key: &'static str,
    pub query: String,
    /// Every occurrence in the text, in order. Recomputed only when the query
    /// or the text changed, not on every frame.
    pub matches: Vec<FindMatch>,
    /// The query `matches` was computed for.
    pub cached_query: String,
    /// The text length `matches` was computed for.
    pub cached_len: usize,
    /// Set when the text changed so the next frame rescans it.
    pub dirty: bool,
    /// Where the navigation is, an index into `matches`.
    pub current: usize,
    /// Set by the navigation buttons; the editor scrolls to the current match
    /// once it has painted.
    pub jump: bool,
}

/// The per-document computations of one code area: the lines, the highlight
/// spans, the wrapped layout and the indentation step. They are rebuilt only
/// when the text, the width or the highlight kind changes, not on every frame.
#[derive(Default)]
struct LayoutCache {
    text: String,
    max_cols: usize,
    kind: Option<HighlightKind>,
    lines: Vec<String>,
    spans: Vec<Vec<HighlightSpan>>,
    layout: Vec<Row>,
    guide_step: usize,
    line_starts: Vec<usize>,
}

impl LayoutCache {
    /// Rebuilds the cached lines, spans and layout when the text, the width
    /// or the highlight kind changed. Returns whether the text itself changed.
    fn ensure(&mut self, text: &str, max_cols: usize, kind: HighlightKind, tab: usize) -> bool {
        let text_changed = self.text != text;
        let geometry_changed = self.kind != Some(kind) || self.max_cols != max_cols;
        if !text_changed && !geometry_changed {
            return false;
        }
        if text_changed || self.kind != Some(kind) {
            self.text.clear();
            self.text.push_str(text);
            self.kind = Some(kind);
            self.lines.clear();
            self.lines.extend(text.split('\n').map(str::to_string));
            self.spans = highlighted_lines(kind, text);
            self.guide_step = indent_step(&self.lines, tab);
            self.line_starts.clear();
            let mut at = 0usize;
            for line in &self.lines {
                self.line_starts.push(at);
                at += line.len() + 1;
            }
        }
        self.layout = layout_rows(text, max_cols);
        self.max_cols = max_cols;
        text_changed
    }
}

/// The editing state of one code area, kept between frames.
#[derive(Default)]
pub(crate) struct EditState {
    /// The caret's byte offset in the text.
    pub caret: usize,
    /// The other end of the selection; equal to the caret when nothing is
    /// selected.
    pub anchor: usize,
    /// How far the text is scrolled down, in logical pixels.
    pub scroll: f32,
    /// The column the caret keeps while moving up and down, in columns.
    preferred: Option<usize>,
    /// Set while a drag that began on the canvas is extending the selection,
    /// which keeps working past the canvas edge.
    dragging: bool,
    /// How many clicks in a row the last press completed: 1 for a single
    /// click, 2 for a double click (which selects a word) and 3 for a
    /// triple click (which selects a line). Stays at 3 for further clicks
    /// in the same run, so a fourth click selects the line again.
    clicks: u32,
    /// When and where the last press landed, as the frame clock's elapsed
    /// time, for telling a double click from two separate clicks.
    last_press: Option<(std::time::Duration, f32, f32)>,
    /// The states an undo steps back to, newest last.
    undo: Vec<UndoStep>,
    /// The states a redo steps forward to, newest last.
    redo: Vec<UndoStep>,
    /// The cached layout and highlight of this area's text.
    cache: LayoutCache,
}

impl EditState {
    /// Whether the caret and the anchor mark a selection.
    pub fn selection(&self) -> Option<std::ops::Range<usize>> {
        (self.caret != self.anchor)
            .then(|| self.caret.min(self.anchor)..self.caret.max(self.anchor))
    }

    fn clamp(&mut self, len: usize) {
        self.caret = self.caret.min(len);
        self.anchor = self.anchor.min(len);
    }

    /// Applies a press at byte offset `at`, at the pointer `(x, y)` and
    /// given the frame clock's elapsed time `now`. Consecutive presses at
    /// nearly the same spot count as a double (select the word) or triple
    /// click (select its line).
    fn press(&mut self, code: &str, at: usize, x: f32, y: f32, now: std::time::Duration) {
        self.preferred = None;
        self.dragging = true;
        let near = self.last_press.is_some_and(|(then, px, py)| {
            now.saturating_sub(then) <= DOUBLE_CLICK_TIME
                && (x - px).abs() <= DOUBLE_CLICK_DISTANCE
                && (y - py).abs() <= DOUBLE_CLICK_DISTANCE
        });
        self.clicks = if near {
            self.clicks.saturating_add(1).min(3)
        } else {
            1
        };
        self.last_press = Some((now, x, y));
        match self.clicks {
            2 => {
                let word = word_at(code, at);
                self.anchor = word.start;
                self.caret = word.end;
                // The button is still down, but the double click set the
                // selection itself; a drag would shrink it to the
                // character under the pointer.
                self.dragging = false;
            }
            n if n >= 3 => {
                self.anchor = line_start(code, at);
                self.caret = line_end(code, at);
                self.dragging = false;
            }
            _ => {
                self.caret = at;
                self.anchor = at;
            }
        }
    }

    /// Forgets the run of clicks in progress, so the next press counts as a
    /// single click.
    fn forget_clicks(&mut self) {
        self.clicks = 0;
        self.last_press = None;
    }

    /// Records one edit as the range it replaced and the text it inserted, so
    /// undo stores only the difference instead of a copy of the document.
    fn snapshot(&mut self, text: &str, range: std::ops::Range<usize>, inserted: &str) {
        self.undo.push(UndoStep {
            start: range.start,
            old: text[range].to_string(),
            new: inserted.to_string(),
            caret: self.caret,
            anchor: self.anchor,
        });
        trim_undo(&mut self.undo);
        self.redo.clear();
    }

    /// Steps back one edit, if there is one.
    fn undo(&mut self, text: &mut String) -> bool {
        let Some(step) = self.undo.pop() else {
            return false;
        };
        let end = step.start + step.new.len();
        if end > text.len() {
            return false;
        }
        text.replace_range(step.start..end, &step.old);
        let (caret, anchor) = (self.caret, self.anchor);
        self.redo.push(UndoStep {
            start: step.start,
            old: step.new,
            new: step.old,
            caret,
            anchor,
        });
        trim_undo(&mut self.redo);
        self.caret = step.caret.min(text.len());
        self.anchor = step.anchor.min(text.len());
        true
    }

    /// Steps forward one undone edit, if there is one.
    fn redo(&mut self, text: &mut String) -> bool {
        let Some(step) = self.redo.pop() else {
            return false;
        };
        let end = step.start + step.new.len();
        if end > text.len() {
            return false;
        }
        text.replace_range(step.start..end, &step.old);
        let (caret, anchor) = (self.caret, self.anchor);
        self.undo.push(UndoStep {
            start: step.start,
            old: step.new,
            new: step.old,
            caret,
            anchor,
        });
        trim_undo(&mut self.undo);
        self.caret = step.caret.min(text.len());
        self.anchor = step.anchor.min(text.len());
        true
    }
}

/// How many undos one editor keeps.
const UNDO_STEPS: usize = 100;
/// How many bytes of undo edits one editor keeps at most, so a large document
/// cannot retain hundreds of megabytes of history.
const UNDO_BYTES: usize = 16 * 1024 * 1024;

fn trim_undo(steps: &mut Vec<UndoStep>) {
    while steps.len() > UNDO_STEPS {
        steps.remove(0);
    }
    let mut total: usize = steps
        .iter()
        .map(|step| step.old.len() + step.new.len())
        .sum();
    while total > UNDO_BYTES && !steps.is_empty() {
        total -= steps[0].old.len() + steps[0].new.len();
        steps.remove(0);
    }
}

/// How fast and how close two presses have to be to count as a double
/// click, the same window CPUI's own text fields use.
const DOUBLE_CLICK_TIME: std::time::Duration = std::time::Duration::from_millis(500);
const DOUBLE_CLICK_DISTANCE: f32 = 4.0;

/// The width of the find bar, which floats over the editor's top right
/// corner.
const FIND_BAR_W: f32 = 360.0;

/// One edit an undo reverts: the byte range it started at, the text it
/// removed, the text it inserted, and the caret and anchor before the edit.
struct UndoStep {
    start: usize,
    old: String,
    new: String,
    caret: usize,
    anchor: usize,
}

/// One display row: a segment of a logical line, which is what a wrapped line
/// takes on screen.
#[derive(Clone, Copy)]
struct Row {
    /// The logical line's index.
    line: usize,
    /// The line's byte offset in the document.
    base: usize,
    /// The segment's byte range within the line.
    start: usize,
    end: usize,
    /// How many columns the segment is indented by, after a wrap.
    indent: usize,
    /// Whether the row starts the logical line.
    first: bool,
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

/// The folded state of the read-only code areas, keyed by the area's name.
pub(crate) type FoldedBlocks =
    std::collections::HashMap<&'static str, std::collections::BTreeSet<usize>>;

/// The spans of one line cut at a byte offset of the line's text: the part
/// before the cut and the part from it on. A span the cut falls inside is
/// split, and keeps its token on both sides.
fn cut_spans(spans: &[HighlightSpan], cut: usize) -> (Vec<HighlightSpan>, Vec<HighlightSpan>) {
    let mut before = Vec::new();
    let mut after = Vec::new();
    let mut at = 0;
    for span in spans {
        let end = at + span.text.len();
        if end <= cut {
            before.push(span.clone());
        } else if at >= cut {
            after.push(span.clone());
        } else {
            match span.text.split_at_checked(cut - at) {
                Some((head, tail)) => {
                    before.push(HighlightSpan {
                        text: head.to_string(),
                        token: span.token,
                    });
                    after.push(HighlightSpan {
                        text: tail.to_string(),
                        token: span.token,
                    });
                }
                None => before.push(span.clone()),
            }
        }
        at = end;
    }
    (before, after)
}

/// Draws a read-only code area with folding: the blocks of the text can be
/// collapsed, and a marker sits between the line numbers and the source on
/// every line that opens one, as in the official response pane.
///
/// The number, the marker and the source all sit in one row, so the gutter
/// can never drift away from the lines it numbers.
pub(crate) fn foldable_code(
    ui: &mut Ui<'_>,
    code: &str,
    _kind: HighlightKind,
    fold_kind: apicat_core::fold::FoldKind,
    key: &'static str,
    folded: &mut FoldedBlocks,
    lines: &[Vec<HighlightSpan>],
    folds: &[apicat_core::fold::Fold],
    starts: &[usize],
) {
    let t = ui.theme();
    let line_height = (t.font_size * 1.4).round();
    let collapsed = folded.entry(key).or_default();
    let collapsed_list: Vec<usize> = collapsed.iter().copied().collect();
    let hidden = apicat_core::fold::hidden_lines(folds, &collapsed_list);
    let gutter = crate::response::gutter_width(t.font_size, lines.len());
    let start_of = |line: usize| starts.get(line).copied().unwrap_or(0);
    let mut toggled = None;
    for (index, spans) in lines.iter().enumerate() {
        let number = index + 1;
        if hidden.binary_search(&number).is_ok() {
            continue;
        }
        let fold_index = folds.partition_point(|fold| fold.start < number);
        let fold = folds.get(fold_index).filter(|fold| fold.start == number);
        let is_collapsed = fold.is_some_and(|fold| collapsed.contains(&fold.start));
        // A folded block keeps its line: the source up to the opening
        // bracket, a link that stands for what is folded away, and the
        // closing bracket with what follows it on its line.
        let folded_line = fold.filter(|_| is_collapsed).map(|fold| {
            let closing = lines.get(fold.end - 1).map(Vec::as_slice).unwrap_or(&[]);
            let (before, _) = cut_spans(spans, fold.open_at.saturating_sub(start_of(index)));
            let (_, after) = cut_spans(
                closing,
                fold.close_at.saturating_sub(start_of(fold.end - 1)),
            );
            (
                before,
                apicat_core::fold::placeholder(code, fold, fold_kind),
                after,
            )
        });
        ui.row().w_fill().items_start().gap(8).children(|ui| {
            ui.text(format_args!("{number}"))
                .mono()
                .text_color(t.muted_foreground)
                .line_height(line_height)
                .w(gutter);
            if let Some(fold) = fold {
                // A rich-text link is a real hit target: plain text is not
                // interactive in CPUI, so its clicked() never fires.
                if ui
                    .rich_text::<usize>(|rt| {
                        rt.link(
                            if is_collapsed { "\u{25b8}" } else { "\u{25be}" },
                            fold.start,
                        )
                        .mono()
                        .text_color(t.muted_foreground);
                    })
                    .line_height(line_height)
                    .text_size(t.font_size)
                    .w(14)
                    .text_align(Align::Center)
                    .clicked_key()
                    .is_some()
                {
                    toggled = Some(fold.start);
                }
            } else {
                ui.text(" ").line_height(line_height).w(14);
            }
            let source = ui
                .rich_text::<usize>(|rt| {
                    if let Some((before, placeholder, after)) = &folded_line {
                        for span in before {
                            rt.text(&span.text)
                                .mono()
                                .text_color(token_color(&t, span.token));
                        }
                        rt.link(placeholder, number).mono();
                        for span in after {
                            rt.text(&span.text)
                                .mono()
                                .text_color(token_color(&t, span.token));
                        }
                    } else if spans.is_empty() {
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
                .line_height(line_height)
                .text_size(t.font_size)
                .w_fill()
                .selectable();
            if source.clicked_key().is_some() {
                toggled = Some(number);
            }
        });
    }
    if let Some(start) = toggled {
        if collapsed.contains(&start) {
            collapsed.remove(&start);
        } else {
            collapsed.insert(start);
        }
    }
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

/// The line metrics of the editor: the glyph line and the pitch between lines.
fn line_metrics(ui: &Ui<'_>) -> (f32, f32) {
    let size = ui.theme().font_size;
    let metrics = ui.font_system().metrics(Font::mono(size));
    let line = (metrics.ascent + metrics.descent).ceil();
    let advance = (size * 1.5).max(line).round();
    (line, advance)
}

/// How many columns a character takes: a tab reaches the next stop, a wide
/// (CJK) character takes two, everything else one.
fn char_cols(ch: char, col: usize, tab: usize) -> usize {
    match ch {
        '\t' => tab - col % tab,
        _ if is_wide(ch) => 2,
        _ => 1,
    }
}

/// Whether a character is drawn two columns wide, as the CJK block and its
/// neighbours are in a monospace face.
fn is_wide(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF
        | 0x20000..=0x3FFFD)
}

/// How many columns the leading spaces and tabs of `line` cover.
fn leading_indent_cols(line: &str, tab: usize) -> usize {
    line.chars()
        .take_while(|ch| *ch == ' ' || *ch == '\t')
        .fold(0, |col, ch| col + char_cols(ch, col, tab))
}

/// The indentation guide spacing of the document: the greatest common divisor
/// of its leading indents, kept between two columns and one tab stop. A
/// document without an indented line falls back to the tab width.
fn indent_step(lines: &[String], tab: usize) -> usize {
    let mut step = 0usize;
    for line in lines {
        let lead = leading_indent_cols(line, tab);
        if lead == 0 {
            continue;
        }
        let (mut a, mut b) = (step, lead);
        while b != 0 {
            let rest = a % b;
            a = b;
            b = rest;
        }
        step = a;
    }
    if step == 0 {
        tab
    } else {
        step.clamp(2, tab)
    }
}

/// Breaks the lines of `text` into display rows of at most `max_cols` columns.
///
/// A break falls after the last blank of the row when there is one, so words
/// stay whole; a unit longer than the row is cut at the edge, which is what a
/// long URL or identifier needs. Continuation rows hang under the line's own
/// leading spaces, or by two columns when it has none, up to half the width.
fn layout_rows(text: &str, max_cols: usize) -> Vec<Row> {
    let max_cols = max_cols.max(1);
    let tab = 4;
    let mut rows = Vec::new();
    let mut base = 0usize;
    for (index, line) in text.split('\n').enumerate() {
        let lead_cols = leading_indent_cols(line, tab);
        let hanging = if lead_cols > 0 { lead_cols } else { 2 };
        let indent = if hanging * 2 <= max_cols { hanging } else { 0 };
        let chars: Vec<(usize, char)> = line.char_indices().collect();
        let mut seg_start = 0usize;
        let mut seg_col = 0usize;
        let mut line_col = 0usize;
        let mut last_blank: Option<usize> = None;
        let mut first = true;
        let mut i = 0usize;
        while i < chars.len() {
            let (at, ch) = chars[i];
            let width = char_cols(ch, line_col, tab);
            let limit = if first {
                max_cols
            } else {
                max_cols.saturating_sub(indent).max(1)
            };
            if seg_col + width > limit && seg_col > 0 {
                // Break here, or after the last blank when that keeps a word
                // whole.
                let cut = last_blank.filter(|&blank| blank > seg_start).unwrap_or(at);
                rows.push(Row {
                    line: index,
                    base,
                    start: seg_start,
                    end: cut,
                    indent: if first { 0 } else { indent },
                    first,
                });
                first = false;
                seg_start = cut;
                seg_col = 0;
                line_col = line[..cut]
                    .chars()
                    .fold(0, |col, c| col + char_cols(c, col, tab));
                last_blank = None;
                i = chars.partition_point(|(byte, _)| *byte < cut);
                continue;
            }
            seg_col += width;
            line_col += width;
            if ch == ' ' {
                last_blank = Some(at + ch.len_utf8());
            }
            i += 1;
        }
        rows.push(Row {
            line: index,
            base,
            start: seg_start,
            end: line.len(),
            indent: if first { 0 } else { indent },
            first,
        });
        base += line.len() + 1;
    }
    rows
}

/// The byte offset in `line` of the character at column `target`, clamped to
/// the line's end.
fn byte_at_col(line: &str, target: usize, tab: usize) -> usize {
    let mut col = 0usize;
    for (at, ch) in line.char_indices() {
        let width = char_cols(ch, col, tab);
        if col + width / 2 >= target {
            return at;
        }
        col += width;
    }
    line.len()
}

/// The column of the byte `at` within `line`.
fn col_of_byte(line: &str, at: usize, tab: usize) -> usize {
    line.char_indices()
        .take_while(|(index, _)| *index < at)
        .fold(0, |col, (_, ch)| col + char_cols(ch, col, tab))
}

/// Places the caret at the pointer, given the row it is over and the column
/// within the code area.
fn caret_at(
    rows: &[Row],
    lines: &[String],
    y: f32,
    x: f32,
    advance: f32,
    char_w: f32,
    tab: usize,
) -> usize {
    if rows.is_empty() {
        return 0;
    }
    let index = ((y / advance).floor().max(0.0) as usize).min(rows.len() - 1);
    let row = rows[index];
    let line = lines.get(row.line).map(String::as_str).unwrap_or("");
    let col = ((x / char_w).floor().max(0.0) as usize)
        .saturating_sub(row.indent)
        .min(usize::MAX / 2);
    let offset = byte_at_col(&line[row.start..row.end], col, tab);
    row.base + row.start + offset
}

/// The code of a request, editable with syntax highlighting and a line-number
/// gutter. `rows` sizes the viewport so it fills the request pane, as the
/// official CodeEditor does.
///
/// The editor paints itself — text, numbers, caret and selection — from one
/// layout table, so a wrapped line keeps its number on the first row and the
/// caret always sits on its glyph. Input comes from CPUI: typed, pasted and
/// composed text through [`Ui::ime_on`], keys through the input state, and the
/// clipboard through [`Ui::copy_text`] and [`Ui::clipboard_text`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn code_editor(
    ui: &mut Ui<'_>,
    code: &mut String,
    rows: u32,
    kind: HighlightKind,
    key: &'static str,
    states: &mut std::collections::HashMap<&'static str, EditState>,
    find: &mut Option<FindState>,
    find_want: bool,
) {
    let t = ui.theme();
    let (line, advance) = line_metrics(ui);
    let font = Font::mono(t.font_size);
    let char_w = ui.font_system().measure(font, "M").max(1.0);
    let tab = 4;
    let visible_rows = rows.max(1);
    let viewport = line + advance * (visible_rows - 1) as f32;
    let total_w = ui.available_width();
    let total_lines = code.split('\n').count();
    let digits = total_lines.max(1).to_string().len() as f32;
    let gutter_width = (digits * char_w + 12.0).max(26.0);
    let gap = 8.0;
    let code_x0 = gutter_width + gap;
    let code_w = (total_w - code_x0).max(40.0);
    let max_cols = (code_w / char_w).floor().max(1.0) as usize;
    // The find bar lives on the editor whose canvas had focus when Ctrl+F was
    // pressed.
    let find_here = find.as_ref().is_some_and(|state| state.key == key);

    // The caret and the scroll the canvas paints with; the input below
    // updates them for the next frame.
    let state = states.entry(key).or_default();
    state.clamp(code.len());
    // The lines, highlight spans and wrapped layout are recomputed only when
    // the text, the width or the kind changes, never once per frame.
    let cache = std::mem::take(&mut state.cache);
    let cache = {
        let mut cache = cache;
        let text_changed = cache.ensure(code, max_cols, kind, tab);
        if text_changed {
            if let Some(find) = find.as_mut().filter(|find| find.key == key) {
                find.dirty = true;
            }
        }
        cache
    };
    let lines = &cache.lines;
    let spans = &cache.spans;
    let layout = &cache.layout;
    let content_h = layout.len() as f32 * advance;
    if find_here {
        refresh_matches_text(find, code);
    }
    // A find jump scrolls its line into view.
    if let Some(find) = find.as_mut().filter(|find| find.key == key && find.jump) {
        find.jump = false;
        if let Some(target) = find.matches.get(find.current) {
            let row = layout
                .iter()
                .position(|row| row.line + 1 == target.line)
                .unwrap_or(0);
            state.scroll = ((row as f32 * advance) - viewport / 3.0).max(0.0);
        }
    }
    state.scroll = state.scroll.clamp(0.0, (content_h - viewport).max(0.0));

    let caret = state.caret;
    let caret_line = cache
        .line_starts
        .partition_point(|start| *start <= caret)
        .saturating_sub(1);
    let guide_step = cache.guide_step;
    let selection = state.selection();
    let scroll = state.scroll;
    let theme = t;
    let search_match = find
        .as_ref()
        .filter(|state| state.key == key)
        .and_then(|state| state.matches.get(state.current))
        .copied();

    let response = ui
        .canvas(total_w, viewport)
        .ime()
        .focusable()
        .keys(&[
            Key::Backspace,
            Key::Delete,
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
            Key::Enter,
            Key::Tab,
            Key::SelectAll,
            Key::Copy,
            Key::Cut,
            Key::Undo,
            Key::Redo,
        ])
        .paint(|p| {
            let dy = advance - line;
            for (index, row) in layout.iter().enumerate() {
                let y = index as f32 * advance - scroll;
                if y + advance < 0.0 || y > viewport {
                    continue;
                }
                let text = lines.get(row.line).map(String::as_str).unwrap_or("");
                let x0 = code_x0 + row.indent as f32 * char_w;
                // The current line's faint band, then the indentation guides.
                if row.line == caret_line {
                    p.rect(
                        Rect::new(0.0, y, total_w, advance),
                        theme
                            .foreground
                            .alpha(if theme.is_dark() { 0.06 } else { 0.045 }),
                    );
                }
                let indent_cols = leading_indent_cols(text, tab);
                let guide_color = theme
                    .foreground
                    .alpha(if theme.is_dark() { 0.14 } else { 0.10 });
                let mut guide = 0usize;
                while guide < indent_cols {
                    p.rect(
                        Rect::new(code_x0 + guide as f32 * char_w, y, 1.0, advance),
                        guide_color,
                    );
                    guide += guide_step;
                }
                // The current find match, highlighted under its own glyphs.
                if let Some(found) = search_match {
                    if found.line == row.line + 1 {
                        let a = found.start.max(row.start);
                        let b = found.end.min(row.end);
                        if a < b && a < text.len() && b <= text.len() {
                            let seg = &text[row.start..row.end];
                            let start_col = col_of_byte(seg, a - row.start, tab);
                            let end_col = col_of_byte(seg, b - row.start, tab);
                            p.rect(
                                Rect::new(
                                    code_x0 + (row.indent + start_col) as f32 * char_w,
                                    y,
                                    (end_col - start_col) as f32 * char_w,
                                    advance,
                                ),
                                theme.accent.alpha(0.35),
                            );
                        }
                    }
                }
                // The selection behind this row's glyphs. Columns are counted
                // from the segment's own start, so a continuation row shows
                // its selection under the indent, where its glyphs are.
                if let Some(range) = selection.as_ref() {
                    let from = row.base + row.start;
                    let to = row.base + row.end;
                    let (a, b) = (range.start.max(from), range.end.min(to));
                    if a < b {
                        let seg = &text[row.start..row.end];
                        let start_col = col_of_byte(seg, a - from, tab);
                        let end_col = col_of_byte(seg, b - from, tab);
                        p.rect(
                            Rect::new(
                                code_x0 + (row.indent + start_col) as f32 * char_w,
                                y,
                                (end_col - start_col) as f32 * char_w,
                                advance,
                            ),
                            theme.accent.alpha(0.28),
                        );
                    }
                }
                if row.first {
                    let number = (row.line + 1).to_string();
                    let number_w = p.measure(font, &number);
                    p.text(
                        font,
                        (gutter_width - 6.0 - number_w, y + dy / 2.0),
                        number,
                        gutter_color(&theme),
                    );
                }
                // The glyphs, token by token within the segment. A column is
                // counted from the segment's start, the indent included after
                // a wrap.
                let seg = &text[row.start..row.end];
                match spans.get(row.line) {
                    Some(spans) if !seg.is_empty() => {
                        // Walk the line's spans and paint the part of each
                        // that falls inside this segment.
                        let mut span_start = 0usize;
                        for span in spans {
                            let span_end = span_start + span.text.len();
                            let a = span_start.max(row.start);
                            let b = span_end.min(row.end);
                            if a < b {
                                let lead = col_of_byte(seg, a - row.start, tab);
                                let inner = &text[a..b];
                                p.text(
                                    font,
                                    (code_x0 + (row.indent + lead) as f32 * char_w, y + dy / 2.0),
                                    inner,
                                    token_color(&theme, span.token),
                                );
                            }
                            span_start = span_end;
                        }
                    }
                    _ => {
                        if !seg.is_empty() {
                            p.text(font, (x0, y + dy / 2.0), seg, theme.foreground);
                        }
                    }
                }
            }
            // The caret, drawn last so the glyphs never cover it.
            if let Some((row_index, row)) = layout
                .iter()
                .enumerate()
                .find(|(_, row)| caret >= row.base + row.start && caret < row.base + row.end)
                .or_else(|| {
                    // The end of a line, or an empty one: its last row.
                    layout
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, row)| caret >= row.base + row.start)
                })
            {
                let text = lines.get(row.line).map(String::as_str).unwrap_or("");
                let within = (caret - row.base).clamp(row.start, row.end);
                let seg = &text[row.start..row.end];
                let col = col_of_byte(seg, within - row.start, tab);
                let x = code_x0 + (row.indent + col) as f32 * char_w;
                let y = row_index as f32 * advance - scroll;
                // The composition shows where the text will land.
                if let Some(ime) = p.ime() {
                    let preedit = ime.preedit();
                    if !preedit.is_empty() {
                        p.text(
                            font,
                            (x, y + (advance - line) / 2.0),
                            preedit,
                            theme.foreground,
                        );
                        p.ime_caret(Rect::new(x, y, 1.0, advance));
                        return;
                    }
                }
                p.rect(Rect::new(x, y, 1.0, advance), theme.foreground);
                p.ime_caret(Rect::new(x, y, 1.0, advance));
            }
        });

    // The canvas needs the focus to receive text; a press takes it.
    if response.pressed() {
        ui.focus(&response);
    }
    // Ctrl+F on the focused editor opens its find bar.
    if find_want && response.focused() && find.as_ref().map(|state| state.key) != Some(key) {
        *find = Some(FindState {
            key,
            query: String::new(),
            matches: Vec::new(),
            cached_query: String::new(),
            cached_len: usize::MAX,
            dirty: true,
            current: 0,
            jump: false,
        });
    }
    // The find bar floats over the editor's top right corner, so opening it
    // never moves the code. Declared after the canvas, it sits above it.
    let mut find_bar_rect = None;
    let mut find_input_focused = false;
    let mut find_closed = false;
    if find.as_ref().is_some_and(|state| state.key == key) {
        let rect = response.rect();
        let x = (rect.x + rect.w - FIND_BAR_W - 8.0).max(rect.x + 8.0);
        let (focused, bar) = ui
            .overlay(Place::At(x, rect.y + 8.0))
            .w(FIND_BAR_W)
            .p(6.0)
            .rounded(t.radius)
            .bg(t.surface)
            .border(1, t.border)
            .shadow(12, 2, Color::hex(0x000000).alpha(0.14))
            .children_with_response(|ui| {
                let (input_focused, closed) = find_bar(ui, find);
                find_closed = closed;
                input_focused
            });
        find_input_focused = focused;
        find_bar_rect = Some(bar.rect());
    }
    // The bar took the keyboard when it opened; closing it hands it back to
    // the editor, so typing goes on without another click.
    if find_closed {
        ui.focus(&response);
    }
    let rect = response.rect();
    let pointer = ui.input().pointer;
    let local = pointer.map(|(x, y)| (x - rect.x, y - rect.y));
    // The find bar lies inside the editor's rectangle but takes its own
    // presses; a click on it must not move the caret or start a selection.
    let over_find_bar = pointer
        .zip(find_bar_rect)
        .is_some_and(|((x, y), bar)| bar.w > 0.0 && bar.h > 0.0 && bar.contains(x, y));
    let inside = local.is_some_and(|(x, y)| x >= 0.0 && y >= 0.0 && x <= rect.w && y <= rect.h)
        && !over_find_bar;

    // Input arrives after the paint, so the next frame shows it; the input
    // event already requested that frame.
    let mut edited = false;
    // The scroll as it was painted with; a drag does not scroll.
    let scroll_now = state.scroll;
    let hit = |x: f32, y: f32| {
        caret_at(
            &layout,
            &lines,
            y + scroll_now,
            x - code_x0,
            advance,
            char_w,
            tab,
        )
    };
    // A press outside the editor ends any run of clicks in it.
    if ui.input().pressed && !inside {
        state.forget_clicks();
    }
    if let Some((x, y)) = local {
        // `input.pressed` is the moment of the press; the canvas's own
        // `pressed` stays set while the button is held, which would move the
        // anchor every frame and leave no selection.
        let press_now = ui.input().pressed && inside;
        if press_now {
            let at = hit(x, y);
            // Read the frame clock: CPUI's own click counting uses it too,
            // and tests can fix it through the input.
            state.press(code, at, x, y, ui.elapsed());
        } else if ui.input().down && state.dragging {
            // Past the edge the pointer still aims at the nearest character,
            // so a drag over a long line selects to its end.
            let at = hit(x.clamp(0.0, rect.w - 1.0), y.clamp(0.0, rect.h - 1.0));
            if at != state.caret {
                state.caret = at;
            }
        }
    }
    if ui.input().released {
        state.dragging = false;
    }
    if inside {
        let wheel = ui.input().scroll;
        if wheel != 0.0 {
            state.scroll = (state.scroll - wheel).clamp(0.0, (content_h - viewport).max(0.0));
        }
    }

    let shift = ui.input().shift;
    let command = ui.input().command;
    let typed = ui
        .ime_on(&response)
        .map(|ime| ime.text().to_string())
        .unwrap_or_default();
    if !typed.is_empty() {
        let range = state.selection().unwrap_or(state.caret..state.caret);
        state.snapshot(code, range.clone(), &typed);
        code.replace_range(range.clone(), &typed);
        state.caret = range.start + typed.len();
        state.anchor = state.caret;
        state.preferred = None;
        edited = true;
    }
    // CPUI turns the editing shortcuts into keys of their own before the app
    // sees them, so they are read here rather than from `shortcuts`. They are
    // this editor's only while it holds the keyboard: the raw input state
    // keeps every press even when another widget, say the URL input or a
    // rename dialog, has the focus and consumes it, so editing here would
    // change the code in step with that widget.
    let pressed_keys = if find_input_focused || !response.focused() {
        Vec::new()
    } else {
        ui.input().keys.clone()
    };
    for key_pressed in pressed_keys.clone() {
        match key_pressed {
            Key::SelectAll => {
                state.anchor = 0;
                state.caret = code.len();
            }
            Key::Copy | Key::Cut => {
                if let Some(range) = state.selection() {
                    let text = code[range.clone()].to_string();
                    ui.copy_text(text);
                    if key_pressed == Key::Cut {
                        state.snapshot(code, range.clone(), "");
                        code.replace_range(range.clone(), "");
                        state.caret = range.start;
                        state.anchor = range.start;
                        edited = true;
                    }
                }
            }
            Key::Undo => {
                if state.undo(code) {
                    edited = true;
                }
            }
            Key::Redo => {
                if state.redo(code) {
                    edited = true;
                }
            }
            _ => {}
        }
    }
    for key_pressed in pressed_keys {
        match key_pressed {
            Key::Backspace => {
                if let Some(range) = state.selection() {
                    state.snapshot(code, range.clone(), "");
                    code.replace_range(range.clone(), "");
                    state.caret = range.start;
                    state.anchor = range.start;
                    edited = true;
                } else if state.caret > 0 {
                    let from = prev_boundary(code, state.caret);
                    state.snapshot(code, from..state.caret, "");
                    code.replace_range(from..state.caret, "");
                    state.caret = from;
                    state.anchor = from;
                    edited = true;
                }
            }
            Key::Delete => {
                if let Some(range) = state.selection() {
                    state.snapshot(code, range.clone(), "");
                    code.replace_range(range.clone(), "");
                    state.caret = range.start;
                    state.anchor = range.start;
                    edited = true;
                } else if state.caret < code.len() {
                    let to = next_boundary(code, state.caret);
                    state.snapshot(code, state.caret..to, "");
                    code.replace_range(state.caret..to, "");
                    edited = true;
                }
            }
            Key::Enter => {
                let range = state.selection().unwrap_or(state.caret..state.caret);
                state.snapshot(code, range.clone(), "\n");
                code.replace_range(range.clone(), "\n");
                state.caret = range.start + 1;
                state.anchor = state.caret;
                edited = true;
            }
            Key::Tab => {
                let range = state.selection().unwrap_or(state.caret..state.caret);
                state.snapshot(code, range.clone(), "    ");
                code.replace_range(range.clone(), "    ");
                state.caret = range.start + 4;
                state.anchor = state.caret;
                edited = true;
            }
            Key::Left => {
                state.caret = if shift {
                    prev_boundary(code, state.caret)
                } else {
                    let at = prev_boundary(code, state.caret);
                    state.anchor = at;
                    at
                };
                state.preferred = None;
            }
            Key::Right => {
                state.caret = if shift {
                    next_boundary(code, state.caret)
                } else {
                    let at = next_boundary(code, state.caret);
                    state.anchor = at;
                    at
                };
                state.preferred = None;
            }
            Key::Up | Key::Down => {
                let current = layout
                    .iter()
                    .enumerate()
                    .find(|(_, row)| {
                        state.caret >= row.base + row.start && state.caret < row.base + row.end
                    })
                    .or_else(|| {
                        layout
                            .iter()
                            .enumerate()
                            .rev()
                            .find(|(_, row)| state.caret >= row.base + row.start)
                    })
                    .unwrap_or((0, &layout[0]));
                let (row_index, row) = current;
                let text = lines.get(row.line).map(String::as_str).unwrap_or("");
                let seg = &text[row.start..row.end];
                // The column within the segment, kept while moving up and
                // down so a run of short rows does not pull the caret left.
                let col = state.preferred.unwrap_or_else(|| {
                    let within = (state.caret.saturating_sub(row.base)).clamp(row.start, row.end);
                    col_of_byte(seg, within - row.start, tab)
                });
                state.preferred = Some(col);
                let target = if key_pressed == Key::Up {
                    row_index.saturating_sub(1)
                } else {
                    (row_index + 1).min(layout.len().saturating_sub(1))
                };
                if target < layout.len() {
                    let row = layout[target];
                    let line_text = lines.get(row.line).map(String::as_str).unwrap_or("");
                    let seg = &line_text[row.start..row.end];
                    let offset = byte_at_col(seg, col, tab);
                    state.caret = row.base + row.start + offset;
                    if !shift {
                        state.anchor = state.caret;
                    }
                }
            }
            Key::Home => {
                state.caret = if command {
                    0
                } else {
                    line_start(code, state.caret)
                };
                if !shift {
                    state.anchor = state.caret;
                }
            }
            Key::End => {
                state.caret = if command {
                    code.len()
                } else {
                    line_end(code, state.caret)
                };
                if !shift {
                    state.anchor = state.caret;
                }
            }
            _ => {}
        }
    }
    let _ = edited;
    // Keep the caret in view after it moved.
    state.clamp(code.len());
    if let Some((row_index, _)) = layout.iter().enumerate().find(|(_, row)| {
        let from = row.base + row.start;
        let to = row.base + row.end;
        state.caret >= from && state.caret <= to
    }) {
        let y = row_index as f32 * advance;
        if y < state.scroll {
            state.scroll = y;
        } else if y + advance > state.scroll + viewport {
            state.scroll = y + advance - viewport;
        }
        state.scroll = state.scroll.clamp(0.0, (content_h - viewport).max(0.0));
    }
    state.cache = cache;
    if response.pressed() || state.caret != caret {
        ui.request_repaint();
    }
}

/// The byte offset just before `at`, walking one character back.
fn prev_boundary(text: &str, at: usize) -> usize {
    text[..at]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

/// The byte offset just after the character at `at`.
fn next_boundary(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map(|ch| at + ch.len_utf8())
        .unwrap_or(text.len())
}

/// Whether a character belongs to a word a double click selects:
/// letters and digits (CJK included) and the underscore.
fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// The character class a double click groups runs of: word characters,
/// whitespace, or punctuation.
fn char_class(ch: char) -> u8 {
    if is_word_char(ch) {
        1
    } else if ch.is_whitespace() {
        2
    } else {
        3
    }
}

/// The run of one character class holding the byte offset `at`, for a
/// double click: a word, a run of spaces or a run of punctuation, kept
/// inside the line. A click past the end of a line takes the run that ends
/// there.
fn word_at(text: &str, at: usize) -> std::ops::Range<usize> {
    let at = at.min(text.len());
    let start_line = line_start(text, at);
    let end_line = line_end(text, at);
    let mut inside = at;
    if inside >= end_line {
        if end_line == start_line {
            return at..at;
        }
        inside = prev_boundary(text, end_line);
    }
    let Some(ch) = text[inside..].chars().next() else {
        return at..at;
    };
    let class = char_class(ch);
    let mut start = inside;
    while start > start_line {
        let prev = prev_boundary(text, start);
        let Some(before) = text[prev..].chars().next() else {
            break;
        };
        if char_class(before) != class {
            break;
        }
        start = prev;
    }
    let mut end = next_boundary(text, inside);
    while end < end_line {
        let Some(after) = text[end..].chars().next() else {
            break;
        };
        if char_class(after) != class {
            break;
        }
        end = next_boundary(text, end);
    }
    start..end
}

/// The byte offset where the line holding `at` starts.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |index| index + 1)
}

/// The byte offset where the line holding `at` ends, before its newline.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |index| at + index)
}

/// The find bar floating over the code area: the query, the match counter and
/// the navigation and close buttons. Returns whether the query input has the
/// keyboard, so the editor leaves the keys to it, and whether the bar closed.
/// Enter jumps to the next match and Shift+Enter to the previous one; Esc
/// closes the bar.
fn find_bar(ui: &mut Ui<'_>, find: &mut Option<FindState>) -> (bool, bool) {
    let t = ui.theme();
    let mut input_focused = false;
    let mut submitted = false;
    let mut close = false;
    let shift = ui.input().shift;
    let escape = ui.key_pressed(Key::Escape);
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        ui.icon(IconName::Search)
            .size(14)
            .text_color(t.muted_foreground);
        let Some(state) = find.as_mut() else {
            return;
        };
        let input = ui
            .text_input(&mut state.query)
            .placeholder(tr("Find"))
            .small()
            .w_fill()
            .autofocus()
            .response();
        input_focused = input.focused();
        submitted = input.submitted();
        let total = state.matches.len();
        let shown = if total == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", state.current + 1, total)
        };
        ui.text(shown).text_sm().muted().w(52);
        if ui
            .button("")
            .icon(IconName::ChevronUp)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Previous match"))
            .disabled(total == 0)
            .clicked()
        {
            state.current = (state.current + total - 1) % total;
            state.jump = true;
        }
        if ui
            .button("")
            .icon(IconName::ChevronDown)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Next match"))
            .disabled(total == 0)
            .clicked()
        {
            state.current = (state.current + 1) % total;
            state.jump = true;
        }
        if ui
            .button("")
            .icon(IconName::Close)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Close"))
            .clicked()
        {
            close = true;
        }
    });
    if escape {
        close = true;
    } else if submitted && input_focused {
        if let Some(state) = find.as_mut() {
            let total = state.matches.len();
            if total > 0 {
                state.current = if shift {
                    (state.current + total - 1) % total
                } else {
                    (state.current + 1) % total
                };
                state.jump = true;
            }
        }
    }
    if close {
        *find = None;
    }
    (input_focused, close)
}

/// The occurrence search over plain text, for the editor.
fn refresh_matches_text(find: &mut Option<FindState>, code: &str) {
    let Some(state) = find else {
        return;
    };
    // Rescan only when the query or the text changed, not every frame.
    if !state.dirty && state.cached_query == state.query && state.cached_len == code.len() {
        return;
    }
    state.dirty = false;
    state.cached_query = state.query.clone();
    state.cached_len = code.len();
    let query = state.query.to_lowercase();
    if query.is_empty() {
        state.matches.clear();
        state.current = 0;
        return;
    }
    let mut matches = Vec::new();
    for (index, line) in code.lines().enumerate() {
        let haystack = line.to_lowercase();
        let mut from = 0;
        while let Some(rest) = haystack.get(from..) {
            let Some(found) = rest.find(&query) else {
                break;
            };
            let start = from + found;
            let end = start + query.len();
            if line.is_char_boundary(start) && line.is_char_boundary(end) {
                matches.push(FindMatch {
                    line: index + 1,
                    start,
                    end,
                });
            }
            from = end;
            if from >= haystack.len() {
                break;
            }
        }
    }
    if matches != state.matches {
        state.current = 0;
    }
    state.matches = matches;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_selects_the_word_holding_the_pointer() {
        let text = "{\"name\": \"hello_world\", \"count\": 3}";
        assert_eq!(word_at(text, 3), 2..6);
        assert_eq!(word_at(text, 12), 10..21);
        assert_eq!(word_at(text, 15), 10..21);
        assert_eq!(word_at(text, 33), 33..34);
        // Spaces and punctuation select their own run.
        assert_eq!(word_at(text, 8), 8..9);
        // A click past the end of a line takes the run that ends there.
        let lines = "first line\nsecond line";
        assert_eq!(word_at(lines, 10), 6..10);
        assert_eq!(word_at(lines, lines.len()), 18..22);
        assert_eq!(word_at("", 0), 0..0);
    }

    #[test]
    fn a_press_selects_a_word_on_the_second_click_and_a_line_on_the_third() {
        let code = "let name = \"hello_world\";\nlet other = 2;";
        let at = |offset: u64| std::time::Duration::from_millis(offset);
        let mut state = EditState::default();

        // First click places the caret and starts a drag.
        state.press(code, 4, 10.0, 5.0, at(0));
        assert_eq!(state.caret, 4);
        assert_eq!(state.anchor, 4);
        assert!(state.dragging);

        // Second click nearby and soon selects the word under it.
        state.press(code, 4, 12.0, 6.0, at(100));
        assert_eq!(state.selection(), Some(4..8));
        assert!(!state.dragging);

        // Third click selects the line.
        state.press(code, 4, 11.0, 5.0, at(200));
        assert_eq!(state.selection(), Some(0..25));
        assert!(!state.dragging);

        // Pressing elsewhere forgets the run, so the next click is single.
        state.forget_clicks();
        state.press(code, 30, 400.0, 80.0, at(250));
        assert_eq!(state.selection(), None);
        assert_eq!(state.caret, 30);
        assert!(state.dragging);
    }

    #[test]
    fn slow_or_distant_presses_do_not_count_as_a_double_click() {
        let code = "hello world";
        let at = |offset: u64| std::time::Duration::from_millis(offset);
        let mut state = EditState::default();

        // Too slow.
        state.press(code, 2, 10.0, 5.0, at(0));
        state.press(code, 2, 10.0, 5.0, at(600));
        assert_eq!(state.caret, 2);
        assert_eq!(state.selection(), None);
        assert_eq!(state.clicks, 1);

        // Too far.
        state.press(code, 8, 80.0, 5.0, at(700));
        assert_eq!(state.caret, 8);
        assert_eq!(state.selection(), None);
        assert_eq!(state.clicks, 1);
    }

    struct EditorPage {
        code: String,
        states: std::collections::HashMap<&'static str, EditState>,
        find: Option<FindState>,
        /// Where column 0 of row 0 starts on screen, its row pitch and a
        /// character's advance, measured while the page is laid out.
        layout: Option<(f32, f32, f32, f32)>,
    }

    impl App for EditorPage {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let t = ui.theme();
            let (_, advance) = line_metrics(ui);
            let font = Font::mono(t.font_size);
            let char_w = ui.font_system().measure(font, "M").max(1.0);
            let (_, container) = ui.column().w_fill().h_fill().children_with_response(|ui| {
                code_editor(
                    ui,
                    &mut self.code,
                    10,
                    HighlightKind::Json,
                    "body",
                    &mut self.states,
                    &mut self.find,
                    false,
                );
            });
            let rect = container.rect();
            let total_lines = self.code.split('\n').count();
            let digits = total_lines.max(1).to_string().len() as f32;
            let gutter_width = (digits * char_w + 12.0).max(26.0);
            self.layout = Some((rect.x + gutter_width + 8.0, rect.y, char_w, advance));
        }
    }

    #[test]
    fn pointer_presses_drive_word_and_line_selection_in_the_editor() {
        use cpui::{Context, Offscreen};

        let mut page = EditorPage {
            code: "let name = \"hello_world\";\nlet other = 2;".to_string(),
            states: std::collections::HashMap::new(),
            find: None,
            layout: None,
        };
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(500.0, 300.0, 1.0).expect("offscreen target");
        for _ in 0..2 {
            let _ = ctx.frame(&mut target, &mut page);
        }
        let (text_x, top, char_w, advance) = page.layout.expect("editor laid out");
        let at = |col: usize| (text_x + (col as f32 + 0.5) * char_w, top + advance * 0.5);
        let base = std::time::Instant::now();
        let mut clock = 0u64;

        let press = |ctx: &mut Context,
                     target: &mut Offscreen,
                     page: &mut EditorPage,
                     at: (f32, f32),
                     clock: &mut u64| {
            let input = &mut ctx.input;
            input.time = Some(base + std::time::Duration::from_millis(*clock));
            (input.pointer, input.pressed, input.down, input.released) =
                (Some(at), true, true, false);
            let _ = ctx.frame(target, page);
            *clock += 100;
        };
        let release = |ctx: &mut Context,
                       target: &mut Offscreen,
                       page: &mut EditorPage,
                       at: (f32, f32),
                       clock: &mut u64| {
            let input = &mut ctx.input;
            input.time = Some(base + std::time::Duration::from_millis(*clock));
            (input.pointer, input.pressed, input.down, input.released) =
                (Some(at), false, false, true);
            let _ = ctx.frame(target, page);
            *clock += 100;
        };

        // Clicking 'a' of "name" (column 5): first click places the caret.
        let point = at(5);
        press(&mut ctx, &mut target, &mut page, point, &mut clock);
        assert_eq!(page.states["body"].selection(), None);
        assert_eq!(page.states["body"].caret, 5);
        release(&mut ctx, &mut target, &mut page, point, &mut clock);

        // The second click selects "name".
        press(&mut ctx, &mut target, &mut page, point, &mut clock);
        assert_eq!(page.states["body"].selection(), Some(4..8));
        release(&mut ctx, &mut target, &mut page, point, &mut clock);

        // The third selects the line.
        press(&mut ctx, &mut target, &mut page, point, &mut clock);
        assert_eq!(page.states["body"].selection(), Some(0..25));
        release(&mut ctx, &mut target, &mut page, point, &mut clock);

        // A press outside the editor ends the run, so clicking the text
        // again is a single click that places the caret.
        let outside = (1.0, top + advance * 15.0);
        press(&mut ctx, &mut target, &mut page, outside, &mut clock);
        release(&mut ctx, &mut target, &mut page, outside, &mut clock);
        clock += 200;
        press(&mut ctx, &mut target, &mut page, point, &mut clock);
        assert_eq!(page.states["body"].selection(), None);
        assert_eq!(page.states["body"].caret, 5);
    }

    #[test]
    fn a_press_on_the_find_bar_leaves_the_caret_alone() {
        use cpui::{Context, Offscreen};

        let mut page = EditorPage {
            code: "let name = \"hello_world\";".to_string(),
            states: std::collections::HashMap::new(),
            find: Some(FindState {
                key: "body",
                query: String::new(),
                matches: Vec::new(),
                cached_query: String::new(),
                cached_len: usize::MAX,
                dirty: true,
                current: 0,
                jump: false,
            }),
            layout: None,
        };
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(500.0, 300.0, 1.0).expect("offscreen target");
        for _ in 0..3 {
            let _ = ctx.frame(&mut target, &mut page);
        }
        let (text_x, top, char_w, advance) = page.layout.expect("editor laid out");
        let press = |ctx: &mut Context,
                     target: &mut Offscreen,
                     page: &mut EditorPage,
                     at: (f32, f32),
                     pressed: bool| {
            let input = &mut ctx.input;
            (input.pointer, input.pressed, input.down, input.released) =
                (Some(at), pressed, pressed, !pressed);
            let _ = ctx.frame(target, page);
        };
        // Put the caret in the code first.
        let start = (text_x + 4.5 * char_w, top + advance * 0.5);
        press(&mut ctx, &mut target, &mut page, start, true);
        press(&mut ctx, &mut target, &mut page, start, false);
        assert_eq!(page.states["body"].caret, 4);
        assert!(page.states["body"].selection().is_none());
        // The find bar floats at the editor's top right: its press belongs
        // to the bar and must leave the caret where it was.
        let over_bar = (380.0, top + 20.0);
        press(&mut ctx, &mut target, &mut page, over_bar, true);
        press(&mut ctx, &mut target, &mut page, over_bar, false);
        assert_eq!(page.states["body"].caret, 4);
        assert_eq!(page.states["body"].selection(), None);
    }

    #[test]
    fn wrapped_rows_hang_under_the_line_indent() {
        let plain = layout_rows("abcdefghij", 4);
        assert_eq!(plain[1].indent, 2);
        let indented = layout_rows("    abcdefghij", 8);
        assert_eq!(indented[1].indent, 4);
        let lines = vec![
            "{".to_string(),
            "  a: 1".to_string(),
            "    b: 2".to_string(),
        ];
        assert_eq!(indent_step(&lines, 4), 2);
    }

    #[test]
    fn find_matches_every_occurrence_not_every_line() {
        let mut find = Some(FindState {
            key: "body",
            query: "foo".to_string(),
            matches: Vec::new(),
            cached_query: String::new(),
            cached_len: usize::MAX,
            dirty: true,
            current: 0,
            jump: false,
        });
        refresh_matches_text(&mut find, "foo foo\nbar\nFOO");
        let state = find.expect("find state");
        assert_eq!(state.matches.len(), 3);
        assert_eq!(
            state.matches[0],
            FindMatch {
                line: 1,
                start: 0,
                end: 3
            }
        );
        assert_eq!(
            state.matches[1],
            FindMatch {
                line: 1,
                start: 4,
                end: 7
            }
        );
        assert_eq!(
            state.matches[2],
            FindMatch {
                line: 3,
                start: 0,
                end: 3
            }
        );
    }

    #[test]
    fn a_double_click_on_chinese_selects_the_run() {
        let text = "请求体里面，支持选词。";
        // Each character is three bytes; the comma is punctuation.
        assert_eq!(word_at(text, 3), 0..15);
        assert_eq!(word_at(text, 15), 15..18);
        assert_eq!(word_at(text, 18), 18..30);
        assert_eq!(word_at(text, 30), 30..33);
    }
}
