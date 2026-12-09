//! Bruno desktop app, built with the CPUI immediate-mode toolkit.
//!
//! Layout follows the official Bruno app: a frameless title bar, a collection
//! sidebar, request tabs, a request/response split pane and a status bar.
// The desktop app opens without a console window in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::collections::HashSet;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use bruno_core::collection::{
    all_requests, create_collection, create_environment, create_folder, create_request,
    delete_environment, delete_folder, delete_request, duplicate_request, load_collection,
    rename_collection, rename_environment, rename_folder, rename_request, save_collection_config,
    save_defaults, save_environment, save_item_seq, save_request,
};
use bruno_core::cookies;
use bruno_core::git;
use bruno_core::graphql::{GqlField, GqlSchema};
use bruno_core::highlight;
use bruno_core::history::{History, HistoryEntry};
use bruno_core::http::HttpResponse;
use bruno_core::model::{
    AuthMode, BodyKind, ClientCertificate, ClientCertificateSettings, Collection, Item, ItemKind,
    KeyValue, ProxyConfig, Request, RequestDefaults,
};
use bruno_core::openapi::import_openapi;
use bruno_core::postman::import_postman;
use bruno_core::runner::{run_path, run_single, RequestRun, RunOptions, RunSummary};
use bruno_core::search::search;
use bruno_core::settings::{AppearanceMode, Settings, UiLanguage};
use bruno_core::sse::SseEvent;
mod i18n;
use bruno_core::theme::{
    create_theme_file, entries as theme_entries, import_vscode, themes_dir, ResolvedColors,
    ThemeSet,
};
use cpui::{
    App, AppControl, Appearance, Color, FileDialog, FileDialogOutcome, IconName, Key, Options,
    Response, Shortcut, Theme, Ui, Waker,
};
use i18n::tr;

const METHODS: [&str; 8] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE",
];
/// Tab order mirrors the official request pane: Params, Body, Headers, Auth,
/// Vars, Script, Assert, Tests, Docs, App, Settings. The App tab is a
/// placeholder until the official app-preview feature is implemented.
/// Counts folders recursively for the collection overview.
fn count_folders(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|item| item.is_folder())
        .map(|item| 1 + count_folders(&item.children))
        .sum()
}

