//! The request editor: URL bar, tab panels and key/value tables.

use super::*;
use crate::code_editor::code_editor;
use crate::markdown::{docs_preview, docs_toggle};
use crate::tabs::fit_tab_count;
use crate::tabs::overflow_tabs;
use crate::tabs::request_tabs;
use std::collections::HashMap;

/// The saved examples of a request: name, description, status, with Try and
/// Delete actions. Returns the example index whose Try button was clicked.
fn examples_tab(ui: &mut Ui<'_>, editor: &mut Editor) -> Option<usize> {
    let t = ui.theme();
    if editor.request.examples.is_empty() {
        ui.column()
            .w_fill()
            .items_center()
            .pt(60.0)
            .gap(8.0)
            .children(|ui| {
                ui.icon(IconName::Bookmark)
                    .size(28)
                    .text_color(t.muted_foreground);
                ui.text(tr("No examples yet")).font_bold();
                ui.text(tr(
                    "Send a request and bookmark the response to keep it here.",
                ))
                .muted()
                .text_sm();
            });
        return None;
    }
    let mut try_index = None;
    let mut remove = None;
    let rows: Vec<(usize, String, String, String, u16, String)> = editor
        .request
        .examples
        .iter()
        .enumerate()
        .map(|(index, example)| {
            (
                index,
                example.name.clone(),
                example.description.clone().unwrap_or_default(),
                example.request.method.clone(),
                example.response.status,
                example.request.url.clone(),
            )
        })
        .collect();
    ui.scroll().w_fill().h_fill().children(|ui| {
        for (index, name, description, method, status, url) in rows {
            ui.row()
                .w_fill()
                .py(4)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.text(method.clone())
                        .mono()
                        .font_bold()
                        .text_color(method_color(&t, &method));
                    ui.column().gap(1).children(|ui| {
                        ui.text(name).font_bold();
                        if !description.is_empty() {
                            ui.text(description).text_sm().muted().truncate();
                        }
                    });
                    ui.spacer();
                    if status > 0 {
                        ui.text(status.to_string()).text_sm().muted();
                    }
                    if ui
                        .button(tr("Try"))
                        .small()
                        .outline()
                        .icon(IconName::Send)
                        .clicked()
                    {
                        try_index = Some(index);
                    }
                    if ui
                        .button("")
                        .icon(IconName::Trash)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Delete"))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            ui.text(url).text_sm().muted().truncate();
            ui.separator();
        }
    });
    if let Some(index) = remove {
        editor.request.examples.remove(index);
    }
    try_index
}

/// The color of a method badge. The official app uses its pastel palette for
/// them, not the loud green and orange of a traffic light.
pub(crate) fn method_color(theme: &cpui::Theme, method: &str) -> Color {
    let dark = theme.is_dark();
    // Official theme.request.methods values (light: green/purple/orange/red/
    // teal/cyan hues; dark: their brighter counterparts); PATCH shares POST's
    // purple in light themes and PUT's orange in dark ones, and WS uses the
    // orange hue in both themes.
    match method.to_ascii_uppercase().as_str() {
        "GET" => Color::hex(if dark { 0x73e89a } else { 0x2e8a54 }),
        "POST" => Color::hex(if dark { 0x79c8f6 } else { 0x8d43b1 }),
        "PUT" => Color::hex(if dark { 0xf6ab79 } else { 0xc67a10 }),
        "PATCH" => Color::hex(if dark { 0xf6ab79 } else { 0x8d43b1 }),
        "DELETE" => Color::hex(if dark { 0xe06552 } else { 0xce4f3b }),
        "OPTIONS" => Color::hex(if dark { 0x52e0c9 } else { 0x2e8a87 }),
        "HEAD" => Color::hex(if dark { 0x7ddff2 } else { 0x3089a6 }),
        // WebSocket requests, as the official tree badges them.
        "WS" => Color::hex(if dark { 0xf6ab79 } else { 0xc67a10 }),
        _ => theme.muted_foreground,
    }
}

/// The header row background of the official EditableTable: sidebar.bg,
/// which is the mantle in light themes and the base in dark ones.
fn table_header_bg(t: &Theme) -> Color {
    if t.is_dark() {
        t.background
    } else {
        t.muted
    }
}

/// One cell of the official grid table. The input is unframed so the table's
/// own borders stay the only lines, and a click anywhere in the cell focuses
/// it, as the full-height CodeMirror cell does in the official app.
fn table_text_cell(ui: &mut Ui<'_>, width: Option<f32>, value: &mut String, placeholder: &str) {
    table_text_cell_when(ui, width, value, placeholder, false);
}

/// Like [`table_text_cell`], with an optional disabled state (the unary
/// assertion operand is disabled, as in the official table).
fn table_text_cell_when(
    ui: &mut Ui<'_>,
    width: Option<f32>,
    value: &mut String,
    placeholder: &str,
    disabled: bool,
) {
    let mut cell = ui.row().h(35.0).items_center().px(10.0);
    cell = match width {
        Some(width) => cell.w(width),
        None => cell.w_fill(),
    };
    let (input, cell_response) = cell.children_with_response(|ui| {
        ui.text_input(value)
            .placeholder(placeholder)
            .unframed()
            .w_fill()
            .disabled(disabled)
            .response()
    });
    if cell_response.clicked() && !disabled {
        ui.focus(&input);
    }
}

/// One fixed-width header cell of the grid table.
fn table_header_cell(ui: &mut Ui<'_>, width: Option<f32>, label: &str, t: &Theme) {
    let mut cell = ui.row().h(35.0).items_center().px(10.0);
    cell = match width {
        Some(width) => cell.w(width),
        None => cell.w_fill(),
    };
    cell.children(|ui| {
        ui.text(label).text_color(t.muted_foreground);
    });
}

/// The 1px grid line between two columns of the table.
fn table_divider(ui: &mut Ui<'_>, t: &Theme) {
    ui.row().w(1.0).h(35.0).bg(t.border).children(|_| {});
}

pub(crate) fn kv_editor(
    ui: &mut Ui<'_>,
    rows: &mut Vec<KeyValue>,
    key_hint: &str,
    value_hint: &str,
) {
    let t = ui.theme();
    let mut remove = None;
    for (index, row) in rows.iter_mut().enumerate() {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            ui.checkbox(&mut row.enabled, "");
            if row.local {
                ui.text("@").mono().text_color(t.accent);
            }
            ui.text_input(&mut row.key).placeholder(key_hint).w(180);
            ui.text_input(&mut row.value)
                .placeholder(value_hint)
                .w_fill();
            if ui
                .button(tr("Delete"))
                .small()
                .ghost()
                .icon(IconName::Trash)
                .clicked()
            {
                remove = Some(index);
            }
        });
    }
    if let Some(index) = remove {
        rows.remove(index);
    }
    ui.row().gap(6).children(|ui| {
        if ui
            .button(tr("Add row"))
            .small()
            .outline()
            .icon(IconName::Plus)
            .clicked()
        {
            rows.push(KeyValue::new("", ""));
        }
    });
}

/// Which parts of a key/value table are drawn.
#[derive(Clone, Copy)]
pub(crate) struct TableFlags {
    /// The checkbox in front of every row.
    pub checkbox: bool,
    /// The delete button at the end of every row.
    pub delete: bool,
    /// A blank row at the bottom that becomes a new pair.
    pub add_row: bool,
    /// The braces button that opens Set as variable for the row's value.
    pub set_var: bool,
    /// The Content-Type column of the multipart form, where a part's own type
    /// goes.
    pub content_type: bool,
    /// Path parameter names come from the URL and stay read-only, as in the
    /// official Path table.
    pub read_only_key: bool,
}

impl Default for TableFlags {
    fn default() -> Self {
        TableFlags {
            checkbox: true,
            delete: true,
            add_row: true,
            set_var: false,
            content_type: false,
            read_only_key: false,
        }
    }
}

/// Grid-style key/value editor with column headers, matching the official
/// Params table (Name / Value / Description columns and an inline delete).
pub(crate) fn kv_table(
    ui: &mut Ui<'_>,
    rows: &mut Vec<KeyValue>,
    key_hint: &str,
    value_hint: &str,
) {
    let _ = kv_table_with(ui, rows, key_hint, value_hint, None, TableFlags::default());
}

/// A key/value table like the official one: a header row, the rows and a
/// blank row at the bottom that turns into a new pair as soon as it is
/// filled in. The link below the table opens the bulk editor. Returns the
/// index of the row whose Set-as-variable button was clicked, if any.
pub(crate) fn kv_table_with(
    ui: &mut Ui<'_>,
    rows: &mut Vec<KeyValue>,
    key_hint: &str,
    value_hint: &str,
    bulk: Option<&mut bool>,
    flags: TableFlags,
) -> Option<usize> {
    let t = ui.theme();
    // The official table always keeps one blank row at the bottom.
    if flags.add_row {
        let blank = rows
            .last()
            .map(|row| row.key.is_empty() && row.value.is_empty())
            .unwrap_or(false);
        if !blank {
            rows.push(KeyValue::new("", ""));
        }
    }
    let last_index = rows.len();
    let checkbox_w = if flags.checkbox { 25.0 } else { 0.0 };
    let key_w = 104.0;
    let set_var_w = if flags.set_var { 28.0 } else { 0.0 };
    let content_type_w = if flags.content_type { 112.0 } else { 0.0 };
    let description_w = 112.0;
    // Official EditableTable delete column width.
    let delete_w = if flags.delete { 57.0 } else { 0.0 };
    let mut column_count = 2usize;
    if flags.checkbox {
        column_count += 1;
    }
    if flags.set_var {
        column_count += 1;
    }
    if flags.content_type {
        column_count += 1;
    }
    column_count += 1;
    if flags.delete {
        column_count += 1;
    }
    let dividers = (column_count - 1) as f32;
    let total_width = (ui.available_width() - 2.0).max(200.0);
    let value_w = (total_width
        - checkbox_w
        - key_w
        - set_var_w
        - content_type_w
        - description_w
        - delete_w
        - dividers)
        .max(80.0);
    let header_bg = table_header_bg(&t);
    let mut remove = None;
    let mut set_var_row = None;
    // Official EditableTable: one rounded, bordered grid with a sticky header
    // row, 35px rows and 1px cell borders. (No overflow_hidden: a fitting CPUI
    // container with clip collapses to zero size.)
    ui.column()
        .w_fill()
        .border(1, t.border)
        .rounded(t.radius_lg)
        .children(|ui| {
            ui.row()
                .w_fill()
                .h(35.0)
                .items_center()
                .bg(header_bg)
                .children(|ui| {
                    if flags.checkbox {
                        ui.row().w(checkbox_w).h(35.0).children(|_| {});
                        table_divider(ui, &t);
                    }
                    table_header_cell(ui, Some(key_w), key_hint, &t);
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(value_w), value_hint, &t);
                    if flags.set_var {
                        table_divider(ui, &t);
                        ui.row().w(set_var_w).h(35.0).children(|_| {});
                    }
                    if flags.content_type {
                        table_divider(ui, &t);
                        table_header_cell(ui, Some(content_type_w), tr("Content-Type"), &t);
                    }
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(description_w), tr("Description"), &t);
                    if flags.delete {
                        table_divider(ui, &t);
                        ui.row().w(delete_w).h(35.0).children(|_| {});
                    }
                });
            for (index, row) in rows.iter_mut().enumerate() {
                // The blank row at the bottom has no delete button, as in the official.
                let blank = flags.add_row && index + 1 == last_index;
                ui.separator();
                ui.row().w_fill().h(35.0).items_center().children(|ui| {
                    if flags.checkbox {
                        if blank {
                            // The trailing placeholder row has nothing to enable
                            // yet, so it shows no checked box.
                            ui.row().w(checkbox_w).h(35.0).children(|_| {});
                        } else {
                            ui.row()
                                .w(checkbox_w)
                                .h(35.0)
                                .justify_center()
                                .items_center()
                                .children(|ui| {
                                    ui.checkbox(&mut row.enabled, "");
                                });
                        }
                        table_divider(ui, &t);
                    }
                    if flags.read_only_key {
                        ui.row()
                            .w(key_w)
                            .h(35.0)
                            .items_center()
                            .px(10.0)
                            .children(|ui| {
                                ui.text(row.key.as_str()).w_fill().truncate();
                            });
                    } else {
                        table_text_cell(ui, Some(key_w), &mut row.key, key_hint);
                    }
                    table_divider(ui, &t);
                    table_text_cell(ui, Some(value_w), &mut row.value, value_hint);
                    if flags.set_var {
                        table_divider(ui, &t);
                        if blank {
                            ui.row().w(set_var_w).h(35.0).children(|_| {});
                        } else {
                            ui.row()
                                .w(set_var_w)
                                .h(35.0)
                                .justify_center()
                                .items_center()
                                .children(|ui| {
                                    if ui
                                        .button("")
                                        .icon(IconName::Braces)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Set as variable"))
                                        .clicked()
                                    {
                                        set_var_row = Some(index);
                                    }
                                });
                        }
                    }
                    if flags.content_type {
                        table_divider(ui, &t);
                        // The type a part goes out with on its own; empty is the
                        // default. Written back only once it changed, so a row the
                        // table merely shows is not an edit.
                        let mut content_type = row.content_type.clone().unwrap_or_default();
                        table_text_cell(ui, Some(content_type_w), &mut content_type, tr("Auto"));
                        if content_type != row.content_type.clone().unwrap_or_default() {
                            row.content_type = (!content_type.is_empty()).then_some(content_type);
                        }
                    }
                    table_divider(ui, &t);
                    let mut description = row.description.clone().unwrap_or_default();
                    table_text_cell(
                        ui,
                        Some(description_w),
                        &mut description,
                        if blank { tr("Description") } else { "" },
                    );
                    row.description = if description.is_empty() {
                        None
                    } else {
                        Some(description)
                    };
                    if flags.delete {
                        table_divider(ui, &t);
                        if blank {
                            ui.row().w(delete_w).h(35.0).children(|_| {});
                        } else {
                            ui.row()
                                .w(delete_w)
                                .h(35.0)
                                .justify_center()
                                .items_center()
                                .children(|ui| {
                                    if ui
                                        .button("")
                                        .icon(IconName::Trash)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Delete"))
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                });
                        }
                    }
                });
            }
        });
    if let Some(index) = remove {
        rows.remove(index);
    }
    if let Some(bulk) = bulk {
        ui.row().w_fill().justify_end().pt(16).pb(4).children(|ui| {
            if ui.button(tr("Bulk Edit")).link().clicked() {
                *bulk = true;
            }
        });
    }
    set_var_row
}

