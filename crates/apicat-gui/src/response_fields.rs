//! The response field picker: extract a JSON/XML field into an assertion,
//! a post-response variable, or a copied path expression.

use super::*;
use apicat_core::response_fields::ResponseField;

pub(crate) struct ResponseFieldsState {
    /// The request tab the fields were read from; writes land there even if
    /// the active tab changes while the sheet is open.
    tab: Option<usize>,
    fields: Vec<ResponseField>,
    search: String,
    selected: Option<usize>,
    variable_name: String,
    message: Option<String>,
}

/// Appends a key/value row before the table's trailing blank placeholder, so
/// the placeholder never ends up between real rows.
pub(crate) fn push_before_blank_row(rows: &mut Vec<KeyValue>, row: KeyValue) {
    let trailing_blank = rows
        .last()
        .is_some_and(|last| last.key.is_empty() && last.value.is_empty());
    if trailing_blank {
        rows.insert(rows.len() - 1, row);
    } else {
        rows.push(row);
    }
}

/// Appends an assertion row before the assert table's trailing blank row.
fn push_assertion_row(rows: &mut Vec<KeyValue>, row: KeyValue) {
    let trailing_blank = rows.last().is_some_and(|last| {
        last.key.is_empty()
            && matches!(
                apicat_core::assertion::Operator::parse(&last.value),
                (apicat_core::assertion::Operator::Eq, "")
            )
    });
    if trailing_blank {
        rows.insert(rows.len() - 1, row);
    } else {
        rows.push(row);
    }
}

/// Whether a field is visible for the given lowercase search query.
fn field_matches(field: &ResponseField, query: &str) -> bool {
    query.is_empty()
        || field.path.to_lowercase().contains(query)
        || field.value.to_lowercase().contains(query)
}

/// Whether a variable name is usable without braces or whitespace.
pub(crate) fn valid_variable_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty()
        && !name
            .chars()
            .any(|ch| ch.is_whitespace() || ch == '{' || ch == '}')
}

/// Suggests a variable name from the field's path.
pub(crate) fn suggest_variable_name(path: &str) -> String {
    let last = path.rsplit(['/', '.']).next().unwrap_or(path);
    let last = last.trim_start_matches('@');
    let base = last.split('[').next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == '_' || ch == '-' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('_');
    if cleaned.is_empty() {
        "value".to_string()
    } else {
        cleaned.to_string()
    }
}

impl ApicatApp {
    pub(crate) fn open_response_fields(&mut self, ui: &mut Ui<'_>) {
        let tab = self.active_tab;
        let built = {
            let Some(editor) = self.active_editor() else {
                return;
            };
            let Some(response) = editor
                .response
                .as_ref()
                .and_then(|run| run.response.as_ref())
            else {
                return;
            };
            match editor.response_format {
                ResponseFormat::Json => {
                    match serde_json::from_str::<serde_json::Value>(&response.text) {
                        Ok(value) => (apicat_core::response_fields::json_fields(&value), None),
                        Err(_) => (
                            Vec::new(),
                            Some(tr("Response body is not valid JSON.").to_string()),
                        ),
                    }
                }
                ResponseFormat::Xml => {
                    let fields = apicat_core::response_fields::xml_fields(&response.text);
                    let message = if fields.is_empty() && !response.text.trim().is_empty() {
                        Some(tr("Response body is not valid XML.").to_string())
                    } else {
                        None
                    };
                    (fields, message)
                }
                _ => (
                    Vec::new(),
                    Some(tr("Choose JSON or XML response format to extract fields.").to_string()),
                ),
            }
        };
        let (fields, message) = built;
        let (selected, variable_name) = fields
            .first()
            .map(|field| (Some(0), suggest_variable_name(&field.path)))
            .unwrap_or((None, String::new()));
        self.response_fields = Some(ResponseFieldsState {
            tab,
            fields,
            search: String::new(),
            selected,
            variable_name,
            message,
        });
        ui.open_dialog("response-fields");
    }

