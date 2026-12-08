//! Bruno desktop app, built with the CPUI immediate-mode toolkit.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use bruno_core::collection::{
    all_requests, create_collection, create_folder, create_request, load_collection,
    save_environment, save_request,
};
use bruno_core::history::{History, HistoryEntry};
use bruno_core::model::{AuthMode, BodyKind, Collection, Item, ItemKind, KeyValue, Request};
use bruno_core::runner::{run_single, RequestRun, RunOptions};
use cpui::{
    App, AppControl, Color, FileDialog, FileDialogOutcome, IconName, Options, Shortcut, Ui, Waker,
};

const METHODS: [&str; 8] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE",
];
const REQUEST_TABS: [(usize, &str); 8] = [
    (0, "Params"),
    (1, "Headers"),
    (2, "Body"),
    (3, "Auth"),
    (4, "Scripts"),
    (5, "Tests"),
    (6, "Docs"),
    (7, "Settings"),
];
const RESPONSE_TABS: [(usize, &str); 4] =
    [(0, "Body"), (1, "Headers"), (2, "Tests"), (3, "Request")];

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorAction {
    None,
    Save,
    Send,
}

struct Editor {
    path: PathBuf,
    request: Request,
    original: Request,
    tab: usize,
    response_tab: usize,
    response: Option<RequestRun>,
}

impl Editor {
    fn new(path: PathBuf, request: Request) -> Self {
        Self {
            path,
            original: request.clone(),
            request,
            tab: 0,
            response_tab: 0,
            response: None,
        }
    }

    fn dirty(&self) -> bool {
        self.request != self.original
    }
}

struct SendFinished {
    path: PathBuf,
    collection_root: PathBuf,
    collection_name: String,
    environment: Option<String>,
    run: RequestRun,
}

struct BrunoApp {
    history: History,
    collection: Option<Collection>,
    selected: Option<PathBuf>,
    collapsed: HashSet<PathBuf>,
    editor: Option<Editor>,
    search: String,
    split: f32,
    env_index: usize,
    environment: Option<String>,
    sending: bool,
    rx: Option<Receiver<SendFinished>>,
    status: String,
    status_error: bool,
    new_item_kind: usize,
    new_item_name: String,
    new_item_parent: PathBuf,
    new_collection_name: String,
    new_collection_parent: String,
    env_edit_index: usize,
    env_edit_vars: Vec<KeyValue>,
}

impl BrunoApp {
    fn new(initial: Option<PathBuf>) -> Self {
        let history = History::load();
        let mut app = Self {
            history,
            collection: None,
            selected: None,
            collapsed: HashSet::new(),
            editor: None,
            search: String::new(),
            split: 380.0,
            env_index: 0,
            environment: None,
            sending: false,
            rx: None,
            status: "Ready".to_string(),
            status_error: false,
            new_item_kind: 0,
            new_item_name: String::new(),
            new_item_parent: PathBuf::from("."),
            new_collection_name: "My API".to_string(),
            new_collection_parent: std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .display()
                .to_string(),
            env_edit_index: 0,
            env_edit_vars: Vec::new(),
        };
        if let Some(path) = initial {
            app.open_collection_path(&path);
        }
        app
    }

    fn set_status(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.status_error = error;
    }

    fn open_collection_path(&mut self, path: &Path) {
        if !path.exists() {
            self.set_status(format!("Path not found: {}", path.display()), true);
            return;
        }
        match load_collection(path) {
            Ok(collection) => {
                let root = collection.root.clone();
                let name = collection.name().to_string();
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
                self.selected = first;
                self.editor = None;
                self.env_index = env_index;
                self.environment = self
                    .env_index
                    .checked_sub(1)
                    .and_then(|index| self.collection.as_ref()?.environments.get(index))
                    .map(|env| env.name.clone());
                self.history.remember_collection(root);
                let _ = self.history.save();
                self.load_selected();
                self.set_status(format!("Opened {name}"), false);
            }
            Err(error) => self.set_status(format!("Could not open collection: {error}"), true),
        }
    }

    fn reload_collection(&mut self) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        match load_collection(&root) {
            Ok(collection) => {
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
            Err(error) => self.set_status(format!("Reload failed: {error}"), true),
        }
    }

    fn load_selected(&mut self) {
        let Some(path) = self.selected.clone() else {
            self.editor = None;
            return;
        };
        let request = self
            .collection
            .as_ref()
            .and_then(|collection| collection.find(&path))
            .and_then(|item| item.request.clone());
        self.editor = request.map(|request| Editor::new(path, request));
    }

    fn select_path(&mut self, path: PathBuf) {
        if self.selected.as_ref() == Some(&path) {
            return;
        }
        self.selected = Some(path);
        self.load_selected();
    }

    fn save_editor(&mut self) -> bool {
        let Some(editor) = self.editor.as_mut() else {
            return false;
        };
        match save_request(&editor.path, &editor.request) {
            Ok(()) => {
                editor.original = editor.request.clone();
                let name = editor.request.name.clone();
                self.reload_collection();
                self.set_status(format!("Saved {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Save failed: {error}"), true);
                false
            }
        }
    }