/// The bulk editor of the official app: the pairs as plain text, one
/// `name:value` per line, with a link back to the table.
pub(crate) fn bulk_editor(
    ui: &mut Ui<'_>,
    text: &mut String,
    rows: &mut Vec<KeyValue>,
    parsed_text: &mut String,
    mode: &mut usize,
) {
    ui.row().w_fill().h(200.0).items_start().children(|ui| {
        ui.textarea(text).placeholder("...").multiline(9).w_fill();
    });
    // The text is the source of truth while the bulk editor is open; the
    // rows are rebuilt only when the text changed since the last parse.
    if parsed_text != text {
        let parsed = apicat_core::bulk::parse(text, rows);
        *rows = parsed;
        parsed_text.clone_from(text);
    }
    ui.row().w_fill().justify_end().pt(12).children(|ui| {
        if ui.button(tr("Key/Value Edit")).link().clicked() {
            *mode = 0;
        }
    });
}

/// Removes the blank rows the tables keep at their bottom, so they are
/// neither written to the file nor counted as a change.
pub(crate) fn strip_blank_rows(request: &mut Request) {
    for rows in [
        &mut request.query,
        &mut request.path_params,
        &mut request.headers,
        &mut request.vars_pre,
        &mut request.vars_post,
        // The form bodies use the same table, with the same blank row.
        &mut request.body_form,
    ] {
        while rows
            .last()
            .map(|row| row.key.is_empty() && row.value.is_empty())
            .unwrap_or(false)
        {
            rows.pop();
        }
    }
    // Assertion blank rows also count a bare `eq` as empty, since the
    // operator/operand split turns the empty value into `eq`.
    while request
        .asserts
        .last()
        .map(|row| blank_assertion_row(row))
        .unwrap_or(false)
    {
        request.asserts.pop();
    }
    // The auth form keeps an entry per rendered field of the active mode;
    // entries with an empty value are placeholders, not data, and must
    // neither count as a change nor reach the file.
    request.auth_fields.retain(|field| !field.value.is_empty());
}

/// A blank assertion row: empty expr plus an empty value or a bare `eq`.
/// The operator split renders `""` as `eq`, so the plain key/value emptiness
/// check used by the other tables is not enough here.
fn blank_assertion_row(row: &KeyValue) -> bool {
    row.key.is_empty() && blank_assertion_value(&row.value)
}

/// Whether `current` equals `snapshot` once the blank rows
/// [`strip_blank_rows`] removes are ignored — without cloning either side.
/// The table tails are compared past their blank rows instead.
pub(crate) fn same_after_strip(current: &Request, snapshot: &Request) -> bool {
    fn same_rows(a: &[KeyValue], b: &[KeyValue]) -> bool {
        let mut n = a.len();
        while n > 0 && a[n - 1].key.is_empty() && a[n - 1].value.is_empty() {
            n -= 1;
        }
        n == b.len() && a[..n] == b[..n]
    }
    fn same_asserts(a: &[KeyValue], b: &[KeyValue]) -> bool {
        let mut n = a.len();
        while n > 0 && blank_assertion_row(&a[n - 1]) {
            n -= 1;
        }
        n == b.len() && a[..n] == b[..n]
    }
    // strip_blank_rows keeps only the auth fields with a value.
    fn same_auth_fields(a: &[KeyValue], b: &[KeyValue]) -> bool {
        let kept: Vec<&KeyValue> = a.iter().filter(|field| !field.value.is_empty()).collect();
        kept.len() == b.len()
            && kept
                .iter()
                .zip(b.iter())
                .all(|(field, saved)| *field == saved)
    }
    current.name == snapshot.name
        && current.seq == snapshot.seq
        && current.kind == snapshot.kind
        && current.method == snapshot.method
        && current.url == snapshot.url
        && current.ws_messages == snapshot.ws_messages
        && current.body_kind == snapshot.body_kind
        && current.body_text == snapshot.body_text
        && same_rows(&current.body_form, &snapshot.body_form)
        && current.auth_mode == snapshot.auth_mode
        && same_auth_fields(&current.auth_fields, &snapshot.auth_fields)
        && same_rows(&current.query, &snapshot.query)
        && same_rows(&current.path_params, &snapshot.path_params)
        && same_rows(&current.headers, &snapshot.headers)
        && same_rows(&current.vars_pre, &snapshot.vars_pre)
        && same_rows(&current.vars_post, &snapshot.vars_post)
        && same_asserts(&current.asserts, &snapshot.asserts)
        && current.script_pre == snapshot.script_pre
        && current.script_post == snapshot.script_post
        && current.tests == snapshot.tests
        && current.docs == snapshot.docs
        && current.tags == snapshot.tags
        && current.timeout_ms == snapshot.timeout_ms
        && current.keep_alive_ms == snapshot.keep_alive_ms
        && current.max_redirects == snapshot.max_redirects
        && current.follow_redirects == snapshot.follow_redirects
        && current.verify_tls == snapshot.verify_tls
        && current.encode_url == snapshot.encode_url
        && current.extra_auth == snapshot.extra_auth
        && current.extra_bodies == snapshot.extra_bodies
        && current.extra_yml == snapshot.extra_yml
        && current.examples == snapshot.examples
}

/// An assertion value that carries no assertion at all.
fn blank_assertion_value(value: &str) -> bool {
    matches!(
        apicat_core::assertion::Operator::parse(value),
        (apicat_core::assertion::Operator::Eq, "")
    )
}

/// The assert table with an Expr / Operator / Value / Description layout,
/// matching the official tab. The operator lives inside the stored value
/// (`eq 200`), so it is split for display and rejoined on write.
pub(crate) fn assert_table(ui: &mut Ui<'_>, rows: &mut Vec<KeyValue>) {
    let t = ui.theme();
    // The official table always keeps one blank row at the bottom.
    let blank = rows.last().map(blank_assertion_row).unwrap_or(false);
    if !blank {
        rows.push(KeyValue::new("", ""));
    }
    let last_index = rows.len();
    let checkbox_w = 25.0;
    let expr_w = 104.0;
    let operator_w = 120.0;
    let description_w = 112.0;
    let delete_w = 57.0;
    let dividers = 5.0;
    let total_width = (ui.available_width() - 2.0).max(260.0);
    let value_w =
        (total_width - checkbox_w - expr_w - operator_w - description_w - delete_w - dividers)
            .max(80.0);
    let header_bg = table_header_bg(&t);
    let operators = apicat_core::assertion::Operator::ALL;
    let operator_labels: Vec<(usize, &str)> = operators
        .iter()
        .enumerate()
        .map(|(index, candidate)| {
            let label = match candidate {
                apicat_core::assertion::Operator::Eq => "equals",
                apicat_core::assertion::Operator::Neq => "notEquals",
                other => other.as_str(),
            };
            (index, label)
        })
        .collect();
    let mut remove = None;
    ui.column()
        .w_fill()
        .border(1, t.border)
        .rounded(t.radius_lg)
        .children(|ui| {
            ui.row()
                .w_fill()
                .h(35.0)
                .items_center()
                .bg(header_bg)
                .children(|ui| {
                    ui.row().w(checkbox_w).h(35.0).children(|_| {});
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(expr_w), tr("Expr"), &t);
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(operator_w), tr("Operator"), &t);
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(value_w), tr("Value"), &t);
                    table_divider(ui, &t);
                    table_header_cell(ui, Some(description_w), tr("Description"), &t);
                    table_divider(ui, &t);
                    ui.row().w(delete_w).h(35.0).children(|_| {});
                });
            for (index, row) in rows.iter_mut().enumerate() {
                let is_blank = index + 1 == last_index;
                // Split "eq 200" into operator and operand; unknown first words and
                // bare values mean "eq", as in the official parser.
                let (current, operand) = {
                    let (operator, operand) = apicat_core::assertion::Operator::parse(&row.value);
                    (operator.as_str().to_string(), operand.to_string())
                };
                let mut operator = current;
                let mut operand = operand;
                let mut description = row.description.clone().unwrap_or_default();
                ui.separator();
                let mut unary = false;
                ui.row().w_fill().h(35.0).items_center().children(|ui| {
                    if is_blank {
                        // The trailing placeholder row has nothing to enable yet.
                        ui.row().w(checkbox_w).h(35.0).children(|_| {});
                    } else {
                        ui.row()
                            .w(checkbox_w)
                            .h(35.0)
                            .justify_center()
                            .items_center()
                            .children(|ui| {
                                ui.checkbox(&mut row.enabled, "");
                            });
                    }
                    table_divider(ui, &t);
                    table_text_cell(ui, Some(expr_w), &mut row.key, tr("Expr"));
                    table_divider(ui, &t);
                    ui.row()
                        .w(operator_w)
                        .h(35.0)
                        .items_center()
                        .px(4.0)
                        .children(|ui| {
                            let mut operator_index = operators
                                .iter()
                                .position(|candidate| candidate.as_str() == operator)
                                .unwrap_or(0);
                            if ui
                                .select(&mut operator_index, &operator_labels)
                                .w_fill()
                                .changed()
                            {
                                operator = operators[operator_index].as_str().to_string();
                            }
                            unary = operators[operator_index].is_unary();
                        });
                    table_divider(ui, &t);
                    table_text_cell_when(ui, Some(value_w), &mut operand, tr("Value"), unary);
                    table_divider(ui, &t);
                    table_text_cell(
                        ui,
                        Some(description_w),
                        &mut description,
                        if is_blank { tr("Description") } else { "" },
                    );
                    table_divider(ui, &t);
                    if is_blank {
                        ui.row().w(delete_w).h(35.0).children(|_| {});
                    } else {
                        ui.row()
                            .w(delete_w)
                            .h(35.0)
                            .justify_center()
                            .items_center()
                            .children(|ui| {
                                if ui
                                    .button("")
                                    .icon(IconName::Trash)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Delete"))
                                    .clicked()
                                {
                                    remove = Some(index);
                                }
                            });
                    }
                });
                // Rejoin the operator and operand for storage; unary operators carry
                // no operand, so anything typed there is dropped.
                let joined = match apicat_core::assertion::Operator::ALL
                    .iter()
                    .find(|candidate| candidate.as_str() == operator)
                {
                    Some(candidate) => candidate.join(&operand),
                    None => format!("{operator} {operand}"),
                };
                // A row that stays blank through the rejoin keeps its empty value:
                // writing back `eq` would defeat the blank-row check above and add
                // a row every frame. Picking another operator or typing a value
                // still makes the row meaningful and gets stored.
                if !blank_assertion_row(row) || !blank_assertion_value(&joined) {
                    row.value = joined;
                }
                row.description = if description.is_empty() {
                    None
                } else {
                    Some(description)
                };
            }
        });
    if let Some(index) = remove {
        rows.remove(index);
    }
}

/// Collection network settings: proxy, client certificates and cookies.
pub(crate) fn auth_field_mut<'a>(fields: &'a mut Vec<KeyValue>, key: &str) -> &'a mut String {
    let index = fields
        .iter()
        .position(|field| field.key.eq_ignore_ascii_case(key));
    let index = match index {
        Some(index) => index,
        None => {
            fields.push(KeyValue::new(key, ""));
            fields.len() - 1
        }
    };
    &mut fields[index].value
}

/// Whether pasted URL text starts a cURL command, matching the official
/// `/^\s*curl\s/i` paste check.
fn looks_like_curl(text: &str) -> bool {
    let trimmed = text.trim_start();
    trimmed
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("curl"))
        && trimmed
            .as_bytes()
            .get(4)
            .is_some_and(|byte| byte.is_ascii_whitespace())
}

