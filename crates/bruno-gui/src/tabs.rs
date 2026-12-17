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

/// How many tabs of `tabs` fit inline in the current row, leaving `reserve`
/// pixels for trailing controls and for the ">>" overflow trigger when not
/// every tab fits. Labels with counts or CJK characters are wider, so the
/// estimate measures each label instead of assuming a fixed tab width.
pub(crate) fn fit_tab_count(ui: &mut Ui<'_>, tabs: &[(usize, String)], reserve: f32) -> usize {
    let label_width = |label: &str| -> f32 {
        label
            .chars()
            .map(|ch| if ch.is_ascii() { 7.0 } else { 12.5 })
            .sum::<f32>()
            + 26.0
    };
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

/// The request pane tabs, with the indicators the official app shows: a
/// count of the enabled entries, or a dot when the tab holds something.
/// The tab a freshly opened request starts on: GET requests have no body, so
/// they land on Params; everything else opens the Body tab.
pub(crate) fn default_request_tab(request: &Request) -> usize {
    if request.is_websocket() {
        // The Message tab is the only editable content of an opened socket.
        return 1;
    }
    if request.method.eq_ignore_ascii_case("GET") {
        0
    } else {
        1
    }
}

pub(crate) fn request_tabs(request: &Request) -> Vec<(usize, String)> {
    // The blank row the tables keep at their bottom is not a real entry.
    let count = |rows: &[KeyValue]| {
        rows.iter()
            .filter(|row| row.enabled && !row.key.is_empty())
            .count()
    };
    let headers = count(&request.headers);
    let has_auth = !matches!(request.auth_mode, AuthMode::None | AuthMode::Inherit);
    let has_docs = !request.docs.trim().is_empty();
    let has_tags = !request.tags.is_empty();
    // A WebSocket request has no params, body modes, scripts, assertions or
    // tests; the official pane offers Message, Headers, Auth, Docs and
    // Settings.
    if request.is_websocket() {
        let entries: [(usize, &str, Indicator); 5] = [
            (
                1,
                tr("Message"),
                Indicator::Count(request.ws_messages.len()),
            ),
            (2, tr("Headers"), Indicator::Count(headers)),
            (3, tr("Auth"), Indicator::Dot(has_auth)),
            (8, tr("Docs"), Indicator::Dot(has_docs)),
            (10, tr("Settings"), Indicator::Dot(has_tags)),
        ];
        return labeled_tabs(entries);
    }
    let params = count(&request.query);
    let vars = count(&request.vars_pre) + count(&request.vars_post);
    let asserts = count(&request.asserts);
    let has_body = request.body_kind != BodyKind::None;
    let has_script = !request.script_pre.trim().is_empty() || !request.script_post.trim().is_empty();
    let has_tests = !request.tests.trim().is_empty();

    // Docs sits right after Auth (user preference); the tab index is the
    // content selector, so the label order here is display-only.
    let entries: [(usize, &str, Indicator); 12] = [
        (0, tr("Params"), Indicator::Count(params)),
        (1, tr("Body"), Indicator::Dot(has_body)),
        (2, tr("Headers"), Indicator::Count(headers)),
        (3, tr("Auth"), Indicator::Dot(has_auth)),
        (8, tr("Docs"), Indicator::Dot(has_docs)),
        (12, tr("Examples"), Indicator::Count(request.examples.len())),
        (4, tr("Vars"), Indicator::Count(vars)),
        (5, tr("Script"), Indicator::Dot(has_script)),
        (6, tr("Assert"), Indicator::Count(asserts)),
        (7, tr("Tests"), Indicator::Dot(has_tests)),
        (10, tr("Settings"), Indicator::Dot(has_tags)),
        (11, tr("History"), Indicator::Count(0)),
    ];
    labeled_tabs(entries)
}

/// Turns tab entries into their labels, with the count or dot indicator.
fn labeled_tabs<const N: usize>(entries: [(usize, &str, Indicator); N]) -> Vec<(usize, String)> {
    entries
        .into_iter()
        .map(|(index, label, indicator)| {
            let label = match indicator {
                Indicator::Count(count) if count > 0 => format!("{label} {count}"),
                Indicator::Count(_) => label.to_string(),
                Indicator::Dot(true) => format!("{label} •"),
                Indicator::Dot(false) => label.to_string(),
            };
            (index, label)
        })
        .collect()
}

/// What a tab shows next to its name.
enum Indicator {
    /// The number of enabled entries in the tab.
    Count(usize),
    /// Whether the tab holds anything.
    Dot(bool),
}
/// Response tabs mirror the official pane: Response, Headers, Cookies,
/// Timeline, Tests. Streams add an Events tab.
pub(crate) fn response_tabs(has_events: bool) -> Vec<(usize, String)> {
    let mut tabs: Vec<(usize, String)> = [
        (0, tr("Response")),
        (1, tr("Headers")),
        (2, tr("Cookies")),
        (3, tr("Timeline")),
        (4, tr("Tests")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect();
    if has_events {
        tabs.push((5, tr("Events").to_string()));
    }
    tabs
}

pub(crate) fn prefs_tabs() -> Vec<(usize, String)> {
    [
        (0, tr("General")),
        (1, tr("Themes")),
        (2, tr("Display")),
        (3, tr("Key bindings")),
        (4, tr("About")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect()
}

/// The original Bruno dog logo, embedded for the title bar and window icon.
pub(crate) fn settings_tabs(is_collection: bool) -> Vec<(usize, String)> {
    let mut tabs: Vec<(usize, String)> = [
        (0, tr("Overview")),
        (1, tr("Headers")),
        (2, tr("Auth")),
        (3, tr("Vars")),
        (4, tr("Script")),
        (5, tr("Tests")),
        (6, tr("Docs")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect();
    if is_collection {
        tabs.push((7, tr("Network").to_string()));
    }
    tabs
}

/// An action requested from the tab strip.
impl BrunoApp {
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
        self.sync_selection();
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
                    }
                }
                TabAction::Pin(index, pinned) => {
                    if let Some(editor) = self.editors.get_mut(index) {
                        editor.pinned = pinned;
                    }
                }
                TabAction::Close(index) => {
                    if self.editors.get(index).is_some_and(|editor| editor.pinned) {
                        self.set_status(tr("The tab is pinned"), true);
                    } else {
                        self.close_tab(index, ui);
                    }
                }
                TabAction::CloseOthers(keep) => {
                    let mut dirty = None;
                    for index in (0..self.editors.len()).rev() {
                        if index == keep || self.editors[index].pinned {
                            continue;
                        }
                        if self.editors[index].dirty() {
                            dirty = Some(index);
                            continue;
                        }
                        self.close_tab_now(index);
                    }
                    self.active_tab = Some(keep.min(self.editors.len().saturating_sub(1)));
                    self.sync_selection();
                    if let Some(index) = dirty {
                        self.close_tab(index, ui);
                    }
                }
                TabAction::CloseAll => {
                    let mut dirty = None;
                    for index in (0..self.editors.len()).rev() {
                        if self.editors[index].pinned {
                            continue;
                        }
                        if self.editors[index].dirty() {
                            dirty = Some(index);
                            continue;
                        }
                        self.close_tab_now(index);
                    }
                    if let Some(index) = dirty {
                        self.close_tab(index, ui);
                    }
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

impl BrunoApp {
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
                        let active = self.active_tab == Some(index);
                        let method = editor.request.method.clone();
                        let name = truncate_chars(&editor.request.name, 30);
                        let dirty = editor.dirty();
                        let pinned = editor.pinned;
                        let width = tab_width(&name);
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
                                if pinned {
                                    // The pin replaces the close button: click
                                    // it to let the tab close again.
                                    if ui
                                        .button("")
                                        .icon(IconName::Pin)
                                        .icon_only()
                                        .ghost()
                                        .small()
                                        .tooltip(tr("Unpin tab"))
                                        .clicked()
                                    {
                                        actions.push(TabAction::Pin(index, false));
                                    }
                                } else if ui
                                    .button("")
                                    .icon(IconName::Close)
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(tr("Close"))
                                    .clicked()
                                {
                                    actions.push(TabAction::Close(index));
                                }
                            });
                        if response.clicked() && !active {
                            actions.push(TabAction::Activate(index));
                            self.runner_active = false;
                        }
                        if response.secondary_clicked() {
                            if !active {
                                actions.push(TabAction::Activate(index));
                            }
                            ui.context_menu(&response).children(|ui| {
                                if ui
                                    .menu_item(tr(if pinned {
                                        "Unpin tab"
                                    } else {
                                        "Pin tab"
                                    }))
                                    .clicked()
                                {
                                    actions.push(TabAction::Pin(index, !pinned));
                                }
                                ui.menu_separator();
                                if ui.menu_item(tr("Close")).clicked() {
                                    actions.push(TabAction::Close(index));
                                }
                                if count > 1 && ui.menu_item(tr("Close others")).clicked() {
                                    actions.push(TabAction::CloseOthers(index));
                                }
                                if ui.menu_item(tr("Close all")).clicked() {
                                    actions.push(TabAction::CloseAll);
                                }
                            });
                        }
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
                        if tab_response.secondary_clicked() {
                            ui.context_menu(&tab_response).children(|ui| {
                                if ui.menu_item(tr("Close runner")).clicked() {
                                    actions.push(TabAction::CloseRunner);
                                }
                            });
                        }
                    }
                    // The "+" creates a transient request, as in the official
                    // tab bar; right-click keeps the classic new-item dialog.
                    let plus = ui
                        .button("")
                        .icon(IconName::Plus)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("New transient request"))
                        .response();
                    if plus.clicked() {
                        self.new_transient_request();
                    }
                    if plus.secondary_clicked() {
                        ui.context_menu(&plus).children(|ui| {
                            if ui.menu_item(tr("New request")).clicked() {
                                self.begin_new_item(false);
                                ui.open_dialog("new-item");
                            }
                            if ui.menu_item(tr("New transient request")).clicked() {
                                self.new_transient_request();
                            }
                        });
                    }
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
    fn opens_get_requests_on_params_and_the_rest_on_body() {
        let mut request = Request::default();
        for method in ["GET", "get"] {
            request.method = method.to_string();
            assert_eq!(default_request_tab(&request), 0, "{method}");
        }
        for method in ["POST", "PUT", "PATCH", "DELETE", ""] {
            request.method = method.to_string();
            assert_eq!(default_request_tab(&request), 1, "{method}");
        }
    }
}

