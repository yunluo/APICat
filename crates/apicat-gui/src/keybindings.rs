//! Keyboard shortcut helpers: the bridge between the stored binding text
//! and the shortcuts the GUI matches against.

use cpui::Shortcut;

/// The shortcut text of a binding, or `None` when it cannot be read.
pub(crate) fn parse(binding: &str) -> Option<Shortcut> {
    Shortcut::parse(binding)
}

/// The text of a shortcut, as stored in the settings.
pub(crate) fn text(shortcut: Shortcut) -> Option<String> {
    shortcut.to_text()
}

/// The text of a binding as the interface shows it: `Ctrl+S` on Windows and
/// Linux, `⌘S` on macOS, or an empty string when it cannot be read.
pub(crate) fn binding_text(binding: &str) -> String {
    parse(binding)
        .map(|shortcut| shortcut.to_string())
        .unwrap_or_default()
}

/// The shortcut a captured key press stands for, if it can be a shortcut
/// at all: a lone key press without a modifier is typing, not a shortcut.
pub(crate) fn shortcut_from_input(input: &cpui::Input) -> Option<Shortcut> {
    let shortcut = *input.shortcuts.last()?;
    let mods = shortcut.mods;
    if !mods.ctrl && !mods.alt && !mods.shift && !mods.cmd {
        return None;
    }
    Some(shortcut)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binding_text_shows_the_platform_shortcut_label() {
        let expected = if cfg!(target_os = "macos") {
            "⌘S"
        } else {
            "Ctrl+S"
        };
        assert_eq!(binding_text("mod-s"), expected);
        assert_eq!(binding_text("not-a-shortcut"), "");
    }
}
