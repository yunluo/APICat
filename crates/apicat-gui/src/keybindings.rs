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

/// The text of a binding, or an empty string when it cannot be read.
pub(crate) fn binding_text(binding: &str) -> String {
    parse(binding).and_then(text).unwrap_or_default()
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