    pub(crate) fn response_fields_sheet(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("response-fields") {
            self.response_fields = None;
            return;
        }
        let Some(state) = self.response_fields.as_mut() else {
            return;
        };
        let t = ui.theme();
        let mut select_field: Option<usize> = None;
        let mut copy: Option<String> = None;
        let mut add_assertion: Option<(String, String)> = None;
        let mut extract: Option<(String, String)> = None;
        let target_tab = state.tab;
        let ResponseFieldsState {
            tab: _,
            fields,
            search,
            selected,
            variable_name,
            message,
        } = state;
        ui.sheet("response-fields")
            .title(tr("Response fields"))
            .size(560.0)
            .children(|ui| {
                ui.column().w_fill().h_fill().gap(10).children(|ui| {
                    ui.text_input(search)
                        .placeholder(tr("Search fields"))
                        .w_fill();
                    if let Some(message) = message.as_deref() {
                        ui.text(message).text_sm().muted();
                    }
                    if fields.is_empty() {
                        if message.is_none() {
                            ui.text(tr("No fields found in the response."))
                                .text_sm()
                                .muted();
                        }
                        return;
                    }
                    let query = search.trim().to_lowercase();
                    let mut first_match: Option<usize> = None;
                    ui.scroll().w_fill().h(380.0).children(|ui| {
                        for (index, field) in fields.iter().enumerate() {
                            if !field_matches(field, &query) {
                                continue;
                            }
                            if first_match.is_none() {
                                first_match = Some(index);
                            }
                            let is_selected = *selected == Some(index);
                            let (_, response) = ui
                                .row()
                                .w_fill()
                                .p(5)
                                .gap(8)
                                .items_center()
                                .rounded(t.radius_sm)
                                .when(is_selected, |row| row.bg(t.muted))
                                .hover(|style| style.bg(t.muted))
                                .children_with_response(|ui| {
                                    ui.column().w_fill().gap(1).children(|ui| {
                                        ui.text(field.path.as_str()).mono().text_sm().truncate();
                                        ui.text(field.value.as_str()).text_sm().muted().truncate();
                                    });
                                    ui.text(field.kind).text_sm().muted();
                                });
                            if response.clicked() {
                                select_field = Some(index);
                            }
                        }
                        // A query that matches nothing renders an empty list, so
                        // say so instead of leaving a blank panel.
                        if first_match.is_none() {
                            ui.text(tr("No matching fields")).text_sm().muted();
                        }
                    });
                    // A hidden selection from a previous query must not keep
                    // acting on a field the user can no longer see.
                    if selected.is_none_or(|index| {
                        !fields
                            .get(index)
                            .is_some_and(|field| field_matches(field, &query))
                    }) {
                        *selected = first_match;
                    }
                    if let Some(index) = *selected {
                        if let Some(field) = fields.get(index) {
                            ui.separator();
                            ui.text(field.expression.as_str())
                                .mono()
                                .text_sm()
                                .selectable();
                            ui.text(field.value.as_str()).text_sm().muted().truncate();
                            ui.row().gap(8).children(|ui| {
                                if ui
                                    .button(tr("Copy path"))
                                    .small()
                                    .outline()
                                    .icon(IconName::Copy)
                                    .clicked()
                                {
                                    copy = Some(field.expression.clone());
                                }
                                if ui
                                    .button(tr("Add assertion"))
                                    .small()
                                    .outline()
                                    .icon(IconName::Check)
                                    .clicked()
                                {
                                    add_assertion =
                                        Some((field.expression.clone(), field.assertion.clone()));
                                }
                            });
                            ui.row().gap(8).items_center().children(|ui| {
                                ui.text(tr("Variable name")).text_sm();
                                ui.text_input(variable_name).placeholder("name").w_fill();
                                let valid = valid_variable_name(variable_name);
                                if ui
                                    .button(tr("Extract variable"))
                                    .small()
                                    .primary()
                                    .disabled(!valid)
                                    .clicked()
                                    && valid
                                {
                                    extract = Some((
                                        variable_name.trim().to_string(),
                                        field.variable.clone(),
                                    ));
                                }
                            });
                        }
                    }
                });
            });
        if let Some(index) = select_field {
            if let Some(state) = self.response_fields.as_mut() {
                state.selected = Some(index);
                if let Some(field) = state.fields.get(index) {
                    let suggestion = suggest_variable_name(&field.path);
                    if valid_variable_name(&suggestion) {
                        state.variable_name = suggestion;
                    }
                }
            }
        }
        if let Some(expression) = copy {
            ui.copy_text(expression);
            self.set_status(tr("Path copied to clipboard"), false);
        }
        if let Some((expression, value)) = add_assertion {
            let Some(index) = target_tab else {
                return;
            };
            let Some(editor) = self.editors.get_mut(index) else {
                return;
            };
            if let Some(row) = editor
                .request
                .asserts
                .iter_mut()
                .find(|row| row.key == expression)
            {
                row.value = value;
                row.enabled = true;
            } else {
                push_assertion_row(
                    &mut editor.request.asserts,
                    KeyValue::new(expression, value),
                );
            }
            self.set_status(tr("Assertion added"), false);
        }
        if let Some((name, value)) = extract {
            let Some(index) = target_tab else {
                return;
            };
            let Some(editor) = self.editors.get_mut(index) else {
                return;
            };
            if let Some(row) = editor
                .request
                .vars_post
                .iter_mut()
                .find(|row| row.key == name)
            {
                row.value = value;
                row.enabled = true;
            } else {
                push_before_blank_row(&mut editor.request.vars_post, KeyValue::new(name, value));
            }
            self.set_status(tr("Variable added to post-response vars"), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_variable_names_from_json_and_xml_paths() {
        assert_eq!(suggest_variable_name("user.id"), "id");
        assert_eq!(suggest_variable_name("items[0].sku"), "sku");
        assert_eq!(suggest_variable_name("/catalog/book[2]/title"), "title");
        assert_eq!(suggest_variable_name("/catalog/book[1]/@id"), "id");
        assert_eq!(suggest_variable_name("[0]"), "value");
    }

    #[test]
    fn rejects_names_with_braces_or_spaces() {
        assert!(valid_variable_name("token"));
        assert!(valid_variable_name("user.id"));
        assert!(!valid_variable_name(""));
        assert!(!valid_variable_name("bad name"));
        assert!(!valid_variable_name("{{token}}"));
    }

    #[test]
    fn search_matches_paths_and_values_case_insensitively() {
        let field = ResponseField {
            path: "slideshow.title".to_string(),
            expression: "res.body.slideshow.title".to_string(),
            variable: "$res.body.slideshow.title".to_string(),
            value: "Sample Slide Show".to_string(),
            assertion: "Sample Slide Show".to_string(),
            kind: "string",
        };
        assert!(field_matches(&field, ""));
        assert!(field_matches(&field, "title"));
        assert!(field_matches(&field, "slide show"));
        assert!(!field_matches(&field, "zzzz"));
    }

    #[test]
    fn rows_are_inserted_before_the_blank_placeholder() {
        let mut rows = vec![KeyValue::new("old", "eq 1"), KeyValue::new("", "")];
        push_before_blank_row(&mut rows, KeyValue::new("token", "$res.body.id"));
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1].key, "token");
        assert!(rows[2].key.is_empty() && rows[2].value.is_empty());

        let mut assertions = vec![KeyValue::new("res.status", "eq 200"), KeyValue::new("", "")];
        push_assertion_row(&mut assertions, KeyValue::new("res.body.id", "eq 7"));
        assert_eq!(assertions.len(), 3);
        assert_eq!(assertions[1].key, "res.body.id");
        assert!(assertions[2].key.is_empty());
    }
}
