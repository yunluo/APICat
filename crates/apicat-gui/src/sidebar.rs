//! The collection sidebar and its tree rendering.

use super::*;
use crate::request::method_color;

/// Height of one tree row, matching the official 1.6rem row.
const ROW_HEIGHT: f32 = 26.0;

/// The sidebar background: the official light theme paints it with the mantle
/// surface and the dark theme with the base surface.
fn sidebar_bg(t: &Theme) -> Color {
    if t.is_dark() {
        t.background
    } else {
        t.muted
    }
}

/// The row fill for hover and for the request whose tab is active. The
/// official light theme uses surface1 (derived here as a slight darkening of
/// the mantle toward the text colour); the dark theme uses the mantle for
/// hover and surface0 for the active row.
fn row_fill(t: &Theme) -> Color {
    if t.is_dark() {
        t.muted
    } else {
        t.muted.mix(t.foreground, 0.072)
    }
}

fn selected_row(t: &Theme) -> Color {
    if t.is_dark() {
        t.surface
    } else {
        row_fill(t)
    }
}

/// The hover fill of a tree row.
fn hover_row(t: &Theme) -> Color {
    if t.is_dark() {
        t.muted
    } else {
        row_fill(t)
    }
}

/// Draws the indentation guides to the left of a row. Each level is a 16px
/// cell with a hairline at its right edge, as in the official tree.
fn indent_guides(ui: &mut Ui<'_>, depth: usize, color: Color) {
    for _ in 0..depth {
        ui.row().w(16.0).h(ROW_HEIGHT).justify_end().children(|ui| {
            ui.column().w(1.0).h_fill().bg(color);
        });
    }
}

/// The search string as the official sidebar compares it: trimmed and
/// lowercased. Whitespace-only input is no search at all.
fn normalize_search(raw: &str) -> String {
    raw.trim().to_lowercase()
}

/// Whether an item stays visible under a normalized search query. Official
/// search matches request names and request URLs only; a folder appears when
/// one of its descendant requests matches, never because its own name does.
pub(crate) fn item_matches(item: &Item, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if item.is_folder() {
        item.children.iter().any(|child| item_matches(child, query))
    } else {
        item.name.to_lowercase().contains(query)
            || item
                .request
                .as_ref()
                .is_some_and(|request| request.url.to_lowercase().contains(query))
    }
}

/// Counts the requests matching the query anywhere in the tree; the official
/// search count covers requests, not folders or collections.
pub(crate) fn count_matching_requests(items: &[Item], query: &str) -> usize {
    items
        .iter()
        .map(|item| {
            if item.is_folder() {
                count_matching_requests(&item.children, query)
            } else {
                usize::from(item_matches(item, query))
            }
        })
        .sum()
}

/// The name of the next direct request the official "+ Add request" menu
/// creates: "Untitled" when none exists, else "UntitledN" after the highest
/// numbered file stem.
pub(crate) fn next_untitled_name(items: &[Item]) -> String {
    let mut max: Option<i64> = None;
    for item in items.iter().filter(|item| !item.is_folder()) {
        let Some(stem) = item.path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        let stem = stem.trim();
        let number = if stem == "Untitled" {
            Some(0)
        } else if let Some(rest) = stem.strip_prefix("Untitled") {
            if !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()) {
                rest.parse::<i64>().ok()
            } else {
                None
            }
        } else {
            None
        };
        if let Some(number) = number {
            max = Some(max.map_or(number, |current| current.max(number)));
        }
    }
    match max {
        Some(number) => format!("Untitled{}", number + 1),
        None => "Untitled".to_string(),
    }
}

/// Splits a request name into the parts the search highlight colours:
/// `(text, matched)`. Case-insensitive; when lowercasing changes the byte
/// length the name is returned unhighlighted rather than risking a bad slice.
pub(crate) fn search_segments<'a>(name: &'a str, query: &str) -> Vec<(&'a str, bool)> {
    let needle = query.trim();
    if needle.is_empty() {
        return vec![(name, false)];
    }
    let lower_name = name.to_lowercase();
    let lower_needle = needle.to_lowercase();
    if lower_needle.is_empty() || lower_name.len() != name.len() {
        return vec![(name, false)];
    }
    let mut segments = Vec::new();
    let mut start = 0;
    while let Some(found) = lower_name[start..].find(&lower_needle) {
        let at = start + found;
        let end = at + lower_needle.len();
        if at > start {
            segments.push((&name[start..at], false));
        }
        segments.push((&name[at..end], true));
        start = end;
    }
    if start < name.len() {
        segments.push((&name[start..], false));
    }
    if segments.is_empty() {
        segments.push((name, false));
    }
    segments
}

/// Draws a request name, colouring the search matches like the official
/// sidebar's `search-match` span.
fn request_name(ui: &mut Ui<'_>, name: &str, query: &str, match_color: Color) {
    if query.is_empty() {
        ui.text(name).truncate();
        return;
    }
    let segments = search_segments(name, query);
    if segments.len() == 1 && !segments[0].1 {
        ui.text(name).truncate();
        return;
    }
    ui.rich_text::<()>(|rt| {
        for (text, matched) in &segments {
            if text.is_empty() {
                continue;
            }
            let run = rt.text(*text);
            if *matched {
                run.text_color(match_color);
            }
        }
    })
    .truncate();
}

/// What a sidebar drag carries. Dropping it on a folder moves the request or
/// folder there; dropping it on a request places it beside that request.
#[derive(Clone)]
struct DraggedItem {
    path: PathBuf,
    is_folder: bool,
}

pub(crate) fn count_folders(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|item| item.is_folder())
        .map(|item| 1 + count_folders(&item.children))
        .sum()
}

