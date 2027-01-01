//! The visual Docs editor.
//!
//! The Docs tab used to alternate between a read-only rendered preview and a
//! raw Markdown editor. Here the rendered blocks are directly editable: the
//! editor paints headings, emphasis, lists, quotes, code blocks, tables and
//! links as rich text, handles caret/selection/IME input on native CPUI
//! canvases, and serializes every change back to the Markdown stored in the
//! collection. The Markdown source mode stays available through the mode
//! switch, matching the official Docs editor.

use super::*;
use crate::markdown::{
    Block, BlockKind, ColumnAlign, ListMarker, MarkdownDoc, SpanStyle, Table, TextBlock,
};
use apicat_core::highlight::HighlightKind;
use cpui::{CursorIcon, Font, FontSystem, Rect};
use std::borrow::Cow;
use std::ops::Range;
use std::time::{Duration, Instant};

const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_DISTANCE: f32 = 4.0;
const UNDO_STEPS: usize = 100;
const UNDO_BYTES: usize = 4 * 1024 * 1024;
const TYPING_GROUP_MS: u128 = 600;

/// Which text of a block the caret is in: the block's own text, or one cell
/// of a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EditPart {
    Main,
    Cell { row: usize, col: usize },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    block: u64,
    part: EditPart,
}

impl Target {
    fn main(block: u64) -> Self {
        Self {
            block,
            part: EditPart::Main,
        }
    }
}

#[derive(Clone)]
struct Focus {
    block: u64,
    part: EditPart,
    caret: usize,
    anchor: usize,
    preferred_x: Option<f32>,
    pending_style: Option<SpanStyle>,
    dragging: bool,
    clicks: u32,
    last_press: Option<(Duration, f32, f32)>,
}

impl Focus {
    fn new(block: u64, part: EditPart, caret: usize) -> Self {
        Self {
            block,
            part,
            caret,
            anchor: caret,
            preferred_x: None,
            pending_style: None,
            dragging: false,
            clicks: 0,
            last_press: None,
        }
    }

    fn selection(&self) -> Option<Range<usize>> {
        (self.caret != self.anchor)
            .then(|| self.caret.min(self.anchor)..self.caret.max(self.anchor))
    }

    fn clamp(&mut self, len: usize) {
        self.caret = self.caret.min(len);
        self.anchor = self.anchor.min(len);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChangeKind {
    Typing,
    Other,
}

#[derive(Default)]
struct History {
    undo: Vec<String>,
    redo: Vec<String>,
    last_kind: Option<ChangeKind>,
    last_at: Option<Instant>,
}

impl History {
    fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_kind = None;
        self.last_at = None;
    }

    fn record(&mut self, source: &str, kind: ChangeKind) {
        let now = Instant::now();
        let grouped = kind == ChangeKind::Typing
            && self.last_kind == Some(ChangeKind::Typing)
            && self
                .last_at
                .is_some_and(|at| now.duration_since(at).as_millis() <= TYPING_GROUP_MS);
        if !grouped && self.undo.last().map(String::as_str) != Some(source) {
            self.undo.push(source.to_string());
            trim_history(&mut self.undo);
        }
        self.redo.clear();
        self.last_kind = Some(kind);
        self.last_at = Some(now);
    }

    fn undo(&mut self, current: &str) -> Option<String> {
        let previous = self.undo.pop()?;
        self.redo.push(current.to_string());
        trim_history(&mut self.redo);
        self.last_kind = None;
        self.last_at = None;
        Some(previous)
    }

    fn redo(&mut self, current: &str) -> Option<String> {
        let next = self.redo.pop()?;
        self.undo.push(current.to_string());
        trim_history(&mut self.undo);
        self.last_kind = None;
        self.last_at = None;
        Some(next)
    }
}

fn trim_history(steps: &mut Vec<String>) {
    while steps.len() > UNDO_STEPS {
        steps.remove(0);
    }
    let mut total: usize = steps.iter().map(String::len).sum();
    while total > UNDO_BYTES && !steps.is_empty() {
        total -= steps[0].len();
        steps.remove(0);
    }
}

#[derive(Clone)]
struct LinkDraft {
    block: u64,
    part: EditPart,
    range: Range<usize>,
    text: String,
    url: String,
    existing: bool,
}

/// Persistent state of one visual Docs editor, kept per request tab or by
/// the settings dialog.
pub(crate) struct DocsEditorState {
    doc: MarkdownDoc,
    source: String,
    history: History,
    focus: Option<Focus>,
    needs_focus: bool,
    link: Option<LinkDraft>,
}

impl Default for DocsEditorState {
    fn default() -> Self {
        Self::new()
    }
}

impl DocsEditorState {
    pub(crate) fn new() -> Self {
        Self {
            doc: MarkdownDoc::default(),
            source: String::new(),
            history: History::default(),
            focus: None,
            needs_focus: false,
            link: None,
        }
    }

    pub(crate) fn reset(&mut self) {
        *self = Self::new();
    }

    /// Rebuilds the editable model when the stored Markdown changed outside
    /// this editor (opening a tab, Revert Changes, a reload, switching the
    /// settings target).
    fn sync(&mut self, markdown: &str) {
        if self.source != markdown {
            self.doc = MarkdownDoc::parse(markdown);
            self.source.clear();
            self.source.push_str(markdown);
            self.history.clear();
            self.focus = None;
            self.needs_focus = false;
            self.link = None;
        }
    }
}

/// Replaces the stored Markdown with the canonical serialization of the model.
fn commit_source(state: &mut DocsEditorState, markdown: &mut String) {
    let serialized = state.doc.to_markdown();
    *markdown = serialized;
    state.source.clear();
    state.source.push_str(markdown);
}

fn undo_history(state: &mut DocsEditorState, markdown: &mut String) {
    let Some(previous) = state.history.undo(&state.source) else {
        return;
    };
    apply_snapshot(state, markdown, previous);
}

fn redo_history(state: &mut DocsEditorState, markdown: &mut String) {
    let Some(next) = state.history.redo(&state.source) else {
        return;
    };
    apply_snapshot(state, markdown, next);
}

fn apply_snapshot(state: &mut DocsEditorState, markdown: &mut String, snapshot: String) {
    state.doc = MarkdownDoc::parse(&snapshot);
    state.source.clear();
    state.source.push_str(&snapshot);
    *markdown = snapshot;
    // Keep the keyboard in the editor so a second undo/redo or typing keeps
    // working without clicking the text again.
    state.focus = editable_targets(&state.doc)
        .first()
        .map(|(block, part, _)| Focus::new(*block, *part, 0));
    state.needs_focus = state.focus.is_some();
    state.link = None;
}

/// One entry of the visual Docs editor. `markdown` is the stored Markdown
/// string (request docs or the collection/folder settings draft); every edit
/// updates it immediately through the serialized model.
pub(crate) fn docs_editor(ui: &mut Ui<'_>, markdown: &mut String, state: &mut DocsEditorState) {
    state.sync(markdown);
    if state.doc.blocks.is_empty() {
        // A document always shows one editable block so clicking the empty
        // area starts writing immediately; an empty paragraph serializes to
        // nothing, so this does not dirty the request.
        state.doc.push(BlockKind::Paragraph(TextBlock::default()));
    }

    if let Some(action) = toolbar(ui, state) {
        match action {
            ToolbarAction::Undo => undo_history(state, markdown),
            ToolbarAction::Redo => redo_history(state, markdown),
            action => {
                if apply_toolbar(state, action, markdown) {
                    commit_source(state, markdown);
                }
            }
        }
    }
    if render_link_popover(ui, state) {
        // The link popover returned whether it changed the document; its
        // mutation records history itself and serializes through the same
        // path as toolbar actions.
        commit_source(state, markdown);
    }

    let mut changed = false;
    let mut action: Option<DocAction> = None;
    let block_count = state.doc.blocks.len();
    let mut previous_kind: Option<BlockKindTag> = None;
    for index in 0..block_count {
        let kind = &state.doc.blocks[index].kind;
        let tag = BlockKindTag::of(kind);
        let spacing = match previous_kind {
            None => 0.0,
            Some(prev) if prev == BlockKindTag::ListItem && tag == BlockKindTag::ListItem => 0.0,
            Some(prev) if prev == BlockKindTag::Quote && tag == BlockKindTag::Quote => 0.0,
            _ => 8.0,
        };
        previous_kind = Some(tag);
        render_block(
            ui,
            state,
            index,
            spacing,
            block_count == 1,
            &mut changed,
            &mut action,
        );
    }
    if let Some(action) = action.take() {
        if apply_doc_action(state, action, markdown) {
            changed = true;
        }
        ui.request_repaint();
    }
    if changed {
        commit_source(state, markdown);
    }

    // Clicking under the last block appends a paragraph, like clicking the
    // trailing paragraph of the official rich text editor.
    let last_is_empty_paragraph = state
        .doc
        .blocks
        .last()
        .is_some_and(|block| match &block.kind {
            BlockKind::Paragraph(text) => text.is_empty(),
            _ => false,
        });
    if !last_is_empty_paragraph {
        let width = ui.available_width().max(40.0);
        let strip = ui.canvas(width, 28.0).paint(|_| {});
        let rect = strip.rect();
        let pressed =
            ui.input().pressed && ui.input().pointer.is_some_and(|(x, y)| rect.contains(x, y));
        if pressed {
            let id = state.doc.push(BlockKind::Paragraph(TextBlock::default()));
            state.focus = Some(Focus::new(id, EditPart::Main, 0));
            state.needs_focus = true;
            state.link = None;
            ui.request_repaint();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKindTag {
    Paragraph,
    Heading,
    Quote,
    ListItem,
    Code,
    Table,
    Rule,
    Raw,
}

impl BlockKindTag {
    fn of(kind: &BlockKind) -> Self {
        match kind {
            BlockKind::Paragraph(_) => BlockKindTag::Paragraph,
            BlockKind::Heading { .. } => BlockKindTag::Heading,
            BlockKind::Quote(_) => BlockKindTag::Quote,
            BlockKind::ListItem { .. } => BlockKindTag::ListItem,
            BlockKind::Code { .. } => BlockKindTag::Code,
            BlockKind::Table(_) => BlockKindTag::Table,
            BlockKind::Rule => BlockKindTag::Rule,
            BlockKind::Raw(_) => BlockKindTag::Raw,
        }
    }
}

fn render_block(
    ui: &mut Ui<'_>,
    state: &mut DocsEditorState,
    index: usize,
    spacing: f32,
    only_block: bool,
    changed: &mut bool,
    action: &mut Option<DocAction>,
) {
    let t = ui.theme();
    let DocsEditorState {
        doc,
        source,
        history,
        focus,
        needs_focus,
        link,
    } = state;
    let block_id = doc.blocks[index].id;
    let block = &mut doc.blocks[index];
    ui.column()
        .w_fill()
        .mt(spacing)
        .children(|ui| match &mut block.kind {
            BlockKind::Paragraph(text) => {
                let placeholder = if only_block && text.is_empty() {
                    Some(tr("Start writing documentation..."))
                } else {
                    None
                };
                let base = BaseTextStyle::rich(t.font_size);
                let width = ui.available_width();
                let outcome = render_text_canvas(
                    ui,
                    text,
                    Target::main(block_id),
                    CanvasKind::Paragraph,
                    base,
                    width,
                    None,
                    placeholder,
                    focus,
                    needs_focus,
                    history,
                    source,
                );
                absorb_outcome(outcome, changed, action, link);
            }
            BlockKind::Heading { level, text } => {
                let size = match *level {
                    1 => (t.font_size * 1.5).round(),
                    2 => (t.font_size * 1.28).round(),
                    3 => (t.font_size * 1.12).round(),
                    _ => t.font_size,
                };
                let base = BaseTextStyle {
                    bold: true,
                    ..BaseTextStyle::rich(size)
                };
                let width = ui.available_width();
                ui.column()
                    .w_fill()
                    .pt(if *level == 1 { 6 } else { 2 })
                    .gap(2)
                    .children(|ui| {
                        let outcome = render_text_canvas(
                            ui,
                            text,
                            Target::main(block_id),
                            CanvasKind::Heading,
                            base,
                            width,
                            None,
                            None,
                            focus,
                            needs_focus,
                            history,
                            source,
                        );
                        absorb_outcome(outcome, changed, action, link);
                        if *level <= 2 {
                            ui.column().w_fill().h(1).bg(t.border);
                        }
                    });
            }
            BlockKind::Quote(text) => {
                let base = BaseTextStyle {
                    italic: true,
                    ..BaseTextStyle::rich(t.font_size)
                };
                let text_width = (ui.available_width() - 20.0).max(24.0);
                ui.row().w_fill().items_start().gap(10).children(|ui| {
                    ui.column().w(10.0).children(|ui| {
                        ui.text("▎").text_color(t.accent);
                    });
                    ui.column().w(text_width).children(|ui| {
                        let outcome = render_text_canvas(
                            ui,
                            text,
                            Target::main(block_id),
                            CanvasKind::Quote,
                            base,
                            text_width,
                            None,
                            None,
                            focus,
                            needs_focus,
                            history,
                            source,
                        );
                        absorb_outcome(outcome, changed, action, link);
                    });
                });
            }
            BlockKind::ListItem {
                depth,
                marker,
                text,
            } => {
                let depth = *depth;
                let marker = *marker;
                let indent = 8.0 + depth as f32 * 16.0;
                let text_width = (ui.available_width() - indent - 32.0).max(24.0);
                ui.row()
                    .w_fill()
                    .items_start()
                    .gap(8)
                    .pl(indent)
                    .children(|ui| {
                        ui.column()
                            .w(24.0)
                            .items_center()
                            .children(|ui| match marker {
                                ListMarker::Bullet => {
                                    ui.text("•").text_color(t.muted_foreground);
                                }
                                ListMarker::Ordered(number) => {
                                    ui.text(format!("{number}.")).text_color(t.muted_foreground);
                                }
                                ListMarker::Task(done) => {
                                    let mut checked = done;
                                    if crate::request::bare_checkbox(ui, &mut checked, false) {
                                        *action = Some(DocAction::ToggleTask { block: block_id });
                                    }
                                }
                            });
                        ui.column().w(text_width).children(|ui| {
                            let base = BaseTextStyle::rich(t.font_size);
                            let outcome = render_text_canvas(
                                ui,
                                text,
                                Target::main(block_id),
                                CanvasKind::ListItem { depth, marker },
                                base,
                                text_width,
                                None,
                                None,
                                focus,
                                needs_focus,
                                history,
                                source,
                            );
                            absorb_outcome(outcome, changed, action, link);
                        });
                    });
            }
            BlockKind::Code { language, code } => {
                let base = BaseTextStyle::mono((t.font_size - 1.0).max(11.0));
                let width = (ui.available_width() - 20.0).max(24.0);
                ui.column()
                    .w_fill()
                    .p(10)
                    .bg(t.muted)
                    .rounded(t.radius_sm)
                    .children(|ui| {
                        let outcome = render_text_canvas(
                            ui,
                            code,
                            Target::main(block_id),
                            CanvasKind::CodeBlock,
                            base,
                            width,
                            Some(fence_kind(language)),
                            None,
                            focus,
                            needs_focus,
                            history,
                            source,
                        );
                        absorb_outcome(outcome, changed, action, link);
                    });
            }
            BlockKind::Table(table) => {
                let width = ui.available_width();
                render_table(
                    ui,
                    table,
                    block_id,
                    width,
                    focus,
                    needs_focus,
                    history,
                    source,
                    changed,
                    action,
                    link,
                );
            }
            BlockKind::Rule => {
                ui.column().w_fill().h(1).bg(t.border);
            }
            BlockKind::Raw(raw) => {
                ui.column().w_fill().children(|ui| {
                    ui.text(raw.as_str())
                        .mono()
                        .text_size((t.font_size - 1.0).max(11.0))
                        .muted();
                });
            }
        });
}

fn absorb_outcome(
    outcome: CanvasOutcome,
    changed: &mut bool,
    action: &mut Option<DocAction>,
    link: &mut Option<LinkDraft>,
) {
    if outcome.changed {
        *changed = true;
    }
    if action.is_none() {
        if let Some(next) = outcome.action {
            *action = Some(next);
        }
    }
    if outcome.close_link {
        *link = None;
    }
}

#[allow(clippy::too_many_arguments)]
fn render_table(
    ui: &mut Ui<'_>,
    table: &mut Table,
    block_id: u64,
    width: f32,
    focus: &mut Option<Focus>,
    needs_focus: &mut bool,
    history: &mut History,
    source: &str,
    changed: &mut bool,
    action: &mut Option<DocAction>,
    link: &mut Option<LinkDraft>,
) {
    let t = ui.theme();
    let rows = table.row_count();
    let columns = table.columns();
    let cell_width = ((width - 2.0).max(columns as f32 * 24.0) / columns as f32).max(24.0);
    let text_width = (cell_width - 16.0).max(16.0);
    ui.column()
        .w_fill()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            for row in 0..rows {
                if row > 0 {
                    ui.column().w_fill().h(1).bg(t.border);
                }
                ui.row().w_fill().items_start().children(|ui| {
                    for col in 0..columns {
                        let header = row == 0;
                        ui.column().w(cell_width).px(8).py(6).children(|ui| {
                            let Some(cell) = table.cell_mut(row, col) else {
                                return;
                            };
                            let base = BaseTextStyle {
                                bold: header,
                                ..BaseTextStyle::rich((t.font_size - 1.0).max(11.0))
                            };
                            let outcome = render_text_canvas(
                                ui,
                                cell,
                                Target {
                                    block: block_id,
                                    part: EditPart::Cell { row, col },
                                },
                                CanvasKind::TableCell { row, col },
                                base,
                                text_width,
                                None,
                                None,
                                focus,
                                needs_focus,
                                history,
                                source,
                            );
                            absorb_outcome(outcome, changed, action, link);
                        });
                    }
                });
            }
        });
}

// ---------------------------------------------------------------------------
// Rich text layout and painting
// ---------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct BaseTextStyle {
    size: f32,
    bold: bool,
    italic: bool,
    mono: bool,
    line_factor: f32,
}

impl BaseTextStyle {
    fn rich(size: f32) -> Self {
        Self {
            size,
            bold: false,
            italic: false,
            mono: false,
            line_factor: 1.5,
        }
    }