/// A tab strip that scrolls horizontally instead of clipping when the window
/// is too narrow to fit every tab.
fn scrollable_tabs<'u, 'a, V: PartialEq + Clone, T: Display>(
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

fn request_tabs() -> Vec<(usize, String)> {
    [
        (0, "Params"),
        (1, tr("Body")),
        (2, tr("Headers")),
        (3, tr("Auth")),
        (4, tr("Vars")),
        (5, tr("Script")),
        (6, tr("Assert")),
        (7, tr("Tests")),
        (8, tr("Docs")),
        (9, tr("App")),
        (10, tr("Settings")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect()
}
/// Response tabs mirror the official pane: Response, Headers, Timeline, Tests.
/// Streams add an Events tab and GraphQL requests a Schema tab.
fn response_tabs(has_events: bool, has_schema: bool) -> Vec<(usize, String)> {
    let mut tabs: Vec<(usize, String)> = [
        (0, tr("Response")),
        (1, tr("Headers")),
        (2, tr("Timeline")),
        (3, tr("Tests")),
    ]
    .into_iter()
    .map(|(index, label)| (index, label.to_string()))
    .collect();
    if has_events {
        tabs.push((4, tr("Events").to_string()));
    }
    if has_schema {
        tabs.push((5, tr("Schema").to_string()));
    }
    tabs
}

fn prefs_tabs() -> Vec<(usize, String)> {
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

/// (shortcut, description) shown in the preferences key bindings tab.
fn keybindings() -> Vec<(&'static str, String)> {
    [
        ("Ctrl+S", tr("Save the current request")),
        ("Ctrl+N", tr("New request")),
        ("Ctrl+Enter", tr("Send the current request")),
        ("Ctrl+W", tr("Close the current tab")),
        ("Ctrl+Tab", tr("Next tab")),
        ("Ctrl+Shift+Tab", tr("Previous tab")),
        ("Ctrl+,", tr("Open preferences")),
        ("Ctrl+Shift+F", tr("Global search")),
    ]
    .into_iter()
    .map(|(key, text)| (key, text.to_string()))
    .collect()
}

/// The original Bruno dog logo, embedded for the title bar and window icon.
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

const TITLE_BAR_HEIGHT: f32 = 36.0;
const SIDEBAR_WIDTH: f32 = 260.0;
const TAB_BAR_HEIGHT: f32 = 36.0;
const TAB_WIDTH: f32 = 184.0;
const STATUS_BAR_HEIGHT: f32 = 26.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorAction {
    None,
    Save,
    Send,
    /// The user asked to cancel the running request.
    Cancel,
}

/// An action requested from the response pane.
enum ResponseAction {
    None,
    /// Save the response body to a file chosen by the user.
    Download(String),
}

/// An action requested from the sidebar tree by a click or a context menu.
enum SidebarAction {
    NewRequest(PathBuf),
    NewFolder(PathBuf),
    Toggle(PathBuf),
    Rename(PathBuf, bool),
    Duplicate(PathBuf),
    Delete(PathBuf, bool),
    FolderSettings(PathBuf),
    RunFolder(PathBuf),
}

/// Which collection item the settings dialog is editing.
#[derive(Clone)]
enum SettingsTarget {
    Collection,
    Folder(PathBuf),
}

/// Tabs of the collection and folder settings dialogs.
fn settings_tabs(is_collection: bool) -> Vec<(usize, String)> {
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
enum TabAction {
    Activate(usize),
    Close(usize),
    CloseOthers(usize),
    CloseAll,
    CloseRunner,
}

struct Editor {
    path: PathBuf,
    request: Request,
    original: Request,
    tab: usize,
    response_tab: usize,
    response_search: String,
    response: Option<RequestRun>,
    /// Server-sent events received while the request is streaming.
    events: Vec<SseEvent>,
    /// GraphQL schema from introspection, after a successful send.
    gql_schema: Option<GqlSchema>,
    gql_schema_error: Option<String>,
    gql_schema_search: String,
    /// Syntax highlighting for the response body.
    response_highlight: bool,
    /// The decoded bitmap when the response body is an image.
    response_image: Option<cpui::Bitmap>,
}

impl Editor {
    fn new(path: PathBuf, request: Request) -> Self {
        Self {
            path,
            original: request.clone(),
            request,
            tab: 0,
            response_tab: 0,
            response_search: String::new(),
            response: None,
            events: Vec::new(),
            gql_schema: None,
            gql_schema_error: None,
            gql_schema_search: String::new(),
            response_highlight: true,
            response_image: None,
        }
    }

    fn dirty(&self) -> bool {
        self.request != self.original
    }
}

enum SendMessage {
    /// A streamed server-sent event.
    Event { path: PathBuf, event: SseEvent },
    /// The request finished.
    Done {
        path: PathBuf,
        collection_root: PathBuf,
        collection_name: String,
        environment: Option<String>,
        /// The introspected GraphQL schema, when the request was GraphQL.
        schema: Option<GqlSchema>,
        schema_error: Option<String>,
        run: Box<RequestRun>,
    },
}

/// A collection/folder run shown in the Runner tab.
struct RunnerState {
    target: PathBuf,
    label: String,
    environment: Option<String>,
    running: bool,
    /// Shared with the run so the remaining requests can be aborted.
    cancel_flag: Option<Arc<AtomicBool>>,
    summary: Option<RunSummary>,
    error: Option<String>,
}

struct BrunoApp {
    logo: cpui::Bitmap,
    history: History,
    collection: Option<Collection>,
    selected: Option<PathBuf>,
    collapsed: HashSet<PathBuf>,
    editors: Vec<Editor>,
    active_tab: Option<usize>,
    search: String,
    split_horizontal: f32,
    split_vertical: f32,
    layout_horizontal: bool,
    settings: Settings,
    applied_appearance: Option<AppearanceMode>,
    theme_set: ThemeSet,
    theme_dirty: bool,
    repaint_frames: u32,
    prefs_tab: usize,
    save_response_body: Option<String>,
    pending_rename: Option<(PathBuf, bool)>,
    rename_name: String,
    pending_delete: Option<(PathBuf, bool)>,
    runner: Option<RunnerState>,
    global_search_open: bool,
    global_search_query: String,
    env_manage_name: String,
    env_rename_name: String,
    runner_active: bool,
    runner_rx: Option<Receiver<Result<RunSummary, String>>>,
    git_status: Option<git::GitStatus>,
    git_log: Vec<String>,
    git_error: Option<String>,
    git_message: String,
    git_busy: bool,
    git_loaded: bool,
    git_rx: Option<Receiver<(&'static str, Result<String, String>)>>,
    settings_target: Option<SettingsTarget>,
    settings_tab: usize,
    settings_defaults: RequestDefaults,
    settings_name: String,
    settings_http_version: String,
    settings_location: PathBuf,
    /// (requests, folders, environments) for the collection overview.
    settings_stats: (usize, usize, usize),
    settings_proxy: ProxyConfig,
    settings_proxy_port: String,
    settings_certs: ClientCertificateSettings,
    settings_cookies: Vec<cookies::CookieSummary>,
    sending: bool,
    sending_path: Option<PathBuf>,
    /// Shared with the running request so it can abort itself.
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<SendMessage>>,
    status: String,
    status_error: bool,
    pending_close: Option<usize>,
    new_item_kind: usize,
    new_item_name: String,
    new_item_parent: PathBuf,
    new_collection_name: String,
    new_collection_parent: String,
    env_index: usize,
    environment: Option<String>,
    env_edit_index: usize,
    env_edit_vars: Vec<KeyValue>,
}

impl BrunoApp {
    fn new(initial: Option<PathBuf>) -> Self {
        let logo = cpui::Bitmap::from_png(LOGO_PNG).expect("embedded logo decodes");
        let history = History::load();
        let settings = Settings::load();
        let layout_horizontal = settings.horizontal_layout;
        let mut app = Self {
            logo,
            history,
            collection: None,
            selected: None,
            collapsed: HashSet::new(),
            editors: Vec::new(),
            active_tab: None,
            search: String::new(),
            split_horizontal: 620.0,
            split_vertical: 420.0,
            layout_horizontal,
            settings,
            applied_appearance: None,
            theme_set: ThemeSet::default(),
            theme_dirty: true,
            repaint_frames: 0,
            prefs_tab: 0,
            save_response_body: None,
            sending: false,
            sending_path: None,
            cancel_flag: None,
            rx: None,
            status: "Ready".to_string(),
            status_error: false,
            pending_close: None,
            pending_rename: None,
            rename_name: String::new(),
            pending_delete: None,
            runner: None,
            runner_active: false,
            runner_rx: None,
            git_status: None,
            git_log: Vec::new(),
            git_error: None,
            git_message: String::new(),
            git_busy: false,
            git_loaded: false,
            git_rx: None,
            settings_target: None,
            settings_tab: 0,
            settings_defaults: RequestDefaults::default(),
            settings_name: String::new(),
            settings_http_version: String::new(),
            settings_location: PathBuf::new(),
            settings_stats: (0, 0, 0),
            global_search_open: false,
            global_search_query: String::new(),
            env_manage_name: String::new(),
            env_rename_name: String::new(),
            settings_proxy: ProxyConfig::default(),
            settings_proxy_port: String::new(),
            settings_certs: ClientCertificateSettings::default(),
            settings_cookies: Vec::new(),
            new_item_kind: 0,
            new_item_name: String::new(),
            new_item_parent: PathBuf::from("."),
            new_collection_name: "My API".to_string(),
            new_collection_parent: std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .display()
                .to_string(),
            env_index: 0,
            environment: None,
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

    fn active_editor(&self) -> Option<&Editor> {
        self.active_tab.and_then(|index| self.editors.get(index))
    }

    fn sync_selection(&mut self) {
        self.selected = self.active_editor().map(|editor| editor.path.clone());
    }

    fn apply_environment_selection(&mut self) {
        self.environment = self
            .env_index
            .checked_sub(1)
            .and_then(|index| self.collection.as_ref()?.environments.get(index))
            .map(|env| env.name.clone());
        self.history.last_environment = self.environment.clone();
        let _ = self.history.save();
    }

    fn open_request(&mut self, path: PathBuf) {
        self.selected = Some(path.clone());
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

    fn save_editor_at(&mut self, index: usize) -> bool {
        let Some(editor) = self.editors.get_mut(index) else {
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

    fn save_editor(&mut self) -> bool {
        match self.active_tab {
            Some(index) => self.save_editor_at(index),
            None => false,
        }
    }

    fn send_current(&mut self, waker: Waker) {
        if self.sending {
            self.set_status("A request is already running", true);
            return;
        }
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        let Some(collection) = self.collection.clone() else {
            return;
        };
        let path = editor.path.clone();
        let request = editor.request.clone();
        let environment = self.environment.clone();
        let collection_root = collection.root.clone();
        let collection_name = collection.name().to_string();
        let (sender, receiver) = mpsc::channel();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.cancel_flag = Some(Arc::clone(&cancel_flag));
        self.sending = true;
        self.sending_path = Some(path.clone());
        self.rx = Some(receiver);
        if let Some(editor) = self.editors.get_mut(index) {
            editor.response = None;
            editor.events.clear();
            editor.response_image = None;
        }
        self.set_status("Sending request...", false);
        std::thread::spawn(move || {
            let event_sender = sender.clone();
            let event_path = path.clone();
            let options = RunOptions {
                environment: environment.clone(),
                cancel: Some(cancel_flag),
                on_event: Some(Arc::new(move |event| {
                    let _ = event_sender.send(SendMessage::Event {
                        path: event_path.clone(),
                        event,
                    });
                })),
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
            let mut schema = None;
            let mut schema_error = None;
            if run.success && request.body_kind == BodyKind::Graphql {
                let http_options =
                    bruno_core::runner::http_options_for(&collection, &request, &options);
                match bruno_core::graphql::introspect(&run.url, &run.sent_headers, &http_options) {
                    Ok(parsed) => schema = Some(parsed),
                    Err(error) => schema_error = Some(error.to_string()),
                }
            }
            let _ = sender.send(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                schema,
                schema_error,
                run: Box::new(run),
            });
            waker.wake();
        });
    }

    /// Cancels the running request: asks the kernel to abort itself, unlocks
    /// the UI right away and discards any results that still arrive.
    fn cancel_send(&mut self) {
        if let Some(flag) = self.cancel_flag.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.rx = None;
        self.sending = false;
        self.sending_path = None;
        self.set_status("Request cancelled", true);
    }

    fn poll_send(&mut self) {
        let Some(receiver) = &self.rx else {
            return;
        };
        let result = receiver.try_recv();
        match result {
            Ok(SendMessage::Event { path, event }) => {
                let mut count = 0;
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    editor.events.push(event);
                    count = editor.events.len();
                }
                if count > 0 {
                    self.set_status(format!("Streaming... {count} events"), false);
                }
            }
            Ok(SendMessage::Done {
                path,
                collection_root,
                collection_name,
                environment,
                schema,
                schema_error,
                run,
            }) => {
                self.rx = None;
                self.sending = false;
                self.sending_path = None;
                self.cancel_flag = None;
                if let Some(editor) = self.editors.iter_mut().find(|editor| editor.path == path) {
                    editor.response = Some((*run).clone());
                    editor.gql_schema = schema;
                    editor.gql_schema_error = schema_error;
                    editor.response_image = decode_response_image(&run.response);
                }
                let mut entry = HistoryEntry::new(
                    &collection_name,
                    collection_root,
                    &run.name,
                    path.clone(),
                    &run.method,
                    &run.url,
                );
                entry.status = run.status;
                entry.status_text = run.status_text.clone();
                entry.duration_ms = run.duration_ms;
                entry.response_size = run.response_size;
                entry.success = run.success;
                entry.error = run.error.clone();
                entry.environment = environment;
                self.history.push(entry);
                let _ = self.history.save();
                if run.success {
                    self.set_status(
                        format!(
                            "{} {} in {} ms",
                            run.method, run.status_text, run.duration_ms
                        ),
                        false,
                    );
                } else {
                    self.set_status(
                        run.error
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
                self.sending_path = None;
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
                    self.open_request(path);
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

    /// The display name of a tree item, falling back to the file name.
    fn display_name(&self, path: &Path) -> String {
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
    fn run_import<F>(&mut self, source: &Path, import: F, what: &str)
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
                self.set_status(format!("Could not import {what}: {error}"), true);
            }
        }
    }

    /// Opens the settings dialog for the collection or a folder.
    fn open_settings(&mut self, target: SettingsTarget) {
        let (name, defaults, http_version, location, stats, proxy, certs, stored_cookies) =
            match &target {
                SettingsTarget::Collection => {
                    let Some(collection) = self.collection.as_ref() else {
                        return;
                    };
                    (
                        collection.config.name.clone(),
                        collection.defaults.clone(),
                        collection
                            .config
                            .http
                            .as_ref()
                            .and_then(|http| http.version.clone())
                            .unwrap_or_default(),
                        collection.root.clone(),
                        (
                            all_requests(collection).len(),
                            count_folders(&collection.items),
                            collection.environments.len(),
                        ),
                        collection.config.proxy.clone().unwrap_or_default(),
                        collection
                            .config
                            .client_certificates
                            .clone()
                            .unwrap_or_default(),
                        cookies::list(&collection.root),
                    )
                }
                SettingsTarget::Folder(path) => {
                    let Some(item) = self
                        .collection
                        .as_ref()
                        .and_then(|collection| collection.find(path))
                    else {
                        return;
                    };
                    (
                        item.name.clone(),
                        item.defaults.clone(),
                        String::new(),
                        path.clone(),
                        (0, 0, 0),
                        ProxyConfig::default(),
                        ClientCertificateSettings::default(),
                        Vec::new(),
                    )
                }
            };
        self.settings_target = Some(target);
        self.settings_tab = 0;
        self.settings_name = name;
        self.settings_defaults = defaults;
        self.settings_http_version = http_version;
        self.settings_location = location;
        self.settings_stats = stats;
        self.settings_proxy_port = proxy.port.map(|port| port.to_string()).unwrap_or_default();
        self.settings_proxy = proxy;
        self.settings_certs = certs;
        self.settings_cookies = stored_cookies;
    }

    /// Saves the settings dialog back to collection.bru / folder.bru.
    fn save_settings(&mut self) -> bool {
        self.settings_defaults.name = self.settings_name.clone();
        let Some(target) = self.settings_target.clone() else {
            return false;
        };
        let result = match target {
            SettingsTarget::Collection => {
                let Some(collection) = self.collection.as_ref() else {
                    return false;
                };
                let root = collection.root.clone();
                let mut config = collection.config.clone();
                config.name = self.settings_name.trim().to_string();
                let mut proxy = self.settings_proxy.clone();
                proxy.port = self.settings_proxy_port.trim().parse::<u16>().ok();
                let proxy_is_default = !proxy.enabled
                    && proxy.hostname.trim().is_empty()
                    && proxy.bypass_proxy.trim().is_empty()
                    && !proxy.auth.enabled
                    && proxy.auth.username.is_empty();
                config.proxy = if proxy_is_default && collection.config.proxy.is_none() {
                    None
                } else {
                    Some(proxy)
                };
                config.client_certificates = if self.settings_certs.certs.is_empty()
                    && collection.config.client_certificates.is_none()
                {
                    None
                } else {
                    Some(self.settings_certs.clone())
                };
                let version = self.settings_http_version.trim().to_ascii_lowercase();
                config.http = match version.as_str() {
                    "http1" | "http2" => Some(bruno_core::model::HttpSettings {
                        version: Some(version),
                    }),
                    _ => None,
                };
                rename_collection(&root, &self.settings_name)
                    .and_then(|()| {
                        save_defaults(&root.join("collection.bru"), &self.settings_defaults, true)
                    })
                    .and_then(|()| save_collection_config(&root, &config))
            }
            SettingsTarget::Folder(path) => {
                save_defaults(&path.join("folder.bru"), &self.settings_defaults, false)
            }
        };
        match result {
            Ok(()) => {
                self.reload_collection();
                self.set_status("Settings saved", false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not save settings: {error}"), true);
                false
            }
        }
    }

    /// Applies a rename from the rename dialog.
    fn apply_rename(&mut self) -> bool {
        let Some((path, is_folder)) = self.pending_rename.clone() else {
            return false;
        };
        let name = self.rename_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter a new name", true);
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
                }
                if self.selected.as_ref() == Some(&path) {
                    self.selected = Some(new_path);
                }
                self.set_status(format!("Renamed to {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not rename: {error}"), true);
                false
            }
        }
    }

    /// Applies a delete from the confirm dialog.
    fn apply_delete(&mut self) -> bool {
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
                self.set_status("Deleted", false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not delete: {error}"), true);
                false
            }
        }
    }

    /// Starts a collection or folder run in the background.
    fn start_runner(&mut self, target: PathBuf, label: String, waker: Waker) {
        if self.runner.as_ref().is_some_and(|runner| runner.running) {
            self.set_status("A run is already in progress", true);
            return;
        }
        let environment = self.environment.clone();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        self.runner = Some(RunnerState {
            target: target.clone(),
            label,
            environment: environment.clone(),
            running: true,
            cancel_flag: Some(Arc::clone(&cancel_flag)),
            summary: None,
            error: None,
        });
        self.runner_active = true;
        let (sender, receiver) = mpsc::channel();
        self.runner_rx = Some(receiver);
        self.set_status("Running...", false);
        std::thread::spawn(move || {
            let options = RunOptions {
                environment: environment.clone(),
                cancel: Some(cancel_flag),
                ..RunOptions::default()
            };
            let result = run_path(&target, &options).map_err(|error| error.to_string());
            let _ = sender.send(result);
            waker.wake();
        });
    }

    fn poll_runner(&mut self) {
        let Some(receiver) = &self.runner_rx else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(summary)) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.cancel_flag = None;
                    runner.summary = Some(summary);
                }
                self.set_status("Run finished", false);
            }
            Ok(Err(error)) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                    runner.error = Some(error.clone());
                }
                self.set_status(format!("Run failed: {error}"), true);
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.runner_rx = None;
                if let Some(runner) = self.runner.as_mut() {
                    runner.running = false;
                }
            }
        }
    }

    fn close_tab_now(&mut self, index: usize) {
        if index >= self.editors.len() {
            return;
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

    fn close_tab(&mut self, index: usize, ui: &mut Ui<'_>) {
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if editor.dirty() {
            self.pending_close = Some(index);
            ui.open_dialog("close-tab");
        } else {
            self.close_tab_now(index);
        }
    }

    fn cycle_tab(&mut self, direction: isize) {
        let count = self.editors.len();
        if count < 2 {
            return;
        }
        let current = self.active_tab.unwrap_or(0) as isize;
        let next = (current + direction).rem_euclid(count as isize) as usize;
        self.active_tab = Some(next);
        self.sync_selection();
    }

    fn apply_tab_actions(&mut self, ui: &mut Ui<'_>, actions: Vec<TabAction>) {
        for action in actions {
            match action {
                TabAction::Activate(index) => {
                    if index < self.editors.len() {
                        self.active_tab = Some(index);
                        self.runner_active = false;
                        self.sync_selection();
                    }
                }
                TabAction::Close(index) => self.close_tab(index, ui),
                TabAction::CloseOthers(keep) => {
                    let mut dirty = None;
                    for index in (0..self.editors.len()).rev() {
                        if index == keep {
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
                        self.set_status("A run is in progress; wait for it to finish", true);
                    } else {
                        self.runner = None;
                        self.runner_active = false;
                    }
                }
            }
        }
    }

    fn title_bar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let collection_name = self
            .collection
            .as_ref()
            .map(|collection| collection.name().to_string());
        let collection_root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.display().to_string())
            .unwrap_or_default();
        let menu_label = collection_name.unwrap_or_else(|| "Bruno".to_string());

        ui.row()
            .w_fill()
            .h(TITLE_BAR_HEIGHT)
            .bg(t.muted)
            .items_center()
            .drag_window()
            .children(|ui| {
                // Left: workspace menu.
                ui.row().pl(10).gap(6).items_center().children(|ui| {
                    ui.image(&self.logo).w(20).h(20);
                    let trigger = ui
                        .button(truncate_chars(&menu_label, 24))
                        .ghost()
                        .small()
                        .icon_end(IconName::ChevronDown)
                        .tooltip(if collection_root.is_empty() {
                            "Bruno".to_string()
                        } else {
                            collection_root.clone()
                        })
                        .response();
                    ui.dropdown_menu(&trigger).children(|ui| {
                        if ui.menu_item(tr("Open collection...")).clicked() {
                            ui.show_file_dialog(
                                "open-collection",
                                FileDialog::open_folder().title("Open Bruno collection"),
                            );
                        }
                        if ui.menu_item(tr("New collection...")).clicked() {
                            ui.open_dialog("new-collection");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("New request")).clicked() {
                            self.begin_new_item(false);
                            ui.open_dialog("new-item");
                        }
                        if ui.menu_item(tr("New folder")).clicked() {
                            self.begin_new_item(true);
                            ui.open_dialog("new-item");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Save request")).clicked() {
                            self.save_editor();
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("History")).clicked() {
                            ui.open_dialog("history");
                        }
                        if ui.menu_item(tr("Environments")).clicked() {
                            self.begin_env_edit();
                            ui.open_dialog("environments");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Preferences...")).clicked() {
                            self.prefs_tab = 0;
                            ui.open_dialog("preferences");
                        }
                        if ui.menu_item(tr("About Bruno")).clicked() {
                            self.prefs_tab = 4;
                            ui.open_dialog("preferences");
                        }
                        ui.menu_separator();
                        if ui.menu_item(tr("Quit")).danger().clicked() {
                            ui.quit();
                        }
                    });
                });
                // Center: branding, as in the official title bar.
                ui.spacer();
                ui.text("BRUNO")
                    .text_sm()
                    .font_bold()
                    .text_color(t.muted_foreground);
                ui.spacer();
                // Right: settings, theme, history and window controls.
                ui.row().gap(2).items_center().pr(4).children(|ui| {
                    if ui
                        .button("")
                        .icon(IconName::Gear)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip("Preferences")
                        .clicked()
                    {
                        ui.open_dialog("preferences");
                    }
                    let effective_dark = ui.theme().is_dark();
                    if ui
                        .button("")
                        .icon(if effective_dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        })
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("Toggle light/dark"))
                        .clicked()
                    {
                        self.settings.appearance = if effective_dark {
                            AppearanceMode::Light
                        } else {
                            AppearanceMode::Dark
                        };
                        let _ = self.settings.save();
                    }
                    if ui
                        .button("")
                        .icon(IconName::History)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("History"))
                        .clicked()
                    {
                        ui.open_dialog("history");
                    }
                    if ui
                        .button("")
                        .icon(IconName::Minus)
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(tr("Minimize"))
                        .clicked()
                    {
                        ui.minimize_window();
                    }
                    let maximized = ui.window_maximized();
                    if ui
                        .button("")
                        .icon(if maximized {
                            IconName::WindowRestore
                        } else {
                            IconName::WindowMaximize
                        })
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(if maximized {
                            tr("Restore")
                        } else {
                            tr("Maximize")
                        })
                        .clicked()
                    {
                        ui.set_window_maximized(!maximized);
                    }
                    if ui
                        .button("")
                        .icon(IconName::Close)
                        .icon_only()
                        .ghost()
                        .small()
                        .w(40)
                        .tooltip(tr("Close"))
                        .clicked()
                    {
                        ui.close_window();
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
                        ui.row().gap(10).items_center().children(|ui| {
                            ui.image(&self.logo).w(56).h(56);
                            ui.title("Bruno");
                        });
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

    fn sidebar(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        ui.column()
            .w(SIDEBAR_WIDTH)
            .h_fill()
            .bg(t.muted)
            .children(|ui| {
                // Header.
                ui.row()
                    .w_fill()
                    .px(10)
                    .pt(10)
                    .pb(4)
                    .gap(2)
                    .items_center()
                    .children(|ui| {
                        ui.text(tr("COLLECTIONS")).text_sm().muted().font_bold();
                    });
                ui.row()
                    .w_fill()
                    .px(6)
                    .pb(6)
                    .gap(2)
                    .items_center()
                    .children(|ui| {
                        if ui
                            .button("")
                            .icon(IconName::FolderOpen)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip("Open collection")
                            .clicked()
                        {
                            ui.show_file_dialog(
                                "open-collection",
                                FileDialog::open_folder().title("Open Bruno collection"),
                            );
                        }
                        if ui
                            .button("")
                            .icon(IconName::FilePlus)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("New request"))
                            .clicked()
                        {
                            self.begin_new_item(false);
                            ui.open_dialog("new-item");
                        }
                        if ui
                            .button("")
                            .icon(IconName::FolderPlus)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("New folder"))
                            .clicked()
                        {
                            self.begin_new_item(true);
                            ui.open_dialog("new-item");
                        }
                        if ui
                            .button("")
                            .icon(IconName::Search)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Global search"))
                            .clicked()
                        {
                            self.global_search_open = true;
                            ui.open_dialog("global-search");
                        }
                        ui.spacer();
                        let more = ui
                            .button("")
                            .icon(IconName::More)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("More"))
                            .response();
                        ui.dropdown_menu(&more).children(|ui| {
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
                                ui.open_dialog("environments");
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
                // Search.
                ui.row().w_fill().px(8).pb(6).children(|ui| {
                    ui.text_input(&mut self.search)
                        .placeholder(tr("Search requests"))
                        .w_fill();
                });
                // Tree. Items are a mutable clone so rows can be reordered.
                let mut items = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.items.clone())
                    .unwrap_or_default();
                let mut selected = self.selected.clone();
                let mut collapsed = std::mem::take(&mut self.collapsed);
                let mut action: Option<SidebarAction> = None;
                let mut order_changed = false;
                let search = self.search.to_lowercase();
                ui.scroll().h_fill().px(4).children(|ui| {
                    if items.is_empty() {
                        ui.text("No requests yet.").muted().text_sm();
                    }
                    render_level(
                        ui,
                        &mut items,
                        0,
                        &mut collapsed,
                        &mut selected,
                        &search,
                        &mut action,
                        &mut order_changed,
                    );
                });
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
                    }
                }
                // Footer: environment selector.
                ui.spacer();
                ui.separator();
                let mut options: Vec<(usize, String)> = vec![(0, tr("No environment").to_string())];
                if let Some(collection) = self.collection.as_ref() {
                    for (index, env) in collection.environments.iter().enumerate() {
                        options.push((index + 1, env.name.clone()));
                    }
                }
                ui.column().w_fill().p(8).gap(4).children(|ui| {
                    ui.row().w_fill().gap(4).items_center().children(|ui| {
                        ui.text(tr("ENVIRONMENT")).text_sm().muted().font_bold();
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(IconName::Settings)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Edit environments"))
                            .clicked()
                        {
                            self.begin_env_edit();
                            ui.open_dialog("environments");
                        }
                    });
                    if ui.select(&mut self.env_index, &options).w_fill().changed() {
                        self.apply_environment_selection();
                    }
                });
            });
    }

    fn tab_bar(&mut self, ui: &mut Ui<'_>) {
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
                        let name = truncate_chars(&editor.request.name, 22);
                        let dirty = editor.dirty();
                        let (_, response) = ui
                            .row()
                            .w(TAB_WIDTH)
                            .h(30)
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
                    if self.runner.is_some() {
                        let active = self.runner_active;
                        let (_, tab_response) = ui
                            .row()
                            .w(TAB_WIDTH)
                            .h(30)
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
                        }
                        if tab_response.secondary_clicked() {
                            ui.context_menu(&tab_response).children(|ui| {
                                if ui.menu_item(tr("Close runner")).clicked() {
                                    actions.push(TabAction::CloseRunner);
                                }
                            });
                        }
                    }
                    if ui
                        .button("")
                        .icon(IconName::Plus)
                        .icon_only()
                        .ghost()
                        .small()
                        .tooltip(tr("New request"))
                        .clicked()
                    {
                        self.begin_new_item(false);
                        ui.open_dialog("new-item");
                    }
                });
            ui.column().w_fill().h(1).bg(t.border);
        });
        let actions = actions;
        self.apply_tab_actions(ui, actions);
    }

    fn main_panel(&mut self, ui: &mut Ui<'_>) {
        if self.runner_active && self.runner.is_some() {
            self.runner_panel(ui);
            return;
        }
        if self.active_editor().is_none() {
            self.empty_state(ui);
            return;
        }
        let sending = self.sending;
        let sending_path = self.sending_path.clone();
        let layout_horizontal = self.layout_horizontal;
        let mut action = EditorAction::None;
        let mut response_action = ResponseAction::None;
        {
            let BrunoApp {
                split_horizontal,
                split_vertical,
                editors,
                active_tab,
                ..
            } = self;
            let Some(index) = *active_tab else {
                return;
            };
            let Some(editor) = editors.get_mut(index) else {
                return;
            };
            if layout_horizontal {
                ui.resizable(split_horizontal)
                    .min(360)
                    .first(|ui| {
                        action = request_panel(
                            ui,
                            editor,
                            sending && sending_path.as_ref() == Some(&editor.path),
                        );
                    })
                    .second(|ui| {
                        let sending_here = sending && sending_path.as_ref() == Some(&editor.path);
                        response_action = response_panel(ui, editor, sending_here);
                    });
            } else {
                ui.resizable(split_vertical)
                    .vertical()
                    .min(180)
                    .first(|ui| {
                        action = request_panel(
                            ui,
                            editor,
                            sending && sending_path.as_ref() == Some(&editor.path),
                        );
                    })
                    .second(|ui| {
                        let sending_here = sending && sending_path.as_ref() == Some(&editor.path);
                        response_action = response_panel(ui, editor, sending_here);
                    });
            }
        }
        match action {
            EditorAction::Save => {
                self.save_editor();
            }
            EditorAction::Send => {
                let waker = ui.waker();
                self.send_current(waker);
            }
            EditorAction::Cancel => {
                self.cancel_send();
            }
            EditorAction::None => {}
        }
        if let ResponseAction::Download(body) = response_action {
            self.save_response_body = Some(body);
            ui.show_file_dialog(
                "save-response",
                FileDialog::save_file()
                    .title("Save response")
                    .file_name("response.txt"),
            );
        }
    }

    /// Loads (or reloads) the git status and recent log, synchronously:
    /// local queries are fast.
    fn refresh_git(&mut self) {
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            return;
        };
        if !git::is_repo(&root) {
            self.git_status = None;
            self.git_log = Vec::new();
            self.git_error = None;
            self.git_loaded = true;
            return;
        }
        match git::status(&root) {
            Ok(status) => self.git_status = Some(status),
            Err(error) => self.git_error = Some(error.to_string()),
        }
        match git::recent_log(&root, 5) {
            Ok(log) => self.git_log = log,
            Err(_) => self.git_log = Vec::new(),
        }
        self.git_error = None;
        self.git_loaded = true;
    }

    /// Runs a git operation on a background thread; poll_git picks it up.
    fn start_git_job<F>(&mut self, kind: &'static str, job: F)
    where
        F: FnOnce() -> Result<String, String> + Send + 'static,
    {
        if self.git_busy {
            return;
        }
        self.git_busy = true;
        let (sender, receiver) = mpsc::channel();
        self.git_rx = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send((kind, job()));
        });
    }

    fn poll_git(&mut self) {
        let Some(receiver) = &self.git_rx else {
            return;
        };
        let outcome = receiver.try_recv();
        match outcome {
            Ok((kind, result)) => {
                self.git_rx = None;
                self.git_busy = false;
                match result {
                    Ok(text) => {
                        if kind == "commit" {
                            self.git_message.clear();
                        }
                        if !text.trim().is_empty() {
                            self.set_status(
                                format!("git {kind}: {}", text.trim().lines().next().unwrap_or("")),
                                false,
                            );
                        } else {
                            self.set_status(format!("git {kind} done"), false);
                        }
                    }
                    Err(error) => {
                        self.set_status(format!("git {kind} failed: {error}"), true);
                    }
                }
                self.refresh_git();
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.git_rx = None;
                self.git_busy = false;
            }
        }
    }

    /// The git dialog: status, changed files, staging, commit, push, pull.
    fn git_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("git") {
            self.git_status = None;
            self.git_log = Vec::new();
            self.git_loaded = false;
            self.git_error = None;
            return;
        }
        let t = ui.theme();
        let Some(root) = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone())
        else {
            ui.close_dialog("git");
            return;
        };
        if !self.git_loaded && !self.git_busy {
            self.refresh_git();
        }
        let mut close = false;
        ui.dialog("git").title("Git").children(|ui| {
            if let Some(error) = &self.git_error {
                ui.text(error.clone()).text_sm().text_color(t.danger);
            }
            let git_status = self.git_status.clone();
            match git_status {
                Some(status) => {
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.icon(IconName::GitBranch)
                            .size(14)
                            .text_color(t.muted_foreground);
                        ui.text(status.branch.clone()).mono().font_bold();
                        if status.ahead > 0 {
                            ui.text(format_args!("↑{}", status.ahead))
                                .text_sm()
                                .text_color(t.warning);
                        }
                        if status.behind > 0 {
                            ui.text(format_args!("↓{}", status.behind))
                                .text_sm()
                                .text_color(t.warning);
                        }
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(IconName::Refresh)
                            .icon_only()
                            .ghost()
                            .small()
                            .tooltip(tr("Refresh"))
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.refresh_git();
                        }
                    });
                    ui.scroll().h_fill().children(|ui| {
                        if status.entries.is_empty() {
                            ui.text(tr("Working tree clean.")).muted().text_sm();
                        }
                        for entry in status.entries.iter().take(200) {
                            let color = match entry.status.as_str() {
                                "??" => t.muted_foreground,
                                "D" => t.danger,
                                _ => t.warning,
                            };
                            ui.row().w_fill().gap(8).children(|ui| {
                                ui.text(entry.status.clone())
                                    .mono()
                                    .text_sm()
                                    .font_bold()
                                    .text_color(color)
                                    .w(24);
                                ui.text(entry.path.clone())
                                    .mono()
                                    .text_sm()
                                    .truncate();
                            });
                        }
                    });
                    ui.separator();
                    ui.text(tr("Commit message")).text_sm().muted().font_bold();
                    ui.text_input(&mut self.git_message)
                        .placeholder(tr("What changed?"))
                        .w_fill();
                    ui.row().w_fill().gap(6).children(|ui| {
                        if ui
                            .button(tr("Stage all"))
                            .small()
                            .outline()
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job("stage", {
                                let root = root.clone();
                                move || git::stage_all(&root).map(|_| String::new()).map_err(|e| e.to_string())
                            });
                        }
                        if ui
                            .button(tr("Commit"))
                            .small()
                            .primary()
                            .icon(IconName::Commit)
                            .disabled(self.git_busy || self.git_message.trim().is_empty())
                            .clicked()
                        {
                            let message = self.git_message.trim().to_string();
                            self.start_git_job("commit", {
                                let root = root.clone();
                                move || git::commit(&root, &message).map(|_| String::new()).map_err(|e| e.to_string())
                            });
                        }
                        ui.spacer();
                        if ui
                            .button(tr("Pull"))
                            .small()
                            .outline()
                            .icon(IconName::ArrowDownLeft)
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job("pull", {
                                let root = root.clone();
                                move || git::pull(&root).map_err(|e| e.to_string())
                            });
                        }
                        if ui
                            .button(tr("Push"))
                            .small()
                            .outline()
                            .icon(IconName::ArrowUpRight)
                            .disabled(self.git_busy)
                            .clicked()
                        {
                            self.start_git_job("push", {
                                let root = root.clone();
                                move || git::push(&root).map_err(|e| e.to_string())
                            });
                        }
                    });
                    if !self.git_log.is_empty() {
                        ui.separator();
                        ui.text(tr("Recent commits")).text_sm().muted().font_bold();
                        for line in &self.git_log {
                            ui.text(line.clone()).mono().text_sm().muted().truncate();
                        }
                    }
                }
                None => {
                    ui.text(tr("This folder is not a git repository yet.")).muted();
                    ui.text("Initializing adds a .git folder here; you still need a remote (git remote add origin ...) before Push works.")
                        .text_sm()
                        .muted();
                    if ui
                        .button(tr("Initialize repository"))
                        .primary()
                        .icon(IconName::GitBranch)
                        .disabled(self.git_busy)
                        .clicked()
                    {
                        self.start_git_job("init", {
                            let root = root.clone();
                            move || git::init(&root).map(|_| String::new()).map_err(|e| e.to_string())
                        });
                    }
                }
            }
            if self.git_busy {
                ui.text(tr("Working...")).text_sm().muted();
            }
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Close")).outline().clicked() {
                    close = true;
                }
            });
        });
        if close {
            ui.close_dialog("git");
        }
    }

    /// The Runner tab: summary and per-request results of a run.
    fn runner_panel(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let running = self.runner.as_ref().is_some_and(|runner| runner.running);
        let mut cancel_requested = false;
        let rerun = ui.column().w_fill().h_fill().bg(t.surface).children(|ui| {
            let Some(runner) = self.runner.as_ref() else {
                return false;
            };
            ui.row()
                .w_fill()
                .p(10)
                .gap(8)
                .items_center()
                .children(|ui| {
                    ui.icon(IconName::Play).size(16).text_color(t.success);
                    ui.text(tr("Runner")).font_bold();
                    ui.text(runner.label.clone()).muted().truncate();
                    if runner.running {
                        ui.text("Running...").text_sm().muted();
                    }
                    if let Some(environment) = &runner.environment {
                        ui.text(environment).text_sm().muted();
                    }
                    ui.spacer();
                    if running && ui.button(tr("Cancel")).small().outline().clicked() {
                        cancel_requested = true;
                    }
                });
            if let Some(error) = &runner.error {
                ui.row().w_fill().px(10).children(|ui| {
                    ui.text(error.clone()).text_sm().text_color(t.danger);
                });
            }
            if let Some(summary) = &runner.summary {
                ui.row()
                    .w_fill()
                    .px(10)
                    .gap(12)
                    .items_center()
                    .children(|ui| {
                        ui.text(format_args!("Passed {}", summary.passed()))
                            .text_sm()
                            .text_color(t.success);
                        ui.text(format_args!("Failed {}", summary.failed()))
                            .text_sm()
                            .text_color(if summary.failed() > 0 {
                                t.danger
                            } else {
                                t.muted_foreground
                            });
                        ui.text(format_args!("Skipped {}", summary.skipped()))
                            .text_sm()
                            .muted();
                        ui.text(format_args!("{} ms", summary.duration_ms))
                            .text_sm()
                            .muted();
                        ui.spacer();
                    });
                ui.separator();
                ui.scroll().h_fill().px(10).children(|ui| {
                    for run in &summary.runs {
                        let status_label = if run.skipped {
                            "SKIP".to_string()
                        } else if let Some(status) = run.status {
                            format!("{status} {}", run.status_text)
                        } else {
                            "ERR".to_string()
                        };
                        let status_color = if run.skipped {
                            t.muted_foreground
                        } else if run.success {
                            t.success
                        } else {
                            t.danger
                        };
                        let failures = run.assertion_failures() + run.test_failures();
                        ui.row()
                            .w_fill()
                            .p(4)
                            .gap(8)
                            .items_center()
                            .rounded(t.radius_sm)
                            .hover(|style| style.bg(t.muted))
                            .children(|ui| {
                                ui.text(run.method.clone())
                                    .text_sm()
                                    .mono()
                                    .font_bold()
                                    .text_color(method_color(&t, &run.method));
                                ui.text(run.name.clone()).truncate();
                                ui.spacer();
                                if failures > 0 {
                                    ui.text(format_args!("{failures} failed"))
                                        .text_sm()
                                        .text_color(t.danger);
                                }
                                ui.text(status_label)
                                    .text_sm()
                                    .mono()
                                    .text_color(status_color);
                                ui.text(format_args!("{} ms", run.duration_ms))
                                    .text_sm()
                                    .muted();
                            });
                        if let Some(error) = &run.error {
                            ui.row().w_fill().pl(40).children(|ui| {
                                ui.text(error.clone())
                                    .text_sm()
                                    .text_color(t.danger)
                                    .truncate();
                            });
                        }
                    }
                    if summary.runs.is_empty() {
                        ui.text(tr("No requests were run.")).muted().text_sm();
                    }
                });
            } else if running {
                ui.spacer();
                ui.text("Running the requests. Results appear when the run finishes.")
                    .muted()
                    .text_sm();
                ui.spacer();
            }
            ui.spacer();
            let rerun = ui
                .row()
                .w_fill()
                .px(10)
                .pb(10)
                .justify_end()
                .gap(8)
                .children(|ui| {
                    ui.button(tr("Run again"))
                        .small()
                        .outline()
                        .icon(IconName::Play)
                        .disabled(running)
                        .clicked()
                });
            rerun
        });
        if cancel_requested {
            if let Some(flag) = self
                .runner
                .as_ref()
                .and_then(|runner| runner.cancel_flag.as_ref())
            {
                flag.store(true, Ordering::Relaxed);
            }
            self.set_status("Cancelling the run...", false);
        }
        if rerun {
            if let Some(runner) = self.runner.as_ref() {
                let target = runner.target.clone();
                let label = runner.label.clone();
                let waker = ui.waker();
                self.start_runner(target, label, waker);
            }
        }
        let _ = running;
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
                ui.text("No request open").muted();
                ui.text("Select a request from the sidebar, or create one with the + button.")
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
        let environment = self.environment.clone();
        ui.row()
            .w_fill()
            .h(STATUS_BAR_HEIGHT)
            .px(10)
            .gap(8)
            .items_center()
            .bg(t.muted)
            .children(|ui| {
                ui.text(status).text_sm().text_color(color).truncate();
                ui.spacer();
                if self.sending {
                    ui.text(tr("Sending...")).text_sm().muted();
                }
                if let Some(environment) = environment {
                    ui.text(environment).text_sm().muted();
                }
                if count > 0 {
                    ui.text(format_args!("{count} requests")).text_sm().muted();
                }
                let layout_icon = if self.layout_horizontal {
                    IconName::PanelBottom
                } else {
                    IconName::PanelRight
                };
                if ui
                    .button("")
                    .icon(layout_icon)
                    .icon_only()
                    .ghost()
                    .small()
                    .tooltip(tr("Toggle request/response layout"))
                    .clicked()
                {
                    self.layout_horizontal = !self.layout_horizontal;
                    self.settings.horizontal_layout = self.layout_horizontal;
                    let _ = self.settings.save();
                }
                ui.text(format_args!("v{}", env!("CARGO_PKG_VERSION")))
                    .text_sm()
                    .muted();
            });
    }

    fn dialogs(&mut self, ui: &mut Ui<'_>) {
        self.new_item_dialog(ui);
        self.new_collection_dialog(ui);
        self.environments_dialog(ui);
        self.history_sheet(ui);
        self.global_search_dialog(ui);
        self.close_tab_dialog(ui);
        self.rename_item_dialog(ui);
        self.delete_item_dialog(ui);
        self.settings_dialog(ui);
        self.git_dialog(ui);
        self.preferences_dialog(ui);
    }

    fn rename_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("rename-item") {
            self.pending_rename = None;
            return;
        }
        let Some((_path, is_folder)) = self.pending_rename.clone() else {
            ui.close_dialog("rename-item");
            return;
        };
        let kind = if is_folder { "folder" } else { "request" };
        let mut rename = false;
        let mut cancel = false;
        ui.dialog("rename-item")
            .title(format_args!("Rename {kind}"))
            .children(|ui| {
                ui.text_input(&mut self.rename_name).w_fill();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Rename")).primary().clicked() {
                        rename = true;
                    }
                });
            });
        if cancel {
            self.pending_rename = None;
            ui.close_dialog("rename-item");
        }
        if rename && self.apply_rename() {
            self.pending_rename = None;
            ui.close_dialog("rename-item");
        }
    }

    fn delete_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("delete-item") {
            self.pending_delete = None;
            return;
        }
        let Some((path, is_folder)) = self.pending_delete.clone() else {
            ui.close_dialog("delete-item");
            return;
        };
        let name = self.display_name(&path);
        let kind = if is_folder { "folder" } else { "request" };
        let mut delete = false;
        let mut cancel = false;
        ui.dialog("delete-item")
            .title(format_args!("Delete {kind}"))
            .children(|ui| {
                if is_folder {
                    ui.text(
                        tr("Delete the folder {name} and everything in it?")
                            .replace("{name}", &name),
                    );
                } else {
                    ui.text(tr("Delete the request {name}?").replace("{name}", &name));
                }
                ui.text(tr("This cannot be undone.")).muted().text_sm();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Delete")).danger().clicked() {
                        delete = true;
                    }
                });
            });
        if cancel {
            self.pending_delete = None;
            ui.close_dialog("delete-item");
        }
        if delete && self.apply_delete() {
            self.pending_delete = None;
            ui.close_dialog("delete-item");
        }
    }

    /// Collection and folder settings: headers, auth, vars, scripts, tests
    /// and docs, persisted to collection.bru / folder.bru.
    fn settings_dialog(&mut self, ui: &mut Ui<'_>) {
        if self.settings_target.is_none() {
            return;
        }
        let title = match &self.settings_target {
            Some(SettingsTarget::Collection) => tr("Collection settings").to_string(),
            Some(SettingsTarget::Folder(path)) => {
                format!("Folder settings: {}", self.display_name(path))
            }
            None => return,
        };
        let scope_label = if matches!(self.settings_target, Some(SettingsTarget::Collection)) {
            "collection"
        } else {
            "folder"
        };
        let mut save = false;
        let mut close = false;
        let is_collection = matches!(self.settings_target, Some(SettingsTarget::Collection));
        let collection_root = self
            .collection
            .as_ref()
            .map(|collection| collection.root.clone());
        ui.dialog("settings-dialog").title(title).children(|ui| {
            let tabs = settings_tabs(is_collection);
            scrollable_tabs(ui, &mut self.settings_tab, &tabs);
            ui.separator();
            let defaults = &mut self.settings_defaults;
            match self.settings_tab {
                0 => {
                    ui.text(tr("Name")).text_sm().muted().font_bold();
                    ui.text_input(&mut self.settings_name).w_fill();
                    if is_collection {
                        ui.separator();
                        ui.text(tr("Location")).text_sm().muted().font_bold();
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(self.settings_location.display().to_string())
                                .text_sm()
                                .muted()
                                .truncate();
                            if ui.button(tr("Copy path")).small().outline().clicked() {
                                ui.copy_text(self.settings_location.display().to_string());
                            }
                        });
                        ui.separator();
                        let (requests, folders, envs) = self.settings_stats;
                        ui.row().w_fill().gap(28).children(|ui| {
                            for (label, value) in [
                                (tr("Requests"), requests),
                                (tr("Folders"), folders),
                                (tr("Environments"), envs),
                            ] {
                                ui.column().gap(2).children(|ui| {
                                    ui.text(format_args!("{value}")).font_bold();
                                    ui.text(label).text_sm().muted();
                                });
                            }
                        });
                    } else {
                        ui.text(format_args!("Stored in the {scope_label} settings file."))
                            .text_sm()
                            .muted();
                    }
                }
                1 => {
                    ui.text(tr("Headers")).text_sm().muted().font_bold();
                    kv_editor(ui, &mut defaults.headers, "Header", tr("Value"));
                }
                2 => {
                    auth_editor(ui, &mut defaults.auth_mode, &mut defaults.auth_fields);
                }
                3 => {
                    ui.text(tr("Pre-request variables"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    kv_editor(ui, &mut defaults.vars_pre, "Variable", tr("Value"));
                    ui.separator();
                    ui.text(tr("Post-response variables"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    kv_editor(ui, &mut defaults.vars_post, "Variable", tr("Value"));
                }
                4 => {
                    ui.text(tr("Pre-request script"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    ui.text_input(&mut defaults.script_pre)
                        .multiline(8)
                        .w_fill();
                    ui.separator();
                    ui.text(tr("Post-response script"))
                        .text_sm()
                        .muted()
                        .font_bold();
                    ui.text_input(&mut defaults.script_post)
                        .multiline(8)
                        .w_fill();
                }
                5 => {
                    ui.text(tr("Tests")).text_sm().muted().font_bold();
                    ui.text_input(&mut defaults.tests).multiline(12).w_fill();
                }
                6 => {
                    ui.text(tr("Documentation")).text_sm().muted().font_bold();
                    ui.text_input(&mut defaults.docs).multiline(14).w_fill();
                }
                _ => {
                    network_settings(
                        ui,
                        &mut self.settings_http_version,
                        &mut self.settings_proxy,
                        &mut self.settings_proxy_port,
                        &mut self.settings_certs,
                        &mut self.settings_cookies,
                        collection_root.as_deref(),
                    );
                }
            }
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Cancel")).outline().clicked() {
                    close = true;
                }
                if ui
                    .button(tr("Save"))
                    .primary()
                    .icon(IconName::Save)
                    .clicked()
                {
                    save = true;
                }
            });
        });
        if save && self.save_settings() {
            self.settings_target = None;
            ui.close_dialog("settings-dialog");
        }
        if close {
            self.settings_target = None;
            ui.close_dialog("settings-dialog");
        }
    }

    fn preferences_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("preferences") {
            return;
        }
        let mut close = false;
        ui.dialog("preferences")
            .title("Preferences")
            .children(|ui| {
                let tabs = prefs_tabs();
                ui.tabs(&mut self.prefs_tab, &tabs);
                ui.separator();
                match self.prefs_tab {
                    0 => self.prefs_general(ui),
                    1 => self.prefs_themes(ui),
                    2 => self.prefs_display(ui),
                    3 => self.prefs_keybindings(ui),
                    _ => self.prefs_about(ui),
                }
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Close")).outline().clicked() {
                        close = true;
                    }
                });
            });
        if close {
            ui.close_dialog("preferences");
        }
    }

    fn prefs_general(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Language")).text_sm().muted().font_bold();
        let options: Vec<(UiLanguage, String)> = UiLanguage::ALL
            .iter()
            .map(|mode| {
                (
                    *mode,
                    match mode {
                        UiLanguage::System => tr("System").to_string(),
                        UiLanguage::English => tr("English").to_string(),
                        UiLanguage::SimplifiedChinese => tr("简体中文").to_string(),
                        UiLanguage::TraditionalChinese => tr("繁體中文").to_string(),
                    },
                )
            })
            .collect();
        if ui
            .select(&mut self.settings.language, &options)
            .w_fill()
            .changed()
        {
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("Startup")).text_sm().muted().font_bold();
        let mut open_first = self.settings.open_first_request;
        if ui
            .checkbox(
                &mut open_first,
                tr("Open the first request when a collection loads"),
            )
            .changed()
        {
            self.settings.open_first_request = open_first;
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("History")).text_sm().muted().font_bold();
        let data_dir = History::path()
            .parent()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        ui.text(format_args!("Stored in {data_dir}"))
            .text_sm()
            .muted();
        if ui.button(tr("Clear request history")).danger().clicked() {
            self.history.clear();
            let _ = self.history.save();
            self.set_status("Request history cleared", false);
        }
    }

    fn prefs_themes(&mut self, ui: &mut Ui<'_>) {
        ui.text(tr("Appearance")).text_sm().muted().font_bold();
        let options: Vec<(AppearanceMode, &str)> = AppearanceMode::ALL
            .iter()
            .map(|mode| (*mode, mode.label()))
            .collect();
        if ui
            .select(&mut self.settings.appearance, &options)
            .w_fill()
            .changed()
        {
            let _ = self.settings.save();
        }
        ui.separator();
        // Reload user themes so newly dropped files show up.
        self.theme_set = ThemeSet::load(&themes_dir());
        ui.text(tr("Light theme")).text_sm().muted().font_bold();
        let light: Vec<(String, String)> = theme_entries(&self.theme_set, false)
            .into_iter()
            .map(|entry| (entry.id.clone(), entry.name.clone()))
            .collect();
        let light_ref: Vec<(String, &str)> = light
            .iter()
            .map(|(id, name)| (id.clone(), name.as_str()))
            .collect();
        if ui
            .select(&mut self.settings.light_theme, &light_ref)
            .w_fill()
            .changed()
        {
            self.theme_dirty = true;
            let _ = self.settings.save();
        }
        ui.text(tr("Dark theme")).text_sm().muted().font_bold();
        let dark: Vec<(String, String)> = theme_entries(&self.theme_set, true)
            .into_iter()
            .map(|entry| (entry.id.clone(), entry.name.clone()))
            .collect();
        let dark_ref: Vec<(String, &str)> = dark
            .iter()
            .map(|(id, name)| (id.clone(), name.as_str()))
            .collect();
        if ui
            .select(&mut self.settings.dark_theme, &dark_ref)
            .w_fill()
            .changed()
        {
            self.theme_dirty = true;
            let _ = self.settings.save();
        }
        ui.separator();
        let dir = themes_dir();
        let effective_dark = ui.theme().is_dark();
        let slot_id = if effective_dark {
            self.settings.dark_theme.clone()
        } else {
            self.settings.light_theme.clone()
        };
        let slot_entry = self.theme_set.entry(&slot_id, effective_dark);
        if ui
            .button("New theme file...")
            .small()
            .outline()
            .icon(IconName::Plus)
            .clicked()
        {
            match create_theme_file(&dir, "My Theme", &slot_entry.id) {
                Ok((id, path)) => {
                    if effective_dark {
                        self.settings.dark_theme = id.clone();
                    } else {
                        self.settings.light_theme = id.clone();
                    }
                    let _ = self.settings.save();
                    self.theme_dirty = true;
                    self.set_status(format!("Created theme file {}", path.display()), false);
                }
                Err(error) => self.set_status(format!("Could not create theme: {error}"), true),
            }
        }
        if ui
            .button("Import VS Code theme...")
            .small()
            .outline()
            .icon(IconName::FileOpen)
            .clicked()
        {
            ui.show_file_dialog(
                "import-theme",
                FileDialog::open_file()
                    .title("Import VS Code theme")
                    .filter("VS Code theme", &["json"]),
            );
        }
        ui.text(format_args!("Themes folder: {}", dir.display()))
            .text_sm()
            .muted();
        if ui.button("Copy folder path").small().ghost().clicked() {
            ui.copy_text(dir.display().to_string());
            self.set_status("Themes folder path copied", false);
        }
    }

    fn prefs_display(&mut self, ui: &mut Ui<'_>) {
        ui.text("Layout").text_sm().muted().font_bold();
        let mut horizontal = self.settings.horizontal_layout;
        if ui
            .checkbox(
                &mut horizontal,
                "Place the response beside the request (horizontal)",
            )
            .changed()
        {
            self.settings.horizontal_layout = horizontal;
            self.layout_horizontal = horizontal;
            let _ = self.settings.save();
        }
        ui.separator();
        ui.text(tr("Text size")).text_sm().muted().font_bold();
        ui.row().gap(10).items_center().children(|ui| {
            let font_size = &mut self.settings.font_size;
            if ui.slider(font_size, 12.0..=16.0).w(240).changed() {
                self.theme_dirty = true;
                let _ = self.settings.save();
            }
            ui.text(format_args!("{:.0} px", self.settings.font_size))
                .text_sm()
                .muted();
        });
        ui.separator();
        if ui.button(tr("Reset to defaults")).outline().clicked() {
            let defaults = Settings::default();
            self.settings.appearance = defaults.appearance;
            self.settings.language = defaults.language;
            self.settings.light_theme = defaults.light_theme;
            self.settings.dark_theme = defaults.dark_theme;
            self.settings.font_size = defaults.font_size;
            self.settings.horizontal_layout = defaults.horizontal_layout;
            self.settings.open_first_request = defaults.open_first_request;
            self.layout_horizontal = defaults.horizontal_layout;
            self.theme_dirty = true;
            let _ = self.settings.save();
            self.set_status("Preferences reset to defaults", false);
        }
    }

    fn prefs_keybindings(&mut self, ui: &mut Ui<'_>) {
        for (shortcut, description) in keybindings() {
            ui.row().w_fill().gap(16).items_center().children(|ui| {
                ui.text(shortcut).mono().text_sm().font_bold().w(140);
                ui.text(description).text_sm().muted();
            });
        }
    }

    fn prefs_about(&mut self, ui: &mut Ui<'_>) {
        ui.text("Bruno for Rust").font_bold();
        ui.text("A CPUI desktop client with a .bru compatible core and a CLI.")
            .muted();
        ui.text(format_args!("Version {}", env!("CARGO_PKG_VERSION")))
            .text_sm()
            .muted();
    }

    fn close_tab_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("close-tab") {
            self.pending_close = None;
            return;
        }
        let Some(index) = self.pending_close else {
            ui.close_dialog("close-tab");
            return;
        };
        let Some(name) = self.editors.get(index).map(|e| e.request.name.clone()) else {
            self.pending_close = None;
            ui.close_dialog("close-tab");
            return;
        };
        let mut choice = 0usize;
        ui.dialog("close-tab")
            .title(tr("Unsaved changes"))
            .children(|ui| {
                ui.text(tr("Save changes to {name} before closing?").replace("{name}", &name));
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        choice = 3;
                    }
                    if ui.button(tr("Discard")).danger().clicked() {
                        choice = 2;
                    }
                    if ui
                        .button(tr("Save and close"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        choice = 1;
                    }
                });
            });
        match choice {
            1 => {
                if self.save_editor_at(index) {
                    self.close_tab_now(index);
                    self.pending_close = None;
                    ui.close_dialog("close-tab");
                }
            }
            2 => {
                self.close_tab_now(index);
                self.pending_close = None;
                ui.close_dialog("close-tab");
            }
            3 => {
                self.pending_close = None;
                ui.close_dialog("close-tab");
            }
            _ => {}
        }
    }

    fn new_item_dialog(&mut self, ui: &mut Ui<'_>) {
        if !ui.is_dialog_open("new-item") {
            return;
        }
        let mut create = false;
        let mut cancel = false;
        let title = if self.new_item_kind == 1 {
            tr("New folder")
        } else {
            tr("New request")
        };
        ui.dialog("new-item").title(title).children(|ui| {
            ui.tabs(
                &mut self.new_item_kind,
                &[(0usize, tr("Request")), (1, tr("Folder"))],
            );
            ui.text_input(&mut self.new_item_name)
                .placeholder(tr("Name"));
            ui.text(tr("in {}").replace("{}", &self.new_item_parent.display().to_string()))
                .text_sm()
                .muted();
            ui.row().justify_end().gap(8).children(|ui| {
                if ui.button(tr("Cancel")).outline().clicked() {
                    cancel = true;
                }
                if ui.button(tr("Create")).primary().clicked() {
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
                ui.text(tr("Name")).text_sm().muted();
                ui.text_input(&mut self.new_collection_name).w_fill();
                ui.text(tr("Parent folder")).text_sm().muted();
                ui.text_input(&mut self.new_collection_parent).w_fill();
                let target = PathBuf::from(self.new_collection_parent.trim())
                    .join(self.new_collection_name.trim());
                ui.text(format_args!("Will create {}", target.display()))
                    .text_sm()
                    .muted();
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui.button(tr("Create")).primary().clicked() {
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
        if !names.is_empty() {
            self.env_edit_index = self.env_edit_index.min(names.len() - 1);
        }
        let mut options: Vec<(usize, String)> = Vec::new();
        for (index, name) in names.iter().enumerate() {
            options.push((index, name.clone()));
        }
        let mut switched = false;
        let mut save = false;
        let mut cancel = false;
        let mut create = false;
        let mut rename = false;
        let mut delete = false;
        ui.dialog("environments")
            .title(tr("Environments"))
            .children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text_input(&mut self.env_manage_name)
                        .placeholder(tr("New environment"))
                        .w_fill();
                    if ui.button(tr("Create")).small().primary().clicked() {
                        create = true;
                    }
                });
                if names.is_empty() {
                    ui.text(tr("No environments found. Create one above."))
                        .muted();
                    return;
                }
                if ui
                    .select(&mut self.env_edit_index, &options)
                    .w_fill()
                    .changed()
                {
                    switched = true;
                }
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text_input(&mut self.env_rename_name)
                        .placeholder(tr("New name"))
                        .w_fill();
                    if ui.button(tr("Rename")).small().outline().clicked() {
                        rename = true;
                    }
                    if ui.button(tr("Delete")).small().outline().clicked() {
                        delete = true;
                    }
                });
                ui.separator();
                kv_editor(ui, &mut self.env_edit_vars, "Variable", tr("Value"));
                ui.row().justify_end().gap(8).children(|ui| {
                    if ui.button(tr("Cancel")).outline().clicked() {
                        cancel = true;
                    }
                    if ui
                        .button(tr("Save"))
                        .primary()
                        .icon(IconName::Save)
                        .clicked()
                    {
                        save = true;
                    }
                });
            });
        if switched {
            self.load_env_edit_vars();
        }
        if create {
            self.create_env_from_input();
        }
        if rename {
            self.rename_selected_env();
        }
        if delete {
            self.delete_selected_env();
        }
        if cancel {
            ui.close_dialog("environments");
        }
        if save && self.save_env_edit() {
            ui.close_dialog("environments");
        }
    }

    fn selected_env_path(&self) -> Option<PathBuf> {
        let collection = self.collection.as_ref()?;
        let env = collection.environments.get(self.env_edit_index)?;
        Some(env.path.clone())
    }

    fn create_env_from_input(&mut self) -> bool {
        let Some(collection) = self.collection.as_ref() else {
            return false;
        };
        let root = collection.root.clone();
        let name = self.env_manage_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter a name for the environment", true);
            return false;
        }
        match create_environment(&root, &name) {
            Ok(_) => {
                self.env_manage_name.clear();
                self.reload_collection();
                if let Some(collection) = self.collection.as_ref() {
                    if let Some(index) = collection
                        .environments
                        .iter()
                        .position(|env| env.name == name)
                    {
                        self.env_edit_index = index;
                    }
                }
                self.load_env_edit_vars();
                self.set_status(format!("Environment {name} created"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not create the environment: {error}"), true);
                false
            }
        }
    }

    fn rename_selected_env(&mut self) -> bool {
        let Some(path) = self.selected_env_path() else {
            return false;
        };
        let name = self.env_rename_name.trim().to_string();
        if name.is_empty() {
            self.set_status("Enter the new environment name", true);
            return false;
        }
        match rename_environment(&path, &name) {
            Ok(_) => {
                self.env_rename_name.clear();
                self.reload_collection();
                if let Some(collection) = self.collection.as_ref() {
                    if let Some(index) = collection
                        .environments
                        .iter()
                        .position(|env| env.name == name)
                    {
                        self.env_edit_index = index;
                    }
                }
                self.load_env_edit_vars();
                self.set_status(format!("Environment renamed to {name}"), false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not rename the environment: {error}"), true);
                false
            }
        }
    }

    fn delete_selected_env(&mut self) -> bool {
        let Some(path) = self.selected_env_path() else {
            return false;
        };
        match delete_environment(&path) {
            Ok(()) => {
                self.reload_collection();
                self.env_edit_index = 0;
                self.load_env_edit_vars();
                self.set_status("Environment deleted", false);
                true
            }
            Err(error) => {
                self.set_status(format!("Could not delete the environment: {error}"), true);
                false
            }
        }
    }

    /// The cross-request global search modal.
    fn global_search_dialog(&mut self, ui: &mut Ui<'_>) {
        if !self.global_search_open {
            return;
        }
        let mut chosen: Option<PathBuf> = None;
        ui.dialog("global-search")
            .title(tr("Global search"))
            .children(|ui| {
                ui.text_input(&mut self.global_search_query)
                    .placeholder(tr("Search names, URLs, headers and bodies"))
                    .w_fill();
                let Some(collection) = self.collection.as_ref() else {
                    ui.text(tr("Open a collection to search inside it."))
                        .text_sm()
                        .muted();
                    return;
                };
                let hits = search(collection, &self.global_search_query);
                if self.global_search_query.trim().is_empty() {
                    ui.text(tr("Type to search across every request in the collection."))
                        .text_sm()
                        .muted();
                    return;
                }
                if hits.is_empty() {
                    ui.text(tr("No matching requests.")).text_sm().muted();
                    return;
                }
                ui.scroll().h(360).w_fill().children(|ui| {
                    let t = ui.theme();
                    for hit in &hits {
                        let (_, response) = ui
                            .row()
                            .w_fill()
                            .p(6)
                            .gap(8)
                            .items_center()
                            .rounded(t.radius_sm)
                            .hover(|style| style.bg(t.muted))
                            .children_with_response(|ui| {
                                ui.text(hit.method.clone())
                                    .mono()
                                    .font_bold()
                                    .w(44)
                                    .text_color(method_color(&t, &hit.method));
                                ui.column().gap(1).children(|ui| {
                                    ui.text(hit.name.clone()).font_bold();
                                    ui.text(format_args!(
                                        "{}: {}",
                                        tr(hit.field.label()),
                                        hit.snippet
                                    ))
                                    .text_sm()
                                    .muted()
                                    .truncate();
                                });
                                ui.spacer();
                            });
                        if response.clicked() {
                            chosen = Some(hit.path.clone());
                        }
                    }
                });
            });
        if let Some(path) = chosen {
            ui.close_dialog("global-search");
            self.global_search_open = false;
            self.global_search_query.clear();
            self.open_request(path);
        }
    }

    fn history_sheet(&mut self, ui: &mut Ui<'_>) {
        let mut chosen: Option<usize> = None;
        let entries = &self.history.entries;
        ui.sheet("history").title(tr("History")).children(|ui| {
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
                    self.open_request(request_path);
                }
            }
        }
    }
}