/// The method badge, URL field and send controls. Sits above both the
/// request and response panes and spans the full window width, as in the
/// official app.
pub(crate) fn url_bar(ui: &mut Ui<'_>, editor: &mut Editor) -> EditorAction {
    let mut action = EditorAction::None;
    let t = ui.theme();
    let send_label = tr("Send");
    let small_font = cpui::Font::ui(t.font_size_sm);
    let medium_font = cpui::Font::ui(t.font_size);
    // Official SendButton stretches to the URL group height (2.1rem) and has a
    // 4.1rem minimum width. CPUI's medium button is 32px tall (matching the
    // 32px URL group below) with 1.75 * spacing horizontal padding.
    let send_w = (ui.font_system().measure(medium_font, send_label).ceil() + 28.0).max(66.0);
    let actions_w = 64.0;
    // A WebSocket request has no HTTP method: the badge is a static WS, the
    // connection opens and closes from its own button, and Send sends the
    // selected saved message (connecting first when needed), as the official
    // URL bar does.
    if editor.request.is_websocket() {
        let ws_w = (ui.font_system().measure(small_font, "WS").ceil() + 20.0).max(40.0);
        let open = editor.ws.session.is_some();
        let connecting = editor.ws.connecting;
        ui.column().w_fill().px(16).pt(12).pb(16).children(|ui| {
            // The URL input group takes the room left by the Send button;
            // CPUI's fill sizing shares it without measuring the pane.
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.column()
                    .w_fill()
                    .h(32)
                    .bg(t.background)
                    .border(1, t.border)
                    .rounded(t.radius_lg)
                    .overflow_hidden()
                    .children(|ui| {
                        ui.row()
                            .w_fill()
                            .h(if open { 28.0 } else { 30.0 })
                            .items_center()
                            .children(|ui| {
                                ui.row()
                                    .w(ws_w)
                                    .h_fill()
                                    .items_center()
                                    .justify_center()
                                    .children(|ui| {
                                        ui.text("WS")
                                            .text_sm()
                                            .font_bold()
                                            .text_color(method_color(&t, "WS"));
                                    });
                                let (url_resp, row_resp) = ui
                                    .row()
                                    .w_fill()
                                    .h_fill()
                                    .items_center()
                                    .children_with_response(|ui| {
                                        ui.text_input(&mut editor.request.url)
                                            .placeholder("ws://localhost:8080 or wss://example.com")
                                            .unframed()
                                            .w_fill()
                                            .response()
                                    });
                                if row_resp.clicked() {
                                    ui.focus(&url_resp);
                                }
                                let submitted = url_resp.submitted();
                                if editor.request.url.trim().len() != editor.request.url.len() {
                                    let trimmed = editor.request.url.trim().to_string();
                                    editor.request.url = trimmed;
                                }
                                ui.row()
                                    .w(actions_w)
                                    .h_fill()
                                    .items_center()
                                    .justify_end()
                                    .pr(6)
                                    .gap(6)
                                    .children(|ui| {
                                        if ui
                                            .button("")
                                            .icon(IconName::Save)
                                            .icon_only()
                                            .ghost()
                                            .small()
                                            .tooltip(tr("Save"))
                                            .disabled(!editor.dirty())
                                            .clicked()
                                        {
                                            action = EditorAction::Save;
                                        }
                                        let tooltip = if connecting {
                                            tr("Connecting...")
                                        } else if open {
                                            tr("Close Connection")
                                        } else {
                                            tr("Connect")
                                        };
                                        let next = if open {
                                            EditorAction::DisconnectWs
                                        } else {
                                            EditorAction::ConnectWs
                                        };
                                        if ui
                                            .button("")
                                            .icon(if open {
                                                IconName::Unlink
                                            } else {
                                                IconName::Link
                                            })
                                            .icon_only()
                                            .ghost()
                                            .small()
                                            .tooltip(tooltip)
                                            .disabled(connecting)
                                            .clicked()
                                        {
                                            action = next;
                                        }
                                    });
                                if submitted && !connecting {
                                    action = EditorAction::Send;
                                }
                            });
                        if open {
                            // Official connection-status-strip: a 2px green
                            // line along the bottom of the URL group while
                            // the socket is open.
                            ui.row().w_fill().h(2.0).bg(t.success).children(|_| {});
                        }
                    });
                if ui
                    .button(send_label)
                    .primary()
                    .w(send_w)
                    .disabled(connecting)
                    .clicked()
                {
                    action = EditorAction::Send;
                }
            });
        });
        return action;
    }
    let method_font = small_font;
    let method_w = if editor.method_custom {
        let previous_w = ui
            .font_system()
            .measure(method_font, &editor.method_previous)
            .ceil()
            + 16.0;
        let shown = if editor.method_input.is_empty() {
            "M"
        } else {
            &editor.method_input
        };
        let current_w = ui.font_system().measure(method_font, shown).ceil() + 16.0;
        current_w.max(previous_w).clamp(44.0, 132.0)
    } else {
        (ui.font_system()
            .measure(method_font, &editor.request.method)
            .ceil()
            + 16.0
            + 4.0)
            .max(48.0)
    };
    let method_color = method_color(&t, &editor.request.method);
    ui.column().w_fill().px(16).pt(12).pb(16).children(|ui| {
        // The URL input group takes the room left by the Send button;
        // CPUI's fill sizing shares it without measuring the pane.
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            ui.row()
                .w_fill()
                .h(32)
                .items_center()
                .bg(t.background)
                .border(1, t.border)
                .rounded(t.radius_lg)
                .overflow_hidden()
                .children(|ui| {
                    if editor.method_custom {
                        let (input_resp, _) = ui
                            .row()
                            .w(method_w)
                            .h_fill()
                            .items_center()
                            .pl(10)
                            .pr(8)
                            .children_with_response(|ui| {
                                ui.text_input(&mut editor.method_input)
                                    .unframed()
                                    .small()
                                    .w_fill()
                                    .response()
                            });
                        if editor.method_focus {
                            ui.focus(&input_resp);
                            editor.method_focus = false;
                        }
                        if input_resp.changed() {
                            let upper = editor.method_input.to_uppercase();
                            if upper != editor.method_input {
                                editor.method_input = upper;
                            }
                        }
                        let escape = ui.key_pressed_on(&input_resp, Key::Escape);
                        if escape {
                            editor.request.method = std::mem::take(&mut editor.method_previous);
                            editor.method_custom = false;
                            editor.method_input.clear();
                        } else if input_resp.submitted() {
                            let value = editor.method_input.trim().to_uppercase();
                            editor.request.method = if value.is_empty() {
                                "GET".to_string()
                            } else {
                                value
                            };
                            editor.method_custom = false;
                            editor.method_input.clear();
                        } else if input_resp.lost_focus() && editor.method_custom {
                            let value = editor.method_input.trim().to_uppercase();
                            editor.request.method = if value.is_empty() {
                                std::mem::take(&mut editor.method_previous)
                            } else {
                                value
                            };
                            editor.method_custom = false;
                            editor.method_input.clear();
                        }
                    } else {
                        // Method selector: 12px colored label, 2px margin and
                        // 8px side padding, hover tinted by its own color; the
                        // main URL bar hides the caret like the official one.
                        let method_name = editor.request.method.clone();
                        let (((), method_trigger), _) = ui
                            .row()
                            .w(method_w)
                            .h_fill()
                            .items_center()
                            .px(2)
                            .children_with_response(|ui| {
                                ui.row()
                                    .h(28)
                                    .px(8)
                                    .items_center()
                                    .rounded(t.radius)
                                    .hover(move |style| style.bg(method_color.alpha(0.15)))
                                    .children_with_response(|ui| {
                                        ui.text(method_name.as_str())
                                            .text_sm()
                                            .font_bold()
                                            .text_color(method_color);
                                    })
                            });
                        ui.dropdown_menu(&method_trigger).children(|ui| {
                            for method in METHODS {
                                let selected = method.eq_ignore_ascii_case(&editor.request.method);
                                if ui
                                    .menu_item(method)
                                    .when(selected, |item| item.icon(IconName::Check))
                                    .clicked()
                                {
                                    editor.request.method = method.to_string();
                                    editor.method_custom = false;
                                }
                            }
                            if ui.menu_item(tr("+ Add Custom")).clicked() {
                                editor.method_previous = editor.request.method.clone();
                                editor.method_input.clear();
                                editor.request.method.clear();
                                editor.method_custom = true;
                                editor.method_focus = true;
                            }
                        });
                    }
                    let (url_resp, row_resp) = ui
                        .row()
                        .w_fill()
                        .h_fill()
                        .items_center()
                        .children_with_response(|ui| {
                            ui.text_input(&mut editor.request.url)
                                .placeholder("Enter URL or paste a cURL request")
                                .unframed()
                                .w_fill()
                                .response()
                        });
                    if row_resp.clicked() {
                        ui.focus(&url_resp);
                    }
                    let submitted = url_resp.submitted();
                    // Pasting a cURL command into the URL bar imports it
                    // into the open request, as the official QueryUrl paste
                    // handler does (method, URL, headers, body and auth).
                    if url_resp.pasted() && looks_like_curl(&editor.request.url) {
                        let command = editor.request.url.clone();
                        match apicat_core::curl::parse_curl(&command) {
                            Some(parsed) => {
                                editor.request.url = parsed.url;
                                editor.request.method = parsed.method;
                                if !parsed.headers.is_empty() {
                                    editor.request.headers = parsed.headers;
                                }
                                editor.request.body_kind = parsed.body_kind;
                                editor.request.body_text = parsed.body_text;
                                editor.request.body_form = parsed.body_form;
                                if parsed.auth_mode != AuthMode::None
                                    || !parsed.auth_fields.is_empty()
                                {
                                    editor.request.auth_mode = parsed.auth_mode;
                                    editor.request.auth_fields = parsed.auth_fields;
                                }
                                action = EditorAction::CurlResult(true);
                            }
                            None => {
                                editor.request.url = editor.url_sync.clone();
                                action = EditorAction::CurlResult(false);
                            }
                        }
                    }
                    if editor.request.url.trim().len() != editor.request.url.len() {
                        let trimmed = editor.request.url.trim().to_string();
                        editor.request.url = trimmed;
                    }
                    ui.row()
                        .w(actions_w)
                        .h_fill()
                        .items_center()
                        .justify_end()
                        .pr(6)
                        .gap(6)
                        .children(|ui| {
                            // The official URL bar has a </> button that opens
                            // Generate Code.
                            if ui
                                .button("")
                                .icon(IconName::Code)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Generate Code"))
                                .clicked()
                            {
                                action = if editor.request.url.trim().is_empty() {
                                    EditorAction::MissingUrl
                                } else {
                                    EditorAction::GenerateCode
                                };
                            }
                            if ui
                                .button("")
                                .icon(IconName::Save)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Save"))
                                .disabled(!editor.dirty())
                                .clicked()
                            {
                                action = EditorAction::Save;
                            }
                        });
                    if submitted {
                        action = EditorAction::Send;
                    }
                });
            if ui.button(send_label).primary().w(send_w).clicked() {
                action = EditorAction::Send;
            }
        });
    });
    action
}

/// Reads the enabled query rows of a URL, claiming the existing rows by
/// name+value, then name, then value so their descriptions survive, and
/// keeps disabled rows after them, as the official `requestUrlChanged`
/// reducer does.
fn query_rows_from_url(url: &str, existing: &[KeyValue]) -> Vec<KeyValue> {
    let (_, query) = apicat_core::urls::split_on_first_outside_templates(url, '?');
    let parsed = apicat_core::urls::parse_query_params(query, true);
    let mut claimed = vec![false; existing.len()];
    let mut matched: Vec<Option<usize>> = vec![None; parsed.len()];
    // The three official tiers, so duplicate names claim rows one by one.
    let tiers: [&dyn Fn(&KeyValue, &str, &str) -> bool; 3] = [
        &|row, name, value| row.key == name && row.value == value,
        &|row, name, _| row.key == name,
        &|row, _, value| row.value == value,
    ];
    for tier in tiers {
        for (index, (name, value)) in parsed.iter().enumerate() {
            if matched[index].is_some() {
                continue;
            }
            let value_text = value.clone().unwrap_or_default();
            if let Some(found) = existing.iter().enumerate().position(|(row_index, row)| {
                !claimed[row_index] && row.enabled && tier(row, name, &value_text)
            }) {
                claimed[found] = true;
                matched[index] = Some(found);
            }
        }
    }
    let mut rows: Vec<KeyValue> = parsed
        .iter()
        .enumerate()
        .map(|(index, (name, value))| {
            let description = matched[index].and_then(|row| existing[row].description.clone());
            let mut row = KeyValue::new(name.clone(), value.clone().unwrap_or_default());
            row.description = description;
            row
        })
        .collect();
    for row in existing {
        if !row.enabled && !(row.key.is_empty() && row.value.is_empty()) {
            rows.push(row.clone());
        }
    }
    rows
}

/// Keeps the URL and the query/path tables in step, as the official editor
/// does: editing the URL rebuilds the tables, and editing the query table
/// rebuilds the URL query (the path table never rewrites the URL; its values
/// are substituted at send time).
/// One row of the official "Inherited & Runtime Headers" view: a header the
/// request inherits from the collection or a folder, or one the runtime adds
/// on the wire (whose omit checkbox writes the request's `omitHeaders`).
#[derive(Debug, Clone)]
pub(crate) struct AdditionalHeaderRow {
    pub name: String,
    pub value: String,
    /// The collection or folder a header is inherited from; `None` for the
    /// runtime defaults.
    pub source: Option<String>,
    pub default: bool,
    pub omittable: bool,
    /// A `tr()` key describing a runtime default header.
    pub note: &'static str,
    pub enabled: bool,
}