    fn send_current(&mut self, waker: Waker) {
        if self.sending {
            return;
        }
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let Some(editor) = self.editor.as_ref() else {
            return;
        };
        let path = editor.path.clone();
        let request = editor.request.clone();
        let environment = self.environment.clone();
        let collection_root = collection.root.clone();
        let collection_name = collection.name().to_string();
        let (sender, receiver) = mpsc::channel();
        self.sending = true;
        self.rx = Some(receiver);
        if let Some(editor) = self.editor.as_mut() {
            editor.response = None;
        }
        self.set_status("Sending request...", false);
        std::thread::spawn(move || {
            let options = RunOptions {
                environment: environment.clone(),
                ..RunOptions::default()
            };
            let run = run_single(
                &collection,
                &path,
                &request,
                environment.as_deref(),
                &[],
                &options,
            );
            let _ = sender.send(SendFinished {
                path,
                collection_root,
                collection_name,
                environment,
                run,
            });
            waker.wake();
        });
    }

    fn poll_send(&mut self) {
        let Some(receiver) = &self.rx else {
            return;
        };
        let result = receiver.try_recv();
        match result {
            Ok(finished) => {
                self.rx = None;
                self.sending = false;
                let same_request = self
                    .editor
                    .as_ref()
                    .is_some_and(|editor| editor.path == finished.path);
                if same_request {
                    if let Some(editor) = self.editor.as_mut() {
                        editor.response = Some(finished.run.clone());
                    }
                }
                let mut entry = HistoryEntry::new(
                    &finished.collection_name,
                    finished.collection_root,
                    &finished.run.name,
                    finished.path.clone(),
                    &finished.run.method,
                    &finished.run.url,
                );
                entry.status = finished.run.status;
                entry.status_text = finished.run.status_text.clone();
                entry.duration_ms = finished.run.duration_ms;
                entry.response_size = finished.run.response_size;
                entry.success = finished.run.success;
                entry.error = finished.run.error.clone();
                entry.environment = finished.environment;
                self.history.push(entry);
                let _ = self.history.save();
                if finished.run.success {
                    self.set_status(
                        format!(
                            "{} {} in {} ms",
                            finished.run.method, finished.run.status_text, finished.run.duration_ms
                        ),
                        false,
                    );
                } else {
                    self.set_status(
                        finished
                            .run
                            .error
                            .clone()
                            .unwrap_or_else(|| "Request failed".to_string()),
                        true,
                    );
                }
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.rx = None;
                self.sending = false;
                self.set_status("Request worker stopped", true);
            }
        }
    }

    fn begin_new_item(&mut self, folder: bool) {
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
        self.new_item_parent = parent;
        self.new_item_kind = if folder { 1 } else { 0 };
        self.new_item_name.clear();
    }

