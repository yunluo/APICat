//! Request/response tab strips and their overflow menus.

use super::*;
use crate::request::method_color;

pub(crate) fn scrollable_tabs<'u, 'a, V: PartialEq + Clone, T: Display>(
    ui: &'u mut Ui<'a>,
    value: &'u mut V,
    tabs: &'u [(V, T)],
) {
    let t = ui.theme();
    ui.scroll()
        .flex_row()
        .w_fill()
        .h(t.control_height + 2.0)
        .children(|ui| {
            ui.tabs(value, tabs).line();
        });
}

/// Estimated width of one tab label, including the tab's horizontal padding.
/// Labels with counts or CJK characters are wider, so callers sizing a tab
/// strip measure each label instead of assuming a fixed tab width.
pub(crate) fn tab_label_width(label: &str) -> f32 {
    label
        .chars()
        .map(|ch| if ch.is_ascii() { 7.0 } else { 12.5 })
        .sum::<f32>()
        + 26.0
}

/// How many tabs of `tabs` fit inline in the current row, leaving `reserve`
/// pixels for trailing controls and for the ">>" overflow trigger when not
/// every tab fits.
pub(crate) fn fit_tab_count(ui: &mut Ui<'_>, tabs: &[(usize, String)], reserve: f32) -> usize {
    let label_width = tab_label_width;
    let available = (ui.available_width() - reserve).max(0.0);
    let total: f32 = tabs.iter().map(|(_, label)| label_width(label)).sum();
    if total <= available {
        return tabs.len();
    }
    let available = (available - 36.0).max(0.0);
    let mut used = 0.0;
    let mut count = 0;
    for (_, label) in tabs {
        let width = label_width(label);
        if used + width > available && count > 0 {
            break;
        }
        used += width;
        count += 1;
    }
    count.max(1)
}

