//! Loading, creating and saving collections on disk.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};

use crate::bru;
use crate::model::{
    Collection, CollectionConfig, Environment, Item, ItemKind, KeyValue, Request, RequestDefaults,
    SecretVar, WsMessage,
};
use crate::opencollection;
use crate::secrets::SecretsStore as SecretStore;

const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "target"];
const YAML_COLLECTION_FILES: &[&str] = &["opencollection.yml", "opencollection.yaml"];
const YAML_FOLDER_FILES: &[&str] = &["folder.yml", "folder.yaml"];

fn is_yaml_path(path: &Path) -> bool {
    matches!(
        path.extension().and_then(|ext| ext.to_str()),
        Some("yml") | Some("yaml")
    )
}

/// The `opencollection.yml` (or `.yaml`) at the collection root, if this is a
/// YAML collection.
pub fn yaml_collection_file(root: &Path) -> Option<PathBuf> {
    YAML_COLLECTION_FILES
        .iter()
        .map(|name| root.join(name))
        .find(|path| path.is_file())
}

pub fn is_yaml_collection(root: &Path) -> bool {
    yaml_collection_file(root).is_some()
}

/// The file holding collection defaults: `opencollection.yml` for YAML
/// collections, `collection.bru` otherwise.
pub fn collection_file(root: &Path) -> PathBuf {
    yaml_collection_file(root).unwrap_or_else(|| root.join("collection.bru"))
}

/// The folder marker: `folder.yml` for YAML collections, `folder.bru` otherwise.
pub fn folder_file(dir: &Path) -> PathBuf {
    if let Some(path) = YAML_FOLDER_FILES
        .iter()
        .map(|name| dir.join(name))
        .find(|path| path.is_file())
    {
        return path;
    }
    let yaml = is_yaml_collection(dir)
        || find_collection_root(dir).is_some_and(|root| is_yaml_collection(&root));
    if yaml {
        dir.join("folder.yml")
    } else {
        dir.join("folder.bru")
    }
}

pub fn is_collection_root(path: &Path) -> bool {
    path.join("bruno.json").is_file() || is_yaml_collection(path)
}

/// Walks up from a file or directory to the nearest directory with bruno.json.
pub fn find_collection_root(start: &Path) -> Option<PathBuf> {
    let mut current = if start.is_file() {
        start.parent()?.to_path_buf()
    } else {
        start.to_path_buf()
    };
    loop {
        if is_collection_root(&current) {
            return Some(current);
        }
        if !current.pop() {
            return None;
        }
    }
}

/// Loads a collection rooted at a directory, or the directory containing a request file.
pub fn load_collection(path: &Path) -> Result<Collection> {
    let root = if path.is_file() {
        find_collection_root(path).unwrap_or_else(|| path.parent().unwrap_or(path).to_path_buf())
    } else {
        find_collection_root(path).unwrap_or_else(|| path.to_path_buf())
    };
    if !root.exists() {
        bail!("collection path does not exist: {}", root.display());
    }
    if let Some(config_path) = yaml_collection_file(&root) {
        let text = fs::read_to_string(&config_path)
            .with_context(|| format!("reading {}", config_path.display()))?;
        let (config, defaults) = opencollection::parse_collection(&text);
        let mut collection = Collection {
            root: root.clone(),
            config,
            defaults,
            items: Vec::new(),
            environments: Vec::new(),
        };
        collection.items = load_items(&root, true)?;
        collection.environments = load_environments(&root, true)?;
        return Ok(collection);
    }
    let config_path = root.join("bruno.json");
    let config = if config_path.is_file() {
        let text = fs::read_to_string(&config_path)
            .with_context(|| format!("reading {}", config_path.display()))?;
        bru::parse_collection_config(&text)
    } else {
        CollectionConfig {
            name: root
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Collection")
                .to_string(),
            ..CollectionConfig::default()
        }
    };
    let defaults = if root.join("collection.bru").is_file() {
        let text = fs::read_to_string(root.join("collection.bru"))?;
        bru::parse_defaults(&text)
    } else {
        RequestDefaults::default()
    };
    let mut collection = Collection {
        root: root.clone(),
        config,
        defaults,
        items: Vec::new(),
        environments: Vec::new(),
    };
    collection.items = load_items(&root, false)?;
    collection.environments = load_environments(&root, false)?;
    Ok(collection)
}

fn load_items(dir: &Path, yaml: bool) -> Result<Vec<Item>> {
    if yaml {
        return load_yaml_items(dir);
    }
    let mut items = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(items),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        // Dot entries are housekeeping (`.bruno`, `.env`, `.git`, ...) and
        // stay out of the tree.
        if name.starts_with('.') {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name == "environments" {
                continue;
            }
            let folder_file = path.join("folder.bru");
            let defaults = if folder_file.is_file() {
                bru::parse_defaults(&fs::read_to_string(&folder_file)?)
            } else {
                RequestDefaults::default()
            };
            let display = if defaults.name.is_empty() {
                name.clone()
            } else {
                defaults.name.clone()
            };
            let children = load_items(&path, false)?;
            items.push(Item {
                name: display,
                seq: defaults.seq,
                path,
                kind: ItemKind::Folder,
                defaults,
                request: None,
                children,
            });
        } else if file_type.is_file() && name.ends_with(".bru") {
            if name == "folder.bru" || name == "collection.bru" {
                continue;
            }
            match fs::read_to_string(&path) {
                Ok(text) => {
                    let req = bru::parse_request(&text);
                    items.push(Item {
                        name: req.name.clone(),
                        seq: req.seq,
                        path,
                        kind: ItemKind::Request,
                        defaults: RequestDefaults::default(),
                        request: Some(req),
                        children: Vec::new(),
                    });
                }
                Err(_) => continue,
            }
        }
    }
    sort_items(&mut items);
    Ok(items)
}

fn load_yaml_items(dir: &Path) -> Result<Vec<Item>> {
    let mut items = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(_) => return Ok(items),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let file_type = match entry.file_type() {
            Ok(t) => t,
            Err(_) => continue,
        };
        if file_type.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) || name == "environments" {
                continue;
            }
            let marker = YAML_FOLDER_FILES
                .iter()
                .map(|file| path.join(file))
                .find(|file| file.is_file());
            let defaults = if let Some(marker) = marker {
                opencollection::parse_folder(&fs::read_to_string(&marker)?)
            } else {
                RequestDefaults::default()
            };
            let display = if defaults.name.is_empty() {
                name.clone()
            } else {
                defaults.name.clone()
            };
            let children = load_yaml_items(&path)?;
            items.push(Item {
                name: display,
                seq: defaults.seq,
                path,
                kind: ItemKind::Folder,
                defaults,
                request: None,
                children,
            });
        } else if file_type.is_file() && is_yaml_path(&path) {
            if YAML_COLLECTION_FILES.contains(&name.as_str())
                || YAML_FOLDER_FILES.contains(&name.as_str())
                || name == "collection.yml"
                || name == "collection.yaml"
            {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            let Some(req) = opencollection::parse_request(&text) else {
                continue;
            };
            items.push(Item {
                name: req.name.clone(),
                seq: req.seq,
                path,
                kind: ItemKind::Request,
                defaults: RequestDefaults::default(),
                request: Some(req),
                children: Vec::new(),
            });
        }
    }
    sort_items(&mut items);
    Ok(items)
}