impl App for BrunoApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.poll_send();
        self.poll_runner();
        self.poll_git();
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
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-postman") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_postman, "Postman collection");
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-openapi") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_openapi, "OpenAPI document");
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("save-response") {
            if let Some(path) = paths.first() {
                let body = self.save_response_body.take().unwrap_or_default();
                match std::fs::write(path, &body) {
                    Ok(()) => {
                        self.set_status(format!("Response saved to {}", path.display()), false)
                    }
                    Err(error) => {
                        self.set_status(format!("Could not save response: {error}"), true)
                    }
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-theme") {
            if let Some(path) = paths.first() {
                match import_vscode(path, &themes_dir()) {
                    Ok(imported) => {
                        if imported.dark {
                            self.settings.dark_theme = imported.id.clone();
                        } else {
                            self.settings.light_theme = imported.id.clone();
                        }
                        let _ = self.settings.save();
                        self.theme_dirty = true;
                        let note = if imported.skipped > 0 {
                            format!(" ({} keys skipped)", imported.skipped)
                        } else {
                            String::new()
                        };
                        self.set_status(
                            format!("Imported theme \u{201c}{}\u{201d}{note}", imported.name),
                            false,
                        );
                    }
                    Err(error) => self.set_status(format!("Import failed: {error}"), true),
                }
            }
        }
        // Shortcuts.
        if ui.shortcut_pressed(Shortcut::command('s')) {
            self.save_editor();
        }
        if ui.shortcut_pressed(Shortcut::command('n')) && self.collection.is_some() {
            self.begin_new_item(false);
            ui.open_dialog("new-item");
        }
        if ui.shortcut_pressed(Shortcut::command(Key::Enter)) && self.active_tab.is_some() {
            let waker = ui.waker();
            self.send_current(waker);
        }
        if ui.shortcut_pressed(Shortcut::command('w')) {
            if let Some(index) = self.active_tab {
                self.close_tab(index, ui);
            }
        }
        if ui.shortcut_pressed(Shortcut::command(',')) {
            ui.open_dialog("preferences");
        }
        if ui.shortcut_pressed(Shortcut::command('f').shift()) && self.collection.is_some() {
            self.global_search_open = true;
            ui.open_dialog("global-search");
        }
        if ui.shortcut_pressed(Shortcut::command(Key::Tab).shift()) {
            self.cycle_tab(-1);
        } else if ui.shortcut_pressed(Shortcut::command(Key::Tab)) {
            self.cycle_tab(1);
        }
        // Language: resolve once per frame, then feed the framework locale.
        {
            let tag = cpui::preferred_languages()
                .first()
                .cloned()
                .unwrap_or_default();
            i18n::set_lang(i18n::resolve(self.settings.language.setting(), &tag));
        }
        ui.set_locale(match self.settings.language {
            UiLanguage::System => cpui::Locale::system(),
            UiLanguage::English => cpui::Locale::en(),
            UiLanguage::SimplifiedChinese => cpui::Locale::zh_cn(),
            UiLanguage::TraditionalChinese => cpui::Locale::zh_tw(),
        });

        // Theme: rebuilt from the selected theme files when preferences change.
        if self.theme_dirty {
            self.theme_set = ThemeSet::load(&themes_dir());
            let font_size = self.settings.font_size;
            let light = self.theme_set.resolve(&self.settings.light_theme, false);
            let dark = self.theme_set.resolve(&self.settings.dark_theme, true);
            ui.set_themes(
                build_theme(&light, false, font_size),
                build_theme(&dark, true, font_size),
            );
            self.theme_dirty = false;
            self.repaint_frames = 120;
        }
        if self.applied_appearance != Some(self.settings.appearance) {
            ui.set_appearance(cpui_appearance(self.settings.appearance));
            self.applied_appearance = Some(self.settings.appearance);
            self.repaint_frames = 120;
        }
        // A theme fade advances by the real time between frames; frames
        // requested at once all land in the same instant, so space them out.
        if self.repaint_frames > 0 {
            ui.request_repaint_after(std::time::Duration::from_millis(16));
            self.repaint_frames -= 1;
        }

        let t = ui.theme();
        ui.column()
            .w_fill()
            .h_fill()
            .bg(t.background)
            .children(|ui| {
                self.title_bar(ui);
                if self.collection.is_some() {
                    ui.row().w_fill().h_fill().children(|ui| {
                        self.sidebar(ui);
                        ui.column().w(1).h_fill().bg(t.border);
                        ui.column().w_fill().h_fill().children(|ui| {
                            self.tab_bar(ui);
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
        self.poll_runner();
        self.poll_git();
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

/// One level of the collection tree. Rows live in a reorderable list, so
/// dragging reorders within the level (disabled while filtering).
#[allow(clippy::too_many_arguments)]
fn render_level(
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
fn render_row(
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
    let indent = depth as f32 * 12.0;
    let is_selected = selected.as_ref() == Some(&item.path);
    if item.kind == ItemKind::Folder {
        let open = !collapsed.contains(&item.path);
        let (_, row_response) = ui
            .row()
            .w_fill()
            .pl(indent)
            .p(4)
            .gap(4)
            .items_center()
            .rounded(t.radius_sm)
            .when(is_selected, |row| row.bg(t.selection))
            .when(!is_selected, |row| row.hover(|style| style.bg(t.surface)))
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
        let response = given.unwrap_or(row_response);
        if response.clicked() && !collapsed.remove(&item.path) {
            collapsed.insert(item.path.clone());
        }
        if response.secondary_clicked() {
            ui.context_menu(&response).children(|ui| {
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
        let (_, row_response) = ui
            .row()
            .w_fill()
            .pl(indent + 16.0)
            .p(4)
            .gap(6)
            .items_center()
            .rounded(t.radius_sm)
            .when(is_selected, |row| row.bg(t.selection))
            .when(!is_selected, |row| row.hover(|row| row.bg(t.surface)))
            .children_with_response(|ui| {
                ui.text(method.clone())
                    .text_sm()
                    .mono()
                    .font_bold()
                    .text_color(method_color(&t, &method));
                ui.text(item.name.clone()).truncate();
            });
        let response = given.unwrap_or(row_response);
        if response.clicked() || response.secondary_clicked() {
            *selected = Some(item.path.clone());
        }
        if response.secondary_clicked() {
            ui.context_menu(&response).children(|ui| {
                if ui.menu_item(tr("Open")).clicked() {
                    *selected = Some(item.path.clone());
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
fn persist_seq_diff(old: &[Item], new: &[Item], changed: &mut bool) {
    for (o, n) in old.iter().zip(new.iter()) {
        if o.seq != n.seq && save_item_seq(n).is_ok() {
            *changed = true;
        }
        persist_seq_diff(&o.children, &n.children, changed);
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

/// Collection network settings: proxy, client certificates and cookies.
fn network_settings(
    ui: &mut Ui<'_>,
    http_version: &mut String,
    proxy: &mut ProxyConfig,
    proxy_port: &mut String,
    certs: &mut ClientCertificateSettings,
    stored_cookies: &mut Vec<cookies::CookieSummary>,
    collection_root: Option<&Path>,
) {
    ui.scroll().h(380).w_fill().children(|ui| {
        ui.text(tr("HTTP version")).text_sm().muted().font_bold();
        ui.row().w_fill().gap(8).items_center().children(|ui| {
            let versions = ["auto", "http1", "http2"];
            let labels: Vec<(usize, String)> = [
                tr("Auto (negotiate)").to_string(),
                "HTTP/1.1".to_string(),
                "HTTP/2".to_string(),
            ]
            .into_iter()
            .enumerate()
            .collect();
            let mut version_index = versions
                .iter()
                .position(|version| version.eq_ignore_ascii_case(http_version.trim()))
                .unwrap_or(0);
            if ui.select(&mut version_index, &labels).w(190).changed() {
                *http_version = versions[version_index].to_string();
            }
        });
        ui.text(tr(
            "The HTTP protocol version used for requests in this collection.",
        ))
        .text_sm()
        .muted();
        ui.separator();
        ui.text(tr("Proxy")).text_sm().muted().font_bold();
        ui.checkbox(&mut proxy.enabled, tr("Use a proxy for requests"));
        if proxy.enabled {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(tr("Protocol")).text_sm().muted();
                let protocols = ["http", "https", "socks4", "socks5"];
                let labels: Vec<(usize, &str)> = protocols
                    .iter()
                    .enumerate()
                    .map(|(index, protocol)| (index, *protocol))
                    .collect();
                let mut protocol_index = protocols
                    .iter()
                    .position(|protocol| protocol.eq_ignore_ascii_case(proxy.protocol.trim()))
                    .unwrap_or(0);
                if ui.select(&mut protocol_index, &labels).w(120).changed() {
                    proxy.protocol = protocols[protocol_index].to_string();
                }
                ui.text(tr("Host")).text_sm().muted();
                ui.text_input(&mut proxy.hostname)
                    .placeholder("127.0.0.1")
                    .w_fill();
                ui.text(tr("Port")).text_sm().muted();
                ui.text_input(proxy_port).placeholder("8080").w(80);
            });
            ui.checkbox(&mut proxy.auth.enabled, tr("Proxy authentication (Basic)"));
            if proxy.auth.enabled {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    ui.text(tr("Username")).text_sm().muted();
                    ui.text_input(&mut proxy.auth.username).w_fill();
                    ui.text(tr("Password")).text_sm().muted();
                    ui.text_input(&mut proxy.auth.password).password().w_fill();
                });
            }
            ui.text(tr("Bypass proxy for")).text_sm().muted();
            ui.text_input(&mut proxy.bypass_proxy)
                .placeholder("localhost, 127.0.0.1, *.internal")
                .w_fill();
        }
        ui.separator();
        ui.text(tr("Client certificates"))
            .text_sm()
            .muted()
            .font_bold();
        ui.checkbox(
            &mut certs.enabled,
            tr("Send client certificates to matching hosts"),
        );
        let mut remove_cert: Option<usize> = None;
        for (index, cert) in certs.certs.iter_mut().enumerate() {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("#{}", index + 1)).text_sm().muted().w(24);
                ui.text_input(&mut cert.domain)
                    .placeholder(tr("Host, e.g. api.example.com"))
                    .w(240);
                let kinds: Vec<(usize, &str)> =
                    vec![(0, tr("PEM (cert + key)")), (1, tr("PFX / PKCS#12"))];
                let mut kind_index = if cert.kind.eq_ignore_ascii_case("pfx") {
                    1
                } else {
                    0
                };
                if ui.select(&mut kind_index, &kinds).w(170).changed() {
                    cert.kind = if kind_index == 1 { "pfx" } else { "cert" }.to_string();
                }
                if ui
                    .button(tr("Remove"))
                    .small()
                    .ghost()
                    .icon(IconName::Trash)
                    .clicked()
                {
                    remove_cert = Some(index);
                }
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if cert.kind.eq_ignore_ascii_case("pfx") {
                    ui.text_input(&mut cert.pfx_file_path)
                        .placeholder(tr("PFX file path"))
                        .w_fill();
                    ui.text_input(&mut cert.passphrase)
                        .password()
                        .placeholder(tr("Passphrase"))
                        .w(190);
                } else {
                    ui.text_input(&mut cert.cert_file_path)
                        .placeholder(tr("Certificate PEM path"))
                        .w_fill();
                    ui.text_input(&mut cert.key_file_path)
                        .placeholder(tr("Private key PEM path"))
                        .w_fill();
                }
            });
            ui.separator();
        }
        if let Some(index) = remove_cert {
            certs.certs.remove(index);
        }
        ui.row().gap(8).children(|ui| {
            if ui
                .button(tr("Add certificate"))
                .small()
                .outline()
                .icon(IconName::Plus)
                .clicked()
            {
                certs.certs.push(ClientCertificate::default());
            }
            ui.text(tr("Relative paths resolve against the collection folder."))
                .text_sm()
                .muted();
        });
        ui.separator();
        ui.text(tr("Cookies")).text_sm().muted().font_bold();
        ui.row().gap(8).children(|ui| {
            if ui.button(tr("Refresh")).small().outline().clicked() {
                if let Some(root) = collection_root {
                    *stored_cookies = cookies::list(root);
                }
            }
            if ui
                .button(tr("Clear cookies"))
                .small()
                .outline()
                .icon(IconName::Trash)
                .clicked()
            {
                if let Some(root) = collection_root {
                    let _ = cookies::clear(root);
                }
                stored_cookies.clear();
            }
        });
        if stored_cookies.is_empty() {
            ui.text(tr("No cookies stored yet.")).text_sm().muted();
        } else {
            ui.scroll().h(140).w_fill().children(|ui| {
                for cookie in stored_cookies.iter() {
                    let mut value: String = cookie.value.chars().take(80).collect();
                    if cookie.value.chars().count() > 80 {
                        value.push('…');
                    }
                    ui.row().w_fill().gap(10).items_center().children(|ui| {
                        ui.text(cookie.domain.as_str()).mono().text_sm().w(180);
                        ui.text(cookie.name.as_str()).text_sm().w(140);
                        ui.text(value.as_str()).text_sm().muted();
                    });
                }
            });
        }
    });
}

fn auth_field_mut<'a>(fields: &'a mut Vec<KeyValue>, key: &str) -> &'a mut String {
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

fn request_panel(ui: &mut Ui<'_>, editor: &mut Editor, sending: bool) -> EditorAction {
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
                .button(if editor.dirty() {
                    tr("Save *")
                } else {
                    tr("Save")
                })
                .small()
                .outline()
                .icon(IconName::Save)
                .clicked()
            {
                action = EditorAction::Save;
            }
            if ui
                .button(if editor.dirty() {
                    tr("Send *")
                } else {
                    tr("Send")
                })
                .primary()
                .icon(IconName::Send)
                .clicked()
                || submitted
            {
                action = EditorAction::Send;
            }
            if sending
                && ui
                    .button(tr("Cancel"))
                    .small()
                    .outline()
                    .icon(IconName::Close)
                    .clicked()
            {
                action = EditorAction::Cancel;
            }
        });
        let tabs = request_tabs();
        scrollable_tabs(ui, &mut editor.tab, &tabs);
        ui.scroll().h_fill().children(|ui| match editor.tab {
            0 => {
                ui.text(tr("Query parameters"))
                    .text_sm()
                    .muted()
                    .font_bold();
                kv_editor(ui, &mut editor.request.query, tr("Key"), tr("Value"));
                ui.separator();
                ui.text(tr("Path parameters")).text_sm().muted().font_bold();
                kv_editor(ui, &mut editor.request.path_params, tr("Name"), tr("Value"));
            }
            1 => body_tab(ui, editor),
            2 => {
                ui.text(tr("Headers")).text_sm().muted().font_bold();
                kv_editor(ui, &mut editor.request.headers, "Header", tr("Value"));
            }
            3 => auth_tab(ui, editor),
            4 => {
                ui.text(tr("Pre-request variables"))
                    .text_sm()
                    .muted()
                    .font_bold();
                kv_editor(ui, &mut editor.request.vars_pre, "Variable", tr("Value"));
                ui.separator();
                ui.text(tr("Post-response variables"))
                    .text_sm()
                    .muted()
                    .font_bold();
                kv_editor(ui, &mut editor.request.vars_post, "Variable", tr("Value"));
            }
            5 => {
                ui.text(tr("Pre-request script"))
                    .text_sm()
                    .muted()
                    .font_bold();
                ui.text_input(&mut editor.request.script_pre)
                    .multiline(10)
                    .w_fill();
                ui.separator();
                ui.text(tr("Post-response script"))
                    .text_sm()
                    .muted()
                    .font_bold();
                ui.text_input(&mut editor.request.script_post)
                    .multiline(10)
                    .w_fill();
            }
            6 => {
                ui.text(tr("Assertions")).text_sm().muted().font_bold();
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
            }
            7 => {
                ui.text(tr("Tests")).text_sm().muted().font_bold();
                ui.text_input(&mut editor.request.tests)
                    .multiline(14)
                    .w_fill();
            }
            8 => {
                ui.text(tr("Documentation")).text_sm().muted().font_bold();
                ui.text_input(&mut editor.request.docs)
                    .multiline(16)
                    .w_fill();
            }
            9 => {
                ui.text(tr("App")).text_sm().muted().font_bold();
                ui.text("The official app preview turns a request into a small interface.")
                    .muted()
                    .text_sm();
                ui.text("This feature is not implemented in the Rust version yet.")
                    .muted()
                    .text_sm();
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
        ui.text(tr("Body")).text_sm().muted().font_bold();
        if ui.select(&mut index, &labels).w(190).changed() {
            editor.request.body_kind = BodyKind::ALL[index];
        }
        if editor.request.body_kind == BodyKind::Json
            && ui.button(tr("Format JSON")).small().outline().clicked()
        {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&editor.request.body_text)
            {
                if let Ok(pretty) = serde_json::to_string_pretty(&value) {
                    editor.request.body_text = pretty;
                }
            }
        }
    });
    match editor.request.body_kind {
        BodyKind::None => {
            ui.text(tr("This request has no body.")).muted().text_sm();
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
            kv_editor(ui, &mut editor.request.body_form, "Field", tr("Value"));
        }
        BodyKind::File => {
            ui.text("File path").text_sm().muted().font_bold();
            kv_editor(ui, &mut editor.request.body_form, "File", "Path");
        }
    }
}

fn auth_tab(ui: &mut Ui<'_>, editor: &mut Editor) {
    auth_editor(
        ui,
        &mut editor.request.auth_mode,
        &mut editor.request.auth_fields,
    );
}

/// The auth editor shared by the request pane and the settings dialogs.
fn auth_editor(ui: &mut Ui<'_>, mode: &mut AuthMode, fields: &mut Vec<KeyValue>) {
    let mut modes = AuthMode::SUPPORTED_MODES.to_vec();
    // Keep modes found in existing files selectable even when the core
    // cannot execute them yet, so opening a file never silently rewrites it.
    if !modes.contains(mode) {
        modes.push(*mode);
    }
    let labels: Vec<(usize, &str)> = modes
        .iter()
        .enumerate()
        .map(|(index, mode)| (index, mode.label()))
        .collect();
    let mut index = modes
        .iter()
        .position(|candidate| *candidate == *mode)
        .unwrap_or(0);
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text(tr("Auth")).text_sm().muted().font_bold();
        if ui.select(&mut index, &labels).w(200).changed() {
            *mode = modes[index];
        }
    });
    ui.separator();
    match mode {
        AuthMode::None => {
            ui.text(tr("No authentication is added by this request."))
                .muted()
                .text_sm();
        }
        AuthMode::Inherit => {
            ui.text(tr(
                "Uses the auth configured on the parent folder or collection.",
            ))
            .muted()
            .text_sm();
        }
        AuthMode::Basic => {
            ui.text(tr("Username")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "username")).w_fill();
            ui.text(tr("Password")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "password"))
                .password()
                .w_fill();
        }
        AuthMode::Bearer => {
            ui.text(tr("Token")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "token"))
                .password()
                .w_fill();
        }
        AuthMode::ApiKey => {
            ui.text(tr("Key")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "key")).w_fill();
            ui.text(tr("Value")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "value"))
                .password()
                .w_fill();
            ui.text(tr("Placement")).text_sm().muted();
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
        }
        AuthMode::Digest | AuthMode::Wsse => {
            ui.text(tr("Username")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "username")).w_fill();
            ui.text(tr("Password")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "password"))
                .password()
                .w_fill();
        }
        AuthMode::OAuth2 => {
            ui.text(tr("Grant type")).text_sm().muted();
            let mut grant = if auth_field_str(fields, "grant_type").eq_ignore_ascii_case("password")
            {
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
            ui.text(tr("Access token URL")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "access_token_url"))
                .w_fill();
            ui.text(tr("Client ID")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "client_id")).w_fill();
            ui.text(tr("Client secret")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "client_secret"))
                .password()
                .w_fill();
            ui.text(tr("Scope")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "scope")).w_fill();
            if auth_field_str(fields, "grant_type").eq_ignore_ascii_case("password") {
                ui.text(tr("Username")).text_sm().muted();
                ui.text_input(auth_field_mut(fields, "username")).w_fill();
                ui.text(tr("Password")).text_sm().muted();
                ui.text_input(auth_field_mut(fields, "password"))
                    .password()
                    .w_fill();
            }
        }
        AuthMode::Ntlm => {
            ui.text(tr("Username")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "username")).w_fill();
            ui.text(tr("Password")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "password"))
                .password()
                .w_fill();
            ui.text(tr("Domain")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "domain"))
                .placeholder(tr("Optional, or use DOMAIN\\user"))
                .w_fill();
        }
        AuthMode::Oauth1 => {
            ui.text(tr("Consumer key")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "consumerKey"))
                .w_fill();
            ui.text(tr("Consumer secret")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "consumerSecret"))
                .password()
                .w_fill();
            ui.text(tr("Access token")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "accessToken"))
                .w_fill();
            ui.text(tr("Token secret")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "accessTokenSecret"))
                .password()
                .w_fill();
            ui.text(tr("Signature method")).text_sm().muted();
            let methods = ["HMAC-SHA1", "HMAC-SHA256", "PLAINTEXT"];
            let mut method_index = methods
                .iter()
                .position(|method| auth_field_str(fields, "signatureMethod") == *method)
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
                *auth_field_mut(fields, "signatureMethod") = methods[method_index].to_string();
            }
            ui.text(tr("Add params to")).text_sm().muted();
            let placements = ["header", "query", "body"];
            let mut placement_index = placements
                .iter()
                .position(|placement| auth_field_str(fields, "placement") == *placement)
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
                *auth_field_mut(fields, "placement") = placements[placement_index].to_string();
            }
            ui.text(tr("Realm")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "realm"))
                .placeholder(tr("Optional"))
                .w_fill();
            ui.text(tr("Nonce")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "nonce"))
                .placeholder(tr("Auto-generated"))
                .w_fill();
            ui.text(tr("Timestamp")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "timestamp"))
                .placeholder(tr("Current Unix time"))
                .w_fill();
            ui.text(tr("Version")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "version"))
                .placeholder("1.0")
                .w_fill();
        }
        AuthMode::AwsV4 => {
            ui.text(tr("Access key ID")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "accessKeyId"))
                .w_fill();
            ui.text(tr("Secret access key")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "secretAccessKey"))
                .password()
                .w_fill();
            ui.text(tr("Session token")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "sessionToken"))
                .password()
                .w_fill();
            ui.text(tr("Service")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "service")).w_fill();
            ui.text(tr("Region")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "region")).w_fill();
        }
        AuthMode::EdgeGrid => {
            ui.text(tr("Client token")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "clientToken"))
                .password()
                .w_fill();
            ui.text(tr("Access token")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "accessToken"))
                .password()
                .w_fill();
            ui.text(tr("Client secret")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "clientSecret"))
                .password()
                .w_fill();
            ui.text(tr("Nonce")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "nonce"))
                .placeholder(tr("Auto-generated"))
                .w_fill();
            ui.text(tr("Timestamp")).text_sm().muted();
            ui.text_input(auth_field_mut(fields, "timestamp"))
                .placeholder("20260101T00:00:00+0000")
                .w_fill();
        }
    }
}

