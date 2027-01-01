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
    match method.to_ascii_uppercase().as_str() {
        "GET" => Color::hex(if dark { 0x7dd3a8 } else { 0x3c9d7c }),
        "POST" => Color::hex(if dark { 0xc4a6f0 } else { 0x7a70b5 }),
        "PUT" => Color::hex(if dark { 0xf0b87d } else { 0xb57f3d }),
        "PATCH" => Color::hex(if dark { 0xf0d77d } else { 0xb08d1f }),
        "DELETE" => Color::hex(if dark { 0xf0887d } else { 0xc75b63 }),
        "OPTIONS" => Color::hex(if dark { 0x7dd3c9 } else { 0x3f9c92 }),
        "HEAD" => Color::hex(if dark { 0x7db8f0 } else { 0x3a7fc4 }),
        // WebSocket requests, as the official tree badges them.
        "WS" => Color::hex(if dark { 0xb8a1f0 } else { 0x6f5fb5 }),
        _ => theme.muted_foreground,
    }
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
}

impl Default for TableFlags {
    fn default() -> Self {
        TableFlags {
            checkbox: true,
            delete: true,
            add_row: true,
            set_var: false,
            content_type: false,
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
    // Header row, as in the official table. Its columns share the widths and
    // the gaps of the row's inputs, so the columns line up with them.
    ui.row()
        .w_fill()
        .h(34)
        .gap(6)
        .items_center()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            // A cell must declare children to take its place in the row: a
            // bare `ui.row().w(n)` never lands in the layout and collapses.
            if flags.checkbox {
                ui.row().w(28).children(|_| {});
            }
            ui.row().w(104).children(|ui| {
                ui.text(key_hint).text_sm().font_bold();
            });
            ui.row().w_fill().children(|ui| {
                ui.text(value_hint).text_sm().font_bold();
            });
            if flags.set_var {
                ui.row().w(28).children(|_| {});
            }
            if flags.content_type {
                ui.row().w(112).children(|ui| {
                    ui.text("Content-Type").text_sm().font_bold();
                });
            }
            ui.row().w(112).children(|ui| {
                ui.text(tr("Description")).text_sm().font_bold();
            });
            if flags.delete {
                ui.row().w(36).children(|_| {});
            }
        });
    let mut remove = None;
    let mut set_var_row = None;
    for (index, row) in rows.iter_mut().enumerate() {
        // The blank row at the bottom has no delete button, as in the official.
        let blank = flags.add_row && index + 1 == last_index;
        // The inputs sit apart with a small gap: a border around the whole
        // row made them read as one strip stuck together.
        ui.row()
            .w_fill()
            .h(36)
            .gap(6)
            .items_center()
            .children(|ui| {
                if flags.checkbox {
                    if blank {
                        // The trailing placeholder row has nothing to enable
                        // yet, so it shows no checked box.
                        ui.row().w(28).children(|_| {});
                    } else {
                        ui.row().w(28).justify_center().children(|ui| {
                            ui.checkbox(&mut row.enabled, "");
                        });
                    }
                }
                ui.text_input(&mut row.key).placeholder(key_hint).w(104);
                ui.text_input(&mut row.value)
                    .placeholder(value_hint)
                    .w_fill();
                if flags.set_var {
                    if blank {
                        ui.row().w(28).children(|_| {});
                    } else if ui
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
                }
                if flags.content_type {
                    // The type a part goes out with on its own; empty is the
                    // default. Written back only once it changed, so a row the
                    // table merely shows is not an edit.
                    let mut content_type = row.content_type.clone().unwrap_or_default();
                    ui.text_input(&mut content_type).placeholder("Auto").w(112);
                    if content_type != row.content_type.clone().unwrap_or_default() {
                        row.content_type = (!content_type.is_empty()).then_some(content_type);
                    }
                }
                let mut description = row.description.clone().unwrap_or_default();
                ui.text_input(&mut description).w(112);
                row.description = if description.is_empty() {
                    None
                } else {
                    Some(description)
                };
                if flags.delete {
                    if blank {
                        ui.row().w(36).children(|_| {});
                    } else if ui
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
                }
            });
    }
    if let Some(index) = remove {
        rows.remove(index);
    }
    if let Some(bulk) = bulk {
        ui.row().w_fill().justify_end().py(4).children(|ui| {
            if ui.button(tr("Bulk Edit")).small().ghost().clicked() {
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
    ui.row().w_fill().justify_end().pt(10.0).children(|ui| {
        if ui.button(tr("Key/Value Edit")).small().ghost().clicked() {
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

/// The assertion operators grouped for the dropdown, so the 28 choices do
/// not form one very long menu.
const ASSERT_COMPARE: [apicat_core::assertion::Operator; 7] = [
    apicat_core::assertion::Operator::Eq,
    apicat_core::assertion::Operator::Neq,
    apicat_core::assertion::Operator::Gt,
    apicat_core::assertion::Operator::Gte,
    apicat_core::assertion::Operator::Lt,
    apicat_core::assertion::Operator::Lte,
    apicat_core::assertion::Operator::Between,
];
const ASSERT_TEXT: [apicat_core::assertion::Operator; 8] = [
    apicat_core::assertion::Operator::In,
    apicat_core::assertion::Operator::NotIn,
    apicat_core::assertion::Operator::Contains,
    apicat_core::assertion::Operator::NotContains,
    apicat_core::assertion::Operator::Matches,
    apicat_core::assertion::Operator::NotMatches,
    apicat_core::assertion::Operator::StartsWith,
    apicat_core::assertion::Operator::EndsWith,
];
const ASSERT_TYPE: [apicat_core::assertion::Operator; 13] = [
    apicat_core::assertion::Operator::Length,
    apicat_core::assertion::Operator::IsEmpty,
    apicat_core::assertion::Operator::IsNotEmpty,
    apicat_core::assertion::Operator::IsNull,
    apicat_core::assertion::Operator::IsUndefined,
    apicat_core::assertion::Operator::IsDefined,
    apicat_core::assertion::Operator::IsTruthy,
    apicat_core::assertion::Operator::IsFalsy,
    apicat_core::assertion::Operator::IsJson,
    apicat_core::assertion::Operator::IsNumber,
    apicat_core::assertion::Operator::IsString,
    apicat_core::assertion::Operator::IsBoolean,
    apicat_core::assertion::Operator::IsArray,
];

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
    // Header row. Its columns share the widths and the gaps of the row's
    // inputs, so the columns line up with them.
    ui.row()
        .w_fill()
        .h(34)
        .gap(6)
        .items_center()
        .border(1, t.border)
        .rounded(t.radius_sm)
        .children(|ui| {
            ui.row().w(28).children(|_| {});
            ui.row().w(162).children(|ui| {
                ui.text(tr("Expr")).text_sm().font_bold();
            });
            ui.row().w(144).children(|ui| {
                ui.text(tr("Operator")).text_sm().font_bold();
            });
            ui.row().w_fill().children(|ui| {
                ui.text(tr("Value")).text_sm().font_bold();
            });
            ui.row().w(142).children(|ui| {
                ui.text(tr("Description")).text_sm().font_bold();
            });
            ui.row().w(36).children(|_| {});
        });
    let mut remove = None;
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
        // The inputs sit apart with a small gap: a border around the whole
        // row made them read as one strip stuck together.
        ui.row()
            .w_fill()
            .h(36)
            .gap(6)
            .items_center()
            .children(|ui| {
                if is_blank {
                    // The trailing placeholder row has nothing to enable yet.
                    ui.row().w(28).children(|_| {});
                } else {
                    ui.row().w(28).justify_center().children(|ui| {
                        ui.checkbox(&mut row.enabled, "");
                    });
                }
                ui.text_input(&mut row.key).placeholder(tr("Expr")).w(162);
                let (_, trigger) = ui
                    .row()
                    .w(144)
                    .h(28)
                    .px(6)
                    .gap(4)
                    .items_center()
                    .rounded(t.radius_sm)
                    .hover(|style| style.bg(t.muted))
                    .children_with_response(|ui| {
                        ui.text(operator.clone()).truncate();
                        ui.spacer();
                        ui.icon(IconName::ChevronDown).size(12);
                    });
                ui.dropdown_menu(&trigger).children(|ui| {
                    for (label, group) in [
                        (tr("Comparison"), &ASSERT_COMPARE[..]),
                        (tr("Text & lists"), &ASSERT_TEXT[..]),
                        (tr("Type & length"), &ASSERT_TYPE[..]),
                    ] {
                        let _ = ui.submenu(label).children(|ui| {
                            for candidate in group {
                                let candidate = (*candidate).as_str();
                                if ui
                                    .menu_item(candidate)
                                    .when(candidate == operator, |item| item.icon(IconName::Check))
                                    .clicked()
                                {
                                    operator = candidate.to_string();
                                }
                            }
                        });
                    }
                });
                ui.text_input(&mut operand)
                    .placeholder(tr("Value"))
                    .w_fill();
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

/// The method badge, URL field and send controls. Sits above both the
/// request and response panes and spans the full window width, as in the
/// official app.
pub(crate) fn url_bar(ui: &mut Ui<'_>, editor: &mut Editor) -> EditorAction {
    let mut action = EditorAction::None;
    let t = ui.theme();
    // A WebSocket request has no HTTP method: the badge is a static WS, the
    // connection opens and closes from its own button, and Send sends the
    // selected saved message (connecting first when needed), as the official
    // URL bar does.
    if editor.request.is_websocket() {
        ui.row()
            .w_fill()
            .px(10)
            .pt(6)
            .pb(2)
            .gap(8)
            .items_center()
            .children(|ui| {
                ui.text("WS")
                    .mono()
                    .font_bold()
                    .text_color(method_color(&t, "WS"));
                let url = ui
                    .text_input(&mut editor.request.url)
                    .placeholder("ws://localhost:8080")
                    .w_fill();
                let submitted = url.submitted();
                if ui
                    .button("")
                    .icon(IconName::Save)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Save"))
                    .clicked()
                {
                    action = EditorAction::Save;
                }
                let open = editor.ws.session.is_some();
                let label = if editor.ws.connecting {
                    tr("Connecting...")
                } else if open {
                    tr("Disconnect")
                } else {
                    tr("Connect")
                };
                let next = if open {
                    EditorAction::DisconnectWs
                } else {
                    EditorAction::ConnectWs
                };
                if ui
                    .button(label)
                    .outline()
                    .icon(if open {
                        IconName::Close
                    } else {
                        IconName::Play
                    })
                    .clicked()
                    || (submitted && !open)
                {
                    action = next;
                }
                if ui
                    .button(tr("Send"))
                    .primary()
                    .icon(IconName::Send)
                    .disabled(
                        (open && !editor.ws.connected) || editor.request.ws_messages.is_empty(),
                    )
                    .clicked()
                {
                    action = EditorAction::Send;
                }
            });
        return action;
    }
    ui.row()
        .w_fill()
        .px(10)
        .pt(6)
        .pb(2)
        .gap(8)
        .items_center()
        .children(|ui| {
            // Method badge with a dropdown, as in the official URL bar.
            let method_color = method_color(&t, &editor.request.method);
            let (_, method_trigger) = ui
                .row()
                .px(8)
                .h(28)
                .gap(4)
                .items_center()
                .rounded(t.radius_sm)
                .hover(|style| style.bg(t.muted))
                .children_with_response(|ui| {
                    ui.text(editor.request.method.clone())
                        .mono()
                        .font_bold()
                        .text_color(method_color);
                    ui.icon(IconName::ChevronDown)
                        .size(12)
                        .text_color(t.muted_foreground);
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
                    }
                }
            });
            let url = ui
                .text_input(&mut editor.request.url)
                .placeholder("https://api.example.com/users")
                .w_fill();
            let submitted = url.submitted();
            // The official URL bar has a </> button that opens Generate Code.
            if ui
                .button("")
                .icon(IconName::Code)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Generate Code"))
                .clicked()
            {
                action = EditorAction::GenerateCode;
            }
            if ui
                .button("")
                .icon(IconName::Save)
                .icon_only()
                .ghost()
                .small()
                .tooltip(tr("Save"))
                .clicked()
            {
                action = EditorAction::Save;
            }
            if ui
                .button(tr("Send"))
                .primary()
                .icon(IconName::Send)
                .clicked()
                || submitted
            {
                action = EditorAction::Send;
            }
        });
    action
}

pub(crate) fn request_panel(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    history: &History,
    code_rows: u32,
    find_want: bool,
    inherited_auth: Option<(String, String)>,
) -> EditorAction {
    // The Params and Headers tables report their Set-as-variable clicks here:
    // (row index, table: 0 = query, 1 = headers).
    let mut set_var_action: Option<(usize, u8)> = None;
    // The Examples tab reports the example whose Try button fired.
    let mut try_example_action: Option<usize> = None;
    // The Message tab of a WebSocket request reports its own actions.
    let mut ws_action = EditorAction::None;
    // The auth tab's Inherit panel reports the collection-settings link.
    let mut open_collection_settings = false;
    ui.column().w_fill().h_fill().gap(8).p(10).children(|ui| {
        let tabs = request_tabs(&editor.request);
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
                    ui.text(tr("Query")).text_sm().muted();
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
                    ui.spacer();
                    ui.row().gap(4).items_center().children(|ui| {
                        ui.text(tr("Path")).text_sm().muted();
                        if ui
                            .button("")
                            .icon(IconName::Help)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Path parameters are substituted into the URL"))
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
                    // The official Headers tab is a plain table with the bulk
                    // editor link below it.
                    if editor.bulk_edit == 2 {
                        bulk_editor(
                            ui,
                            &mut editor.bulk_text,
                            &mut editor.request.headers,
                            &mut editor.bulk_parsed,
                            &mut editor.bulk_edit,
                        );
                    } else {
                        let mut bulk = false;
                        let set_var = kv_table_with(
                            ui,
                            &mut editor.request.headers,
                            tr("Name"),
                            tr("Value"),
                            Some(&mut bulk),
                            TableFlags {
                                set_var: true,
                                ..TableFlags::default()
                            },
                        );
                        if bulk {
                            editor.bulk_edit = 2;
                            editor.bulk_text =
                                apicat_core::bulk::serialize(&editor.request.headers);
                            editor.bulk_parsed = editor.bulk_text.clone();
                        }
                        if let Some(row) = set_var {
                            set_var_action = Some((row, 1));
                        }
                    }
                }
                3 => {
                    if auth_tab(ui, editor, inherited_auth.clone()) {
                        open_collection_settings = true;
                    }
                }
                4 => {
                    // Two tables like the official Vars tab: values on pre request,
                    // expressions on post response.
                    ui.text(tr("Pre Request")).text_sm().muted().font_bold();
                    kv_table(ui, &mut editor.request.vars_pre, tr("Name"), tr("Value"));
                    ui.spacer();
                    ui.text(tr("Post Response")).text_sm().muted().font_bold();
                    kv_table(ui, &mut editor.request.vars_post, tr("Name"), tr("Value"));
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
                    ui.text(tr("Assertions")).text_sm().muted().font_bold();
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
                10 => settings_tab(ui, editor, inherited_auth.clone()),
                12 => {
                    if let Some(index) = examples_tab(ui, editor) {
                        try_example_action = Some(index);
                    }
                }
                _ => history_tab(ui, editor, history),
            });
    });
    if let Some((row, table)) = set_var_action {
        return EditorAction::SetAsVariable { row, table };
    }
    if let Some(index) = try_example_action {
        return EditorAction::TryExample(index);
    }
    if ws_action != EditorAction::None {
        return ws_action;
    }
    if open_collection_settings {
        return EditorAction::OpenCollectionSettings;
    }
    EditorAction::None
}

/// The history of the current request, as the official app shows it in its
/// own tab.
fn history_tab(ui: &mut Ui<'_>, editor: &Editor, history: &History) {
    let t = ui.theme();
    let path = &editor.path;
    let entries: Vec<&HistoryEntry> = history
        .entries
        .iter()
        .filter(|entry| &entry.request_path == path)
        .collect();
    if entries.is_empty() {
        // The official tab shows a centered note when there is nothing yet.
        ui.column()
            .w_fill()
            .items_center()
            .pt(60.0)
            .gap(8.0)
            .children(|ui| {
                ui.icon(IconName::History)
                    .size(28)
                    .text_color(t.muted_foreground);
                ui.text(tr("No request history yet")).font_bold();
                ui.text(tr("Requests you send from this request will show up here."))
                    .muted()
                    .text_sm();
            });
        return;
    }
    ui.scroll().w_fill().h_fill().children(|ui| {
        for entry in entries {
            let (label, color) = match entry.status {
                Some(status) if (200..300).contains(&status) => {
                    (format!("{status} {}", entry.status_text), t.success)
                }
                Some(status) => (format!("{status} {}", entry.status_text), t.danger),
                None => (tr("error").to_string(), t.danger),
            };
            ui.row()
                .w_fill()
                .gap(8)
                .py(6)
                .items_center()
                .children(|ui| {
                    ui.text(entry.method.clone())
                        .mono()
                        .font_bold()
                        .text_color(method_color(&t, &entry.method));
                    ui.column().gap(1).w_fill().children(|ui| {
                        ui.text(entry.url.clone()).truncate();
                        ui.text(entry.sent_at.format("%Y-%m-%d %H:%M:%S").to_string())
                            .text_sm()
                            .muted();
                    });
                    ui.text(label).text_sm().text_color(color);
                });
        }
    });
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
            kv_table(ui, &mut editor.request.body_form, "Key", tr("Value"));
        }
        BodyKind::MultipartForm => {
            // The official multipart table has a Content-Type column as well.
            // A file is a `@file(path)` value: the column holds its type.
            let _ = kv_table_with(
                ui,
                &mut editor.request.body_form,
                "Key",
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
    // The table writes new rows into the blank one at its end. This one is
    // dropped again below, so a row the user emptied stays a row.
    view.push(KeyValue::new("", ""));
    kv_table(ui, &mut view, "File", "Content-Type");
    view.pop();
    for row in &mut view {
        let path = row.key.trim().to_string();
        let content_type = row.value.trim().to_string();
        row.key = "file".to_string();
        row.value = apicat_core::body::file_annotation(&path, &content_type);
        row.content_type = (!content_type.is_empty()).then_some(content_type);
    }
    *rows = view;
}

/// The Body type dropdown at the right end of the request tab row, as in
/// the official app: the modes are grouped Form / Raw / Other.
fn body_kind_dropdown(ui: &mut Ui<'_>, kind: &mut BodyKind) {
    let t = ui.theme();
    let (_, trigger) = ui
        .row()
        .px(8)
        .h(28)
        .gap(4)
        .items_center()
        .rounded(t.radius_sm)
        .hover(|style| style.bg(t.muted))
        .children_with_response(|ui| {
            ui.text(tr(kind.label()));
            ui.icon(IconName::ChevronDown)
                .size(12)
                .text_color(t.muted_foreground);
        });
    ui.dropdown_menu(&trigger).children(|ui| {
        // The official order: Form, Raw, Other.
        let modes = [
            BodyKind::MultipartForm,
            BodyKind::FormUrlEncoded,
            BodyKind::Json,
            BodyKind::Xml,
            BodyKind::Text,
            BodyKind::Sparql,
            BodyKind::File,
            BodyKind::None,
        ];
        for (index, candidate) in modes.into_iter().enumerate() {
            if index == 2 || index == 6 {
                ui.menu_separator();
            }
            let selected = candidate == *kind;
            if ui
                .menu_item(tr(candidate.label()))
                .when(selected, |item| item.icon(IconName::Check))
                .clicked()
            {
                *kind = candidate;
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

/// The auth modes a WebSocket handshake can carry: every scheme that only
/// adds a header. Digest, NTLM and OAuth2 need an HTTP exchange or a token
/// fetch the socket handshake does not run, so the tab hides them instead of
/// sending nothing.
const WS_AUTH_MODES: [AuthMode; 9] = [
    AuthMode::None,
    AuthMode::Inherit,
    AuthMode::Basic,
    AuthMode::Bearer,
    AuthMode::ApiKey,
    AuthMode::Oauth1,
    AuthMode::AwsV4,
    AuthMode::Wsse,
    AuthMode::EdgeGrid,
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
    inherited: Option<(&str, &str)>,
    allowed: Option<&[AuthMode]>,
) -> bool {
    let mut open_settings = false;
    let modes = match allowed {
        Some(allowed) => allowed.to_vec(),
        None => AuthMode::SUPPORTED_MODES.to_vec(),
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
                .menu_item(tr(candidate.label()))
                .when(selected, |item| item.icon(IconName::Check))
                .clicked()
            {
                *mode = *candidate;
                // Official Bruno replaces the auth block on a mode switch:
                // keep only fields the new mode knows with actual values, so
                // one mode's credentials never leak into another mode's
                // block in the file.
                candidate.prune_fields(fields);
            }
        }
    });
    ui.text(tr("Values accept {{variable}} references; they resolve at request time from the collection, the environment, or process environment variables."))
        .text_sm()
        .muted();
    ui.separator();
    match mode {
        AuthMode::None => {
            ui.text(tr("No authentication is added by this request."))
                .muted()
                .text_sm();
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
            auth_row(ui, tr("Placement"), |ui| {
                let mut placement =
                    if auth_field_str(fields, "placement").eq_ignore_ascii_case("queryparams") {
                        1
                    } else {
                        0
                    };
                if ui
                    .select(
                        &mut placement,
                        &[(0usize, "Header"), (1, tr("Query parameters"))],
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
            auth_row(ui, tr("Grant type"), |ui| {
                let mut grant =
                    if auth_field_str(fields, "grant_type").eq_ignore_ascii_case("password") {
                        1
                    } else {
                        0
                    };
                if ui
                    .select(
                        &mut grant,
                        &[
                            (0usize, tr("Client Credentials")),
                            (1, tr("Password Credentials")),
                        ],
                    )
                    .w_fill()
                    .changed()
                {
                    *auth_field_mut(fields, "grant_type") = if grant == 1 {
                        "password".to_string()
                    } else {
                        "client_credentials".to_string()
                    };
                }
            });
            auth_row(ui, tr("Access token URL"), |ui| {
                ui.text_input(auth_field_mut(fields, "access_token_url"))
                    .w_fill();
            });
            auth_row(ui, tr("Client ID"), |ui| {
                ui.text_input(auth_field_mut(fields, "client_id")).w_fill();
            });
            auth_row(ui, tr("Client secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "client_secret"),
                    "client_secret",
                    visible,
                );
            });
            auth_row(ui, tr("Scope"), |ui| {
                ui.text_input(auth_field_mut(fields, "scope")).w_fill();
            });
            if auth_field_str(fields, "grant_type").eq_ignore_ascii_case("password") {
                auth_row(ui, tr("Username"), |ui| {
                    ui.text_input(auth_field_mut(fields, "username")).w_fill();
                });
                auth_row(ui, tr("Password"), |ui| {
                    secret_value(ui, auth_field_mut(fields, "password"), "password", visible);
                });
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
            auth_row(ui, tr("Consumer key"), |ui| {
                ui.text_input(auth_field_mut(fields, "consumer_key"))
                    .w_fill();
            });
            auth_row(ui, tr("Consumer secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "consumer_secret"),
                    "consumer_secret",
                    visible,
                );
            });
            auth_row(ui, tr("Access token"), |ui| {
                ui.text_input(auth_field_mut(fields, "access_token"))
                    .w_fill();
            });
            auth_row(ui, tr("Token secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "token_secret"),
                    "token_secret",
                    visible,
                );
            });
            auth_row(ui, tr("Signature method"), |ui| {
                let methods = ["HMAC-SHA1", "HMAC-SHA256", "PLAINTEXT"];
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
            auth_row(ui, tr("Add params to"), |ui| {
                let placements = ["header", "queryparams", "body"];
                let mut placement_index = placements
                    .iter()
                    .position(|placement| auth_field_str(fields, "add_params_to") == *placement)
                    .unwrap_or(0);
                let placement_labels: Vec<(usize, &str)> = vec![
                    (0usize, tr("Header")),
                    (1, tr("Query params")),
                    (2, tr("Body")),
                ];
                if ui
                    .select(&mut placement_index, &placement_labels)
                    .w_fill()
                    .changed()
                {
                    *auth_field_mut(fields, "add_params_to") =
                        placements[placement_index].to_string();
                }
            });
            auth_row(ui, tr("Realm"), |ui| {
                ui.text_input(auth_field_mut(fields, "realm"))
                    .placeholder(tr("Optional"))
                    .w_fill();
            });
            auth_row(ui, tr("Nonce"), |ui| {
                ui.text_input(auth_field_mut(fields, "nonce"))
                    .placeholder(tr("Auto-generated"))
                    .w_fill();
            });
            auth_row(ui, tr("Timestamp"), |ui| {
                ui.text_input(auth_field_mut(fields, "timestamp"))
                    .placeholder(tr("Current Unix time"))
                    .w_fill();
            });
            auth_row(ui, tr("Version"), |ui| {
                ui.text_input(auth_field_mut(fields, "version"))
                    .placeholder("1.0")
                    .w_fill();
            });
        }
        AuthMode::AwsV4 => {
            auth_row(ui, tr("Access key ID"), |ui| {
                ui.text_input(auth_field_mut(fields, "accessKeyId"))
                    .w_fill();
            });
            auth_row(ui, tr("Secret access key"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "secretAccessKey"),
                    "secretAccessKey",
                    visible,
                );
            });
            auth_row(ui, tr("Session token"), |ui| {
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
        }
        AuthMode::EdgeGrid => {
            auth_row(ui, tr("Client token"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "clientToken"),
                    "clientToken",
                    visible,
                );
            });
            auth_row(ui, tr("Access token"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "accessToken"),
                    "accessToken",
                    visible,
                );
            });
            auth_row(ui, tr("Client secret"), |ui| {
                secret_value(
                    ui,
                    auth_field_mut(fields, "clientSecret"),
                    "clientSecret",
                    visible,
                );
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

/// Tags as removable chips plus an input that adds on Enter, as the official
/// TagList does. Commas separate a pasted list.
fn tags_editor(ui: &mut Ui<'_>, tags: &mut Vec<String>, input: &mut String) {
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
        .placeholder(tr("Add a tag and press Enter"))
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

pub(crate) fn settings_tab(
    ui: &mut Ui<'_>,
    editor: &mut Editor,
    inherited_auth: Option<(String, String)>,
) {
    let t = ui.theme();
    ui.text(tr("Configure request settings for this item."))
        .text_sm()
        .muted();
    ui.text(tr("Tags")).text_sm().muted().font_bold();
    tags_editor(ui, &mut editor.request.tags, &mut editor.tag_input);
    // Folder tags cascade into the request and the runner's filters see the
    // effective set, so show where the inherited ones come from.
    ui.separator();
    // Label on the left, switch on the right, as in the official pane.
    let mut switch_row = |ui: &mut Ui<'_>, label: &str, hint: &str, value: &mut bool| {
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            ui.column().w_fill().children(|ui| {
                ui.text(label.to_string()).text_sm();
                ui.text(hint.to_string()).text_sm().muted();
            });
            ui.checkbox(value, "");
        });
    };
    // A WebSocket request has no redirects, TLS switch or URL encoding: its
    // settings are the handshake timeout and the keep-alive ping interval.
    let ws = editor.request.is_websocket();
    if !ws {
        let mut follow = editor.request.follow_redirects.unwrap_or(true);
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            ui.column().w_fill().children(|ui| {
                ui.text(tr("Follow Redirects")).text_sm();
                ui.text(tr("Automatically follow query parameters in the URL."))
                    .text_sm()
                    .muted();
            });
            ui.checkbox(&mut follow, "");
        });
        if follow != editor.request.follow_redirects.unwrap_or(true) {
            editor.request.follow_redirects = Some(follow);
        }
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            ui.column().w_fill().children(|ui| {
                ui.text(tr("Verify TLS certificate")).text_sm();
                ui.text(tr(
                    "Follows the global Verify TLS certificates setting in Preferences.",
                ))
                .text_sm()
                .muted();
            });
        });
        let mut encode = editor.request.encode_url.unwrap_or(false);
        ui.row().w_fill().gap(16).items_center().children(|ui| {
            ui.column().w_fill().children(|ui| {
                ui.text(tr("URL Encoding")).text_sm();
                ui.text(tr("Encode URL characters automatically."))
                    .text_sm()
                    .muted();
            });
            ui.checkbox(&mut encode, "");
        });
        if encode != editor.request.encode_url.unwrap_or(false) {
            editor.request.encode_url = Some(encode);
        }
    }
    let _ = &mut switch_row;
    ui.spacer();
    ui.row().gap(8).items_center().children(|ui| {
        ui.text(tr("Timeout (ms)")).text_sm().muted();
        let mut timeout = editor
            .request
            .timeout_ms
            .map(|value| value.to_string())
            .unwrap_or_default();
        if ui
            .text_input(&mut timeout)
            .placeholder("30000")
            .w(140)
            .changed()
        {
            editor.request.timeout_ms = timeout.trim().parse::<u64>().ok();
        }
    });
    if ws {
        ui.text(tr(
            "The handshake times out after this; 0 disables the timeout.",
        ))
        .text_sm()
        .muted();
        ui.row().gap(8).items_center().children(|ui| {
            ui.text(tr("Keep-alive (ms)")).text_sm().muted();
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
        ui.text(tr("Ping the server this often; 0 disables the keep-alive."))
            .text_sm()
            .muted();
    } else {
        ui.text(tr("Use 0 for no timeout, for example with SSE streams."))
            .text_sm()
            .muted();
    }
    ui.separator();
    ui.text(trf(
        "File: {path}",
        &[("path", &editor.path.display().to_string())],
    ))
    .text_sm()
    .muted();
    ui.text(trf(
        "Body kind: {kind}",
        &[("kind", tr(editor.request.body_kind.label()))],
    ))
    .text_sm()
    .muted();
    let auth_label = match editor.request.auth_mode {
        AuthMode::Inherit => match &inherited_auth {
            Some((source, label)) => {
                format!("{} ({source}: {label})", tr("Inherit"))
            }
            None => tr("Inherit").to_string(),
        },
        other => tr(other.label()).to_string(),
    };
    ui.text(trf("Auth: {auth}", &[("auth", &auth_label)]))
        .text_sm()
        .muted()
        .text_color(t.muted_foreground);
}