    fn create_new_item(&mut self) -> bool {
        let name = self.new_item_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter a name for the new item", true);
            return false;
        }
        let result = if self.new_item_kind == 1 {
            create_folder(&self.new_item_parent, &name)
        } else {
            create_request(&self.new_item_parent, &name)
        };
        match result {
            Ok(path) => {
                self.reload_collection();
                if self.new_item_kind == 0 {
                    self.select_path(path);
                }
                self.set_status(format!("Created {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not create item: {error}"), true);
                false
            }
        }
    }

    fn create_new_collection(&mut self) -> bool {
        let name = self.new_collection_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter a collection name", true);
            return false;
        }
        let parent = PathBuf::from(self.new_collection_parent.trim());
        if !parent.exists() {
            self.set_status(
                format!("Directory does not exist: {}", parent.display()),
                true,
            );
            return false;
        }
        let target = parent.join(&name);
        match create_collection(&target, &name) {
            Ok(()) => {
                self.open_collection_path(&target);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not create collection: {error}"), true);
                false
            }
        }
    }

    fn begin_env_edit(&mut self) {
        let Some(collection) = &self.collection else {
            return;
        };
        self.env_edit_index = self
            .env_edit_index
            .min(collection.environments.len().saturating_sub(1));
        self.env_edit_vars = collection
            .environments
            .get(self.env_edit_index)
            .map(|env| env.vars.clone())
            .unwrap_or_default();
    }

    fn load_env_edit_vars(&mut self) {
        self.env_edit_vars = self
            .collection
            .as_ref()
            .and_then(|collection| collection.environments.get(self.env_edit_index))
            .map(|env| env.vars.clone())
            .unwrap_or_default();
    }

    fn save_env_edit(&mut self) -> bool {
        let index = self.env_edit_index;
        let vars = self.env_edit_vars.clone();
        let Some(collection) = self.collection.as_mut() else {
            return false;
        };
        let Some(env) = collection.environments.get_mut(index) else {
            return false;
        };
        env.vars = vars;
        match save_environment(env) {
            Ok(()) => {
                let name = env.name.clone();
                self.reload_collection();
                self.set_status(format!("Saved environment {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save environment: {error}"), true);
                false
            }
        }
    }

    fn menu_bar(&mut self, ui: &mut Ui<'_>) {
        ui.menu_bar().children(|ui| {
            ui.menu("File").children(|ui| {
                if ui.menu_item("Open collection...").clicked() {
                    ui.show_file_dialog(
                        "open-collection",
                        FileDialog::open_folder().title("Open Bruno collection"),
                    );
                }
                if ui.menu_item("New collection...").clicked() {
                    ui.open_dialog("new-collection");
                }
                ui.menu_separator();
                if ui.menu_item("New request").clicked() {
                    self.begin_new_item(false);
                    ui.open_dialog("new-item");
                }
                if ui.menu_item("New folder").clicked() {
                    self.begin_new_item(true);
                    ui.open_dialog("new-item");
                }
                ui.menu_separator();
                if ui.menu_item("Save request").clicked() {
                    self.save_editor();
                }
                ui.menu_separator();
                if ui.menu_item("Quit").clicked() {
                    ui.quit();
                }
            });
            ui.menu("View").children(|ui| {
                if ui.menu_item("History").clicked() {
                    ui.open_dialog("history");
                }
                if ui.menu_item("Environments").clicked() {
                    self.begin_env_edit();
                    ui.open_dialog("environments");
                }
            });
            ui.menu("Help").children(|ui| {
                if ui.menu_item("About Bruno").clicked() {
                    ui.open_dialog("about");
                }
            });
        });
    }

    fn welcome(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let recent: Vec<PathBuf> = self.history.recent_collections.clone();
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.column()
                    .w(560)
                    .p(28)
                    .gap(14)
                    .bg(t.surface)
                    .border(1, t.border)
                    .rounded(t.radius_lg)
                    .children(|ui| {
                        ui.title("Bruno");
                        ui.text(
                            "A fast, offline-first API client. Your collection stays plain text.",
                        )
                        .muted();
                        ui.row().gap(8).children(|ui| {
                            if ui
                                .button("Open collection")
                                .primary()
                                .icon(IconName::Folder)
                                .clicked()
                            {
                                ui.show_file_dialog(
                                    "open-collection",
                                    FileDialog::open_folder().title("Open Bruno collection"),
                                );
                            }
                            if ui
                                .button("New collection")
                                .outline()
                                .icon(IconName::Plus)
                                .clicked()
                            {
                                ui.open_dialog("new-collection");
                            }
                        });
                        ui.separator();
                        ui.text("Recent collections").text_sm().muted().font_bold();
                        if recent.is_empty() {
                            ui.text("No collections opened yet.").muted().text_sm();
                        }
                        for path in &recent {
                            let label = path
                                .file_name()
                                .and_then(|name| name.to_str())
                                .unwrap_or("Collection");
                            if ui
                                .button(format_args!("{label}    {}", path.display()))
                                .outline()
                                .w_fill()
                                .clicked()
                            {
                                self.open_collection_path(path);
                            }
                        }
                        ui.text("You can also start the app with a path: bruno <collection>")
                            .text_sm()
                            .muted();
                    });
            });
    }

    fn top_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let collection_name = self
            .collection
            .as_ref()
            .map(|collection| collection.name().to_string())
            .unwrap_or_default();
        let root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.display().to_string())
            .unwrap_or_default();
        let env_names: Vec<String> = self
            .collection
            .as_ref()
            .map(|collection| {
                collection
                    .environments
                    .iter()
                    .map(|env| env.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let mut options: Vec<(usize, String)> = vec![(0, "No environment".to_string())];
        for (index, name) in env_names.iter().enumerate() {
            options.push((index + 1, name.clone()));
        }
        let mut env_changed = false;
        let mut edit_env = false;
        ui.row()
            .w_fill()
            .p(10)
            .gap(10)
            .items_center()
            .bg(t.surface)
            .border(1, t.border)
            .children(|ui| {
                ui.column().gap(0).children(|ui| {
                    ui.text(collection_name).font_bold();
                    ui.text(root).text_sm().muted().truncate();
                });
                ui.spacer();
                ui.text("Environment").text_sm().muted();
                if ui.select(&mut self.env_index, &options).w(190).changed() {
                    env_changed = true;
                }
                if ui
                    .button("Edit")
                    .small()
                    .outline()
                    .icon(IconName::Settings)
                    .clicked()
                {
                    edit_env = true;
                }
                if ui
                    .button("History")
                    .small()
                    .outline()
                    .icon(IconName::History)
                    .clicked()
                {
                    ui.open_dialog("history");
                }
            });
        if env_changed {
            self.environment = self
                .env_index
                .checked_sub(1)
                .and_then(|index| self.collection.as_ref()?.environments.get(index))
                .map(|env| env.name.clone());
            self.history.last_environment = self.environment.clone();
            let _ = self.history.save();
        }
        if edit_env {
            self.begin_env_edit();
            ui.open_dialog("environments");
        }
    }

    fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column()
            .w(260)
            .h_fill()
            .p(8)
            .gap(6)
            .bg(t.muted)
            .border(1, t.border)
            .children(|ui| {
                ui.row().gap(6).children(|ui| {
                    ui.text_input(&mut self.search)
                        .placeholder("Filter requests")
                        .w_fill();
                });
                let items = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.items.clone())
                    .unwrap_or_default();
                let mut selected = self.selected.clone();
                let mut collapsed = std::mem::take(&mut self.collapsed);
                let search = self.search.to_lowercase();
                ui.scroll().h_fill().children(|ui| {
                    if items.is_empty() {
                        ui.text("No requests yet.").muted().text_sm();
                    }
                    for item in &items {
                        if item_matches(item, &search) {
                            render_item(ui, item, 0, &mut collapsed, &mut selected, &search);
                        }
                    }
                });
                self.collapsed = collapsed;
                if selected != self.selected {
                    self.selected = selected;
                    self.load_selected();
                }
                ui.row().w_fill().gap(6).children(|ui| {
                    if ui
                        .button("Request")
                        .small()
                        .outline()
                        .icon(IconName::Plus)
                        .clicked()
                    {
                        self.begin_new_item(false);
                        ui.open_dialog("new-item");
                    }
                    if ui
                        .button("Folder")
                        .small()
                        .outline()
                        .icon(IconName::Plus)
                        .clicked()
                    {
                        self.begin_new_item(true);
                        ui.open_dialog("new-item");
                    }
                });
            });
    }

    fn main_panel(&mut self, ui: &mut Ui<'_>) {
        if self.editor.is_none() {
            self.empty_state(ui);
            return;
        }
        let mut action = EditorAction::None;
        let sending = self.sending;
        let split = &mut self.split;
        if let Some(editor) = self.editor.as_mut() {
            ui.resizable(split)
                .vertical()
                .min(240)
                .max(650)
                .first(|ui| {
                    action = request_panel(ui, editor);
                })
                .second(|ui| {
                    response_panel(ui, editor, sending);
                });
        }
        match action {
            EditorAction::Save => {
                self.save_editor();
            }
            EditorAction::Send => {
                let waker = ui.waker();
                self.send_current(waker);
            }
            EditorAction::None => {}
        }
    }

    fn empty_state(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column()
            .w_fill()
            .h_fill()
            .items_center()
            .justify_center()
            .children(|ui| {
                ui.icon(IconName::File)
                    .size(36)
                    .text_color(t.muted_foreground);
                ui.text("Select a request from the sidebar").muted();
                ui.text("or create one with the Request button.")
                    .text_sm()
                    .muted();
            });
    }

    fn status_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let color = if self.status_error {
            t.danger
        } else {
            t.muted_foreground
        };
        let status = self.status.clone();
        let count = self
            .collection
            .as_ref()
            .map(|collection| all_requests(collection).len())
            .unwrap_or(0);
        ui.row()
            .w_fill()
            .px(10)
            .py(5)
            .gap(8)
            .bg(t.surface)
            .border(1, t.border)
            .children(|ui| {
                ui.text(status).text_sm().text_color(color).truncate();
                ui.spacer();
                if self.sending {
                    ui.text("Sending...").text_sm().muted();
                }
                if self.collection.is_some() {
                    ui.text(format_args!("{count} requests")).text_sm().muted();
                }
            });
    }

    fn dialogs(&mut self, ui: &mut Ui<'_>) {
        self.new_item_dialog(ui);
        self.new_collection_dialog(ui);
        self.environments_dialog(ui);
        self.history_sheet(ui);
        ui.dialog("about").title("About Bruno").children(|ui| {
            ui.text("Bruno for Rust").font_bold();
            ui.text("A CPUI desktop client with a .bru compatible core and a CLI.")
                .muted();
            ui.text(format_args!("Version {}", env!("CARGO_PKG_VERSION")))
                .text_sm()
                .muted();
            if ui.button("Close").outline().clicked() {
                ui.close_dialog("about");
            }
        });
    }

    fn new_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-item") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        let title = if self.new_item_kind == 1 {
            "New folder"
        } else {
            "New request"
        };
        ui.dialog("new-item").title(title).children(|ui| {
            ui.tabs(
                &mut self.new_item_kind,
                &[(0usize, "Request"), (1, "Folder")],
            );
            ui.text_input(&mut self.new_item_name).placeholder("Name");
            ui.text(format_args!("in {}", self.new_item_parent.display()))
                .text_sm()
                .muted();
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button("Cancel").outline().clicked() {
                    cancel = true;
                }
                if ui.button("Create").primary().clicked() {
                    create = true;
                }
            });
        });
        if cancel {
            ui.close_dialog("new-item");
        }
        if create && self.create_new_item() {
            ui.close_dialog("new-item");
        }
    }

    fn new_collection_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-collection") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        ui.dialog("new-collection")
            .title("New collection")
            .children(|ui| {
                ui.text("Name").text_sm().muted();
                ui.text_input(&mut self.new_collection_name).w_fill();
                ui.text("Parent folder").text_sm().muted();
                ui.text_input(&mut self.new_collection_parent).w_fill();
                let target = PathBuf::from(self.new_collection_parent.trim())
                    .join(self.new_collection_name.trim());
                ui.text(format_args!("Will create {}", target.display()))
                    .text_sm()
                    .muted();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button("Cancel").outline().clicked() {
                        cancel = true;
                    }
                    if ui.button("Create").primary().clicked() {
                        create = true;
                    }
                });
            });
        if cancel {
            ui.close_dialog("new-collection");
        }
        if create && self.create_new_collection() {
            ui.close_dialog("new-collection");
        }
    }

    fn environments_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("environments") {
            return;
        }
        let names: Vec<String> = self
            .collection
            .as_ref()
            .map(|collection| {
                collection
                    .environments
                    .iter()
                    .map(|env| env.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        if names.is_empty() {
            ui.dialog("environments")
                .title("Environments")
                .children(|ui| {
                    ui.text("No environments found. Add a file to the environments folder.")
                        .muted();
                    if ui.button("Close").outline().clicked() {
                        ui.close_dialog("environments");
                    }
                });
            return;
        }
        self.env_edit_index = self.env_edit_index.min(names.len() - 1);
        let mut options: Vec<(usize, String)> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            options.push((index, name.clone()));
        }
        let mut switched = false;
        let mut save = false;
        let mut cancel = false;
        ui.dialog("environments")
            .title("Environment variables")
            .children(|ui| {
                if ui
                    .select(&mut self.env_edit_index, &options)
                    .w_fill()
                    .changed()
                {
                    switched = true;
                }
                kv_editor(ui, &mut self.env_edit_vars, "Variable", "Value");
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button("Cancel").outline().clicked() {
                        cancel = true;
                    }
                    if ui.button("Save").primary().icon(IconName::Save).clicked() {
                        save = true;
                    }
                });
            });
        if switched {
            self.load_env_edit_vars();
        }
        if cancel {
            ui.close_dialog("environments");
        }
        if save && self.save_env_edit() {
            ui.close_dialog("environments");
        }
    }

    fn history_sheet(&mut self, ui: &mut Ui<'_>) {
        let mut chosen: Option<usize> = None;
        let entries = &self.history.entries;
        ui.sheet("history").title("History").children(|ui| {
            if entries.is_empty() {
                ui.text("No requests sent yet.").muted();
                return;
            }
            ui.scroll().h_fill().children(|ui| {
                for (index, entry) in entries.iter().take(100).enumerate() {
                    let t = ui.theme();
                    let (_, response) = ui
                        .row()
                        .w_fill()
                        .p(6)
                        .gap(8)
                        .items_center()
                        .rounded(t.radius_sm)
                        .hover(|style| style.bg(t.muted))
                        .children_with_response(|ui| {
                            ui.text(entry.method.clone())
                                .mono()
                                .font_bold()
                                .text_color(method_color(&t, &entry.method));
                            ui.column().gap(1).children(|ui| {
                                ui.text(entry.request_name.clone()).font_bold();
                                ui.text(entry.url.clone()).text_sm().muted().truncate();
                            });
                            ui.spacer();
                            let (label, color) = match entry.status {
                                Some(status) if (200..300).contains(&status) => {
                                    (format!("{status} {}", entry.status_text), t.success)
                                }
                                Some(status) => {
                                    (format!("{status} {}", entry.status_text), t.danger)
                                }
                                None => ("error".to_string(), t.danger),
                            };
                            ui.text(label).text_sm().text_color(color);
                        });
                    if response.clicked() {
                        chosen = Some(index);
                    }
                }
            });
        });
        if let Some(index) = chosen {
            if let Some(entry) = self.history.entries.get(index) {
                let root = entry.collection_root.clone();
                let request_path = entry.request_path.clone();
                ui.close_dialog("history");
                self.open_collection_path(&root);
                if self
                    .collection
                    .as_ref()
                    .is_some_and(|collection| collection.find(&request_path).is_some())
                {
                    self.select_path(request_path);
                }
            }
        }
    }
}

