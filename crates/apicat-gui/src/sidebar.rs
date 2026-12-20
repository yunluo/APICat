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
        let mut open_menu = std::mem::take(&mut self.sidebar_menu_open);
        let mut hovered_dots = HashSet::new();
        // The width comes from the draggable divider in the main layout; the
        // column fills the pane it is given.
        ui.column()
            .w_fill()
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
                                    self.git_loaded = false;
                                    self.git_error = None;
                                    self.git_status = None;
                                    ui.open_dialog("git");
                                }
                            });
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
                let mut selected = self.selected.clone();
                let mut collapsed = std::mem::take(&mut self.collapsed);
                let mut open = !self.collection_collapsed;
                let mut action: Option<SidebarAction> = None;
                let search = self.search.to_lowercase();
                let (_, scroll_response) = ui
                    .scroll()
                    .w_fill()
                    .h_fill()
                    .children_with_response(|ui| {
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
                        // The menu is declarative: it must be declared every
                        // frame, or the framework drops it after one frame.
                        ui.context_menu(&root_response).children(|ui| {
                            if ui.menu_item(tr("New request")).clicked() {
                                action =
                                    Some(SidebarAction::NewRequest(collection_root.clone()));
                            }
                            if ui.menu_item(tr("New folder")).clicked() {
                                action =
                                    Some(SidebarAction::NewFolder(collection_root.clone()));
                            }
                            ui.menu_separator();
                            if ui.menu_item(tr("Run collection")).clicked() {
                                action = Some(SidebarAction::RunCollection);
                            }
                            if ui.menu_item(tr("Export documentation...")).clicked() {
                                action = Some(SidebarAction::ExportCollectionMarkdown);
                            }
                            if ui.menu_item(tr("Export HTML documentation...")).clicked() {
                                action = Some(SidebarAction::ExportCollectionHtml);
                            }
                            if ui.menu_item(tr("Export Postman collection...")).clicked() {
                                action = Some(SidebarAction::ExportCollectionPostman);
                            }
                            if ui.menu_item(tr("Export OpenAPI spec...")).clicked() {
                                action = Some(SidebarAction::ExportCollectionOpenApi);
                            }
                            if ui.menu_item(tr("Paste")).clicked() {
                                action = Some(SidebarAction::Paste(collection_root.clone()));
                            }
                            ui.menu_separator();
                            if ui.menu_item(tr("Show in folder")).clicked() {
                                action = Some(SidebarAction::ShowInFolder(
                                    collection_root.clone(),
                                ));
                            }
                            if ui.menu_item(tr("Collection settings")).clicked() {
                                action = Some(SidebarAction::CollectionSettings);
                            }
                            if ui.menu_item(tr("Refresh collection")).clicked() {
                                action = Some(SidebarAction::Refresh);
                            }
                        });
                        if search.is_empty() {
                            if let Some(dragged) = ui
                                .drop_target::<DraggedItem>(&root_response)
                                .drop()
                            {
                                if dragged.path != collection_root {
                                    action = Some(SidebarAction::Move {
                                        source: dragged.path,
                                        is_folder: dragged.is_folder,
                                        target_dir: collection_root.clone(),
                                        position: InsertPosition::End,
                                    });
                                }
                            }
                        }
                        if items.is_empty() {
                            ui.row().w_fill().h(ROW_HEIGHT).pl(24.0).children(|ui| {
                                ui.text(tr("No requests yet.")).muted().text_sm();
                            });
                        } else if open {
                            render_level(
                                ui,
                                items,
                                1,
                                &mut collapsed,
                                &mut selected,
                                &search,
                                &mut action,
                                &shown_dots,
                                &mut open_menu,
                                &mut hovered_dots,
                            );
                        }
                    });
                // The blank area below the tree also accepts a drag, moving
                // the item back to the collection root.
                if search.is_empty() {
                    if let Some(dragged) = ui.drop_target::<DraggedItem>(&scroll_response).drop() {
                        if dragged.path != collection_root {
                            action = Some(SidebarAction::Move {
                                source: dragged.path,
                                is_folder: dragged.is_folder,
                                target_dir: collection_root.clone(),
                                position: InsertPosition::End,
                            });
                        }
                    }
                }
                self.collection_collapsed = !open;
                self.collapsed = collapsed;
                if let Some(path) = selected {
                    if self.selected.as_ref() != Some(&path) {
                        self.open_request(path);
                    }
                }
                if let Some(action) = action {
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
        self.sidebar_dots = hovered_dots;
        self.sidebar_menu_open = open_menu;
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
            SidebarAction::Toggle(path) => {
                if !self.collapsed.remove(&path) {
                    self.collapsed.insert(path);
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
            Err(error) => self.set_status(
                trf("Could not export: {error}", &[("error", &error)]),
                true,
            ),
        }
    }

    /// Writes the folder export a dialog confirmed. The status carries the
    /// request count, so a folder of sockets only does not read as a
    /// success with contents.
    pub(crate) fn write_folder_export(&mut self, path: &Path, html: bool) {        let Some((started_html, source)) = self.export_folder.take() else {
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
                trf("Could not export: {error}", &[("error", &error.to_string())]),
                true,
            ),
        }
    }
}