/// Orders one folder level as the official mount tree-builder does: folders
/// first (alphabetical, with a valid positive sequence pinning the folder to
/// slot `seq - 1` as in `sortByNameThenSequence`), then requests by their
/// sequence, a missing one counting as 1.
fn sort_items(items: &mut Vec<Item>) {
    let mut all = std::mem::take(items);
    let (mut folders, mut requests): (Vec<Item>, Vec<Item>) =
        all.drain(..).partition(|item| item.is_folder());
    folders.sort_by_cached_key(|folder| folder.name.to_lowercase());
    let is_valid_seq = |seq: Option<i64>| seq.is_some_and(|value| value > 0);
    let (without_seq, mut with_seq): (Vec<Item>, Vec<Item>) = folders
        .into_iter()
        .partition(|folder| !is_valid_seq(folder.seq));
    with_seq.sort_by_key(|folder| folder.seq.unwrap_or(0));
    let mut slots: Vec<Vec<Item>> = without_seq.into_iter().map(|folder| vec![folder]).collect();
    for folder in with_seq {
        let seq = folder.seq.unwrap_or(1);
        let position = usize::try_from(seq - 1)
            .unwrap_or(usize::MAX)
            .min(slots.len());
        let collides = slots
            .get(position)
            .and_then(|group| group.first())
            .and_then(|first| first.seq)
            == Some(seq);
        if collides {
            if let Some(group) = slots.get_mut(position) {
                group.push(folder);
            }
        } else {
            slots.insert(position, vec![folder]);
        }
    }
    requests.sort_by_key(|request| request.seq.unwrap_or(1));
    for group in slots {
        all.extend(group);
    }
    all.extend(requests);
    *items = all;
}

fn load_environments(root: &Path, yaml: bool) -> Result<Vec<Environment>> {
    let dir = root.join("environments");
    let mut environments = Vec::new();
    if !dir.is_dir() {
        return Ok(environments);
    }
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if is_yaml_path(&path) != yaml {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Environment")
            .to_string();
        let text = fs::read_to_string(&path)?;
        let mut env = if yaml {
            opencollection::parse_environment(&name, &text)
        } else {
            bru::parse_environment(&name, &text)
        };
        env.path = path;
        environments.push(env);
    }
    environments.sort_by_cached_key(|a| a.name.to_lowercase());
    // Secret values are kept in the app-level store, not in the file; fill
    // them in so interpolation sees a secret like any other variable.
    crate::secrets::inject_values(&mut environments, &SecretStore::app_default(), root);
    Ok(environments)
}

pub fn save_request(path: &Path, request: &Request) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = if is_yaml_path(path) {
        opencollection::write_request(request)
    } else {
        bru::write_request(request)
    };
    crate::fsutil::write_atomic(path, text).with_context(|| format!("writing {}", path.display()))
}

pub fn save_environment(env: &Environment) -> Result<()> {
    let text = if is_yaml_path(&env.path) {
        opencollection::write_environment(env)
    } else {
        bru::write_environment(env)
    };
    crate::fsutil::write_atomic(&env.path, text)
        .with_context(|| format!("writing {}", env.path.display()))
}

/// Creates an empty environment file named `name` in `<root>/environments`.
/// The file takes the sanitized name, the way an imported one does; the
/// display name inside stays as typed.
pub fn create_environment(root: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    ensure!(!name.is_empty(), "the environment name is empty");
    // Path separators and the dot names would escape the environments
    // folder, so they are refused; every other awkward character the file
    // name sanitizing takes care of.
    ensure!(
        !name.contains(['/', '\\']) && name != "." && name != "..",
        "the environment name contains path separators"
    );
    let stem = sanitize_file_name(name);
    let dir = root.join("environments");
    fs::create_dir_all(&dir)?;
    let extension = if is_yaml_collection(root) {
        "yml"
    } else {
        "bru"
    };
    let path = dir.join(format!("{stem}.{extension}"));
    ensure!(!path.exists(), "an environment named {name} already exists");
    let env = Environment {
        name: name.to_string(),
        path: path.clone(),
        ..Environment::default()
    };
    save_environment(&env)?;
    Ok(path)
}

/// Writes an environment imported from another tool into
/// `<root>/environments`, renaming it when that name is already taken.
pub fn save_imported_environment(
    root: &Path,
    name: &str,
    vars: Vec<KeyValue>,
    secrets: Vec<SecretVar>,
) -> Result<PathBuf> {
    let dir = root.join("environments");
    fs::create_dir_all(&dir)?;
    let extension = if is_yaml_collection(root) {
        "yml"
    } else {
        "bru"
    };
    let display = if name.trim().is_empty() {
        "Environment".to_string()
    } else {
        name.trim().to_string()
    };
    let stem = {
        let sanitized = sanitize_file_name(&display);
        if sanitized.trim().is_empty() {
            "Environment".to_string()
        } else {
            sanitized
        }
    };
    let mut unique_stem = stem.clone();
    let mut unique_display = display.clone();
    let mut index = 2;
    while dir.join(format!("{unique_stem}.{extension}")).exists() {
        unique_stem = format!("{stem} {index}");
        unique_display = format!("{display} {index}");
        index += 1;
    }
    let path = dir.join(format!("{unique_stem}.{extension}"));
    let mut env = Environment {
        name: unique_display,
        path: path.clone(),
        vars,
        secrets,
        extra_yml: None,
    };
    // Imported secret values go into the app-level store, so the file keeps
    // only their names, as in the official format.
    crate::secrets::move_values_out(&mut env, &SecretStore::app_default(), root)?;
    save_environment(&env)?;
    Ok(path)
}