impl App for BrunoApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll_send();
        if let Some(outcome) = ui.file_dialog_outcome("open-collection") {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(path) = paths.first().cloned() {
                        self.open_collection_path(&path);
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.set_status("System file dialog is not available on this platform", true);
                }
                FileDialogOutcome::Cancelled => {}
                _ => {}
            }
        }
        if ui.shortcut_pressed(Shortcut::command('s')) {
            self.save_editor();
        }
        if ui.shortcut_pressed(Shortcut::command('n')) {
            if self.collection.is_some() {
                self.begin_new_item(false);
                ui.open_dialog("new-item");
            }
        }

        let t = ui.theme();
        ui.column()
            .w_fill()
            .h_fill()
            .bg(t.background)
            .children(|ui| {
                self.menu_bar(ui);
                if self.collection.is_some() {
                    self.top_bar(ui);
                    ui.row().w_fill().h_fill().children(|ui| {
                        self.sidebar(ui);
                        ui.column().w_fill().h_fill().children(|ui| {
                            self.main_panel(ui);
                        });
                    });
                } else {
                    self.welcome(ui);
                }
                self.status_bar(ui);
            });
        self.dialogs(ui);
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.poll_send();
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

fn item_matches(item: &Item, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    item.name.to_lowercase().contains(query)
        || item.children.iter().any(|child| item_matches(child, query))
}