/// Builds the additional-header rows the official Headers tab shows when
/// "Show Additional Headers" is on. Effective headers follow the official
/// precedence: a request header claims its name, the nearest folder's header
/// claims it over the collection's, and runtime defaults only show for names
/// nothing else claims.
pub(crate) fn additional_headers(
    collection: &Collection,
    path: &std::path::Path,
    request: &Request,
    http_version: &str,
) -> Vec<AdditionalHeaderRow> {
    let mut claimed: std::collections::HashSet<String> = request
        .headers
        .iter()
        .filter(|row| row.enabled && !row.key.trim().is_empty())
        .map(|row| row.key.trim().to_ascii_lowercase())
        .collect();
    let mut sources: Vec<(String, &[KeyValue])> = vec![(
        collection.name().to_string(),
        &collection.defaults.headers[..],
    )];
    for defaults in collection.defaults_for(path) {
        sources.push((defaults.name.clone(), &defaults.headers[..]));
    }
    let mut per_source: Vec<Vec<AdditionalHeaderRow>> = vec![Vec::new(); sources.len()];
    for index in (0..sources.len()).rev() {
        let (source, headers) = &sources[index];
        let mut effective: Vec<(String, &KeyValue)> = Vec::new();
        for header in headers.iter() {
            let name = header.key.trim();
            if !header.enabled || name.is_empty() {
                continue;
            }
            let key = name.to_ascii_lowercase();
            if claimed.contains(&key) {
                continue;
            }
            if let Some(existing) = effective.iter_mut().find(|(entry, _)| *entry == key) {
                existing.1 = header;
            } else {
                effective.push((key, header));
            }
        }
        for (key, header) in &effective {
            claimed.insert(key.clone());
            per_source[index].push(AdditionalHeaderRow {
                name: header.key.trim().to_string(),
                value: header.value.clone(),
                source: Some(source.clone()),
                default: false,
                omittable: false,
                note: "",
                enabled: true,
            });
        }
    }
    let mut rows: Vec<AdditionalHeaderRow> = per_source.into_iter().flatten().collect();
    let omitted: std::collections::HashSet<String> = request
        .omit_headers
        .iter()
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let version = http_version.trim().to_ascii_lowercase();
    let http2 = version == "2" || version == "http2" || version == "http/2";
    let auto = version == "auto";
    let defaults: &[(&str, &str, bool)] = &[
        (
            "User-Agent",
            concat!("bruno-runtime/", env!("CARGO_PKG_VERSION")),
            true,
        ),
        ("Accept", "application/json, text/plain, */*", true),
        ("Accept-Encoding", "gzip, compress, deflate, br", true),
        ("Connection", "keep-alive", true),
        ("Host", "<derived from request URL>", false),
    ];
    for (name, value, omittable) in defaults {
        let shown_name = if http2 && *name == "Host" {
            ":authority"
        } else {
            *name
        };
        if http2 && *name == "Connection" {
            continue;
        }
        let key = shown_name.to_ascii_lowercase();
        if claimed.contains(&key) || claimed.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        let note = if auto && *name == "Connection" {
            "Not sent if HTTP/2 is negotiated (forbidden in HTTP/2)"
        } else if auto && *name == "Host" {
            "Sent as :authority if HTTP/2 is negotiated"
        } else if *omittable {
            "Automatically added at runtime"
        } else {
            "Automatically added at runtime. Required by HTTP, cannot be omitted"
        };
        rows.push(AdditionalHeaderRow {
            name: shown_name.to_string(),
            value: value.to_string(),
            source: None,
            default: true,
            omittable: *omittable,
            note,
            enabled: !omitted.contains(&key) && !omitted.contains(&name.to_ascii_lowercase()),
        });
    }
    rows
}

/// Writes the official runtime-default omit switch for a header name.
fn set_header_omitted(omit_headers: &mut Vec<String>, name: &str, enabled: bool) {
    let lower = name.to_ascii_lowercase();
    omit_headers.retain(|existing| existing.trim().to_ascii_lowercase() != lower);
    if !enabled {
        omit_headers.push(name.to_string());
    }
}

/// Whether two tables hold the same rows once the trailing placeholder row
/// the editors add at the bottom is ignored.
fn same_rows_ignoring_blank(a: &[KeyValue], b: &[KeyValue]) -> bool {
    fn trimmed_len(rows: &[KeyValue]) -> usize {
        let mut n = rows.len();
        while n > 0 && rows[n - 1].key.is_empty() && rows[n - 1].value.is_empty() {
            n -= 1;
        }
        n
    }
    let a_len = trimmed_len(a);
    let b_len = trimmed_len(b);
    a_len == b_len && a[..a_len] == b[..b_len]
}

pub(crate) fn sync_url_and_query(editor: &mut Editor) {
    if editor.request.is_websocket() {
        editor.url_sync = editor.request.url.clone();
        editor.query_sync = editor.request.query.clone();
        return;
    }
    if editor.request.url != editor.url_sync {
        let url = editor.request.url.clone();
        editor.request.query = query_rows_from_url(&url, &editor.request.query);
        editor.request.path_params =
            apicat_core::urls::sync_path_param_rows(&url, &editor.request.path_params);
        editor.url_sync = editor.request.url.clone();
        editor.query_sync = editor.request.query.clone();
    } else if !same_rows_ignoring_blank(&editor.request.query, &editor.query_sync) {
        editor.request.url =
            apicat_core::urls::url_with_query_rows(&editor.request.url, &editor.request.query);
        editor.url_sync = editor.request.url.clone();
        editor.query_sync = editor.request.query.clone();
    }
}

pub(crate) fn request_panel(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    code_rows: u32,
    find_want: bool,
    inherited_auth: Option<(String, String)>,
    inherited_has_auth: bool,
    inherited_timeout: u64,
    additional_headers: &[AdditionalHeaderRow],
) -> EditorAction {
    sync_url_and_query(editor);
    // The Params and Headers tables report their Set-as-variable clicks here:
    // (row index, table: 0 = query, 1 = headers).
    let mut set_var_action: Option<(usize, u8)> = None;
    // The Examples tab reports the example whose Try button fired.
    let mut try_example_action: Option<usize> = None;
    // The Message tab of a WebSocket request reports its own actions.
    let mut ws_action = EditorAction::None;
    // The auth tab's Inherit panel reports the collection-settings link.
    let mut open_collection_settings = false;
    // Official RequestTabPanel: the request pane content has px-4 horizontal
    // padding, a 1rem gap under the tab strip and 1rem along the bottom.
    ui.column().w_fill().h_fill().gap(16).px(16).pb(16).children(|ui| {
        let tabs = request_tabs(&editor.request, inherited_has_auth);
        // The body type dropdown sits at the right end of the tab row, as in
        // the official pane. The tab strip gets the rest of the width so the
        // dropdown is never pushed out of view. Docs sits inline; only App and
        // Settings overflow.
        let tab = editor.tab;
        if tab == 1 && !editor.request.is_websocket() {
            let body_kind = &mut editor.request.body_kind;
            let body_text = &mut editor.request.body_text;
            let available = ui.available_width();
            // The mode selector's width varies with its label ("No Body" up to
            // "Form URL Encoded"); reserve that plus Prettify when it shows.
            let prettify = if matches!(*body_kind, BodyKind::Json | BodyKind::Xml) {
                62.0
            } else {
                0.0
            };
            let reserve = body_kind.label().chars().count() as f32 * 7.0 + 56.0 + prettify;
            // Fit the inline tabs to the room left beside the mode selector;
            // the rest live under ">>", and the active tab stays in view.
            let inline = fit_tab_count(ui, &tabs, reserve);
            ui.row().w_fill().items_center().gap(4).children(|ui| {
                ui.column()
                    .w((available - reserve).max(200.0))
                    .children(|ui| {
                        overflow_tabs(ui, &mut editor.tab, &tabs, inline, |_ui| {});
                    });
                body_kind_dropdown(ui, body_kind);
                // The official mode selector puts Prettify beside it for the
                // raw JSON and XML bodies.
                if matches!(*body_kind, BodyKind::Json | BodyKind::Xml)
                    && ui.button(tr("Prettify")).small().ghost().clicked()
                {
                    prettify_body(*body_kind, body_text);
                }
            });
        } else if editor.tab == 8 {
            // The official Docs tab puts the Edit/Preview switch at the end of
            // the tab row instead of using a sub-tab strip.
            let inline = fit_tab_count(ui, &tabs, 150.0);
            overflow_tabs(ui, &mut editor.tab, &tabs, inline, |ui| {
                docs_toggle(ui, &mut editor.docs_preview)
            });
        } else {
            let inline = fit_tab_count(ui, &tabs, 0.0);
            overflow_tabs(ui, &mut editor.tab, &tabs, inline, |_ui| {});
        }
        ui.scroll()
            .w_fill()
            .h_fill()
            .children(|ui| match editor.tab {
                0 => {
                    // The official Params tab titles the two tables "Query" and
                    // "Path" and puts "Bulk Edit" on the right of the first one.
                    ui.text(tr("Query")).text_size(11.0).muted().mb(12);
                    if editor.bulk_edit == 1 {
                        bulk_editor(
                            ui,
                            &mut editor.bulk_text,
                            &mut editor.request.query,
                            &mut editor.bulk_parsed,
                            &mut editor.bulk_edit,
                        );
                    } else {
                        let mut bulk = false;
                        let set_var = kv_table_with(
                            ui,
                            &mut editor.request.query,
                            tr("Name"),
                            tr("Value"),
                            Some(&mut bulk),
                            TableFlags {
                                set_var: true,
                                ..TableFlags::default()
                            },
                        );
                        if bulk {
                            editor.bulk_edit = 1;
                            editor.bulk_text = apicat_core::bulk::serialize(&editor.request.query);
                            editor.bulk_parsed = editor.bulk_text.clone();
                        }
                        if let Some(row) = set_var {
                            set_var_action = Some((row, 0));
                        }
                    }
                    ui.row().w_fill().gap(4).items_center().mt(12).mb(12).children(|ui| {
                        ui.text(tr("Path")).text_size(11.0).muted();
                        if ui
                            .button("")
                            .icon(IconName::Help)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Path variables are automatically added whenever the :name template is used in the URL. For example: https://example.com/v1/users/:id"))
                            .clicked()
                        {}
                    });
                    // The official app shows the path table only when it has rows.
                    if !editor.request.path_params.is_empty() {
                        let _ = kv_table_with(
                            ui,
                            &mut editor.request.path_params,
                            tr("Name"),
                            tr("Value"),
                            None,
                            TableFlags {
                                checkbox: false,
                                delete: false,
                                add_row: false,
                                set_var: false,
                                read_only_key: true,
                                ..TableFlags::default()
                            },
                        );
                    }
                }
                1 => {
                    if editor.request.is_websocket() {
                        ws_action = crate::ws::ws_messages_tab(ui, editor, code_rows, find_want);
                    } else {
                        body_tab(ui, editor, code_rows, find_want);
                    }
                }
                2 => {
                    // The official Headers tab: an optional "Inherited &
                    // Runtime Headers" section above the request headers, with
                    // the Show/Hide Additional Headers toggle at the bottom.
                    let ws_request = editor.request.is_websocket();
                    let show_additional =
                        !ws_request && editor.show_additional_headers && editor.bulk_edit != 2;
                    if show_additional {
                        let inherited_count = additional_headers.len();
                        let expanded = editor.inherited_headers_expanded;
                        let label = format!(
                            "{} ({})",
                            tr("Inherited & Runtime Headers"),
                            inherited_count
                        );
                        let mut header = ui.button(label).small().ghost();
                        if expanded {
                            header = header.icon(IconName::ChevronDown);
                        } else {
                            header = header.icon(IconName::ChevronRight);
                        }
                        if header.clicked() {
                            editor.inherited_headers_expanded = !expanded;
                        }
                        if expanded {
                            let mut omit_toggle: Option<(String, bool)> = None;
                            for row in additional_headers {
                                let t = ui.theme();
                                ui.row().w_fill().gap(6).items_center().children(|ui| {
                                    let mut on = row.enabled;
                                    if ui
                                        .checkbox(&mut on, "")
                                        .disabled(row.source.is_some() || !row.omittable)
                                        .changed()
                                        && row.default
                                        && row.omittable
                                    {
                                        omit_toggle = Some((row.name.clone(), on));
                                    }
                                    ui.text(row.name.as_str()).mono().text_sm().w(160);
                                    ui.text(row.value.as_str())
                                        .mono()
                                        .text_sm()
                                        .muted()
                                        .w_fill();
                                    let source = match row.source.as_deref() {
                                        Some(source) => source,
                                        None => tr(row.note),
                                    };
                                    if !source.is_empty() {
                                        ui.text(source)
                                            .text_sm()
                                            .muted()
                                            .text_color(t.muted_foreground);
                                    }
                                });
                            }
                            if let Some((name, enabled)) = omit_toggle {
                                set_header_omitted(
                                    &mut editor.request.omit_headers,
                                    &name,
                                    enabled,
                                );
                            }
                        }
                        let request_count = editor.request.headers.len();
                        let request_expanded = editor.request_headers_expanded;
                        let label = format!("{} ({})", tr("Request Headers"), request_count);
                        let mut header = ui.button(label).small().ghost();
                        if request_expanded {
                            header = header.icon(IconName::ChevronDown);
                        } else {
                            header = header.icon(IconName::ChevronRight);
                        }
                        if header.clicked() {
                            editor.request_headers_expanded = !request_expanded;
                        }
                        if !request_expanded {
                            // The request table stays hidden; only its header
                            // section is shown, as in the official table.
                        } else if editor.bulk_edit == 2 {
                            bulk_editor(
                                ui,
                                &mut editor.bulk_text,
                                &mut editor.request.headers,
                                &mut editor.bulk_parsed,
                                &mut editor.bulk_edit,
                            );
                        } else {
                            let set_var = kv_table_with(
                                ui,
                                &mut editor.request.headers,
                                tr("Name"),
                                tr("Value"),
                                None,
                                TableFlags {
                                    set_var: true,
                                    ..TableFlags::default()
                                },
                            );
                            if let Some(row) = set_var {
                                set_var_action = Some((row, 1));
                            }
                        }
                    } else if editor.bulk_edit == 2 {
                        bulk_editor(
                            ui,
                            &mut editor.bulk_text,
                            &mut editor.request.headers,
                            &mut editor.bulk_parsed,
                            &mut editor.bulk_edit,
                        );
                    } else {
                        let set_var = kv_table_with(
                            ui,
                            &mut editor.request.headers,
                            tr("Name"),
                            tr("Value"),
                            None,
                            TableFlags {
                                set_var: true,
                                ..TableFlags::default()
                            },
                        );
                        if let Some(row) = set_var {
                            set_var_action = Some((row, 1));
                        }
                    }
                    if editor.bulk_edit != 2 {
                        ui.row().w_fill().items_center().pt(16).pb(4).children(|ui| {
                            if !ws_request {
                                let label = if editor.show_additional_headers {
                                    tr("Hide Additional Headers").to_string()
                                } else {
                                    trf(
                                        "Show Additional Headers ({count})",
                                        &[("count", &additional_headers.len().to_string())],
                                    )
                                };
                                if ui
                                    .button(label)
                                    .small()
                                    .ghost()
                                    .icon(if editor.show_additional_headers {
                                        IconName::EyeOff
                                    } else {
                                        IconName::Eye
                                    })
                                    .clicked()
                                {
                                    editor.show_additional_headers =
                                        !editor.show_additional_headers;
                                }
                            }
                            ui.spacer();
                            if ui.button(tr("Bulk Edit")).link().clicked() {
                                editor.bulk_edit = 2;
                                editor.bulk_text =
                                    apicat_core::bulk::serialize(&editor.request.headers);
                                editor.bulk_parsed = editor.bulk_text.clone();
                            }
                        });
                    }
                }
                3 => {
                    if auth_tab(ui, editor, inherited_auth.clone()) {
                        open_collection_settings = true;
                    }
                }
                4 => {
                    // Two tables like the official Vars tab: values on pre request,
                    // expressions on post response, each under its own section
                    // title with 12px spacing (no filler pushing the second down).
                    ui.text(tr("Pre Request")).text_size(11.0).muted().mb(12);
                    kv_table(ui, &mut editor.request.vars_pre, tr("Name"), tr("Value"));
                    ui.text(tr("Post Response"))
                        .text_size(11.0)
                        .muted()
                        .mt(12)
                        .mb(12);
                    kv_table(ui, &mut editor.request.vars_post, tr("Name"), tr("Expr"));
                }
                5 => {
                    // Pre/post scripts as a sub-tab pair with a full-width editor,
                    // as in the official Script tab. The official editor is always
                    // editable, so there is no view/edit switch.
                    let dot = |label: &str, filled: bool| {
                        if filled {
                            format!("{label} •")
                        } else {
                            label.to_string()
                        }
                    };
                    let script_tabs: Vec<(usize, String)> = vec![
                        (
                            0,
                            dot(
                                tr("Pre Request"),
                                !editor.request.script_pre.trim().is_empty(),
                            ),
                        ),
                        (
                            1,
                            dot(
                                tr("Post Response"),
                                !editor.request.script_post.trim().is_empty(),
                            ),
                        ),
                    ];
                    ui.tabs(&mut editor.script_tab, &script_tabs);
                    match editor.script_tab {
                        0 => code_editor(
                            ui,
                            &mut editor.request.script_pre,
                            code_rows,
                            highlight::HighlightKind::JavaScript,
                            "script_pre",
                            &mut editor.code_scroll,
                            &mut editor.find,
                            find_want,
                        ),
                        _ => code_editor(
                            ui,
                            &mut editor.request.script_post,
                            code_rows,
                            highlight::HighlightKind::JavaScript,
                            "script_post",
                            &mut editor.code_scroll,
                            &mut editor.find,
                            find_want,
                        ),
                    }
                }
                6 => {
                    // The official Assertions tab is just the grid table, with
                    // no heading above it.
                    assert_table(ui, &mut editor.request.asserts);
                }
                7 => {
                    // Tests is the same always-editable JavaScript editor as the
                    // official Tests tab.
                    code_editor(
                        ui,
                        &mut editor.request.tests,
                        code_rows,
                        highlight::HighlightKind::JavaScript,
                        "tests",
                        &mut editor.code_scroll,
                        &mut editor.find,
                        find_want,
                    );
                }
                8 => {
                    // The official Docs tab shows the rendered Markdown first and
                    // only swaps in the editor when the user asks to edit.
                    if editor.docs_preview {
                        docs_preview(ui, &editor.request.docs);
                    } else {
                        code_editor(
                            ui,
                            &mut editor.request.docs,
                            code_rows,
                            highlight::HighlightKind::Markdown,
                            "docs",
                            &mut editor.code_scroll,
                            &mut editor.find,
                            find_want,
                        );
                    }
                }
                10 => settings_tab(ui, editor, inherited_timeout),
                12 => {
                    if let Some(index) = examples_tab(ui, editor) {
                        try_example_action = Some(index);
                    }
                }
                _ => {}
            });
    });
    if let Some((row, table)) = set_var_action {
        return EditorAction::SetAsVariable { row, table };
    }
    if let Some(index) = try_example_action {
        return EditorAction::TryExample(index);
    }
    // A table edit may have happened during this frame (typing in a cell,
    // the bulk editor, a Set-as-variable rewrite): mirror it into the URL so
    // the next frame's URL bar shows the query the official editor builds.
    if !same_rows_ignoring_blank(&editor.request.query, &editor.query_sync) {
        editor.request.url =
            apicat_core::urls::url_with_query_rows(&editor.request.url, &editor.request.query);
        editor.url_sync = editor.request.url.clone();
        editor.query_sync = editor.request.query.clone();
    }
    if ws_action != EditorAction::None {
        return ws_action;
    }
    if open_collection_settings {
        return EditorAction::OpenCollectionSettings;
    }
    EditorAction::None
}

