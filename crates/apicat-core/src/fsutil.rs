//! File writes that do not leave a half-written file behind.
//!
//! A request, environment or settings file is the user's own work: a crash,
//! a power cut or a full disk in the middle of a plain write leaves it
//! truncated. Writing a temporary file next to the target and renaming it
//! over the old one makes the replacement atomic, so the old file survives
//! until the new one is complete.

use std::fs;
use std::io;
use std::path::Path;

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
