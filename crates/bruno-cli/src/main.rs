//! bru: command line runner for Bruno collections.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bruno_core::collection::{
    all_requests, create_collection, find_collection_root, load_collection,
};
use bruno_core::history::History;
use bruno_core::model::{Item, ItemKind};
use bruno_core::report::{junit_xml, summary_json};
use bruno_core::runner::{run_path, RunError, RunOptions, RunSummary};
use clap::{Args, Parser, Subcommand};

const EXIT_OK: u8 = 0;
const EXIT_FAILED: u8 = 1;
const EXIT_MISSING_OUTPUT_DIR: u8 = 2;
const EXIT_OUTSIDE_COLLECTION: u8 = 4;
const EXIT_INPUT_MISSING: u8 = 5;
const EXIT_ENV_MISSING: u8 = 6;
const EXIT_MALFORMED_OVERRIDE: u8 = 8;
const EXIT_BAD_FORMAT: u8 = 9;
const EXIT_OTHER: u8 = 255;

#[derive(Parser)]
#[command(
    name = "bru",
    version,
    about = "Run Bruno API collections from the terminal",
    long_about = "A fast, offline-first runner for Bruno collections.\n\
                  Reads plain .bru files, evaluates tests and assertions, and writes JSON or JUnit reports."
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Run requests in a collection, folder or single .bru file
    Run(RunArgs),
    /// List the requests in a collection
    List(ListArgs),
    /// Create a new collection
    Init(InitArgs),
    /// Show information about a collection
    Info(InfoArgs),
    /// Show recently run requests
    History(HistoryArgs),
}

#[derive(Args)]
struct RunArgs {
    /// Collection, folder or request file (defaults to the current directory)
    #[arg(value_name = "PATH")]
    path: Option<PathBuf>,

    /// Walk into subfolders
    #[arg(short = 'r')]
    recursive: bool,

    /// Environment name from the collection's environments folder
    #[arg(long, value_name = "NAME")]
    env: Option<String>,

    /// Override one environment variable (name=value, repeatable)
    #[arg(long = "env-var", value_name = "NAME=VALUE")]
    env_vars: Vec<String>,

    /// Write the report to this file
    #[arg(short = 'o', long = "output", value_name = "FILE")]
    output: Option<PathBuf>,

    /// Report format: json or junit
    #[arg(short = 'f', long = "format", default_value = "json")]
    format: String,

    /// Write a JSON report to this file
    #[arg(long = "reporter-json", value_name = "FILE")]
    reporter_json: Option<PathBuf>,

    /// Write a JUnit report to this file
    #[arg(long = "reporter-junit", value_name = "FILE")]
    reporter_junit: Option<PathBuf>,

    /// Allow insecure TLS connections
    #[arg(long)]
    insecure: bool,

    /// Only run requests that have tests or assertions
    #[arg(long = "tests-only")]
    tests_only: bool,

    /// Stop after the first failed request
    #[arg(long)]
    bail: bool,

    /// Milliseconds to wait between requests
    #[arg(long, default_value_t = 0, value_name = "MS")]
    delay: u64,

    /// Request timeout in milliseconds
    #[arg(long, value_name = "MS")]
    timeout: Option<u64>,
}

#[derive(Args)]
struct ListArgs {
    /// Collection or folder path (defaults to the current directory)
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
}

#[derive(Args)]
struct InitArgs {
    /// Directory to create the collection in
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,

    /// Display name (defaults to the directory name)
    #[arg(short, long, value_name = "NAME")]
    name: Option<String>,
}

#[derive(Args)]
struct InfoArgs {
    /// Collection path (defaults to the current directory)
    #[arg(value_name = "PATH", default_value = ".")]
    path: PathBuf,
}

#[derive(Args)]
struct HistoryArgs {
    /// Show only entries from this collection
    #[arg(long, value_name = "PATH")]
    collection: Option<PathBuf>,