pub(crate) fn item_matches(item: &Item, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    item.name.to_lowercase().contains(query)
        || item.children.iter().any(|child| item_matches(child, query))
}

/// One level of the collection tree.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_level(
    ui: &mut Ui<'_>,
    items: &[Item],
    depth: usize,
    collapsed: &mut HashSet<PathBuf>,
    selected: &mut Option<PathBuf>,
    search: &str,
    action: &mut Option<SidebarAction>,
    shown_dots: &HashSet<PathBuf>,
    open_menu: &mut Option<PathBuf>,
    hovered_dots: &mut HashSet<PathBuf>,
) {
    for item in items.iter() {
        if !search.is_empty() && !item_matches(item, search) {
            continue;
        }
        render_row(
            ui,
            item,
            depth,
            collapsed,
            selected,
            search,
            action,
            shown_dots,
            open_menu,
            hovered_dots,
        );
    }
}

/// The menu of a folder row, shared by its right-click menu and the `⋮`
/// button at the end of the row.
fn folder_menu(
    ui: &mut Ui<'_>,
    item: &Item,
    open: bool,
    action: &mut Option<SidebarAction>,
) {
    if ui.menu_item(tr("New request")).clicked() {
        *action = Some(SidebarAction::NewRequest(item.path.clone()));
    }
    if ui.menu_item(tr("New WebSocket")).clicked() {
        *action = Some(SidebarAction::NewWebSocket(item.path.clone()));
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
    if ui.menu_item(tr("Export documentation...")).clicked() {
        *action = Some(SidebarAction::ExportFolderMarkdown(item.path.clone()));
    }
    if ui.menu_item(tr("Export HTML documentation...")).clicked() {
        *action = Some(SidebarAction::ExportFolderHtml(item.path.clone()));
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
    ui.menu_separator();
    if ui.menu_item(tr("Show in folder")).clicked() {
        *action = Some(SidebarAction::ShowInFolder(item.path.clone()));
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
    selected: &mut Option<PathBuf>,
    action: &mut Option<SidebarAction>,
) {
    if ui.menu_item(tr("Open")).clicked() {
        *selected = Some(item.path.clone());
    }
    if item
        .request
        .as_ref()
        .is_some_and(|request| !request.is_websocket())
        && ui.menu_item(tr("Generate Code")).clicked()
    {
        *action = Some(SidebarAction::GenerateCode(item.path.clone()));
    }
    if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
        if ui.menu_item(tr("New request here")).clicked() {
            *action = Some(SidebarAction::NewRequest(parent));
        }
    }
    ui.menu_separator();
    if ui.menu_item(tr("Clone")).clicked() {
        *action = Some(SidebarAction::Duplicate(item.path.clone()));
    }
    if ui.menu_item(tr("Copy")).clicked() {
        *action = Some(SidebarAction::Copy(item.path.clone(), false));
    }
    if let Some(parent) = item.path.parent().map(Path::to_path_buf) {
        if ui.menu_item(tr("Paste")).clicked() {
            *action = Some(SidebarAction::Paste(parent));
        }
    }
    if ui.menu_item(tr("Rename")).clicked() {
        *action = Some(SidebarAction::Rename(item.path.clone(), false));
    }
    if ui.menu_item(tr("Copy URL")).clicked() {
        *action = Some(SidebarAction::CopyUrl(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Export as Markdown...")).clicked() {
        *action = Some(SidebarAction::ExportRequestMarkdown(item.path.clone()));
    }
    if ui.menu_item(tr("Export as HTML...")).clicked() {
        *action = Some(SidebarAction::ExportRequestHtml(item.path.clone()));
    }
    ui.menu_separator();
    if ui.menu_item(tr("Show in folder")).clicked() {
        *action = Some(SidebarAction::ShowInFolder(item.path.clone()));
    }
    if ui.menu_item(tr("Delete")).danger().clicked() {
        *action = Some(SidebarAction::Delete(item.path.clone(), false));
    }
}

/// One tree row.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_row(
    ui: &mut Ui<'_>,
    item: &Item,
    depth: usize,
    collapsed: &mut HashSet<PathBuf>,
    selected: &mut Option<PathBuf>,
    search: &str,
    action: &mut Option<SidebarAction>,
    shown_dots: &HashSet<PathBuf>,
    open_menu: &mut Option<PathBuf>,
    hovered_dots: &mut HashSet<PathBuf>,
) {
    let t = ui.theme();
    let is_selected = selected.as_ref() == Some(&item.path);
    // The row's `⋮` shows while the pointer rests on the row; the set written
    // here feeds the next frame. While the row's menu is open the button stays
    // put: a menu whose trigger stops being declared would close at once, so
    // moving the pointer onto the menu itself must not hide it.
    let menu_open = open_menu.as_ref() == Some(&item.path);
    let show_dots = shown_dots.contains(&item.path) || menu_open;
    if item.kind == ItemKind::Folder {
        // A search shows the matching items wherever they live, so folders
        // open themselves while filtering.
        let open = !search.trim().is_empty() || !collapsed.contains(&item.path);
        let mut show_menu = false;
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
                                *open_menu = Some(item.path.clone());
                            }
                            // `Some` while this row's menu is open; `None`
                            // once it closes, by a choice, Escape or a press
                            // outside. Only this row's closed menu clears the
                            // state, not another row's closed one.
                            let open_menu_shown = ui.dropdown_menu(&trigger).children(|ui| {
                                folder_menu(ui, item, open, action);
                            });
                            if menu_open && open_menu_shown.is_none() {
                                *open_menu = None;
                            }
                        } else {
                            // Keeps the row's layout steady until the dots appear.
                            ui.row().w(28.0).children(|_| {});
                        }
                    });
            });
        if row_response.hovered() {
            hovered_dots.insert(item.path.clone());
        }
        let clicked = row_response.clicked();
        let secondary = row_response.secondary_clicked();
        if clicked && !show_menu && !secondary && !collapsed.remove(&item.path) {
            collapsed.insert(item.path.clone());
        }
        if search.is_empty() {
            ui.drag_source(&row_response, || DraggedItem {
                path: item.path.clone(),
                is_folder: true,
            });
        }
        // Declared every frame: the framework keeps only the menus that are
        // declared in the current frame.
        ui.context_menu(&row_response).children(|ui| {
            folder_menu(ui, item, open, action);
        });
        if open {
            let (_, children_response) = ui
                .column()
                .w_fill()
                .children_with_response(|ui| {
                    render_level(
                        ui,
                        &item.children,
                        depth + 1,
                        collapsed,
                        selected,
                        search,
                        action,
                        shown_dots,
                        open_menu,
                        hovered_dots,
                    );
                });
            if search.is_empty() {
                if let Some(dragged) =
                    ui.drop_target::<DraggedItem>(&children_response).drop()
                {
                    if dragged.path != item.path {
                        *action = Some(SidebarAction::Move {
                            source: dragged.path,
                            is_folder: dragged.is_folder,
                            target_dir: item.path.clone(),
                            position: InsertPosition::End,
                        });
                    }
                }
            }
        }
        if search.is_empty() {
            if let Some(dragged) = ui.drop_target::<DraggedItem>(&row_response).drop() {
                if dragged.path != item.path {
                    *action = Some(SidebarAction::Move {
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
        let mut show_menu = false;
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
                            .w(42.0)
                            .text_color(method_color(&t, &method));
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
                                *open_menu = Some(item.path.clone());
                            }
                            // `Some` while this row's menu is open; `None`
                            // once it closes, by a choice, Escape or a press
                            // outside. Only this row's closed menu clears the
                            // state, not another row's closed one.
                            let open_menu_shown = ui.dropdown_menu(&trigger).children(|ui| {
                                request_menu(ui, item, selected, action);
                            });
                            if menu_open && open_menu_shown.is_none() {
                                *open_menu = None;
                            }
                        } else {
                            // Keeps the row's layout steady until the dots appear.
                            ui.row().w(28.0).children(|_| {});
                        }
                    });
            });
        if row_response.hovered() {
            hovered_dots.insert(item.path.clone());
        }
        let clicked = row_response.clicked();
        let secondary = row_response.secondary_clicked();
        if secondary || (clicked && !show_menu) {
            *selected = Some(item.path.clone());
        }
        if search.is_empty() {
            ui.drag_source(&row_response, || DraggedItem {
                path: item.path.clone(),
                is_folder: false,
            });
        }
        // Declared every frame: the framework keeps only the menus that are
        // declared in the current frame.
        ui.context_menu(&row_response).children(|ui| {
            request_menu(ui, item, selected, action);
        });
        if search.is_empty() {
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
                        *action = Some(SidebarAction::Move {
                            source: dragged.path,
                            is_folder: dragged.is_folder,
                            target_dir: parent,
                            position,
                        });
                    }
                }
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
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| {
            trf(
                "Could not open the folder: {error}",
                &[("error", &error.to_string())],
            )
        })
}
