//! App preferences, persisted as TOML next to the executable.
//!
//! Keeping `settings.toml` beside the binary makes the build portable: moving
//! the folder carries the preferences along. Preferences written by older
//! versions to `%APPDATA%\bruno-rust\settings.json` are migrated on first run.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::theme::{APICAT_DARK, APICAT_LIGHT};

/// The interface language. `System` follows the operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiLanguage {
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "zh-hans")]
    SimplifiedChinese,
    #[serde(rename = "zh-hant")]
    TraditionalChinese,
}

impl UiLanguage {
    pub const ALL: [UiLanguage; 4] = [
        UiLanguage::System,
        UiLanguage::English,
        UiLanguage::SimplifiedChinese,
        UiLanguage::TraditionalChinese,
    ];

    pub fn setting(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::English => "en",
            Self::SimplifiedChinese => "zh-hans",
            Self::TraditionalChinese => "zh-hant",
        }
    }
}

/// How the interface picks its appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceMode {
    /// Follow the operating system.
    #[default]
    System,
    /// Always light.
    Light,
    /// Always dark.
    Dark,
}

impl AppearanceMode {
    pub const ALL: [AppearanceMode; 3] = [
        AppearanceMode::System,
        AppearanceMode::Light,
        AppearanceMode::Dark,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// The smallest interface zoom factor.
pub const ZOOM_MIN: f32 = 0.8;
/// The largest interface zoom factor.
pub const ZOOM_MAX: f32 = 1.5;
/// How much one step of the zoom buttons changes the zoom factor.
pub const ZOOM_STEP: f32 = 0.1;

/// User preferences shared by the desktop app.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Light, dark or follow the system.
    pub appearance: AppearanceMode,
    /// The interface language.
    pub language: UiLanguage,
    /// The theme used for light appearances.
    pub light_theme: String,
    /// The theme used for dark appearances.
    pub dark_theme: String,
    /// Body text size in logical pixels.
    pub font_size: f32,
    /// Request left of the response pane, instead of above it.
    pub horizontal_layout: bool,
    /// Open the collection's first request when it loads.
    pub open_first_request: bool,
    /// Save the open request automatically after it stays unchanged for a
    /// moment.
    pub auto_save: bool,
    /// How long the request must stay unchanged before it is saved, in
    /// milliseconds.
    pub auto_save_delay_ms: u64,
    /// The user's keyboard shortcut overrides.
    pub keybindings: crate::keybindings::KeyBindings,
    /// The interface zoom factor: 1 is the natural size.
    pub zoom: f32,
    /// The family of the font of code (bodies, scripts, responses); empty is
    /// the default one. Fonts are loaded when the app starts, so a change
    /// applies to the next start.
    pub code_font: String,
    /// Verify HTTPS certificates against the system store. Off by default:
    /// intranet deployments use self-signed certificates and mismatched
    /// hostnames, which are accepted without verification. A request that
    /// sets its own `verifyTls` still overrides this.
    pub verify_tls: bool,
    /// Default request timeout in milliseconds for requests that inherit it;
    /// 0 means no timeout (the official default).
    pub request_timeout_ms: u64,
    /// Application HTTP version preference (`auto` / `1.1` / `2`); the
    /// official default is HTTP/1.1.
    pub http_version: String,
    /// Save `Set-Cookie` headers from responses into the collection cookie
    /// jar (the official "Store Cookies automatically" preference).
    pub store_cookies: bool,
    /// Send cookies from the collection cookie jar with requests (the
    /// official "Send Cookies automatically" preference).
    pub send_cookies: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: AppearanceMode::System,
            language: UiLanguage::System,
            light_theme: APICAT_LIGHT.to_string(),
            dark_theme: APICAT_DARK.to_string(),
            font_size: 14.0,
            horizontal_layout: true,
            open_first_request: true,
            auto_save: false,
            auto_save_delay_ms: 1500,
            keybindings: crate::keybindings::KeyBindings::default(),
            zoom: 1.0,
            code_font: String::new(),
            verify_tls: false,
            request_timeout_ms: 0,
            http_version: "1.1".to_string(),
            store_cookies: true,
            send_cookies: true,
        }
    }
}

impl Settings {
    /// `<exe dir>/settings.toml`, portable with the binary.
    pub fn path() -> PathBuf {
        crate::paths::config_file("settings.toml")
    }

    /// The pre-portable location, read once so existing preferences survive
    /// the move.
    fn legacy_path() -> PathBuf {
        crate::paths::app_data_dir().join("settings.json")
    }

    /// Per-user fallback when the program folder is read-only.
    fn fallback_path() -> PathBuf {
        crate::paths::app_data_dir().join("settings.toml")
    }

    pub fn load() -> Self {
        // The fallback only exists when the program folder was not writable,
        // so it holds the newest preferences.
        let fallback = Self::fallback_path();
        if fallback.is_file() {
            if let Ok(settings) = Self::load_from(&fallback) {
                return settings;
            }
        }
        let path = Self::path();
        if path.is_file() {
            if let Ok(settings) = Self::load_from(&path) {
                return settings;
            }
            // A corrupt portable file falls through to the legacy store; the
            // next save rewrites the portable file.
        }
        let legacy = Self::legacy_path();
        if legacy.is_file() {
            if let Ok(settings) = Self::load_from(&legacy) {
                if settings.persist(&path, &fallback).is_ok() {
                    // Prevent a stale JSON file from overriding the TOML file
                    // if the portable one is ever removed.
                    let _ = fs::rename(&legacy, legacy.with_extension("json.migrated"));
                }
                return settings;
            }
        }
        Self::default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        // Old versions wrote JSON; keep reading it for the migration path.
        let mut settings: Self = if is_json_path(path) {
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?
        } else {
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?
        };
        // 13 was the default until v0.1.17; files saved with it follow the
        // new default instead of pinning the old one.
        if settings.font_size == 13.0 {
            settings.font_size = 14.0;
        }
        settings.zoom = Self::clamp_zoom(settings.zoom);
        Ok(settings)
    }

