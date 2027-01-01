//! Keyboard shortcuts: the action catalogue and the user's overrides.
//!
//! The default bindings follow the official Bruno app on Windows. The Git
//! section follows PyCharm's default keymap instead: Update Project is
//! `mod-t`, Push is `mod-shift-k`, and the window actions use PyCharm's
//! `Alt+9` / `Alt+0` outside macOS and `Cmd+9` / `Cmd+0` there. PyCharm's
//! Commit shortcut `Ctrl+K` is not used because Global Search already holds
//! it in Bruno. A user override only stores the actions that differ from
//! the default, so an empty table means "everything as shipped".
//!
//! Shortcuts are stored as text in the CPUI format (`mod-shift-s`, where
//! `mod` is Command on macOS and Control elsewhere), so the GUI can hand
//! them to `cpui::Shortcut::parse` and write them back with
//! `cpui::Shortcut::to_text`.

use std::collections::BTreeMap;

/// One action a shortcut can trigger.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Action {
    // Tabs
    Save,
    CloseTab,
    CloseAllTabs,
    SwitchToPreviousTab,
    SwitchToNextTab,
    // Sidebar
    CopyItem,
    PasteItem,
    CloneItem,
    RenameItem,
    // Requests
    SendRequest,
    ChangeLayout,
    Prettify,
    // Collections and environments
    NewRequest,
    ImportCollection,
    OpenCollection,
    EditEnvironment,
    // Search
    GlobalSearch,
    // Git
    GitUpdate,
    GitCommitWindow,
    GitPush,
    GitFetch,
    GitShowWindow,
    // Others
    OpenPreferences,
}

impl Action {
    /// Every action in the order the preferences page lists them.
    pub const ALL: [Action; 23] = [
        Action::Save,
        Action::CloseTab,
        Action::CloseAllTabs,
        Action::SwitchToPreviousTab,
        Action::SwitchToNextTab,
        Action::CopyItem,
        Action::PasteItem,
        Action::CloneItem,
        Action::RenameItem,
        Action::SendRequest,
        Action::ChangeLayout,
        Action::Prettify,
        Action::NewRequest,
        Action::ImportCollection,
        Action::OpenCollection,
        Action::EditEnvironment,
        Action::GlobalSearch,
        Action::GitUpdate,
        Action::GitCommitWindow,
        Action::GitPush,
        Action::GitFetch,
        Action::GitShowWindow,
        Action::OpenPreferences,
    ];