fn render_item(
    ui: &mut Ui<'_>,
    item: &Item,
    depth: usize,
    collapsed: &mut HashSet<PathBuf>,
    selected: &mut Option<PathBuf>,
    search: &str,
) {
    let t = ui.theme();
    let indent = depth as f32 * 12.0;
    let is_selected = selected.as_ref() == Some(&item.path);
    if item.kind == ItemKind::Folder {
        let open = !collapsed.contains(&item.path);
        let (_, response) = ui
            .row()
            .w_fill()
            .pl(indent)
            .p(4)
            .gap(4)
            .items_center()
            .rounded(t.radius_sm)
            .when(is_selected, |row| row.bg(t.selection))
            .children_with_response(|ui| {
                ui.icon(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .size(12)
                .text_color(t.muted_foreground);
                ui.icon(IconName::Folder).size(14).text_color(t.accent);
                ui.text(item.name.clone()).font_bold().truncate();
                ui.spacer();
                ui.text(format_args!("{}", item.children.len()))
                    .text_sm()
                    .muted();
            });
        if response.clicked() {
            if !collapsed.remove(&item.path) {
                collapsed.insert(item.path.clone());
            }
        }
        if open {
            for child in &item.children {
                if item_matches(child, search) {
                    render_item(ui, child, depth + 1, collapsed, selected, search);
                }
            }
        }
    } else {
        let method = item
            .request
            .as_ref()
            .map(|request| request.method.clone())
            .unwrap_or_else(|| "GET".to_string());
        let (_, response) = ui
            .row()
            .w_fill()
            .pl(indent + 16.0)
            .p(4)
            .gap(6)
            .items_center()
            .rounded(t.radius_sm)
            .when(is_selected, |row| row.bg(t.selection))
            .hover(|row| row.bg(t.surface))
            .children_with_response(|ui| {
                ui.text(method.clone())
                    .text_sm()
                    .mono()
                    .font_bold()
                    .text_color(method_color(&t, &method));
                ui.text(item.name.clone()).truncate();
            });
        if response.clicked() {
            *selected = Some(item.path.clone());
        }
    }
}

fn method_color(theme: &cpui::Theme, method: &str) -> Color {
    match method.to_ascii_uppercase().as_str() {
        "GET" => theme.success,
        "POST" => theme.warning,
        "PUT" | "PATCH" => theme.accent,
        "DELETE" => theme.danger,
        _ => theme.muted_foreground,
    }
}

fn kv_editor(ui: &mut Ui<'_>, rows: &mut Vec<KeyValue>, key_hint: &str, value_hint: &str) {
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
                .button("Delete")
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
            .button("Add row")
            .small()
            .outline()
            .icon(IconName::Plus)
            .clicked()
        {
            rows.push(KeyValue::new("", ""));
        }
    });
}

