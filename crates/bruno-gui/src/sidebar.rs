//! The collection sidebar and its tree rendering.

use super::*;
use crate::request::method_color;

/// Height of one tree row, matching the official 1.6rem row.
const ROW_HEIGHT: f32 = 26.0;

/// The background of the row whose request is open, as in the official tree:
/// a cool tint a little stronger than a hover, on either theme.
fn selected_row(t: &Theme) -> Color {
    t.accent.alpha(if t.is_dark() { 0.16 } else { 0.12 })
}

/// The hover tint of a tree row: a light wash of the text color, which reads
/// on both the dark and the light sidebar.
fn hover_row(t: &Theme) -> Color {
    t.foreground.alpha(0.06)
}

/// Draws the indentation guides to the left of a row. Each level is a 16px
/// cell with a hairline at its right edge, as in the official tree.
fn indent_guides(ui: &mut Ui<'_>, depth: usize, color: Color) {
    for _ in 0..depth {
        ui.row()
            .w(16.0)
            .h(ROW_HEIGHT)
            .justify_end()
            .children(|ui| {
                ui.column().w(1.0).h_fill().bg(color);
            });
    }
}

pub(crate) fn count_folders(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|item| item.is_folder())
        .map(|item| 1 + count_folders(&item.children))
        .sum()
}