/// Reads one auth field's value without creating it.
fn auth_field_str(fields: &[KeyValue], key: &str) -> String {
    fields
        .iter()
        .find(|field| field.key.eq_ignore_ascii_case(key))
        .map(|field| field.value.clone())
        .unwrap_or_default()
}

fn settings_tab(ui: &mut Ui<'_>, editor: &mut Editor) {
    let t = ui.theme();
    ui.text(tr("Request settings"))
        .text_sm()
        .muted()
        .font_bold();
    let mut follow = editor.request.follow_redirects.unwrap_or(true);
    if ui.checkbox(&mut follow, tr("Follow redirects")).changed() {
        editor.request.follow_redirects = Some(follow);
    }
    let mut verify = editor.request.verify_tls.unwrap_or(true);
    if ui
        .checkbox(&mut verify, tr("Verify TLS certificate"))
        .changed()
    {
        editor.request.verify_tls = Some(verify);
    }
    let mut encode = editor.request.encode_url.unwrap_or(false);
    if ui.checkbox(&mut encode, tr("Encode URL")).changed() {
        editor.request.encode_url = Some(encode);
    }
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
    ui.text(tr("Use 0 for no timeout, for example with SSE streams."))
        .text_sm()
        .muted();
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

fn response_panel(ui: &mut Ui<'_>, editor: &mut Editor, sending: bool) -> ResponseAction {
    let t = ui.theme();
    let mut action = ResponseAction::None;
    let live_events = editor.events.clone();
    let run_events = editor
        .response
        .as_ref()
        .map(|run| run.events.clone())
        .unwrap_or_default();
    let has_events = !run_events.is_empty() || !live_events.is_empty();
    let show_schema = editor.request.body_kind == BodyKind::Graphql;
    let content_type = editor
        .response
        .as_ref()
        .and_then(|run| run.response.as_ref())
        .and_then(|response| {
            response
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                .map(|(_, value)| value.clone())
        })
        .unwrap_or_default();
    let response_image = editor.response_image.clone();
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
                ui.text(tr("Response")).font_bold();
                if sending {
                    ui.text(tr("Sending...")).text_sm().muted();
                }
                if !live_events.is_empty() {
                    ui.text(format_args!("{} events", live_events.len()))
                        .text_sm()
                        .muted();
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
                let tabs = response_tabs(has_events, show_schema);
                scrollable_tabs(ui, response_tab, &tabs);
                match *response_tab {
                    0 => {
                        action = response_body(
                            ui,
                            run,
                            &mut editor.response_search,
                            &mut editor.response_highlight,
                            response_image.as_ref(),
                            &content_type,
                        );
                    }
                    1 => response_headers(ui, run),
                    2 => response_timeline(ui, run),
                    3 => response_tests(ui, run),
                    4 => response_events(ui, &run_events),
                    _ => gql_schema_panel(
                        ui,
                        &mut editor.gql_schema_search,
                        editor.gql_schema.as_ref(),
                        editor.gql_schema_error.as_ref(),
                    ),
                }
            } else if has_events || show_schema {
                let tabs = response_tabs(has_events, show_schema);
                scrollable_tabs(ui, response_tab, &tabs);
                if *response_tab == 4 {
                    response_events(ui, &live_events);
                } else {
                    gql_schema_panel(
                        ui,
                        &mut editor.gql_schema_search,
                        editor.gql_schema.as_ref(),
                        editor.gql_schema_error.as_ref(),
                    );
                }
            } else {
                ui.text(tr("No response yet. Press Send to make a request."))
                    .muted()
                    .text_sm();
            }
        });
    action
}

