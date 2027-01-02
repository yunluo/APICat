//! Collection lifecycle: opening, reloading, item CRUD, renaming, deleting.

use super::*;

impl ApicatApp {
    pub(crate) fn active_editor(&self) -> Option<&Editor> {
        self.active_tab.and_then(|index| self.editors.get(index))
    }

    pub(crate) fn active_editor_mut(&mut self) -> Option<&mut Editor> {
        self.active_tab
            .and_then(|index| self.editors.get_mut(index))
    }

    pub(crate) fn sync_selection(&mut self) {
        self.selected = self.active_editor().map(|editor| editor.path.clone());
    }
}

impl ApicatApp {
    /// Expands the collection root and the folders above `path`, as the
    /// official sidebar reveals the active tab.
    pub(crate) fn reveal_in_sidebar(&mut self, path: &Path) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        self.collection_collapsed = false;
        let mut current = path.parent();
        while let Some(dir) = current {
            if dir == root || !dir.starts_with(&root) {
                break;
            }
            self.collapsed.remove(dir);
            current = dir.parent();
        }
    }

    pub(crate) fn reveal_active_in_sidebar(&mut self) {
        let Some(path) = self.active_editor().map(|editor| editor.path.clone()) else {
            return;
        };
        self.reveal_in_sidebar(&path);
    }

    pub(crate) fn open_request(&mut self, path: PathBuf) {
        self.selected = Some(path.clone());
        self.runner_active = false;
        self.env_editor_active = false;
        self.reveal_in_sidebar(&path);
        if let Some(index) = self.editors.iter().position(|editor| editor.path == path) {
            self.active_tab = Some(index);
            return;
        }
        let Some(request) = self
            .collection
            .as_ref()
            .and_then(|collection| collection.find(&path))
            .and_then(|item| item.request.clone())
        else {
            return;
        };
        self.editors.push(Editor::new(path, request));
        self.active_tab = Some(self.editors.len() - 1);
    }

    pub(crate) fn open_collection_path(&mut self, path: &Path) {
        if !path.exists() {
            self.set_status(
                trf(
                    "Path not found: {path}",
                    &[("path", &path.display().to_string())],
                ),
                true,
            );
            return;
        }
        match load_collection(path) {
            Ok(collection) => {
                if self
                    .collection
                    .as_ref()
                    .is_some_and(|active| active.root == collection.root)
                {
                    return;
                }
                if self.editors.iter().any(Editor::dirty) {
                    self.pending_collection = Some(collection.root);
                    return;
                }
                self.activate_collection(collection);
            }
            Err(error) => {
                self.pending_request_after_collection = None;
                self.set_status(
                    trf(
                        "Could not open collection: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                )
            }
        }
    }

    fn activate_collection(&mut self, collection: Collection) {
        let root = collection.root.clone();
        let name = collection.name().to_string();
        apicat_core::vars::set_dotenv(apicat_core::dotenv::load_dotenv_files(&root));
        // Kept responses live with the collection, like its cookie jar.
        self.response_history = apicat_core::response_history::ResponseHistory::load(&root);
        let first = all_requests(&collection)
            .first()
            .map(|item| item.path.clone());
        let last_env = self.history.last_environment.clone();
        let env_index = last_env
            .as_ref()
            .and_then(|wanted| {
                collection
                    .environments
                    .iter()
                    .position(|env| &env.name == wanted)
                    .map(|index| index + 1)
            })
            .unwrap_or(0);
        self.collection = Some(collection);
        self.collapsed.clear();
        self.expanded_examples.clear();
        self.search_collapsed.clear();
        self.search_collection_collapsed = false;
        self.collection_collapsed = false;
        if let Some(entry) = self.ui_state.entry(&root) {
            self.collection_collapsed = entry.collection_collapsed;
            self.collapsed = entry
                .collapsed_folders
                .iter()
                .map(|rel| apicat_core::ui_state::abs_path(&root, rel))
                .collect();
        }
        self.editors.clear();
        self.active_tab = None;
        self.selected = None;
        self.env_index = env_index;
        self.environment = self
            .env_index
            .checked_sub(1)
            .and_then(|index| self.collection.as_ref()?.environments.get(index))
            .map(|env| env.name.clone());
        self.history.remember_collection(root);
        let _ = self.history.save();
        if self.settings.open_first_request {
            if let Some(path) = first {
                self.open_request(path);
            }
        }
        if let Some(path) = self.pending_request_after_collection.take() {
            if self
                .collection
                .as_ref()
                .is_some_and(|collection| collection.find(&path).is_some())
            {
                self.open_request(path);
            }
        }
        self.set_status(trf("Opened {name}", &[("name", &name)]), false);
    }

    pub(crate) fn resolve_collection_switch(&mut self, save: bool) {
        let Some(target) = self.pending_collection.clone() else {
            return;
        };
        if save {
            for index in 0..self.editors.len() {
                if self.editors[index].dirty() && !self.save_editor_at(index) {
                    return;
                }
            }
        } else {
            self.editors.clear();
            self.active_tab = None;
            self.selected = None;
        }
        self.pending_collection = None;
        self.open_collection_path(&target);
    }

    pub(crate) fn reload_collection(&mut self) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        match load_collection(&root) {
            Ok(collection) => {
                apicat_core::vars::set_dotenv(apicat_core::dotenv::load_dotenv_files(&root));
                self.collection = Some(collection);
                self.env_index = self.env_index.min(
                    self.collection
                        .as_ref()
                        .map(|collection| collection.environments.len())
                        .unwrap_or(0),
                );
                self.environment = self
                    .env_index
                    .checked_sub(1)
                    .and_then(|index| self.collection.as_ref()?.environments.get(index))
                    .map(|env| env.name.clone());
            }
            Err(error) => self.set_status(
                trf("Reload failed: {error}", &[("error", &error.to_string())]),
                true,
            ),
        }
    }

    pub(crate) fn save_editor_at(&mut self, index: usize) -> bool {
        self.save_editor_at_with(index, false)
    }

    /// Saves the request at `index`; `quiet` keeps an automatic save from
    /// popping a toast, leaving only the status bar note.
    pub(crate) fn save_editor_at_with(&mut self, index: usize, quiet: bool) -> bool {
        let Some(editor) = self.editors.get_mut(index) else {
            return false;
        };
        // The blank row the tables keep at their bottom is not written out.
        let mut request = editor.request.clone();
        crate::request::strip_blank_rows(&mut request);
        match save_request(&editor.path, &request) {
            Ok(()) => {
                // The snapshot follows the saved state, so the automatic
                // save does not see the save itself as an edit.
                editor.snapshot = request;
                editor.dirty = false;
                editor.edited_at = None;
                let name = editor.request.name.clone();
                self.reload_collection();
                if quiet {
                    self.set_status_quiet(tr("Saved automatically"), false);
                } else {
                    self.set_status(trf("Saved {name}", &[("name", &name)]), false);
                }
                true
            }
            Err(error) => {
                self.set_status(
                    trf("Save failed: {error}", &[("error", &error.to_string())]),
                    true,
                );
                false
            }
        }
    }

    pub(crate) fn save_editor(&mut self, ui: &mut Ui<'_>) -> bool {
        match self.active_tab {
            Some(index) => {
                // A transient request has no home yet: saving asks where to
                // keep it, as in the official app.
                if self
                    .editors
                    .get(index)
                    .is_some_and(|editor| editor.transient)
                {
                    self.begin_save_transient(ui);
                    return false;
                }
                self.save_editor_at(index)
            }
            None => false,
        }
    }

    /// Opens the save-transient dialog for the active transient request.
    pub(crate) fn begin_save_transient(&mut self, ui: &mut Ui<'_>) {
        let Some(editor) = self.active_editor() else {
            return;
        };
        self.save_transient_name = editor.request.name.clone();
        self.save_transient_folder = 0;
        ui.open_dialog("save-transient");
    }

    /// The save target folders: the collection root first, then every folder.
    pub(crate) fn folder_options(&self) -> Vec<(PathBuf, String)> {
        fn walk(items: &[Item], out: &mut Vec<(PathBuf, String)>) {
            for item in items {
                if item.is_folder() {
                    out.push((item.path.clone(), item.name.clone()));
                    walk(&item.children, out);
                }
            }
        }
        let mut options = Vec::new();
        if let Some(collection) = &self.collection {
            options.push((collection.root.clone(), collection.name().to_string()));
            walk(&collection.items, &mut options);
        }
        options
    }
}

