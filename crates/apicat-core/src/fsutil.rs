//! File writes that do not leave a half-written file behind.
//!
//! A request, environment or settings file is the user's own work: a crash,
//! a power cut or a full disk in the middle of a plain write leaves it
//! truncated. Writing a temporary file next to the target and renaming it
//! over the old one makes the replacement atomic, so the old file survives
//! until the new one is complete.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

/// Writes `contents` to `path` through a temporary file in the same folder
/// and a rename. The rename replaces an existing file, so a reader sees the
/// old contents or the new ones, never a mix.
pub fn write_atomic(path: &Path, contents: impl AsRef<[u8]>) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".to_string());
    let temporary = parent.join(format!(".{name}.tmp-{}", std::process::id()));
    fs::write(&temporary, contents.as_ref())?;
    match fs::rename(&temporary, path) {
        Ok(()) => Ok(()),
        Err(error) => {
            // A failed rename leaves the temporary file behind; a failed
            // cleanup must not hide the write error.
            let _ = fs::remove_file(&temporary);
            Err(error)
        }
    }
}

/// Resolves a file path stored in a request against the collection root.
/// Bruno writes some relative paths with native separators, so a collection
/// created on Windows can carry backslashes. Unix treats a backslash as an
/// ordinary filename character; when that literal path does not exist, retry
/// with `/` separators so the collection opens on macOS and Linux too.
pub fn resolve_relative_path(base: &Path, raw: &str) -> PathBuf {
    let literal = Path::new(raw);
    let candidate = if literal.is_absolute() {
        literal.to_path_buf()
    } else {
        base.join(literal)
    };
    #[cfg(not(windows))]
    if raw.contains('\\') && !candidate.exists() {
        let converted = raw.replace('\\', "/");
        let path = Path::new(&converted);
        return if path.is_absolute() {
            path.to_path_buf()
        } else {
            base.join(path)
        };
    }
    candidate
}

/// A path from `from_dir` to `target`, using `..` where needed. Both paths
/// are canonicalized when possible so Windows drive-letter case and short
/// names do not defeat the common prefix. Falls back to the absolute target
/// when the two live on different roots.
pub fn relative_path(from_dir: &Path, target: &Path) -> String {
    let original_target = target;
    let from = from_dir
        .canonicalize()
        .unwrap_or_else(|_| from_dir.to_path_buf());
    let target = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let from_parts: Vec<Component<'_>> = from.components().collect();
    let target_parts: Vec<Component<'_>> = target.components().collect();
    // POSIX paths are case-sensitive; only Windows compares components
    // case-insensitively (matching Node's `path.win32` / `path.posix`).
    let fold = |name: &std::ffi::OsStr| {
        let text = name.to_string_lossy();
        if cfg!(windows) {
            text.to_ascii_lowercase()
        } else {
            text.into_owned()
        }
    };
    let key = |component: &Component<'_>| match component {
        Component::Prefix(prefix) => format!("prefix:{}", fold(prefix.as_os_str())),
        Component::RootDir => "root".to_string(),
        Component::CurDir => ".".to_string(),
        Component::ParentDir => "..".to_string(),
        Component::Normal(name) => format!("name:{}", fold(name)),
    };
    let mut common = 0;
    while common < from_parts.len()
        && common < target_parts.len()
        && key(&from_parts[common]) == key(&target_parts[common])
    {
        common += 1;
    }
    let shared_root = match (from_parts.first(), target_parts.first()) {
        (Some(Component::Prefix(left)), Some(Component::Prefix(right))) => {
            fold(left.as_os_str()) == fold(right.as_os_str())
        }
        _ => true,
    };
    if !shared_root {
        return original_target.to_string_lossy().into_owned();
    }
    let mut relative = PathBuf::new();
    for _ in common..from_parts.len() {
        relative.push("..");
    }
    for component in &target_parts[common..] {
        relative.push(component.as_os_str());
    }
    if relative.as_os_str().is_empty() {
        ".".to_string()
    } else {
        relative.to_string_lossy().into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_a_file_and_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("apicat-atomic-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("dir");
        let path = dir.join("x.bru");
        fs::write(&path, "old").expect("seed");
        write_atomic(&path, "new").expect("write");
        assert_eq!(fs::read_to_string(&path).expect("read"), "new");
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .expect("list")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temporary file left: {leftovers:?}");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn relative_paths_walk_up_and_down() {
        let root = std::env::temp_dir().join(format!("apicat-rel-{}", std::process::id()));
        let nested = root.join("keys");
        fs::create_dir_all(&nested).expect("dir");
        let key = nested.join("key.pem");
        fs::write(&key, "x").expect("file");
        let from_root = relative_path(&root, &key);
        assert!(
            from_root.ends_with("keys/key.pem") || from_root.ends_with("keys\\key.pem"),
            "{from_root}"
        );
        let back = relative_path(&nested, &root);
        assert_eq!(back, "..");
        let sibling = root.join("other.pem");
        fs::write(&sibling, "y").expect("file");
        let from_keys = relative_path(&nested, &sibling);
        assert!(
            from_keys.contains("..") && from_keys.ends_with("other.pem"),
            "{from_keys}"
        );
        fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn creates_a_file_in_a_fresh_folder() {
        let dir = std::env::temp_dir().join(format!("apicat-atomic-new-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        let path = dir.join("nested").join("y.yml");
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        write_atomic(&path, "body").expect("write");
        assert_eq!(fs::read_to_string(&path).expect("read"), "body");
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn resolves_stored_paths_with_either_separator() {
        let root = std::env::temp_dir().join(format!("apicat-resolve-{}", std::process::id()));
        let nested = root.join("files");
        fs::create_dir_all(&nested).expect("dir");
        let file = nested.join("a.txt");
        fs::write(&file, "x").expect("write");
        assert_eq!(resolve_relative_path(&root, "files/a.txt"), file);
        assert_eq!(resolve_relative_path(&root, "files\\a.txt"), file);
        fs::remove_dir_all(&root).ok();
    }

    #[cfg(unix)]
    #[test]
    fn relative_paths_keep_case_distinct_names_apart() {
        // Use paths that do not exist, so canonicalizing cannot merge their
        // case on a case-insensitive volume (the macOS default). POSIX path
        // comparison must still keep `keys` and `Keys` apart.
        let root = std::env::temp_dir().join(format!("apicat-case-{}", std::process::id()));
        let lower = root.join("keys");
        let file = root.join("Keys").join("key.pem");
        let relative = relative_path(&lower, &file);
        assert!(
            relative.starts_with("..") && relative.ends_with("Keys/key.pem"),
            "{relative}"
        );
    }
}