/// The GraphQL schema browser built from the introspected schema.
fn gql_schema_panel(
    ui: &mut Ui<'_>,
    search: &mut String,
    schema: Option<&GqlSchema>,
    error: Option<&String>,
) {
    let t = ui.theme();
    if let Some(error) = error {
        ui.text(tr("Failed to load the GraphQL schema."))
            .text_sm()
            .text_color(t.danger);
        ui.text(error.clone()).text_sm().muted();
        return;
    }
    let Some(schema) = schema else {
        ui.text(tr("Send the request to load the GraphQL schema."))
            .text_sm()
            .muted();
        return;
    };
    ui.row().w_fill().gap(8).items_center().children(|ui| {
        ui.text_input(search)
            .placeholder(tr("Filter types and fields"))
            .w_fill();
    });
    let filter = search.trim().to_ascii_lowercase();
    let visible = |name: &str| filter.is_empty() || name.to_ascii_lowercase().contains(&filter);
    ui.scroll().h_fill().children(|ui| {
        for (title, root_name) in [
            ("Query", &schema.query_type),
            ("Mutation", &schema.mutation_type),
            ("Subscription", &schema.subscription_type),
        ] {
            let Some(type_def) = schema.root(root_name) else {
                continue;
            };
            let fields: Vec<&GqlField> = type_def
                .fields
                .iter()
                .filter(|field| {
                    visible(&field.name) || field.args.iter().any(|arg| visible(&arg.name))
                })
                .collect();
            if !filter.is_empty() && fields.is_empty() {
                continue;
            }
            ui.text(title).font_bold().text_color(t.accent);
            for field in fields {
                gql_field_line(ui, field);
            }
            ui.separator();
        }
        ui.text(tr("Types")).font_bold();
        let mut shown_any = false;
        for ty in &schema.types {
            let is_root = Some(&ty.name) == schema.query_type.as_ref()
                || Some(&ty.name) == schema.mutation_type.as_ref()
                || Some(&ty.name) == schema.subscription_type.as_ref();
            if is_root {
                continue;
            }
            let type_visible = visible(&ty.name)
                || ty.fields.iter().any(|field| visible(&field.name))
                || ty.input_fields.iter().any(|field| visible(&field.name))
                || ty.enum_values.iter().any(|value| visible(value));
            if !type_visible {
                continue;
            }
            shown_any = true;
            ui.text(format_args!("{} · {}", ty.name, ty.kind))
                .font_bold()
                .text_color(t.accent);
            match ty.kind.as_str() {
                "ENUM" => {
                    for value in &ty.enum_values {
                        ui.text(value.as_str()).mono().text_sm();
                    }
                }
                "INPUT_OBJECT" => {
                    for field in &ty.input_fields {
                        gql_field_line(ui, field);
                    }
                }
                "SCALAR" => {
                    if let Some(description) = &ty.description {
                        ui.text(description.clone()).text_sm().muted();
                    }
                }
                _ => {
                    for field in &ty.fields {
                        gql_field_line(ui, field);
                    }
                }
            }
            ui.separator();
        }
        if !shown_any && !filter.is_empty() {
            ui.text(tr("No types match the filter.")).text_sm().muted();
        }
    });
}