impl ApicatApp {
    /// Clears the new-item dialog's fields for a fresh request, WebSocket or
    /// folder in `parent`. The dialog shows the name input focused.
    pub(crate) fn reset_new_item(&mut self, parent: PathBuf, kind: usize) {
        self.new_item_parent = parent;
        self.new_item_kind = kind;
        self.new_item_name.clear();
        self.new_item_url.clear();
        self.new_item_method = 0;
        self.new_item_command.clear();
        self.new_item_filename.clear();
        self.new_item_filename_custom = false;
        self.new_item_show_filename = false;
        self.new_item_error.clear();
        self.new_item_error_field = FIELD_NAME;
        self.new_item_focus = true;
    }

    pub(crate) fn begin_new_item(&mut self, folder: bool) {
        let parent = self
            .selected
            .as_ref()
            .and_then(|path| {
                let item = self.collection.as_ref()?.find(path)?;
                if item.is_folder() {
                    Some(item.path.clone())
                } else {
                    item.path.parent().map(Path::to_path_buf)
                }
            })
            .or_else(|| {
                self.collection
                    .as_ref()
                    .map(|collection| collection.root.clone())
            })
            .unwrap_or_else(|| PathBuf::from("."));
        self.reset_new_item(parent, if folder { 1 } else { 0 });
    }

