//! APICat desktop app, built with the CPUI immediate-mode toolkit.
//!
//! Layout follows the official Bruno app: a frameless title bar, a collection
//! sidebar, request tabs, a request/response split pane and a status bar.
// The desktop app opens without a console window in release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::collections::{HashMap, HashSet};
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

use crate::request::{auth_field_mut, request_panel, url_bar, InheritedAuthInfo};
use crate::response::{response_panel, ResponseFormat};
use crate::theme::{build_theme, cpui_appearance};
use apicat_core::collection::{
    all_requests, collection_file, create_collection, create_collection_with_format,
    create_environment, create_folder_with, create_request_from_curl, create_request_with,
    create_websocket_request_with, delete_environment, delete_folder, delete_request,
    duplicate_item, folder_file, load_collection, move_item, paste_item, read_request,
    rename_collection, rename_environment, rename_folder, rename_request, sanitize_file_name,
    save_collection_config, save_defaults, save_environment, save_request, InsertPosition,
};
use apicat_core::cookies;
use apicat_core::curl::parse_curl;
use apicat_core::docs::{
    collection_markdown_with, exportable_requests, folder_export_collection,
    request_export_collection, request_markdown, request_markdown_with, swagger_html,
    with_environment, ExportContext,
};
use apicat_core::git;
use apicat_core::har::import_har;
use apicat_core::highlight;
use apicat_core::history::{History, HistoryEntry};
use apicat_core::http::HttpResponse;
use apicat_core::insomnia::import_insomnia;
use apicat_core::model::{
    AuthMode, BodyKind, ClientCertificate, ClientCertificateSettings, Collection, Item, ItemKind,
    KeyValue, ProxyConfig, Request, RequestDefaults, SecretVar,
};
use apicat_core::openapi::{export_openapi, import_openapi};
use apicat_core::postman::{export_postman, import_postman, import_postman_environment};
use apicat_core::runner::{run_path, run_single, RequestRun, RunOptions, RunSummary};
use apicat_core::runner_configs::{
    CollectionPresets, RunnerConfigRecord, RunnerConfigs, RunnerPreset,
};
use apicat_core::search::search;
use apicat_core::settings::{AppearanceMode, Settings, UiLanguage, ZOOM_MAX, ZOOM_MIN};
use apicat_core::sse::SseEvent;
mod i18n;

mod chrome;
mod code_editor;
mod collection;
mod cookie_ui;
mod dialogs;
mod docs_editor;
mod env_editor;
mod git_panel;
mod keybindings;
mod markdown;
use docs_editor::DocsEditorState;
mod request;
mod response;
mod response_fields;
mod response_history;
mod runner;
mod send;
mod sidebar;
mod tabs;
mod theme;
mod vars_sidebar;
mod ws;
use apicat_core::theme::{
    create_theme_file, entries as theme_entries, import_vscode, themes_dir, ResolvedColors,
    ThemeSet,
};
use cpui::{
    Align, App, AppControl, Appearance, Color, FileDialog, FileDialogOutcome, IconName, Key,
    Options, Shortcut, Theme, Ui, Waker,
};
use i18n::{tr, trf};

/// Which field a new-item dialog error belongs to, so it shows and clears
/// with the input it is about.
const FIELD_NAME: usize = 0;
const FIELD_FILE_NAME: usize = 1;
const FIELD_COMMAND: usize = 2;

const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "DELETE", "PATCH", "OPTIONS", "HEAD", "TRACE", "CONNECT",
];
/// Tab order mirrors the official request pane: Params, Body, Headers, Auth,
/// Vars, Script, Assert, Tests, Docs, Settings. The official app-preview tab
/// is intentionally not included.
/// Counts folders recursively for the collection overview.
const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");
const WINDOW_ICON_PNG: &[u8] = include_bytes!("../assets/window-icon.png");

const TITLE_BAR_HEIGHT: f32 = 36.0;
const SIDEBAR_WIDTH: f32 = 250.0;
const TAB_BAR_HEIGHT: f32 = 36.0;
const TAB_WIDTH: f32 = 160.0;
const STATUS_BAR_HEIGHT: f32 = 32.0;