/// One field line in the schema browser: `name(arg: Type = default): ReturnType`.
fn gql_field_line(ui: &mut Ui<'_>, field: &GqlField) {
    let mut line = format!("{}(", field.name);
    for (index, arg) in field.args.iter().enumerate() {
        if index > 0 {
            line.push_str(", ");
        }
        line.push_str(&arg.name);
        line.push_str(": ");
        line.push_str(&arg.type_ref);
        if let Some(default) = &arg.default_value {
            line.push_str(&format!(" = {default}"));
        }
    }
    line.push_str("): ");
    line.push_str(&field.type_ref);
    ui.text(line).mono().text_sm();
}

/// The server-sent events received while the response was streamed.
fn response_events(ui: &mut Ui<'_>, events: &[SseEvent]) {
    let t = ui.theme();
    if events.is_empty() {
        ui.text(tr("No server-sent events yet.")).text_sm().muted();
        return;
    }
    ui.scroll().h_fill().children(|ui| {
        for (index, event) in events.iter().enumerate() {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                ui.text(format!("#{}", index + 1)).text_sm().muted().w(32);
                ui.text(event.event.as_str())
                    .text_sm()
                    .font_bold()
                    .text_color(t.accent);
                if let Some(id) = event.id.as_ref() {
                    ui.text(format!("id: {id}")).text_sm().muted();
                }
                if let Some(retry) = event.retry {
                    ui.text(format!("retry: {retry}")).text_sm().muted();
                }
            });
            if let Some(comment) = event.comment.as_ref() {
                ui.text(format!(": {comment}")).text_sm().muted();
            }
            if !event.data.is_empty() {
                ui.text(event.data.as_str()).mono().text_sm();
            }
            ui.separator();
        }
    });
}