/// Renames an environment: the name inside the file and the file itself,
/// the file taking the sanitized stem the way creating one does.
pub fn rename_environment(path: &Path, new_name: &str) -> Result<PathBuf> {
    let new_name = new_name.trim();
    ensure!(!new_name.is_empty(), "the environment name is empty");
    ensure!(
        !new_name.contains(['/', '\\']) && new_name != "." && new_name != "..",
        "the environment name contains path separators"
    );
    let stem = sanitize_file_name(new_name);
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut env = if is_yaml_path(path) {
        opencollection::parse_environment(new_name, &text)
    } else {
        bru::parse_environment(new_name, &text)
    };
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("bru");
    let new_path = path.with_file_name(format!("{stem}.{extension}"));
    ensure!(
        !new_path.exists(),
        "an environment named {new_name} already exists"
    );
    env.path = new_path.clone();
    env.name = new_name.to_string();
    // A value an older APICat wrote into the file moves into the store under
    // the new name before the file is rewritten without it.
    if let Some(root) = path.parent().and_then(Path::parent) {
        crate::secrets::move_values_out(&mut env, &SecretStore::app_default(), root)?;
    }
    save_environment(&env)?;
    if new_path != path {
        fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(new_path)
}

/// Deletes an environment file.
pub fn delete_environment(path: &Path) -> Result<()> {
    fs::remove_file(path).with_context(|| format!("deleting {}", path.display()))
}

pub fn save_defaults(path: &Path, defaults: &RequestDefaults, is_collection: bool) -> Result<()> {
    let text = if is_yaml_path(path) {
        let existing = fs::read_to_string(path).unwrap_or_default();
        opencollection::write_defaults(&existing, defaults, is_collection)
    } else {
        bru::write_defaults(defaults, is_collection)
    };
    crate::fsutil::write_atomic(path, text).with_context(|| format!("writing {}", path.display()))
}

pub fn save_collection_config(root: &Path, config: &CollectionConfig) -> Result<()> {
    if let Some(path) = yaml_collection_file(root) {
        let existing = fs::read_to_string(&path).unwrap_or_default();
        crate::fsutil::write_atomic(
            &path,
            opencollection::write_collection_config(&existing, config),
        )
        .with_context(|| format!("writing {}", path.display()))?;
    } else {
        crate::fsutil::write_atomic(
            &root.join("bruno.json"),
            bru::write_collection_config(config),
        )?;
    }
    Ok(())
}

/// All requests under an item, depth first in collection order.
pub fn requests_in(item: &Item) -> Vec<&Item> {
    let mut out = Vec::new();
    if item.kind == ItemKind::Request {
        out.push(item);
    }
    for child in &item.children {
        out.extend(requests_in(child));
    }
    out
}

pub fn all_requests(collection: &Collection) -> Vec<&Item> {
    let mut out = Vec::new();
    for item in &collection.items {
        out.extend(requests_in(item));
    }
    out
}

pub fn next_seq(dir: &Path) -> Option<i64> {
    let mut max = 0i64;
    let mut found = false;
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let is_bru = path.extension().and_then(|e| e.to_str()) == Some("bru");
            if !is_bru && !is_yaml_path(&path) {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                // The seq is a single integer near the top of the file; a
                // cheap scan finds it without parsing the whole document.
                let seq = peek_seq(&text, is_bru);
                if let Some(seq) = seq {
                    max = max.max(seq);
                    found = true;
                }
            }
        }
    }
    if found {
        Some(max + 1)
    } else {
        Some(1)
    }
}

/// Reads a file's `seq` without a full parse: a `seq:` line inside the
/// `meta` block of a .bru file, or an indented `seq:` line of a YAML file.
/// Files without one yield `None`, like the full parser does.
fn peek_seq(text: &str, is_bru: bool) -> Option<i64> {
    if is_bru {
        let mut in_meta = false;
        for line in text.lines() {
            let trimmed = line.trim();
            if !in_meta {
                if trimmed == "meta {" {
                    in_meta = true;
                }
                continue;
            }
            if trimmed == "}" {
                break;
            }
            if let Some(rest) = trimmed.strip_prefix("seq:") {
                return rest.trim().parse::<i64>().ok();
            }
        }
        None
    } else {
        // info.seq and folder markers indent seq by two spaces; a bare
        // `seq:` is also accepted, but deeper indents belong to body text.
        for line in text.lines() {
            let trimmed = line.trim_start();
            let indent = line.len() - trimmed.len();
            if indent > 2 {
                continue;
            }
            if let Some(rest) = trimmed.strip_prefix("seq:") {
                if let Ok(seq) = rest.trim().parse::<i64>() {
                    return Some(seq);
                }
            }
        }
        None
    }
}