pub(crate) fn body_tab(ui: &mut Ui<'_>, editor: &mut Editor, code_rows: u32, find_want: bool) {
    match editor.request.body_kind {
        BodyKind::None => {
            // The official tab shows a plain muted "No Body" note; the type
            // dropdown lives at the right end of the tab row.
            ui.text(tr("No Body")).muted();
        }
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql => {
            // The official body is a full-height CodeEditor: a gutter and the
            // text, with no separate format button. JSON and XML are colored.
            let (kind, key) = match editor.request.body_kind {
                BodyKind::Json => (highlight::HighlightKind::Json, "body_json"),
                BodyKind::Xml => (highlight::HighlightKind::Markup, "body_xml"),
                _ => (highlight::HighlightKind::Plain, "body_text"),
            };
            // The syntax error of a structured body, shown under the editor.
            let error =
                apicat_core::body::validate(editor.request.body_kind, &editor.request.body_text)
                    .err();
            code_editor(
                ui,
                &mut editor.request.body_text,
                code_rows,
                kind,
                key,
                &mut editor.code_scroll,
                &mut editor.find,
                find_want,
            );
            if let Some(error) = error {
                let t = ui.theme();
                ui.row().w_fill().gap(6).items_center().children(|ui| {
                    ui.icon(IconName::Warning).size(13).text_color(t.danger);
                    ui.text(format_args!("{error}"))
                        .text_sm()
                        .text_color(t.danger);
                });
            }
        }
        BodyKind::FormUrlEncoded => {
            // The same key/value table as the params and headers tabs, as in
            // the official form bodies.
            kv_table(ui, &mut editor.request.body_form, tr("Key"), tr("Value"));
        }
        BodyKind::MultipartForm => {
            // The official multipart table has a Content-Type column as well.
            // A file is a `@file(path)` value: the column holds its type.
            let _ = kv_table_with(
                ui,
                &mut editor.request.body_form,
                tr("Key"),
                tr("Value"),
                None,
                TableFlags {
                    content_type: true,
                    ..TableFlags::default()
                },
            );
        }
        BodyKind::File => file_body_table(ui, &mut editor.request.body_form),
    }
}

/// The File / Binary body: the File and Content-Type cells of the official
/// table. A row keeps both the way the file does, in a
/// `@file(path) @contentType(type)` value, so the table shows the two apart
/// and puts them back together.
fn file_body_table(ui: &mut Ui<'_>, rows: &mut Vec<KeyValue>) {
    let t = ui.theme();
    let mut view: Vec<KeyValue> = rows
        .iter()
        .map(|row| {
            let (path, content_type) = apicat_core::body::file_row(row);
            KeyValue {
                key: path,
                value: content_type.unwrap_or_default(),
                ..row.clone()
            }
        })
        .collect();
    ui.row()
        .w_fill()
        .h(34)
        .gap(6)
        .items_center()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            ui.row().w_fill().children(|ui| {
                ui.text(tr("File")).text_sm().font_bold();
            });
            ui.row().w(160).children(|ui| {
                ui.text("Content-Type").text_sm().font_bold();
            });
            ui.row().w(64).children(|ui| {
                ui.text(tr("Selected")).text_sm().font_bold();
            });
            ui.row().w(142).children(|ui| {
                ui.text(tr("Description")).text_sm().font_bold();
            });
            ui.row().w(36).children(|_| {});
        });
    let mut remove = None;
    let mut select = None;
    for (index, row) in view.iter_mut().enumerate() {
        let mut description = row.description.clone().unwrap_or_default();
        ui.row()
            .w_fill()
            .h(36)
            .gap(6)
            .items_center()
            .children(|ui| {
                ui.text_input(&mut row.key).placeholder(tr("File")).w_fill();
                ui.text_input(&mut row.value).placeholder("Auto").w(160);
                ui.row().w(64).justify_center().children(|ui| {
                    let mut selected = row.enabled;
                    if ui.radio(&mut selected, true, "").changed() {
                        select = Some(index);
                    }
                });
                ui.text_input(&mut description).w(142);
                if ui
                    .button("")
                    .icon(IconName::Trash)
                    .icon_only()
                    .ghost()
                    .small()
                    .w(36)
                    .tooltip(tr("Delete"))
                    .clicked()
                {
                    remove = Some(index);
                }
            });
        row.description = if description.is_empty() {
            None
        } else {
            Some(description)
        };
    }
    if let Some(index) = select {
        for (row_index, row) in view.iter_mut().enumerate() {
            row.enabled = row_index == index;
        }
    }
    if let Some(index) = remove {
        view.remove(index);
    }
    for row in &mut view {
        let path = row.key.trim().to_string();
        let content_type = row.value.trim().to_string();
        row.key = "file".to_string();
        row.value = apicat_core::body::file_annotation(&path, &content_type);
        row.content_type = (!content_type.is_empty()).then_some(content_type);
    }
    *rows = view;
    if ui
        .button(tr("Add File"))
        .small()
        .ghost()
        .icon(IconName::Plus)
        .clicked()
    {
        rows.push(KeyValue::new("file", ""));
    }
}

/// The Body type dropdown at the right end of the request tab row, as in
/// the official app: the modes are grouped Form / Raw / Other.
fn body_kind_dropdown(ui: &mut Ui<'_>, kind: &mut BodyKind) {
    let t = ui.theme();
    let (_, trigger) = ui
        .row()
        .pl(12)
        .pr(8)
        .h(28)
        .gap(4)
        .items_center()
        .rounded(t.radius)
        .children_with_response(|ui| {
            // Official RequestBodyMode: the selected mode uses primary.text
            // (the warm accent) and a 14px muted caret, with no button frame.
            ui.text(tr(kind.label())).text_color(t.accent);
            ui.icon(IconName::ChevronDown)
                .size(14)
                .text_color(t.muted_foreground);
        });
    ui.dropdown_menu(&trigger).children(|ui| {
        // The official groups: Form, Raw, Other.
        let groups: [(&str, &[BodyKind]); 3] = [
            (
                tr("Form"),
                &[BodyKind::MultipartForm, BodyKind::FormUrlEncoded],
            ),
            (
                tr("Raw"),
                &[
                    BodyKind::Json,
                    BodyKind::Xml,
                    BodyKind::Text,
                    BodyKind::Sparql,
                ],
            ),
            (tr("Other"), &[BodyKind::File, BodyKind::None]),
        ];
        for (index, (group, modes)) in groups.iter().enumerate() {
            if index > 0 {
                ui.menu_separator();
            }
            ui.menu_label(*group);
            for candidate in *modes {
                let selected = *candidate == *kind;
                if ui
                    .menu_item(tr(candidate.label()))
                    .when(selected, |item| item.icon(IconName::Check))
                    .clicked()
                {
                    *kind = *candidate;
                }
            }
        }
    });
}