fn auth_value_mut<'a>(request: &'a mut Request, key: &str) -> &'a mut String {
    let index = request
        .auth_fields
        .iter()
        .position(|field| field.key.eq_ignore_ascii_case(key));
    let index = match index {
        Some(index) => index,
        None => {
            request.auth_fields.push(KeyValue::new(key, ""));
            request.auth_fields.len() - 1
        }
    };
    &mut request.auth_fields[index].value
}

fn request_panel(ui: &mut Ui<'_>, editor: &mut Editor) -> EditorAction {
    let mut action = EditorAction::None;
    ui.column().w_fill().h_fill().gap(8).p(10).children(|ui| {
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let method_index = METHODS
                .iter()
                .position(|method| method.eq_ignore_ascii_case(&editor.request.method))
                .unwrap_or(0);
            let mut index = method_index;
            let labels: Vec<(usize, &str)> = METHODS
                .iter()
                .enumerate()
                .map(|(index, method)| (index, *method))
                .collect();
            if ui.select(&mut index, &labels).w(112).changed() {
                editor.request.method = METHODS[index].to_string();
            }
            let url = ui
                .text_input(&mut editor.request.url)
                .placeholder("https://api.example.com/users")
                .w_fill();
            let submitted = url.submitted();
            if ui
                .button(if editor.dirty() { "Save *" } else { "Save" })
                .small()
                .outline()
                .icon(IconName::Save)
                .clicked()
            {
                action = EditorAction::Save;
            }
            if ui
                .button(if editor.dirty() { "Send *" } else { "Send" })
                .primary()
                .icon(IconName::Send)
                .clicked()
                || submitted
            {
                action = EditorAction::Send;
            }
        });
        ui.tabs(&mut editor.tab, &REQUEST_TABS).line();
        ui.scroll().h_fill().children(|ui| match editor.tab {
            0 => {
                ui.text("Query parameters").text_sm().muted().font_bold();
                kv_editor(ui, &mut editor.request.query, "Key", "Value");
                ui.separator();
                ui.text("Path parameters").text_sm().muted().font_bold();
                kv_editor(ui, &mut editor.request.path_params, "Name", "Value");
            }
            1 => {
                ui.text("Headers").text_sm().muted().font_bold();
                kv_editor(ui, &mut editor.request.headers, "Header", "Value");
            }
            2 => body_tab(ui, editor),
            3 => auth_tab(ui, editor),
            4 => {
                ui.text("Pre-request variables")
                    .text_sm()
                    .muted()
                    .font_bold();
                kv_editor(ui, &mut editor.request.vars_pre, "Variable", "Value");
                ui.text("Pre-request script").text_sm().muted().font_bold();
                ui.text_input(&mut editor.request.script_pre)
                    .multiline(8)
                    .w_fill();
                ui.separator();
                ui.text("Post-response variables")
                    .text_sm()
                    .muted()
                    .font_bold();
                kv_editor(ui, &mut editor.request.vars_post, "Variable", "Value");
                ui.text("Post-response script")
                    .text_sm()
                    .muted()
                    .font_bold();
                ui.text_input(&mut editor.request.script_post)
                    .multiline(8)
                    .w_fill();
            }
            5 => {
                ui.text("Assertions").text_sm().muted().font_bold();
                ui.text(
                    "Examples: res.status: eq 200, res.body.id: eq 1, res.body.name: contains bob",
                )
                .text_sm()
                .muted();
                kv_editor(
                    ui,
                    &mut editor.request.asserts,
                    "Expression",
                    "Operator value",
                );
                ui.separator();
                ui.text("Tests").text_sm().muted().font_bold();
                ui.text_input(&mut editor.request.tests)
                    .multiline(14)
                    .w_fill();
            }
            6 => {
                ui.text("Documentation").text_sm().muted().font_bold();
                ui.text_input(&mut editor.request.docs)
                    .multiline(16)
                    .w_fill();
            }
            _ => settings_tab(ui, editor),
        });
    });
    action
}

