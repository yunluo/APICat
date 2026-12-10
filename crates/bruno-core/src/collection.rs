//! Loading, creating and saving collections on disk.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};

use crate::bru;
use crate::model::{
    Collection, CollectionConfig, Environment, Item, ItemKind, KeyValue, Request, RequestDefaults,
};

const SKIP_DIRS: &[&str] = &[".git", ".hg", ".svn", "node_modules", "target"];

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
        // Dot folders are housekeeping, except the collection's own .bruno
        // folder, which the official sidebar shows in the tree.
        if name.starts_with('.') && name != ".bruno" {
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
    // The official app lists the folders of a level first and the requests
    // after them; inside each group the sequence number decides.
    items.sort_by(|a, b| {
        let group = a.is_folder().cmp(&b.is_folder()).reverse();
        if group != std::cmp::Ordering::Equal {
            return group;
        }
        // An item without a sequence number sorts as if it were first, as in
        // the official app; the name breaks the remaining ties.
        let seq = a.seq.unwrap_or(0).cmp(&b.seq.unwrap_or(0));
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

/// Creates an empty environment file named `name` in `<root>/environments`.
pub fn create_environment(root: &Path, name: &str) -> Result<PathBuf> {
    let name = name.trim();
    ensure!(!name.is_empty(), "the environment name is empty");
    ensure!(
        !name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            && name != "."
            && name != "..",
        "the environment name contains invalid characters"
    );
    let dir = root.join("environments");
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("{name}.bru"));
    ensure!(!path.exists(), "an environment named {name} already exists");
    let env = Environment {
        name: name.to_string(),
        path: path.clone(),
        vars: Vec::new(),
        secrets: Vec::new(),
    };
    save_environment(&env)?;
    Ok(path)
}

/// Renames an environment: the name inside the file and the file itself.
pub fn rename_environment(path: &Path, new_name: &str) -> Result<PathBuf> {
    let new_name = new_name.trim();
    ensure!(!new_name.is_empty(), "the environment name is empty");
    ensure!(
        !new_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            && new_name != "."
            && new_name != "..",
        "the environment name contains invalid characters"
    );
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let mut env = bru::parse_environment(new_name, &text);
    let new_path = path.with_file_name(format!("{new_name}.bru"));
    ensure!(
        !new_path.exists(),
        "an environment named {new_name} already exists"
    );
    env.path = new_path.clone();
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
    let stem = sanitize_file_name(&request.name);
    let candidate = dir.join(format!("{stem}.bru"));
    let target = if candidate == path {
        path.to_path_buf()
    } else {
        unique_path(dir, &stem, "bru")
    };
    save_request(&target, &request)?;
    if target != path {
        fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    }
    Ok(target)
}

/// Renames a folder: updates the name in `folder.bru` and moves the
/// directory. Returns the new folder path.
pub fn rename_folder(path: &Path, new_name: &str) -> Result<PathBuf> {
    let folder_file = path.join("folder.bru");
    let mut defaults = if folder_file.is_file() {
        let text = fs::read_to_string(&folder_file)
            .with_context(|| format!("reading {}", folder_file.display()))?;
        bru::parse_defaults(&text)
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
    save_defaults(&target.join("folder.bru"), &defaults, false)?;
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

/// Copies a request next to the original with "` copy`" appended to its name.
pub fn duplicate_request(path: &Path) -> Result<PathBuf> {
    let mut request = read_request(path)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    request.name = format!("{} copy", request.name);
    request.seq = next_seq(dir);
    let stem = sanitize_file_name(&request.name);
    let target = unique_path(dir, &stem, "bru");
    save_request(&target, &request)?;
    Ok(target)
}

/// Persists one item's `seq` to its file (request meta or folder.bru).
pub fn save_item_seq(item: &Item) -> Result<()> {
    match item.kind {
        ItemKind::Request => {
            let mut request = read_request(&item.path)?;
            request.seq = item.seq;
            save_request(&item.path, &request)
        }
        ItemKind::Folder => {
            let folder_file = item.path.join("folder.bru");
            let mut defaults = if folder_file.is_file() {
                let text = fs::read_to_string(&folder_file)
                    .with_context(|| format!("reading {}", folder_file.display()))?;
                bru::parse_defaults(&text)
            } else {
                RequestDefaults {
                    name: item.name.clone(),
                    ..RequestDefaults::default()
                }
            };
            defaults.seq = item.seq;
            save_defaults(&folder_file, &defaults, false)
        }
    }
}

/// Updates the collection name in `bruno.json` (the folder itself keeps its
/// name on disk)./// Updates the collection name in `bruno.json` (the folder itself keeps its
/// name on disk).
pub fn rename_collection(root: &Path, new_name: &str) -> Result<()> {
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
    Ok(bru::parse_request(&text))
}

#[cfg(test)]
mod manage_tests {
    use super::*;
    use std::env;

    fn temp_collection() -> PathBuf {
        let dir = env::temp_dir().join(format!("bruno-manage-{}", uuid::Uuid::new_v4()));
        create_collection(&dir, "Demo").expect("create");
        create_request(&dir, "First").expect("request");
        create_folder(&dir, "Group").expect("folder");
        dir
    }

    #[test]
    fn shows_the_bruno_folder_and_lists_folders_first() {
        let root = temp_collection();
        fs::create_dir_all(root.join(".bruno")).expect("dot folder");
        let collection = load_collection(&root).expect("load");
        let names: Vec<&str> = collection.items.iter().map(|item| item.name.as_str()).collect();
        assert_eq!(names, vec![".bruno", "Group", "Get todo", "First"]);
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn renames_a_request_and_its_file() {
        let root = temp_collection();
        let path = root.join("first.bru");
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
        let request = root.join("first.bru");
        let folder = root.join("group");
        delete_request(&request).expect("delete request");
        delete_folder(&folder).expect("delete folder");
        assert!(!request.exists());
        assert!(!folder.exists());
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn duplicates_and_renames_folders() {
        let root = temp_collection();
        let folder = root.join("group");
        let renamed = rename_folder(&folder, "Renamed Group").expect("rename folder");
        assert_eq!(renamed, root.join("Renamed Group"));
        assert!(renamed.join("folder.bru").is_file());
        let copy = duplicate_request(&root.join("first.bru")).expect("duplicate");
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
}