/// Formats a JSON or XML body: JSON gets the multi-line pretty form, XML
/// groups same-name elements onto one line — the Prettify action keeps the
/// pairs of one key together instead of breaking every tag apart.
fn prettify_body(kind: BodyKind, text: &mut String) {
    match kind {
        BodyKind::Json => {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(text) {
                if let Ok(pretty) = serde_json::to_string_pretty(&value) {
                    *text = pretty;
                }
            }
        }
        BodyKind::Xml => {
            if let Some(formatted) = apicat_core::body::format_xml(text) {
                *text = formatted;
            }
        }
        _ => {}
    }
}

/// Formats the request body of the open request, as the Prettify button
/// in the body tab does.
pub(crate) fn prettify_editor_body(editor: &mut Editor) {
    let kind = editor.request.body_kind;
    let text = &mut editor.request.body_text;
    prettify_body(kind, text);
}

/// The auth modes the official WebSocket auth menu offers (AUTH_MODES_WS):
/// Basic, Bearer, API Key, OAuth 2.0, Inherit and No Auth. The menu shows
/// OAuth 2.0 with the official "not yet supported" notice.
const WS_AUTH_MODES: [AuthMode; 6] = [
    AuthMode::Basic,
    AuthMode::Bearer,
    AuthMode::ApiKey,
    AuthMode::OAuth2,
    AuthMode::Inherit,
    AuthMode::None,
];

/// The request pane's auth tab. `inherited` is the auth a mode of "inherit"
/// resolves to: `(source label, resolved mode label)`. Returns true when the
/// user clicked the link to the collection settings.
pub(crate) fn auth_tab(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    inherited: Option<(String, String)>,
) -> bool {
    let inherited = inherited
        .as_ref()
        .map(|(source, label)| (source.as_str(), label.as_str()));
    let modes = editor
        .request
        .is_websocket()
        .then_some(WS_AUTH_MODES.as_slice());
    auth_editor(
        ui,
        &mut editor.request.auth_mode,
        &mut editor.request.auth_fields,
        &mut editor.auth_visible,
        &mut editor.auth_oauth2_tab,
        &mut editor.request.extra_auth,
        inherited,
        modes,
    )
}

/// One field of the auth form: the label above a full-width control, as in
/// the official auth tab.
fn auth_row(ui: &mut Ui<'_>, label: &str, content: impl FnOnce(&mut Ui<'_>)) {
    ui.column().w_fill().gap(4).children(|ui| {
        ui.text(label.to_string()).text_sm();
        content(ui);
    });
}

/// The official OAuth2 section heading (Configuration / Token / Advanced
/// Settings / Settings), a bold label with the fields beneath it.
fn auth_section(ui: &mut Ui<'_>, title: &str) {
    ui.text(title.to_string()).text_sm().muted().font_bold();
}

/// One OAuth2 field row: the fixed 140px label column to the left of the
/// control, as the official OAuth2 panes lay out.
fn oauth2_row(ui: &mut Ui<'_>, label: &str, content: impl FnOnce(&mut Ui<'_>)) {
    ui.row().w_fill().items_center().gap(12).children(|ui| {
        ui.text(label.to_string()).text_sm().w(140);
        ui.column().w_fill().children(|ui| content(ui));
    });
}

/// A text input whose value is masked until the eye inside it is pressed.
fn secret_value(
    ui: &mut Ui<'_>,
    value: &mut String,
    key: &str,
    visible: &mut HashMap<String, bool>,
) {
    let shown = visible.get(key).copied().unwrap_or(false);
    ui.stack().w_fill().items_center().children(|ui| {
        let mut input = ui.text_input(value);
        if !shown {
            input = input.password();
        }
        input.w_fill();
        let icon = if shown {
            IconName::EyeOff
        } else {
            IconName::Eye
        };
        if ui
            .button("")
            .icon(icon)
            .icon_only()
            .ghost()
            .small()
            .tooltip(tr("Show or hide the value."))
            .justify_self_end()
            .clicked()
        {
            if shown {
                visible.remove(key);
            } else {
                visible.insert(key.to_string(), true);
            }
        }
    });
}

