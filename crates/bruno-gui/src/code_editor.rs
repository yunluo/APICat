//! A code area with a line-number gutter.
//!
//! The official app edits scripts, tests and docs in CodeMirror, which numbers
//! the lines. A CPUI text input cannot draw a gutter of its own, so the numbers
//! are rendered beside a plain text area.

use super::*;

/// The gutter color the official editor uses, sampled from the app.
fn gutter_color(theme: &Theme) -> Color {
    if theme.is_dark() {
        Color::hex(0xa8a8a8)
    } else {
        Color::hex(0x6e7781)
    }
}

/// The gutter of the code area, listing the line numbers. The top padding
/// lines the numbers up with the text area's first line.
fn gutter(ui: &mut Ui<'_>, lines: usize, color: Color) {
    let top = ui.theme().font_size * 0.5;
    ui.column()
        .w(26.0)
        .items_end()
        .pt(top)
        .children(|ui| {
            for number in 1..=lines {
                ui.text(number.to_string())
                    .mono()
                    .text_color(color)
                    .w(26.0)
                    .text_align(Align::End);
            }
        });
}

/// A read-only code area, used by the Generate Code dialog. The snippet is
/// drawn as monospace text from the top, inside a scroll, so the first line
/// is always shown and long snippets stay reachable.
pub(crate) fn code_preview(ui: &mut Ui<'_>, code: &str) {
    ui.scroll().w_fill().h(300.0).children(|ui| {
        for line in code.lines() {
            if line.is_empty() {
                // A space keeps the empty line's height.
                ui.text(" ").mono();
            } else {
                ui.text(line.to_string()).mono();
            }
        }
    });
}

/// The code of a request, editable: a line-number gutter beside a text area.
/// `rows` sizes the text area so it fills the request pane, as the official
/// CodeEditor does.
pub(crate) fn code_editor(ui: &mut Ui<'_>, code: &mut String, rows: u32) {
    let color = gutter_color(&ui.theme());
    let lines = code.lines().count().max(1);
    ui.row().w_fill().gap(10.0).items_start().children(|ui| {
        gutter(ui, lines, color);
        // The official editor has no frame: it lies directly on the pane. A
        // text area draws its own surface and border, so scope a theme whose
        // surface and border are the pane background.
        let mut theme = ui.theme();
        theme.surface = theme.background;
        theme.border = theme.background;
        theme.border_strong = theme.background;
        ui.with_theme(theme, |ui| {
            ui.textarea(code)
                .placeholder("...")
                .multiline(rows)
                .w_fill();
        });
    });
}