    /// Maximum number of entries to show
    #[arg(short, long, default_value_t = 20)]
    limit: usize,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let code = match cli.command {
        Some(Command::Run(args)) => command_run(args),
        Some(Command::List(args)) => command_list(args),
        Some(Command::Init(args)) => command_init(args),
        Some(Command::Info(args)) => command_info(args),
        Some(Command::History(args)) => command_history(args),
        None => {
            use clap::CommandFactory;
            let mut command = Cli::command();
            let _ = command.print_help();
            println!();
            fail(EXIT_OK)
        }
    };
    ExitCode::from(code)
}

fn fail(code: u8) -> ExitCode {
    ExitCode::from(code)
}

fn command_run(args: RunArgs) -> ExitCode {
    let format = args.format.to_ascii_lowercase();
    if format != "json" && format != "junit" {
        eprintln!("Format must be one of \"json\" or \"junit\"");
        return fail(EXIT_BAD_FORMAT);
    }
    let mut reports: Vec<(PathBuf, String)> = Vec::new();
    if let Some(path) = &args.output {
        reports.push((path.clone(), format.clone()));
    }
    if let Some(path) = &args.reporter_json {
        reports.push((path.clone(), "json".into()));
    }
    if let Some(path) = &args.reporter_junit {
        reports.push((path.clone(), "junit".into()));
    }
    for (path, _) in &reports {
        if !parent_exists(path) {
            eprintln!("Output directory {} does not exist", parent_display(path));
            return fail(EXIT_MISSING_OUTPUT_DIR);
        }
    }

    let mut overrides = Vec::new();
    for item in &args.env_vars {
        let Some((key, value)) = item.split_once('=') else {
            eprintln!(
                "Overridable environment variable not correct: use name=value - presented: {item}"
            );
            return fail(EXIT_MALFORMED_OVERRIDE);
        };
        if key.trim().is_empty() {
            eprintln!(
                "Overridable environment variable not correct: empty name - presented: {item}"
            );
            return fail(EXIT_MALFORMED_OVERRIDE);
        }
        overrides.push((key.trim().to_string(), value.to_string()));
    }

    let explicit_path = args.path.is_some();
    let path = args.path.clone().unwrap_or_else(|| PathBuf::from("."));
    if !path.exists() {
        eprintln!("Path not found: {}", path.display());
        return fail(EXIT_INPUT_MISSING);
    }
    if path.is_dir() && find_collection_root(&path).is_none() {
        eprintln!(
            "No collection found at {}. A collection needs a bruno.json file.",
            path.display()
        );
        return fail(EXIT_OUTSIDE_COLLECTION);
    }

    let options = RunOptions {
        environment: args.env.clone(),
        env_overrides: overrides,
        bail: args.bail,
        delay_ms: args.delay,
        tests_only: args.tests_only,
        insecure: args.insecure,
        timeout_ms: args.timeout,
        follow_redirects: None,
        // Bruno treats a run with no explicit path as a full collection run.
        recursive: args.recursive || !explicit_path,
    };
    let summary = match run_path(&path, &options) {
        Ok(summary) => summary,
        Err(error) => {
            eprintln!("{error}");
            return fail(match error {
                RunError::PathNotFound(_) => EXIT_INPUT_MISSING,
                RunError::EnvironmentNotFound(_) => EXIT_ENV_MISSING,
                RunError::NotACollection(_) => EXIT_OUTSIDE_COLLECTION,
                RunError::Other(_) => EXIT_OTHER,
            });
        }
    };

    print_summary(&summary);

    let mut write_error = None;
    for (path, format) in reports {
        let text = if format == "junit" {
            junit_xml(&summary)
        } else {
            let value = summary_json(&summary);
            serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string()) + "\n"
        };
        if let Err(error) = std::fs::write(&path, text) {
            write_error = Some(format!("{}: {error}", path.display()));
        } else {
            println!("Wrote {format} results to {}", path.display());
        }
    }
    if let Some(error) = write_error {
        eprintln!("Could not write report: {error}");
        return fail(EXIT_OTHER);
    }

    record_history(&summary, &path);

    if summary.success() {
        fail(EXIT_OK)
    } else {
        fail(EXIT_FAILED)
    }
}