/// The auth editor shared by the request pane and the settings dialogs.
/// `inherited` feeds the Inherit panel: `(source label, resolved mode
/// label)`; `allowed` narrows the mode list (a WebSocket request hides the
/// modes its handshake cannot execute). Returns true when the "open the
/// collection settings" link was clicked.
pub(crate) fn auth_editor(
    ui: &mut Ui<'_>,
    mode: &mut AuthMode,
    fields: &mut Vec<KeyValue>,
    visible: &mut HashMap<String, bool>,
    oauth2_tab: &mut usize,
    extra_auth: &mut Vec<(String, Vec<KeyValue>)>,
    inherited: Option<(&str, &str)>,
    allowed: Option<&[AuthMode]>,
) -> bool {
    let mut open_settings = false;
    let modes = match allowed {
        Some(allowed) => allowed.to_vec(),
        None => vec![
            AuthMode::AwsV4,
            AuthMode::Basic,
            AuthMode::Bearer,
            AuthMode::Digest,
            AuthMode::Ntlm,
            AuthMode::Oauth1,
            AuthMode::OAuth2,
            AuthMode::Wsse,
            AuthMode::ApiKey,
            AuthMode::EdgeGrid,
            AuthMode::Inherit,
            AuthMode::None,
        ],
    };
    let t = ui.theme();
    // The mode box reads as a select, as in the official tab.
    let (_, trigger) = ui
        .row()
        .px(10)
        .h(30)
        .gap(8)
        .items_center()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .hover(|style| style.bg(t.muted))
        .children_with_response(|ui| {
            ui.text(tr(mode.label()));
            ui.icon(IconName::ChevronDown)
                .size(12)
                .text_color(t.muted_foreground);
        });
    ui.dropdown_menu(&trigger).children(|ui| {
        for candidate in &modes {
            let selected = candidate == mode;
            if ui
                .menu_item(tr(candidate.menu_label()))
                .when(selected, |item| item.icon(IconName::Check))
                .clicked()
            {
                *mode = *candidate;
                // Official Bruno replaces the auth block on a mode switch:
                // keep only fields the new mode knows with actual values, so
                // one mode's credentials never leak into another mode's
                // block in the file.
                candidate.prune_fields(fields);
                if *candidate == AuthMode::OAuth2 {
                    // The defaults the official OAuth2 tab writes when it
                    // first initializes an OAuth 2.0 request.
                    for (key, value) in [
                        ("grant_type", "authorization_code"),
                        ("credentials_placement", "body"),
                        ("credentials_id", "credentials"),
                        ("token_placement", "header"),
                        ("token_header_prefix", "Bearer"),
                        ("token_query_key", "access_token"),
                        ("token_source", "access_token"),
                        ("auto_refresh_token", "false"),
                    ] {
                        let field = auth_field_mut(fields, key);
                        if field.is_empty() {
                            *field = value.to_string();
                        }
                    }
                }
            }
        }
    });
    ui.text(tr("Values accept {{variable}} references; they resolve at request time from the collection, the environment, or process environment variables."))
        .text_sm()
        .muted();
    ui.separator();
    match mode {
        AuthMode::None => {
            ui.text(tr("No Auth")).muted().text_sm();
        }
        AuthMode::Inherit => {
            // The official tab points at the inherited source with a link.
            // The source and mode names are dynamic, so only the prefix
            // goes through the translation table.
            let (source, label) = inherited.unwrap_or((tr("Collection"), tr("No Auth")));
            ui.row().gap(6).items_center().children(|ui| {
                ui.text(format_args!("{}: {source}", tr("Auth inherited from")))
                    .text_sm();
                ui.text(label).text_sm().text_color(t.accent);
                if ui
                    .button("")
                    .icon(IconName::ExternalLink)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Open collection settings"))
                    .clicked()
                {
                    open_settings = true;
                }
            });
        }
        AuthMode::Basic => {
            auth_row(ui, tr("Username"), |ui| {
                ui.text_input(auth_field_mut(fields, "username")).w_fill();
            });
            auth_row(ui, tr("Password"), |ui| {
                secret_value(ui, auth_field_mut(fields, "password"), "password", visible);
            });
        }
        AuthMode::Bearer => {
            auth_row(ui, tr("Token"), |ui| {
                secret_value(ui, auth_field_mut(fields, "token"), "token", visible);
            });
        }
        AuthMode::ApiKey => {
            auth_row(ui, tr("Key"), |ui| {
                ui.text_input(auth_field_mut(fields, "key")).w_fill();
            });
            auth_row(ui, tr("Value"), |ui| {
                secret_value(ui, auth_field_mut(fields, "value"), "value", visible);
            });
            auth_row(ui, tr("Add To"), |ui| {
                let mut placement =
                    if auth_field_str(fields, "placement").eq_ignore_ascii_case("queryparams") {
                        1
                    } else {
                        0
                    };
                if ui
                    .select(
                        &mut placement,
                        &[(0usize, "Header"), (1, tr("Query Param"))],
                    )
                    .w_fill()
                    .changed()
                {
                    let target = if placement == 1 {
                        "queryparams"
                    } else {
                        "header"
                    };
                    *auth_field_mut(fields, "placement") = target.to_string();
                }
            });
        }
        AuthMode::Digest | AuthMode::Wsse => {
            auth_row(ui, tr("Username"), |ui| {
                ui.text_input(auth_field_mut(fields, "username")).w_fill();
            });
            auth_row(ui, tr("Password"), |ui| {
                secret_value(ui, auth_field_mut(fields, "password"), "password", visible);
            });
        }
        AuthMode::OAuth2 => {
            if allowed.is_some() {
                // The official WebSocket auth tab keeps OAuth 2.0 selectable
                // and shows this notice instead of the OAuth form.
                ui.text(tr(
                    "OAuth 2 not yet supported by WebSockets. Using no auth instead.",
                ))
                .text_sm();
            } else {
                let grant = {
                    let value = auth_field_str(fields, "grant_type").to_ascii_lowercase();
                    match value.as_str() {
                        "client_credentials" => "client_credentials",
                        "password" => "password",
                        "implicit" => "implicit",
                        _ => "authorization_code",
                    }
                };
                auth_section(ui, tr("Grant Type"));
                oauth2_row(ui, "", |ui| {
                    let options = [
                        (0usize, tr("Password Credentials"), "password"),
                        (1, tr("Authorization Code"), "authorization_code"),
                        (2, tr("Implicit"), "implicit"),
                        (3, tr("Client Credentials"), "client_credentials"),
                    ];
                    let mut selected = options
                        .iter()
                        .position(|(_, _, value)| *value == grant)
                        .unwrap_or(1);
                    let labels: Vec<(usize, &str)> = options
                        .iter()
                        .map(|(index, label, _)| (*index, *label))
                        .collect();
                    if ui.select(&mut selected, &labels).w_fill().changed() {
                        *auth_field_mut(fields, "grant_type") = options[selected].2.to_string();
                    }
                });
                auth_section(ui, tr("Configuration"));
                if grant == "authorization_code" || grant == "implicit" {
                    oauth2_row(ui, tr("Callback URL"), |ui| {
                        ui.text_input(auth_field_mut(fields, "callback_url"))
                            .placeholder("https://oauth.usebruno.com/callback")
                            .w_fill();
                    });
                    oauth2_row(ui, tr("Authorization URL"), |ui| {
                        ui.text_input(auth_field_mut(fields, "authorization_url"))
                            .w_fill();
                    });
                }
                if grant != "implicit" {
                    oauth2_row(ui, tr("Access Token URL"), |ui| {
                        ui.text_input(auth_field_mut(fields, "access_token_url"))
                            .w_fill();
                    });
                }
                if grant == "password" {
                    oauth2_row(ui, tr("Username"), |ui| {
                        ui.text_input(auth_field_mut(fields, "username")).w_fill();
                    });
                    oauth2_row(ui, tr("Password"), |ui| {
                        secret_value(ui, auth_field_mut(fields, "password"), "password", visible);
                    });
                }
                oauth2_row(ui, tr("Client ID"), |ui| {
                    ui.text_input(auth_field_mut(fields, "client_id")).w_fill();
                });
                if grant != "implicit" {
                    oauth2_row(ui, tr("Client Secret"), |ui| {
                        secret_value(
                            ui,
                            auth_field_mut(fields, "client_secret"),
                            "client_secret",
                            visible,
                        );
                    });
                }
                oauth2_row(ui, tr("Scope"), |ui| {
                    ui.text_input(auth_field_mut(fields, "scope")).w_fill();
                });
                if grant == "authorization_code" || grant == "implicit" {
                    oauth2_row(ui, tr("State"), |ui| {
                        ui.text_input(auth_field_mut(fields, "state")).w_fill();
                    });
                }
                if grant != "implicit" {
                    oauth2_row(ui, tr("Add Credentials to"), |ui| {
                        let mut placement = if auth_field_str(fields, "credentials_placement")
                            .eq_ignore_ascii_case("basic_auth_header")
                        {
                            1
                        } else {
                            0
                        };
                        if ui
                            .select(
                                &mut placement,
                                &[(0usize, tr("Request Body")), (1, tr("Basic Auth Header"))],
                            )
                            .w_fill()
                            .changed()
                        {
                            *auth_field_mut(fields, "credentials_placement") = if placement == 1 {
                                "basic_auth_header".to_string()
                            } else {
                                "body".to_string()
                            };
                        }
                    });
                }
                if grant == "authorization_code" {
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        let mut pkce = auth_field_str(fields, "pkce").eq_ignore_ascii_case("true");
                        if ui.checkbox(&mut pkce, "").changed() {
                            *auth_field_mut(fields, "pkce") =
                                if pkce { "true" } else { "false" }.to_string();
                        }
                        ui.text(tr("Use PKCE")).text_sm();
                    });
                }
                auth_section(ui, tr("Token"));
                oauth2_row(ui, tr("Token Source"), |ui| {
                    let mut source = if auth_field_str(fields, "token_source")
                        .eq_ignore_ascii_case("id_token")
                    {
                        1
                    } else {
                        0
                    };
                    if ui
                        .select(
                            &mut source,
                            &[(0usize, tr("Access Token")), (1, tr("ID Token"))],
                        )
                        .w_fill()
                        .changed()
                    {
                        *auth_field_mut(fields, "token_source") = if source == 1 {
                            "id_token".to_string()
                        } else {
                            "access_token".to_string()
                        };
                    }
                });
                oauth2_row(ui, tr("Token ID"), |ui| {
                    ui.text_input(auth_field_mut(fields, "credentials_id"))
                        .w_fill();
                });
                oauth2_row(
                    ui,
                    tr(if grant == "implicit" {
                        "Add Token to"
                    } else {
                        "Add token to"
                    }),
                    |ui| {
                        let mut placement = if auth_field_str(fields, "token_placement")
                            .eq_ignore_ascii_case("url")
                        {
                            1
                        } else {
                            0
                        };
                        if ui
                            .select(&mut placement, &[(0usize, tr("Headers")), (1, "URL")])
                            .w_fill()
                            .changed()
                        {
                            *auth_field_mut(fields, "token_placement") = if placement == 1 {
                                "url".to_string()
                            } else {
                                "header".to_string()
                            };
                        }
                    },
                );
                if auth_field_str(fields, "token_placement").eq_ignore_ascii_case("url") {
                    oauth2_row(
                        ui,
                        tr(if grant == "implicit" {
                            "URL Query Key"
                        } else {
                            "Query Param Key"
                        }),
                        |ui| {
                            ui.text_input(auth_field_mut(fields, "token_query_key"))
                                .placeholder("access_token")
                                .w_fill();
                        },
                    );
                } else {
                    oauth2_row(ui, tr("Header Prefix"), |ui| {
                        ui.text_input(auth_field_mut(fields, "token_header_prefix"))
                            .placeholder("Bearer")
                            .w_fill();
                    });
                }
                if grant != "implicit" {
                    auth_section(ui, tr("Advanced Settings"));
                    oauth2_row(ui, tr("Refresh Token URL"), |ui| {
                        ui.text_input(auth_field_mut(fields, "refresh_token_url"))
                            .w_fill();
                    });
                }
                auth_section(ui, tr("Settings"));
                if grant == "implicit" {
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        let mut auto_fetch = !auth_field_str(fields, "auto_fetch_token")
                            .eq_ignore_ascii_case("false");
                        if ui.checkbox(&mut auto_fetch, "").changed() {
                            *auth_field_mut(fields, "auto_fetch_token") =
                                if auto_fetch { "true" } else { "false" }.to_string();
                        }
                        ui.text(tr("Auto fetch token")).text_sm();
                    });
                } else {
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        let mut auto_fetch =
                            auth_field_str(fields, "auto_fetch_token").eq_ignore_ascii_case("true");
                        if ui.checkbox(&mut auto_fetch, "").changed() {
                            *auth_field_mut(fields, "auto_fetch_token") =
                                if auto_fetch { "true" } else { "false" }.to_string();
                        }
                        ui.text(tr("Automatically fetch token if not found"))
                            .text_sm();
                    });
                    let refresh_available = !auth_field_str(fields, "refresh_token_url")
                        .trim()
                        .is_empty();
                    ui.row().w_fill().gap(12).items_center().children(|ui| {
                        let mut auto_refresh = auth_field_str(fields, "auto_refresh_token")
                            .eq_ignore_ascii_case("true");
                        let response = ui
                            .checkbox(&mut auto_refresh, "")
                            .disabled(!refresh_available);
                        if response.changed() && refresh_available {
                            *auth_field_mut(fields, "auto_refresh_token") =
                                if auto_refresh { "true" } else { "false" }.to_string();
                        }
                        ui.text(tr("Auto refresh token (with refresh URL)"))
                            .text_sm();
                    });
                }
                oauth2_additional_params_ui(ui, fields, extra_auth, oauth2_tab);
            }
        }
        AuthMode::Ntlm => {
            auth_row(ui, tr("Username"), |ui| {
                ui.text_input(auth_field_mut(fields, "username")).w_fill();
            });
            auth_row(ui, tr("Password"), |ui| {
                secret_value(ui, auth_field_mut(fields, "password"), "password", visible);
            });
            auth_row(ui, tr("Domain"), |ui| {
                ui.text_input(auth_field_mut(fields, "domain"))
                    .placeholder(tr("Optional, or use DOMAIN\\user"))
                    .w_fill();
            });
        }
        AuthMode::Oauth1 => {
            // Field keys follow the official `.bru` spellings (snake_case),
            // so files written by either app open filled-in.
            let signature_method = auth_field_str(fields, "signature_method").to_ascii_uppercase();
            let uses_rsa = signature_method.starts_with("RSA-");
            auth_section(ui, tr("Configuration"));
            auth_row(ui, tr("Consumer Key"), |ui| {
                ui.text_input(auth_field_mut(fields, "consumer_key"))
                    .w_fill();
            });
            if !uses_rsa {
                auth_row(ui, tr("Consumer Secret"), |ui| {
                    secret_value(
                        ui,
                        auth_field_mut(fields, "consumer_secret"),
                        "consumer_secret",
                        visible,
                    );
                });
            }
            auth_row(ui, tr("Token"), |ui| {
                ui.text_input(auth_field_mut(fields, "access_token"))
                    .w_fill();
            });
            auth_row(ui, tr("Token Secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "token_secret"),
                    "token_secret",
                    visible,
                );
            });
            auth_section(ui, tr("Signature"));
            auth_row(ui, tr("Signature Method"), |ui| {
                let methods = [
                    "HMAC-SHA1",
                    "HMAC-SHA256",
                    "HMAC-SHA512",
                    "RSA-SHA1",
                    "RSA-SHA256",
                    "RSA-SHA512",
                    "PLAINTEXT",
                ];
                let mut method_index = methods
                    .iter()
                    .position(|method| auth_field_str(fields, "signature_method") == *method)
                    .unwrap_or(0);
                let method_labels: Vec<(usize, &str)> = methods
                    .iter()
                    .enumerate()
                    .map(|(index, method)| (index, *method))
                    .collect();
                if ui
                    .select(&mut method_index, &method_labels)
                    .w_fill()
                    .changed()
                {
                    *auth_field_mut(fields, "signature_method") = methods[method_index].to_string();
                }
            });
            if uses_rsa {
                auth_row(ui, tr("Private Key"), |ui| {
                    ui.text_input(auth_field_mut(fields, "private_key"))
                        .multiline(5)
                        .w_fill();
                });
                ui.text(tr(
                    "Paste the PEM private key, or @file(path) to read a key file relative to the collection.",
                ))
                .text_sm()
                .muted();
            }
            auth_row(ui, tr("Add Params To"), |ui| {
                // Official `.bru` and UI spell the field `placement`.
                let current = {
                    let placement = auth_field_str(fields, "placement");
                    if placement.is_empty() {
                        auth_field_str(fields, "add_params_to")
                    } else {
                        placement
                    }
                };
                let placements = ["header", "query", "body"];
                let mut placement_index = placements
                    .iter()
                    .position(|placement| current.eq_ignore_ascii_case(placement))
                    .unwrap_or(0);
                let placement_labels: Vec<(usize, &str)> = vec![
                    (0usize, tr("Header")),
                    (1, tr("Query Params")),
                    (2, tr("Body")),
                ];
                if ui
                    .select(&mut placement_index, &placement_labels)
                    .w_fill()
                    .changed()
                {
                    *auth_field_mut(fields, "placement") = placements[placement_index].to_string();
                }
            });
            ui.row().w_fill().gap(12).items_center().children(|ui| {
                let mut include = auth_field_str(fields, "include_body_hash")
                    .eq_ignore_ascii_case("true")
                    || auth_field_str(fields, "includeBodyHash").eq_ignore_ascii_case("true");
                if ui.checkbox(&mut include, "").changed() {
                    *auth_field_mut(fields, "include_body_hash") =
                        if include { "true" } else { "false" }.to_string();
                }
                ui.text(tr("Include Body Hash")).text_sm();
            });
            auth_section(ui, tr("Advanced"));
            auth_row(ui, tr("Callback URL"), |ui| {
                ui.text_input(auth_field_mut(fields, "callback_url"))
                    .placeholder(tr("Optional"))
                    .w_fill();
            });
            auth_row(ui, tr("Verifier"), |ui| {
                ui.text_input(auth_field_mut(fields, "verifier"))
                    .placeholder(tr("Optional"))
                    .w_fill();
            });
            auth_row(ui, tr("Timestamp"), |ui| {
                ui.text_input(auth_field_mut(fields, "timestamp"))
                    .placeholder(tr("Current Unix time"))
                    .w_fill();
            });
            auth_row(ui, tr("Nonce"), |ui| {
                ui.text_input(auth_field_mut(fields, "nonce"))
                    .placeholder(tr("Auto-generated"))
                    .w_fill();
            });
            auth_row(ui, tr("Version"), |ui| {
                ui.text_input(auth_field_mut(fields, "version"))
                    .placeholder("1.0")
                    .w_fill();
            });
            auth_row(ui, tr("Realm"), |ui| {
                ui.text_input(auth_field_mut(fields, "realm"))
                    .placeholder(tr("Optional"))
                    .w_fill();
            });
        }
        AuthMode::AwsV4 => {
            auth_row(ui, tr("Access Key ID"), |ui| {
                ui.text_input(auth_field_mut(fields, "accessKeyId"))
                    .w_fill();
            });
            auth_row(ui, tr("Secret Access Key"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "secretAccessKey"),
                    "secretAccessKey",
                    visible,
                );
            });
            auth_row(ui, tr("Session Token"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "sessionToken"),
                    "sessionToken",
                    visible,
                );
            });
            auth_row(ui, tr("Service"), |ui| {
                ui.text_input(auth_field_mut(fields, "service")).w_fill();
            });
            auth_row(ui, tr("Region"), |ui| {
                ui.text_input(auth_field_mut(fields, "region")).w_fill();
            });
            auth_row(ui, tr("Profile Name"), |ui| {
                ui.text_input(auth_field_mut(fields, "profileName"))
                    .placeholder(tr("Optional"))
                    .w_fill();
            });
        }
        AuthMode::EdgeGrid => {
            auth_row(ui, tr("Access Token"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "accessToken"),
                    "accessToken",
                    visible,
                );
            });
            auth_row(ui, tr("Client Token"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "clientToken"),
                    "clientToken",
                    visible,
                );
            });
            auth_row(ui, tr("Client Secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "clientSecret"),
                    "clientSecret",
                    visible,
                );
            });
            auth_section(ui, tr("Advanced Settings"));
            auth_row(ui, tr("Base URL"), |ui| {
                ui.text_input(auth_field_mut(fields, "baseURL"))
                    .placeholder("<request URL>")
                    .w_fill();
            });
            auth_row(ui, tr("Nonce"), |ui| {
                ui.text_input(auth_field_mut(fields, "nonce"))
                    .placeholder(tr("Auto-generated"))
                    .w_fill();
            });
            auth_row(ui, tr("Timestamp"), |ui| {
                ui.text_input(auth_field_mut(fields, "timestamp"))
                    .placeholder("20260101T00:00:00+0000")
                    .w_fill();
            });
            auth_row(ui, tr("Headers to Sign"), |ui| {
                ui.text_input(auth_field_mut(fields, "headersToSign"))
                    .placeholder(tr("Comma-separated header names"))
                    .w_fill();
            });
            auth_row(ui, tr("Max Body Size"), |ui| {
                ui.text_input(auth_field_mut(fields, "maxBodySize"))
                    .placeholder("131072")
                    .w_fill();
            });
        }
    }
    open_settings
}

/// Reads one auth field's value without creating it.
pub(crate) fn auth_field_str<'a>(fields: &'a [KeyValue], key: &str) -> &'a str {
    fields
        .iter()
        .find(|field| field.key.eq_ignore_ascii_case(key))
        .map(|field| field.value.as_str())
        .unwrap_or("")
}

