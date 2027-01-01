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

/// A path from `from_dir` to `target`, using `..` where needed. Both paths
/// are canonicalized when possible so Windows drive-letter case and short
/// names do not defeat the common prefix. Falls back to the absolute target
/// when the two live on different roots.
pub fn relative_path(from_dir: &Path, target: &Path) -> String {
    let from = from_dir
        .canonicalize()
        .unwrap_or_else(|_| from_dir.to_path_buf());
    let target = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let from_parts: Vec<Component<'_>> = from.components().collect();
    let target_parts: Vec<Component<'_>> = target.components().collect();
    let key = |component: &Component<'_>| match component {
        Component::Prefix(prefix) => format!(
            "prefix:{}",
            prefix.as_os_str().to_string_lossy().to_ascii_lowercase()
        ),
        Component::RootDir => "root".to_string(),
        Component::CurDir => ".".to_string(),
        Component::ParentDir => "..".to_string(),
        Component::Normal(name) => format!("name:{}", name.to_string_lossy().to_ascii_lowercase()),
    };
    let mut common = 0;
    while common < from_parts.len()
        && common < target_parts.len()
        && key(&from_parts[common]) == key(&target_parts[common])
    {
        common += 1;
    }
    let shared_root = match (from_parts.first(), target_parts.first()) {
        (Some(Component::Prefix(left)), Some(Component::Prefix(right))) => left
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&right.as_os_str().to_string_lossy()),
        _ => true,
    };
    if !shared_root {
        return target.to_string_lossy().into_owned();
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
}