impl ApicatApp {
    pub(crate) fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let collection_root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
            .unwrap_or_default();
        // The rows' `⋮` buttons show while the row was hovered last frame;
        // this frame's hovered rows feed the set for the next one. The row
        // with an open menu keeps its button and menu until the menu closes.
        let shown_dots = std::mem::take(&mut self.sidebar_dots);
        let mut tree = SidebarTreeState {
            collapsed: std::mem::take(&mut self.collapsed),
            search_collapsed: std::mem::take(&mut self.search_collapsed),
            expanded_examples: std::mem::take(&mut self.expanded_examples),
            selected: self.selected.clone(),
            activate: None,
            action: None,
            open_menu: std::mem::take(&mut self.sidebar_menu_open),
            hovered_dots: HashSet::new(),
            search_collection_collapsed: self.search_collection_collapsed,
        };
        // The width comes from the draggable divider in the main layout; the
        // column fills the pane it is given.
        ui.column()
            .w_fill()
            .h_fill()
            .bg(sidebar_bg(&t))
            .children(|ui| {
                // Header: the title and the actions share one row, as in the
                // official app. The search field sits below the header.
                ui.row()
                    .w_fill()
                    .px(8)
                    .pt(6)
                    .pb(2)
                    .gap(4)
                    .items_center()
                    .children(|ui| {
                        ui.icon(IconName::Cube)
                            .size(14)
                            .text_color(t.muted_foreground);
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
                            self.sidebar_search_open = !self.sidebar_search_open;
                            if self.sidebar_search_open {
                                self.focus_sidebar_search = true;
                            } else {
                                self.search.clear();
                                tree.search_collapsed.clear();
                                tree.search_collection_collapsed = false;
                            }
                        }
                        if ui
                            .button("")
                            .icon(IconName::Plus)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Create collection"))
                            .clicked()
                        {
                            self.new_collection_name = "My API".to_string();
                            ui.open_dialog("new-collection");
                        }
                        if ui
                            .button("")
                            .icon(IconName::FolderOpen)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Open or Import collection"))
                            .clicked()
                        {
                            ui.show_file_dialog(
                                "open-collection",
                                FileDialog::open_folder().title(tr("Open collection")),
                            );
                        }
                        // CPUI's More icon draws tiny circles that vanish in
                        // icon-only buttons; a literal vertical ellipsis
                        // matches the official sidebar.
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
                                    FileDialog::open_folder().title(tr("Open collection")),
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
                                self.open_settings(ui, SettingsTarget::Collection);
                            }
                            if ui.menu_item(tr("Import Postman collection...")).clicked() {
                                ui.show_file_dialog(
                                    "import-postman",
                                    FileDialog::open_file()
                                        .title(tr("Import Postman collection"))
                                        .filter("Postman collection", &["json"]),
                                );
                            }
                            if ui.menu_item(tr("Import OpenAPI document...")).clicked() {
                                ui.show_file_dialog(
                                    "import-openapi",
                                    FileDialog::open_file()
                                        .title(tr("Import OpenAPI document"))
                                        .filter("OpenAPI document", &["json", "yaml", "yml"]),
                                );
                            }
                            if ui.menu_item(tr("Import OpenAPI from URL...")).clicked() {
                                self.import_url.clear();
                                ui.open_dialog("import-openapi-url");
                            }
                            if ui.menu_item(tr("Import Insomnia collection...")).clicked() {
                                ui.show_file_dialog(
                                    "import-insomnia",
                                    FileDialog::open_file()
                                        .title(tr("Import Insomnia collection"))
                                        .filter("Insomnia collection", &["json", "yaml", "yml"]),
                                );
                            }
                            if ui.menu_item(tr("Import HAR file...")).clicked() {
                                ui.show_file_dialog(
                                    "import-har",
                                    FileDialog::open_file()
                                        .title(tr("Import HAR file"))
                                        .filter("HAR file", &["har", "json"]),
                                );
                            }
                            if self.collection.is_some()
                                && ui.menu_item(tr("Import Postman environment...")).clicked()
                            {
                                ui.show_file_dialog(
                                    "import-postman-env",
                                    FileDialog::open_file()
                                        .title(tr("Import Postman environment"))
                                        .filter("Postman environment", &["json"]),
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
                                    self.open_run_config(ui, target, label);
                                }
                            }
                            if ui.menu_item(tr("Export documentation...")).clicked() {
                                self.export_docs(ui);
                            }
                            if ui.menu_item(tr("Export HTML documentation...")).clicked() {
                                self.export_docs_html(ui);
                            }
                            if ui.menu_item(tr("Export Postman collection...")).clicked() {
                                self.export_postman(ui);
                            }
                            if ui.menu_item(tr("Export OpenAPI spec...")).clicked() {
                                self.export_openapi(ui);
                            }
                            if ui.menu_item(tr("History")).clicked() {
                                ui.open_dialog("history");
                            }
                            if ui.menu_item(tr("Environments")).clicked() {
                                self.begin_env_edit();
                            }
                            ui.menu_separator();
                            if ui.menu_item(tr("Git...")).clicked() {
                                self.open_git_dialog(ui);
                            }
                        });
                    });
                if self.sidebar_search_open {
                    let has_query = !self.search.trim().is_empty();
                    let match_count = self
                        .collection
                        .as_ref()
                        .map(|collection| {
                            let query = normalize_search(&self.search);
                            count_matching_requests(&collection.items, &query)
                        })
                        .unwrap_or(0);
                    ui.column()
                        .w_fill()
                        .px(10)
                        .pt(4)
                        .pb(6)
                        .gap(4)
                        .children(|ui| {
                            ui.row()
                                .w_fill()
                                .h(32)
                                .px(8)
                                .gap(6)
                                .items_center()
                                .rounded(t.radius_lg)
                                .bg(row_fill(&t))
                                .children(|ui| {
                                    ui.icon(IconName::Search)
                                        .size(14)
                                        .text_color(t.muted_foreground);
                                    let input = ui
                                        .text_input(&mut self.search)
                                        .placeholder(tr("Search requests..."))
                                        .w_fill()
                                        .response();
                                    if self.focus_sidebar_search {
                                        ui.focus(&input);
                                        self.focus_sidebar_search = false;
                                    }
                                    if input.changed() {
                                        tree.search_collapsed.clear();
                                        tree.search_collection_collapsed = false;
                                    }
                                    if !self.search.is_empty()
                                        && ui
                                            .button("")
                                            .icon(IconName::Close)
                                            .icon_only()
                                            .ghost()
                                            .small()
                                            .tooltip(tr("Clear"))
                                            .clicked()
                                    {
                                        self.search.clear();
                                        tree.search_collapsed.clear();
                                        tree.search_collection_collapsed = false;
                                    }
                                });
                            if has_query {
                                let label = if match_count == 1 {
                                    tr("1 match").to_string()
                                } else {
                                    trf("{count} matches", &[("count", &match_count.to_string())])
                                };
                                ui.row().w_fill().px(2).children(|ui| {
                                    ui.text(label).text_sm().muted();
                                });
                            }
                        });
                }
                // Tree. Rows only read the collection; actions are collected
                // and applied after the tree is drawn, so nothing is cloned.
                let items: &[Item] = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.items.as_slice())
                    .unwrap_or(&[]);
                let collection_name = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.name().to_string())
                    .unwrap_or_default();
                let search = normalize_search(&self.search);
                let search_active = !search.is_empty();
                let visible_collection =
                    !search_active || items.iter().any(|item| item_matches(item, &search));
                let mut open = if search_active {
                    !tree.search_collection_collapsed
                } else {
                    !self.collection_collapsed
                };
                let (_, scroll_response) =
                    ui.scroll().w_fill().h_fill().children_with_response(|ui| {
                        if !visible_collection {
                            return;
                        }
                        // The collection itself is the tree's root row, as in the
                        // official sidebar: a chevron that collapses the tree and a
                        // name that opens the collection settings.
                        let root_menu_open = tree.open_menu.as_ref() == Some(&collection_root);
                        let show_root_dots =
                            shown_dots.contains(&collection_root) || root_menu_open;
                        let mut root_chevron = false;
                        let mut root_menu_clicked = false;
                        let (_, root_response) = ui
                            .row()
                            .w_fill()
                            .h(ROW_HEIGHT)
                            .pl(8.0)
                            .gap(4)
                            .items_center()
                            .hover(|style| style.bg(hover_row(&t)))
                            .children_with_response(|ui| {
                                if ui
                                    .button("")
                                    .icon(if open {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    })
                                    .icon_only()
                                    .ghost()
                                    .small()
                                    .tooltip(if open { tr("Collapse") } else { tr("Expand") })
                                    .response()
                                    .clicked()
                                {
                                    root_chevron = true;
                                }
                                ui.text(collection_name.clone()).truncate();
                                ui.spacer();
                                if show_root_dots {
                                    let trigger = ui
                                        .button("⋮")
                                        .ghost()
                                        .small()
                                        .tooltip(tr("More actions"))
                                        .response();
                                    if trigger.clicked() {
                                        root_menu_clicked = true;
                                        tree.open_menu = Some(collection_root.clone());
                                    }
                                    let shown = ui.dropdown_menu(&trigger).children(|ui| {
                                        collection_menu(ui, &collection_root, &mut tree.action);
                                    });
                                    if root_menu_open && shown.is_none() {
                                        tree.open_menu = None;
                                    }
                                } else {
                                    ui.row().w(28.0).children(|_| {});
                                }
                            });
                        if root_response.hovered() {
                            tree.hovered_dots.insert(collection_root.clone());
                        }
                        if root_chevron {
                            open = !open;
                        } else if root_response.clicked() && !root_menu_clicked {
                            // A name click opens the settings and expands a collapsed
                            // collection, as the official collection row does.
                            if !search_active {
                                open = true;
                            }
                            self.collection_collapsed = false;
                            tree.action = Some(SidebarAction::CollectionSettings);
                        }
                        // The menu is declarative: it must be declared every
                        // frame, or the framework drops it after one frame.
                        ui.context_menu(&root_response).children(|ui| {
                            collection_menu(ui, &collection_root, &mut tree.action);
                        });
                        if !search_active {
                            if let Some(dragged) =
                                ui.drop_target::<DraggedItem>(&root_response).drop()
                            {
                                if dragged.path != collection_root {
                                    tree.action = Some(SidebarAction::Move {
                                        source: dragged.path,
                                        is_folder: dragged.is_folder,
                                        target_dir: collection_root.clone(),
                                        position: InsertPosition::End,
                                    });
                                }
                            }
                        }
                        if !open {
                            return;
                        }
                        if items.is_empty() {
                            if !search_active {
                                empty_cta_row(ui, &collection_root, 1, &mut tree);
                            }
                        } else {
                            render_level(ui, items, 1, &mut tree, &search, &shown_dots);
                        }
                    });
                // The blank area below the tree also accepts a drag, moving
                // the item back to the collection root.
                if !search_active {
                    if let Some(dragged) = ui.drop_target::<DraggedItem>(&scroll_response).drop() {
                        if dragged.path != collection_root {
                            tree.action = Some(SidebarAction::Move {
                                source: dragged.path,
                                is_folder: dragged.is_folder,
                                target_dir: collection_root.clone(),
                                position: InsertPosition::End,
                            });
                        }
                    }
                }
                if search_active {
                    self.search_collection_collapsed = !open;
                } else {
                    self.collection_collapsed = !open;
                    self.search_collection_collapsed = tree.search_collection_collapsed;
                }
                self.collapsed = std::mem::take(&mut tree.collapsed);
                self.search_collapsed = std::mem::take(&mut tree.search_collapsed);
                self.expanded_examples = std::mem::take(&mut tree.expanded_examples);
                if let Some(path) = tree.activate.take() {
                    self.open_request(path);
                } else if let Some(path) = tree.selected.take() {
                    if self.selected.as_ref() != Some(&path) {
                        self.open_request(path);
                    }
                }
                if let Some(action) = tree.action.take() {
                    self.apply_sidebar_action(ui, action);
                }
                if let Some((path, is_folder)) = ui
                    .drag_payload::<DraggedItem>()
                    .map(|dragged| (dragged.path.clone(), dragged.is_folder))
                {
                    let name = self.display_name(&path);
                    ui.drag_preview(|ui| {
                        let muted = ui.theme().muted_foreground;
                        ui.row().gap(6).items_center().children(|ui| {
                            ui.icon(if is_folder {
                                IconName::Folder
                            } else {
                                IconName::File
                            })
                            .size(14)
                            .text_color(muted);
                            ui.text(name).text_sm();
                        });
                    });
                }
            });
        self.sidebar_dots = std::mem::take(&mut tree.hovered_dots);
        self.sidebar_menu_open = tree.open_menu.take();
    }

    /// Copies the selected item to the clipboard, so it can be pasted.
    pub(crate) fn copy_selected_item(&mut self, path: PathBuf, is_folder: bool) {
        self.item_clipboard = Some((path, is_folder));
        self.set_status(tr("Copied"), false);
    }

    /// Pastes the copied item into a folder.
    pub(crate) fn paste_item_into(&mut self, target_dir: PathBuf) {
        let Some((source, _)) = self.item_clipboard.clone() else {
            self.set_status(tr("Nothing to paste; copy an item first"), true);
            return;
        };
        match paste_item(&source, &target_dir) {
            Ok(new_path) => {
                self.reload_collection();
                self.collapsed.remove(&target_dir);
                if new_path.is_file() {
                    self.open_request(new_path);
                }
                self.set_status(tr("Pasted"), false);
            }
            Err(error) => self.set_status(
                trf("Could not paste: {error}", &[("error", &error.to_string())]),
                true,
            ),
        }
    }

    /// Clones an item next to itself.
    pub(crate) fn clone_item(&mut self, path: PathBuf) {
        match duplicate_item(&path) {
            Ok(new_path) => {
                self.reload_collection();
                self.collapsed.clear();
                if new_path.is_file() {
                    self.open_request(new_path);
                }
                self.set_status(tr("Item cloned"), false);
            }
            Err(error) => self.set_status(
                trf("Could not clone: {error}", &[("error", &error.to_string())]),
                true,
            ),
        }
    }

    /// Asks for a new name for an item.
    pub(crate) fn rename_item(&mut self, ui: &mut Ui<'_>, path: PathBuf, is_folder: bool) {
        let name = self.display_name(&path);
        self.pending_rename = Some((path, is_folder));
        self.rename_name = name;
        ui.open_dialog("rename-item");
    }

    fn apply_sidebar_action(&mut self, ui: &mut Ui<'_>, action: SidebarAction) {
        match action {
            SidebarAction::NewRequest(parent) => {
                self.reset_new_item(parent, 0);
                ui.open_dialog("new-item");
            }
            SidebarAction::NewWebSocket(parent) => {
                self.reset_new_item(parent, 2);
                ui.open_dialog("new-item");
            }
            SidebarAction::NewFolder(parent) => {
                self.reset_new_item(parent, 1);
                ui.open_dialog("new-item");
            }
            SidebarAction::NewUntitled { parent, websocket } => {
                let name = self
                    .collection
                    .as_ref()
                    .map(|collection| {
                        let children: &[Item] = if parent == collection.root {
                            &collection.items
                        } else {
                            collection
                                .find(&parent)
                                .map(|item| item.children.as_slice())
                                .unwrap_or(&[])
                        };
                        next_untitled_name(children)
                    })
                    .unwrap_or_else(|| "Untitled".to_string());
                let result = if websocket {
                    create_websocket_request_with(&parent, &name, "", None)
                } else {
                    create_request_with(&parent, &name, "GET", "", None)
                };
                match result {
                    Ok(path) => {
                        self.reload_collection();
                        self.collapsed.remove(&parent);
                        self.open_request(path);
                        self.set_status(trf("Created {name}", &[("name", &name)]), false);
                    }
                    Err(error) => self.set_status(
                        trf(
                            "Could not create item: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
            SidebarAction::OpenExample(path, index) => {
                self.open_request(path);
                if let Some(editor) = self.active_editor_mut() {
                    if index < editor.request.examples.len() {
                        editor.tab = 12;
                    }
                }
            }
            SidebarAction::Rename(path, is_folder) => {
                self.rename_item(ui, path, is_folder);
            }
            SidebarAction::Duplicate(path) => {
                self.clone_item(path);
            }
            SidebarAction::Delete(path, is_folder) => {
                self.pending_delete = Some((path, is_folder));
                ui.open_dialog("delete-item");
            }
            SidebarAction::FolderSettings(path) => {
                self.open_settings(ui, SettingsTarget::Folder(path));
            }
            SidebarAction::CollectionSettings => {
                self.open_settings(ui, SettingsTarget::Collection);
            }
            SidebarAction::RunFolder(path) => {
                let label = self.display_name(&path);
                self.open_run_config(ui, path, label);
            }
            SidebarAction::RunCollection => {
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
                    self.open_run_config(ui, target, label);
                }
            }
            SidebarAction::GenerateCode(path) => {
                self.open_generate_code(ui, path);
            }
            SidebarAction::Move {
                source,
                is_folder,
                target_dir,
                position,
            } => match move_item(&source, &target_dir, position) {
                Ok(new_path) => {
                    self.reload_collection();
                    self.remap_paths(&source, &new_path, is_folder);
                    self.collapsed.clear();
                    self.collapsed.remove(&target_dir);
                    self.set_status(tr("Moved"), false);
                }
                Err(error) => self.set_status(
                    trf("Could not move: {error}", &[("error", &error.to_string())]),
                    true,
                ),
            },
            SidebarAction::Copy(path, is_folder) => {
                self.copy_selected_item(path, is_folder);
            }
            SidebarAction::Paste(target_dir) => {
                self.paste_item_into(target_dir);
            }
            SidebarAction::CopyUrl(path) => {
                if let Some(request) = self
                    .collection
                    .as_ref()
                    .and_then(|collection| collection.find(&path))
                    .and_then(|item| item.request.as_ref())
                {
                    let url = request.url.clone();
                    ui.copy_text(url);
                    self.set_status(tr("Request URL copied"), false);
                }
            }
            SidebarAction::ExportRequestMarkdown(path) => self.export_request_md(ui, path),
            SidebarAction::ExportRequestHtml(path) => self.export_request_html(ui, path),
            SidebarAction::ExportFolderMarkdown(path) => self.export_folder_docs(ui, path, false),
            SidebarAction::ExportFolderHtml(path) => self.export_folder_docs(ui, path, true),
            SidebarAction::ExportCollectionMarkdown => self.export_docs(ui),
            SidebarAction::ExportCollectionHtml => self.export_docs_html(ui),
            SidebarAction::ExportCollectionPostman => self.export_postman(ui),
            SidebarAction::ExportCollectionOpenApi => self.export_openapi(ui),
            SidebarAction::ShowInFolder(path) => {
                if let Err(error) = reveal_in_folder(&path) {
                    self.set_status(error, true);
                }
            }
            SidebarAction::Refresh => self.reload_collection(),
        }
    }

    /// Opens the save dialog for a Markdown export of the collection docs.
    pub(crate) fn export_docs(&mut self, ui: &mut Ui<'_>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let name = sanitize_file_name(collection.name());
        ui.show_file_dialog(
            "export-docs",
            FileDialog::save_file()
                .title(tr("Export documentation"))
                .filter("Markdown", &["md"])
                .directory(collection.root.clone())
                .file_name(format!("{name}.md")),
        );
    }

    /// Opens the save dialog for a standalone HTML documentation page.
    pub(crate) fn export_docs_html(&mut self, ui: &mut Ui<'_>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let name = sanitize_file_name(collection.name());
        ui.show_file_dialog(
            "export-docs-html",
            FileDialog::save_file()
                .title(tr("Export HTML documentation"))
                .filter("HTML", &["html"])
                .directory(collection.root.clone())
                .file_name(format!("{name}.html")),
        );
    }

    /// Opens the save dialog for a Postman v2.1 export.
    pub(crate) fn export_postman(&mut self, ui: &mut Ui<'_>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let name = sanitize_file_name(collection.name());
        ui.show_file_dialog(
            "export-postman",
            FileDialog::save_file()
                .title(tr("Export Postman collection"))
                .filter("Postman collection", &["json"])
                .directory(collection.root.clone())
                .file_name(format!("{name}.postman_collection.json")),
        );
    }

    /// Opens the save dialog for an OpenAPI 3 YAML export.
    pub(crate) fn export_openapi(&mut self, ui: &mut Ui<'_>) {
        let Some(collection) = &self.collection else {
            return;
        };
        let name = sanitize_file_name(collection.name());
        ui.show_file_dialog(
            "export-openapi",
            FileDialog::save_file()
                .title(tr("Export OpenAPI document"))
                .filter("OpenAPI document", &["yaml", "yml"])
                .directory(collection.root.clone())
                .file_name(format!("{name}.openapi.yaml")),
        );
    }

    /// Opens the save dialog for one request's Markdown export.
    pub(crate) fn export_request_md(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        self.begin_request_export(ui, path, false);
    }

    /// Opens the save dialog for one request's HTML export.
    pub(crate) fn export_request_html(&mut self, ui: &mut Ui<'_>, path: PathBuf) {
        self.begin_request_export(ui, path, true);
    }

    /// Opens the save dialog for a folder's Markdown or Swagger-format HTML
    /// export. The file lands in the collection root, like the collection
    /// exports.
    pub(crate) fn export_folder_docs(&mut self, ui: &mut Ui<'_>, path: PathBuf, html: bool) {
        let Some(collection) = &self.collection else {
            return;
        };
        let Some(folder) = collection.find(&path) else {
            return;
        };
        let name = sanitize_file_name(&folder.name);
        self.export_folder = Some((html, path));
        let (dialog, title, filter, extension, file_name) = if html {
            (
                "export-folder-html",
                tr("Export HTML documentation"),
                "HTML",
                "html",
                format!("{name}.html"),
            )
        } else {
            (
                "export-folder-md",
                tr("Export documentation"),
                "Markdown",
                "md",
                format!("{name}.md"),
            )
        };
        ui.show_file_dialog(
            dialog,
            FileDialog::save_file()
                .title(title)
                .filter(filter, &[extension])
                .directory(collection.root.clone())
                .file_name(file_name),
        );
    }

    /// The request exports start at the request's own folder, so the file
    /// lands next to it unless the chooser says otherwise.
    fn begin_request_export(&mut self, ui: &mut Ui<'_>, path: PathBuf, html: bool) {
        let name = sanitize_file_name(&self.display_name(&path));
        let directory = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        self.export_request = Some(path);
        if html {
            ui.show_file_dialog(
                "export-request-html",
                FileDialog::save_file()
                    .title(tr("Export request as HTML"))
                    .filter("HTML", &["html"])
                    .directory(directory)
                    .file_name(format!("{name}.html")),
            );
        } else {
            ui.show_file_dialog(
                "export-request-md",
                FileDialog::save_file()
                    .title(tr("Export request as Markdown"))
                    .filter("Markdown", &["md"])
                    .directory(directory)
                    .file_name(format!("{name}.md")),
            );
        }
    }

    /// The collection as the documentation exports see it: the active
    /// environment's variables resolved, so the URLs, the base URL and the
    /// cURL examples read as they are served.
    pub(crate) fn export_collection(&self) -> Option<apicat_core::model::Collection> {
        let collection = self.collection.as_ref()?;
        Some(with_environment(collection, self.environment.as_deref()))
    }

    /// Writes the request a per-request export was started for to `path`.
    /// The status names the file that failed, so a read error on the source
    /// is not mistaken for a write error on the target.
    pub(crate) fn write_request_export(&mut self, path: &Path, html: bool) {
        let Some(source) = self.export_request.take() else {
            return;
        };
        let name = self.display_name(&source);
        let collection = self.export_collection();
        let written = read_request(&source)
            .map_err(|error| {
                trf(
                    "could not read {path}: {error}",
                    &[
                        ("path", &source.display().to_string()),
                        ("error", &error.to_string()),
                    ],
                )
            })
            .and_then(|request| {
                let text = match (html, collection.as_ref()) {
                    (true, Some(collection)) => {
                        let single = request_export_collection(&name, &request, collection);
                        swagger_html(&single)
                    }
                    (true, None) => {
                        // No open collection to take the variables from; the
                        // export still renders, with unresolved base URLs.
                        let empty = apicat_core::model::Collection {
                            root: PathBuf::from("."),
                            config: Default::default(),
                            defaults: Default::default(),
                            items: Vec::new(),
                            environments: Vec::new(),
                        };
                        swagger_html(&request_export_collection(&name, &request, &empty))
                    }
                    (false, Some(collection)) => {
                        let context = ExportContext::of_collection(collection);
                        request_markdown_with(&name, &request, &context)
                    }
                    (false, None) => request_markdown(&name, &request),
                };
                std::fs::write(path, text).map_err(|error| {
                    trf(
                        "could not write {path}: {error}",
                        &[
                            ("path", &path.display().to_string()),
                            ("error", &error.to_string()),
                        ],
                    )
                })
            });
        match written {
            Ok(()) => self.set_status(export_status_text(1, path), false),
            Err(error) => {
                self.set_status(trf("Could not export: {error}", &[("error", &error)]), true)
            }
        }
    }

    /// Writes the folder export a dialog confirmed. The status carries the
    /// request count, so a folder of sockets only does not read as a
    /// success with contents.
    pub(crate) fn write_folder_export(&mut self, path: &Path, html: bool) {
        let Some((started_html, source)) = self.export_folder.take() else {
            return;
        };
        if started_html != html {
            return;
        }
        let Some(docs) = self
            .export_collection()
            .and_then(|collection| folder_export_collection(&collection, &source))
        else {
            self.set_status(
                trf(
                    "Could not export: could not read {path}",
                    &[("path", &source.display().to_string())],
                ),
                true,
            );
            return;
        };
        let text = if html {
            swagger_html(&docs)
        } else {
            let context = ExportContext::of_collection(&docs);
            collection_markdown_with(&docs, &context)
        };
        match std::fs::write(path, text) {
            Ok(()) => self.set_status(export_status_text(exportable_requests(&docs), path), false),
            Err(error) => self.set_status(
                trf(
                    "Could not export: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            ),
        }
    }
}

/// Mutable sidebar tree state threaded through one frame's rendering.
struct SidebarTreeState {
    collapsed: HashSet<PathBuf>,
    search_collapsed: HashSet<PathBuf>,
    expanded_examples: HashSet<PathBuf>,
    selected: Option<PathBuf>,
    /// The request row clicked this frame; opening it happens after drawing.
    activate: Option<PathBuf>,
    action: Option<SidebarAction>,
    open_menu: Option<PathBuf>,
    hovered_dots: HashSet<PathBuf>,
    search_collection_collapsed: bool,
}

/// The collection row's context menu, shared by the right-click menu and the
/// row's own `⋮` button.
fn collection_menu(ui: &mut Ui<'_>, collection_root: &Path, action: &mut Option<SidebarAction>) {
    if ui.menu_item(tr("New Request")).clicked() {
        *action = Some(SidebarAction::NewRequest(collection_root.to_path_buf()));
    }
    if ui.menu_item(tr("New Folder")).clicked() {
        *action = Some(SidebarAction::NewFolder(collection_root.to_path_buf()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Run")).clicked() {
        *action = Some(SidebarAction::RunCollection);
    }
    if ui.menu_item(tr("Export documentation...")).clicked() {
        *action = Some(SidebarAction::ExportCollectionMarkdown);
    }
    if ui.menu_item(tr("Export HTML documentation...")).clicked() {
        *action = Some(SidebarAction::ExportCollectionHtml);
    }
    if ui.menu_item(tr("Export Postman collection...")).clicked() {
        *action = Some(SidebarAction::ExportCollectionPostman);
    }
    if ui.menu_item(tr("Export OpenAPI spec...")).clicked() {
        *action = Some(SidebarAction::ExportCollectionOpenApi);
    }
    if ui.menu_item(tr("Paste")).clicked() {
        *action = Some(SidebarAction::Paste(collection_root.to_path_buf()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Reveal in File Explorer")).clicked() {
        *action = Some(SidebarAction::ShowInFolder(collection_root.to_path_buf()));
    }
    if ui.menu_item(tr("Settings")).clicked() {
        *action = Some(SidebarAction::CollectionSettings);
    }
    if ui.menu_item(tr("Refresh collection")).clicked() {
        *action = Some(SidebarAction::Refresh);
    }
}

/// The official empty-state "+ Add request" row shown inside an empty
/// collection or expanded empty folder. GraphQL and gRPC are intentionally
/// not offered by APICat.
fn empty_cta_row(ui: &mut Ui<'_>, parent: &Path, depth: usize, state: &mut SidebarTreeState) {
    let t = ui.theme();
    ui.row()
        .w_fill()
        .h(ROW_HEIGHT)
        .items_center()
        .children(|ui| {
            indent_guides(ui, depth, t.border);
            ui.row().pl(8.0).gap(4).items_center().children(|ui| {
                let trigger = ui.button(tr("+ Add request")).link().small().response();
                let mut websocket: Option<bool> = None;
                ui.dropdown_menu(&trigger).children(|ui| {
                    if ui.menu_item(tr("HTTP")).clicked() {
                        websocket = Some(false);
                    }
                    if ui.menu_item(tr("WebSocket")).clicked() {
                        websocket = Some(true);
                    }
                });
                if let Some(websocket) = websocket {
                    state.action = Some(SidebarAction::NewUntitled {
                        parent: parent.to_path_buf(),
                        websocket,
                    });
                }
            });
        });
}

/// One level of the collection tree.
fn render_level(
    ui: &mut Ui<'_>,
    items: &[Item],
    depth: usize,
    state: &mut SidebarTreeState,
    search: &str,
    shown_dots: &HashSet<PathBuf>,
) {
    for item in items.iter() {
        if !search.is_empty() && !item_matches(item, search) {
            continue;
        }
        render_row(ui, item, depth, state, search, shown_dots);
    }
}

/// The menu of a folder row, shared by its right-click menu and the `⋮`
/// button at the end of the row.
fn folder_menu(ui: &mut Ui<'_>, item: &Item, _open: bool, action: &mut Option<SidebarAction>) {
    if ui.menu_item(tr("New Request")).clicked() {
        *action = Some(SidebarAction::NewRequest(item.path.clone()));
    }
    if ui.menu_item(tr("New Folder")).clicked() {
        *action = Some(SidebarAction::NewFolder(item.path.clone()));
    }
    if ui.menu_item(tr("New WebSocket")).clicked() {
        *action = Some(SidebarAction::NewWebSocket(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Run")).clicked() {
        *action = Some(SidebarAction::RunFolder(item.path.clone()));
    }
    if ui.menu_item(tr("Clone")).clicked() {
        *action = Some(SidebarAction::Duplicate(item.path.clone()));
    }
    if ui.menu_item(tr("Copy")).clicked() {
        *action = Some(SidebarAction::Copy(item.path.clone(), true));
    }
    if ui.menu_item(tr("Paste")).clicked() {
        *action = Some(SidebarAction::Paste(item.path.clone()));
    }
    if ui.menu_item(tr("Rename")).clicked() {
        *action = Some(SidebarAction::Rename(item.path.clone(), true));
    }
    if ui.menu_item(tr("Reveal in File Explorer")).clicked() {
        *action = Some(SidebarAction::ShowInFolder(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Export documentation...")).clicked() {
        *action = Some(SidebarAction::ExportFolderMarkdown(item.path.clone()));
    }
    if ui.menu_item(tr("Export HTML documentation...")).clicked() {
        *action = Some(SidebarAction::ExportFolderHtml(item.path.clone()));
    }
    if ui.menu_item(tr("Settings")).clicked() {
        *action = Some(SidebarAction::FolderSettings(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Delete")).danger().clicked() {
        *action = Some(SidebarAction::Delete(item.path.clone(), true));
    }
}

/// The menu of a request row, shared by its right-click menu and its `⋮`
/// button.
fn request_menu(
    ui: &mut Ui<'_>,
    item: &Item,
    _selected: &mut Option<PathBuf>,
    action: &mut Option<SidebarAction>,
) {
    if ui.menu_item(tr("Clone")).clicked() {
        *action = Some(SidebarAction::Duplicate(item.path.clone()));
    }
    if ui.menu_item(tr("Copy")).clicked() {
        *action = Some(SidebarAction::Copy(item.path.clone(), false));
    }
    if ui.menu_item(tr("Rename")).clicked() {
        *action = Some(SidebarAction::Rename(item.path.clone(), false));
    }
    if item
        .request
        .as_ref()
        .is_some_and(|request| !request.is_websocket())
        && ui.menu_item(tr("Generate Code")).clicked()
    {
        *action = Some(SidebarAction::GenerateCode(item.path.clone()));
    }
    if ui.menu_item(tr("Copy URL")).clicked() {
        *action = Some(SidebarAction::CopyUrl(item.path.clone()));
    }
    ui.menu_separator();
    if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
        if ui.menu_item(tr("New Request Here")).clicked() {
            *action = Some(SidebarAction::NewRequest(parent));
        }
    }
    if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
        if ui.menu_item(tr("Paste")).clicked() {
            *action = Some(SidebarAction::Paste(parent));
        }
    }
    if ui.menu_item(tr("Export as Markdown...")).clicked() {
        *action = Some(SidebarAction::ExportRequestMarkdown(item.path.clone()));
    }
    if ui.menu_item(tr("Export as HTML...")).clicked() {
        *action = Some(SidebarAction::ExportRequestHtml(item.path.clone()));
    }
    if ui.menu_item(tr("Reveal in File Explorer")).clicked() {
        *action = Some(SidebarAction::ShowInFolder(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Delete")).danger().clicked() {
        *action = Some(SidebarAction::Delete(item.path.clone(), false));
    }
}

/// One saved response example under its request row.
fn render_example_row(
    ui: &mut Ui<'_>,
    request_path: &Path,
    example: &apicat_core::model::RequestExample,
    index: usize,
    depth: usize,
    state: &mut SidebarTreeState,
) {
    let t = ui.theme();
    let (_, row_response) = ui
        .row()
        .w_fill()
        .h(ROW_HEIGHT)
        .pl(3.0)
        .items_center()
        .hover(|style| style.bg(hover_row(&t)))
        .children_with_response(|ui| {
            indent_guides(ui, depth, t.border);
            ui.row()
                .pl(8.0)
                .gap(4)
                .w_fill()
                .items_center()
                .children(|ui| {
                    // Keeps the icon aligned under the request's chevron or
                    // method column, as the official ExampleItem row does.
                    ui.row().w(16.0).children(|_| {});
                    ui.icon(IconName::Bookmark)
                        .size(14)
                        .text_color(t.muted_foreground);
                    ui.text(example.name.as_str()).truncate();
                });
        });
    if row_response.clicked() {
        state.action = Some(SidebarAction::OpenExample(
            request_path.to_path_buf(),
            index,
        ));
    }
    // The example menu belongs to the response example editor, which APICat
    // does not have yet; clicking opens the request's Examples pane.
}

/// One tree row.
fn render_row(
    ui: &mut Ui<'_>,
    item: &Item,
    depth: usize,
    state: &mut SidebarTreeState,
    search: &str,
    shown_dots: &HashSet<PathBuf>,
) {
    let t = ui.theme();
    let search_active = !search.is_empty();
    let is_selected = !item.is_folder() && state.selected.as_ref() == Some(&item.path);
    // The row's `⋮` shows while the pointer rests on the row; the set written
    // here feeds the next frame. While the row's menu is open the button stays
    // put: a menu whose trigger stops being declared would close at once, so
    // moving the pointer onto the menu itself must not hide it.
    let menu_open = state.open_menu.as_ref() == Some(&item.path);
    let show_dots = shown_dots.contains(&item.path) || menu_open;
    if item.kind == ItemKind::Folder {
        // During search the folder expansion is a render-time override in its
        // own collapse set, so clearing the search restores the folder state.
        let open = if search_active {
            !state.search_collapsed.contains(&item.path)
        } else {
            !state.collapsed.contains(&item.path)
        };
        let mut show_menu = false;
        let mut folder_chevron = false;
        let (_, row_response) = ui
            .row()
            .w_fill()
            .h(ROW_HEIGHT)
            .pl(3.0)
            .items_center()
            .hover(|style| style.bg(hover_row(&t)))
            .children_with_response(|ui| {
                indent_guides(ui, depth, t.border);
                ui.row()
                    .pl(8.0)
                    .gap(4)
                    .w_fill()
                    .items_center()
                    .children(|ui| {
                        if ui
                            .button("")
                            .icon(if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            })
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(if open { tr("Collapse") } else { tr("Expand") })
                            .response()
                            .clicked()
                        {
                            folder_chevron = true;
                        }
                        ui.text(item.name.clone()).truncate();
                        ui.spacer();
                        if show_dots {
                            let trigger = ui
                                .button("⋮")
                                .ghost()
                                .small()
                                .tooltip(tr("More actions"))
                                .response();
                            if trigger.clicked() {
                                show_menu = true;
                                state.open_menu = Some(item.path.clone());
                            }
                            // `Some` while this row's menu is open; `None`
                            // once it closes, by a choice, Escape or a press
                            // outside. Only this row's closed menu clears the
                            // state, not another row's closed one.
                            let open_menu_shown = ui.dropdown_menu(&trigger).children(|ui| {
                                folder_menu(ui, item, open, &mut state.action);
                            });
                            if menu_open && open_menu_shown.is_none() {
                                state.open_menu = None;
                            }
                        } else {
                            // Keeps the row's layout steady until the dots appear.
                            ui.row().w(28.0).children(|_| {});
                        }
                    });
            });
        if row_response.hovered() {
            state.hovered_dots.insert(item.path.clone());
        }
        let clicked = row_response.clicked();
        let secondary = row_response.secondary_clicked();
        if folder_chevron {
            if search_active {
                if !state.search_collapsed.remove(&item.path) {
                    state.search_collapsed.insert(item.path.clone());
                }
            } else if !state.collapsed.remove(&item.path) {
                state.collapsed.insert(item.path.clone());
            }
        } else if clicked && !show_menu && !secondary {
            // The official row expands a collapsed folder and opens its
            // settings in the same click.
            if !search_active {
                state.collapsed.remove(&item.path);
            }
            state.action = Some(SidebarAction::FolderSettings(item.path.clone()));
        }
        if !search_active {
            ui.drag_source(&row_response, || DraggedItem {
                path: item.path.clone(),
                is_folder: true,
            });
        }
        // Declared every frame: the framework keeps only the menus that are
        // declared in the current frame.
        ui.context_menu(&row_response).children(|ui| {
            folder_menu(ui, item, open, &mut state.action);
        });
        if open {
            if item.children.is_empty() {
                if !search_active {
                    empty_cta_row(ui, &item.path, depth + 1, state);
                }
            } else {
                let (_, children_response) = ui.column().w_fill().children_with_response(|ui| {
                    render_level(ui, &item.children, depth + 1, state, search, shown_dots);
                });
                if !search_active {
                    if let Some(dragged) = ui.drop_target::<DraggedItem>(&children_response).drop()
                    {
                        if dragged.path != item.path {
                            state.action = Some(SidebarAction::Move {
                                source: dragged.path,
                                is_folder: dragged.is_folder,
                                target_dir: item.path.clone(),
                                position: InsertPosition::End,
                            });
                        }
                    }
                }
            }
        }
        if !search_active {
            if let Some(dragged) = ui.drop_target::<DraggedItem>(&row_response).drop() {
                if dragged.path != item.path {
                    state.action = Some(SidebarAction::Move {
                        source: dragged.path,
                        is_folder: dragged.is_folder,
                        target_dir: item.path.clone(),
                        position: InsertPosition::End,
                    });
                }
            }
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
        let examples = item
            .request
            .as_ref()
            .map(|request| request.examples.as_slice())
            .unwrap_or(&[]);
        let has_examples = !examples.is_empty();
        // Request examples start collapsed; search reveals them under every
        // matching request regardless of the stored state.
        let examples_open =
            has_examples && (search_active || state.expanded_examples.contains(&item.path));
        let mut show_menu = false;
        let mut examples_chevron = false;
        let (_, row_response) = ui
            .row()
            .w_fill()
            .h(ROW_HEIGHT)
            .pl(3.0)
            .items_center()
            .when(is_selected, |row| row.bg(selected_row(&t)))
            .when(!is_selected, |row| {
                row.hover(|style| style.bg(hover_row(&t)))
            })
            .children_with_response(|ui| {
                indent_guides(ui, depth, t.border);
                ui.row()
                    .pl(8.0)
                    .gap(4)
                    .w_fill()
                    .items_center()
                    .children(|ui| {
                        if has_examples && !search_active {
                            if ui
                                .button("")
                                .icon(if examples_open {
                                    IconName::ChevronDown
                                } else {
                                    IconName::ChevronRight
                                })
                                .icon_only()
                                .ghost()
                                .small()
                                .tooltip(if examples_open {
                                    tr("Collapse")
                                } else {
                                    tr("Expand")
                                })
                                .response()
                                .clicked()
                            {
                                examples_chevron = true;
                            }
                        }
                        ui.row().min_w(34.0).children(|ui| {
                            ui.text(label)
                                .text_sm()
                                .font_bold()
                                .text_color(method_color(&t, &method));
                        });
                        request_name(ui, &item.name, search, t.accent);
                        ui.spacer();
                        if show_dots {
                            let trigger = ui
                                .button("⋮")
                                .ghost()
                                .small()
                                .tooltip(tr("More actions"))
                                .response();
                            if trigger.clicked() {
                                show_menu = true;
                                state.open_menu = Some(item.path.clone());
                            }
                            // `Some` while this row's menu is open; `None`
                            // once it closes, by a choice, Escape or a press
                            // outside. Only this row's closed menu clears the
                            // state, not another row's closed one.
                            let open_menu_shown = ui.dropdown_menu(&trigger).children(|ui| {
                                request_menu(ui, item, &mut state.selected, &mut state.action);
                            });
                            if menu_open && open_menu_shown.is_none() {
                                state.open_menu = None;
                            }
                        } else {
                            // Keeps the row's layout steady until the dots appear.
                            ui.row().w(28.0).children(|_| {});
                        }
                    });
            });
        if row_response.hovered() {
            state.hovered_dots.insert(item.path.clone());
        }
        let clicked = row_response.clicked();
        let secondary = row_response.secondary_clicked();
        if examples_chevron {
            if !state.expanded_examples.remove(&item.path) {
                state.expanded_examples.insert(item.path.clone());
            }
        } else if secondary || (clicked && !show_menu) {
            state.selected = Some(item.path.clone());
            state.activate = Some(item.path.clone());
        }
        if !search_active {
            ui.drag_source(&row_response, || DraggedItem {
                path: item.path.clone(),
                is_folder: false,
            });
        }
        // Declared every frame: the framework keeps only the menus that are
        // declared in the current frame.
        ui.context_menu(&row_response).children(|ui| {
            request_menu(ui, item, &mut state.selected, &mut state.action);
        });
        if !search_active {
            let mut target = ui.drop_target::<DraggedItem>(&row_response);
            let relative = target.pointer_relative().map(|(_, y)| y);
            if let Some(dragged) = target.drop() {
                if dragged.path != item.path {
                    if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
                        let position = if relative.is_some_and(|y| y < 0.5) {
                            InsertPosition::Before(item.path.clone())
                        } else {
                            InsertPosition::After(item.path.clone())
                        };
                        state.action = Some(SidebarAction::Move {
                            source: dragged.path,
                            is_folder: dragged.is_folder,
                            target_dir: parent,
                            position,
                        });
                    }
                }
            }
        }
        if examples_open {
            for (index, example) in examples.iter().enumerate() {
                render_example_row(ui, &item.path, example, index, depth + 1, state);
            }
        }
    }
}

/// Opens the folder containing `path` in the system file manager.
pub(crate) fn reveal_in_folder(path: &Path) -> Result<(), String> {
    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = std::process::Command::new("explorer.exe");
        command.arg(target);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg(target);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(target);
        command
    };
    command.spawn().map(|_| ()).map_err(|error| {
        trf(
            "Could not open the folder: {error}",
            &[("error", &error.to_string())],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_item(name: &str, folder: bool, children: Vec<Item>) -> Item {
        let path = if folder {
            PathBuf::from(name)
        } else {
            PathBuf::from(format!("{name}.bru"))
        };
        Item {
            name: name.to_string(),
            path,
            seq: None,
            kind: if folder {
                ItemKind::Folder
            } else {
                ItemKind::Request
            },
            defaults: Default::default(),
            request: (!folder).then(|| Request::new(name, "GET")),
            children,
        }
    }

    #[test]
    fn search_matches_request_names_and_urls_but_never_folder_names() {
        assert_eq!(normalize_search("  LOG "), "log");
        let mut request = test_item("health", false, Vec::new());
        if let Some(inner) = request.request.as_mut() {
            inner.url = "https://payments.example.com/charge".to_string();
        }
        assert!(item_matches(&request, "pay"));
        assert!(item_matches(&request, "health"));
        assert!(!item_matches(&request, "missing"));

        let folder = test_item(
            "Accounts",
            true,
            vec![
                test_item("charge", false, Vec::new()),
                test_item(
                    "nested",
                    true,
                    vec![test_item("deep-login", false, Vec::new())],
                ),
            ],
        );
        assert!(item_matches(&folder, "login"));
        assert!(!item_matches(&folder, "account"));
    }

    #[test]
    fn the_search_count_covers_matching_requests_only() {
        let items = vec![
            test_item("search-me", false, Vec::new()),
            test_item(
                "auth",
                true,
                vec![
                    test_item("login", false, Vec::new()),
                    test_item("logout", false, Vec::new()),
                ],
            ),
            test_item("health", false, Vec::new()),
        ];
        assert_eq!(count_matching_requests(&items, "log"), 2);
        assert_eq!(count_matching_requests(&items, "auth"), 0);
        assert_eq!(count_matching_requests(&items, ""), 4);
    }

    #[test]
    fn untitled_names_follow_the_official_files_sequence() {
        assert_eq!(next_untitled_name(&[]), "Untitled");
        assert_eq!(
            next_untitled_name(&[test_item("Untitled", false, Vec::new())]),
            "Untitled1"
        );
        let mut first = test_item("First", false, Vec::new());
        first.path = PathBuf::from("Untitled2.bru");
        let mut second = test_item("Second", false, Vec::new());
        second.path = PathBuf::from("Untitled10.yml");
        let mut other = test_item("Other", false, Vec::new());
        other.path = PathBuf::from("Untitled copy.bru");
        let folder = test_item("Untitled", true, Vec::new());
        assert_eq!(
            next_untitled_name(&[first, second, other, folder]),
            "Untitled11"
        );
    }

    #[test]
    fn search_segments_colour_every_case_insensitive_match() {
        assert_eq!(
            search_segments("Get User", "user"),
            vec![("Get ", false), ("User", true)]
        );
        assert_eq!(
            search_segments("user-login-user", "USER"),
            vec![("user", true), ("-login-", false), ("user", true)]
        );
        assert_eq!(
            search_segments("获取用户", "用户"),
            vec![("获取", false), ("用户", true)]
        );
        assert_eq!(search_segments("health", "zzz"), vec![("health", false)]);
        assert_eq!(search_segments("health", "  "), vec![("health", false)]);
    }
}