pub fn sanitize_file_name(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut cleaned: String = name
        .chars()
        .map(|c| {
            if invalid.contains(&c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    cleaned = cleaned.trim().trim_end_matches('.').trim().to_string();
    while cleaned.ends_with(' ') {
        cleaned.pop();
    }
    // Windows reserves these basenames (with or without an extension) for
    // devices; prefixing keeps them usable as file names.
    if is_windows_reserved_name(&cleaned) {
        cleaned.insert(0, '_');
    }
    if cleaned.is_empty() {
        "request".to_string()
    } else {
        cleaned
    }
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    stem.len() == 4
        && (stem.starts_with("COM") || stem.starts_with("LPT"))
        && matches!(stem.as_bytes()[3], b'1'..=b'9')
}

fn unique_path(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut candidate = dir.join(format!("{}.{}", stem, extension));
    let mut index = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{} {}.{}", stem, index, extension));
        index += 1;
    }
    candidate
}

/// The file or folder name of a new item: the one the dialog showed, when
/// there is one, or the display name otherwise.
fn file_stem_or_name(file_stem: Option<&str>, name: &str) -> String {
    file_stem
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .map(sanitize_file_name)
        .unwrap_or_else(|| sanitize_file_name(name))
}

/// The names a request file or folder directory must not take: a stem of
/// `collection` or `folder` would be read back as the collection's or a
/// folder's own settings file. The dialog rejects them in place; this is
/// the same guard under the create paths the importers call.
fn ensure_not_reserved(stem: &str) -> Result<()> {
    ensure!(
        !stem.eq_ignore_ascii_case("collection") && !stem.eq_ignore_ascii_case("folder"),
        "the file names \"collection\" and \"folder\" are reserved"
    );
    Ok(())
}

/// Creates an HTTP request with the method, URL and, optionally, the file
/// name the new-request dialog took, as the official app does.
pub fn create_request_with(
    dir: &Path,
    name: &str,
    method: &str,
    url: &str,
    file_stem: Option<&str>,
) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let yaml = is_yaml_collection(dir)
        || find_collection_root(dir).is_some_and(|root| is_yaml_collection(&root));
    let stem = file_stem_or_name(file_stem, name);
    ensure_not_reserved(&stem)?;
    let extension = if yaml { "yml" } else { "bru" };
    let path = unique_path(dir, &stem, extension);
    let mut request = Request::new(name.trim(), method);
    request.url = url.trim().to_string();
    request.seq = next_seq(dir);
    save_request(&path, &request)?;
    Ok(path)
}

pub fn create_request(dir: &Path, name: &str) -> Result<PathBuf> {
    create_request_with(dir, name, "GET", "", None)
}

/// Creates a request from a pasted cURL command, as the official From cURL
/// dialog does: the parsed method, URL, headers, body and auth go into the
/// new file. Fails when the command holds no URL.
pub fn create_request_from_curl(
    dir: &Path,
    name: &str,
    command: &str,
    file_stem: Option<&str>,
) -> Result<PathBuf> {
    let Some(parsed) = crate::curl::parse_curl(command) else {
        bail!("the command is not a cURL request with a URL");
    };
    fs::create_dir_all(dir)?;
    let yaml = is_yaml_collection(dir)
        || find_collection_root(dir).is_some_and(|root| is_yaml_collection(&root));
    let stem = file_stem_or_name(file_stem, name);
    ensure_not_reserved(&stem)?;
    let extension = if yaml { "yml" } else { "bru" };
    let path = unique_path(dir, &stem, extension);
    let mut request = Request::new(name.trim(), &parsed.method);
    request.url = parsed.url;
    request.headers = parsed.headers;
    request.body_kind = parsed.body_kind;
    request.body_text = parsed.body_text;
    request.body_form = parsed.body_form;
    request.auth_mode = parsed.auth_mode;
    request.auth_fields = parsed.auth_fields;
    // The official From cURL dialog creates its request with
    // `{ encodeUrl: false, forwardAuthorizationHeader: false }`.
    request.encode_url = Some(false);
    request.forward_authorization_header = Some(false);
    request.seq = next_seq(dir);
    save_request(&path, &request)?;
    Ok(path)
}

/// Creates a WebSocket request file in the collection's format, with one
/// empty starter message as the official new-request action does.
pub fn create_websocket_request_with(
    dir: &Path,
    name: &str,
    url: &str,
    file_stem: Option<&str>,
) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let yaml = is_yaml_collection(dir)
        || find_collection_root(dir).is_some_and(|root| is_yaml_collection(&root));
    let stem = file_stem_or_name(file_stem, name);
    ensure_not_reserved(&stem)?;
    let extension = if yaml { "yml" } else { "bru" };
    let path = unique_path(dir, &stem, extension);
    let mut request = Request::new_websocket(name.trim());
    request.url = url.trim().to_string();
    request.seq = next_seq(dir);
    request.ws_messages = vec![WsMessage::new("message 1", "")];
    save_request(&path, &request)?;
    Ok(path)
}

pub fn create_websocket_request(dir: &Path, name: &str) -> Result<PathBuf> {
    create_websocket_request_with(dir, name, "", None)
}

/// Creates a folder, whose directory may differ from the name shown in the
/// sidebar, as the official new-folder dialog allows.
pub fn create_folder_with(dir: &Path, name: &str, directory_name: Option<&str>) -> Result<PathBuf> {
    let stem = file_stem_or_name(directory_name, name);
    ensure_not_reserved(&stem)?;
    let mut path = dir.join(&stem);
    let mut index = 2;
    while path.exists() {
        path = dir.join(format!("{} {}", stem, index));
        index += 1;
    }
    fs::create_dir_all(&path)?;
    let defaults = RequestDefaults {
        name: name.trim().to_string(),
        seq: next_seq(dir),
        auth_mode: crate::model::AuthMode::Inherit,
        ..RequestDefaults::default()
    };
    save_defaults(&folder_file(&path), &defaults, false)?;
    Ok(path)
}

pub fn create_folder(dir: &Path, name: &str) -> Result<PathBuf> {
    create_folder_with(dir, name, None)
}

/// Creates a collection folder with bruno.json, collection.bru, an environment and a sample.
pub fn create_collection(root: &Path, name: &str) -> Result<()> {
    create_collection_with_format(root, name, false)
}

/// Creates a collection for an importer: OpenCollection YAML (the primary
/// format), without the sample request or the template environment a
/// hand-made collection starts with. The template `Local` environment would
/// shadow imported collection variables, because an environment outranks the
/// collection in the interpolation order.
pub fn create_imported_collection(root: &Path, name: &str) -> Result<()> {
    create_collection_with_format(root, name, true)?;
    let _ = fs::remove_file(root.join("Get todo.yml"));
    let _ = fs::remove_file(root.join("environments").join("Local.yml"));
    Ok(())
}

/// Creates a collection in the `.bru` format or in the OpenCollection YAML
/// format that Bruno 2.0 uses.
/// The default `.gitignore` a new collection starts with, matching the
/// official app: secrets and dependencies stay out of the repository.
const DEFAULT_GITIGNORE: &str =
    "# Secrets\n.env*\n\n# Dependencies\nnode_modules\n\n# OS files\n.DS_Store\nThumbs.db";