/// The response body with a copy/download toolbar and a line filter.
fn response_body(
    ui: &mut Ui<'_>,
    run: &RequestRun,
    search: &mut String,
    highlight_enabled: &mut bool,
    image: Option<&cpui::Bitmap>,
    content_type: &str,
) -> ResponseAction {
    let t = ui.theme();
    let mut action = ResponseAction::None;
    let body = run
        .response
        .as_ref()
        .map(|response| response.pretty_body())
        .unwrap_or_default();
    let kind = highlight::kind_for_content_type(content_type);
    ui.row().w_fill().gap(6).items_center().children(|ui| {
        if ui
            .button(tr("Copy"))
            .small()
            .outline()
            .icon(IconName::Copy)
            .clicked()
        {
            ui.copy_text(body.clone());
        }
        if ui
            .button(tr("Download"))
            .small()
            .outline()
            .icon(IconName::Download)
            .clicked()
        {
            action = ResponseAction::Download(body.clone());
        }
        ui.spacer();
        if image.is_none() && kind != highlight::HighlightKind::Plain {
            ui.checkbox(highlight_enabled, tr("Syntax highlighting"));
        }
        ui.text_input(search).placeholder(tr("Filter lines")).w(180);
    });
    ui.scroll().h_fill().children(|ui| {
        if let Some(error) = &run.error {
            ui.text(error).text_color(t.danger);
            ui.separator();
        }
        if let Some(bitmap) = image {
            ui.image(bitmap);
            return;
        }
        if body.trim().is_empty() {
            ui.text(tr("(empty response body)")).muted().text_sm();
            return;
        }
        // Highlight only manageable bodies; the rest falls back to plain text.
        if *highlight_enabled
            && kind != highlight::HighlightKind::Plain
            && search.trim().is_empty()
            && body.chars().count() <= 200_000
        {
            let spans = highlight::highlight(kind, &body);
            ui.rich_text::<()>(|rt| {
                for span in &spans {
                    let color = match span.token {
                        highlight::HighlightToken::Key | highlight::HighlightToken::Tag => t.accent,
                        highlight::HighlightToken::Str => t.success,
                        highlight::HighlightToken::Number => t.warning,
                        highlight::HighlightToken::Bool | highlight::HighlightToken::Null => {
                            t.danger
                        }
                        highlight::HighlightToken::Comment => t.muted_foreground,
                        highlight::HighlightToken::Attr => t.warning,
                        _ => t.foreground,
                    };
                    rt.text(&span.text).mono().text_color(color);
                }
            })
            .text_sm();
            return;
        }
        let needle = search.trim().to_lowercase();
        if needle.is_empty() {
            ui.text(truncate_for_display(&body))
                .mono()
                .text_sm()
                .selectable();
            return;
        }
        let lines: Vec<&str> = body.lines().collect();
        let matches: Vec<(usize, &str)> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| line.to_lowercase().contains(&needle))
            .map(|(index, line)| (index, *line))
            .collect();
        ui.text(format_args!(
            "{}/{} lines match \u{201c}{}\u{201d}",
            matches.len(),
            lines.len(),
            search.trim()
        ))
        .text_sm()
        .muted();
        ui.separator();
        for (index, line) in matches.iter().take(500) {
            ui.row().w_fill().gap(8).children(|ui| {
                ui.text(format_args!("{}", index + 1))
                    .mono()
                    .text_sm()
                    .text_color(t.muted_foreground)
                    .w(48);
                ui.text((*line).to_string()).mono().text_sm().selectable();
            });
        }
        if matches.len() > 500 {
            ui.text(format_args!("... and {} more lines", matches.len() - 500))
                .text_sm()
                .muted();
        }
    });
    action
}