/// The official OAuth2 "Additional Parameters" table: one tab per request
/// stage with Key / Value / Send In / enabled / delete rows. The rows live in
/// `extra_auth` under the `.bru` section names the runner reads.
fn oauth2_additional_params_ui(
    ui: &mut Ui<'_>,
    fields: &[KeyValue],
    extra_auth: &mut Vec<(String, Vec<KeyValue>)>,
    active_tab: &mut usize,
) {
    let grant = auth_field_str(fields, "grant_type").to_ascii_lowercase();
    let available: Vec<(usize, String)> = match grant.as_str() {
        "authorization_code" => vec![
            (0, tr("Authorization").to_string()),
            (1, tr("Token").to_string()),
            (2, tr("Refresh").to_string()),
        ],
        "implicit" => vec![(0, tr("Authorization").to_string())],
        _ => vec![(1, tr("Token").to_string()), (2, tr("Refresh").to_string())],
    };
    if !available.iter().any(|(tab, _)| tab == active_tab) {
        *active_tab = available[0].0;
    }
    ui.separator();
    ui.text(tr("Additional Parameters"))
        .text_sm()
        .muted()
        .font_bold();
    ui.tabs(active_tab, &available);
    let request_token = match *active_tab {
        0 => "auth_req",
        1 => "access_token_req",
        _ => "refresh_token_req",
    };
    let send_names = ["headers", "queryparams", "body"];
    let allowed_send: &[usize] = if *active_tab == 0 {
        &[0, 1]
    } else {
        &[0, 1, 2]
    };
    let mut rows: Vec<(usize, KeyValue)> = Vec::new();
    for &send_in in allowed_send {
        let token = format!(
            "oauth2:additional_params:{request_token}:{}",
            send_names[send_in]
        );
        if let Some((_, section)) = extra_auth.iter().find(|(name, _)| name == &token) {
            for row in section {
                rows.push((send_in, row.clone()));
            }
        }
    }
    let mut changed = false;
    let send_labels: Vec<(usize, &str)> = allowed_send
        .iter()
        .enumerate()
        .map(|(index, send)| (index, send_names[*send]))
        .collect();
    let mut delete_index: Option<usize> = None;
    ui.row().w_fill().gap(6).children(|ui| {
        ui.text(tr("Key")).text_sm().muted().w(120);
        ui.text(tr("Value")).text_sm().muted().w_fill();
        ui.text(tr("Send In")).text_sm().muted().w(110);
    });
    for (index, (send_in, row)) in rows.iter_mut().enumerate() {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            if ui
                .text_input(&mut row.key)
                .placeholder(tr("Key"))
                .w(120)
                .changed()
            {
                changed = true;
            }
            if ui
                .text_input(&mut row.value)
                .placeholder(tr("Value"))
                .w_fill()
                .changed()
            {
                changed = true;
            }
            let mut selected = allowed_send
                .iter()
                .position(|send| send == send_in)
                .unwrap_or(0);
            if ui.select(&mut selected, &send_labels).w(110).changed() {
                *send_in = allowed_send[selected];
                changed = true;
            }
            if ui.checkbox(&mut row.enabled, "").changed() {
                changed = true;
            }
            if ui
                .button("")
                .icon(IconName::Trash)
                .icon_only()
                .ghost()
                .small()
                .clicked()
            {
                delete_index = Some(index);
            }
        });
    }
    if let Some(index) = delete_index {
        rows.remove(index);
        changed = true;
    }
    if ui
        .button(tr("Add Parameter"))
        .small()
        .ghost()
        .icon(IconName::Plus)
        .clicked()
    {
        rows.push((allowed_send[0], KeyValue::new("", "")));
        changed = true;
    }
    if changed {
        let prefix = format!("oauth2:additional_params:{request_token}:");
        extra_auth.retain(|(name, _)| !name.starts_with(&prefix));
        for &send_in in allowed_send {
            let section: Vec<KeyValue> = rows
                .iter()
                .filter(|(send, row)| {
                    *send == send_in && !(row.key.trim().is_empty() && row.value.trim().is_empty())
                })
                .map(|(_, row)| row.clone())
                .collect();
            if !section.is_empty() {
                extra_auth.push((format!("{prefix}{}", send_names[send_in]), section));
            }
        }
    }
}

/// Tags as removable chips plus an input that adds on Enter, as the official
/// TagList does. Commas separate a pasted list.
pub(crate) fn tags_editor(ui: &mut Ui<'_>, tags: &mut Vec<String>, input: &mut String) {
    let t = ui.theme();
    let mut remove: Option<usize> = None;
    if !tags.is_empty() {
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            for (index, tag) in tags.iter().enumerate() {
                ui.row()
                    .px(8)
                    .h(24)
                    .gap(2)
                    .items_center()
                    .rounded(t.radius_sm)
                    .bg(t.muted)
                    .children(|ui| {
                        ui.text(tag.clone()).text_sm();
                        if ui
                            .button("")
                            .icon(IconName::Close)
                            .icon_only()
                            .ghost()
                            .small()
                            .w(20)
                            .tooltip(tr("Remove tag"))
                            .clicked()
                        {
                            remove = Some(index);
                        }
                    });
            }
        });
    }
    if let Some(index) = remove {
        tags.remove(index);
    }
    let submitted = ui
        .text_input(input)
        .placeholder(tr("e.g. Production ready"))
        .w_fill()
        .submitted();
    if submitted {
        for tag in input.split(',') {
            let tag = tag.trim().to_string();
            if !tag.is_empty() && !tags.contains(&tag) {
                tags.push(tag);
            }
        }
        input.clear();
    }
}

pub(crate) fn settings_tab(ui: &mut Ui<'_>, editor: &mut Editor, inherited_timeout: u64) {
    // A WebSocket request has no redirects, TLS switch or URL encoding: its
    // settings are the handshake timeout and the keep-alive ping interval.
    let ws = editor.request.is_websocket();
    if !ws {
        ui.text(tr("Configure request settings for this item."))
            .text_sm()
            .muted();
        ui.text(tr("Tags")).text_sm().muted().font_bold();
        tags_editor(ui, &mut editor.request.tags, &mut editor.tag_input);
        // Folder tags cascade into the request and the runner's filters see the
        // effective set, so show where the inherited ones come from.
        ui.separator();
    }
    // Label on the left, switch on the right, as in the official pane.
    let switch_row = |ui: &mut Ui<'_>, label: &str, hint: &str, value: &mut bool| -> bool {
        let before = *value;
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            ui.column().w_fill().children(|ui| {
                ui.text(label.to_string()).text_sm();
                ui.text(hint.to_string()).text_sm().muted();
            });
            ui.switch(value, "");
        });
        *value != before
    };
    if !ws {
        let mut encode = editor.request.encode_url.unwrap_or(false);
        if switch_row(
            ui,
            tr("URL Encoding"),
            tr("Automatically encode query parameters in the URL"),
            &mut encode,
        ) {
            editor.request.encode_url = Some(encode);
        }
        let mut follow = editor.request.follow_redirects.unwrap_or(true);
        if switch_row(
            ui,
            tr("Automatically Follow Redirects"),
            tr("Follow HTTP redirects automatically"),
            &mut follow,
        ) {
            editor.request.follow_redirects = Some(follow);
        }
        let mut forward = editor.request.forward_authorization_header.unwrap_or(true);
        if switch_row(
            ui,
            tr("Forward Authorization on Redirect"),
            tr("Send Authorization and Proxy-Authorization headers when a redirect points to a different origin."),
            &mut forward,
        ) {
            editor.request.forward_authorization_header = Some(forward);
        }
        ui.row().gap(8).items_center().children(|ui| {
            ui.text(tr("Max Redirects")).text_sm().muted();
            let mut redirects = editor.request.max_redirects.unwrap_or(5).to_string();
            if ui
                .text_input(&mut redirects)
                .placeholder("5")
                .w(140)
                .changed()
            {
                let trimmed = redirects.trim();
                // The official input treats an empty value as zero redirects.
                if trimmed.is_empty() {
                    editor.request.max_redirects = Some(0);
                } else if trimmed.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(value) = trimmed.parse::<u32>() {
                        editor.request.max_redirects = Some(value);
                    }
                }
            }
        });
        ui.text(tr("Set a limit for the number of redirects to follow"))
            .text_sm()
            .muted();
    }
    ui.spacer();
    let inherited_placeholder = inherited_timeout.to_string();
    let timeout_inherited = !ws && editor.request.timeout_inherit;
    let mut toggle_inherit: Option<bool> = None;
    ui.row().gap(8).items_center().children(|ui| {
        ui.text(if ws {
            tr("Timeout")
        } else {
            tr("Timeout (ms)")
        })
        .text_sm()
        .muted();
        let mut timeout = if ws {
            // The official WebSocket settings show the inherited Preferences
            // timeout when the request has none of its own.
            editor
                .request
                .timeout_ms
                .unwrap_or(inherited_timeout)
                .to_string()
        } else if !editor.request.timeout_inherit {
            editor
                .request
                .timeout_ms
                .map(|value| value.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        let placeholder = inherited_placeholder.as_str();
        let input = ui.text_input(&mut timeout).placeholder(placeholder).w(140);
        let input = if timeout_inherited {
            input.disabled(true)
        } else {
            input
        };
        if input.changed() {
            let trimmed = timeout.trim();
            if !ws && trimmed.is_empty() {
                editor.request.timeout_inherit = true;
                editor.request.timeout_ms = None;
            } else if let Ok(value) = trimmed.parse::<u64>() {
                editor.request.timeout_inherit = false;
                editor.request.timeout_ms = Some(value);
            }
        }
        if !ws {
            if timeout_inherited {
                if ui.button(tr("Override")).small().ghost().clicked() {
                    toggle_inherit = Some(false);
                }
            } else if ui.button(tr("Inherit")).small().ghost().clicked() {
                toggle_inherit = Some(true);
            }
        }
    });
    if let Some(inherit) = toggle_inherit {
        editor.request.timeout_inherit = inherit;
        editor.request.timeout_ms = if inherit {
            None
        } else {
            Some(inherited_timeout)
        };
    }
    if ws {
        ui.text(tr("Timeout in milliseconds")).text_sm().muted();
        ui.row().gap(8).items_center().children(|ui| {
            ui.text(tr("Keep Alive Interval")).text_sm().muted();
            let mut keep_alive = editor
                .request
                .keep_alive_ms
                .map(|value| value.to_string())
                .unwrap_or_default();
            if ui
                .text_input(&mut keep_alive)
                .placeholder("0")
                .w(140)
                .changed()
            {
                editor.request.keep_alive_ms = keep_alive
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|value| *value > 0);
            }
        });
        ui.text(tr(
            "Keep the websocket alive by sending ping requests to the server at every interval (in milliseconds)",
        ))
        .text_sm()
        .muted();
        ui.text(tr("0 (zero) = off")).text_sm().muted();
    } else {
        ui.text(tr("Set maximum time to wait before aborting the request."))
            .text_sm()
            .muted();
        ui.text(tr(
            "Leave empty to inherit the Preferences timeout; 0 disables the timeout.",
        ))
        .text_sm()
        .muted();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn additional_headers_follow_the_official_claim_order() {
        let collection = Collection {
            root: std::path::PathBuf::from("/tmp/demo"),
            config: apicat_core::model::CollectionConfig {
                name: "Coll".to_string(),
                ..Default::default()
            },
            defaults: apicat_core::model::RequestDefaults {
                name: "Coll".to_string(),
                headers: vec![KeyValue::new("X-A", "1"), KeyValue::new("X-B", "2")],
                ..Default::default()
            },
            items: Vec::new(),
            environments: Vec::new(),
        };
        let mut request = Request::new("R", "GET");
        request.headers.push(KeyValue::new("X-A", "mine"));
        request.omit_headers.push("User-Agent".to_string());
        let rows = additional_headers(&collection, Path::new("/tmp/demo.bru"), &request, "1.1");
        assert!(!rows.iter().any(|row| row.name == "X-A"));
        let inherited = rows
            .iter()
            .find(|row| row.name == "X-B")
            .expect("inherited header");
        assert_eq!(inherited.value, "2");
        assert_eq!(inherited.source.as_deref(), Some("Coll"));
        let user_agent = rows
            .iter()
            .find(|row| row.name == "User-Agent")
            .expect("default header");
        assert!(user_agent.default && user_agent.omittable && !user_agent.enabled);
        let host = rows
            .iter()
            .find(|row| row.name == "Host")
            .expect("host header");
        assert!(!host.omittable && host.enabled);
        let rows_h2 = additional_headers(&collection, Path::new("/tmp/demo.bru"), &request, "2");
        assert!(!rows_h2.iter().any(|row| row.name == "Connection"));
        assert!(rows_h2.iter().any(|row| row.name == ":authority"));
    }

    #[test]
    fn curl_paste_detection_matches_the_official_prefix() {
        assert!(looks_like_curl("curl https://example.com"));
        assert!(looks_like_curl("  CURL -X POST https://example.com"));
        assert!(looks_like_curl("curl\nhttps://example.com"));
        assert!(!looks_like_curl("curl"));
        assert!(!looks_like_curl("curly https://example.com"));
        assert!(!looks_like_curl("https://example.com"));
        assert!(!looks_like_curl("中文 curl https://example.com"));
    }

    #[test]
    fn method_colors_follow_the_official_palettes() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_eq!(method_color(&light, "GET"), Color::hex(0x2e8a54));
        assert_eq!(method_color(&light, "POST"), Color::hex(0x8d43b1));
        assert_eq!(method_color(&light, "PATCH"), Color::hex(0x8d43b1));
        assert_eq!(method_color(&light, "DELETE"), Color::hex(0xce4f3b));
        assert_eq!(method_color(&dark, "GET"), Color::hex(0x73e89a));
        assert_eq!(method_color(&dark, "POST"), Color::hex(0x79c8f6));
        assert_eq!(method_color(&dark, "PATCH"), Color::hex(0xf6ab79));
        assert_eq!(method_color(&dark, "WS"), Color::hex(0xf6ab79));
    }

    #[test]
    fn toggling_omit_header_updates_the_list_case_insensitively() {
        let mut omit = vec!["user-agent".to_string()];
        set_header_omitted(&mut omit, "User-Agent", true);
        assert!(omit.is_empty());
        set_header_omitted(&mut omit, "Accept", false);
        assert_eq!(omit, vec!["Accept".to_string()]);
    }
}