/// Writes the default `.gitignore` into a fresh collection, unless the folder
/// already has one.
fn write_default_gitignore(root: &Path) -> Result<()> {
    let path = root.join(".gitignore");
    if !path.exists() {
        crate::fsutil::write_atomic(&path, DEFAULT_GITIGNORE)
            .with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

pub fn create_collection_with_format(root: &Path, name: &str, yaml: bool) -> Result<()> {
    let name = if name.trim().is_empty() {
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Collection")
            .to_string()
    } else {
        name.trim().to_string()
    };
    if yaml {
        if is_yaml_collection(root) || root.join("bruno.json").exists() {
            bail!("a collection already exists at {}", root.display());
        }
        fs::create_dir_all(root)?;
        write_default_gitignore(root)?;
        let defaults = RequestDefaults {
            name: name.clone(),
            ..RequestDefaults::default()
        };
        save_defaults(&root.join("opencollection.yml"), &defaults, true)?;
        let env_dir = root.join("environments");
        fs::create_dir_all(&env_dir)?;
        let env = Environment {
            name: "Local".to_string(),
            path: env_dir.join("Local.yml"),
            vars: vec![KeyValue::new(
                "host",
                "https://jsonplaceholder.typicode.com",
            )],
            secrets: Vec::new(),
            extra_yml: None,
        };
        save_environment(&env)?;
        let mut sample = Request::new("Get todo", "GET");
        sample.url = "{{host}}/todos/1".to_string();
        sample.seq = Some(1);
        sample.asserts = vec![KeyValue::new("res.status", "eq 200")];
        sample.tests = "test(\"returns JSON\", function() {\n  expect(res.getResponseTime()).to.be.below(10000);\n});\n".to_string();
        save_request(&root.join("Get todo.yml"), &sample)?;
        return Ok(());
    }
    if root.join("bruno.json").exists() {
        bail!("a collection already exists at {}", root.display());
    }
    fs::create_dir_all(root)?;
    write_default_gitignore(root)?;
    let config = CollectionConfig {
        version: "1".to_string(),
        name: name.clone(),
        kind: "collection".to_string(),
        request_settings: None,
        http: None,
        proxy: None,
        client_certificates: None,
        extra: serde_json::Map::new(),
    };
    save_collection_config(root, &config)?;
    let defaults = RequestDefaults {
        name,
        ..RequestDefaults::default()
    };
    save_defaults(&root.join("collection.bru"), &defaults, true)?;
    let env_dir = root.join("environments");
    fs::create_dir_all(&env_dir)?;
    let env = Environment {
        name: "Local".to_string(),
        path: env_dir.join("Local.bru"),
        vars: vec![KeyValue::new(
            "host",
            "https://jsonplaceholder.typicode.com",
        )],
        secrets: Vec::new(),
        extra_yml: None,
    };
    save_environment(&env)?;
    let mut sample = Request::new("Get todo", "GET");
    sample.url = "{{host}}/todos/1".to_string();
    sample.seq = Some(1);
    sample.asserts = vec![KeyValue::new("res.status", "eq 200")];
    sample.tests = "test(\"returns JSON\", function() {\n  expect(res.getResponseTime()).to.be.below(10000);\n});\n".to_string();
    save_request(&root.join("Get todo.bru"), &sample)?;
    Ok(())
}

/// Names of every request in the collection, for import conflict checks.
/// Renames a request: updates its `meta name` and moves the file to the
/// matching file name. Returns the new path (which may be the old one when
/// the sanitized name did not change).
pub fn rename_request(path: &Path, new_name: &str) -> Result<PathBuf> {
    let mut request = read_request(path)?;
    request.name = new_name.trim().to_string();
    let dir = path.parent().unwrap_or(Path::new("."));
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| matches!(*ext, "bru" | "yml" | "yaml"))
        .unwrap_or("bru");
    let stem = sanitize_file_name(&request.name);
    let candidate = dir.join(format!("{stem}.{extension}"));
    let target = if candidate == path {
        path.to_path_buf()
    } else {
        unique_path(dir, &stem, extension)
    };
    save_request(&target, &request)?;
    if target != path {
        fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(target)
}

/// Reads `collection.bru`, `folder.bru`, `folder.yml` or an `opencollection.yml`.
fn read_defaults(path: &Path) -> Result<RequestDefaults> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(if is_yaml_path(path) {
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| YAML_COLLECTION_FILES.contains(&name))
        {
            opencollection::parse_collection(&text).1
        } else {
            opencollection::parse_folder(&text)
        }
    } else {
        bru::parse_defaults(&text)
    })
}

/// Renames a folder: updates the name in `folder.bru`/`folder.yml` and moves
/// the directory. Returns the new folder path.
pub fn rename_folder(path: &Path, new_name: &str) -> Result<PathBuf> {
    let marker = folder_file(path);
    let marker_name = marker
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("folder.bru")
        .to_string();
    let mut defaults = if marker.is_file() {
        read_defaults(&marker)?
    } else {
        RequestDefaults {
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string(),
            ..RequestDefaults::default()
        }
    };
    defaults.name = new_name.trim().to_string();
    let parent = path.parent().unwrap_or(Path::new("."));
    let stem = sanitize_file_name(&defaults.name);
    let mut target = parent.join(&stem);
    let mut index = 2;
    while target.exists() && target != path {
        target = parent.join(format!("{stem} {index}"));
        index += 1;
    }
    if target != path {
        fs::rename(path, &target)
            .with_context(|| format!("moving {} to {}", path.display(), target.display()))?;
    }
    save_defaults(&target.join(&marker_name), &defaults, false)?;
    Ok(target)
}

/// Deletes a `.bru` request file.
pub fn delete_request(path: &Path) -> Result<()> {
    fs::remove_file(path).with_context(|| format!("deleting {}", path.display()))
}

/// Deletes a folder and everything in it.
pub fn delete_folder(path: &Path) -> Result<()> {
    fs::remove_dir_all(path).with_context(|| format!("deleting {}", path.display()))
}

/// Where a moved or pasted item goes among the siblings of its new folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertPosition {
    /// After every sibling.
    End,
    /// Directly before the sibling at this path.
    Before(PathBuf),
    /// Directly after the sibling at this path.
    After(PathBuf),
}

fn yaml_collection_at(dir: &Path) -> bool {
    is_yaml_collection(dir)
        || find_collection_root(dir).is_some_and(|root| is_yaml_collection(&root))
}

/// A unique path inside `dir` for a moved file or folder. Requests keep their
/// extension; folders get a " 2", " 3", ... suffix.
fn unique_item_path(dir: &Path, source: &Path) -> PathBuf {
    let Some(name) = source.file_name().and_then(|name| name.to_str()) else {
        return dir.join("item");
    };
    if source.is_file() {
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .filter(|ext| matches!(*ext, "bru" | "yml" | "yaml"))
            .unwrap_or("bru");
        let stem = source
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("request");
        return unique_path(dir, stem, extension);
    }
    let mut candidate = dir.join(name);
    let mut index = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{name} {index}"));
        index += 1;
    }
    candidate
}

/// Moves a request or folder into `target_dir`, optionally at a position
/// among its siblings, and renumbers the siblings' `seq` so the tree order
/// sticks. Returns the item's new path.
pub fn move_item(source: &Path, target_dir: &Path, position: InsertPosition) -> Result<PathBuf> {
    ensure!(source.exists(), "the item to move does not exist");
    ensure!(target_dir.is_dir(), "the destination is not a folder");
    if source.is_dir() {
        ensure!(
            !target_dir.starts_with(source),
            "a folder cannot be moved into itself"
        );
    }
    let source_dir = source.parent().context("the item has no parent folder")?;
    let target = if source_dir == target_dir {
        source.to_path_buf()
    } else {
        let target = unique_item_path(target_dir, source);
        fs::rename(source, &target)
            .with_context(|| format!("moving {} to {}", source.display(), target.display()))?;
        target
    };
    // Rewrite every sibling's sequence in the new order. This reads the tree
    // back from disk, so both `.bru` and YAML items update through their own
    // serializers.
    let yaml = yaml_collection_at(target_dir);
    let mut items = load_items(target_dir, yaml)?;
    if let Some(index) = items.iter().position(|item| item.path == target) {
        let moved = items.remove(index);
        let insert_at = match &position {
            InsertPosition::End => items.len(),
            InsertPosition::Before(before) => items
                .iter()
                .position(|item| &item.path == before)
                .unwrap_or(items.len()),
            InsertPosition::After(after) => items
                .iter()
                .position(|item| &item.path == after)
                .map(|index| index + 1)
                .unwrap_or(items.len()),
        };
        items.insert(insert_at, moved);
        for (index, item) in items.iter_mut().enumerate() {
            let seq = index as i64 + 1;
            if item.seq != Some(seq) {
                item.seq = Some(seq);
                save_item_seq(item)?;
            }
        }
    }
    Ok(target)
}