fn body_tab(ui: &mut Ui<'_>, editor: &mut Editor) {
    let labels: Vec<(usize, &str)> = BodyKind::ALL
        .iter()
        .enumerate()
        .map(|(index, kind)| (index, kind.label()))
        .collect();
    let mut index = BodyKind::ALL
        .iter()
        .position(|kind| *kind == editor.request.body_kind)
        .unwrap_or(0);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("Body").text_sm().muted().font_bold();
        if ui.select(&mut index, &labels).w(190).changed() {
            editor.request.body_kind = BodyKind::ALL[index];
        }
        if editor.request.body_kind == BodyKind::Json {
            if ui.button("Format JSON").small().outline().clicked() {
                if let Ok(value) =
                    serde_json::from_str::<serde_json::Value>(&editor.request.body_text)
                {
                    if let Ok(pretty) = serde_json::to_string_pretty(&value) {
                        editor.request.body_text = pretty;
                    }
                }
            }
        }
    });
    match editor.request.body_kind {
        BodyKind::None => {
            ui.text("This request has no body.").muted().text_sm();
        }
        BodyKind::Json | BodyKind::Text | BodyKind::Xml | BodyKind::Sparql | BodyKind::Graphql => {
            if editor.request.body_kind == BodyKind::Graphql {
                ui.text("GraphQL query").text_sm().muted();
            }
            ui.text_input(&mut editor.request.body_text)
                .multiline(16)
                .w_fill();
            if editor.request.body_kind == BodyKind::Graphql {
                ui.text("GraphQL variables (JSON)").text_sm().muted();
                ui.text_input(&mut editor.request.graphql_vars)
                    .multiline(6)
                    .w_fill();
            }
        }
        BodyKind::FormUrlEncoded | BodyKind::MultipartForm => {
            ui.text("Form fields").text_sm().muted().font_bold();
            kv_editor(ui, &mut editor.request.body_form, "Field", "Value");
        }
        BodyKind::File => {
            ui.text("File path").text_sm().muted().font_bold();
            kv_editor(ui, &mut editor.request.body_form, "File", "Path");
        }
    }
}

fn auth_tab(ui: &mut Ui<'_>, editor: &mut Editor) {
    let modes = AuthMode::BASIC_MODES;
    let labels: Vec<(usize, &str)> = modes
        .iter()
        .enumerate()
        .map(|(index, mode)| (index, mode.label()))
        .collect();
    let mut index = modes
        .iter()
        .position(|mode| *mode == editor.request.auth_mode)
        .unwrap_or(0);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text("Auth").text_sm().muted().font_bold();
        if ui.select(&mut index, &labels).w(200).changed() {
            editor.request.auth_mode = modes[index];
        }
    });
    ui.separator();
    match editor.request.auth_mode {
        AuthMode::None => {
            ui.text("No authentication is added by this request.")
                .muted()
                .text_sm();
        }
        AuthMode::Inherit => {
            ui.text("Uses the auth configured on the parent folder or collection.")
                .muted()
                .text_sm();
        }
        AuthMode::Basic => {
            ui.text("Username").text_sm().muted();
            ui.text_input(auth_value_mut(&mut editor.request, "username"))
                .w_fill();
            ui.text("Password").text_sm().muted();
            ui.text_input(auth_value_mut(&mut editor.request, "password"))
                .password()
                .w_fill();
        }
        AuthMode::Bearer => {
            ui.text("Token").text_sm().muted();
            ui.text_input(auth_value_mut(&mut editor.request, "token"))
                .password()
                .w_fill();
        }
        AuthMode::ApiKey => {
            ui.text("Key").text_sm().muted();
            ui.text_input(auth_value_mut(&mut editor.request, "key"))
                .w_fill();
            ui.text("Value").text_sm().muted();
            ui.text_input(auth_value_mut(&mut editor.request, "value"))
                .password()
                .w_fill();
            ui.text("Placement").text_sm().muted();
            let mut placement = if editor
                .request
                .auth_field("placement")
                .eq_ignore_ascii_case("queryparams")
            {
                1
            } else {
                0
            };
            if ui
                .select(
                    &mut placement,
                    &[(0usize, "Header"), (1, "Query parameters")],
                )
                .w_fill()
                .changed()
            {
                editor.request.set_auth_field(
                    "placement",
                    if placement == 1 {
                        "queryparams"
                    } else {
                        "header"
                    },
                );
            }
        }
        _ => {
            ui.text("This auth mode is not supported by the Rust core yet.")
                .muted();
        }
    }
}

fn settings_tab(ui: &mut Ui<'_>, editor: &mut Editor) {
    let t = ui.theme();
    ui.text("Request settings").text_sm().muted().font_bold();
    let mut follow = editor.request.follow_redirects.unwrap_or(true);
    if ui.checkbox(&mut follow, "Follow redirects").changed() {
        editor.request.follow_redirects = Some(follow);
    }
    let mut verify = editor.request.verify_tls.unwrap_or(true);
    if ui.checkbox(&mut verify, "Verify TLS certificate").changed() {
        editor.request.verify_tls = Some(verify);
    }
    let mut encode = editor.request.encode_url.unwrap_or(false);
    if ui.checkbox(&mut encode, "Encode URL").changed() {
        editor.request.encode_url = Some(encode);
    }
    ui.row().gap(8).items_center().children(|ui| {
        ui.text("Timeout (ms)").text_sm().muted();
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
            editor.request.timeout_ms = timeout.trim().parse().ok().filter(|value| *value > 0);
        }
    });
    ui.separator();
    ui.text(format_args!("File: {}", editor.path.display()))
        .text_sm()
        .muted();
    ui.text(format_args!(
        "Body kind: {}",
        editor.request.body_kind.label()
    ))
    .text_sm()
    .muted();
    ui.text(format_args!("Auth: {}", editor.request.auth_mode.label()))
        .text_sm()
        .muted()
        .text_color(t.muted_foreground);
}