    /// The stable identifier stored in the settings file.
    pub fn token(self) -> &'static str {
        match self {
            Action::Save => "save",
            Action::CloseTab => "closeTab",
            Action::CloseAllTabs => "closeAllTabs",
            Action::SwitchToPreviousTab => "switchToPreviousTab",
            Action::SwitchToNextTab => "switchToNextTab",
            Action::CopyItem => "copyItem",
            Action::PasteItem => "pasteItem",
            Action::CloneItem => "cloneItem",
            Action::RenameItem => "renameItem",
            Action::SendRequest => "sendRequest",
            Action::ChangeLayout => "changeLayout",
            Action::Prettify => "prettify",
            Action::NewRequest => "newRequest",
            Action::ImportCollection => "importCollection",
            Action::OpenCollection => "openCollection",
            Action::EditEnvironment => "editEnvironment",
            Action::GlobalSearch => "globalSearch",
            Action::GitUpdate => "gitUpdate",
            Action::GitCommitWindow => "gitCommitWindow",
            Action::GitPush => "gitPush",
            Action::GitFetch => "gitFetch",
            Action::GitShowWindow => "gitShowWindow",
            Action::OpenPreferences => "openPreferences",
        }
    }

    /// The English name of the action, as the preferences page shows it.
    pub fn label(self) -> &'static str {
        match self {
            Action::Save => "Save",
            Action::CloseTab => "Close Tab",
            Action::CloseAllTabs => "Close All Tabs",
            Action::SwitchToPreviousTab => "Switch to Previous Tab",
            Action::SwitchToNextTab => "Switch to Next Tab",
            Action::CopyItem => "Copy Item",
            Action::PasteItem => "Paste Item",
            Action::CloneItem => "Clone Item",
            Action::RenameItem => "Rename Item",
            Action::SendRequest => "Send Request",
            Action::ChangeLayout => "Change Orientation",
            Action::Prettify => "Prettify",
            Action::NewRequest => "New Request",
            Action::ImportCollection => "Import Collection",
            Action::OpenCollection => "Open Collection Folder",
            Action::EditEnvironment => "Edit Environment",
            Action::GlobalSearch => "Global Search",
            Action::GitUpdate => "Update Project",
            Action::GitCommitWindow => "Show Commit Window",
            Action::GitPush => "Push",
            Action::GitFetch => "Fetch",
            Action::GitShowWindow => "Show Git Window",
            Action::OpenPreferences => "Open Preferences",
        }
    }

    /// The section the action belongs to in the preferences page.
    pub fn section(self) -> &'static str {
        match self {
            Action::Save
            | Action::CloseTab
            | Action::CloseAllTabs
            | Action::SwitchToPreviousTab
            | Action::SwitchToNextTab => "Tabs",
            Action::CopyItem | Action::PasteItem | Action::CloneItem | Action::RenameItem => {
                "Sidebar"
            }
            Action::SendRequest | Action::ChangeLayout | Action::Prettify => "Requests",
            Action::NewRequest
            | Action::ImportCollection
            | Action::OpenCollection
            | Action::EditEnvironment => "Collections & Environment",
            Action::GlobalSearch => "Search",
            Action::GitUpdate
            | Action::GitCommitWindow
            | Action::GitPush
            | Action::GitFetch
            | Action::GitShowWindow => "Git",
            Action::OpenPreferences => "Others",
        }
    }

    /// The default binding, in the CPUI shortcut text format.
    pub fn default_binding(self) -> &'static str {
        match self {
            Action::Save => "mod-s",
            Action::CloseTab => "mod-w",
            Action::CloseAllTabs => "mod-shift-w",
            Action::SwitchToPreviousTab => "mod-shift-[",
            Action::SwitchToNextTab => "mod-shift-]",
            Action::CopyItem => "mod-c",
            Action::PasteItem => "mod-v",
            Action::CloneItem => "mod-d",
            Action::RenameItem => "mod-r",
            Action::SendRequest => "mod-enter",
            Action::ChangeLayout => "mod-j",
            Action::Prettify => "alt-shift-f",
            Action::NewRequest => "mod-n",
            Action::ImportCollection => "mod-o",
            Action::OpenCollection => "mod-shift-o",
            Action::EditEnvironment => "mod-e",
            Action::GlobalSearch => "mod-k",
            Action::GitUpdate => "mod-t",
            Action::GitCommitWindow => {
                if cfg!(target_os = "macos") {
                    "mod-0"
                } else {
                    "alt-0"
                }
            }
            Action::GitPush => "mod-shift-k",
            // PyCharm has no default shortcut for Fetch; leave it for the
            // user to assign.
            Action::GitFetch => "",
            Action::GitShowWindow => {
                if cfg!(target_os = "macos") {
                    "mod-9"
                } else {
                    "alt-9"
                }
            }
            Action::OpenPreferences => "mod-,",
        }
    }
}

/// The user's shortcut overrides, keyed by [`Action::token`].
///
/// Only the actions that differ from the default are stored.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct KeyBindings {
    overrides: BTreeMap<String, String>,
}

impl KeyBindings {
    /// The binding text in effect for an action: the user's override when
    /// there is one, the default otherwise.
    pub fn binding(&self, action: Action) -> &str {
        self.overrides
            .get(action.token())
            .map(String::as_str)
            .unwrap_or_else(|| action.default_binding())
    }

    /// Whether the action uses a binding other than the default.
    pub fn is_customized(&self, action: Action) -> bool {
        self.overrides.contains_key(action.token())
    }

    /// Sets the binding of an action. An empty text restores the default.
    pub fn set(&mut self, action: Action, binding: &str) {
        let binding = binding.trim();
        if binding.is_empty() || binding == action.default_binding() {
            self.overrides.remove(action.token());
        } else {
            self.overrides
                .insert(action.token().to_string(), binding.to_string());
        }
    }

    /// Restores the default binding of one action.
    pub fn reset(&mut self, action: Action) {
        self.overrides.remove(action.token());
    }

    /// Restores every default binding.
    pub fn reset_all(&mut self) {
        self.overrides.clear();
    }

