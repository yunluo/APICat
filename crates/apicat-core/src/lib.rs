//! Core engine for the APICat API client.
//!
//! The crate reads and writes the plain-text .bru format, builds and sends HTTP requests,
//! evaluates Bruno scripts and tests in Boa, and reports results for the CLI and the desktop app.

pub mod assertion;
pub mod auth;
pub mod body;
pub mod bru;
pub mod bulk;
pub mod codegen;
pub mod collection;
pub mod cookies;
pub mod curl;
pub mod docs;
pub mod dotenv;
pub mod filter;
pub mod fold;
pub mod fsutil;
pub mod git;
pub mod globals;
pub mod har;
pub mod highlight;
pub mod history;
pub mod http;
pub mod insomnia;
pub mod keybindings;
pub mod model;
pub mod openapi;
pub mod opencollection;
pub mod paths;
pub mod postman;
pub mod report;
pub mod response_fields;
pub mod response_history;
pub mod runner;
pub mod runner_configs;
pub mod script;
pub mod search;
pub mod secrets;
pub mod settings;
pub mod sse;
pub mod theme;
pub mod ui_state;
pub mod urls;
pub mod vars;
pub mod ws;

pub use assertion::Operator;
pub use collection::{
    all_requests, collection_file, create_collection, create_collection_with_format, create_folder,
    create_folder_with, create_request, create_request_from_curl, create_request_with,
    create_websocket_request, create_websocket_request_with, duplicate_item, find_collection_root,
    folder_file, is_collection_root, is_yaml_collection, load_collection, move_item, paste_item,
    read_request, save_collection_config, save_defaults, save_environment, save_request,
    yaml_collection_file, InsertPosition,
};
pub use docs::{
    collection_markdown, collection_markdown_with, export_status, exportable_requests,
    folder_export_collection, request_export_collection, request_markdown, request_markdown_with,
    swagger_html, with_environment, ExportContext,
};
pub use globals::GlobalEnvironments;
pub use history::{History, HistoryEntry};
pub use http::{HttpOptions, HttpResponse, PreparedBody, PreparedRequest};
pub use keybindings::{Action as KeybindingAction, KeyBindings};
pub use model::{
    AuthMode, BodyKind, Collection, CollectionConfig, Environment, ExampleRequest, ExampleResponse,
    Item, ItemKind, KeyValue, Request, RequestDefaults, RequestExample, RequestKind, SecretVar,
    WsMessage,
};
pub use runner::{run_path, run_single, CheckResult, RequestRun, RunError, RunOptions, RunSummary};
pub use settings::{AppearanceMode, Settings};
pub use ui_state::{CollectionUiState, UiState};
pub use vars::{interpolate, Vars};