fn response_panel(ui: &mut Ui<'_>, editor: &mut Editor, sending: bool) {
    let t = ui.theme();
    ui.column()
        .w_fill()
        .h_fill()
        .p(10)
        .gap(6)
        .bg(t.surface)
        .children(|ui| {
            let response_tab = &mut editor.response_tab;
            let response = editor.response.as_ref();
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text("Response").font_bold();
                if sending {
                    ui.text("Sending...").text_sm().muted();
                }
                if let Some(run) = response {
                    if let Some(status) = run.status {
                        let color = if (200..300).contains(&status) {
                            t.success
                        } else if (400..500).contains(&status) {
                            t.warning
                        } else {
                            t.danger
                        };
                        ui.text(format_args!("{status} {}", run.status_text))
                            .mono()
                            .font_bold()
                            .text_color(color);
                    }
                    ui.text(format_args!("{} ms", run.duration_ms))
                        .text_sm()
                        .muted();
                    ui.text(human_size(run.response_size)).text_sm().muted();
                }
                ui.spacer();
            });
            if let Some(run) = response {
                ui.tabs(response_tab, &RESPONSE_TABS).line();
                ui.scroll().h_fill().children(|ui| match *response_tab {
                    0 => response_body(ui, run),
                    1 => response_headers(ui, run),
                    2 => response_tests(ui, run),
                    _ => response_request(ui, run),
                });
            } else {
                ui.text("No response yet. Press Send to make a request.")
                    .muted()
                    .text_sm();
            }
        });
}

fn response_body(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if let Some(error) = &run.error {
        ui.text(error).text_color(t.danger);
        ui.separator();
    }
    if let Some(response) = &run.response {
        let body = response.pretty_body();
        if body.trim().is_empty() {
            ui.text("(empty response body)").muted().text_sm();
        } else {
            ui.text(truncate_for_display(&body))
                .mono()
                .text_sm()
                .selectable();
        }
    }
}

fn response_headers(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if let Some(response) = &run.response {
        if response.headers.is_empty() {
            ui.text("(no headers)").muted().text_sm();
        }
        for (name, value) in &response.headers {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text(name.clone())
                    .mono()
                    .text_sm()
                    .font_bold()
                    .text_color(t.muted_foreground)
                    .w(220);
                ui.text(value.clone()).mono().text_sm().selectable();
            });
        }
    }
}

fn response_tests(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if run.assertions.is_empty() && run.tests.is_empty() {
        ui.text("No assertions or tests in this request.")
            .muted()
            .text_sm();
    }
    for assertion in &run.assertions {
        let color = if assertion.passed {
            t.success
        } else {
            t.danger
        };
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(if assertion.passed { "PASS" } else { "FAIL" })
                .mono()
                .text_sm()
                .text_color(color);
            ui.text(format_args!("{} = {}", assertion.name, assertion.expected))
                .mono();
        });
        if let Some(error) = &assertion.error {
            ui.text(error).text_sm().text_color(color);
        }
    }
    for test in &run.tests {
        let color = if test.passed { t.success } else { t.danger };
        ui.row().w_fill().gap(8).children(|ui| {
            ui.text(if test.passed { "PASS" } else { "FAIL" })
                .mono()
                .text_sm()
                .text_color(color);
            ui.text(test.name.clone());
        });
        if let Some(error) = &test.error {
            ui.text(error).text_sm().text_color(color);
        }
    }
    if !run.logs.is_empty() {
        ui.separator();
        ui.text("Logs").text_sm().muted().font_bold();
        for log in &run.logs {
            ui.text(log.clone()).mono().text_sm().selectable();
        }
    }
}

fn response_request(ui: &mut Ui<'_>, run: &RequestRun) {
    ui.text(format_args!("{} {}", run.method, run.url))
        .mono()
        .font_bold();
    ui.separator();
    ui.text("Headers").text_sm().muted().font_bold();
    for (name, value) in &run.sent_headers {
        ui.text(format_args!("{name}: {value}"))
            .mono()
            .text_sm()
            .selectable();
    }
    if !run.sent_body.trim().is_empty() {
        ui.separator();
        ui.text("Body").text_sm().muted().font_bold();
        ui.text(truncate_for_display(&run.sent_body))
            .mono()
            .text_sm()
            .selectable();
    }
}

fn truncate_for_display(text: &str) -> String {
    const LIMIT: usize = 120_000;
    if text.len() <= LIMIT {
        return text.to_string();
    }
    let mut end = LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}\n\n... response truncated for display ...", &text[..end])
}

fn human_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.2} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn main() -> Result<(), cpui::Error> {
    let initial = std::env::args().nth(1).map(PathBuf::from);
    cpui::run(
        Options::new("Bruno").size(1280, 820),
        BrunoApp::new(initial),
    )
}