/// A tab strip that scrolls horizontally instead of clipping when the window
/// is too narrow to fit every tab.
impl BrunoApp {
    pub(crate) fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column()
            .w(SIDEBAR_WIDTH)
            .h_fill()
            .bg(t.muted)
            .children(|ui| {
                // Header: the title and the actions share one row, as in the
                // official app. The search field takes the title's place.
                if self.sidebar_search_open {
                    ui.row()
                        .w_fill()
                        .px(8)
                        .pt(6)
                        .pb(2)
                        .gap(4)
                        .items_center()
                        .children(|ui| {
                            ui.icon(IconName::Search).size(14).text_color(t.muted_foreground);
                            ui.text_input(&mut self.search)
                                .placeholder(tr("Search requests"))
                                .w_fill();
                            if ui
                                .button("")
                                .icon(IconName::Close)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Close"))
                                .clicked()
                            {
                                self.sidebar_search_open = false;
                                self.search.clear();
                            }
                        });
                } else {
                    ui.row()
                        .w_fill()
                        .px(8)
                        .pt(6)
                        .pb(2)
                        .gap(4)
                        .items_center()
                        .children(|ui| {
                            ui.icon(IconName::Cube).size(14).text_color(t.muted_foreground);
                            ui.text(tr("Collections")).text_sm().font_bold();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Search)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Search requests"))
                                .clicked()
                            {
                                self.sidebar_search_open = true;
                            }
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("New collection"))
                                .clicked()
                            {
                                self.new_collection_name = "My API".to_string();
                                ui.open_dialog("new-collection");
                            }
                            // The More icon renders empty in icon-only buttons;
                            // a literal vertical ellipsis matches the official
                            // sidebar.
                            let more = ui
                                .button("⋮")
                                .ghost()
                                .small()
                                .tooltip(tr("More actions"))
                                .response();
                            ui.dropdown_menu(&more).children(|ui| {
                                if ui.menu_item(tr("Open collection...")).clicked() {
                                    ui.show_file_dialog(
                                        "open-collection",
                                        FileDialog::open_folder().title("Open Bruno collection"),
                                    );
                                }
                                if ui.menu_item(tr("New folder")).clicked() {
                                    self.begin_new_item(true);
                                    ui.open_dialog("new-item");
                                }
                                if ui.menu_item(tr("Global search")).clicked() {
                                    self.global_search_open = true;
                                    ui.open_dialog("global-search");
                                }
                                ui.menu_separator();
                                if ui.menu_item(tr("New collection...")).clicked() {
                                    ui.open_dialog("new-collection");
                                }
                                if ui.menu_item(tr("Refresh collection")).clicked() {
                                    self.reload_collection();
                                }
                                ui.menu_separator();
                                if ui.menu_item(tr("Collection settings")).clicked() {
                                    self.open_settings(SettingsTarget::Collection);
                                }
                                if ui.menu_item(tr("Import Postman collection...")).clicked() {
                                    ui.show_file_dialog(
                                        "import-postman",
                                        FileDialog::open_file()
                                            .title("Import Postman collection")
                                            .filter("Postman collection", &["json"]),
                                    );
                                }
                                if ui.menu_item(tr("Import OpenAPI document...")).clicked() {
                                    ui.show_file_dialog(
                                        "import-openapi",
                                        FileDialog::open_file()
                                            .title("Import OpenAPI document")
                                            .filter("OpenAPI document", &["json", "yaml", "yml"]),
                                    );
                                }
                                if ui.menu_item(tr("Run collection")).clicked() {
                                    let target = self
                                        .collection
                                        .as_ref()
                                        .map(|collection| collection.root.clone());
                                    if let Some(target) = target {
                                        let label = self
                                            .collection
                                            .as_ref()
                                            .map(|collection| collection.name().to_string())
                                            .unwrap_or_else(|| "Collection".to_string());
                                        let waker = ui.waker();
                                        self.start_runner(target, label, waker);
                                    }
                                }
                                if ui.menu_item(tr("History")).clicked() {
                                    ui.open_dialog("history");
                                }
                                if ui.menu_item(tr("Environments")).clicked() {
                                    self.begin_env_edit();
                                }
                                ui.menu_separator();
                                if ui.menu_item(tr("Git...")).clicked() {
                                    self.git_loaded = false;
                                    self.git_error = None;
                                    self.git_status = None;
                                    ui.open_dialog("git");
                                }
                            });
                        });
                }
                // Tree. Items are a mutable clone so rows can be reordered.
                let mut items = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.items.clone())
                    .unwrap_or_default();
                let collection_name = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.name().to_string())
                    .unwrap_or_default();
                let mut selected = self.selected.clone();
                let mut collapsed = std::mem::take(&mut self.collapsed);
                let mut open = !self.collection_collapsed;
                let mut action: Option<SidebarAction> = None;
                let mut order_changed = false;
                let search = self.search.to_lowercase();
                ui.scroll().w_fill().h_fill().children(|ui| {
                    // The collection itself is the tree's root row, as in the
                    // official sidebar: a chevron and the collection name.
                    let (_, root_response) = ui
                        .row()
                        .w_fill()
                        .h(ROW_HEIGHT)
                        .pl(8.0)
                        .gap(4)
                        .items_center()
                        .hover(|style| style.bg(hover_row(&t)))
                        .children_with_response(|ui| {
                            ui.icon(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .size(16)
                            .text_color(Color::hex(0xa0a0a0));
                            ui.text(collection_name.clone()).truncate();
                        });
                    if root_response.clicked() {
                        open = !open;
                    }
                    if items.is_empty() {
                        ui.row().w_fill().h(ROW_HEIGHT).pl(24.0).children(|ui| {
                            ui.text(tr("No requests yet.")).muted().text_sm();
                        });
                    } else if open {
                        render_level(
                            ui,
                            &mut items,
                            1,
                            &mut collapsed,
                            &mut selected,
                            &search,
                            &mut action,
                            &mut order_changed,
                        );
                    }
                });
                self.collection_collapsed = !open;
                self.collapsed = collapsed;
                if order_changed {
                    let mut changed = false;
                    if let Some(collection) = self.collection.as_ref() {
                        persist_seq_diff(&collection.items, &items, &mut changed);
                    }
                    if changed {
                        self.reload_collection();
                        self.set_status("Order saved", false);
                    }
                }
                if let Some(path) = selected {
                    if self.selected.as_ref() != Some(&path) {
                        self.open_request(path);
                    }
                }
                if let Some(action) = action {
                    match action {
                        SidebarAction::NewRequest(parent) => {
                            self.new_item_parent = parent;
                            self.new_item_kind = 0;
                            self.new_item_name.clear();
                            ui.open_dialog("new-item");
                        }
                        SidebarAction::NewFolder(parent) => {
                            self.new_item_parent = parent;
                            self.new_item_kind = 1;
                            self.new_item_name.clear();
                            ui.open_dialog("new-item");
                        }
                        SidebarAction::Toggle(path) => {
                            if !self.collapsed.remove(&path) {
                                self.collapsed.insert(path);
                            }
                        }
                        SidebarAction::Rename(path, is_folder) => {
                            let name = self.display_name(&path);
                            self.pending_rename = Some((path, is_folder));
                            self.rename_name = name;
                            ui.open_dialog("rename-item");
                        }
                        SidebarAction::Duplicate(path) => match duplicate_request(&path) {
                            Ok(new_path) => {
                                self.reload_collection();
                                self.open_request(new_path);
                                self.set_status("Request duplicated", false);
                            }
                            Err(error) => {
                                self.set_status(format!("Could not duplicate: {error}"), true)
                            }
                        },
                        SidebarAction::Delete(path, is_folder) => {
                            self.pending_delete = Some((path, is_folder));
                            ui.open_dialog("delete-item");
                        }
                        SidebarAction::FolderSettings(path) => {
                            self.open_settings(SettingsTarget::Folder(path));
                        }
                        SidebarAction::RunFolder(path) => {
                            let label = self.display_name(&path);
                            let waker = ui.waker();
                            self.start_runner(path, label, waker);
                        }
                        SidebarAction::GenerateCode(path) => {
                            self.open_generate_code(ui, path);
                        }
                    }
                }
                // Footer: API Specs and Mock Servers blocks, as in the official app.
                ui.spacer();
                ui.separator();
                ui.column().w_fill().pb(2).children(|ui| {
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .gap(6)
                        .items_center()
                        .when(self.specs_open, |row| row.bg(t.muted))
                        .children(|ui| {
                            if ui
                                .button("")
                                .icon(IconName::FileText)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Toggle API Specs"))
                                .clicked()
                            {
                                self.specs_open = !self.specs_open;
                            }
                            ui.text(tr("API Specs")).text_sm().font_bold();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Add new API Spec"))
                                .clicked()
                            {
                                self.set_status(
                                    "API Specs are not implemented in the Rust version yet.",
                                    true,
                                );
                            }
                        });
                    if self.specs_open {
                        ui.row().w_fill().px(26).py(4).children(|ui| {
                            ui.text(tr("No API Specs yet.")).text_sm().muted();
                        });
                    }
                    ui.row()
                        .w_fill()
                        .px(10)
                        .py(6)
                        .gap(6)
                        .items_center()
                        .when(self.mocks_open, |row| row.bg(t.muted))
                        .children(|ui| {
                            if ui
                                .button("")
                                .icon(IconName::Server)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Toggle mock servers"))
                                .clicked()
                            {
                                self.mocks_open = !self.mocks_open;
                            }
                            ui.text(tr("Mock Servers")).text_sm().font_bold();
                            ui.spacer();
                            if ui
                                .button("")
                                .icon(IconName::Plus)
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(tr("Create mock server"))
                                .clicked()
                            {
                                self.set_status(
                                    "Mock servers are not implemented in the Rust version yet.",
                                    true,
                                );
                            }
                        });
                    if self.mocks_open {
                        ui.row().w_fill().px(26).py(4).children(|ui| {
                            ui.text(tr("No mock servers yet.")).text_sm().muted();
                        });
                    }
                });
            });
    }

}