fn print_summary(summary: &RunSummary) {
    println!();
    println!("Collection: {}", summary.collection);
    if let Some(environment) = &summary.environment {
        println!("Environment: {environment}");
    }
    println!();
    for run in &summary.runs {
        let status = match (run.status, run.success) {
            (Some(status), true) => format!("[{status} {}]", run.status_text),
            (Some(status), false) => format!("[{status} {}]", run.status_text),
            (None, _) if run.skipped => "[SKIPPED]".to_string(),
            (None, _) => "[ERROR]".to_string(),
        };
        println!("{} {} {}", run.method, run.url, status);
        println!(
            "  {} request, {} ms, {}",
            run.name,
            run.duration_ms,
            human_size(run.response_size)
        );
        if let Some(error) = &run.error {
            println!("  [FAIL] {error}");
        }
        for assertion in &run.assertions {
            let marker = if assertion.passed { "PASS" } else { "FAIL" };
            let suffix = assertion
                .error
                .as_deref()
                .map(|error| format!(" - {error}"))
                .unwrap_or_default();
            println!(
                "  [{marker}] assert {} = {}{suffix}",
                assertion.name, assertion.expected
            );
        }
        for test in &run.tests {
            let marker = if test.passed { "PASS" } else { "FAIL" };
            let suffix = test
                .error
                .as_deref()
                .map(|error| format!(" - {error}"))
                .unwrap_or_default();
            println!("  [{marker}] test {}{suffix}", test.name);
        }
        for log in &run.logs {
            for line in log.lines() {
                println!("  {line}");
            }
        }
    }
    println!();
    println!(
        "Requests: {}  Passed: {}  Failed: {}  Skipped: {}  Time: {} ms",
        summary.runs.len(),
        summary.passed(),
        summary.failed(),
        summary.skipped(),
        summary.duration_ms
    );
    if summary.success() {
        println!("Result: SUCCESS");
    } else {
        println!("Result: FAILED");
    }
}