    /// The file or folder name the dialog shows: the display name with the
    /// characters the file system refuses replaced.
    pub(crate) fn synced_file_name(&self) -> String {
        let name = self.new_item_name.trim();
        if name.is_empty() {
            String::new()
        } else {
            sanitize_file_name(name)
        }
    }

    pub(crate) fn create_new_item(&mut self) -> bool {
        let name = self.new_item_name.trim().to_string();
        if name.is_empty() {
            self.new_item_error_field = FIELD_NAME;
            self.new_item_error = tr("Name is required").to_string();
            return false;
        }
        // A request saved as collection.bru or folder.bru would be read as
        // the collection's or folder's own settings file; the create paths
        // refuse the same names for the importers' sake.
        if matches!(
            self.new_item_filename.trim().to_ascii_lowercase().as_str(),
            "collection" | "folder"
        ) {
            self.new_item_error_field = FIELD_FILE_NAME;
            self.new_item_error =
                tr("The file names \"collection\" and \"folder\" are reserved").to_string();
            return false;
        }
        let stem = self.new_item_filename.trim();
        let file_stem = (!stem.is_empty()).then_some(stem);
        let method = METHODS[self.new_item_method.min(METHODS.len() - 1)];
        let result = match self.new_item_kind {
            1 => create_folder_with(&self.new_item_parent, &name, file_stem),
            2 => create_websocket_request_with(
                &self.new_item_parent,
                &name,
                self.new_item_url.trim(),
                file_stem,
            ),
            3 => {
                if self.new_item_command.trim().is_empty() {
                    self.new_item_error_field = FIELD_COMMAND;
                    self.new_item_error = tr("Paste a cURL command").to_string();
                    return false;
                }
                // A command without a URL is a parsing problem the dialog
                // can fix; the errors past it are file system problems the
                // status bar reports.
                if parse_curl(&self.new_item_command).is_none() {
                    self.new_item_error_field = FIELD_COMMAND;
                    self.new_item_error = tr("Invalid cURL command").to_string();
                    return false;
                }
                create_request_from_curl(
                    &self.new_item_parent,
                    &name,
                    &self.new_item_command,
                    file_stem,
                )
            }
            _ => create_request_with(
                &self.new_item_parent,
                &name,
                method,
                self.new_item_url.trim(),
                file_stem,
            ),
        };
        match result {
            Ok(path) => {
                self.reload_collection();
                if self.new_item_kind != 1 {
                    self.open_request(path);
                }
                self.set_status(trf("Created {name}", &[("name", &name)]), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not create item: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }

    /// Runs a saved example: builds a transient request from its request half
    /// and sends it right away, as the official Try button does.
    pub(crate) fn try_example(&mut self, index: usize) {
        let Some(example) = self
            .active_editor()
            .and_then(|editor| editor.request.examples.get(index))
            .cloned()
        else {
            return;
        };
        let _ = std::fs::create_dir_all(&self.transient_dir);
        self.transient_count += 1;
        let name = if example.name.trim().is_empty() {
            format!("Untitled {}", self.transient_count)
        } else {
            example.name.clone()
        };
        let mut file = self
            .transient_dir
            .join(format!("{}.bru", sanitize_file_name(&name)));
        if file.exists() {
            file = self.transient_dir.join(format!(
                "{}-{}.bru",
                sanitize_file_name(&name),
                self.transient_count
            ));
        }
        let method = if example.request.method.trim().is_empty() {
            "GET".to_string()
        } else {
            example.request.method.clone()
        };
        let mut request = Request::new(name, method);
        request.url = example.request.url.clone();
        request.query = example.request.query.clone();
        request.path_params = example.request.path.clone();
        request.headers = example.request.headers.clone();
        match example.request.mode.as_deref() {
            Some("form-urlencoded") => {
                request.body_kind = BodyKind::FormUrlEncoded;
                request.body_form = example.request.body_form.clone();
            }
            Some("multipart-form") => {
                request.body_kind = BodyKind::MultipartForm;
                request.body_form = example.request.body_form.clone();
            }
            Some("file") => {
                request.body_kind = BodyKind::File;
                request.body_form = example.request.body_form.clone();
            }
            Some(token) => {
                request.body_kind = match token {
                    "json" => BodyKind::Json,
                    "xml" => BodyKind::Xml,
                    "sparql" => BodyKind::Sparql,
                    "text" => BodyKind::Text,
                    _ => BodyKind::Text,
                };
                request.body_text = example.request.body_text.clone().unwrap_or_default();
            }
            None => {}
        }
        match save_request(&file, &request) {
            Ok(()) => {}
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not create example request: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                return;
            }
        }
        let mut editor = Editor::new(file.clone(), request);
        editor.transient = true;
        self.editors.push(editor);
        self.active_tab = Some(self.editors.len() - 1);
        self.runner_active = false;
        self.env_editor_active = false;
        self.sync_selection();
        self.auto_send_path = Some(file);
    }

    pub(crate) fn create_new_collection(&mut self) -> bool {
        let name = self.new_collection_name.trim().to_string();
        if name.is_empty() {
            self.set_status(tr("Enter a collection name"), true);
            return false;
        }
        let parent = PathBuf::from(self.new_collection_parent.trim());
        if !parent.exists() {
            self.set_status(
                trf(
                    "Directory does not exist: {path}",
                    &[("path", &parent.display().to_string())],
                ),
                true,
            );
            return false;
        }
        let target = parent.join(&name);
        let result = if self.new_collection_yaml {
            create_collection_with_format(&target, &name, true)
        } else {
            create_collection(&target, &name)
        };
        match result {
            Ok(()) => {
                self.open_collection_path(&target);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not create collection: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }
}

impl ApicatApp {
    /// Follows open editors and the selection when an item moves on disk.
    pub(crate) fn remap_paths(&mut self, old: &Path, new: &Path, is_folder: bool) {
        for editor in &mut self.editors {
            if editor.path == old {
                editor.path = new.to_path_buf();
            } else if is_folder {
                if let Ok(rest) = editor.path.strip_prefix(old) {
                    editor.path = new.join(rest);
                }
            }
        }
        if let Some(selected) = &mut self.selected {
            if selected == old {
                *selected = new.to_path_buf();
            } else if is_folder {
                if let Ok(rest) = selected.strip_prefix(old) {
                    *selected = new.join(rest);
                }
            }
        }
    }

    /// The display name of a tree item, falling back to the file name.
    pub(crate) fn display_name(&self, path: &Path) -> String {
        self.collection
            .as_ref()
            .and_then(|collection| collection.find(path))
            .map(|item| item.name.clone())
            .unwrap_or_else(|| {
                path.file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Item")
                    .to_string()
            })
    }

    /// Runs an importer over the chosen source file, creates the
    /// collection next to the source and opens it.
    pub(crate) fn run_import<F>(&mut self, source: &Path, import: F, what: &str)
    where
        F: FnOnce(&Path, &Path) -> anyhow::Result<PathBuf>,
    {
        let output = source
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        match import(source, &output) {
            Ok(root) => {
                self.open_collection_path(&root);
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not import {what}: {error}",
                        &[("what", what), ("error", &error.to_string())],
                    ),
                    true,
                );
            }
        }
    }

    /// Imports a Postman environment export into the open collection.
    pub(crate) fn import_postman_env(&mut self, source: &Path) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            self.set_status(tr("Open a collection first"), true);
            return;
        };
        match import_postman_environment(source, &root) {
            Ok(path) => {
                let name = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Environment")
                    .to_string();
                self.reload_collection();
                self.set_status(
                    trf("Imported environment {name}", &[("name", &name)]),
                    false,
                );
            }
            Err(error) => self.set_status(
                trf(
                    "Could not import the environment: {error}",
                    &[("error", &error.to_string())],
                ),
                true,
            ),
        }
    }