    fn mono(size: f32) -> Self {
        Self {
            size,
            bold: false,
            italic: false,
            mono: true,
            line_factor: 1.45,
        }
    }

    fn font(&self) -> Font {
        let mut font = if self.mono {
            Font::mono(self.size)
        } else {
            Font::ui(self.size)
        };
        if self.bold {
            font = font.bold();
        }
        if self.italic {
            font = font.italic();
        }
        font
    }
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

fn span_font(base: &BaseTextStyle, style: &SpanStyle) -> Font {
    let mono = base.mono || style.code;
    let size = if style.code && !base.mono {
        (base.size * 0.9).max(11.0)
    } else {
        base.size
    };
    let mut font = if mono {
        Font::mono(size)
    } else {
        Font::ui(size)
    };
    if base.bold || style.bold {
        font = font.bold();
    }
    if base.italic || style.italic {
        font = font.italic();
    }
    font
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum UnitKind {
    Space,
    Word,
    Wide,
    Newline,
}

struct Unit {
    start: usize,
    end: usize,
    kind: UnitKind,
    width: f32,
    span: usize,
}

#[derive(Clone)]
struct Piece {
    start: usize,
    end: usize,
    x: f32,
    width: f32,
    span: usize,
}

struct VisualLine {
    pieces: Vec<Piece>,
    start: usize,
    end: usize,
    width: f32,
}

struct TextLayout {
    plain: String,
    lines: Vec<VisualLine>,
    line_height: f32,
}

fn is_wide_char(ch: char) -> bool {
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

fn layout_text(
    fs: &FontSystem,
    text: &TextBlock,
    base: &BaseTextStyle,
    max_width: f32,
) -> TextLayout {
    let plain = text.plain();
    let max_width = max_width.max(24.0);
    let base_font = base.font();
    let metrics = fs.metrics(base_font);
    let line_height = (base.size * base.line_factor)
        .round()
        .max((metrics.ascent + metrics.descent).ceil() + 2.0);
    let mut units = Vec::new();
    let mut byte = 0usize;
    for (span_idx, span) in text.spans.iter().enumerate() {
        let chars: Vec<(usize, char)> = span.text.char_indices().collect();
        let mut i = 0;
        while i < chars.len() {
            let (at, ch) = chars[i];
            let start = byte + at;
            if ch == '\n' {
                units.push(Unit {
                    start,
                    end: start + 1,
                    kind: UnitKind::Newline,
                    width: 0.0,
                    span: span_idx,
                });
                i += 1;
                continue;
            }
            if ch.is_whitespace() {
                let mut end = start + ch.len_utf8();
                i += 1;
                while i < chars.len() && chars[i].1.is_whitespace() && chars[i].1 != '\n' {
                    end = byte + chars[i].0 + chars[i].1.len_utf8();
                    i += 1;
                }
                let font = span_font(base, &span.style);
                units.push(Unit {
                    start,
                    end,
                    kind: UnitKind::Space,
                    width: fs.measure(font, &plain[start..end]),
                    span: span_idx,
                });
                continue;
            }
            if is_wide_char(ch) {
                let end = start + ch.len_utf8();
                let font = span_font(base, &span.style);
                units.push(Unit {
                    start,
                    end,
                    kind: UnitKind::Wide,
                    width: fs.measure(font, &plain[start..end]),
                    span: span_idx,
                });
                i += 1;
                continue;
            }
            let mut end = start + ch.len_utf8();
            i += 1;
            while i < chars.len() {
                let next = chars[i].1;
                if next.is_whitespace() || next == '\n' || is_wide_char(next) {
                    break;
                }
                end = byte + chars[i].0 + next.len_utf8();
                i += 1;
            }
            let font = span_font(base, &span.style);
            units.push(Unit {
                start,
                end,
                kind: UnitKind::Word,
                width: fs.measure(font, &plain[start..end]),
                span: span_idx,
            });
        }
        byte += span.text.len();
    }

    let mut lines: Vec<VisualLine> = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut x = 0.0f32;
    let mut line_start = 0usize;
    let mut line_end = 0usize;

    let finish_line = |lines: &mut Vec<VisualLine>,
                       pieces: &mut Vec<Piece>,
                       x: &mut f32,
                       start: usize,
                       end: usize| {
        let width = *x;
        let line_pieces = std::mem::take(pieces);
        lines.push(VisualLine {
            pieces: line_pieces,
            start,
            end,
            width,
        });
        *x = 0.0;
    };

    for unit in units {
        let style = &text.spans[unit.span].style;
        let font = span_font(base, style);
        match unit.kind {
            UnitKind::Newline => {
                finish_line(&mut lines, &mut pieces, &mut x, line_start, unit.start);
                line_start = unit.end;
                line_end = unit.end;
            }
            UnitKind::Space => {
                if pieces.is_empty() {
                    line_start = unit.start;
                }
                let px = x;
                push_piece(
                    &mut pieces,
                    &mut x,
                    Piece {
                        start: unit.start,
                        end: unit.end,
                        x: px,
                        width: unit.width,
                        span: unit.span,
                    },
                );
                line_end = unit.end;
            }
            UnitKind::Wide | UnitKind::Word => {
                if !pieces.is_empty() && x + unit.width > max_width {
                    finish_line(&mut lines, &mut pieces, &mut x, line_start, unit.start);
                    line_start = unit.start;
                    line_end = unit.start;
                }
                if pieces.is_empty() {
                    line_start = unit.start;
                    line_end = unit.start;
                }
                if unit.width > max_width && pieces.is_empty() {
                    // A unit longer than a line breaks between characters.
                    let mut cur_start = unit.start;
                    let mut cur_width = 0.0f32;
                    let mut cur_end = unit.start;
                    for (offset, ch) in plain[unit.start..unit.end].char_indices() {
                        let char_start = unit.start + offset;
                        let char_end = char_start + ch.len_utf8();
                        let char_width = fs.measure(font, &plain[char_start..char_end]);
                        if cur_width > 0.0 && cur_width + char_width > max_width {
                            let px = x;
                            push_piece(
                                &mut pieces,
                                &mut x,
                                Piece {
                                    start: cur_start,
                                    end: cur_end,
                                    x: px,
                                    width: cur_width,
                                    span: unit.span,
                                },
                            );
                            finish_line(&mut lines, &mut pieces, &mut x, line_start, cur_end);
                            line_start = cur_end;
                            line_end = cur_end;
                            cur_start = char_start;
                            cur_width = 0.0;
                        }
                        cur_width += char_width;
                        cur_end = char_end;
                    }
                    if cur_width > 0.0 {
                        let px = x;
                        push_piece(
                            &mut pieces,
                            &mut x,
                            Piece {
                                start: cur_start,
                                end: cur_end,
                                x: px,
                                width: cur_width,
                                span: unit.span,
                            },
                        );
                        line_end = cur_end;
                    }
                } else {
                    let px = x;
                    push_piece(
                        &mut pieces,
                        &mut x,
                        Piece {
                            start: unit.start,
                            end: unit.end,
                            x: px,
                            width: unit.width,
                            span: unit.span,
                        },
                    );
                    line_end = unit.end;
                }
            }
        }
    }
    if !pieces.is_empty()
        || lines.is_empty()
        || lines.last().is_some_and(|line| line.end != line_start)
    {
        finish_line(&mut lines, &mut pieces, &mut x, line_start, line_end);
    }
    if lines.is_empty() {
        lines.push(VisualLine {
            pieces: Vec::new(),
            start: plain.len(),
            end: plain.len(),
            width: 0.0,
        });
    }
    TextLayout {
        plain,
        lines,
        line_height,
    }
}

fn push_piece(pieces: &mut Vec<Piece>, x: &mut f32, piece: Piece) {
    if let Some(last) = pieces.last_mut() {
        if last.span == piece.span
            && last.end == piece.start
            && (last.x + last.width - piece.x).abs() < 0.01
        {
            last.end = piece.end;
            last.width += piece.width;
            *x += piece.width;
            return;
        }
    }
    let width = piece.width;
    pieces.push(piece);
    *x += width;
}

impl TextLayout {
    fn line_for_offset(&self, offset: usize) -> usize {
        for (index, line) in self.lines.iter().enumerate() {
            if offset >= line.start && offset < line.end {
                return index;
            }
            if offset == line.end {
                if let Some(next) = self.lines.get(index + 1) {
                    if next.start == offset {
                        return index + 1;
                    }
                }
                return index;
            }
        }
        self.lines.len().saturating_sub(1)
    }

    fn x_on_line(
        &self,
        fs: &FontSystem,
        spans: &[crate::markdown::Span],
        base: &BaseTextStyle,
        line_index: usize,
        offset: usize,
    ) -> f32 {
        let Some(line) = self.lines.get(line_index) else {
            return 0.0;
        };
        if line.pieces.is_empty() {
            return 0.0;
        }
        for piece in &line.pieces {
            if offset <= piece.start {
                return piece.x;
            }
            if offset <= piece.end {
                let font = span_font(base, &spans[piece.span].style);
                let end = offset.min(piece.end).max(piece.start);
                let slice = &self.plain[piece.start..end];
                return piece.x + fs.measure(font, slice);
            }
        }
        line.width
    }

    fn caret_pos(
        &self,
        fs: &FontSystem,
        text: &TextBlock,
        base: &BaseTextStyle,
        offset: usize,
    ) -> (usize, f32) {
        let line = self.line_for_offset(offset);
        let x = self.x_on_line(fs, &text.spans, base, line, offset);
        (line, x)
    }

    fn offset_on_line(
        &self,
        fs: &FontSystem,
        spans: &[crate::markdown::Span],
        base: &BaseTextStyle,
        line_index: usize,
        x: f32,
    ) -> usize {
        let Some(line) = self.lines.get(line_index) else {
            return self.plain.len();
        };
        if line.pieces.is_empty() {
            return line.start;
        }
        for piece in &line.pieces {
            if x < piece.x {
                return piece.start;
            }
            if x <= piece.x + piece.width {
                let font = span_font(base, &spans[piece.span].style);
                let slice = &self.plain[piece.start..piece.end];
                let mut best = piece.start;
                for (index, ch) in slice.char_indices() {
                    let next = piece.start + index + ch.len_utf8();
                    let width = fs.measure(font, &self.plain[piece.start..next]);
                    if x < piece.x + width / 2.0 {
                        return piece.start + index;
                    }
                    best = next;
                }
                return best;
            }
        }
        line.end
    }

    fn offset_at(
        &self,
        fs: &FontSystem,
        spans: &[crate::markdown::Span],
        base: &BaseTextStyle,
        x: f32,
        y: f32,
    ) -> usize {
        let index = ((y / self.line_height).floor().max(0.0) as usize)
            .min(self.lines.len().saturating_sub(1));
        self.offset_on_line(fs, spans, base, index, x)
    }

    fn selection_rects(
        &self,
        fs: &FontSystem,
        spans: &[crate::markdown::Span],
        base: &BaseTextStyle,
        range: Range<usize>,
    ) -> Vec<Rect> {
        let mut rects = Vec::new();
        for (index, line) in self.lines.iter().enumerate() {
            let a = range.start.max(line.start);
            let b = range.end.min(line.end);
            if a >= b {
                continue;
            }
            let x1 = self.x_on_line(fs, spans, base, index, a);
            let x2 = self.x_on_line(fs, spans, base, index, b);
            if x2 > x1 {
                rects.push(Rect::new(
                    x1,
                    index as f32 * self.line_height,
                    x2 - x1,
                    self.line_height,
                ));
            }
        }
        rects
    }
}

// ---------------------------------------------------------------------------
// Editable canvas
// ---------------------------------------------------------------------------

#[derive(Clone)]
enum CanvasKind {
    Paragraph,
    Heading,
    Quote,
    ListItem { depth: usize, marker: ListMarker },
    CodeBlock,
    TableCell { row: usize, col: usize },
}

struct CanvasOutcome {
    changed: bool,
    action: Option<DocAction>,
    close_link: bool,
}

impl Default for CanvasOutcome {
    fn default() -> Self {
        Self {
            changed: false,
            action: None,
            close_link: false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_text_canvas(
    ui: &mut Ui<'_>,
    text: &mut TextBlock,
    target: Target,
    kind: CanvasKind,
    base: BaseTextStyle,
    width: f32,
    syntax: Option<HighlightKind>,
    placeholder: Option<&str>,
    focus: &mut Option<Focus>,
    needs_focus: &mut bool,
    history: &mut History,
    source: &str,
) -> CanvasOutcome {
    let t = ui.theme();
    let total_w = width.max(24.0);
    let layout = {
        let fs = ui.font_system();
        layout_text(fs, text, &base, total_w)
    };
    let height = layout.line_height * layout.lines.len().max(1) as f32;
    let active_before = focus
        .as_ref()
        .is_some_and(|f| f.block == target.block && f.part == target.part);
    let base_font = base.font();
    let base_metrics = ui.font_system().metrics(base_font);
    let text_top =
        ((layout.line_height - (base_metrics.ascent + base_metrics.descent)) / 2.0).max(0.0);
    let selection_rects = if active_before {
        if let (Some(f), Some(range)) = (focus.as_ref(), focus.as_ref().and_then(Focus::selection))
        {
            let _ = f;
            let fs = ui.font_system();
            layout.selection_rects(fs, &text.spans, &base, range)
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let caret_paint = if active_before {
        if let Some(f) = focus.as_ref() {
            let fs = ui.font_system();
            Some(layout.caret_pos(fs, text, &base, f.caret.min(layout.plain.len())))
        } else {
            None
        }
    } else {
        None
    };
    let spans = &text.spans;
    let syntax_colors = syntax.map(|kind| {
        let mut colors: Vec<(usize, usize, Color)> = Vec::new();
        let lines = crate::code_editor::highlighted_lines(kind, &layout.plain);
        let mut line_start = 0usize;
        for line_spans in lines {
            let line_end = layout.plain[line_start..]
                .find('\n')
                .map_or(layout.plain.len(), |offset| line_start + offset);
            let mut at = line_start;
            for span in line_spans {
                let end = (at + span.text.len()).min(line_end);
                if end > at {
                    colors.push((at, end, crate::code_editor::token_color(&t, span.token)));
                }
                at = (at + span.text.len()).max(at);
            }
            line_start = line_end.saturating_add(1);
        }
        colors
    });
    let response = ui
        .canvas(total_w, height)
        .ime()
        .focusable()
        .aria_role(cpui::accesskit::Role::MultilineTextInput)
        .aria_label(tr("Documentation"))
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
            for rect in &selection_rects {
                p.rect(*rect, t.accent.alpha(0.28));
            }
            for (line_index, line) in layout.lines.iter().enumerate() {
                let y = line_index as f32 * layout.line_height;
                for piece in &line.pieces {
                    let style = &spans[piece.span].style;
                    let font = span_font(&base, style);
                    let color = if style.code {
                        t.success
                    } else if style.link.is_some() {
                        t.accent
                    } else {
                        t.foreground
                    };
                    if let Some(colors) = &syntax_colors {
                        if piece.end > piece.start {
                            let mut bounds = vec![piece.start, piece.end];
                            for (start, end, _) in colors {
                                if *start > piece.start && *start < piece.end {
                                    bounds.push(*start);
                                }
                                if *end > piece.start && *end < piece.end {
                                    bounds.push(*end);
                                }
                            }
                            bounds.sort_unstable();
                            bounds.dedup();
                            for pair in bounds.windows(2) {
                                let (a, b) = (pair[0], pair[1]);
                                if a >= b {
                                    continue;
                                }
                                let chunk_color = colors
                                    .iter()
                                    .find(|(start, end, _)| a >= *start && a < *end)
                                    .map(|(_, _, color)| *color)
                                    .unwrap_or(t.foreground);
                                let x = piece.x + p.measure(font, &layout.plain[piece.start..a]);
                                p.text(font, (x, y + text_top), &layout.plain[a..b], chunk_color);
                            }
                        }
                        continue;
                    }
                    let piece_text = &layout.plain[piece.start..piece.end];
                    p.text(font, (piece.x, y + text_top), piece_text, color);
                    if style.link.is_some() {
                        let underline_y = y + text_top + base_metrics.ascent + 1.5;
                        p.line(
                            (piece.x, underline_y),
                            (piece.x + piece.width, underline_y),
                            1.0,
                            color,
                        );
                    }
                    if style.strike {
                        let strike_y = y + layout.line_height * 0.55;
                        p.line(
                            (piece.x, strike_y),
                            (piece.x + piece.width, strike_y),
                            1.0,
                            color,
                        );
                    }
                }
            }
            if layout.plain.is_empty() && !active_before {
                if let Some(placeholder) = placeholder {
                    p.text(base_font, (0.0, text_top), placeholder, t.muted_foreground);
                }
            }
            if let Some((line, x)) = caret_paint {
                let y = line as f32 * layout.line_height;
                if let Some(ime) = p.ime() {
                    let preedit = ime.preedit();
                    if !preedit.is_empty() {
                        p.text(base_font, (x, y + text_top), preedit, t.foreground);
                        p.ime_caret(Rect::new(x, y, 1.0, layout.line_height));
                        return;
                    }
                }
                p.rect(Rect::new(x, y, 1.0, layout.line_height), t.foreground);
                p.ime_caret(Rect::new(x, y, 1.0, layout.line_height));
            }
        });

    let rect = response.rect();
    if response.hovered() {
        ui.set_cursor(CursorIcon::Text);
    }
    if focus
        .as_ref()
        .is_some_and(|f| f.block == target.block && f.part == target.part)
        && *needs_focus
    {
        ui.focus(&response);
        *needs_focus = false;
    }

    let pointer = ui.input().pointer;
    let local = pointer.map(|(x, y)| (x - rect.x, y - rect.y));
    let inside = local.is_some_and(|(x, y)| x >= 0.0 && y >= 0.0 && x <= rect.w && y <= rect.h);
    let mut outcome = CanvasOutcome::default();
    let press_now = ui.input().pressed && inside;

    if press_now {
        let same_target = focus
            .as_ref()
            .is_some_and(|f| f.block == target.block && f.part == target.part);
        if !same_target {
            *focus = Some(Focus::new(target.block, target.part, 0));
        }
        if let Some(f) = focus.as_mut() {
            if let Some((x, y)) = local {
                let fs = ui.font_system();
                let offset = layout.offset_at(fs, &text.spans, &base, x, y);
                let now = ui.elapsed();
                let near = f.last_press.is_some_and(|(then, px, py)| {
                    now.saturating_sub(then) <= DOUBLE_CLICK_TIME
                        && (x - px).abs() <= DOUBLE_CLICK_DISTANCE
                        && (y - py).abs() <= DOUBLE_CLICK_DISTANCE
                });
                f.clicks = if near {
                    f.clicks.saturating_add(1).min(3)
                } else {
                    1
                };
                f.last_press = Some((now, x, y));
                match f.clicks {
                    2 => {
                        let word = word_range(&layout.plain, offset);
                        f.anchor = word.start;
                        f.caret = word.end;
                        f.dragging = false;
                    }
                    n if n >= 3 => {
                        let line = layout.line_for_offset(offset);
                        if let Some(line) = layout.lines.get(line) {
                            f.anchor = line.start;
                            f.caret = line.end;
                        }
                        f.dragging = false;
                    }
                    _ => {
                        f.caret = offset;
                        f.anchor = offset;
                        f.dragging = true;
                    }
                }
                f.preferred_x = None;
                f.pending_style = None;
            }
        }
        ui.focus(&response);
        outcome.close_link = true;
        ui.request_repaint();
    }

    if !press_now {
        if let Some(f) = focus.as_mut() {
            if f.block == target.block && f.part == target.part && f.dragging && ui.input().down {
                if let Some((x, y)) = local {
                    let fs = ui.font_system();
                    let at = layout.offset_at(
                        fs,
                        &text.spans,
                        &base,
                        x.clamp(0.0, rect.w),
                        y.clamp(0.0, rect.h),
                    );
                    if f.caret != at {
                        f.caret = at;
                        f.preferred_x = None;
                        ui.request_repaint();
                    }
                }
            }
        }
    }
    if ui.input().released {
        if let Some(f) = focus.as_mut() {
            f.dragging = false;
        }
    }

    // Input is handled after the paint, so the next frame shows the edit.
    let typed = ui
        .ime_on(&response)
        .map(|ime| ime.text().to_string())
        .unwrap_or_default();
    let focused_here = response.focused();
    if focus
        .as_ref()
        .is_some_and(|f| f.block == target.block && f.part == target.part)
    {
        let Some(f) = focus.as_mut() else {
            return outcome;
        };
        let mut text_changed = false;
        let mut caret_moved = false;
        let keys = if focused_here {
            ui.input().keys.clone()
        } else {
            Vec::new()
        };
        let shift = ui.input().shift;
        let command = ui.input().command;
        if focused_here && !typed.is_empty() {
            let len = text.plain_len();
            f.clamp(len);
            let range = f.selection().unwrap_or(f.caret..f.caret);
            let style = f.pending_style.clone().unwrap_or_else(|| {
                if range.start < range.end {
                    text.char_style(range.start)
                        .cloned()
                        .unwrap_or_else(|| text.style_before(range.start))
                } else {
                    text.style_before(f.caret)
                }
            });
            let mut insert = typed;
            if matches!(kind, CanvasKind::CodeBlock) {
                insert = insert.replace("\r\n", "\n").replace('\r', "\n");
            } else {
                insert = insert.replace("\r\n", " ").replace(['\r', '\n'], " ");
            }
            if !insert.is_empty() {
                history.record(source, ChangeKind::Typing);
                replace_range(text, range.clone(), &insert, style);
                f.caret = range.start + insert.len();
                f.anchor = f.caret;
                f.preferred_x = None;
                text_changed = true;
            }
        }
        if focused_here {
            // Editing shortcuts CPUI turns into their own keys.
            for key in &keys {
                match key {
                    Key::SelectAll => {
                        f.anchor = 0;
                        f.caret = text.plain_len();
                        f.pending_style = None;
                        f.preferred_x = None;
                        caret_moved = true;
                    }
                    Key::Copy | Key::Cut => {
                        if let Some(range) = f.selection() {
                            if range.start < range.end {
                                let selected = text_range(text, range.clone());
                                ui.copy_text(selected);
                                if *key == Key::Cut {
                                    history.record(source, ChangeKind::Other);
                                    replace_range(text, range.clone(), "", SpanStyle::default());
                                    f.caret = range.start;
                                    f.anchor = range.start;
                                    f.preferred_x = None;
                                    text_changed = true;
                                }
                            }
                        }
                    }
                    Key::Undo => {
                        outcome.action = Some(DocAction::Undo);
                    }
                    Key::Redo => {
                        outcome.action = Some(DocAction::Redo);
                    }
                    _ => {}
                }
            }
            if outcome.action.is_none() {
                let current_plain: Cow<'_, str> = if text_changed {
                    Cow::Owned(text.plain())
                } else {
                    Cow::Borrowed(&layout.plain)
                };
                let caret_before = f.caret;
                let anchor_before = f.anchor;
                'keys: for key in keys {
                    let len = text.plain_len();
                    f.clamp(len);
                    match key {
                        Key::Backspace => {
                            if let Some(range) = f.selection() {
                                if range.start < range.end {
                                    history.record(source, ChangeKind::Typing);
                                    replace_range(text, range.clone(), "", SpanStyle::default());
                                    f.caret = range.start;
                                    f.anchor = range.start;
                                    f.preferred_x = None;
                                    text_changed = true;
                                }
                            } else if f.caret > 0 {
                                let from = prev_boundary(&current_plain, f.caret);
                                history.record(source, ChangeKind::Typing);
                                replace_range(text, from..f.caret, "", SpanStyle::default());
                                f.caret = from;
                                f.anchor = from;
                                f.preferred_x = None;
                                text_changed = true;
                            } else {
                                match kind {
                                    CanvasKind::Paragraph => {
                                        outcome.action = Some(DocAction::MergeBack {
                                            block: target.block,
                                        });
                                        break 'keys;
                                    }
                                    CanvasKind::Heading | CanvasKind::Quote => {
                                        history.record(source, ChangeKind::Other);
                                        let moved = std::mem::take(text);
                                        outcome.action = Some(DocAction::Replace {
                                            block: target.block,
                                            kind: BlockKind::Paragraph(moved),
                                            part: EditPart::Main,
                                            caret: 0,
                                        });
                                        break 'keys;
                                    }
                                    CanvasKind::ListItem { depth, marker } => {
                                        history.record(source, ChangeKind::Other);
                                        let moved = std::mem::take(text);
                                        let next_kind = if depth > 0 {
                                            BlockKind::ListItem {
                                                depth: depth - 1,
                                                marker,
                                                text: moved,
                                            }
                                        } else {
                                            BlockKind::Paragraph(moved)
                                        };
                                        outcome.action = Some(DocAction::Replace {
                                            block: target.block,
                                            kind: next_kind,
                                            part: EditPart::Main,
                                            caret: 0,
                                        });
                                        break 'keys;
                                    }
                                    CanvasKind::CodeBlock | CanvasKind::TableCell { .. } => {}
                                }
                            }
                        }
                        Key::Delete => {
                            if let Some(range) = f.selection() {
                                if range.start < range.end {
                                    history.record(source, ChangeKind::Typing);
                                    replace_range(text, range.clone(), "", SpanStyle::default());
                                    f.caret = range.start;
                                    f.anchor = range.start;
                                    f.preferred_x = None;
                                    text_changed = true;
                                }
                            } else if f.caret < text.plain_len() {
                                let to = next_boundary(&current_plain, f.caret);
                                history.record(source, ChangeKind::Typing);
                                replace_range(text, f.caret..to, "", SpanStyle::default());
                                f.preferred_x = None;
                                text_changed = true;
                            }
                        }
                        Key::Enter => match kind {
                            CanvasKind::CodeBlock => {
                                let range = f.selection().unwrap_or(f.caret..f.caret);
                                let style = text.style_before(range.start);
                                history.record(source, ChangeKind::Other);
                                replace_range(text, range.clone(), "\n", style);
                                f.caret = range.start + 1;
                                f.anchor = f.caret;
                                f.preferred_x = None;
                                text_changed = true;
                            }
                            CanvasKind::TableCell { row, col } => {
                                outcome.action = Some(DocAction::TableEnter {
                                    block: target.block,
                                    row,
                                    col,
                                });
                                break 'keys;
                            }
                            _ => {
                                let offset = delete_selection_for_split(
                                    text,
                                    f,
                                    history,
                                    source,
                                    &mut text_changed,
                                );
                                let marker_info = match kind {
                                    CanvasKind::ListItem { depth, marker } => Some((depth, marker)),
                                    _ => None,
                                };
                                if let Some((depth, marker)) = marker_info {
                                    if text.is_empty() {
                                        history.record(source, ChangeKind::Other);
                                        let moved = std::mem::take(text);
                                        outcome.action = Some(DocAction::Replace {
                                            block: target.block,
                                            kind: BlockKind::Paragraph(moved),
                                            part: EditPart::Main,
                                            caret: 0,
                                        });
                                        break 'keys;
                                    }
                                    history.record(source, ChangeKind::Other);
                                    let (before, after) = split_text_block(text, offset);
                                    *text = before;
                                    let next_marker = match marker {
                                        ListMarker::Bullet => ListMarker::Bullet,
                                        ListMarker::Ordered(number) => {
                                            ListMarker::Ordered(number.saturating_add(1))
                                        }
                                        ListMarker::Task(_) => ListMarker::Task(false),
                                    };
                                    outcome.action = Some(DocAction::Split {
                                        block: target.block,
                                        after: BlockKind::ListItem {
                                            depth,
                                            marker: next_marker,
                                            text: after,
                                        },
                                    });
                                    text_changed = true;
                                    break 'keys;
                                }
                                if matches!(kind, CanvasKind::Heading) && text.is_empty() {
                                    history.record(source, ChangeKind::Other);
                                    let moved = std::mem::take(text);
                                    outcome.action = Some(DocAction::Replace {
                                        block: target.block,
                                        kind: BlockKind::Paragraph(moved),
                                        part: EditPart::Main,
                                        caret: 0,
                                    });
                                    break 'keys;
                                }
                                history.record(source, ChangeKind::Other);
                                let (before, after) = split_text_block(text, offset);
                                *text = before;
                                let after_kind = match kind {
                                    CanvasKind::Heading | CanvasKind::Paragraph => {
                                        BlockKind::Paragraph(after)
                                    }
                                    CanvasKind::Quote => BlockKind::Quote(after),
                                    _ => BlockKind::Paragraph(after),
                                };
                                outcome.action = Some(DocAction::Split {
                                    block: target.block,
                                    after: after_kind,
                                });
                                text_changed = true;
                                break 'keys;
                            }
                        },
                        Key::Tab => match kind {
                            CanvasKind::ListItem { depth, marker } => {
                                let next_depth = if shift {
                                    depth.saturating_sub(1)
                                } else {
                                    depth.saturating_add(1)
                                };
                                if next_depth != depth {
                                    history.record(source, ChangeKind::Other);
                                    let moved = std::mem::take(text);
                                    outcome.action = Some(DocAction::Replace {
                                        block: target.block,
                                        kind: BlockKind::ListItem {
                                            depth: next_depth,
                                            marker,
                                            text: moved,
                                        },
                                        part: EditPart::Main,
                                        caret: f.caret,
                                    });
                                    break 'keys;
                                }
                            }
                            CanvasKind::TableCell { row, col } => {
                                outcome.action = Some(DocAction::TableNext {
                                    block: target.block,
                                    row,
                                    col,
                                    backwards: shift,
                                });
                                break 'keys;
                            }
                            CanvasKind::CodeBlock => {
                                let range = f.selection().unwrap_or(f.caret..f.caret);
                                let style = text.style_before(range.start);
                                history.record(source, ChangeKind::Other);
                                replace_range(text, range.clone(), "    ", style);
                                f.caret = range.start + 4;
                                f.anchor = f.caret;
                                f.preferred_x = None;
                                text_changed = true;
                            }
                            _ => {}
                        },
                        Key::Left | Key::Right => {
                            let left = key == Key::Left;
                            if let Some(range) = f.selection() {
                                if !shift {
                                    f.caret = if left { range.start } else { range.end };
                                    f.anchor = f.caret;
                                    f.pending_style = None;
                                } else {
                                    let plain = text.plain();
                                    f.caret = if left {
                                        prev_boundary(&plain, f.caret)
                                    } else {
                                        next_boundary(&plain, f.caret)
                                    };
                                }
                            } else if left {
                                if f.caret == 0 {
                                    outcome.action = Some(DocAction::MoveRelative {
                                        block: target.block,
                                        part: target.part,
                                        forward: false,
                                    });
                                    break 'keys;
                                }
                                let plain = text.plain();
                                let at = prev_boundary(&plain, f.caret);
                                f.caret = at;
                                if !shift {
                                    f.anchor = at;
                                    f.pending_style = None;
                                }
                            } else {
                                if f.caret >= text.plain_len() {
                                    outcome.action = Some(DocAction::MoveRelative {
                                        block: target.block,
                                        part: target.part,
                                        forward: true,
                                    });
                                    break 'keys;
                                }
                                let plain = text.plain();
                                let at = next_boundary(&plain, f.caret);
                                f.caret = at;
                                if !shift {
                                    f.anchor = at;
                                    f.pending_style = None;
                                }
                            }
                            f.preferred_x = None;
                            caret_moved = true;
                        }
                        Key::Up | Key::Down => {
                            let up = key == Key::Up;
                            let (line, caret_x) = {
                                let fs = ui.font_system();
                                layout.caret_pos(fs, text, &base, f.caret)
                            };
                            let preferred = f.preferred_x.unwrap_or(caret_x);
                            f.preferred_x = Some(preferred);
                            let target_line = if up {
                                line.checked_sub(1)
                            } else {
                                (line + 1 < layout.lines.len()).then_some(line + 1)
                            };
                            let Some(target_line) = target_line else {
                                outcome.action = Some(DocAction::MoveRelative {
                                    block: target.block,
                                    part: target.part,
                                    forward: !up,
                                });
                                break 'keys;
                            };
                            let at = {
                                let fs = ui.font_system();
                                layout.offset_on_line(
                                    fs,
                                    &text.spans,
                                    &base,
                                    target_line,
                                    preferred,
                                )
                            };
                            f.caret = at;
                            if !shift {
                                f.anchor = at;
                                f.pending_style = None;
                            }
                            caret_moved = true;
                        }
                        Key::Home | Key::End => {
                            let home = key == Key::Home;
                            let len = text.plain_len();
                            let at = if command {
                                if home {
                                    0
                                } else {
                                    len
                                }
                            } else {
                                let line = layout.line_for_offset(f.caret);
                                layout
                                    .lines
                                    .get(line)
                                    .map(|line| if home { line.start } else { line.end })
                                    .unwrap_or(if home { 0 } else { len })
                            };
                            f.caret = at;
                            if !shift {
                                f.anchor = at;
                                f.pending_style = None;
                            }
                            f.preferred_x = None;
                            caret_moved = true;
                        }
                        _ => {}
                    }
                    if outcome.action.is_some() {
                        break 'keys;
                    }
                }
                if f.caret != caret_before || f.anchor != anchor_before {
                    caret_moved = true;
                }
            }
        }
        if text_changed {
            let len = text.plain_len();
            f.clamp(len);
            outcome.changed = true;
            ui.request_repaint();
        }
        if caret_moved {
            ui.request_repaint();
        }
    }
    outcome
}

fn delete_selection_for_split(
    text: &mut TextBlock,
    focus: &mut Focus,
    history: &mut History,
    source: &str,
    changed: &mut bool,
) -> usize {
    if let Some(range) = focus.selection() {
        if range.start < range.end {
            history.record(source, ChangeKind::Other);
            replace_range(text, range.clone(), "", SpanStyle::default());
            focus.caret = range.start;
            focus.anchor = range.start;
            *changed = true;
            return range.start;
        }
    }
    focus.caret.min(text.plain_len())
}

// ---------------------------------------------------------------------------
// Text block editing primitives
// ---------------------------------------------------------------------------

fn split_text_block(text: &TextBlock, offset: usize) -> (TextBlock, TextBlock) {
    let mut before = TextBlock::default();
    let mut after = TextBlock::default();
    let mut at = 0usize;
    for span in &text.spans {
        let end = at + span.text.len();
        if end <= offset {
            before.push_span(&span.text, span.style.clone());
        } else if at >= offset {
            after.push_span(&span.text, span.style.clone());
        } else if let Some((head, tail)) = span.text.split_at_checked(offset - at) {
            before.push_span(head, span.style.clone());
            after.push_span(tail, span.style.clone());
        } else {
            before.push_span(&span.text, span.style.clone());
        }
        at = end;
    }
    (before, after)
}

fn replace_range(text: &mut TextBlock, range: Range<usize>, replacement: &str, style: SpanStyle) {
    let (before, _) = split_text_block(text, range.start);
    let (_, after) = split_text_block(text, range.end);
    let mut out = before;
    out.push_span(replacement, style);
    for span in after.spans {
        out.push_span(&span.text, span.style);
    }
    out.normalize();
    *text = out;
}

fn text_range(text: &TextBlock, range: Range<usize>) -> String {
    let mut out = String::new();
    let mut at = 0usize;
    for span in &text.spans {
        let end = at + span.text.len();
        if end > range.start && at < range.end {
            let a = range.start.saturating_sub(at);
            let b = (range.end - at).min(span.text.len());
            if let Some(slice) = span.text.get(a..b) {
                out.push_str(slice);
            }
        }
        at = end;
    }
    out
}

fn all_marked(text: &TextBlock, range: Range<usize>, test: impl Fn(&SpanStyle) -> bool) -> bool {
    let mut at = 0usize;
    let mut any = false;
    for span in &text.spans {
        let end = at + span.text.len();
        if end > range.start && at < range.end && end > at {
            any = true;
            if !test(&span.style) {
                return false;
            }
        }
        at = end;
    }
    any
}

fn map_range_styles(text: &mut TextBlock, range: Range<usize>, f: impl Fn(&mut SpanStyle)) {
    let (before, rest) = split_text_block(text, range.start);
    let (inside, after) = split_text_block(&rest, range.end.saturating_sub(range.start));
    let mut out = before;
    for mut span in inside.spans {
        f(&mut span.style);
        out.push_span(&span.text, span.style);
    }
    for span in after.spans {
        out.push_span(&span.text, span.style);
    }
    out.normalize();
    *text = out;
}

fn prev_boundary(text: &str, at: usize) -> usize {
    let mut at = at.min(text.len());
    while at > 0 && !text.is_char_boundary(at) {
        at -= 1;
    }
    text[..at]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0)
}

fn next_boundary(text: &str, at: usize) -> usize {
    let at = at.min(text.len());
    if !text.is_char_boundary(at) {
        return at;
    }
    text[at..]
        .chars()
        .next()
        .map(|ch| at + ch.len_utf8())
        .unwrap_or(text.len())
}

fn word_range(text: &str, at: usize) -> Range<usize> {
    let at = at.min(text.len());
    let at = if at == text.len() {
        prev_boundary(text, at)
    } else {
        at
    };
    let Some(ch) = text[at..].chars().next() else {
        return at..at;
    };
    let class = char_class(ch);
    let mut start = at;
    while start > 0 {
        let prev = prev_boundary(text, start);
        let Some(before) = text[prev..].chars().next() else {
            break;
        };
        if char_class(before) != class || before == '\n' {
            break;
        }
        start = prev;
    }
    let mut end = at + ch.len_utf8();
    while end < text.len() {
        let Some(after) = text[end..].chars().next() else {
            break;
        };
        if char_class(after) != class || after == '\n' {
            break;
        }
        end += after.len_utf8();
    }
    start..end
}

fn char_class(ch: char) -> u8 {
    if ch.is_alphanumeric() || ch == '_' {
        1
    } else if ch.is_whitespace() {
        2
    } else {
        3
    }
}

// ---------------------------------------------------------------------------
// Toolbar
// ---------------------------------------------------------------------------

#[derive(Default)]
struct ActiveFormat {
    heading: u8,
    bold: bool,
    italic: bool,
    strike: bool,
    code: bool,
    link: bool,
    bullet_list: bool,
    ordered_list: bool,
    task_list: bool,
    quote: bool,
    code_block: bool,
    in_table: bool,
    table_cell: Option<(usize, usize)>,
    has_focus: bool,
}

#[derive(Clone, Copy)]
enum ToolbarAction {
    Heading(u8),
    Bold,
    Italic,
    Strike,
    Code,
    Link,
    BulletList,
    OrderedList,
    TaskList,
    Quote,
    CodeBlock,
    InsertTable,
    Table(TableOp),
    Undo,
    Redo,
}

#[derive(Clone, Copy)]
enum TableOp {
    DeleteTable,
    RowAbove,
    RowBelow,
    DeleteRow,
    ColumnLeft,
    ColumnRight,
    DeleteColumn,
}

fn active_format(state: &DocsEditorState) -> ActiveFormat {
    let Some(focus) = state.focus.as_ref() else {
        return ActiveFormat::default();
    };
    let Some(block) = state.doc.block(focus.block) else {
        return ActiveFormat::default();
    };
    let mut active = ActiveFormat {
        has_focus: true,
        ..ActiveFormat::default()
    };
    match &block.kind {
        BlockKind::Paragraph(text) => inline_active(&mut active, text, focus),
        BlockKind::Heading { level, text } => {
            active.heading = *level;
            inline_active(&mut active, text, focus);
        }
        BlockKind::Quote(text) => {
            active.quote = true;
            inline_active(&mut active, text, focus);
        }
        BlockKind::ListItem { marker, text, .. } => {
            match marker {
                ListMarker::Bullet => active.bullet_list = true,
                ListMarker::Ordered(_) => active.ordered_list = true,
                ListMarker::Task(_) => active.task_list = true,
            }
            inline_active(&mut active, text, focus);
        }
        BlockKind::Code { .. } => active.code_block = true,
        BlockKind::Table(table) => {
            active.in_table = true;
            if let EditPart::Cell { row, col } = focus.part {
                active.table_cell = Some((row, col));
                if let Some(cell) = table.cell(row, col) {
                    inline_active(&mut active, cell, focus);
                }
            }
        }
        BlockKind::Rule | BlockKind::Raw(_) => {}
    }
    active
}

fn inline_active(active: &mut ActiveFormat, text: &TextBlock, focus: &Focus) {
    if let Some(style) = &focus.pending_style {
        active.bold = style.bold;
        active.italic = style.italic;
        active.strike = style.strike;
        active.code = style.code;
        active.link = style.link.is_some();
        return;
    }
    if let Some(range) = focus.selection() {
        if range.start < range.end {
            active.bold = all_marked(text, range.clone(), |style| style.bold);
            active.italic = all_marked(text, range.clone(), |style| style.italic);
            active.strike = all_marked(text, range.clone(), |style| style.strike);
            active.code = all_marked(text, range.clone(), |style| style.code);
            active.link = all_marked(text, range, |style| style.link.is_some());
            return;
        }
    }
    let style = if focus.caret > 0 {
        text.style_before(focus.caret)
    } else {
        text.char_style(focus.caret).cloned().unwrap_or_default()
    };
    active.bold = style.bold;
    active.italic = style.italic;
    active.strike = style.strike;
    active.code = style.code;
    active.link = style.link.is_some();
}

fn toolbar(ui: &mut Ui<'_>, state: &DocsEditorState) -> Option<ToolbarAction> {
    let t = ui.theme();
    let active = active_format(state);
    let mut action = None;
    struct Item {
        icon: IconName,
        tooltip: &'static str,
        active: bool,
        disabled: bool,
        action: ToolbarAction,
    }
    let items = vec![
        Item {
            icon: IconName::Bold,
            tooltip: tr("Bold"),
            active: active.bold,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Bold,
        },
        Item {
            icon: IconName::Italic,
            tooltip: tr("Italic"),
            active: active.italic,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Italic,
        },
        Item {
            icon: IconName::Strikethrough,
            tooltip: tr("Strikethrough"),
            active: active.strike,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Strike,
        },
        Item {
            icon: IconName::Link,
            tooltip: tr("Link"),
            active: active.link,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Link,
        },
        Item {
            icon: IconName::List,
            tooltip: tr("Bullet list"),
            active: active.bullet_list,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::BulletList,
        },
        Item {
            icon: IconName::ListOrdered,
            tooltip: tr("Numbered list"),
            active: active.ordered_list,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::OrderedList,
        },
        Item {
            icon: IconName::ClipboardCheck,
            tooltip: tr("Task list"),
            active: active.task_list,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::TaskList,
        },
        Item {
            icon: IconName::Table,
            tooltip: tr("Table"),
            active: active.in_table,
            disabled: !active.has_focus || active.in_table || active.code_block,
            action: ToolbarAction::InsertTable,
        },
        Item {
            icon: IconName::Code,
            tooltip: tr("Inline code"),
            active: active.code,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Code,
        },
        Item {
            icon: IconName::Braces,
            tooltip: tr("Code block"),
            active: active.code_block,
            disabled: !active.has_focus,
            action: ToolbarAction::CodeBlock,
        },
        Item {
            icon: IconName::Quote,
            tooltip: tr("Quote"),
            active: active.quote,
            disabled: !active.has_focus || active.code_block,
            action: ToolbarAction::Quote,
        },
        Item {
            icon: IconName::Undo,
            tooltip: tr("Undo"),
            active: false,
            disabled: state.history.undo.is_empty(),
            action: ToolbarAction::Undo,
        },
        Item {
            icon: IconName::Redo,
            tooltip: tr("Redo"),
            active: false,
            disabled: state.history.redo.is_empty(),
            action: ToolbarAction::Redo,
        },
    ];
    let available = ui.available_width();
    let heading_label = match active.heading {
        0 => tr("Normal"),
        1 => tr("Heading 1"),
        2 => tr("Heading 2"),
        3 => tr("Heading 3"),
        4 => tr("Heading 4"),
        5 => tr("Heading 5"),
        _ => tr("Heading 6"),
    };
    // Measure the labels instead of assuming a per-character width, so CJK
    // translations and the platform's font faces do not push the toolbar
    // past the available width.
    let small_font = Font::ui(t.font_size_sm);
    let heading_w = ui.font_system().measure(small_font, heading_label).ceil() + 34.0;
    let table_w = if active.in_table {
        ui.font_system().measure(small_font, tr("Table")).ceil() + 52.0
    } else {
        0.0
    };
    let item_w = 26.0;
    // Keep one slot for the overflow button when not every action fits.
    let fits = ((available - heading_w - table_w - 10.0) / item_w)
        .floor()
        .max(0.0) as usize;
    let (inline_count, overflow) = if fits >= items.len() {
        (items.len(), false)
    } else {
        (fits.saturating_sub(1), true)
    };
    ui.row()
        .w_fill()
        .items_center()
        .gap(2)
        .pt(4)
        .pb(6)
        .children(|ui| {
            let (_, trigger) = ui
                .row()
                .h(26)
                .px(8)
                .gap(4)
                .items_center()
                .rounded(t.radius_sm)
                .border(1, t.border)
                .children_with_response(|ui| {
                    ui.text(heading_label).text_sm();
                    ui.icon(IconName::ChevronDown)
                        .size(12)
                        .text_color(t.muted_foreground);
                });
            ui.dropdown_menu(&trigger).children(|ui| {
                for level in 0..=6u8 {
                    let label = match level {
                        0 => tr("Normal"),
                        1 => tr("Heading 1"),
                        2 => tr("Heading 2"),
                        3 => tr("Heading 3"),
                        4 => tr("Heading 4"),
                        5 => tr("Heading 5"),
                        _ => tr("Heading 6"),
                    };
                    if ui
                        .menu_item(label)
                        .when(active.heading == level, |item| item.icon(IconName::Check))
                        .clicked()
                    {
                        action = Some(ToolbarAction::Heading(level));
                    }
                }
            });
            if active.in_table {
                let (_, table_trigger) = ui
                    .row()
                    .h(26)
                    .px(8)
                    .gap(4)
                    .items_center()
                    .rounded(t.radius_sm)
                    .border(1, t.border)
                    .children_with_response(|ui| {
                        ui.icon(IconName::Table).size(14);
                        ui.text(tr("Table")).text_sm();
                        ui.icon(IconName::ChevronDown)
                            .size(12)
                            .text_color(t.muted_foreground);
                    });
                ui.dropdown_menu(&table_trigger).children(|ui| {
                    if ui.menu_item(tr("Delete table")).clicked() {
                        action = Some(ToolbarAction::Table(TableOp::DeleteTable));
                    }
                    ui.menu_separator();
                    ui.menu_label(tr("Rows"));
                    if ui.menu_item(tr("Add row above")).clicked() {
                        action = Some(ToolbarAction::Table(TableOp::RowAbove));
                    }
                    if ui.menu_item(tr("Add row below")).clicked() {
                        action = Some(ToolbarAction::Table(TableOp::RowBelow));
                    }
                    let can_delete_row = active.table_cell.is_some_and(|(row, _)| row > 0);
                    if ui
                        .menu_item(tr("Delete row"))
                        .disabled(!can_delete_row)
                        .clicked()
                    {
                        action = Some(ToolbarAction::Table(TableOp::DeleteRow));
                    }
                    ui.menu_label(tr("Columns"));
                    if ui.menu_item(tr("Add column left")).clicked() {
                        action = Some(ToolbarAction::Table(TableOp::ColumnLeft));
                    }
                    if ui.menu_item(tr("Add column right")).clicked() {
                        action = Some(ToolbarAction::Table(TableOp::ColumnRight));
                    }
                    let can_delete_col = state
                        .focus
                        .as_ref()
                        .and_then(|focus| state.doc.block(focus.block))
                        .and_then(|block| match &block.kind {
                            BlockKind::Table(table) => Some(table.columns() > 1),
                            _ => None,
                        })
                        .unwrap_or(false);
                    if ui
                        .menu_item(tr("Delete column"))
                        .disabled(!can_delete_col)
                        .clicked()
                    {
                        action = Some(ToolbarAction::Table(TableOp::DeleteColumn));
                    }
                });
            }
            for item in items.iter().take(inline_count) {
                let button = ui
                    .button("")
                    .small()
                    .icon(item.icon)
                    .icon_only()
                    .aria_label(item.tooltip)
                    .tooltip(item.tooltip)
                    .when(item.active, |button| button.outline())
                    .when(!item.active, |button| button.ghost())
                    .disabled(item.disabled);
                if button.clicked() {
                    action = Some(item.action);
                }
            }
            if overflow {
                let trigger = ui
                    .button("")
                    .small()
                    .icon(IconName::More)
                    .icon_only()
                    .ghost()
                    .aria_label(tr("More formatting options"))
                    .tooltip(tr("More formatting options"));
                let response = trigger.response();
                ui.dropdown_menu(&response).children(|ui| {
                    for item in items.iter().skip(inline_count) {
                        if ui
                            .menu_item(item.tooltip)
                            .icon(item.icon)
                            .when(item.active, |item| item.icon(IconName::Check))
                            .disabled(item.disabled)
                            .clicked()
                        {
                            action = Some(item.action);
                        }
                    }
                });
            }
        });
    action
}

fn focus_text_mut(state: &mut DocsEditorState) -> Option<&mut TextBlock> {
    let (block, part) = {
        let focus = state.focus.as_ref()?;
        (focus.block, focus.part)
    };
    let block = state.doc.block_mut(block)?;
    match (&mut block.kind, part) {
        (
            BlockKind::Paragraph(text) | BlockKind::Heading { text, .. } | BlockKind::Quote(text),
            EditPart::Main,
        ) => Some(text),
        (BlockKind::ListItem { text, .. }, EditPart::Main) => Some(text),
        (BlockKind::Table(table), EditPart::Cell { row, col }) => table.cell_mut(row, col),
        _ => None,
    }
}

fn apply_toolbar(
    state: &mut DocsEditorState,
    action: ToolbarAction,
    _markdown: &mut String,
) -> bool {
    match action {
        ToolbarAction::Undo | ToolbarAction::Redo => return false,
        _ => {}
    }
    if !matches!(action, ToolbarAction::Link) {
        state.link = None;
    }
    let Some(focus) = state.focus.as_ref() else {
        return false;
    };
    let block_id = focus.block;
    let part = focus.part;
    match action {
        ToolbarAction::Heading(level) => {
            if part != EditPart::Main {
                return false;
            }
            if !matches!(
                state.doc.block(block_id).map(|block| &block.kind),
                Some(
                    BlockKind::Paragraph(_)
                        | BlockKind::Heading { .. }
                        | BlockKind::Quote(_)
                        | BlockKind::ListItem { .. }
                )
            ) {
                return false;
            }
            state.history.record(&state.source, ChangeKind::Other);
            let Some(block) = state.doc.block_mut(block_id) else {
                return false;
            };
            let moved = match &mut block.kind {
                BlockKind::Paragraph(text)
                | BlockKind::Heading { text, .. }
                | BlockKind::Quote(text)
                | BlockKind::ListItem { text, .. } => std::mem::take(text),
                _ => return false,
            };
            block.kind = if level == 0 {
                BlockKind::Paragraph(moved)
            } else {
                BlockKind::Heading { level, text: moved }
            };
            if let Some(focus) = state.focus.as_mut() {
                focus.pending_style = None;
            }
            clamp_focus_state(state);
            state.needs_focus = true;
            true
        }
        ToolbarAction::Bold
        | ToolbarAction::Italic
        | ToolbarAction::Strike
        | ToolbarAction::Code => {
            let flag = match action {
                ToolbarAction::Bold => 0,
                ToolbarAction::Italic => 1,
                ToolbarAction::Strike => 2,
                _ => 3,
            };
            let selection = state
                .focus
                .as_ref()
                .and_then(Focus::selection)
                .filter(|range| range.start < range.end);
            if let Some(range) = selection {
                let is_all = {
                    let Some(text) = focus_text_mut(state) else {
                        return false;
                    };
                    all_marked(text, range.clone(), |style| match flag {
                        0 => style.bold,
                        1 => style.italic,
                        2 => style.strike,
                        _ => style.code,
                    })
                };
                state.history.record(&state.source, ChangeKind::Other);
                let Some(text) = focus_text_mut(state) else {
                    return false;
                };
                map_range_styles(text, range, |style| match flag {
                    0 => style.bold = !is_all,
                    1 => style.italic = !is_all,
                    2 => style.strike = !is_all,
                    _ => style.code = !is_all,
                });
                if let Some(focus) = state.focus.as_mut() {
                    focus.pending_style = None;
                }
                state.needs_focus = true;
                return true;
            }
            // No selection: toggle the style the next typed characters get.
            let (caret, pending) = {
                let Some(focus) = state.focus.as_ref() else {
                    return false;
                };
                (focus.caret, focus.pending_style.clone())
            };
            let current = {
                let Some(text) = focus_text_mut(state) else {
                    return false;
                };
                pending.unwrap_or_else(|| {
                    if caret > 0 {
                        text.style_before(caret)
                    } else {
                        text.char_style(caret).cloned().unwrap_or_default()
                    }
                })
            };
            let mut next = current;
            match flag {
                0 => next.bold = !next.bold,
                1 => next.italic = !next.italic,
                2 => next.strike = !next.strike,
                _ => next.code = !next.code,
            }
            if let Some(focus) = state.focus.as_mut() {
                focus.pending_style = Some(next);
            }
            state.needs_focus = true;
            false
        }
        ToolbarAction::Link => {
            open_link_popover(state);
            false
        }
        ToolbarAction::BulletList
        | ToolbarAction::OrderedList
        | ToolbarAction::TaskList
        | ToolbarAction::Quote
        | ToolbarAction::CodeBlock => toggle_block_format(state, action),
        ToolbarAction::InsertTable => {
            if state.active_in_table_or_code() {
                return false;
            }
            state.history.record(&state.source, ChangeKind::Other);
            let kind = BlockKind::Table(default_table());
            let focus_id = state.focus.as_ref().map(|focus| focus.block);
            let inserted = if let Some(id) = focus_id {
                if let Some(index) = state.doc.index_of(id) {
                    let is_empty_paragraph = matches!(
                        &state.doc.blocks[index].kind,
                        BlockKind::Paragraph(text) if text.is_empty()
                    );
                    if is_empty_paragraph {
                        state.doc.blocks[index].kind = kind;
                        id
                    } else {
                        let new_id = state.doc.new_id();
                        state
                            .doc
                            .blocks
                            .insert(index + 1, Block { id: new_id, kind });
                        new_id
                    }
                } else {
                    let id = state.doc.push(kind);
                    id
                }
            } else {
                state.doc.push(kind)
            };
            state.focus = Some(Focus::new(inserted, EditPart::Cell { row: 0, col: 0 }, 0));
            state.needs_focus = true;
            state.link = None;
            true
        }
        ToolbarAction::Table(op) => apply_table_op(state, op),
        ToolbarAction::Undo | ToolbarAction::Redo => false,
    }
}

fn target_len(doc: &MarkdownDoc, block: u64, part: EditPart) -> usize {
    let Some(block) = doc.block(block) else {
        return 0;
    };
    match (&block.kind, part) {
        (
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Quote(text)
            | BlockKind::ListItem { text, .. },
            EditPart::Main,
        ) => text.plain_len(),
        (BlockKind::Code { code, .. }, EditPart::Main) => code.plain_len(),
        (BlockKind::Table(table), EditPart::Cell { row, col }) => {
            table.cell(row, col).map(TextBlock::plain_len).unwrap_or(0)
        }
        _ => 0,
    }
}

fn clamp_focus_state(state: &mut DocsEditorState) {
    let Some((block, part)) = state.focus.as_ref().map(|focus| (focus.block, focus.part)) else {
        return;
    };
    let len = target_len(&state.doc, block, part);
    if let Some(focus) = state.focus.as_mut() {
        focus.caret = focus.caret.min(len);
        focus.anchor = focus.anchor.min(len);
    }
}

impl DocsEditorState {
    fn active_in_table_or_code(&self) -> bool {
        let Some(focus) = self.focus.as_ref() else {
            return false;
        };
        let Some(block) = self.doc.block(focus.block) else {
            return false;
        };
        matches!(block.kind, BlockKind::Table(_) | BlockKind::Code { .. })
    }
}

fn default_table() -> Table {
    let header = (0..3).map(|_| TextBlock::default()).collect();
    let rows = (0..2)
        .map(|_| (0..3).map(|_| TextBlock::default()).collect())
        .collect();
    Table {
        header,
        rows,
        align: vec![ColumnAlign::None; 3],
    }
}

fn toggle_block_format(state: &mut DocsEditorState, action: ToolbarAction) -> bool {
    let Some(focus) = state.focus.as_ref() else {
        return false;
    };
    let block_id = focus.block;
    if focus.part != EditPart::Main {
        return false;
    }
    let Some(block) = state.doc.block(block_id) else {
        return false;
    };
    let next = match action {
        ToolbarAction::BulletList => toggle_list_kind(&block.kind, Some(ListMarker::Bullet)),
        ToolbarAction::OrderedList => toggle_list_kind(&block.kind, Some(ListMarker::Ordered(1))),
        ToolbarAction::TaskList => toggle_list_kind(&block.kind, Some(ListMarker::Task(false))),
        ToolbarAction::Quote => match &block.kind {
            BlockKind::Quote(_) => Some(ListTransform::MoveToParagraph),
            BlockKind::Paragraph(_) | BlockKind::Heading { .. } | BlockKind::ListItem { .. } => {
                Some(ListTransform::MoveToQuote)
            }
            _ => None,
        },
        ToolbarAction::CodeBlock => match &block.kind {
            BlockKind::Code { .. } => Some(ListTransform::MoveToParagraph),
            BlockKind::Paragraph(_)
            | BlockKind::Heading { .. }
            | BlockKind::Quote(_)
            | BlockKind::ListItem { .. } => Some(ListTransform::MoveToCode),
            _ => None,
        },
        _ => None,
    };
    let Some(transform) = next else {
        return false;
    };
    state.history.record(&state.source, ChangeKind::Other);
    let Some(block) = state.doc.block_mut(block_id) else {
        return false;
    };
    let old = std::mem::replace(&mut block.kind, BlockKind::Paragraph(TextBlock::default()));
    block.kind = match transform {
        ListTransform::MoveToParagraph => match old {
            BlockKind::ListItem { text, .. }
            | BlockKind::Quote(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Paragraph(text) => BlockKind::Paragraph(text),
            BlockKind::Code { code, .. } => {
                let mut plain = TextBlock::default();
                for span in code.spans {
                    plain.push_span(&span.text.replace('\n', " "), SpanStyle::default());
                }
                BlockKind::Paragraph(plain)
            }
            other => other,
        },
        ListTransform::MoveToQuote => match old {
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::ListItem { text, .. }
            | BlockKind::Quote(text) => BlockKind::Quote(text),
            other => other,
        },
        ListTransform::MoveToCode => match old {
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Quote(text)
            | BlockKind::ListItem { text, .. } => BlockKind::Code {
                language: String::new(),
                code: text,
            },
            other => other,
        },
        ListTransform::List(marker) => match old {
            BlockKind::ListItem {
                depth,
                marker: old_marker,
                text,
            } => {
                if same_list_kind(&old_marker, &marker) {
                    BlockKind::Paragraph(text)
                } else {
                    BlockKind::ListItem {
                        depth,
                        marker,
                        text,
                    }
                }
            }
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Quote(text) => BlockKind::ListItem {
                depth: 0,
                marker,
                text,
            },
            other => other,
        },
    };
    if let Some(focus) = state.focus.as_mut() {
        focus.pending_style = None;
    }
    clamp_focus_state(state);
    state.needs_focus = true;
    true
}

enum ListTransform {
    MoveToParagraph,
    MoveToQuote,
    MoveToCode,
    List(ListMarker),
}

fn same_list_kind(a: &ListMarker, b: &ListMarker) -> bool {
    matches!(
        (a, b),
        (ListMarker::Bullet, ListMarker::Bullet)
            | (ListMarker::Ordered(_), ListMarker::Ordered(_))
            | (ListMarker::Task(_), ListMarker::Task(_))
    )
}

fn toggle_list_kind(kind: &BlockKind, marker: Option<ListMarker>) -> Option<ListTransform> {
    let marker = marker?;
    match kind {
        BlockKind::Paragraph(_)
        | BlockKind::Heading { .. }
        | BlockKind::Quote(_)
        | BlockKind::ListItem { .. } => Some(ListTransform::List(marker)),
        _ => None,
    }
}

fn apply_table_op(state: &mut DocsEditorState, op: TableOp) -> bool {
    let Some(focus) = state.focus.as_ref() else {
        return false;
    };
    let block_id = focus.block;
    let EditPart::Cell { row, col } = focus.part else {
        return false;
    };
    let Some(index) = state.doc.index_of(block_id) else {
        return false;
    };
    let is_table = matches!(state.doc.blocks[index].kind, BlockKind::Table(_));
    if !is_table {
        return false;
    }
    state.history.record(&state.source, ChangeKind::Other);
    match op {
        TableOp::DeleteTable => {
            state.doc.blocks[index].kind = BlockKind::Paragraph(TextBlock::default());
            state.focus = Some(Focus::new(block_id, EditPart::Main, 0));
            state.needs_focus = true;
            state.link = None;
            true
        }
        TableOp::RowAbove | TableOp::RowBelow | TableOp::DeleteRow => {
            let BlockKind::Table(table) = &mut state.doc.blocks[index].kind else {
                return false;
            };
            let columns = table.columns();
            let target = match op {
                TableOp::RowAbove => {
                    if row == 0 {
                        table.rows.insert(0, vec![TextBlock::default(); columns]);
                        1
                    } else {
                        let at = (row - 1).min(table.rows.len());
                        table.rows.insert(at, vec![TextBlock::default(); columns]);
                        at + 1
                    }
                }
                TableOp::RowBelow => {
                    let at = if row == 0 {
                        0
                    } else {
                        row.min(table.rows.len())
                    };
                    table.rows.insert(at, vec![TextBlock::default(); columns]);
                    at + 1
                }
                TableOp::DeleteRow => {
                    if row == 0 || table.rows.is_empty() {
                        return false;
                    }
                    let at = (row - 1).min(table.rows.len() - 1);
                    table.rows.remove(at);
                    if table.rows.is_empty() {
                        0
                    } else {
                        row.min(table.row_count() - 1)
                    }
                }
                _ => unreachable!(),
            };
            let col = col.min(columns.saturating_sub(1));
            state.focus = Some(Focus::new(block_id, EditPart::Cell { row: target, col }, 0));
            state.needs_focus = true;
            true
        }
        TableOp::ColumnLeft | TableOp::ColumnRight | TableOp::DeleteColumn => {
            let BlockKind::Table(table) = &mut state.doc.blocks[index].kind else {
                return false;
            };
            let target = match op {
                TableOp::ColumnLeft => {
                    table
                        .header
                        .insert(col.min(table.header.len()), TextBlock::default());
                    table
                        .align
                        .insert(col.min(table.align.len()), ColumnAlign::None);
                    for row in &mut table.rows {
                        row.insert(col.min(row.len()), TextBlock::default());
                    }
                    col
                }
                TableOp::ColumnRight => {
                    let at = (col + 1).min(table.header.len());
                    table.header.insert(at, TextBlock::default());
                    table
                        .align
                        .insert(at.min(table.align.len()), ColumnAlign::None);
                    for row in &mut table.rows {
                        row.insert(at.min(row.len()), TextBlock::default());
                    }
                    at
                }
                TableOp::DeleteColumn => {
                    if table.columns() <= 1 {
                        return false;
                    }
                    let at = col.min(table.header.len().saturating_sub(1));
                    if at < table.header.len() {
                        table.header.remove(at);
                    }
                    if at < table.align.len() {
                        table.align.remove(at);
                    }
                    for row in &mut table.rows {
                        if at < row.len() {
                            row.remove(at);
                        }
                    }
                    at.min(table.columns().saturating_sub(1))
                }
                _ => unreachable!(),
            };
            state.focus = Some(Focus::new(
                block_id,
                EditPart::Cell {
                    row: row.min(table_row_count(table).saturating_sub(1)),
                    col: target,
                },
                0,
            ));
            state.needs_focus = true;
            true
        }
    }
}

fn table_row_count(table: &Table) -> usize {
    1 + table.rows.len()
}

// ---------------------------------------------------------------------------
// Link popover
// ---------------------------------------------------------------------------

fn open_link_popover(state: &mut DocsEditorState) {
    let Some(focus) = state.focus.as_ref() else {
        return;
    };
    let block = focus.block;
    let part = focus.part;
    let Some(text_block) = (match (&state.doc.block(block).map(|b| &b.kind), part) {
        (Some(BlockKind::Paragraph(text)), EditPart::Main)
        | (Some(BlockKind::Heading { text, .. }), EditPart::Main)
        | (Some(BlockKind::Quote(text)), EditPart::Main)
        | (Some(BlockKind::ListItem { text, .. }), EditPart::Main) => Some(text),
        (Some(BlockKind::Table(table)), EditPart::Cell { row, col }) => table.cell(row, col),
        _ => None,
    }) else {
        return;
    };
    let range = focus.selection().unwrap_or(focus.caret..focus.caret);
    let selected = if range.start < range.end {
        text_range(text_block, range.clone())
    } else {
        String::new()
    };
    let existing_url = if range.start < range.end {
        text_block
            .char_style(range.start)
            .and_then(|style| style.link.clone())
    } else {
        None
    };
    state.link = Some(LinkDraft {
        block,
        part,
        range,
        text: selected,
        url: existing_url.clone().unwrap_or_default(),
        existing: existing_url.is_some(),
    });
}

/// Renders the link editor below the toolbar. Returns whether the document
/// changed.
fn render_link_popover(ui: &mut Ui<'_>, state: &mut DocsEditorState) -> bool {
    let Some(draft) = state.link.as_mut() else {
        return false;
    };
    let t = ui.theme();
    let mut submit = false;
    let mut cancel = false;
    let mut remove = false;
    ui.column()
        .w_fill()
        .p(8)
        .mb(8)
        .gap(6)
        .rounded(t.radius)
        .border(1, t.border)
        .bg(t.surface)
        .children(|ui| {
            ui.text(tr("Link")).text_sm().font_bold();
            ui.row().w_fill().gap(8).children(|ui| {
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(tr("Text")).text_sm().muted();
                    let text = ui
                        .text_input(&mut draft.text)
                        .placeholder(tr("Text to display"))
                        .small()
                        .w_fill();
                    if text.submitted() {
                        submit = true;
                    }
                });
                ui.column().w_fill().gap(2).children(|ui| {
                    ui.text(tr("URL")).text_sm().muted();
                    let url = ui
                        .text_input(&mut draft.url)
                        .placeholder("https://example.com")
                        .small()
                        .w_fill()
                        .autofocus();
                    if url.submitted() {
                        submit = true;
                    }
                });
            });
            ui.row().w_fill().gap(6).items_center().children(|ui| {
                if draft.existing && ui.button(tr("Remove link")).small().ghost().clicked() {
                    remove = true;
                }
                ui.spacer();
                if ui.button(tr("Cancel")).small().ghost().clicked() {
                    cancel = true;
                }
                let label = if draft.existing {
                    tr("Save")
                } else {
                    tr("Insert")
                };
                if ui
                    .button(label)
                    .small()
                    .primary()
                    .disabled(draft.url.trim().is_empty())
                    .clicked()
                {
                    submit = true;
                }
            });
        });
    if ui.key_pressed(Key::Escape) {
        cancel = true;
    }
    if cancel {
        state.link = None;
        state.needs_focus = true;
        return false;
    }
    if remove {
        let draft = state.link.take().expect("draft checked above");
        apply_link_edit(
            state,
            draft.block,
            draft.part,
            draft.range,
            None,
            None,
            true,
            true,
        );
        return true;
    }
    if submit {
        let draft = state.link.take().expect("draft checked above");
        let url = draft.url.trim().to_string();
        if url.is_empty() {
            state.link = Some(draft);
            return false;
        }
        let text = draft.text.trim().to_string();
        apply_link_edit(
            state,
            draft.block,
            draft.part,
            draft.range,
            Some(text),
            Some(url),
            draft.existing,
            false,
        );
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn apply_link_edit(
    state: &mut DocsEditorState,
    block: u64,
    part: EditPart,
    range: Range<usize>,
    text: Option<String>,
    url: Option<String>,
    existing: bool,
    remove: bool,
) {
    state.history.record(&state.source, ChangeKind::Other);
    let new_caret = {
        let Some(block_ref) = state.doc.block_mut(block) else {
            return;
        };
        let text_block = match (&mut block_ref.kind, part) {
            (
                BlockKind::Paragraph(text)
                | BlockKind::Heading { text, .. }
                | BlockKind::Quote(text)
                | BlockKind::ListItem { text, .. },
                EditPart::Main,
            ) => text,
            (BlockKind::Table(table), EditPart::Cell { row, col }) => {
                let Some(cell) = table.cell_mut(row, col) else {
                    return;
                };
                cell
            }
            _ => return,
        };
        if remove {
            let selection = range.clone();
            let target_range = if selection.start < selection.end {
                Some(selection.clone())
            } else {
                link_range_at(text_block, selection.start)
            };
            let Some(target_range) = target_range else {
                return;
            };
            map_range_styles(text_block, target_range, |style| {
                style.link = None;
                style.image = false;
            });
            Some(selection.start)
        } else {
            let url = url.unwrap_or_default();
            let typed_text = text.unwrap_or_default();
            if range.start < range.end
                && existing
                && typed_text == text_range(text_block, range.clone())
            {
                map_range_styles(text_block, range.clone(), |style| {
                    style.link = Some(url.clone());
                });
                Some(range.end)
            } else {
                let display = if !typed_text.is_empty() {
                    typed_text
                } else if range.start < range.end {
                    text_range(text_block, range.clone())
                } else {
                    url.clone()
                };
                let mut style = if range.start < range.end {
                    text_block
                        .char_style(range.start)
                        .cloned()
                        .unwrap_or_default()
                } else {
                    text_block.style_before(range.start)
                };
                style.link = Some(url);
                style.image = false;
                let caret = range.start + display.len();
                replace_range(text_block, range.clone(), &display, style);
                Some(caret)
            }
        }
    };
    if let Some(caret) = new_caret {
        state.focus = Some(Focus::new(block, part, caret));
    }
    state.needs_focus = true;
    state.link = None;
}

fn link_range_at(text: &TextBlock, at: usize) -> Option<Range<usize>> {
    let mut start = 0usize;
    for span in &text.spans {
        let end = start + span.text.len();
        if span.style.link.is_some() && at >= start && at <= end {
            return Some(start..end);
        }
        start = end;
    }
    None
}

// ---------------------------------------------------------------------------
// Structural actions
// ---------------------------------------------------------------------------

enum DocAction {
    Split {
        block: u64,
        after: BlockKind,
    },
    Replace {
        block: u64,
        kind: BlockKind,
        part: EditPart,
        caret: usize,
    },
    MergeBack {
        block: u64,
    },
    MoveRelative {
        block: u64,
        part: EditPart,
        forward: bool,
    },
    ToggleTask {
        block: u64,
    },
    TableNext {
        block: u64,
        row: usize,
        col: usize,
        backwards: bool,
    },
    TableEnter {
        block: u64,
        row: usize,
        col: usize,
    },
    Undo,
    Redo,
}

fn apply_doc_action(state: &mut DocsEditorState, action: DocAction, markdown: &mut String) -> bool {
    match action {
        DocAction::Undo => {
            let Some(previous) = state.history.undo(&state.source) else {
                return false;
            };
            apply_snapshot(state, markdown, previous);
            return false;
        }
        DocAction::Redo => {
            let Some(next) = state.history.redo(&state.source) else {
                return false;
            };
            apply_snapshot(state, markdown, next);
            return false;
        }
        _ => {}
    }
    match action {
        DocAction::Split { block, after } => {
            let Some(index) = state.doc.index_of(block) else {
                return false;
            };
            let id = state.doc.new_id();
            state
                .doc
                .blocks
                .insert(index + 1, Block { id, kind: after });
            state.focus = Some(Focus::new(id, EditPart::Main, 0));
            state.needs_focus = true;
            state.link = None;
            true
        }
        DocAction::Replace {
            block,
            kind,
            part,
            caret,
        } => {
            let Some(block) = state.doc.block_mut(block) else {
                return false;
            };
            block.kind = kind;
            state.focus = Some(Focus::new(block.id, part, caret));
            state.needs_focus = true;
            state.link = None;
            true
        }
        DocAction::MergeBack { block } => {
            let Some(index) = state.doc.index_of(block) else {
                return false;
            };
            if index == 0 {
                return false;
            }
            let previous_index = index - 1;
            let previous_mergeable = matches!(
                state.doc.blocks[previous_index].kind,
                BlockKind::Paragraph(_)
                    | BlockKind::Heading { .. }
                    | BlockKind::Quote(_)
                    | BlockKind::ListItem { .. }
            );
            if !previous_mergeable {
                return false;
            }
            state.history.record(&state.source, ChangeKind::Other);
            let current = std::mem::replace(
                &mut state.doc.blocks[index].kind,
                BlockKind::Paragraph(TextBlock::default()),
            );
            let (current_text, remove) = match current {
                BlockKind::Paragraph(text)
                | BlockKind::Heading { text, .. }
                | BlockKind::Quote(text)
                | BlockKind::ListItem { text, .. } => (text, true),
                BlockKind::Code { code, .. } => (code, true),
                _ => (TextBlock::default(), false),
            };
            if !remove {
                return false;
            }
            let previous_len = {
                let Some(previous_text) = state.doc.blocks[previous_index].kind.text_mut() else {
                    return false;
                };
                let len = previous_text.plain_len();
                for span in current_text.spans {
                    previous_text.push_span(&span.text, span.style);
                }
                previous_text.normalize();
                len
            };
            state.doc.blocks.remove(index);
            let previous_id = state.doc.blocks[previous_index].id;
            state.focus = Some(Focus::new(previous_id, EditPart::Main, previous_len));
            state.needs_focus = true;
            state.link = None;
            true
        }
        DocAction::MoveRelative {
            block,
            part,
            forward,
        } => {
            let targets = editable_targets(&state.doc);
            let Some(current) = targets.iter().position(|(target_block, target_part, _)| {
                *target_block == block && *target_part == part
            }) else {
                return false;
            };
            let next = if forward {
                targets.get(current + 1)
            } else {
                current.checked_sub(1).and_then(|index| targets.get(index))
            };
            let Some((next_block, next_part, len)) = next.copied() else {
                return false;
            };
            let caret = if forward { 0 } else { len };
            state.focus = Some(Focus::new(next_block, next_part, caret));
            state.needs_focus = true;
            state.link = None;
            false
        }
        DocAction::ToggleTask { block } => {
            let Some(block_ref) = state.doc.block_mut(block) else {
                return false;
            };
            let BlockKind::ListItem { marker, .. } = &mut block_ref.kind else {
                return false;
            };
            state.history.record(&state.source, ChangeKind::Other);
            if let ListMarker::Task(done) = marker {
                *done = !*done;
            }
            if state
                .focus
                .as_ref()
                .is_some_and(|focus| focus.block == block)
            {
                state.needs_focus = true;
            }
            true
        }
        DocAction::TableNext {
            block,
            row,
            col,
            backwards,
        } => {
            let Some(index) = state.doc.index_of(block) else {
                return false;
            };
            let BlockKind::Table(table) = &mut state.doc.blocks[index].kind else {
                return false;
            };
            let columns = table.columns();
            let rows = table.row_count();
            let (target_row, target_col) = if backwards {
                if col > 0 {
                    (row, col - 1)
                } else if row > 0 {
                    (row - 1, columns - 1)
                } else {
                    (row, col)
                }
            } else if col + 1 < columns {
                (row, col + 1)
            } else if row + 1 < rows {
                (row + 1, 0)
            } else {
                state.history.record(&state.source, ChangeKind::Other);
                let columns = table.columns();
                table.rows.push(vec![TextBlock::default(); columns]);
                (row + 1, 0)
            };
            let len = table
                .cell(target_row, target_col)
                .map(TextBlock::plain_len)
                .unwrap_or(0);
            let caret = if backwards { len } else { 0 };
            state.focus = Some(Focus::new(
                block,
                EditPart::Cell {
                    row: target_row,
                    col: target_col,
                },
                caret,
            ));
            state.needs_focus = true;
            state.link = None;
            true
        }
        DocAction::TableEnter { block, row, col } => {
            let Some(index) = state.doc.index_of(block) else {
                return false;
            };
            let BlockKind::Table(table) = &mut state.doc.blocks[index].kind else {
                return false;
            };
            let columns = table.columns();
            let rows = table.row_count();
            let target_row = if row + 1 < rows {
                row + 1
            } else {
                state.history.record(&state.source, ChangeKind::Other);
                let columns = table.columns();
                table.rows.push(vec![TextBlock::default(); columns]);
                row + 1
            };
            let target_col = col.min(columns.saturating_sub(1));
            state.focus = Some(Focus::new(
                block,
                EditPart::Cell {
                    row: target_row,
                    col: target_col,
                },
                0,
            ));
            state.needs_focus = true;
            state.link = None;
            true
        }
        DocAction::Undo | DocAction::Redo => unreachable!(),
    }
}

fn editable_targets(doc: &MarkdownDoc) -> Vec<(u64, EditPart, usize)> {
    let mut targets = Vec::new();
    for block in &doc.blocks {
        match &block.kind {
            BlockKind::Paragraph(text)
            | BlockKind::Heading { text, .. }
            | BlockKind::Quote(text) => {
                targets.push((block.id, EditPart::Main, text.plain_len()));
            }
            BlockKind::ListItem { text, .. } => {
                targets.push((block.id, EditPart::Main, text.plain_len()));
            }
            BlockKind::Code { code, .. } => {
                targets.push((block.id, EditPart::Main, code.plain_len()));
            }
            BlockKind::Table(table) => {
                let rows = table.row_count();
                let columns = table.columns();
                for row in 0..rows {
                    for col in 0..columns {
                        let len = table.cell(row, col).map(TextBlock::plain_len).unwrap_or(0);
                        targets.push((block.id, EditPart::Cell { row, col }, len));
                    }
                }
            }
            BlockKind::Rule | BlockKind::Raw(_) => {}
        }
    }
    targets
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{App, Context, Offscreen, Theme};

    struct DocsApp {
        markdown: String,
        state: DocsEditorState,
    }

    impl App for DocsApp {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let t = ui.theme();
            ui.column()
                .w_fill()
                .h_fill()
                .bg(t.background)
                .p(8)
                .children(|ui| {
                    ui.scroll().w_fill().h_fill().children(|ui| {
                        docs_editor(ui, &mut self.markdown, &mut self.state);
                    });
                });
        }
    }

    struct Driver {
        offscreen: Offscreen,
        ctx: Context,
        app: DocsApp,
    }

    impl Driver {
        fn new(markdown: &str) -> Self {
            Self::with_width(markdown, 800.0)
        }

        fn with_width(markdown: &str, width: f32) -> Self {
            let mut ctx = Context::new(Theme {
                motion: 0.0,
                ..Theme::light()
            });
            let mut offscreen = Offscreen::new(width, 600.0, 1.0).expect("offscreen");
            let mut app = DocsApp {
                markdown: markdown.to_string(),
                state: DocsEditorState::new(),
            };
            for _ in 0..3 {
                ctx.frame(&mut offscreen, &mut app);
            }
            Self {
                offscreen,
                ctx,
                app,
            }
        }

        fn frame(&mut self) {
            self.ctx.frame(&mut self.offscreen, &mut self.app);
        }

        fn focus(&mut self, block_index: usize, part: EditPart, caret: usize, anchor: usize) {
            let block = self.app.state.doc.blocks[block_index].id;
            let mut focus = Focus::new(block, part, caret);
            focus.anchor = anchor;
            self.app.state.focus = Some(focus);
            self.app.state.needs_focus = true;
            self.frame();
            self.frame();
        }

        fn key(&mut self, key: Key) {
            self.ctx.input.keys.push(key);
            self.frame();
        }

        fn type_text(&mut self, text: &str) {
            self.ctx.input.text.push_str(text);
            self.frame();
        }

        fn click_button(&mut self, label: &str) {
            let node = self
                .ctx
                .accessibility()
                .nodes
                .into_iter()
                .find(|(_, node)| {
                    node.role() == cpui::accesskit::Role::Button
                        && node.label().as_deref() == Some(label)
                })
                .map(|(_, node)| node)
                .unwrap_or_else(|| panic!("no button labelled {label}"));
            self.click_node(&node);
        }

        fn click_node(&mut self, node: &cpui::accesskit::Node) {
            let bounds = node.bounds().expect("node bounds");
            let at = (
                ((bounds.x0 + bounds.x1) / 2.0) as f32,
                ((bounds.y0 + bounds.y1) / 2.0) as f32,
            );
            self.ctx.input.pointer = Some(at);
            (self.ctx.input.pressed, self.ctx.input.down) = (true, true);
            self.frame();
            (self.ctx.input.released, self.ctx.input.down) = (true, false);
            self.frame();
        }

        fn doc_areas(&self) -> Vec<cpui::accesskit::Node> {
            self.ctx
                .accessibility()
                .nodes
                .into_iter()
                .filter(|(_, node)| {
                    node.role() == cpui::accesskit::Role::MultilineTextInput
                        && node.label().as_deref() == Some("Documentation")
                })
                .map(|(_, node)| node)
                .collect()
        }
    }

    #[test]
    fn clicking_the_preview_places_the_caret_and_types_in_place() {
        let mut d = Driver::new("Hello\n\nWorld");
        let areas = d.doc_areas();
        assert_eq!(areas.len(), 2);
        let first = areas[0].clone();
        d.click_node(&first);
        assert!(d.app.state.focus.is_some());
        d.type_text("!");
        assert_eq!(d.app.markdown, "Hello!\n\nWorld");
        let areas = d.doc_areas();
        d.click_node(&areas[1]);
        d.type_text("?");
        assert_eq!(d.app.markdown, "Hello!\n\nWorld?");

        // CJK text and input method commits.
        let mut d = Driver::new("你好");
        d.focus(0, EditPart::Main, 6, 6);
        d.type_text("世界");
        assert_eq!(d.app.markdown, "你好世界");

        // A double click selects the word under the pointer so typing replaces it.
        let mut d = Driver::new("Hello world");
        let area = d.doc_areas()[0].clone();
        d.click_node(&area);
        d.click_node(&area);
        d.type_text("there");
        assert_eq!(d.app.markdown, "Hello there");
    }

    #[test]
    fn link_toolbar_opens_the_popover_and_inserts_a_markdown_link() {
        let mut d = Driver::new("Example");
        d.focus(0, EditPart::Main, 7, 0);
        d.click_button("Link");
        d.frame();
        d.frame();
        d.type_text("https://example.com");
        d.frame();
        d.key(Key::Enter);
        d.frame();
        assert_eq!(d.app.markdown, "[Example](https://example.com)");
        assert!(d.app.state.link.is_none());
    }

    #[test]
    fn visual_editor_types_splits_merges_and_undoes_in_markdown() {
        let mut d = Driver::new("Hello");
        d.focus(0, EditPart::Main, 5, 5);
        d.type_text(" world");
        assert_eq!(d.app.markdown, "Hello world");

        d.key(Key::Enter);
        assert_eq!(d.app.state.doc.blocks.len(), 2);
        d.frame();
        d.type_text("Next");
        assert_eq!(d.app.markdown, "Hello world\n\nNext");

        for _ in 0..4 {
            d.key(Key::Backspace);
        }
        d.key(Key::Backspace);
        assert_eq!(d.app.state.doc.blocks.len(), 1);
        assert_eq!(d.app.markdown, "Hello world");

        let mut d = Driver::new("Hello");
        d.focus(0, EditPart::Main, 5, 5);
        d.type_text("!");
        assert_eq!(d.app.markdown, "Hello!");
        d.key(Key::Undo);
        assert_eq!(d.app.markdown, "Hello");
        d.key(Key::Redo);
        assert_eq!(d.app.markdown, "Hello!");
    }

    #[test]
    fn toolbar_buttons_format_inline_and_block_styles() {
        let mut d = Driver::new("Hello world");
        d.focus(0, EditPart::Main, 5, 0);
        d.frame();
        d.click_button("Bold");
        assert_eq!(d.app.markdown, "**Hello** world");
        d.click_button("Bold");
        assert_eq!(d.app.markdown, "Hello world");

        // The caret stays in the text after a toolbar toggle, so typing
        // continues in the editor.
        d.focus(0, EditPart::Main, 11, 11);
        d.click_button("Italic");
        d.type_text("!");
        assert_eq!(d.app.markdown, "Hello world*!*");

        let mut d = Driver::new("Item");
        d.focus(0, EditPart::Main, 4, 4);
        d.click_button("Bullet list");
        assert_eq!(d.app.markdown, "- Item");
        d.click_button("Task list");
        assert_eq!(d.app.markdown, "- [ ] Item");
        d.click_button("Quote");
        assert_eq!(d.app.markdown, "> Item");
        d.click_button("Quote");
        assert_eq!(d.app.markdown, "Item");
    }

    #[test]
    fn link_popover_and_table_cells_edit_the_markdown_source() {
        let mut d = Driver::new("Example");
        d.focus(0, EditPart::Main, 7, 0);
        let block = d.app.state.doc.blocks[0].id;
        apply_link_edit(
            &mut d.app.state,
            block,
            EditPart::Main,
            0..7,
            Some("Example".to_string()),
            Some("https://example.com".to_string()),
            false,
            false,
        );
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert_eq!(d.app.markdown, "[Example](https://example.com)");
        let block = d.app.state.doc.blocks[0].id;
        apply_link_edit(
            &mut d.app.state,
            block,
            EditPart::Main,
            0..7,
            None,
            None,
            true,
            true,
        );
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert_eq!(d.app.markdown, "Example");

        let mut d = Driver::new("Intro");
        d.focus(0, EditPart::Main, 5, 5);
        assert!(apply_toolbar(
            &mut d.app.state,
            ToolbarAction::InsertTable,
            &mut d.app.markdown
        ));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert!(d.app.markdown.contains("|  |  |  |\n| --- | --- | --- |"));
        d.frame();
        d.frame();
        d.type_text("A");
        assert!(d.app.markdown.contains("| A |  |  |"), "{}", d.app.markdown);
        d.key(Key::Tab);
        d.type_text("B");
        assert!(
            d.app.markdown.contains("| A | B |  |"),
            "{}",
            d.app.markdown
        );
        // Tab from the last cell adds a row.
        for _ in 0..8 {
            d.key(Key::Tab);
        }
        assert!(
            d.app.markdown.matches("\n|  |  |  |").count() >= 3,
            "{}",
            d.app.markdown
        );
    }

    #[test]
    fn heading_code_block_and_list_enter_round_trip() {
        let mut d = Driver::new("Title");
        d.focus(0, EditPart::Main, 5, 5);
        assert!(apply_toolbar(
            &mut d.app.state,
            ToolbarAction::Heading(2),
            &mut d.app.markdown
        ));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert_eq!(d.app.markdown, "## Title");
        d.frame();
        d.frame();
        d.click_button("Code block");
        assert_eq!(d.app.markdown, "```\nTitle\n```");
        d.focus(0, EditPart::Main, 5, 5);
        d.key(Key::Enter);
        d.frame();
        d.type_text("next");
        assert_eq!(d.app.markdown, "```\nTitle\nnext\n```");
        d.click_button("Code block");
        assert_eq!(d.app.markdown, "Title next");

        let mut d = Driver::new("Item");
        d.focus(0, EditPart::Main, 4, 4);
        d.click_button("Bullet list");
        d.key(Key::Enter);
        d.frame();
        d.type_text("Two");
        assert_eq!(d.app.markdown, "- Item\n- Two");
        d.key(Key::Enter);
        assert_eq!(d.app.markdown, "- Item\n- Two\n- ");
        d.key(Key::Backspace);
        assert_eq!(d.app.markdown, "- Item\n- Two");
    }

    #[test]
    fn table_operations_keep_valid_markdown() {
        let mut d = Driver::new("Intro");
        d.focus(0, EditPart::Main, 5, 5);
        assert!(apply_toolbar(
            &mut d.app.state,
            ToolbarAction::InsertTable,
            &mut d.app.markdown
        ));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        d.frame();
        d.frame();
        d.type_text("A");
        d.key(Key::Tab);
        d.type_text("B");
        let id = d.app.state.focus.as_ref().map(|focus| focus.block).unwrap();
        assert!(d
            .app
            .state
            .focus
            .as_ref()
            .is_some_and(|focus| matches!(focus.part, EditPart::Cell { col: 1, .. })));
        assert!(apply_table_op(&mut d.app.state, TableOp::RowBelow));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert_eq!(d.app.markdown.matches("\n|").count(), 5);
        assert!(apply_table_op(&mut d.app.state, TableOp::ColumnRight));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert!(d
            .app
            .markdown
            .lines()
            .nth(3)
            .is_some_and(|line| line.matches("---").count() == 4));
        assert!(apply_table_op(&mut d.app.state, TableOp::DeleteTable));
        commit_source(&mut d.app.state, &mut d.app.markdown);
        assert_eq!(d.app.markdown, "Intro");
        assert!(d.app.state.doc.blocks.iter().any(|block| block.id == id));
    }

    #[test]
    fn renders_every_block_without_panicking_at_narrow_width() {
        let markdown = "\
# Title

A paragraph with **bold**, *italic*, ~~strike~~, `code`, and a [link](https://example.com). A very long word abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz wraps.

- item
- [x] done
1. one

> quoted text

```rust
fn main() {
    println!(\"hi\");
}
```

| Name | Value |
| --- | :---: |
| a | b |

---

<div class=\"note\">raw</div>";
        let mut d = Driver::with_width(markdown, 260.0);
        for _ in 0..4 {
            d.frame();
        }
        assert_eq!(d.app.markdown, markdown);
        let snapshot = d.offscreen.snapshot();
        assert_eq!((snapshot.width, snapshot.height), (260, 600));
        assert!(snapshot
            .pixels
            .iter()
            .any(|pixel| *pixel != snapshot.pixels[0]));
    }
}
