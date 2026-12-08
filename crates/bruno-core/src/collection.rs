//! Loading, creating and saving collections on disk.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::bru;
use crate::model::{
    Collection, CollectionConfig, Environment, Item, ItemKind, KeyValue, Request, RequestDefaults,
};

const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "target", ".bruno"];

pub fn is_collection_root(path: &Path) -> bool {
    path.join("bruno.json").is_file()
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
    collection.items = load_items(&root)?;
    collection.environments = load_environments(&root)?;
    Ok(collection)
}

fn load_items(dir: &Path) -> Result<Vec<Item>> {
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
            let children = load_items(&path)?;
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

fn sort_items(items: &mut [Item]) {
    items.sort_by(|a, b| {
        let seq = match (a.seq, b.seq) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        };
        seq.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

fn load_environments(root: &Path) -> Result<Vec<Environment>> {
    let dir = root.join("environments");
    let mut environments = Vec::new();
    if !dir.is_dir() {
        return Ok(environments);
    }
    for entry in fs::read_dir(&dir)?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("bru") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Environment")
            .to_string();
        let text = fs::read_to_string(&path)?;
        let mut env = bru::parse_environment(&name, &text);
        env.path = path;
        environments.push(env);
    }
    environments.sort_by_key(|a| a.name.to_lowercase());
    Ok(environments)
}

pub fn save_request(path: &Path, request: &Request) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bru::write_request(request))
        .with_context(|| format!("writing {}", path.display()))
}

pub fn save_environment(env: &Environment) -> Result<()> {
    fs::write(&env.path, bru::write_environment(env))
        .with_context(|| format!("writing {}", env.path.display()))
}

pub fn save_defaults(path: &Path, defaults: &RequestDefaults, is_collection: bool) -> Result<()> {
    fs::write(path, bru::write_defaults(defaults, is_collection))
        .with_context(|| format!("writing {}", path.display()))
}

pub fn save_collection_config(root: &Path, config: &CollectionConfig) -> Result<()> {
    fs::write(
        root.join("bruno.json"),
        bru::write_collection_config(config),
    )?;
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
            if path.extension().and_then(|e| e.to_str()) != Some("bru") {
                continue;
            }
            if let Ok(text) = fs::read_to_string(&path) {
                if let Some(seq) = bru::parse_request(&text).seq {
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
    if cleaned.is_empty() {
        "request".to_string()
    } else {
        cleaned
    }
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

pub fn create_request(dir: &Path, name: &str) -> Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = sanitize_file_name(name);
    let path = unique_path(dir, &stem, "bru");
    let mut request = Request::new(name.trim(), "GET");
    request.url = "https://jsonplaceholder.typicode.com/todos/1".to_string();
    request.seq = next_seq(dir);
    save_request(&path, &request)?;
    Ok(path)
}

pub fn create_folder(dir: &Path, name: &str) -> Result<PathBuf> {
    let stem = sanitize_file_name(name);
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
    save_defaults(&path.join("folder.bru"), &defaults, false)?;
    Ok(path)
}

/// Creates a collection folder with bruno.json, collection.bru, an environment and a sample.
pub fn create_collection(root: &Path, name: &str) -> Result<()> {
    if root.join("bruno.json").exists() {
        bail!("a collection already exists at {}", root.display());
    }
    fs::create_dir_all(root)?;
    let name = if name.trim().is_empty() {
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Collection")
            .to_string()
    } else {
        name.trim().to_string()
    };
    let config = CollectionConfig {
        version: "1".to_string(),
        name: name.clone(),
        kind: "collection".to_string(),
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
pub fn request_names(collection: &Collection) -> HashSet<String> {
    all_requests(collection)
        .into_iter()
        .map(|item| item.name.clone())
        .collect()
}

pub fn read_request(path: &Path) -> Result<Request> {
    let text = fs::read_to_string(path)?;
    Ok(bru::parse_request(&text))
}