fn command_list(args: ListArgs) -> ExitCode {
    let path = &args.path;
    if !path.exists() {
        eprintln!("Path not found: {}", path.display());
        return fail(EXIT_INPUT_MISSING);
    }
    let collection = match load_collection(path) {
        Ok(collection) => collection,
        Err(error) => {
            eprintln!("{error}");
            return fail(EXIT_OTHER);
        }
    };
    println!("{} ({})", collection.name(), collection.root.display());
    for item in &collection.items {
        print_item(item, 0);
    }
    if !collection.environments.is_empty() {
        println!();
        println!(
            "Environments: {}",
            collection
                .environments
                .iter()
                .map(|env| env.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let total = all_requests(&collection).len();
    println!();
    println!("{total} request(s)");
    fail(EXIT_OK)
}

fn print_item(item: &Item, depth: usize) {
    let indent = "  ".repeat(depth);
    if item.kind == ItemKind::Folder {
        println!("{indent}[dir] {}", item.name);
        for child in &item.children {
            print_item(child, depth + 1);
        }
    } else if let Some(request) = &item.request {
        println!(
            "{indent}[{}] {}  {}",
            request.method, item.name, request.url
        );
    }
}

fn command_init(args: InitArgs) -> ExitCode {
    let name = args.name.clone().unwrap_or_else(|| {
        args.path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("Collection")
            .to_string()
    });
    match create_collection(&args.path, &name) {
        Ok(()) => {
            println!("Created collection {} at {}", name, args.path.display());
            println!();
            println!("Next: bru run {} -r --env Local", quote_path(&args.path));
            fail(EXIT_OK)
        }
        Err(error) => {
            eprintln!("{error}");
            fail(EXIT_OTHER)
        }
    }
}

fn command_info(args: InfoArgs) -> ExitCode {
    if !args.path.exists() {
        eprintln!("Path not found: {}", args.path.display());
        return fail(EXIT_INPUT_MISSING);
    }
    let collection = match load_collection(&args.path) {
        Ok(collection) => collection,
        Err(error) => {
            eprintln!("{error}");
            return fail(EXIT_OTHER);
        }
    };
    let requests = all_requests(&collection);
    let folders = count_folders(&collection.items);
    println!("Name: {}", collection.name());
    println!("Root: {}", collection.root.display());
    println!("Version: {}", collection.config.version);
    println!("Requests: {}", requests.len());
    println!("Folders: {folders}");
    println!(
        "Environments: {}",
        if collection.environments.is_empty() {
            "(none)".to_string()
        } else {
            collection
                .environments
                .iter()
                .map(|env| env.name.clone())
                .collect::<Vec<_>>()
                .join(", ")
        }
    );
    if !collection.defaults.headers.is_empty() {
        println!("Collection headers: {}", collection.defaults.headers.len());
    }
    fail(EXIT_OK)
}

fn count_folders(items: &[Item]) -> usize {
    items
        .iter()
        .map(|item| {
            if item.is_folder() {
                1 + count_folders(&item.children)
            } else {
                0
            }
        })
        .sum()
}

fn command_history(args: HistoryArgs) -> ExitCode {
    let history = History::load();
    let filter = args
        .collection
        .as_ref()
        .and_then(|path| std::fs::canonicalize(path).ok());
    let mut shown = 0;
    for entry in &history.entries {
        if let Some(filter) = &filter {
            let root = std::fs::canonicalize(&entry.collection_root).ok();
            if root.as_deref() != Some(filter.as_path()) {
                continue;
            }
        }
        let status = entry
            .status
            .map(|status| format!("{status} {}", entry.status_text))
            .unwrap_or_else(|| "error".to_string());
        println!(
            "{}  {} {}  {}  {} ms  {}",
            entry.sent_at.format("%Y-%m-%d %H:%M:%S"),
            entry.method,
            entry.url,
            status,
            entry.duration_ms,
            entry.request_name
        );
        shown += 1;
        if shown >= args.limit {
            break;
        }
    }
    if shown == 0 {
        println!("No history yet. Run a collection with bru run.");
    } else {
        println!();
        println!("{shown} entr{}", if shown == 1 { "y" } else { "ies" });
    }
    fail(EXIT_OK)
}

fn record_history(summary: &RunSummary, path: &Path) {
    let mut history = History::load();
    let root = find_collection_root(path).unwrap_or_else(|| {
        summary
            .runs
            .first()
            .and_then(|run| run.path.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."))
    });
    history.remember_collection(root.clone());
    for run in summary.runs.iter().take(50) {
        let mut entry = bruno_core::HistoryEntry::new(
            &summary.collection,
            root.clone(),
            &run.name,
            run.path.clone(),
            &run.method,
            &run.url,
        );
        entry.status = run.status;
        entry.status_text = run.status_text.clone();
        entry.duration_ms = run.duration_ms;
        entry.response_size = run.response_size;
        entry.success = run.success;
        entry.error = run.error.clone();
        entry.environment = summary.environment.clone();
        history.push(entry);
    }
    let _ = history.save();
}

fn parent_exists(path: &Path) -> bool {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.exists(),
        _ => true,
    }
}

fn parent_display(path: &Path) -> String {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.display().to_string(),
        _ => ".".to_string(),
    }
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

fn quote_path(path: &Path) -> String {
    let text = path.display().to_string();
    if text.contains(' ') {
        format!("\"{text}\"")
    } else {
        text
    }
}
