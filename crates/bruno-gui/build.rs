//! Embeds the application icon in the Windows executable.
//!
//! The icon in the title bar comes from `Options::icon`, but that only covers
//! the window. Explorer, the taskbar and shortcuts read the icon from the
//! executable's resources, which this script compiles in.

fn main() {
    println!("cargo:rerun-if-changed=assets/apicat.ico");
    println!("cargo:rerun-if-changed=assets/bruno.rc");
    #[cfg(windows)]
    embed_resource::compile("assets/bruno.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("icon resource compiles");
}
