//! App-level configuration locations.
//!
//! Configuration lives next to the executable, so copying the build folder
//! carries the preferences and global environments along.

use std::fs;
use std::path::PathBuf;

/// The folder holding the running executable.
pub fn executable_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// A configuration file next to the executable.
pub fn config_file(name: &str) -> PathBuf {
    executable_dir().join(name)
}

/// The app's per-user data directory (`%APPDATA%\APICat` on Windows). The
/// first call moves the old `bruno-rust` directory over, so history and themes
/// survive the rename.
pub fn app_data_dir() -> PathBuf {
    let root = dirs::data_dir().unwrap_or_else(|| PathBuf::from("."));
    let current = root.join("APICat");
    let legacy = root.join("bruno-rust");
    if !current.exists()
        && legacy.exists()
        && fs::rename(&legacy, &current).is_err()
    {
        // Keep using the old folder if something still holds it open.
        return legacy;
    }
    current
}