/// The temp directory holding this session's transient requests, keyed by
/// process id like the official app. Directories of earlier sessions are
/// dead drafts and are removed on startup.
fn transient_dir() -> PathBuf {
    let root = apicat_core::paths::app_data_dir().join("tmp");
    let _ = std::fs::create_dir_all(&root);
    let current = format!("transient-{}", std::process::id());
    if let Ok(entries) = std::fs::read_dir(&root) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with("transient-") && name != current {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
    }
    let dir = root.join(current);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

#[derive(Clone, PartialEq, Eq)]
enum EditorAction {
    None,
    Save,
    Send,
    /// The user asked for the Generate Code dialog for this request.
    GenerateCode,
    /// Generate Code was pressed while the URL is empty.
    MissingUrl,
    /// A cURL command was pasted into the URL bar: true when imported, false
    /// when it had no URL.
    CurlResult(bool),
    /// A table's braces button: turn the row's value into a variable.
    /// (row index, table: 0 = query params, 1 = headers)
    SetAsVariable {
        row: usize,
        table: u8,
    },
    /// Send a saved example as a transient request.
    TryExample(usize),
    /// The auth tab's Inherit panel link: open the collection settings.
    OpenCollectionSettings,
    /// The auth tab's Inherit panel link for a folder source: open that
    /// folder's settings on its Auth tab.
    OpenFolderSettings(PathBuf),
    /// The OAuth1 private key Upload File button: pick a key file.
    UploadOAuth1Key,
    /// Open the active WebSocket request's connection.
    ConnectWs,
    /// Close the active WebSocket request's connection.
    DisconnectWs,
    /// Send one saved WebSocket message.
    WsSend(usize),
    /// Append a saved WebSocket message.
    WsAddMessage,
    /// Remove one saved WebSocket message.
    WsDeleteMessage(usize),
}

/// An action requested from the response pane.
enum ResponseAction {
    None,
    /// Save the response body to a file chosen by the user.
    Download(String),
    /// Save the current request and response as an example.
    SaveExample,
    /// Open the response field picker for assertions and variables.
    OpenFields,
    /// Drop the shown response, as the official Clear response action does.
    Clear,
}

/// An action requested from the sidebar tree by a click or a context menu.
enum SidebarAction {
    NewRequest(PathBuf),
    NewWebSocket(PathBuf),
    NewFolder(PathBuf),
    /// Creates an untitled request straight away, as the sidebar's
    /// "+ Add request" empty-state menu does.
    NewUntitled {
        parent: PathBuf,
        websocket: bool,
    },
    /// Opens a request at its Examples pane from a sidebar example row.
    OpenExample(PathBuf, usize),
    Rename(PathBuf, bool),
    Duplicate(PathBuf),
    Delete(PathBuf, bool),
    FolderSettings(PathBuf),
    CollectionSettings,
    RunFolder(PathBuf),
    RunCollection,
    GenerateCode(PathBuf),
    /// Move a request or folder into a folder, at a position among siblings.
    Move {
        source: PathBuf,
        is_folder: bool,
        target_dir: PathBuf,
        position: InsertPosition,
    },
    /// Remember an item for Paste.
    Copy(PathBuf, bool),
    /// Copy the remembered item into a folder.
    Paste(PathBuf),
    CopyUrl(PathBuf),
    /// Export one request's documentation as a Markdown or an HTML file.
    ExportRequestMarkdown(PathBuf),
    ExportRequestHtml(PathBuf),
    /// Export one folder's documentation as a Markdown or an HTML file.
    ExportFolderMarkdown(PathBuf),
    ExportFolderHtml(PathBuf),
    ExportCollectionMarkdown,
    ExportCollectionHtml,
    ExportCollectionPostman,
    ExportCollectionOpenApi,
    ShowInFolder(PathBuf),
    Refresh,
}

/// Which collection item the settings dialog is editing.
#[derive(Clone)]
enum SettingsTarget {
    Collection,
    Folder(PathBuf),
}

/// Tabs of the collection and folder settings dialogs.
enum TabAction {
    Activate(usize),
    NewRequest,
    CloneRequest(PathBuf),
    RevertChanges(usize),
    Close(usize),
    /// The tab menu's Close, which saves unsaved changes before closing as
    /// the official menu does (the tab's × button still asks).
    SaveAndClose(usize),
    CloseOthers(usize),
    CloseLeftOf(usize),
    CloseRightOf(usize),
    CloseSaved,
    CloseAll,
    CloseRunner,
}

/// How many lines of a downloading body one tab previews; older lines are
/// dropped so a long stream cannot grow the tab without bound.
const MAX_STREAM_LINES: usize = 2_000;
/// The longest single streaming line kept, so one endless line cannot grow
/// the tab either; its tail is what the preview shows.
const MAX_STREAM_LINE_CHARS: usize = 16 * 1024;

struct Editor {
    path: PathBuf,
    request: Request,
    tab: usize,
    response_tab: usize,
    response_search: String,
    /// Whether the floating response filter shows its input, as the official
    /// per-tab `responseFilterExpanded`; collapsed by default.
    response_filter_expanded: bool,
    response: Option<Arc<RequestRun>>,
    /// The selected representation of the response body.
    response_format: ResponseFormat,
    /// The formatted body, highlight spans, folds and filter cache of the
    /// current response, rebuilt only when the response or format changes.
    body_cache: crate::response::ResponseBodyCache,
    /// The newest lines of a response body that is still downloading. The
    /// list is capped; `stream_lines_total` keeps the true count so the line
    /// numbers stay right after older lines are dropped.
    stream_lines: Vec<String>,
    stream_lines_total: usize,
    /// The text of the streaming body after its last newline.
    stream_partial: String,
    /// True when the streamed preview dropped older lines or was cut short.
    stream_truncated: bool,
    /// Server-sent events received while the request is streaming. The list
    /// is capped; the counter keeps the true total for the status line.
    events: Vec<SseEvent>,
    events_total: usize,
    /// Which half the Script tab shows: 0 = pre request, 1 = post response.
    script_tab: usize,
    /// Whether the Docs tab shows the visual rich text editor instead of the
    /// Markdown source editor.
    docs_preview: bool,
    /// The visual Docs editor's model, focus and undo history.
    docs_editor: DocsEditorState,
    /// Which table the bulk editor replaces: 0 = none, 1 = query params,
    /// 2 = headers.
    bulk_edit: usize,
    /// The text of the bulk editor.
    bulk_text: String,
    /// The bulk text the tables were last parsed from, so an unchanged frame
    /// does not reparse and rebuild the rows.
    bulk_parsed: String,
    /// The editing state of the code editors: caret, selection and scroll,
    /// kept by editor name.
    code_scroll: HashMap<&'static str, crate::code_editor::EditState>,
    /// The find bar of the focused code editor, opened with Ctrl+F.
    find: Option<crate::code_editor::FindState>,
    /// Auth fields whose value the eye button reveals. Keyed by field name.
    auth_visible: HashMap<String, bool>,
    /// The active tab of the OAuth2 Additional Parameters table:
    /// 0 = Authorization, 1 = Token, 2 = Refresh.
    auth_oauth2_tab: usize,
    /// Whether the OAuth1 Advanced section is expanded; collapsed by default
    /// like the official pane.
    auth_oauth1_advanced: bool,
    /// A transient request: the file lives in the app's temp directory, so
    /// closing the tab discards it and saving asks where to put it.
    transient: bool,
    /// The Settings tab's tag input: Enter adds the tag as a chip.
    tag_input: String,
    /// Focus the timeout input on the next frame after clicking Override.
    timeout_focus: bool,
    /// When the request last changed, for the automatic save.
    edited_at: Option<std::time::Instant>,
    /// Whether the request has changed since it was last saved. A flag,
    /// not a saved copy, so a tab does not keep a second whole request.
    dirty: bool,
    /// The request as of the last frame, so a change can be spotted.
    snapshot: Request,
    /// The code blocks the reader folded away in the response body.
    folded: crate::code_editor::FoldedBlocks,
    /// The live WebSocket session, its log and its saved-message editor.
    ws: crate::ws::WsState,
    /// The URL and query rows as of the last synchronisation, so a URL edit
    /// updates the Params table and a table edit rebuilds the URL query, as
    /// the official editor does.
    url_sync: String,
    query_sync: Vec<KeyValue>,
    /// The official Headers tab's "Show Additional Headers" toggle and the
    /// expanded state of its two sections.
    show_additional_headers: bool,
    inherited_headers_expanded: bool,
    request_headers_expanded: bool,
    /// The URL bar's method selector is in the official "+ Add Custom" inline
    /// input mode; `method_input` holds what is typed and `method_previous`
    /// restores the method when the edit is cancelled.
    method_custom: bool,
    method_input: String,
    method_previous: String,
    /// The custom method input takes the focus on the frame after it opens.
    method_focus: bool,
    /// The kept responses picked in the History tab (at most two), newest
    /// pick last.
    history_selection: Vec<String>,
    /// The cached line diff of the two picked responses.
    history_diff: crate::response_history::HistoryDiffCache,
}

impl Editor {
    fn new(path: PathBuf, request: Request) -> Self {
        let tab = crate::tabs::default_request_tab(&request);
        // Official getActiveScriptTab: Post Response unless a Pre Request
        // script already exists.
        let script_tab = if request.script_pre.trim().is_empty() {
            1
        } else {
            0
        };
        let ws = crate::ws::WsState::for_request(&request);
        let url_sync = request.url.clone();
        let query_sync = request.query.clone();
        let mut snapshot = request.clone();
        crate::request::strip_blank_rows(&mut snapshot);
        Self {
            path,
            dirty: false,
            request,
            tab,
            response_tab: 0,
            response_search: String::new(),
            response_filter_expanded: false,
            response: None,
            response_format: ResponseFormat::Json,
            body_cache: crate::response::ResponseBodyCache::default(),
            stream_lines: Vec::new(),
            stream_lines_total: 0,
            stream_partial: String::new(),
            stream_truncated: false,
            events: Vec::new(),
            events_total: 0,
            script_tab,
            docs_preview: true,
            docs_editor: DocsEditorState::new(),
            bulk_edit: 0,
            bulk_text: String::new(),
            bulk_parsed: String::new(),
            code_scroll: HashMap::new(),
            find: None,
            auth_visible: HashMap::new(),
            auth_oauth2_tab: 0,
            auth_oauth1_advanced: false,
            transient: false,
            tag_input: String::new(),
            timeout_focus: false,
            edited_at: None,
            snapshot,
            folded: crate::code_editor::FoldedBlocks::new(),
            ws,
            url_sync,
            query_sync,
            show_additional_headers: false,
            inherited_headers_expanded: true,
            request_headers_expanded: true,
            method_custom: false,
            method_input: String::new(),
            method_previous: String::new(),
            method_focus: false,
            history_selection: Vec::new(),
            history_diff: crate::response_history::HistoryDiffCache::default(),
        }
    }

    fn dirty(&self) -> bool {
        self.dirty
    }

    /// Drops the live preview of a download, for the start and the end of a
    /// send: the finished response replaces it.
    fn clear_stream(&mut self) {
        self.stream_lines.clear();
        self.stream_lines_total = 0;
        self.stream_partial.clear();
        self.stream_truncated = false;
    }

    /// Appends response text that arrived while the request runs, keeping the
    /// newest complete lines only. The text is appended per frame, so the
    /// preview never re-parses the whole body.
    fn push_stream_text(&mut self, text: &str) {
        let mut rest = text;
        while let Some(index) = rest.find('\n') {
            self.stream_partial.push_str(&rest[..index]);
            let line = std::mem::take(&mut self.stream_partial);
            self.push_stream_line(line);
            rest = &rest[index + 1..];
        }
        self.stream_partial.push_str(rest);
        if self.stream_partial.len() > MAX_STREAM_LINE_CHARS {
            let mut cut = self.stream_partial.len() - MAX_STREAM_LINE_CHARS;
            while !self.stream_partial.is_char_boundary(cut) {
                cut += 1;
            }
            self.stream_partial.drain(..cut);
            self.stream_truncated = true;
        }
    }

    fn push_stream_line(&mut self, mut line: String) {
        // A CRLF stream leaves the carriage return on the line.
        if line.ends_with('\r') {
            line.pop();
        }
        self.stream_lines.push(line);
        self.stream_lines_total += 1;
        if self.stream_lines.len() > MAX_STREAM_LINES {
            let excess = self.stream_lines.len() - MAX_STREAM_LINES;
            self.stream_lines.drain(..excess);
            self.stream_truncated = true;
        }
    }
}

enum SendMessage {
    /// A streamed server-sent event.
    Event { path: PathBuf, event: SseEvent },
    /// Response body text that arrived while the request runs.
    Chunk { path: PathBuf, text: String },
    /// The request finished.
    Done {
        path: PathBuf,
        collection_root: PathBuf,
        collection_name: String,
        environment: Option<String>,
        run: Box<RequestRun>,
    },
}

/// The format of an exported collection-run report.
#[derive(Clone, Copy)]
enum ReportFormat {
    JUnit,
    Json,
    Html,
}

/// A finished background git job.
enum GitJob {
    /// Status, recent log and conflicts; `None` status means the folder is
    /// not a repo.
    Refreshed(Result<(Option<git::GitStatus>, Vec<String>, Vec<String>), String>),
    /// A mutating operation such as stage, commit, pull or push.
    Action {
        kind: &'static str,
        result: Result<String, String>,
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
    /// The configuration the run started with, so "Run again" repeats it.
    config: RunConfig,
    /// The results filter: a request name, or passed / failed / skipped.
    filter: String,
    /// The right half: the picked result and its response view.
    response: RunnerResponseState,
}

/// The runner's right half: which result is picked, the tab and body format
/// it is shown in and the caches that keep the body rendering off the frame.
struct RunnerResponseState {
    selected: Option<usize>,
    tab: usize,
    format: crate::response::ResponseFormat,
    cache: crate::response::ResponseBodyCache,
    /// Bumped whenever the picked result's response may have changed, so the
    /// body cache rebuilds without comparing whole responses.
    epoch: u64,
    search: String,
    filter_expanded: bool,
    folded: crate::code_editor::FoldedBlocks,
}

impl Default for RunnerResponseState {
    fn default() -> Self {
        Self {
            selected: None,
            tab: 0,
            format: crate::response::ResponseFormat::Raw,
            cache: crate::response::ResponseBodyCache::default(),
            epoch: 0,
            search: String::new(),
            filter_expanded: false,
            folded: crate::code_editor::FoldedBlocks::default(),
        }
    }
}

/// One request of the runner dialog's selection list: ticked requests run, in
/// the order the list shows them.
struct RunnerChoice {
    path: PathBuf,
    name: String,
    method: String,
    /// The folder under the collection root; empty at the root.
    folder: String,
    selected: bool,
    /// The position the target listed it at, so Reset can restore the order.
    order: usize,
}

/// What the runner dialog gathers before a run: the environment, how many
/// times the whole target repeats, the pause between requests and an optional
/// CSV or JSON file whose rows drive extra iterations as variables.
#[derive(Clone)]
struct RunConfig {
    environment: Option<String>,
    iterations: u32,
    delay_ms: u64,
    data_file: Option<PathBuf>,
    include_tags: Vec<String>,
    exclude_tags: Vec<String>,
    /// The requests the panel ticked, in its order; empty runs them all.
    selected_paths: Vec<PathBuf>,
    /// How many requests run at once (APICat extension).
    concurrency: u32,
}

/// The runner dialog's tag filters, typed as comma-separated lists.
#[derive(Default)]
struct TagFilterDraft {
    include: String,
    exclude: String,
}

/// The Set as Variable dialog: the captured value, the name to save it under
/// and the scope it lands in. `origin` remembers the table cell the value
/// came from so confirming can rewrite it as `{{name}}`.
#[derive(Clone)]
struct SetVarState {
    value: String,
    name: String,
    /// Index into the scope list the dialog renders.
    scope: usize,
    secret: bool,
    replace: bool,
    /// (editor path, row index, table tag: 0 = query, 1 = headers).
    origin: Option<(PathBuf, usize, u8)>,
}

/// The runner dialog's draft while it is open.
struct RunConfigState {
    target: PathBuf,
    label: String,
    /// 0 = no environment; otherwise an index into the collection's list.
    env_index: usize,
    iterations: String,
    delay_ms: String,
    data_file: Option<PathBuf>,
    tags: TagFilterDraft,
    /// The requests of the target, in the order the run takes them.
    requests: Vec<RunnerChoice>,
    /// How many requests may be in flight at once, as typed.
    concurrency: String,
    /// Saved presets for this collection target, loaded when the dialog opens.
    presets: Vec<RunnerPreset>,
    preset_name: String,
    selected_preset: Option<String>,
}

/// One toast of the corner stack: the oldest sits on top, the newest at the
/// bottom, and each is gone after four seconds.
struct ToastEntry {
    text: String,
    error: bool,
    at: std::time::Instant,
}

struct ApicatApp {
    logo: cpui::Bitmap,
    history: History,
    /// The kept responses of the open collection, loaded with it.
    response_history: apicat_core::response_history::ResponseHistory,
    collection: Option<Collection>,
    selected: Option<PathBuf>,
    collapsed: HashSet<PathBuf>,
    /// Request paths whose example sub-rows are expanded in the sidebar.
    expanded_examples: HashSet<PathBuf>,
    /// Folders collapsed in the current search result; cleared whenever the
    /// search text changes. Kept apart from `collapsed` so clearing the
    /// search restores the persisted folder state.
    search_collapsed: HashSet<PathBuf>,
    /// Whether the collection root row is collapsed in the current search
    /// result, separate from `collection_collapsed`.
    search_collection_collapsed: bool,
    /// Whether the collection root row in the sidebar is collapsed.
    collection_collapsed: bool,
    /// Persisted sidebar state per collection, so collapses survive restarts.
    ui_state: apicat_core::ui_state::UiState,
    editors: Vec<Editor>,
    active_tab: Option<usize>,
    search: String,
    /// Whether the sidebar search field is showing.
    sidebar_search_open: bool,
    /// Focuses the sidebar search field on the frame it opens, as the
    /// official autofocus field does.
    focus_sidebar_search: bool,
    split_horizontal: f32,
    split_vertical: f32,
    layout_horizontal: bool,
    settings: Settings,
    applied_appearance: Option<AppearanceMode>,
    theme_set: ThemeSet,
    theme_dirty: bool,
    repaint_frames: u32,
    prefs_tab: usize,
    /// The action whose shortcut is being recorded in the preferences page.
    keybinding_edit: Option<apicat_core::keybindings::Action>,
    /// The action that already uses the shortcut the user just pressed.
    keybinding_conflict: Option<apicat_core::keybindings::Action>,
    save_response_body: Option<String>,
    /// The request a Markdown or an HTML export was started for; the save
    /// dialog's outcome names the target file.
    export_request: Option<PathBuf>,
    /// The folder an export was started for and whether it is the HTML one;
    /// the save dialog's outcome names the target file.
    export_folder: Option<(bool, PathBuf)>,
    pending_rename: Option<(PathBuf, bool)>,
    rename_name: String,
    pending_delete: Option<(PathBuf, bool)>,
    runner: Option<RunnerState>,
    /// The runner dialog's draft while it is open.
    run_config: Option<RunConfigState>,
    /// Saved runner configurations and presets.
    runner_configs: RunnerConfigs,
    /// The report format chosen before the save dialog closes.
    pending_report: Option<ReportFormat>,
    global_search_open: bool,
    global_search_query: String,
    /// The cached global-search hits and the query they answer, so the open
    /// dialog does not rescan the collection on every frame.
    global_search_hits: Option<(String, Vec<apicat_core::search::SearchHit>)>,
    /// Whether the preferences Themes tab has loaded the theme files since
    /// the dialog opened, so it reads the disk once, not once per frame.
    prefs_themes_loaded: bool,
    env_manage_name: String,
    env_rename_name: String,
    runner_active: bool,
    runner_rx: Option<Receiver<Result<RunSummary, String>>>,
    /// The single-request re-run of the runner, one at a time: the index of
    /// the result it replaces and the fresh run.
    rerun_rx: Option<Receiver<(usize, RequestRun)>>,
    git_status: Option<git::GitStatus>,
    git_log: Vec<String>,
    git_error: Option<String>,
    git_message: String,
    /// The Show Commit Window shortcut asks the Git dialog to focus its
    /// commit message once the repository status has loaded.
    git_focus_commit: bool,
    git_busy: bool,
    git_loaded: bool,
    git_rx: Option<Receiver<GitJob>>,
    /// The file whose changes the user is about to throw away.
    pending_discard: Option<String>,
    /// The files with an unresolved merge conflict.
    git_conflicts: Vec<String>,
    /// The installed monospaced font families, for the code font picker,
    /// once they have been read.
    code_fonts: Option<Vec<String>>,
    /// The thread reading the installed fonts, while it runs.
    code_font_rx: Option<Receiver<Vec<String>>>,
    settings_target: Option<SettingsTarget>,
    settings_tab: usize,
    /// The Script subtab of the settings dialog: 0 = Pre Request, 1 = Post Response.
    settings_script_tab: usize,
    /// The folder settings Tags input.
    settings_tag_input: String,
    /// Whether the settings Docs tab shows the visual editor.
    settings_docs_preview: bool,
    /// The visual Docs editor state of the settings dialog.
    settings_docs_editor: crate::docs_editor::DocsEditorState,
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
    /// The response field picker sheet, when it was opened for a response.
    response_fields: Option<response_fields::ResponseFieldsState>,
    /// The cookie manager sheet's state.
    cookie_manager: cookie_ui::CookieManagerState,
    sending: bool,
    sending_path: Option<PathBuf>,
    /// Shared with the running request so it can abort itself.
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<SendMessage>>,
    status: String,
    status_error: bool,
    /// When the status bar message was set; plain messages clear after a
    /// few seconds and errors after a little longer.
    status_at: Option<std::time::Instant>,
    pending_close: Option<usize>,
    /// Collection to activate after the user resolves unsaved request tabs.
    pending_collection: Option<PathBuf>,
    /// Request selected from history while its collection switch is pending.
    pending_request_after_collection: Option<PathBuf>,
    /// Paths of tabs a batch close (Close All/Others/Left/Right) still has to
    /// close once the unsaved-changes prompt for the current tab is answered.
    close_batch: Vec<PathBuf>,
    /// The tab a batch close keeps active (Close Others/Left/Right).
    close_batch_keep: Option<PathBuf>,
    new_item_kind: usize,
    new_item_name: String,
    new_item_parent: PathBuf,
    /// The URL and method the new-request dialog starts with.
    new_item_url: String,
    new_item_method: usize,
    /// The pasted command of a From cURL request.
    new_item_command: String,
    /// The file or folder name on disk, which may differ from the display
    /// name, as in the official dialog; the dialog keeps it in step with the
    /// name until the user writes one of their own.
    new_item_filename: String,
    new_item_filename_custom: bool,
    new_item_show_filename: bool,
    /// A validation problem to show under the field `new_item_error_field`
    /// names, cleared as soon as that input changes again.
    new_item_error: String,
    new_item_error_field: usize,
    /// Focuses the name input on the first frame the dialog is shown.
    new_item_focus: bool,
    new_collection_name: String,
    new_collection_parent: String,
    /// Whether the new collection uses the OpenCollection YAML format.
    new_collection_yaml: bool,
    env_index: usize,
    environment: Option<String>,
    env_edit_index: usize,
    /// The environment waiting on the delete confirmation dialog.
    env_delete_index: Option<usize>,
    env_edit_vars: Vec<KeyValue>,
    /// The secret rows of the environment being edited, kept apart from
    /// `env_edit_vars` so the two tables stay independent.
    env_edit_secrets: Vec<KeyValue>,
    /// Whether the secrets table shows values instead of dots.
    env_secrets_shown: bool,
    /// The environments editor open as a main-area tab, as in the official app.
    env_editor_active: bool,
    /// Which pane the environments editor shows: 0 = variables, 1 = secrets.
    env_editor_tab: usize,
    /// Whether the sidebar's .env files block is expanded.
    envfiles_open: bool,
    /// The status also shown as a toast, until the frame declares it.
    /// The text of the last toast and when it popped, so the same message
    /// repeating within seconds does not pile up in the corner.
    last_toast: Option<(String, std::time::Instant)>,
    /// The corner toasts, oldest first: the stack shows them top to bottom,
    /// the newest at the bottom, each gone after four seconds.
    toasts: Vec<ToastEntry>,
    /// Set when Ctrl+F is pressed; the focused code editor opens its find
    /// bar later in the same frame.
    find_want: bool,
    /// The Generate Code dialog: which target is selected, whether variables
    /// are substituted, the snippet and the request it belongs to.
    generate_code_target: usize,
    generate_code_interpolate: bool,
    generate_code_text: String,
    generate_code_path: Option<PathBuf>,
    /// An item copied from the sidebar, ready to paste into a folder.
    item_clipboard: Option<(PathBuf, bool)>,
    /// Auth fields whose value the eye button reveals in the collection
    /// settings. Keyed by field name.
    auth_visible: HashMap<String, bool>,
    /// The active OAuth2 Additional Parameters tab in the settings dialog.
    auth_oauth2_tab: usize,
    /// Whether the OAuth1 Advanced section is expanded in the settings dialog.
    auth_oauth1_advanced: bool,
    /// The sidebar's width, dragged with the divider between the panes.
    sidebar_width: f32,
    /// The sidebar rows hovered last frame, which show their `⋮` button.
    sidebar_dots: HashSet<PathBuf>,
    /// The tree row whose `⋮` menu is open; the row keeps the button (and the
    /// menu itself) declared until the menu closes, even with the pointer
    /// elsewhere.
    sidebar_menu_open: Option<PathBuf>,
    /// The app-wide global environments and their active entry.
    global_envs: apicat_core::GlobalEnvironments,
    /// Session runtime variables: seeded into every send, shown and edited in
    /// the variables sidebar.
    runtime_vars: Vec<(String, String)>,
    /// The variables sidebar docked right of the request pane.
    vars_sidebar_open: bool,
    vars_sidebar_width: f32,
    /// 0 = used in request, 1 = all variables.
    vars_sidebar_tab: usize,
    /// Secret values the sidebar reveals. Keyed by section name.
    vars_shown: HashMap<String, bool>,
    /// The Input Required dialog: the prompt names and the draft values.
    prompt_names: Vec<String>,
    prompt_values: Vec<String>,
    /// The Set as Variable dialog draft while it is open.
    set_var: Option<SetVarState>,
    /// The global environments manager's draft while its dialog is open.
    global_edit_index: usize,
    global_edit_name: String,
    global_edit_vars: Vec<KeyValue>,
    global_edit_secrets: Vec<KeyValue>,
    /// Whether the manager's secrets table shows values instead of dots.
    global_secrets_shown: bool,
    /// The temp directory holding this session's transient requests, and the
    /// Untitled counter they are named with.
    transient_dir: PathBuf,
    transient_count: usize,
    /// The save-transient dialog's draft: the target name and folder index.
    save_transient_name: String,
    save_transient_folder: usize,
    /// The save-example dialog's draft: name and description.
    example_name: String,
    example_description: String,
    /// A transient request created from an example that should send as soon
    /// as its tab is active.
    auto_send_path: Option<PathBuf>,
    /// Import from URL: the dialog draft, the URL being fetched and the
    /// background download result.
    import_url: String,
    import_url_source: String,
    /// Where the URL import creates its collection, frozen when it starts.
    import_url_output: PathBuf,
    import_url_rx: Option<Receiver<Result<String, String>>>,
}

/// The path of the folder whose defaults are `defaults`, so the Inherit panel
/// can open that folder's settings when its source is clicked.
fn folder_path_for_defaults(items: &[Item], defaults: &RequestDefaults) -> Option<PathBuf> {
    for item in items {
        if !item.is_folder() {
            continue;
        }
        if std::ptr::eq(&item.defaults, defaults) {
            return Some(item.path.clone());
        }
        if let Some(path) = folder_path_for_defaults(&item.children, defaults) {
            return Some(path);
        }
    }
    None
}

/// Stores an OAuth1 private key file chosen in the file dialog as a
/// collection-relative `@file(path)` reference, matching the official writer.
fn apply_oauth1_key_file(fields: &mut Vec<KeyValue>, root: Option<&Path>, path: &Path) {
    let target = match root {
        Some(root) => apicat_core::fsutil::relative_path(root, path),
        None => path.to_string_lossy().into_owned(),
    };
    *auth_field_mut(fields, "private_key") = format!("@file({target})");
    fields.retain(|field| !field.key.eq_ignore_ascii_case("privateKeyType"));
}

/// The folder the New Collection dialog starts in: the working directory
/// when it is somewhere below a filesystem root, otherwise the user's
/// Documents folder (a window opened from the macOS Finder or Dock starts
/// with `/` as its working directory).
fn default_collection_parent() -> PathBuf {
    std::env::current_dir()
        .ok()
        .filter(|dir| dir.parent().is_some())
        .or_else(dirs::document_dir)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."))
}

impl ApicatApp {
    fn new(initial: Option<PathBuf>) -> Self {
        let logo = cpui::Bitmap::from_png(LOGO_PNG).expect("embedded logo decodes");
        let history = History::load();
        // No path on the command line: reopen the collection from the last
        // session, so the app starts where the user left it.
        let reopen = history
            .recent_collections
            .iter()
            .find(|path| path.is_dir())
            .cloned();
        let settings = Settings::load();
        let layout_horizontal = settings.horizontal_layout;
        let (runner_configs, runner_configs_error) = RunnerConfigs::load_checked();
        let mut app = Self {
            logo,
            history,
            response_history: apicat_core::response_history::ResponseHistory::default(),
            collection: None,
            selected: None,
            collapsed: HashSet::new(),
            expanded_examples: HashSet::new(),
            search_collapsed: HashSet::new(),
            search_collection_collapsed: false,
            collection_collapsed: false,
            ui_state: apicat_core::ui_state::UiState::load(),
            editors: Vec::new(),
            active_tab: None,
            search: String::new(),
            sidebar_search_open: false,
            focus_sidebar_search: false,
            // Official default: (window - sidebar) / 2.2 for the request pane
            // width and 380 for the vertical split's request height.
            split_horizontal: 505.0,
            split_vertical: 380.0,
            layout_horizontal,
            settings,
            applied_appearance: None,
            theme_set: ThemeSet::default(),
            theme_dirty: true,
            repaint_frames: 0,
            prefs_tab: 0,
            keybinding_edit: None,
            keybinding_conflict: None,
            save_response_body: None,
            export_request: None,
            export_folder: None,
            sending: false,
            sending_path: None,
            cancel_flag: None,
            rx: None,
            status: "Ready".to_string(),
            status_error: false,
            status_at: None,
            pending_close: None,
            pending_collection: None,
            pending_request_after_collection: None,
            close_batch: Vec::new(),
            close_batch_keep: None,
            pending_rename: None,
            rename_name: String::new(),
            pending_delete: None,
            runner: None,
            run_config: None,
            runner_configs,
            pending_report: None,
            runner_active: false,
            runner_rx: None,
            rerun_rx: None,
            git_status: None,
            git_log: Vec::new(),
            git_error: None,
            git_message: String::new(),
            git_focus_commit: false,
            git_busy: false,
            git_loaded: false,
            git_rx: None,
            pending_discard: None,
            git_conflicts: Vec::new(),
            code_fonts: None,
            code_font_rx: None,
            settings_target: None,
            settings_tab: 0,
            settings_script_tab: 0,
            settings_tag_input: String::new(),
            settings_docs_preview: true,
            settings_docs_editor: crate::docs_editor::DocsEditorState::new(),
            settings_defaults: RequestDefaults::default(),
            settings_name: String::new(),
            settings_http_version: String::new(),
            settings_location: PathBuf::new(),
            settings_stats: (0, 0, 0),
            global_search_open: false,
            global_search_query: String::new(),
            global_search_hits: None,
            prefs_themes_loaded: false,
            env_manage_name: String::new(),
            env_rename_name: String::new(),
            settings_proxy: ProxyConfig::default(),
            settings_proxy_port: String::new(),
            settings_certs: ClientCertificateSettings::default(),
            settings_cookies: Vec::new(),
            response_fields: None,
            cookie_manager: cookie_ui::CookieManagerState::default(),
            new_item_kind: 0,
            new_item_name: String::new(),
            new_item_parent: PathBuf::from("."),
            new_item_url: String::new(),
            new_item_method: 0,
            new_item_command: String::new(),
            new_item_filename: String::new(),
            new_item_filename_custom: false,
            new_item_show_filename: false,
            new_item_error: String::new(),
            new_item_error_field: FIELD_NAME,
            new_item_focus: false,
            new_collection_name: "My API".to_string(),
            new_collection_parent: default_collection_parent().display().to_string(),
            // OpenCollection YAML is the primary format going forward, so new
            // collections start in YAML unless the box is cleared.
            new_collection_yaml: true,
            env_index: 0,
            environment: None,
            env_edit_index: 0,
            env_delete_index: None,
            env_edit_vars: Vec::new(),
            env_edit_secrets: Vec::new(),
            env_secrets_shown: false,
            env_editor_active: false,
            env_editor_tab: 0,
            envfiles_open: false,
            last_toast: None,
            toasts: Vec::new(),
            find_want: false,
            generate_code_target: 0,
            generate_code_interpolate: true,
            generate_code_text: String::new(),
            generate_code_path: None,
            item_clipboard: None,
            auth_visible: HashMap::new(),
            auth_oauth2_tab: 0,
            auth_oauth1_advanced: false,
            sidebar_width: SIDEBAR_WIDTH,
            sidebar_dots: HashSet::new(),
            sidebar_menu_open: None,
            global_envs: {
                let loaded = apicat_core::GlobalEnvironments::load();
                apicat_core::globals::set_shared(loaded.clone());
                loaded
            },
            runtime_vars: Vec::new(),
            vars_sidebar_open: false,
            vars_sidebar_width: 340.0,
            vars_sidebar_tab: 0,
            vars_shown: HashMap::new(),
            prompt_names: Vec::new(),
            prompt_values: Vec::new(),
            set_var: None,
            global_edit_index: 0,
            global_edit_name: String::new(),
            global_edit_vars: Vec::new(),
            global_edit_secrets: Vec::new(),
            global_secrets_shown: false,
            transient_dir: transient_dir(),
            transient_count: 0,
            save_transient_name: String::new(),
            save_transient_folder: 0,
            example_name: String::new(),
            example_description: String::new(),
            auto_send_path: None,
            import_url: String::new(),
            import_url_source: String::new(),
            import_url_output: PathBuf::from("."),
            import_url_rx: None,
        };
        if let Some(path) = initial.or(reopen) {
            app.open_collection_path(&path);
        }
        if let Some(error) = runner_configs_error {
            app.set_status(
                trf(
                    "Could not load runner presets: {error}",
                    &[("error", &error)],
                ),
                true,
            );
        }
        app
    }

    fn set_status(&mut self, message: impl Into<String>, error: bool) {
        let message = message.into();
        self.status = message.clone();
        self.status_error = error;
        self.status_at = Some(std::time::Instant::now());
        // Every status also pops as a toast in the corner, so the feedback
        // is not missed when the status bar is out of view. Errors can carry
        // request URLs with token-like query values; keep the toast short.
        let toast_text = if error && message.chars().count() > 240 {
            format!("{}…", message.chars().take(240).collect::<String>())
        } else {
            message
        };
        // The same text within two seconds does not pop another toast:
        // repeated statuses used to pile up in the corner and the pile
        // covered the older ones.
        let now = std::time::Instant::now();
        let repeated = self.last_toast.as_ref().is_some_and(|(text, shown)| {
            *text == toast_text && now.duration_since(*shown).as_secs() < 2
        });
        self.last_toast = Some((toast_text.clone(), now));
        if !repeated {
            self.toasts.push(ToastEntry {
                text: toast_text,
                error,
                at: now,
            });
            // The corner holds a handful; older ones leave from the top.
            if self.toasts.len() > 5 {
                self.toasts.remove(0);
            }
        }
    }

    /// Updates the status bar without popping a toast, for progress that
    /// repeats quickly, such as the events of a streaming response.
    fn set_status_quiet(&mut self, message: impl Into<String>, error: bool) {
        self.status = message.into();
        self.status_error = error;
        self.status_at = Some(std::time::Instant::now());
    }

    /// Clears a status bar message once it has had time to be read, so an
    /// old "Saved" or "Opened" does not sit there forever.
    fn expire_status(&mut self) {
        let Some(at) = self.status_at else {
            return;
        };
        let limit = if self.status_error { 12 } else { 6 };
        if at.elapsed().as_secs() >= limit {
            self.status.clear();
            self.status_error = false;
            self.status_at = None;
        }
    }

    /// The toasts of the corner, in a column pinned to the bottom right by
    /// the window stack: the oldest on top, the newest at the bottom, each
    /// gone after four seconds, at most five kept.
    fn toast_overlay(&mut self, ui: &mut Ui<'_>) {
        let t = ui.theme();
        let now = std::time::Instant::now();
        self.toasts
            .retain(|toast| now.duration_since(toast.at).as_secs() < 4);
        if self.toasts.is_empty() {
            return;
        }
        // The clock keeps moving while the cards show, so they leave on
        // time even on a quiet frame.
        ui.request_repaint_after(std::time::Duration::from_millis(100));
        let toasts = std::mem::take(&mut self.toasts);
        ui.column()
            .justify_self_end()
            .self_end()
            // Clear of the status bar the corner sits on.
            .pb(40)
            .gap(6)
            .children(|ui| {
                for toast in &toasts {
                    let color = if toast.error { t.danger } else { t.success };
                    ui.row()
                        .w(420)
                        .p(10)
                        .gap(8)
                        .items_center()
                        .rounded(t.radius_sm)
                        .bg(t.surface)
                        .border(1, t.border)
                        .children(|ui| {
                            ui.icon(if toast.error {
                                IconName::Error
                            } else {
                                IconName::Success
                            })
                            .size(14)
                            .text_color(color);
                            ui.text(toast.text.clone()).text_sm().truncate();
                        });
                }
            });
        self.toasts = toasts;
    }

    /// Persists the sidebar's collapse state when it drifted from the saved
    /// one, so reopening the collection restores it. Runs once per frame;
    /// writes happen on the first frame a collection is open and on the
    /// frames right after a toggle.
    fn sync_ui_state(&mut self) {
        let Some(collection) = self.collection.as_ref() else {
            return;
        };
        let root = collection.root.clone();
        let folders: std::collections::BTreeSet<String> = self
            .collapsed
            .iter()
            .filter_map(|path| apicat_core::ui_state::rel_path(&root, path))
            .collect();
        let unchanged = self.ui_state.entry(&root).is_some_and(|entry| {
            let refs = folders.iter().map(String::as_str).collect();
            entry.matches(self.collection_collapsed, &refs)
        });
        if unchanged {
            return;
        }
        self.ui_state
            .upsert(apicat_core::ui_state::CollectionUiState {
                root,
                collection_collapsed: self.collection_collapsed,
                collapsed_folders: folders.into_iter().collect(),
            });
        // Sidebar state is a cache; a failed write (read-only profile folder)
        // is not surfaced and simply retries on the next real change.
        let _ = self.ui_state.save();
    }

    /// Runs the actions whose shortcut the user just pressed. The bindings
    /// come from the preferences, so a customized combination works like the
    /// default one.
    fn handle_shortcuts(&mut self, ui: &mut Ui<'_>) {
        use apicat_core::keybindings::Action;
        // Most frames have no key press at all; skip the binding table then.
        if ui.input().shortcuts.is_empty() {
            return;
        }
        // The pressed actions are collected first: the actions themselves
        // need the window mutably, and only one action runs per press.
        let bindings = self.settings.keybindings.clone();
        let pressed: Vec<Action> = Action::ALL
            .into_iter()
            .filter(|action| {
                Shortcut::parse(bindings.binding(*action))
                    .is_some_and(|shortcut| ui.shortcut_pressed(shortcut))
            })
            .collect();
        let Some(action) = pressed.first().copied() else {
            return;
        };
        match action {
            Action::Save => {
                self.save_editor(ui);
            }
            Action::NewRequest if self.collection.is_some() => {
                self.begin_new_item(false);
                ui.open_dialog("new-item");
            }
            Action::SendRequest if self.active_tab.is_some() => {
                self.send_current(ui);
            }
            Action::CloseTab => {
                if self.env_editor_active {
                    // The environments editor is the view on screen; close it
                    // before falling back to the request tabs beneath it.
                    self.env_editor_active = false;
                } else if self.runner_active && self.runner.is_some() {
                    if self.runner.as_ref().is_some_and(|runner| runner.running) {
                        self.set_status(tr("A run is in progress; wait for it to finish"), true);
                    } else {
                        self.rerun_rx = None;
                        self.runner = None;
                        self.runner_active = false;
                    }
                } else if let Some(index) = self.active_tab {
                    self.close_tab(index, ui);
                }
            }
            Action::CloseAllTabs => {
                self.close_all_tabs(ui);
            }
            Action::SwitchToPreviousTab => self.cycle_tab(-1),
            Action::SwitchToNextTab => self.cycle_tab(1),
            Action::OpenPreferences => {
                ui.open_dialog("preferences");
            }
            Action::GlobalSearch if self.collection.is_some() => {
                self.global_search_open = true;
                ui.open_dialog("global-search");
            }
            Action::ChangeLayout => self.toggle_layout(),
            Action::EditEnvironment => self.begin_env_edit(),
            Action::ImportCollection if self.collection.is_some() => {
                ui.show_file_dialog(
                    "import-postman",
                    FileDialog::open_file()
                        .title(tr("Import Postman collection"))
                        .filter("Postman collection", &["json"]),
                );
            }
            Action::OpenCollection => {
                ui.show_file_dialog(
                    "open-collection",
                    FileDialog::open_folder().title(tr("Open collection")),
                );
            }
            Action::Prettify => self.prettify_body(),
            Action::CopyItem | Action::PasteItem | Action::CloneItem | Action::RenameItem => {
                self.sidebar_shortcut(action, ui);
            }
            Action::GitUpdate | Action::GitFetch | Action::GitPush => {
                let kind = match action {
                    Action::GitUpdate => "pull",
                    Action::GitFetch => "fetch",
                    _ => "push",
                };
                self.run_git_shortcut(ui, kind);
            }
            Action::GitShowWindow | Action::GitCommitWindow => {
                if self.collection.is_some() {
                    if action == Action::GitCommitWindow {
                        self.git_focus_commit = true;
                    }
                    self.open_git_dialog(ui);
                } else {
                    self.set_status(tr("Open a collection first"), true);
                }
            }
            _ => {}
        }
    }

    /// The sidebar actions work on the selected item.
    fn sidebar_shortcut(&mut self, action: apicat_core::keybindings::Action, ui: &mut Ui<'_>) {
        use apicat_core::keybindings::Action;
        let Some(path) = self.selected.clone() else {
            return;
        };
        let is_folder = self
            .collection
            .as_ref()
            .and_then(|collection| collection.find(&path))
            .map(|item| item.is_folder())
            .unwrap_or(false);
        match action {
            Action::CopyItem => self.copy_selected_item(path, is_folder),
            Action::PasteItem => {
                let target = if is_folder {
                    path.clone()
                } else {
                    path.parent()
                        .map(|parent| parent.to_path_buf())
                        .unwrap_or(path)
                };
                self.paste_item_into(target);
            }
            Action::CloneItem => self.clone_item(path),
            Action::RenameItem => self.rename_item(ui, path, is_folder),
            _ => {}
        }
    }

    /// Closes every open tab, asking about the unsaved ones one by one.
    pub(crate) fn close_all_tabs(&mut self, ui: &mut Ui<'_>) {
        let targets = (0..self.editors.len()).collect();
        self.close_tabs_batch(ui, targets, None);
    }

    /// Closes the given tabs, closing the saved ones right away and asking
    /// about the unsaved ones one by one. `keep` stays focused while it
    /// remains open (Close Others / Close to the Left / Close to the Right).
    pub(crate) fn close_tabs_batch(
        &mut self,
        ui: &mut Ui<'_>,
        targets: Vec<usize>,
        keep: Option<usize>,
    ) {
        self.close_batch_keep = keep
            .and_then(|index| self.editors.get(index))
            .map(|editor| editor.path.clone());
        let mut dirty_paths = Vec::new();
        let mut clean = Vec::new();
        for index in targets {
            let Some(editor) = self.editors.get(index) else {
                continue;
            };
            if editor.transient || !editor.dirty() {
                clean.push(index);
            } else {
                dirty_paths.push(editor.path.clone());
            }
        }
        // Close from the right so the remaining clean indices stay valid.
        clean.sort_unstable();
        for index in clean.into_iter().rev() {
            self.close_tab_now(index);
        }
        self.close_batch = dirty_paths;
        self.close_batch_step(ui);
    }

    /// Continues a batch close: prompts for the next unsaved tab, or finishes
    /// once every target tab is gone.
    pub(crate) fn close_batch_step(&mut self, ui: &mut Ui<'_>) {
        while let Some(path) = self.close_batch.first().cloned() {
            let Some(index) = self.editors.iter().position(|editor| editor.path == path) else {
                self.close_batch.remove(0);
                continue;
            };
            if self.editors[index].transient || !self.editors[index].dirty() {
                self.close_batch.remove(0);
                self.close_tab_now(index);
                self.focus_close_batch_keep();
                continue;
            }
            self.pending_close = Some(index);
            if !ui.is_dialog_open("close-tab") {
                ui.open_dialog("close-tab");
            }
            self.focus_close_batch_keep();
            return;
        }
        self.pending_close = None;
        self.focus_close_batch_keep();
        self.close_batch_keep = None;
    }

    /// Points the active tab back at the tab a batch close keeps, if that tab
    /// is still open.
    fn focus_close_batch_keep(&mut self) {
        let Some(keep) = &self.close_batch_keep else {
            return;
        };
        let Some(index) = self.editors.iter().position(|editor| &editor.path == keep) else {
            return;
        };
        self.active_tab = Some(index);
        self.selected = Some(keep.clone());
    }

    /// Swaps the request and response panes.
    fn toggle_layout(&mut self) {
        self.layout_horizontal = !self.layout_horizontal;
        self.settings.horizontal_layout = self.layout_horizontal;
        let _ = self.settings.save();
    }

    /// Formats the request body of the open request.
    fn prettify_body(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get_mut(index) else {
            return;
        };
        crate::request::prettify_editor_body(editor);
    }

    /// Notes when the open request changed, so the automatic save knows
    /// how long it has been quiet.
    fn track_edits(&mut self) {
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get_mut(index) else {
            return;
        };
        // The tables keep a blank row at their bottom; it is not a change,
        // so the comparison ignores it just like `dirty` does. The borrowed
        // comparison costs nothing on a quiet frame; the clone only happens
        // once a real change is found.
        if !crate::request::same_after_strip(&editor.request, &editor.snapshot) {
            let mut current = editor.request.clone();
            crate::request::strip_blank_rows(&mut current);
            editor.snapshot = current;
            editor.edited_at = Some(std::time::Instant::now());
            editor.dirty = true;
        }
    }

    /// Whether an automatic save is waiting for its delay to pass.
    fn auto_save_pending(&self) -> bool {
        let Some(index) = self.active_tab else {
            return false;
        };
        let Some(editor) = self.editors.get(index) else {
            return false;
        };
        if editor.transient || !editor.dirty() {
            return false;
        }
        editor.edited_at.is_some()
    }

    /// Saves the open request automatically once it has been unchanged for
    /// a moment. Only the active tab is saved, and a transient request
    /// waits for the user to say where it belongs.
    fn auto_save(&mut self) {
        if !self.settings.auto_save {
            return;
        }
        let Some(index) = self.active_tab else {
            return;
        };
        let Some(editor) = self.editors.get(index) else {
            return;
        };
        if editor.transient || !editor.dirty() {
            if let Some(editor) = self.editors.get_mut(index) {
                editor.edited_at = None;
            }
            return;
        }
        let Some(edited_at) = editor.edited_at else {
            return;
        };
        let delay = std::time::Duration::from_millis(self.settings.auto_save_delay_ms.max(200));
        if edited_at.elapsed() < delay {
            return;
        }
        self.save_editor_at_with(index, true);
    }

    /// The shortcut hints the empty response pane shows, taken from the
    /// user's key bindings so they stay right after customization.
    fn response_empty_hints(&self) -> Vec<(String, String)> {
        use apicat_core::keybindings::Action;
        [
            (Action::SendRequest, tr("Send Request")),
            (Action::NewRequest, tr("New Request")),
            (Action::EditEnvironment, tr("Edit Environments")),
        ]
        .into_iter()
        .map(|(action, label)| {
            let binding = self.settings.keybindings.binding(action);
            let shortcut = crate::keybindings::parse(binding)
                .map(|shortcut| shortcut.to_string())
                .unwrap_or_else(|| binding.to_string());
            (label.to_string(), shortcut)
        })
        .collect()
    }

    /// The effective auth mode an "inherit" request resolves to: the nearest
    /// folder that defines one, otherwise the collection.
    fn inherited_auth_mode(&self, path: &std::path::Path) -> Option<AuthMode> {
        let collection = self.collection.as_ref()?;
        let chain = collection.defaults_for(path);
        Some(
            chain
                .iter()
                .rev()
                .find(|d| d.auth_mode != AuthMode::Inherit)
                .map(|defaults| defaults.auth_mode)
                .unwrap_or(collection.defaults.auth_mode),
        )
    }

    /// The auth a request set to "inherit" actually resolves to: the nearest
    /// folder that defines one, otherwise the collection. Mirrors the official
    /// `getEffectiveAuthSource` and carries the inherited fields so the panel
    /// can show them read-only.
    fn inherited_auth(&self, path: &std::path::Path) -> Option<InheritedAuthInfo> {
        let collection = self.collection.as_ref()?;
        let chain = collection.defaults_for(path);
        let source = chain
            .iter()
            .rev()
            .find(|defaults| defaults.auth_mode != AuthMode::Inherit)
            .copied();
        let (name, mode, fields, extra_auth, folder_path) = match source {
            Some(defaults) => (
                defaults.name.clone(),
                defaults.auth_mode,
                defaults.auth_fields.clone(),
                defaults.extra_auth.clone(),
                folder_path_for_defaults(&collection.items, defaults),
            ),
            None => (
                tr("Collection").to_string(),
                collection.defaults.auth_mode,
                collection.defaults.auth_fields.clone(),
                collection.defaults.extra_auth.clone(),
                None,
            ),
        };
        Some(InheritedAuthInfo {
            source: name,
            mode: if mode == AuthMode::Inherit {
                AuthMode::None
            } else {
                mode
            },
            fields,
            extra_auth,
            folder_path,
        })
    }

    fn main_panel(&mut self, ui: &mut Ui<'_>) {
        if self.runner_active && self.runner.is_some() {
            self.runner_panel(ui);
            return;
        }
        if self.env_editor_active {
            self.environments_panel(ui);
            return;
        }
        if self.active_editor().is_none() {
            self.empty_state(ui);
            return;
        }
        let sending = self.sending;
        let sending_path = self.sending_path.clone();
        let layout_horizontal = self.layout_horizontal;
        let inherited_timeout = self.settings.request_timeout_ms;
        let inherited_auth = self.active_editor().and_then(|editor| {
            (editor.request.auth_mode == AuthMode::Inherit && editor.tab == 3)
                .then(|| self.inherited_auth(&editor.path))
                .flatten()
        });
        let inherited_has_auth = self
            .active_editor()
            .and_then(|editor| {
                let mode = self.inherited_auth_mode(&editor.path)?;
                let ws_supported = !editor.request.is_websocket()
                    || matches!(mode, AuthMode::Basic | AuthMode::Bearer | AuthMode::ApiKey);
                Some(mode != AuthMode::None && mode != AuthMode::Inherit && ws_supported)
            })
            .unwrap_or(false);
        let empty_hints = self.response_empty_hints();
        let preview_http_version = self
            .collection
            .as_ref()
            .and_then(|collection| collection.config.http_version())
            .map(str::to_string)
            .unwrap_or_else(|| self.settings.http_version.clone());
        let additional_headers = match (&self.collection, self.active_editor()) {
            (Some(collection), Some(editor)) if !editor.request.is_websocket() => {
                request::additional_headers(
                    collection,
                    &editor.path,
                    &editor.request,
                    &preview_http_version,
                )
            }
            _ => Vec::new(),
        };
        // The main column's width from the window layout. Deriving the
        // response pane width here instead of reading available_width() inside
        // the pane avoids a first-frame feedback loop: the tab strip reserves
        // space from the pane width, and a width taken from the window would
        // inflate the pane's intrinsic size and never settle.
        let window_width = ui.window_size().0;
        let main_width = (window_width
            - self.sidebar_width
            - 5.0
            - if self.vars_sidebar_open {
                self.vars_sidebar_width + 5.0
            } else {
                0.0
            })
        .max(0.0);
        let mut response_action = ResponseAction::None;
        let (action, tab_action) = {
            let ApicatApp {
                split_horizontal,
                split_vertical,
                editors,
                active_tab,
                collection,
                response_history,
                ..
            } = self;
            let response_width = if layout_horizontal {
                (main_width - *split_horizontal - 5.0).max(0.0)
            } else {
                main_width
            };
            let Some(index) = *active_tab else {
                return;
            };
            let Some(editor) = editors.get_mut(index) else {
                return;
            };
            let sending_here = sending && sending_path.as_ref() == Some(&editor.path);
            // Kept responses are stored per request file relative to the
            // collection root, so the History tab can find them after a
            // restart.
            let request_key = collection
                .as_ref()
                .map(|collection| {
                    apicat_core::response_history::request_key(&collection.root, &editor.path)
                })
                .unwrap_or_default();
            // The official script and body editors fill the request pane. A
            // CPUI text area is sized in rows, so estimate the pane height
            // from the window and the layout.
            let (_, window_height) = ui.window_size();
            let code_rows = if layout_horizontal {
                ((window_height - 245.0) / 19.0).clamp(8.0, 42.0)
            } else {
                ((*split_vertical - 70.0) / 19.0).clamp(5.0, 30.0)
            } as u32;
            // The method/URL/send row spans the full width above both panes,
            // as in the official layout.
            let url_action = url_bar(ui, editor, main_width);
            let find_want = self.find_want;
            let mut tab_action = EditorAction::None;
            if layout_horizontal {
                // Official RequestTabPanel bounds: 350px request, 490px response.
                ui.resizable(split_horizontal)
                    .min(350)
                    .min_rest(490)
                    .first(|ui| {
                        tab_action = request_panel(
                            ui,
                            editor,
                            code_rows,
                            find_want,
                            inherited_auth.clone(),
                            inherited_has_auth,
                            inherited_timeout,
                            &additional_headers,
                        );
                    })
                    .second(|ui| {
                        response_action = response_panel(
                            ui,
                            editor,
                            &*response_history,
                            &request_key,
                            sending_here,
                            &empty_hints,
                            response_width,
                        );
                    });
            } else {
                // Official vertical split: 150px top and bottom panes.
                ui.resizable(split_vertical)
                    .vertical()
                    .min(150)
                    .min_rest(150)
                    .first(|ui| {
                        tab_action = request_panel(
                            ui,
                            editor,
                            code_rows,
                            find_want,
                            inherited_auth.clone(),
                            inherited_has_auth,
                            inherited_timeout,
                            &additional_headers,
                        );
                    })
                    .second(|ui| {
                        response_action = response_panel(
                            ui,
                            editor,
                            &*response_history,
                            &request_key,
                            sending_here,
                            &empty_hints,
                            response_width,
                        );
                    });
            }
            (url_action, tab_action)
        };
        // The URL bar wins when it fired (send/cancel take priority over the
        // tab content's save action in the same frame).
        let action = match action {
            EditorAction::None => tab_action,
            other => other,
        };
        match action {
            EditorAction::Save => {
                self.save_editor(ui);
            }
            EditorAction::OpenCollectionSettings => {
                self.open_settings(ui, SettingsTarget::Collection);
            }
            EditorAction::OpenFolderSettings(path) => {
                self.open_settings(ui, SettingsTarget::Folder(path));
            }
            EditorAction::UploadOAuth1Key => {
                ui.show_file_dialog(
                    "oauth1-key-request",
                    FileDialog::open_file().title(tr("Select File")),
                );
            }
            EditorAction::Send => {
                self.send_current(ui);
            }
            EditorAction::GenerateCode => {
                if let Some(path) = self.active_editor().map(|editor| editor.path.clone()) {
                    self.open_generate_code(ui, path);
                }
            }
            EditorAction::MissingUrl => {
                self.set_status(tr("URL is required"), true);
            }
            EditorAction::CurlResult(true) => {
                self.set_status(tr("cURL command imported successfully"), false);
            }
            EditorAction::CurlResult(false) => {
                self.set_status(tr("Invalid cURL command"), true);
            }
            EditorAction::SetAsVariable { row, table } => {
                if let Some(editor) = self.active_editor() {
                    let value = match table {
                        1 => editor.request.headers.get(row),
                        _ => editor.request.query.get(row),
                    }
                    .map(|kv| kv.value.clone())
                    .unwrap_or_default();
                    self.set_var = Some(SetVarState {
                        value,
                        name: String::new(),
                        scope: 0,
                        secret: false,
                        replace: true,
                        origin: Some((editor.path.clone(), row, table)),
                    });
                    ui.open_dialog("set-as-variable");
                }
            }
            EditorAction::TryExample(index) => {
                self.try_example(index);
            }
            EditorAction::ConnectWs => {
                self.start_ws_connect(Vec::new(), ui.waker(), None);
            }
            EditorAction::DisconnectWs => {
                self.ws_disconnect();
            }
            EditorAction::WsSend(index) => {
                self.ws_send_saved(index, ui.waker());
            }
            EditorAction::WsAddMessage => {
                self.ws_add_message();
            }
            EditorAction::WsDeleteMessage(index) => {
                self.ws_delete_message(index);
            }
            EditorAction::None => {}
        }
        match response_action {
            ResponseAction::Download(body) => {
                self.save_response_body = Some(body);
                ui.show_file_dialog(
                    "save-response",
                    FileDialog::save_file()
                        .title(tr("Save response"))
                        .file_name("response.txt"),
                );
            }
            ResponseAction::SaveExample => self.begin_save_example(ui),
            ResponseAction::OpenFields => self.open_response_fields(ui),
            ResponseAction::Clear => {
                if let Some(editor) = self.active_editor_mut() {
                    editor.response = None;
                    editor.events.clear();
                    editor.events_total = 0;
                    editor.response_tab = 0;
                    editor.body_cache = crate::response::ResponseBodyCache::default();
                }
            }
            ResponseAction::None => {}
        }
    }
}

impl App for ApicatApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        self.expire_status();
        self.poll_send();
        self.poll_ws();
        self.poll_runner();
        self.poll_rerun();
        self.poll_git();
        self.sync_ui_state();
        // The toasts of the corner are drawn by the app itself, in a stack
        // over the window below.
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("oauth1-key-request")
        {
            if let Some(path) = paths.first() {
                let root = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.root.clone());
                if let Some(editor) = self.active_editor_mut() {
                    apply_oauth1_key_file(&mut editor.request.auth_fields, root.as_deref(), path);
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) =
            ui.file_dialog_outcome("oauth1-key-settings")
        {
            if let Some(path) = paths.first() {
                let root = self
                    .collection
                    .as_ref()
                    .map(|collection| collection.root.clone());
                apply_oauth1_key_file(
                    &mut self.settings_defaults.auth_fields,
                    root.as_deref(),
                    path,
                );
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-docs") {
            if let Some(path) = paths.first() {
                if let Some(collection) = self.export_collection() {
                    let context = ExportContext::of_collection(&collection);
                    let markdown = collection_markdown_with(&collection, &context);
                    match std::fs::write(path, markdown) {
                        Ok(()) => self.set_status(
                            export_status_text(exportable_requests(&collection), path),
                            false,
                        ),
                        Err(error) => self.set_status(
                            trf(
                                "Could not export docs: {error}",
                                &[("error", &error.to_string())],
                            ),
                            true,
                        ),
                    }
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-docs-html") {
            if let Some(path) = paths.first() {
                if let Some(collection) = self.export_collection() {
                    let html = swagger_html(&collection);
                    match std::fs::write(path, html) {
                        Ok(()) => self.set_status(
                            export_status_text(exportable_requests(&collection), path),
                            false,
                        ),
                        Err(error) => self.set_status(
                            trf(
                                "Could not export the HTML documentation: {error}",
                                &[("error", &error.to_string())],
                            ),
                            true,
                        ),
                    }
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-request-md")
        {
            if let Some(path) = paths.first() {
                self.write_request_export(path, false);
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) =
            ui.file_dialog_outcome("export-request-html")
        {
            if let Some(path) = paths.first() {
                self.write_request_export(path, true);
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-folder-md") {
            if let Some(path) = paths.first() {
                self.write_folder_export(path, false);
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-folder-html")
        {
            if let Some(path) = paths.first() {
                self.write_folder_export(path, true);
            }
        }
        // A cancelled or unavailable dialog leaves nothing pending.
        if let Some(FileDialogOutcome::Cancelled | FileDialogOutcome::Unavailable) =
            ui.file_dialog_outcome("export-request-md")
        {
            self.export_request = None;
        }
        if let Some(FileDialogOutcome::Cancelled | FileDialogOutcome::Unavailable) =
            ui.file_dialog_outcome("export-request-html")
        {
            self.export_request = None;
        }
        if let Some(FileDialogOutcome::Cancelled | FileDialogOutcome::Unavailable) =
            ui.file_dialog_outcome("export-folder-md")
        {
            self.export_folder = None;
        }
        if let Some(FileDialogOutcome::Cancelled | FileDialogOutcome::Unavailable) =
            ui.file_dialog_outcome("export-folder-html")
        {
            self.export_folder = None;
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-postman") {
            if let Some(path) = paths.first() {
                if let Some(collection) = &self.collection {
                    let text = export_postman(collection);
                    match std::fs::write(path, text) {
                        Ok(()) => self.set_status(
                            trf(
                                "Postman collection exported to {path}",
                                &[("path", &path.display().to_string())],
                            ),
                            false,
                        ),
                        Err(error) => self.set_status(
                            trf(
                                "Could not export the Postman collection: {error}",
                                &[("error", &error.to_string())],
                            ),
                            true,
                        ),
                    }
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("export-openapi") {
            if let Some(path) = paths.first() {
                if let Some(collection) = &self.collection {
                    let text = export_openapi(collection);
                    match std::fs::write(path, text) {
                        Ok(()) => self.set_status(
                            trf(
                                "OpenAPI document exported to {path}",
                                &[("path", &path.display().to_string())],
                            ),
                            false,
                        ),
                        Err(error) => self.set_status(
                            trf(
                                "Could not export the OpenAPI document: {error}",
                                &[("error", &error.to_string())],
                            ),
                            true,
                        ),
                    }
                }
            }
        }
        if let Some(outcome) = ui.file_dialog_outcome("open-collection") {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    if let Some(path) = paths.first().cloned() {
                        self.open_collection_path(&path);
                    }
                }
                FileDialogOutcome::Unavailable => {
                    self.set_status(
                        tr("System file dialog is not available on this platform"),
                        true,
                    );
                }
                FileDialogOutcome::Cancelled => {}
                _ => {}
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-postman") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_postman, tr("Postman collection"));
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-openapi") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_openapi, tr("OpenAPI document"));
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-insomnia") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_insomnia, tr("Insomnia collection"));
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-har") {
            if let Some(source) = paths.first() {
                self.run_import(source, import_har, tr("HAR file"));
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("import-postman-env")
        {
            if let Some(source) = paths.first() {
                self.import_postman_env(source);
            }
        }
        if let Some(outcome) = ui.file_dialog_outcome("runner-report") {
            match outcome {
                FileDialogOutcome::Chosen(paths) => {
                    let path = paths.first().cloned();
                    if let (Some(path), Some(format)) = (path, self.pending_report) {
                        self.write_runner_report(&path, format);
                    }
                    self.pending_report = None;
                }
                _ => {
                    self.pending_report = None;
                }
            }
        }
        if let Some(FileDialogOutcome::Chosen(paths)) = ui.file_dialog_outcome("save-response") {
            if let Some(path) = paths.first() {
                let body = self.save_response_body.take().unwrap_or_default();
                match std::fs::write(path, &body) {
                    Ok(()) => self.set_status(
                        trf(
                            "Response saved to {path}",
                            &[("path", &path.display().to_string())],
                        ),
                        false,
                    ),
                    Err(error) => self.set_status(
                        trf(
                            "Could not save response: {error}",
                            &[("error", &error.to_string())],
                        ),
                        true,
                    ),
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
                        self.prefs_themes_loaded = false;
                        let message = if imported.skipped > 0 {
                            trf(
                                "Imported theme “{name}” ({count} keys skipped)",
                                &[
                                    ("name", &imported.name),
                                    ("count", &imported.skipped.to_string()),
                                ],
                            )
                        } else {
                            trf("Imported theme “{name}”", &[("name", &imported.name)])
                        };
                        self.set_status(message, false);
                    }
                    Err(error) => self.set_status(
                        trf("Import failed: {error}", &[("error", &error.to_string())]),
                        true,
                    ),
                }
            }
        }
        // Shortcuts. The bindings come from the user's preferences and fall
        // back to the official defaults.
        if self.keybinding_edit.is_none() {
            self.handle_shortcuts(ui);
        }
        // Ctrl+F: the code editor whose text area has focus opens its find
        // bar later in this frame.
        if ui.shortcut_pressed(Shortcut::command('f')) {
            self.find_want = true;
        }
        if ui.shortcut_pressed(Shortcut::command(Key::Tab).shift()) {
            self.cycle_tab(-1);
        } else if ui.shortcut_pressed(Shortcut::command(Key::Tab)) {
            self.cycle_tab(1);
        }
        // The automatic save runs after the panels have rendered, so the
        // edit it sees is the one the user just made.
        self.track_edits();
        self.auto_save();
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

        // Interface zoom: applied as soon as the preference differs from what
        // the window shows.
        if (ui.zoom() - self.settings.zoom).abs() > 0.001 {
            ui.set_zoom(self.settings.zoom);
            self.repaint_frames = 30;
        }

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
        // The automatic save waits for the request to stay quiet, so the
        // window keeps painting until the delay has passed.
        if self.settings.auto_save && self.auto_save_pending() {
            ui.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let t = ui.theme();
        // The window is a stack: the panels fill it, and the toast column
        // pins itself to the bottom right corner on top.
        ui.stack().w_fill().h_fill().children(|ui| {
            ui.column()
                .w_fill()
                .h_fill()
                .bg(t.background)
                .children(|ui| {
                    self.title_bar(ui);
                    if self.collection.is_some() {
                        // The sidebar drags wider and narrower on the divider; the
                        // column inside fills the pane, so the drag is instant.
                        let mut width = self.sidebar_width;
                        let mut vars_width = self.vars_sidebar_width;
                        let vars_open = self.vars_sidebar_open;
                        // Official bounds: 220px minimum, 600px maximum.
                        ui.resizable(&mut width)
                            .min(220.0)
                            .max(600.0)
                            .first(|ui| {
                                self.sidebar(ui);
                            })
                            .second(|ui| {
                                if vars_open {
                                    // The variables sidebar docks right of the
                                    // request pane, dragging on its own divider.
                                    ui.resizable(&mut vars_width)
                                        .size_second()
                                        .min(280.0)
                                        .max(560.0)
                                        .first(|ui| {
                                            ui.column().w_fill().h_fill().children(|ui| {
                                                self.tab_bar(ui);
                                                self.main_panel(ui);
                                            });
                                        })
                                        .second(|ui| {
                                            self.vars_sidebar(ui);
                                        });
                                } else {
                                    ui.column().w_fill().h_fill().children(|ui| {
                                        self.tab_bar(ui);
                                        self.main_panel(ui);
                                    });
                                }
                            });
                        self.sidebar_width = width;
                        self.vars_sidebar_width = vars_width;
                    } else {
                        self.welcome(ui);
                    }
                    self.status_bar(ui);
                });
            self.toast_overlay(ui);
        });
        self.dialogs(ui);
        // An example's Try opens a transient request that sends itself.
        if let Some(path) = self.auto_send_path.clone() {
            let active = self.active_editor().map(|editor| editor.path.clone());
            if active.as_ref() == Some(&path) && !self.sending {
                self.auto_send_path = None;
                self.send_current(ui);
            }
        }
        // The Ctrl+F wish was offered to this frame's code editors.
        self.find_want = false;
        // Keep the clock running while a status bar message is up, so it
        // clears itself even when no input arrives.
        if self.status_at.is_some() {
            ui.request_repaint_after(std::time::Duration::from_millis(250));
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        self.poll_send();
        self.poll_runner();
        self.poll_rerun();
        self.poll_git();
        self.poll_import_url();
        if app.windows().is_empty() {
            app.quit();
        }
    }
}

/// The status line of a documentation export, in the active language.
pub(crate) fn export_status_text(count: usize, path: &Path) -> String {
    let path = path.display().to_string();
    if count == 1 {
        trf("Exported 1 request to {path}", &[("path", &path)])
    } else {
        trf(
            "Exported {count} requests to {path}",
            &[("count", &count.to_string()), ("path", &path)],
        )
    }
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}\u{2026}")
}

fn main() -> Result<(), cpui::Error> {
    let initial = std::env::args().nth(1).map(PathBuf::from);
    let icon = cpui::Bitmap::from_png(WINDOW_ICON_PNG).ok();
    // The zoom and the code font are read before the first frame: fonts are
    // loaded once, at startup, and the window opens at the saved zoom.
    let settings = Settings::load();
    let mut options = Options::new("APICat")
        .size(1360, 860)
        .min_size(960, 600)
        .decorations(false)
        .zoom(settings.zoom);
    if !settings.code_font.is_empty() {
        options = options.mono_font(cpui::FontSpec::Name(settings.code_font.clone()));
    }
    if let Some(icon) = icon {
        options = options.icon(icon);
    }
    cpui::run(options, ApicatApp::new(initial))
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use apicat_core::theme::ThemeSet;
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
        let light = ThemeSet::default().resolve("apicat-light", false);
        let dark = ThemeSet::default().resolve("apicat-dark", true);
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

#[cfg(test)]
mod editor_tests {
    use super::*;

    #[test]
    fn editors_open_on_params_without_a_body_and_post_response_without_a_pre_script() {
        let request = |method: &str| Request {
            method: method.to_string(),
            ..Request::default()
        };
        assert_eq!(Editor::new(PathBuf::from("get.bru"), request("GET")).tab, 0);
        assert_eq!(
            Editor::new(PathBuf::from("post.bru"), request("POST")).tab,
            0
        );
        let mut with_body = request("POST");
        with_body.body_kind = BodyKind::Json;
        assert_eq!(Editor::new(PathBuf::from("body.bru"), with_body).tab, 1);
        assert_eq!(
            Editor::new(PathBuf::from("post.bru"), request("POST")).script_tab,
            1
        );
        let mut with_script = request("POST");
        with_script.script_pre = "console.log(1)".to_string();
        assert_eq!(
            Editor::new(PathBuf::from("pre.bru"), with_script).script_tab,
            0
        );
    }

    #[test]
    fn streamed_text_keeps_the_newest_complete_lines() {
        let mut editor = Editor::new(PathBuf::from("stream.bru"), Request::default());
        editor.push_stream_text("one\ntw");
        assert_eq!(editor.stream_lines, vec!["one".to_string()]);
        assert_eq!(editor.stream_partial, "tw");
        // The rest of the line arrives CRLF-terminated.
        editor.push_stream_text("o\r\n");
        assert_eq!(
            editor.stream_lines,
            vec!["one".to_string(), "two".to_string()]
        );
        assert_eq!(editor.stream_lines_total, 2);
        // One endless line keeps only its tail and marks the preview truncated.
        let long = "x".repeat(MAX_STREAM_LINE_CHARS + 5);
        editor.push_stream_text(&long);
        assert_eq!(editor.stream_partial.len(), MAX_STREAM_LINE_CHARS);
        assert!(editor.stream_truncated);
        // More lines than the cap drop the oldest, and the counter keeps the
        // true total for the numbering.
        for index in 0..MAX_STREAM_LINES + 3 {
            editor.push_stream_text(&format!("line{index}\n"));
        }
        assert_eq!(editor.stream_lines.len(), MAX_STREAM_LINES);
        assert!(editor.stream_truncated);
        assert_eq!(editor.stream_lines_total, MAX_STREAM_LINES + 5);
        editor.clear_stream();
        assert!(editor.stream_lines.is_empty());
        assert!(editor.stream_partial.is_empty());
        assert_eq!(editor.stream_lines_total, 0);
        assert!(!editor.stream_truncated);
    }
}
