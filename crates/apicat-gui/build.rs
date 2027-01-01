//! Embeds the application icon and the version resource in the Windows
//! executable.
//!
//! The icon in the title bar comes from `Options::icon`, but that only covers
//! the window. Explorer, the taskbar and shortcuts read the icon from the
//! executable's resources, which this script compiles in. The version
//! resource is generated here from the workspace version, so the binary
//! identifies itself in the file properties without being run.

#[cfg(windows)]
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/apicat.ico");
    println!("cargo:rerun-if-changed=assets/apicat.rc");
    #[cfg(windows)]
    {
        embed_resource::compile("assets/apicat.rc", embed_resource::NONE)
            .manifest_optional()
            .expect("icon resource compiles");
        embed_resource::compile(&version_rc(), embed_resource::NONE)
            .manifest_optional()
            .expect("version resource compiles");
    }
}

/// Writes a VERSIONINFO resource carrying the workspace version into
/// OUT_DIR and returns its path, so file properties show the real version.
#[cfg(windows)]
fn version_rc() -> PathBuf {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let mut parts = [0u32; 4];
    for (index, part) in version.split('.').enumerate().take(4) {
        parts[index] = part.parse().unwrap_or(0);
    }
    let numeric = parts
        .iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let rc = format!(
        "1 VERSIONINFO\r\n\
         FILEVERSION {numeric}\r\n\
         PRODUCTVERSION {numeric}\r\n\
         FILEFLAGSMASK 0x3fL\r\n\
         FILEFLAGS 0x0L\r\n\
         FILEOS 0x40004L\r\n\
         FILETYPE 0x1L\r\n\
         BEGIN\r\n\
         BLOCK \"StringFileInfo\"\r\n\
         BEGIN\r\n\
         BLOCK \"040904b0\"\r\n\
         BEGIN\r\n\
         VALUE \"FileDescription\", \"APICat - a native API client\"\r\n\
         VALUE \"FileVersion\", \"{version}\"\r\n\
         VALUE \"InternalName\", \"apicat\"\r\n\
         VALUE \"LegalCopyright\", \"MIT License\"\r\n\
         VALUE \"OriginalFilename\", \"APICat.exe\"\r\n\
         VALUE \"ProductName\", \"APICat\"\r\n\
         VALUE \"ProductVersion\", \"{version}\"\r\n\
         END\r\n\
         END\r\n\
         BLOCK \"VarFileInfo\"\r\n\
         BEGIN\r\n\
         VALUE \"Translation\", 0x409, 1200\r\n\
         END\r\n\
         END\r\n"
    );
    let path = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set")).join("version.rc");
    std::fs::write(&path, rc).expect("version resource writes");
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    path
}