/// Tab strip where at most `visible` tabs show inline and the rest live in an
/// overflow ">>" menu, as in the official tab bars. An overflowing active tab
/// swaps into the last visible slot so its content stays labelled. `trailing`
/// draws extras at the right end of the row (e.g. the Body type dropdown).
pub(crate) fn overflow_tabs<'u, 'a, V: PartialEq + Clone + 'u, T: Display + Clone + 'u>(
    ui: &'u mut Ui<'a>,
    value: &'u mut V,
    tabs: &'u [(V, T)],
    visible: usize,
    trailing: impl FnOnce(&mut Ui<'_>),
) {
    let t = ui.theme();
    let active = tabs.iter().position(|(tab, _)| tab == value);
    let mut shown: Vec<usize> = (0..tabs.len().min(visible)).collect();
    if let Some(active_index) = active {
        if !shown.contains(&active_index) {
            let last_slot = shown.len() - 1;
            shown[last_slot] = active_index;
        }
    }
    ui.row()
        .w_fill()
        .h(t.control_height + 2.0)
        .gap(4)
        .items_center()
        .children(|ui| {
            let overflow: Vec<usize> = (0..tabs.len())
                .filter(|index| !shown.contains(index))
                .collect();
            let shown_tabs: Vec<(V, T)> = shown.iter().map(|&index| tabs[index].clone()).collect();
            ui.tabs(value, &shown_tabs).line();
            if !overflow.is_empty() {
                // The official bar uses a literal ">>" overflow marker; the
                // More icon renders empty in icon-only buttons.
                let trigger = ui
                    .button(">>")
                    .ghost()
                    .small()
                    .tooltip(tr("More tabs"))
                    .response();
                ui.dropdown_menu(&trigger).children(|ui| {
                    for index in &overflow {
                        let selected = active == Some(*index);
                        if ui
                            .menu_item(&tabs[*index].1)
                            .when(selected, |item| item.icon(IconName::Check))
                            .clicked()
                        {
                            *value = tabs[*index].0.clone();
                        }
                    }
                });
            }
            trailing(ui);
        });
}

/// The tab a freshly opened request starts on, following the official
/// `getDefaultRequestPaneTab`: with no enabled query params and a body mode
/// set, the request opens on Body; otherwise Params. WebSocket requests open
/// on their Message tab.
pub(crate) fn default_request_tab(request: &Request) -> usize {
    if request.is_websocket() {
        return 1;
    }
    let has_enabled_params = request
        .query
        .iter()
        .any(|param| param.enabled && (!param.key.is_empty() || !param.value.is_empty()));
    if !has_enabled_params && request.body_kind != BodyKind::None {
        1
    } else {
        0
    }
}

/// The request pane tabs, in the official order, with the indicators the
/// official app shows: a count of the enabled entries, or a dot when the tab
/// holds something.
pub(crate) fn request_tabs(request: &Request, inherited_has_auth: bool) -> Vec<(usize, String)> {
    // The blank row the tables keep at their bottom is not a real entry.
    let count = |rows: &[KeyValue]| {
        rows.iter()
            .filter(|row| row.enabled && !row.key.is_empty())
            .count()
    };
    let headers = count(&request.headers);
    let has_auth = match request.auth_mode {
        AuthMode::None => false,
        AuthMode::Inherit => inherited_has_auth,
        _ => true,
    };
    let has_docs = !request.docs.trim().is_empty();
    let has_tags = !request.tags.is_empty();
    // The official WebSocket pane offers Message, Headers, Auth, Settings and
    // Docs, in that order.
    if request.is_websocket() {
        let entries: [(usize, &str, Indicator); 5] = [
            (1, tr("Message"), Indicator::None),
            (2, tr("Headers"), Indicator::Count(headers)),
            (3, tr("Auth"), Indicator::Dot(has_auth)),
            (10, tr("Settings"), Indicator::None),
            (8, tr("Docs"), Indicator::Dot(has_docs)),
        ];
        return labeled_tabs(&entries);
    }
    let params = count(&request.query);
    let vars = count(&request.vars_pre) + count(&request.vars_post);
    let asserts = count(&request.asserts);
    let has_body = request.body_kind != BodyKind::None;
    let has_script =
        !request.script_pre.trim().is_empty() || !request.script_post.trim().is_empty();
    let has_tests = !request.tests.trim().is_empty();

    // Official order: Params, Body, Headers, Auth, Vars, Script, Assert,
    // Tests, Docs, Settings. Examples is the only extra tab, kept after the
    // official ones and only while the request actually has examples.
    let mut entries: Vec<(usize, &str, Indicator)> = vec![
        (0, tr("Params"), Indicator::Count(params)),
        (1, tr("Body"), Indicator::Dot(has_body)),
        (2, tr("Headers"), Indicator::Count(headers)),
        (3, tr("Auth"), Indicator::Dot(has_auth)),
        (4, tr("Vars"), Indicator::Count(vars)),
        (5, tr("Script"), Indicator::Dot(has_script)),
        (6, tr("Assert"), Indicator::Count(asserts)),
        (7, tr("Tests"), Indicator::Dot(has_tests)),
        (8, tr("Docs"), Indicator::Dot(has_docs)),
        (10, tr("Settings"), Indicator::Dot(has_tags)),
    ];
    if !request.examples.is_empty() {
        entries.push((12, tr("Examples"), Indicator::Count(request.examples.len())));
    }
    labeled_tabs(&entries)
}

/// Turns tab entries into their labels, with the count or dot indicator.
fn labeled_tabs(entries: &[(usize, &str, Indicator)]) -> Vec<(usize, String)> {
    entries
        .iter()
        .map(|(index, label, indicator)| {
            let label = match indicator {
                Indicator::Count(count) if *count > 0 => format!("{label} {count}"),
                Indicator::Count(_) => label.to_string(),
                Indicator::Dot(true) => format!("{label} •"),
                Indicator::Dot(false) => label.to_string(),
                Indicator::None => label.to_string(),
            };
            (*index, label)
        })
        .collect()
}

/// What a tab shows next to its name.
enum Indicator {
    /// The number of enabled entries in the tab.
    Count(usize),
    /// Whether the tab holds anything.
    Dot(bool),
    /// No indicator, as on the official WebSocket Message/Settings tabs.
    None,
}
/// Response tabs mirror the official pane: Response, Headers (with its
/// enabled header count), Timeline, Tests (with its result count). The
/// History tab that follows them is an APICat extension (official Bruno keeps
/// no response history) and carries the number of kept responses.
pub(crate) fn response_tabs(
    headers_count: usize,
    tests_total: usize,
    tests_failed: usize,
    history_count: usize,
) -> Vec<(usize, String)> {
    let headers = if headers_count > 0 {
        format!("{} {headers_count}", tr("Headers"))
    } else {
        tr("Headers").to_string()
    };
    let tests = if tests_total == 0 {
        tr("Tests").to_string()
    } else if tests_failed > 0 {
        format!("{} {tests_failed}", tr("Tests"))
    } else {
        format!("{} {tests_total}", tr("Tests"))
    };
    let history = if history_count > 0 {
        format!("{} {history_count}", tr("History"))
    } else {
        tr("History").to_string()
    };
    vec![
        (0, tr("Response").to_string()),
        (1, headers),
        (2, tr("Timeline").to_string()),
        (3, tests),
        (4, history),
    ]
}

/// The runner's response pane keeps the request pane's four tabs without the
/// History tab, which belongs to a request the editor holds.
pub(crate) fn runner_response_tabs(
    headers_count: usize,
    tests_total: usize,
    tests_failed: usize,
) -> Vec<(usize, String)> {
    let mut tabs = response_tabs(headers_count, tests_total, tests_failed, 0);
    tabs.pop();
    tabs
}

pub(crate) fn prefs_tabs() -> Vec<(usize, String)> {
    [
        (0, tr("General")),
        (1, tr("Themes")),
        (2, tr("Display")),
        (3, tr("Keybindings")),
        (4, tr("About")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect()
}

/// The settings tabs, in the official order: collection settings offer
/// Overview, Headers, Vars, Auth, Script, Tests and Settings; folder settings
/// offer Headers, Script, Test, Vars, Auth, Docs and Settings.
pub(crate) fn settings_tabs(is_collection: bool) -> Vec<(usize, String)> {
    let entries: &[(usize, &str)] = if is_collection {
        &[
            (0, tr("Overview")),
            (1, tr("Headers")),
            (3, tr("Vars")),
            (2, tr("Auth")),
            (4, tr("Script")),
            (5, tr("Tests")),
            (7, tr("Settings")),
        ]
    } else {
        &[
            (1, tr("Headers")),
            (4, tr("Script")),
            (5, tr("Test")),
            (3, tr("Vars")),
            (2, tr("Auth")),
            (6, tr("Docs")),
            (7, tr("Settings")),
        ]
    };
    entries
        .iter()
        .map(|(index, label)| (*index, label.to_string()))
        .collect()
}

/// An action requested from the tab strip.
impl ApicatApp {
    pub(crate) fn close_tab_now(&mut self, index: usize) {
        if index >= self.editors.len() {
            return;
        }
        // A closed transient tab is discarded: its temp file goes with it.
        if self.editors[index].transient {
            let _ = std::fs::remove_file(&self.editors[index].path);
        }
        self.editors.remove(index);
        if self.editors.is_empty() {
            self.active_tab = None;
            self.selected = None;
            return;
        }
        let next = index.min(self.editors.len() - 1);
        self.active_tab = Some(next);
        self.selected = Some(self.editors[next].path.clone());
        self.reveal_active_in_sidebar();
    }

    pub(crate) fn close_tab(&mut self, index: usize, ui: &mut Ui<'_>) {
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        // A transient tab closes without a save prompt: saving is an explicit
        // Ctrl+S, which asks where to keep it.
        if editor.transient || !editor.dirty() {
            self.close_tab_now(index);
        } else {
            self.pending_close = Some(index);
            ui.open_dialog("close-tab");
        }
    }

    /// Creates a transient request: a real file in the session's temp
    /// directory, named `Untitled N`, as in the official tab's "+" button.
    pub(crate) fn new_transient_request(&mut self) {
        let _ = std::fs::create_dir_all(&self.transient_dir);
        self.transient_count += 1;
        let name = format!("Untitled {}", self.transient_count);
        let request = Request::new(name.clone(), "GET");
        let file = self
            .transient_dir
            .join(format!("{}.bru", sanitize_file_name(&name)));
        if let Err(error) = save_request(&file, &request) {
            self.set_status(
                trf(
                    "Could not create transient request: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            );
            return;
        }
        let mut editor = Editor::new(file, request);
        editor.transient = true;
        self.editors.push(editor);
        self.active_tab = Some(self.editors.len() - 1);
        self.runner_active = false;
        self.env_editor_active = false;
        self.sync_selection();
    }

    pub(crate) fn cycle_tab(&mut self, direction: isize) {
        let count = self.editors.len();
        if count < 2 {
            return;
        }
        let current = self.active_tab.unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(count as isize) as usize;
        self.active_tab = Some(next);
        self.runner_active = false;
        self.env_editor_active = false;
        self.sync_selection();
        self.reveal_active_in_sidebar();
    }

    pub(crate) fn apply_tab_actions(&mut self, ui: &mut Ui<'_>, actions: Vec<TabAction>) {
        for action in actions {
            match action {
                TabAction::Activate(index) => {
                    if index < self.editors.len() {
                        self.active_tab = Some(index);
                        self.runner_active = false;
                        self.env_editor_active = false;
                        self.sync_selection();
                        self.reveal_active_in_sidebar();
                    }
                }
                TabAction::NewRequest => {
                    if self.collection.is_some() {
                        self.begin_new_item(false);
                        ui.open_dialog("new-item");
                    }
                }
                TabAction::CloneRequest(path) => {
                    self.clone_item(path);
                }
                TabAction::RevertChanges(index) => {
                    let Some(editor) = self.editors.get(index) else {
                        continue;
                    };
                    let path = editor.path.clone();
                    let transient = editor.transient;
                    let Some(request) = self
                        .collection
                        .as_ref()
                        .and_then(|collection| collection.find(&path))
                        .and_then(|item| item.request.clone())
                    else {
                        continue;
                    };
                    let mut fresh = Editor::new(path, request);
                    fresh.transient = transient;
                    self.editors[index] = fresh;
                }
                TabAction::Close(index) => {
                    self.close_tab(index, ui);
                }
                TabAction::SaveAndClose(index) => {
                    let Some(editor) = self.editors.get(index) else {
                        continue;
                    };
                    let (dirty, transient) = (editor.dirty(), editor.transient);
                    if transient {
                        if dirty {
                            // A transient request has no file yet: saving asks
                            // where to keep it, then replaces this tab.
                            self.active_tab = Some(index);
                            self.sync_selection();
                            self.begin_save_transient(ui);
                        } else {
                            self.close_tab_now(index);
                        }
                    } else if !dirty || self.save_editor_at(index) {
                        self.close_tab_now(index);
                    }
                }
                TabAction::CloseOthers(keep) => {
                    let targets = (0..self.editors.len())
                        .filter(|index| *index != keep)
                        .collect();
                    self.close_tabs_batch(ui, targets, Some(keep));
                }
                TabAction::CloseLeftOf(keep) => {
                    let targets = (0..keep.min(self.editors.len())).collect();
                    self.close_tabs_batch(ui, targets, Some(keep));
                }
                TabAction::CloseRightOf(keep) => {
                    let targets =
                        ((keep + 1).min(self.editors.len())..self.editors.len()).collect();
                    self.close_tabs_batch(ui, targets, Some(keep));
                }
                TabAction::CloseSaved => {
                    for index in (0..self.editors.len()).rev() {
                        if !self.editors[index].dirty() {
                            self.close_tab_now(index);
                        }
                    }
                }
                TabAction::CloseAll => {
                    self.close_all_tabs(ui);
                }
                TabAction::CloseRunner => {
                    if self.runner.as_ref().is_some_and(|runner| runner.running) {
                        self.set_status(tr("A run is in progress; wait for it to finish"), true);
                    } else {
                        // A pending single-request re-run belongs to this
                        // runner; dropping the tab drops it too.
                        self.rerun_rx = None;
                        self.runner = None;
                        self.runner_active = false;
                    }
                }
            }
        }
    }
}

impl ApicatApp {
    pub(crate) fn tab_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let mut actions: Vec<TabAction> = Vec::new();
        ui.column().w_fill().children(|ui| {
            ui.scroll()
                .flex_row()
                .w_fill()
                .h(TAB_BAR_HEIGHT)
                .px(6)
                .gap(4)
                .items_center()
                .children(|ui| {
                    let count = self.editors.len();
                    for (index, editor) in self.editors.iter().enumerate() {
                        // While the environments editor or runner owns the main
                        // area no request tab is active, so clicking the
                        // previously active request returns to it.
                        let active = self.active_tab == Some(index)
                            && !self.env_editor_active
                            && !self.runner_active;
                        let method = editor.request.method.clone();
                        let name = truncate_chars(&editor.request.name, 30);
                        let dirty = editor.dirty();
                        let width = tab_width(&name);
                        let mut close_clicked = false;
                        let (_, response) = ui
                            .row()
                            .w(width)
                            .h(28)
                            .px(8)
                            .gap(6)
                            .items_center()
                            .rounded(t.radius_sm)
                            .when(active, |row| row.bg(t.background).border(1, t.border))
                            .when(!active, |row| row.hover(|style| style.bg(t.muted)))
                            .children_with_response(|ui| {
                                ui.text(method.clone())
                                    .text_sm()
                                    .mono()
                                    .font_bold()
                                    .text_color(method_color(&t, &method));
                                ui.text(name).truncate();
                                if dirty {
                                    ui.text("\u{2022}").font_bold().text_color(t.accent);
                                }
                                ui.spacer();
                                if ui
                                    .button("")
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Close"))
                                    .clicked()
                                {
                                    close_clicked = true;
                                    actions.push(TabAction::Close(index));
                                }
                            });
                        // Clicking even the active tab reveals its row again,
                        // as the official tab click does.
                        if response.clicked() && !close_clicked {
                            actions.push(TabAction::Activate(index));
                            self.runner_active = false;
                        }
                        if response.secondary_clicked() && !active && !close_clicked {
                            actions.push(TabAction::Activate(index));
                            self.runner_active = false;
                        }
                        // The menu is declarative: it must be declared every
                        // frame, or the framework drops it after one frame.
                        let path = editor.path.clone();
                        ui.context_menu(&response).children(|ui| {
                            if ui.menu_item(tr("New Request")).clicked() {
                                actions.push(TabAction::NewRequest);
                            }
                            if ui.menu_item(tr("Clone Request")).clicked() {
                                actions.push(TabAction::CloneRequest(path.clone()));
                            }
                            if ui.menu_item(tr("Revert Changes")).clicked() {
                                actions.push(TabAction::RevertChanges(index));
                            }
                            ui.menu_separator();
                            if ui.menu_item(tr("Close")).clicked() {
                                actions.push(TabAction::SaveAndClose(index));
                            }
                            if count > 1 && ui.menu_item(tr("Close Others")).clicked() {
                                actions.push(TabAction::CloseOthers(index));
                            }
                            if index > 0 && ui.menu_item(tr("Close to the Left")).clicked() {
                                actions.push(TabAction::CloseLeftOf(index));
                            }
                            if index + 1 < count && ui.menu_item(tr("Close to the Right")).clicked()
                            {
                                actions.push(TabAction::CloseRightOf(index));
                            }
                            if ui.menu_item(tr("Close Saved")).clicked() {
                                actions.push(TabAction::CloseSaved);
                            }
                            if ui.menu_item(tr("Close All")).clicked() {
                                actions.push(TabAction::CloseAll);
                            }
                        });
                    }
                    if self.env_editor_active {
                        let (_, tab_response) = ui
                            .row()
                            .w(TAB_WIDTH)
                            .h(28)
                            .px(8)
                            .gap(6)
                            .items_center()
                            .rounded(t.radius_sm)
                            .when(true, |row| row.bg(t.background).border(1, t.border))
                            .children_with_response(|ui| {
                                ui.icon(IconName::Layers).size(14).text_color(t.accent);
                                ui.text(tr("Environments")).truncate();
                                ui.spacer();
                                if ui
                                    .button("")
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Close environments"))
                                    .clicked()
                                {
                                    self.env_editor_active = false;
                                }
                            });
                        if tab_response.clicked() {
                            // already active; clicking just refocuses the pane
                        }
                    }
                    if self.runner.is_some() {
                        let active = self.runner_active;
                        let (_, tab_response) = ui
                            .row()
                            .w(TAB_WIDTH)
                            .h(28)
                            .px(8)
                            .gap(6)
                            .items_center()
                            .rounded(t.radius_sm)
                            .when(active, |row| row.bg(t.background).border(1, t.border))
                            .when(!active, |row| row.hover(|style| style.bg(t.muted)))
                            .children_with_response(|ui| {
                                ui.icon(IconName::Play).size(14).text_color(t.success);
                                ui.text(tr("Runner")).truncate();
                                ui.spacer();
                                if ui
                                    .button("")
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Close runner"))
                                    .clicked()
                                {
                                    actions.push(TabAction::CloseRunner);
                                }
                            });
                        if tab_response.clicked() && !active {
                            self.runner_active = true;
                            self.env_editor_active = false;
                        }
                        ui.context_menu(&tab_response).children(|ui| {
                            if ui.menu_item(tr("Close runner")).clicked() {
                                actions.push(TabAction::CloseRunner);
                            }
                        });
                    }
                    // The "+" creates a transient request, as in the official
                    // tab bar; right-click keeps the classic new-item dialog.
                    let plus = ui
                        .button("")
                        .icon(IconName::Plus)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("New Transient Request"))
                        .response();
                    if plus.clicked() {
                        self.new_transient_request();
                    }
                    // Declared every frame, like the tab menus above.
                    ui.context_menu(&plus).children(|ui| {
                        if ui.menu_item(tr("New request")).clicked() {
                            self.begin_new_item(false);
                            ui.open_dialog("new-item");
                        }
                        if ui.menu_item(tr("New transient request")).clicked() {
                            self.new_transient_request();
                        }
                    });
                });
            ui.column().w_fill().h(1).bg(t.border);
        });
        let actions = actions;
        self.apply_tab_actions(ui, actions);
    }
}

/// The width of a request tab: its method badge, name, dirty dot and close
/// button, growing with the name instead of clipping every tab to one fixed
/// width. Long names reach the cap and the label truncates inside it.
pub(crate) fn tab_width(name: &str) -> f32 {
    let units: f32 = name
        .chars()
        .map(|ch| if ch.is_ascii() { 7.2 } else { 13.0 })
        .sum();
    (88.0 + units).clamp(140.0, 280.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_on_body_when_a_body_mode_is_set_and_no_param_is_enabled() {
        // Official getDefaultRequestPaneTab: no enabled params plus a body
        // mode opens Body; otherwise Params. The HTTP method alone does not
        // decide the tab.
        let mut request = Request::default();
        assert_eq!(default_request_tab(&request), 0);
        request.method = "POST".to_string();
        assert_eq!(default_request_tab(&request), 0);
        request.body_kind = BodyKind::Json;
        assert_eq!(default_request_tab(&request), 1);
        request.query.push(KeyValue::new("a", "1"));
        assert_eq!(default_request_tab(&request), 0);
        request.query[0].enabled = false;
        assert_eq!(default_request_tab(&request), 1);
        request = Request::default();
        request.method = "GET".to_string();
        request.body_kind = BodyKind::Text;
        assert_eq!(default_request_tab(&request), 1);
    }

    #[test]
    fn request_tabs_follow_the_official_order_and_ws_set() {
        let mut request = Request::default();
        let indices = |tabs: Vec<(usize, String)>| -> Vec<usize> {
            tabs.into_iter().map(|(index, _)| index).collect()
        };
        assert_eq!(
            indices(request_tabs(&request, false)),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 10]
        );
        request
            .examples
            .push(apicat_core::model::RequestExample::default());
        assert_eq!(
            indices(request_tabs(&request, false)),
            vec![0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 12]
        );
        request.kind = apicat_core::model::RequestKind::Ws;
        let tabs = request_tabs(&request, false);
        assert_eq!(indices(tabs.clone()), vec![1, 2, 3, 10, 8]);
        // Official WebSocket Message and Settings tabs carry no indicator.
        assert_eq!(tabs[0].1, tr("Message"));
        assert_eq!(tabs[3].1, tr("Settings"));
    }

    #[test]
    fn response_tabs_use_the_official_set_and_counts() {
        let bare = response_tabs(0, 0, 0, 0);
        assert_eq!(
            bare.iter().map(|(index, _)| *index).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4]
        );
        assert_eq!(bare[1].1, tr("Headers"));
        assert_eq!(bare[3].1, tr("Tests"));
        assert_eq!(bare[4].1, tr("History"));
        let counted = response_tabs(3, 4, 0, 2);
        assert_eq!(counted[1].1, format!("{} 3", tr("Headers")));
        assert_eq!(counted[3].1, format!("{} 4", tr("Tests")));
        assert_eq!(counted[4].1, format!("{} 2", tr("History")));
        let failed = response_tabs(0, 4, 2, 0);
        assert_eq!(failed[3].1, format!("{} 2", tr("Tests")));
    }
}