    /// Keeps a zoom factor within the range; anything unusable is the natural
    /// size.
    pub fn clamp_zoom(zoom: f32) -> f32 {
        if zoom.is_finite() && zoom > 0.0 {
            zoom.clamp(ZOOM_MIN, ZOOM_MAX)
        } else {
            1.0
        }
    }

    pub fn save(&self) -> Result<()> {
        self.persist(&Self::path(), &Self::fallback_path())
    }

    /// Writes beside the executable, then falls back to the user profile when
    /// that folder is read-only.
    fn persist(&self, primary: &Path, fallback: &Path) -> Result<()> {
        match self.save_to(primary) {
            Ok(()) => {
                // The portable file is authoritative again.
                let _ = fs::remove_file(fallback);
                Ok(())
            }
            Err(primary_error) => self.save_to(fallback).with_context(|| {
                format!(
                    "writing {} (the program folder is not writable: {primary_error:#})",
                    fallback.display()
                )
            }),
        }
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).context("serializing settings")?;
        crate::fsutil::write_atomic(path, text)
            .with_context(|| format!("writing {}", path.display()))
    }
}

/// Old versions saved JSON; the extension picks the parser.
fn is_json_path(path: &Path) -> bool {
    path.extension().and_then(|extension| extension.to_str()) == Some("json")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_settings() {
        let path = std::env::temp_dir().join("apicat-settings-test.toml");
        let _ = fs::remove_file(&path);
        let settings = Settings {
            appearance: AppearanceMode::Dark,
            light_theme: "solar-light".to_string(),
            dark_theme: "solar-dark".to_string(),
            font_size: 14.0,
            horizontal_layout: false,
            ..Settings::default()
        };
        settings.save_to(&path).expect("save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(text.contains("appearance = \"dark\""));
        assert!(text.contains("horizontal_layout = false"));
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded, settings);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn legacy_json_settings_still_load() {
        let path = std::env::temp_dir().join("apicat-settings-old.json");
        fs::write(
            &path,
            r#"{"appearance":"light","accent":123,"font_size":14.0}"#,
        )
        .expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.appearance, AppearanceMode::Light);
        assert_eq!(loaded.font_size, 14.0);
        assert_eq!(loaded.light_theme, APICAT_LIGHT);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn legacy_json_migrates_to_toml() {
        let json_path = std::env::temp_dir().join("apicat-settings-migrate.json");
        let toml_path = std::env::temp_dir().join("apicat-settings-migrate.toml");
        let _ = fs::remove_file(&toml_path);
        fs::write(&json_path, r#"{"appearance":"light","language":"en"}"#).expect("write");
        let settings = Settings::load_from(&json_path).expect("load");
        settings.save_to(&toml_path).expect("save");
        let text = fs::read_to_string(&toml_path).expect("read");
        assert!(text.contains("appearance = \"light\""));
        assert!(text.contains("language = \"en\""));
        assert_eq!(Settings::load_from(&toml_path).expect("reload"), settings);
        let _ = fs::remove_file(&json_path);
        let _ = fs::remove_file(&toml_path);
    }

    #[test]
    fn old_default_font_size_moves_to_the_new_one() {
        let path = std::env::temp_dir().join("apicat-settings-font.toml");
        fs::write(&path, "font_size = 13.0\n").expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.font_size, 14.0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_zoom_outside_the_range_is_brought_back() {
        assert_eq!(Settings::clamp_zoom(1.25), 1.25);
        assert_eq!(Settings::clamp_zoom(0.1), ZOOM_MIN);
        assert_eq!(Settings::clamp_zoom(9.0), ZOOM_MAX);
        assert_eq!(Settings::clamp_zoom(f32::NAN), 1.0);
        assert_eq!(Settings::clamp_zoom(0.0), 1.0);
        let path = std::env::temp_dir().join("apicat-settings-zoom.toml");
        fs::write(&path, "zoom = 4.0\ncode_font = \"Consolas\"\n").expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.zoom, ZOOM_MAX);
        assert_eq!(loaded.code_font, "Consolas");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn settings_saved_before_zoom_and_code_font_get_their_defaults() {
        let path = std::env::temp_dir().join("apicat-settings-no-zoom.toml");
        fs::write(&path, "font_size = 15.0\n").expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.zoom, 1.0);
        assert_eq!(loaded.code_font, "");
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn config_files_live_next_to_the_executable() {
        let exe = std::env::current_exe().expect("current exe");
        let dir = exe.parent().expect("executable directory");
        assert_eq!(Settings::path(), dir.join("settings.toml"));
        assert_eq!(
            crate::globals::GlobalEnvironments::path(),
            dir.join("global-environments.toml")
        );
    }

    #[test]
    fn falls_back_to_the_user_profile_when_the_program_folder_is_read_only() {
        let dir = std::env::temp_dir().join(format!("apicat-settings-ro-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        fs::create_dir_all(&dir).expect("dir");
        let blocker = dir.join("blocker");
        fs::write(&blocker, "not a folder").expect("blocker");
        let primary = blocker.join("settings.toml");
        let fallback = dir.join("fallback.toml");
        let settings = Settings::default();
        settings.persist(&primary, &fallback).expect("fallback");
        assert!(fallback.is_file());
        assert_eq!(Settings::load_from(&fallback).expect("load"), settings);
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("apicat-settings-missing.toml");
        let _ = fs::remove_file(&path);
        let settings = Settings::load_from(&path).expect("load");
        assert_eq!(settings, Settings::default());
    }
}