    /// The action already using this binding, if any. Two actions with the
    /// same combination would fire together, so the preferences page
    /// refuses such a binding.
    pub fn conflict(&self, action: Action, binding: &str) -> Option<Action> {
        let binding = binding.trim();
        if binding.is_empty() {
            return None;
        }
        Action::ALL
            .into_iter()
            .find(|other| *other != action && self.binding(*other).eq_ignore_ascii_case(binding))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_binding_is_used_without_overrides() {
        let bindings = KeyBindings::default();
        assert_eq!(bindings.binding(Action::Save), "mod-s");
        assert_eq!(bindings.binding(Action::GlobalSearch), "mod-k");
        assert!(!bindings.is_customized(Action::Save));
    }

    #[test]
    fn an_override_replaces_the_default_and_a_reset_restores_it() {
        let mut bindings = KeyBindings::default();
        bindings.set(Action::Save, "mod-alt-s");
        assert_eq!(bindings.binding(Action::Save), "mod-alt-s");
        assert!(bindings.is_customized(Action::Save));
        bindings.reset(Action::Save);
        assert_eq!(bindings.binding(Action::Save), "mod-s");
        assert!(!bindings.is_customized(Action::Save));
    }

    #[test]
    fn setting_the_default_again_drops_the_override() {
        let mut bindings = KeyBindings::default();
        bindings.set(Action::Save, "mod-s");
        assert!(bindings.overrides.is_empty());
    }

    #[test]
    fn a_binding_used_by_another_action_is_a_conflict() {
        let mut bindings = KeyBindings::default();
        assert_eq!(
            bindings.conflict(Action::Save, "mod-n"),
            Some(Action::NewRequest)
        );
        // The action's own binding is not a conflict with itself.
        assert_eq!(bindings.conflict(Action::Save, "mod-s"), None);
        // And a customized action conflicts with its new binding too.
        bindings.set(Action::NewRequest, "mod-alt-n");
        assert_eq!(
            bindings.conflict(Action::Save, "mod-alt-n"),
            Some(Action::NewRequest)
        );
    }

    #[test]
    fn every_action_has_a_unique_default_and_a_token() {
        let mut tokens = std::collections::BTreeSet::new();
        let mut bindings = std::collections::BTreeSet::new();
        for action in Action::ALL {
            assert!(tokens.insert(action.token()), "duplicate token");
            let default = action.default_binding();
            if !default.is_empty() {
                assert!(bindings.insert(default), "duplicate default for {action:?}");
            }
            assert!(!action.label().is_empty());
            assert!(!action.section().is_empty());
        }
    }

    #[test]
    fn git_shortcuts_follow_the_pycharm_keymap() {
        let bindings = KeyBindings::default();
        assert_eq!(bindings.binding(Action::GitUpdate), "mod-t");
        assert_eq!(bindings.binding(Action::GitPush), "mod-shift-k");
        assert_eq!(bindings.binding(Action::GitFetch), "");
        let (show_git, show_commit) = if cfg!(target_os = "macos") {
            ("mod-9", "mod-0")
        } else {
            ("alt-9", "alt-0")
        };
        assert_eq!(bindings.binding(Action::GitShowWindow), show_git);
        assert_eq!(bindings.binding(Action::GitCommitWindow), show_commit);
        // Ctrl+K stays Global Search (official Bruno), so no Git action
        // takes it by default; the commit window uses Alt+0 instead.
        for action in [
            Action::GitUpdate,
            Action::GitCommitWindow,
            Action::GitPush,
            Action::GitFetch,
            Action::GitShowWindow,
        ] {
            assert_ne!(bindings.binding(action), "mod-k");
            assert_eq!(action.section(), "Git");
        }
    }

    #[test]
    fn the_bindings_survive_a_toml_round_trip() {
        let mut bindings = KeyBindings::default();
        bindings.set(Action::GlobalSearch, "mod-shift-g");
        let text = toml::to_string(&bindings).expect("serialized");
        let parsed: KeyBindings = toml::from_str(&text).expect("parsed");
        assert_eq!(parsed.binding(Action::GlobalSearch), "mod-shift-g");
        assert_eq!(parsed.binding(Action::Save), "mod-s");
    }
}