    /// Where an import with no source file (a URL) creates its collection:
    /// next to the open collection, or in Documents.
    pub(crate) fn import_output_dir(&self) -> PathBuf {
        self.collection
            .as_ref()
            .and_then(|collection| collection.root.parent().map(Path::to_path_buf))
            .or_else(dirs::document_dir)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    /// Validates the URL in the Import from URL dialog and starts the
    /// background download.
    pub(crate) fn start_import_url(&mut self, ui: &mut Ui<'_>) {
        if self.import_url_rx.is_some() {
            self.set_status(tr("An import is already running"), false);
            return;
        }
        let url = self.import_url.trim().to_string();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            self.set_status(tr("Enter an http:// or https:// URL"), true);
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.import_url_rx = Some(rx);
        self.import_url_source = url.clone();
        self.import_url_output = self.import_output_dir();
        ui.close_dialog("import-openapi-url");
        self.set_status(tr("Fetching the specification…"), false);
        let waker = ui.waker();
        std::thread::spawn(move || {
            let result =
                apicat_core::openapi::fetch_document(&url).map_err(|error| format!("{error:#}"));
            let _ = tx.send(result);
            waker.wake();
        });
    }

    /// Polls the URL import download; imports the fetched document on success.
    pub(crate) fn poll_import_url(&mut self) {
        let outcome = self.import_url_rx.as_ref().map(|rx| rx.try_recv());
        match outcome {
            Some(Ok(Ok(text))) => {
                self.import_url_rx = None;
                let output = self.import_url_output.clone();
                let source = self.import_url_source.clone();
                match apicat_core::openapi::import_openapi_text(&text, &source, &output) {
                    Ok(root) => self.open_collection_path(&root),
                    Err(error) => self.set_status(
                        trf(
                            "Could not import the specification: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
                }
            }
            Some(Ok(Err(error))) => {
                self.import_url_rx = None;
                self.set_status(
                    trf(
                        "Could not fetch the specification: {error}",
                        &[("error", &error)],
                    ),
                    true,
                );
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.import_url_rx = None;
                self.set_status(tr("The specification download stopped unexpectedly"), true);
            }
            _ => {}
        }
    }
}

impl ApicatApp {
    /// Applies a rename from the rename dialog.
    pub(crate) fn apply_rename(&mut self) -> bool {
        let Some((path, is_folder)) = self.pending_rename.clone() else {
            return false;
        };
        let name = self.rename_name.trim().to_string();
        if name.is_empty() {
            self.set_status(tr("Enter a new name"), true);
            return false;
        }
        let result = if is_folder {
            rename_folder(&path, &name)
        } else {
            rename_request(&path, &name)
        };
        match result {
            Ok(new_path) => {
                self.reload_collection();
                if is_folder {
                    for editor in &mut self.editors {
                        if editor.path.starts_with(&path) {
                            if let Ok(rest) = editor.path.strip_prefix(&path) {
                                editor.path = new_path.join(rest);
                            }
                        }
                    }
                } else if let Some(editor) =
                    self.editors.iter_mut().find(|editor| editor.path == path)
                {
                    editor.path = new_path.clone();
                    // Keep the open tab's name and baseline in step with the
                    // renamed file, so saving later cannot write the old name
                    // back or mark the tab dirty.
                    editor.request.name = name.clone();
                    editor.snapshot.name = name.clone();
                }
                if self.selected.as_ref() == Some(&path) {
                    self.selected = Some(new_path);
                }
                self.set_status(trf("Renamed to {name}", &[("name", &name)]), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not rename: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }

    /// Applies a delete from the confirm dialog.
    pub(crate) fn apply_delete(&mut self) -> bool {
        let Some((path, is_folder)) = self.pending_delete.clone() else {
            return false;
        };
        let result = if is_folder {
            delete_folder(&path)
        } else {
            delete_request(&path)
        };
        match result {
            Ok(()) => {
                self.reload_collection();
                // Close tabs that pointed at the removed item.
                self.editors.retain(|editor| {
                    !(editor.path == path || (is_folder && editor.path.starts_with(&path)))
                });
                if self.editors.is_empty() {
                    self.active_tab = None;
                } else if let Some(index) = self.active_tab {
                    if index >= self.editors.len() {
                        self.active_tab = Some(self.editors.len() - 1);
                    }
                }
                self.sync_selection();
                self.set_status(tr("Deleted"), false);
                true
            }
            Err(error) => {
                self.set_status(
                    trf(
                        "Could not delete: {error}",
                        &[("error", &error.to_string())],
                    ),
                    true,
                );
                false
            }
        }
    }
}