pub(crate) fn item_matches(item: &Item, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    item.name.to_lowercase().contains(query)
        || item.children.iter().any(|child| item_matches(child, query))
}

/// One level of the collection tree. Rows live in a reorderable list, so
/// dragging reorders within the level (disabled while filtering).
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_level(
    ui: &mut Ui<'_>,
    items: &mut [Item],
    depth: usize,
    collapsed: &mut HashSet<PathBuf>,
    selected: &mut Option<PathBuf>,
    search: &str,
    action: &mut Option<SidebarAction>,
    order_changed: &mut bool,
) {
    if !search.trim().is_empty() {
        for item in items.iter_mut() {
            if item_matches(item, search) {
                render_row(
                    ui,
                    item,
                    depth,
                    collapsed,
                    selected,
                    search,
                    action,
                    None,
                    order_changed,
                );
            }
        }
        return;
    }
    let moved = ui
        .reorderable(items, |item| item.path.clone())
        .w_fill()
        .show(|ui, item, response| {
            render_row(
                ui,
                item,
                depth,
                collapsed,
                selected,
                search,
                action,
                Some(*response),
                order_changed,
            );
        });
    if moved.is_some() {
        *order_changed = true;
    }
}

/// One tree row. `response` comes from the reorderable list when reordering
/// is on; otherwise the row makes its own response.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_row(
    ui: &mut Ui<'_>,
    item: &mut Item,
    depth: usize,
    collapsed: &mut HashSet<PathBuf>,
    selected: &mut Option<PathBuf>,
    search: &str,
    action: &mut Option<SidebarAction>,
    given: Option<Response>,
    order_changed: &mut bool,
) {
    let t = ui.theme();
    let is_selected = selected.as_ref() == Some(&item.path);
    if item.kind == ItemKind::Folder {
        // A search shows the matching items wherever they live, so folders
        // open themselves while filtering.
        let open = !search.trim().is_empty() || !collapsed.contains(&item.path);
        let (_, row_response) = ui
            .row()
            .w_fill()
            .h(ROW_HEIGHT)
            .items_center()
            .when(is_selected, |row| row.bg(selected_row(&t)))
            .when(!is_selected, |row| row.hover(|style| style.bg(hover_row(&t))))
            .children_with_response(|ui| {
                indent_guides(ui, depth, t.border);
                ui.row()
                    .pl(8.0)
                    .gap(4)
                    .w_fill()
                    .items_center()
                    .children(|ui| {
                        ui.icon(if open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(16)
                        .text_color(Color::hex(0xa0a0a0));
                        ui.text(item.name.clone()).truncate();
                    });
            });
        // The click lands on the row itself; the reorderable list that holds
        // it only reports the drag, so both answers are needed.
        let clicked = row_response.clicked() || given.is_some_and(|r| r.clicked());
        let secondary = row_response.secondary_clicked()
            || given.is_some_and(|r| r.secondary_clicked());
        if clicked && !collapsed.remove(&item.path) {
            collapsed.insert(item.path.clone());
        }
        if secondary {
            ui.context_menu(&row_response).children(|ui| {
                if ui.menu_item(tr("New request")).clicked() {
                    *action = Some(SidebarAction::NewRequest(item.path.clone()));
                }
                if ui.menu_item(tr("New folder")).clicked() {
                    *action = Some(SidebarAction::NewFolder(item.path.clone()));
                }
                if ui
                    .menu_item(if open { tr("Collapse") } else { tr("Expand") })
                    .clicked()
                {
                    *action = Some(SidebarAction::Toggle(item.path.clone()));
                }
                ui.menu_separator();
                if ui.menu_item(tr("Run folder")).clicked() {
                    *action = Some(SidebarAction::RunFolder(item.path.clone()));
                }
                if ui.menu_item(tr("Rename")).clicked() {
                    *action = Some(SidebarAction::Rename(item.path.clone(), true));
                }
                if ui.menu_item(tr("Settings")).clicked() {
                    *action = Some(SidebarAction::FolderSettings(item.path.clone()));
                }
                ui.menu_separator();
                if ui.menu_item(tr("Delete")).danger().clicked() {
                    *action = Some(SidebarAction::Delete(item.path.clone(), true));
                }
            });
        }
        if open {
            render_level(
                ui,
                &mut item.children,
                depth + 1,
                collapsed,
                selected,
                search,
                action,
                order_changed,
            );
        }
    } else {
        let method = item
            .request
            .as_ref()
            .map(|request| request.method.clone())
            .unwrap_or_else(|| "GET".to_string());
        // The official tree shortens methods wider than five characters, so
        // OPTIONS reads as OPT and DELETE as DEL.
        let label = if method.chars().count() > 5 {
            method.chars().take(3).collect::<String>()
        } else {
            method.clone()
        }
        .to_uppercase();
        let (_, row_response) = ui
            .row()
            .w_fill()
            .h(ROW_HEIGHT)
            .items_center()
            .when(is_selected, |row| row.bg(selected_row(&t)))
            .when(!is_selected, |row| row.hover(|row| row.bg(hover_row(&t))))
            .children_with_response(|ui| {
                indent_guides(ui, depth, t.border);
                ui.row()
                    .pl(8.0)
                    .gap(4)
                    .w_fill()
                    .items_center()
                    .children(|ui| {
                        ui.text(label)
                            .text_sm()
                            .font_bold()
                            .w(34.0)
                            .text_color(method_color(&t, &method));
                        ui.text(item.name.clone()).truncate();
                    });
            });
        // The click lands on the row itself; the reorderable list that holds
        // it only reports the drag, so both answers are needed.
        let clicked = row_response.clicked() || given.is_some_and(|r| r.clicked());
        let secondary = row_response.secondary_clicked()
            || given.is_some_and(|r| r.secondary_clicked());
        if clicked || secondary {
            *selected = Some(item.path.clone());
        }
        if secondary {
            ui.context_menu(&row_response).children(|ui| {
                if ui.menu_item(tr("Open")).clicked() {
                    *selected = Some(item.path.clone());
                }
                if ui.menu_item(tr("Generate Code")).clicked() {
                    *action = Some(SidebarAction::GenerateCode(item.path.clone()));
                }
                if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
                    if ui.menu_item(tr("New request here")).clicked() {
                        *action = Some(SidebarAction::NewRequest(parent));
                    }
                }
                ui.menu_separator();
                if ui.menu_item(tr("Duplicate")).clicked() {
                    *action = Some(SidebarAction::Duplicate(item.path.clone()));
                }
                if ui.menu_item(tr("Rename")).clicked() {
                    *action = Some(SidebarAction::Rename(item.path.clone(), false));
                }
                ui.menu_separator();
                if ui.menu_item(tr("Delete")).danger().clicked() {
                    *action = Some(SidebarAction::Delete(item.path.clone(), false));
                }
            });
        }
    }
}

/// Persists rows whose `seq` changed after a drag, level by level.
pub(crate) fn persist_seq_diff(old: &[Item], new: &[Item], changed: &mut bool) {
    for (o, n) in old.iter().zip(new.iter()) {
        if o.seq != n.seq && save_item_seq(n).is_ok() {
            *changed = true;
        }
        persist_seq_diff(&o.children, &n.children, changed);
    }
}

