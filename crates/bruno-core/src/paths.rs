//! App-level configuration locations.
//!
//! Configuration lives next to the executable, so copying the build folder
//! carries the preferences and global environments along.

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