/// Decodes the response body into an image when the content type is a picture.
fn decode_response_image(response: &Option<HttpResponse>) -> Option<cpui::Bitmap> {
    let response = response.as_ref()?;
    let content_type = response
        .headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.to_ascii_lowercase())
        .unwrap_or_default();
    let bytes: &[u8] = &response.body;
    if bytes.is_empty() || !content_type.starts_with("image/") {
        return None;
    }
    if content_type.contains("png") {
        return cpui::Bitmap::from_png(bytes).ok();
    }
    if content_type.contains("jpeg") || content_type.contains("jpg") {
        return cpui::Bitmap::from_jpeg(bytes).ok();
    }
    if content_type.contains("webp") {
        return cpui::Bitmap::from_webp(bytes).ok();
    }
    cpui::Bitmap::from_png(bytes)
        .ok()
        .or_else(|| cpui::Bitmap::from_jpeg(bytes).ok())
        .or_else(|| cpui::Bitmap::from_webp(bytes).ok())
}

fn response_headers(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    if let Some(response) = &run.response {
        if response.headers.is_empty() {
            ui.text(tr("(no headers)")).muted().text_sm();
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
        ui.text(tr("No assertions or tests in this request."))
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
            ui.text(if assertion.passed {
                tr("PASS")
            } else {
                tr("FAIL")
            })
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
            ui.text(if test.passed { tr("PASS") } else { tr("FAIL") })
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
        ui.text(tr("Logs")).text_sm().muted().font_bold();
        for log in &run.logs {
            ui.text(log.clone()).mono().text_sm().selectable();
        }
    }
}

/// The official Timeline tab: request metadata followed by what was sent.
fn response_timeline(ui: &mut Ui<'_>, run: &RequestRun) {
    let t = ui.theme();
    ui.text(tr("Summary")).text_sm().muted().font_bold();
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Method")).text_sm().muted().w(120);
        ui.text(run.method.clone()).mono().text_sm();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("URL")).text_sm().muted().w(120);
        ui.text(run.url.clone()).mono().text_sm().selectable();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Status")).text_sm().muted().w(120);
        match run.status {
            Some(status) => {
                let color = if (200..300).contains(&status) {
                    t.success
                } else if (400..500).contains(&status) {
                    t.warning
                } else {
                    t.danger
                };
                ui.text(format_args!("{status} {}", run.status_text))
                    .mono()
                    .text_sm()
                    .text_color(color);
            }
            None => {
                let label = run
                    .error
                    .clone()
                    .unwrap_or_else(|| "no response".to_string());
                ui.text(label).text_sm().text_color(t.danger);
            }
        }
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Duration")).text_sm().muted().w(120);
        ui.text(format_args!("{} ms", run.duration_ms))
            .mono()
            .text_sm();
    });
    ui.row().w_fill().gap(8).children(|ui| {
        ui.text(tr("Response size")).text_sm().muted().w(120);
        ui.text(human_size(run.response_size)).mono().text_sm();
    });
    ui.separator();
    ui.text(tr("Sent headers")).text_sm().muted().font_bold();
    for (name, value) in &run.sent_headers {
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
    if !run.sent_body.trim().is_empty() {
        ui.separator();
        ui.text(tr("Sent body")).text_sm().muted().font_bold();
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

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}\u{2026}")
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

/// Builds the interface theme from resolved theme colors.
fn build_theme(colors: &ResolvedColors, dark: bool, font_size: f32) -> Theme {
    let base = if dark { Theme::dark() } else { Theme::light() };
    let mut theme = Theme {
        background: Color::hex(colors.frame),
        foreground: Color::hex(colors.text),
        surface: Color::hex(colors.card),
        muted: Color::hex(colors.panel),
        muted_foreground: Color::hex(colors.text_muted),
        border: Color::hex(colors.border),
        border_strong: Color::hex(colors.border_strong),
        danger: Color::hex(colors.danger),
        success: Color::hex(colors.success),
        warning: Color::hex(colors.warning),
        radius: 4.0,
        radius_sm: 3.0,
        radius_lg: 6.0,
        ..base
    };
    theme = theme.with_accent(Color::hex(colors.accent));
    if let Some(selection) = colors.selection {
        theme.selection = Color::hex(selection).alpha(0.30);
    }
    theme.with_font_size(font_size)
}

fn cpui_appearance(mode: AppearanceMode) -> Appearance {
    match mode {
        AppearanceMode::System => Appearance::System,
        AppearanceMode::Light => Appearance::Light,
        AppearanceMode::Dark => Appearance::Dark,
    }
}

fn main() -> Result<(), cpui::Error> {
    let initial = std::env::args().nth(1).map(PathBuf::from);
    let icon = cpui::Bitmap::from_png(LOGO_PNG).ok();
    let mut options = Options::new("Bruno")
        .size(1360, 860)
        .min_size(960, 600)
        .decorations(false);
    if let Some(icon) = icon {
        options = options.icon(icon);
    }
    cpui::run(options, BrunoApp::new(initial))
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use bruno_core::theme::ThemeSet;
    use cpui::{Context, Offscreen};

    struct Demo {
        text: String,
    }

    impl App for Demo {
        fn ui(&mut self, ui: &mut Ui<'_>) {
            let t = ui.theme();
            ui.column()
                .w_fill()
                .h_fill()
                .bg(t.background)
                .children(|ui| {
                    ui.row().w_fill().gap(8).children(|ui| {
                        ui.text_input(&mut self.text).placeholder("url").w_fill();
                    });
                    ui.scroll().h_fill().children(|ui| {
                        ui.text(tr("Query parameters")).text_sm();
                    });
                });
        }
    }

    #[test]
    fn dark_theme_renders_dark_inputs() {
        let light = ThemeSet::default().resolve("bruno-light", false);
        let dark = ThemeSet::default().resolve("bruno-dark", true);
        let mut ctx = Context::new(Theme::light());
        ctx.set_themes(
            build_theme(&light, false, 13.0),
            build_theme(&dark, true, 13.0),
        );
        ctx.set_appearance(Appearance::Dark);
        assert!(
            ctx.theme().is_dark(),
            "context theme should be dark after set_appearance"
        );
        let mut target = Offscreen::new(800.0, 600.0, 1.0).expect("target");
        let mut app = Demo {
            text: String::new(),
        };
        for _ in 0..30 {
            ctx.frame(&mut target, &mut app);
        }
        let snap = target.snapshot();
        // Sample the center of the text input row near the top.
        let sample = |x: usize, y: usize| snap.pixels[y * snap.width as usize + x];
        let px = sample(400usize, 16usize);
        let (r, g, b) = ((px >> 16) & 0xff, (px >> 8) & 0xff, px & 0xff);
        assert!(
            r < 0x60 && g < 0x60 && b < 0x60,
            "text input should be dark, got {r:02x}{g:02x}{b:02x}"
        );
    }
}
