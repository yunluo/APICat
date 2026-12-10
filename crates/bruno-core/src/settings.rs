//! App preferences, persisted as JSON next to the history file.
//!
//! The desktop app reads these at startup and rewrites them whenever a
//! preference changes in the UI.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::theme::{BRUNO_DARK, BRUNO_LIGHT};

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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: AppearanceMode::System,
            language: UiLanguage::System,
            light_theme: BRUNO_LIGHT.to_string(),
            dark_theme: BRUNO_DARK.to_string(),
            font_size: 14.0,
            horizontal_layout: true,
            open_first_request: true,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("bruno-rust")
            .join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::path();
        Self::load_from(&path).unwrap_or_default()
    }

    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.is_file() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut settings: Self =
            serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        // 13 was the default until v0.1.17; files saved with it follow the
        // new default instead of pinning the old one.
        if settings.font_size == 13.0 {
            settings.font_size = 14.0;
        }
        Ok(settings)
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::path())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_settings() {
        let path = std::env::temp_dir().join("bruno-settings-test.json");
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
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded, settings);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn old_files_with_unknown_keys_still_load() {
        let path = std::env::temp_dir().join("bruno-settings-old.json");
        fs::write(
            &path,
            r#"{"appearance":"light","accent":123,"font_size":14.0}"#,
        )
        .expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.appearance, AppearanceMode::Light);
        assert_eq!(loaded.font_size, 14.0);
        assert_eq!(loaded.light_theme, BRUNO_LIGHT);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn old_default_font_size_moves_to_the_new_one() {
        let path = std::env::temp_dir().join("bruno-settings-font.json");
        fs::write(&path, r#"{"font_size":13.0}"#).expect("write");
        let loaded = Settings::load_from(&path).expect("load");
        assert_eq!(loaded.font_size, 14.0);
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = std::env::temp_dir().join("bruno-settings-missing.json");
        let _ = fs::remove_file(&path);
        let settings = Settings::load_from(&path).expect("load");
        assert_eq!(settings, Settings::default());
    }
}