fn copy_dir_all(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&path, &target)?;
        } else {
            fs::copy(&path, &target)
                .with_context(|| format!("copying {} to {}", path.display(), target.display()))?;
        }
    }
    Ok(())
}

fn copy_request_to(source: &Path, target_dir: &Path, name: Option<&str>) -> Result<PathBuf> {
    let mut request = read_request(source)?;
    if let Some(name) = name {
        request.name = name.to_string();
    }
    request.seq = next_seq(target_dir);
    let stem = sanitize_file_name(&request.name);
    let extension = source
        .extension()
        .and_then(|ext| ext.to_str())
        .filter(|ext| matches!(*ext, "bru" | "yml" | "yaml"))
        .unwrap_or("bru");
    let target = unique_path(target_dir, &stem, extension);
    save_request(&target, &request)?;
    Ok(target)
}

fn copy_folder_to(source: &Path, target_dir: &Path, name: Option<&str>) -> Result<PathBuf> {
    let defaults = {
        let marker = folder_file(source);
        if marker.is_file() {
            read_defaults(&marker)?
        } else {
            RequestDefaults {
                name: source
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Folder")
                    .to_string(),
                ..RequestDefaults::default()
            }
        }
    };
    let folder_name = name.unwrap_or(&defaults.name).to_string();
    let source_name = source
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Folder");
    let stem = if name.is_some() {
        sanitize_file_name(&folder_name)
    } else {
        source_name.to_string()
    };
    let mut target = target_dir.join(&stem);
    let mut index = 2;
    while target.exists() {
        target = target_dir.join(format!("{stem} {index}"));
        index += 1;
    }
    copy_dir_all(source, &target)?;
    let marker = folder_file(&target);
    let mut defaults = if marker.is_file() {
        read_defaults(&marker)?
    } else {
        defaults
    };
    defaults.name = folder_name;
    defaults.seq = next_seq(target_dir);
    save_defaults(&marker, &defaults, false)?;
    Ok(target)
}

/// Copies an item next to the original with "` copy`" appended to its name.
pub fn duplicate_item(path: &Path) -> Result<PathBuf> {
    let dir = path.parent().context("the item has no parent folder")?;
    if path.is_dir() {
        let name = format!("{} copy", folder_display_name(path));
        copy_folder_to(path, dir, Some(&name))
    } else {
        let request = read_request(path)?;
        let name = format!("{} copy", request.name);
        copy_request_to(path, dir, Some(&name))
    }
}

/// Copies a request next to the original with "` copy`" appended to its name.
pub fn duplicate_request(path: &Path) -> Result<PathBuf> {
    duplicate_item(path)
}

fn folder_display_name(path: &Path) -> String {
    let marker = folder_file(path);
    if marker.is_file() {
        if let Ok(defaults) = read_defaults(&marker) {
            if !defaults.name.is_empty() {
                return defaults.name;
            }
        }
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("Folder")
        .to_string()
}

/// Copies an item into `target_dir`, keeping its name unless a file of that
/// name already exists there. Used by the sidebar's Copy/Paste actions.
pub fn paste_item(source: &Path, target_dir: &Path) -> Result<PathBuf> {
    ensure!(source.exists(), "the copied item no longer exists");
    ensure!(target_dir.is_dir(), "the destination is not a folder");
    if source.is_dir() {
        ensure!(
            !target_dir.starts_with(source),
            "a folder cannot be pasted into itself"
        );
        copy_folder_to(source, target_dir, None)
    } else {
        copy_request_to(source, target_dir, None)
    }
}

/// Persists one item's `seq` to its file (request meta or folder marker).
pub fn save_item_seq(item: &Item) -> Result<()> {
    match item.kind {
        ItemKind::Request => {
            let mut request = read_request(&item.path)?;
            request.seq = item.seq;
            save_request(&item.path, &request)
        }
        ItemKind::Folder => {
            let marker = folder_file(&item.path);
            let mut defaults = if marker.is_file() {
                read_defaults(&marker)?
            } else {
                RequestDefaults {
                    name: item.name.clone(),
                    ..RequestDefaults::default()
                }
            };
            defaults.seq = item.seq;
            save_defaults(&marker, &defaults, false)
        }
    }
}

/// Updates the collection name in `bruno.json` or `opencollection.yml` (the
/// folder itself keeps its name on disk).
pub fn rename_collection(root: &Path, new_name: &str) -> Result<()> {
    if let Some(path) = yaml_collection_file(root) {
        let existing =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        crate::fsutil::write_atomic(
            &path,
            opencollection::rename_collection(&existing, new_name),
        )
        .with_context(|| format!("writing {}", path.display()))?;
        return Ok(());
    }
    let config_path = root.join("bruno.json");
    let mut config = if config_path.is_file() {
        let text = fs::read_to_string(&config_path)
            .with_context(|| format!("reading {}", config_path.display()))?;
        bru::parse_collection_config(&text)
    } else {
        CollectionConfig::default()
    };
    config.name = new_name.trim().to_string();
    save_collection_config(root, &config)
}

pub fn request_names(collection: &Collection) -> HashSet<String> {
    all_requests(collection)
        .into_iter()
        .map(|item| item.name.clone())
        .collect()
}

pub fn read_request(path: &Path) -> Result<Request> {
    let text = fs::read_to_string(path)?;
    if is_yaml_path(path) {
        opencollection::parse_request(&text)
            .with_context(|| format!("{} is not an HTTP request", path.display()))
    } else {
        Ok(bru::parse_request(&text))
    }
}

#[cfg(test)]
mod manage_tests {
    use super::*;
    use crate::model::{AuthMode, BodyKind};
    use std::env;

    fn temp_collection() -> PathBuf {
        let dir = env::temp_dir().join(format!("apicat-manage-{}", uuid::Uuid::new_v4()));
        create_collection(&dir, "Demo").expect("create");
        create_request(&dir, "First").expect("request");
        create_folder(&dir, "Group").expect("folder");
        dir
    }

    #[test]
    fn hides_the_bruno_folder_and_lists_folders_first() {
        let root = temp_collection();
        fs::create_dir_all(root.join(".bruno")).expect("dot folder");
        let collection = load_collection(&root).expect("load");
        let names: Vec<&str> = collection
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, vec!["Group", "Get todo", "First"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn sanitizes_windows_reserved_file_names() {
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("con.json"), "_con.json");
        assert_eq!(sanitize_file_name("COM1.request"), "_COM1.request");
        assert_eq!(sanitize_file_name("console"), "console");
    }

    #[test]
    fn a_new_request_keeps_the_method_url_and_file_name_from_the_dialog() {
        let root = temp_collection();
        let path = create_request_with(
            &root,
            "Create order",
            "post",
            " https://api.example.com/orders ",
            Some("create-order"),
        )
        .expect("create request");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("create-order.bru")
        );
        let request = read_request(&path).expect("read");
        assert_eq!(request.name, "Create order");
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "https://api.example.com/orders");

        // Without a file name of its own the request is saved under its name.
        let plain = create_request_with(&root, "Plain", "GET", "", None).expect("create plain");
        assert_eq!(
            plain.file_name().and_then(|name| name.to_str()),
            Some("Plain.bru")
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_new_websocket_takes_the_url_and_file_name_from_the_dialog() {
        let root = temp_collection();
        let path =
            create_websocket_request_with(&root, "Echo socket", "ws://localhost:8080/echo", None)
                .expect("create websocket");
        let request = read_request(&path).expect("read");
        assert!(request.is_websocket());
        assert_eq!(request.url, "ws://localhost:8080/echo");
        assert_eq!(request.ws_messages.len(), 1);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_new_folder_can_have_a_different_directory_name() {
        let root = temp_collection();
        let path = create_folder_with(&root, "Orders API", Some("orders-api")).expect("folder");
        assert_eq!(path, root.join("orders-api"));
        assert!(path.join("folder.bru").is_file());
        let defaults = read_defaults(&path.join("folder.bru")).expect("read defaults");
        assert_eq!(defaults.name, "Orders API");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_create_paths_refuse_the_reserved_names() {
        let root = temp_collection();
        assert!(create_request_with(&root, "collection", "GET", "", None).is_err());
        assert!(create_request_with(&root, "FOLDER", "GET", "", None).is_err());
        // A display name of its own does not rescue a reserved file name.
        assert!(create_request_with(&root, "Keep", "GET", "", Some("folder")).is_err());
        assert!(create_websocket_request_with(&root, "folder", "ws://localhost", None).is_err());
        assert!(create_folder_with(&root, "Collection", None).is_err());
        assert!(
            create_request_from_curl(&root, "folder", "curl https://example.com", None).is_err()
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_environment_file_takes_the_sanitized_name() {
        let root = temp_collection();
        let path = create_environment(&root, "Staging?").expect("create environment");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("Staging-.bru")
        );
        let renamed = rename_environment(&path, "prod?backup").expect("rename environment");
        assert_eq!(
            renamed.file_name().and_then(|name| name.to_str()),
            Some("prod-backup.bru")
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_pasted_curl_command_becomes_a_request_file() {
        let root = temp_collection();
        let path = create_request_from_curl(
            &root,
            "Create order",
            "curl -X POST 'https://api.example.com/orders' \
             -H 'Content-Type: application/json' -u cat:meow \
             -d '{\"name\":\"cat\"}'",
            None,
        )
        .expect("create from curl");
        let request = read_request(&path).expect("read");
        assert_eq!(request.method, "POST");
        assert_eq!(request.url, "https://api.example.com/orders");
        assert_eq!(request.auth_mode, AuthMode::Basic);
        assert_eq!(request.body_kind, BodyKind::Json);
        assert_eq!(request.headers.len(), 1);

        assert!(create_request_from_curl(&root, "Broken", "curl -X POST", None).is_err());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn renames_a_request_and_its_file() {
        let root = temp_collection();
        let path = root.join("First.bru");
        let renamed = rename_request(&path, "Renamed Req").expect("rename");
        assert_eq!(renamed, root.join("Renamed Req.bru"));
        assert!(!path.exists());
        let request = read_request(&renamed).expect("read");
        assert_eq!(request.name, "Renamed Req");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn deletes_requests_and_folders() {
        let root = temp_collection();
        let request = root.join("First.bru");
        let folder = root.join("Group");
        delete_request(&request).expect("delete request");
        delete_folder(&folder).expect("delete folder");
        assert!(!request.exists());
        assert!(!folder.exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn duplicates_and_renames_folders() {
        let root = temp_collection();
        let folder = root.join("Group");
        let renamed = rename_folder(&folder, "Renamed Group").expect("rename folder");
        assert_eq!(renamed, root.join("Renamed Group"));
        assert!(renamed.join("folder.bru").is_file());
        let copy = duplicate_request(&root.join("First.bru")).expect("duplicate");
        let request = read_request(&copy).expect("read copy");
        assert!(request.name.ends_with("copy"));
        assert!(copy.exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn renames_the_collection_config() {
        let root = temp_collection();
        rename_collection(&root, "Renamed Collection").expect("rename collection");
        let collection = load_collection(&root).expect("load");
        assert_eq!(collection.config.name, "Renamed Collection");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn moves_requests_between_folders_and_keeps_tree_order() {
        let root = temp_collection();
        let folder = root.join("Group");
        let first = root.join("First.bru");
        let todo = root.join("Get todo.bru");

        let moved = move_item(&first, &folder, InsertPosition::End).expect("move into folder");
        assert!(moved.starts_with(&folder));
        let collection = load_collection(&root).expect("load");
        let group = collection
            .items
            .iter()
            .find(|item| item.name == "Group")
            .expect("group");
        assert!(group.children.iter().any(|item| item.name == "First"));

        let back =
            move_item(&moved, &root, InsertPosition::Before(todo.clone())).expect("move back");
        assert_eq!(back, first);
        let collection = load_collection(&root).expect("reload");
        let names: Vec<&str> = collection
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, vec!["Group", "First", "Get todo"]);

        // A folder can move into another folder, but not into itself.
        let other = create_folder(&root, "Other").expect("other folder");
        let nested = move_item(&folder, &other, InsertPosition::End).expect("move folder");
        assert!(nested.starts_with(&other));
        assert!(move_item(&other, &nested, InsertPosition::End).is_err());

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn clones_folders_and_pastes_items_into_folders() {
        let root = temp_collection();
        let folder = root.join("Group");
        let first = root.join("First.bru");

        let clone = duplicate_item(&folder).expect("clone folder");
        assert!(clone.is_dir());
        assert!(clone.join("folder.bru").is_file());
        let defaults = read_defaults(&clone.join("folder.bru")).expect("clone defaults");
        assert_eq!(defaults.name, "Group copy");

        let pasted = paste_item(&first, &folder).expect("paste request");
        assert!(pasted.starts_with(&folder));
        let pasted_request = read_request(&pasted).expect("pasted request");
        assert_eq!(pasted_request.name, "First");

        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn creates_a_yaml_collection() {
        let root = env::temp_dir().join(format!("apicat-new-yaml-{}", uuid::Uuid::new_v4()));
        create_collection_with_format(&root, "Yaml Demo", true).expect("create yaml collection");
        assert!(root.join("opencollection.yml").is_file());
        assert!(root.join("Get todo.yml").is_file());
        assert!(root.join("environments").join("Local.yml").is_file());
        assert!(!root.join("bruno.json").exists());
        let collection = load_collection(&root).expect("load");
        assert_eq!(collection.config.name, "Yaml Demo");
        assert_eq!(collection.environments[0].name, "Local");
        assert_eq!(collection.items.len(), 1);
        assert_eq!(collection.items[0].name, "Get todo");
        let request = read_request(&root.join("Get todo.yml")).expect("request");
        assert_eq!(request.method, "GET");
        assert_eq!(request.asserts[0].value, "eq 200");
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn loads_a_yaml_collection_and_keeps_its_format_for_crud() {
        let root = env::temp_dir().join(format!("apicat-yaml-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("environments")).expect("env dir");
        fs::create_dir_all(root.join("Group")).expect("folder dir");
        fs::write(
            root.join("opencollection.yml"),
            "opencollection: \"1.0.0\"\ninfo:\n  name: YAML Demo\nrequest:\n  headers:\n    - name: x-root\n      value: \"1\"\n",
        )
        .expect("collection config");
        fs::write(
            root.join("Group").join("folder.yml"),
            "info:\n  name: Group\n  type: folder\n  seq: 1\n",
        )
        .expect("folder marker");
        fs::write(
            root.join("Get item.yml"),
            "info:\n  name: Get item\n  type: http\n  seq: 1\nhttp:\n  method: GET\n  url: \"{{host}}/item\"\n",
        )
        .expect("request");
        fs::write(
            root.join("Group").join("Post item.yml"),
            "info:\n  name: Post item\n  type: http\n  seq: 2\nhttp:\n  method: POST\n  url: \"{{host}}/item\"\n  body:\n    type: json\n    data: '{ \"a\": 1 }'\n",
        )
        .expect("nested request");
        fs::write(
            root.join("environments").join("Local.yml"),
            "name: Local\nvariables:\n  - name: host\n    value: https://example.com\n",
        )
        .expect("environment");

        let collection = load_collection(&root).expect("load yaml");
        assert!(is_yaml_collection(&root));
        assert_eq!(collection.config.name, "YAML Demo");
        assert_eq!(collection.defaults.headers.len(), 1);
        assert_eq!(collection.environments[0].name, "Local");
        let names: Vec<&str> = collection
            .items
            .iter()
            .map(|item| item.name.as_str())
            .collect();
        assert_eq!(names, vec!["Group", "Get item"]);
        let nested = &collection.items[0].children[0];
        assert_eq!(nested.name, "Post item");
        assert_eq!(
            nested.request.as_ref().expect("request").body_kind,
            crate::model::BodyKind::Json
        );

        // New items follow the YAML format of the collection.
        let created = create_request(&root, "New request").expect("create request");
        assert_eq!(
            created.extension().and_then(|ext| ext.to_str()),
            Some("yml")
        );
        let folder = create_folder(&root, "New folder").expect("create folder");
        assert!(folder.join("folder.yml").is_file());
        let renamed = rename_request(&created, "Renamed").expect("rename request");
        assert_eq!(
            renamed.file_name().and_then(|name| name.to_str()),
            Some("Renamed.yml")
        );
        let copy = duplicate_request(&renamed).expect("duplicate");
        assert_eq!(copy.extension().and_then(|ext| ext.to_str()), Some("yml"));

        // Environments and collection renames stay in YAML too.
        let environment = create_environment(&root, "Staging").expect("create env");
        assert_eq!(
            environment.extension().and_then(|ext| ext.to_str()),
            Some("yml")
        );
        rename_collection(&root, "Renamed YAML").expect("rename collection");
        let reloaded = load_collection(&root).expect("reload");
        assert_eq!(reloaded.config.name, "Renamed YAML");
        assert!(!root.join("bruno.json").exists());

        // Saving a loaded request keeps fields this app does not model.
        let path = root.join("Get item.yml");
        let mut request = read_request(&path).expect("read request");
        request.name = "Get item renamed".to_string();
        save_request(&path, &request).expect("save request");
        let text = fs::read_to_string(&path).expect("saved text");
        assert!(text.contains("name: Get item renamed"));

        fs::remove_dir_all(&root).ok();
    }

    fn sortable(name: &str, seq: Option<i64>, folder: bool) -> Item {
        Item {
            name: name.to_string(),
            path: PathBuf::from(name),
            seq,
            kind: if folder {
                crate::model::ItemKind::Folder
            } else {
                crate::model::ItemKind::Request
            },
            defaults: RequestDefaults::default(),
            request: (!folder).then(Request::default),
            children: Vec::new(),
        }
    }

    fn sorted_names(items: &mut Vec<Item>) -> Vec<String> {
        sort_items(items);
        items.iter().map(|item| item.name.clone()).collect()
    }

    #[test]
    fn sort_items_matches_the_official_folder_name_then_sequence_order() {
        // Plain folders sort alphabetically; a valid seq pins the folder to
        // slot seq-1, and folders sharing a sequence stay alphabetical.
        let mut plain = vec![sortable("zeta", None, true), sortable("alpha", None, true)];
        assert_eq!(sorted_names(&mut plain), vec!["alpha", "zeta"]);

        let mut pinned = vec![
            sortable("c", None, true),
            sortable("a", Some(2), true),
            sortable("b", None, true),
        ];
        assert_eq!(sorted_names(&mut pinned), vec!["b", "a", "c"]);

        let mut colliding = vec![
            sortable("d", Some(1), true),
            sortable("c", Some(1), true),
            sortable("b", None, true),
            sortable("a", None, true),
        ];
        assert_eq!(sorted_names(&mut colliding), vec!["c", "d", "a", "b"]);

        // A sequence past the end appends, as Array.splice does.
        let mut past_end = vec![sortable("b", None, true), sortable("a", Some(5), true)];
        assert_eq!(sorted_names(&mut past_end), vec!["b", "a"]);
    }

    #[test]
    fn sort_items_puts_folders_first_and_requests_by_sequence() {
        let mut items = vec![
            sortable("second", Some(2), false),
            sortable("zeta", None, true),
            sortable("first", Some(1), false),
            sortable("alpha", None, true),
            sortable("unsectioned", None, false),
        ];
        assert_eq!(
            sorted_names(&mut items),
            vec!["alpha", "zeta", "first", "unsectioned", "second"]
        );
    }
}
